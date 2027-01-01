//! Checkpoints: a run saves its state so that the run after an edit resumes where the input is unchanged and
//! still gives the result of a full run. Start at [`Machine::checkpoint_due`].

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

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Checkpoint<'a> {
    machine: Rc<Machine<'a>>,
    drive: Drive,
    reads: usize,
    /// Never dropped when the list thins out.
    pinned: bool,
    /// The next checkpoint on the way to the edit's line replaces it.
    toward: bool,
    /// Every body edit resumes here at the latest. It is copied early, so it is small.
    anchor: bool,
    opens: bool,
    /// The latest stays, and the one taken before the run first looked for a build file.
    within: bool,
    bytes: usize,
    /// Bytes the run copied later because this state still shares them.
    after: usize,
    /// Lets `rejoin` know that a skipped stretch leaves a slot alone.
    used: Option<Rc<Uses>>,
    clock: u64,
    at: u64,
    run: u32,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Uses {
    since: u64,
    all: Vec<(u32, u64)>,
    kind: Vec<(u32, u64)>,
    /// `tested`: slots read only as a side of decided number tests.
    tested: Vec<(u32, u64)>,
    tests: Vec<crate::engine::env::Test>,
}

impl Uses {
    fn then(&self, later: &Uses) -> Uses {
        let merge = |a: &[(u32, u64)], b: &[(u32, u64)]| {
            let mut v: Vec<(u32, u64)> = a.iter().chain(b).copied().collect();
            // two sorted runs, which the stable sort merges
            v.sort();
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

    fn after(of: &[(u32, u64)], slot: u32, at: u64) -> bool {
        of.binary_search_by_key(&slot, |u| u.0).is_ok_and(|i| of[i].1 >= at)
    }

    fn flips(&self, slot: u32, at: u64, value: Option<i64>) -> bool {
        let mut tests = self.tests.iter().filter(|t| t.0 == slot && t.5 >= at);
        Uses::after(&self.tested, slot, at)
            && !value.is_some_and(|v| tests.all(|t| crate::engine::env::test_holds(t, v)))
    }
}

/// Unknown uses make the whole stretch unknown.
fn then_uses(a: Option<Option<Rc<Uses>>>, b: Option<Rc<Uses>>) -> Option<Rc<Uses>> {
    match (a, b) {
        (None, b) => b,
        (Some(Some(a)), Some(b)) => Some(Rc::new(a.then(&b))),
        _ => None,
    }
}

/// A dropped checkpoint's uses pass to the next kept one of its run, or the stretch looks unused.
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

#[derive(Default)]
pub(super) struct Taker<'a> {
    pub(super) on: Option<Box<Taking<'a>>>,
    resume: Option<Box<Drive>>,
    stop: Option<(crate::engine::tex::FileId, u32, bool)>,
    preview: Option<Box<Pending>>,
    pub(super) stream: Option<Box<super::stream::Streaming>>,
}

struct Pending(Preview, crate::engine::tex::FileId, Rc<str>, String, u32, u32);

pub type Preview = Box<dyn FnOnce(Analysis, &str, u32, u32)>;

pub type Lax = Box<dyn FnOnce(Analysis)>;

#[derive(Default)]
pub struct RunHooks {
    pub preview: Option<Preview>,
    pub provisional: Option<Lax>,
}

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
    spacing: u64,
    next: u64,
    last: u64,
    clock: u64,
    copied: usize,
    pinned: bool,
    toward: u32,
    document: bool,
    sought: bool,
    within: u64,
    paged: u64,
    body: bool,
    file: Option<usize>,
    after: Option<(u64, u32)>,
    edit: Option<Edit>,
    past: Option<(PathBuf, u32, u32)>,
    /// The step of the last comparison that differed: a checkpoint kept there would differ alike.
    apart: Option<u64>,
    until: Option<u64>,
    pub(super) prior: Prior<'a>,
    pub(super) since: (u64, usize, u32),
    pub(super) parted: provisional::Parted,
    least: u64,
    converged: Option<(String, u32, u64)>,
    went_on: Option<(String, u32, u64)>,
    spliced: Option<Box<Machine<'a>>>,
    edited: Option<super::Since>,
    rows: [usize; 3],
    tail: Vec<crate::project::overlay::Read>,
    used: Option<Vec<u64>>,
    pub(super) provisional: Option<(crate::engine::tex::FileId, Rc<str>, Lax)>,
    rejoined: Option<Box<(Machine<'a>, Drive, Vec<crate::project::overlay::Read>)>>,
    skipped: u64,
    passed: Vec<Checkpoint<'a>>,
    skips: Vec<Skip>,
    met_files: usize,
    unprobed: [u32; 2],
    source: Rc<str>,
}

impl<'a> Taking<'a> {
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

#[derive(Default)]
pub(super) struct Prior<'a> {
    stale: Vec<Checkpoint<'a>>,
    pub(super) end: Option<Rc<Machine<'a>>>,
    passed: Option<Passed<'a>>,
    log: Vec<crate::project::overlay::Read>,
    steps: u64,
    used: Vec<u64>,
    held: std::cell::RefCell<HashMap<(PathBuf, crate::project::overlay::Asked, u64), bool>>,
    pub(super) edit: Option<PathBuf>,
    pub(super) window: Option<Edited>,
    runs: Vec<(u32, Vec<Edited>)>,
}

/// A run of the last run's text goes on from these states where that run did.
#[derive(Default)]
struct Passed<'a> {
    states: Vec<Checkpoint<'a>>,
    runs: Vec<(u32, Vec<Edited>)>,
    since: (u64, usize, u32),
    parted: provisional::Parted,
}

type Edited = (PathBuf, u32, u32);

struct Skip {
    steps: (u64, u64),
    here: u64,
    reads: (usize, usize),
    numbered_alike: bool,
}

impl<'a> Passed<'a> {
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
        // A stale state would need one more read of an open file, so it could not hold.
        let stale = crate::project::overlay::aside(|| self.states.iter().filter_map(stands).collect());
        Prior { stale, log: log.to_vec(), runs: self.runs.clone(), ..Prior::default() }
    }

    fn edited(&self, run: u32, files: &[super::FileInfo]) -> Option<Vec<Window>> {
        windows(&self.runs, run, files)
    }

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

fn windows(runs: &[(u32, Vec<Edited>)], run: u32, files: &[super::FileInfo]) -> Option<Vec<Window>> {
    let number = |(path, lo, hi): &Edited| {
        let id = files.iter().position(|f| Path::new(&f.path) == path)?;
        Some((id as FileId, *lo, *hi))
    };
    runs.iter().find(|r| r.0 == run).into_iter().flat_map(|r| &r.1).map(number).collect()
}

type Edit = (PathBuf, u32);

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

impl Clone for Taker<'_> {
    fn clone(&self) -> Self {
        Taker::default()
    }
}

impl Prior<'_> {
    /// A line whose file one run numbers apart, or neither opened, is not told.
    pub(super) fn window_in(&self, new: &[super::FileInfo], old: &[super::FileInfo]) -> Option<Window> {
        let (path, lo, hi) = self.window.as_ref()?;
        let id = |files: &[super::FileInfo]| files.iter().position(|f| Path::new(&f.path) == path);
        let id = id(new).filter(|&i| Some(i) == id(old))?;
        Some((id as crate::engine::tex::FileId, *lo, *hi))
    }

    /// An edit the rest has yet to read makes this false.
    pub(super) fn rest_holds(&self, reads: usize) -> bool {
        self.log.get(reads..).unwrap_or_default().iter().all(|r| self.holds(r))
    }

    fn holds(&self, r: &crate::project::overlay::Read) -> bool {
        let key = (r.path.clone(), r.asked, r.print);
        *self.held.borrow_mut().entry(key).or_insert_with(|| r.holds())
    }
}

impl Taker<'_> {
    pub(super) fn watching(&self) -> bool {
        self.stop.is_some()
            || self.on.as_ref().is_some_and(|t| t.until.is_some() || t.spliced.is_some() || t.rejoined.is_some())
    }

    pub(super) fn quiet(&self) -> bool {
        self.stream.is_none() && self.on.as_ref().is_none_or(|t| t.prior.stale.is_empty() || t.converged.is_some())
    }

    pub(super) fn resume(&mut self) -> Option<Drive> {
        self.resume.take().map(|d| *d)
    }
}

impl<'a> Machine<'a> {
    pub(super) fn settle_sites(&mut self) {
        self.expansion_sites.settle();
        self.definition_sites.settle();
        self.call_runs.settle();
        self.out.graph.settle();
    }

    pub(super) fn checkpoint_due(&self) -> bool {
        let Some(taking) = &self.checkpoints.on else { return false };
        let document = self.out.document_depth.is_some();
        // `\document` lets `\@nodocument` go at its end (latex.ltx)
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
        if self.own_files.get(usize::from(mouth.file)) == Some(&1) {
            return false;
        }
        // Only a lookahead can be settled inside a line. It is asked first, since most commands stand there.
        let mark = match lookahead {
            true => None,
            false => match mouth.quiet_line_mark(&self.catcodes) {
                None => return false,
                mark => mark,
            },
        };
        let gap = self.edit_gap(taking, mouth);
        let edit = gap == Some(0);
        let opens = !document && opens_document(mouth);
        let built = !document && self.cfg.cache.rejoin && crate::project::overlay::own_read(false);
        let since = self.out.steps - taking.last;
        let toward = gap.is_some_and(|g| g > 0 && g.saturating_mul(2) <= taking.toward);
        // A lookahead already holds the edited line, so no run could resume here.
        if edit && lookahead && !document {
            return false;
        }
        let level = || {
            self.out.document_depth.is_some_and(|d| usize::from(d) == self.env.group_level()) && !self.env.many_groups()
        };
        let top = || {
            let sooner = if self.pages_passed() > taking.paged { 4 } else { 1 };
            // A run goes on only from a state between paragraphs ([`Machine::state_after`]), so one in a paragraph waits.
            let wait = if self.mode == crate::engine::mode::Modes::VERTICAL { 1 } else { 2 };
            since >= wait * taking.every / self.cfg.limits.checkpoint_body_share.max(1) / sooner && level()
        };
        let shipped = || taking.after.is_some_and(|(pages, _)| self.pages_passed() > pages) && level();
        // A build's rerun meets this run at the body's first line, so it runs only what lies between two reads of a name the build files bind differently.
        let ends = || {
            self.cfg.cache.rejoin
                && taking.document
                && !lookahead
                && self.out.steps > taking.last
                && super::IN_BUILD.get()
                && level()
                && (!taking.body || closes_document(mouth))
        };
        let listed = || {
            taking.document
                && !lookahead
                && self.cfg.cache.rejoin
                && super::IN_BUILD.get()
                && crate::project::overlay::own_read(false)
                && level()
        };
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
        // Resuming from a forking path would number its meanings anew.
        if self.halted || !due || self.env.forking() {
            return false;
        }
        let settled = match lookahead {
            true => opens || body || !document && !built,
            // A resume then holds the whole line (`Mouth::retext`).
            false => mark.is_some_and(|m| !m.ended),
        };
        !self.input.iter().any(|f| matches!(f, Frame::Boundary))
            && settled
            && self.project_file(mouth.file)
            && self.scans.is_empty()
            && self.scan_starts.is_empty()
            && self.cacheable_load.is_none()
            && self.recording_package().is_none()
    }

    fn pages_passed(&self) -> u64 {
        self.pages + self.out.facts.text.fills.len() as u64
    }

    /// Not inside a call begun in the paragraph, whose record holds it.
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

    /// `\begin{document}` sets up and then reads the `.aux`, so a rerun resumes from the last such state, not the
    /// line's start.
    fn within_due(&self, taking: &Taking) -> bool {
        let share = self.cfg.limits.checkpoint_body_share.max(1);
        let since = self.out.steps - taking.last;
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

    pub(super) fn preview_done(&mut self) -> bool {
        let Some((file, hi, seen)) = self.checkpoints.stop else { return false };
        let open = self.input.iter().any(|f| matches!(f, Frame::File { mouth, .. } if mouth.file == file));
        let past = reading_file(&self.input).is_some_and(|(mouth, _)| {
            mouth.file == file && mouth.position().0 > hi && self.mode == crate::engine::mode::Modes::VERTICAL
        });
        self.checkpoints.stop = Some((file, hi, seen || open));
        (seen && !open) || past
    }

    pub(super) fn preview_due(&mut self) -> bool {
        self.checkpoints.preview.is_some() && self.preview_done()
    }

    /// Without what belongs to the run only: its stack base would be measured against another run's.
    /// Its clock is set where it is resumed.
    pub(super) fn kept(&self) -> Self {
        let mut kept = Machine { stack_base: 0, ..self.clone() };
        crate::plugins::lua::run::keep(&mut kept);
        kept
    }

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

    pub(super) fn take_checkpoint(&mut self, drive: Drive) {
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
        let mut used = (self.cfg.cache.rejoin && self.env.touched.on()).then(|| {
            let (tested, tests) = (self.env.tested.since(since, clock), self.env.tested.tests(since));
            let (all, kind) = (self.env.touched.since(since, clock), self.env.kind_touched.since(since, clock));
            Rc::new(Uses { since, all, kind, tested, tests })
        });
        taking.log.extend(crate::project::overlay::log(true));
        let (toward, mut pinned) = (gap.is_some_and(|g| g > 0), gap.is_some() || past.is_some() || spliced);
        if let Some(line) = past {
            let next = |(at, _, left): (PathBuf, u32, u32)| Some((at, line?, left.checked_sub(1).filter(|&l| l > 0)?));
            taking.past = taking.past.take().and_then(next);
        }
        if let Some((_, left)) = taking.after.filter(|&(pages, _)| passed > pages) {
            taking.after = (left > 1).then_some((passed, left - 1));
            pinned = true;
        }
        if gap.is_some() {
            taking.after = Some((passed, self.cfg.limits.checkpoints_after_edit));
        }
        match gap {
            Some(0) => {
                taking.edit = None;
                taking.parted = parting;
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
        let own = crate::project::overlay::own_read(true);
        let built = !document && own && self.cfg.cache.rejoin;
        if let Some(before) = taking.list.last_mut().filter(|c| built || own && c.within) {
            before.anchor = true;
        }
        taking.sought |= own;
        // Of the states inside lines only the latest stays, until a state between lines follows.
        used = then_uses(retain_uses(&mut taking.list, |c| !c.within || c.anchor || c.pinned), used);
        let share = self.cfg.limits.checkpoint_body_share.max(1);
        taking.within = match within {
            true if !past_within => (steps - taking.last).max(1).saturating_add((steps - taking.last) / share + 1),
            _ => 0,
        };
        // A state inside a line is not the document's beginning. That one follows at the line's end.
        let line = reading_file(&self.input)
            .filter(|(_, ahead)| !ahead && document && taking.document && self.cfg.cache.rejoin);
        let ends = line.is_some_and(|(mouth, _)| super::IN_BUILD.get() && (!taking.body || closes_document(mouth)));
        taking.body |= line.is_some();
        if let Some((mouth, _)) = line {
            taking.file = Some(usize::from(mouth.file));
        }
        let anchor = !within && (opens || built || document != taking.document || ends);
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
        // The preamble's states must not make the body's spacing coarser.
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

    /// `false` where that freed little, or each step would drop again what the last one kept.
    pub(super) fn let_go(&mut self) -> bool {
        const WORTH: usize = 8;
        let (limit, before) = (self.cfg.limits.memory.as_u64() as usize, crate::analysis::budget::charged());
        crate::analysis::budget::give_back(|| {
            self.memos = Default::default();
            let Some(taking) = self.checkpoints.on.as_mut() else { return };
            taking.prior.stale.clear();
            let mut left = taking.list.len();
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

    #[inline]
    pub(super) fn probe_convergence(&mut self) {
        if self.checkpoints.on.as_ref().is_some_and(|t| !t.prior.stale.is_empty() && t.converged.is_none()) {
            self.probe_stale();
        }
    }

    /// The first thing inside a line that differs from `old`'s, beside the path that [`Machine::splice`] compares.
    fn inside_apart(&self, old: &Machine) -> Option<&'static str> {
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
        // Booked steps depend on where a run resumed, so they count only near the line's limit.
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
        if taking.prior.end.is_none() && !self.cfg.cache.rejoin {
            if let Some(t) = self.checkpoints.on.as_mut() {
                t.prior.stale.clear();
            }
            return;
        }
        // States meet only where both runs read the same files.
        // The file tables only grow, so only files read since the last match are checked.
        if taking.prior.end.is_none() && self.cfg.cache.rejoin && taking.met_files < self.out.files.len() {
            let ours = &self.out.files[taking.met_files..];
            let meets = |c: &Checkpoint| {
                let theirs = &c.machine.out.files;
                ours.iter().all(|a| theirs.iter().any(|b| a.path == b.path))
            };
            if let Some(t) = self.checkpoints.on.as_mut() {
                let had = !t.prior.stale.is_empty();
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
            if rejoined.is_ok()
                && let Some(taking) = self.checkpoints.on.as_mut().filter(|t| t.least == 0)
            {
                taking.passed.insert(had, old);
            }
            return;
        }
        let (state, clock) = (old, std::time::Instant::now());
        let (reads, at, mut old) = (state.reads, state.clock, state.machine.clone());
        if let Some(page) = self.page_numbered_as_here(&old) {
            *Rc::make_mut(&mut old).natural = Some(page);
        }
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
        if differs.is_some() && self.cfg.cache.rejoin {
            let rejoined = self.rejoin(&state);
            if let Some(t) = self.checkpoints.on.as_mut().filter(|_| rejoined.is_ok()) {
                t.went_on.get_or_insert((path, line, t.skipped));
            }
            if self.cfg.verbose >= 2 {
                crate::util::progress::note!("satex: no later state: {}", rejoined.err().unwrap_or("one gone on from"));
            }
            // A later state of the earlier run tells more than the last run's own end.
            if rejoined.is_err() && self.checkpoints.on.as_ref().is_some_and(|t| t.prior.stale.is_empty()) {
                let next = self.state_after(&state);
                if let Some(taking) = self.checkpoints.on.as_mut() {
                    taking.prior.stale.extend(next);
                }
            }
        }
    }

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

    fn placed_alike(&self, old: &Machine, window: Window) -> Result<(), &'static str> {
        let on_edit = |s: &crate::engine::tex::Span| s.file == window.0 && (window.1..=window.2).contains(&s.line);
        let lasts = |m: &Machine| {
            let spans = [
                m.project_site,
                m.typed_at,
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

    /// Sound because the states are equal and the edited lines are behind.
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
        // Between paragraphs only: an open paragraph would be broken into lines with the edited text.
        if self.mode != crate::engine::mode::Modes::VERTICAL {
            return Err("inside a paragraph");
        }
        self.placed_alike(old, window)?;
        laps.lap("places read last");
        // In the body only: a package load replays against bindings it reads without noting.
        if self.out.document_depth.is_none() {
            return Err("before the document");
        }
        if (&self.diag_seen, &self.diag_raised, self.diag_raised_base, &self.diag_live)
            != (&old.diag_seen, &old.diag_raised, old.diag_raised_base, &old.diag_live)
        {
            return Err("diagnostics raised");
        }
        // Lua reads its state without noting a use of a binding.
        if !crate::plugins::lua::run::alike(self, old) {
            return Err("Lua state");
        }
        // Token and assignment counts differ by the edit, so compare them only with marks taken since or before the edit.
        let parted = self.checkpoints.on.as_ref().map_or((0, 0, 0), |t| t.parted);
        let (mine, theirs) =
            (provisional::comparable_path(self, false, parted), provisional::comparable_path(old, false, parted));
        laps.lap("path");
        if mine != theirs {
            if self.cfg.verbose >= 3 {
                let (a, b): (Vec<char>, Vec<char>) = (mine.chars().collect(), theirs.chars().collect());
                let at = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
                let part = |s: &[char]| s[at.saturating_sub(240)..(at + 240).min(s.len())].iter().collect::<String>();
                crate::util::progress::note!("satex: path state parts at {at}: {} <> {}", part(&a), part(&b));
            }
            return Err("path state");
        }
        // The rest is valid only if it never read or wrote a name that differs. Those names end as this run binds them.
        // Seeded, this run numbers a definition on the edited lines by its order, which may be another's.
        let seeded = self.out.graph.holds(&old.out.graph);
        let delta = self.env.differing_by(&old.env, |a, b| seeded && a.defs != b.defs);
        laps.lap("bindings");
        let prior = self.checkpoints.on.as_ref().map(|t| &t.prior).ok_or("no checkpoints")?;
        if delta.iter().any(|&s| prior.used.get(s as usize).is_some_and(|&used| used >= at)) {
            return Err("bindings the rest reads");
        }
        // A recorded list is named by where it was made, so names agree only if this run began with every list the last one made.
        if !prior.end.as_ref().is_some_and(|end| self.kp.holds(&end.kp) && self.out.interner.holds(&end.out.interner)) {
            return Err("lists or names numbered apart");
        }
        // The logs may differ by the edit's reads, so the rest must not have come that near the log's bound.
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
            rows: (met == [at.expansions.len(), at.occurrences.len(), at.defs.len()])
                .then(|| [0, 1, 2].map(|i| (taking.rows[i], met[i]))),
            lines: line_shapes(&self.input, &old.input, window).unwrap_or_default().into(),
        });
        taking.spliced = Some(end);
        laps.lap("uses, log");
        Ok(())
    }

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

    /// Sound when the states are equal except for names and streams the skipped stretch leaves alone.
    fn rejoin(&mut self, old: &Checkpoint) -> Result<(), &'static str> {
        let taking = self.checkpoints.on.as_ref().ok_or("no checkpoints")?;
        // Numbered apart, the last run's state is compared and gone on from with each vertex renumbered by its site.
        let was = &old.machine.out.graph;
        let shared = self.out.graph.holds(was);
        let apart = !shared && self.out.graph.len() != was.len();
        let of_build = std::cell::OnceCell::new();
        let loose = |f: FileId| of_build.get_or_init(|| built(self))(f);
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
        let ours = (0..taking.prior.stale.len()).filter(|&i| taking.prior.stale[i].run == old.run);
        let (ours, stale): (Vec<usize>, Vec<&Checkpoint>) = ours.map(|i| (i, &taking.prior.stale[i])).unzip();
        let ahead = |i: usize| -> Result<&Uses, &'static str> {
            let u = stale[i].used.as_deref().ok_or("uses not kept")?;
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
        // Renumbering copies the whole old state, so refusals that need no copy come first.
        // Only bindings, the graph and the rows read vertex numbers.
        if apart || shared {
            ahead(0)?;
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
        // No TeX code reads the count of pages broken, only its difference from an earlier count.
        let told = apart || shared;
        if let Some(d) = self.differences(c, false).into_iter().find(|&d| {
            !matches!(d, "pages" | "files written" | "writes held")
                && !(told && matches!(d, "facts" | "graph"))
                && !(d == "bindings" && self.env.alike(&c.env, (taking.since.0, taking.since.1), false))
        }) {
            return Err(d);
        }
        let keys: std::collections::BTreeSet<i64> = self.streams.keys().chain(c.streams.keys()).copied().collect();
        let differ: Vec<i64> = keys.into_iter().filter(|n| self.streams.get(n) != c.streams.get(n)).collect();
        let (uses, writes) = (c.streams_used.get(), c.stream_writes);
        let streams = !differ.is_empty();
        let (since, parted) = (taking.since, taking.parted);
        let named = self.last_named_cs != c.last_named_cs;
        let view = |m: &Machine| {
            let mut p = provisional::comparable_state(m, false, parted);
            if streams {
                p.streams = Rc::default();
            }
            (p.outputs, p.pending) = (Rc::default(), Rc::default());
            // The count assigned since a list was pushed may differ when the stretch behind read a changed label. The values are compared by name.
            for frame in p.input.0.iter_mut() {
                if let Frame::Tokens { at, .. } = frame {
                    at.2 = at.2.min(1 << 63);
                }
            }
            // A pass's bound counts the lines left in its streams, so a stream held differently counts differently.
            if streams {
                p.loop_bounds = p.loop_bounds.iter().map(|(id, b, of)| (id, b.map(|b| b | !0 << 32), of)).collect();
            }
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
            // Only the choices since a call's record count, and the path id only labels texts.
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
        if self.env.logging() != c.env.logging() {
            return Err("read log");
        }
        // A name whose text moved in a build file differs too, or the stretch's records would name the last run's
        // places.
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
        let alone = |t: &Checkpoint, u: &Uses| -> Result<(), &'static str> {
            let t = &t.machine;
            // The stretch goes on from the Lua state compared. The one state went on with this run, so the target needs
            // its runs to give its own again.
            if !crate::plugins::lua::run::alike(self, c) || !(crate::plugins::lua::in_step(t) || t.lua.writable()) {
                return Err("Lua state");
            }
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
            if !(self.kp.holds(&t.kp) || t.kp.holds(&self.kp)) {
                return Err("lists numbered apart");
            }
            Ok(())
        };
        // Each stretch's uses add to those before. Where they do not, what the stretch used is not known.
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
        if !crate::plugins::lua::in_step(&end) {
            crate::plugins::lua::run::part(&mut end);
        }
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
        if t.resolver.unpacked_since(&c.resolver) {
            return Err("files unpacked");
        }
        end.resolver = self.resolver.clone();
        if !end.resolver.ask_too(t.resolver.asked_since(c.resolver.asked())) {
            return Err("a file found elsewhere");
        }
        end.read_by(&self.readers);
        (end.memos, end.memo_codes, end.memo_seen, end.memo_carry) =
            (self.memos.clone(), self.memo_codes.clone(), self.memo_seen.clone(), self.memo_carry.clone());
        (end.started, end.out.caching, end.out.run, end.out.since) =
            (self.started, self.out.caching, self.out.run, self.out.since.clone());
        end.out.timings = self.out.timings.clone();
        let skipped = t.out.steps.saturating_sub(c.out.steps);
        let (was, now) = (old.clock, self.env.touched.now());
        let joined = |mine: Vec<u64>, theirs: &[(u32, u64)]| {
            let theirs = theirs.iter().map(|&(s, at)| (s as usize, at));
            crate::engine::env::LastUse::joined(mine, theirs, was, now)
        };
        let after = now + target.clock.saturating_sub(was);
        end.env.touched.track(joined(self.env.touched.times(), &u.all), after, end.out.steps);
        end.env.kind_touched.track(joined(self.env.kind_touched.times(), &u.kind), after, end.out.steps);
        end.clock_uses.get_mut().join(&self.clock_uses.borrow());
        end.out.labels_tested |= self.out.labels_tested;
        let mut tests = self.env.tested.tests(0);
        tests.extend(u.tests.iter().filter(|t| t.5 >= was).map(|&t| (t.0, t.1, t.2, t.3, t.4, t.5 - was + now)));
        end.env.tested.carry(joined(self.env.tested.times(), &u.tested), tests);
        let (mut input, mut drive) = (t.input.clone(), drive);
        let source = self.checkpoints.on.as_ref().map(|t| t.source.clone()).ok_or("no checkpoints")?;
        // Not a read of the run, whose log takes the stretch's.
        crate::project::overlay::aside(|| {
            reread(&t.out, &mut input, &mut drive, &stretch, &source, &mut HashMap::default(), &edited)
        })
        .map_err(|_| "a file open there changed")?;
        (end.input, drive.mark) = (input, end.out.steps);
        // A vertex only the last run made may stand in the compared states, never in the end.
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
        let passed = taking.prior.stale.drain(..=i);
        if taking.least == 0 {
            taking.skips.push(skip);
            taking.passed.extend(passed);
        }
        (taking.rejoined, taking.skipped) = (Some(Box::new((*end, drive, stretch))), skipped);
        Ok(())
    }

    /// `Err` where the stretch used a site's row this run lacks, or moved or made one although this run has one.
    fn rows_renumbered(
        &self,
        c: &Machine,
        t: &mut Machine,
        loose: impl Fn(FileId) -> bool,
    ) -> Result<(), &'static str> {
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

    pub(super) fn spliced(&self) -> bool {
        self.checkpoints.on.as_ref().is_some_and(|t| t.spliced.is_some() || t.rejoined.is_some())
    }

    /// A necessary condition only. Facts are compared by count.
    pub(super) fn differs_from(&self, old: &Machine, lax: bool) -> Option<&'static str> {
        self.differences(old, lax).first().copied()
    }

    /// The last run's page so far with the list numbers of this run, where the lists hold the same: each run notes a
    /// mark's text anew.
    fn page_numbered_as_here(&self, old: &Machine) -> Option<crate::engine::mode::Natural> {
        let (mine, mut theirs) = ((*self.natural.peek())?, (*old.natural.peek())?);
        let had = theirs;
        for (a, b) in [(mine.para.items, &mut theirs.para.items), (mine.para.vlist, &mut theirs.para.vlist)] {
            if a != *b && a.zip(*b).is_some_and(|(x, y)| self.holds_alike(old, x, y)) {
                *b = a;
            }
        }
        (mine == theirs && theirs != had).then_some(theirs)
    }

    /// Whether two lists of two runs hold the same, and so does what they move out.
    fn holds_alike(&self, old: &Machine, x: u32, y: u32) -> bool {
        use crate::engine::linebreak::Kp;
        let (x, y) = (self.kp_list(x), old.kp_list(y));
        x.len() == y.len()
            && x.iter().zip(&y).all(|pair| match pair {
                (Kp::Mark(a, s), Kp::Mark(b, t)) => a == b && self.kp.texts[*s as usize] == old.kp.texts[*t as usize],
                (Kp::Moved(Some(a)), Kp::Moved(Some(b))) => self.holds_alike(old, *a, *b),
                (a, b) => a == b,
            })
    }

    /// Whether the last run reads marks of a class of which one stands at another column now.
    fn marks_read_moved(&self) -> bool {
        let Some(prior) = self.checkpoints.on.as_ref().map(|t| &t.prior) else { return false };
        let moved = prior.end.as_ref().map(|end| self.kp.marks_moved(&end.kp)).unwrap_or_default();
        let read = |class| {
            let sym = self.out.interner.lookup(&crate::engine::commands::marks_read(class));
            sym.is_some_and(|s| prior.used.get(s.0 as usize).is_some_and(|&used| used > 0))
        };
        !moved.is_empty() && (read(None) || moved.into_iter().any(|c| read(Some(c))))
    }

    fn differences(&self, old: &Machine, lax: bool) -> Vec<&'static str> {
        let since = self.checkpoints.on.as_ref().map_or((0, 0, 0), |t| t.since);
        let (f, g) = (&self.out.facts, &old.out.facts);
        let counts = |f: &crate::analysis::facts::Facts| {
            [f.diagnostics.len(), f.defs.len(), f.expansions.len(), f.occurrences.len(), f.loads.len()]
        };
        [
            (!self.env.alike(&old.env, (since.0, since.1), lax), "bindings"),
            (*self.catcodes != *old.catcodes, "catcodes"),
            (self.conds.len() != old.conds.len(), "conditionals"),
            (!Rc::ptr_eq(&self.outputs, &old.outputs) && self.outputs != old.outputs, "files written"),
            (!Rc::ptr_eq(&self.pending, &old.pending) && self.pending != old.pending, "writes held"),
            ((self.mode, self.list) != (old.mode, old.list), "mode"),
            (!lax && self.pages != old.pages, "pages"),
            (!lax && self.natural.peek() != old.natural.peek(), "page so far"),
            (self.marks_read_moved(), "marks the last run reads"),
            (self.out.graph.len() != old.out.graph.len() && !self.out.graph.holds(&old.out.graph), "graph"),
            (!self.out.files.iter().map(|f| &f.path).eq(old.out.files.iter().map(|f| &f.path)), "files read"),
            (counts(f) != counts(g), "facts"),
        ]
        .into_iter()
        .filter_map(|(differs, what)| differs.then_some(what))
        .collect()
    }

    pub(super) fn heat_step(&mut self, span: crate::engine::tex::Span) {
        if self.out.hot.is_some() {
            let reading = reading_file_within(&self.input).map(|mouth| (mouth.file, mouth.position().0));
            self.out.heat_step(span, reading);
        }
    }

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

    pub(super) fn planted(&self) -> bool {
        self.checkpoints.on.as_ref().is_some_and(|t| {
            t.until.is_some_and(|until| {
                let paged = t.after.is_none_or(|a| a.1 < self.cfg.limits.checkpoints_after_edit);
                self.out.steps >= until || (t.edit.is_none() && t.past.is_none() && paged)
            })
        })
    }

    /// A state before the edit's window equals the last run's whatever the edit does.
    pub(super) fn before_window(&self, window: Window) -> bool {
        self.checkpoints.on.as_ref().is_some_and(|t| t.edit.is_some())
            || reading_file(&self.input)
                .is_some_and(|(mouth, _)| mouth.file == window.0 && self.line_ahead(mouth) <= window.2)
    }

    fn edit_gap(&self, taking: &Taking, mouth: &Mouth) -> Option<u32> {
        let (path, line) = taking.edit.as_ref()?;
        (Path::new(&self.out.files[usize::from(mouth.file)].path) == path)
            .then(|| line.saturating_sub(self.line_ahead(mouth)))
    }

    fn line_ahead(&self, mouth: &Mouth) -> u32 {
        mouth.quiet_line_mark(&self.catcodes).map_or(mouth.position().0, |m| m.line)
    }
}

/// Every copy holds what grows along the document, so their bytes are bounded too.
fn thin(list: &mut Vec<Checkpoint>, every: &mut u64, most: usize, budget: usize) {
    let over = |list: &[Checkpoint]| budget > 0 && held(list) > budget;
    let kept = |c: &Checkpoint| c.pinned || c.anchor;
    while list.len() > most.max(1) || (over(list) && list.iter().filter(|c| !kept(c)).count() > 1) {
        let len = list.len();
        let mut n = list.iter().filter(|c| !kept(c)).count();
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

fn skippable(ahead: &[Checkpoint], from: u64) -> u64 {
    ahead.last().map_or(0, |c| c.at.saturating_sub(from))
}

fn in_run_order(list: &mut [Checkpoint]) {
    list.sort_by_key(|c| c.at);
}

fn held(list: &[Checkpoint]) -> usize {
    list.iter().filter(|c| !c.anchor).map(|c| c.bytes + c.after).sum()
}

pub(super) fn reading_file(input: &super::Input) -> Option<(&Mouth, bool)> {
    reading_file_after(input, 0)
}

fn lists_at(input: &super::Input) -> (usize, u64) {
    let left = input.iter().map(|f| match f {
        Frame::Tokens { toks, pos, .. } => toks.len() - pos,
        Frame::Returned(toks) => toks.len(),
        _ => 0,
    });
    (input.len(), left.fold(0, |all: u64, n| all.wrapping_mul(31).wrapping_add(n as u64)))
}

fn reading_file_within(input: &super::Input) -> Option<&Mouth> {
    input.iter().rev().find_map(|frame| match frame {
        Frame::Tokens { .. } | Frame::Returned(_) => None,
        Frame::File { mouth, .. } => Some(Some(&**mouth)),
        _ => Some(None),
    })?
}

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

fn open_mouths(input: &super::Input) -> impl DoubleEndedIterator<Item = &Rc<Mouth>> {
    input.iter().filter_map(|f| if let Frame::File { mouth, .. } = f { Some(mouth) } else { None })
}

type FileAt<'m> = (&'m str, (u32, u32), &'m [char], &'m [crate::engine::source::Reading]);

/// By path: a run numbers files as it first reads them.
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

pub(super) type Window = (crate::engine::tex::FileId, u32, u32);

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

fn closes_document(mouth: &Mouth) -> bool {
    let source = mouth.source();
    let rest = &source[mouth.offset().min(source.len())..];
    let end = rest.iter().position(|&c| c == '\n').unwrap_or(rest.len());
    const WANTED: [char; 14] = ['\\', 'e', 'n', 'd', '{', 'd', 'o', 'c', 'u', 'm', 'e', 'n', 't', '}'];
    rest[..end].windows(WANTED.len()).any(|w| w == WANTED)
}

fn opens_document(mouth: &Mouth) -> bool {
    let source = mouth.source();
    let line_start = source[..mouth.offset().min(source.len())].iter().rposition(|&c| c == '\n').map_or(0, |i| i + 1);
    // Cached with the text, so no other line can reuse its address.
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

/// What hears a run: its analysis, and what `BetweenRuns::whole` said of it.
type Hear = dyn Fn(&Analysis, bool);

/// Hears of each build run another follows. `whole`: asked before, whether `hear` reads more of it than the rules
/// that need only names, whose answers hold no vertex.
pub struct BetweenRuns {
    pub whole: Box<dyn Fn() -> bool>,
    pub hear: Box<Hear>,
}

impl BetweenRuns {
    pub fn all(hear: impl Fn(&Analysis) + 'static) -> Self {
        BetweenRuns { whole: Box::new(|| true), hear: Box::new(move |analysis, _| hear(analysis)) }
    }
}

pub struct Checkpoints<'a> {
    cfg: &'a Config,
    setup: Option<(PathBuf, u64)>,
    list: Vec<Checkpoint<'a>>,
    log: Vec<crate::project::overlay::Read>,
    source: String,
    every: u64,
    spacing: u64,
    pub resumed: Option<(String, u32)>,
    pub entered: Option<(String, u32)>,
    pub converged: Option<(String, u32, u64)>,
    steps: u64,
    /// What the last run's answer owes to the date.
    clock: super::ClockUse,
    labels_tested: bool,
    used: Vec<u64>,
    texts: HashMap<PathBuf, Rc<str>>,
    pub ran: (u64, u64),
    pub skipped: u64,
    pub seeded: u32,
    pub kept: Vec<usize>,
    pub placed: u64,
    end: Option<Rc<Machine<'a>>>,
    pub build_started: Option<std::time::Instant>,
    pub build_caching: std::time::Duration,
    pub between_runs: Option<BetweenRuns>,
    pub pending: Option<super::Unfinished>,
    pub hooks: RunHooks,
    /// Set by a server: what a run kept of the one before is dropped by `rest`, after its results went out.
    pub defer_drops: bool,
    buried: Option<Prior<'a>>,
    pub meet: bool,
    /// Zero in a process that stays, whose placed states serve later edits too.
    pub(super) least: u64,
    passed: Option<Passed<'a>>,
    runs: u32,
    pub(super) memo_carry: Option<Rc<super::calls::MemoCarry>>,
    pub(super) names: Option<crate::engine::tex::Interner>,
    numbered: Option<disk::Numbered>,
    pub renumbered: u64,
    checked: bool,
}

impl<'a> Checkpoints<'a> {
    pub fn cfg(&self) -> &'a Config {
        self.cfg
    }

    fn placed_files(&self) -> crate::project::overlay::Placed {
        let files = self.pending.iter().flat_map(|(_, build)| &build.files);
        crate::project::overlay::placed(
            crate::project::overlay::set_written,
            files.map(|(at, text)| (at.as_path(), text.clone())),
        )
    }

    pub(super) fn kept_any(&self) -> bool {
        !self.list.is_empty() || self.end.is_some() || self.pending.is_some()
    }

    pub(super) fn forget(&mut self) {
        (self.setup, self.list, self.log, self.end) = (None, Vec::new(), Vec::new(), None);
        (self.pending, self.memo_carry, self.buried, self.passed) = (None, None, None, None);
        self.meet = true;
    }

    pub fn rest(&mut self) {
        self.buried = None;
    }

    pub fn answered(&mut self) {
        (self.resumed, self.placed, self.ran.0) = (None, 0, 0);
    }

    pub fn outside_changed(&mut self) -> bool {
        self.passed = None;
        let end = self.end.take();
        let _files = self.placed_files();
        let Some(mut now) = self.list.first().map(|c| &c.machine).or(end.as_ref()).map(|m| m.resolver.fresh()) else {
            return false;
        };
        let mut holds = |machine: &mut Rc<Machine<'a>>| {
            let (m, trees) = (Rc::make_mut(machine), now.distribution().clone());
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

    pub fn installation_stands(&self) -> bool {
        let last = self.end.as_deref().or(self.list.last().map(|c| &*c.machine));
        last.is_none_or(|m| m.out.distribution.installation.stands())
    }

    pub fn trace_from<'b>(&self, source: &str, cfg: &'b Config, whole: bool) -> Option<Analysis>
    where
        'a: 'b,
    {
        let (first, last) = cfg.trace_lines.filter(|_| cfg.trace_steps.is_none())?;
        let _files = self.placed_files();
        let traced = |m: &Machine<'a>, f| super::record::is_trace_file(cfg.trace_file.as_deref(), &m.out, f);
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
        let mut m = self.machine_at(c, source, cfg, &mut HashMap::default())?;
        let file = (0..m.out.files.len()).map(|f| f as crate::engine::tex::FileId).find(|&f| traced(&c.machine, f));
        m.checkpoints.stop = file.filter(|_| !whole).map(|f| (f, last, false));
        m.run_guarded();
        m.checkpoints.stop = None;
        let id = m.out.main_file;
        Some(m.conclude(id, source))
    }

    fn machine_at<'b>(
        &self,
        c: &Checkpoint<'a>,
        source: &str,
        cfg: &'b Config,
        holds: &mut Holds,
    ) -> Option<Machine<'b>>
    where
        'a: 'b,
    {
        let (mut input, mut drive) = (c.machine.input.clone(), c.drive.clone());
        reread(&c.machine.out, &mut input, &mut drive, &self.log[..c.reads], source, holds, &[]).ok()?;
        let mut m: Machine<'b> = Machine::clone(&c.machine);
        (m.input, m.cfg, m.started) = (input, std::borrow::Cow::Borrowed(cfg), std::time::Instant::now());
        (m.checkpoints.resume, m.traced) = (Some(Box::new(drive)), None);
        crate::engine::source::set_encoding(m.out.plugins.engine.encoding());
        Some(m)
    }

    /// What the last run of `source` would set in the paragraph at `line` of `file`, were that file's text `edited`: run
    /// from the last state before it to the paragraph's end. Nothing of it is kept.
    pub fn paragraph_as(&self, source: &str, file: &Path, edited: &str, line: u32) -> Option<Analysis> {
        let end = self.end.as_ref().filter(|e| !e.out.exhausted && self.source == source)?;
        let (_run, _entered) = crate::analysis::budget::Run::start();
        let (main, _files) = (end.out.main_file, self.placed_files());
        let id = end.out.files.iter().position(|f| same_file(Path::new(&f.path), file))?;
        let id = id as crate::engine::tex::FileId;
        let part = (id != main).then(|| (Path::new(&end.out.files[usize::from(id)].path), edited.to_string()));
        let source = if id == main { edited } else { source };
        let _part = crate::project::overlay::placed(crate::project::overlay::set, part);
        let (_, hi) = paragraph_at(edited, line)?;
        let mut holds = HashMap::default();
        let mut m = self.list.iter().rev().find_map(|c| {
            let mut m = self.machine_at(c, source, self.cfg, &mut holds)?;
            crate::plugins::lua::run::resumes(&mut m).then_some(m)
        })?;
        m.checkpoints.stop = Some((id, hi, false));
        m.run_guarded();
        m.checkpoints.stop = None;
        (!m.out.exhausted).then(|| m.conclude(main, source))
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
            clock: super::ClockUse::default(),
            labels_tested: false,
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

    pub fn checked(self) -> Self {
        Checkpoints { checked: true, ..self }
    }

    pub fn reads(&self) -> &[crate::project::overlay::Read] {
        &self.log
    }

    pub fn looked(&self) -> Vec<PathBuf> {
        self.log.iter().map(|r| r.path.clone()).collect()
    }

    pub fn copies(&self) -> Vec<usize> {
        self.list.iter().filter(|c| !c.anchor).map(|c| c.bytes).collect()
    }

    pub fn kept(&self) -> (usize, usize) {
        (self.list.iter().filter(|c| !c.anchor).count(), held(&self.list))
    }

    pub fn every(self, steps: u64) -> Self {
        Checkpoints { every: steps.max(1), spacing: steps.max(1), ..self }
    }

    pub fn analyze(&mut self, source: &str, path: &Path) -> Analysis {
        self.analyze_at(source, Some(path))
    }

    pub fn analyze_text(&mut self, source: &str) -> Analysis {
        self.build_started = None;
        self.analyze_at(source, None)
    }

    fn analyze_at(&mut self, source: &str, path: Option<&Path>) -> Analysis {
        let (_run, _entered) = crate::analysis::budget::Run::start();
        let (setup, found) = self.setup_of(source, path);
        // A resumed run keeps the date of the run it goes on from.
        if !self.clock.holds(self.cfg) {
            self.drop_states();
        }
        let mut analysis = self.analyze_in(source, path, setup.clone());
        if !analysis.exhausted && !analysis.clock.holds(self.cfg) && self.resumed.is_some() {
            self.drop_states();
            analysis = self.analyze_in(source, path, setup);
        }
        self.clock = analysis.clock.clone();
        // A call served from an earlier run does not test again.
        self.labels_tested |= analysis.labels_tested;
        analysis.labels_tested = self.labels_tested;
        analysis.plugins.discovery = found;
        analysis
    }

    fn drop_states(&mut self) {
        (self.list, self.log, self.end, self.passed) = (Vec::new(), Vec::new(), None, None);
    }

    fn setup_of(&self, source: &str, path: Option<&Path>) -> ((PathBuf, u64), crate::plugins::Discovery) {
        let at = path.unwrap_or(Path::new(crate::project::overlay::NO_FILE));
        let found = Machine::discovered(self.cfg, &Machine::base_of(path));
        ((at.to_path_buf(), setup_key(self.cfg, source, at, &found)), found)
    }

    fn standing(&self, source: &str) -> Option<&Rc<Machine<'a>>> {
        let end = self.end.as_ref().filter(|e| !e.out.exhausted && self.source == source)?;
        self.log.iter().all(crate::project::overlay::Read::holds).then_some(end)
    }

    pub fn stands(&self, source: &str, path: &Path) -> bool {
        let _files = self.placed_files();
        self.end.is_some()
            && self.setup.as_ref() == Some(&self.setup_of(source, Some(path)).0)
            && self.standing(source).is_some()
    }

    fn analyze_in(&mut self, source: &str, path: Option<&Path>, setup: (PathBuf, u64)) -> Analysis {
        let setup = Some(setup);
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
        let last = self.end.as_ref().map(|m| &m.out).or(self.list.last().map(|c| &c.machine.out));
        if self.source != source && last.is_some_and(|out| !Machine::keeps_format(out, self.cfg, source)) {
            (self.list, self.log, self.end) = (Vec::new(), Vec::new(), None);
        }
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
                if m.out.literate.is_some() {
                    drop(own_log);
                    let mut m = m;
                    m.run_guarded();
                    return m.conclude(id, source);
                }
                let mut m = m;
                m.out.caching += self.build_caching;
                (m, id)
            }
        };
        m.started = *self.build_started.get_or_insert(m.started);
        // The last run's lists and names keep their numbers, so both runs number alike whatever the edit did (tex.web § 259).
        if self.meet {
            self.goes_on(&mut m, change.as_ref().filter(|c| c.hi.0 == c.hi.1));
        }
        let carry = self.memo_carry.take().filter(|_| !self.meet);
        let like_last = change.is_some() || !self.meet;
        let last = self.end.as_ref().filter(|_| like_last);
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
                None if end.kp.holds(&m.kp) => crate::util::progress::note!(
                    "satex: the last run recorded over half of limits.list_items ({}) list items: this edit's run cannot reuse its rest and runs to the end. Raise limits.list_items to let it",
                    self.cfg.limits.list_items
                ),
                None => {}
            }
            alike = m.out.interner.holds(&end.out.interner) && m.kp.holds(&end.kp);
        }
        let mut numbered_alike = false;
        let too_big = self.end.as_ref().is_some_and(|e| e.out.graph.len() > self.cfg.cache.rejoin_apart as usize);
        // Do not seed after a run that looked for a file and then wrote it: this run would number its files
        // differently, and seeded vertices would stay unmade.
        let read = |end: &Machine| {
            let name = |p: &str| Path::new(p).file_name().map(std::ffi::OsStr::to_os_string);
            let wrote: std::collections::HashSet<_> =
                end.out.facts.written_files.iter().filter_map(|w| name(w)).collect();
            let numbered = |a: &str| {
                let at = end.base().join(a);
                self.cfg.load.is_build_file(&at) || end.out.files.iter().any(|f| Path::new(&f.path) == at)
            };
            !end.out.facts.absent.iter().filter(|a| !numbered(a)).filter_map(|a| name(a)).any(|a| wrote.contains(&a))
        };
        let worth = old.first().map_or(0, |c| skippable(&old, c.at)) >= self.least;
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
        let main = PathBuf::from(&m.out.files[usize::from(id)].path);
        let at = |c: &Change| c.path.clone().unwrap_or_else(|| main.clone());
        let edit = change.as_ref().map(|c| (at(c), c.lo)).or(edit);
        let past = change.as_ref().map(|c| (at(c), c.hi.1, self.cfg.limits.checkpoints_after_edit));
        let streamed = change.as_ref().map(|c| (at(c), c.lo, c.hi.1));
        if let (Some(then), Some((path, line))) = (self.hooks.preview.take(), &edit) {
            self.preview(&mut m, id, source, path, *line, then);
        }
        // States that cannot be met again are dropped before the run, to free their memory.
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
        if !self.meet {
            old.iter_mut().filter_map(|c| Rc::get_mut(&mut c.machine)).for_each(|m| m.memos = Default::default());
        }
        if !self.meet && self.end.is_some() {
            self.kept.push(old.len());
        }
        let edited = edit.as_ref().map(|(path, _)| path.clone());
        // Stopped for a newer text, this run leaves what the last one kept.
        let before = self
            .end
            .clone()
            .filter(|_| self.meet)
            .map(|end| (self.list.iter().chain(&old).cloned().collect(), log.clone(), end, was, self.every));
        let now = m.env.touched.now().max(m.out.steps);
        crate::project::overlay::own_read(true);
        let taking = Taking {
            list: std::mem::take(&mut self.list),
            log: std::mem::take(&mut self.log),
            clock: now,
            edit,
            past,
            prior: Prior {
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
        crate::project::overlay::served(&self.log);
        laps.lap("end taken");
        self.steps = m.out.steps;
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
        self.end = (!unwanted).then(|| {
            let mut end = m.clone();
            crate::plugins::lua::run::keep(&mut end);
            Rc::new(end)
        });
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

    /// Numbers the vertices of `analysis` as a run from nothing would.
    pub(super) fn number(&mut self, analysis: &mut Analysis) {
        self.renumbered = disk::compacted(analysis, &mut self.numbered, self.checked);
        if self.cfg.verbose >= 2 {
            crate::util::progress::note!("satex: {} places and rows numbered anew", self.renumbered);
        }
    }

    fn concluded(&mut self, m: Machine<'a>, id: crate::engine::tex::FileId, source: &str) -> Analysis {
        let mut laps = crate::util::progress::Laps::new(self.cfg.verbose >= 2, "end of run");
        let mut analysis = m.conclude(id, source);
        laps.lap("conclude");
        // A build numbers only the runs that are read ([`Checkpoints::number`]).
        if !super::IN_BUILD.get() {
            self.number(&mut analysis);
            laps.lap("numbers");
        }
        drop(laps);
        if let Some(end) = self.end.as_mut().and_then(Rc::get_mut) {
            end.out.run = analysis.run;
        }
        analysis
    }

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

    /// Placing runs the old text around the edit again, from the last valid checkpoint.
    fn plant(&mut self, change: &Change, old: &[Checkpoint<'a>], log: &[crate::project::overlay::Read]) -> bool {
        let Some(last) = self.list.last() else { return false };
        if self.steps.saturating_sub(last.machine.out.steps) < self.least {
            return false;
        }
        let out = &last.machine.out;
        let adjacent = reading_file_after(&last.machine.input, 1).is_some_and(|(mouth, _)| {
            let path = Path::new(&out.files[usize::from(mouth.file)].path);
            let edited = change.path.as_deref().map_or(mouth.file == out.main_file, |p| p == path);
            edited && mouth.position().0 + 1 >= change.lo
        });
        let meets = old.iter().find(|c| c.machine.mode == crate::engine::mode::Modes::VERTICAL);
        if self.cfg.limits.checkpoint_meet_steps == 0
            || (last.pinned || last.toward || adjacent) && meets.is_some_and(|c| c.pinned)
        {
            return false;
        }
        if old.first().is_some_and(|c| c.machine.out.document_depth.is_none()) {
            return false;
        }
        let until = meets.map_or(u64::MAX, |c| c.machine.out.steps);
        let clock = std::time::Instant::now();
        let before = crate::project::overlay::placed(
            crate::project::overlay::set,
            change.path.iter().map(|p| (p.as_path(), change.was.to_string())),
        );
        let (mut input, mut drive) = (last.machine.input.clone(), last.drive.clone());
        let source = if change.path.is_none() { &*change.was } else { self.source.as_str() };
        // The resume wrote the edited text's print into this run's log, so a comparison with that always failed.
        let known = log[..self.log.len().min(log.len())].to_vec();
        let read = &known[..last.reads.min(known.len())];
        if reread(&last.machine.out, &mut input, &mut drive, read, source, &mut HashMap::default(), &[]).is_err() {
            return false;
        }
        let mut m = Machine::clone(&last.machine);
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
        if self.cfg.cache.rejoin {
            let now = m.env.touched.now();
            m.env.touched.track(Vec::new(), now, m.out.steps);
            m.env.kind_touched.track(Vec::new(), now, m.out.steps);
        }
        let skipped = crate::analysis::probe::outlasting(PLACING, || run_on(&mut m));
        drop((own_log, before));
        let Some(mut taking) = m.checkpoints.on.take() else { return false };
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

    pub fn place_at(&mut self, source: &str, file: &Path, line: u32) -> bool {
        if self.end.as_ref().is_none_or(|e| e.out.exhausted) || self.source != source {
            return false;
        }
        let main = self.setup.as_ref().is_some_and(|(path, _)| same_file(path, file));
        let part =
            self.texts.iter().find(|(at, _)| !main && same_file(at, file)).map(|(at, was)| (at.clone(), was.clone()));
        let (path, was): (Option<PathBuf>, Rc<str>) = match part {
            Some((at, was)) => (Some(at), was),
            None if main => (None, Rc::from(source)),
            None => return false,
        };
        let (_run, _entered) = crate::analysis::budget::Run::start();
        let _files = self.placed_files();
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
        (self.build_started, self.build_caching) = (None, std::time::Duration::ZERO);
        let before = self.list.len();
        let placed = resumed.is_some() && self.plant(&change, &old, &log);
        if placed {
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
        if file == usize::from(id) && text.split('\n').skip(hi as usize).all(|l| l.trim().is_empty()) {
            return;
        }
        m.checkpoints.stop = Some((file as crate::engine::tex::FileId, hi, false));
        let name = m.out.files[file].path.clone();
        m.checkpoints.preview = Some(Box::new(Pending(then, id, Rc::from(source), name, lo, hi)));
    }

    #[allow(clippy::type_complexity)]
    fn resume(
        &mut self,
        source: &str,
    ) -> (Option<(Machine<'a>, crate::engine::tex::FileId)>, Option<Edit>, Vec<Checkpoint<'a>>) {
        let (mut holds, mut edit, mut old) = (HashMap::default(), None, Vec::new());
        while let Some(checkpoint) = self.list.pop() {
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
                    let read = (self.log[..checkpoint.reads].iter())
                        .find(|r| changed.is_none() && !r.holds())
                        .map(|r| (&r.path, r.asked));
                    crate::util::progress::note!("satex: checkpoint at {at:?} does not hold: {changed:?} {read:?}");
                }
                edit = edit.into_iter().chain(changed).max_by_key(|(_, line)| *line);
                old.push(checkpoint);
                continue;
            }
            let mut m = Machine::clone(&checkpoint.machine);
            if !crate::plugins::lua::run::resumes(&mut m) {
                old.push(checkpoint);
                continue;
            }
            m.env.touched.set_clock(checkpoint.clock, m.out.steps);
            m.input = input;
            // `limits.seconds` bounds the whole build. It only stops a run, never changes its result.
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
            // A file the run goes on inside is read as it is now. With the old text's entry no checkpoint after it closes would hold for the next run.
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

/// How long a newer key waits for the states around the edit: stopping at every key of a burst would keep none.
const PLACING: std::time::Duration = std::time::Duration::from_millis(500);

fn run_on(m: &mut Machine) -> u64 {
    m.run_guarded();
    let mut skipped = 0;
    while let Some(next) = m.checkpoints.on.as_mut().and_then(|t| t.rejoined.take()) {
        let (mut on, stream) = (m.checkpoints.on.take(), m.checkpoints.stream.take());
        let (next, drive, stretch) = *next;
        *m = next;
        if let Some(t) = on.as_mut() {
            t.log.extend(crate::project::overlay::log(true));
            t.skips.last_mut().into_iter().for_each(|s| s.reads.1 = t.log.len());
            t.log.extend(stretch);
            t.met_files = 0;
        }
        skipped += on.as_ref().map_or(0, |t| t.skipped);
        (m.checkpoints.on, m.checkpoints.stream, m.checkpoints.resume) = (on, stream, Some(Box::new(drive)));
        m.run_guarded();
    }
    skipped
}

/// `past`: edited lines the state stands behind, whose text may differ.
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || a.canonicalize().is_ok_and(|a| b.canonicalize().is_ok_and(|b| a == b))
}

type Holds = HashMap<(PathBuf, crate::project::overlay::Asked, u64), bool>;

fn reread(
    out: &Analysis,
    input: &mut super::Input,
    drive: &mut Drive,
    log: &[crate::project::overlay::Read],
    source: &str,
    holds: &mut Holds,
    past: &[Window],
) -> Result<(), Option<Edit>> {
    let paths: Vec<PathBuf> = out.files.iter().map(|f| PathBuf::from(&f.path)).collect();
    let main = out.main_file;
    let mut inputs: Vec<(&mut super::Input, bool)> = std::iter::once((input, true)).chain(drive.inputs()).collect();
    let files = |input: &super::Input| open_mouths(input).map(|m| m.file).collect::<Vec<_>>();
    // Files every live path has open are checked by prefix below. Others were read to their end by some path, so must be unchanged.
    let mut live = inputs.iter().filter(|(_, live)| *live).map(|(i, _)| files(i));
    let mut open = live.next().unwrap_or_default();
    for other in live {
        open.retain(|f| other.contains(f));
    }
    if !open.contains(&main) {
        return Err(None);
    }
    // Only files opened once count as open: one opened again was read to its end before.
    let reads = |path: &PathBuf| log.iter().filter(|r| r.text() && r.path == *path).count();
    let open: Vec<&PathBuf> = open.into_iter().map(|f| &paths[usize::from(f)]).filter(|p| reads(p) <= 1).collect();
    for read in log.iter().filter(|r| !r.text() || !open.contains(&&r.path)) {
        if !*holds.entry((read.path.clone(), read.asked, read.print)).or_insert_with(|| read.holds()) {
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
                false if crate::project::literate::Literate::of(path).is_some() => return None,
                false => crate::project::overlay::decode(path, &crate::project::overlay::read_bytes(path).ok()?).0,
            };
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

fn built(end: &Machine) -> impl Fn(FileId) -> bool + use<> {
    let built = end.out.build_files_read();
    move |f| built.get(usize::from(f)).is_some_and(|b| *b)
}

fn first_changed_line(was: &str, now: &str) -> Option<u32> {
    if was.is_empty() || was == now {
        return None;
    }
    let same = was.split('\n').zip(now.split('\n')).take_while(|(a, b)| a == b).count();
    Some(same as u32 + 1)
}

/// Hashes what the run reads before the document's first line, so a kept run is not served where that differs.
pub fn setup_key(cfg: &Config, source: &str, path: &Path, found: &crate::plugins::Discovery) -> u64 {
    let base = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| std::env::current_dir().unwrap_or_default(), Path::to_path_buf);
    let mut hasher = std::hash::DefaultHasher::new();
    let project = crate::project::build_files::Project::discover_with(&base, &cfg.l3build);
    let commands = project.files.iter().flat_map(|f| &f.settings).map(|(_, value)| Some(value.as_str()));
    for command in std::iter::once(None).chain(commands) {
        format!("{:?}", crate::plugins::Preload::detect(source, command, &base, found)).hash(&mut hasher);
    }
    found.bibliographies.hash(&mut hasher);
    format!("{:?}", (project.files, project.l3build)).hash(&mut hasher);
    format!("{:?}", crate::plugins::magic::scan_with(source, &cfg.magic)).hash(&mut hasher);
    format!("{:?}", crate::plugins::Kernel::detect_job(source, &base)).hash(&mut hasher);
    format!("{:?}", crate::project::config::Profile::of_name(Some(path))).hash(&mut hasher);
    if crate::project::literate::Literate::of(path) == Some(crate::project::literate::Literate::Dtx) {
        let project = crate::project::build_files::Project::discover_with(&Machine::base_of(Some(path)), &cfg.l3build);
        for file in crate::project::literate::beside(path).into_iter().chain(project.batches()) {
            (crate::project::overlay::read_to_string(&file).ok(), file).hash(&mut hasher);
        }
    }
    (source.lines().next(), super::start::chosen_engine().map(crate::project::config::Engine::as_str))
        .hash(&mut hasher);
    crate::project::trust::trusted(cfg, path).hash(&mut hasher);
    hasher.finish()
}
