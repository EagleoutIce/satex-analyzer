//! Counts what a run allocates, per run, so `limits.memory` can stop it before the operating system does.

pub use satex_tex::analysis::budget::*;
#[cfg(any(not(feature = "mimalloc"), target_os = "emscripten"))]
use std::alloc::System;
use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

#[cfg(all(feature = "mimalloc", not(target_os = "emscripten")))]
struct System;

#[cfg(all(feature = "mimalloc", not(target_os = "emscripten")))]
impl System {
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

static PROCESS: Counter = Counter::new();

static TOTAL: AtomicI64 = AtomicI64::new(0);

static RUNS: AtomicUsize = AtomicUsize::new(0);

static WHOLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub struct Counter {
    live: AtomicI64,
    peak: AtomicUsize,
    over: std::sync::atomic::AtomicBool,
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

    /// A refused allocation aborts the process, so the block that crosses the limit is granted and the run stops at its
    /// next token ([`over`]). Meanwhile it may take half the limit more.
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
    static CURRENT: Cell<Option<&'static Counter>> = const { Cell::new(None) };
}

fn current() -> &'static Counter {
    CURRENT.try_with(Cell::get).ok().flatten().unwrap_or(&PROCESS)
}

/// One run's counter. Its threads enter it too ([`Run::enter`]). Leaked, so never dangling.
#[derive(Clone, Copy)]
pub struct Run(&'static Counter);

impl Run {
    pub fn start() -> (Run, Entered) {
        let run = Run(Box::leak(Box::new(Counter::new())));
        let mut entered = run.enter();
        entered.outermost = entered.outer.is_none();
        if entered.outermost {
            RUNS.fetch_add(1, Ordering::Relaxed);
        }
        (run, entered)
    }

    pub fn current() -> Option<Run> {
        CURRENT.with(Cell::get).map(Run)
    }

    pub fn enter(&self) -> Entered {
        settle();
        Entered { outer: CURRENT.with(|c| c.replace(Some(self.0))), outermost: false }
    }
}

pub struct Entered {
    outer: Option<&'static Counter>,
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

pub fn whole_process(on: bool) {
    WHOLE.store(on, Ordering::Relaxed);
}

static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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
        let _ = std::thread::Builder::new().name("limits".into()).stack_size(256 << 10).spawn(watch);
    });
}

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

#[cfg_attr(not(all(feature = "mimalloc", not(target_os = "emscripten"))), allow(unused_variables))]
pub fn keep_freed(on: bool) {
    #[cfg(all(feature = "mimalloc", not(target_os = "emscripten")))]
    if on && std::env::var_os("MIMALLOC_PURGE_DELAY").is_none() {
        // SAFETY: sets one option to a plain value, which mimalloc reads atomically.
        unsafe { libmimalloc_sys::mi_option_set(PURGE_DELAY, -1) };
        // The end of the process takes the memory back whole; mimalloc would first visit every page.
        if std::env::var_os("MIMALLOC_SHOW_STATS").is_none() {
            // SAFETY: as above
            unsafe { libmimalloc_sys::mi_option_set(DESTROY_ON_EXIT, 2) };
        }
    }
}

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

#[cfg(all(feature = "mimalloc", not(target_os = "emscripten")))]
const PURGE_DELAY: libmimalloc_sys::mi_option_t = 15;

/// 1 frees all memory at exit, 2 leaves the exit to the system.
#[cfg(all(feature = "mimalloc", not(target_os = "emscripten")))]
const DESTROY_ON_EXIT: libmimalloc_sys::mi_option_t = 22;

pub fn set_limit(bytes: u64) {
    LIMIT.store(usize::try_from(bytes).unwrap_or(usize::MAX), Ordering::Relaxed);
}

pub struct Counted;

thread_local! {
    static PENDING: Cell<isize> = const { Cell::new(0) };
}

const BATCH: isize = 256 << 10;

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

fn settle() {
    if let Ok(now) = PENDING.try_with(|p| p.replace(0))
        && now != 0
    {
        flush(now, 0);
    }
}

fn flush(bytes: isize, last: isize) -> bool {
    let counter = current();
    let (bytes, last) = (bytes as i64, last as i64);
    let now = counter.live.fetch_add(bytes, Ordering::Relaxed) + bytes;
    TOTAL.fetch_add(bytes, Ordering::Relaxed);
    // Only the run's own bytes count: an over-limit run stops between tokens, never by failing another's allocation.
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

fn overrun(last: usize, limit: usize) -> bool {
    let total = TOTAL.load(Ordering::Relaxed).max(0) as usize;
    HELD.load(Ordering::Relaxed)
        && total > limit.saturating_add(limit / 2)
        && (total.saturating_sub(last) > limit || last > limit)
}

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
        give(footprint(layout.size()));
        // SAFETY: the caller's contract, passed on
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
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

pub fn in_use() -> usize {
    settle();
    current().live()
}

pub fn charged() -> usize {
    let own = in_use();
    if !WHOLE.load(Ordering::Relaxed) || RUNS.load(Ordering::Relaxed) > 1 {
        return own;
    }
    charge(own, TOTAL.load(Ordering::Relaxed).max(0) as usize, resident())
}

fn charge(own: usize, total: usize, resident: Option<usize>) -> usize {
    own.max(total).max(resident.unwrap_or(total))
}

pub fn live() -> usize {
    settle();
    TOTAL.load(Ordering::Relaxed).max(0) as usize
}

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

const UNKNOWN: usize = usize::MAX;

const RESIDENT_EVERY: usize = 50;

fn read_resident() -> Option<usize> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: usize = statm.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages << 12)
}

pub fn over() -> bool {
    current().over.load(Ordering::Relaxed)
}

pub fn peak() -> usize {
    settle();
    current().peak.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_what_it_hands_out() {
        let before = in_use();
        let block = vec![0u8; 1 << 20];
        let held = in_use();
        drop(block);
        assert!(held >= before);
        assert!(peak() >= held);
    }

    #[test]
    fn the_block_that_passes_the_limit_is_granted() {
        const LIMIT: usize = 1000;
        let run = Counter::new();
        assert!(run.admit(LIMIT, 10, LIMIT) && !run.over.load(Ordering::Relaxed));
        assert!(run.admit(2 * LIMIT, LIMIT, LIMIT));
        assert!(run.over.load(Ordering::Relaxed), "the run stops at its next token");
        assert!(run.admit(2 * LIMIT + LIMIT / 2, 1, LIMIT));
        assert!(!run.admit(2 * LIMIT + LIMIT / 2 + 1, 1, LIMIT));
        let run = Counter::new();
        assert!(run.admit(LIMIT + 1, 1, LIMIT) && run.admit(LIMIT + 1 + LIMIT / 2, LIMIT / 2, LIMIT));
        assert!(!run.admit(LIMIT + 2 + LIMIT / 2, 1, LIMIT));
        assert!(!Counter::new().admit(LIMIT + 2, LIMIT + 1, LIMIT));
        assert!(Counter::new().admit(usize::MAX, usize::MAX, 0));
    }

    /// A resident size that cannot be read must not look like a small process, or the memory limit never fires.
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
        let shows = std::env::var_os("MIMALLOC_SHOW_STATS").is_some();
        // SAFETY: as above
        assert_eq!(unsafe { libmimalloc_sys::mi_option_get(DESTROY_ON_EXIT) } == 2, !shows);
    }
}
