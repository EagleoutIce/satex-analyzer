//! TeX's basic scanning routines (tex.web part 26): ⟨number⟩, ⟨dimen⟩,
//! ⟨glue⟩ and keywords, read with `get_x_token` like `scan_int`, `scan_dimen`, `scan_glue`
//! and `scan_keyword`. A value satex cannot know is `None`, but its tokens
//! are still consumed, keeping the input in step with the engine's.

use crate::engine::tex::{Catcode, Interner, Tok, Token};
use crate::engine::value::{MAX_INT_DIGITS, Num};

/// The prefix of the names of unknown digits typed with their interval
/// ([`Machine::digits_in`]).
pub const TYPED_DIGITS: &str = "\u{2}unknown digits:";

/// The interval of a whole typed number's name, not a slice or rest.
pub fn typed_range(name: &str) -> Option<Num> {
    let (range, _) = name.strip_prefix(TYPED_DIGITS)?.split_once('#')?;
    let (lo, hi) = range.split_once("..")?;
    Some(Num::range(lo.parse().ok()?, hi.parse().ok()?))
}

/// The number `text` spells as `\the` prints one: an optional `-`, then
/// one typed number or digits with no leading zero. Not `-0`, which a
/// dimension prints (`-0.5pt`) and no number's digits spell.
pub fn printed_number(text: &[Token], interner: &Interner) -> Option<Num> {
    match text {
        [t, rest @ ..] if t.tok == Tok::Chr('-', Catcode::Other) => {
            printed_number(rest, interner).filter(|n| n.lo > 0).map(|n| n.neg())
        }
        [t] if let Some(num) = t.cs().and_then(|s| typed_range(interner.name(s))) => Some(num),
        _ if text.is_empty() || text.len() > MAX_INT_DIGITS as usize => None,
        _ => {
            let digits: String = text
                .iter()
                .map(|t| match t.tok {
                    Tok::Chr(c @ '0'..='9', Catcode::Other) => Some(c),
                    _ => None,
                })
                .collect::<Option<_>>()?;
            (digits.len() == 1 || !digits.starts_with('0')).then(|| digits.parse().ok().map(Num::exact))?
        }
    }
}

/// A slice name `lo..hi@k:i:j:whole`: places `[i, j)` of the `k`-digit
/// spelling of the typed number named `whole` (after [`TYPED_DIGITS`]).
pub fn slice_of(name: &str) -> Option<(u32, u32, u32, &str)> {
    let (_, cut) = name.strip_prefix(TYPED_DIGITS)?.split_once('@')?;
    let mut it = cut.splitn(4, ':');
    let mut place = || it.next()?.parse::<u32>().ok();
    let (k, i, j) = (place()?, place()?, place()?);
    Some((k, i, j, it.next()?))
}

/// The length of a slice cut before the number's length is chosen: its
/// last slice runs to the end, which [`OPEN`] marks too.
pub const OPEN: u32 = 0;

/// Whether a slice of length `l` from place `i` goes on where one of
/// length `k` ending at `j` stops: one of them may still be open.
pub fn continues((k, j): (u32, u32), (l, i): (u32, u32)) -> bool {
    i == j && (k == l || k == OPEN || l == OPEN)
}

/// Whether slices up to `j` of a number of length `k` spell all of it.
pub fn complete(k: u32, j: u32) -> bool {
    j == k
}

/// The value of an interval holding one number.
pub fn exact(n: &Num) -> Option<i64> {
    (n.lo == n.hi).then_some(n.lo)
}
