//! LuaTeX's `\U…` math commands (LuaTeX manual, "Math"; texmath.c): the characters of math
//! by name, and atoms whose delimiter is a family and a slot. Each scans what the engine scans.
//! One that has a TeX82 counterpart is it; what only LuaTeX builds has an unknown size.

use crate::analysis::facts::Severity;
use crate::analysis::machine::Machine;
use crate::engine::builtins::UMath;
use crate::engine::env::GroupKind;
use crate::engine::mode::Modes;
use crate::engine::tex::{Catcode, Span, Sym, Tok, Token};

impl Machine<'_> {
    pub(crate) fn umath_command(&mut self, command: UMath, by: Sym, span: Span) {
        match command {
            UMath::Script { sup } => {
                let (c, cat) = if sup { ('^', Catcode::Sup) } else { ('_', Catcode::Sub) };
                return self.unread(Token::new(Tok::Chr(c, cat), span));
            }
            UMath::Shift { start, display } => return self.umath_shift(start, display, by, span),
            UMath::Radical { root } => {
                self.scan_keywords(&["width"], &["left", "middle", "right"], &[]);
                let code = self.scan_family_slot();
                if !root {
                    if self.mode.within(Modes::ANY_MATH) {
                        self.math_accent(code, false);
                    }
                    return self.await_math_operand(span);
                }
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
        let error = |m: &mut Self, code: &'static str, text: String| m.diagnose(Severity::Warning, code, span, text);
        let open = match self.env.group_kind() {
            Some(GroupKind::Math { display }) => Some(display),
            _ => None,
        };
        if start && self.mode.within(Modes::ANY_MATH) || !start && open.is_none() && !self.mode.meets(Modes::ANY_MATH) {
            let text = format!("You can't use `\\{}' here", self.name(by));
            error(self, "misused-command", text);
            if start {
                *self.natural = None;
            }
            return;
        }
        if !start {
            if let Some(open) = open
                && open != display
            {
                let (kind, end) = if open { ("Display", "display") } else { ("Inline", "") };
                error(self, "display-half-closed", format!("{kind} math should end with \\Ustop{end}math"));
            }
            return self.math_shift(token, Some(display));
        }
        if self.horizontal_material(token) {
            return;
        }
        if display && !self.mode.meets(Modes::HORIZONTAL) {
            return error(self, "misused-command", "You can't use `\\Ustartdisplaymath' in a box".into());
        }
        self.math_shift(token, Some(display));
    }
}
