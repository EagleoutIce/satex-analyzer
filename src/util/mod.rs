#[macro_use]
pub(crate) mod names;
pub mod color;
pub(crate) mod digest;
pub mod equiv;
pub mod guard;
pub mod keys;
pub(crate) mod markdown;
pub(crate) mod nearest;
pub mod process;
pub mod progress;
pub mod timing;
pub mod url;

/// `count word`, with an `s` unless the count is one ("1 file", "3 files").
pub fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// `m` locked, even if a panicking holder poisoned it (the data stays usable).
pub fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The time since the Unix epoch (zero if the clock is before it).
pub fn unix_now() -> std::time::Duration {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default()
}

/// `f` of each item, on a thread each where one starts, else here: the browser's build has none,
/// and `std::thread::scope`'s `spawn` panicked there ("failed to spawn thread"). The results in order.
pub(crate) fn spread<T: Send, R: Send>(items: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    use std::sync::{Mutex, PoisonError};
    let cells: Vec<Mutex<Option<T>>> = items.into_iter().map(|t| Mutex::new(Some(t))).collect();
    let f = &f;
    let take = |cell: &Mutex<Option<T>>| cell.lock().unwrap_or_else(PoisonError::into_inner).take();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (cells.iter())
            .map(|cell| std::thread::Builder::new().spawn_scoped(scope, || take(cell).map(f)).ok())
            .collect();
        (handles.into_iter().zip(&cells))
            .map(|(handle, cell)| match handle {
                Some(h) => h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
                // no thread started: the item is still in its cell
                None => take(cell).map(f),
            })
            .map(|r| r.expect("each item runs once"))
            .collect()
    })
}

/// Waits up to 2 s for `done`. A lock this process released stays held while a process
/// another thread spawns has yet to `exec`: the child holds a copy of every open file
/// until then (with one thread spawning, 17 % of releases were still held right after,
/// target/scratch/forkflock). So a test asks for released, not released at once.
#[cfg(test)]
pub(crate) fn eventually(mut done: impl FnMut() -> bool) -> bool {
    (0..100).any(|_| {
        done() || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            false
        }
    }) || done()
}
