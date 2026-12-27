//! Checkpoints make re-analysis after an edit fast. A run saves its state while it reads the
//! user's files. The next run resumes from the last checkpoint whose input is unchanged, with the
//! result of a full run.

pub(crate) mod disk;
pub use disk::Packing;

use super::explore::Drive;
use super::provisional;
use super::{Analysis, Frame, Machine};
use crate::engine::tex::{FileId, Mouth};
use crate::fixed::HashMap;
use crate::project::config::Config;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The whole state of a run at the start of a line in a user's file, with all paths joined.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Checkpoint<'a> {
    machine: Rc<Machine<'a>>,
    drive: Drive,
    /// Number of entries of [`Checkpoints::log`] read up to this checkpoint.
    reads: usize,
    /// Taken at or just before the last edit. Never dropped when the list thins out.
    pinned: bool,
    /// The latest checkpoint on the way to the edit's line. The next one on the way replaces it.
    toward: bool,
    /// The document's start, or just before it. Every body edit and rerun after a changed `.aux`
    /// resumes here at the latest. Never dropped, and copied early, so small.
    anchor: bool,
    /// An anchor taken before `\\begin{document}` ran: the next such one replaces it.
    opens: bool,
    /// Taken inside a line, under the token lists its commands left ([`Machine::within_due`]): only to
    /// resume from. The latest stays, and the one before the run first looked for a build file.
    within: bool,
    /// What copying the state allocated: the parts it does not share with the run.
    bytes: usize,
    /// What the run copied after it because this one still holds it ([`crate::fixed::copied`]), up to the next.
    after: usize,
    /// The slots used since the checkpoint before. A later run that skips the stretch by
    /// [`Machine::rejoin`] knows it leaves a slot alone.
    used: Option<Rc<Uses>>,
    /// The time of use here ([`crate::engine::env::LastUse`]), which the machine's copy does not keep.
    clock: u64,
    /// Its step, and its `reads`, as the last run counts them. Its machine counts as the run that took it.
    at: u64,
    /// The run whose numbers it holds: 0 the last one's, else one before it ([`Passed::runs`]).
    run: u32,
}

/// The slots a run read or wrote from step `since` on, with when it last did, and the slots it met
/// only by kind ([`crate::engine::env::Env::kind_touched`]), sorted by slot.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Uses {
    since: u64,
    all: Vec<(u32, u64)>,
    kind: Vec<(u32, u64)>,
    /// The slots read only as a side of decided number tests ([`crate::engine::env::Env::tested`]), and those tests.
    tested: Vec<(u32, u64)>,
    tests: Vec<crate::engine::env::Test>,
}

impl Uses {
    /// These uses, then `later`'s: one stretch.
    fn then(&self, later: &Uses) -> Uses {
        let merge = |a: &[(u32, u64)], b: &[(u32, u64)]| {
            let mut v: Vec<(u32, u64)> = a.iter().chain(b).copied().collect();
            v.sort_unstable();
            // Of each slot the latest use, which sorts last.
            v.reverse();
            v.dedup_by_key(|u| u.0);
            v.reverse();
            v
        };
        Uses {
            since: self.since.min(later.since),
            all: merge(&self.all, &later.all),
            kind: merge(&self.kind, &later.kind),
            tested: merge(&self.tested, &later.tested),
            tests: self.tests.iter().chain(&later.tests).copied().collect(),
        }
    }

    /// Whether `slot` was used at step `at` or later, in `of`.
    fn after(of: &[(u32, u64)], slot: u32, at: u64) -> bool {
        of.binary_search_by_key(&slot, |u| u.0).is_ok_and(|i| of[i].1 >= at)
    }

    /// Whether a test of `slot` at step `at` or later comes out otherwise once the slot holds `value`
    /// (`None`: no number).
    fn flips(&self, slot: u32, at: u64, value: Option<i64>) -> bool {
        let mut tests = self.tests.iter().filter(|t| t.0 == slot && t.5 >= at);
        Uses::after(&self.tested, slot, at)
            && !value.is_some_and(|v| tests.all(|t| crate::engine::env::test_holds(t, v)))
    }
}

/// `a`'s uses, then `b`'s, where `a` dropped some (`None`: none). Unknown uses (a run that did not
/// note them) make the whole stretch unknown.
fn then_uses(a: Option<Option<Rc<Uses>>>, b: Option<Rc<Uses>>) -> Option<Rc<Uses>> {
    match (a, b) {
        (None, b) => b,
        (Some(Some(a)), Some(b)) => Some(Rc::new(a.then(&b))),
        _ => None,
    }
}

/// Keeps the checkpoints `keep` names. A dropped one's uses go to the next kept one of its run, so each still
/// holds the uses since the one before. Those of the last dropped ones are returned (of the last run).
fn retain_uses(list: &mut Vec<Checkpoint>, mut keep: impl FnMut(&Checkpoint) -> bool) -> Option<Option<Rc<Uses>>> {
    let mut carry: HashMap<u32, Option<Rc<Uses>>> = HashMap::default();
    for mut c in std::mem::take(list) {
        match keep(&c) {
            true => {
                c.used = then_uses(carry.remove(&c.run), c.used.take());
                list.push(c);
            }
            false => {
                let used = then_uses(carry.remove(&c.run), c.used.take());
                carry.insert(c.run, used);
            }
        }
    }
    carry.remove(&0)
}

/// The checkpoints a run takes, and the drive it resumes with.
#[derive(Default)]
pub(super) struct Taker<'a> {
    pub(super) on: Option<Box<Taking<'a>>>,
    resume: Option<Box<Drive>>,
    /// A paragraph preview's end: the file, its last line, and whether the run has read the file yet.
    stop: Option<(crate::engine::tex::FileId, u32, bool)>,
    /// What gets the preview once the run reaches `stop`, which then goes on: a copy is concluded
    /// there ([`Machine::hand_preview`]). Without it the run halts at `stop`.
    preview: Option<Box<Pending>>,
    /// The prefixes this run hands on ([`Machine::hand_prefix`]).
    pub(super) stream: Option<Box<super::stream::Streaming>>,
}

/// A paragraph preview the run hands on at its end: the hook, the main file and its text, the
/// paragraph's file name and its first and last line.
struct Pending(Preview, crate::engine::tex::FileId, Rc<str>, String, u32, u32);

/// What a paragraph preview hands on: the run up to the edited paragraph's end, the
/// paragraph's file and its first and last line.
pub type Preview = Box<dyn FnOnce(Analysis, &str, u32, u32)>;

/// What a provisional run hands on: the whole document, the last run's rest spliced in
/// where the states first agree apart from the page being built.
pub type Lax = Box<dyn FnOnce(Analysis)>;

/// What the next resumed runs hand on early, besides their result.
#[derive(Default)]
pub struct RunHooks {
    /// For an edit inside a paragraph: run that paragraph first, from the same checkpoint,
    /// and hand it on. The paragraph is broken into lines from the state at its start and
    /// its own text, so its rows are those of the full run. Taken by the next run.
    pub preview: Option<Preview>,
    /// A provisional whole analysis, as soon as the state equals the last run's apart from
    /// the page being built (the lax page model of the Typeset view): every row after is the
    /// last run's, its pages marked not exact. The run itself goes on exact. Kept until it fires.
    pub provisional: Option<Lax>,
}

/// Lines `lo..=hi` of the paragraph `text` holds at `line`: up to the blank lines around it.
/// `None` on a blank line.
fn paragraph_at(text: &str, line: u32) -> Option<(u32, u32)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let blank = |i: usize| lines.get(i).is_none_or(|l| l.trim().is_empty());
    let at = (line as usize).checked_sub(1).filter(|&i| !blank(i))?;
    let lo = (0..at).rev().find(|&i| blank(i)).map_or(0, |i| i + 1);
    let hi = (at..lines.len()).find(|&i| blank(i)).unwrap_or(lines.len());
    Some((lo as u32 + 1, hi as u32))
}

pub(super) struct Taking<'a> {
    list: Vec<Checkpoint<'a>>,
    log: Vec<crate::project::overlay::Read>,
    every: u64,
    /// The spacing the body begins with: what the packages copy says nothing of what a page does.
    spacing: u64,
    next: u64,
    /// Step count at the last checkpoint.
    last: u64,
    /// Its time of use ([`crate::engine::env::LastUse`]).
    clock: u64,
    /// [`crate::fixed::copied`] there.
    copied: usize,
    /// Whether this run already pinned a checkpoint for its edit.
    pinned: bool,
    /// Distance in lines from the last checkpoint on the way to the edit's line.
    toward: u32,
    /// Whether `\begin{document}` had been read at the last checkpoint.
    document: bool,
    /// Whether the run looked for a file the build writes since it began or resumed.
    sought: bool,
    /// The steps to the next state inside a line, once one was taken there.
    within: u64,
    /// The pages passed at the last state ([`Machine::pages_passed`]).
    paged: u64,
    /// Whether a state at a line start of the body was taken since the run began or resumed.
    body: bool,
    /// The file the last state between lines stood in.
    file: Option<usize>,
    /// Past the edit's line: the pages passed ([`Machine::pages_passed`]) at the last checkpoint, and how many more to take (`limits.checkpoints_after_edit`).
    after: Option<(u64, u32)>,
    /// Where the last edit began. The next edit is likely nearby, so a checkpoint is taken there.
    edit: Option<Edit>,
    /// The edited file, the edit's last line and how many more checkpoints to take
    /// (`limits.checkpoints_after_edit`). Each of the first lines past it between paragraphs gets
    /// one, where the next edit's run may meet this one. The first may not: the call that ended the
    /// edited paragraph is still recorded there.
    past: Option<(PathBuf, u32, u32)>,
    /// The step where this run was last compared with the last run's state and differed. A
    /// checkpoint kept there would differ from that one alike.
    apart: Option<u64>,
    /// A run of the text before the edit that only places checkpoints around it
    /// ([`Checkpoints::plant`]), stopping at the latest at this step.
    until: Option<u64>,
    /// The last run, whose state this one may meet again after the edit.
    pub(super) prior: Prior<'a>,
    /// Assignments, saves and characters set when this run resumed: the runs differ only in what
    /// came after.
    pub(super) since: (u64, usize, u32),
    pub(super) parted: provisional::Parted,
    /// [`Checkpoints::least`].
    least: u64,
    /// Where this run's state first equals the last run's (see [`Checkpoints::converged`]).
    converged: Option<(String, u32, u64)>,
    /// Where an edit's run first went on from a later state of the last run instead ([`Machine::rejoin`]).
    went_on: Option<(String, u32, u64)>,
    /// The last run's end with this run's facts before the meeting line: this run's end.
    spliced: Option<Box<Machine<'a>>>,
    /// With `spliced`: how its run differs from the last one ([`super::Since`], its run not yet named).
    edited: Option<super::Since>,
    /// The expansions, occurrences and definitions recorded when this run resumed.
    rows: [usize; 3],
    /// What the last run read after the meeting line.
    tail: Vec<crate::project::overlay::Read>,
    /// After a splice: when this run and the last run's rest last read or wrote each slot.
    used: Option<Vec<u64>>,
    /// The main file, its text and [`RunHooks::provisional`], until it fires.
    pub(super) provisional: Option<(crate::engine::tex::FileId, Rc<str>, Lax)>,
    /// The state this run goes on from once it halts ([`Machine::rejoin`]), with what the last run
    /// read in the skipped stretch, and the steps skipped.
    rejoined: Option<Box<(Machine<'a>, Drive, Vec<crate::project::overlay::Read>)>>,
    skipped: u64,
    /// The states so passed over, and the stretches.
    passed: Vec<Checkpoint<'a>>,
    skips: Vec<Skip>,
    /// How many of this run's files the last run's states were matched against ([`Machine::probe_convergence`]).
    met_files: usize,
    /// Line starts a rerun did not compare with the last run's states ([`Machine::probe_convergence`]),
    /// while forking or scanning, and with no state of the last run there.
    unprobed: [u32; 2],
    /// The main file's text, which a rejoined state rereads.
    source: Rc<str>,
}

impl<'a> Taking<'a> {
    /// Taking checkpoints from where `m` stands, with none yet and no edit.
    fn new(m: &Machine<'a>, every: u64, least: u64, source: Rc<str>) -> Self {
        let facts = &m.out.facts;
        Taking {
            list: Vec::new(),
            log: Vec::new(),
            every,
            spacing: every,
            next: m.out.steps + every,
            last: m.out.steps,
            clock: m.env.touched.now(),
            copied: crate::fixed::copied(),
            pinned: false,
            toward: u32::MAX,
            document: m.out.document_depth.is_some(),
            sought: false,
            within: 0,
            paged: m.pages_passed(),
            body: false,
            file: None,
            after: None,
            edit: None,
            past: None,
            apart: None,
            until: None,
            prior: Prior::default(),
            converged: None,
            went_on: None,
            spliced: None,
            edited: None,
            rows: [facts.expansions.len(), facts.occurrences.len(), facts.defs.len()],
            tail: Vec::new(),
            used: None,
            since: (m.env.assignments, m.env.journal_len(), facts.text.at.len() as u32),
            parted: (m.source_progress, m.env.group_ids().0, m.env.assignments),
            least,
            provisional: None,
            rejoined: None,
            skipped: 0,
            passed: Vec::new(),
            skips: Vec::new(),
            met_files: 0,
            unprobed: [0; 2],
            source,
        }
    }
}

/// What a run keeps of the one before to meet its state again.
#[derive(Default)]
pub(super) struct Prior<'a> {
    /// Its checkpoints that no longer hold, in run order.
    stale: Vec<Checkpoint<'a>>,
    /// Its machine at its end, before concluding.
    pub(super) end: Option<Rc<Machine<'a>>>,
    /// What it took of the runs before it ([`Machine::state_after`]).
    passed: Option<Passed<'a>>,
    /// Every file it read, in order.
    log: Vec<crate::project::overlay::Read>,
    steps: u64,
    /// When it last read or wrote each slot ([`crate::engine::env::LastUse`]).
    used: Vec<u64>,
    /// Per file it read or looked for, whether that still holds ([`Prior::rest_holds`]).
    held: std::cell::RefCell<HashMap<(PathBuf, crate::project::overlay::Asked, u64), bool>>,
    /// The file edited since.
    pub(super) edit: Option<PathBuf>,
    /// Its edited lines, when they differ one for one: where the states meet after the file was read
    /// to its end ([`edited_lines`] needs it open). Keyed by path: the run resumes before the file
    /// opens and gives it the number it meets it under.
    pub(super) window: Option<Edited>,
    /// Of states no last run took ([`Passed::runs`]).
    runs: Vec<(u32, Vec<Edited>)>,
}

/// The states of earlier runs in the stretches the last run took from them ([`Machine::splice`], [`Machine::rejoin`]),
/// in run order: a run of the last run's text goes on from them where that run did ([`Checkpoints::plant`]).
#[derive(Default)]
struct Passed<'a> {
    states: Vec<Checkpoint<'a>>,
    /// Per run that took some of them, the lines edited since. Each state stands past them.
    runs: Vec<(u32, Vec<Edited>)>,
    /// Where the first of these runs parted ([`Taking::since`], [`Taking::parted`]).
    since: (u64, usize, u32),
    parted: provisional::Parted,
}

/// Lines of a file, edited one for one.
type Edited = (PathBuf, u32, u32);

/// A stretch of the last run a run took: from and to its steps, and where the run stood then. Likewise the
/// files read before it.
struct Skip {
    steps: (u64, u64),
    here: u64,
    reads: (usize, usize),
    /// Paths were numbered alike on both sides ([`Machine::path_ids`]): the states in it are numbered as this run is.
    numbered_alike: bool,
}

impl<'a> Passed<'a> {
    /// These states, as far as they stand before `line` of the file at `at` in the text `source`. `log`: what the last run read.
    fn before(&self, at: &Path, line: u32, source: &str, log: &[crate::project::overlay::Read]) -> Prior<'a> {
        let mut holds = HashMap::default();
        let stands = |c: &Checkpoint<'a>| {
            let (m, log) = (&c.machine, log.get(..c.reads)?);
            let of = |mouth: &&Rc<Mouth>| Path::new(&m.out.files[usize::from(mouth.file)].path) == at;
            let before = match open_mouths(&m.input).find(of) {
                Some(mouth) => mouth.position().0 < line,
                None => !log.iter().any(|r| r.text() && r.path == at),
            };
            let (mut input, mut drive) = (m.input.clone(), c.drive.clone());
            let edited = self.edited(c.run, &m.out.files)?;
            let read = before && reread(&m.out, &mut input, &mut drive, log, source, &mut holds, &edited).is_ok();
            read.then(|| Checkpoint { machine: Rc::new(Machine { input, ..Machine::clone(m) }), drive, ..c.clone() })
        };
        // No read of the run that may meet them: one more of an open file, and no state in it would hold.
        let stale = crate::project::overlay::aside(|| self.states.iter().filter_map(stands).collect());
        Prior { stale, log: log.to_vec(), runs: self.runs.clone(), ..Prior::default() }
    }

    /// The lines edited since `run`, by the numbers `files` gives. `None` where it holds one of them not.
    fn edited(&self, run: u32, files: &[super::FileInfo]) -> Option<Vec<Window>> {
        windows(&self.runs, run, files)
    }

    /// What the next edit's run may go on from, after a run that took `skips` of the last one, whose states there are
    /// `states`. These are that one's. `run` names it, `edit` are the lines edited since.
    fn then(self, run: u32, states: Vec<Checkpoint<'a>>, skips: &[Skip], edit: Option<Edited>) -> Passed<'a> {
        let taken = |mut c: Checkpoint<'a>| {
            let skip = skips
                .iter()
                .find(|s| (s.steps.0..=s.steps.1).contains(&c.at))
                .filter(|s| s.numbered_alike && !c.within)?;
            (c.at, c.reads) = (c.at - skip.steps.0 + skip.here, c.reads.checked_sub(skip.reads.0)? + skip.reads.1);
            (c.pinned, c.toward, c.anchor, c.opens) = (false, false, false, false);
            Some(c)
        };
        // Both hold a state where the runs met: the earlier run's, which goes on further.
        let own = states.into_iter().filter(|c| c.run == 0).map(|c| Checkpoint { run, ..c });
        let mut states: Vec<_> = self.states.into_iter().chain(own).filter_map(taken).collect();
        in_run_order(&mut states);
        let mut last = None;
        retain_uses(&mut states, |c| last.replace(c.at) != Some(c.at));
        let mut runs = self.runs;
        runs.push((run, Vec::new()));
        runs.retain(|(run, _)| states.iter().any(|c| c.run == *run));
        for (_, edits) in &mut runs {
            let Some((path, mut lo, mut hi)) = edit.clone() else { continue };
            edits.retain(|e| {
                let joins = e.0 == path && e.1 <= hi && lo <= e.2;
                (lo, hi) = if joins { (lo.min(e.1), hi.max(e.2)) } else { (lo, hi) };
                !joins
            });
            edits.push((path, lo, hi));
        }
        Passed { states, runs, ..self }
    }
}

/// The lines edited since `run`, of `runs` ([`Passed::runs`]), by the numbers `files` gives.
fn windows(runs: &[(u32, Vec<Edited>)], run: u32, files: &[super::FileInfo]) -> Option<Vec<Window>> {
    let number = |(path, lo, hi): &Edited| {
        let id = files.iter().position(|f| Path::new(&f.path) == path)?;
        Some((id as FileId, *lo, *hi))
    };
    runs.iter().find(|r| r.0 == run).into_iter().flat_map(|r| &r.1).map(number).collect()
}

/// A file, and the line where it changed.
type Edit = (PathBuf, u32);

/// The one file edited since the last run (`None`: the document), its text then, the first line
/// that differs, and the last one in the old and new text.
struct Change {
    path: Option<PathBuf>,
    was: Rc<str>,
    lo: u32,
    hi: (u32, u32),
}

impl Passed<'_> {
    fn copy(&self) -> Self {
        Passed { states: self.states.clone(), runs: self.runs.clone(), ..*self }
    }
}

/// A cloned machine does not take checkpoints.
impl Clone for Taker<'_> {
    fn clone(&self) -> Self {
        Taker::default()
    }
}

impl Prior<'_> {
    /// The edited lines with their file under the number both runs give it. A line whose file one run
    /// numbers apart, or neither opened, is not told.
    pub(super) fn window_in(&self, new: &[super::FileInfo], old: &[super::FileInfo]) -> Option<Window> {
        let (path, lo, hi) = self.window.as_ref()?;
        let id = |files: &[super::FileInfo]| files.iter().position(|f| Path::new(&f.path) == path);
        let id = id(new).filter(|&i| Some(i) == id(old))?;
        Some((id as crate::engine::tex::FileId, *lo, *hi))
    }

    /// Whether every file the last run read after its first `reads` still holds what it found. Only
    /// then did its rest read what this run's would. An edit the rest has yet to read (a file read
    /// again, a meeting line before the edited file opens) fails here.
    pub(super) fn rest_holds(&self, reads: usize) -> bool {
        self.log.get(reads..).unwrap_or_default().iter().all(|r| self.holds(r))
    }

    /// Whether the file of `r` still holds what that read found: looked up once a run.
    fn holds(&self, r: &crate::project::overlay::Read) -> bool {
        let key = (r.path.clone(), r.asked, r.print);
        *self.held.borrow_mut().entry(key).or_insert_with(|| r.holds())
    }
}

impl Taker<'_> {
    /// Whether something may be due between two commands in a list ([`Machine::nothing_due`]): a step
    /// to halt at, a splice, or a preview's end.
    pub(super) fn watching(&self) -> bool {
        self.stop.is_some()
            || self.on.as_ref().is_some_and(|t| t.until.is_some() || t.spliced.is_some() || t.rejoined.is_some())
    }

    /// Whether nothing is looked for behind a command ending inside a file's line: no state of the
    /// last run to meet there, and no prefix to hand on.
    pub(super) fn quiet(&self) -> bool {
        self.stream.is_none() && self.on.as_ref().is_none_or(|t| t.prior.stale.is_empty() || t.converged.is_some())
    }

    /// The drive a resumed run continues with. Returned only once.
    pub(super) fn resume(&mut self) -> Option<Drive> {
        self.resume.take().map(|d| *d)
    }
}

impl<'a> Machine<'a> {
    /// Freezes the per-site tables' front parts, so a copy of the machine shares them whole.
    pub(super) fn settle_sites(&mut self) {
        self.expansion_sites.settle();
        self.definition_sites.settle();
        self.call_runs.settle();
        self.out.graph.settle();
    }

    /// Whether to take a checkpoint now: only at a line start in a user's file, outside any scan, and
    /// when enough steps passed or the document just began.
    pub(super) fn checkpoint_due(&self) -> bool {
        let Some(taking) = &self.checkpoints.on else { return false };
        let document = self.out.document_depth.is_some();
        // The body's first checkpoint: `\begin{document}` ends with `\ignorespaces`, which reads
        // on into the body, so it is taken with that one token left. Once `\document` has let
        // `\@nodocument` go (latex.ltx), not while `\document` itself waits.
        let hooked = || {
            let name = self.out.interner.lookup("@nodocument");
            !name.is_some_and(|n| matches!(self.env.observed_meaning(n), crate::engine::tex::Meaning::Macro(_)))
        };
        let body = document && !taking.document && hooked();
        if self.past_within(taking) {
            return true;
        }
        let Some((mouth, lookahead)) = reading_file_after(&self.input, usize::from(body)) else {
            return self.within_due(taking);
        };
        // A library file, as [`Machine::own_file`] found once: no checkpoint in it, whatever is due.
        if self.own_files.get(usize::from(mouth.file)) == Some(&1) {
            return false;
        }
        // Inside a line only a lookahead may be settled: asked first, as most commands stand there.
        let mark = match lookahead {
            true => None,
            false => match mouth.quiet_line_mark(&self.catcodes) {
                None => return false,
                mark => mark,
            },
        };
        let gap = self.edit_gap(taking, mouth);
        let edit = gap == Some(0);
        // Before `\begin{document}`, which reads the `.aux` that a rerun may change.
        let opens = !document && opens_document(mouth);
        // Right after the preamble reads a file the build writes: a rerun meets this state there and
        // may go on from the document's start ([`Machine::rejoin`]).
        let built = !document && self.cfg.cache.rejoin && crate::project::overlay::own_read(false);
        let since = self.out.steps - taking.last;
        // Approaching the edit's line, take one each time the distance halves. The next edit is likely
        // there again.
        let toward = gap.is_some_and(|g| g > 0 && g.saturating_mul(2) <= taking.toward);
        // On the edited line already, held by a lookahead: a run of another line resumes no state here.
        if edit && lookahead && !document {
            return false;
        }
        // Top-level lines of the body (a frame, a paragraph), so an edit there resumes close by.
        let level = || {
            self.out.document_depth.is_some_and(|d| usize::from(d) == self.env.group_level()) && !self.env.many_groups()
        };
        let top = || {
            // Sooner behind a page: an edit that moved the lines before it meets the last run there at the earliest.
            let sooner = if self.pages_passed() > taking.paged { 4 } else { 1 };
            since >= taking.every / self.cfg.limits.checkpoint_body_share.max(1) / sooner && level()
        };
        // A page shipped since the edit's line, or since the last checkpoint after it.
        let shipped = || taking.after.is_some_and(|(pages, _)| self.pages_passed() > pages) && level();
        // The body's first line and the line that ends the document, in a build: its rerun meets this run
        // at the first and goes on from the second, so it runs only what lies between two reads of a
        // name the build's files bind otherwise ([`Machine::rejoin`]).
        let ends = || {
            self.cfg.cache.rejoin
                && taking.document
                && !lookahead
                && self.out.steps > taking.last
                && super::IN_BUILD.get()
                && level()
                && (!taking.body || closes_document(mouth))
        };
        // The first line after a build file read in the body (a table of contents): the rerun that finds another one goes
        // on from there, not from the next state the steps bring.
        let listed = || {
            taking.document
                && !lookahead
                && self.cfg.cache.rejoin
                && super::IN_BUILD.get()
                && crate::project::overlay::own_read(false)
                && level()
        };
        // A build's body where another file is read than at the last state (a chapter begins or ends), so a later
        // pass runs or takes over each file by itself ([`Machine::rejoin`]). Thinned as every state is.
        let turned = || {
            let far = since >= taking.every / self.cfg.limits.checkpoint_body_share.max(1) / 16;
            let other = taking.file.is_some_and(|f| f != usize::from(mouth.file));
            self.cfg.cache.rejoin && taking.body && other && far && super::IN_BUILD.get() && level()
        };
        let due = self.out.steps >= taking.next
            || turned()
            || document != taking.document
            || self.past_edit(taking, mouth).is_some()
            || edit
            || opens
            || built
            || toward
            || top()
            || shipped()
            || ends()
            || listed();
        // Not while a path through an undecided conditional runs: resuming there would number its meanings anew.
        if self.halted || !due || self.env.forking() {
            return false;
        }
        // A lookahead (`\usepackage`'s `\@ifnextchar[`) holds the next line's first token. A resume wants that line as
        // it is ([`Mouth::retext`]), so such a state serves any edit below it; in the body the next line start is near.
        let settled = match lookahead {
            true => opens || body || !document && !built,
            // Or where the rest of the line adds no token (a line ending in a control word): a resume
            // there holds the whole line ([`Mouth::retext`]) and reads the next alike.
            false => mark.is_some_and(|m| !m.ended),
        };
        // Not inside `\include`: TeX continues reading after the included file.
        !self.input.iter().any(|f| matches!(f, Frame::Boundary))
            && settled
            && self.project_file(mouth.file)
            && self.scans.is_empty()
            && self.scan_starts.is_empty()
            && self.cacheable_load.is_none()
            && self.recording_package().is_none()
    }

    /// How many pages were shipped or filled: behind each the page's length may be the last run's again
    /// ([`Machine::page_passed`]).
    fn pages_passed(&self) -> u64 {
        self.pages + self.out.facts.text.fills.len() as u64
    }

    /// Whether the run stands past the edit inside a line, at the first command between paragraphs there: one that
    /// ends the paragraph and reads on (`\section`, whose `\ignorespaces` takes the next line's start with it) leaves
    /// no line start to meet at before the paragraph after. Not in a call begun in the paragraph: its record holds it.
    fn past_within(&self, taking: &Taking) -> bool {
        if taking.past.is_none() || self.mode != crate::engine::mode::Modes::VERTICAL || self.halted {
            return false;
        }
        !self.env.forking()
            && matches!(reading_file(&self.input), None | Some((_, true)))
            && reading_file_within(&self.input).is_some_and(|mouth| {
                self.past_edit(taking, mouth).is_some_and(|line| line.is_some()) && self.project_file(mouth.file)
            })
            && self.call_recs.iter().all(|r| r.began_between())
            && !self.input.iter().any(|f| matches!(f, Frame::Boundary))
            && self.scans.is_empty()
            && self.scan_starts.is_empty()
            && self.cacheable_load.is_none()
            && self.recording_package().is_none()
    }

    /// Whether to take a state inside a line, under the token lists its commands left. A build's run does
    /// so in a line that runs long before it first looks for a file the build writes: `\begin{document}`
    /// sets the document up and then reads the `.aux`, so the rerun that finds another `.aux` resumes
    /// from the last such state, not from the line's start. The first is due as a state between the
    /// body's lines is, each next one later by that share than the one before, so a line takes few.
    fn within_due(&self, taking: &Taking) -> bool {
        let share = self.cfg.limits.checkpoint_body_share.max(1);
        let since = self.out.steps - taking.last;
        // A line is long by the run so far too: a short document's whole run is below the spacing.
        // Only the latest stays, so what the preamble's states hold makes these no rarer.
        if since < (taking.spacing.min(taking.last) / share).max(taking.within).max(1)
            || taking.sought
            || !super::IN_BUILD.get()
            || crate::project::overlay::own_read(false)
            || self.halted
            || self.env.forking()
        {
            return false;
        }
        let Some(mouth) = reading_file_within(&self.input) else { return false };
        !self.input.iter().any(|f| matches!(f, Frame::Boundary))
            && self.own_files.get(usize::from(mouth.file)) != Some(&1)
            && self.project_file(mouth.file)
            && self.scans.is_empty()
            && self.scan_starts.is_empty()
            && self.cacheable_load.is_none()
            && self.recording_package().is_none()
    }

    /// Whether a paragraph preview is done: past its last line, back in vertical mode, or out of its file.
    pub(super) fn preview_done(&mut self) -> bool {
        let Some((file, hi, seen)) = self.checkpoints.stop else { return false };
        let open = self.input.iter().any(|f| matches!(f, Frame::File { mouth, .. } if mouth.file == file));
        let past = reading_file(&self.input).is_some_and(|(mouth, _)| {
            mouth.file == file && mouth.position().0 > hi && self.mode == crate::engine::mode::Modes::VERTICAL
        });
        self.checkpoints.stop = Some((file, hi, seen || open));
        (seen && !open) || past
    }

    /// Whether the run hands a paragraph preview on here, at its end ([`Taker::preview`]).
    pub(super) fn preview_due(&mut self) -> bool {
        self.checkpoints.preview.is_some() && self.preview_done()
    }

    /// A copy that outlives the run: without what is the run's own, not TeX's. Its place on the stack would be measured
    /// against another run's, and an expansion at that one's end cut as nested too deeply ([`Machine::nested_out`]).
    /// Its clock ([`Machine::started`]) is set where it is resumed.
    pub(super) fn kept(&self) -> Self {
        Machine { stack_base: 0, ..self.clone() }
    }

    /// Concludes a copy of the run at the paragraph preview's end and hands it on; the run goes on.
    /// The copy halts where a separate run from the same checkpoint would, with the same state.
    pub(super) fn hand_preview(&mut self, drive: Drive) {
        let (Some(pending), stop) = (self.checkpoints.preview.take(), self.checkpoints.stop.take()) else { return };
        let Pending(then, id, source, path, lo, hi) = *pending;
        let clock = std::time::Instant::now();
        let mut p = self.kept();
        p.checkpoints.resume = Some(Box::new(drive));
        p.checkpoints.stop = stop;
        let cloned = clock.elapsed();
        p.run_guarded();
        if p.out.exhausted {
            return;
        }
        let analysis = p.conclude(id, &source);
        let concluded = clock.elapsed();
        then(analysis, &path, lo, hi);
        if self.cfg.verbose >= 2 {
            crate::util::progress::note!(
                "satex: paragraph {lo}-{hi} first: clone {:.3}s, conclude {:.3}s, rows {:.3}s",
                cloned.as_secs_f64(),
                (concluded - cloned).as_secs_f64(),
                (clock.elapsed() - concluded).as_secs_f64()
            );
        }
    }

    /// Saves the run's state and `drive` as a checkpoint.
    pub(super) fn take_checkpoint(&mut self, drive: Drive) {
        // No step since the last one (the run just resumed from it): that one stands for this state.
        let again = self
            .checkpoints
            .on
            .as_ref()
            .and_then(|t| t.list.last())
            .is_some_and(|c| c.machine.out.steps == self.out.steps);
        if !again {
            self.settle_sites();
        }
        let (before, clock) = (crate::analysis::budget::in_use(), std::time::Instant::now());
        let machine = (!again).then(|| self.kept());
        let (bytes, copied) = (crate::analysis::budget::in_use().saturating_sub(before), clock.elapsed());
        let budget = self.cfg.limits.checkpoint_memory.as_u64() as usize;
        let (steps, document) = (self.out.steps, self.out.document_depth.is_some());
        let opens = reading_file_after(&self.input, 1).is_some_and(|(mouth, _)| !document && opens_document(mouth));
        let past_within = self.checkpoints.on.as_ref().is_some_and(|taking| self.past_within(taking));
        let within = past_within || reading_file_after(&self.input, 1).is_none();
        let at = reading_file_after(&self.input, 1).map(|(mouth, _)| mouth);
        let (gap, past) =
            match (&self.checkpoints.on, at.or_else(|| reading_file_within(&self.input).filter(|_| past_within))) {
                (Some(taking), Some(mouth)) => (self.edit_gap(taking, mouth), self.past_edit(taking, mouth)),
                _ => (None, None),
            };
        let spliced = self.spliced();
        let passed = self.pages_passed();
        let parting = (self.source_progress, self.env.group_ids().0, self.env.assignments);
        let Some(taking) = self.checkpoints.on.as_mut() else { return };
        let clock = self.env.touched.now();
        let since = std::mem::replace(&mut taking.clock, clock);
        let now = crate::fixed::copied();
        let grown = now.wrapping_sub(std::mem::replace(&mut taking.copied, now));
        taking.list.last_mut().into_iter().for_each(|c| c.after += grown);
        // Only while the run notes its uses.
        let mut used = (self.cfg.cache.rejoin && self.env.touched.on()).then(|| {
            let (tested, tests) = (self.env.tested.since(since), self.env.tested.tests(since));
            let (all, kind) = (self.env.touched.since(since), self.env.kind_touched.since(since));
            Rc::new(Uses { since, all, kind, tested, tests })
        });
        taking.log.extend(crate::project::overlay::log(true));
        let (toward, mut pinned) = (gap.is_some_and(|g| g > 0), gap.is_some() || past.is_some() || spliced);
        // The next one past the edit is on a later line of the edited file, none once that is read.
        if let Some(line) = past {
            let next = |(at, _, left): (PathBuf, u32, u32)| Some((at, line?, left.checked_sub(1).filter(|&l| l > 0)?));
            taking.past = taking.past.take().and_then(next);
        }
        // The pages after the edit's line are kept as the edit's own checkpoints.
        if let Some((_, left)) = taking.after.filter(|&(pages, _)| passed > pages) {
            taking.after = (left > 1).then_some((passed, left - 1));
            pinned = true;
        }
        // On the way to the edit's line or at it: the pages from here on count (`limits.checkpoints_after_edit`).
        if gap.is_some() {
            taking.after = Some((passed, self.cfg.limits.checkpoints_after_edit));
        }
        match gap {
            Some(0) => {
                taking.edit = None;
                // The runs part here: loops begun before are named alike in both, not by how long ago.
                taking.parted = parting;
                // A run that only places checkpoints goes a bounded way past the edit.
                let far = steps.saturating_add(self.cfg.limits.checkpoint_meet_steps);
                taking.until = taking.until.map(|until| until.min(far));
            }
            Some(g) => taking.toward = g,
            None => {}
        }
        if self.cfg.verbose >= 2 {
            crate::util::progress::note!(
                "satex: checkpoint at {:?}, step {steps}, {} MiB in {:.3}s",
                reading_file_within(&self.input).map(Mouth::position),
                bytes >> 20,
                copied.as_secs_f64()
            );
        }
        // The first checkpoint for an edit unpins the previous edit's. One on the way to the edit
        // replaces the previous one on the way.
        if pinned && !taking.pinned {
            taking.list.iter_mut().for_each(|c| c.pinned = false);
            taking.pinned = true;
        }
        let again = taking.list.pop_if(|_| machine.is_none());
        if toward {
            used = then_uses(retain_uses(&mut taking.list, |c| !c.toward), used);
        } else {
            taking.list.iter_mut().for_each(|c| c.toward = false);
        }
        // Kept right after a build file's read in the preamble, where a rerun meets this run.
        let own = crate::project::overlay::own_read(true);
        let built = !document && own && self.cfg.cache.rejoin;
        // And the state before that read, where the rerun resumes: also one inside the line that read it.
        if let Some(before) = taking.list.last_mut().filter(|c| built || own && c.within) {
            before.anchor = true;
        }
        taking.sought |= own;
        // Of the states inside lines only the latest stays, until a state between lines follows.
        used = then_uses(retain_uses(&mut taking.list, |c| !c.within || c.anchor || c.pinned), used);
        // The next one inside this line is due later by the body's share than this one was.
        let share = self.cfg.limits.checkpoint_body_share.max(1);
        taking.within = match within {
            true if !past_within => (steps - taking.last).max(1).saturating_add((steps - taking.last) / share + 1),
            _ => 0,
        };
        // One inside a line is no state the document begins at: that one follows at the line's end.
        // The body's first line start and the one of the line that ends the document ([`Machine::checkpoint_due`]).
        let line = reading_file(&self.input)
            .filter(|(_, ahead)| !ahead && document && taking.document && self.cfg.cache.rejoin);
        let ends = line.is_some_and(|(mouth, _)| super::IN_BUILD.get() && (!taking.body || closes_document(mouth)));
        taking.body |= line.is_some();
        if let Some((mouth, _)) = line {
            taking.file = Some(usize::from(mouth.file));
        }
        let anchor = !within && (opens || built || document != taking.document || ends);
        // Each command on the line that opens the document is nearer to it: the latest one stays.
        if opens {
            used = then_uses(retain_uses(&mut taking.list, |c| !c.opens), used);
        }
        let reads = taking.log.len();
        if let Some(before) = taking.list.last_mut().and_then(|c| Rc::get_mut(&mut c.machine)) {
            before.memos.lend();
        }
        taking.list.extend(match (machine, again) {
            (Some(machine), _) => {
                let machine = Rc::new(disk::roundtrip(machine));
                Some(Checkpoint {
                    machine,
                    drive,
                    reads,
                    pinned,
                    toward,
                    anchor,
                    opens,
                    within,
                    bytes,
                    after: 0,
                    used,
                    clock,
                    at: steps,
                    run: 0,
                })
            }
            // The same state, with the files as this run reads them.
            (None, Some(last)) => {
                let machine = Rc::new(Machine { input: self.input.clone(), ..Rc::unwrap_or_clone(last.machine) });
                let (pinned, anchor, opens) = (last.pinned || pinned, last.anchor || anchor, last.opens || opens);
                let used = then_uses(Some(last.used), used);
                Some(Checkpoint {
                    machine,
                    drive,
                    reads,
                    pinned,
                    toward,
                    anchor,
                    opens,
                    within,
                    bytes: last.bytes,
                    after: last.after,
                    used,
                    clock,
                    at: steps,
                    run: 0,
                })
            }
            (None, None) => None,
        });
        // The body's spacing is its own: what the preamble's states hold makes it no coarser.
        let most = self.cfg.limits.checkpoints;
        let paged = |c: &Checkpoint| !c.within && c.machine.out.document_depth.is_some();
        let body = &taking.list[taking.list.iter().position(paged).unwrap_or(taking.list.len())..];
        let own = match body.len() {
            0 => None,
            1 => Some(taking.spacing),
            n => (n <= most && (budget == 0 || held(body) <= budget)).then_some(taking.every),
        };
        thin(&mut taking.list, &mut taking.every, most, budget);
        taking.every = own.unwrap_or(taking.every);
        if self.cfg.verbose >= 3 {
            let (n, held) = (taking.list.len(), held(&taking.list) >> 20);
            crate::util::progress::note!("satex: {n} checkpoints hold {held} MiB, one per {} steps", taking.every);
        }
        (taking.next, taking.last, taking.document) =
            (steps + taking.every, steps, document && (!within || taking.document));
        taking.paged = passed;
    }

    /// At `limits.memory`: drops what is kept only to save time, the calls' effects and the states for reruns. Whether
    /// the run may go on. Not where that freed little, or each step would drop again what the last one kept.
    pub(super) fn let_go(&mut self) -> bool {
        const WORTH: usize = 8;
        let (limit, before) = (self.cfg.limits.memory.as_u64() as usize, crate::analysis::budget::charged());
        crate::analysis::budget::give_back(|| {
            self.memos = Default::default();
            let Some(taking) = self.checkpoints.on.as_mut() else { return };
            taking.prior.stale.clear();
            let mut left = taking.list.len();
            // The last stays, so no use is left over.
            retain_uses(&mut taking.list, |c| {
                left -= 1;
                left == 0 || c.pinned || c.anchor
            });
            for m in taking.list.iter_mut().filter_map(|c| Rc::get_mut(&mut c.machine)) {
                m.memos = Default::default();
            }
        });
        let now = crate::analysis::budget::charged();
        if self.cfg.verbose >= 1 {
            crate::util::progress::note!("satex: limits.memory: {} MiB let go", before.saturating_sub(now) >> 20);
        }
        now < limit && before.saturating_sub(now) >= limit / WORTH
    }

    /// At a line start, compares the state with the last run's checkpoint on the same line with the
    /// same text to come. Unequal states cannot go on alike; equal ones let the old rest be reused.
    /// Only recorded for now.
    #[inline]
    pub(super) fn probe_convergence(&mut self) {
        if self.checkpoints.on.as_ref().is_some_and(|t| !t.prior.stale.is_empty() && t.converged.is_none()) {
            self.probe_stale();
        }
    }

    /// What a state inside a line holds beside its path, which [`Machine::splice`] compares whole: the open token lists
    /// with each token and place, conditionals, groups, calls and scans in progress. A line start holds none of this:
    /// how deep each name is being expanded, how often the sites of this line were met, what the text set last
    /// leaves for the next, whether the line may reach its limit, and which lists a cut would give up.
    /// The first of these that differs from `old`'s.
    fn inside_apart(&self, old: &Machine) -> Option<&'static str> {
        // A range of characters both runs set, or as far from the last one set: the edit moved it.
        let set = |m: &Machine| m.out.facts.text.at.len() as u32;
        let (now, then) = (set(self), set(old));
        let same = |a: u32, b: u32| a == b || now.wrapping_sub(a) == then.wrapping_sub(b);
        let ranges = |a: &[(u32, u32)], b: &[(u32, u32)]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a.0, b.0) && same(a.1, b.1))
        };
        let boxes = |m: &Machine, n: i64| m.box_chars.get(&n).cloned().unwrap_or_default();
        let mut held = self.box_chars.keys().chain(old.box_chars.keys());
        let spaces = |m: &Machine| (m.par_kept, m.open_spaces.clone(), m.taken_space, m.text_broken, m.text_apart);
        let drawn = |m: &Machine| format!("{:?}", (&m.text_fill, &m.text_pose));
        let reading = |m: &Machine| {
            let depths = (m.step_depth, m.read_depth, m.scan_abandoned);
            format!("{:?}", (&m.held, &m.uncounted, &m.testing, depths, m.env.assignments - m.doc_mark))
        };
        let deep = |m: &Machine| -> Vec<(usize, u16)> {
            m.expanding.iter().copied().enumerate().filter(|&(_, n)| n > 0).collect()
        };
        // Steps are booked to a line now and then, so the count here hangs on where a run resumed. It tells the runs
        // apart only where the line may reach its limit. The rest takes at most what the last run's whole line did: with
        // that and the count here each within a quarter of the smallest limit a line has, both runs end it under half.
        let limits = [self.limits.line_steps, self.limits.text_line_steps].into_iter().filter(|&n| n > 0);
        let quarter = limits.min().map_or(u64::MAX, |n| (n >> self.guard.cuts.min(super::stepping::LINE_HALVINGS)) / 4);
        let end = self.checkpoints.on.as_ref().and_then(|t| t.prior.end.as_ref());
        let booked = |m: &Machine, of: &Machine| {
            m.guard.lines.get(&of.guard_key(of.position_span())).copied().unwrap_or_default()
        };
        let light = |m: &Machine| {
            let (steps, cut) = booked(m, m);
            cut == 0 && steps.saturating_add(m.out.steps.saturating_sub(m.guard.step)) <= quarter
        };
        let whole = end.is_some_and(|end| booked(end, old).1 == 0 && booked(end, old).0 <= quarter);
        let light = light(self) && light(old) && whole;
        let site = crate::engine::tex::Span::default();
        let apart = [
            (spaces(self) != spaces(old), "spaces waiting"),
            (drawn(self) != drawn(old), "what was drawn last"),
            (
                !ranges(&self.fetched, &old.fetched)
                    || !ranges(&self.carried_chars, &old.carried_chars)
                    || !ranges(&self.aside, &old.aside)
                    || held.any(|&n| !ranges(&boxes(self, n), &boxes(old, n))),
                "the text in boxes",
            ),
            (reading(self) != reading(old), "what is being read"),
            (deep(self) != deep(old), "calls being expanded"),
            (self.guard.cuts != old.guard.cuts || !light, "a line near its limit"),
        ];
        if let Some((_, what)) = apart.into_iter().find(|(apart, _)| *apart) {
            return Some(what);
        }
        let (seen, had) = (self.fixed_state(site), old.fixed_state(site));
        let ((part, _), _) = seen.iter().zip(&had).find(|(a, b)| a != b)?;
        if self.cfg.verbose >= 2 {
            crate::util::progress::note!("satex: inside the line, {part} differs");
        }
        Some("state every package sees")
    }

    fn probe_stale(&mut self) {
        let Some(taking) = &self.checkpoints.on else { return };
        if self.env.forking() || !self.scans.is_empty() {
            if let Some(t) = self.checkpoints.on.as_mut() {
                t.unprobed[0] += 1;
            }
            return;
        }
        // A rerun's states are kept to rejoin it ([`Machine::rejoin`]).
        if taking.prior.end.is_none() && !self.cfg.cache.rejoin {
            if let Some(t) = self.checkpoints.on.as_mut() {
                t.prior.stale.clear();
            }
            return;
        }
        // The file tables only grow. States meet where both runs read the same files: a state of the
        // last run lacking a file this run read is never met, and goes with its memory (a run 2 that
        // read the `.aux` run 1 found none of). Only files read since the last match are new: the
        // check runs once per file, not per step.
        if taking.prior.end.is_none() && self.cfg.cache.rejoin && taking.met_files < self.out.files.len() {
            let ours = &self.out.files[taking.met_files..];
            let meets = |c: &Checkpoint| {
                let theirs = &c.machine.out.files;
                ours.iter().all(|a| theirs.iter().any(|b| a.path == b.path))
            };
            if let Some(t) = self.checkpoints.on.as_mut() {
                let had = !t.prior.stale.is_empty();
                // The file the last of them lacks, for the note.
                let lacked = t.prior.stale.last().and_then(|c| {
                    let theirs = &c.machine.out.files;
                    ours.iter().find(|a| !theirs.iter().any(|b| a.path == b.path)).map(|a| a.path.clone())
                });
                t.prior.stale.retain(meets);
                t.met_files = self.out.files.len();
                if had && t.prior.stale.is_empty() && self.cfg.verbose >= 2 {
                    let read = lacked.unwrap_or_default();
                    crate::util::progress::note!(
                        "satex: rerun meets no state of the last run: it read {read}, the last run did not there"
                    );
                }
            }
        }
        let Some(taking) = &self.checkpoints.on else { return };
        let (mouth, within) = match reading_file(&self.input) {
            Some((mouth, false)) => (mouth, false),
            // Inside a line, where the last run took one past the edit ([`Machine::past_within`]).
            _ if self.mode == crate::engine::mode::Modes::VERTICAL && taking.prior.end.is_some() => {
                let Some(mouth) = reading_file_within(&self.input) else { return };
                let here = (mouth.position(), lists_at(&self.input));
                let there = |c: &Checkpoint| {
                    let input = &c.machine.input;
                    c.within && reading_file_within(input).is_some_and(|m| (m.position(), lists_at(input)) == here)
                };
                if !taking.prior.stale.iter().any(there) {
                    return;
                }
                (mouth, true)
            }
            _ => return,
        };
        if !within && !mouth.quiet_line_mark(&self.catcodes).is_some_and(|m| !m.ended) {
            return;
        }
        let here = files_at(&self.input, &self.out.files);
        let lists = lists_at(&self.input);
        let Some(i) = taking.prior.stale.iter().position(|c| {
            c.within == within
                && (!within || lists_at(&c.machine.input) == lists)
                && files_at(&c.machine.input, &c.machine.out.files) == here
        }) else {
            if let Some(t) = self.checkpoints.on.as_mut() {
                t.unprobed[1] += 1;
            }
            return;
        };
        let (line, path) = (mouth.position().0, self.out.files[usize::from(mouth.file)].path.clone());
        let Some(taking) = self.checkpoints.on.as_mut() else { return };
        let mut old: Vec<Checkpoint> = taking.prior.stale.drain(..=i).collect();
        let total = taking.prior.steps;
        let Some(old) = old.pop() else { return };
        if taking.prior.end.is_none() && self.cfg.cache.rejoin {
            let ahead = skippable(&taking.prior.stale, old.at);
            if ahead < taking.least {
                taking.prior.stale.clear();
                return;
            }
            let had = taking.passed.len();
            let rejoined = self.rejoin(&old);
            if self.cfg.verbose >= 2 {
                let why = rejoined.err().unwrap_or("goes on from a later state of the last run");
                let (a, b) = (&self.out, &old.machine.out);
                crate::util::progress::note!(
                    "satex: rerun at {path}:{line} vs the last run's state: {why} (pages {}/{}, vertices {}/{}, expansions {}/{}, defs {}/{})",
                    self.pages,
                    old.machine.pages,
                    a.graph.len(),
                    b.graph.len(),
                    a.facts.expansions.len(),
                    b.facts.expansions.len(),
                    a.facts.defs.len(),
                    b.facts.defs.len()
                );
            }
            // Before the states it passed over: where a later run goes on to them.
            if rejoined.is_ok()
                && let Some(taking) = self.checkpoints.on.as_mut().filter(|t| t.least == 0)
            {
                taking.passed.insert(had, old);
            }
            return;
        }
        let (state, clock) = (old, std::time::Instant::now());
        let (reads, at, old) = (state.reads, state.clock, state.machine.clone());
        let all = self.differences(&old, false);
        let differs = all.first().copied();
        let compared = clock.elapsed();
        let differs = differs
            .or_else(|| within.then(|| self.inside_apart(&old)).flatten())
            .or_else(|| self.splice(&old, reads, at).err());
        if !within && matches!(differs, Some("page so far" | "mode" | "pages" | "path state")) {
            self.lax_splice(&old, reads, at);
        }
        if self.cfg.verbose >= 2 {
            crate::util::progress::note!(
                "satex: state at {path}:{line} vs the last run's: {}{}{} at its step {} of {total} ({:.3}s, of it comparing {:.3}s)",
                differs.unwrap_or("alike"),
                all.get(1..).unwrap_or_default().iter().map(|d| format!(", {d}")).collect::<String>(),
                match all.contains(&"graph") {
                    true => format!(" ({} vertices, {} in the last run)", self.out.graph.len(), old.out.graph.len()),
                    false => String::new(),
                },
                old.out.steps,
                clock.elapsed().as_secs_f64(),
                compared.as_secs_f64()
            );
        }
        // -vvv: what of the list being built parts.
        if self.cfg.verbose >= 3 && all.contains(&"page so far") {
            let parts = |m: &Machine| {
                let list = format!("{:#?}", m.natural.peek());
                list.lines().map(|l| l.trim().to_string()).collect::<Vec<_>>()
            };
            let (mine, theirs) = (parts(self), parts(&old));
            let apart = mine.iter().zip(&theirs).filter(|(a, b)| a != b).map(|(a, b)| format!("{a} <> {b}"));
            crate::util::progress::note!("satex: page so far: {}", apart.take(12).collect::<Vec<_>>().join(", "));
        }
        let here = self.out.steps;
        if let Some(taking) = self.checkpoints.on.as_mut() {
            match differs {
                None => {
                    taking.converged = Some((path.clone(), line, total.saturating_sub(old.out.steps)));
                    // A process that stays keeps the states ahead for later edits.
                    if taking.least == 0 {
                        let numbered_alike = old.path_ids == self.path_ids;
                        taking.skips.push(Skip {
                            steps: (state.at, u64::MAX),
                            here,
                            reads: (reads, 0),
                            numbered_alike,
                        });
                        taking.passed.push(state.clone());
                        taking.passed.append(&mut taking.prior.stale);
                    }
                }
                Some(_) => taking.apart = Some(self.out.steps),
            }
        }
        // The last run's end does not stand for this one's: its `\end{document}` reads back a file written otherwise,
        // or its rest uses a name bound otherwise. What lies before that use does.
        if differs.is_some() && self.cfg.cache.rejoin {
            let rejoined = self.rejoin(&state);
            if let Some(t) = self.checkpoints.on.as_mut().filter(|_| rejoined.is_ok()) {
                t.went_on.get_or_insert((path, line, t.skipped));
            }
            if self.cfg.verbose >= 2 {
                crate::util::progress::note!("satex: no later state: {}", rejoined.err().unwrap_or("one gone on from"));
            }
            // The last run took its rest from here on from the run before: a later state of that one tells its own.
            if rejoined.is_err() && self.checkpoints.on.as_ref().is_some_and(|t| t.prior.stale.is_empty()) {
                let next = self.state_after(&state);
                if let Some(taking) = self.checkpoints.on.as_mut() {
                    taking.prior.stale.extend(next);
                }
            }
        }
    }

    /// The last run's next state between paragraphs after `state`, where it kept none itself but took that stretch from
    /// a run before it ([`Passed`]): `state` gone on from that run's, as [`Machine::rejoin`] does.
    fn state_after(&self, state: &Checkpoint<'a>) -> Option<Checkpoint<'a>> {
        let taking = self.checkpoints.on.as_ref()?;
        let passed = taking.prior.passed.as_ref()?;
        let met = passed.states.iter().find(|c| c.at == state.at)?;
        let mut stale: Vec<Checkpoint> = Vec::new();
        for c in passed.states.iter().filter(|c| c.run == met.run && c.at > met.at) {
            stale.push(c.clone());
            if c.machine.mode == crate::engine::mode::Modes::VERTICAL {
                break;
            }
        }
        // This run's text is read again: its own edit lies behind too.
        let mut runs = passed.runs.clone();
        runs.iter_mut().for_each(|(_, edits)| edits.extend(taking.prior.window.clone()));
        let past = windows(&runs, met.run, &state.machine.out.files)?;
        let mut m = Machine::clone(&state.machine);
        m.env.touched.set_clock(state.clock, m.out.steps);
        let now = m.env.touched.now();
        m.env.touched.track(Vec::new(), now, m.out.steps);
        m.env.kind_touched.track(Vec::new(), now, m.out.steps);
        m.checkpoints.on = Some(Box::new(Taking {
            prior: Prior { stale, runs, log: taking.prior.log.clone(), ..Prior::default() },
            since: passed.since,
            parted: passed.parted,
            ..Taking::new(&m, 1, 0, taking.source.clone())
        }));
        let gone = m.rejoin(met);
        if self.cfg.verbose >= 2 {
            crate::util::progress::note!("satex: the last run's next state: {}", gone.err().unwrap_or("composed"));
        }
        let (mut next, drive, stretch) = *m.checkpoints.on.take()?.rejoined?;
        // With the text the last run read.
        let was: Vec<Rc<Mouth>> = open_mouths(&state.machine.input).cloned().collect();
        for frame in next.input.0.iter_mut() {
            let Frame::File { mouth, .. } = frame else { continue };
            let Some(then) = was.iter().find(|m| m.file == mouth.file) else { continue };
            let read = match past.iter().filter(|w| w.0 == mouth.file).map(|w| w.2).max() {
                Some(hi) => mouth.retext_past(then, hi)?,
                None => mouth.retext(then).ok()?,
            };
            *mouth = Rc::new(read);
        }
        let clock = next.env.touched.now();
        let (reads, at) = (state.reads + stretch.len(), next.out.steps);
        let machine = Rc::new(next);
        Some(Checkpoint { machine, drive, reads, at, clock, used: None, ..state.clone() })
    }

    /// Whether both runs read the same places last, none on the edited lines: what the last run records there after
    /// here, this one does.
    fn placed_alike(&self, old: &Machine, window: Window) -> Result<(), &'static str> {
        let on_edit = |s: &crate::engine::tex::Span| s.file == window.0 && (window.1..=window.2).contains(&s.line);
        let lasts = |m: &Machine| {
            let spans = [
                m.project_site,
                m.typed_at,
                // asked for only with a token of the same place, and none of the edited lines is left
                m.project_call.map(|c| c.1).filter(|s| !on_edit(s)),
                m.text_site.map(|c| c.1),
                m.built_name.map(|c| c.1),
            ];
            (spans, m.call_parts.as_ref().map(|p| (p.0, p.1)))
        };
        let (mine, theirs) = (lasts(self), lasts(old));
        if self.cfg.verbose >= 2 {
            crate::util::progress::note!("satex: places read last {mine:?} were {theirs:?}");
        }
        if mine != theirs {
            return Err("another place read last");
        }
        match (mine.0.iter().flatten()).chain(mine.1.iter().flat_map(|p| [&p.0, &p.1])).any(on_edit) {
            true => Err("a place on the edited lines"),
            false => Ok(()),
        }
    }

    /// Makes the last run's end, with this run's facts up to here, this run's end, and halts. `old`
    /// is the last run's state here, after `reads` of its log. Sound when the states are equal here
    /// and the edited lines left no token behind: the rest then runs and records alike in both runs.
    fn splice(&mut self, old: &Machine, reads: usize, at: u64) -> Result<(), &'static str> {
        let mut laps = crate::util::progress::Laps::new(self.cfg.verbose >= 2, "splice");
        let prior = self.checkpoints.on.as_mut().map(|t| &mut t.prior).ok_or("no checkpoints")?;
        let (Some(edit), true) = (prior.edit.clone(), prior.end.is_some()) else {
            return Err("no end of the last run");
        };
        let window = prior.window_in(&self.out.files, &old.out.files);
        if !prior.rest_holds(reads) {
            return Err("the rest reads a changed file");
        }
        laps.lap("files the rest reads");
        let window = edited_lines(&self.input, &old.input, &self.out.files, &edit, window).ok_or("edit elsewhere")?;
        if self.before_window(window) {
            return Err("before the edit");
        }
        // Between paragraphs: one going on would be broken into lines with the edited text.
        if self.mode != crate::engine::mode::Modes::VERTICAL {
            return Err("inside a paragraph");
        }
        self.placed_alike(old, window)?;
        laps.lap("places read last");
        // In the body: a package load replays against bindings it reads unnoted.
        if self.out.document_depth.is_none() {
            return Err("before the document");
        }
        if (&self.diag_seen, &self.diag_raised, self.diag_raised_base, &self.diag_live)
            != (&old.diag_seen, &old.diag_raised, old.diag_raised_base, &old.diag_live)
        {
            return Err("diagnostics raised");
        }
        // Counts of tokens taken and assignments made differ by the edit. They are compared only with
        // marks taken since, which differ alike, or before the edit, which both passed.
        let parted = self.checkpoints.on.as_ref().map_or((0, 0, 0), |t| t.parted);
        let (mine, theirs) =
            (provisional::comparable_path(self, false, parted), provisional::comparable_path(old, false, parted));
        laps.lap("path");
        if mine != theirs {
            // -vvv: where the two states first part, to tell which part of a path keeps runs from meeting.
            if self.cfg.verbose >= 3 {
                let (a, b): (Vec<char>, Vec<char>) = (mine.chars().collect(), theirs.chars().collect());
                let at = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
                let part = |s: &[char]| s[at.saturating_sub(240)..(at + 240).min(s.len())].iter().collect::<String>();
                crate::util::progress::note!("satex: path state parts at {at}: {} <> {}", part(&a), part(&b));
            }
            return Err("path state");
        }
        // The names bound otherwise than in the last run: its rest ran as this run's would only if it
        // never read or wrote one of them ([`crate::engine::env::Env::touched`]). They then end as this
        // run binds them here.
        // Seeded, this run numbers a definition on the edited lines by its order there, which may be another's.
        let seeded = self.out.graph.holds(&old.out.graph);
        let delta = self.env.differing_by(&old.env, |a, b| seeded && a.defs != b.defs);
        laps.lap("bindings");
        let prior = self.checkpoints.on.as_ref().map(|t| &t.prior).ok_or("no checkpoints")?;
        if delta.iter().any(|&s| prior.used.get(s as usize).is_some_and(|&used| used >= at)) {
            return Err("bindings the rest reads");
        }
        // A recorded list is named by where it was made. Runs name one list alike only when this one
        // began with every list the last one made ([`crate::engine::linebreak::Arena::grown`]).
        if !prior.end.as_ref().is_some_and(|end| self.kp.holds(&end.kp) && self.out.interner.holds(&end.out.interner)) {
            return Err("lists or names numbered apart");
        }
        // An open call's record compares without where its reads begin in the log. The logs may differ
        // in length by the edit's reads, so the rest must not have come that near the log's bound.
        let longer = self.env.read_log_len() as isize - old.env.read_log_len() as isize;
        if self.env.logging() != old.env.logging()
            || !prior.end.as_ref().is_some_and(|e| e.env.read_log_alike(at, longer))
        {
            return Err("read log");
        }
        let since = self.checkpoints.on.as_ref().map_or((0, 0, 0), |t| t.since);
        let traces =
            [mine, self.env.trace((since.0, since.1), &delta), theirs, old.env.trace((since.0, since.1), &delta)];
        laps.lap("traces");
        if traces.iter().any(|t| mentions(t, window)) {
            return Err("tokens of the edited lines");
        }
        // On a copy of the end: where a record does not splice here, a later line may still meet it.
        let last = self.checkpoints.on.as_ref().and_then(|t| t.prior.end.as_ref()).ok_or("no end of the last run")?;
        let mut end = Box::new((**last).clone());
        laps.lap("copy of the end");
        provisional::splice_out(&self.out, &old.out, &mut end.out, Some(window), since.2, false)?;
        provisional::splice_sites(&self.out, &old.out, &mut end.out, Some(window), (&last.scratch, at))?;
        let again = (0..old.out.facts.defs.len()).filter(|&r| last.scratch.made_since(r, at)).map(|r| (r, r));
        self.sites_joined(old, last, at, again, &mut end)?;
        laps.lap("record");
        provisional::splice_records(self, old, &mut end, Some(window))?;
        end.env.carry(&self.env, &delta);
        self.records_onto(old, &mut end, false);
        laps.lap("records, carry");
        end.kp = self.kp.clone();
        end.started = self.started;
        end.read_by(&self.readers);
        // The rest used what the last run used from here on.
        let (mine, was, now) = (self.env.use_times(), at, self.env.touched.now());
        let Some(taking) = self.checkpoints.on.as_mut() else { return Err("no checkpoints") };
        taking.used =
            Some(crate::engine::env::LastUse::joined(mine, taking.prior.used.iter().copied().enumerate(), was, now));
        taking.tail = taking.prior.log.get(reads..).unwrap_or_default().to_vec();
        taking.prior.end = None;
        let (new, at) = (&self.out.facts, &old.out.facts);
        let met = [new.expansions.len(), new.occurrences.len(), new.defs.len()];
        taking.edited = Some(super::Since {
            run: 0,
            window: Some(window),
            bindings: !delta.is_empty(),
            // The rows the edited lines recorded, one for one in both runs; else none are told apart.
            rows: (met == [at.expansions.len(), at.occurrences.len(), at.defs.len()])
                .then(|| [0, 1, 2].map(|i| (taking.rows[i], met[i]))),
            lines: line_shapes(&self.input, &old.input, window).unwrap_or_default().into(),
        });
        taking.spliced = Some(end);
        laps.lap("uses, log");
        Ok(())
    }

    /// Gives `end` what stands beside its definitions: when each was made again, as this run counts
    /// ([`crate::engine::env::LastUse`]), and its text per path. Both are this run's, but for the rows the last run made
    /// after `old`, where its time was `at`: those of before made `again`, paired with this run's, and those it added.
    /// The paths it began after `old` ([`Machine::path_ids`]) are numbered on from this run's too.
    fn sites_joined(
        &self,
        old: &Machine,
        last: &Machine,
        at: u64,
        again: impl IntoIterator<Item = (usize, usize)>,
        end: &mut Machine,
    ) -> Result<(), &'static str> {
        let (held, mine) = (old.out.facts.defs.len(), self.out.facts.defs.len());
        let added = (held..last.out.facts.defs.len()).map(|row| (row, mine + row - held));
        let (mut made, mut texts) = (self.scratch.defs_made.clone(), self.scratch.site_texts.clone());
        let begun = |id: u64| id > old.path_ids && id != super::BEFORE_PATHS;
        let numbered_on = |id: u64| id - old.path_ids + self.path_ids;
        for (row, here) in again.into_iter().chain(added) {
            let (now, met) = (self.scratch.site_texts.get(&here), old.scratch.site_texts.get(&row));
            match last.scratch.site_texts.get(&row) {
                // Joined from the texts of before too.
                Some(_) if !provisional::same(&now.map(|site| &site.runs), &met.map(|site| &site.runs)) => {
                    return Err("defs on paths");
                }
                Some(site) => {
                    let mut site = site.clone();
                    for (id, ..) in site.runs.iter_mut().filter(|run| begun(run.0)) {
                        *id = numbered_on(*id);
                    }
                    texts.insert(here, site)
                }
                None => texts.remove(&here),
            };
            if let Some(since) = last.scratch.defs_made.get(row).and_then(|time| time.checked_sub(at)) {
                made.resize(made.len().max(here + 1), 0);
                made[here] = self.env.touched.now() + since;
            }
        }
        (end.scratch.defs_made, end.scratch.site_texts) = (made, texts);
        end.path_id = if begun(last.path_id) { numbered_on(last.path_id) } else { self.path_id };
        end.path_ids = numbered_on(last.path_ids);
        Ok(())
    }

    /// Halts a build's rerun to go on from a later state of the last run, skipping the stretch from
    /// `old` (that run's state here) to it. The rerun read a build file that changed. Sound when the
    /// states are equal here apart from names and streams the stretch neither read nor wrote, and
    /// every file the stretch read is what it found. The stretch then runs and records alike in both
    /// runs. The latest such state is taken: the one before the stretch first reads a name bound
    /// otherwise (a label the `.aux` changed). It takes this run's records up to here and its
    /// bindings of those names.
    fn rejoin(&mut self, old: &Checkpoint) -> Result<(), &'static str> {
        let taking = self.checkpoints.on.as_ref().ok_or("no checkpoints")?;
        // Numbered apart (the run made other vertices before): the last run's state is compared and
        // gone on from, each vertex renumbered by its site ([`DependencyGraph::renumbering`]).
        let was = &old.machine.out.graph;
        // Seeded with the last run's vertices, this run numbers them as that run does, so its states
        // compare as they are. The graphs are told apart where the stretch is added.
        let shared = self.out.graph.holds(was);
        let apart = !shared && self.out.graph.len() != was.len();
        let loose = |f: crate::engine::tex::FileId| {
            self.out.files.get(usize::from(f)).is_some_and(|f| self.out.build_file(Path::new(&f.path)))
        };
        // After an edit: past it, between paragraphs of the body, with no place on the edited lines ahead.
        let edited = match &taking.prior.end {
            None => {
                let edits = |m: &Machine| windows(&taking.prior.runs, old.run, &m.out.files);
                let edited = edits(self).filter(|e| Some(e) == edits(&old.machine).as_ref()).ok_or("edit elsewhere")?;
                if !edited.is_empty() && (apart || self.mode != crate::engine::mode::Modes::VERTICAL) {
                    return Err(if apart { "vertices numbered apart" } else { "inside a paragraph" });
                }
                edited.iter().try_for_each(|&w| self.placed_alike(&old.machine, w))?;
                edited
            }
            Some(_) if !shared => return Err("vertices numbered apart"),
            Some(_) => {
                let window = taking.prior.window_in(&self.out.files, &old.machine.out.files);
                let edit = taking.prior.edit.as_ref().ok_or("edit elsewhere")?;
                let window = edited_lines(&self.input, &old.machine.input, &self.out.files, edit, window)
                    .ok_or("edit elsewhere")?;
                if self.before_window(window) || self.out.document_depth.is_none() {
                    return Err("before the edit or the document");
                }
                if self.mode != crate::engine::mode::Modes::VERTICAL {
                    return Err("inside a paragraph");
                }
                self.placed_alike(&old.machine, window)?;
                vec![window]
            }
        };
        if self.recording_package().is_some() || self.cacheable_load.is_some() || self.mode != old.machine.mode {
            return Err("inside a load");
        }
        // The stretch to the next state, which every target holds: what refuses it reads no state.
        let ours = (0..taking.prior.stale.len()).filter(|&i| taking.prior.stale[i].run == old.run);
        let (ours, stale): (Vec<usize>, Vec<&Checkpoint>) = ours.map(|i| (i, &taking.prior.stale[i])).unzip();
        let ahead = |i: usize| -> Result<&Uses, &'static str> {
            let u = stale[i].used.as_deref().ok_or("no state ahead")?;
            let (clock, reads) = i.checked_sub(1).map_or((old.clock, old.reads), |p| (stale[p].clock, stale[p].reads));
            if u.since > clock {
                return Err("uses not kept");
            }
            let log = taking.prior.log.get(reads..stale[i].reads).ok_or("read log")?;
            match log.iter().find(|r| !taking.prior.holds(r)) {
                None => Ok(u),
                Some(r) => {
                    if self.cfg.verbose >= 2 {
                        let how = if r.text() { "read" } else { "looked for" };
                        crate::util::progress::note!(
                            "satex: rerun: the stretch to step {} {how} {} ({:?}), changed since",
                            stale[i].machine.out.steps,
                            r.path.display(),
                            r.asked
                        );
                    }
                    Err("the stretch reads a changed file")
                }
            }
        };
        if stale.is_empty() {
            return Err("no state ahead");
        }
        if self.cfg.verbose >= 2 && self.pending != old.machine.pending {
            let (a, b) = (super::plain_pending(&self.pending), super::plain_pending(&old.machine.pending));
            let lens = |p: &[Vec<super::Whatsit>]| p.iter().map(Vec::len).collect::<Vec<_>>();
            let pair = a.iter().flatten().zip(b.iter().flatten()).find(|(x, y)| x != y);
            let show = |w: &super::Whatsit| match w {
                super::Whatsit::Write { text, span, .. } => format!("{span:?} {}", self.out.spelled(text)),
                w => format!("{w:?}"),
            };
            crate::util::progress::note!(
                "satex: rerun: writes held apart ({:?} vs {:?}): {}",
                lens(&a),
                lens(&b),
                pair.map(|(x, y)| format!("{} | {}", show(x), show(y)))
                    .unwrap_or_default()
                    .chars()
                    .take(400)
                    .collect::<String>()
            );
        }
        // Renumbering copies the last run's state whole, so what refuses without it goes first. Only
        // bindings (their definitions' vertices), the graph and the rows read vertex numbers.
        if apart || shared {
            ahead(0)?;
            // Files written and writes held are joined ([`Machine::written_on`], [`Machine::held_on`]).
            let numbered = ["bindings", "graph", "facts", "pages", "files written", "writes held"];
            if let Some(d) = self.differences(&old.machine, false).into_iter().find(|d| !numbered.contains(d)) {
                return Err(d);
            }
        }
        let renumbered = match apart {
            true => {
                if self.out.graph.len() > self.cfg.cache.rejoin_apart as usize {
                    return Err("numbered apart, too many vertices to renumber");
                }
                let map = self.out.graph.renumbering(was, was, loose).ok_or("vertices numbered apart")?;
                let reader = match was.reader {
                    Some(r) => Some(crate::engine::env::NodeId(
                        map.get(r.index()).copied().filter(|&a| a != u32::MAX).ok_or("vertices numbered apart")?,
                    )),
                    None => None,
                };
                let mut c = disk::renumbered(&old.machine, map).ok_or("state numbered apart")?;
                // Its graph is this run's: the stretch's is added to it ([`DependencyGraph::rejoined`]).
                c.out.graph = self.out.graph.clone();
                c.out.graph.reader = reader;
                Some(c)
            }
            false => None,
        };
        let c = renumbered.as_ref().unwrap_or(&old.machine);
        if self.cfg.verbose >= 2 && !Rc::ptr_eq(&self.outputs, &c.outputs) && self.outputs != c.outputs {
            self.note_outputs_apart(c);
        }
        // The count of pages broken is the machine's own: no TeX code reads it (the page number is a
        // binding), only relative to an earlier count. The end goes on with the target's count and its
        // paths' loops counted alike. Numbered apart, rows came or went too: each table's are told
        // apart where spliced.
        let told = apart || shared;
        if let Some(d) = self.differences(c, false).into_iter().find(|&d| {
            !matches!(d, "pages" | "files written" | "writes held")
                    && !(told && matches!(d, "facts" | "graph"))
                    // compared below, name by name
                    && !(d == "bindings" && self.env.alike(&c.env, (taking.since.0, taking.since.1), false))
        }) {
            return Err(d);
        }
        let keys: std::collections::BTreeSet<i64> = self.streams.keys().chain(c.streams.keys()).copied().collect();
        let differ: Vec<i64> = keys.into_iter().filter(|n| self.streams.get(n) != c.streams.get(n)).collect();
        let (uses, writes) = (c.streams_used.get(), c.stream_writes);
        let streams = !differ.is_empty();
        let (since, parted) = (taking.since, taking.parted);
        // The last name built differs only where the stretch builds one, which the end then holds.
        let named = self.last_named_cs != c.last_named_cs;
        let view = |m: &Machine| {
            let mut p = provisional::comparable_state(m, false, parted);
            if streams {
                p.streams = Rc::default();
            }
            (p.outputs, p.pending) = (Rc::default(), Rc::default());
            // How much a list still open has assigned since it was pushed is the runs' past: a stretch behind
            // them that read a changed label assigned more or less. What that left is compared name by name, and
            // the end holds the last run's lists with its own counts.
            for frame in p.input.0.iter_mut() {
                if let Frame::Tokens { at, .. } = frame {
                    at.2 = at.2.min(1 << 63);
                }
            }
            // A pass's bound counts the lines its streams have left ([`Machine::pass_bound`]): a stream held
            // otherwise, which the stretch must leave alone, counts otherwise. The end counts this run's.
            if streams {
                p.loop_bounds = p.loop_bounds.iter().map(|(id, b, of)| (id, b.map(|b| b | !0 << 32), of)).collect();
            }
            // A loop begun since the runs parted is named by how long ago ([`provisional::comparable_state`]), which
            // differs where the runs read another length between (a list of contents). Here its turn among the loops
            // of its place names it: the end holds the last run's names.
            let since = |id: &super::LoopId| id.2 >> 63 == 1;
            let mut begun: Vec<super::LoopId> = p.loop_bounds.iter().map(|(id, ..)| id).filter(since).collect();
            begun.sort_by_key(|&(at, by, ago)| (at, by, std::cmp::Reverse(ago)));
            let mut turns = std::collections::BTreeMap::new();
            for id in begun {
                let turn = turns.range((id.0, id.1, 0)..(id.0, id.1, u64::MAX)).count() as u64;
                turns.insert(id, (id.0, id.1, 1 << 63 | turn));
            }
            let turn = |id: super::LoopId| turns.get(&id).copied().unwrap_or(id);
            p.loop_bounds = p.loop_bounds.iter().map(|(id, b, of)| (turn(id), b, of)).collect();
            p.summary_of = Rc::new(p.summary_of.iter().map(|&id| turn(id)).collect());
            // Only a call's choices since its record count ([`Machine::learn_forks`]), as the runs may
            // have made more before. The path's id only labels the texts it gives definitions, and the
            // end counts on from this run's ([`Machine::sites_joined`]).
            (p.learn_forks, p.path_id, p.pages) = (0, 0, 0);
            p.call_recs = Rc::new(
                p.call_recs
                    .iter()
                    .zip(m.call_recs.iter())
                    .map(|(v, r)| {
                        let mut v = (**v).clone();
                        v.forks_at = m.learn_forks - r.forks_at;
                        Rc::new(v)
                    })
                    .collect(),
            );
            if named {
                p.last_named_cs = None;
            }
            format!("{p:?}")
        };
        let (mine, theirs) = (view(self), view(c));
        if mine != theirs {
            if self.cfg.verbose >= 2 {
                let at = mine.chars().zip(theirs.chars()).take_while(|(a, b)| a == b).count();
                let near = |s: &str| s.chars().skip(at.saturating_sub(80)).take(200).collect::<String>();
                crate::util::progress::note!(
                    "satex: rerun path state differs at {at}: {} | {}",
                    near(&mine),
                    near(&theirs)
                );
            }
            return Err("path state");
        }
        let site = crate::engine::tex::Span::default();
        let (seen, had) = (self.fixed_state(site), c.fixed_state(site));
        let (written, held) = (self.outputs != c.outputs, self.pending != c.pending);
        let told_apart = |part: &str| {
            streams && part == super::package_cache::STREAMS
                || held && part == super::package_cache::HELD_WRITES
                || written && part == super::package_cache::WRITTEN && self.stream_files == c.stream_files
        };
        if seen.iter().zip(&had).any(|(a, b)| a != b && !told_apart(&a.0)) {
            return Err("state every package sees");
        }
        if (&self.diag_seen, &self.diag_raised, self.diag_raised_base, &self.diag_live)
            != (&c.diag_seen, &c.diag_raised, c.diag_raised_base, &c.diag_live)
        {
            return Err("diagnostics raised");
        }
        // The open records' logs may differ in length by what the runs read before. Those records keep
        // nothing past here ([`Machine::records_onto`]).
        if self.env.logging() != c.env.logging() {
            return Err("read log");
        }
        // The names bound otherwise ([`crate::engine::env::Env::touched`]). So is one by other definitions where
        // the runs numbered their vertices apart (a full run's reads name this run's), and one whose text moved in
        // a build file (an `.aux` that gained a line): the stretch's records would name the last run's places.
        let delta = self.env.differing_by(&c.env, |a, b| {
            told && a.defs != b.defs
                || crate::engine::env::text_moved(a, b, |f| loose(f) || edited.iter().any(|w| w.0 == f))
        });
        if !edited.is_empty() {
            let marks = (since.0, since.1);
            let traces = [mine, self.env.trace(marks, &delta), theirs, c.env.trace(marks, &delta)];
            if edited.iter().any(|&w| traces.iter().any(|t| mentions(t, w))) {
                return Err("tokens of the edited lines");
            }
        }
        // The stretch to `t`, used as `u`, leaves alone what differs here.
        let alone = |t: &Checkpoint, u: &Uses| -> Result<(), &'static str> {
            let t = &t.machine;
            // The one Lua state went on with this run: the target's is not there to go on from.
            if !crate::plugins::lua::in_step(t) {
                return Err("Lua state");
            }
            // Streams the runs hold otherwise here: the stretch neither read nor set them, so it ran alike
            // on either. The end holds this run's ([`Machine::streams_read`]).
            let reads = |slot: usize| t.streams_read[slot].get() > uses;
            let set = |n: i64| t.streams_written.get(&n).is_some_and(|&at| at > writes);
            let touched = |n: i64| match n == super::ANY_STREAM {
                true => t.streams_used.get() > uses || t.stream_writes > writes,
                false => {
                    reads(super::stream_slot(n)) || reads(super::STREAM_SLOTS - 1) || set(n) || set(super::ANY_STREAM)
                }
            };
            if differ.iter().any(|&n| touched(n)) {
                return Err("streams the stretch uses");
            }
            if named && t.last_named_cs == c.last_named_cs {
                return Err("path state");
            }
            // A name the stretch met only for its kind (`\outer`, a conditional) is read alike where both bind it alike so.
            let at = old.clock;
            let read = |&&s: &&u32| {
                Uses::after(&u.all, s, at)
                    || Uses::after(&u.kind, s, at) && !self.env.kind_alike(&c.env, crate::engine::tex::Sym(s))
                    || u.flips(s, at, self.env.digits_of(crate::engine::tex::Sym(s)))
            };
            if let Some(&s) = delta.iter().find(read) {
                if self.cfg.verbose >= 2 {
                    let name = self.out.interner.cs(crate::engine::tex::Sym(s));
                    crate::util::progress::note!(
                        "satex: rerun: the stretch to step {} uses {name}, of {} names bound otherwise",
                        t.out.steps,
                        delta.len()
                    );
                }
                return Err("bindings the stretch uses");
            }
            if self.written_on(c, t).is_none() {
                return Err("a file written otherwise");
            }
            if self.held_on(c, t).is_none() {
                return Err("writes the stretch ships");
            }
            // Lists go by name: one run's lists that start the other's mean there what they meant.
            if !(self.kp.holds(&t.kp) || t.kp.holds(&self.kp)) {
                return Err("lists numbered apart");
            }
            Ok(())
        };
        // The latest state ahead of the stretch that leaves alone what differs. Each one's uses go on
        // from the one before. Where they do not, what the stretch used is not known.
        let (mut found, mut why, mut stretch) = (None, "no state ahead", None::<Uses>);
        for (i, &t) in stale.iter().enumerate() {
            let u = match ahead(i) {
                Ok(u) => u,
                Err("read log") => return Err("read log"),
                Err(e) => {
                    why = e;
                    break;
                }
            };
            let u = stretch.take().map_or_else(|| u.clone(), |s| s.then(u));
            if let Err(e) = alone(t, &u) {
                why = e;
                break;
            }
            found = Some((i, u.clone()));
            stretch = Some(u);
        }
        let (i, u) = found.ok_or(why)?;
        let target = stale[i];
        // What refuses on rows alone is checked before the end is built. Seeded, the rows the rest ran
        // again are found by their sites: rows this run added before the meeting move none of the last
        // run's ([`provisional::rows_by_site`]). The last run's definitions made again in the stretch
        // are listed, with when, as they count.
        let last = &target.machine;
        let made_again = |r: usize| last.scratch.made_since(r, old.clock);
        let held = old.machine.out.facts.defs.len();
        let mut again: Vec<(usize, usize)> = (0..held).filter(|&r| made_again(r)).map(|r| (r, r)).collect();
        let joined = match shared {
            true => {
                let (mine, theirs, end) = (&self.out.facts, &c.out.facts, &target.machine.out.facts);
                let t = &target.machine;
                let fact = |s: &super::Site| s.fact();
                let sites = t.expansion_sites.iter().map(|(k, s)| {
                    (s.fact(), c.expansion_sites.get(k).map(fact), self.expansion_sites.get(k).map(fact))
                });
                let expansions = provisional::rows_by_site(
                    &mine.expansions,
                    &theirs.expansions,
                    &end.expansions,
                    sites,
                    provisional::expansion_rerun,
                )
                .ok_or("expansions")?;
                let row = |m: &Machine, k| m.definition_sites.get(k).copied();
                let sites = || t.definition_sites.iter().map(|(k, &r)| (r, row(c, k), row(self, k)));
                let rows = provisional::definitions_by_site(&mine.defs, &theirs.defs, &end.defs, sites(), made_again);
                let defs;
                (defs, again) = rows.ok_or("defs")?;
                // A row with a text per path is joined from them: one run's do not tell the other's.
                let paths = |m: &Machine, r| m.scratch.site_texts.contains_key(&r);
                if again.iter().any(|&(r, h)| paths(t, r) || paths(self, h)) {
                    return Err("defs on paths");
                }
                Some((defs, expansions))
            }
            false => None,
        };
        let (t, drive) = match apart {
            true => {
                let then = &target.machine.out.graph;
                let map = self.out.graph.renumbering(was, then, loose).ok_or("vertices numbered apart")?;
                let graph = self.out.graph.rejoined(was, then, &map).ok_or("graph numbered apart")?;
                let drive = disk::renumbered_value(&target.drive, map.clone()).ok_or("state numbered apart")?;
                let mut t = disk::renumbered(&target.machine, map).ok_or("state numbered apart")?;
                t.out.graph = graph;
                self.rows_renumbered(&old.machine, &mut t, loose)?;
                (std::borrow::Cow::Owned(t), drive)
            }
            false if shared => {
                let then = &target.machine.out.graph;
                let mut t = (*target.machine).clone();
                t.out.graph = self.out.graph.rejoined_alike(was, then).ok_or("graph numbered apart")?;
                self.rows_renumbered(&old.machine, &mut t, loose)?;
                (std::borrow::Cow::Owned(t), target.drive.clone())
            }
            false => (std::borrow::Cow::Borrowed(&*target.machine), target.drive.clone()),
        };
        let t = &*t;
        let stretch = taking.prior.log.get(old.reads..target.reads).ok_or("read log")?.to_vec();
        let more_lists = self.kp.holds(&t.kp);
        let mut end = Box::new(t.clone());
        let window = None;
        let moved = provisional::splice_out(&self.out, &c.out, &mut end.out, window, since.2, false)?;
        match joined {
            Some((defs, expansions)) => {
                (end.out.facts.defs, end.out.facts.expansions) = (defs.into(), expansions.into())
            }
            None => provisional::splice_sites(&self.out, &c.out, &mut end.out, window, (&last.scratch, old.clock))?,
        }
        self.sites_joined(c, last, old.clock, again, &mut end)?;
        provisional::splice_records(self, c, &mut end, window)?;
        end.env.carry(&self.env, &delta);
        self.records_onto(c, &mut end, apart);
        if more_lists {
            end.kp = self.kp.clone();
        }
        let by = end.out.facts.text.at.len() as i64 - t.out.facts.text.at.len() as i64;
        let open = t.env.nests().flatten().filter_map(|n| n.natural).chain(*t.natural.peek());
        for list in open.filter_map(|n| n.para.items) {
            end.kp.recount(list, [&self.kp, &c.kp, &t.kp], by);
        }
        // Text a register or a box not yet placed holds stands where this run set it: used after here (a float
        // on its page), it is placed there.
        let ranges = |mine: &[(u32, u32)], met: &[(u32, u32)], then: &[(u32, u32)]| {
            provisional::ranges_moved(mine, met, then, moved).ok_or("box text numbered apart")
        };
        let held = |m: &Machine, n: &i64| m.box_chars.get(n).cloned().unwrap_or_default();
        for (n, then) in &t.box_chars {
            end.box_chars.insert(*n, ranges(&held(self, n), &held(c, n), then)?);
        }
        (end.fetched, end.carried_chars, end.aside) = (
            ranges(&self.fetched, &c.fetched, &t.fetched)?,
            ranges(&self.carried_chars, &c.carried_chars, &t.carried_chars)?,
            ranges(&self.aside, &c.aside, &t.aside)?,
        );
        if t.box_saves != c.box_saves {
            let old = |s: &(usize, i64, Option<super::CharRanges>)| s.2.clone().unwrap_or_default();
            if self.box_saves.len() != c.box_saves.len() {
                return Err("box text numbered apart");
            }
            for (i, save) in t.box_saves.iter().enumerate() {
                let (mine, met) = (self.box_saves.get(i).map(old), c.box_saves.get(i).map(old));
                let now = ranges(&mine.unwrap_or_default(), &met.unwrap_or_default(), &old(save))?;
                end.box_saves[i].2 = save.2.as_ref().map(|_| now);
            }
        } else {
            end.box_saves = self.box_saves.clone();
        }
        if t.box_inexact != c.box_inexact {
            end.box_inexact = provisional::shift(t.box_inexact, moved).ok_or("box text numbered apart")?;
        } else {
            end.box_inexact = self.box_inexact;
        }
        // A box still open began where this run counts: one open since before the stretch as this run has it.
        let (mine, met): (Vec<_>, Vec<_>) = (self.env.nests().collect(), c.env.nests().collect());
        let mut apart = self.carried_chars.len() != c.carried_chars.len();
        end.env.renest(|i, nest| {
            let was = |nests: &Vec<Option<&crate::engine::mode::Nest>>| nests.get(i).copied().flatten().map(|n| n.from);
            let from = match was(&met) == Some(nest.from) {
                true => was(&mine),
                false => provisional::shift(nest.from, moved),
            };
            apart |= from.is_none();
            crate::engine::mode::Nest { from: from.unwrap_or(nest.from), ..*nest }
        });
        if apart {
            return Err("box text numbered apart");
        }
        // Counts go on from this run's: the stretch's own counted on top.
        let reads = |slot: usize| t.streams_read[slot].get() > uses;
        let shift = |v: u64, by: (u64, u64)| (v + by.0).saturating_sub(by.1);
        let (by_uses, by_writes) = ((self.streams_used.get(), uses), (self.stream_writes, writes));
        let mut table = (*t.streams).clone();
        for n in &differ {
            match self.streams.get(n) {
                Some(s) => table.insert(*n, s.clone()),
                None => table.remove(n),
            };
        }
        let mut written = (*self.streams_written).clone();
        written.extend(
            t.streams_written.iter().filter(|(_, at)| **at > writes).map(|(&n, &at)| (n, shift(at, by_writes))),
        );
        (end.streams, end.streams_written) = (Rc::new(table), Rc::new(written));
        if streams {
            let lines = |m: &Machine, at: (crate::engine::tex::Span, crate::engine::tex::Sym)| {
                let of = |(id, b, _): (super::LoopId, Option<u64>, super::PassOf)| ((id.0, id.1) == at).then_some(b?);
                m.scratch.loop_bounds.iter().filter_map(of).max()
            };
            let now = self.pass_bound(&self.input, &self.streams);
            let mine = |id: super::LoopId| lines(self, (id.0, id.1)).unwrap_or(now) >> 32 << 32;
            end.scratch.loop_bounds = (end.scratch.loop_bounds.iter())
                .map(|(id, b, of)| (id, b.map(|b| mine(id) | b & 0xFFFF_FFFF), of))
                .collect();
        }
        end.stream_writes = shift(t.stream_writes, by_writes);
        end.streams_used.set(shift(t.streams_used.get(), by_uses));
        for (slot, mark) in end.streams_read.iter().enumerate() {
            mark.set(match reads(slot) {
                true => shift(t.streams_read[slot].get(), by_uses),
                false => self.streams_read[slot].get(),
            });
        }
        (end.outputs, end.output_uses) = self.written_on(c, t).ok_or("a file written otherwise")?;
        end.pending = self.held_on(c, t).ok_or("writes the stretch ships")?;
        end.align_state = t.align_state + self.align_state - c.align_state;
        // The last run's answers to names asked for are its own: this one found an `.aux` it did not.
        if t.resolver.unpacked_since(&c.resolver) {
            return Err("files unpacked");
        }
        end.resolver = self.resolver.clone();
        end.read_by(&self.readers);
        // The kept effects of calls: this run's, which hold any it carried from the run before.
        (end.memos, end.memo_codes, end.memo_seen, end.memo_carry) =
            (self.memos.clone(), self.memo_codes.clone(), self.memo_seen.clone(), self.memo_carry.clone());
        (end.started, end.out.caching, end.out.run, end.out.since) =
            (self.started, self.out.caching, self.out.run, self.out.since.clone());
        end.out.timings = self.out.timings.clone();
        let skipped = t.out.steps.saturating_sub(c.out.steps);
        // Times of use go on from this run's: the stretch's own counted on top.
        let (was, now) = (old.clock, self.env.touched.now());
        let joined = |mine: Vec<u64>, theirs: &[(u32, u64)]| {
            let theirs = theirs.iter().map(|&(s, at)| (s as usize, at));
            crate::engine::env::LastUse::joined(mine, theirs, was, now)
        };
        let after = now + target.clock.saturating_sub(was);
        end.env.touched.track(joined(self.env.touched.times(), &u.all), after, end.out.steps);
        end.env.kind_touched.track(joined(self.env.kind_touched.times(), &u.kind), after, end.out.steps);
        let mut tests = self.env.tested.tests(0);
        tests.extend(u.tests.iter().filter(|t| t.5 >= was).map(|&t| (t.0, t.1, t.2, t.3, t.4, t.5 - was + now)));
        end.env.tested.carry(joined(self.env.tested.times(), &u.tested), tests);
        let (mut input, mut drive) = (t.input.clone(), drive);
        let source = self.checkpoints.on.as_ref().map(|t| t.source.clone()).ok_or("no checkpoints")?;
        // No read of the run, whose log takes the stretch's: a file open there would stand in it twice.
        crate::project::overlay::aside(|| {
            reread(&t.out, &mut input, &mut drive, &stretch, &source, &mut HashMap::default(), &edited)
        })
        .map_err(|_| "a file open there changed")?;
        (end.input, drive.mark) = (input, end.out.steps);
        // A vertex only the last run made may stand in the states compared, never in the end.
        if told && !disk::own_vertices(&end, &drive) {
            return Err("state numbered apart");
        }
        if self.cfg.verbose >= 2 {
            let at = reading_file_after(&end.input, 1).map(|(m, _)| (end.out.short_name(m.file), m.position().0));
            crate::util::progress::note!(
                "satex: rerun goes on from the last run's state at {at:?}, {skipped} steps on"
            );
        }
        let numbered_alike = old.machine.path_ids == self.path_ids;
        let skip = Skip { steps: (old.at, target.at), here: self.out.steps, reads: (old.reads, 0), numbered_alike };
        let i = ours[i];
        let Some(taking) = self.checkpoints.on.as_mut() else { return Err("no checkpoints") };
        // The states after it stay: the run may meet them again. A process that stays keeps those before for later edits.
        let passed = taking.prior.stale.drain(..=i);
        if taking.least == 0 {
            taking.skips.push(skip);
            taking.passed.extend(passed);
        }
        // The drive loop keeps a checkpoint here and halts ([`Machine::spliced`]).
        (taking.rejoined, taking.skipped) = (Some(Box::new((*end, drive, stretch))), skipped);
        Ok(())
    }

    /// `t`'s places of its sites' rows in the facts tables, which a run made from `c` on, as this run's:
    /// a row `c` holds is the one this run holds for the site, and one made since comes after this
    /// run's ([`provisional::splice_out`] lays them out so). A site in a `loose` file (whose lines move
    /// from run to run, and are not named by what they set) is this run's, where the stretch left it alone, and so is one only this run met:
    /// met again, it counts there. A site only the last run met before `c` (what a file not found ran) is
    /// none of the end's, where the stretch left it alone. `Err` where the stretch used a site's row this
    /// run lacks, or moved or made one though this run has one.
    fn rows_renumbered(
        &self,
        c: &Machine,
        t: &mut Machine,
        loose: impl Fn(FileId) -> bool,
    ) -> Result<(), &'static str> {
        // A line named by what it sets ([`Mouth::kept_lines`]) stands where it stood: its sites are as any file's.
        let loose = |at: crate::engine::tex::Span| at.line & crate::engine::tex::Span::KEPT == 0 && loose(at.file);
        let (f, g) = (&c.out.facts, &self.out.facts);
        let at = |n: usize, a: usize, r: usize, was: Option<usize>, mine: Option<usize>| match r >= n {
            true => mine.is_none().then_some(a + r - n),
            false => mine.filter(|_| was == Some(r)),
        };
        let (n, a) = (f.expansions.len(), g.expansions.len());
        let (mut moved, mut gone) = (Vec::new(), Vec::new());
        for (k, s) in t.expansion_sites.iter() {
            if loose(k.0) {
                match provisional::same(&Some(s), &c.expansion_sites.get(k)) {
                    true => gone.push(*k),
                    false => return Err("expansion rows numbered apart"),
                }
                continue;
            }
            // A site the last run met before here and this run did not (what a file not found ran): no
            // site of this run's end, where the stretch left it alone.
            // An expansion the loop checks do not watch leaves its site's record and counts in its row.
            let was = c.expansion_sites.get(k);
            let count = |m: &Machine| m.out.facts.expansions.get(s.fact()).map(|e| e.count).filter(|&n| n < u32::MAX);
            let unmet = count(t).is_some_and(|n| Some(n) == count(c)) && provisional::same(&Some(s), &was);
            if s.fact() < n && self.expansion_sites.get(k).is_none() && unmet {
                gone.push(*k);
                continue;
            }
            let fact = at(
                n,
                a,
                s.fact(),
                c.expansion_sites.get(k).map(|s| s.fact()),
                self.expansion_sites.get(k).map(|s| s.fact()),
            );
            match fact.ok_or("expansion rows numbered apart")? {
                fact if fact != s.fact() => moved.push((*k, super::Site { fact: fact as u32, ..s.clone() })),
                _ => {}
            }
        }
        for k in gone {
            t.expansion_sites.remove(&k);
        }
        let mine = self.expansion_sites.iter().filter(|(k, _)| loose(k.0) || t.expansion_sites.get(k).is_none());
        moved.extend(mine.map(|(k, s)| (*k, s.clone())).collect::<Vec<_>>());
        for (k, s) in moved {
            t.expansion_sites.insert_mut(k, s);
        }
        let (n, a) = (f.defs.len(), g.defs.len());
        let (mut moved, mut gone) = (Vec::new(), Vec::new());
        for (k, &r) in t.definition_sites.iter() {
            if loose(k.0) {
                match c.definition_sites.get(k) == Some(&r) {
                    true => gone.push(*k),
                    false => return Err("definition rows numbered apart"),
                }
                continue;
            }
            // Made again by the stretch, the row stays as it was (a definition counts nothing): this run's
            // stretch would make it first, so the site is no lost one.
            let again = t.scratch.defs_made.get(r) != c.scratch.defs_made.get(r);
            if r < n && !again && self.definition_sites.get(k).is_none() && c.definition_sites.get(k) == Some(&r) {
                gone.push(*k);
                continue;
            }
            let row = at(n, a, r, c.definition_sites.get(k).copied(), self.definition_sites.get(k).copied());
            let row = row.ok_or("definition rows numbered apart")?;
            if row != r {
                moved.push((*k, row));
            }
        }
        for k in gone {
            t.definition_sites.remove(&k);
        }
        let mine = self.definition_sites.iter().filter(|(k, _)| loose(k.0) || t.definition_sites.get(k).is_none());
        let mine: Vec<_> = mine.map(|(k, r)| (*k, *r)).collect();
        for (k, row) in moved.into_iter().chain(mine) {
            t.definition_sites.insert_mut(k, row);
        }
        Ok(())
    }

    /// Says (at `-vv`) the first file written that `old` holds otherwise, and where its texts part.
    fn note_outputs_apart(&self, old: &Machine) {
        let mut names: Vec<&String> = self.outputs.keys().chain(old.outputs.keys()).collect();
        names.sort();
        names.dedup();
        let Some(name) = names.into_iter().find(|n| self.outputs.get(*n) != old.outputs.get(*n)) else { return };
        let text = |m: &Machine| m.outputs.get(name).cloned().flatten();
        let (mine, theirs) = (text(self), text(old));
        let (a, b) = (mine.as_deref().unwrap_or(""), theirs.as_deref().unwrap_or(""));
        let line =
            a.lines().zip(b.lines()).position(|(x, y)| x != y).unwrap_or(a.lines().count().min(b.lines().count()));
        let at = |t: &str| t.lines().nth(line).unwrap_or("").chars().take(120).collect::<String>();
        crate::util::progress::note!(
            "satex: rerun: {name} written otherwise ({} vs {} lines, known {}/{}), from line {}: {} | {}",
            a.lines().count(),
            b.lines().count(),
            mine.is_some(),
            theirs.is_some(),
            line + 1,
            at(a),
            at(b)
        );
    }

    /// Whether the run just spliced the last run's rest or rejoined it. It then keeps a checkpoint
    /// here, where the next edit's run or rerun may meet it, and halts.
    pub(super) fn spliced(&self) -> bool {
        self.checkpoints.on.as_ref().is_some_and(|t| t.spliced.is_some() || t.rejoined.is_some())
    }

    /// The first part of the state that differs from `old`'s. A necessary condition for both runs to
    /// go on alike. Facts are compared by count.
    pub(super) fn differs_from(&self, old: &Machine, lax: bool) -> Option<&'static str> {
        self.differences(old, lax).first().copied()
    }

    /// Every part of the state that differs from `old`'s ([`Machine::differs_from`]).
    fn differences(&self, old: &Machine, lax: bool) -> Vec<&'static str> {
        let since = self.checkpoints.on.as_ref().map_or((0, 0, 0), |t| t.since);
        let (f, g) = (&self.out.facts, &old.out.facts);
        let counts = |f: &crate::analysis::facts::Facts| {
            [f.diagnostics.len(), f.defs.len(), f.expansions.len(), f.occurrences.len(), f.loads.len()]
        };
        [
            // An exact splice carries the names bound otherwise, where the rest reads none ([`Machine::splice`]).
            (!self.env.alike(&old.env, (since.0, since.1), lax), "bindings"),
            (*self.catcodes != *old.catcodes, "catcodes"),
            (self.conds.len() != old.conds.len(), "conditionals"),
            (!Rc::ptr_eq(&self.outputs, &old.outputs) && self.outputs != old.outputs, "files written"),
            (!Rc::ptr_eq(&self.pending, &old.pending) && self.pending != old.pending, "writes held"),
            ((self.mode, self.list) != (old.mode, old.list), "mode"),
            (!lax && self.pages != old.pages, "pages"),
            (!lax && self.natural.peek() != old.natural.peek(), "page so far"),
            // Seeded, this run numbers the last one's vertices alike, however many it made itself.
            (self.out.graph.len() != old.out.graph.len() && !self.out.graph.holds(&old.out.graph), "graph"),
            // In one order: the rest's records name files by number.
            (!self.out.files.iter().map(|f| &f.path).eq(old.out.files.iter().map(|f| &f.path)), "files read"),
            (counts(f) != counts(g), "facts"),
        ]
        .into_iter()
        .filter_map(|(differs, what)| differs.then_some(what))
        .collect()
    }

    /// [`super::Analysis::heat_step`] of a command at `span`.
    pub(super) fn heat_step(&mut self, span: crate::engine::tex::Span) {
        if self.out.hot.is_some() {
            let reading = reading_file_within(&self.input).map(|mouth| (mouth.file, mouth.position().0));
            self.out.heat_step(span, reading);
        }
    }

    /// Whether the run stands between paragraphs on a line past the edit (the line), or has left the
    /// edited file (`None`). Its state may equal the run before the edit's again there.
    fn past_edit(&self, taking: &Taking, mouth: &Mouth) -> Option<Option<u32>> {
        let (path, hi, _) = taking.past.as_ref().filter(|_| taking.apart != Some(self.out.steps))?;
        let edited = |f: crate::engine::tex::FileId| Path::new(&self.out.files[usize::from(f)].path) == path;
        let open = self.input.iter().any(|f| matches!(f, Frame::File { mouth, .. } if edited(mouth.file)));
        let read = taking.edit.is_none() && (0..self.out.files.len()).any(|f| edited(f as crate::engine::tex::FileId));
        let between = self.mode == crate::engine::mode::Modes::VERTICAL
            && self.out.document_depth.is_some_and(|d| usize::from(d) == self.env.group_level());
        let line = self.line_ahead(mouth);
        match open {
            true => (between && edited(mouth.file) && line > *hi).then_some(Some(line)),
            false => (between && read).then_some(None),
        }
    }

    /// Whether a run that only places checkpoints has placed them ([`Checkpoints::plant`]).
    pub(super) fn planted(&self) -> bool {
        self.checkpoints.on.as_ref().is_some_and(|t| {
            t.until.is_some_and(|until| {
                let paged = t.after.is_none_or(|a| a.1 < self.cfg.limits.checkpoints_after_edit);
                self.out.steps >= until || (t.edit.is_none() && t.past.is_none() && paged)
            })
        })
    }

    /// Whether the run has not read the edit's `window` yet: before the file opens, or at a line the
    /// window still holds, or before it. A state there equals the last run's whatever the edit does.
    pub(super) fn before_window(&self, window: Window) -> bool {
        self.checkpoints.on.as_ref().is_some_and(|t| t.edit.is_some())
            || reading_file(&self.input)
                .is_some_and(|(mouth, _)| mouth.file == window.0 && self.line_ahead(mouth) <= window.2)
    }

    /// Lines from the current position to the last edit's line, 0 at or past it. `None` if there is no
    /// edit, or it is in another file.
    fn edit_gap(&self, taking: &Taking, mouth: &Mouth) -> Option<u32> {
        let (path, line) = taking.edit.as_ref()?;
        (Path::new(&self.out.files[usize::from(mouth.file)].path) == path)
            .then(|| line.saturating_sub(self.line_ahead(mouth)))
    }

    /// The line the run reads next: the mouth's, or the one after where the rest of the mouth's line
    /// adds no token ([`Mouth::quiet_line_mark`]).
    fn line_ahead(&self, mouth: &Mouth) -> u32 {
        mouth.quiet_line_mark(&self.catcodes).map_or(mouth.position().0, |m| m.line)
    }
}

/// Keeps `list` within `most` checkpoints and `budget` bytes (0: no bound). Past either, every other
/// one goes and the spacing `every` doubles. Each copy holds what grows along the document (graph,
/// facts, sites), so their bytes are bounded too, not only their number.
fn thin(list: &mut Vec<Checkpoint>, every: &mut u64, most: usize, budget: usize) {
    let over = |list: &[Checkpoint]| budget > 0 && held(list) > budget;
    let kept = |c: &Checkpoint| c.pinned || c.anchor;
    while list.len() > most.max(1) || (over(list) && list.iter().filter(|c| !kept(c)).count() > 1) {
        // Drop every other one. The last, the pinned and the anchors stay. Counted among those that may
        // go, so kept ones never shield their neighbours.
        let len = list.len();
        let mut n = list.iter().filter(|c| !kept(c)).count();
        // The last stays, so no use is left over.
        retain_uses(list, |c| {
            n -= usize::from(!kept(c));
            kept(c) || n % 2 == 0
        });
        *every *= 2;
        if list.len() == len {
            break;
        }
    }
}

/// The steps of the last run from its step `from` to its last state `ahead`: the most a run there can skip.
fn skippable(ahead: &[Checkpoint], from: u64) -> u64 {
    ahead.last().map_or(0, |c| c.at.saturating_sub(from))
}

/// `list` in the order its run took them: placed ones may stand past ones the last run kept
/// ([`Checkpoints::plant`]).
fn in_run_order(list: &mut [Checkpoint]) {
    list.sort_by_key(|c| c.at);
}

/// What copying `list` allocated, and the run for it since, without its anchors (kept whatever they cost).
fn held(list: &[Checkpoint]) -> usize {
    list.iter().filter(|c| !c.anchor).map(|c| c.bytes + c.after).sum()
}

/// The file being read, and whether a lookahead put tokens back above it. Token lists read to their
/// end are skipped: TeX drops them at the next read.
pub(super) fn reading_file(input: &super::Input) -> Option<(&Mouth, bool)> {
    reading_file_after(input, 0)
}

/// How many tokens each open token list has left, and how many inputs are open.
fn lists_at(input: &super::Input) -> (usize, u64) {
    let left = input.iter().map(|f| match f {
        Frame::Tokens { toks, pos, .. } => toks.len() - pos,
        Frame::Returned(toks) => toks.len(),
        _ => 0,
    });
    (input.len(), left.fold(0, |all: u64, n| all.wrapping_mul(31).wrapping_add(n as u64)))
}

/// The file being read under whatever token lists its commands left, with no other input between.
fn reading_file_within(input: &super::Input) -> Option<&Mouth> {
    input.iter().rev().find_map(|frame| match frame {
        Frame::Tokens { .. } | Frame::Returned(_) => None,
        Frame::File { mouth, .. } => Some(Some(&**mouth)),
        _ => Some(None),
    })?
}

/// [`reading_file`], where token lists with at most `tail` tokens left count as a lookahead.
fn reading_file_after(input: &super::Input, tail: usize) -> Option<(&Mouth, bool)> {
    let mut lookahead = false;
    for frame in input.iter().rev() {
        match frame {
            Frame::Tokens { toks, pos, .. } if *pos >= toks.len() => {}
            Frame::Tokens { toks, pos, .. } if toks.len() - pos <= tail => lookahead = true,
            Frame::Returned(toks) if toks.is_empty() => {}
            Frame::Returned(_) => lookahead = true,
            Frame::File { mouth, .. } => return Some((mouth, lookahead)),
            _ => return None,
        }
    }
    None
}

/// The open files' mouths, the innermost last.
fn open_mouths(input: &super::Input) -> impl DoubleEndedIterator<Item = &Rc<Mouth>> {
    input.iter().filter_map(|f| if let Frame::File { mouth, .. } = f { Some(mouth) } else { None })
}

type FileAt<'m> = (&'m str, (u32, u32), &'m [char], &'m [crate::engine::source::Reading]);

/// Each open file of `input` by its path, with its position and the text still to read. By path, not
/// by number: a run numbers its files as it first reads them, so a rerun reading one earlier (a `.toc`
/// from the run before) numbers every later one apart. With how XeTeX reads it: a later edit asks.
fn files_at<'m>(input: &'m super::Input, files: &'m [super::FileInfo]) -> Vec<FileAt<'m>> {
    open_mouths(input)
        .map(|mouth| {
            (
                files.get(usize::from(mouth.file)).map_or("", |f| f.path.as_str()),
                mouth.position(),
                &mouth.source()[mouth.offset().min(mouth.source().len())..],
                &mouth.readings[..],
            )
        })
        .collect()
}

/// Lines `lo..=hi` of a file.
pub(super) type Window = (crate::engine::tex::FileId, u32, u32);

/// The lines of `edit` that differ between the file `new` reads on top and the one `old` read, when
/// every other open file is the same. With `edit` open in neither, its lines `closed` that differ,
/// when every open file is the same.
pub(super) fn edited_lines(
    new: &super::Input,
    old: &super::Input,
    files: &[crate::analysis::machine::FileInfo],
    edit: &Path,
    closed: Option<Window>,
) -> Option<Window> {
    let mouths = |input: &super::Input| open_mouths(input).cloned().collect::<Vec<_>>();
    let (new, old) = (mouths(new), mouths(old));
    let same = |a: &Rc<Mouth>, b: &Rc<Mouth>| {
        a.readings == b.readings && (Rc::ptr_eq(a.source(), b.source()) || a.source() == b.source())
    };
    let edited = |m: &Rc<Mouth>| files.get(usize::from(m.file)).is_some_and(|f| Path::new(&f.path) == edit);
    if !new.iter().chain(&old).any(edited) {
        let alike = new.len() == old.len() && new.iter().zip(&old).all(|(a, b)| a.file == b.file && same(a, b));
        return closed.filter(|_| alike);
    }
    let (top, below) = new.split_last()?;
    let (was, was_below) = old.split_last()?;
    if Path::new(&files.get(usize::from(top.file))?.path) != edit
        || below.len() != was_below.len()
        || top.readings != was.readings
        || !below.iter().zip(was_below).all(|(a, b)| same(a, b))
    {
        return None;
    }
    let lines = |m: &Mouth| m.source().split(|&c| c == '\n').map(<[char]>::to_vec).collect::<Vec<_>>();
    let (now, then) = (lines(top), lines(was));
    if now.len() != then.len() {
        return None;
    }
    let differ: Vec<u32> = (0..now.len()).filter(|&i| now[i] != then[i]).map(|i| i as u32 + 1).collect();
    Some((top.file, *differ.first()?, *differ.last()?))
}

/// How each line of `window` differs between the file `new` reads on top and the one `old` read there
/// ([`super::LineShape`]). `None` unless both read the window's file.
fn line_shapes(new: &super::Input, old: &super::Input, window: Window) -> Option<Vec<super::LineShape>> {
    let top = |input: &super::Input| open_mouths(input).next_back().cloned();
    let (now, then) = (top(new).filter(|m| m.file == window.0)?, top(old).filter(|m| m.file == window.0)?);
    let lines = |m: &Mouth, n: usize| m.source().split(|&c| c == '\n').nth(n).map(<[char]>::to_vec);
    (window.1..=window.2)
        .map(|line| {
            let (now, then) = (lines(&now, line as usize - 1)?, lines(&then, line as usize - 1)?);
            let kept = now.iter().zip(&then).take_while(|(a, b)| a == b).count();
            let most = now.len().min(then.len()) - kept;
            let tail = now.iter().rev().zip(then.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
            let by = now.len() as i64 - then.len() as i64;
            Some(super::LineShape { line, kept: kept as u32, gone: (then.len() - kept - tail) as u32, by })
        })
        .collect()
}

/// Whether `text`, a state written with [`std::fmt::Debug`], holds a place in `window`.
pub(super) fn mentions(text: &str, (file, lo, hi): Window) -> bool {
    let number = |s: &str, key: &str| {
        s.strip_prefix(key).and_then(|s| s.split(|c: char| !c.is_ascii_digit()).next()?.parse::<u32>().ok())
    };
    text.split("Span { ").skip(1).any(|s| {
        let file_at = number(s, "file: ");
        let line = s.find("line: ").and_then(|i| number(&s[i..], "line: "));
        file_at == Some(u32::from(file)) && line.is_some_and(|l| (lo..=hi).contains(&l))
    })
}

/// Whether `\end{document}` is on the line the mouth is about to read.
fn closes_document(mouth: &Mouth) -> bool {
    let source = mouth.source();
    let rest = &source[mouth.offset().min(source.len())..];
    let end = rest.iter().position(|&c| c == '\n').unwrap_or(rest.len());
    const WANTED: [char; 14] = ['\\', 'e', 'n', 'd', '{', 'd', 'o', 'c', 'u', 'm', 'e', 'n', 't', '}'];
    rest[..end].windows(WANTED.len()).any(|w| w == WANTED)
}

/// Whether `\begin{document}` is on the current line or the next one. A lookahead
/// (`\usepackage`'s `\@ifnextchar`) may read past the start of the next line.
fn opens_document(mouth: &Mouth) -> bool {
    let source = mouth.source();
    let line_start = source[..mouth.offset().min(source.len())].iter().rposition(|&c| c == '\n').map_or(0, |i| i + 1);
    // Asked before every command outside the body: the answer per line is kept.
    // The cache holds the text, so no other text can reuse its address.
    /// The text, a line start and whether `\\begin{document}` is near it.
    type Opens = Option<(std::rc::Rc<[char]>, usize, bool)>;
    thread_local! {
        static LAST: std::cell::RefCell<Opens> = const { std::cell::RefCell::new(None) };
    }
    if let Some(opens) = LAST.with_borrow(|last| {
        last.as_ref().filter(|(text, at, _)| std::rc::Rc::ptr_eq(text, source) && *at == line_start).map(|l| l.2)
    }) {
        return opens;
    }
    let rest = &source[line_start..];
    let end = rest.iter().enumerate().filter(|&(_, &c)| c == '\n').nth(1).map_or(rest.len(), |(i, _)| i);
    const WANTED: [char; 16] = ['\\', 'b', 'e', 'g', 'i', 'n', '{', 'd', 'o', 'c', 'u', 'm', 'e', 'n', 't', '}'];
    let opens = rest[..end].windows(WANTED.len()).any(|w| w == WANTED);
    LAST.set(Some((source.clone(), line_start, opens)));
    opens
}

/// Callback for each run of a build that is followed by another run.
pub type BetweenRuns = Box<dyn Fn(&Analysis)>;

/// The checkpoints of a document's last run, and the inputs they depend on.
pub struct Checkpoints<'a> {
    cfg: &'a Config,
    /// The document path and a hash of what the run read before its first line.
    setup: Option<(PathBuf, u64)>,
    list: Vec<Checkpoint<'a>>,
    /// The files the run read or looked for, in order.
    log: Vec<crate::project::overlay::Read>,
    /// The document's text at the last run, compared to find the edited line.
    source: String,
    every: u64,
    /// The spacing asked for, which the body begins with ([`Taking::spacing`]).
    spacing: u64,
    /// The line the last run resumed at, if it resumed.
    pub resumed: Option<(String, u32)>,
    /// The line the build's first run since the edit resumed at: a rerun resumes where the changed build file is read.
    pub entered: Option<(String, u32)>,
    /// The first line after the edit where the last run's state equaled the
    /// run before's, with the steps that run took from there to its end. Or where it went on from
    /// that run's later state, with the steps so skipped.
    pub converged: Option<(String, u32, u64)>,
    /// Steps of the last run.
    steps: u64,
    /// When the last run last read or wrote each slot ([`crate::engine::env::LastUse`]).
    used: Vec<u64>,
    /// The project's other files as the last run read them.
    texts: HashMap<PathBuf, Rc<str>>,
    /// Steps the last run took itself (from its resume point, or all of them), and all its steps.
    pub ran: (u64, u64),
    /// Steps of the last run's that it skipped where it rejoined the run before ([`Machine::rejoin`]).
    pub skipped: u64,
    /// The runs seeded with the vertices of the run before ([`crate::analysis::graph::DependencyGraph::seed`]).
    pub seeded: u32,
    /// Per rerun of the build, how many of the last run's states it kept to meet ([`Machine::rejoin`]).
    pub kept: Vec<usize>,
    /// Steps the last run took through the old text to place its checkpoints ([`Checkpoints::plant`]);
    /// none where they stood already ([`Checkpoints::place_at`]).
    pub placed: u64,
    /// The last run's machine at its end, before concluding.
    end: Option<Rc<Machine<'a>>>,
    /// When the build's first run started. `limits.seconds` counts from here for every run.
    pub build_started: Option<std::time::Instant>,
    /// The package caching of the build's finished runs ([`Analysis::caching`]). Each run starts with
    /// it, so its own time and `limits.seconds` count no caching twice and none not at all.
    pub build_caching: std::time::Duration,
    /// Called after each run of a build that is followed by another run.
    pub between_runs: Option<BetweenRuns>,
    /// A build an earlier process left between two runs, or the files the last build kept: the next
    /// build goes on from it.
    pub pending: Option<super::Unfinished>,
    /// What the next runs hand on early.
    pub hooks: RunHooks,
    /// Set by a server that answers between messages: what a run kept of the one before is dropped by
    /// [`Checkpoints::rest`], after the run's results went out.
    pub defer_drops: bool,
    buried: Option<Prior<'a>>,
    /// Whether the next run keeps this one to meet its state again after the edit. A build's later run
    /// does not: it reads build files this run read otherwise, so the rest of this run, kept, is a
    /// second run in memory.
    pub meet: bool,
    /// The fewest steps of the last run left to skip for which a run looks for a way into it. None in a
    /// process that stays, whose placed states serve later edits too. A run that ends the process has
    /// only its own steps to save (`cache.rejoin_steps`, [`Machine::build`]).
    pub(super) least: u64,
    /// What the last run took of those before.
    passed: Option<Passed<'a>>,
    /// The runs named so ([`Passed::runs`]).
    runs: u32,
    /// The last build run's kept effects, for its rerun ([`super::calls::MemoCarry`]).
    pub(super) memo_carry: Option<Rc<super::calls::MemoCarry>>,
    /// The names of a run made without these states, which the next run numbers alike ([`Machine::analyze_after`]).
    pub(super) names: Option<crate::engine::tex::Interner>,
    /// The last analysis handed out, for the numbers of the next.
    numbered: Option<disk::Numbered>,
    /// The places and rows of the last run's analysis numbered anew.
    pub renumbered: u64,
    /// Whether each run's numbers are compared with the whole analysis numbered anew: a tester's.
    checked: bool,
}

impl<'a> Checkpoints<'a> {
    /// The settings the runs are made under.
    pub fn cfg(&self) -> &'a Config {
        self.cfg
    }

    /// The last build's files put where its runs read them.
    fn placed_files(&self) -> crate::project::overlay::Placed {
        let files = self.pending.iter().flat_map(|(_, build)| &build.files);
        crate::project::overlay::placed(
            crate::project::overlay::set_written,
            files.map(|(at, text)| (at.as_path(), text.clone())),
        )
    }

    /// Whether the next run may go on from something an earlier one kept.
    pub(super) fn kept_any(&self) -> bool {
        !self.list.is_empty() || self.end.is_some() || self.pending.is_some()
    }

    /// Drops all an earlier run kept: the next one starts from nothing.
    pub(super) fn forget(&mut self) {
        (self.setup, self.list, self.log, self.end) = (None, Vec::new(), Vec::new(), None);
        (self.pending, self.memo_carry, self.buried, self.passed) = (None, None, None, None);
        self.meet = true;
    }

    /// Drops what the last run kept of the one before it ([`Checkpoints::defer_drops`]).
    pub fn rest(&mut self) {
        self.buried = None;
    }

    /// The last text was answered by a kept run: nothing ran, so the counts say so.
    pub fn answered(&mut self) {
        (self.resumed, self.placed, self.ran.0) = (None, 0, 0);
    }

    /// Files outside the documents landed (a package bundle). A checkpoint holds while every name its
    /// run looked up resolves as before. The first that resolves otherwise goes, and every later one
    /// with it. What a run read is checked at its resume ([`reread`]). Whether the last run's end holds, too: a
    /// run now would look up the same.
    pub fn outside_changed(&mut self) -> bool {
        self.passed = None;
        let end = self.end.take();
        let _files = self.placed_files();
        // a short run has an end alone
        let Some(mut now) = self.list.first().map(|c| &c.machine).or(end.as_ref()).map(|m| m.resolver.fresh()) else {
            return false;
        };
        let mut holds = |machine: &mut Rc<Machine<'a>>| {
            let (m, trees) = (Rc::make_mut(machine), now.distribution().clone());
            // Its kernel is no lookup of the resolver's, and what a run reads of the trees themselves goes by the roots.
            let kernel = m.out.format.as_ref().map(|f| PathBuf::from(&f.source)).is_none_or(|kernel| {
                let name = kernel.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                trees.tex_file(name).is_none_or(|now| now == kernel)
            });
            let same = kernel && m.out.distribution.roots == trees.roots && m.resolver.renew(&mut now, &m.base);
            m.out.distribution = trees;
            same
        };
        if let Some(kept) = self.list.iter_mut().position(|c| !holds(&mut c.machine)) {
            self.list.truncate(kept);
            return false;
        }
        self.end = end.and_then(|mut end| holds(&mut end).then_some(end));
        self.end.is_some()
    }

    /// Whether the installation is the one the last run found ([`Installation`]). What outlives a process or a
    /// pause asks: an installed package shows in no read. [`Checkpoints::outside_changed`] answers a `false`.
    ///
    /// [`Installation`]: crate::caches::distribution::Installation
    pub fn installation_stands(&self) -> bool {
        let last = self.end.as_deref().or(self.list.last().map(|c| &*c.machine));
        last.is_none_or(|m| m.out.distribution.installation.stands())
    }

    /// A trace of lines (`cfg.trace_lines`), run from the last checkpoint before them under `cfg`,
    /// instead of from the start. `None` where no checkpoint is before them, or none holds for `source`.
    /// `whole`: to the run's end, else only past the lines. No checkpoint knows how many steps a trace would have
    /// numbered before it, so the events carry no number, and a range of steps is not answered.
    pub fn trace_from<'b>(&self, source: &str, cfg: &'b Config, whole: bool) -> Option<Analysis>
    where
        'a: 'b,
    {
        let (first, last) = cfg.trace_lines.filter(|_| cfg.trace_steps.is_none())?;
        let _files = self.placed_files();
        let traced = |m: &Machine<'a>, f| super::record::is_trace_file(cfg.trace_file.as_deref(), &m.out, f);
        // before the lines: the file is open short of them, or not opened yet
        let before = |c: &&Checkpoint<'a>| {
            let open = c.machine.input.iter().find_map(|f| match f {
                Frame::File { mouth, .. } if traced(&c.machine, mouth.file) => Some(mouth.position().0),
                _ => None,
            });
            let opened = (0..c.machine.out.files.len()).any(|f| traced(&c.machine, f as crate::engine::tex::FileId));
            open.map_or(!opened, |line| line < first)
        };
        let c = self.list.iter().rev().find(before)?;
        let at =
            reading_file_after(&c.machine.input, 1).map(|(m, _)| (c.machine.out.short_name(m.file), m.position().0));
        crate::util::progress::note!("satex: trace from the checkpoint at {at:?}");
        let (mut input, mut drive) = (c.machine.input.clone(), c.drive.clone());
        reread(&c.machine.out, &mut input, &mut drive, &self.log[..c.reads], source, &mut HashMap::default(), &[])
            .ok()?;
        let mut m: Machine<'b> = Machine::clone(&c.machine);
        (m.input, m.cfg, m.started) = (input, std::borrow::Cow::Borrowed(cfg), std::time::Instant::now());
        (m.checkpoints.resume, m.traced) = (Some(Box::new(drive)), None);
        crate::engine::source::set_encoding(m.out.plugins.engine.encoding());
        let file = (0..m.out.files.len()).map(|f| f as crate::engine::tex::FileId).find(|&f| traced(&c.machine, f));
        m.checkpoints.stop = file.filter(|_| !whole).map(|f| (f, last, false));
        m.run_guarded();
        m.checkpoints.stop = None;
        let id = m.out.main_file;
        Some(m.conclude(id, source))
    }

    pub fn new(cfg: &'a Config) -> Self {
        Checkpoints {
            cfg,
            setup: None,
            list: Vec::new(),
            log: Vec::new(),
            source: String::new(),
            every: cfg.limits.checkpoint_steps.max(1),
            spacing: cfg.limits.checkpoint_steps.max(1),
            resumed: None,
            entered: None,
            converged: None,
            steps: 0,
            used: Default::default(),
            texts: HashMap::default(),
            ran: (0, 0),
            skipped: 0,
            seeded: 0,
            kept: Vec::new(),
            placed: 0,
            end: None,
            build_started: None,
            build_caching: std::time::Duration::ZERO,
            between_runs: None,
            pending: None,
            hooks: RunHooks::default(),
            defer_drops: false,
            buried: None,
            meet: true,
            least: 0,
            passed: None,
            runs: 0,
            memo_carry: None,
            names: None,
            numbered: None,
            renumbered: 0,
            checked: false,
        }
    }

    /// These, with every run's numbers checked against the whole analysis numbered anew.
    pub fn checked(self) -> Self {
        Checkpoints { checked: true, ..self }
    }

    /// What the last run found of each file it read or looked for, as it found it.
    pub fn reads(&self) -> &[crate::project::overlay::Read] {
        &self.log
    }

    /// The files the last run read or looked for.
    pub fn looked(&self) -> Vec<PathBuf> {
        self.log.iter().map(|r| r.path.clone()).collect()
    }

    /// The bytes copying each kept state took, in run order.
    pub fn copies(&self) -> Vec<usize> {
        self.list.iter().filter(|c| !c.anchor).map(|c| c.bytes).collect()
    }

    /// How many checkpoints the last run kept, and what they hold ([`held`]), without the anchors
    /// (which stay outside the budget).
    pub fn kept(&self) -> (usize, usize) {
        (self.list.iter().filter(|c| !c.anchor).count(), held(&self.list))
    }

    /// Use `steps` instead of `limits.checkpoint_steps` as the initial spacing.
    pub fn every(self, steps: u64) -> Self {
        Checkpoints { every: steps.max(1), spacing: steps.max(1), ..self }
    }

    /// Analyzes `source`, the document at `path`. Resumes from the last checkpoint whose input is
    /// unchanged, else starts from the beginning. The result equals a full run either way.
    pub fn analyze(&mut self, source: &str, path: &Path) -> Analysis {
        self.analyze_at(source, Some(path).filter(|p| *p != Path::new(crate::project::overlay::NO_FILE)))
    }

    /// [`Checkpoints::analyze`] of a text without a file, under a clock of its own: [`Machine::analyze_once`], on from
    /// where the last such text was the same.
    pub fn analyze_text(&mut self, source: &str) -> Analysis {
        self.build_started = None;
        self.analyze_at(source, None)
    }

    fn analyze_at(&mut self, source: &str, path: Option<&Path>) -> Analysis {
        let (_run, _entered) = crate::analysis::budget::Run::start();
        let (setup, found) = self.setup_of(source, path);
        let mut analysis = self.analyze_in(source, path, setup);
        // A run resumed holds the files the project had when its states were kept.
        analysis.plugins.discovery = found;
        analysis
    }

    /// The setup a run of `source` at `path` has ([`setup_key`]), and the project's files it takes.
    fn setup_of(&self, source: &str, path: Option<&Path>) -> ((PathBuf, u64), crate::plugins::Discovery) {
        let at = path.unwrap_or(Path::new(crate::project::overlay::NO_FILE));
        let found = Machine::discovered(self.cfg, &Machine::base_of(path));
        ((at.to_path_buf(), setup_key(self.cfg, source, at, &found)), found)
    }

    /// The last run's end where it is that of a run of `source` now: nothing it read changed (another file opened in
    /// the editor).
    fn standing(&self, source: &str) -> Option<&Rc<Machine<'a>>> {
        let end = self.end.as_ref().filter(|e| !e.out.exhausted && self.source == source)?;
        self.log.iter().all(crate::project::overlay::Read::holds).then_some(end)
    }

    /// Whether a build of `source` at `path` takes no step: the last one's end stands, beside the files it left.
    pub fn stands(&self, source: &str, path: &Path) -> bool {
        let _files = self.placed_files();
        self.end.is_some()
            && self.setup.as_ref() == Some(&self.setup_of(source, Some(path)).0)
            && self.standing(source).is_some()
    }

    /// [`Checkpoints::analyze_at`] in the `setup` the run has ([`setup_key`]).
    fn analyze_in(&mut self, source: &str, path: Option<&Path>, setup: (PathBuf, u64)) -> Analysis {
        let setup = Some(setup);
        // The last run's end depends on what its log saw: forgotten with the log.
        if setup != self.setup {
            (self.list, self.log, self.end) = (Vec::new(), Vec::new(), None);
        }
        self.setup = setup;
        (self.resumed, self.converged, self.placed, self.skipped) = (None, None, 0, 0);
        if self.meet {
            self.entered = None;
        }
        if let Some(end) = self.standing(source) {
            let mut m = (**end).clone();
            let id = m.out.main_file;
            if self.cfg.verbose >= 2 {
                crate::util::progress::note!("satex: nothing the last run read changed ({} files)", self.log.len());
            }
            self.ran = (0, m.out.steps);
            crate::project::overlay::served(&self.log);
            m.out.since = Some(super::Since { run: m.out.run, ..Default::default() });
            return self.concluded(m, id, source);
        }
        // An edit may change which format the commands ask for: a run from a checkpoint would keep the old one.
        let last = self.end.as_ref().map(|m| &m.out).or(self.list.last().map(|c| &c.machine.out));
        if self.source != source && last.is_some_and(|out| !Machine::keeps_format(out, self.cfg, source)) {
            (self.list, self.log, self.end) = (Vec::new(), Vec::new(), None);
        }
        // -vvv: why the last run's end is not this run's, where the text is the same.
        if self.cfg.verbose >= 3 && self.source == source && self.end.is_some() {
            let moved = self.log.iter().find(|r| !r.holds());
            crate::util::progress::note!("satex: the last run's end does not stand: {moved:?}");
        }
        let clock = std::time::Instant::now();
        let log = self.log.clone();
        let change = self.change(source);
        let (mut resumed, mut edit, mut old) = self.resume(source);
        if let Some(change) = change.as_ref().filter(|_| resumed.is_some())
            && self.plant(change, &old, &log)
        {
            let stale = std::mem::take(&mut old);
            (resumed, edit, old) = self.resume(source);
            old.extend(stale);
            in_run_order(&mut old);
        }
        // The states before the edit read the text as it is now, so the build's next run meets them.
        if change.is_some() && self.cfg.cache.rejoin {
            let mut holds = HashMap::default();
            for c in &mut self.list {
                let (mut input, mut drive) = (c.machine.input.clone(), c.drive.clone());
                let read = &self.log[..c.reads];
                if reread(&c.machine.out, &mut input, &mut drive, read, source, &mut holds, &[]).is_ok() {
                    (Rc::make_mut(&mut c.machine).input, c.drive) = (input, drive);
                }
            }
        }
        let resumed_in = clock.elapsed();
        // The first changed line of the document is the best guess for the edit.
        let was = std::mem::replace(&mut self.source, source.to_string());
        let changed = first_changed_line(&was, source);
        let own_log = crate::project::overlay::own_log();
        let (mut m, id) = match resumed {
            Some(resumed) => resumed,
            None => {
                self.log.clear();
                self.passed = None;
                let (m, id) = Machine::begin(source, path, self.cfg);
                // A literate source is read through docstrip's view.
                if m.out.literate.is_some() {
                    drop(own_log);
                    let mut m = m;
                    m.run_guarded();
                    return m.conclude(id, source);
                }
                let mut m = m;
                // A resumed machine holds the build's caching already ([`Checkpoints::resume`]).
                m.out.caching += self.build_caching;
                (m, id)
            }
        };
        m.started = *self.build_started.get_or_insert(m.started);
        // The last run's lists and names keep their numbers here; new ones come after, so both runs
        // number what they make alike, whatever the edit made in between. A name is only ever asked for
        // its meaning (tex.web § 259 `id_lookup`: one never seen and one undefined are the same to TeX),
        // so more names change nothing. After an edit, and in every rerun of a build (`!meet`), its
        // states compare with the last run's where it may rejoin it, and its kept effects of the run
        // before (`limits.call_memo_carry`) mean what they meant. A rerun of the same text meets
        // nothing, and numbers as a run from the start does.
        if self.meet {
            self.goes_on(&mut m, change.as_ref().filter(|c| c.hi.0 == c.hi.1));
        }
        let carry = self.memo_carry.take().filter(|_| !self.meet);
        let like_last = change.is_some() || !self.meet;
        let last = self.end.as_ref().filter(|_| like_last);
        // Names also where the run starts over, as every one of a package alone does: what is known of the last run's
        // names is handed on by their numbers.
        let names = self.names.take();
        let mut names = names.iter().chain(last.map(|end| &end.out.interner));
        if let Some(names) = names.find(|names| names.holds(&m.out.interner)) {
            m.out.interner = names.clone();
        }
        let mut alike = false;
        if let Some(end) = last.filter(|_| self.resumed.is_some()) {
            let lists = m.kp.grown(&end.kp, self.cfg.limits.list_items);
            match lists {
                Some(lists) => m.kp = lists,
                // This run numbers its lists apart from the last run's: it cannot take that
                // run's rest and goes on to the document's end. Said, with the setting to raise.
                None if end.kp.holds(&m.kp) => crate::util::progress::note!(
                    "satex: the last run recorded over half of limits.list_items ({}) list items: this edit's run cannot reuse its rest and runs to the end. Raise limits.list_items to let it",
                    self.cfg.limits.list_items
                ),
                None => {}
            }
            alike = m.out.interner.holds(&end.out.interner) && m.kp.holds(&end.kp);
        }
        // Whether this run numbers the last run's vertices as it did ([`crate::analysis::graph::DependencyGraph::seed`]).
        let mut numbered_alike = false;
        // Else a state of the last run is met only renumbered, which too big a graph refuses.
        let too_big = self.end.as_ref().is_some_and(|e| e.out.graph.len() > self.cfg.cache.rejoin_apart as usize);
        // A build's rerun numbers the last run's vertices as that run did, its own new ones after
        // ([`DependencyGraph::seed`]), so its states compare as they are, whatever else the grown `.aux`
        // made it number first ([`Machine::rejoin`]). Not after a run that looked for a file it then
        // wrote, unless the file took its number at that look (a first `.aux`,
        // [`Machine::number_sought`]): this run finds it where that run did not, and so numbers its
        // files otherwise. No state of that run past the read can be met
        // ([`Machine::probe_convergence`]), so its vertices would stand unmade, in this run's tables
        // and the next one's.
        let read = |end: &Machine| {
            let name = |p: &str| Path::new(p).file_name().map(std::ffi::OsStr::to_os_string);
            let wrote: std::collections::HashSet<_> =
                end.out.facts.written_files.iter().filter_map(|w| name(w)).collect();
            // By the table: a file a package looked for under a name no list holds took none.
            let numbered = |a: &str| {
                let at = end.base().join(a);
                self.cfg.load.is_build_file(&at) || end.out.files.iter().any(|f| Path::new(&f.path) == at)
            };
            !end.out.facts.absent.iter().filter(|a| !numbered(a)).filter_map(|a| name(a)).any(|a| wrote.contains(&a))
        };
        // The most a rejoin can skip lies between the last run's states ahead.
        let worth = old.first().map_or(0, |c| skippable(&old, c.at)) >= self.least;
        // -vv: a rerun that is not seeded says why. Without that, a repeated full pass goes unnoticed.
        if let Some(end) = self.end.as_ref().filter(|_| !self.meet && self.cfg.cache.rejoin && self.cfg.verbose >= 2) {
            if !worth {
                crate::util::progress::note!("satex: rerun not seeded: the last run's states save too few steps");
            } else if !read(end) {
                crate::util::progress::note!(
                    "satex: rerun not seeded: the last run looked for a file it then wrote, which had no number yet"
                );
            }
        }
        if let Some(end) = self.end.as_ref().filter(|e| !self.meet && self.cfg.cache.rejoin && worth && read(e)) {
            let (had, seeded) = (m.out.graph.len(), m.out.graph.seed(&end.out.graph, built(end), None));
            self.seeded += u32::from(seeded.is_ok());
            numbered_alike = seeded.is_ok();
            if self.cfg.verbose >= 2 {
                let (n, all) = (end.out.graph.len(), m.out.graph.len());
                match seeded {
                    Ok(()) => crate::util::progress::note!(
                        "satex: rerun seeded: {had} vertices resumed, {all} with the last run's {n}"
                    ),
                    Err(why) => crate::util::progress::note!(
                        "satex: rerun not seeded: {why} ({had} resumed, the last run's {n})"
                    ),
                }
            }
        }
        if let Some(carry) = carry.filter(|_| alike) {
            m.import_memos(carry);
        }
        let edit = changed.map(|line| (PathBuf::from(&m.out.files[usize::from(id)].path), line)).or(edit);
        // Known exactly when the last run's text of the edited file is.
        let main = PathBuf::from(&m.out.files[usize::from(id)].path);
        let at = |c: &Change| c.path.clone().unwrap_or_else(|| main.clone());
        let edit = change.as_ref().map(|c| (at(c), c.lo)).or(edit);
        let past = change.as_ref().map(|c| (at(c), c.hi.1, self.cfg.limits.checkpoints_after_edit));
        let streamed = change.as_ref().map(|c| (at(c), c.lo, c.hi.1));
        if let (Some(then), Some((path, line))) = (self.hooks.preview.take(), &edit) {
            self.preview(&mut m, id, source, path, *line, then);
        }
        // Not met, the last run's states go before this run, not after it: they stay where a rerun may
        // go on from them ([`Machine::rejoin`]). Nor where no state of the last run can be met: they
        // would only hold its memory.
        if !self.meet && (!self.cfg.cache.rejoin || too_big && !numbered_alike || !worth) {
            if self.cfg.verbose >= 2 && self.cfg.cache.rejoin && !old.is_empty() {
                let why = if worth {
                    "its graph is over cache.rejoin_apart and this run numbers otherwise"
                } else {
                    "too few steps"
                };
                crate::util::progress::note!(
                    "satex: rerun meets no state of the last run: {} dropped, {why}",
                    old.len()
                );
            }
            old.clear();
        }
        // A rerun that goes on from one takes its own kept effects along ([`Machine::rejoin`]).
        if !self.meet {
            old.iter_mut().filter_map(|c| Rc::get_mut(&mut c.machine)).for_each(|m| m.memos = Default::default());
        }
        if !self.meet && self.end.is_some() {
            self.kept.push(old.len());
        }
        let edited = edit.as_ref().map(|(path, _)| path.clone());
        // Stopped for a newer text, this run leaves what the last one kept: the next goes on from that.
        let before = self
            .end
            .clone()
            .filter(|_| self.meet)
            .map(|end| (self.list.iter().chain(&old).cloned().collect(), log.clone(), end, was, self.every));
        // Uses are timed as the run resumed counts them ([`crate::engine::env::LastUse`]).
        let now = m.env.touched.now().max(m.out.steps);
        crate::project::overlay::own_read(true);
        let taking = Taking {
            list: std::mem::take(&mut self.list),
            log: std::mem::take(&mut self.log),
            clock: now,
            edit,
            past,
            prior: Prior {
                // Lines that differ one for one, known with the old text.
                window: change.as_ref().filter(|c| c.hi.0 == c.hi.1).map(|c| (at(c), c.lo, c.hi.0)),
                stale: old,
                passed: self.passed.as_ref().filter(|_| self.meet && self.cfg.cache.rejoin).map(Passed::copy),
                end: self.end.take().filter(|_| self.meet),
                log,
                steps: self.steps,
                used: self.used.clone(),
                held: Default::default(),
                edit: edited,
                runs: Vec::new(),
            },
            provisional: self.hooks.provisional.take().map(|then| (id, Rc::from(source), then)),
            spacing: self.spacing,
            ..Taking::new(&m, self.every, self.least, Rc::from(source))
        };
        m.checkpoints.on = Some(Box::new(taking));
        m.env.touched.track(std::mem::take(&mut self.used), now, m.out.steps);
        m.env.kind_touched.track(Vec::new(), now, m.out.steps);
        let (clock, from) = (std::time::Instant::now(), m.out.steps);
        m.stream(id, source, streamed);
        let skipped = run_on(&mut m);
        m.stream_end();
        let unwanted = m.out.exhausted && crate::analysis::probe::unwanted();
        if unwanted
            && let Some(before) = before
            && let Some(mut taking) = m.checkpoints.on.take()
        {
            (self.list, self.log, self.end, self.source, self.every) =
                (before.0, before.1, Some(before.2), before.3, before.4);
            self.used = taking.prior.used;
            self.hooks.provisional = taking.provisional.take().map(|(.., then)| then);
            self.resumed = None;
            return m.conclude(id, source);
        }
        self.used = m.env.use_times();
        let ran = (clock.elapsed(), m.out.steps - from - skipped);
        self.skipped = skipped;
        let mut laps = crate::util::progress::Laps::new(self.cfg.verbose >= 2, "after the run");
        self.ran = (ran.1, m.out.steps);
        // Reads after the last checkpoint. No resume depends on them, but the build's reruns do.
        let after = crate::project::overlay::log(false);
        if let Some(taking) = m.checkpoints.on.take() {
            let mut taking = *taking;
            if self.cfg.verbose >= 2
                && taking.prior.steps > 0
                && taking.prior.end.is_none()
                && self.cfg.cache.rejoin
                && skipped == 0
            {
                let ([forking, unmet], left) = (taking.unprobed, taking.prior.stale.len());
                crate::util::progress::note!(
                    "satex: rerun not rejoined: line starts unprobed {forking} forking or scanning, {unmet} at no state of the last run, {left} of its states left"
                );
            }
            self.hooks.provisional = taking.provisional.take().map(|(.., then)| then);
            if let Some(end) = taking.skips.last_mut().filter(|_| taking.spliced.is_some()) {
                end.reads.1 = taking.log.len();
            }
            // Of an edit whose lines do not stand one for one nothing is known here.
            let edit = taking.prior.window.clone();
            let known = !taking.skips.is_empty() && (edit.is_some() || !self.meet);
            let (states, last) = (std::mem::take(&mut taking.passed), self.passed.take());
            self.passed = known.then(|| {
                self.runs += 1;
                let (since, parted) = (taking.since, taking.parted);
                let last = last.unwrap_or(Passed { since, parted, ..Passed::default() });
                let (a, b) = (last.since, last.parted);
                Passed {
                    since: (since.0.min(a.0), since.1.min(a.1), since.2.min(a.2)),
                    parted: (parted.0.min(b.0), parted.1.min(b.1), parted.2.min(b.2)),
                    ..last.then(self.runs, states, &taking.skips, edit)
                }
            });
            (self.list, self.log, self.every) = (taking.list, taking.log, taking.every);
            self.converged = taking.converged.or(taking.went_on);
            if self.defer_drops {
                self.buried = Some(std::mem::take(&mut taking.prior));
            }
            m.out.since = None;
            match taking.spliced.take() {
                Some(end) => {
                    m = *end;
                    m.out.since = taking
                        .edited
                        .take()
                        .filter(|_| skipped == 0)
                        .map(|since| super::Since { run: m.out.run, ..since });
                    self.log.extend(taking.tail);
                    self.used = taking.used.take().unwrap_or_default();
                }
                None => self.log.extend(after),
            }
        }
        // Beside the states of its own, within the same bounds.
        let (own_states, own) = self.kept();
        if let Some(passed) = &mut self.passed {
            let limits = &self.cfg.limits;
            let budget = match limits.checkpoint_memory.as_u64() as usize {
                0 => 0,
                all => all.saturating_sub(own).max(1),
            };
            let most = limits.checkpoints.saturating_sub(own_states);
            thin(&mut passed.states, &mut 1, most, budget);
        }
        // What stores this run holds it to the reads of the parts it took from earlier ones too.
        crate::project::overlay::served(&self.log);
        laps.lap("end taken");
        self.steps = m.out.steps;
        // The project's files as this run read them: the next edit is told from them
        // ([`Checkpoints::change`]). Not what the run wrote itself: that changing is the build, which
        // the read log answers.
        self.texts = (0..m.out.files.len() as crate::engine::tex::FileId)
            .filter(|&f| f != id && m.project_file(f))
            .filter_map(|f| {
                let at = PathBuf::from(&m.out.files[usize::from(f)].path);
                let text = crate::project::overlay::peek(&at)?;
                Some((at, Rc::from(text)))
            })
            .collect();
        if self.resumed.is_none() {
            self.ran = (m.out.steps, m.out.steps);
        }
        laps.lap("texts");
        if self.cfg.verbose >= 2 && m.memo_stats[0] > 0 {
            let stats = (super::calls::MEMO_STATS.iter().zip(m.memo_stats)).map(|(what, n)| format!("{n} {what}"));
            crate::util::progress::note!("satex: kept effects: {}", stats.collect::<Vec<_>>().join(", "));
        }
        if self.cfg.verbose >= 2 && m.out.call_memo_carried[0] > 0 {
            let [kept, replayed, steps] = m.out.call_memo_carried;
            crate::util::progress::note!(
                "satex: kept effects of the run before: {kept} handed on, {replayed} replayed for {steps} steps"
            );
        }
        if self.cfg.limits.call_memo_carry > 0 && super::IN_BUILD.get() {
            self.memo_carry = Some(m.export_memos());
        }
        // No end of the document: no later run takes a rest from it.
        self.end = (!unwanted).then(|| Rc::new(m.clone()));
        laps.lap("end kept");
        drop(laps);
        let (clock, verbose) = (std::time::Instant::now(), self.cfg.verbose >= 2);
        let analysis = self.concluded(m, id, source);
        if verbose {
            crate::util::progress::note!(
                "satex: resume {:.2}s, run {:.2}s for {} steps, conclude {:.2}s",
                resumed_in.as_secs_f64(),
                ran.0.as_secs_f64(),
                ran.1,
                clock.elapsed().as_secs_f64()
            );
        }
        analysis
    }

    /// `m` concluded, the run this call returns: the kept end is numbered as it is, so the next run
    /// that takes its rest names it ([`super::Since::run`]).
    fn concluded(&mut self, m: Machine<'a>, id: crate::engine::tex::FileId, source: &str) -> Analysis {
        let mut laps = crate::util::progress::Laps::new(self.cfg.verbose >= 2, "end of run");
        let mut analysis = m.conclude(id, source);
        laps.lap("conclude");
        self.renumbered = disk::compacted(&mut analysis, &mut self.numbered, self.checked);
        if self.cfg.verbose >= 2 {
            crate::util::progress::note!("satex: {} places and rows numbered anew", self.renumbered);
        }
        laps.lap("numbers");
        drop(laps);
        if let Some(end) = self.end.as_mut().and_then(Rc::get_mut) {
            end.out.run = analysis.run;
        }
        analysis
    }

    /// `m` goes on from a state of the last run and numbers the vertices that run made as it did. `change`: lines that
    /// stand one for one for the last text's, so it meets that run's states where a table of its own (a label, a file
    /// written) grew before.
    fn goes_on(&self, m: &mut Machine, change: Option<&Change>) {
        let Some(end) = &self.end else { return };
        let lines = change.filter(|_| self.cfg.cache.rejoin).and_then(|c| {
            let of = |f: &super::FileInfo| c.path.as_deref().is_some_and(|p| Path::new(&f.path) == p);
            let file = match c.path {
                Some(_) => end.out.files.iter().position(of)? as FileId,
                None => end.out.main_file,
            };
            Some((file, c.lo, c.hi.0))
        });
        m.out.graph.goes_on(&end.out.graph, built(end), lines);
    }

    /// What was edited since the last run, when that is one file whose old text is known.
    fn change(&self, source: &str) -> Option<Change> {
        let main = (!self.source.is_empty() && self.source != source)
            .then(|| (None, Rc::from(self.source.as_str()), source.to_string()));
        let others = self.texts.iter().filter_map(|(at, was)| {
            let now = crate::project::overlay::peek(at).unwrap_or_default();
            (now != **was).then(|| (Some(at.clone()), was.clone(), now))
        });
        let mut changed = main.into_iter().chain(others);
        let (path, was, now) = changed.next().filter(|_| changed.next().is_none())?;
        let (a, b): (Vec<&str>, Vec<&str>) = (was.split('\n').collect(), now.split('\n').collect());
        let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let rest = a.len().min(b.len()) - same;
        let tail = a.iter().rev().zip(b.iter().rev()).take(rest).take_while(|(x, y)| x == y).count();
        let lo = same as u32 + 1;
        Some(Change {
            path,
            lo,
            hi: (lo.max((a.len() - tail) as u32), lo.max((b.len() - tail) as u32)),
            was: was.clone(),
        })
    }

    /// Before the run after an edit, where the last run kept no checkpoint around the edit: runs the
    /// text before the edit again from the last checkpoint that holds, to place them. One at the edit's
    /// line, where the run of the new text resumes, then on the first lines past the edit between
    /// paragraphs and past the next page shipped, where that run may meet the last one
    /// (`limits.checkpoint_meet_steps` bounds how far). The same run as the last one, so its states are
    /// that run's: checked by the files it read. `old` are the last run's checkpoints that no longer
    /// hold, `log` what it read.
    fn plant(&mut self, change: &Change, old: &[Checkpoint<'a>], log: &[crate::project::overlay::Read]) -> bool {
        let Some(last) = self.list.last() else { return false };
        // Placing runs the text around the edit twice: it pays only for a long rest.
        if self.steps.saturating_sub(last.machine.out.steps) < self.least {
            return false;
        }
        // The last one that holds stands on the line before the edit's, or on it: no line start lies
        // between for a run of the old text to place one at.
        let out = &last.machine.out;
        let adjacent = reading_file_after(&last.machine.input, 1).is_some_and(|(mouth, _)| {
            let path = Path::new(&out.files[usize::from(mouth.file)].path);
            let edited = change.path.as_deref().map_or(mouth.file == out.main_file, |p| p == path);
            edited && mouth.position().0 + 1 >= change.lo
        });
        // The last run's first checkpoint past the edit that the new run can meet: one between paragraphs
        // ([`Machine::splice`]). One inside a paragraph is passed.
        let meets = old.iter().find(|c| c.machine.mode == crate::engine::mode::Modes::VERTICAL);
        // The last run's own checkpoints surround the edit already.
        if self.cfg.limits.checkpoint_meet_steps == 0
            || (last.pinned || last.toward || adjacent) && meets.is_some_and(|c| c.pinned)
        {
            return false;
        }
        // Nor before the body: no run meets there, and the run to the edit keeps its own states on the way.
        if old.first().is_some_and(|c| c.machine.out.document_depth.is_none()) {
            return false;
        }
        let until = meets.map_or(u64::MAX, |c| c.machine.out.steps);
        let clock = std::time::Instant::now();
        // The edited file as the last run read it, for the files the checkpoint has open (it may hold an
        // older text, alike up to where it stands) and those read later.
        let before = crate::project::overlay::placed(
            crate::project::overlay::set,
            change.path.iter().map(|p| (p.as_path(), change.was.to_string())),
        );
        let (mut input, mut drive) = (last.machine.input.clone(), last.drive.clone());
        let source = if change.path.is_none() { &*change.was } else { self.source.as_str() };
        // What the last run read up to there, and so this one: the resume wrote the edited text's print into its log
        // where the state stands inside the edited file, and a run compared with that was always dropped.
        let known = log[..self.log.len().min(log.len())].to_vec();
        let read = &known[..last.reads.min(known.len())];
        if reread(&last.machine.out, &mut input, &mut drive, read, source, &mut HashMap::default(), &[]).is_err() {
            return false;
        }
        let mut m = Machine::clone(&last.machine);
        // Its states are the last run's, numbered as that run numbers what it makes from here on.
        self.goes_on(&mut m, Some(change));
        if let Some(end) = &self.end {
            if end.out.interner.holds(&m.out.interner) {
                m.out.interner = end.out.interner.clone();
            }
            if let Some(lists) = m.kp.grown(&end.kp, self.cfg.limits.list_items) {
                m.kp = lists;
            }
        }
        let id = m.out.main_file;
        let at = change.path.clone().unwrap_or_else(|| PathBuf::from(&m.out.files[usize::from(id)].path));
        m.input = input;
        m.checkpoints.resume = Some(Box::new(drive));
        m.started = self.build_started.unwrap_or_else(std::time::Instant::now);
        m.out.caching = self.build_caching;
        crate::engine::source::set_encoding(m.out.plugins.engine.encoding());
        let own_log = crate::project::overlay::own_log();
        let from = m.out.steps;
        // The last run went on from states of the run before here: so does this one, up to the edit.
        // What the run before read of the build's files is not this run's.
        crate::project::overlay::own_read(true);
        let fresh = Taking::new(&m, self.every, self.least, Rc::from(source));
        let (prior, since, parted) = match &self.passed {
            Some(passed) => (passed.before(&at, change.lo, source, log), passed.since, passed.parted),
            None => (Prior::default(), fresh.since, fresh.parted),
        };
        m.checkpoints.on = Some(Box::new(Taking {
            log: known,
            prior,
            since,
            parted,
            edit: Some((at.clone(), change.lo)),
            past: Some((at, change.hi.0, self.cfg.limits.checkpoints_after_edit)),
            until: Some(until),
            spacing: self.spacing,
            ..fresh
        }));
        // What it uses tells a run that parts here what it may skip ([`Machine::rejoin`]).
        if self.cfg.cache.rejoin {
            let now = m.env.touched.now();
            m.env.touched.track(Vec::new(), now, m.out.steps);
            m.env.kind_touched.track(Vec::new(), now, m.out.steps);
        }
        let skipped = crate::analysis::probe::outlasting(PLACING, || run_on(&mut m));
        drop((own_log, before));
        let Some(mut taking) = m.checkpoints.on.take() else { return false };
        // The state it stood on, kept again where it went on from it.
        taking.list.retain(|c| skipped == 0 || c.machine.out.steps != from);
        self.placed = m.out.steps - from - skipped;
        if self.cfg.verbose >= 2 {
            crate::util::progress::note!(
                "satex: placed {} checkpoints around the edit in {:.2}s, {} steps",
                taking.list.len(),
                clock.elapsed().as_secs_f64(),
                self.placed
            );
        }
        if taking.list.is_empty() || log.get(..taking.log.len()) != Some(&taking.log[..]) {
            // -vvv: the first read the placing run and the last run do not share.
            if self.cfg.verbose >= 3 {
                let at = taking.log.iter().zip(log).take_while(|(a, b)| a == b).count();
                crate::util::progress::note!(
                    "satex: placed checkpoints dropped, read {at} of {} and {}: {:?} <> {:?}",
                    taking.log.len(),
                    log.len(),
                    taking.log.get(at),
                    log.get(at)
                );
            }
            return false;
        }
        self.log = taking.log;
        self.list.extend(taking.list);
        true
    }

    /// Before any edit: places checkpoints around `line` of `file`, a file the last run read (the
    /// document or one it inputs), as the first edit there would ([`Checkpoints::plant`]). A server
    /// calls it while idle for the line under the editor's caret, so the edit that follows resumes
    /// there and meets the last run past its paragraph. A run of the unchanged text, so its states are
    /// the last run's. `false` where nothing was placed: the last run is not of these texts, the line
    /// already has its checkpoints, or the run was stopped for a message.
    pub fn place_at(&mut self, source: &str, file: &Path, line: u32) -> bool {
        // The files the last run read are checked where they count: per checkpoint as it resumes, and by
        // what the placing run reads.
        if self.end.as_ref().is_none_or(|e| e.out.exhausted) || self.source != source {
            return false;
        }
        let same =
            |a: &Path, b: &Path| a == b || a.canonicalize().is_ok_and(|a| b.canonicalize().is_ok_and(|b| a == b));
        let main = self.setup.as_ref().is_some_and(|(path, _)| same(path, file));
        let part = self.texts.iter().find(|(at, _)| !main && same(at, file)).map(|(at, was)| (at.clone(), was.clone()));
        let (path, was): (Option<PathBuf>, Rc<str>) = match part {
            Some((at, was)) => (Some(at), was),
            None if main => (None, Rc::from(source)),
            None => return false,
        };
        let (_run, _entered) = crate::analysis::budget::Run::start();
        let _files = self.placed_files();
        // The checkpoints an edit on that line would leave standing: found with a text that differs there.
        let mut lines: Vec<&str> = was.split('\n').collect();
        let at = (line as usize).clamp(1, lines.len()) - 1;
        let edited = format!("{}%", lines[at]);
        lines[at] = &edited;
        let edited = lines.join("\n");
        let (log, was_resumed) = (self.log.clone(), self.resumed.take());
        let held = crate::project::overlay::placed(
            crate::project::overlay::set,
            path.iter().map(|p| (p.as_path(), edited.clone())),
        );
        let (resumed, _, mut old) = self.resume(if path.is_none() { &edited } else { source });
        drop(held);
        let change = Change { path, was, lo: at as u32 + 1, hi: (at as u32 + 1, at as u32 + 1) };
        // The time limit is the build's: this run is none of it.
        (self.build_started, self.build_caching) = (None, std::time::Duration::ZERO);
        let before = self.list.len();
        let placed = resumed.is_some() && self.plant(&change, &old, &log);
        if placed {
            // The caret's checkpoints replace the last edit's, as the next edit's would.
            self.list[..before].iter_mut().chain(&mut old).for_each(|c| c.pinned = false);
        }
        self.list.extend(old);
        in_run_order(&mut self.list);
        (self.log, self.resumed) = (log, was_resumed);
        if placed {
            thin(
                &mut self.list,
                &mut self.every,
                self.cfg.limits.checkpoints,
                self.cfg.limits.checkpoint_memory.as_u64() as usize,
            );
        }
        placed
    }

    /// Sets the resumed `m` to hand on the paragraph edited at `path`'s `line` once it reaches the
    /// paragraph's end ([`Machine::hand_preview`]), if that line is in a file the run reads.
    fn preview(
        &self,
        m: &mut Machine<'a>,
        id: crate::engine::tex::FileId,
        source: &str,
        path: &Path,
        line: u32,
        then: Preview,
    ) {
        let Some(file) = m.out.files.iter().position(|f| Path::new(&f.path) == path) else { return };
        let text = match file == usize::from(id) {
            true => source.to_string(),
            false => match crate::project::overlay::peek_bytes(path) {
                Ok(bytes) => crate::project::overlay::decode(path, &bytes).0,
                Err(_) => return,
            },
        };
        let Some((lo, hi)) = paragraph_at(&text, line) else { return };
        // The main file's last paragraph ends with the run: the run's own result is its preview.
        if file == usize::from(id) && text.split('\n').skip(hi as usize).all(|l| l.trim().is_empty()) {
            return;
        }
        m.checkpoints.stop = Some((file as crate::engine::tex::FileId, hi, false));
        let name = m.out.files[file].path.clone();
        m.checkpoints.preview = Some(Box::new(Pending(then, id, Rc::from(source), name, lo, hi)));
    }

    /// The machine of the last valid checkpoint, set up to read the files as they are now, with the
    /// main file's id. Also returns where a file open in a later, invalid checkpoint first changed.
    #[allow(clippy::type_complexity)]
    fn resume(
        &mut self,
        source: &str,
    ) -> (Option<(Machine<'a>, crate::engine::tex::FileId)>, Option<Edit>, Vec<Checkpoint<'a>>) {
        let (mut holds, mut edit, mut old) = (HashMap::default(), None, Vec::new());
        while let Some(checkpoint) = self.list.pop() {
            // The Lua state went on past this point: a run from here would not have its own.
            if !crate::plugins::lua::in_step(&checkpoint.machine) {
                old.push(checkpoint);
                continue;
            }
            // Only the input is reread: the machine is copied once it holds.
            let (mut input, mut drive) = (checkpoint.machine.input.clone(), checkpoint.drive.clone());
            if let Err(changed) = reread(
                &checkpoint.machine.out,
                &mut input,
                &mut drive,
                &self.log[..checkpoint.reads],
                source,
                &mut holds,
                &[],
            ) {
                if self.cfg.verbose >= 2 {
                    let at = reading_file_after(&input, 1).map(|(m, _)| m.position());
                    // where no place is known: which file it read or looked for is no longer what it found
                    let read = (self.log[..checkpoint.reads].iter())
                        .find(|r| changed.is_none() && !r.holds())
                        .map(|r| (&r.path, r.asked));
                    crate::util::progress::note!("satex: checkpoint at {at:?} does not hold: {changed:?} {read:?}");
                }
                // Keep the furthest changed line any invalid checkpoint found.
                edit = edit.into_iter().chain(changed).max_by_key(|(_, line)| *line);
                old.push(checkpoint);
                continue;
            }
            let mut m = Machine::clone(&checkpoint.machine);
            m.env.touched.set_clock(checkpoint.clock, m.out.steps);
            m.input = input;
            // `limits.seconds` bounds the whole build, so a resumed run gets only the time the earlier runs
            // left. The limit only stops a run; it never changes its result.
            m.started = self.build_started.unwrap_or_else(std::time::Instant::now);
            m.out.caching = self.build_caching;
            m.checkpoints.resume = Some(Box::new(drive));
            crate::engine::source::set_encoding(m.out.plugins.engine.encoding());
            if let Some(mouth) = reading_file_within(&m.input) {
                if self.cfg.verbose >= 2 {
                    crate::util::progress::note!("satex: resuming at {:?}, step {}", mouth.position(), m.out.steps);
                }
                let at = mouth.position().0;
                self.resumed = Some((m.out.files[usize::from(mouth.file)].path.clone(), at));
                if self.meet {
                    self.entered = self.resumed.clone();
                }
            }
            self.log.truncate(checkpoint.reads);
            // A file the run goes on inside is read as it is now. Every checkpoint taken once the file is
            // closed holds it; with the old text's entry none would hold for the next run, and an undo would
            // find that nothing changed. A checkpoint dropped above may have asked for the file already.
            for read in self
                .log
                .iter_mut()
                .filter(|r| r.text() && holds.get(&(r.path.clone(), r.asked, r.print)) != Some(&true))
            {
                read.renew();
            }
            let id = m.out.main_file;
            self.list.push(checkpoint);
            old.reverse();
            return (Some((m, id)), edit, old);
        }
        old.reverse();
        (None, edit, old)
    }
}

/// How long a newer key waits for the states around the edit ([`Checkpoints::plant`]). They stand for its run as well:
/// stopped at each key of a burst, they were placed anew at each, and none was ever kept.
const PLACING: std::time::Duration = std::time::Duration::from_millis(500);

/// Runs `m` to its halt. Halted where it rejoined the last run, it goes on from that run's state: the steps so skipped.
fn run_on(m: &mut Machine) -> u64 {
    m.run_guarded();
    let mut skipped = 0;
    while let Some(next) = m.checkpoints.on.as_mut().and_then(|t| t.rejoined.take()) {
        let (mut on, stream) = (m.checkpoints.on.take(), m.checkpoints.stream.take());
        let (next, drive, stretch) = *next;
        *m = next;
        // After the checkpoint kept where it rejoined: what the stretch read counts from there on.
        if let Some(t) = on.as_mut() {
            t.log.extend(crate::project::overlay::log(true));
            t.skips.last_mut().into_iter().for_each(|s| s.reads.1 = t.log.len());
            t.log.extend(stretch);
            // The state gone on from has its own file table.
            t.met_files = 0;
        }
        skipped += on.as_ref().map_or(0, |t| t.skipped);
        (m.checkpoints.on, m.checkpoints.stream, m.checkpoints.resume) = (on, stream, Some(Box::new(drive)));
        m.run_guarded();
    }
    skipped
}

/// Points `input` and every path of `drive` at the current file contents. Succeeds if each file in
/// `log` is unchanged and each open file still starts with what was read of it. Otherwise returns
/// where a file changed, if known. `past`: edited lines the state stands behind, whose text may differ.
fn reread(
    out: &Analysis,
    input: &mut super::Input,
    drive: &mut Drive,
    log: &[crate::project::overlay::Read],
    source: &str,
    holds: &mut HashMap<(PathBuf, crate::project::overlay::Asked, u64), bool>,
    past: &[Window],
) -> Result<(), Option<Edit>> {
    let paths: Vec<PathBuf> = out.files.iter().map(|f| PathBuf::from(&f.path)).collect();
    let main = out.main_file;
    let mut inputs: Vec<(&mut super::Input, bool)> = std::iter::once((input, true)).chain(drive.inputs()).collect();
    let files = |input: &super::Input| open_mouths(input).map(|m| m.file).collect::<Vec<_>>();
    // Files every live path still has open are checked by prefix below. Every other file was read to
    // its end by some path, so it must be unchanged.
    let mut live = inputs.iter().filter(|(_, live)| *live).map(|(i, _)| files(i));
    let mut open = live.next().unwrap_or_default();
    for other in live {
        open.retain(|f| other.contains(f));
    }
    // The main file is not in the log. If no path has it open, it was read to its end.
    if !open.contains(&main) {
        return Err(None);
    }
    // Only files opened once count as open. A file opened again was read to its end before.
    let reads = |path: &PathBuf| log.iter().filter(|r| r.text() && r.path == *path).count();
    let open: Vec<&PathBuf> = open.into_iter().map(|f| &paths[usize::from(f)]).filter(|p| reads(p) <= 1).collect();
    for read in log.iter().filter(|r| !r.text() || !open.contains(&&r.path)) {
        if !*holds.entry((read.path.clone(), read.asked, read.print)).or_insert_with(|| read.holds()) {
            // Changed: the next run takes a checkpoint at the file's start.
            return Err(read.text().then(|| (read.path.clone(), 1)));
        }
    }
    let mut fresh: HashMap<crate::engine::tex::FileId, Option<Mouth>> = HashMap::default();
    for frame in inputs.iter_mut().flat_map(|(i, _)| i.0.iter_mut()) {
        let Frame::File { mouth, .. } = frame else { continue };
        let file = mouth.file;
        let now = fresh.entry(file).or_insert_with(|| {
            let path = &paths[usize::from(file)];
            let text = match file == main {
                true => crate::engine::source::recode_read(source, Some(path)).0.into_owned(),
                // A literate source is read through docstrip's view.
                false if crate::project::literate::Literate::of(path).is_some() => return None,
                false => crate::project::overlay::decode(path, &crate::project::overlay::read_bytes(path).ok()?).0,
            };
            // A file with several alternative texts: which one a path read is its own choice, so it rereads
            // the file from the start.
            (super::texts_of(&text).len() < 2).then(|| Mouth::file(&text, file))
        });
        let now = now.as_ref().ok_or_else(|| Some((paths[usize::from(file)].clone(), 1)))?;
        let read = match past.iter().filter(|w| w.0 == file).map(|w| w.2).max() {
            Some(hi) => mouth.retext_past(now, hi).ok_or(hi),
            None => mouth.retext(now),
        };
        *mouth = Rc::new(read.map_err(|line| Some((paths[usize::from(file)].clone(), line)))?);
    }
    Ok(())
}

/// Whether the build writes a file of the run that ended in `end`.
fn built(end: &Machine) -> impl Fn(FileId) -> bool + use<> {
    let built: Vec<bool> = end.out.files.iter().map(|f| end.out.build_file(Path::new(&f.path))).collect();
    move |f| built.get(usize::from(f)).is_some_and(|b| *b)
}

/// The first line `now` differs from `was` on, `None` when they are the same.
fn first_changed_line(was: &str, now: &str) -> Option<u32> {
    if was.is_empty() || was == now {
        return None;
    }
    let same = was.split('\n').zip(now.split('\n')).take_while(|(a, b)| a == b).count();
    Some(same as u32 + 1)
}

/// A hash of what a run reads before the document's first line, besides the configuration: the
/// project's build files, magic comments, the requested kernel, a `%&` format line, and what the run
/// takes from the files `found` around it. Who serves a kept run puts today's `found` into it.
pub fn setup_key(cfg: &Config, source: &str, path: &Path, found: &crate::plugins::Discovery) -> u64 {
    let base = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| std::env::current_dir().unwrap_or_default(), Path::to_path_buf);
    let mut hasher = std::hash::DefaultHasher::new();
    // Not its folder, which the caller keys: a folder without build files is like any other.
    let project = crate::project::build_files::Project::discover_with(&base, &cfg.l3build);
    // Of the files found: the source of a dumped format, by its name or a build command's, and the databases,
    // searched for each name a document gives.
    let commands = project.files.iter().flat_map(|f| &f.settings).map(|(_, value)| Some(value.as_str()));
    for command in std::iter::once(None).chain(commands) {
        format!("{:?}", crate::plugins::Preload::detect(source, command, &base, found)).hash(&mut hasher);
    }
    found.bibliographies.hash(&mut hasher);
    format!("{:?}", (project.files, project.l3build)).hash(&mut hasher);
    format!("{:?}", crate::plugins::magic::scan_with(source, &cfg.magic)).hash(&mut hasher);
    format!("{:?}", crate::plugins::Kernel::detect_job(source, &base)).hash(&mut hasher);
    format!("{:?}", crate::project::config::Profile::of_name(Some(path))).hash(&mut hasher);
    // What docstrip makes of a `.dtx` hangs on the literate files beside it and the project's batch files.
    if crate::project::literate::Literate::of(path) == Some(crate::project::literate::Literate::Dtx) {
        let project = crate::project::build_files::Project::discover_with(&Machine::base_of(Some(path)), &cfg.l3build);
        for file in crate::project::literate::beside(path).into_iter().chain(project.batches()) {
            (crate::project::overlay::read_to_string(&file).ok(), file).hash(&mut hasher);
        }
    }
    source.lines().next().hash(&mut hasher);
    // whether its `%\satex@configure` raises a limit
    crate::project::trust::trusted(cfg, path).hash(&mut hasher);
    hasher.finish()
}
