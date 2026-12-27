//! What every layer of [SaTeX](https://eagleoutice.github.io/satex-analyzer/) stands on: collections, text and file helpers,
//! progress. It knows nothing of TeX.

#![cfg_attr(not(test), deny(clippy::disallowed_methods))]

#[macro_use]
pub mod util;
pub mod fixed;

/// Pushes onto a stack that path snapshots share. A shared stack is copied with room to
/// grow, so the push does not copy it twice.
pub fn push_shared<T: Clone>(stack: &mut std::rc::Rc<Vec<T>>, item: T) {
    if let Some(own) = std::rc::Rc::get_mut(stack) {
        own.push(item);
        return;
    }
    let mut copy = Vec::with_capacity(stack.len() * 2 + 1);
    copy.extend_from_slice(stack);
    copy.push(item);
    *stack = std::rc::Rc::new(copy);
}

/// A fact the code relies on, checked in every profile the tests use (they run optimized, where
/// `debug_assert!` is compiled out). Keep the condition cheap: it also runs in the shipped binary.
#[macro_export]
macro_rules! invariant {
    ($cond:expr $(,)?) => { if !$cond { panic!("invariant broken: {}", stringify!($cond)) } };
    ($cond:expr, $($msg:tt)+) => { if !$cond { panic!("invariant broken: {}", format_args!($($msg)+)) } };
}
