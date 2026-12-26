//! Counting what a run allocates, so `limits.memory` can stop it before the
//! operating system has to.
//!
//! Each run counts on its own ([`Run`]): runs side by side in one process
//! (parallel tests, the language server) never see each other's memory.
//! A run alone in the process answers for all of it ([`charged`]).
//!
//! A run stops itself at a limit, between two steps. What no step ends (one step that takes the memory or the time
//! itself, work beside any run) ends the process instead, with one line that names the limit ([`end`], [`hold`]).

use std::sync::atomic::{AtomicUsize, Ordering};

/// `limits.memory`, 0 for none.
pub static LIMIT: AtomicUsize = AtomicUsize::new(0);

/// `limits.memory`, `None` for no limit.
pub fn limit() -> Option<u64> {
    Some(LIMIT.load(Ordering::Relaxed) as u64).filter(|&bytes| bytes > 0)
}
