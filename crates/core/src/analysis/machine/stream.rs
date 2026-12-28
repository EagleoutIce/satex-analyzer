//! A run's findings while it goes on (`stream:` in `satex.yaml`): now and then it concludes a copy
//! of itself, as a budget stopping there would. What a prefix says of a line may still change
//! later, so readers show it as provisional.

use super::{Analysis, LimitHit, Machine};
use crate::util::slot::Held;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub const PREFIX: &str = "prefix";

pub type Stream = Box<dyn FnMut(Analysis)>;

thread_local! {
    static STREAM: RefCell<Option<Stream>> = const { RefCell::new(None) };
    static ARMED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn streaming<T>(then: Stream, f: impl FnOnce() -> T) -> T {
    struct Outer(Option<Stream>);
    impl Drop for Outer {
        fn drop(&mut self) {
            STREAM.set(self.0.take());
        }
    }
    let _outer = Outer(STREAM.replace(Some(then)));
    f()
}

pub type Passed = Box<dyn FnMut(&Analysis)>;

thread_local! {
    static PASSED: RefCell<Option<Passed>> = const { RefCell::new(None) };
}

pub fn passing<T>(then: Passed, f: impl FnOnce() -> T) -> T {
    struct Outer(Option<Passed>);
    impl Drop for Outer {
        fn drop(&mut self) {
            PASSED.set(self.0.take());
        }
    }
    let _outer = Outer(PASSED.replace(Some(then)));
    f()
}

pub(super) fn hears_passed() -> bool {
    PASSED.with_borrow(Option::is_some)
}

pub(super) fn passed(analysis: &Analysis) {
    if let Some(mut then) = PASSED.take() {
        then(analysis);
        PASSED.set(Some(then));
    }
}

pub(super) struct Streaming(
    crate::engine::tex::FileId,
    Rc<str>,
    Instant,
    (crate::engine::tex::FileId, u32),
    u64,
    u64,
    Option<Edited>,
    bool,
    #[allow(dead_code)] Held<bool, std::thread::LocalKey<std::cell::Cell<bool>>>,
);

pub(super) type Edited = (std::path::PathBuf, u32, u32);

/// A prefix costs as much as all before it, so a resumed run hands on none until its own steps keep
/// that within `stream.share_percent`. An error on an edited line does not wait.
const CONCLUDED: u64 = 128;

impl Analysis {
    pub fn prefix(&self) -> bool {
        self.limits.iter().any(|hit| hit.key == PREFIX)
    }

    pub fn prefix_for_error(&self) -> bool {
        self.limits.iter().any(|hit| hit.key == PREFIX && hit.value == 1)
    }

    pub fn read_line(&self, path: &std::path::Path, line: u32) -> bool {
        let file = self.files.iter().position(|f| std::path::Path::new(&f.path) == path);
        file.and_then(|f| f.try_into().ok()).is_some_and(|f| self.facts.lines.contains_key(&(f, line)))
    }
}

impl Machine<'_> {
    pub(super) fn stream(&mut self, id: crate::engine::tex::FileId, source: &str, edited: Option<Edited>) {
        let on = self.cfg.stream.enabled && STREAM.with_borrow(Option::is_some) && !ARMED.get();
        let due = Instant::now() + Duration::from_millis(self.cfg.stream.after_ms);
        let looked = self.out.steps.wrapping_sub(super::CHECK_INTERVAL);
        let steps = self.out.steps;
        self.checkpoints.stream = on.then(|| {
            let armed = Held::new(&ARMED, true);
            Box::new(Streaming(id, Rc::from(source), due, (id, 0), looked, steps, edited, false, armed))
        });
    }

    pub(super) fn stream_error(&mut self, at: crate::engine::tex::Span) {
        let Some(stream) = self.checkpoints.stream.as_mut() else { return };
        let files = &self.out.files;
        let here = |(path, lo, hi): &Edited| {
            (*lo..=*hi).contains(&at.line)
                && files.get(usize::from(at.file)).is_some_and(|f| std::path::Path::new(&f.path) == path)
        };
        if stream.6.as_ref().is_some_and(here) {
            (stream.5, stream.6, stream.7) = (0, None, true);
            (stream.2, stream.3) = (Instant::now(), (at.file, at.line));
            stream.4 = self.out.steps.wrapping_sub(super::CHECK_INTERVAL);
        }
    }

    pub(super) fn stream_end(&mut self) {
        self.checkpoints.stream = None;
    }

    pub(super) fn prefix_due(&mut self) -> bool {
        let steps = self.out.steps;
        let share = u64::from(self.cfg.stream.share_percent.clamp(1, 100));
        let waits = |s: &&mut Box<Streaming>| {
            let own = steps.saturating_sub(s.5).saturating_mul(CONCLUDED * share);
            steps.wrapping_sub(s.4) >= super::CHECK_INTERVAL && own >= steps.saturating_mul(100 - share)
        };
        let Some(stream) = self.checkpoints.stream.as_mut().filter(waits) else { return false };
        if Instant::now() < stream.2 {
            stream.4 = steps;
            return false;
        }
        let last = stream.3;
        let line = super::checkpoint::reading_file(&self.input)
            .is_some_and(|(mouth, lookahead)| !lookahead && self.project_file(mouth.file) && self.here() != last);
        // On a path through an undecided conditional the bindings are one path's, not the run's.
        line && !self.env.forking() && !crate::analysis::probe::run_cancelled() && !crate::analysis::probe::preempted()
    }

    fn here(&self) -> (crate::engine::tex::FileId, u32) {
        let at = self.position_span();
        (at.file, at.line)
    }

    pub(super) fn hand_prefix(&mut self) {
        let Some(mut stream) = self.checkpoints.stream.take() else { return };
        let Some(mut then) = STREAM.take() else { return };
        let clock = Instant::now();
        self.settle_sites();
        let mut prefix = self.kept();
        prefix.stop_run();
        let value = u64::from(std::mem::take(&mut stream.7));
        prefix.out.limits.push(LimitHit { key: PREFIX, value, at: self.position_span(), count: 1 });
        then(prefix.conclude(stream.0, &stream.1));
        STREAM.set(Some(then));
        let (took, cfg) = (clock.elapsed(), &self.cfg.stream);
        let share = u32::from(cfg.share_percent.clamp(1, 100));
        stream.2 = Instant::now() + (took * (100 - share) / share).max(Duration::from_millis(cfg.every_ms));
        if self.cfg.verbose >= 2 {
            crate::util::progress::note!("satex: prefix at step {} took {:.3}s", self.out.steps, took.as_secs_f64());
        }
        stream.3 = self.here();
        self.checkpoints.stream = Some(stream);
    }
}
