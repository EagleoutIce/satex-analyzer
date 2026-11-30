//! A run's findings while it goes on (`stream:` in `satex.yaml`). Every so often the run hands on
//! a prefix: a copy of itself concluded where it stands, as a budget that stopped it there would
//! leave it. So a prefix is an analysis every reader already takes soundly: it is stopped
//! ([`Analysis::stopped`]), what it did not read may hold anything, and a rule that says something
//! is absent from the document says so only as a precision note. What a prefix says of a line it
//! read ([`Analysis::read_line`]) may still change, as a later run of the build or the end of
//! a path the run follows may take it back: a reader shows it as provisional and lets the run's
//! end replace it.

use super::{Analysis, LimitHit, Machine};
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

/// A run that hands on its prefixes: the main file and its text, when the next is due, the
/// line the last one stood at, and the step the clock was last read at before it was due.
pub(super) struct Streaming(crate::engine::tex::FileId, Rc<str>, Instant, (crate::engine::tex::FileId, u32), u64);

impl Analysis {
    /// Whether this is a prefix of a run that goes on.
    pub fn prefix(&self) -> bool {
        self.limits.iter().any(|hit| hit.key == PREFIX)
    }

    /// Whether the run read line `line` of the project file it names `path` to its end.
    pub fn read_line(&self, path: &std::path::Path, line: u32) -> bool {
        let file = self.files.iter().position(|f| std::path::Path::new(&f.path) == path);
        file.and_then(|f| f.try_into().ok()).is_some_and(|f| self.facts.lines.contains_key(&(f, line)))
    }
}

impl Machine<'_> {
    /// The document's run begins: its prefixes go to who asked for them ([`streaming`]).
    pub(super) fn stream(&mut self, id: crate::engine::tex::FileId, source: &str) {
        let on = self.cfg.stream.enabled && STREAM.with_borrow(Option::is_some) && !ARMED.replace(true);
        let due = Instant::now() + Duration::from_millis(self.cfg.stream.after_ms);
        let looked = self.out.steps.wrapping_sub(super::CHECK_INTERVAL);
        self.checkpoints.stream = on.then(|| Box::new(Streaming(id, Rc::from(source), due, (id, 0), looked)));
    }

    /// The run [`Machine::stream`] armed is over.
    pub(super) fn stream_end(&mut self) {
        if self.checkpoints.stream.take().is_some() {
            ARMED.set(false);
        }
    }

    /// Whether a prefix is due: its time has come, and the run reads another line of a project
    /// file than the last one stood at. A newer text or a waiting request gets none.
    pub(super) fn prefix_due(&mut self) -> bool {
        // Until it is due the clock is read as often as the budgets read it, not at every command.
        let steps = self.out.steps;
        let waits = |s: &&mut Box<Streaming>| steps.wrapping_sub(s.4) >= super::CHECK_INTERVAL;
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
        // The copy shares the site tables whole.
        self.expansion_sites.settle();
        self.call_runs.settle();
        self.out.graph.settle();
        let mut prefix = self.clone();
        (prefix.halted, prefix.out.exhausted) = (true, true);
        prefix.out.limits.push(LimitHit { key: PREFIX, value: 0, at: self.position_span(), count: 1 });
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
