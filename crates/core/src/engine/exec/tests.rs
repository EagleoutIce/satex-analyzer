//! Evaluating tests and scanning values and internal quantities.

use super::*;
use crate::code::Code;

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
            // tex.web § 505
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
            // tex.web § 501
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
            Cond::Num | Cond::Odd | Cond::AbsNum => {
                self.abs_from = None;
                self.abs_odd = None;
                let named = |m: &Self, last: bool| (cond == Cond::Num).then(|| m.named_side_ahead(last)).flatten();
                let left = named(self, false);
                self.env.testing.set(left.map(|(s, _)| s.0));
                let a = self.scan_number();
                self.env.testing.set(None);
                let scanned = |m: &mut Self, n: Option<i64>| {
                    n.filter(|_| cond == Cond::Num).and_then(|n| m.scanned_kept(RegKind::Count, &Value::Int(n)))
                };
                let kept_a = scanned(self, a);
                let odd = self.abs_odd.take();
                let xs = a.map(Num::exact).or_else(|| self.abs.take());
                let form = self.scanned_form(a, xs);
                let from = self.abs_from.take();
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
                // tex.web § 507
                let (a, firsts_a) = self.ifx_operand()?;
                let ma = self.untracked(|m| m.ifx_meaning(a));
                let (b, firsts_b) = self.ifx_operand()?;
                let mb = self.untracked(|m| m.ifx_meaning(b));
                if a.tok == b.tok
                    && firsts_a.is_none()
                    && firsts_b.is_none()
                    && matches!(ma, Meaning::Primitive(Primitive::DontExpand))
                        == matches!(mb, Meaning::Primitive(Primitive::DontExpand))
                    && a.cs().or_else(|| self.active_cs(a)).is_some_and(|s| !self.is_unknown_marker(s))
                {
                    return Some(true);
                }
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
                let typed_differ = |t: Token, m: &Meaning, me: &Self| -> bool {
                    let Some((sym, num)) = t.cs().and_then(|sym| Some((sym, me.typed_digits_of(sym)?))) else {
                        return false;
                    };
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
                if char_open {
                    let typed = |t: Token, m: &Meaning| Some((t.cs()?, self.typed_digits_of(t.cs()?)?, m.clone()));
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
                let members = |m: &Meaning, sym: Option<Sym>, me: &Self| -> Vec<Meaning> {
                    match (m, sym.and_then(|s| me.env.slot(s)?.may.clone().or_else(|| me.typed_meanings(s)))) {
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
                        (Meaning::Undefined, None) if sym.is_some_and(|s| me.may_be_defined(s)) => {
                            let b = me.wild_binding(sym.expect("a name"));
                            let mut all = vec![Meaning::Undefined];
                            all.extend(b.may.as_deref().map_or(vec![b.meaning.clone()], <[Meaning]>::to_vec));
                            all
                        }
                        _ => vec![m.clone()],
                    }
                };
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
                    // tex.web § 507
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
                // tex.web § 372
                if let Some(sym) = sym.filter(|&s| self.is_unknown_name(s)) {
                    let built = self.name(sym).contains(crate::analysis::machine::is_gap);
                    return self.env.slot(sym).filter(|b| built && b.may.is_none()).and_then(|b| match b.meaning {
                        Meaning::Unknown | Meaning::Undefined => None,
                        _ => Some(true),
                    });
                }
                self.note_name_test(sym?);
                self.decide_defined(sym?, t.span)
            }
            Cond::Csname => {
                let at = self.peek().map(|t| t.span).unwrap_or_default();
                let (name, _, files, spelled) = self.scan_csname_at(at, true);
                if let Some(names) = spelled {
                    names.iter().for_each(|n| crate::analysis::observe::tested(self, n, at));
                    operands.extend(names.iter().map(|n| self.intern(n)));
                    return self.spelled_defined(&names);
                }
                let name = name.ok()?;
                crate::analysis::observe::tested(self, &name, at);
                let sym = self.intern(&name);
                operands.push(sym);
                self.note_built(sym, &files);
                self.note_name_test(sym);
                let defined = self.decide_defined(sym, at);
                self.note_named(sym);
                defined
            }
            Cond::Chars | Cond::Catcodes => {
                let (a, ta) = self.if_operand()?;
                let (b, tb) = self.if_operand()?;
                self.note_label_test(ta.iter().chain(&tb));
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
                let decides = |xs: &[super::Pairs], ys: &[(u32, u8)]| {
                    xs.iter().all(|x| crate::analysis::machine::decide(x, ys, by_code).is_some())
                };
                let parts = [(ta, decides(&a, &fb)), (tb, decides(&b, &fa))];
                parts.into_iter().find_map(|(t, d)| t.filter(|_| d)).and_then(|t| self.split_answer(t))
            }
            Cond::Case => None,
        }
    }

    pub(super) fn decide_defined(&mut self, sym: Sym, span: Span) -> Option<bool> {
        let defined = self.defined_unsplit(sym);
        if defined.is_none() && self.env.slot(sym).is_some_and(|b| b.may.is_some()) && !self.may_be_defined(sym) {
            let split = self.split_meaning_by(sym, span, |_, m| Some(!matches!(m, Meaning::Undefined)));
            return split.then(|| self.env.is_defined(sym));
        }
        defined
    }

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

    pub(crate) fn defined_unsplit(&self, sym: Sym) -> Option<bool> {
        self.env.defined(sym).filter(|defined| *defined || !self.may_be_defined(sym))
    }

    /// tex.web § 358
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

    pub(crate) fn note_compared(&mut self, tokens: [Token; 2], meanings: [&Meaning; 2]) {
        use crate::engine::env::ReadKind;
        let one_macro = meanings[0].as_macro().is_some() != meanings[1].as_macro().is_some();
        let kind = if one_macro { ReadKind::Shape } else { ReadKind::Meaning };
        // Two macros differ by their text, a macro and anything else by what they are.
        if let [Some(a), Some(b)] = meanings.map(Meaning::as_macro) {
            if let Some(watch) = &mut self.probe {
                watch.compared_texts([&a.replacement_text, &b.replacement_text]);
            }
            self.note_label_test(a.replacement_text.iter().chain(b.replacement_text.iter()));
        } else if one_macro {
            tokens.iter().filter_map(|t| t.cs()).for_each(|sym| self.note_name_test(sym));
        }
        for t in tokens {
            if let Some(sym) = t.cs().or_else(|| self.active_cs(t)) {
                self.env.note_read(sym, kind);
            }
        }
    }

    pub(crate) fn meaning_of(&mut self, token: Token) -> Meaning {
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

    /// tex.web § 503
    pub(super) fn scan_relation(&mut self, by: Sym, known: bool) -> Option<char> {
        let Some(token) = self.next_non_blank_x_token() else { return Some('=') };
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
            self.diagnose(Code::MissingParen, self.read_at, text);
        }
        Some('=')
    }

    /// tex.web § 440
    pub fn scan_number(&mut self) -> Option<i64> {
        if let Some(n) = self.fast_number() {
            (self.amb, self.amb_base, self.abs, self.abs_from) = (None, None, None, None);
            (self.abs_spell, self.abs_exact, self.abs_parts, self.abs_odd) = (None, None, None, None);
            self.abs_whole = false;
            return Some(n);
        }
        self.scanning_value(Self::scan_int)
    }

    pub(crate) fn scan_box_number(&mut self) -> Option<i64> {
        self.scratch.box_number = true;
        let n = self.scan_named(Names::Register, self.read_at);
        self.scratch.box_number = false;
        n
    }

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
        self.scan_undecided = (outer || undecided) && self.scanning > 0;
        if undecided {
            self.clear_abs();
            if left {
                self.unread_unknown(self.position_span());
            }
            None
        } else {
            value
        }
    }

    /// tex.web § 461
    pub fn scan_glue(&mut self, mu: bool) -> Option<Glue> {
        self.scan_glue_hull(mu).glue()
    }

    pub fn scan_glue_hull(&mut self, mu: bool) -> crate::engine::value::GlueHull {
        self.scanning_value(|m| m.scan_glue_spec(mu)).unwrap_or_else(crate::engine::value::GlueHull::full)
    }

    /// tex.web § 448
    pub fn scan_dimen(&mut self) -> Option<i64> {
        self.scanning_value(Self::scan_dimension)
    }

    /// tex.web § 1243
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
                    Code::WrongMode,
                    span,
                    format!("\\{name} can only be set in {modes} mode. This assignment does nothing"),
                );
                false
            }
            None => {
                let modes = self.mode.without(modes).names().join(" or ");
                let text = format!("You can't use `\\{}' in {modes} mode", self.name(named));
                self.possible_tex_error(&text, span);
                self.widen_mode(true);
                true
            }
        }
    }

    pub(super) fn owned_value(&mut self, owned: Owned, named: Sym) -> Option<Value> {
        use crate::engine::mode::Modes;
        match owned {
            Owned::List { modes, .. } => match self.mode.test(modes) {
                // tex.web § 418
                Some(false) => {
                    let (message, span) = (format!("Improper \\{}", self.name(named)), self.read_at);
                    self.diagnose(Code::WrongMode, span, message);
                    Some(Value::Int(0))
                }
                Some(true) if modes == Modes::ANY_HORIZONTAL => {
                    self.natural.and_then(|n| n.space_factor).map(Value::Int)
                }
                // tex.web § 679
                Some(true) => match self.natural.map(|n| n.prev_depth) {
                    Some(Some(d)) => Some(d.value()),
                    Some(None) => Some(Value::Dimen(crate::engine::builtins::IGNORE_DEPTH)),
                    None => Some(self.env.value(named)),
                },
                None => {
                    let text = format!("Improper \\{}", self.name(named));
                    self.possible_tex_error(&text, self.read_at);
                    None
                }
            },
            // tex.web § 986, tex.web § 1008
            Owned::PageSoFar { empty }
                if self.page_empty()
                    && !self.output_active()
                    && matches!(self.fixed_engine_int("page.inserts"), Some(0 | 2)) =>
            {
                self.scratch.page_asked = Some(self.position_span());
                Some(Value::Dimen(empty))
            }
            // tex.web § 987, tex.web § 1009
            Owned::PageSoFar { .. } => {
                // tex.web §§ 421, 1245, tex.web § 1004
                let goal = self.name(named) == "pagegoal" && !self.output_active();
                if let Some(v) = self.page_assigned(named).filter(|v| !goal && !matches!(v, Value::Int(_))) {
                    return (v != Value::Unknown).then_some(v);
                }
                self.scratch.page_asked = Some(self.position_span());
                // tex.web § 421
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

    /// tex.web §§ 987, 1004
    pub(crate) fn page_dimension(&mut self, named: Sym) -> Option<Value> {
        use crate::engine::mode::Dim;
        match self.name(named) {
            "pagegoal" => {
                let goal = self.page_goal();
                let built = self.fixed_engine_int("page.built") == Some(1);
                let goal = if built { goal } else { goal.join(Dim::exact(crate::engine::value::MAX_DIMEN)) };
                (!goal.is_any()).then(|| goal.value())
            }
            // tex.web §§ 1003-1004, tex.web § 1001
            "pagetotal" => {
                let (l, first) = self.main_length(*self.natural);
                let waits = self.page_wait();
                let l = match waits {
                    Some(Some(w)) => w,
                    _ => {
                        let l = l.extended_by(self.page_excess());
                        if waits.is_none() { Dim::exact(0).join(l) } else { l }
                    }
                };
                // tex.web § 1005
                let goal = self.page_goal();
                let goal = if goal.lo > 0 { goal.lo } else { goal.hi };
                let l = if l.hi > goal { l.join(Dim::exact(0)) } else { l };
                let top = if first.is_held() { 0 } else { self.glue_parameter("topskip")?.width.max(0) };
                (!l.is_any()).then(|| l.extended_by(Dim::range(0, top)).value())
            }
            // tex.web § 1004
            "pagedepth" => self.page_depth().map(Dim::value),
            _ if self.assumes("assume_forced_page_breaks", |a| a.assume_forced_page_breaks) => {
                self.page_goal().known().filter(|v| *v > 0).map(|v| Dim::range(0, v).value())
            }
            _ => None,
        }
    }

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
        if self.nested_out(self.quantity_depth) {
            return Some(Value::Unknown);
        }
        self.amb = None;
        self.quantity_depth += 1;
        let value = self.internal_quantity_read(sym, span);
        self.quantity_depth -= 1;
        // Looked at with `peek`, since the expression's reads must stay the last ones.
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
            return match self.extra_quantity(p, sym) {
                Some(value @ Value::Num { .. }) => {
                    self.abs = value.num().map(|(_, n)| n);
                    self.abs_exact = None;
                    let own = matches!(p, Primitive::Special(crate::engine::builtins::Special::BoxDimen));
                    self.abs_from = self.abs_from.take().filter(|_| own);
                    Some(Value::Unknown)
                }
                value => {
                    (self.abs, self.abs_exact, self.abs_from) = (None, None, None);
                    value
                }
            };
        }
        // tex.web §§ 418, 986
        if matches!(self.env.meaning(sym).prim(), Some(Primitive::IntegerParameter | Primitive::DimenParameter)) {
            let named = self.env.identity(sym);
            // tex.web § 422
            if self.mode == crate::engine::mode::Modes::NONE && self.name(named) == "prevgraf" {
                return Some(Value::Int(0));
            }
            if let Some(owned) = crate::engine::builtins::owned(self.name(named)) {
                return self.owned_value(owned, named).and_then(|v| self.read_abstract(v));
            }
            self.note_clock(named, span);
        }
        match self.env.meaning(sym).prim() {
            Some(Primitive::Expr(kind)) => {
                let value = self.scan_expr(kind, span);
                let from = self.abs_from.take();
                let read = self.read_abstract(value);
                self.abs_from = from.filter(|_| self.abs.is_some());
                read
            }
            Some(Primitive::Mode(crate::engine::builtins::ModeCmd::MathStyle(code))) => Some(Value::Int(code.into())),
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
                    let stored = value.num().is_some_and(|(_, n)| match table {
                        CodeTable::Math => !engine.has_unicode_math() && n.hi <= MATH_CODE_MAX,
                        CodeTable::Delimiter => n.hi < crate::engine::commands::UDEL_FLAG,
                        _ => true,
                    });
                    return self.read_abstract(if stored { value } else { Value::Unknown });
                };
                if table == CodeTable::Math && engine.has_unicode_math() {
                    return Some(Value::Int(crate::engine::builtins::read_math_code(value, engine)));
                }
                if table == CodeTable::Delimiter && engine.has_luatex() && value >= crate::engine::commands::UDEL_FLAG {
                    return Some(Value::Int(crate::engine::commands::small_delimiter(value)));
                }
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
                let Some(sym) = index.map(|n| self.register_sym(kind, n)) else {
                    return Some(self.any_register_value(kind));
                };
                self.reference(sym, span);
                // tex.web § 232
                match self.env.get(sym) {
                    Some(_) => Some(self.register_value(sym, kind)),
                    None => Some(self.unseen_register(kind, sym)),
                }
            }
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
