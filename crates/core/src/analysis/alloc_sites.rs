//! Call stacks of sampled allocations (`--features alloc-sites`, `SATEX_ALLOC_SITES=<file>`). Frame-pointer samplers
//! lose the allocating function, as glibc's `malloc` keeps none.

use std::cell::Cell;
use std::io::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

thread_local! {
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

static SEEN: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

#[cfg(unix)]
extern "C" fn report() {
    eprintln!("allocs {} bytes {}", SEEN.load(Ordering::Relaxed), BYTES.load(Ordering::Relaxed));
}

fn every() -> u64 {
    static EVERY: OnceLock<u64> = OnceLock::new();
    *EVERY.get_or_init(|| std::env::var("SATEX_ALLOC_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(100_003))
}

pub fn note(size: usize) {
    let first = SEEN.fetch_add(1, Ordering::Relaxed) == 0;
    #[cfg(unix)]
    if first && std::env::var_os("SATEX_ALLOC_COUNT").is_some() {
        // SAFETY: `report` is a plain `extern "C"` function that lives as long as the program
        unsafe { libc::atexit(report) };
    }
    #[cfg(not(unix))]
    let _ = first;
    BYTES.fetch_add(size as u64, Ordering::Relaxed);
    if INSIDE.try_with(|i| i.replace(true)).unwrap_or(true) {
        return;
    }
    if SEEN.load(Ordering::Relaxed).is_multiple_of(every())
        && let Some(path) = std::env::var_os("SATEX_ALLOC_SITES")
    {
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        let frames: Vec<&str> = trace.lines().map(str::trim).collect();
        let mut line = format!("{size}");
        let own = |at: &str| at.starts_with("at ") && !at.contains("/library/") && !at.contains("/.cargo/");
        let skip = |at: &str| at.contains("alloc_sites.rs") || at.contains("budget.rs");
        for w in frames.windows(2).filter(|w| own(w[1]) && !skip(w[1])).take(12) {
            line.push_str(&format!(" | {} | {}", w[0], w[1]));
        }
        if let Ok(mut f) = crate::util::append(path.as_ref()) {
            let _ = writeln!(f, "{line}");
        }
    }
    let _ = INSIDE.try_with(|i| i.set(false));
}
