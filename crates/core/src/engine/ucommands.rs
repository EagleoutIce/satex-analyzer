//! LuaTeX's `\U…` math commands (LuaTeX manual, "Math"; texmath.c): the characters of math
//! by name, and atoms whose delimiter is a family and a slot. Each scans what the engine scans.
//! One that has a TeX82 counterpart is it; what only LuaTeX builds has an unknown size.

use crate::analysis::facts::Severity;
use crate::analysis::machine::Machine;
use crate::code::Code;
use crate::engine::builtins::UMath;
use crate::engine::env::GroupKind;
use crate::engine::mode::Modes;
use crate::engine::tex::{Catcode, Span, Sym, Tok, Token};
use crate::engine::value::Value;

/// The level of the list a `\Uroot` waits for its radicand in, once its degree is read.
const DEGREE: &str = "degree";

impl Machine<'_> {
    pub(crate) fn umath_command(&mut self, command: UMath, by: Sym, span: Span) {
        match command {
            UMath::Script { sup } => {
                let (c, cat) = if sup { ('^', Catcode::Sup) } else { ('_', Catcode::Sub) };
                return self.unread(Token::new(Tok::Chr(c, cat), span));
            }
            UMath::Shift { start, display } => return self.umath_shift(start, display, by, span),
            UMath::Radical { root } => {
                if self.out.plugins.engine.has_luatex() {
                    self.scan_keywords(&["width"], &["left", "middle", "right"], &[]);
                }
                let code = self.scan_family_slot();
                if !root {
                    if self.mode.within(Modes::ANY_MATH) {
                        self.math_accent(code, false);
                    }
                    return self.await_math_operand(span);
                }
                // Its radicand follows the degree ([`Machine::degree_read`]).
                let level = self.env.depth() as i64;
                self.set_engine(DEGREE, Value::Int(level), false);
            }
            UMath::Along { .. } => {
                self.scan_keywords(&["width"], &["left", "middle", "right"], &[]);
                self.scan_family_slot();
            }
            UMath::Extensible => {
                self.scan_delimiter_options();
                self.scan_delimiter();
            }
            // The delimiter in the middle; `natural_before` began the fraction.
            UMath::Skewed { delims } => {
                // A second fraction of a list ("Ambiguous") drops two tokens for its delimiters, whatever they are.
                if std::mem::take(&mut self.scratch.ambiguous) {
                    for _ in 0..if delims { 2 } else { 0 } {
                        while let Some(token) = self.next_non_blank_x_token()
                            && token.cs().is_some_and(|sym| self.env.meaning(sym).is_relax())
                        {}
                    }
                    return;
                }
                for _ in 0..if delims { 3 } else { 1 } {
                    self.scan_delimiter();
                }
                self.scan_keywords(&[], &["exact", "noaxis"], &[]);
                return;
            }
            UMath::NoScript | UMath::Stack => {}
        }
        if self.mode.meets(Modes::ANY_MATH) {
            *self.natural = None;
        }
        if !matches!(command, UMath::Extensible | UMath::Along { list: false }) {
            self.await_math_operand(span);
        }
    }

    /// The character or group just read was an operand: whether it was the degree of a `\Uroot`, whose radicand follows.
    pub(crate) fn degree_read(&mut self) -> bool {
        let level = Value::Int(self.env.depth() as i64);
        let degree = self.out.plugins.engine.has_luatex() && self.engine_value(DEGREE) == level;
        if degree {
            self.set_engine(DEGREE, Value::Int(0), false);
        }
        degree
    }

    /// Any of these keywords, in any order: with a dimension, alone, or with a number.
    /// Whether there was one.
    pub(crate) fn scan_keywords(&mut self, dimens: &[&str], flags: &[&str], numbers: &[&str]) -> bool {
        let mut any = false;
        loop {
            if dimens.iter().any(|k| self.scan_keyword(k)) {
                self.scan_dimen();
            } else if numbers.iter().any(|k| self.scan_keyword(k)) {
                self.scan_int();
            } else if !flags.iter().any(|k| self.scan_keyword(k)) {
                return any;
            }
            any = true;
        }
    }

    /// The keywords of `\Uleft` and relatives, which set the delimiter's size, place and class.
    pub(crate) fn scan_delimiter_options(&mut self) -> bool {
        self.scan_keywords(&["height", "depth"], &["axis", "noaxis", "exact"], &["class"])
    }

    /// ⟨family⟩⟨slot⟩ as a TeX82 delimiter with no large variant, where it can be one.
    fn scan_family_slot(&mut self) -> Option<i64> {
        let (family, slot) = (self.scan_int(), self.scan_int());
        let (family, slot) = (family?, slot?);
        ((0..16).contains(&family) && (0..256).contains(&slot)).then_some(family << 20 | slot << 12)
    }

    /// maincontrol.c `run_math_shift_cs`: opens a formula of one kind, or closes the one open as
    /// its `$` would, whatever its kind, with an error where they differ.
    fn umath_shift(&mut self, start: bool, display: bool, by: Sym, span: Span) {
        let token = Token::new(Tok::Cs(by), span);
        let error = |m: &mut Self, code: Code, text: String| m.diagnose_as(Severity::Warning, code, span, text);
        let open = match self.env.group_kind() {
            Some(GroupKind::Math { display }) => Some(display),
            _ => None,
        };
        // In a formula a start is an error too, and then ends it as a stop of another kind does.
        let nested = start && self.mode.within(Modes::ANY_MATH);
        if nested && open.is_some() || !start && open.is_none() && !self.mode.meets(Modes::ANY_MATH) {
            let text = format!("You can't use `\\{}' here", self.name(by));
            error(self, Code::MisusedCommand, text);
            if !nested {
                return;
            }
        }
        if !start || nested {
            if let Some(open) = open
                && (nested || open != display)
            {
                let (kind, end) = if open { ("Display", "display") } else { ("Inline", "") };
                error(self, Code::DisplayHalfClosed, format!("{kind} math should end with \\Ustop{end}math"));
            }
            return self.math_shift(token, Some(display));
        }
        if self.horizontal_material(token) {
            return;
        }
        if display && !self.mode.meets(Modes::HORIZONTAL) {
            return error(self, Code::MisusedCommand, "You can't use `\\Ustartdisplaymath' in a box".into());
        }
        self.math_shift(token, Some(display));
    }
}
