//! Conditionals: tests, undecided arms, \else and \fi.

use super::*;
use crate::engine::value::Value;

/// A level that a closer behind a cut ended: 1 while it may be open still.
const MAY_BE_OPEN: &str = "conds.maybe";

impl Machine<'_> {
    /// A conditional is read one token at a time. `pass_text` skips the untaken
    /// arm and `\else`/`\fi` stay in the stream, so a macro delimited by `\fi`
    /// still sees it (tex.web §§ 489-500). An undecided one runs every arm.
    pub(super) fn conditional(&mut self, cond: Cond, by: Sym, span: Span, negate: bool) {
        let now = (self.gaps_raised, self.scratch.approximations);
        let gaps = self.scratch.cond_gaps.entry((self.conds.len(), span)).or_insert(now);
        if *gaps != now {
            *gaps = crate::analysis::machine::UNSURE;
        }
        self.command_level = false;
        let opaque = self.opened(by, cond, span);
        let kind = self.if_type(cond, by, negate);
        let cond = if opaque { Cond::Opaque } else { cond };
        if cond == Cond::Case {
            // tex.web § 498 (`save_cond_ptr`): where this conditional will sit,
            // below any the test itself opens.
            let base = self.conds.len();
            self.testing.push(base);
            self.testing_kind.push(kind);
            self.clear_abs();
            self.abs_from = None;
            // tex.web § 509 reads the number under the conditional: `\currentiflevel` counts it.
            let depth = crate::engine::commands::enter(&crate::engine::commands::TESTING);
            let selector = self.scan_number();
            drop(depth);
            let from = self.abs_from.take();
            // An unknown selector whose interval lies in one case range decides
            // it: all negative (`\else`, as -1 selects it) or one value.
            // Otherwise only the arms in its interval are split.
            let range = selector.map(Num::exact).or_else(|| self.abs.take());
            self.abs_exact = None;
            self.testing_kind.pop();
            self.testing.pop();
            if self.probe_tested(by) {
                return;
            }
            let decided = match &range {
                Some(num) if num.hi < 0 => Some(-1),
                Some(num) if num.lo == num.hi => Some(num.lo),
                // All past the last `\or`: the `\else` (tex.web § 509), as `\@alph` of 27..29.
                Some(num) if num.lo > 0 && self.case_arms(base).is_some_and(|ors| num.lo > ors as i64) => Some(num.lo),
                _ => None,
            };
            return match selector.or(decided) {
                Some(n) => self.case_conditional(n, by, span, base, kind, None),
                None => self.undecided_case(by, span, base, kind, range, from),
            };
        }
        if cond == Cond::IfX {
            self.split_ifx();
        }
        let mut operands = smallvec::smallvec![by];
        // tex.web § 498: the conditional is on the stack while its test is read.
        let base = self.conds.len();
        self.testing.push(base);
        self.testing_kind.push(kind);
        (self.narrowing, self.relating) = (None, None);
        let decided = self.eval_condition(cond, &mut operands);
        let narrowing = self.narrowing.take();
        let relating = self.relating.take();
        self.testing_kind.pop();
        self.testing.pop();
        if self.probe_tested(by) {
            return;
        }
        // The names behind the conditional's own.
        if matches!(cond, Cond::Defined | Cond::Csname | Cond::IfX) {
            operands[1..].iter().for_each(|&sym| self.note_tested(sym));
        }
        // A test read straight from a file depends on what it compares.
        if self.at_top_level() {
            let node = self.force_reference(by, span);
            for sym in operands {
                self.reads_definition_of(node, sym);
            }
        }
        let taken = match (decided, negate) {
            (Some(v), true) => Some(!v),
            (v, _) => v,
        };
        // A conditional left open on request (`satex query controls`) needs only what
        // each arm does. A path per arm multiplies paths through every loop
        // testing it. A mode test splits the modes between its arms.
        let refine = self.mode_parts(cond).map(|(yes, no)| if negate { (no, yes) } else { (yes, no) });
        // What the test teaches each arm of the register it read.
        let narrow: Vec<_> = narrowing.into_iter().chain(relating).map(|n| self.narrowed(n, negate)).collect();
        match taken {
            Some(holds) => self.enter_arm(holds, by, span, base, kind, None),
            None => {
                if opaque {
                    self.select_inside(span);
                }
                let switch = (cond == Cond::Opaque && !opaque).then_some(negate);
                self.undecided(by, span, base, kind, Some((refine, narrow, switch)))
            }
        }
    }

    /// Whether the conditional `by` at `span` is left undecided on request: `satex query controls` asks what it governs,
    /// which only has an answer if both arms run. A test with operands (`\ifnum`) and the constant `\iftrue` are
    /// opened only where the project's text has them: library loops end by theirs.
    pub(crate) fn opened(&self, by: Sym, cond: Cond, span: Span) -> bool {
        if self.building_kernel || self.cfg.opaque_conditionals.is_empty() {
            return false;
        }
        let name = self.name(by);
        let switch = matches!(cond, Cond::True | Cond::False)
            && !crate::engine::builtins::primitive_names(self.out.plugins.engine).contains_key(name);
        (switch || self.project_file(span.file))
            && (self.opens_own(by) && self.is_switch(by)
                || self.cfg.opaque_conditionals.iter().any(|wanted| self.names_switch(wanted, name)))
    }

    /// Whether `wanted` names the switch `name` ([`crate::analysis::facts::switches_named`]), reading only
    /// the definitions made since the last ask.
    fn names_switch(&self, wanted: &str, name: &str) -> bool {
        let defs = &self.out.facts.defs;
        let mut memo = self.opened_names.borrow_mut();
        let (seen, names) = memo.entry(wanted.to_string()).or_default();
        if *seen > defs.len() {
            (*seen, *names) = (0, Vec::new());
        }
        if *seen < defs.len() {
            for (n, _) in crate::analysis::facts::switches_named(&self.out.interner, defs.iter_from(*seen), wanted) {
                if !names.contains(&n) {
                    names.push(n);
                }
            }
            *seen = defs.len();
        }
        names.iter().any(|n| n == name)
    }

    /// Whether `by` is a switch of the project, and those are open: on request, or in an arm of another opened
    /// one, as the switch around governs both arms of the one inside. The kernel's and packages' switches drive
    /// code never meant to run both ways.
    fn opens_own(&self, by: Sym) -> bool {
        self.carried.own_switches.contains(&by)
            && (!self.cds.is_empty()
                || self.cfg.opaque_conditionals.iter().any(|w| w == crate::project::config::EVERY_SWITCH))
    }

    /// Whether a call of `sym`, meaning `m`, is a toggle's test left undecided on request ([`Machine::opened`]).
    pub(crate) fn opened_toggle(&self, sym: Sym, m: &crate::engine::tex::MacroDef) -> bool {
        !self.cfg.opaque_conditionals.is_empty()
            && !self.building_kernel
            && m.is_toggle()
            // By its short name only a toggle the project declared: `\reserved@a` is no toggle `a`.
            && (self.opens_own(sym)
                || self.cfg.opaque_conditionals.iter().any(|w| {
                    w == self.name(sym)
                        || self.carried.own_switches.contains(&sym)
                            && crate::analysis::facts::toggle_named(self.name(sym), w)
                }))
    }

    /// An opened toggle's test: `\t{A}{B}` runs as the undecided conditional `\if… A\else B\fi`.
    pub(crate) fn undecided_toggle(&mut self, sym: Sym, m: &crate::engine::tex::MacroDef, span: Span) {
        let mut arms = self.read_arguments(sym, m);
        let no = arms.pop().unwrap_or_default();
        self.unread_arms(arms.pop().unwrap_or_default(), no, span);
        let base = self.conds.len();
        self.undecided(sym, span, base, None, None);
    }

    /// `\if…\expandafter\@firstoftwo\else\expandafter\@secondoftwo\fi{A}{B}` picks its arm after the `\fi`, where
    /// nothing says what it depends on. Behind an opened test it reads as `\if… A\else B\fi`.
    fn select_inside(&mut self, span: Span) {
        let mut read = Vec::new();
        let mut picks = Vec::new();
        while read.len() < 6 {
            let Some(t) = self.next_token() else { break };
            read.push(t);
            let fits = match (t.cs().map(|s| self.env.meaning(s)), read.len()) {
                (Some(Meaning::Macro(m)), 2 | 5) => m.selects().map(|pick| picks.push((t, m.clone(), pick))).is_some(),
                (Some(Meaning::Primitive(p)), n) => {
                    matches!((p, n), (Primitive::ExpandAfter, 1 | 4) | (Primitive::Else, 3) | (Primitive::Fi, 6))
                }
                _ => false,
            };
            if !fits {
                break;
            }
        }
        match &picks[..] {
            [(t, m, (n, yes)), (_, _, (k, no))] if read.len() == 6 && n == k && t.cs().is_some() => {
                let arguments = self.read_arguments(t.cs().expect("checked"), m);
                let arm = |k: &Option<u8>| {
                    k.and_then(|k| arguments.get(usize::from(k).checked_sub(1)?)).cloned().unwrap_or_default()
                };
                self.unread_arms(arm(yes), arm(no), span);
            }
            _ => self.unread_all(&read),
        }
    }

    /// Puts back `yes\else no\fi`, its closers frozen: no redefinition reaches them.
    fn unread_arms(&mut self, yes: Vec<Token>, no: Vec<Token>, span: Span) {
        let (or, fi) = (self.frozen("else", Primitive::Else, span), self.frozen("fi", Primitive::Fi, span));
        self.push_tokens(yes.into_iter().chain([or]).chain(no).chain([fi]).collect());
    }

    /// What an undecided test teaches each arm, holding and failing, of
    /// the register it read ([`Machine::narrowing`]).
    pub(crate) fn narrowed(&self, narrowing: Narrowing, negate: bool) -> (Sym, Option<Value>, Option<Value>) {
        let (sym, quantity, num, exact, relation, bound) = narrowing;
        // While a join left the register a set of values or intervals,
        // each arm keeps each member's part that still satisfies the
        // test, not just the hull's (the set lift narrows too).
        let members = self.members_of(sym, exact.as_deref(), num);
        let within = |n: &Num| Num::full(true).meet(n) == Some(*n);
        // A scan read a register that may lie past `\maxdimen`: it holds more than what was read. A print is only read.
        let held = (quantity == Quantity::Dimen && within(&num) && self.printed_fraction(sym).is_none())
            .then(|| self.env.slot(sym))
            .flatten()
            .map(|b| b.value.member_nums().unwrap_or_else(|| vec![b.value.num().map_or(Num::full(false), |(_, n)| n)]))
            .filter(|held| !held.iter().all(within));
        let one_of = |parts: Vec<Num>| match parts.len() {
            0 | 1 => parts.first().map(|n| Value::from_num(quantity, *n)),
            _ => Some(Value::OneOf(parts.into_iter().map(|n| Value::from_num(quantity, n)).collect())),
        };
        let arm = |holds: bool| {
            let holds = holds != negate;
            let bound = if holds { bound.0 } else { bound.1 };
            if let Some(members) = &members {
                let kept: Vec<Num> = members.iter().filter_map(|m| m.narrow(relation, bound, holds)).collect();
                if !kept.is_empty() {
                    return one_of(kept);
                }
            }
            let left = num.narrow(relation, bound, holds)?;
            match &held {
                Some(held) => one_of(super::read_as(held, left)),
                None => Some(Value::from_num(quantity, left)),
            }
        };
        (sym, arm(true), arm(false))
    }

    /// Macros one text on every path: one definition, or the same tokens
    /// where all that is unknown is typed digits. Such a token is one number
    /// on a path: copies of it are equal, other unknown text need not be, digits of no known number neither.
    pub(super) fn one_text(&self, p: &Rc<MacroDef>, q: &Rc<MacroDef>) -> bool {
        let one_number = |t: &Token| {
            t.cs().is_none_or(|s| {
                !self.is_unknown_marker(s)
                    || s != self.unknown_digits && self.name(s).starts_with(crate::engine::scan::TYPED_DIGITS)
            })
        };
        Rc::ptr_eq(p, q) || (p == q && p.replacement_text.iter().all(one_number))
    }

    /// tex.web § 507 for one member meaning of each `\ifx` operand:
    /// `None` where unknown text leaves it open.
    pub(crate) fn ifx_pair(&self, x: &Meaning, y: &Meaning) -> Option<bool> {
        match (x, y) {
            (Meaning::Unknown, _) | (_, Meaning::Unknown) => None,
            // tex.web § 507: undefined equals undefined only.
            (Meaning::Undefined, _) | (_, Meaning::Undefined) => Some(x == y),
            (Meaning::Macro(p), Meaning::Macro(q)) => {
                if self.one_text(p, q) {
                    return Some(true);
                }
                if !self.has_unknown(&p.replacement_text) && !self.has_unknown(&q.replacement_text) {
                    return Some(x == y);
                }
                (!self.texts_may_equal(&p.replacement_text, &q.replacement_text)).then_some(false)
            }
            // A macro is never a character or a primitive.
            (Meaning::Macro(_), _) | (_, Meaning::Macro(_)) => Some(false),
            (Meaning::Char(c, k), Meaning::Char(d, l))
                if k == l && crate::engine::tex::may_equal_unknown_char(*c as u32, *d as u32) =>
            {
                None
            }
            // An undecided switch is `\iftrue` or `\iffalse`. Read as neither, a join's arm that holds one was ruled out by
            // a test of another switch, and with it what the arm knew.
            (Meaning::Primitive(Primitive::If(p)), Meaning::Primitive(Primitive::If(q)))
                if [p, q].contains(&&Cond::Opaque)
                    && [p, q].iter().all(|c| matches!(c, Cond::True | Cond::False | Cond::Opaque)) =>
            {
                None
            }
            // Primitives satex models alike (`\kern` and `\mkern`) are told apart by name only.
            (Meaning::Primitive(p), Meaning::Primitive(q)) if p == q && !one_primitive(self.out.plugins.engine, *p) => {
                None
            }
            // An unnumbered register may have any number.
            (Meaning::Register(k, m), Meaning::Register(l, n))
                if k == l && !k.is_constant() && [m, n].contains(&&crate::engine::tex::UNNUMBERED) =>
            {
                None
            }
            _ => Some(x == y),
        }
    }

    /// `tokens` with typed digits a test narrowed to one number spelled
    /// out: that is the text TeX holds there.
    pub(super) fn settled<'a>(&self, tokens: &'a [Token]) -> std::borrow::Cow<'a, [Token]> {
        // Only satex's own names are one-of tokens or typed digits: text without any is settled.
        if !tokens.iter().any(|t| t.cs().is_some_and(|s| self.out.interner.own(s))) {
            return std::borrow::Cow::Borrowed(tokens);
        }
        let one = |t: &Token| -> Option<Vec<Token>> {
            if let crate::analysis::machine::explore::Nested::Open(inner) = self.one_of_nested(*t)
                && let [text] = &inner.texts[..]
            {
                return Some(self.settled(text).into_owned());
            }
            let sym = t.cs()?;
            let place = self.typed_slice(sym).is_none_or(|(_, _, i, j)| j == i + 1);
            let n = self.typed_digits_of(sym).filter(|n| place && n.lo == n.hi)?.lo;
            Some(n.to_string().chars().map(|c| Token::new(Tok::Chr(c, Catcode::Other), t.span)).collect())
        };
        if !tokens.iter().any(|t| one(t).is_some()) {
            return std::borrow::Cow::Borrowed(tokens);
        }
        std::borrow::Cow::Owned(tokens.iter().flat_map(|t| one(t).unwrap_or_else(|| vec![*t])).collect())
    }

    /// Whether two texts may be one: unknown parts stand for any text
    /// they allow.
    pub(super) fn texts_may_equal(&self, p: &[Token], q: &[Token]) -> bool {
        if !self.has_unknown(p) && !self.has_unknown(q) {
            return p.iter().map(|t| t.tok).eq(q.iter().map(|t| t.tok));
        }
        let ((pmin, pmax), (qmin, qmax)) = (self.text_length(p), self.text_length(q));
        !(pmax.is_some_and(|m| m < qmin) || qmax.is_some_and(|m| m < pmin) || self.texts_differ(p, q))
    }

    /// What a test taught the path of `sym`: that it means `meaning`
    /// ([`crate::engine::env::Env::refine`]). The other names of the join the path
    /// came from keep the arms that may mean it.
    pub(crate) fn refine(&mut self, sym: Sym, meaning: Meaning) {
        self.refine_to(sym, &[meaning]);
    }

    /// [`Machine::refine`] to one of `members`.
    pub(crate) fn refine_to(&mut self, sym: Sym, members: &[Meaning]) {
        let keep = self.keep_arms(sym, members);
        self.env.refine_to(sym, members, &keep);
    }

    /// [`Machine::refine_to`], `members` kept as a set even when one
    /// ([`crate::engine::env::Env::refine_may`]).
    pub(crate) fn refine_may(&mut self, sym: Sym, members: &[Meaning]) {
        let keep = self.keep_arms(sym, members);
        self.env.refine_may(sym, members, &keep);
    }

    pub(super) fn keep_arms(&self, sym: Sym, members: &[Meaning]) -> Vec<bool> {
        self.env.arms(sym).iter().map(|arm| members.iter().any(|m| self.may_mean(arm, m))).collect()
    }

    /// What reading `part` of `x+c` teaches `x`.
    pub(super) fn refine_from(&mut self, from: Option<From>, part: Num) {
        if let Some((sym, quantity, c)) = from {
            let d = |v: i64| v.saturating_sub(c);
            self.refine_value(sym, Value::from_num(quantity, Num::range(d(part.lo), d(part.hi))));
        }
    }

    /// [`Machine::refine`] for a register's value. Digits `\the` printed
    /// of a count register not written since teach the register alike, so
    /// what a join paired with it follows ([`Machine::register_digits`]).
    /// `false` where the path already excludes `value` (⊥): it is dead.
    pub(crate) fn refine_value(&mut self, sym: Sym, value: Value) -> bool {
        // An interval meets the one the path holds, which may exclude 0.
        let now = self.env.slot(sym).and_then(|b| Some((b.value.num()?, b.value.form())));
        let value = match (&value, now) {
            // It stays what it was: its form holds on.
            (Value::Num { quantity, num, .. }, Some(((q, n), form))) if q == *quantity => match num.meet(&n) {
                Some(m) => Value::with_form(*quantity, m, form),
                None => return false,
            },
            _ => value,
        };
        let keep: Vec<bool> =
            self.env.arms(sym).iter().map(|arm| arm.as_ref().is_none_or(|b| self.may_be(&b.value, &value))).collect();
        self.env.refine_value(sym, value.clone(), &keep);
        if let Some(&(reg, stamp)) = self.scratch.digits_of_reg.get(&sym)
            && self.env.stamp_of(reg) == stamp
        {
            self.refine_value(reg, value.clone());
        }
        // The whole of a one-place number: what it is, the number is.
        if let Some((whole, 1, 0, 1)) = self.typed_slice(sym) {
            self.refine_value(whole, value);
        }
        true
    }

    /// Whether an arm's binding may mean `to`, as `\ifx` decides: no
    /// binding is undefined.
    pub(super) fn may_mean(&self, arm: &Option<crate::engine::env::Binding>, to: &Meaning) -> bool {
        let Some(arm) = arm else { return !matches!(to, Meaning::Macro(_)) };
        let members = arm.may.as_deref().unwrap_or(std::slice::from_ref(&arm.meaning));
        members.iter().any(|m| self.ifx_pair(m, to) != Some(false))
    }

    /// Whether value `arm` may be `to`.
    pub(super) fn may_be(&self, arm: &Value, to: &Value) -> bool {
        match (arm, to) {
            (Value::OneOf(ms), v) => ms.iter().any(|m| self.may_be(m, v)),
            (v, Value::OneOf(ts)) => ts.iter().any(|t| self.may_be(v, t)),
            (Value::Toks(x), Value::Toks(y)) => self.texts_may_equal(x, y),
            (Value::Int(x), Value::Int(y)) => x == y,
            (Value::Dimen(x), Value::Dimen(y)) => x == y,
            _ => true,
        }
    }

    /// The meanings the first token of typed unknown text `sym` may have,
    /// one per kind of token its class holds (tex.web § 507 compares one
    /// token): `\\ifx` against `\\bgroup` then knows letters are no brace.
    /// `None` for other names, text that may be empty or hold control
    /// sequences, and a class whose tokens have one meaning already.
    pub(crate) fn typed_meanings(&self, sym: Sym) -> Option<Rc<[Meaning]>> {
        use crate::engine::tex::{TextClass as C, UNKNOWN_DIGIT, UNKNOWN_LETTER, UNKNOWN_OTHER};
        let name = self.out.interner.own(sym).then(|| self.name(sym))?;
        let (class, one, cs) = crate::engine::env::Typed::parse_name(name)?;
        if !one || !cs.is_empty() || class.meets(C::CS) || class.one_char().is_some() {
            return None;
        }
        let (letter, other) = match class.hex() {
            true => (crate::engine::tex::UNKNOWN_HEX_LETTER, crate::engine::tex::UNKNOWN_HEX_OTHER),
            false => (UNKNOWN_LETTER, UNKNOWN_OTHER),
        };
        let kinds: [(C, &[Meaning]); 6] = [
            (C::DIGIT, &[Meaning::Char(UNKNOWN_DIGIT, Catcode::Other)]),
            (
                C::SIGN,
                &[
                    Meaning::Char('+', Catcode::Other),
                    Meaning::Char('-', Catcode::Other),
                    Meaning::Char('.', Catcode::Other),
                    Meaning::Char(',', Catcode::Other),
                ],
            ),
            (C::LETTER, &[Meaning::Char(letter, Catcode::Letter)]),
            // Other categories too, active characters among them.
            (C::OTHER, &[Meaning::Char(other, Catcode::Other), Meaning::Unknown]),
            (C::SPACE, &[Meaning::Char(' ', Catcode::Space)]),
            (C::BRACE, &[Meaning::Char('{', Catcode::Begin), Meaning::Char('}', Catcode::End)]),
        ];
        Some(kinds.into_iter().filter(|(k, _)| class.meets(*k)).flat_map(|(_, ms)| ms.iter().cloned()).collect())
    }

    /// The meanings a name may have: its members, or its one meaning.
    /// Read untracked: the test records what of each meaning it reads.
    pub(super) fn ifx_members(&mut self, t: Token) -> Vec<Meaning> {
        let sym = t.cs().or_else(|| self.active_cs(t));
        self.untracked(|m| match sym.and_then(|s| m.env.slot(s)?.may.clone().or_else(|| m.typed_meanings(s))) {
            Some(may) => may.to_vec(),
            None => vec![match (t.tok, sym) {
                (Tok::Chr(c, cat), None) if cat != Catcode::Active => Meaning::Char(c, cat),
                (_, Some(sym)) => m.env.meaning(sym),
                _ => Meaning::Unknown,
            }],
        })
    }

    /// Split `\ifx` on operands with multiple meanings, comparing each separately.
    pub(super) fn split_ifx(&mut self) {
        let Some(a) = self.next_token() else { return };
        let marked = self.read_noexpanded(a);
        // One of several texts: the operand is that text's first token, on
        // a path per text.
        if !marked && self.split_one_of(a) {
            return self.split_ifx();
        }
        let b = self.next_token();
        let b_marked = b.is_some_and(|b| self.read_noexpanded(b));
        // A list library code tests against an empty macro: per body
        // ([`Machine::spread_joined_body`]), as LaTeX's list loops need. The
        // document's own test stays undecided, its text read per arm.
        if let Some(b) = b.filter(|b| !self.own_file(a.span.file) && !self.own_file(b.span.file)) {
            let empty = |m: &Self, t: Token| {
                t.cs().is_some_and(|s| {
                    m.env
                        .meaning(s)
                        .as_macro()
                        .is_some_and(|d| d.replacement_text.is_empty() && d.parameter_text.items.is_empty())
                })
            };
            // Only two macros can have a body to spread: what tells a
            // macro from the rest is all this reads of them.
            let macro_ = |m: &Self, t: Token| t.cs().is_some_and(|s| m.env.shape(s).as_macro().is_some());
            if macro_(self, a) && macro_(self, b) {
                if empty(self, b) {
                    self.spread_joined_body(a);
                } else if empty(self, a) {
                    self.spread_joined_body(b);
                }
            }
        }
        let split_b = b.is_some_and(|b| self.split_one_of(b));
        // A look-ahead TeX does not make: both operands go back as they
        // were read, behind their markers.
        let back = |m: &mut Self, t: Token, marked: bool| {
            if marked { m.unread_noexpanded(t) } else { m.unread_uncounted(t) }
        };
        if let Some(b) = b
            && !split_b
        {
            back(self, b, b_marked);
        }
        back(self, a, marked);
        if split_b {
            return self.split_ifx();
        }
        // Members that all compare alike decide the test: no path each.
        if let Some(b) = b.filter(|_| !marked) {
            let (xs, ys) = (self.ifx_members(a), self.ifx_members(b));
            let answers: Option<Vec<bool>> =
                xs.iter().flat_map(|x| ys.iter().map(move |y| (x, y))).map(|(x, y)| self.ifx_pair(x, y)).collect();
            if (xs.len() > 1 || ys.len() > 1) && answers.and_then(|a| alike(a.into_iter())).is_some() {
                return;
            }
            // Several meanings against one: a path per answer, not per member.
            for (t, other) in [(a, &ys), (b, &xs)] {
                let sym = t.cs().or_else(|| self.active_cs(t));
                if let (Some(sym), [y]) = (sym, &other[..])
                    && self.split_meaning_by(sym, t.span, |m, x| m.ifx_pair(x, y))
                {
                    return;
                }
            }
        }
        for t in std::iter::once(a).chain(b) {
            if let Some(sym) = t.cs().or_else(|| self.active_cs(t)) {
                self.split_meaning(sym, t.span);
            }
        }
    }

    /// e-TeX's `\currentiftype` of a conditional (etex.ch: `cur_if + 1`,
    /// negated after `\unless`). `None` where satex models several alike.
    pub(super) fn if_type(&mut self, cond: Cond, by: Sym, negate: bool) -> Option<i8> {
        let code = match cond {
            Cond::Chars => 1,
            Cond::Catcodes => 2,
            Cond::Num => 3,
            Cond::Dim => 4,
            Cond::Odd => 5,
            Cond::VMode => 6,
            Cond::HMode => 7,
            Cond::MathMode => 8,
            Cond::InnerMode => 9,
            Cond::Box => match self.name(self.env.identity(by)) {
                "ifvoid" => 10,
                "ifhbox" => 11,
                "ifvbox" => 12,
                _ => return None,
            },
            Cond::IfX => 13,
            Cond::Eof => 14,
            Cond::True => 15,
            // LuaTeX's type of an `\unless\ifcondition`
            Cond::False if self.name(self.env.identity(by)) == "ifcondition" => 25,
            Cond::False => 16,
            Cond::Case => 17,
            Cond::Defined => 18,
            Cond::Csname => 19,
            Cond::FontChar => 20,
            Cond::InCsname => 21,
            Cond::Primitive => 22,
            Cond::AbsNum => 23,
            Cond::AbsDim => 24,
            // eptex.ch numbers its own otherwise, which no macro is known to read
            Cond::Direction(_) | Cond::BoxDirection(_) | Cond::JapaneseFont { .. } | Cond::Condition | Cond::Opaque => {
                return None;
            }
        };
        Some(if negate { -code } else { code })
    }

    /// Undecided `\ifcase`: a path per selector in range. Negative values
    /// select `\else` (tex.web § 509).
    pub(super) fn undecided_case(
        &mut self,
        by: Sym,
        span: Span,
        base: usize,
        kind: Option<i8>,
        range: Option<Num>,
        from: Option<From>,
    ) {
        let on = self.open_undecided(by, span);
        let (lo, hi) = range.map_or((0, i64::MAX), |n| (n.lo.max(-1), n.hi));
        // A path per arm the selector may reach: the values past the last
        // `\or` (or below 0) all take the same one.
        let ors = self.case_arms(base);
        let selectors: Option<crate::engine::value::Exacts> = ors.map(|ors| {
            let last = ors as i64;
            let mut values: crate::engine::value::Exacts = (lo.max(0)..=hi.min(last)).collect();
            if lo < 0 || hi > last {
                values.push(if lo < 0 { -1 } else { last + 1 });
            }
            values
        });
        // Arms of one character each (`\alphalph`'s letters) are one path: the
        // arm is one token, one of the characters the selector may pick, and
        // the conditional stays open behind it until its `\fi`, as TeX leaves
        // it (l3int's `\exp_after:wN \exp_after:wN \if_case:w` expands the
        // closer next). Other arms (commands, an empty arm, several
        // characters) stay paths: a token for them would take one place where
        // TeX has none or several. Nor where the selector's own test is still open.
        let mut selectors = selectors;
        if let Some(values) = selectors.as_ref().filter(|_| self.conds.len() <= base)
            && let Some((mut read, mark, arms)) = self.character_arms(values)
        {
            let (text, rest): (Vec<_>, Vec<_>) =
                arms.into_iter().partition(|(_, t)| t.as_ref().is_some_and(|t| t.len() == 1));
            if rest.is_empty() || text.len() > 1 {
                let joined = self.branch(by, 1 + rest.len(), span);
                match joined {
                    Some(0) => {
                        if let (Some(range), false) = (range, self.scratch.assumed_arm) {
                            // the hull of the values whose arm is text: one value stands for the
                            // `\else` arm, which takes all below 0 and all past the last `\or`
                            let last = ors.map_or(i64::MAX, |o| o as i64);
                            let (arms, other): (Vec<i64>, Vec<i64>) =
                                text.iter().map(|(v, _)| *v).partition(|v| (0..=last).contains(v));
                            let below = range.lo < 0 && !other.is_empty();
                            let past = range.hi > last && !other.is_empty();
                            let lo = if below { range.lo } else { arms.first().copied().unwrap_or(last + 1) };
                            let hi = if past { range.hi } else { arms.last().copied().unwrap_or(-1) };
                            self.refine_from(from, Num::range(lo, hi));
                        }
                        let mut texts: Vec<Rc<[Token]>> = Vec::new();
                        for t in text.into_iter().filter_map(|(_, t)| t) {
                            if !texts.contains(&t) {
                                texts.push(t);
                            }
                        }
                        let token = self.one_of(texts, span);
                        let fi = *read.last().expect("read through `\\fi`");
                        let site = CondSite(self.stood_at(span));
                        let frame = CondFrame { limit: CondLimit::Fi, dep: false, at: span, kind, many: false, site };
                        let at = base.min(self.conds.len());
                        Rc::make_mut(&mut self.conds).insert(at, frame);
                        self.unread(fi);
                        return self.unread(token);
                    }
                    Some(_) | None => {
                        self.give_back(&mut read, 0, mark.as_ref());
                        if joined.is_none() {
                            return self.widen_conditional(by, span, base);
                        }
                    }
                }
                // a path for an arm of commands: its value alone
                let arm = joined.expect("taken") - 1;
                selectors = Some(smallvec::smallvec![rest[arm].0]);
            } else {
                self.give_back(&mut read, 0, mark.as_ref());
            }
        }
        let arms = selectors.as_ref().map_or(usize::MAX, crate::engine::value::Exacts::len);
        let Some(arm) = self.branch(by, arms, span) else {
            return self.widen_conditional(by, span, base);
        };
        let n = match &selectors {
            Some(values) => values.get(arm).copied(),
            None => lo.checked_add(arm as i64).filter(|&n| n <= hi),
        };
        // Each arm narrows the selector's register to the values it takes.
        if let (Some(n), Some(range), Some(last), false) = (n, range, ors.map(|o| o as i64), self.scratch.assumed_arm) {
            let part = match (n, lo < 0, hi > last) {
                (0.., _, _) if n <= last => Num::exact(n),
                (_, true, false) => Num::range(range.lo, -1),
                (_, false, true) => Num::range(last + 1, range.hi),
                _ => range,
            };
            self.refine_from(from, part);
        }
        match n {
            Some(n) => self.case_conditional(n, by, span, base, kind, Some(on)),
            None => self.no_arm(),
        }
    }

    /// How many `\or`s the `\ifcase` about to be read has at its own level
    /// (tex.web § 509), read without expansion and given back: a file's text as text, since an arm
    /// may change how it reads. The selector's test may have left conditionals open above `base`.
    /// `None` when a name may be a conditional or none ([`Machine::sure_prim`]), or no `\fi` is found.
    pub(super) fn case_arms(&mut self, base: usize) -> Option<usize> {
        let (mut read, mut mark) = (Vec::new(), None);
        let (mut nesting, mut ors) = (crate::analysis::machine::CondDepth(self.conds.len().saturating_sub(base)), 0);
        let found = loop {
            if read.len() >= self.cfg.limits.conditional_tokens {
                break false;
            }
            mark = mark.or_else(|| self.source_mark(read.len()));
            let Some(t) = self.next_token() else { break false };
            read.push(t);
            match self.sure_prim(t).map(|prim| nesting.feed(prim)) {
                None => break false,
                Some(Some(Primitive::Fi)) => break true,
                Some(Some(Primitive::Or)) => ors += 1,
                Some(_) => {}
            }
        };
        self.give_back(&mut read, 0, mark.as_ref());
        found.then_some(ors)
    }

    /// Per value of `values`, the text of the `\ifcase` arm it selects (-1 or past
    /// the last `\or`: the `\else` arm, empty without one). `None` for an arm holding
    /// more than letters, other characters and spaces: such text only assigns,
    /// defines or tests nothing, so its whole effect is its text. Read through `\fi`
    /// and returned with the tokens read and their place in a file, by which the caller gives them
    /// back where it does not join. `None` for a name of unknown meaning (maybe a conditional) or no `\fi`.
    #[allow(clippy::type_complexity)]
    pub(super) fn character_arms(
        &mut self,
        values: &[i64],
    ) -> Option<(Vec<Token>, Option<SourceMark>, Vec<(i64, Option<Rc<[Token]>>)>)> {
        let (mut read, mut mark, mut arms) = (Vec::new(), None, vec![Some(Vec::new())]);
        let (mut nesting, mut other) = (crate::analysis::machine::CondDepth::default(), None::<usize>);
        let found = loop {
            if read.len() >= self.cfg.limits.conditional_tokens {
                break false;
            }
            mark = mark.or_else(|| self.source_mark(read.len()));
            let Some(t) = self.next_token() else { break false };
            read.push(t);
            let arm = arms.last_mut().expect("one arm");
            if let Tok::Chr(_, Catcode::Letter | Catcode::Other | Catcode::Space) = t.tok {
                if let Some(text) = arm {
                    text.push(t);
                }
                continue;
            }
            let Some(prim) = self.sure_prim(t) else { break false };
            match nesting.feed(prim) {
                Some(Primitive::Fi) => break true,
                Some(Primitive::Or) if other.is_none() => arms.push(Some(Vec::new())),
                Some(Primitive::Else) if other.is_none() => {
                    other = Some(arms.len());
                    arms.push(Some(Vec::new()));
                }
                Some(_) => break false,
                None => *arm = None,
            }
        };
        if !found {
            self.give_back(&mut read, 0, mark.as_ref());
            return None;
        }
        let ors = other.unwrap_or(arms.len());
        let texts = values
            .iter()
            .map(|&v| {
                let at = usize::try_from(v).ok().filter(|&v| v < ors).or(other);
                let text = match at {
                    Some(at) => arms[at].as_ref().map(|t| Rc::<[Token]>::from(t.as_slice())),
                    None => Some(Rc::from([])),
                };
                (v, text)
            })
            .collect();
        Some((read, mark, texts))
    }

    /// When a skip crosses into another file (SEMANTICS.md § 14): one path
    /// ends the conditional, the other skips through nested levels to `\else`.
    pub(super) fn skip_crossing(&mut self, nested: u8, to_fi: bool, by: Sym, span: Span) {
        self.command_level = false;
        self.split(by, span, 2, |m, arm| match arm {
            0 => true,
            1 => {
                let mut open = nested;
                while let Some((end, _)) = m.pass_text(to_fi, span, m.conds.len(), None) {
                    match end {
                        Primitive::Fi if open == 0 => break,
                        Primitive::Fi => open -= 1,
                        _ if open > 0 => {}
                        _ => {
                            let (limit, site) = (CondLimit::Fi, CondSite(m.stood_at(span)));
                            let frame = CondFrame { limit, dep: false, at: span, kind: None, many: false, site };
                            Rc::make_mut(&mut m.conds).push(frame);
                            break;
                        }
                    }
                }
                true
            }
            _ => false,
        });
    }

    /// What every undecided test does first. Returns the node [`Machine::force_reference`] gave.
    fn open_undecided(&mut self, by: Sym, span: Span) -> crate::engine::env::NodeId {
        let on = self.force_reference(by, span);
        self.record_with(Step::Condition, by, span, || Some("undecided"));
        self.note_conditional(by, span, None);
        self.note_test_end(span);
        on
    }

    /// Undecided condition: each arm is a path learning modes and intervals.
    pub fn undecided(&mut self, by: Sym, span: Span, base: usize, kind: Option<i8>, learn: Option<Learn>) {
        let on = self.open_undecided(by, span);
        let blind = std::mem::take(&mut self.scratch.blind_box);
        let Some(arm) = self.branch(by, 2, span) else {
            return self.widen_conditional(by, span, base);
        };
        self.blind |= blind;
        let holds = arm == 0;
        if let Some((modes, narrow, switch)) = learn {
            // The switch is `\iftrue` where the test holds: names a join
            // paired with it follow ([`crate::engine::env::Corr`]).
            if let Some(negate) = switch {
                let cond = if holds != negate { Cond::True } else { Cond::False };
                self.refine_to(by, &[Meaning::Primitive(Primitive::If(cond))]);
            }
            if let Some((yes, no)) = modes {
                self.mode = if holds { yes } else { no };
            }
            // An arm taken by assumption learns no value from the test: no path took the other.
            let narrow = if self.scratch.assumed_arm { Vec::new() } else { narrow };
            for (sym, yes, no) in narrow {
                if let Some(value) = if holds { yes } else { no } {
                    self.refine_value(sym, value);
                }
            }
        }
        self.enter_arm(holds, by, span, base, kind, Some(on));
    }

    /// The path took arm `arm` of the undecided conditional `on`: what it does until the `\fi` depends on that where
    /// there is an arm to `open`, and what parted it from the other paths is known either way.
    fn enter_dep(&mut self, on: Option<crate::engine::env::NodeId>, arm: u32, open: bool) {
        let Some(on) = on else { return };
        let dep = ControlDep { on, arm };
        if open {
            crate::push_shared(&mut self.cds, dep);
        }
        self.parted_by.get_or_insert(dep);
    }

    /// Enter the arm a condition selected (tex.web § 498). `base` is the
    /// stack depth when the test began (tex.web § 500).
    pub fn enter_arm(
        &mut self,
        holds: bool,
        by: Sym,
        span: Span,
        base: usize,
        kind: Option<i8>,
        on: Option<crate::engine::env::NodeId>,
    ) {
        let base = base.min(self.conds.len());
        let dep = on.is_some();
        let open = |m: &mut Self, limit: CondLimit, at: usize| {
            m.enter_dep(on, u32::from(!holds), true);
            let site = CondSite(m.stood_at(span));
            Rc::make_mut(&mut m.conds).insert(at, CondFrame { limit, dep, at: span, kind, many: false, site });
        };
        let compared = self.compared.take();
        let outcome =
            |taken: &str| Some(compared.as_ref().map_or_else(|| taken.to_string(), |c| format!("{c}: {taken}")));
        if holds {
            self.record_with(Step::Branch, by, span, || outcome("true"));
            self.note_conditional(by, span, Some(Some(0)));
            return open(self, CondLimit::Else, base);
        }
        self.record_with(Step::Branch, by, span, || outcome("false"));
        let found = loop {
            match self.pass_outer(false, span, base, kind) {
                // tex.web § 500: "Extra \or", and the skip goes on.
                Some((Primitive::Or, mark)) => {
                    self.diagnose(Severity::Warning, "extra-else", mark, "Extra \\or".into())
                }
                found => break found,
            }
        };
        match found {
            Some((Primitive::Else, mark)) => {
                self.note_conditional(by, span, Some(Some(1)));
                self.note_cond_mark(span, mark, false);
                let at = self.conds.len();
                open(self, CondLimit::Fi, at)
            }
            found => {
                self.note_conditional(by, span, Some(None));
                // No arm to open, yet the path parted here all the same:
                // text it sets is this arm's, as the other's is that one's.
                self.enter_dep(on, 1, false);
                if let Some((_, mark)) = found {
                    self.note_cond_mark(span, mark, true);
                }
                self.close_conditional(span)
            }
        }
    }

    /// Past the choices one command may make, an undecided conditional
    /// widens: both arms are skipped to its `\fi`, what their code may do
    /// is done ([`Machine::may_run`]), and it gives unknown text, so no
    /// path is dropped.
    pub(super) fn widen_conditional(&mut self, by: Sym, span: Span, base: usize) {
        // Refused because its site was cut: the expansion goes as a whole.
        if self.cutting() || self.scan_stop.is_some() {
            return;
        }
        // In a scan of text the scan ends as a whole in unknown text: its arms
        // would run code past the `\fi` on text no arm made.
        let scan = self.scans.iter().rposition(|a| a.text);
        let taken = if scan.is_some() { "The expansion it is in" } else { "It" };
        let message = format!(
            "\\{} could not be decided past the choices one command may make. {taken} is taken as unknown text",
            self.name(by)
        );
        self.diagnose(Severity::Assumption, "undecided-condition", span, message);
        self.record_with(Step::Branch, by, span, || Some("widened"));
        if scan.is_some() {
            self.scan_stop = scan;
            return;
        }
        let outer = self.skip_log.replace(Vec::new());
        self.pass_outer(true, span, base, None);
        let skipped = std::mem::replace(&mut self.skip_log, outer).unwrap_or_default();
        if let Some(log) = &mut self.skip_log {
            log.extend_from_slice(&skipped);
        }
        let mut skipped = skipped;
        let past = self.read_past_fi(&skipped);
        let arms: Vec<Vec<Token>> = self.arms(&skipped).into_iter().map(|arm| [arm, &past].concat()).collect();
        skipped.extend(past);
        self.may_run(by, &[], &[&skipped], span);
        // arms of plain characters (`\__int_to_Letter:n`'s) leave text of their class; code leaves any text
        let plain = arms.iter().flatten().all(|t| t.cs().is_none());
        if self.scanning > 0 {
            self.scan_undecided = true;
            // Code in an arm may end the number: what it leaves follows the scan.
            self.scratch.scan_left |= !plain;
            // The next conditional may stand on the next line, and so on to the end of the document.
            self.scratch.scan_skipped += 1;
            if self.limits.scan_forks != 0 && self.scratch.scan_skipped > self.limits.scan_forks {
                self.end_number_scan(None);
            }
        } else if plain {
            let texts: Vec<&[Token]> = arms.iter().map(Vec::as_slice).collect();
            let left = self.unknown_text(Unk::Of(&texts), span);
            self.unread(left);
        } else {
            self.unread_unknown(span);
        }
    }

    /// The arms of skipped conditional text: split at its own `\else` and
    /// `\or`, the closing `\fi` left out.
    pub(super) fn arms<'t>(&self, skipped: &'t [Token]) -> Vec<&'t [Token]> {
        let Some((_, body)) = skipped.split_last() else { return Vec::new() };
        let mut arms = Vec::new();
        let (mut depth, mut start) = (crate::analysis::machine::CondDepth::default(), 0);
        for (i, &t) in body.iter().enumerate() {
            if depth.feed(self.cond_prim(t)).is_some() {
                arms.push(&body[start..i]);
                start = i + 1;
            }
        }
        arms.push(&body[start..]);
        arms
    }

    /// The tokens past a widened conditional's `\fi` its arms read as
    /// arguments (`\expandafter\@firstoftwo\else…\fi{A}{B}`,
    /// `\@gobbletwo\fi{…}\fi`): read here, so none of them runs as code.
    /// Nothing when an arm's reach is not known or the arms would leave
    /// different conditionals or groups open.
    pub(super) fn read_past_fi(&mut self, skipped: &[Token]) -> Vec<Token> {
        let Some(&fi) = skipped.last() else { return Vec::new() };
        let arms = self.arms(skipped);
        let mut ahead = Vec::new();
        let mut reaches = Vec::new();
        let last = arms.len() - 1;
        for (k, arm) in arms.into_iter().enumerate() {
            match self.arm_reach(arm, k == last, fi, &mut ahead) {
                Some(n) => reaches.push(n),
                None => {
                    self.unread_all(&ahead);
                    return Vec::new();
                }
            }
        }
        let (lo, hi) = (reaches.iter().min().copied().unwrap_or(0), reaches.iter().max().copied().unwrap_or(0));
        if !self.balanced(&ahead[lo..hi]) {
            self.unread_all(&ahead);
            return Vec::new();
        }
        let rest = ahead.split_off(hi);
        self.unread_all(&rest);
        ahead
    }

    /// How many tokens past the `\fi` the macro ending `arm` reads, read
    /// into `ahead` as far as needed. With no `\expandafter` before it, the
    /// macro of the `last` arm reads the `\fi` too, and the next `\fi`
    /// ends the conditional. One ending an earlier arm reads the `\else`:
    /// not known.
    pub(super) fn arm_reach(&mut self, arm: &[Token], last: bool, fi: Token, ahead: &mut Vec<Token>) -> Option<usize> {
        let Some(Meaning::Macro(m)) = arm.last().and_then(Token::cs).map(|cs| self.env.meaning(cs)) else {
            return Some(0);
        };
        if m.arity() == 0 || m.arg_spec.is_some() {
            return Some(0);
        }
        let params = m.parameter_text.clone();
        let expanded = arm.len() >= 2 && self.is_expandafter(arm[arm.len() - 2]);
        if params.brace_end || !expanded && !last {
            return None;
        }
        let (unknown, limit) = (self.unknown, self.cfg.limits.held_tokens);
        let mut get = |i: usize| -> Option<Token> {
            let i = match (expanded, i) {
                (false, 0) => return Some(fi),
                (false, i) => i - 1,
                (true, i) => i,
            };
            while ahead.len() <= i && ahead.len() < limit {
                ahead.push(self.next_token()?);
            }
            let t = *ahead.get(i)?;
            let opaque =
                t.tok == Tok::Cs(unknown) || matches!(t.tok, Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c));
            (!opaque).then_some(t)
        };
        let read = reach(&params, &mut get)?;
        if expanded {
            return Some(read);
        }
        let next = get(read)?;
        (self.sure_prim(next) == Some(Some(Primitive::Fi))).then_some(read)
    }

    pub(super) fn is_expandafter(&self, t: Token) -> bool {
        t.cs().is_some_and(|cs| matches!(self.env.meaning(cs).prim(), Some(Primitive::ExpandAfter)))
    }

    /// Whether `text` leaves conditionals and groups as it found them, on
    /// every text a token of it stands for: a one-of token with a member
    /// that closes a conditional (`\fi` read with a rest that may be empty)
    /// is no data to read past.
    pub(crate) fn balanced(&self, text: &[Token]) -> bool {
        use crate::analysis::machine::explore::Nested;
        let (mut conds, mut braces) = (crate::analysis::machine::CondDepth::default(), 0i64);
        for &t in text {
            let whole = match self.one_of_nested(t) {
                Nested::Again => true,
                Nested::Deep => false,
                Nested::Open(inner) => inner.texts.iter().all(|m| self.balanced(m)),
                Nested::No => self.sure_prim(t).is_some_and(|prim| conds.feed(prim).is_none()),
            };
            if !whole {
                return false;
            }
            braces += i64::from(t.is_cat(Catcode::Begin)) - i64::from(t.is_cat(Catcode::End));
            if braces < 0 {
                return false;
            }
        }
        conds.0 == 0 && braces == 0
    }

    /// The test at `at` compared the known numbers `a` and `b`. New ones tell a loop that counts from one that does not
    /// ([`Machine::paths_met`]), so none are kept where no loop is followed.
    pub(crate) fn note_numbers(&mut self, at: Span, a: i64, b: i64) {
        if !self.scratch.followed.is_empty() {
            self.scratch.numbers.insert((at, a, b));
        }
    }

    /// `\ifcase`: skip to the selected arm, or run them all when the number
    /// is not known (tex.web § 509).
    pub(super) fn case_conditional(
        &mut self,
        n: i64,
        by: Sym,
        span: Span,
        base: usize,
        kind: Option<i8>,
        on: Option<crate::engine::env::NodeId>,
    ) {
        self.record_with(Step::Branch, by, span, || Some(format!("case {n}")));
        if on.is_none() {
            self.note_numbers(span, n, 0);
        }
        let mut remaining = if n < 0 { i64::MAX } else { n };
        let base = base.min(self.conds.len());
        let mut marks = Vec::new();
        let limit = loop {
            if remaining == 0 {
                break Some(CondLimit::Or);
            }
            // tex.web § 509: the selector's own test may leave a conditional open.
            match self.pass_outer(false, span, base, kind) {
                Some((Primitive::Or, mark)) => {
                    remaining -= 1;
                    marks.push((mark, false));
                }
                // Past the last arm every selector is the same path.
                Some(_) | None if on.is_some() && remaining > 1 && n >= 0 => return self.no_arm(),
                Some((Primitive::Else, mark)) => {
                    marks.push((mark, false));
                    break Some(CondLimit::Fi);
                }
                found => {
                    marks.extend(found.map(|(_, mark)| (mark, true)));
                    break None;
                }
            }
        };
        let arms = marks.iter().filter(|(_, fi)| !fi).count() as u32;
        self.note_conditional(by, span, Some(limit.map(|_| arms)));
        for (mark, fi) in marks {
            self.note_cond_mark(span, mark, fi);
        }
        // No arm: one number past those there are.
        self.enter_dep(on, arms + u32::from(limit.is_none()), limit.is_some());
        let Some(limit) = limit else { return };
        // tex.web § 509 ends with `change_if_limit(or_code, save_cond_ptr)`:
        // the frame belongs below the ones the test left open.
        let (dep, site) = (on.is_some(), CondSite(self.stood_at(span)));
        Rc::make_mut(&mut self.conds).insert(base, CondFrame { limit, dep, at: span, kind, many: false, site });
    }

    /// tex.web § 510: an `\else`, `\or` or `\fi` met while its own test is read
    /// (`\ifnum…>20\else`) waits. An unredefinable `\relax` ends the test first.
    pub(super) fn insert_relax(&mut self, by: Sym, span: Span) {
        let relax = self.frozen("relax", Primitive::Relax, span);
        self.unread(Token::new(Tok::Cs(by), span));
        self.unread(relax);
    }

    /// A token that is the primitive `name` whatever the document makes of that name (tex.web §§ 222, 510, 1132). It acts
    /// as `name` ([`crate::engine::env::Env::identity`]), so what tells primitives apart by name knows it too.
    pub(crate) fn frozen(&mut self, name: &str, p: Primitive, span: Span) -> Token {
        let copy = self.intern(&format!("{}{name}", crate::engine::tex::FROZEN));
        self.env.set(copy, Binding::builtin(Meaning::Primitive(p)), true);
        let original = self.intern(name);
        self.env.aliases.insert(copy, original);
        Token::new(Tok::Cs(copy), span)
    }

    /// tex.web § 1100: an output routine of a document that compiles
    /// closes only the conditionals it opened. Library code that would
    /// close one opened before it runs on approximated values: the path
    /// is no run of the document.
    pub(super) fn closes_before_output(&mut self, span: Span) -> bool {
        let Some(opened) =
            self.env.nests().flatten().find(|n| n.code == Some(crate::engine::mode::group::OUTPUT)).map(|n| n.conds)
        else {
            return false;
        };
        if self.conds.len() > opened as usize
            || self.own_file(span.file)
            || !self.assumes("assume_compiles", |a| a.assume_compiles)
            || self.probe.is_some()
        {
            return false;
        }
        self.dropping = Some("the output routine closes a conditional opened before it".into());
        self.dropping_possible = false;
        true
    }

    /// A closer ends a level. Behind a cut TeX need not run it ([`Machine::behind_cut`]), so the level may be open still.
    fn level_closes(&mut self) {
        if self.behind_cut() && !self.conds.is_empty() {
            self.set_engine(MAY_BE_OPEN, Value::Int(1), true);
        }
    }

    /// A closer finds no level open: a possible error where one closed before may be open still.
    fn level_missed(&mut self) {
        if self.fixed_engine_int(MAY_BE_OPEN) != Some(0) {
            self.set_engine(MAY_BE_OPEN, Value::Int(0), true);
            self.approximated = true;
        }
    }

    /// `\else` and `\or` (`or`): the taken arm is over.
    pub(super) fn conditional_else(&mut self, span: Span, or: bool) {
        self.note_conds(true);
        self.unfold_conditional(span);
        if self.closes_before_output(span) {
            return;
        }
        self.level_closes();
        // tex.web § 510: past its limit it is "Extra \else" or "Extra \or", ignored.
        let extra = match self.conds.last().map(|c| c.limit) {
            Some(CondLimit::Fi) => true,
            Some(CondLimit::Else) => or,
            Some(CondLimit::Or) | None => false,
        };
        if extra {
            self.diagnose(Severity::Warning, "extra-else", span, format!("Extra \\{}", if or { "or" } else { "else" }));
            return;
        }
        if let Some(frame) = self.conds.last() {
            self.note_cond_mark(frame.at, span, false);
        }
        match Rc::make_mut(&mut self.conds).last_mut() {
            None => {
                // tex.web § 510: "Extra \else", ignored.
                self.level_missed();
                self.diagnose(
                    Severity::Warning,
                    "extra-else",
                    span,
                    format!("Extra \\{}", if or { "or" } else { "else" }),
                )
            }
            Some(frame) => {
                let at = frame.at;
                if let Some((_, fi)) = self.pass_text(true, at, self.conds.len() - 1, None) {
                    self.note_cond_mark(at, fi, true);
                }
                self.pop_conditional();
            }
        }
    }

    /// The innermost conditional stands for any number of them and a
    /// closer meets it: a path where it is one of them, and one where there
    /// are none. Where no more paths may part, the one below joins it when
    /// alike, so one path covers both.
    pub(super) fn unfold_conditional(&mut self, span: Span) {
        if !self.conds.last().is_some_and(|c| c.many) {
            return;
        }
        let by = self.unknown;
        let unfold = |m: &mut Self, arm: usize| {
            let conds = Rc::make_mut(&mut m.conds);
            match arm {
                0 => conds.push(CondFrame { many: false, dep: false, ..conds.last().expect("checked").clone() }),
                _ => {
                    if conds.pop().is_some_and(|c| c.dep) {
                        Rc::make_mut(&mut m.cds).pop();
                    }
                }
            }
            true
        };
        if self.split(by, span, 2, unfold) {
            return;
        }
        let n = self.conds.len();
        let alike = n >= 2 && {
            let (a, b) = (&self.conds[n - 2], &self.conds[n - 1]);
            (a.limit, a.at, a.kind) == (b.limit, b.at, b.kind)
        };
        if alike {
            unfold(self, 1);
            Rc::make_mut(&mut self.conds).last_mut().expect("alike").many = true;
        } else {
            self.diagnose(
                Severity::Assumption,
                "unbalanced-path",
                span,
                "a closer met any number of open conditionals and no more paths could part. It is assumed to be one of them"
                    .into(),
            );
        }
        unfold(self, 0);
    }

    /// `\fi` ends the level.
    pub(crate) fn conditional_fi(&mut self, span: Span) {
        self.note_conds(true);
        self.unfold_conditional(span);
        if self.closes_before_output(span) {
            return;
        }
        self.level_closes();
        if self.conds.is_empty() {
            // tex.web § 510: "Extra \fi", ignored.
            self.level_missed();
            self.diagnose(Severity::Warning, "extra-fi", span, "\\fi outside a conditional".into());
            return;
        }
        if let Some(frame) = self.conds.last() {
            self.note_cond_mark(frame.at, span, true);
        }
        self.pop_conditional();
    }

    pub(crate) fn pop_conditional(&mut self) {
        if let Some(frame) = Rc::make_mut(&mut self.conds).pop() {
            self.close_conditional(frame.at);
            if frame.dep {
                Rc::make_mut(&mut self.cds).pop();
            }
        }
    }

    /// A conditional over several lines of a file is one construct, from
    /// the `\if…` to its `\fi`.
    pub(crate) fn close_conditional(&mut self, at: Span) {
        self.scratch.cond_gaps.remove(&(self.conds.len(), at));
        self.fi_mark = Some((at, self.conds.len(), false));
        if let Some(line) = self.source_extent(at) {
            self.out.graph.note_extent(at, line);
        }
    }

    /// One operand of `\if` or `\ifcat`: the next token, expanded, as a
    /// (character, category) pair. A control sequence is no character
    /// (tex.web § 506). `\ifcat\noexpand~\noexpand#1` tests for active.
    pub(super) fn if_operand(&mut self) -> Option<Operands> {
        use crate::analysis::machine::classes::CONTROL_SEQUENCE;
        let one = |o: (u32, u8)| Some((smallvec::smallvec![smallvec::smallvec![o]], None));
        // tex.web §§ 358, 506: a name or active character behind a `\noexpand` marker is taken by each meaning it may
        // have. Only where that expands is it unexpanded, and the active character then stands for itself.
        let unexpanded = |m: &mut Self, token: Token| {
            let (sym, itself) = match token.tok {
                Tok::Chr(c, Catcode::Active) => (m.active_sym(c), (c as u32, Catcode::Active as u8)),
                Tok::Chr(c, cat) => return one((c as u32, cat as u8)),
                Tok::Cs(sym) => (sym, CONTROL_SEQUENCE),
                _ => return one(CONTROL_SEQUENCE),
            };
            Some((smallvec::smallvec![m.meaning_operands(sym, Some(itself))], None))
        };
        loop {
            if self.operand_ends_template() {
                // LuaTeX compares the command (`endv`, the code of category 9), which no token's is.
                const ENDV: (u32, u8) = (0, 9);
                return one(if self.out.plugins.engine.has_luatex() { ENDV } else { CONTROL_SEQUENCE });
            }
            let token = self.next_token()?;
            let noexpanded = self.read_noexpanded(token);
            if self.split_empty_pending(token, noexpanded) {
                continue;
            }
            if let Some(operands) = self.abstract_operands(token, noexpanded) {
                return Some(operands);
            }
            if noexpanded {
                return unexpanded(self, token);
            }
            // tex.web § 506: an active character that is not behind a
            // `\noexpand` is taken by its meaning, as a control sequence is.
            let Some(sym) = token.cs().or_else(|| self.active_cs(token)) else {
                return one(match token.tok {
                    Tok::Chr(c, cat) => (c as u32, cat as u8),
                    _ => CONTROL_SEQUENCE,
                });
            };
            match self.env.meaning(sym) {
                // A meaning that expands gives its own operands, on its path.
                Meaning::Unknown if self.may_expand(sym) && self.split_meaning(sym, token.span) => self.unread(token),
                // One of several meanings: the operands they give, when
                // none expands.
                Meaning::Unknown => {
                    if self.may_expand(sym) {
                        self.unexpanded(sym, token.span);
                    }
                    return Some((smallvec::smallvec![self.meaning_operands(sym, None)], None));
                }
                Meaning::Primitive(Primitive::NoExpand) => {
                    let next = self.noexpanded_next()?;
                    if let Some(operands) = self.abstract_operands(next, true) {
                        return Some(operands);
                    }
                    return unexpanded(self, next);
                }
                // `\let\bgroup={` makes the control sequence that character.
                Meaning::Char(c, cat) => return one((c as u32, cat as u8)),
                meaning if self.expandable_meaning(&meaning) || self.undefined_name(sym) => {
                    if !self.step_read(token) {
                        return None;
                    }
                }
                _ => return one(CONTROL_SEQUENCE),
            }
        }
    }

    /// The `\if` operands of `sym`, one per meaning a join left it: unknown
    /// where a meaning is not known, or expands and no `\noexpand` makes
    /// it `behind` (tex.web § 506).
    pub(super) fn meaning_operands(&mut self, sym: Sym, behind: Option<(u32, u8)>) -> super::Pairs {
        use crate::analysis::machine::classes::CONTROL_SEQUENCE;
        let operand = |m: &Self, x: &Meaning| match x {
            Meaning::Char(c, cat) => Some((*c as u32, *cat as u8)),
            Meaning::Unknown => None,
            x if m.relax_when_noexpanded(x) => behind,
            _ => Some(CONTROL_SEQUENCE),
        };
        let all = match self.env.meaning(sym) {
            Meaning::Unknown => {
                self.approximated = true;
                let may = self.env.slot(sym).and_then(|b| b.may.clone());
                may.and_then(|may| may.iter().map(|x| operand(self, x)).collect())
            }
            x => operand(self, &x).map(|o| smallvec::smallvec![o]),
        };
        all.unwrap_or(smallvec::smallvec![UNKNOWN_OPERAND])
    }

    /// The operands of an abstract token `t` ([`Machine::token_class`]):
    /// what its first token may be, the rest of a one-of text put back.
    /// `None` for a concrete token; an unknown operand where its first
    /// token is not known without expanding it.
    pub(super) fn abstract_operands(&mut self, t: Token, noexpanded: bool) -> Option<Operands> {
        let sym = t.cs()?;
        let one_of = self.one_of_members(t);
        if one_of.is_none() && !self.is_unknown_marker(sym) {
            return None;
        }
        self.approximated = true;
        let unknown = Some((smallvec::smallvec![smallvec::smallvec![UNKNOWN_OPERAND]], None));
        let Some(texts) = one_of else {
            return self.class_operands(t, noexpanded).map(|o| (smallvec::smallvec![o.into()], Some(t))).or(unknown);
        };

        // Per text, from its first token.
        let members: Option<smallvec::SmallVec<[super::Pairs; 1]>> =
            texts.iter().map(|x| Some(self.class_operands(*x.first()?, noexpanded)?.into())).collect();
        let Some(members) = members else { return unknown };
        self.unread_rests(&texts, t.span);
        Some((members, Some(t)))
    }

    /// What a test of typed digits `t` against the character `c` teaches
    /// its arms: digits begin with `0` only where the number is 0, with
    /// `-` where it is negative, and one digit is the number itself.
    pub(super) fn digit_narrowing(&self, t: Token, c: char) -> Option<Narrowing> {
        let sym = t.cs()?;
        let num = self.typed_digits_of(sym)?;
        // A slice past a number's first place may start with any digit.
        let first = self.typed_slice(sym).is_none_or(|(.., i, _)| i == 0);
        let digit = num.lo >= 0 && num.hi <= 9;
        let (relation, bound) = match c {
            '0' if first || digit => ('=', 0),
            '-' if first => ('<', 0),
            '1'..='9' if digit => ('=', i64::from(c as u8 - b'0')),
            _ => return None,
        };
        Some((sym, crate::engine::value::Quantity::Int, num, None, relation, (bound, bound)))
    }

    /// A path per answer of a test that `t`'s texts decide apart: `true`
    /// on the first. `None` when no more paths may part here.
    pub(super) fn split_answer(&mut self, t: Token) -> Option<bool> {
        let mut first = false;
        self.split(t.cs()?, t.span, 2, |_, arm| {
            first = arm == 0;
            true
        })
        .then_some(first)
    }

    /// A one-of token `t` with an empty text, read where one token is
    /// taken: two paths, one where it is empty, one where it is one of
    /// the other texts, put back. `false` for any other token, or when
    /// no more paths may part.
    pub(super) fn split_empty(&mut self, t: Token) -> bool {
        if let Some((class, false)) = self.typed_text_of(t) {
            return self.split_rest(t, class);
        }
        let Some(texts) = self.one_of_members(t) else { return false };
        if !texts.iter().any(|x| x.is_empty()) {
            return false;
        }
        let groups: Vec<Vec<usize>> =
            [true, false].map(|empty| (0..texts.len()).filter(|&i| texts[i].is_empty() == empty).collect()).into();
        let full: Vec<Rc<[Token]>> = texts.into_iter().filter(|x| !x.is_empty()).collect();
        self.split_one_of_groups(t, t.span, &groups, |m, arm| {
            let text: Rc<[Token]> = match (arm, &full[..]) {
                (0, _) | (_, []) => Rc::from([]),
                (_, [one]) => one.clone(),
                (_, texts) => Rc::from([m.one_of(texts.to_vec(), t.span)]),
            };
            m.narrow_one_of_copies(t, &text);
            m.unread_all(&text);
            true
        })
    }

    /// A typed rest `t` that may be empty, read where one token is taken:
    /// a path where it is empty and one where it is not, its copies still
    /// to be read narrowed alike (condition refinement).
    pub(crate) fn split_rest(&mut self, t: Token, class: crate::engine::tex::TextClass) -> bool {
        let Some(sym) = t.cs() else { return false };
        let full = self.unknown_text(Unk::Class(class, true, self.text_len(t), &[]), t.span);
        self.split(sym, t.span, 2, |m, arm| {
            let to = (arm == 1).then_some(full);
            m.narrow_pending(t, to.as_slice(), false);
            if let Some(full) = to {
                m.unread(full);
            }
            true
        })
    }

    /// [`Machine::split_empty`] for an `\if` operand read with expansion.
    pub(super) fn split_empty_pending(&mut self, t: Token, noexpanded: bool) -> bool {
        !noexpanded && self.split_empty(t)
    }

    /// The rests of one-of texts whose first token was read: the rest
    /// they share, or one token for either rest.
    pub(super) fn unread_rests(&mut self, texts: &[Rc<[Token]>], span: Span) {
        let rests: Vec<Rc<[Token]>> = texts.iter().map(|x| Rc::from(&x[1.min(x.len())..])).collect();
        let first = &rests[0];
        if rests.iter().all(|r| r.iter().map(|t| t.tok).eq(first.iter().map(|t| t.tok))) {
            let first = first.clone();
            self.unread_all(&first);
        } else {
            let token = self.one_of(rests, span);
            self.unread(token);
        }
    }

    /// One operand of `\ifx`: the token, and for a one-of token
    /// ([`Machine::one_of`]) the first token of each text, the rests
    /// put back. An empty text's first token is the one after it.
    pub(super) fn ifx_operand(&mut self) -> Option<(Token, Option<Vec<Token>>)> {
        let mut t = self.next_token()?;
        if self.split_empty(t) {
            t = self.next_token()?;
        }
        let Some(mut texts) = self.one_of_members(t) else { return Some((t, None)) };
        if texts.iter().any(|x| x.is_empty()) {
            let Some(n) = self.next_token() else { return Some((t, None)) };
            texts = texts.iter().map(|x| x.iter().copied().chain([n]).collect()).collect();
        }
        let firsts = texts.iter().map(|x| x[0]).collect();
        self.unread_rests(&texts, t.span);
        Some((t, Some(firsts)))
    }

    /// `operands` collects the names the test compares. tex.web § 495
    /// pushes the conditional before its test is read, so
    /// `\currentiflevel` counts it while the test runs.
    pub fn eval_condition(&mut self, cond: Cond, operands: &mut smallvec::SmallVec<[Sym; 4]>) -> Option<bool> {
        let depth = crate::engine::commands::enter(&crate::engine::commands::TESTING);
        let result = self.eval_test(cond, operands);
        drop(depth);
        result
    }
}
