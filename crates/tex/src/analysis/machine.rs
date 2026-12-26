//! The mouth, the gullet and the stomach.
//!
//! `Machine` reads tokens from an input stack, expands macros, executes the
//! primitives `builtins` declares, and maintains the save stack. Where TeX
//! needs runtime information the interpreter abstracts: an undecided
//! conditional is analyzed branch by branch and the environments merged, and
//! a macro re-entering itself past `Config::max_expansions` is widened
//! instead of unfolded.

pub mod explore;

use crate::engine::builtins::Primitive;
use crate::engine::tex::TextClass;

pub const UNKNOWN_NAME: &str = "\u{2}unknown name:";

pub const UNKNOWN_NAME_GAP: char = '\u{3}';

/// After [`UNKNOWN_NAME`]: the names of typed unknown text, the class as its letters and `+`
/// (at least one token) or `*` (perhaps none).
pub const TYPED_TEXT: &str = "text of:";

/// The name of unknown digits that may be none, before its serial.
pub const MORE_DIGITS: &str = "\u{2}unknown more digits:";

/// What parts a rest's serial from its name: a rest is its own text.
pub const REST_SERIAL: char = '\u{4}';

/// Marks integer digits as `\the` prints them, with no leading zero (tex.web §§ 103, 104): at
/// least one digit, `0` only where it is alone; after a printed sign or digit, none after a `0`.
pub const LEAD_MARK: char = '\u{6}';

/// How many serials rests of one class cycle through.
pub const REST_SERIALS: usize = 32;

/// Where the bounded names begin in the typed names
/// ([`crate::engine::env::bounded_index`]): after the classes and the rests.
pub const BOUNDED_BASE: usize = 2 * TextClass::COUNT + (TextClass::COUNT + 1) * REST_SERIALS;

/// Conditional nesting of text passed over unexpanded (tex.web § 494). A name of unknown
/// meaning counts as no conditional: unknown text is assumed balanced, as a cut assumes closed
/// what it opened (`unbalanced-path`). A skip says so (`unknown-kind`). A caller that counts `\or`s at its own level cannot
/// rule one out there, and gives up (`case_arms`).
#[derive(Default)]
pub struct CondDepth(pub usize);

impl CondDepth {
    /// What skipping sees of `p`: 1 a conditional, 2 `\fi`, 3 `\else`,
    /// 4 `\or`, 0 anything else.
    pub fn role(p: Option<Primitive>) -> u8 {
        match p {
            Some(Primitive::If(_)) => 1,
            Some(Primitive::Fi) => 2,
            Some(Primitive::Else) => 3,
            Some(Primitive::Or) => 4,
            _ => 0,
        }
    }

    /// Counts `p`; `\fi`, `\else` or `\or` at level 0 is returned.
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
