//! Pieces of work a thread did, by kind: what an answer costs, told apart from the time it took.

use std::cell::RefCell;

thread_local! {
    static DONE: RefCell<Vec<(&'static str, u64)>> = const { RefCell::new(Vec::new()) };
}

/// One more piece of `kind`.
pub fn did(kind: &'static str) {
    add(kind, 1);
}

/// `n` more pieces of `kind`.
pub fn add(kind: &'static str, n: u64) {
    DONE.with_borrow_mut(|done| match done.iter_mut().find(|(k, _)| *k == kind) {
        Some((_, count)) => *count += n,
        None => done.push((kind, n)),
    });
}

/// The pieces of `kind` this thread did while `f` ran, with what `f` gives.
pub fn during<T>(kind: &str, f: impl FnOnce() -> T) -> (T, u64) {
    let done = || DONE.with_borrow(|done| done.iter().find(|(k, _)| *k == kind).map_or(0, |(_, n)| *n));
    let before = done();
    let out = f();
    (out, done() - before)
}
