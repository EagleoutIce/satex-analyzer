//! TeX's modes (tex.web §§ 211-216). The run keeps the set of modes it may be in, joins paths to their union and
//! decides a test only where all agree.

use crate::analysis::facts::{Overfull, Severity, Wide};
use crate::analysis::machine::{Machine, Step};
use crate::engine::builtins::{BoxCmd, Cond, Material, ModeCmd, Primitive};
use crate::engine::env::GroupKind;
use crate::engine::exec::Names;
use crate::engine::linebreak::{EJECT_PENALTY, INF_PENALTY};
use crate::engine::tex::{Catcode, Meaning, Span, Sym, Tok, Token};
use crate::engine::value::{GlueHull, Scaled, Value};
pub use satex_tex::engine::mode::*;
use std::rc::Rc;

const ALIGN_MODES: Modes = Modes(Modes::INTERNAL_VERTICAL.0 | Modes::RESTRICTED_HORIZONTAL.0);

/// Every access counts a look: a run that ends at its starting count never used the value, so its effect holds for any.
/// The count only grows ([`Looked::adopt`]), and [`Looked::peek`] does not count.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Looked<T> {
    value: T,
    looks: std::cell::Cell<u64>,
    #[serde(default)]
    ends: std::cell::Cell<u64>,
    shared: std::cell::RefCell<Option<(u64, std::rc::Rc<T>)>>,
}

impl<T: Clone> Clone for Looked<T> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            looks: self.looks.clone(),
            ends: self.ends.clone(),
            shared: self.shared.clone(),
        }
    }

    fn clone_from(&mut self, other: &Self) {
        self.value.clone_from(&other.value);
        self.looks.set(other.looks());
        self.ends.set(other.ends());
        let (mine, theirs) = (self.shared.get_mut(), other.shared.borrow());
        let same = matches!((&*mine, &*theirs), (Some(a), Some(b)) if a.0 == b.0 && std::rc::Rc::ptr_eq(&a.1, &b.1));
        if !same {
            mine.clone_from(&theirs);
        }
    }
}

impl<T> Looked<T> {
    pub fn new(value: T) -> Self {
        Self { value, looks: Default::default(), ends: Default::default(), shared: Default::default() }
    }

    pub fn shared(&self) -> std::rc::Rc<T>
    where
        T: Clone,
    {
        let mut kept = self.shared.borrow_mut();
        match &*kept {
            Some((looks, value)) if *looks == self.looks() => value.clone(),
            _ => kept.insert((self.looks(), std::rc::Rc::new(self.value.clone()))).1.clone(),
        }
    }

    pub fn shares(&self, other: &std::rc::Rc<T>) -> bool {
        matches!(&*self.shared.borrow(), Some((looks, value)) if *looks == self.looks() && std::rc::Rc::ptr_eq(value, other))
    }

    pub fn peek(&self) -> &T {
        &self.value
    }

    pub fn looks(&self) -> u64 {
        self.looks.get()
    }

    pub fn end(&self) -> &T {
        self.ends.set(self.ends.get() + 1);
        &self.value
    }

    pub fn ends(&self) -> u64 {
        self.ends.get()
    }

    pub fn touch(&self) {
        self.looks.set(self.looks.get() + 1);
    }

    /// Runs until it is put back see another list, so neither swap counts as a look.
    pub fn set_aside(&mut self, value: T) -> T {
        self.shared.take();
        std::mem::replace(&mut self.value, value)
    }

    /// Keeps the larger count, so that no earlier run misses a look.
    pub fn adopt(&mut self, other: &Self)
    where
        T: Clone,
    {
        self.value.clone_from(&other.value);
        self.looks.set(self.looks().max(other.looks()) + 1);
        self.ends.set(self.ends().max(other.ends()) + 1);
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Looked<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.value.fmt(f)
    }
}

impl<T> std::ops::Deref for Looked<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.touch();
        &self.value
    }
}

impl<T> std::ops::DerefMut for Looked<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.touch();
        &mut self.value
    }
}

/// tex.web § 752
const ACCENTED: i64 = -1;

const RADICAL: u32 = 1 << 24;

const UNDER: [&str; TAIL] = ["u0", "u1", "u2", "u3"];

const NOAD: i8 = 15;

const INS: i8 = 4;
/// `\lastnodetype` of a mark.
const MARK: i8 = 5;

const ADJUST: i8 = 6;

const WHATSIT: i8 = 9;

const MATH_NODE: i8 = 10;

const BOUNDARY: i8 = -2;

pub(crate) const LOCAL_PAR: i8 = -1;

const ITEM_CHAR: i64 = -1;

const ITEM_OTHER: i64 = -2;

const ITEM_HBOX: i64 = -3;

const ITEM_VBOX: i64 = -4;

const ROW: &str = "\u{4}row";

impl Machine<'_> {
    fn row_shape(&mut self, sizes: &[Scaled]) -> Sym {
        let mut name = String::from(ROW);
        for size in sizes {
            let _ = std::fmt::Write::write_fmt(&mut name, format_args!(" {size}"));
        }
        self.out.interner.intern(&name)
    }

    /// tex.web § 809
    fn row_dims(&self, shape: Option<Sym>, col: Option<u16>) -> [Dim; 3] {
        let size = |i: usize| {
            let text = shape.and_then(|s| self.name(s).strip_prefix(ROW)?.split_whitespace().nth(i));
            text.and_then(|t| t.parse().ok()).map_or(Dim::ANY, Dim::exact)
        };
        match col {
            None => [size(0), size(1), size(2)],
            Some(col) => [size(3 + usize::from(col)), size(1).join(Dim::exact(0)), size(2).join(Dim::exact(0))],
        }
    }
}

/// tex.web § 970
pub(crate) const BREAKS: u16 = 4;

/// tex.web §§ 1159, 1176
const SUP: u16 = 8;

const NO_SUP: u16 = 16;

const SUB: u16 = 32;

const NO_SUB: u16 = 64;

const OP: u16 = 128;

const NO_OP: u16 = 256;

const NOAD_BITS: u16 = SUP | NO_SUP | SUB | NO_SUB | OP | NO_OP;

const BARE: u16 = NO_SUP | NO_SUB | NO_OP;

const FACTS: [&str; 29] = [
    "first", "solid", "last", "one", "lw", "lh", "ld", "lmk", "ln", "lead", "calm", "held", "nh", "nd", "node", "vl",
    "row", "item", "u1", "u2", "u3", "lig", "dir", "wr", "brk", "boxes", "vshrink", "hshrink", "ends",
];

fn fact_index(which: &str) -> usize {
    let at = FACTS.iter().position(|f| std::ptr::eq(*f, which));
    at.or_else(|| FACTS.iter().position(|f| *f == which)).expect("a box fact")
}

const BOX_SLOTS: [&str; 4] = ["wd", "ht", "dp", "facts"];

/// A box register's slots while `\setbox` writes them, each once at the end.
#[derive(Clone, Debug)]
pub(crate) struct BoxStage {
    n: i64,
    global: Option<bool>,
    dims: Option<[Value; 3]>,
    facts: [Value; FACTS.len()],
}

type Kept = ([Last; TAIL], bool, [u8; 2], Breaks, [Shrinks; 2], Vec<Value>);

const LIST_FACTS: [&str; 6] = ["vl", "nh", "nd", "first", "solid", "dir"];

/// tex.web § 463
const DEFAULT_RULE: Scaled = 2 * crate::engine::value::UNIT / 5;

/// tex.web §§ 1015, 1017
const OUTPUT_BOX: i64 = 255;

/// tex.web § 1142
const EQNO: u8 = 1;

const LEQNO: u8 = 4;

/// tex.web § 1145
const DISPLAY: u8 = 5;

const LEADERS: u8 = 2;

const SHIPPED: u8 = 3;

/// tex.web § 774
const ENTRY: u8 = 0x80;

/// How a box register is read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fetch {
    /// It is void then, without a save-stack entry (tex.web § 1079).
    Take,
    Copy,
    /// `\vsplit`
    Split,
}

/// tex.web § 1071
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoxContext {
    Direct,
    Shift(Dim),
    Set { register: Option<i64>, global: bool, within: Option<[(i64, i64); 2]> },
    Leaders,
    Ship,
}

impl Machine<'_> {
    pub(crate) fn unknown_digits_token(&mut self, span: Span) -> Token {
        let meaning = Meaning::Char(crate::engine::tex::UNKNOWN_CHAR, crate::engine::tex::Catcode::Other);
        if self.env.meaning(self.unknown_digits) != meaning {
            self.env.set(self.unknown_digits, crate::engine::env::Binding::builtin(meaning), true);
        }
        Token::new(Tok::Cs(self.unknown_digits), span)
    }

    pub(crate) fn is_unknown_marker(&self, sym: Sym) -> bool {
        sym == self.unknown || self.is_unknown_digits(sym) || self.is_unknown_name(sym)
    }

    pub(crate) fn text_length(&self, tokens: &[Token]) -> (usize, Option<usize>) {
        let mut min = 0;
        let mut bounded = true;
        for t in tokens {
            match t.tok {
                Tok::Cs(sym) if self.is_unknown_digits(sym) && !self.is_more_digits(sym) => {
                    min += 1;
                    bounded = false;
                }
                Tok::Cs(sym) if self.is_unknown_marker(sym) => bounded = false,
                _ => min += 1,
            }
        }
        (min, bounded.then_some(min))
    }

    pub(crate) fn has_unknown(&self, tokens: &[Token]) -> bool {
        tokens.iter().any(|t| match t.tok {
            Tok::Cs(sym) => self.is_unknown_marker(sym),
            _ => false,
        })
    }
}

/// tex.web § 230
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoxState {
    Void,
    HBox,
    VBox,
    Unknown,
}

impl Machine<'_> {
    pub(crate) fn box_key(&mut self, which: &'static str, n: i64) -> Sym {
        self.intern_keyed((crate::engine::tex::KeyKind::Box, crate::engine::tex::StaticText(which), n as u64), |s| {
            use std::fmt::Write;
            _ = write!(s, "\u{4}box.{which}.{n}");
        })
    }

    pub(crate) fn box_dimen_name(&self, by: Sym) -> &'static str {
        match self.name(self.env.identity(by)) {
            "wd" => "wd",
            "ht" => "ht",
            _ => "dp",
        }
    }

    fn box_sym(&mut self, n: i64) -> Sym {
        self.register_sym(crate::engine::tex::RegKind::Box, n)
    }

    pub(super) fn box_staged<R>(&mut self, n: Option<i64>, f: impl FnOnce(&mut Self) -> R) -> R {
        self.box_stage_open(n);
        let out = f(self);
        self.box_commit();
        out
    }

    /// [`Machine::box_commit`] must follow, with no return between.
    pub(super) fn box_stage_open(&mut self, n: Option<i64>) {
        self.box_commit();
        if let Some(n) = n {
            let stage = BoxStage { n, global: None, dims: None, facts: Default::default() };
            self.scratch.box_stage = Some(Box::new(stage));
        }
    }

    fn box_stage(&mut self, n: i64) -> Option<&mut BoxStage> {
        self.scratch.box_stage.as_deref_mut().filter(|s| s.n == n && s.global.is_some())
    }

    /// tex.web § 1077
    pub(super) fn box_commit(&mut self) {
        let Some(stage) = self.scratch.box_stage.take() else { return };
        let BoxStage { n, global: Some(global), dims, facts } = *stage else { return };
        let facts = match facts.iter().all(|v| matches!(v, Value::Unknown)) {
            true => Value::Unknown,
            false => Value::Facts(Rc::from(facts)),
        };
        let given = dims.is_some();
        let dims = dims.unwrap_or_default();
        for (k, (which, value)) in BOX_SLOTS.into_iter().zip(dims.into_iter().chain([facts])).enumerate() {
            let key = self.box_key(which, n);
            if (k < 3 && given) || !matches!(value, Value::Unknown) || self.env.get(key).is_some() {
                self.env.set_value(key, value, global);
            }
        }
    }

    fn box_fact_raw(&mut self, n: i64, which: &str) -> Value {
        self.box_commit();
        let i = fact_index(which);
        let key = self.box_key("facts", n);
        match self.env.read_value(key).map(|b| &b.value) {
            Some(Value::Facts(f)) => f.get(i).cloned().unwrap_or(Value::Unknown),
            _ => Value::Unknown,
        }
    }

    pub(crate) fn box_fact(&mut self, n: i64, which: &str) -> Value {
        match self.box_fact_raw(n, which) {
            Value::Num { .. } | Value::OneOf(_) => Value::Unknown,
            v => v,
        }
    }

    pub(crate) fn box_state(&mut self, n: i64) -> BoxState {
        let sym = self.box_sym(n);
        let value = self.env.get(sym).map(|b| b.value.clone());
        match value {
            None if self.any_register_written(crate::engine::tex::RegKind::Box, Some(n)) => BoxState::Unknown,
            None => BoxState::Void,
            Some(Value::Int(0)) => BoxState::Void,
            Some(Value::Int(1)) => BoxState::HBox,
            Some(Value::Int(2)) => BoxState::VBox,
            Some(_) => BoxState::Unknown,
        }
    }

    /// tex.web §§ 1077, 1079
    pub(crate) fn weaken_boxes(&mut self, global: bool) {
        self.weaken_registers(crate::engine::tex::RegKind::Box, None, Value::Unknown, global);
        self.weaken_box_dimens(None, global);
    }

    /// tex.web § 1241
    pub(crate) fn weaken_boxes_within(&mut self, within: [(i64, i64); 2], global: bool) {
        let range = within.map(|(lo, hi)| crate::engine::value::Num::range(lo, hi));
        self.weaken_registers(crate::engine::tex::RegKind::Box, Some(&range), Value::Unknown, global);
        self.box_commit();
        let targets: Vec<Sym> = (self.bound_shaped("\u{4}box.", "").into_iter())
            .filter(|&s| {
                let name = self.name(s);
                name.strip_prefix("\u{4}box.")
                    .and_then(|rest| rest.rsplit_once('.'))
                    .and_then(|(_, n)| n.parse::<i64>().ok())
                    .is_some_and(|n| within.iter().any(|&(lo, hi)| lo <= n && n <= hi))
            })
            .collect();
        self.env.weaken_each(targets, &Value::Unknown, Value::Unknown, global);
    }

    /// tex.web § 1247
    fn weaken_box_dimens(&mut self, which: Option<&str>, global: bool) {
        self.box_commit();
        let prefix = match which {
            Some(which) => format!("\u{4}box.{which}."),
            None => "\u{4}box.".to_string(),
        };
        let bound = self.bound_shaped(&prefix, "");
        self.env.weaken_each(bound, &Value::Unknown, Value::Unknown, global);
    }

    pub(crate) fn fetch_box(&mut self, n: Option<i64>, how: Fetch) -> BoxState {
        let take = how == Fetch::Take;
        self.side_effects += 1;
        self.scratch.box_writes_from = Some(self.pending_count());
        let Some(n) = n else {
            self.box_writes_used(&Value::Unknown, how == Fetch::Copy);
            if take {
                self.weaken_boxes(true);
            }
            return BoxState::Unknown;
        };
        self.note_box_use(Some(n));
        let state = self.box_state(n);
        if state != BoxState::Void {
            crate::analysis::observe::used(self, n, take);
            let writes = self.box_fact(n, "wr");
            self.box_writes_used(&writes, how == Fetch::Copy);
        }
        self.scratch.box_ends = match state {
            BoxState::HBox => match self.box_fact_slot(n, "ends") {
                Value::List(k, _) => crate::engine::linebreak::ends_of(k.first()),
                _ => Default::default(),
            },
            _ => Default::default(),
        };
        self.fetched = if take {
            self.box_chars.remove(&n).unwrap_or_default()
        } else {
            self.box_chars.get(&n).cloned().unwrap_or_default()
        };
        if take {
            self.box_changed(Some(n), BoxState::Void);
        }
        state
    }

    /// No text into a register that held none changes nothing, so a kept effect may set such a box (`\strutbox` in
    /// `\selectfont`). Its replay asks again ([`Machine::replay_memo`]).
    pub(crate) fn set_box_chars(&mut self, register: Option<i64>, ranges: Vec<(u32, u32)>, global: bool) {
        let empty = |v: &[(u32, u32)]| v.iter().all(|r| r.0 >= r.1);
        if let Some(n) = register
            && empty(&ranges)
            && self.box_chars.get(&n).is_none_or(|v| empty(v))
            && !(global && self.box_saves.iter().any(|s| s.1 == n))
            && self.exact()
        {
            return;
        }
        self.side_effects += 1;
        let text = &mut *self.out.facts.text;
        for &r in ranges.iter().filter(|r| r.0 < r.1) {
            if text.boxed.len() < self.cfg.limits.facts && text.boxed.last() != Some(&r) {
                text.boxed.push(r);
            }
        }
        self.note_box_use(register);
        let Some(n) = register else { return };
        let depth = self.env.depth();
        if global {
            // tex.web § 283
            self.box_saves.retain(|s| s.1 != n);
        } else if depth > 0 && !self.box_saves.iter().any(|s| s.0 == depth && s.1 == n) {
            let old = self.box_chars.insert(n, ranges);
            self.box_saves.push((depth, n, old));
            return;
        }
        if let Some(old) = self.box_chars.insert(n, ranges) {
            self.drop_chars(old);
        }
    }

    /// tex.web § 283
    pub(crate) fn restore_box_chars(&mut self) {
        let depth = self.env.depth();
        while let Some((_, n, old)) = self.box_saves.pop_if(|s| s.0 > depth) {
            let lost = match old {
                Some(old) => self.box_chars.insert(n, old),
                None => self.box_chars.remove(&n),
            };
            if let Some(lost) = lost {
                self.drop_chars(lost);
            }
        }
    }

    fn note_box_use(&mut self, register: Option<i64>) {
        self.side_effects += 1;
        if register.is_none() || !self.exact() {
            self.box_inexact = self.out.facts.text.at.len() as u32;
        }
    }

    /// Only text set since every box use was certain is dropped, so no other path holds it.
    fn drop_chars(&mut self, mut ranges: Vec<(u32, u32)>) {
        if self.exact() {
            ranges.retain(|r| r.0 >= self.box_inexact);
            self.lose_chars(ranges);
        }
    }

    fn lose_chars(&mut self, ranges: Vec<(u32, u32)>) {
        let held = |r: &(u32, u32), all: &[(u32, u32)]| all.iter().any(|h| h.0 < r.1 && r.0 < h.1);
        for r in ranges {
            if r.0 >= r.1
                || held(&r, &self.carried_chars)
                || held(&r, &self.fetched)
                || self.box_chars.values().any(|v| held(&r, v))
            {
                continue;
            }
            let text = &mut *self.out.facts.text;
            if text.dropped.len() < self.cfg.limits.facts {
                text.dropped.push(r);
            }
        }
    }

    fn own_chars(&self, from: u32, now: u32) -> Vec<(u32, u32)> {
        let (mut out, mut at) = (Vec::new(), from);
        let first = self.aside.partition_point(|a| a.1 <= from);
        for &(a, b) in self.aside[first..].iter().take_while(|a| a.0 < now) {
            if a > at {
                out.push((at, a));
            }
            at = at.max(b);
        }
        if at < now {
            out.push((at, now));
        }
        out
    }

    fn gather_chars(&mut self, nest: &Nest, now: u32) -> Vec<(u32, u32)> {
        let from = nest.from;
        let carried = self.carried_chars.split_off((nest.carried as usize).min(self.carried_chars.len()));
        let (mut ranges, mut within): (Vec<_>, Vec<_>) = carried.into_iter().partition(|r| r.0 < from);
        let text = &mut *self.out.facts.text;
        let ruled = |k| text.rules.iter().rev().take_while(|r| r.0 == from).any(|r| r.1 == k);
        if from == now
            && ruled(crate::analysis::facts::Rule::Vertical)
            && ruled(crate::analysis::facts::Rule::Horizontal)
            && let (Some(a), Some(b)) = (ranges.iter().map(|r| r.0).min(), ranges.iter().map(|r| r.1).max())
            && text.frames.last() != Some(&(a, b))
            && text.frames.len() < self.cfg.limits.facts
        {
            text.frames.push((a, b));
        }
        within.extend(self.own_chars(from, now));
        within.sort_by_key(|r| r.0);
        ranges.extend(within);
        ranges
    }

    fn set_aside(&mut self, mut from: u32, now: u32) {
        while let Some(&(a, _)) = self.aside.last().filter(|l| l.1 > from) {
            self.aside.pop();
            from = from.min(a);
        }
        self.aside.push((from, now));
    }

    fn place_chars(&mut self, ranges: Vec<(u32, u32)>, inside: bool) {
        if inside {
            self.carried_chars.extend(ranges);
        } else {
            let mut all = std::mem::take(&mut self.carried_chars);
            all.extend(ranges);
            self.out.facts.text.placed.extend(all.into_iter().filter(|r| r.0 < r.1));
        }
    }

    fn box_changed(&mut self, n: Option<i64>, state: BoxState) {
        // tex.web § 1079: a number not pinned down may void any box.
        let Some(n) = n else { return self.weaken_boxes(true) };
        if self.box_state(n) == state {
            return;
        }
        let sym = self.box_sym(n);
        self.env.set_value_in_place(sym, box_value(state));
        self.reset_box_dimens(n);
    }

    /// tex.web § 1077
    pub(crate) fn set_box(
        &mut self,
        register: Option<i64>,
        state: BoxState,
        global: bool,
        within: Option<[(i64, i64); 2]>,
    ) {
        if global && state != BoxState::Void && register != Some(OUTPUT_BOX) && self.output_active() {
            let (one, last) = (register.map_or(-1, |n| n + 1), self.fixed_engine_int("output.box"));
            let held = if last == Some(0) || last == Some(one) { one } else { -1 };
            self.set_engine("output.box", Value::Int(held), true);
        }
        if let Some(n) = register.filter(|_| state != BoxState::Void && self.output_active() && self.exact()) {
            self.scratch.output_boxes.push((self.sure_page(), n));
        }
        let Some(n) = register else {
            return match within {
                Some(range) => self.weaken_boxes_within(range, global),
                None => self.weaken_boxes(global),
            };
        };
        let sym = self.box_sym(n);
        self.env.set_value(sym, box_value(state), global);
        if let Some(stage) = self.scratch.box_stage.as_deref_mut().filter(|s| s.n == n) {
            *stage = BoxStage { n, global: Some(global), dims: None, facts: Default::default() };
            return;
        }
        for dimen in BOX_SLOTS {
            let key = self.box_key(dimen, n);
            if self.env.get(key).is_some() {
                self.env.set_value(key, Value::Unknown, global);
            }
        }
    }

    fn set_box_first(&mut self, register: Option<i64>, first: Dim) {
        self.set_box_slot(register, "first", first.value());
    }

    /// tex.web § 1110
    fn set_box_natural(&mut self, register: Option<i64>, first: Dim, [h, d]: [Dim; 2]) {
        self.set_box_first(register, first);
        self.set_box_slot(register, "nh", h.value());
        self.set_box_slot(register, "nd", d.value());
    }

    /// tex.web § 889
    fn set_box_line(&mut self, register: Option<i64>, line: Option<Line>) {
        self.set_box_slot(register, "one", Value::Int(i64::from(line.is_some())));
        if let Some((w, h, d, kern, sum)) = line {
            self.set_box_slot(register, "lw", Value::Dimen(w));
            self.set_box_slot(register, "lh", h.value());
            self.set_box_slot(register, "ld", d.value());
            self.set_box_slot(register, "lmk", kern.map_or(Value::Unknown, Value::Dimen));
            self.set_box_slot(register, "ln", sum.map_or(Value::Unknown, Value::Dimen));
        }
    }

    /// `Some(None)`: a vbox of nothing.
    pub(crate) fn box_line(&mut self, n: Option<i64>) -> Option<Option<Line>> {
        let n = n?;
        let slot = |m: &mut Self, which: &'static str| m.box_fact(n, which);
        match slot(self, "one") {
            Value::Int(0) => Some(None),
            Value::Int(1) => {
                let [h, d] = ["lh", "ld"].map(|k| Dim::of(&slot(self, k)));
                let [w, kern, sum] = ["lw", "lmk", "ln"].map(|k| slot(self, k).as_dimen());
                Some(Some((w?, h, d, kern, sum)))
            }
            _ => None,
        }
    }

    pub(crate) fn set_box_slot(&mut self, register: Option<i64>, which: &'static str, value: Value) {
        let Some(n) = register else { return };
        let i = fact_index(which);
        if let Some(stage) = self.box_stage(n) {
            stage.facts[i] = value;
            return;
        }
        // tex.web § 1079
        let key = self.box_key("facts", n);
        let mut facts = match self.env.read_value(key).map(|b| &b.value) {
            Some(Value::Facts(f)) => f.to_vec(),
            _ => Vec::new(),
        };
        facts.resize(FACTS.len(), Value::Unknown);
        facts[i] = value;
        self.env.set_value_in_place(key, Value::Facts(facts.into()));
    }

    /// tex.web §§ 1105, 1110
    fn set_box_last(&mut self, register: Option<i64>, last: Last) {
        if register.is_none() {
            return;
        }
        let value = last.discardable().unwrap_or(match last {
            Last::Other | Last::Char(_) | Last::Box | Last::HBox(_) | Last::VBox | Last::Node(_) => {
                Value::Toks(Rc::from([]))
            }
            _ => Value::Unknown,
        });
        self.set_box_slot(register, "last", value);
        let node = if let Last::Node(t) = last { Value::Int(t.into()) } else { Value::Unknown };
        self.set_box_slot(register, "node", node);
        let item = match last {
            Last::Char(_) => Value::Int(ITEM_CHAR),
            Last::Other => Value::Int(ITEM_OTHER),
            Last::Box | Last::HBox(None) => Value::Int(ITEM_HBOX),
            Last::HBox(Some(row)) => row.value(),
            Last::VBox => Value::Int(ITEM_VBOX),
            _ => Value::Unknown,
        };
        self.set_box_slot(register, "item", item);
        self.set_box_slot(register, "lig", Value::Unknown);
    }

    fn box_calm(&mut self, n: Option<i64>) -> bool {
        n.is_some_and(|n| self.box_fact(n, "calm") == Value::Int(1))
    }

    fn box_breaks(&mut self, n: Option<i64>) -> Breaks {
        match n.map(|n| self.box_fact(n, "brk")) {
            Some(Value::Breaks(breaks)) => *breaks,
            _ if self.box_calm(n) => Breaks::default(),
            _ if n.is_some_and(|n| matches!(self.box_state(n), BoxState::Void | BoxState::HBox)) => Breaks::default(),
            _ => Breaks::any(),
        }
    }

    fn set_box_breaks(&mut self, register: Option<i64>, breaks: &Breaks) {
        if !breaks.is_empty() {
            self.set_box_slot(register, "brk", Value::Breaks(Rc::new(*breaks)));
        }
    }

    fn box_held(&mut self, n: Option<i64>) -> [u8; 2] {
        let least = |m: &mut Self, n, which| m.box_fact(n, which).as_int().and_then(|k| u8::try_from(k).ok());
        ["held", "boxes"].map(|which| n.and_then(|n| least(self, n, which)).unwrap_or(0))
    }

    fn set_box_held(&mut self, register: Option<i64>, held: [u8; 2]) {
        for (which, k) in ["held", "boxes"].into_iter().zip(held).filter(|h| h.1 > 0) {
            self.set_box_slot(register, which, Value::Int(k.into()));
        }
    }

    fn set_box_list(&mut self, register: Option<i64>, items: &[crate::engine::linebreak::Kp]) {
        let breaks = Breaks::of_list(items);
        if breaks.is_empty() {
            self.set_box_calm(register);
        }
        self.set_box_breaks(register, &breaks);
        let boxes = items.iter().filter(|k| k.boxed_item()).count();
        self.set_box_held(register, [0, boxes.min(u8::MAX.into()) as u8]);
        self.set_box_shrinks(register, [Shrinks::on(items), Shrinks::default()]);
    }

    fn set_box_calm(&mut self, register: Option<i64>) {
        self.set_box_slot(register, "calm", Value::Int(1));
    }

    fn box_kept(&mut self, n: Option<i64>) -> Kept {
        let facts = n.map_or_else(Vec::new, |n| LIST_FACTS.map(|which| self.box_fact_raw(n, which)).into());
        (self.box_window(n), self.box_calm(n), self.box_held(n), self.box_breaks(n), self.box_shrinks(n), facts)
    }

    /// tex.web § 1004
    fn box_shrinks(&mut self, n: Option<i64>) -> [Shrinks; 2] {
        let Some(n) = n else { return Default::default() };
        let packed = ["vshrink", "hshrink"].map(|which| Shrinks::stored(&self.box_fact_raw(n, which)));
        if let [Some(v), Some(h)] = packed {
            return [v, h];
        }
        let list = crate::engine::linebreak::vlist(self.box_fact_slot(n, "vl")).filter(|_| n != OUTPUT_BOX);
        let on = list.map_or(Shrinks::default(), |(items, _)| Shrinks::on(&items));
        match self.box_state(n) {
            BoxState::VBox => [on, Shrinks::default()],
            BoxState::HBox => [Shrinks::default(), on],
            _ => Default::default(),
        }
    }

    fn set_box_shrinks(&mut self, register: Option<i64>, shrinks: [Shrinks; 2]) {
        for (which, n) in ["vshrink", "hshrink"].into_iter().zip(shrinks) {
            self.set_box_slot(register, which, n.value());
        }
    }

    /// What a margin meets where the box stands.
    fn set_box_ends(&mut self, register: Option<i64>, ends: [crate::engine::linebreak::End; 2]) {
        let one = [crate::engine::linebreak::End::boxed(ends)].into();
        self.set_box_slot(register, "ends", crate::engine::linebreak::list_value(Some((one, [].into()))));
    }

    /// tex.web §§ 1105, 1110
    fn set_box_under(&mut self, register: Option<i64>, tail: [Last; TAIL]) {
        for (k, value) in tail.iter().enumerate().skip(1).map_while(|(k, l)| Some((k, l.discardable()?))) {
            self.set_box_slot(register, UNDER[k], value);
        }
    }

    fn box_window(&mut self, n: Option<i64>) -> [Last; TAIL] {
        let mut tail = [Last::UNKNOWN; TAIL];
        tail[0] = self.box_last(n);
        for (k, slot) in tail.iter_mut().enumerate().skip(1) {
            match n.and_then(|n| Last::stored(self.box_fact(n, UNDER[k]))) {
                Some(last) => *slot = last,
                None => break,
            }
        }
        tail
    }

    fn carry_last(&mut self, context: BoxContext, (tail, calm, held, breaks, shrinks, facts): Kept) {
        let last = tail[0];
        if let BoxContext::Set { register, .. } = context {
            self.set_box_last(register, last);
            self.set_box_under(register, tail);
            if calm {
                self.set_box_calm(register);
            }
            self.set_box_held(register, held);
            self.set_box_breaks(register, &breaks);
            self.set_box_shrinks(register, shrinks);
            for (which, value) in LIST_FACTS.into_iter().zip(facts).filter(|f| f.1 != Value::Unknown) {
                self.set_box_slot(register, which, value);
            }
        }
    }

    fn box_last(&mut self, n: Option<i64>) -> Last {
        let Some(n) = n else { return Last::UNKNOWN };
        match self.box_fact(n, "last") {
            Value::Toks(t) if t.is_empty() => match (self.box_fact(n, "node"), self.box_fact(n, "item")) {
                (Value::Int(t), _) => Last::Node(t as i8),
                (_, Value::Int(ITEM_CHAR)) => Last::Char(None),
                (_, Value::Int(ITEM_OTHER)) => Last::Other,
                (_, Value::Int(ITEM_HBOX)) => Last::HBox(None),
                (_, Value::Int(ITEM_VBOX)) => Last::VBox,
                (_, value) => Row::of(&value).map_or(Last::UNKNOWN, |row| Last::HBox(Some(row))),
            },
            value => Last::stored(value).unwrap_or(Last::UNKNOWN),
        }
    }

    fn box_slot(&mut self, key: Sym) -> Value {
        self.box_commit();
        match self.env.num(key) {
            Some((quantity @ crate::engine::value::Quantity::Dimen, num)) => Value::from_num(quantity, num),
            _ => self.env.value(key),
        }
    }

    pub(super) fn box_fact_slot(&mut self, n: i64, which: &str) -> Value {
        match self.box_fact_raw(n, which) {
            v @ (Value::Num { .. } | Value::OneOf(_)) => match v.num() {
                Some((quantity @ crate::engine::value::Quantity::Dimen, num)) => Value::from_num(quantity, num),
                _ => Value::Unknown,
            },
            v => v,
        }
    }

    pub(super) fn box_dim_slot(&mut self, n: Option<i64>, which: &'static str) -> Option<Dim> {
        let n = n?;
        match self.box_fact_slot(n, which) {
            Value::Dimen(d) => Some(Dim::exact(d)),
            Value::Num { quantity: crate::engine::value::Quantity::Dimen, num, .. } => Some(Dim::range(num.lo, num.hi)),
            _ => None,
        }
    }

    pub(crate) fn box_dims(&mut self, n: Option<i64>) -> [Dim; 3] {
        let Some(n) = n else { return [Dim::ANY; 3] };
        // tex.web § 420
        if self.box_state(n) == BoxState::Void {
            return [Dim::exact(0); 3];
        }
        let dims = self.box_dims_made(n);
        if self.may_be_turned() { self.turned_dims(n, dims) } else { dims }
    }

    fn box_dims_made(&mut self, n: i64) -> [Dim; 3] {
        ["wd", "ht", "dp"].map(|which| {
            let key = self.box_key(which, n);
            Dim::of(&self.box_slot(key))
        })
    }

    fn fetched_dims(&mut self, n: Option<i64>, context: BoxContext) -> [Dim; 3] {
        match (context, n) {
            (BoxContext::Set { .. }, Some(n)) if self.may_be_turned() && self.box_state(n) != BoxState::Void => {
                self.box_dims_made(n)
            }
            _ => self.box_dims(n),
        }
    }

    /// Kept as an interval: an unfollowed length is never written as zero.
    fn set_box_dims(&mut self, register: Option<i64>, dims: [Dim; 3]) {
        let Some(n) = register else { return self.weaken_box_dimens(None, true) };
        if self.box_state(n) == BoxState::Void {
            return;
        }
        if let Some(stage) = self.box_stage(n) {
            stage.dims = Some(dims.map(Dim::value));
            return;
        }
        for (which, dim) in ["wd", "ht", "dp"].into_iter().zip(dims) {
            let key = self.box_key(which, n);
            self.env.set_value_in_place(key, dim.value());
        }
    }

    fn reset_box_dimens(&mut self, n: i64) {
        self.box_commit();
        for dimen in BOX_SLOTS {
            let key = self.box_key(dimen, n);
            if self.env.get(key).is_some() {
                self.env.set_value_in_place(key, Value::Unknown);
            }
        }
    }

    /// tex.web § 420
    pub(crate) fn box_dimen(&mut self, which: &'static str, n: Option<i64>) -> Option<Value> {
        let n = n?;
        match self.box_state(n) {
            BoxState::Void => Some(Value::Dimen(0)),
            _ if self.may_be_turned() && !self.reads_as_made(n) => {
                let dims = self.box_dims(Some(n));
                let dim = dims[["wd", "ht", "dp"].iter().position(|w| *w == which)?];
                Some(dim.value()).filter(|v| *v != Value::Unknown)
            }
            _ => {
                let key = self.box_key(which, n);
                match self.box_slot(key) {
                    // tex.web §§ 649, 668
                    Value::Unknown => None,
                    value => Some(value),
                }
            }
        }
    }

    /// tex.web § 1247
    pub(crate) fn set_box_dimen(&mut self, which: &'static str, n: Option<i64>, value: Option<i64>) {
        let Some(n) = n else { return self.weaken_box_dimens(Some(which), true) };
        self.box_commit();
        match self.box_state(n) {
            BoxState::Void => {}
            _ if self.may_be_turned() && !self.reads_as_made(n) => self.set_box_slot(Some(n), "dir", Value::Unknown),
            state => {
                let key = self.box_key(which, n);
                let value = if state == BoxState::Unknown {
                    Value::Unknown
                } else {
                    value.map_or(Value::Unknown, Value::Dimen)
                };
                self.env.set_value_in_place(key, value);
            }
        }
    }
}

fn box_value(state: BoxState) -> Value {
    match state {
        BoxState::Void => Value::Int(0),
        BoxState::HBox => Value::Int(1),
        BoxState::VBox => Value::Int(2),
        BoxState::Unknown => Value::Unknown,
    }
}

const SCRIPT_GROUP: u8 = 0xff;

const ACCENT_GROUP: u8 = 0xfe;

fn kern_hull(metrics: &crate::engine::tfm::Metrics, c: u32, size: Scaled, before: bool) -> Option<(Scaled, Scaled)> {
    use crate::engine::tfm::LigKern;
    let (lo, hi) = metrics.char_range();
    let others = (lo.max(0)..=hi.max(0)).filter_map(|x| u32::try_from(x).ok());
    let mut steps: Box<dyn Iterator<Item = Option<LigKern>>> = match before {
        true => Box::new(others.map(|x| metrics.lig_kern(x, c, size)).chain([metrics.left_boundary(c, size)])),
        false => Box::new(
            others
                .map(|x| metrics.lig_kern(c, x, size))
                .chain([metrics.boundary_char().and_then(|x| metrics.lig_kern(c, x, size))]),
        ),
    };
    steps.try_fold((0, 0), |(a, b), step| match step {
        Some(LigKern::Lig { .. }) => None,
        Some(LigKern::Kern(k)) => Some((a.min(k), b.max(k))),
        None => Some((a, b)),
    })
}

/// tex.web § 1034
pub(crate) fn adjust_space_factor(code: i64, sf: Option<i64>) -> Option<i64> {
    match (code, sf) {
        (1000, _) => Some(1000),
        (0, sf) => sf,
        (code, _) if code < 1000 => Some(code),
        (_, Some(sf)) if sf < 1000 => Some(1000),
        (code, Some(_)) => Some(code),
        (_, None) => None,
    }
}

/// tex.web §§ 1043-1044
pub(crate) fn interword(
    normal: crate::engine::value::Glue,
    xspace: Option<crate::engine::value::Glue>,
    extra: Scaled,
    sf: i64,
) -> crate::engine::value::Glue {
    if sf == 1000 {
        return normal;
    }
    if sf >= 2000
        && let Some(x) = xspace
    {
        return x;
    }
    let mut g = normal;
    if sf >= 2000 {
        g.width += extra;
    }
    g.stretch.amount = crate::engine::scan::xn_over_d(g.stretch.amount, sf, 1000).0;
    g.shrink.amount = crate::engine::scan::xn_over_d(g.shrink.amount, 1000, sf).0;
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sum past TeX's 32-bit word is "any length", never a panic: unknown glue widths reach the i64 ends.
    #[test]
    fn lengths_past_the_word_are_any_and_sums_saturate() {
        let huge = Dim::exact(i64::MAX);
        assert!(huge.is_any());
        assert!(Dim { lo: i64::MAX, hi: i64::MAX }.extended_by(Dim { lo: i64::MAX, hi: i64::MAX }).is_any());
        assert!(Dim { lo: i64::MIN, hi: i64::MIN }.reduced_by(Dim { lo: i64::MAX, hi: i64::MAX }).is_any());
        assert_eq!(Dim::exact(3).extended_by(Dim::exact(4)), Dim::exact(7));
    }

    #[test]
    fn unknown_glue_may_take_an_infinite_shrink_along() {
        let one = Shrinks::ONE;
        assert_eq!(one.without(Last::Glue(Dim::ANY, None, false)), one.perhaps());
        assert_eq!(one.without(Last::Kern(0)), one);
    }

    #[test]
    fn a_join_keeps_the_shape_the_lines_were_made_with() {
        let shape = |shape: u64| Para { shape, ..Para::default() };
        let (bare, made) = (shape(1), Para { lines: (2, 2), ..shape(2) });
        assert_ne!(bare.shape, made.shape);
        assert_eq!(bare.join(made).shape, made.shape);
        assert_eq!(made.join(bare).shape, made.shape);
    }
}

mod align;

mod boxes;

mod chars;

mod groups;

mod lists;

mod math;

mod paragraph;
