//! TeX's modes (tex.web §§ 211-213): what `\ifvmode`, `\ifhmode`, `\ifmmode`
//! and `\ifinner` ask. The run keeps the set of modes it may be in and joins
//! paths that disagree to their union. A test decides only when every mode in
//! the set answers alike. A group that begins its own list saves the modes
//! around it (tex.web § 216 `push_nest`) and restores them at `pop_nest`.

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

/// The modes of an alignment's list: rows and cells.
const ALIGN_MODES: Modes = Modes(Modes::INTERNAL_VERTICAL.0 | Modes::RESTRICTED_HORIZONTAL.0);

/// Machine state whose every access counts a look. A run that ends at its starting count never read or wrote the value, so its effect holds for any value.
/// The count only grows: a copy carries it, and [`Looked::adopt`] puts a copy back above both.
/// [`Looked::peek`] serves snapshots compared only with each other: they differ only after a counted write.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Looked<T> {
    value: T,
    looks: std::cell::Cell<u64>,
    /// The looks at the list's end alone ([`Looked::end`]).
    #[serde(default)]
    ends: std::cell::Cell<u64>,
    /// The value at a count of looks, behind one pointer ([`Looked::shared`]).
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

    /// In place: a list's sizes take kilobytes, and each command's start saves them.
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

    /// The value behind a pointer, without counting a look. Call-start records hold the pointer, not the value, and compare by it.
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

    /// Whether `other` is the pointer [`Looked::shared`] gives now: then it holds the value.
    pub fn shares(&self, other: &std::rc::Rc<T>) -> bool {
        matches!(&*self.shared.borrow(), Some((looks, value)) if *looks == self.looks() && std::rc::Rc::ptr_eq(value, other))
    }

    /// The value without counting a look.
    pub fn peek(&self) -> &T {
        &self.value
    }

    pub fn looks(&self) -> u64 {
        self.looks.get()
    }

    /// The value for a reader of its end alone ([`Natural::ends_alike`]): counted apart.
    pub fn end(&self) -> &T {
        self.ends.set(self.ends.get() + 1);
        &self.value
    }

    pub fn ends(&self) -> u64 {
        self.ends.get()
    }

    /// Counts a look, as a replay of a run that looked does.
    pub fn touch(&self) {
        self.looks.set(self.looks.get() + 1);
    }

    /// Swaps in `value` and returns the held one. Runs until it is put back see another list, so neither swap counts as a look.
    pub fn set_aside(&mut self, value: T) -> T {
        self.shared.take();
        std::mem::replace(&mut self.value, value)
    }

    /// Takes `other`'s value, keeping the larger count, so no earlier run misses a look.
    pub fn adopt(&mut self, other: &Self)
    where
        T: Clone,
    {
        self.value.clone_from(&other.value);
        self.looks.set(self.looks().max(other.looks()) + 1);
        self.ends.set(self.ends().max(other.ends()) + 1);
    }
}

/// The value alone: states are compared by what they print (`comparable_path`).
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

/// The family of an accented character ([`Natural::math_prev`]): no text with the next (§ 752).
const ACCENTED: i64 = -1;

/// Marks [`Natural::accent`] as a `\radical`'s delimiter code (24 bits) rather than an accent's.
const RADICAL: u32 = 1 << 24;

/// The box slots of the items under a list's last one ([`TAIL`] of them).
const UNDER: [&str; TAIL] = ["u0", "u1", "u2", "u3"];

/// etex.ch: the `\lastnodetype` of a noad and of the other nodes only math
/// lists hold (style, choice).
const NOAD: i8 = 15;

/// etex.ch: the `\lastnodetype` of an insert, an adjust, a discretionary, a whatsit and a math node.
const INS: i8 = 4;

const ADJUST: i8 = 6;

const WHATSIT: i8 = 9;

const MATH_NODE: i8 = 10;

/// A boundary of LuaTeX, over which a word goes on (`\lastnodetype` is -1).
const BOUNDARY: i8 = -2;

/// LuaTeX's node of `\localbrokenpenalty` and relatives, which ends a word (`\lastnodetype` is -1).
pub(crate) const LOCAL_PAR: i8 = -1;

/// A box register's last item when no node type tells it: a character,
/// another item, an hbox, a vbox; a positive number is an alignment row of that many columns.
const ITEM_CHAR: i64 = -1;

const ITEM_OTHER: i64 = -2;

const ITEM_HBOX: i64 = -3;

const ITEM_VBOX: i64 = -4;

/// What the name of a row's shape starts with.
const ROW: &str = "\u{4}row";

impl Machine<'_> {
    /// The name of a row's shape: its width, height and depth, then its columns' widths.
    fn row_shape(&mut self, sizes: &[Scaled]) -> Sym {
        let mut name = String::from(ROW);
        for size in sizes {
            let _ = std::fmt::Write::write_fmt(&mut name, format_args!(" {size}"));
        }
        self.out.interner.intern(&name)
    }

    /// The size of the row `shape` names, or of its cell in column `col`: as high and deep as
    /// the row, or the empty box a span leaves there (tex.web § 809).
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

/// A list may hold a forced break, a penalty of -10000 or less, where
/// `\vsplit` stops (tex.web § 970).
pub(crate) const BREAKS: u16 = 4;

/// The tail of a math list, whatever is known of its size: whether it may have a superscript and may have none, the same
/// for a subscript, and whether it may be an operator and may be none (tex.web §§ 1159, 1176). Paths join by union as
/// above, and one way alone is sure.
const SUP: u16 = 8;

const NO_SUP: u16 = 16;

const SUB: u16 = 32;

const NO_SUB: u16 = 64;

const OP: u16 = 128;

const NO_OP: u16 = 256;

const NOAD_BITS: u16 = SUP | NO_SUP | SUB | NO_SUB | OP | NO_OP;

/// A list with nothing on it yet, or an item without scripts that is no operator.
const BARE: u16 = NO_SUP | NO_SUB | NO_OP;

/// What a box register records beside its state and size: one record value per register, so
/// a box is one write and one read, not one per fact. Each field is reset when the register changes.
const FACTS: [&str; 28] = [
    "first", "solid", "last", "one", "lw", "lh", "ld", "lmk", "ln", "lead", "calm", "held", "nh", "nd", "node", "vl",
    "row", "item", "u1", "u2", "u3", "lig", "dir", "wr", "brk", "boxes", "vshrink", "hshrink",
];

/// Where fact `which` lies in the record: by the text's address first, as callers name facts by literals.
fn fact_index(which: &str) -> usize {
    let at = FACTS.iter().position(|f| std::ptr::eq(*f, which));
    at.or_else(|| FACTS.iter().position(|f| *f == which)).expect("a box fact")
}

/// The slots a box register keeps beside its state: its size (which tests narrow), then [`FACTS`].
const BOX_SLOTS: [&str; 4] = ["wd", "ht", "dp", "facts"];

/// A box register's slots while `\setbox` and its packing write them ([`Machine::box_staged`]):
/// each slot is written once, at the end.
#[derive(Clone, Debug)]
pub(crate) struct BoxStage {
    n: i64,
    /// `None` until `set_box` made the register anew (with its scope); before that, writes go through.
    global: Option<bool>,
    /// The size once given, even unknown: a test of it narrows the slot, so the slot exists.
    dims: Option<[Value; 3]>,
    facts: [Value; FACTS.len()],
}

/// What a box set from another register's keeps of its list ([`Machine::box_kept`]).
/// The last part holds its [`LIST_FACTS`].
type Kept = ([Last; TAIL], bool, [u8; 2], Breaks, [Shrinks; 2], Vec<Value>);

/// What `\unvbox` and `\unhbox` read of a list, the record first.
const LIST_FACTS: [&str; 6] = ["vl", "nh", "nd", "first", "solid", "dir"];

/// tex.web § 463 `default_rule`: 0.4pt.
const DEFAULT_RULE: Scaled = 2 * crate::engine::value::UNIT / 5;

/// tex.web §§ 1015, 1017: the register the page is put in for the output routine.
const OUTPUT_BOX: i64 = 255;

/// The `part` of the math group `\eqno` begins (tex.web § 1142), and of the one `\leqno` begins.
const EQNO: u8 = 1;

const LEQNO: u8 = 4;

/// The `part` of the math group `$$` begins (tex.web § 1145).
const DISPLAY: u8 = 5;

/// The `part` of a box group that makes the box of leaders.
const LEADERS: u8 = 2;

/// The `part` of a box group that makes the box `\shipout` sends out.
const SHIPPED: u8 = 3;

/// The `part` of an `\halign`'s entry group (tex.web § 774), above the alignment's own.
const ENTRY: u8 = 0x80;

/// tex.web § 1071 `box_context`: where the box goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoxContext {
    /// Appended to the current list.
    Direct,
    /// `\raise` and relatives, by how much the box is shifted.
    Shift(Dim),
    /// `\setbox`: the register, if known, whether the assignment is
    /// global, and the range an unknown register number lies in, if known.
    Set { register: Option<i64>, global: bool, within: Option<[(i64, i64); 2]> },
    /// `\leaders`.
    Leaders,
    /// `\shipout`.
    Ship,
}

impl Machine<'_> {
    /// Unknown digits (see [`Machine::unknown_digits`]).
    pub(crate) fn unknown_digits_token(&mut self, span: Span) -> Token {
        let meaning = Meaning::Char(crate::engine::tex::UNKNOWN_CHAR, crate::engine::tex::Catcode::Other);
        if self.env.meaning(self.unknown_digits) != meaning {
            self.env.set(self.unknown_digits, crate::engine::env::Binding::builtin(meaning), true);
        }
        Token::new(Tok::Cs(self.unknown_digits), span)
    }

    /// Whether `sym` is one of the markers for unknown text.
    pub(crate) fn is_unknown_marker(&self, sym: Sym) -> bool {
        sym == self.unknown || self.is_unknown_digits(sym) || self.is_unknown_name(sym)
    }

    /// How many tokens text with unknown parts may stand for: unknown text
    /// may be empty or anything, unknown digits are at least one character.
    /// `None` as the upper end means no bound.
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

/// What a box register holds, as far as the run knows (tex.web § 230).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoxState {
    Void,
    HBox,
    VBox,
    Unknown,
}

impl Machine<'_> {
    /// The slot of register `n`'s recorded fact `which` (`\u{4}box.⟨which⟩.⟨n⟩`): found by its key,
    /// so no name is spelled out once it exists.
    pub(crate) fn box_key(&mut self, which: &'static str, n: i64) -> Sym {
        self.intern_keyed((crate::engine::tex::KeyKind::Box, crate::engine::tex::StaticText(which), n as u64), |s| {
            use std::fmt::Write;
            _ = write!(s, "\u{4}box.{which}.{n}");
        })
    }

    /// Which of `\wd`, `\ht`, `\dp` the primitive `by` stands for.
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

    /// Runs `f`, which makes register `n` anew ([`Machine::set_box`]) and records its size and
    /// facts: they are kept aside and each slot is written once, after `f`.
    pub(super) fn box_staged<R>(&mut self, n: Option<i64>, f: impl FnOnce(&mut Self) -> R) -> R {
        self.box_stage_open(n);
        let out = f(self);
        self.box_commit();
        out
    }

    /// [`Machine::box_staged`] in two halves: [`Machine::box_commit`] must follow, with no
    /// return between.
    pub(super) fn box_stage_open(&mut self, n: Option<i64>) {
        self.box_commit();
        if let Some(n) = n {
            let stage = BoxStage { n, global: None, dims: None, facts: Default::default() };
            self.scratch.box_stage = Some(Box::new(stage));
        }
    }

    /// The stage for register `n` once `set_box` made it anew: writes to it go there.
    fn box_stage(&mut self, n: i64) -> Option<&mut BoxStage> {
        self.scratch.box_stage.as_deref_mut().filter(|s| s.n == n && s.global.is_some())
    }

    /// Writes what the stage holds: a slot written before, or one that gets a value, as
    /// `\setbox` assigns it (saved by the group, tex.web § 1077).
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

    /// Register `n`'s fact `which` as stored: an interval stays one.
    fn box_fact_raw(&mut self, n: i64, which: &str) -> Value {
        self.box_commit();
        let i = fact_index(which);
        let key = self.box_key("facts", n);
        match self.env.read_value(key).map(|b| &b.value) {
            Some(Value::Facts(f)) => f.get(i).cloned().unwrap_or(Value::Unknown),
            _ => Value::Unknown,
        }
    }

    /// Register `n`'s fact `which` as [`crate::engine::env::Env::value`] reads a slot: an
    /// interval or set is unknown.
    pub(crate) fn box_fact(&mut self, n: i64, which: &str) -> Value {
        match self.box_fact_raw(n, which) {
            Value::Num { .. } | Value::OneOf(_) => Value::Unknown,
            v => v,
        }
    }

    /// The box register `n`: void until something is put in it.
    pub(crate) fn box_state(&mut self, n: i64) -> BoxState {
        let sym = self.box_sym(n);
        let value = self.env.get(sym).map(|b| b.value.clone());
        match value {
            // A `\setbox` through a number satex could not pin down may
            // have reached a register it has not seen written.
            None if self.any_register_written(crate::engine::tex::RegKind::Box, Some(n)) => BoxState::Unknown,
            None => BoxState::Void,
            Some(Value::Int(0)) => BoxState::Void,
            Some(Value::Int(1)) => BoxState::HBox,
            Some(Value::Int(2)) => BoxState::VBox,
            Some(_) => BoxState::Unknown,
        }
    }

    /// A write through a box number satex could not pin down: every box
    /// register may hold what was set, and one never set is no longer
    /// known to be void (tex.web §§ 1077, 1079).
    pub(crate) fn weaken_boxes(&mut self, global: bool) {
        self.weaken_registers(crate::engine::tex::RegKind::Box, None, Value::Unknown, global);
        self.weaken_box_dimens(None, global);
    }

    /// A write through a box register number known to lie in one of two
    /// intervals
    /// (tex.web § 1241): only those registers and their sizes may change.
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

    /// The same for `\wd`, `\ht` and `\dp`: `which` names one of them, or
    /// `None` all three.  A void box keeps its zeroes, which is what
    /// `alter_box_dimen` leaves them (tex.web § 1247).
    fn weaken_box_dimens(&mut self, which: Option<&str>, global: bool) {
        self.box_commit();
        let prefix = match which {
            Some(which) => format!("\u{4}box.{which}."),
            None => "\u{4}box.".to_string(),
        };
        let bound = self.bound_shaped(&prefix, "");
        self.env.weaken_each(bound, &Value::Unknown, Value::Unknown, global);
    }

    /// `\box`, `\copy`, `\unhbox` and relatives take the register's box.
    /// `take` leaves the register void, without a save-stack entry
    /// (tex.web § 1079 `box(cur_val):=null`).
    pub(crate) fn fetch_box(&mut self, n: Option<i64>, take: bool) -> BoxState {
        self.side_effects += 1;
        let Some(n) = n else {
            // A number satex could not pin down names any register, and
            // taking its box leaves that one void.
            if take {
                self.weaken_boxes(true);
            }
            return BoxState::Unknown;
        };
        self.note_box_use(Some(n));
        let state = self.box_state(n);
        if state != BoxState::Void {
            crate::analysis::observe::used(self, n, take);
            // the `\write`s in it ship with each use ([`Machine::box_writes`])
            if let Value::Facts(writes) = self.box_fact(n, "wr")
                && let Some(spent) = self.box_writes_again(&writes)
                && !take
            {
                self.set_box_slot(Some(n), "wr", spent);
            }
        }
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

    /// Box register `register` now holds text set in these character ranges. No text in a
    /// register that held none changes nothing, so a kept effect may set such a box (the
    /// `\strutbox` of every `\selectfont`): its replay asks here again, as the register may
    /// hold text there ([`Machine::replay_memo`]).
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
            // a global value outlives every group: nothing is put back (tex.web § 283)
            self.box_saves.retain(|s| s.1 != n);
        } else if depth > 0 && !self.box_saves.iter().any(|s| s.0 == depth && s.1 == n) {
            // the outer value is saved, not lost
            let old = self.box_chars.insert(n, ranges);
            self.box_saves.push((depth, n, old));
            return;
        }
        if let Some(old) = self.box_chars.insert(n, ranges) {
            self.drop_chars(old);
        }
    }

    /// tex.web § 283 `unsave` for the box registers set locally in the group that ended:
    /// their text the group set is lost.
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

    /// A box register used or set: where paths parted or its number is not known, what was set
    /// so far may be held where this path cannot see it.
    fn note_box_use(&mut self, register: Option<i64>) {
        self.side_effects += 1;
        if register.is_none() || !self.exact() {
            self.box_inexact = self.out.facts.text.at.len() as u32;
        }
    }

    /// Text no register or open list holds any more: it never reaches the page. Only text set
    /// since every box use was certain, so no other path holds it.
    fn drop_chars(&mut self, mut ranges: Vec<(u32, u32)>) {
        if self.exact() {
            ranges.retain(|r| r.0 >= self.box_inexact);
            self.lose_chars(ranges);
        }
    }

    /// [`Self::drop_chars`] for text no other path can hold.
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

    /// The text set from `from` to `now` but in the boxes set aside on the way.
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

    /// What a box made from `from` to `now` holds, in the order of its list:
    /// boxes made earlier and used in it first, then what was set in it and
    /// the boxes made in it, as set.
    fn gather_chars(&mut self, nest: &Nest, now: u32) -> Vec<(u32, u32)> {
        let from = nest.from;
        // the boxes used in it since it opened: those before travel with the enclosing box
        let carried = self.carried_chars.split_off((nest.carried as usize).min(self.carried_chars.len()));
        let (mut ranges, mut within): (Vec<_>, Vec<_>) = carried.into_iter().partition(|r| r.0 < from);
        // no text of its own, boxes made before used in it, rules both ways at its place: a frame around them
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

    /// The text from `from` to `now` went into a register, not the enclosing list.
    fn set_aside(&mut self, mut from: u32, now: u32) {
        while let Some(&(a, _)) = self.aside.last().filter(|l| l.1 > from) {
            self.aside.pop();
            from = from.min(a);
        }
        self.aside.push((from, now));
    }

    /// A box's text reached the list: the page when no box encloses the
    /// list, else it travels with the enclosing box.
    fn place_chars(&mut self, ranges: Vec<(u32, u32)>, inside: bool) {
        if inside {
            self.carried_chars.extend(ranges);
        } else {
            let mut all = std::mem::take(&mut self.carried_chars);
            all.extend(ranges);
            self.out.facts.text.placed.extend(all.into_iter().filter(|r| r.0 < r.1));
        }
    }

    /// A register changed in place, as `\box` and `\vsplit` change it.
    fn box_changed(&mut self, n: Option<i64>, state: BoxState) {
        // tex.web § 1079 saves nothing, so the change outlives its group.
        let Some(n) = n else { return self.weaken_boxes(true) };
        if self.box_state(n) == state {
            return;
        }
        let sym = self.box_sym(n);
        self.env.set_value_in_place(sym, box_value(state));
        self.reset_box_dimens(n);
    }

    /// `\setbox`: a register assignment (tex.web § 1077).
    pub(crate) fn set_box(
        &mut self,
        register: Option<i64>,
        state: BoxState,
        global: bool,
        within: Option<[(i64, i64); 2]>,
    ) {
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
        // A slot never written reads as unknown at every level: only written ones are reset.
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

    /// A vbox's list as `\unvbox` finds it: first height, natural height
    /// and depth, whatever it was packed to (§ 1110).
    fn set_box_natural(&mut self, register: Option<i64>, first: Dim, [h, d]: [Dim; 2]) {
        self.set_box_first(register, first);
        self.set_box_slot(register, "nh", h.value());
        self.set_box_slot(register, "nd", d.value());
    }

    /// What register `register`'s vbox holds: nothing (`None`), or one
    /// line, an hbox (tex.web § 889).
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

    /// What register `n` holds where recorded: a vbox of nothing
    /// (`Some(None)`) or of one line, or an hbox that is a line.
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
        // In place, as `\box` changes its register (tex.web § 1079).
        let key = self.box_key("facts", n);
        let mut facts = match self.env.read_value(key).map(|b| &b.value) {
            Some(Value::Facts(f)) => f.to_vec(),
            _ => Vec::new(),
        };
        facts.resize(FACTS.len(), Value::Unknown);
        facts[i] = value;
        self.env.set_value_in_place(key, Value::Facts(facts.into()));
    }

    /// An hbox's last item, which `\unhbox` uncovers for `\unskip` and
    /// relatives (tex.web §§ 1105, 1110). Glue, a kern, a penalty, or
    /// neither (empty toks); joins of different ones read as unknown.
    fn set_box_last(&mut self, register: Option<i64>, last: Last) {
        if register.is_none() {
            return;
        }
        let value = last.discardable().unwrap_or(match last {
            Last::Other | Last::Char(_) | Last::Box | Last::HBox(_) | Last::VBox | Last::Node(_) => {
                Value::Toks(Rc::from([]))
            }
            // Not known: what an earlier box in the register ended with
            // no longer holds.
            _ => Value::Unknown,
        });
        self.set_box_slot(register, "last", value);
        // The type of a node only `\lastnodetype` tells apart.
        let node = if let Last::Node(t) = last { Value::Int(t.into()) } else { Value::Unknown };
        self.set_box_slot(register, "node", node);
        // Which of the others: `\lastbox` after `\unvbox` takes an hbox, a row with its columns.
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

    /// Whether register `n`'s list holds no forced break.
    fn box_calm(&mut self, n: Option<i64>) -> bool {
        n.is_some_and(|n| self.box_fact(n, "calm") == Value::Int(1))
    }

    /// The forced breaks on register `n`'s list ([`Natural::list_breaks`]).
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

    /// How many items, and how many boxes and rules, register `n`'s vbox holds at least.
    fn box_held(&mut self, n: Option<i64>) -> [u8; 2] {
        let least = |m: &mut Self, n, which| m.box_fact(n, which).as_int().and_then(|k| u8::try_from(k).ok());
        ["held", "boxes"].map(|which| n.and_then(|n| least(self, n, which)).unwrap_or(0))
    }

    fn set_box_held(&mut self, register: Option<i64>, held: [u8; 2]) {
        for (which, k) in ["held", "boxes"].into_iter().zip(held).filter(|h| h.1 > 0) {
            self.set_box_slot(register, which, Value::Int(k.into()));
        }
    }

    /// The breaks and boxes of register `register`'s recorded list.
    fn set_box_list(&mut self, register: Option<i64>, items: &[crate::engine::linebreak::Kp]) {
        let breaks = Breaks::of_list(items);
        if breaks.is_empty() {
            self.set_box_calm(register);
        }
        self.set_box_breaks(register, &breaks);
        let boxes = items.iter().filter(|k| matches!(k, crate::engine::linebreak::Kp::Box { .. })).count();
        self.set_box_held(register, [0, boxes.min(u8::MAX.into()) as u8]);
        self.set_box_shrinks(register, [Shrinks::on(items), Shrinks::default()]);
    }

    fn set_box_calm(&mut self, register: Option<i64>) {
        self.set_box_slot(register, "calm", Value::Int(1));
    }

    /// What a box set from register `n`'s keeps of its list: its last
    /// item, whether it holds no forced break, how many items, and its forced breaks.
    fn box_kept(&mut self, n: Option<i64>) -> Kept {
        let facts = n.map_or_else(Vec::new, |n| LIST_FACTS.map(|which| self.box_fact_raw(n, which)).into());
        (self.box_window(n), self.box_calm(n), self.box_held(n), self.box_breaks(n), self.box_shrinks(n), facts)
    }

    /// The glue of infinite shrink register `n`'s list holds ([`Natural::shrinks`]): as its list was packed, else as it
    /// is recorded. The page builder made that of the page finite (tex.web § 1004).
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

    /// The glue, kerns and penalties right under the list's last item, which `\unskip` and
    /// its like uncover one by one after `\unvbox` or `\unhbox` (tex.web §§ 1105, 1110).
    /// The slots are unknown from the first other item on (`set_box` reset them).
    fn set_box_under(&mut self, register: Option<i64>, tail: [Last; TAIL]) {
        for (k, value) in tail.iter().enumerate().skip(1).map_while(|(k, l)| Some((k, l.discardable()?))) {
            self.set_box_slot(register, UNDER[k], value);
        }
    }

    /// The tail `\unvbox` or `\unhbox` of register `n` leaves: its list's last item over
    /// what [`Self::set_box_under`] kept, unknown past that.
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
            Value::Toks(t) if t.is_empty() => {
                match (self.box_fact(n, "node"), self.box_fact(n, "item")) {
                    (Value::Int(t), _) => Last::Node(t as i8),
                    (_, Value::Int(ITEM_CHAR)) => Last::Char(None),
                    // `Other` may be a box of unknown kind.
                    (_, Value::Int(ITEM_OTHER)) => Last::Other,
                    (_, Value::Int(ITEM_HBOX)) => Last::HBox(None),
                    (_, Value::Int(ITEM_VBOX)) => Last::VBox,
                    (_, value) => Row::of(&value).map_or(Last::UNKNOWN, |row| Last::HBox(Some(row))),
                }
            }
            value => Last::stored(value).unwrap_or(Last::UNKNOWN),
        }
    }

    /// A box dimension as stored: `Env::value` reads an interval as unknown.
    fn box_slot(&mut self, key: Sym) -> Value {
        self.box_commit();
        match self.env.num(key) {
            Some((quantity @ crate::engine::value::Quantity::Dimen, num)) => Value::from_num(quantity, num),
            _ => self.env.value(key),
        }
    }

    /// [`Machine::box_slot`] of a fact.
    pub(super) fn box_fact_slot(&mut self, n: i64, which: &str) -> Value {
        match self.box_fact_raw(n, which) {
            v @ (Value::Num { .. } | Value::OneOf(_)) => match v.num() {
                Some((quantity @ crate::engine::value::Quantity::Dimen, num)) => Value::from_num(quantity, num),
                _ => Value::Unknown,
            },
            v => v,
        }
    }

    /// A length register `n` records (`first`: the height of the first box
    /// of its vertical list, the width along its horizontal one).
    pub(super) fn box_dim_slot(&mut self, n: Option<i64>, which: &'static str) -> Option<Dim> {
        let n = n?;
        match self.box_fact_slot(n, which) {
            Value::Dimen(d) => Some(Dim::exact(d)),
            Value::Num { quantity: crate::engine::value::Quantity::Dimen, num, .. } => Some(Dim::range(num.lo, num.hi)),
            _ => None,
        }
    }

    /// The width, height and depth of box register `n`, each within what
    /// is known of it.
    pub(crate) fn box_dims(&mut self, n: Option<i64>) -> [Dim; 3] {
        let Some(n) = n else { return [Dim::ANY; 3] };
        // tex.web § 420: a void box reads as zero in all three.
        if self.box_state(n) == BoxState::Void {
            return [Dim::exact(0); 3];
        }
        let dims = self.box_dims_made(n);
        if self.may_be_turned() { self.turned_dims(n, dims) } else { dims }
    }

    /// [`Machine::box_dims`] as the box was made: its own list may run in another direction (pTeX).
    fn box_dims_made(&mut self, n: i64) -> [Dim; 3] {
        ["wd", "ht", "dp"].map(|which| {
            let key = self.box_key(which, n);
            Dim::of(&self.box_slot(key))
        })
    }

    /// The size a `\copy` or `\box` of register `n` takes to `context`: a register gets the box as it was made.
    fn fetched_dims(&mut self, n: Option<i64>, context: BoxContext) -> [Dim; 3] {
        match (context, n) {
            (BoxContext::Set { .. }, Some(n)) if self.may_be_turned() && self.box_state(n) != BoxState::Void => {
                self.box_dims_made(n)
            }
            _ => self.box_dims(n),
        }
    }

    /// What `hpack` and `vpack` found, kept as the interval it is: a
    /// length satex could not follow is never written down as zero.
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

    /// `\wd`, `\ht`, `\dp` (tex.web § 420): zero for a void box; what an
    /// assignment gave it, or unknown, otherwise.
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
                    // tex.web §§ 649, 668: `hpack` starts height and depth
                    // at zero and takes the maximum, `vpack` the width, so
                    // the bound `set_box_dims` kept is what the test gets.
                    Value::Unknown => None,
                    value => Some(value),
                }
            }
        }
    }

    /// `\wd⟨n⟩=⟨dimen⟩` (tex.web § 1247): a void box is left alone, and the
    /// change is made in place, as `\box` makes its own.
    pub(crate) fn set_box_dimen(&mut self, which: &'static str, n: Option<i64>, value: Option<i64>) {
        let Some(n) = n else { return self.weaken_box_dimens(Some(which), true) };
        self.box_commit();
        match self.box_state(n) {
            BoxState::Void => {}
            // the box keeps its size in its own direction (ptex-manual.pdf): the two are not followed apart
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

/// [`Nest::part`] of a math group that is a script.
const SCRIPT_GROUP: u8 = 0xff;

/// The `part` of a math group that is an accent's nucleus.
const ACCENT_GROUP: u8 = 0xfe;

/// The kerns the font may put on one side of `c`, `before` it or after,
/// from any character or the boundary; 0 for a neighbour that is none.
/// `None` where a ligature may form there instead.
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

/// tex.web § 1034 `adjust_space_factor`: the space factor after a character of `\sfcode` `code`.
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

/// tex.web §§ 1043-1044: interword glue at space factor `sf` from the normal glue, `\xspaceskip`
/// (`None` when zero) and the font's extra space.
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

    /// TeX keeps a length in a 32-bit word (tex.web § 461 checks only a scan); satex holds an i64 interval. A sum past the word is "any length", never a panic: an unknown glue width can reach the i64 ends, and adding two once crashed `hpack` on the newest TeX Live.
    #[test]
    fn lengths_past_the_word_are_any_and_sums_saturate() {
        let huge = Dim::exact(i64::MAX);
        assert!(huge.is_any());
        assert!(Dim { lo: i64::MAX, hi: i64::MAX }.extended_by(Dim { lo: i64::MAX, hi: i64::MAX }).is_any());
        assert!(Dim { lo: i64::MIN, hi: i64::MIN }.reduced_by(Dim { lo: i64::MAX, hi: i64::MAX }).is_any());
        assert_eq!(Dim::exact(3).extended_by(Dim::exact(4)), Dim::exact(7));
    }

    /// Taking glue of unknown specification off a list may take its infinite shrink off or not.
    #[test]
    fn unknown_glue_may_take_an_infinite_shrink_along() {
        let one = Shrinks::ONE;
        assert_eq!(one.without(Last::Glue(Dim::ANY, None, false)), one.perhaps());
        assert_eq!(one.without(Last::Kern(0)), one);
    }

    /// The paragraph shape kept in a join is that of the lines made: with the shape of the side without lines, a later
    /// change of shape would go unseen.
    #[test]
    fn a_join_keeps_the_shape_the_lines_were_made_with() {
        let shape = |shape: u64| Para { shape, ..Para::default() };
        let (bare, made) = (shape(1), Para { lines: (2, 2), ..shape(2) });
        assert_ne!(bare.shape, made.shape);
        assert_eq!(bare.join(made).shape, made.shape);
        assert_eq!(made.join(bare).shape, made.shape);
    }
}

// The methods of `Machine` in the engine modes, by what they do.
mod align;

mod boxes;

mod chars;

mod groups;

mod lists;

mod math;

mod paragraph;
