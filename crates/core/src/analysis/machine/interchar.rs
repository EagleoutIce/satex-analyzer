//! XeTeX's inter-character token lists: the main loop reads `\XeTeXinterchartoks ⟨a⟩ ⟨b⟩` between a
//! character of class ⟨a⟩ and one of class ⟨b⟩ (xetex.web `check_for_inter_char_toks`,
//! `check_for_post_char_toks`). xeCJK and ucharclasses switch fonts and set glue with them.

use super::*;
use crate::analysis::facts::Code;
use crate::engine::builtins::{Material, ModeCmd};
use crate::engine::mode::Modes;
use crate::engine::tex::RegKind;
use crate::engine::value::Value;

/// `char_class_boundary`: the class of what is no character.
const BOUNDARY: i64 = 4095;
/// `char_class_ignored`: a character of this class leaves the run as it is.
const IGNORED: i64 = 4096;
/// Engine key of the class the run of characters stands at (`prev_class`), unset at a boundary.
const RUN: &str = "interrun";
/// Engine key: nonzero after an ignored character, whose run ends without a list (`space_class`).
const AFTER_IGNORED: &str = "interrun.ignored";
/// The list that holds the character a list was put before (`backed_up_char`).
const RUN_CHAR: &str = "interrun.char";

impl Machine<'_> {
    /// Whether a run of characters is open: the next command that is none ends it.
    pub(super) fn in_char_run(&mut self) -> bool {
        self.out.plugins.engine.has_xetex() && self.fixed_engine_int(RUN) != Some(0)
    }

    /// `token` is about to act in the main loop. Whether a list is read before it: both are pushed then.
    pub(super) fn inter_char(&mut self, token: Token) -> bool {
        if !self.out.plugins.engine.has_xetex() {
            return false;
        }
        let noexpanded = self.read_noexpanded(token);
        let c = match token.cs().or_else(|| self.active_cs(token)).map(|sym| (sym, self.env.meaning_to_move(sym))) {
            Some((_, Meaning::Unknown | Meaning::Undefined)) => return false,
            Some((_, m)) if !noexpanded && self.expandable_meaning(&m) => return false,
            // It asks once its number is read ([`Machine::inter_char_code`]).
            Some((_, Meaning::Primitive(Primitive::Mode(ModeCmd::Horizontal(Material::Char))))) => return false,
            Some((sym, Meaning::Register(RegKind::Char, _))) => match self.env.value(sym).as_int() {
                Some(c) => u32::try_from(c).ok(),
                None => Some(u32::from(crate::engine::tex::UNKNOWN_OTHER)),
            },
            _ => match self.category_of(token) {
                Some(Catcode::Letter | Catcode::Other) => self.typeset_code(token),
                _ => None,
            },
        };
        match c {
            Some(c) => self.inter_char_code(c, token),
            None => self.in_char_run() && self.end_char_run(token, noexpanded),
        }
    }

    /// [`Machine::inter_char`] of the character `c` that `token` sets.
    pub(crate) fn inter_char_code(&mut self, c: u32, token: Token) -> bool {
        if !self.out.plugins.engine.has_xetex() || !self.mode.within(Modes::ANY_HORIZONTAL) {
            return false;
        }
        let state = self.inter_char_state(token.span);
        if state.is_some_and(|n| n <= 0) {
            return false;
        }
        // The character a list was put before begins no run again: its list is still on top, read out.
        let marker = self.engine_sym(RUN_CHAR);
        let backed_up = self
            .input
            .last()
            .is_some_and(|f| read_out(f) && matches!(f, Frame::Tokens { expanding: Some(s), .. } if *s == marker));
        let known = c < u32::from(crate::engine::tex::UNKNOWN_HEX_OTHER);
        let class = known.then(|| self.engine_slot_int("charclass.", &format!("charclass.{c}"))).flatten();
        if class == Some(IGNORED) {
            self.set_engine(AFTER_IGNORED, Value::Int(1), true);
            return false;
        }
        let before = self.fixed_engine_int(RUN).map(|n| if n == 0 { BOUNDARY } else { n - 1 });
        let list = match (before, class) {
            (Some(BOUNDARY), _) if backed_up => Some(Rc::from([])),
            (Some(a), Some(b)) => self.inter_char_list(a, b, token.span),
            _ => self.no_inter_char_lists().then(|| Rc::from([])),
        };
        match (state, list) {
            (Some(_), Some(list)) if !list.is_empty() => {
                let c = match (token.tok, char::from_u32(c)) {
                    (Tok::Chr(..), _) | (_, None) => token,
                    (_, Some(c)) => {
                        let cat = if self.category_of(token) == Some(Catcode::Letter) {
                            Catcode::Letter
                        } else {
                            Catcode::Other
                        };
                        Token::new(Tok::Chr(c, cat), token.span)
                    }
                };
                self.set_engine(RUN, Value::Int(0), true);
                self.push_run_char(c);
                self.push_inter_char(list, token.span);
                return true;
            }
            (_, Some(list)) if list.is_empty() => {}
            _ => self.unknown_inter_char(token.span),
        }
        self.set_engine(RUN, class.map_or(Value::Unknown, |n| Value::Int(n + 1)), true);
        if self.fixed_engine_int(AFTER_IGNORED) != Some(0) {
            self.set_engine(AFTER_IGNORED, Value::Int(0), true);
        }
        false
    }

    /// `token`, no character, ends the run (`check_for_post_char_toks`).
    fn end_char_run(&mut self, token: Token, noexpanded: bool) -> bool {
        let (last, ignored) = (self.fixed_engine_int(RUN), self.fixed_engine_int(AFTER_IGNORED));
        self.set_engine(RUN, Value::Int(0), true);
        self.set_engine(AFTER_IGNORED, Value::Int(0), true);
        let state = self.inter_char_state(token.span);
        if state.is_some_and(|n| n <= 0) || ignored.is_some_and(|n| n != 0) {
            return false;
        }
        let list = match last {
            Some(a) => self.inter_char_list(a - 1, BOUNDARY, token.span),
            None => self.no_inter_char_lists().then(|| Rc::from([])),
        };
        match list {
            Some(list) if list.is_empty() => false,
            Some(list) if state.is_some() && ignored.is_some() => {
                if noexpanded {
                    self.unread_noexpanded(token)
                } else {
                    self.unread(token)
                }
                self.push_inter_char(list, token.span);
                true
            }
            _ => {
                self.unknown_inter_char(token.span);
                false
            }
        }
    }

    /// `\XeTeXinterchartoks a b`, empty where never set, one path per list where joined paths hold several.
    fn inter_char_list(&mut self, a: i64, b: i64, span: Span) -> Option<Rc<[Token]>> {
        if self.engine_unpinned("interchartoks.") {
            return None;
        }
        let sym = self.engine_sym_fmt(format_args!("interchartoks.{a}.{b}"));
        self.split_values(sym, span);
        match self.env.value(sym) {
            Value::Toks(list) => Some(list),
            _ if self.env.get(sym).is_none() => Some(Rc::from([])),
            _ => None,
        }
    }

    /// Whether lists are read (`\XeTeXinterchartokenstate`): one path per value where joined paths hold several and
    /// there may be a list to read.
    fn inter_char_state(&mut self, span: Span) -> Option<i64> {
        const STATE: &str = "XeTeXinterchartokenstate";
        if self.int_parameter(STATE).is_none() && !self.no_inter_char_lists() {
            let sym = self.intern(STATE);
            self.split_values(sym, span);
        }
        self.int_parameter(STATE)
    }

    /// Whether no pair of classes can hold a list, whatever the classes are.
    fn no_inter_char_lists(&mut self) -> bool {
        let prefix = format!("{}interchartoks.", crate::engine::commands::ENGINE);
        self.bound_shaped(&prefix, "")
            .into_iter()
            .all(|sym| self.env.get(sym).is_none() || matches!(self.env.value(sym), Value::Toks(t) if t.is_empty()))
    }

    fn push_run_char(&mut self, c: Token) {
        let sym = self.engine_sym(RUN_CHAR);
        self.end_used_up_lists();
        self.held_tokens += 1;
        let at = (self.conds.len(), self.env.group_id(), self.env.assignments);
        // `upper`: its end is no call's.
        self.push_frame(Frame::Tokens { toks: Rc::from([c]), pos: 0, expanding: Some(sym), held: 1, upper: true, at });
    }

    fn push_inter_char(&mut self, list: Rc<[Token]>, span: Span) {
        let sym = self.intern("XeTeXinterchartoks");
        self.push_inserted(sym, list, span);
    }

    fn unknown_inter_char(&mut self, span: Span) {
        self.diagnose(
            Code::UnknownTokenList,
            span,
            "\\XeTeXinterchartoks is unknown here, and what it holds was not run".into(),
        );
    }
}
