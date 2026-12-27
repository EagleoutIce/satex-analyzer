//! Counting what a run allocates, so `limits.memory` can stop it before the
//! operating system has to.
//!
//! Each run counts on its own ([`Run`]): runs side by side in one process
//! (parallel tests, the language server) never see each other's memory.
//! A run alone in the process answers for all of it ([`charged`]).
//!
//! A run stops itself at a limit, between two steps. What no step ends (one step that takes the memory or the time
//! itself, work beside any run) ends the process instead, with one line that names the limit ([`end`], [`hold`]).

pub use satex_tex::analysis::budget::*;
#[cfg(any(not(feature = "mimalloc"), target_os = "emscripten"))]
use std::alloc::System;
use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

/// The allocator the count wraps (feature `mimalloc`). Plain entry points
/// serve blocks aligned to a word, the slower aligned ones the rest.
#[cfg(all(feature = "mimalloc", not(target_os = "emscripten")))]
struct System;

#[cfg(all(feature = "mimalloc", not(target_os = "emscripten")))]
impl System {
    /// mimalloc aligns every block to at least a word.
    const PLAIN: usize = std::mem::size_of::<usize>();
}

#[cfg(all(feature = "mimalloc", not(target_os = "emscripten")))]
// SAFETY: every block comes from mimalloc and goes back to it, aligned as its layout asks
unsafe impl GlobalAlloc for System {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() <= Self::PLAIN {
            // SAFETY: nonzero size (GlobalAlloc's contract); word alignment is all the layout asks.
            return unsafe { libmimalloc_sys::mi_malloc(layout.size()) }.cast();
        }
        // SAFETY: the caller's contract, passed on
        unsafe { mimalloc::MiMalloc.alloc(layout) }
    }

    #[inline]
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: mi_free takes a block of either entry point.
        unsafe { mimalloc::MiMalloc.dealloc(pointer, layout) }
    }

    #[inline]
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if layout.align() <= Self::PLAIN {
            // SAFETY: `pointer` came from this allocator; the moved block is word-aligned too.
            return unsafe { libmimalloc_sys::mi_realloc(pointer.cast(), new_size) }.cast();
        }
        // SAFETY: the caller's contract, passed on; `pointer` came from mimalloc
        unsafe { mimalloc::MiMalloc.realloc(pointer, layout, new_size) }
    }
}

/// What the whole process holds, for allocations made outside any run.
static PROCESS: Counter = Counter::new();

/// Everything live in the process, every run's share included.
static TOTAL: AtomicI64 = AtomicI64::new(0);

/// Runs going on now, not counting nested ones ([`Run::start`]).
static RUNS: AtomicUsize = AtomicUsize::new(0);

/// Whether a run alone answers for the process ([`whole_process`]).
static WHOLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Live and peak bytes. Live may dip below zero when a run frees older blocks; reads clamp at zero.
pub struct Counter {
    // 64 bits on wasm32 too: its memory reaches 4 GiB.
    live: AtomicI64,
    peak: AtomicUsize,
    /// Set once the run holds more than `limits.memory`: it stops at its next step.
    over: std::sync::atomic::AtomicBool,
    /// What the run held when it first passed `limits.memory`.
    crossed: AtomicUsize,
}

impl Counter {
    const fn new() -> Counter {
        Counter {
            live: AtomicI64::new(0),
            peak: AtomicUsize::new(0),
            over: std::sync::atomic::AtomicBool::new(false),
            crossed: AtomicUsize::new(0),
        }
    }

    /// Whether the run may hold `now` bytes after an allocation of `last` under `limit`.
    ///
    /// A refused allocation aborts the process (Rust cannot unwind from one), so the
    /// block that crosses the limit is granted, up to the limit's size. The run then
    /// stops at its next token ([`over`]). Until then it may take half the limit more,
    /// and a block no run under the limit could hold is refused.
    fn admit(&self, now: usize, last: usize, limit: usize) -> bool {
        if limit == 0 || now <= limit {
            return true;
        }
        if !self.over.swap(true, Ordering::Relaxed) {
            self.crossed.store(now, Ordering::Relaxed);
            return last <= limit;
        }
        now <= self.crossed.load(Ordering::Relaxed).saturating_add(limit / 2)
    }

    fn live(&self) -> usize {
        self.live.load(Ordering::Relaxed).max(0) as usize
    }
}

thread_local! {
    /// The run this thread allocates for. None outside a run.
    static CURRENT: Cell<Option<&'static Counter>> = const { Cell::new(None) };
}

fn current() -> &'static Counter {
    CURRENT.try_with(Cell::get).ok().flatten().unwrap_or(&PROCESS)
}

/// One run's counter. Its threads enter it too ([`Run::enter`]). Leaked, so never dangling.
#[derive(Clone, Copy)]
pub struct Run(&'static Counter);

impl Run {
    /// A fresh counter, entered on this thread until the guard drops.
    pub fn start() -> (Run, Entered) {
        let run = Run(Box::leak(Box::new(Counter::new())));
        let mut entered = run.enter();
        // A run nested in another (a package cache, a probe) is part of it.
        entered.outermost = entered.outer.is_none();
        if entered.outermost {
            RUNS.fetch_add(1, Ordering::Relaxed);
        }
        (run, entered)
    }

    /// The run this thread counts for, to hand to a thread it starts.
    pub fn current() -> Option<Run> {
        CURRENT.with(Cell::get).map(Run)
    }

    /// Counts this thread's allocations for the run until the guard drops.
    pub fn enter(&self) -> Entered {
        settle();
        Entered { outer: CURRENT.with(|c| c.replace(Some(self.0))), outermost: false }
    }
}

/// Restores the thread's previous run when dropped.
pub struct Entered {
    outer: Option<&'static Counter>,
    /// Whether this started a run, counted in [`RUNS`].
    outermost: bool,
}

impl Drop for Entered {
    fn drop(&mut self) {
        settle();
        CURRENT.with(|c| c.set(self.outer));
        if self.outermost {
            RUNS.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// Lets a run alone in the process answer for all of it. Set by the binary, not by tests.
pub fn whole_process(on: bool) {
    WHOLE.store(on, Ordering::Relaxed);
}

/// Whether the process ends at a limit it goes half of it past ([`hold`]).
static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Holds the whole process to its limits, for a command that reads one document and ends: it ends where the bytes of
/// all its threads pass `limits.memory` by half, or where work stood still ([`crate::util::BEAT`]) for one and a half
/// times `seconds` (0: no end).
pub fn hold(seconds: u64) {
    HELD.store(true, Ordering::Relaxed);
    static WATCH: std::sync::Once = std::sync::Once::new();
    if seconds == 0 {
        return;
    }
    WATCH.call_once(|| {
        let watch = move || {
            use crate::util::BEAT;
            let (mut seen, mut since) = (BEAT.load(Ordering::Relaxed), std::time::Instant::now());
            loop {
                std::thread::sleep(std::time::Duration::from_millis(200));
                let now = BEAT.load(Ordering::Relaxed);
                if now != seen {
                    (seen, since) = (now, std::time::Instant::now());
                } else if since.elapsed().as_millis() as u64 > seconds.saturating_mul(1500) {
                    end("seconds", seconds);
                }
            }
        };
        // Without a thread to spare the runs still stop themselves.
        let _ = std::thread::Builder::new().name("limits".into()).stack_size(256 << 10).spawn(watch);
    });
}

/// Ends the process at `limits.key`, saying so. Called where nothing may be allocated.
#[cold]
fn end(key: &str, value: u64) -> ! {
    use std::io::Write;
    let mut text = [0u8; 256];
    let mut left = &mut text[..];
    let _ = writeln!(
        left,
        "satex: stopped: one step took all that limits.{key} ({value}) gives and half of it more, so there is no \
         result. Raise it with --set limits.{key}=N, 0 for no limit"
    );
    let unwritten = left.len();
    let text = &text[..text.len() - unwritten];
    #[cfg(unix)]
    {
        // SAFETY: writes from a live buffer; `_exit` runs no handler that would allocate.
        unsafe {
            libc::write(2, text.as_ptr().cast(), text.len());
            libc::_exit(1)
        }
    }
    #[cfg(not(unix))]
    {
        let _ = std::io::stderr().write_all(text);
        std::process::exit(1)
    }
}

/// Keeps freed pages for reuse (`keep_freed` in `satex.yaml`). Otherwise a run that frees and
/// regrows big tables faults every page in again, a fifth of a long text's cycles. An explicit
/// `MIMALLOC_PURGE_DELAY` wins.
#[cfg_attr(not(all(feature = "mimalloc", not(target_os = "emscripten"))), allow(unused_variables))]
pub fn keep_freed(on: bool) {
    #[cfg(all(feature = "mimalloc", not(target_os = "emscripten")))]
    if on && std::env::var_os("MIMALLOC_PURGE_DELAY").is_none() {
        // SAFETY: sets one option to a plain value, which mimalloc reads atomically.
        unsafe { libmimalloc_sys::mi_option_set(PURGE_DELAY, -1) };
    }
}

/// `free`, whose memory goes back to the system: kept for reuse ([`keep_freed`]) it would count as held.
pub(crate) fn give_back(free: impl FnOnce()) {
    #[cfg(all(feature = "mimalloc", not(target_os = "emscripten")))]
    // SAFETY: options are plain values mimalloc reads atomically, and a collect only frees what no one holds.
    unsafe {
        let kept = libmimalloc_sys::mi_option_get(PURGE_DELAY);
        libmimalloc_sys::mi_option_set(PURGE_DELAY, 0);
        free();
        libmimalloc_sys::mi_collect(true);
        libmimalloc_sys::mi_option_set(PURGE_DELAY, kept);
    }
    #[cfg(not(all(feature = "mimalloc", not(target_os = "emscripten"))))]
    free();
}

/// `mi_option_purge_delay` in mimalloc.h (v2, v3). libmimalloc-sys names no constant.
#[cfg(all(feature = "mimalloc", not(target_os = "emscripten")))]
const PURGE_DELAY: libmimalloc_sys::mi_option_t = 15;

/// Sets `limits.memory`, which every run is held to.
pub fn set_limit(bytes: u64) {
    LIMIT.store(usize::try_from(bytes).unwrap_or(usize::MAX), Ordering::Relaxed);
}

/// The system allocator, counting what is live. Only the binary installs it, so
/// library users get a count of zero and no limit.
pub struct Counted;

thread_local! {
    /// Bytes (negative when freed) not yet in the counter. Flushed per [`BATCH`],
    /// since an atomic update per allocation is a hot cost.
    static PENDING: Cell<isize> = const { Cell::new(0) };
}

/// How far a thread's count may run ahead of its counter.
const BATCH: isize = 256 << 10;

/// Counts `bytes` as live (negative: freed). False, counting nothing, when the run may not hold them.
/// Inlined, with the rare batch flush out of line: every allocation and free runs it.
#[inline(always)]
fn count(bytes: isize) -> bool {
    match PENDING.try_with(|p| {
        let now = p.get() + bytes;
        p.set(now);
        now
    }) {
        Ok(now) if now.abs() < BATCH => true,
        now => count_batch(now.ok(), bytes),
    }
}

/// [`count`] past a batch, or on a thread torn down (`now` is `None`).
#[cold]
#[inline(never)]
fn count_batch(now: Option<isize>, bytes: isize) -> bool {
    match now {
        Some(now) => {
            _ = PENDING.try_with(|p| p.set(0));
            flush(now, bytes)
        }
        None => flush(bytes, bytes),
    }
}

/// The pending bytes of this thread to its counter now.
fn settle() {
    if let Ok(now) = PENDING.try_with(|p| p.replace(0))
        && now != 0
    {
        flush(now, 0);
    }
}

/// Adds `bytes` to the counter. Where the run may not hold them, takes back `last` and refuses.
fn flush(bytes: isize, last: isize) -> bool {
    let counter = current();
    let (bytes, last) = (bytes as i64, last as i64);
    let now = counter.live.fetch_add(bytes, Ordering::Relaxed) + bytes;
    TOTAL.fetch_add(bytes, Ordering::Relaxed);
    // Only the run's own bytes count: a run over the limit stops between tokens, never by failing another's allocation.
    let limit = LIMIT.load(Ordering::Relaxed);
    let admitted = counter.admit(now.max(0) as usize, last.max(0) as usize, limit);
    let refused = !admitted && !std::ptr::eq(counter, &PROCESS);
    if last > 0 && limit > 0 && WHOLE.load(Ordering::Relaxed) && (refused || overrun(last as usize, limit)) {
        end("memory", limit as u64);
    }
    if refused && last > 0 {
        counter.live.fetch_sub(last, Ordering::Relaxed);
        TOTAL.fetch_sub(last, Ordering::Relaxed);
        return false;
    }
    if now > 0 && now as usize > counter.peak.load(Ordering::Relaxed) {
        counter.peak.fetch_max(now as usize, Ordering::Relaxed);
    }
    true
}

/// Whether the process [`hold`]s itself to `limit`, and the block of `last` bytes takes it half of it past. The block
/// that crosses the limit is granted, as [`Counter::admit`] grants it.
fn overrun(last: usize, limit: usize) -> bool {
    let total = TOTAL.load(Ordering::Relaxed).max(0) as usize;
    HELD.load(Ordering::Relaxed)
        && total > limit.saturating_add(limit / 2)
        && (total.saturating_sub(last) > limit || last > limit)
}

/// What an allocation of `size` bytes takes from the system: a header word, 16-byte
/// granules, four words at least (glibc and dlmalloc). Small allocations take about twice their size.
fn footprint(size: usize) -> usize {
    const WORD: usize = std::mem::size_of::<usize>();
    (size + WORD).max(4 * WORD).next_multiple_of(16)
}

#[inline(always)]
fn take(bytes: usize) -> bool {
    count(bytes as isize)
}

#[inline(always)]
fn give(bytes: usize) {
    count(-(bytes as isize));
}

// SAFETY: hands every call to `System` unchanged and only counts beside it; a refused one returns null
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        #[cfg(feature = "alloc-sites")]
        super::alloc_sites::note(layout.size());
        let bytes = footprint(layout.size());
        if !take(bytes) {
            return std::ptr::null_mut();
        }
        // SAFETY: the caller's contract, passed on
        let pointer = unsafe { System.alloc(layout) };
        if pointer.is_null() {
            give(bytes);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // Counted first, so the free is the last call.
        give(footprint(layout.size()));
        // SAFETY: the caller's contract, passed on
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // A growing list's moves are sampled with the allocations.
        #[cfg(feature = "alloc-sites")]
        super::alloc_sites::note(new_size);
        let (old, new) = (footprint(layout.size()), footprint(new_size));
        if new > old && !take(new - old) {
            return std::ptr::null_mut();
        }
        // SAFETY: the caller's contract, passed on
        let moved = unsafe { System.realloc(pointer, layout, new_size) };
        match (moved.is_null(), new > old) {
            (true, true) => give(new - old),
            (false, false) => give(old - new),
            _ => {}
        }
        moved
    }
}

/// Bytes this run (or, outside one, the process) holds right now.
pub fn in_use() -> usize {
    settle();
    current().live()
}

/// What `limits.memory` is checked against. Runs side by side count their own. A run alone
/// in the binary counts all of it: the process's allocations or, where known, the resident size, whichever is more.
pub fn charged() -> usize {
    let own = in_use();
    if !WHOLE.load(Ordering::Relaxed) || RUNS.load(Ordering::Relaxed) > 1 {
        return own;
    }
    charge(own, TOTAL.load(Ordering::Relaxed).max(0) as usize, resident())
}

/// The charge of a run alone in the binary: its own count, the process's count, and the resident
/// size where it can be read. An unreadable resident size is no evidence of a small one, so the
/// charge then stays on the counted bytes, which the allocator tallies without any file.
fn charge(own: usize, total: usize, resident: Option<usize>) -> usize {
    own.max(total).max(resident.unwrap_or(total))
}

/// Bytes live in the whole process, every run's.
pub fn live() -> usize {
    settle();
    TOTAL.load(Ordering::Relaxed).max(0) as usize
}

/// Resident bytes, re-read every [`RESIDENT_EVERY`] ms or after the count moves by a 64th of the limit
/// (a file read is too slow per check). None where unknown.
fn resident() -> Option<usize> {
    static CLOCK: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    static READ_AT: AtomicUsize = AtomicUsize::new(0);
    static READ_WITH: AtomicUsize = AtomicUsize::new(0);
    static LAST: AtomicUsize = AtomicUsize::new(UNKNOWN);
    let now = CLOCK.elapsed().as_millis() as usize + RESIDENT_EVERY;
    let total = TOTAL.load(Ordering::Relaxed).max(0) as usize;
    let moved = total.abs_diff(READ_WITH.load(Ordering::Relaxed)) > LIMIT.load(Ordering::Relaxed) / 64;
    let at = READ_AT.load(Ordering::Relaxed);
    if at != 0 && now < at + RESIDENT_EVERY && !moved {
        return Some(LAST.load(Ordering::Relaxed)).filter(|&b| b != UNKNOWN);
    }
    READ_AT.store(now, Ordering::Relaxed);
    READ_WITH.store(total, Ordering::Relaxed);
    let bytes = read_resident();
    LAST.store(bytes.unwrap_or(UNKNOWN), Ordering::Relaxed);
    bytes
}

/// The cached resident size when the last read failed.
const UNKNOWN: usize = usize::MAX;

/// Milliseconds between two reads of the resident size.
const RESIDENT_EVERY: usize = 50;

/// The resident set size from Linux's `/proc/self/statm`. None elsewhere.
fn read_resident() -> Option<usize> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: usize = statm.split_whitespace().nth(1)?.parse().ok()?;
    // 4 KiB pages on every Linux target satex builds for.
    Some(pages << 12)
}

/// Whether this run has held more than `limits.memory`.
pub fn over() -> bool {
    current().over.load(Ordering::Relaxed)
}

/// The most this run has held at once.
pub fn peak() -> usize {
    settle();
    current().peak.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_what_it_hands_out() {
        // Tests do not install this allocator, so the count only has to stay consistent.
        let before = in_use();
        let block = vec![0u8; 1 << 20];
        let held = in_use();
        drop(block);
        assert!(held >= before);
        assert!(peak() >= held);
    }

    /// The block that crosses the limit is granted, so the run stops at its next token, and
    /// later growth is bounded. Pins the abort "memory allocation of 536870996 bytes failed".
    #[test]
    fn the_block_that_passes_the_limit_is_granted() {
        const LIMIT: usize = 1000;
        let run = Counter::new();
        assert!(run.admit(LIMIT, 10, LIMIT) && !run.over.load(Ordering::Relaxed));
        // One block from under the limit to twice it is granted.
        assert!(run.admit(2 * LIMIT, LIMIT, LIMIT));
        assert!(run.over.load(Ordering::Relaxed), "the run stops at its next token");
        // After that it may take half the limit more, no more.
        assert!(run.admit(2 * LIMIT + LIMIT / 2, 1, LIMIT));
        assert!(!run.admit(2 * LIMIT + LIMIT / 2 + 1, 1, LIMIT));
        // A run one byte over the limit is held to half the limit more too.
        let run = Counter::new();
        assert!(run.admit(LIMIT + 1, 1, LIMIT) && run.admit(LIMIT + 1 + LIMIT / 2, LIMIT / 2, LIMIT));
        assert!(!run.admit(LIMIT + 2 + LIMIT / 2, 1, LIMIT));
        // A block no run under the limit could hold is refused at once.
        assert!(!Counter::new().admit(LIMIT + 2, LIMIT + 1, LIMIT));
        // No limit, no refusal.
        assert!(Counter::new().admit(usize::MAX, usize::MAX, 0));
    }

    /// A resident size that cannot be read must not look like a small process: the charge falls back
    /// to the counted bytes and never drops below them, so the memory limit still fires.
    #[test]
    fn an_unreadable_resident_size_is_not_zero() {
        assert_eq!(charge(10, 500, None), 500);
        assert_eq!(charge(10, 500, Some(900)), 900);
        assert_eq!(charge(10, 500, Some(0)), 500);
    }

    #[test]
    fn a_run_counts_apart_from_the_process() {
        let (run, _entered) = Run::start();
        assert_eq!(in_use(), 0);
        let handed = Run::current().expect("entered");
        assert!(std::ptr::eq(run.0, handed.0));
    }

    /// With `keep_freed`, mimalloc keeps freed pages, so a regrown table faults no page.
    /// Pins the option id: a wrong one sets another option and keeps the faults.
    #[cfg(all(feature = "mimalloc", not(target_os = "emscripten")))]
    #[test]
    fn keeping_freed_memory_turns_purging_off() {
        if std::env::var_os("MIMALLOC_PURGE_DELAY").is_some() {
            return;
        }
        // SAFETY: reads one option by value.
        let before = unsafe { libmimalloc_sys::mi_option_get(PURGE_DELAY) };
        assert!(before >= 0, "purging is on by default");
        keep_freed(true);
        // SAFETY: as above
        assert_eq!(unsafe { libmimalloc_sys::mi_option_get(PURGE_DELAY) }, -1);
    }
}
