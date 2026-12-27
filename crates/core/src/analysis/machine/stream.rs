//! A run's findings while it goes on (`stream:` in `satex.yaml`). Every so often the run hands on a
//! prefix: a copy of itself concluded where it stands, as a budget that stopped it there would leave
//! it. A prefix is an analysis every reader already takes soundly: it is stopped
//! ([`Analysis::stopped`]), what it did not read may hold anything, and a rule saying something is
//! absent says so only as a precision note. What a prefix says of a line it read
//! ([`Analysis::read_line`]) may change later, when a build run or the end of a path takes it back.
//! A reader shows it as provisional until the run's end replaces it.

use super::{Analysis, LimitHit, Machine};
use crate::util::slot::Held;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The key of the [`LimitHit`] a prefix ends with: no limit of `limits`, the run goes on.
pub const PREFIX: &str = "prefix";

/// What gets a run's prefixes.
pub type Stream = Box<dyn FnMut(Analysis)>;

thread_local! {
    static STREAM: RefCell<Option<Stream>> = const { RefCell::new(None) };
    /// Whether a run hands on its prefixes: a run begun inside it (a package read aside) does not.
    static ARMED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `f`, whose document runs hand their prefixes to `then`.
pub fn streaming<T>(then: Stream, f: impl FnOnce() -> T) -> T {
    // put back when `f` unwinds too (a run stopped for a newer text)
    struct Outer(Option<Stream>);
    impl Drop for Outer {
        fn drop(&mut self) {
            STREAM.set(self.0.take());
        }
    }
    let _outer = Outer(STREAM.replace(Some(then)));
    f()
}

/// What gets each pass of a build that another follows.
pub type Passed = Box<dyn FnMut(&Analysis)>;

thread_local! {
    static PASSED: RefCell<Option<Passed>> = const { RefCell::new(None) };
}

/// `f`, whose builds hand every pass that another follows to `then`.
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

/// A pass of the build ended, and another follows.
pub(super) fn passed(analysis: &Analysis) {
    // taken while it runs: a build the reader starts itself hands on nothing
    if let Some(mut then) = PASSED.take() {
        then(analysis);
        PASSED.set(Some(then));
    }
}

/// A run handing on prefixes: its main file and text, when the next is due, the last prefix's line,
/// the step the clock was last read at before it was due, the step the run began or resumed at, the lines
/// edited since the last run, whether the next is due for an error on one ([`Analysis::prefix_for_error`]), and
/// [`ARMED`] for as long as it hands them on.
pub(super) struct Streaming(
    crate::engine::tex::FileId,
    Rc<str>,
    Instant,
    (crate::engine::tex::FileId, u32),
    u64,
    u64,
    Option<Edited>,
    bool,
    // held, not read
    #[allow(dead_code)] Held<bool, std::thread::LocalKey<std::cell::Cell<bool>>>,
);

/// The file edited since the last run, its first and last changed line.
pub(super) type Edited = (std::path::PathBuf, u32, u32);

/// A prefix costs as much as all before it: what a step of the run costs, in steps a prefix concludes. A resumed run
/// hands on none before its own steps bring its prefix within `stream.share_percent`: what stands before is the last
/// run's, whose findings show. An error on an edited line does not wait.
const CONCLUDED: u64 = 128;

impl Analysis {
    /// Whether this is a prefix of a run that goes on.
    pub fn prefix(&self) -> bool {
        self.limits.iter().any(|hit| hit.key == PREFIX)
    }

    /// Whether it was handed on for TeX's error on an edited line: its reader waits for that error, and the run for
    /// the reader.
    pub fn prefix_for_error(&self) -> bool {
        self.limits.iter().any(|hit| hit.key == PREFIX && hit.value == 1)
    }

    /// Whether the run read line `line` of the project file it names `path` to its end.
    pub fn read_line(&self, path: &std::path::Path, line: u32) -> bool {
        let file = self.files.iter().position(|f| std::path::Path::new(&f.path) == path);
        file.and_then(|f| f.try_into().ok()).is_some_and(|f| self.facts.lines.contains_key(&(f, line)))
    }
}

impl Machine<'_> {
    /// The document's run begins, after the edit `edited`: its prefixes go to who asked for them ([`streaming`]).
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

    /// TeX's error at `at`. On an edited line it is what the edit's author waits for: a prefix is due once
    /// that line is read, not after `stream.after_ms`.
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

    /// The run [`Machine::stream`] armed is over.
    pub(super) fn stream_end(&mut self) {
        self.checkpoints.stream = None;
    }

    /// Whether a prefix is due: its time has come, and the run reads another line of a project file than
    /// the last one stood at. A newer text or a waiting request gets none.
    pub(super) fn prefix_due(&mut self) -> bool {
        // Until it is due the clock is read as often as the budgets read it, not at every command.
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
        // Not on a path through an undecided conditional: its bindings are one path's, not the run's.
        line && !self.env.forking() && !crate::analysis::probe::run_cancelled() && !crate::analysis::probe::preempted()
    }

    fn here(&self) -> (crate::engine::tex::FileId, u32) {
        let at = self.position_span();
        (at.file, at.line)
    }

    /// Concludes a copy of the run where it stands and hands it on; the run goes on.
    pub(super) fn hand_prefix(&mut self) {
        let Some(mut stream) = self.checkpoints.stream.take() else { return };
        // Taken while it runs: a run the reader starts itself hands on nothing.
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
