//! //! `Machine` reads tokens, expands macros, executes the primitives of `builtins` and maintains
//! the save stack. An undecided conditional is analyzed branch by branch and the environments
//! merged. A macro that re-enters itself past `Config::max_expansions` is widened.

pub mod explore;

use crate::engine::builtins::Primitive;
use crate::engine::tex::TextClass;

pub const UNKNOWN_NAME: &str = "\u{2}unknown name:";

pub const UNKNOWN_NAME_GAP: char = '\u{3}';

pub const TYPED_TEXT: &str = "text of:";

pub const MORE_DIGITS: &str = "\u{2}unknown more digits:";

pub const REST_SERIAL: char = '\u{4}';

/// Marks integer digits as `\the` prints them, with no leading zero (tex.web §§ 103, 104): at
/// least one digit, `0` only where it is alone; after a printed sign or digit, none after a `0`.
pub const LEAD_MARK: char = '\u{6}';

pub const REST_SERIALS: usize = 32;

pub const BOUNDED_BASE: usize = 2 * TextClass::COUNT + (TextClass::COUNT + 1) * REST_SERIALS;

/// Conditional nesting of text passed over unexpanded (tex.web § 494). A name of unknown
/// meaning counts as no conditional: unknown text is assumed balanced, as a cut assumes closed
/// what it opened (`unbalanced-path`). A skip says so (`unknown-kind`). A caller that counts `\or`s at its own level cannot
/// rule one out there, and gives up (`case_arms`).
#[derive(Default)]
pub struct CondDepth(pub usize);

impl CondDepth {
    pub fn role(p: Option<Primitive>) -> u8 {
        match p {
            Some(Primitive::If(_)) => 1,
            Some(Primitive::Fi) => 2,
            Some(Primitive::Else) => 3,
            Some(Primitive::Or) => 4,
            _ => 0,
        }
    }

    pub fn feed(&mut self, p: Option<Primitive>) -> Option<Primitive> {
        match (Self::role(p), self.0) {
            (1, _) => self.0 += 1,
            (2, d) if d > 0 => self.0 -= 1,
            (2..=4, 0) => return p,
            _ => {}
        }
        None
    }
}
