//! LuaTeX's directions (LuaTeX manual, "Directions"). The vertical two turn boxes, which is not followed: once one may
//! be in force, no list has a known size.

use crate::analysis::machine::Machine;
use crate::code::Code;
use crate::engine::builtins::{Primitive, Special};
use crate::engine::exec::Names;
use crate::engine::mode::{BoxState, Item, Modes};
use crate::engine::tex::{Span, Sym};
use crate::engine::value::Value;

const DIRECTIONS: [&str; 4] = ["TLT", "TRT", "LTL", "RTT"];
pub(crate) const OTHER_NODE: i8 = -1;
const USED: &str = "dir.used";
const TURNED: &str = "dir.turned";

impl Machine<'_> {
    fn direction_key(&self, by: Sym) -> String {
        let name = self.name(self.env.identity(by));
        let of = name.strip_suffix("ection").unwrap_or(name).trim_end_matches("dir");
        format!("dir.{}", if of == "line" { "text" } else { of })
    }

    fn direction_at(&mut self, key: &str) -> Value {
        match self.engine_value_set(key) {
            true => self.engine_value(key),
            false => Value::Int(0),
        }
    }

    fn direction_as(&mut self, direction: Value, named: bool, span: Span) -> Value {
        match direction.as_int().and_then(|d| DIRECTIONS.get(d as usize)) {
            Some(name) if named => Value::Toks(self.text_tokens(name, span).into()),
            Some(_) => direction,
            None => Value::Unknown,
        }
    }

    pub(crate) fn direction_value(&mut self, by: Sym, named: bool) -> Value {
        let key = self.direction_key(by);
        let direction = self.direction_at(&key);
        self.direction_as(direction, named, self.read_at)
    }

    fn scan_direction(&mut self, span: Span) -> Option<i64> {
        let token = self.next_x_token()?;
        let sym = token.cs().or_else(|| self.active_cs(token));
        if let Some(sym) = sym
            && matches!(self.env.meaning(sym).prim(), Some(Primitive::Special(Special::Direction { named: true })))
        {
            let key = self.direction_key(sym);
            return self.direction_at(&key).as_int();
        }
        self.unread(token);
        if self.is_unknown(token) {
            return None;
        }
        let found = DIRECTIONS.iter().position(|d| self.scan_keyword(&d.to_lowercase()));
        if found.is_none() {
            self.diagnose(Code::BadDirection, span, "Bad direction".into());
        }
        self.scan_optional_x_space();
        Some(found.unwrap_or(0) as i64)
    }

    fn scan_direction_as(&mut self, named: bool, span: Span) -> Option<i64> {
        match named {
            true => self.scan_direction(span),
            false => self.scan_int().map(|d| if (0..4).contains(&d) { d } else { 0 }),
        }
    }

    fn note_direction(&mut self, direction: Option<i64>) {
        if direction != Some(0) {
            self.set_engine(USED, Value::Int(1), true);
        }
        if direction.is_none_or(|d| d > 1) {
            self.set_engine(TURNED, Value::Int(1), true);
            *self.natural = None;
        }
    }

    fn set_direction(&mut self, key: &str, direction: Option<i64>, global: bool) {
        self.note_direction(direction);
        self.set_engine(key, direction.map_or(Value::Unknown, Value::Int), global);
    }

    pub(crate) fn assign_direction(&mut self, by: Sym, named: bool, span: Span) {
        if !named {
            self.scan_optional_equals();
        }
        let direction = self.scan_direction_as(named, span);
        let global = self.take_global();
        let key = self.direction_key(by);
        self.set_direction(&key, direction, global);
        if key == "dir.text" && self.mode.meets(Modes::ANY_HORIZONTAL) {
            self.append_item(Item::Node(OTHER_NODE));
        }
    }

    pub(crate) fn turned(&mut self) -> bool {
        self.out.plugins.engine.has_luatex() && self.engine_value_set(TURNED)
    }

    pub(crate) fn box_direction(&mut self, named: bool) -> Value {
        if !named {
            let text = "You can't use `\\boxdirection' as a value, 0 is read".into();
            self.diagnose(Code::MisusedCommand, self.read_at, text);
            return Value::Int(0);
        }
        let Some(n) = self.scan_named(Names::Register, self.read_at) else { return Value::Unknown };
        let direction = match self.box_state(n) {
            BoxState::Void => Value::Int(0),
            _ => match self.box_fact(n, "dir") {
                Value::Unknown if !self.engine_value_set(USED) => Value::Int(0),
                direction => direction,
            },
        };
        self.direction_as(direction, true, self.read_at)
    }

    pub(crate) fn assign_box_direction(&mut self, named: bool, span: Span) {
        let n = self.scan_named(Names::Register, span);
        self.scan_optional_equals();
        let direction = self.scan_direction_as(named, span);
        self.prefixes = Default::default();
        self.note_direction(direction);
        match n {
            Some(n) if self.box_state(n) == BoxState::Void => {}
            Some(n) => self.set_box_slot(Some(n), "dir", direction.map_or(Value::Unknown, Value::Int)),
            None => self.weaken_boxes(true),
        }
    }

    pub(crate) fn scan_box_direction(&mut self, span: Span) -> Option<i64> {
        let mut given = None;
        loop {
            if self.scan_keyword("attr") {
                self.scan_named(Names::Register, span);
                self.scan_optional_equals();
                self.scan_int();
            } else if given.is_none() && self.scan_keyword("bdir") {
                given = Some(self.scan_direction_as(false, span));
            } else if given.is_none() && self.scan_keyword("dir") {
                given = Some(self.scan_direction(span));
            } else {
                return given.unwrap_or_else(|| self.direction_at("dir.body").as_int());
            }
        }
    }

    pub(crate) fn note_box_direction(&mut self, register: Option<i64>, direction: Option<i64>) {
        if self.out.plugins.engine.has_ptex() || self.engine_value_set(USED) {
            self.set_box_slot(register, "dir", direction.map_or(Value::Unknown, Value::Int));
        }
    }

    pub(crate) fn begin_box_direction(&mut self, direction: Option<i64>) {
        if let Some(nest) = self.env.nest() {
            self.env.set_nest(crate::engine::mode::Nest { direction, ..nest });
        }
        for key in ["dir.body", "dir.par", "dir.text"] {
            if self.direction_at(key) != direction.map_or(Value::Unknown, Value::Int) {
                self.set_direction(key, direction, false);
            }
        }
        if self.turned() {
            *self.natural = None;
        }
    }
}
