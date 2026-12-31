//! Registers: reading, allocating, assigning, arithmetic.

use super::*;
use crate::code::Code;

const SHARED: &str = "\u{2}register shared:";
const CELL: &str = "\u{2}register cell:";
const CELLS: usize = 2;

impl Machine<'_> {
    /// `i64::MIN` is past what `scan_int` gives (tex.web § 445).
    pub(super) fn any_register_sym(&mut self, kind: RegKind) -> Sym {
        self.register_sym(kind, crate::engine::env::ANY_REGISTER)
    }

    pub(crate) fn register_index(&mut self, kind: RegKind, sym: Sym) -> Option<i64> {
        let zero = self.register_sym(kind, 0);
        let prefix = self.name(zero).strip_suffix('0').map(str::to_string)?;
        self.name(sym).strip_prefix(prefix.as_str())?.parse().ok()
    }

    pub(crate) fn any_register_written(&mut self, kind: RegKind, index: Option<i64>) -> bool {
        let sym = self.any_register_sym(kind);
        self.family_reaches(sym, index)
    }

    pub(crate) fn reach_family(&mut self, any: Sym, index: Option<&Num>, value: &Value, global: bool) {
        let written = self.written_sym(any);
        let joined = match self.env.slot(written) {
            Some(b) => b.value.clone().join(value, self.env.sets),
            None => value.clone(),
        };
        self.env.set_value(written, joined, global);
        if self.env.slot(any).is_none() {
            let empty = Value::interval(Quantity::Int, Num::EMPTY);
            self.env.constant(
                any,
                crate::engine::env::Binding {
                    value: empty,
                    ..crate::engine::env::Binding::builtin(Meaning::Undefined)
                },
            );
        }
        let hull = match (self.env.get(any).map(|b| b.value.num()), index) {
            (None, Some(n)) => Some(*n),
            (Some(Some((_, num))), Some(n)) => Some(num.join(n)),
            _ => None,
        };
        let value = hull.map_or(Value::Unknown, |num| Value::interval(Quantity::Int, num));
        self.env.set_value(any, value, global);
    }

    pub(crate) fn written_sym(&mut self, any: Sym) -> Sym {
        let name = format!("{}=", self.name(any));
        self.intern(&name)
    }

    pub(crate) fn family_value(&mut self, any: Sym, index: Option<i64>, own: Value) -> Value {
        if !self.family_reaches(any, index) {
            return own;
        }
        let written = self.written_sym(any);
        match self.env.slot(written) {
            Some(b) => own.join(&b.value.clone(), self.env.sets),
            None => Value::Unknown,
        }
    }

    pub(crate) fn family_reaches(&mut self, any: Sym, index: Option<i64>) -> bool {
        match (self.env.get(any).map(|b| b.value.num()), index) {
            (None, _) => false,
            (Some(Some((_, num))), Some(k)) => num.lo <= k && k <= num.hi,
            _ => true,
        }
    }

    pub(super) fn any_register_value(&mut self, kind: RegKind) -> Value {
        self.abs = register_top(kind);
        self.abs_exact = None;
        self.abs_from = None;
        Value::Unknown
    }

    pub(crate) fn register_contents(&mut self, sym: Sym, kind: RegKind) -> Value {
        match self.env.get(sym) {
            Some(_) => self.env.value(sym),
            None => {
                let value = self.unseen_register(kind, sym);
                self.clear_abs();
                value
            }
        }
    }

    /// tex.web § 232
    pub(super) fn unseen_register(&mut self, kind: RegKind, sym: Sym) -> Value {
        let index = self.register_index(kind, sym);
        let any = self.any_register_sym(kind);
        let value = self.family_value(any, index, Value::unassigned(kind));
        if matches!(value, Value::Unknown) {
            return self.any_register_value(kind);
        }
        self.abs = value.num().map(|(_, n)| n);
        self.abs_exact = value.exact_ints();
        self.abs_from = None;
        value
    }

    /// tex.web § 232
    pub(super) fn interval_register_value(&mut self, kind: RegKind, num: Num) -> Value {
        let sets = self.env.sets;
        let any = self.any_register_sym(kind);
        let mut joined = Value::unassigned(kind);
        let reached = match self.env.get(any).map(|b| b.value.num()) {
            None => false,
            Some(Some((_, r))) => r.lo <= num.hi && num.lo <= r.hi,
            Some(None) => true,
        };
        if reached {
            let written = self.written_sym(any);
            joined = match self.env.slot(written) {
                Some(b) => joined.join(&b.value.clone(), sets),
                None => return Value::Unknown,
            };
        }
        for sym in self.bound_registers(kind, Some(&num)) {
            joined = joined.join(&self.env.value(sym), sets);
        }
        joined
    }

    fn bound_registers(&mut self, kind: RegKind, index: Option<&Num>) -> Vec<Sym> {
        let zero = self.register_sym(kind, 0);
        let name = self.name(zero);
        let prefix = name[..name.len() - 1].to_string();
        let within = |sym: &Sym| {
            let at = self.name(*sym).strip_prefix(&prefix).and_then(|n| n.parse::<i64>().ok());
            at.is_some_and(|n| n != i64::MIN && index.is_none_or(|r| r.lo <= n && n <= r.hi))
        };
        self.bound_shaped(&prefix, "").into_iter().filter(within).collect()
    }

    /// tex.web § 1221
    pub(crate) fn register_cell(&mut self, name: Sym) -> Option<Sym> {
        let at = self.out.interner.lookup(&format!("{SHARED}{}", self.name(name)))?;
        cell_in(&self.env.slot(at)?.value)
    }

    fn shared_numbers(&mut self, name: Sym, kind: RegKind) -> Option<(Num, Vec<Sym>)> {
        let shared = self.out.interner.lookup(&format!("{SHARED}{}", self.name(name)))?;
        let cells = match self.env.slot(shared)?.value.clone() {
            Value::Int(0) => return None,
            Value::Int(_) => Vec::new(),
            Value::OneOf(set) if set.iter().all(|v| matches!(v, Value::Int(_)) || cell_in(v).is_some()) => {
                set.iter().filter_map(cell_in).collect()
            }
            _ => {
                self.env.memo_odd();
                self.bound_shaped(&format!("{CELL}{}:", kind.as_str()), "")
            }
        };
        let at = self.register_number_sym(name);
        let num = self.env.slot(at).and_then(|b| b.value.num());
        Some((num.map_or(Num::range(0, i64::from(crate::engine::tex::UNNUMBERED)), |(_, n)| n), cells))
    }

    fn make_cell(&mut self, name: Sym, kind: RegKind, value: Value, global: bool) {
        let cell = (0..CELLS).find_map(|i| {
            let cell = self.intern(&format!("{CELL}{}:{i}:{}", kind.as_str(), self.name(name)));
            self.env.slot(cell).is_none().then_some(cell)
        });
        let Some(cell) = cell else { return self.share_number(name, false, global) };
        self.env.set_value(cell, value, true);
        let at = self.intern(&format!("{SHARED}{}", self.name(name)));
        let link = Token::new(Tok::Cs(cell), Span::default());
        self.env.set_value(at, Value::Toks(Rc::from([link])), global);
    }

    /// tex.web § 1224
    pub(super) fn share_number(&mut self, name: Sym, shared: bool, global: bool) {
        let at = self.intern(&format!("{SHARED}{}", self.name(name)));
        self.env.set_value(at, Value::Int(i64::from(shared)), global);
    }

    pub(crate) fn sync_shared(&mut self, name: Sym, kind: RegKind) {
        let Some((num, cells)) = self.shared_numbers(name, kind) else { return };
        let any = self.any_register_sym(kind);
        let mut others = match self.index_targets(kind, Some(&num)) {
            Some(targets) => targets,
            None => self.bound_registers(kind, Some(&num)),
        };
        others.push(self.written_sym(any));
        let since = self.env.stamp_of(name);
        let own = self.env.slot(name).map(|b| b.value.clone());
        let mut joined = own.clone();
        for sym in others {
            if self.env.stamp_of(sym) >= since
                && let Some(theirs) = self.env.slot(sym).map(|b| b.value.clone())
            {
                joined = Some(joined.map_or(theirs.clone(), |own| own.join(&theirs, self.env.sets)));
            }
        }
        for cell in cells {
            let theirs = self.env.slot(cell).map_or(Value::Unknown, |b| b.value.clone());
            joined = Some(joined.map_or(theirs.clone(), |own| own.join(&theirs, self.env.sets)));
        }
        if joined != own {
            self.env.set_value_in_place(name, joined.unwrap_or(Value::Unknown));
        }
    }

    pub(crate) fn write_shared(&mut self, name: Sym, value: &Value, global: bool) {
        if let Some(Meaning::Register(kind, crate::engine::tex::UNNUMBERED)) = self.env.peek(name.0).map(|b| &b.meaning)
            && let kind = *kind
            && let Some((num, cells)) = self.shared_numbers(name, kind)
        {
            self.weaken_register_range(kind, Some(&num), value.clone(), global);
            for cell in cells {
                self.env.weaken(cell, value, Value::unassigned(kind), global);
            }
        }
    }

    pub(super) fn index_targets(&mut self, kind: RegKind, index: Option<&Num>) -> Option<Vec<Sym>> {
        let limit = self.env.sets.values.max(1) as i64;
        let num = index?;
        let width = num.hi.checked_sub(num.lo)?;
        if !(0..limit).contains(&width) {
            return None;
        }
        let mut out: Vec<Sym> = Vec::new();
        let (most, _) = Names::Register.last(self.out.plugins.engine)?;
        for n in num.lo..=num.hi {
            let sym = self.register_sym(kind, if (0..=most).contains(&n) { n } else { 0 });
            if !out.contains(&sym) {
                out.push(sym);
            }
        }
        Some(out)
    }

    pub(crate) fn weaken_registers(&mut self, kind: RegKind, index: Option<&[Num]>, value: Value, global: bool) {
        match index {
            Some(parts) => {
                parts.iter().for_each(|part| self.weaken_register_range(kind, Some(part), value.clone(), global))
            }
            None => self.weaken_register_range(kind, None, value, global),
        }
    }

    /// tex.web §§ 232, 1224
    pub(super) fn weaken_register_range(&mut self, kind: RegKind, index: Option<&Num>, value: Value, global: bool) {
        if let Some(targets) = self.index_targets(kind, index) {
            return self.env.weaken_each(targets, &value, Value::unassigned(kind), global);
        }
        let all = self.any_register_sym(kind);
        self.reach_family(all, index, &value, global);
        let bound = self.bound_registers(kind, index);
        self.env.weaken_each(bound, &value, Value::unassigned(kind), global);
    }

    pub(super) fn register_value(&mut self, sym: Sym, kind: RegKind) -> Value {
        let scanning = match self.amb_base.take() {
            Some((slot, scanning)) if slot == sym => Some(scanning),
            _ => (kind == RegKind::Count).then(|| self.env.scanning(sym)).flatten(),
        };
        let value = self.register_value_read(sym, kind);
        self.amb = scanning.zip(value.as_int()).map(|(scanning, n)| self.env.scanned(scanning, sym, n));
        value
    }

    pub(super) fn register_value_read(&mut self, sym: Sym, kind: RegKind) -> Value {
        let raw = self.env.get(sym).map(|b| &b.value);
        if kind == RegKind::Toks
            && let Some(set @ Value::OneOf(_)) = raw
        {
            (self.abs, self.abs_exact, self.abs_from) = (None, None, None);
            return set.clone();
        }
        let form = raw.and_then(Value::form);
        let value = self.env.value(sym);
        self.abs_lin = None;
        (self.abs, self.abs_exact, self.abs_from) = match (&value, self.env.num(sym), kind) {
            (Value::Unknown, Some((quantity, num)), _) => {
                self.abs_lin = form.map(|f| (num, f));
                (Some(num), raw.and_then(Value::exact_ints), Some((sym, quantity, 0)))
            }
            (Value::Unknown, None, RegKind::Count | RegKind::Dimen | RegKind::Attribute) => {
                let quantity = if kind == RegKind::Dimen { Quantity::Dimen } else { Quantity::Int };
                (register_top(kind), None, Some((sym, quantity, 0)))
            }
            _ => (None, None, None),
        };
        value
    }

    pub(crate) fn scanned_abs(&mut self, dimen: bool) -> Value {
        self.abs_from = None;
        let quantity = if dimen { Quantity::Dimen } else { Quantity::Int };
        let exact = self.abs_exact.take();
        let abs = self.abs.take();
        let form = self.scanned_form(None, abs);
        match (abs, exact) {
            (_, Some(members)) if !members.is_empty() => match members[..] {
                [n] => Value::from_num(quantity, Num::exact(n)),
                _ => Value::OneOf(members.into_iter().map(|n| Value::from_num(quantity, Num::exact(n))).collect()),
            },
            (Some(num), _) => Value::with_form(quantity, num, form),
            // tex.web § 460
            (None, _) if dimen => Value::interval(quantity, Num::full(true)),
            (None, _) => Value::Unknown,
        }
    }

    pub(crate) fn scanned_form(&mut self, exact: Option<i64>, abs: Option<Num>) -> Option<value::Lin> {
        let lin = self.abs_lin.take();
        match exact {
            Some(n) => Some(value::Lin::constant(n)),
            None => lin.filter(|(at, _)| Some(*at) == abs).map(|(_, l)| l),
        }
    }

    pub(crate) fn negate_lin(&mut self) {
        let lin = self.abs_lin.filter(|(at, _)| at.lo > value::WORD_MIN);
        self.abs_lin = lin.and_then(|(at, l)| Some((at.neg(), l.scale(-1)?)));
    }

    pub(crate) fn clear_abs(&mut self) {
        (self.abs, self.abs_exact) = (None, None);
    }

    pub(crate) fn take_index(&mut self) -> Option<Vec<Num>> {
        let (abs, exact, parts) = (self.abs.take(), self.abs_exact.take(), self.abs_parts.take());
        self.abs_from = None;
        let abs = abs?;
        Some(match (exact, parts) {
            (Some(xs), _) if !xs.is_empty() => xs.into_iter().map(Num::exact).collect(),
            (_, Some(parts)) if hull(&parts) == Some(abs) => parts,
            _ => vec![abs],
        })
    }

    pub(super) fn allocate(&mut self, by: Sym, span: Span, kind: RegKind) {
        let Some(name) = self.read_cs() else { return };
        // An allocation a package cache replays advances the counter as its effect, not a read.
        let index = self.untracked(|m| m.allocation_number(kind));
        self.define(name, Meaning::Register(kind, index), by, DefMode::New, span);
        let storage = self.storage(name);
        self.untracked(|m| m.env.set_value(storage, Value::unassigned(kind), true));
        if matches!(kind, RegKind::Box | RegKind::Read | RegKind::Write) && index != crate::engine::tex::UNNUMBERED {
            self.env.set_value(name, Value::Int(i64::from(index)), true);
        }
        if index == crate::engine::tex::UNNUMBERED {
            self.share_number(name, false, true);
        }
    }

    pub(crate) fn register_number_sym(&mut self, name: Sym) -> Sym {
        let text = format!("\u{2}register number:{}", self.name(name));
        self.intern(&text)
    }

    pub(crate) fn allocation_number(&mut self, kind: RegKind) -> u16 {
        const FIRST_COUNT_FLOOR: i64 = 22;
        const FIRST_OTHER_FLOOR: i64 = 9;
        const ALLOCATION_COUNTERS: i64 = 10;
        let (offset, floor) = match kind {
            RegKind::Count => (0, FIRST_COUNT_FLOOR),
            RegKind::Dimen => (1, FIRST_OTHER_FLOOR),
            RegKind::Skip => (2, FIRST_OTHER_FLOOR),
            RegKind::MuSkip => (3, FIRST_OTHER_FLOOR),
            RegKind::Box => (4, FIRST_OTHER_FLOOR),
            RegKind::Toks => (5, FIRST_OTHER_FLOOR),
            RegKind::Attribute
            | RegKind::Read
            | RegKind::Write
            | RegKind::Char
            | RegKind::MathChar
            | RegKind::UMathChar => {
                return crate::engine::tex::UNNUMBERED;
            }
        };
        let counter = self.register_sym(RegKind::Count, ALLOCATION_COUNTERS + offset);
        let Some(last) = self.env.value(counter).as_int() else { return crate::engine::tex::UNNUMBERED };
        let next = last.max(floor) + 1;
        let Ok(index) = u16::try_from(next) else { return crate::engine::tex::UNNUMBERED };
        if index == crate::engine::tex::UNNUMBERED {
            return index;
        }
        self.env.set_value(counter, Value::Int(next), true);
        index
    }

    fn just_allocated(&mut self, kind: RegKind, from: Option<Sym>, range: Option<Num>) -> bool {
        let kinds = [RegKind::Count, RegKind::Dimen, RegKind::Skip, RegKind::MuSkip, RegKind::Box, RegKind::Toks];
        let Some(at) = kinds.iter().position(|&k| k == kind) else { return false };
        let counter = self.register_sym(RegKind::Count, 10 + at as i64);
        let number = self.intern("allocationnumber");
        let number = self.storage(number);
        let named = self.intern("\u{2}register last named");
        let fresh = from == Some(number)
            && self.env.num(counter).map(|(_, n)| n) == range
            && self.env.stamp_of(number) > self.env.stamp_of(named);
        if fresh {
            self.env.set_value(named, Value::Int(0), true);
        }
        fresh
    }

    pub(super) fn copy_unnumbered(&mut self, name: Sym, src: Sym, global: bool) {
        let (from, to) = (self.register_number_sym(src), self.register_number_sym(name));
        let [number, value] = [from, src].map(|sym| self.env.slot(sym).map_or(Value::Unknown, |b| b.value.clone()));
        self.env.set_value(to, number, global);
        self.env.set_value(name, value, global);
        let [from, to] = [src, name].map(|sym| format!("{SHARED}{}", self.name(sym)));
        let from = self.intern(&from);
        if let Some(link) = self.env.slot(from).map(|b| b.value.clone()).filter(|v| !matches!(v, Value::Int(_))) {
            let to = self.intern(&to);
            return self.env.set_value(to, link, global);
        }
        self.share_number(src, true, true);
        self.share_number(name, true, global);
    }

    /// tex.web § 1224
    pub(crate) fn relax_while_scanned(&mut self, name: Sym) {
        self.redefines_hint = Some((name, self.redefines(name)));
        if matches!(self.env.observed_meaning(name), Meaning::Macro(_) | Meaning::Undefined) {
            let relax = crate::engine::env::Binding::builtin(Meaning::Primitive(Primitive::Relax));
            self.env.set(name, relax, self.prefixes.global);
        }
    }

    pub(super) fn register_def(&mut self, by: Sym, span: Span, kind: RegKind) {
        let span = self.definition_site(span);
        let Some(name) = self.read_r_token() else { return };
        self.relax_while_scanned(name);
        self.read_equals();
        self.abs_from = None;
        let what = match kind {
            RegKind::Char => Names::Char,
            RegKind::MathChar => Names::MathChar,
            _ => Names::Register,
        };
        let Some(index) = self.scan_named(what, span) else {
            let range = self.abs.take();
            let from = self.abs_from.take().map(|(sym, ..)| sym);
            let fresh = self.just_allocated(kind, from, range);
            let global = self.prefixes.global;
            let constant = matches!(kind, RegKind::Char | RegKind::MathChar | RegKind::UMathChar);
            let meaning =
                if constant { Meaning::Unknown } else { Meaning::Register(kind, crate::engine::tex::UNNUMBERED) };
            self.define(name, meaning, by, DefMode::Declare, span);
            // tex.web § 1224
            if constant {
                let most = Num::range(0, what.last(self.out.plugins.engine).map_or(value::MAX_INT, |(most, _)| most));
                let num = range.and_then(|n| n.meet(&most)).unwrap_or(most);
                self.env.set_value_in_place(name, Value::interval(crate::engine::value::Quantity::Int, num));
            }
            let mut held = Value::Unknown;
            if !matches!(kind, RegKind::Char | RegKind::MathChar | RegKind::UMathChar)
                && let Some(num) = range
            {
                let value = self.interval_register_value(kind, num);
                self.env.set_value_in_place(name, value.clone());
                held = value;
            }
            // tex.web § 1224
            let at = self.register_number_sym(name);
            let value = range.map_or(Value::Unknown, |num| Value::interval(crate::engine::value::Quantity::Int, num));
            self.env.set_value(at, value, global);
            match (constant, fresh) {
                (true, _) => {}
                (_, true) => self.make_cell(name, kind, held, global),
                _ => self.share_number(name, true, global),
            }
            return;
        };
        let global = self.prefixes.global;
        self.define(name, Meaning::Register(kind, index as u16), by, DefMode::Declare, span);
        if matches!(kind, RegKind::Char | RegKind::MathChar | RegKind::UMathChar) {
            self.env.set_value(name, Value::Int(index), global);
        }
    }

    pub fn assign_register(&mut self, name: Sym, kind: RegKind, span: Span) {
        // tex.web § 1224, tex.web § 405
        crate::analysis::observe::arg_type(self, span, crate::analysis::roles::Ty::Reg(kind));
        self.note_variable(name, span);
        self.read_equals();
        let value = self.scan_register_value(kind);
        let kept = self.scanned_kept(kind, &value);
        let global = self.take_global();
        let target = self.storage(name);
        if target == name {
            self.write_shared(name, &value, global);
        }
        self.assign_through(name, target, value, global, span);
        self.keep_expr(kept.map(|a| (a.expr, a.value)), target);
    }

    pub(super) fn scanned_kept(&mut self, kind: RegKind, value: &Value) -> Option<crate::engine::env::Scanned> {
        let scanned = self.amb.take()?;
        (kind == RegKind::Count && value.as_int() == Some(scanned.value) && self.env.retract(&scanned))
            .then_some(scanned)
    }

    pub(super) fn keep_expr(&mut self, kept: Option<(Rc<crate::engine::env::Expr>, i64)>, target: Sym) {
        let Some((expr, value)) = kept else { return };
        let amb = crate::engine::env::Amb::Int(expr);
        let holds = self.env.peek(target.0).is_some_and(|b| b.value.as_int() == Some(value));
        self.env.set_amb(target, amb, holds);
    }

    pub(super) fn scan_register_value(&mut self, kind: RegKind) -> Value {
        let value = match kind {
            RegKind::Dimen => self.scan_dimen().map_or_else(|| self.scanned_abs(true), Value::Dimen),
            RegKind::Skip | RegKind::MuSkip => {
                self.scan_glue_hull(kind == RegKind::MuSkip).value(kind == RegKind::MuSkip)
            }
            RegKind::Toks => Value::Toks(self.read_toks_list()),
            _ => self.scan_number().map_or_else(|| self.scanned_abs(false), Value::Int),
        };
        value::trap_zero_glue(value)
    }

    /// tex.web § 477, tex.web § 403
    pub fn scan_left_brace(&mut self) -> bool {
        while let Some(token) = self.next_x_token() {
            match token.tok {
                Tok::Chr(_, Catcode::Space) => {}
                Tok::Chr(_, Catcode::Begin) => return true,
                Tok::Cs(sym) if self.env.meaning(sym).is_relax() => {}
                Tok::Cs(sym) if matches!(self.env.meaning(sym), Meaning::Char(_, Catcode::Begin)) => return true,
                _ => {
                    self.unread(token);
                    return false;
                }
            }
        }
        false
    }

    /// tex.web § 403
    pub(super) fn open_text(&mut self) -> bool {
        // tex.web § 473
        let outer = std::mem::replace(&mut self.scanner, crate::analysis::machine::Scanner::Absorbing);
        let open = self.scan_left_brace()
            || self.next_token().is_some_and(|token| self.insert_left_brace(token) && self.next_token().is_some());
        self.scanner = outer;
        open
    }

    /// tex.web § 403
    fn insert_left_brace(&mut self, token: Token) -> bool {
        self.unread(token);
        let known = match token.tok {
            Tok::Cs(sym) => !matches!(self.env.meaning(sym), Meaning::Unknown),
            Tok::Chr(c, _) => !crate::engine::tex::is_unknown_char(c),
            _ => false,
        };
        if known {
            let text = "Missing { inserted: a text in braces is expected here".into();
            self.diagnose(Code::MissingLeftBrace, token.span, text);
            self.unread_uncounted(Token::new(Tok::Chr('{', Catcode::Begin), token.span));
        }
        known
    }

    /// tex.web § 1279, tex.web § 477
    pub(super) fn read_expanded_text(&mut self) -> Option<(Vec<Token>, Vec<Token>)> {
        if !self.open_text() {
            return None;
        }
        let at = self.position_span();
        self.unread_uncounted(Token::new(Tok::Chr('{', Catcode::Begin), at));
        let raw = self.read_general_text();
        let end = Token::new(Tok::Chr('}', Catcode::End), at);
        self.push_tokens(raw.iter().copied().chain([end]).collect());
        // tex.web § 1279
        Some((raw, self.reread_braced(|m| m.scan_expanded_body(false))))
    }

    /// tex.web § 1226
    pub(crate) fn read_toks_value(&mut self) -> Vec<Token> {
        self.read_toks_list().to_vec()
    }

    pub(crate) fn read_toks_list(&mut self) -> Rc<[Token]> {
        while let Some(token) = self.next_non_blank_x_token() {
            let Some(sym) = token.cs() else {
                self.unread(token);
                break;
            };
            match self.env.meaning(sym) {
                meaning if meaning.is_relax() => continue,
                Meaning::Primitive(Primitive::Register(RegKind::Toks)) => {
                    let Some(index) = self.scan_named(Names::Register, token.span) else {
                        return Rc::from([self.unknown_text(Unk::Any, token.span)]);
                    };
                    let source = self.register_sym(RegKind::Toks, index);
                    return self.list_of(source, token.span);
                }
                Meaning::Register(RegKind::Toks, _) => {
                    let storage = self.storage(sym);
                    return self.list_of(storage, token.span);
                }
                // tex.web § 1227
                Meaning::Primitive(p) if Self::extra_level(p) == Some(RegKind::Toks) => {
                    let value = self.extra_quantity(p, sym).unwrap_or(Value::Unknown);
                    return self.toks_in(value, self.env.identity(sym), token.span).into();
                }
                _ => {
                    self.unread(token);
                    break;
                }
            }
        }
        self.read_general_text().into()
    }

    pub fn read_general_text(&mut self) -> Vec<Token> {
        let outer = std::mem::replace(&mut self.scanner, crate::analysis::machine::Scanner::Absorbing);
        let id = self.scan_begin();
        let mut text = self.read_general_text_absorbing();
        if self.scan_end(id) {
            text.push(self.unknown_text(Unk::Any, self.position_span()));
        }
        self.scanner = outer;
        text
    }

    pub(crate) fn read_general_text_absorbing(&mut self) -> Vec<Token> {
        loop {
            let Some(token) = self.next_token() else { return Vec::new() };
            match token.tok {
                Tok::Chr(_, Catcode::Space) => continue,
                Tok::Chr(_, Catcode::Begin) => {
                    self.unread_uncounted(token);
                    let body = self.read_undelimited();
                    // tex.web § 120
                    if body.len() >= self.cfg.limits.held_tokens {
                        self.halt_capacity("main memory");
                    }
                    return body;
                }
                Tok::Cs(sym) => match self.env.meaning(sym) {
                    Meaning::Primitive(Primitive::Relax) => continue,
                    // tex.web §§ 473, 403
                    Meaning::Char(c, Catcode::Begin) => {
                        self.unread_uncounted(Token::new(Tok::Chr(c, Catcode::Begin), token.span));
                        continue;
                    }
                    meaning if self.expandable_meaning(&meaning) || self.undefined_name(sym) => {
                        self.fast.many = true;
                        if !self.step_read(token) {
                            return Vec::new();
                        }
                    }
                    _ if self.insert_left_brace(token) => {}
                    _ => return vec![self.unknown_text(Unk::Any, token.span)],
                },
                _ if self.insert_left_brace(token) => {}
                _ => return vec![self.unknown_text(Unk::Any, token.span)],
            }
        }
    }

    pub(super) fn toks_member(&mut self, sym: Sym, set: Rc<[Value]>, span: Span) -> Vec<Token> {
        let Some(lists) = Value::OneOf(set.clone()).token_lists() else {
            return vec![self.unknown_text(Unk::Any, span)];
        };
        let storage = self.storage(sym);
        let named = self.env.slot(storage).is_some_and(|b| matches!(&b.value, Value::OneOf(s) if Rc::ptr_eq(s, &set)));
        self.scratch.owning = named.then(|| (storage, self.env.stamp_of(storage)));
        let token = self.one_of(lists, span);
        self.scratch.owning = None;
        vec![token]
    }

    /// tex.web § 232
    pub(super) fn toks_of(&mut self, sym: Sym, span: Span) -> Vec<Token> {
        let value = match self.env.get(sym) {
            Some(b) if matches!(b.value, Value::OneOf(_)) => b.value.clone(),
            Some(_) => self.env.value(sym),
            None => self.unseen_register(RegKind::Toks, sym),
        };
        self.toks_in(value, sym, span)
    }

    fn list_of(&mut self, sym: Sym, span: Span) -> Rc<[Token]> {
        match self.env.value(sym) {
            Value::Toks(list) => list,
            _ => self.toks_of(sym, span).into(),
        }
    }

    fn toks_in(&mut self, value: Value, sym: Sym, span: Span) -> Vec<Token> {
        match value {
            Value::Toks(toks) => toks.to_vec(),
            Value::OneOf(set) => self.toks_member(sym, set, span),
            _ => vec![self.unknown_text(Unk::Any, span)],
        }
    }

    pub(crate) fn combine_toks(&mut self, how: crate::engine::builtins::Combine, span: Span) {
        let Some(token) = self.next_x_token() else { return };
        let target = match token.cs().map(|sym| (sym, self.env.meaning(sym))) {
            Some((sym, Meaning::Register(RegKind::Toks, _))) => Some(self.storage(sym)),
            Some((sym, Meaning::Primitive(Primitive::TokensParameter))) => Some(sym),
            _ => {
                self.unread(token);
                self.scan_named(Names::Register, span).map(|n| self.register_sym(RegKind::Toks, n))
            }
        };
        let spread = target.is_none().then(|| self.take_index()).flatten();
        let Some(next) = self.next_non_blank_x_token() else { return };
        let braced = self.category_of(next) == Some(Catcode::Begin);
        let list = matches!(
            next.cs().map(|s| self.env.meaning(s)),
            Some(Meaning::Register(RegKind::Toks, _) | Meaning::Primitive(Primitive::TokensParameter))
        );
        if braced || list {
            self.unread(next);
        }
        let mut more = match braced || list {
            true => self.read_toks_list(),
            false => match self.scan_named(Names::Register, next.span) {
                Some(n) => {
                    let source = self.register_sym(RegKind::Toks, n);
                    self.list_of(source, next.span)
                }
                None => Rc::from([self.unknown_text(Unk::Any, next.span)]),
            },
        };
        if braced && how.expand {
            more = self.expand_tokens(more).into();
        }
        let Some(target) = target else {
            return self.weaken_registers(RegKind::Toks, spread.as_deref(), Value::Unknown, how.global);
        };
        if more.is_empty() {
            return;
        }
        let old = self.toks_of(target, span);
        // textoken.c, probed: a list that grows in place ignores `\global` unless an outer group set it.
        self.env.memo_odd();
        let own = self.env.own_level(target);
        let refers = old.is_empty() && !braced;
        let in_place = refers || !old.is_empty() && !self.env.shares_list(target);
        if refers && self.env.group_level() > 0 && own != Some(true) && (!how.global || own.is_none()) {
            let both = Value::Toks(Rc::from([])).join(&Value::Toks(more.clone()), self.env.sets);
            self.env.set_value(target, both, true);
        }
        let list = match refers {
            true => more,
            false => (if how.front { [&more[..], &old[..]] } else { [&old[..], &more[..]] }).concat().into(),
        };
        let new = Value::Toks(list);
        if how.global && in_place && own.is_none() {
            self.env.weaken(target, &new, Value::Toks(Rc::from([])), true);
        }
        let global = how.global && !(in_place && own != Some(false));
        self.assign(target, new, global, span);
    }

    /// tex.web § 1224
    pub(super) fn assign_numbered_register(&mut self, kind: RegKind, span: Span) {
        let index = self.scan_named(Names::Register, span);
        let spread = index.is_none().then(|| self.take_index());
        self.clear_abs();
        self.abs_from = None;
        let target = index.map(|n| self.register_sym(kind, n));
        let spread = spread.flatten();
        self.read_equals();
        let value = self.scan_register_value(kind);
        let kept = self.scanned_kept(kind, &value).map(|a| (a.expr, a.value));
        let global = self.take_global();
        if let (None, Some((expr, _))) = (target, &kept) {
            self.env.settle_amb(&crate::engine::env::Amb::Int(expr.clone()));
        }
        match target {
            Some(target) => {
                self.assign(target, value, global, span);
                self.keep_expr(kept, target);
            }
            None if self.cutting() => {}
            None => self.weaken_registers(kind, spread.as_deref(), value, global),
        }
    }

    pub(super) fn arithmetic(&mut self, op: Arith, span: Span) {
        let Some((via, target, kind, spread)) = self.read_register(op) else { return };
        let Some((via, target)) = via.zip(target) else {
            self.scan_keyword("by");
            match kind {
                RegKind::Toks => {}
                RegKind::Skip | RegKind::MuSkip if matches!(op, Arith::Advance) => {
                    self.scan_glue(kind == RegKind::MuSkip);
                }
                RegKind::Dimen if matches!(op, Arith::Advance) => {
                    self.scan_dimen();
                }
                _ => {
                    self.scan_number();
                }
            }
            let global = self.take_global();
            if self.cutting() {
                return;
            }
            return self.weaken_registers(kind, spread.as_deref(), Value::Unknown, global);
        };
        // tex.web § 1236
        self.scan_keyword("by");
        let old = match self.env.amb(target).filter(|_| kind == RegKind::Count && self.env.symbolic()) {
            Some(crate::engine::env::Amb::Int(expr)) => Some(expr),
            _ => None,
        };
        self.env.quiet(old.is_some());
        // tex.web § 222
        let current = match self.env.get(target) {
            Some(_) => self.env.value(target),
            None => self.unseen_register(kind, target),
        };
        let mut kept = None;
        let cur_form = self.env.get(target).map_or(current.form(), |b| b.value.form());
        let value = match kind {
            // tex.web § 1240
            RegKind::Skip | RegKind::MuSkip => {
                let mu = kind == RegKind::MuSkip;
                let result = match op {
                    Arith::Advance => {
                        let by = self.scan_glue_hull(mu);
                        let hull = match &current {
                            Value::Glue(g) | Value::MuGlue(g) => Some(value::GlueHull::exact(g)),
                            Value::GlueNum { hull, .. } => Some(**hull),
                            _ => None,
                        };
                        match (glue_of(&current), by.glue()) {
                            (Some(a), Some(b)) => Some(add_glue(a, b)),
                            _ => {
                                let value = hull.map_or(Value::Unknown, |h| h.add(&by).value(mu));
                                let (value, global) = (value::trap_zero_glue(value), self.take_global());
                                if via == target {
                                    self.write_shared(target, &value, global);
                                }
                                return self.assign_from_old(via, target, value, global, span);
                            }
                        }
                    }
                    _ => match (glue_of(&current), self.scan_number()) {
                        // tex.web § 1240
                        (Some(a), Some(n)) => scale_glue(a, n, op).or_else(|| {
                            self.diagnose(Code::ArithmeticOverflow, span, "Arithmetic overflow".into());
                            Some(a)
                        }),
                        _ => None,
                    },
                };
                match result {
                    Some(g) if mu => Value::MuGlue(g),
                    Some(g) => Value::Glue(g),
                    None => Value::Unknown,
                }
            }
            RegKind::Dimen => {
                let (cur, cur_x) = self.current_abs(target, &current);
                let n = match op {
                    Arith::Advance => self.scan_dimen(),
                    _ => self.scan_number(),
                };
                let (operand, operand_x) = self.scanned_abs_num(n);
                let form = self.scanned_form(n, operand);
                let value = self.abs_arith(Quantity::Dimen, cur, cur_x, operand, operand_x, op, span);
                arith_form(value, (cur, cur_form), (operand, form), op)
            }
            _ => {
                let (cur, cur_x) = self.current_abs(target, &current);
                self.env.quiet(false);
                let n = self.scan_number();
                let by = n.and_then(|n| self.scanned_kept(kind, &Value::Int(n)));
                let (operand, operand_x) = self.scanned_abs_num(n);
                let form = self.scanned_form(n, operand);
                let value = self.abs_arith(Quantity::Int, cur, cur_x, operand, operand_x, op, span);
                let value = arith_form(value, (cur, cur_form), (operand, form), op);
                if old.is_some() || by.is_some() {
                    use crate::engine::env::Expr;
                    let side = |e: Option<Rc<Expr>>, n: Option<i64>| e.or_else(|| n.map(|n| Rc::new(Expr::Const(n))));
                    let sides = side(old.clone(), current.as_int()).zip(side(by.as_ref().map(|a| a.expr.clone()), n));
                    kept = match (sides, value.as_int()) {
                        (Some((a, b)), Some(v)) => Some((Rc::new(Expr::Op(op, a, b)), v)),
                        _ => {
                            for e in old.iter().chain(by.as_ref().map(|a| &a.expr)) {
                                self.env.settle_amb(&crate::engine::env::Amb::Int(e.clone()));
                            }
                            None
                        }
                    };
                }
                value
            }
        };
        self.env.quiet(false);
        let value = value::trap_zero_glue(value);
        let global = self.take_global();
        if via == target {
            self.write_shared(target, &value, global);
        }
        self.assign_from_old(via, target, value, global, span);
        self.keep_expr(kept, target);
    }

    pub(super) fn current_abs(
        &mut self,
        target: Sym,
        current: &Value,
    ) -> (Option<Num>, Option<crate::engine::value::Exacts>) {
        if let Value::Int(n) = *current {
            return (Some(Num::exact(n)), Some(smallvec::smallvec![n]));
        }
        let (num, exact) = match self.env.get(target) {
            Some(_) => (self.env.num(target).map(|(_, n)| n), self.env.get(target).and_then(|b| b.value.exact_ints())),
            None => (current.num().map(|(_, n)| n), current.exact_ints()),
        };
        let num =
            num.or_else(|| matches!(current, Value::Unknown).then(|| Num::range(value::WORD_MIN, value::WORD_MAX)));
        (num, exact)
    }

    pub(super) fn scanned_abs_num(&mut self, n: Option<i64>) -> (Option<Num>, Option<crate::engine::value::Exacts>) {
        match n {
            Some(n) => (Some(Num::exact(n)), Some(smallvec::smallvec![n])),
            None => (self.abs.take(), self.abs_exact.take()),
        }
    }

    /// tex.web § 1237
    fn no_register(&mut self, token: Token) -> Option<String> {
        let Some(sym) = token.cs().or_else(|| self.active_cs(token)) else {
            return match token.tok {
                Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c) => None,
                Tok::Chr(c, cat) => Some(char_meaning_text(c, cat)),
                _ => None,
            };
        };
        let register = match self.env.meaning(sym) {
            Meaning::Register(kind, _) if !kind.is_constant() && kind != RegKind::Toks => return None,
            Meaning::Register(..) => false,
            Meaning::Primitive(Primitive::TokensParameter | Primitive::Register(RegKind::Toks)) => false,
            Meaning::Primitive(p) => p.is_parameter() || matches!(p, Primitive::Register(_)),
            Meaning::Undefined | Meaning::Unknown | Meaning::Macro(_) => return None,
            Meaning::Char(..) => false,
        };
        let text = self.meaning_text(sym);
        // tex.web §§ 1242-1246
        let name = text.trim_start_matches(|c: char| !c.is_ascii_alphabetic());
        let own = crate::engine::builtins::owned(name).is_some() || crate::engine::builtins::always_global(name);
        (!register || own).then_some(text)
    }

    #[allow(clippy::type_complexity)]
    pub(super) fn read_register(&mut self, op: Arith) -> Option<(Option<Sym>, Option<Sym>, RegKind, Option<Vec<Num>>)> {
        // tex.web § 1237, tex.web § 370
        let token = loop {
            self.skip_spaces();
            let token = self.peek()?;
            match token.cs().or_else(|| self.active_cs(token)) {
                Some(sym) if self.undefined_name(sym) => {
                    self.next_token();
                    self.undefined(sym, token.span, true);
                }
                Some(sym) if self.expandable(sym) => {
                    if !self.step() {
                        return None;
                    }
                }
                _ => break token,
            }
        };
        if let Some(named) = self.no_register(token) {
            if let Some(sym) = token.cs() {
                self.note_variable(sym, token.span);
            }
            self.next_token();
            self.take_global();
            let after = match op {
                Arith::Advance => "advance",
                Arith::Multiply => "multiply",
                Arith::Divide => "divide",
            };
            let text = format!("You can't use `{named}' after \\{after}");
            self.diagnose(Code::MisusedCommand, token.span, text);
            return None;
        }
        if let Some(sym) = token.cs().or_else(|| self.active_cs(token))
            && let Some(Primitive::Register(kind)) = self.env.meaning(sym).prim()
        {
            self.next_token();
            let index = self.scan_named(Names::Register, token.span);
            let spread = index.is_none().then(|| self.take_index()).flatten();
            self.clear_abs();
            self.abs_from = None;
            let target = index.map(|n| self.register_sym(kind, n));
            return Some((target, target, kind, spread));
        }
        let sym = self.read_cs()?;
        self.note_variable(sym, token.span);
        let sym = self.env.identity(sym);
        let kind = match self.env.meaning(sym) {
            Meaning::Register(kind, _) => return Some((Some(sym), Some(self.storage(sym)), kind, None)),
            Meaning::Primitive(Primitive::DimenParameter) => RegKind::Dimen,
            Meaning::Primitive(Primitive::GlueParameter { mu: false }) => RegKind::Skip,
            Meaning::Primitive(Primitive::GlueParameter { mu: true }) => RegKind::MuSkip,
            _ => match self.env.value(sym) {
                Value::Dimen(_) => RegKind::Dimen,
                Value::Glue(_) => RegKind::Skip,
                Value::MuGlue(_) => RegKind::MuSkip,
                _ => RegKind::Count,
            },
        };
        Some((Some(sym), Some(sym), kind, None))
    }

    /// tex.web §§ 1232, 1244
    pub(crate) fn limited(
        &mut self,
        named: Sym,
        target: Sym,
        limit: Limit,
        value: Option<i64>,
        span: Span,
    ) -> Option<Value> {
        let Some(value) = value else {
            if matches!(limit, Limit::Fixed(_)) {
                return None;
            }
            let old = match self.env.get(target) {
                Some(_) => {
                    self.env.num(target).map(|(_, n)| n).unwrap_or_else(|| Num::range(value::WORD_MIN, value::WORD_MAX))
                }
                None => Num::exact(limit.start().unwrap_or(0)),
            };
            let (lo, hi) = limit.reach();
            let num = old.join(&Num::range(lo, hi));
            return Some(if num.lo == num.hi { Value::Int(num.lo) } else { Value::interval(Quantity::Int, num) });
        };
        let taken = limit.take(value);
        match taken {
            Taken::Yes => return Some(Value::Int(value)),
            Taken::Recomposed(stored) => return Some(Value::Int(stored)),
            _ => {}
        }
        let name = self.name(named).to_string();
        let (severity, code) = match limit {
            Limit::Fixed(_) => (Severity::Info, Code::ReadOnlyParameter),
            _ => (Severity::Warning, Code::InvalidCode),
        };
        self.diagnose_as(severity, code, span, limit.refusal(&name, value));
        match taken {
            Taken::Instead(stored) => Some(Value::Int(stored)),
            _ => None,
        }
    }

    /// tex.web § 1232
    pub(super) fn valid_code(&mut self, name: &str, n: i64, (most, signed): (i64, bool), span: Span) -> i64 {
        if n <= most && (n >= 0 || signed) {
            return n;
        }
        let text = format!("invalid code ({n}) for \\{name}, which takes at most {most}. 0 is used");
        self.diagnose(Code::InvalidCode, span, text);
        0
    }

    /// tex.web § 1232, LuaTeX manual § 2.2
    pub(super) fn code_limit(&self, table: CodeTable) -> (i64, bool) {
        let unicode = self.out.plugins.engine.has_unicode_math();
        match table {
            CodeTable::Lower | CodeTable::Upper if unicode => (0x10_ffff, false),
            CodeTable::Lower | CodeTable::Upper => (255, false),
            CodeTable::Space => (0x7fff, false),
            CodeTable::Math => (MATH_CODE_MAX, false),
            CodeTable::Delimiter => (0xff_ffff, true),
            CodeTable::PreBreak | CodeTable::PostBreak | CodeTable::Kansuji => (crate::engine::value::MAX_INT, true),
            CodeTable::Xsp | CodeTable::InhibitXsp => (3, false),
        }
    }
}

fn cell_in(link: &Value) -> Option<Sym> {
    match link {
        Value::Toks(toks) => toks.first()?.cs(),
        _ => None,
    }
}
