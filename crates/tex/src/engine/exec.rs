//! The effect of every primitive in `builtins`.

use crate::engine::builtins::Arith;
use crate::engine::value::{self};

/// tex.web §§ 1238-1240: `\advance` is 32-bit addition, which wraps.
/// `\multiply` uses `mult_integers` (count) or `nx_plus_y` (dimension, up to `\maxdimen`), `\divide` uses `x_over_n`.
/// `None` is "Arithmetic overflow".
pub fn int_arith(a: i64, b: i64, op: Arith, dimen: bool) -> Option<i64> {
    match op {
        Arith::Advance => Some(value::wrap(a + b)),
        Arith::Multiply => value::mult_and_add(a, b, 0, if dimen { value::MAX_DIMEN } else { value::MAX_INT }),
        Arith::Divide => value::x_over_n(a, b),
    }
}
