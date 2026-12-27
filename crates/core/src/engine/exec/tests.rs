//! Evaluating tests and scanning values and internal quantities.

use super::*;

impl Machine<'_> {
    pub(super) fn eval_test(&mut self, cond: Cond, operands: &mut smallvec::SmallVec<[Sym; 4]>) -> Option<bool> {
        match cond {
            Cond::True => Some(true),
            Cond::False => Some(false),
            Cond::Eof => {
                let stream = self.scan_named(Names::Stream, self.read_at)?;
                if self.stream_at_end(stream).is_none() {
                    let by = self.intern("ifeof");
                    self.pin_stream(Some(stream), by, None);
                }
                self.stream_at_end(stream)
            }
            // tex.web § 505: a register no `\setbox` has filled is void.
            Cond::Box => {
                let n = self.scan_box_number()?;
                let state = self.box_state(n);
                if state == crate::engine::mode::BoxState::Unknown {
                    self.scratch.blind_box = true;
                    return None;
                }
                Some(match self.name(self.env.identity(operands[0])) {
                    "ifvoid" => state == crate::engine::mode::BoxState::Void,
                    "ifhbox" => state == crate::engine::mode::BoxState::HBox,
                    _ => state == crate::engine::mode::BoxState::VBox,
                })
            }
            Cond::FontChar
            | Cond::InCsname
            | Cond::Primitive
            | Cond::Direction(_)
            | Cond::BoxDirection(_)
            | Cond::JapaneseFont { .. } => self.eval_extra_condition(cond),
            // tex.web § 501; see [`crate::engine::mode`].
            Cond::VMode | Cond::HMode | Cond::InnerMode | Cond::MathMode => self.mode_test(cond),
            Cond::Condition | Cond::Opaque => None,
            Cond::Dim | Cond::AbsDim => {
                self.abs_from = None;
                let a = self.scan_dimen();
                let xs = a.map(Num::exact).or_else(|| self.abs.take());
                let form = self.scanned_form(a, xs);
                self.abs_exact = None;
                let from = self.abs_from.take();
                let relation = self.scan_relation(operands[0], a.is_some());
                let b = self.scan_dimen();
                let ys = b.map(Num::exact).or_else(|| self.abs.take());
                if let (Some(a), Some(b)) = (a, b) {
                    self.note_numbers(self.read_at, a, b);
                }
                let forms = (form, self.scanned_form(b, ys));
                let forms = if cond == Cond::AbsDim { (None, None) } else { forms };
                self.abs_exact = None;
                let from_b = self.abs_from.take();
                let ((xs, _, a, from), (ys, _, b, from_b)) =
                    absolute(cond == Cond::AbsDim, [(xs, None, a, from), (ys, None, b, from_b)]);
                self.decide_numbers(xs, None, relation, ys, None, (a, b), (from, from_b), forms)
            }
            // A register a join left one of a few values: compared member by member, decided when all agree.
            Cond::Num | Cond::Odd | Cond::AbsNum => {
                self.abs_from = None;
                self.abs_odd = None;
                // A side that is one name's digits: its reads are the test's ([`crate::engine::env::Env::tested`]).
                let named = |m: &Self, last: bool| (cond == Cond::Num).then(|| m.named_side_ahead(last)).flatten();
                let left = named(self, false);
                self.env.testing.set(left.map(|(s, _)| s.0));
                let a = self.scan_number();
                self.env.testing.set(None);
                // A side the recorded load knows as an expression over its leaves: the test's
                // outcome is kept as a guard on them, not their exact values.
                let scanned = |m: &mut Self, n: Option<i64>| {
                    n.filter(|_| cond == Cond::Num).and_then(|n| m.scanned_kept(RegKind::Count, &Value::Int(n)))
                };
                let kept_a = scanned(self, a);
                let odd = self.abs_odd.take();
                let xs = a.map(Num::exact).or_else(|| self.abs.take());
                let form = self.scanned_form(a, xs);
                let from = self.abs_from.take();
                // A register (or sub-expression) a join left one of a few exact values keeps them (the set lift).
                let xs_exact = a.map(|n| smallvec::smallvec![n]).or_else(|| self.abs_exact.take());
                if cond == Cond::Odd {
                    if let Some(a) = a {
                        self.note_numbers(self.read_at, a, 0);
                    }
                    let exact = xs_exact.as_ref().and_then(|xs| {
                        let mut odds = xs.iter().map(|n| n % 2 != 0);
                        let first = odds.next()?;
                        odds.all(|o| o == first).then_some(first)
                    });
                    return exact.or_else(|| xs?.odd()).or(odd);
                }
                let relation = self.scan_relation(operands[0], a.is_some());
                let right = left.is_none().then(|| named(self, true)).flatten();
                self.env.testing.set(right.map(|(s, _)| s.0));
                let b = self.scan_number();
                self.env.testing.set(None);
                let ys = b.map(Num::exact).or_else(|| self.abs.take());
                if let (Some(a), Some(b)) = (a, b) {
                    self.note_numbers(self.read_at, a, b);
                }
                let forms = (form, self.scanned_form(b, ys));
                let forms = if cond == Cond::AbsNum { (None, None) } else { forms };
                let from_b = self.abs_from.take();
                let ys_exact = b.map(|n| smallvec::smallvec![n]).or_else(|| self.abs_exact.take());
                if self.cfg.trace {
                    let shown = |n: Option<i64>, set: &Option<Num>| {
                        n.map_or_else(|| set.map_or("?".into(), |x| format!("{}..{}", x.lo, x.hi)), |n| n.to_string())
                    };
                    self.compared = Some(format!("{} {} {}", shown(a, &xs), relation.unwrap_or('?'), shown(b, &ys)));
                }
                let kept_b = scanned(self, b);
                let ((xs, xs_exact, a, from), (ys, ys_exact, b, from_b)) =
                    absolute(cond == Cond::AbsNum, [(xs, xs_exact, a, from), (ys, ys_exact, b, from_b)]);
                let decided = self.decide_numbers(xs, xs_exact, relation, ys, ys_exact, (a, b), (from, from_b), forms);
                if let Some((sym, n)) = left.or(right) {
                    let (own, other) = if left.is_some() { (a, b) } else { (b, a) };
                    let test = (own == Some(n)).then(|| Some((relation?, other?, left.is_some(), decided?))).flatten();
                    self.env.tested_as(sym, test);
                }
                if kept_a.is_some() || kept_b.is_some() {
                    use crate::engine::env::Expr;
                    let side = |kept: Option<crate::engine::env::Scanned>, n: Option<i64>| {
                        kept.map(|k| k.expr).or_else(|| n.map(|n| Rc::new(Expr::Const(n))))
                    };
                    let exprs = [kept_a.as_ref().map(|k| k.expr.clone()), kept_b.as_ref().map(|k| k.expr.clone())];
                    match (side(kept_a, a), relation, side(kept_b, b), decided) {
                        (Some(x), Some(relation), Some(y), Some(out)) if self.env.symbolic() => {
                            self.env.guard((x, relation, y, out));
                        }
                        _ => {
                            for e in exprs.into_iter().flatten() {
                                self.env.settle_amb(&crate::engine::env::Amb::Int(e));
                            }
                        }
                    }
                }
                decided
            }
            Cond::IfX => {
                // Read untracked: what of each meaning counts as read is
                // decided below. An operand that stands for one of several
                // texts is that text on a path per text (tex.web § 507
                // compares one token), so the test is decided per member.
                let (a, firsts_a) = self.ifx_operand()?;
                let ma = self.untracked(|m| m.ifx_meaning(a));
                let (b, firsts_b) = self.ifx_operand()?;
                let mb = self.untracked(|m| m.ifx_meaning(b));
                // One name compared with itself, both expandable or both not:
                // one meaning, whatever it is.
                if a.tok == b.tok
                    && firsts_a.is_none()
                    && firsts_b.is_none()
                    && matches!(ma, Meaning::Primitive(Primitive::DontExpand))
                        == matches!(mb, Meaning::Primitive(Primitive::DontExpand))
                    && a.cs().or_else(|| self.active_cs(a)).is_some_and(|s| !self.is_unknown_marker(s))
                {
                    return Some(true);
                }
                // A macro compared with anything else differs whatever its
                // text: only that it is a macro is read.
                if let Some(watch) = &mut self.probe {
                    watch.compared(a, &mb);
                    watch.compared(b, &ma);
                }
                self.note_compared([a, b], [&ma, &mb]);
                operands.extend([a, b].iter().filter_map(|t| t.cs().or_else(|| self.active_cs(*t))));
                let null = Meaning::Primitive(Primitive::FontIdent(0));
                let font_open = (self.font_may_be_null(&ma) && (mb == null || self.font_may_be_null(&mb)))
                    || (self.font_may_be_null(&mb) && ma == null);
                let (sa, sb) = (a.cs().or_else(|| self.active_cs(a)), b.cs().or_else(|| self.active_cs(b)));
                // A character whose code is unknown equals a character of its
                // category only perhaps, and nothing else.
                // Digits typed with their interval begin with a digit the
                // interval allows, and never with `-`.
                let typed_differ = |t: Token, m: &Meaning, me: &Self| -> bool {
                    let Some((sym, num)) = t.cs().and_then(|sym| Some((sym, me.typed_digits_of(sym)?))) else {
                        return false;
                    };
                    // Typed digits are other characters, a digit or `-` first.
                    match m {
                        Meaning::Char(c, Catcode::Other) if *c == '-' || c.is_ascii_digit() => {
                            (*c == '-' && num.lo >= 0)
                                || (c.is_ascii_digit() && num.lo >= 0 && !me.typed_first_digits(sym, num).contains(c))
                        }
                        Meaning::Char(c, _) => !crate::engine::tex::is_unknown_char(*c),
                        _ => false,
                    }
                };
                let char_open = matches!((&ma, &mb), (Meaning::Char(x, k), Meaning::Char(y, l))
                    if k == l && crate::engine::tex::may_equal_unknown_char(*x as u32, *y as u32))
                    && !typed_differ(a, &mb, self)
                    && !typed_differ(b, &ma, self);
                // Typed digits against `0` or `-`: the arms learn the number
                // is zero or not, negative or not.
                if char_open {
                    let typed = |t: Token, m: &Meaning| Some((t.cs()?, self.typed_digits_of(t.cs()?)?, m.clone()));
                    // One digit known exactly is that character.
                    let same = |t: Token, m: &Meaning| {
                        typed(t, m).is_some_and(|(_, n, m)| {
                            n.lo == n.hi
                                && (0..=9).contains(&n.lo)
                                && m == Meaning::Char(char::from(b'0' + n.lo as u8), Catcode::Other)
                        })
                    };
                    if same(a, &mb) || same(b, &ma) {
                        return Some(true);
                    }
                    let digit = |t: Token, m: &Meaning, me: &Self| match m {
                        Meaning::Char(c, Catcode::Other) => me.digit_narrowing(t, *c),
                        _ => None,
                    };
                    self.narrowing = digit(a, &mb, self).or_else(|| digit(b, &ma, self));
                }
                // A name that holds one of several meanings is compared
                // member by member: decided when they all agree.
                let members = |m: &Meaning, sym: Option<Sym>, me: &Self| -> Vec<Meaning> {
                    match (m, sym.and_then(|s| me.env.slot(s)?.may.clone().or_else(|| me.typed_meanings(s)))) {
                        // Also a name with a meaning that may be undefined, or the `\relax` a `\csname` left there.
                        (_, Some(may)) => {
                            let mut may = may.to_vec();
                            let relax = Meaning::Primitive(crate::engine::builtins::Primitive::Relax);
                            if may.contains(&Meaning::Undefined)
                                && !may.contains(&relax)
                                && sym.is_some_and(|s| me.may_be_defined(s))
                            {
                                may.push(relax);
                            }
                            may
                        }
                        // An undefined name a family write may have made
                        // `\relax` or given a meaning.
                        (Meaning::Undefined, None) if sym.is_some_and(|s| me.may_be_defined(s)) => {
                            let b = me.wild_binding(sym.expect("a name"));
                            let mut all = vec![Meaning::Undefined];
                            all.extend(b.may.as_deref().map_or(vec![b.meaning.clone()], <[Meaning]>::to_vec));
                            all
                        }
                        _ => vec![m.clone()],
                    }
                };
                // A one-of token is the first tokens of its texts.
                let firsts = |me: &mut Self, firsts: Option<Vec<Token>>, m: &Meaning, sym: Option<Sym>| match firsts {
                    Some(ts) => {
                        let mut out: Vec<Meaning> = Vec::new();
                        for t in ts {
                            let m = me.meaning_of(t);
                            if !out.contains(&m) {
                                out.push(m);
                            }
                        }
                        out
                    }
                    None => members(m, sym, me),
                };
                let (texts_a, texts_b) = (firsts_a.is_some(), firsts_b.is_some());
                let texts = texts_a || texts_b;
                let (xs, ys) = (firsts(self, firsts_a, &ma, sa), firsts(self, firsts_b, &mb, sb));
                if texts || xs.len() > 1 || ys.len() > 1 {
                    let pair = |x: &Meaning, y: &Meaning, me: &Self| me.ifx_pair(x, y);
                    let answers: Option<Vec<bool>> =
                        xs.iter().flat_map(|x| ys.iter().map(move |y| (x, y))).map(|(x, y)| pair(x, y, self)).collect();
                    if let Some(answer) = answers.and_then(|a| alike(a.into_iter())) {
                        return Some(answer);
                    }
                    // Texts that each decide it, some one way and some the
                    // other: a path per answer.
                    let decides = |xs: &[Meaning], ys: &[Meaning], me: &Self| {
                        xs.iter().all(|x| {
                            ys.iter()
                                .map(|y| pair(x, y, me))
                                .collect::<Option<Vec<bool>>>()
                                .and_then(|a| alike(a.into_iter()))
                                .is_some()
                        })
                    };
                    let parts = [(texts_a, a, decides(&xs, &ys, self)), (texts_b, b, decides(&ys, &xs, self))];
                    return parts.into_iter().find(|p| p.0 && p.2).and_then(|(_, t, _)| self.split_answer(t));
                }
                if font_open || char_open {
                    None
                } else if let (Meaning::Primitive(p), true) = (&ma, ma == mb)
                    && *p != Primitive::DontExpand
                    && primitive_name(self.out.plugins.engine, *p).is_none()
                {
                    // Primitives satex models alike are still different
                    // primitives (tex.web § 507 compares `chr` codes).
                    let p = *p;
                    let engine = self.out.plugins.engine;
                    let original = |m: &mut Self, t: Token| {
                        t.cs()
                            .or_else(|| m.active_cs(t))
                            .map(|sym| m.env.identity(sym))
                            .filter(|&sym| is_primitive_named(engine, m.name(sym), p))
                    };
                    match (original(self, a), original(self, b)) {
                        (Some(x), Some(y)) => Some(x == y),
                        _ => Some(true),
                    }
                } else if matches!((&ma, &mb), (Meaning::Char(..), Meaning::Char(..))) {
                    // the typed digits above say more than the pair does
                    Some(ma == mb)
                } else {
                    self.ifx_pair(&ma, &mb)
                }
            }
            Cond::Defined => {
                let t = self.next_token()?;
                let sym = t.cs().or_else(|| self.active_cs(t));
                operands.extend(sym);
                if sym == Some(self.unknown) {
                    return None;
                }
                // A name `\csname` built from unknown text is defined while
                // the meaning it gave the name holds: `\relax` where it can
                // spell no defined name (tex.web § 372), or one assigned since.
                if let Some(sym) = sym.filter(|&s| self.is_unknown_name(s)) {
                    let built = self.name(sym).contains(crate::analysis::machine::is_gap);
                    return self.env.slot(sym).filter(|b| built && b.may.is_none()).and_then(|b| match b.meaning {
                        Meaning::Unknown | Meaning::Undefined => None,
                        _ => Some(true),
                    });
                }
                self.decide_defined(sym?, t.span)
            }
            Cond::Csname => {
                let at = self.peek().map(|t| t.span).unwrap_or_default();
                let (name, _, _, spelled) = self.scan_csname_at(at, true);
                // One of several names that all agree.
                if let Some(names) = spelled {
                    names.iter().for_each(|n| crate::analysis::observe::tested(self, n, at));
                    operands.extend(names.iter().map(|n| self.intern(n)));
                    return self.spelled_defined(&names);
                }
                let name = name.ok()?;
                crate::analysis::observe::tested(self, &name, at);
                let sym = self.intern(&name);
                operands.push(sym);
                let defined = self.decide_defined(sym, at);
                self.note_named(sym);
                defined
            }
            Cond::Chars | Cond::Catcodes => {
                // Operands that may be several tokens are decided pair by
                // pair: true when all agree, false when none can.
                let (a, ta) = self.if_operand()?;
                let (b, tb) = self.if_operand()?;
                let by_code = cond == Cond::Chars;
                let flat = |x: &[super::Pairs]| x.iter().flatten().copied().collect::<super::Pairs>();
                let (fa, fb) = (flat(&a), flat(&b));
                let digit = |t: Option<Token>, other: &[(u32, u8)], m: &Self| match other {
                    [(c, 12)] => m.digit_narrowing(t?, char::from_u32(*c)?),
                    _ => None,
                };
                self.narrowing = digit(ta, &fb, self).or_else(|| digit(tb, &fa, self));
                if fa.contains(&UNKNOWN_OPERAND) || fb.contains(&UNKNOWN_OPERAND) {
                    return None;
                }
                if let Some(answer) = crate::analysis::machine::decide(&fa, &fb, by_code) {
                    return Some(answer);
                }
                // Texts that each decide it, some one way and some the
                // other: a path per answer.
                let decides = |xs: &[super::Pairs], ys: &[(u32, u8)]| {
                    xs.iter().all(|x| crate::analysis::machine::decide(x, ys, by_code).is_some())
                };
                let parts = [(ta, decides(&a, &fb)), (tb, decides(&b, &fa))];
                parts.into_iter().find_map(|(t, d)| t.filter(|_| d)).and_then(|t| self.split_answer(t))
            }
            Cond::Case => None,
        }
    }

    /// Whether `sym` is defined, for `\ifdefined` and `\ifcsname`: a name
    /// a join left one of several meanings is defined when every one of
    /// them is, undefined when none is; where that differs, a path each
    /// with the name narrowed to its answer; `None` where no path may part.
    pub(super) fn decide_defined(&mut self, sym: Sym, span: Span) -> Option<bool> {
        let defined = self.defined_unsplit(sym);
        if defined.is_none() && self.env.slot(sym).is_some_and(|b| b.may.is_some()) && !self.may_be_defined(sym) {
            let split = self.split_meaning_by(sym, span, |_, m| Some(!matches!(m, Meaning::Undefined)));
            return split.then(|| self.env.is_defined(sym));
        }
        defined
    }

    /// Whether every one of `names` is defined, or none is: `None` where they
    /// differ or one is open.
    pub(super) fn spelled_defined(&mut self, names: &[String]) -> Option<bool> {
        let each: Option<Vec<bool>> = names
            .iter()
            .map(|n| {
                let sym = self.intern(n);
                self.defined_unsplit(sym)
            })
            .collect();
        alike(each?.into_iter())
    }

    /// [`Env::defined`](crate::engine::env::Env::defined), `None` too where a family write may have
    /// defined `sym`: no path parts.
    pub(crate) fn defined_unsplit(&self, sym: Sym) -> Option<bool> {
        self.env.defined(sym).filter(|defined| *defined || !self.may_be_defined(sym))
    }

    /// The meaning `\ifx` compares: tex.web § 358 reads a token behind a
    /// `\noexpand` marker as `relax` with `no_expand_flag` when it is
    /// expandable, a meaning no other token has.
    pub(crate) fn ifx_meaning(&mut self, token: Token) -> Meaning {
        let meaning = match self.meaning_of(token) {
            Meaning::Macro(m) => match self.settled(&m.replacement_text) {
                std::borrow::Cow::Owned(text) => Meaning::Macro(Rc::new(crate::engine::tex::MacroDef {
                    replacement_text: text.into(),
                    ..(*m).clone()
                })),
                std::borrow::Cow::Borrowed(_) => Meaning::Macro(m),
            },
            meaning => meaning,
        };
        if self.read_noexpanded(token) && self.relax_when_noexpanded(&meaning) {
            return Meaning::Primitive(Primitive::DontExpand);
        }
        meaning
    }

    /// Notes what an `\ifx` of two tokens reads of their meanings ([`Env::note_read`]), and whether
    /// just one is a macro: then only that is read, not its text.
    pub(crate) fn note_compared(&mut self, tokens: [Token; 2], meanings: [&Meaning; 2]) {
        use crate::engine::env::ReadKind;
        let one_macro = meanings[0].as_macro().is_some() != meanings[1].as_macro().is_some();
        let kind = if one_macro { ReadKind::Shape } else { ReadKind::Meaning };
        for t in tokens {
            if let Some(sym) = t.cs().or_else(|| self.active_cs(t)) {
                self.env.note_read(sym, kind);
            }
        }
    }

    pub(crate) fn meaning_of(&mut self, token: Token) -> Meaning {
        // typed digits narrowed to one number are that digit
        let settled = match self.settled(&[token])[..] {
            [one] => one,
            _ => token,
        };
        match settled.tok {
            Tok::Cs(sym) => self.env.meaning(sym),
            Tok::Chr(c, Catcode::Active) => {
                let sym = self.active_sym(c);
                self.env.meaning(sym)
            }
            Tok::Chr(c, cat) => Meaning::Char(c, cat),
            Tok::Param(_) => Meaning::Unknown,
        }
    }

    /// tex.web § 503: the relation is read with `get_x_token`, so
    /// `\ifnum\ifcase1 \or1 \fi>0` reaches the `>` past the `\fi`. A missing
    /// one is `=`, or an error where the operand before it is `known`: unfollowed text there may
    /// have held it. Here it may be any of the three, so the test stays undecided.
    pub(super) fn scan_relation(&mut self, by: Sym, known: bool) -> Option<char> {
        let Some(token) = self.next_non_blank_x_token() else { return Some('=') };
        // of the conditional on trial alone: one inside a macro reads the macro's text
        if self.probe.as_ref().is_some_and(|w| w.sym == by) {
            self.probe_scans(token, crate::analysis::probe::RELATION);
        }
        if let Tok::Chr(c @ ('<' | '=' | '>'), Catcode::Other) = token.tok {
            return Some(c);
        }
        self.unread(token);
        if token
            .cs()
            .or_else(|| self.active_cs(token))
            .is_some_and(|sym| self.is_unknown_marker(sym) || self.may_expand(sym))
        {
            return None;
        }
        if known && !self.scan_undecided && !self.is_unknown(token) {
            let text = format!("Missing = inserted for \\{}", self.name(self.env.identity(by)));
            // of the kind of e-TeX's "Missing ) inserted"
            self.diagnose(Severity::Warning, "missing-paren", self.read_at, text);
        }
        Some('=')
    }

    /// ⟨number⟩ (tex.web § 440); see [`crate::engine::scan`].
    pub fn scan_number(&mut self) -> Option<i64> {
        if let Some(n) = self.fast_number() {
            (self.amb, self.amb_base, self.abs, self.abs_from) = (None, None, None, None);
            (self.abs_spell, self.abs_exact, self.abs_parts, self.abs_odd) = (None, None, None, None);
            self.abs_whole = false;
            return Some(n);
        }
        self.scanning_value(Self::scan_int)
    }

    /// A box register's number (tex.web § 1079).
    pub(crate) fn scan_box_number(&mut self) -> Option<i64> {
        self.scratch.box_number = true;
        let n = self.scan_named(Names::Register, self.read_at);
        self.scratch.box_number = false;
        n
    }

    /// Run a value scan; a condition it could not decide leaves the value
    /// unknown (see [`Machine::scanning`]).
    pub(crate) fn scanning_value<T>(&mut self, scan: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let outer = std::mem::take(&mut self.scan_undecided);
        let outer_left = std::mem::take(&mut self.scratch.scan_left);
        if self.scanning == 0 {
            self.scratch.scan_skipped = 0;
        }
        self.scanning += 1;
        let value = scan(self);
        self.scanning -= 1;
        let (undecided, left) = (self.scan_undecided, std::mem::replace(&mut self.scratch.scan_left, outer_left));
        // The enclosing scan learns of it; past the outermost, the value said it.
        self.scan_undecided = (outer || undecided) && self.scanning > 0;
        if undecided {
            // What a register read under an undecided condition held is
            // not the only thing the value may be.
            self.clear_abs();
            if left {
                self.unread_unknown(self.position_span());
            }
            None
        } else {
            value
        }
    }

    /// ⟨glue⟩ or ⟨muglue⟩ (tex.web § 461); see [`crate::engine::scan`].
    pub fn scan_glue(&mut self, mu: bool) -> Option<Glue> {
        self.scan_glue_hull(mu).glue()
    }

    /// ⟨glue⟩ as one interval per component, any where not followed.
    pub fn scan_glue_hull(&mut self, mu: bool) -> crate::engine::value::GlueHull {
        self.scanning_value(|m| m.scan_glue_spec(mu)).unwrap_or_else(crate::engine::value::GlueHull::full)
    }

    /// ⟨dimen⟩ in scaled points (tex.web § 448); see [`crate::engine::scan`].
    pub fn scan_dimen(&mut self) -> Option<i64> {
        self.scanning_value(Self::scan_dimension)
    }

    /// tex.web § 1243 (`alter_aux`): `\spacefactor` and `\prevdepth` may be
    /// set only where their list is.  In another mode the engine reports an
    /// illegal case and scans nothing, so the `=⟨value⟩` is left in the
    /// input and becomes material.  `false` says the assignment does not
    /// happen and its operand is not read.
    pub(super) fn owner_is_here(&mut self, named: Sym, span: Span) -> bool {
        let Some(Owned::List { modes, .. }) = crate::engine::builtins::owned(self.name(named)) else {
            return true;
        };
        match self.mode.test(modes) {
            Some(true) => true,
            Some(false) => {
                let name = self.name(named).to_string();
                let modes = modes.names().join(" or ");
                self.diagnose(
                    Severity::Warning,
                    "wrong-mode",
                    span,
                    format!("\\{name} can only be set in {modes} mode. This assignment does nothing"),
                );
                false
            }
            // Unknown mode: the engine may have taken the value or left it to
            // start a paragraph. Read the operand to stay in step and widen the
            // mode. Reads go through [`Machine::owned_value`], unknown meanwhile.
            None => {
                let modes = self.mode.without(modes).names().join(" or ");
                let text = format!("You can't use `\\{}' in {modes} mode", self.name(named));
                self.possible_tex_error(&text, span);
                self.widen_mode(true);
                true
            }
        }
    }

    /// What a quantity the list or page builder owns reads as, which is not
    /// what was assigned. `None` leaves it unknown.
    pub(super) fn owned_value(&mut self, owned: Owned, named: Sym) -> Option<Value> {
        use crate::engine::mode::Modes;
        match owned {
            Owned::List { modes, .. } => match self.mode.test(modes) {
                // tex.web § 418: "Improper \spacefactor" and "Improper
                // \prevdepth" read as zero, and as an integer under `\the`.
                Some(false) => {
                    let (message, span) = (format!("Improper \\{}", self.name(named)), self.read_at);
                    self.diagnose(Severity::Warning, "wrong-mode", span, message);
                    Some(Value::Int(0))
                }
                // The horizontal list carries its own space factor as it
                // sets characters.
                Some(true) if modes == Modes::ANY_HORIZONTAL => {
                    self.natural.and_then(|n| n.space_factor).map(Value::Int)
                }
                // `\prevdepth`: the list's own, as its last box set it (tex.web § 679), else as
                // held under the parameter's own name, which `ignore_depth` makes fresh per list
                Some(true) => match self.natural.map(|n| n.prev_depth) {
                    Some(Some(d)) => Some(d.value()),
                    Some(None) => Some(Value::Dimen(crate::engine::builtins::IGNORE_DEPTH)),
                    None => Some(self.env.value(named)),
                },
                // `read_at`: whose code asks, not whose file is being read
                None => {
                    let text = format!("Improper \\{}", self.name(named));
                    self.possible_tex_error(&text, self.read_at);
                    None
                }
            },
            // tex.web § 986: while the page is empty the page builder has
            // not frozen its dimensions, so the read is the empty page's
            // whatever was assigned.
            // Inserts alone freeze it too (§ 1008).
            Owned::PageSoFar { empty }
                if self.page_empty()
                    && !self.output_active()
                    && matches!(self.fixed_engine_int("page.inserts"), Some(0 | 2)) =>
            {
                self.scratch.page_asked = Some(self.position_span());
                Some(Value::Dimen(empty))
            }
            // § 987: then the goal is `\vsize`, less what inserts took
            // (§ 1009), and the total no more than what reached the list
            // since the last page.
            Owned::PageSoFar { .. } => {
                // §§ 421, 1245: an assignment reads back until the page
                // builder moves material (§ 1004).
                // Inserts since may have lowered an assigned goal ([`Machine::page_goal`]).
                let goal = self.name(named) == "pagegoal" && !self.output_active();
                if let Some(v) = self.page_assigned(named).filter(|v| !goal && !matches!(v, Value::Int(_))) {
                    return (v != Value::Unknown).then_some(v);
                }
                self.scratch.page_asked = Some(self.position_span());
                // § 421: an output routine reads the page that fired it.
                if self.output_active() {
                    let sym = self.engine_sym(&format!("page.out.{}", self.name(named)));
                    return self.env.get(sym).map(|b| b.value.clone()).filter(|v| *v != Value::Unknown);
                }
                if self.page_empty() {
                    return None;
                }
                self.page_dimension(named)
            }
        }
    }

    /// tex.web §§ 987, 1004: the page builder's dimension `named` of a page that holds something.
    pub(crate) fn page_dimension(&mut self, named: Sym) -> Option<Value> {
        use crate::engine::mode::Dim;
        match self.name(named) {
            "pagegoal" => {
                let goal = self.page_goal();
                // Not surely frozen: it may still be the empty page's.
                let built = self.fixed_engine_int("page.built") == Some(1);
                let goal = if built { goal } else { goal.join(Dim::exact(crate::engine::value::MAX_DIMEN)) };
                (!goal.is_any()).then(|| goal.value())
            }
            // The length moved to the page (§§ 1003-1004): without
            // the last depth, the glue the page discarded and the
            // glue and kerns that wait; with the `\topskip` glue
            // (§ 1001), unless its first box was not followed.
            "pagetotal" => {
                let l = self.page_length();
                // Paths that disagree on what waits: no more than the length.
                let l = self.page_wait().map_or(Dim::exact(0).join(l), |w| w.unwrap_or(l));
                // Past its goal TeX may have broken the page at any place before (§ 1005), and what a break leaves
                // behind it is no more than all of it.
                let goal = self.page_goal();
                let goal = if goal.lo > 0 { goal.lo } else { goal.hi };
                let l = if l.hi > goal { l.join(Dim::exact(0)) } else { l };
                let first = self.natural.is_some_and(|n| n.first.is_held());
                let top = if first { 0 } else { self.glue_parameter("topskip")?.width.max(0) };
                (!l.is_any()).then(|| l.extended_by(Dim::range(0, top)).value())
            }
            // § 1004: the glue on the page, as assumed no more than the page is high.
            "pagedepth" => None,
            _ if self.assumes("assume_forced_page_breaks", |a| a.assume_forced_page_breaks) => {
                self.page_goal().known().filter(|v| *v > 0).map(|v| Dim::range(0, v).value())
            }
            _ => None,
        }
    }

    /// A read of an abstract number leaves its interval, and the exact values a join left it
    /// (the set lift), to the test that reads it.
    pub(super) fn read_abstract(&mut self, value: Value) -> Option<Value> {
        if !matches!(value, Value::Num { .. } | Value::OneOf(_)) {
            return Some(value);
        }
        self.abs = value.num().map(|(_, n)| n);
        self.abs_exact = value.exact_ints();
        self.abs_parts = value.member_nums().filter(|_| self.abs_exact.is_none());
        self.abs_from = None;
        self.abs_lin = value.form().zip(self.abs).map(|(l, n)| (n, l));
        Some(Value::Unknown)
    }

    pub(crate) fn internal_quantity(&mut self, sym: Sym, span: Span) -> Option<Value> {
        // A quantity that scans a quantity (`\numexpr` in `\numexpr`) nests on
        // the Rust stack without a step: past the bound of nested steps its
        // value is unknown.
        if self.nested_out(self.quantity_depth) {
            return Some(Value::Unknown);
        }
        self.amb = None;
        self.quantity_depth += 1;
        let value = self.internal_quantity_read(sym, span);
        self.quantity_depth -= 1;
        // Only a count register or integer parameter read as such is the expression its
        // read left: any other quantity only used one on its way.
        // (Looked at without a read: the expression's reads must stay the last ones.)
        if self.amb.is_some()
            && !self.env.peek(sym.0).is_some_and(|b| match &b.meaning {
                Meaning::Register(RegKind::Count, _) => true,
                meaning => {
                    matches!(meaning.prim(), Some(Primitive::IntegerParameter | Primitive::Register(RegKind::Count)))
                }
            })
        {
            self.amb = None;
        }
        value
    }

    pub(super) fn internal_quantity_read(&mut self, sym: Sym, span: Span) -> Option<Value> {
        if let Some(p) = self.env.meaning(sym).prim()
            && Machine::extra_level(p).is_some()
        {
            // A quantity known by its bound leaves the bound to the scan,
            // as a register in an interval does.
            return match self.extra_quantity(p, sym) {
                Some(value @ Value::Num { .. }) => {
                    self.abs = value.num().map(|(_, n)| n);
                    self.abs_exact = None;
                    let own = matches!(p, Primitive::Special(crate::engine::builtins::Special::BoxDimen));
                    self.abs_from = self.abs_from.take().filter(|_| own);
                    Some(Value::Unknown)
                }
                // An operand's bound is not the quantity's.
                value => {
                    (self.abs, self.abs_exact, self.abs_from) = (None, None, None);
                    value
                }
            };
        }
        // tex.web §§ 418, 986: a quantity the current list or the page
        // builder owns does not read back what was assigned to it.
        if matches!(self.env.meaning(sym).prim(), Some(Primitive::IntegerParameter | Primitive::DimenParameter)) {
            let named = self.env.identity(sym);
            // tex.web § 422: a `\write` text expands in no mode, where the count is zero.
            if self.mode == crate::engine::mode::Modes::NONE && self.name(named) == "prevgraf" {
                return Some(Value::Int(0));
            }
            if let Some(owned) = crate::engine::builtins::owned(self.name(named)) {
                return self.owned_value(owned, named).and_then(|v| self.read_abstract(v));
            }
            self.note_clock(named, span);
        }
        match self.env.meaning(sym).prim() {
            // An expression of unknown value leaves its interval, and the exact values a join left it
            // (the set lift), to the test.
            Some(Primitive::Expr(kind)) => {
                let value = self.scan_expr(kind, span);
                let from = self.abs_from.take();
                let read = self.read_abstract(value);
                self.abs_from = from.filter(|_| self.abs.is_some());
                read
            }
            Some(Primitive::Mode(crate::engine::builtins::ModeCmd::MathStyle(code))) => Some(Value::Int(code.into())),
            // `\the\catcode⟨number⟩` is the category code in force (The TeXbook,
            // ch. 24). expl3 saves and restores its catcodes with it.
            Some(Primitive::CatcodeAssign) => {
                let code = self.scan_named(Names::Char, span)?;
                let character = crate::engine::tex::char_of(code)?;
                let cats = self.catcodes.cats(character);
                let sets = self.env.sets;
                let value = (0..16).filter(|k| cats & 1 << k != 0).map(Value::Int).reduce(|a, b| a.join(&b, sets));
                self.read_abstract(value.unwrap_or(Value::Unknown))
            }
            Some(Primitive::CharCode(table)) => {
                let code = self.scan_named(Names::Char, span)?;
                let character = crate::engine::tex::char_of(code)?;
                let engine = self.out.plugins.engine;
                let value = self.code_value(table, character);
                let Some(value) = value.as_int() else {
                    // Read as stored where every member is.
                    let stored = value.num().is_some_and(|(_, n)| match table {
                        CodeTable::Math => !engine.has_unicode_math() && n.hi <= MATH_CODE_MAX,
                        CodeTable::Delimiter => n.hi < crate::engine::commands::UDEL_FLAG,
                        _ => true,
                    });
                    return self.read_abstract(if stored { value } else { Value::Unknown });
                };
                // XeTeX and LuaTeX keep one packed math code per character.
                if table == CodeTable::Math && engine.has_unicode_math() {
                    return Some(Value::Int(crate::engine::builtins::read_math_code(value, engine)));
                }
                if table == CodeTable::Delimiter && engine.has_luatex() && value >= crate::engine::commands::UDEL_FLAG {
                    return Some(Value::Int(crate::engine::commands::small_delimiter(value)));
                }
                // "Extended mathchar used as mathchar", and its delimiter
                // counterpart, read as 0.
                let extended = match table {
                    CodeTable::Math => value > MATH_CODE_MAX,
                    CodeTable::Delimiter => value >= crate::engine::commands::UDEL_FLAG,
                    _ => false,
                };
                Some(Value::Int(if extended { 0 } else { value }))
            }
            Some(Primitive::Register(kind)) => {
                let index = self.scan_named(Names::Register, span);
                self.clear_abs();
                self.abs_from = None;
                self.amb = None;
                // An unpinned number names any register. It reads whatever any may hold.
                let Some(sym) = index.map(|n| self.register_sym(kind, n)) else {
                    return Some(self.any_register_value(kind));
                };
                self.reference(sym, span);
                // tex.web § 232: every register starts at zero, so one that
                // was never assigned reads as zero and not as an unknown.
                match self.env.get(sym) {
                    Some(_) => Some(self.register_value(sym, kind)),
                    None => Some(self.unseen_register(kind, sym)),
                }
            }
            // A parameter reads as its value, as `\ifnum\pdfoutput>0` asks, and so does `\catcodetable`.
            Some(
                p @ (Primitive::IntegerParameter
                | Primitive::DimenParameter
                | Primitive::Lua(crate::engine::builtins::LuaOp::SelectCatcodes)),
            ) => {
                let sym = self.env.identity(sym);
                let kind = if p == Primitive::DimenParameter { RegKind::Dimen } else { RegKind::Count };
                Some(self.register_value(sym, kind))
            }
            _ => match self.env.meaning(sym) {
                Meaning::Register(kind, _) => {
                    self.reference(sym, span);
                    let storage = self.storage(sym);
                    if storage != sym {
                        self.reference(storage, span);
                    }
                    match self.env.get(storage) {
                        Some(_) => Some(self.register_value(storage, kind)),
                        None => Some(self.unseen_register(kind, storage)),
                    }
                }
                _ => None,
            },
        }
    }
}
