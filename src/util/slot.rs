//! A thread's setting in force for one piece of work. Work ends by unwinding often, not only on a bug: a newer
//! text abandons a run ([`crate::analysis::probe::abandonable`]), and [`super::guard::caught`] goes on after a
//! panic. A setting put back by a plain statement then stays for whatever this thread does next.

use std::cell::{Cell, RefCell};
use std::thread::LocalKey;

/// A thread-local holding a `T` that can be exchanged.
pub(crate) trait Slot<T: 'static>: 'static {
    fn swap(&'static self, value: T) -> T;
}

impl<T: 'static> Slot<T> for LocalKey<Cell<T>> {
    fn swap(&'static self, value: T) -> T {
        self.replace(value)
    }
}

impl<T: 'static> Slot<T> for LocalKey<RefCell<T>> {
    fn swap(&'static self, value: T) -> T {
        self.replace(value)
    }
}

/// What a slot held before, put back when this goes.
pub(crate) struct Held<T: 'static, S: Slot<T> + ?Sized> {
    slot: &'static S,
    outer: Option<T>,
}

impl<T: 'static, S: Slot<T> + ?Sized> Held<T, S> {
    /// `slot` holds `value` for as long as the result lives.
    pub(crate) fn new(slot: &'static S, value: T) -> Self {
        Held { slot, outer: Some(slot.swap(value)) }
    }

    /// Puts the outer value back: what the slot held at the end.
    pub(crate) fn end(mut self) -> T {
        self.slot.swap(self.outer.take().expect("put back once"))
    }
}

impl<T: 'static, S: Slot<T> + ?Sized> Drop for Held<T, S> {
    fn drop(&mut self) {
        if let Some(outer) = self.outer.take() {
            self.slot.swap(outer);
        }
    }
}

/// `f` with `slot` holding `value`: its result, and what the slot held at the end.
pub(crate) fn within<T: 'static, S: Slot<T> + ?Sized, R>(slot: &'static S, value: T, f: impl FnOnce() -> R) -> (R, T) {
    let held = Held::new(slot, value);
    let out = f();
    (out, held.end())
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        static DEPTH: Cell<u32> = const { Cell::new(0) };
        static NOTES: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    }

    /// Intuition: a setting ends with the work it was made for, however that work ends. Bug pinned: an abandoned
    /// or crashed run left its settings on the thread, and the next run of a language server had them.
    #[test]
    fn a_setting_ends_with_its_work_however_it_ends() {
        let (out, last) = within(&NOTES, vec![1], || NOTES.with_borrow_mut(|n| n.push(2)));
        assert_eq!((out, last), ((), vec![1, 2]));
        assert!(NOTES.take().is_empty());
        assert!(crate::util::guard::caught(|| within(&DEPTH, 1, || panic!("a bug"))).is_err());
        let left = std::panic::catch_unwind(|| within(&DEPTH, 1, || std::panic::resume_unwind(Box::new(()))));
        assert!(left.is_err());
        assert_eq!(DEPTH.get(), 0);
    }
}
