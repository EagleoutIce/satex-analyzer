//! Undecided choices (SEMANTICS.md § 14).
//!
//! A choice the run cannot decide goes through [`Machine::branch`]. A main-loop command reruns from its start for each
//! combination of arms, so a choice inside a scan is as exact as one in the main loop. Paths wait on a worklist and
//! join where they reach the same place. None is dropped. A branching command is a loop head: its joined state grows to
//! a fixpoint and is widened after `widen_after` passes.

use super::*;
use crate::engine::builtins::CodeTable;
use crate::engine::env::{Fork, PathEnv, Reach};
use crate::engine::exec::codes::shifted_char;
use crate::engine::scan::printed_number;
use crate::engine::value::{Num, Value};
pub use satex_tex::analysis::machine::explore::*;

/// Maximum reruns of one command. Past it, the caller widens the choice, as it does past `limits.choices`.
const RUNS: usize = 64;

/// Paths at one place inside an expansion are kept apart when a join would lose a difference in their [`Tag`]. Running
/// on usually removes it.
const PARTITIONS: usize = 2;

/// A choice the running command met: its number of arms and the arm this run takes.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(super) struct Choice {
    pub(super) span: Span,
    pub(super) by: Sym,
    pub(super) arms: usize,
    pub(super) arm: usize,
    /// Picks one of the meanings or texts a join left. Valid only where the join's sources agree with the path.
    pub(super) joined: bool,
}

/// A path parked between two commands.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Config {
    state: PathState,
    env: PathEnv,
    key: Key,
    tag: Tag,
    /// Whether it reached `\end` or the end of its input.
    ended: bool,
    /// Whether [`Machine::crowd`] already compared it with every other waiting path.
    crowded: bool,
}

/// Where a path stands, used to decide which paths join: its input stack
/// (bottom first, without exhausted levels), its conditionals and its groups.
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
struct Key {
    progress: u64,
    places: Vec<Place>,
    /// Each conditional's limit and opener, and whether it stands for many.
    conds: Vec<((CondLimit, Span), bool)>,
    /// Each group's kind, and whether it stands for many.
    groups: Vec<(GroupKind, bool)>,
    scans: Vec<(usize, bool)>,
}

/// What a join of paths at one place loses: which mode, switches and
/// waiting tokens go together (trace partitioning).
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
struct Tag {
    mode: crate::engine::mode::Modes,
    catcodes: CatcodeTable,
    end_line: EndLineChar,
    after_assignment: Option<Tok>,
    prefixes: crate::analysis::machine::Prefixes,
    streams: Streams,
    after: Vec<Vec<Tok>>,
    /// What each open group's end does (`\setbox1\hbox{` or `\setbox2\vbox{`).
    ends: Vec<Option<crate::engine::mode::GroupEnd>>,
    /// Whether a script and a math operand are awaited.
    awaited: (bool, bool),
    braces: Option<i64>,
}

/// What [`Machine::closing`] counted per macro.
pub(super) type Closing = crate::fixed::HashMap<Sym, (i64, i64)>;

/// The one-of tokens being walked into, innermost last. A run's own: a copy starts with none.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Open(Rc<std::cell::RefCell<Vec<Sym>>>);

impl Clone for Open {
    fn clone(&self) -> Self {
        Open::default()
    }
}

/// What [`Machine::one_of_nested`] finds a token to be.
pub(crate) enum Nested {
    /// No one-of token.
    No,
    /// A one-of token the walk is inside: its texts add nothing new.
    Again,
    /// One-of tokens nested past `limits.meaning_set`: any text of its class.
    Deep,
    Open(Opened),
}

/// A one-of token's texts, open for a walk until dropped.
pub(crate) struct Opened {
    pub(crate) texts: Vec<Rc<[Token]>>,
    open: Open,
}

impl Drop for Opened {
    fn drop(&mut self) {
        self.open.0.borrow_mut().pop();
    }
}

impl Key {
    fn new(state: &PathState, groups: &[(GroupKind, bool, Vec<Tok>)]) -> Key {
        let places = state.input.iter().filter_map(place).collect();
        Key {
            progress: state.source_progress - state.lines_read,
            places,
            conds: state.conds.iter().map(|c| ((c.limit, c.at), c.many)).collect(),
            groups: groups.iter().map(|g| (g.0, g.1)).collect(),
            scans: state.scans.iter().map(Accum::shape).collect(),
        }
    }
}

impl Tag {
    fn new(
        state: &PathState,
        groups: Vec<(GroupKind, bool, Vec<Tok>)>,
        ends: Vec<Option<crate::engine::mode::GroupEnd>>,
    ) -> Tag {
        Tag {
            mode: state.mode,
            catcodes: state.catcodes.clone(),
            end_line: state.end_line,
            after_assignment: state.after_assignment.map(|t| t.tok),
            prefixes: state.prefixes,
            streams: state.streams.clone(),
            after: groups.into_iter().map(|g| g.2).collect(),
            ends,
            awaited: (state.script_pending.is_some(), state.math_operand.is_some()),
            braces: state.cell_braces(),
        }
    }
}

impl Config {
    fn new(state: PathState, env: PathEnv, ended: bool) -> Config {
        let groups = env.groups();
        let (key, tag) = (Key::new(&state, &groups), Tag::new(&state, groups, env.ends()));
        Config { state, env, key, tag, ended, crowded: false }
    }

    fn clone_config(&self) -> Config {
        Config::new(self.state.clone(), self.env.clone(), self.ended)
    }
}

/// What a join added to the state it grew from: names, and other parts of the state.
#[derive(Default)]
struct Growth {
    slots: Vec<Sym>,
    parts: Vec<&'static str>,
}

impl Growth {
    fn any(&self) -> bool {
        !self.slots.is_empty() || !self.parts.is_empty()
    }
}

/// A command that branched, with the join of every state a path started it in.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Head {
    span: Span,
    progress: u64,
    config: Config,
    /// Passes joined here ([`Machine::loop_head`]'s `pass`). A path that only arrives is no pass.
    passes: u32,
    /// Every path joined, passes or not.
    arrivals: u32,
    /// The bound the last pass here started with ([`Machine::pass_bound`]).
    bound: u64,
}

/// Where a loop was entered: the input levels, conditionals and groups at entry.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Loop {
    id: LoopId,
    depth: (usize, usize, usize),
    /// The deepest pass a path made along itself ([`crate::analysis::machine::PassOf`]).
    passes: u32,
    /// Arrivals called again from the entry's own text, on any path.
    arrivals: u32,
    /// Number of output routines fired when last met ([`Machine::pages`]).
    pages: u64,
    /// [`crate::engine::env::Env::assignments`] at the entry.
    recent: u64,
    /// The input levels below the loop body, by identity and by place. A pass
    /// reaches its next call without consuming any of them.
    levels: Vec<Level>,
    places: Vec<Place>,
    /// The top input level at entry and its place, where the entry command was read.
    top: Option<(Level, Place)>,
    /// The join of the states the passes started in.
    joined: Config,
    /// The bindings the first pass started with. A summary widens against
    /// these, since the join already contains the last pass.
    entry: PathEnv,
    /// After the summary, the body ran once more from the widened state. Writes
    /// to names the widening made unknown (`\csname a\the\n`) are only found by running it.
    rerun: bool,
    /// The assignment count at the summary. Later writes on the path after the
    /// summary come after every pass ([`Machine::end_covered`]).
    summed: u64,
    /// How much the drive's text scan had produced at entry.
    made: Option<usize>,
}

/// A loop whose passes are followed one by one ([`Machine::paths_met`]).
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Followed {
    /// How often all paths were one again after the loop was met, or its choice was refused.
    meets: u32,
    /// The size of [`super::Scratch::numbers`] at the last of them.
    numbers: usize,
    /// The least text left to read at one of them ([`text_left`]).
    least: Option<Vec<usize>>,
    /// A round left the state it began in, but for unknown text: later rounds count as passes.
    idle: bool,
    /// Its choice got `limits.site_forks` afresh, once, for the summary ([`Machine::forks_to_summarize`]).
    renewed: bool,
    round: Option<Round>,
}

/// Where a round of a [`Followed`] loop began.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Round {
    places: Vec<Place>,
    /// The depth in conditionals and groups.
    nest: (usize, usize),
    /// [`crate::engine::env::Env::assignments`] then.
    at: u64,
    /// The state no slot holds: categories, `\endlinechar`, streams and the list being built.
    catcodes: crate::engine::tex::CatcodeTable,
    end_line: crate::engine::tex::EndLineChar,
    streams: Streams,
    /// The list being built: `\lastbox` and `\unskip` take from its end, and no slot tells.
    natural: Option<crate::engine::mode::Natural>,
    /// What the round before wrote, sorted by name.
    written: Option<Vec<(Sym, Option<crate::engine::env::Binding>)>>,
}

/// One input level, by identity. A bare address is no identity: freed addresses are reused.
/// The list is held, so its address stays unique.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
enum Level {
    Tokens(#[serde(with = "crate::fixed::shared")] Rc<[Token]>),
    Returned(Vec<Token>),
    File(u32),
    Pseudo(#[serde(with = "crate::fixed::shared")] Rc<[char]>),
    Boundary,
}

impl PartialEq for Level {
    fn eq(&self, other: &Level) -> bool {
        match (self, other) {
            (Level::Tokens(a), Level::Tokens(b)) => Rc::ptr_eq(a, b),
            (Level::Returned(a), Level::Returned(b)) => a == b,
            (Level::File(a), Level::File(b)) => a == b,
            (Level::Pseudo(a), Level::Pseudo(b)) => Rc::ptr_eq(a, b),
            (Level::Boundary, Level::Boundary) => true,
            _ => false,
        }
    }
}

impl Level {
    /// The same list, or one with the same text.
    fn same_text(&self, other: &Level) -> bool {
        match (self, other) {
            (Level::Tokens(a), Level::Tokens(b)) => Rc::ptr_eq(a, b) || a[..] == b[..],
            _ => self == other,
        }
    }
}

fn level(frame: &Frame) -> Option<Level> {
    Some(match place(frame)? {
        Place::Tokens(t, _) => Level::Tokens(t),
        Place::Returned(t) => Level::Returned(t),
        Place::File(f, ..) => Level::File(u32::from(f)),
        Place::Pseudo(_, text, _) => Level::Pseudo(text),
        Place::Boundary => Level::Boundary,
    })
}

/// The paths of one [`Machine::drive`].
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Paths {
    /// Where the paths split. Their bindings are stored as changes relative to it.
    fork: Option<Fork>,
    parked: Vec<Config>,
    /// Paths that finished the drive's command, waiting for the others.
    done: Vec<Config>,
    heads: std::collections::VecDeque<Head>,
    /// Number of waiting paths after the last [`Machine::crowd`] that could not join them all.
    crowded: usize,
    /// Loop entries by an identity that ignores content, with their pass counts.
    /// Kept across rewinds and when their heads are retired.
    loops: std::collections::VecDeque<Loop>,
    /// Loops summarized in this drive. A path that meets one again stops there.
    stopped: std::collections::VecDeque<Loop>,
    /// Recursions widened past `recursion_depth`, each with the join of every
    /// path cut there. A path that adds nothing to the join stops.
    cut: Vec<(Span, Config)>,
    /// Whether this is the drive of the whole run, where join points and dropped paths apply.
    top: bool,
    /// Paths at a join point ([`Machine::join_arrived`]), waiting for the rest.
    arrived: Vec<Config>,
    /// Whether one of them waits at the end of an output routine.
    at_output: bool,
    /// Paths dropped for a certain error (`analysis.assume_compiles`) with their place. If no other path compiles, they
    /// continue ([`Machine::settle`]).
    shelved: Vec<Shelved>,
    /// Whether a path continued with a certain error because no other path compiled.
    failed: bool,
    /// Paths that ran `\end`, in their final state. The run ends in their state
    /// rather than in that of a path that ran off the end of its input.
    job_ends: Vec<Config>,
    /// Paths that ran off the end of their input, in their final state.
    input_ends: Vec<Config>,
}

impl Paths {
    /// The paths waiting for the running one.
    fn waiting(&self) -> impl Iterator<Item = &Config> {
        self.parked.iter().chain(&self.arrived).chain(&self.done)
    }
}

/// A dropped path with its error and place, and the diagnostic counts its
/// command made (rolled back when dropped, restored if it continues).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Shelved {
    config: Config,
    error: String,
    at: Span,
    counts: Counts,
    /// The rows of the diagnostics its run raised ([`Machine::retract`]), removed if it stays dropped.
    rows: Vec<usize>,
}

/// Diagnostic counts, as (counter, how many).
type Counts = Vec<(usize, u32)>;

/// The paths one command left.
enum Next {
    /// One path, still running.
    One,
    /// One path, which has ended.
    Ended,
    /// Several paths, all parked.
    Many(Vec<Config>),
    /// No path: every arm was impossible, or a loop head already covers the state.
    None,
}

/// The state of a [`Machine::drive`] outside the machine: the enclosing
/// command's state and the paths. Saved in checkpoints.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Drive {
    outer: (Vec<Choice>, Vec<Choice>, usize, bool),
    outer_unit: (Unit, bool),
    nested: bool,
    paths: Paths,
    keep_errors: bool,
    pub(super) mark: u64,
    commands: u64,
}

impl Drive {
    /// Every input stack of its paths, and whether a path may still run (not a state kept for joins).
    /// A resumed run points each at the current file contents.
    pub(super) fn inputs(&mut self) -> impl Iterator<Item = (&mut super::Input, bool)> {
        let p = &mut self.paths;
        let live = (p.parked.iter_mut().chain(&mut p.done).chain(&mut p.arrived))
            .chain(p.job_ends.iter_mut().chain(&mut p.input_ends))
            .chain(p.shelved.iter_mut().map(|s| &mut s.config))
            .map(|c| (c, true));
        let kept = (p.heads.iter_mut().map(|h| &mut h.config))
            .chain(p.loops.iter_mut().chain(&mut p.stopped).map(|l| &mut l.joined))
            .chain(p.cut.iter_mut().map(|c| &mut c.1))
            .map(|c| (c, false));
        live.chain(kept).map(|(c, live)| (&mut c.state.input, live))
    }
}

impl Machine<'_> {
    /// Whether the next choice is one a rerun repeats.
    pub(crate) fn replaying(&self) -> bool {
        self.script.len() > self.choices.len()
    }

    /// The arm to take at an undecided choice. Every one of `arms` is taken,
    /// each on its own path, by rerunning the command. `None` when the command
    /// may not make more choices, and the caller must handle it another way.
    pub(crate) fn branch(&mut self, by: Sym, arms: usize, span: Span) -> Option<usize> {
        self.branch_at(by, arms, span, false)
    }

    /// [`Machine::branch`] where no one-path summary is sound: a hot site
    /// does not refuse it ([`Machine::branch_at`]).
    pub(crate) fn branch_needed(&mut self, by: Sym, arms: usize, span: Span) -> Option<usize> {
        self.branch_at(by, arms, span, true)
    }

    /// [`Machine::branch`] when no other handling is sound: the paths cannot be merged. A hot site's fork backstop does
    /// not refuse it.
    fn branch_at(&mut self, by: Sym, arms: usize, span: Span, needed: bool) -> Option<usize> {
        if arms < 2 {
            return (arms == 1).then_some(0);
        }
        self.scratch.assumed_arm = false;
        if !needed
            && !self.replaying()
            && let Some(arm) = self.page_arm(span, arms)
        {
            self.scratch.assumed_arm = true;
            return Some(arm);
        }
        if !self.cutting() && self.learned_cut() {
            return None;
        }
        let i = self.choices.len();
        // A replay that meets another choice than its run did went another way: from here on its choices are new, every
        // arm of each.
        if self.script.get(i).is_some_and(|s| (s.arms, s.span) != (arms, span)) {
            self.script.truncate(i);
        }
        let scripted = i < self.script.len();
        // Memory is no reason here: it differs between runs, and the hard stop takes it.
        // A cut unwinding to the main loop reads nothing: no choice it
        // meets is one the document makes.
        if !self.replayable
            || i >= usize::from(self.limits.choices)
            || (!scripted && self.runs >= RUNS)
            || self.cutting()
            || self.scan_stop.is_some()
        {
            return None;
        }
        if self.scan_spent(scripted) {
            return None;
        }
        // Replays count toward the site's work. Only new choices are refused, so a replay follows its run.
        if !needed && self.hot_site(span) && !scripted && !self.forks_to_summarize(by, span) {
            return None;
        }
        let arm = self.script.get(i).map_or(0, |s| s.arm);
        self.out.heat(|h| &mut h.forks, span);
        match self.output_active() {
            true => self.out.output_forks += 1,
            false => self.out.forks += 1,
        }
        self.choices.push(Choice { span, by, arms, arm, joined: false });
        self.arm = true;
        Some(arm)
    }

    /// Whether [`Machine::page_arm`] takes the choice at `span` for a page being built (`true`) or for a command that
    /// asked how full the page is.
    pub(super) fn page_building(&mut self, span: Span) -> Option<bool> {
        if !self.assumes("assume_page_one_arm", |a| a.assume_page_one_arm) {
            return None;
        }
        let building = self.output_active() || self.clearing_page();
        ((building || self.placing(span)) && self.out.output_forks >= self.limits.output_forks).then_some(building)
    }

    /// Under `analysis.assume_page_one_arm`, after `limits.output_forks` such choices, a choice during page building
    /// takes its first arm without forking. A float fits where it is tried, and a loop around a page ends. Following
    /// every arm would widen everything the output routine writes. A command asking how full the page is
    /// ([`Machine::placing`]) takes its last arm, where its box fits. A named assumption, reported once per site. A
    /// site whose assumed arm repeated a loop ([`Machine::flip_page_arm`]), or assumed it `limits.heads_apart` times
    /// with nothing read, takes the next arm.
    fn page_arm(&mut self, span: Span, arms: usize) -> Option<usize> {
        let building = self.page_building(span)?;
        self.diagnose(
            Severity::Assumption,
            "page-one-arm",
            span,
            match building {
                true => {
                    "an undecided choice while a page is made takes its first arm: floats fit, loops around a page end"
                }
                false => {
                    "an undecided choice of a command that asked how full the page is takes its last arm: its box fits"
                }
            }
            .to_string(),
        );
        let arm = match self.scratch.page_flip.take() {
            Some((at, arm)) if at == span => arm,
            flip => {
                self.scratch.page_flip = flip;
                let read = self.source_progress - self.lines_read;
                let rounds = self.scratch.page_rounds.entry(span).or_default();
                *rounds = (read, if rounds.0 == read { rounds.1 + 1 } else { 0 });
                let turn = rounds.1 / usize::from(self.limits.heads_apart).max(1) % arms;
                if building { turn } else { arms - 1 - turn }
            }
        };
        let next = if building { Some(arm + 1).filter(|&a| a < arms) } else { arm.checked_sub(1) };
        let (step, choices) = (self.out.steps, self.choices.len());
        self.scratch.page_assumed = Some(super::PageArm { span, next, step, choices });
        Some(arm)
    }

    /// Whether a call meets the state of its last round (after `step`) after a [`Machine::page_arm`] choice that added
    /// no state. Then the next meeting takes the next arm, or the loop repeats forever.
    pub(super) fn flip_page_arm(&mut self, step: u64) -> bool {
        match self.scratch.page_assumed {
            Some(super::PageArm { span, next: Some(next), step: at, choices })
                if at > step && choices == self.choices.len() =>
            {
                self.scratch.page_flip = Some((span, next));
                self.scratch.page_assumed = None;
                true
            }
            _ => false,
        }
    }

    /// Whether code at `span` still runs for the command asking how full the page is: it places a box there.
    fn placing(&mut self, span: Span) -> bool {
        self.scratch.page_asked == Some(self.position_span()) && !self.own_file(span.file)
    }

    /// Whether `\\clearpage`'s text is still read. Checks the input stack, as `within` also holds used-up calls.
    fn clearing_page(&self) -> bool {
        let Some(clear) = self.out.interner.lookup("clearpage") else { return false };
        self.input.iter().any(|f| matches!(f, Frame::Tokens { expanding: Some(s), .. } if *s == clear))
    }

    /// The arm [`Machine::branch`] returned does not exist, nor does any later
    /// one. The path is not a possible run of the document.
    pub(crate) fn no_arm(&mut self) {
        self.meet_fate(Fate::Absent);
    }

    /// The path is refuted: no run of the document takes it. Other arms of its choices are still explored.
    pub(crate) fn refute(&mut self) {
        self.meet_fate(Fate::Refuted);
    }

    fn meet_fate(&mut self, fate: Fate) {
        (self.fate, self.halted) = (self.fate.max(fate), true);
    }

    /// The path ends here as a run of its own (TeX loops forever, or an assumption fails). It is not refuted, so its
    /// diagnostics stay and later arms still run.
    pub(crate) fn end_path(&mut self) {
        self.meet_fate(Fate::Ended);
    }

    /// Whether the path took an arm over unknown or joined text. What follows holds only where that text has the arm's
    /// shape.
    pub(crate) fn took_unknown_arm(&self) -> bool {
        self.enclosing_unknown_arm
            || self.choices.iter().any(|c| c.joined || c.by == self.unknown || self.is_unknown_name(c.by))
    }

    /// The choice just made picks one of the meanings or texts a join left.
    pub(crate) fn joined_arm(&mut self) {
        if let Some(c) = self.choices.last_mut() {
            c.joined = true;
        }
        self.on_joined = true;
    }

    /// Whether the run may be one of several paths, so its effects need not occur in every run.
    pub(crate) fn on_paths(&self) -> bool {
        self.parted || self.arm
    }

    /// Runs commands on every path until `done` holds for all of them or they
    /// end. Paths that reach `done` are joined and continue as one.
    pub(super) fn drive(&mut self, unit: Unit, done: impl Fn(&Self) -> bool) {
        // A resumed run continues the saved drive.
        // A nested drive runs on its enclosing path, so that path's arms hold here too.
        let enclosing = self.enclosing_unknown_arm;
        let Drive { mut outer, outer_unit, nested, mut paths, keep_errors, mut mark, mut commands } =
            self.checkpoints.resume().unwrap_or_else(|| {
                self.enclosing_unknown_arm = self.took_unknown_arm();
                let outer =
                    (std::mem::take(&mut self.script), std::mem::take(&mut self.choices), self.runs, self.replayable);
                let outer_unit = (std::mem::replace(&mut self.unit, unit), self.lone);
                // Nested inside a command, whose rerun undoes what this drive counts.
                let nested = self.replayable;
                self.replayable = true;
                let paths = Paths { top: !nested && matches!(unit, Unit::Command), ..Paths::default() };
                Drive {
                    outer,
                    outer_unit,
                    nested,
                    paths,
                    keep_errors: self.keep_errors,
                    mark: self.out.steps,
                    commands: 0,
                }
            });
        let mut ended = false;
        while !self.out.exhausted {
            // Let the language server answer between top-level commands.
            if !ended && paths.top {
                crate::util::progress::pause();
            }
            if !ended && paths.top {
                self.env.touched.tick(self.out.steps);
                self.env.kind_touched.tick(self.out.steps);
                self.probe_convergence();
            }
            let spliced = self.spliced();
            if !ended && paths.top && (spliced || self.checkpoint_due()) {
                let (outer, paths) = (outer.clone(), paths.clone());
                self.take_checkpoint(Drive { outer, outer_unit, nested, paths, keep_errors, mark, commands });
            }
            if !ended && paths.top && self.preview_due() {
                let (outer, paths) = (outer.clone(), paths.clone());
                self.hand_preview(Drive { outer, outer_unit, nested, paths, keep_errors, mark, commands });
            }
            if !ended && paths.top && self.prefix_due() {
                self.hand_prefix();
            }
            self.halted |= spliced || (!ended && paths.top && (self.preview_done() || self.planted()));
            self.charge(&mut mark);
            if !nested {
                self.undo.clear();
                (self.undo_mark, self.undo_kept) = (NO_UNDO, 0);
            }
            let finished = ended || self.halted || done(self);
            // Once no path compiles, dropped paths continue now and catch up to join.
            if (finished || paths.failed) && !paths.shelved.is_empty() && paths.waiting().next().is_none() {
                self.settle(&mut paths, ended);
            }
            self.lone = paths.fork.is_none();
            if self.lone && paths.top {
                (self.approximated, self.blind, self.on_joined, self.arm) = (false, false, false, false);
            }
            let (live_before, steps_before) = (paths.parked.len(), self.out.steps);
            let next = if finished { None } else { Some(self.explore(&mut paths, true)) };
            if paths.top
                && let Some(hot) = &mut self.out.hot
            {
                hot.by_paths[live_before.min(hot.by_paths.len() - 1)] += self.out.steps - steps_before;
            }
            self.waiting = paths.parked.len() + paths.done.len();
            // The peak only matters past the lower one, so the walk over the groups is skipped.
            let below = paths.parked.len() < self.out.peak_paths.min(self.out.peak_output_paths);
            let peak = match !below && self.output_active() {
                true => &mut self.out.peak_output_paths,
                false => &mut self.out.peak_paths,
            };
            if !below && paths.parked.len() + 1 > *peak {
                *peak = paths.parked.len() + 1;
                if self.cfg.verbose >= 4 {
                    crate::util::progress::note!("satex: {} paths at {:?}", self.out.peak_paths, self.position_span());
                }
                if std::env::var_os("SATEX_WHY_APART").is_some() {
                    eprintln!("{}", why_apart(&paths, self.position_span(), &self.out));
                }
            }
            if self.cfg.trace_state && self.apart.as_ref().map(|a| a.0) != Some(paths.parked.len()) {
                let why = (paths.parked.len() > 1).then(|| why_apart(&paths, self.position_span(), &self.out));
                self.apart = Some((paths.parked.len(), why.unwrap_or_default().into()));
            }
            self.report_progress();
            if self.cfg.verbose >= 4 {
                self.report_paths(&paths, commands);
                self.report_memory(&paths);
            }
            commands += 1;
            let live = match next {
                Some(Next::One) if self.at_join.is_some() && paths.top && paths.fork.is_some() => {
                    paths.at_output |= self.at_join.take() == Some(JoinAt::Output);
                    paths.arrived.push(self.save_config(paths.fork.as_ref().expect("checked"), false));
                    false
                }
                Some(Next::One) => {
                    self.at_join = None;
                    true
                }
                Some(Next::Ended) => {
                    if self.cfg.verbose >= 4 && paths.top {
                        let at = self.position_span();
                        let within: Vec<&str> = self.within.iter().rev().take(6).map(|(s, _)| self.name(*s)).collect();
                        crate::util::progress::note!(
                            "satex: a path ended at {at:?} in {within:?}, {} waiting",
                            paths.parked.len()
                        );
                    }
                    ended = true;
                    true
                }
                Some(Next::Many(outcomes)) => {
                    let fork = paths.fork.clone().expect("paths parted");
                    for mut outcome in outcomes {
                        match outcome.state.at_join.take().filter(|_| paths.top) {
                            Some(at) => {
                                paths.at_output |= at == JoinAt::Output;
                                paths.arrived.push(outcome);
                            }
                            None => self.park(&mut paths, &fork, outcome),
                        }
                    }
                    false
                }
                Some(Next::None) => false,
                // The last path is infeasible, and the run never stops with input left. Inside a command, the enclosing
                // path drops it.
                None if paths.fork.is_none() => {
                    match self.fate != Fate::Open && self.halted && self.input_left() && !nested {
                        true => {
                            self.read_on_dropped(Vec::new());
                            continue;
                        }
                        false => break,
                    }
                }
                None => {
                    self.parted |= ended || self.halted;
                    if ended && paths.top && self.fate == Fate::Open {
                        let fork = paths.fork.as_ref().expect("checked above");
                        let end = self.save_config(fork, true);
                        match self.job_ended {
                            true => paths.job_ends.push(end),
                            false => paths.input_ends.push(end),
                        }
                    }
                    if !ended && !self.halted {
                        // A scan that ended in unknown text stands for all its paths.
                        if self.scans.last().is_some_and(|a| a.hole)
                            && matches!(self.unit, Unit::Expand | Unit::Body { .. })
                        {
                            let others = [&mut paths.parked, &mut paths.arrived, &mut paths.done].map(std::mem::take);
                            let fork = paths.fork.clone().expect("checked above");
                            let own = self.save_config(&fork, ended);
                            paths.done.push(self.cover_paths(&fork, own, others.iter().flatten()));
                        } else {
                            let fork = paths.fork.as_ref().expect("checked above");
                            paths.done.push(self.save_config(fork, ended));
                        }
                    }
                    false
                }
            };
            let Some(fork) = paths.fork.take() else { continue };
            // Paths wait at a join point until the running path is further on, between two commands in the same mode. A path at the
            // end of an output routine inside a command keeps waiting, as the command may fire the routine again. Once joined, they
            // continue behind the running path.
            if live && !paths.arrived.is_empty() && self.passed(&paths) {
                let first = self.join_arrived(&mut paths, &fork);
                paths.parked.push(first);
            }
            if live && !ended {
                self.close_extra_groups(&mut paths, &fork);
                self.meet(&mut paths, &fork);
            }
            if paths.parked.len() > self.alike_bound().max(paths.crowded) {
                self.crowd(&mut paths, &fork);
            }
            if let Some(i) = self.behind(&paths, live) {
                if live {
                    let config = self.save_config(&fork, ended);
                    // An ended path waits for the end of the run and joins there.
                    match (ended && paths.top && self.fate == Fate::Open, self.job_ended) {
                        (true, true) => paths.job_ends.push(config),
                        (true, false) => paths.input_ends.push(config),
                        (false, _) => paths.parked.push(config),
                    }
                }
                let path = paths.parked.swap_remove(i);
                ended = path.ended;
                self.resume_config(&fork, path);
            } else if !live && !paths.arrived.is_empty() {
                let first = self.join_arrived(&mut paths, &fork);
                ended = false;
                self.resume_config(&fork, first);
            } else if !live {
                let configs = std::mem::take(&mut paths.done);
                if configs.is_empty() {
                    if !ended && self.input_left() {
                        // Only dropped paths are left. They continue ([`Machine::settle`]).
                        if !paths.shelved.is_empty() {
                            (paths.failed, self.halted) = (true, true);
                            paths.fork = Some(fork);
                            continue;
                        }
                        let written = self.env.path(&fork).syms(&self.env.walked);
                        self.env.unfork(fork);
                        self.read_on_dropped(written);
                        paths.heads.clear();
                        continue;
                    }
                    // Out of input at the drive's own boundary (`run_tokens`):
                    // the last path finished the drive, not the job.
                    let drive_end = done(self) && matches!(self.input.last(), Some(Frame::Boundary));
                    if ended && !drive_end && !self.out.exhausted {
                        self.end_with_the_job(&mut paths, &fork);
                    }
                    self.halted |= !drive_end;
                    self.env.unfork(fork);
                    break;
                }
                // A path cut in the scan leaves unknown text, which stands for what the others made too. No choice then,
                // but a replayed one is taken.
                let given_up = configs.iter().position(|c| c.state.guard_seen.cut);
                let mut refused = false;
                let joined = match given_up {
                    Some(k) => {
                        if outer.0.len() > outer.1.len() {
                            self.swap_choices(&mut outer);
                            let _ = self.branch_at(self.unknown, configs.len(), self.position_span(), true);
                            self.swap_choices(&mut outer);
                        }
                        let others = configs.iter().enumerate().filter(|&(i, _)| i != k).map(|(_, c)| c);
                        Some(self.cover_paths(&fork, configs[k].clone_config(), others))
                    }
                    None => self.join_done(&fork, &configs, true),
                };
                // Paths that cannot join (other open conditionals, unmergeable input) become a choice of the enclosing command.
                // Once it may make none, they are joined anyway, with the deepest conditional and group stacks standing for all.
                let joined = match joined {
                    Some(joined) => joined,
                    None => {
                        let span = self.position_span();
                        self.swap_choices(&mut outer);
                        let arm = self.branch_at(self.unknown, configs.len(), span, true);
                        self.swap_choices(&mut outer);
                        // The choice was one too many for the number around it: the path that goes on is cut below.
                        refused = self.cutting();
                        // A replay names an arm by its place among the paths of the run it repeats. A rerun that ended with another count (a
                        // shared count refused a choice or summarized a loop) names no fixed path, so it follows the join of all paths. It runs
                        // the same state, at most coarser, so the join covers the arms the index meant.
                        let replayed = outer.1.len().checked_sub(1).and_then(|i| outer.0.get(i));
                        let stale = arm.is_some() && replayed.is_some_and(|s| s.arms != configs.len());
                        let forced = match arm {
                            Some(_) if !stale => None,
                            _ if refused => {
                                Some(self.cover_paths(&fork, configs[0].clone_config(), configs[1..].iter()))
                            }
                            _ => self.join_done(&fork, &configs, false),
                        };
                        match forced {
                            Some(joined) if refused => joined,
                            Some(joined) => {
                                self.diagnose(
                                    Severity::Assumption,
                                    "unjoined-lookahead",
                                    span,
                                    "paths a look ahead parted into end apart past the choices one command may make. They are joined, as deep in conditionals and groups as the deepest".into(),
                                );
                                joined
                            }
                            None => {
                                if arm.is_none() || stale {
                                    self.diagnose(
                                        Severity::Unsupported,
                                        "unjoined-lookahead",
                                        span,
                                        "paths a look ahead parted into end apart in different files past the choices one command may make. The first is followed".into(),
                                    );
                                }
                                let k = arm.unwrap_or(0).min(configs.len() - 1);
                                configs.into_iter().nth(k).expect("configs is not empty")
                            }
                        }
                    }
                };
                ended = false;
                self.resume_config(&fork, joined);
                if refused {
                    self.cut();
                }
            }
            // Ended paths wait for the end of the run, so their fork stays.
            if paths.waiting().next().is_none() {
                self.settle_closed(&mut paths);
            }
            let idle = paths.parked.is_empty()
                && paths.done.is_empty()
                && paths.arrived.is_empty()
                && paths.job_ends.is_empty()
                && paths.input_ends.is_empty();
            if idle && paths.shelved.is_empty() {
                self.env.unfork(fork);
                paths.heads.clear();
                self.paths_met(&mut paths);
            } else if idle {
                // Only dropped paths wait. Rebase them and the recursion summaries onto the running path's state, so later forks start
                // here, not at the error's command. Otherwise a join compares everything the document did since.
                let shelved = paths.shelved.iter_mut().map(|s| &mut s.config.env);
                let mut envs: Vec<&mut PathEnv> = shelved.chain(paths.cut.iter_mut().map(|c| &mut c.1.env)).collect();
                if self.env.rebase(&fork, &mut envs) {
                    self.env.unfork(fork);
                    let mut fresh = self.env.fork();
                    self.env.part(&mut fresh);
                    paths.heads.clear();
                    paths.fork = Some(fresh);
                    self.paths_met(&mut paths);
                } else {
                    paths.fork = Some(fork);
                }
            } else {
                paths.fork = Some(fork);
            }
        }
        if let Some(fork) = paths.fork.take() {
            self.env.unfork(fork);
        }
        self.keep_errors = keep_errors;
        (self.script, self.choices, self.runs, self.replayable) = outer;
        (self.unit, self.lone) = outer_unit;
        self.enclosing_unknown_arm = enclosing;
    }

    /// All paths of a drive are one again, but for dropped ones: no arm left a loop it met, so the run itself decides
    /// whether another pass comes (`\foreach` around an undecided `\if`), and that pass is a call
    /// of its own. Such passes start from the exact join of the last one, where a summary leaves
    /// the rest to run on unknown text: pgf parted 30 times as many paths on it as in 6 passes.
    /// Only while they get somewhere: once a round changed nothing but unknown text ([`Machine::goes_round`]),
    /// or past `limits.loop_steps` steps with no source read, they count as passes. A choice whose arms all met parts
    /// no more paths than one: its site gets `limits.site_forks` afresh where the loop came nearer to an end satex knows.
    /// Either a test compared known numbers it had not compared before (a counter), or less text is left than ever
    /// (amsmath reads a display as one line of the document and asks for the largest box in every cell). A walk over
    /// unknown text does neither: it spends its forks and is summarized. Text left runs out. Numbers may be new for
    /// ever, which `limits.loop_steps` bounds. Not in a value scan, whose arms join where it ends
    /// (`limits.scan_site_factor`).
    fn paths_met(&mut self, paths: &mut Paths) {
        if self.passes_spent() {
            return;
        }
        let mut followed = std::mem::take(&mut self.scratch.followed);
        let (mut met, mut idle): (Vec<LoopId>, Vec<LoopId>) = Default::default();
        let line = self.guard_key(self.position_span());
        let (left, numbers) = (text_left(self.input.iter()), self.scratch.numbers.len());
        for id in paths.loops.iter().chain(&paths.stopped).map(|l| l.id) {
            if met.contains(&id) {
                continue;
            }
            met.push(id);
            let loop_ = followed.entry(id).or_default();
            let counts = std::mem::replace(&mut loop_.numbers, numbers) != numbers;
            let reads = loop_.least.as_ref().is_none_or(|least| left < *least);
            if reads {
                loop_.least = Some(left.clone());
            }
            if self.goes_round(loop_) {
                idle.push(id);
            } else if (counts || reads) && self.scanning == 0 {
                self.renew_forks((line, id.0));
            }
        }
        self.scratch.followed = followed;
        for id in met.into_iter().filter(|id| !idle.contains(id)) {
            self.scratch.loop_copies.remove(&id);
            self.scratch.loop_summaries.remove(&id);
            // A later summary would else be taken for one this path already carries.
            if self.scratch.summary_of.contains(&id) {
                Rc::make_mut(&mut self.scratch.summary_of).retain(|&s| s != id);
            }
        }
        paths.loops.retain(|l| idle.contains(&l.id));
        paths.stopped.retain(|l| idle.contains(&l.id));
    }

    /// The site gets `limits.site_forks` afresh. All its choices still count for the texts of a name.
    fn renew_forks(&mut self, site: (GuardKey, Span)) {
        if let Some(forks) = self.guard.forks.get_mut(&site) {
            forks.fresh = 0;
        }
    }

    /// Whether passes were followed for `limits.loop_steps` steps since source was last read.
    fn passes_spent(&mut self) -> bool {
        if self.source_progress > self.scratch.met.0 {
            self.scratch.met = (self.source_progress, self.out.steps);
            self.scratch.followed.clear();
            self.scratch.numbers.clear();
        }
        self.out.steps.saturating_sub(self.scratch.met.1) >= self.limits.loop_steps
    }

    /// Whether the choice by `by` at `span`, out of `limits.site_forks`, forks again so that its loop is summarized.
    /// A refused choice parts no path, so no loop head stands there and nothing else ends a loop around it. Once the
    /// loop goes round or its steps are spent, the site gets its forks afresh, one time while no source is read.
    fn forks_to_summarize(&mut self, by: Sym, span: Span) -> bool {
        if self.scanning > 0 || !self.choices.is_empty() {
            return false;
        }
        let (spent, id) = (self.passes_spent(), loop_id(span, by, self.source_progress));
        let mut f = self.scratch.followed.remove(&id).unwrap_or_default();
        let forks = !f.renewed && (spent || self.goes_round(&mut f));
        if forks {
            (f.idle, f.renewed) = (true, true);
            let key = (self.guard_key(self.position_span()), span);
            self.renew_forks(key);
        }
        self.scratch.followed.insert(id, f);
        forks
    }

    /// Whether loop `f`, met again, came back to a state it was in before but for unknown text: the same text to
    /// read, and every name written since holds what the round before left it with. Known values alone decide how
    /// it goes on, so it never ends by itself (tex.web § 366). Groups and conditionals each round leaves open change
    /// no value it reads, so a round may end deeper than it began. A wrong yes costs precision only: the loop is
    /// summarized. The first round is noted at the second meeting, later ones at each power of two, so a loop that
    /// does get somewhere pays for a logarithm of its passes.
    fn goes_round(&self, f: &mut Followed) -> bool {
        if f.idle {
            return true;
        }
        f.meets = f.meets.saturating_add(1);
        let noted = f.meets >= 2 && f.meets.is_power_of_two();
        if f.round.is_none() && !noted {
            return false;
        }
        let places: Vec<Place> = self.input.iter().filter_map(place).collect();
        let nest = (self.conds.len(), self.env.depth());
        let at = self.env.assignments;
        let natural = *self.natural.peek();
        let end = |n: Option<crate::engine::mode::Natural>| n.map(|n| (n.tail, n.below, n.held));
        let back = f.round.take_if(|r| {
            r.nest.0 <= nest.0
                && r.nest.1 <= nest.1
                && r.places.len() == places.len()
                && r.places.iter().zip(&places).rev().all(|(a, b)| self.one_place(a, b))
        });
        if let Some(mut r) = back
            && r.end_line == self.end_line
            && r.catcodes == *self.catcodes
            && end(r.natural) == end(natural)
            && same_streams(&r.streams, &self.streams)
            && let Some(names) = self.env.written_since(r.at)
        {
            let now: Vec<_> = names.into_iter().map(|s| (s, self.env.peek(s.0).cloned())).collect();
            match r.written.take() {
                None => f.round = Some(Round { at, written: Some(now), ..r }),
                Some(then) => {
                    f.idle = now.iter().all(|(s, b)| {
                        then.binary_search_by_key(&s.0, |t| t.0.0).is_ok_and(|i| match (&then[i].1, b) {
                            (None, None) => true,
                            (Some(a), Some(b)) => self.one_binding(a, b),
                            _ => false,
                        })
                    });
                    if f.idle {
                        // The cut hangs on all of this: a record of the run notes it as read.
                        now.iter().for_each(|(s, _)| _ = self.env.slot(*s));
                        let _ = &*self.natural;
                        self.use_streams();
                    }
                }
            }
        }
        if noted && !f.idle {
            let (catcodes, end_line, streams) = ((*self.catcodes).clone(), self.end_line, self.streams.clone());
            f.round = Some(Round { places, nest, at, catcodes, end_line, streams, natural, written: None });
        }
        f.idle
    }

    /// Whether two places read the same text but for the serials of unknown text.
    fn one_place(&self, a: &Place, b: &Place) -> bool {
        a == b || place_text(a).zip(place_text(b)).is_some_and(|(p, q)| self.same_round(p, q))
    }

    /// [`Machine::one_place`] of two texts.
    fn same_round(&self, a: &[Token], b: &[Token]) -> bool {
        a.len() == b.len()
            && a.iter().zip(b).all(|(x, y)| {
                x.tok == y.tok || self.serial_free(x.tok).is_some_and(|w| self.serial_free(y.tok) == Some(w))
            })
    }

    /// The name of a rest or of typed digits without its serial. Digits keep their range: a count that grows is
    /// no round.
    fn serial_free(&self, tok: Tok) -> Option<u64> {
        use std::hash::BuildHasher;
        self.rest_word(tok).or_else(|| {
            let Tok::Cs(sym) = tok else { return None };
            if !self.out.interner.own(sym) {
                return None;
            }
            let range = self.name(sym).strip_prefix(crate::engine::scan::TYPED_DIGITS)?.split(['#', '@']).next()?;
            Some(crate::engine::tex::NameHash.hash_one(range))
        })
    }

    /// Whether a name holds the same in both but for the serials of unknown text.
    fn one_binding(&self, a: &crate::engine::env::Binding, b: &crate::engine::env::Binding) -> bool {
        let meaning = |a: &Meaning, b: &Meaning| match (a, b) {
            (Meaning::Macro(p), Meaning::Macro(q)) => {
                Rc::ptr_eq(p, q)
                    || p == q
                    || p.plain() && q.plain() && self.same_round(&p.replacement_text, &q.replacement_text)
            }
            _ => a == b,
        };
        let value = match (&a.value, &b.value) {
            (Value::Unknown, Value::Unknown) => true,
            // What the number is made of is new in each round, its range is not.
            (Value::Num { quantity: p, num: m, .. }, Value::Num { quantity: q, num: n, .. }) => p == q && m == n,
            (Value::Toks(p), Value::Toks(q)) => self.same_round(p, q),
            (p, q) => p == q,
        };
        let may = match (&a.may, &b.may) {
            (None, None) => true,
            (Some(p), Some(q)) => p.len() == q.len() && p.iter().zip(q.iter()).all(|(p, q)| meaning(p, q)),
            _ => false,
        };
        a.certain == b.certain && value && meaning(&a.meaning, &b.meaning) && may
    }

    /// The running path as it stands, over `fork`.
    fn save_config(&mut self, fork: &Fork, ended: bool) -> Config {
        Config::new(self.save_path(), self.env.path(fork), ended)
    }

    /// The run ends in the join of all paths that ended as the last one did (by `\end`, or by running out of input), never
    /// in one of them alone. Where some ran `\end`, whichever ended last, the others stop at a fatal error
    /// ("*** (job aborted, no legal \end found)", tex.web § 360): said ([`Machine::may_lack_end`]), their state no end of the run.
    fn end_with_the_job(&mut self, paths: &mut Paths, fork: &Fork) {
        let (jobs, inputs) = (std::mem::take(&mut paths.job_ends), std::mem::take(&mut paths.input_ends));
        let aborted = !self.job_ended && !jobs.is_empty();
        if aborted {
            self.may_lack_end(self.parted_by, self.ran_off);
        } else if self.job_ended {
            inputs.iter().for_each(|c| self.may_lack_end(c.state.parted_by, c.state.ran_off));
        }
        let mut ends: Vec<Config> = match (aborted, self.job_ended) {
            (true, _) | (false, true) => jobs,
            (false, false) => inputs,
        };
        if !aborted {
            ends.push(self.save_config(fork, true));
        }
        if ends.len() < 2 {
            return;
        }
        // The run is over, so pending code or input that differs does not matter.
        let last = match self.join_done(fork, &ends, false) {
            Some(joined) => joined,
            None => {
                let (last, rest) = ends.split_last().expect("not empty");
                rest.iter().fold(last.clone_config(), |a, b| self.join_configs(fork, &a, b, None, true).0)
            }
        };
        self.resume_config(fork, last);
    }

    /// The path `by` parted from the others ran out of input, and another ended the job. The document's own choice
    /// makes that a possible error. One library code made, or a scan that `ran_off` past the end, is assumed not to be.
    fn may_lack_end(&mut self, by: Option<ControlDep>, ran_off: Option<Span>) {
        let text = "*** (job aborted, no legal \\end found)";
        let at = by.and_then(|by| self.out.graph.vertex(by.on)).map(|v| v.span);
        let said =
            at.is_some_and(|at| self.own_file(at.file)) || !self.assumes("assume_compiles", |a| a.assume_compiles);
        let at = at.unwrap_or_else(|| self.position_span());
        if !said || ran_off.is_some() || self.probe.is_some() {
            return self.report_dropped(text, at);
        }
        if self.said_before(OccKind::Message, text, at).is_none() {
            let (cds, here) = (by.into_iter().collect(), self.occurrence_context());
            let context = crate::analysis::observe::OccContext { certain: false, call: None, site: None, cds, ..here };
            self.occurrence_in(OccKind::Message, text.into(), Some("errmessage".into()), at, &context);
        }
    }

    /// Whether a file is still being read and the budget is not spent.
    pub(super) fn input_left(&self) -> bool {
        !self.out.exhausted && self.input.iter().any(|f| matches!(f, Frame::File { mouth, .. } if !mouth.ending()))
    }

    /// Every path was dropped before the input ended, so an approximation went wrong. The run goes on from the last
    /// path as after a cut: what that path wrote since the fork (`written`) and what the region assigned become
    /// unknown, the token lists down to the file are dropped, and an unknown token stands for them.
    fn read_on_dropped(&mut self, written: Vec<Sym>) {
        let span = self.position_span();
        if self.cfg.verbose >= 4 {
            crate::util::progress::note!(
                "satex: every path was dropped at {span:?}: halted {} fate {:?} cutting {} levels {}",
                self.halted,
                self.fate,
                self.cutting(),
                self.input.len()
            );
        }
        self.diagnose(
            Severity::Imprecision,
            "analysis-ended-early",
            span,
            "every path was dropped here before the input ended. The run goes on after the expansion they were in, and what it assigned is unknown".into(),
        );
        let syms = self.typed_syms();
        self.env.widen(&written, None, 0, &crate::engine::env::typed!(self, syms));
        self.mint();
        (self.halted, self.fate) = (false, Fate::Open);
        self.taint_after_cut();
        self.resync_now();
    }

    fn report_shelved(&mut self, shelved: Vec<Shelved>) {
        for s in shelved {
            self.retract(&s.rows);
            self.report_dropped(&s.error, s.at);
        }
    }

    /// Called when no other path waits. If the running path failed with a certain error and nothing compiles, the
    /// dropped paths continue with their errors kept. Otherwise they were not runs of the document, and their errors
    /// are reported as drops.
    fn settle(&mut self, paths: &mut Paths, ended: bool) {
        let shelved = std::mem::take(&mut paths.shelved);
        if !paths.failed {
            self.report_shelved(shelved);
            return;
        }
        self.keep_errors = true;
        let fork = paths.fork.clone().expect("shelved paths keep the fork");
        if ended && !self.halted {
            paths.parked.push(self.save_config(&fork, true));
        }
        for s in shelved {
            for (i, delta) in s.counts {
                let d = &mut self.out.facts.diagnostics[i];
                d.count = d.count.saturating_add(delta);
            }
            paths.parked.push(s.config);
        }
    }

    /// How much the running command raised the counts of existing diagnostics,
    /// read from `undo[mark..]`.
    fn made_counts(&self, mark: usize) -> Counts {
        let mut counts: Vec<(usize, u32)> = Vec::new();
        for u in &self.undo[mark..] {
            if let Undo::Count(i, old) = u
                && !counts.iter().any(|c| c.0 == *i)
            {
                counts.push((*i, self.out.facts.diagnostics[*i].count.saturating_sub(*old)));
            }
        }
        counts
    }

    /// Swaps the running drive's choices with the enclosing command's.
    fn swap_choices(&mut self, outer: &mut (Vec<Choice>, Vec<Choice>, usize, bool)) {
        std::mem::swap(&mut self.script, &mut outer.0);
        std::mem::swap(&mut self.choices, &mut outer.1);
        std::mem::swap(&mut self.runs, &mut outer.2);
        std::mem::swap(&mut self.replayable, &mut outer.3);
    }

    /// `path`, whose text a cut left unknown, with what holds on it or on one of `others`: values, names, boxes, codes.
    /// Its place, its scans and their conditionals stay its own, as the unknown text is read there.
    fn cover_paths<'a>(&mut self, fork: &Fork, path: Config, others: impl Iterator<Item = &'a Config>) -> Config {
        others.fold(path, |path, other| {
            let (joined, _) = self.join_passes(fork, &path, other, None, false);
            let PathState { mut scans, scan_starts, conds, cds, halted, .. } = path.state;
            for (own, met) in scans.iter_mut().zip(&joined.state.scans) {
                own.paired.retain(|l| met.paired.contains(l));
            }
            let state = PathState { scans, scan_starts, conds, cds, halted, ..joined.state };
            Config::new(state, joined.env, path.ended)
        })
    }

    /// Joins the paths that finished the drive's command. Their inputs join as one text ([`Machine::widen_input`]), so
    /// a path that stopped elsewhere still reads its rest. A number scan ([`Unit::Number`]) and a definition body also
    /// need equal conditionals, groups and scans. `None` if they cannot join.
    fn join_done(&mut self, fork: &Fork, configs: &[Config], strict: bool) -> Option<Config> {
        // A forced join starts from the path deepest in groups.
        let start = match strict {
            true => 0,
            false => {
                (0..configs.len()).max_by_key(|&k| (configs[k].env.groups().len(), configs[k].state.conds.len()))?
            }
        };
        let mut order: Vec<Config> = vec![configs.get(start)?.clone_config()];
        order.extend(configs.iter().enumerate().filter(|&(k, _)| k != start).map(|(_, c)| c.clone_config()));
        let stacks = strict && matches!(self.unit, Unit::Number | Unit::Body { .. });
        let (mut joined, _) =
            self.fold(fork, order, 1, |x, y| same_code(&x.tag, &y.tag) && (!stacks || same_stacks(x, y)));
        (joined.len() == 1).then(|| joined.pop()).flatten()
    }

    /// Runs one command on the running path, once for every combination of
    /// arms its choices allow. Without `head` it is not checked against the
    /// loop heads, because it starts from one.
    fn explore(&mut self, paths: &mut Paths, head: bool) -> Next {
        let (outer, depth) = (self.undo_mark, self.input.depth());
        let alone = paths.top && paths.fork.is_none() && paths.parked.is_empty() && paths.arrived.is_empty();
        let next = match (head && alone).then(|| self.run_lone(paths)).flatten() {
            Some(next) => next,
            None => self.explore_command(paths, head),
        };
        self.undo_mark = outer;
        // The command's trail is over, however it ended ([`Input::begin`]).
        self.input.end_to(depth);
        next
    }

    /// The input `start` began with, from the trail of `epoch`, once.
    fn start_input(&self, start: &mut PathState, epoch: usize, rebuilt: &mut bool) {
        if !std::mem::replace(rebuilt, true) {
            start.input = self.input.at(epoch);
        }
    }

    /// Runs commands that make no choice, one after another, as TeX's main loop does while nothing is due: the fast
    /// tier ([`Machine::fast_lone`]) and certain commands. A choice met after all is refused. `paths` holds only this
    /// path. `None`: the command at the head may make a choice.
    fn run_lone(&mut self, paths: &mut Paths) -> Option<Next> {
        loop {
            let start = self.out.steps;
            let next = self.run_certain(paths)?;
            if !matches!(next, Next::One) || paths.failed || !self.nothing_due(start) {
                return Some(next);
            }
        }
    }

    /// Whether the main loop would go straight on after the command begun at step `start`. It looks at the input only
    /// where a file is read on: not while two tokens or more are left in a list, nor inside a line
    /// ([`Machine::checkpoint_due`]).
    fn nothing_due(&mut self, start: u64) -> bool {
        let steps = self.out.steps;
        let left = |f: &Frame| match f {
            Frame::Tokens { toks, pos, .. } => Some(toks.len() - pos),
            Frame::Returned(back) => Some(back.len().min(1)),
            _ => None,
        };
        // Inside a line of a file that adds another token no checkpoint is settled.
        let in_line = |f: &Frame| {
            matches!(f, Frame::File { mouth, .. } if mouth.quiet_line_mark(&self.catcodes).is_none())
                && self.checkpoints.quiet()
        };
        let on = match self.input.iter().rev().find(|f| !super::read_out(f)) {
            Some(f @ Frame::File { .. }) => in_line(f),
            _ => {
                self.input.iter().rev().find_map(|f| match left(f) {
                    Some(0 | 1) => None,
                    left => Some(left.is_some()),
                }) == Some(true)
            }
        };
        if !on
            || steps == start
            || steps >= self.progress_next
            || self.at_join.is_some()
            || self.halted
            || self.out.exhausted
            || self.rehearsal.is_some()
            || self.checkpoints.watching()
            || self.cfg.trace_state
            || self.cfg.verbose >= 4
        {
            return false;
        }
        crate::util::progress::pause();
        self.charge(&mut { start });
        if self.halted {
            return false;
        }
        self.env.touched.tick(self.out.steps);
        self.env.kind_touched.tick(self.out.steps);
        self.undo.clear();
        self.undo_kept = 0;
        (self.approximated, self.blind, self.on_joined, self.arm) = (false, false, false, false);
        true
    }

    /// One command of [`Machine::run_lone`]: [`Machine::explore_command`] with nothing to undo,
    /// join or try next.
    fn run_certain(&mut self, paths: &mut Paths) -> Option<Next> {
        // A site saves itself once per command ([`Site::save`]). One inside another begins here.
        if self.undo_mark != NO_UNDO {
            self.undo_mark = self.undo.len();
        }
        let file = self.file_level();
        let replayable = std::mem::replace(&mut self.replayable, false);
        self.charge(&mut self.out.steps.wrapping_sub(1));
        self.script.clear();
        self.choices.clear();
        (self.runs, self.at_join) = (0, None);
        self.fate = Fate::Open;
        (self.dropping, self.dropping_possible, self.dropping_breaks, self.dropping_nested) = Default::default();
        let from = self.raised_mark();
        self.raise_run(true);
        self.trim_raised(from);
        let going = match self.fast_lone() {
            true => true,
            false if self.certain_head() => self.typed_call() || self.command(),
            false => {
                self.raise_run(false);
                self.replayable = replayable;
                return None;
            }
        };
        (self.replayable, self.runs) = (replayable, 1);
        self.raise_run(false);
        if self.fate.refuted() {
            let raised = self.raised_rows(from..self.raised_mark());
            self.retract(&raised);
        }
        if let Some(e) = self.dropping.take().filter(|_| self.fate == Fate::Open) {
            match self.dropping_possible && !Self::exact_other(paths, &[]) {
                true if going && self.dropping_breaks && !self.dropping_nested => self.contain_fault(&e, file),
                true => {}
                false => paths.failed = true,
            }
        }
        self.choices.clear();
        Some(self.outcome(going))
    }

    /// How a command that did not branch ends.
    fn outcome(&self, going: bool) -> Next {
        match (self.fate != Fate::Open, going) {
            (true, _) => Next::None,
            (false, true) => Next::One,
            (false, false) => Next::Ended,
        }
    }

    fn explore_command(&mut self, paths: &mut Paths, head: bool) -> Next {
        let own = paths.fork.is_none();
        // Begins the site's save once per command ([`Site::save`]).
        self.undo_mark = self.undo.len();
        let mut start = self.save_start();
        // Its input is rebuilt from the trail only for a run that is undone.
        let epoch = self.input.begin();
        let mut rebuilt = false;
        let file = self.file_level();
        let mut fork = self.env.fork();
        let counters = (self.undo.len(), self.env.assignments, self.gaps_raised, self.gap_depth, self.tex_errors);
        self.script.clear();
        self.runs = 0;
        let mut outcomes = Vec::new();
        let mut first = None;
        let mut dropped: Vec<(Config, String, Counts, Vec<usize>)> = Vec::new();
        // Each rerun and each re-entry after a cut is charged, as in the drive.
        let mut mark = if head { self.out.steps.wrapping_sub(1) } else { self.out.steps };
        loop {
            self.charge(&mut mark);
            self.choices.clear();
            if self.runs > 0 {
                self.path_ids += 1;
                self.path_id = self.path_ids;
            }
            self.fate = Fate::Open;
            self.at_join = None;
            // A top-level run starts with no pending error. A nested one keeps its path's.
            (self.dropping, self.dropping_possible, self.dropping_breaks, self.dropping_nested) = match paths.top {
                true => Default::default(),
                false => start.dropping.clone(),
            };
            let rows_from = self.raised_mark();
            self.raise_run(true);
            // Top-level runs no longer retract raises by their place in the log.
            if paths.top {
                self.trim_raised(rows_from);
            }
            let run_from = self.out.steps;
            let going = match self.unit {
                Unit::Command => self.command(),
                unit => self.scan_step(unit),
            };
            if self.runs > 0
                && paths.top
                && let Some(hot) = &mut self.out.hot
            {
                hot.replayed += self.out.steps - run_from;
            }
            self.runs += 1;
            first = first.or(self.choices.first().copied());
            // A refuted run ends its arm combination. Its last choice's other arms come next (`next_script`).
            let refuted = self.fate.refuted();
            let next = next_script(&self.choices, self.fate == Fate::Absent);
            self.raise_run(false);
            let rows = rows_from..self.raised_mark();
            // A refuted run raised no diagnostics.
            if refuted {
                let raised = self.raised_rows(rows.clone());
                self.retract(&raised);
            }
            // In a nested drive, a path keeps an error only if TeX's recovery would break library code's brackets. The
            // enclosing run then drops it if another path is certainly feasible. Other errors: TeX recovers where it
            // stands.
            if !paths.top {
                match self.dropping_breaks {
                    true => self.dropping_nested = true,
                    false => (self.dropping, self.dropping_possible) = (None, false),
                }
            }
            let error = match paths.top {
                true => self.dropping.take().filter(|_| self.fate == Fate::Open),
                false => None,
            };
            // An error that may be an approximation artifact drops its path only if another path is certainly feasible
            // (exact since the fork). Otherwise the path continues as TeX recovers, unless the recovery would break
            // library brackets: then the fault is contained. Unsound where values of the document take the dropped path:
            // `\FPround\x\x{1}` on texts of which only `5` is exact ends near 5.
            let error = match error {
                Some(e) if self.dropping_possible && !Self::exact_other(paths, &outcomes) => {
                    if going && self.dropping_breaks && !self.dropping_nested {
                        self.contain_fault(&e, file);
                    }
                    None
                }
                e => e,
            };
            if outcomes.is_empty() && dropped.is_empty() && next.is_none() {
                self.choices.clear();
                // If other paths wait, this one is shelved with its certain error.
                let others = !paths.parked.is_empty() || !paths.arrived.is_empty();
                paths.failed |= error.is_some() && !others;
                if let Some(error) = error.filter(|_| others) {
                    self.start_input(&mut start, epoch, &mut rebuilt);
                    let base = paths.fork.as_ref().expect("others wait");
                    let (state, env, at) = (self.save_path(), self.env.path(base), self.position_span());
                    let counts = self.made_counts(counters.0);
                    let rows = self.raised_rows(rows.clone());
                    paths.shelved.push(Shelved { config: Config::new(state, env, !going), error, at, counts, rows });
                    self.restore_path(*start);
                    self.env.rewind(&fork);
                    // If this run created `paths.fork`, the shelved path still needs it.
                    if !own || paths.fork.is_none() {
                        self.env.unfork(fork);
                    }
                    self.undo_counters(counters);
                    return Next::None;
                }
                // An earlier refuted run set `paths.fork` to this fork. Unfork it only once.
                if own {
                    paths.fork = None;
                }
                self.env.unfork(fork);
                self.spare_start.0.push(start);
                return self.outcome(going);
            }
            if paths.fork.is_none() {
                self.env.part(&mut fork);
                paths.fork = Some(fork.clone());
            }
            if self.fate == Fate::Open {
                if going && paths.top {
                    self.read_pending_fis();
                }
                let base = paths.fork.as_ref().expect("set above");
                let (state, env) = (self.save_path(), self.env.path(base));
                let config = Config::new(state, env, !going);
                match error {
                    Some(error) => dropped.push((config, error, self.made_counts(counters.0), self.raised_rows(rows))),
                    None => outcomes.push(config),
                }
            }
            self.start_input(&mut start, epoch, &mut rebuilt);
            self.restore_path(PathState::clone(&start));
            self.env.rewind(&fork);
            self.undo_counters(counters);
            match next {
                Some(script) => self.script = script,
                None => break,
            }
        }
        self.choices.clear();
        self.script.clear();
        if !own {
            self.env.unfork(fork);
        }
        // Keep the last path even with its error: the document has that error.
        if outcomes.is_empty() && paths.parked.is_empty() && paths.arrived.is_empty() {
            paths.failed |= !dropped.is_empty();
            outcomes.extend(dropped.drain(..).map(|d| d.0));
        }
        for (config, error, counts, rows) in dropped {
            let at = self.position_span();
            paths.shelved.push(Shelved { config, error, at, counts, rows });
        }
        if outcomes.is_empty() {
            self.spare_start.0.push(start);
            return Next::None;
        }
        // The last run may be a refuted arm, but the command goes on as its outcomes, so an enclosing run must not take
        // it for refuted.
        self.fate = Fate::Open;
        match first {
            Some(choice) if head => {
                let mut start = start;
                self.start_input(&mut start, epoch, &mut rebuilt);
                self.loop_head(paths, choice, *start, outcomes)
            }
            _ => {
                self.spare_start.0.push(start);
                Next::Many(outcomes)
            }
        }
    }

    /// Whether the loop site at `span` may still fork. Once its budget is spent, the whole head is widened instead of
    /// forking in the next pass.
    fn site_affords(&self, span: Span) -> bool {
        let limit = self.limits.site_forks;
        limit == 0 || self.site_forks(span).fresh < limit
    }

    /// Whether the loop of choices by `by` at `span` was entered more than
    /// `limits.loop_entries` times here. Every further entry counts as a re-entry.
    pub(crate) fn loop_capped(&self, span: Span, by: Sym) -> bool {
        let id = loop_id(span, by, self.source_progress);
        self.scratch.loop_summaries.get(&id).is_some_and(|c| c.1 > u32::from(self.cfg.limits.loop_entries))
    }

    /// Whether another path is exact (approximated nothing since the fork).
    fn exact_other(paths: &Paths, outcomes: &[Config]) -> bool {
        let mut others = paths.waiting().chain(outcomes);
        others.any(|c| !c.state.approximated)
    }

    /// A command that branched, started in `start`, is a loop head. When met
    /// again at the same place with nothing read in between, its state is
    /// joined into the head's, and paths continue from the join only if the
    /// join grew. When met deeper in the input, it is a recursion, cut after
    /// `widen_after` levels.
    fn loop_head(&mut self, paths: &mut Paths, choice: Choice, start: PathState, mut outcomes: Vec<Config>) -> Next {
        let Choice { span, by, .. } = choice;
        self.out.heat(|h| &mut h.heads, span);
        let fork = paths.fork.clone().expect("paths parted");
        let progress = start.source_progress;
        let here = Config::new(start, self.env.path(&fork), false);
        let same = |h: &Head| h.span == span && h.progress == progress;
        let widen_after = u32::from(self.limits.widen_after);
        // Forced convergence: every re-entry counts, whatever its state.
        let id = loop_id(span, by, progress);
        let depth = (here.key.places.len(), here.key.conds.len(), here.key.groups.len());
        // A re-entry, unlike a later separate call, is at least as deep in conditionals and groups, and its call was
        // read from input above the entry's call level, i.e. input the pass produced. A sibling call from that level,
        // or from a level created after the entry, is a new entry.
        let levels: Vec<Level> = here.state.input.iter().filter_map(level).collect();
        // Per level: whether the rest of the list is known text, so reading it ends within as many commands as it has
        // tokens.
        let known: Vec<bool> = live_frames(&here.state.input)
            .into_iter()
            .map(|f| {
                pending(&[f]).is_some_and(|t| !t.iter().any(|t| t.cs().is_some_and(|s| self.is_unknown_marker(s))))
            })
            .collect();
        // A copy of the caller's text counts as another call (beamer's frame slides) only `limits.loop_copies` times
        // per point. Past that a copy is a pass, so a body an enclosing loop replays (`\foreach`) is summarized like
        // any loop.
        let copies = self.scratch.loop_copies.get(&id).is_none_or(|&n| n < u32::from(self.limits.loop_copies));
        let reentry_by = |l: &Loop, copies: bool| {
            l.id == id && l.depth.1 <= depth.1 && l.depth.2 <= depth.2 && {
                // Walk up while the entry's levels are unchanged (same list, same position). A level read further since
                // means the call came after the entry ended.
                let (mut m, mut read) = (0, false);
                while m < l.levels.len().min(levels.len()) {
                    let equal = here.key.places.get(m) == Some(&l.places[m]);
                    if !equal {
                        // The same text at another place, or a copy (an enclosing loop's next pass replays it): another
                        // call.
                        read = match copies {
                            true => l.levels[m].same_text(&levels[m]),
                            false => l.levels[m] == levels[m],
                        };
                        break;
                    }
                    m += 1;
                }
                // Read further in the entry's own list at the same depth: a sibling call (tex.web §§ 321-322). From a
                // list the entry called: a recursion.
                let sibling = !read
                    && m == l.levels.len()
                    && levels.len() == m + 1
                    && known.get(m) == Some(&true)
                    && (depth.1, depth.2) == (l.depth.1, l.depth.2)
                    && l.top.as_ref().is_some_and(|(top, at)| {
                        levels.get(m) == Some(top) && here.key.places.get(m).is_some_and(|p| p != at)
                    });
                // A level below the entry's top read further means every level above it ended first (tex.web § 325),
                // entry's call included. A call in more groups than the entry is a tail call inside code the entry left
                // open, not a pass: a tail-recursive pass closes its groups first.
                let tail = m < l.levels.len() && depth.2 > l.depth.2;
                m > 0 && !sibling && !read && !tail
            }
        };
        let reentry = |l: &Loop| reentry_by(l, copies);
        // Met again after an enclosing loop passed a page: a call from that loop's next pass, not a pass of this loop.
        // Only the outermost loop counts per page.
        let pages = here.state.pages;
        let paged = |l: &Loop| {
            pages > l.pages
                && paths.loops.iter().any(|o| {
                    o.id != l.id
                        && o.pages > l.pages
                        && o.places.len() < l.places.len()
                        && l.places.starts_with(&o.places)
                })
        };
        let paged: Vec<LoopId> = paths.loops.iter().filter(|l| paged(l)).map(|l| l.id).collect();
        let paged_meet = paths.loops.iter().any(|l| l.id == id && reentry(l) && paged.contains(&l.id));
        let reentry = |l: &Loop| reentry(l) && !paged.contains(&l.id);
        // A summarized loop met again inside its own levels stops the path, unless the summary's own path meets it:
        // then it is summarized again at once, as the first summary already widened what the loop writes. Each further
        // meeting unwinds one more token level below the entry, never a file.
        if self.cfg.verbose >= 4 && !here.state.summary_of.is_empty() {
            crate::util::progress::note!(
                "satex: head \\{} {span:?} at {depth:?} with summaries {:?}, stopped {:?}",
                self.name(by),
                here.state.summary_of.contains(&id),
                paths.stopped.iter().map(|l| (l.id == id, reentry(l))).collect::<Vec<_>>()
            );
        }
        if here.state.summary_of.contains(&id)
            && let Some(l) = paths.stopped.iter().position(reentry)
        {
            if !std::mem::replace(&mut paths.stopped[l].rerun, true) {
                return Next::Many(outcomes);
            }
            let entry = paths.stopped[l].depth;
            let exits = paths.waiting().any(|p| p.state.summary_of.contains(&id));
            paths.stopped[l].passes += 1;
            // Unwind to the entry, never below: callers' frames hold their closers (`\fi`, `\endgroup`) and the code
            // after the loop.
            let progress = here.key.progress;
            self.resume_config(&fork, here);
            if self.exits_carry(paths, &fork, l, progress, span) {
                return Next::None;
            }
            let before = (self.input.iter().filter_map(place).count(), self.conds.len(), self.env.depth());
            self.unwind(entry, span);
            // Nothing was unwound (the source is on top). Reading one more unknown would reach this head with nothing
            // read, so the branch runs like any other.
            if before == (self.input.iter().filter_map(place).count(), self.conds.len(), self.env.depth()) {
                // Already at the entry. A path after the summary carrying the continuation covers this pass. After
                // `widen_after` meetings this path is the continuation itself, so it is widened and cut
                // ([`Machine::end_covered`]).
                if exits || paths.stopped[l].passes > widen_after {
                    let here = self.save_config(&fork, false);
                    return self.end_covered(paths, &fork, l, here, span, depth);
                }
                return Next::Many(outcomes);
            }
            self.approximated = true;
            self.taint_after_cut();
            self.read_unknown(span);
            return self.explore(paths, false);
        }
        if let Some(l) = paths.stopped.iter().position(reentry) {
            // A pass of an already summarized loop, past its summary path. What it wrote becomes unknown on every waiting path
            // (which carry the summary's continuation), then it ends.
            return self.end_covered(paths, &fork, l, here, span, depth);
        }
        // A fresh entry (a later call, not a pass) restarts the pass count, but only `limits.loop_entries` times per point.
        // After that every entry is a re-entry, so every point is summarized after finitely many passes. An entry belongs to
        // the path descending from it, or to one sharing its input but for the last level. Other input (a sibling path's next
        // call) is no pass: it enters afresh.
        let mine = here.state.loop_bounds.get(&id);
        // Levels are compared by their text: a sibling path holds its own copy of a list.
        let syms = self.typed_syms();
        let alike = |a: &Place, b: &Place| same_place(a, b, &crate::engine::env::typed!(self, syms));
        let shared = |l: &Loop| l.places.iter().zip(&here.key.places).take_while(|(a, b)| alike(a, b)).count();
        let own = |l: &Loop| l.id == id && mine.is_some_and(|b| b.1.0 == l.recent);
        let belongs = |l: &Loop| own(l) || (l.id == id && shared(l) + 1 >= l.places.len());
        let copied = copies && paths.loops.iter().any(|l| belongs(l) && reentry_by(l, false));
        // Forget entries whose call ended: they are never unwound to.
        paths.loops.retain(|l| !belongs(l) || reentry(l));
        let entered = paths.loops.iter().position(own).or_else(|| paths.loops.iter().position(belongs));
        let fresh = entered.is_none();
        // An arrival whose input is the entry's but for its last level or two was called again from the entry's own
        // text: a pass, also on a path that parted before the head was first met. At the very place it is a twin, a
        // call through other calls is another call. Where the text left to read is bounded, each loop shrinks along its
        // own path, so such an arrival is a path side by side. A summary's continuation is unknown text read alike, so
        // it bounds nothing apart.
        let bound = self.pass_bound(&here.state.input, &here.state.streams);
        let unbounded = bound as u32 == u32::MAX && self.levels_bound(&here.state.input, true).is_none();
        let near = entered.map(|l| &paths.loops[l]).is_some_and(|l| {
            let (n, same) = (l.places.len(), shared(l));
            let twin = same == n && l.top.as_ref().zip(here.key.places.get(n)).is_some_and(|((_, at), p)| alike(at, p));
            here.key.places.len() == n + 1 && same + 1 >= n && !twin && unbounded
        });
        if fresh && copied {
            *self.scratch.loop_copies.entry(id).or_default() += 1;
        }
        let counts = self.scratch.loop_summaries.entry(id).or_default();
        counts.1 += u32::from(fresh && !paged_meet);
        let (summaries, capped) = (counts.0, counts.1 > u32::from(self.cfg.limits.loop_entries));
        if !capped {
            paths.stopped.retain(|l| l.id != id);
        }
        // Already summarized in another drive: cut at the first re-entry.
        let k = match summaries > 0 {
            true => 1,
            false => widen_after.max(1),
        };
        let entry = entered.map(|l| &paths.loops[l]).map(|l| (l.depth.0, l.depth.1, l.passes));
        // Passes are counted along the path: one that descends from an arm of
        // this entry made a pass, a sibling that only arrives here made none.
        let mut of = (self.env.assignments, 0);
        // The one notion of a pass, for every rule that counts them: this arrival
        // descends from the entry, or was called again from its own text. Only
        // passes are widened as a loop or summarized. Other arrivals join.
        let mut pass = capped;
        let forced = match entered {
            Some(l) => {
                let (joined, _) = self.join_passes(&fork, &paths.loops[l].joined, &here, None, true);
                // A pass with strictly less left to read (stream lines, then bounded text) is not counted: such loops
                // end by construction, with every state exact.
                let before = mine.and_then(|b| b.0);
                self.compare_bounds(before, bound);
                let shrinks = before.is_some_and(|a| bound < a);
                let l = &mut paths.loops[l];
                let own = mine.filter(|_| own(l)).map(|b| b.1.1 + u32::from(!shrinks));
                of = (l.recent, own.unwrap_or(0));
                l.pages = pages;
                // The deepest pass any path made. Once one made `k`, later passes are past it, however few its own path
                // made.
                l.passes = l.passes.max(of.1);
                l.arrivals += u32::from(near && !shrinks);
                l.joined = joined;
                pass = !shrinks && (own.is_some() || near);
                pass && ((own.is_some() && l.passes >= k) || (near && l.arrivals >= k))
            }
            None => {
                let below = levels.len().saturating_sub(1);
                let places: Vec<Place> = here.state.input.iter().filter_map(place).take(below).collect();
                let top = levels.get(below).cloned().zip(here.state.input.iter().filter_map(place).nth(below));
                let levels = levels[..below].to_vec();
                let joined = here.clone_config();
                paths.loops.push_back(Loop {
                    id,
                    depth,
                    passes: 0,
                    arrivals: 0,
                    pages,
                    recent: of.0,
                    levels,
                    places,
                    top,
                    entry: here.env.clone(),
                    joined,
                    rerun: false,
                    summed: 0,
                    made: here.state.scans.last().filter(|a| a.name.is_none() && a.number.is_none()).map(Accum::len),
                });
                keep_last(&mut paths.loops, self.limits.loop_heads);
                capped
            }
        };
        // The arms carry the pass on, and so does a join made here, run again from the head.
        let mut here = here;
        // States that share one table share the new one too, so their join compares nothing.
        let (was, mut now) = (here.state.loop_bounds.clone(), here.state.loop_bounds.clone());
        now.insert(id, Some(bound), of);
        for state in outcomes.iter_mut().map(|c| &mut c.state).chain([&mut here.state]) {
            match state.loop_bounds.same(&was) {
                true => state.loop_bounds = now.clone(),
                false => state.loop_bounds.insert(id, Some(bound), of),
            }
        }
        // A path differing from a head in code it still runs (pgfmath with or without a unary minus on its stack) is a
        // separate head. Past `limits.heads_apart` such heads at one place they are joined. On a new page the enclosing
        // loop's head joins the passes, so heads from earlier pages are dropped.
        if paged_meet {
            paths.heads.retain(|h| !same(h));
        }
        let crowded = paths.heads.iter().filter(|h| same(h)).count() >= usize::from(self.limits.heads_apart);
        let mut fits: Vec<bool> = {
            let typed = crate::engine::env::typed!(self, syms);
            let slot = |sym: Sym| self.name(sym).starts_with(|c: char| c < ' ');
            // Only compare heads at this place. Comparing bindings is costly.
            paths
                .heads
                .iter()
                .map(|h| same(h) && (crowded || data_apart(&h.config, &here, &typed, &slot, &self.env.walked)))
                .collect()
        };
        // Forced, with no separate head matching exactly: join all heads here. A join that converges by widening needs
        // no summary.
        if forced && !paths.heads.iter().zip(&fits).any(|(h, f)| *f && h.config.key == here.key) {
            fits = paths.heads.iter().map(same).collect();
        }
        // Forced, and a head here differs only by fewer groups of one kind: widen both to "any number of them" from
        // where they differ (stacks as intervals), so the passes meet.
        for (h, _) in paths.heads.iter_mut().zip(&fits).filter(|(h, f)| forced && **f && same(h)) {
            if let Some((head, widened)) = self.widen_stacks(&fork, &h.config, &here) {
                (h.config, here) = (head, widened);
                break;
            }
        }
        let is_fi =
            |tok: Tok| matches!(tok, Tok::Cs(s) if matches!(self.env.meaning(s), Meaning::Primitive(Primitive::Fi)));
        let here_bare = entry.and_then(|e| fi_tail(&here.key, (e.0, e.1), &is_fi));
        let bare = |k: &Key| entry.and_then(|e| fi_tail(k, (e.0, e.1), &is_fi)).unwrap_or_else(|| k.clone());
        // A tail call from an `\else` arm re-enters under frames holding only `\fi`, so keys are also compared without
        // them.
        let heads = || paths.heads.iter().enumerate().filter(|(i, _)| fits[*i]);
        let exact = heads().find(|(_, h)| same(h) && h.config.key == here.key).map(|(i, _)| i).or_else(|| {
            let b = here_bare.as_ref()?;
            heads().find(|(_, h)| same(h) && bare(&h.config.key) == *b).map(|(i, _)| i)
        });
        let folded_exact = exact.is_some_and(|h| paths.heads[h].config.key != here.key);
        // Heads differing only in digits (a counter in the argument, as in `\__flag_height_loop:wN`) are one head with
        // the digits unknown ([`widen_input`]). Other differences make new heads.
        let typed = crate::engine::env::typed!(self, syms);
        let alike = exact
            .is_none()
            .then(|| heads().find(|(_, h)| same(h) && alike_places(&h.config.key, &here.key, &typed)).map(|(i, _)| i))
            .flatten();
        let folded_alike = alike.is_none() && exact.is_none() && here_bare.is_some();
        let alike = alike.or_else(|| {
            let b = here_bare.as_ref().filter(|_| exact.is_none())?;
            heads().find(|(_, h)| same(h) && alike_places(&bare(&h.config.key), b, &typed)).map(|(i, _)| i)
        });
        let folded = folded_exact || (folded_alike && alike.is_some());
        // Alike after dropping the `\fi` tail means the fixpoint is reached, so force now.
        let forced = forced || (folded && entry.is_some_and(|e| e.2 >= 1));
        let (forced_new, forced_join) = (forced, forced);
        // The input the head is compared with: this path's, without its `\fi` tail.
        let here_input = match folded {
            true => fi_frames_dropped(&here.state.input, entry.map_or(0, |e| e.0), &is_fi),
            false => here.state.input.clone(),
        };
        // Heads at one place whose token lists differ in more than digits (an argument growing every pass): after
        // `widen_after` of them, a pass treats the newest as the same head with its input widened. Calls from other
        // places are no passes. A head holding more bounded text is an earlier pass of a loop that ends by
        // construction: neither kin nor deeper.
        self.compare_bounds(paths.heads.iter().filter(|h| same(h)).map(|h| h.bound), bound);
        let shrunk = |h: &Head| bound < h.bound;
        let kin = |h: &Head| {
            let (a, b) = (&h.config.key, &here.key);
            let text = |p: &Place| matches!(p, Place::Tokens(..) | Place::Returned(..));
            same(h)
                && !shrunk(h)
                && (&a.conds, &a.groups, &a.scans) == (&b.conds, &b.groups, &b.scans)
                && a.places.len() == b.places.len()
                && a.places.iter().zip(&b.places).all(|(x, y)| x == y || (text(x) && text(y)))
        };
        let alike = alike.or_else(|| {
            let kins = if pass && exact.is_none() { heads().filter(|(_, h)| kin(h)).count() } else { 0 };
            (kins > usize::from(self.limits.widen_after))
                .then(|| heads().rfind(|(_, h)| kin(h)).map(|(i, _)| i))
                .flatten()
        });
        // Whether widening grew the head's input: what it reads next is then not covered yet.
        let mut input_grew = false;
        let (h, here) = match (exact, alike) {
            (Some(h), _) => (h, here),
            (None, Some(h)) => {
                let widen = paths.heads[h].passes >= widen_after || !self.site_affords(span);
                match self.widen_input(&paths.heads[h].config.state.input, &here_input, span, widen, true) {
                    Some(input) => {
                        let head = &mut paths.heads[h];
                        let widened = Config::new(
                            PathState { input: input.clone(), ..head.config.state.clone() },
                            head.config.env.clone(),
                            false,
                        );
                        input_grew = widened.key.places != head.config.key.places;
                        head.config = widened;
                        head.bound = bound;
                        (h, Config::new(PathState { input, ..here.state }, here.env, false))
                    }
                    None => (usize::MAX, here),
                }
            }
            (None, None) => (usize::MAX, here),
        };
        // A summary runs the body once more from the widened state, unless a scan is in progress (that drive would
        // summarize again).
        let cut = !here.key.scans.is_empty();
        if forced_new && (h == usize::MAX || (!folded && paths.heads[h].config.key != here.key)) {
            return self.summarize(paths, &fork, here, id, span, by, cut);
        }
        if h == usize::MAX {
            // Met again above its own input: a recursion. Every frame below the one it ran from is still there, as it
            // was or read further (expl3's `TF` tests return before their arm calls again).
            let deeper = |h: &Head| {
                let below = &h.config.key.places[..h.config.key.places.len().saturating_sub(1)];
                same(h)
                    && !shrunk(h)
                    && h.config.key.places.len() < here.key.places.len()
                    && below.iter().zip(&here.key.places).all(|(x, y)| x == y || further(x, y))
            };
            if let Some(level) = paths
                .heads
                .iter()
                .filter(|h| deeper(h))
                .nth(usize::from(self.limits.recursion_depth))
                .and_then(|_| paths.heads.iter().rposition(deeper))
            {
                // Widen: join the deepest level's state into this one. The call it made, with every level below,
                // expands to unknown text.
                self.diagnose(
                    Severity::Imprecision,
                    "recursion-widened",
                    span,
                    format!(
                        "\\{} decides a recursion and could not be decided. Its deeper levels are widened",
                        self.name(by)
                    ),
                );
                if self.cfg.verbose >= 4 {
                    let places: Vec<String> = here.key.places.iter().map(|p| self.describe_place(p)).collect();
                    crate::util::progress::note!("satex: recursion widened at {span:?}, input: {places:#?}");
                }
                let depth = paths.heads[level].config.key.places.len();
                let (joined, _) = self.join_passes(&fork, &paths.heads[level].config, &here, Some(Reach::Havoc), false);
                self.resume_config(&fork, Config::new(here.state, joined.env, false));
                let mut dropped = Vec::new();
                while self.input.iter().filter_map(place).count() > depth {
                    self.drop_list(&mut dropped);
                }
                self.may_run_dropped(&dropped, 0, &[], span);
                self.scratch.summarized.insert(span);
                self.read_unknown(span);
                // Every path cut here joins one widened summary, so the cuts reach a fixpoint.
                let cut = self.save_config(&fork, false);
                let typed = crate::engine::env::typed!(self, syms);
                let met = paths
                    .cut
                    .iter()
                    .position(|(at, c)| *at == span && (c.key == cut.key || alike_places(&c.key, &cut.key, &typed)));
                let Some(i) = met else {
                    paths.cut.push((span, cut));
                    return self.explore(paths, false);
                };
                let (mut cut, mut grew) = (cut, false);
                if paths.cut[i].1.key != cut.key {
                    let Some(input) = self.widen_input(&paths.cut[i].1.state.input, &cut.state.input, span, true, true)
                    else {
                        paths.cut.push((span, cut));
                        return self.explore(paths, false);
                    };
                    let old = &paths.cut[i].1;
                    let summary =
                        Config::new(PathState { input: input.clone(), ..old.state.clone() }, old.env.clone(), false);
                    grew = summary.key.places != old.key.places;
                    paths.cut[i].1 = summary;
                    cut = Config::new(PathState { input, ..cut.state }, cut.env, false);
                }
                let (joined, growth) = self.join_passes(&fork, &paths.cut[i].1, &cut, Some(Reach::Havoc), false);
                let growth =
                    Growth { parts: [growth.parts, if grew { vec!["input"] } else { vec![] }].concat(), ..growth };
                if !growth.any() {
                    return Next::None;
                }
                paths.cut[i].1 = Config::new(joined.state.clone(), joined.env.clone(), false);
                self.resume_config(&fork, joined);
                return self.explore(paths, false);
            }
            // Drop heads every path has read past. Source progress alone never retires a head, since hook code runs
            // without reading source.
            let typed = crate::engine::env::typed!(self, syms);
            let live = |h: &Head| {
                let on = |key: &Key| !left(&h.config.key, key, &typed);
                on(&here.key) || paths.parked.iter().chain(&paths.arrived).any(|p| on(&p.key))
            };
            paths.heads.retain(|h| h.progress >= progress && live(h));
            paths.heads.push_back(Head { span, progress, config: here, passes: 0, arrivals: 0, bound });
            keep_last(&mut paths.heads, self.limits.loop_heads);
            self.out.loop_heads = self.out.loop_heads.max(paths.heads.len());
            return Next::Many(outcomes);
        }
        // A pass forced by the pass count is first joined with widening. If that adds nothing, the loop is at its
        // fixpoint, or one more widened pass reaches it. Only a loop that keeps growing is summarized. Paths that only
        // arrive join exactly, until `limits.heads_apart` of them did.
        let crowd = paths.heads[h].arrivals >= u32::from(self.limits.heads_apart);
        let widen = paths.heads[h].passes >= widen_after || forced_join || crowd || !self.site_affords(span);
        // After a join at the head, the next pass runs from the join ([`Reach::Joined`]).
        let reach = widen.then_some(Reach::Joined);
        let (joined, mut growth) = self.join_passes(&fork, &paths.heads[h].config, &here, reach, !widen);
        if input_grew {
            growth.parts.push("input");
        }
        // The head ran on its join's arms ([`crate::engine::env::Corr`]). A pass matching none of them is not covered,
        // even if the join contains it.
        if !self.env.covers(&fork, &paths.heads[h].config.env, &here.env) {
            growth.parts.push("arms");
        }
        if !growth.any() {
            return Next::None;
        }
        let forced_join = forced_join && paths.heads[h].passes > widen_after;
        // Still growing despite widening: the widening does not converge, so the loop is summarized (forced
        // convergence).
        let diverges = pass && widen && paths.heads[h].passes >= widen_after.saturating_mul(2);
        if forced_join || (diverges && paths.loops.iter().any(|l| l.id == id)) {
            return self.summarize(paths, &fork, here, id, span, by, cut);
        }
        if self.cfg.verbose >= 4 && widen {
            let names: Vec<&str> = growth.slots.iter().take(8).map(|&sym| self.name(sym)).collect();
            crate::util::progress::note!(
                "satex: the loop at {span:?} still grows when widened: {names:?} {:?}",
                growth.parts
            );
        }
        if widen && self.cfg.trace {
            self.trace_widening(&fork, by, span, (&paths.heads[h].config.env, &here.env, &joined.env), &growth.slots);
        }
        let head = &mut paths.heads[h];
        head.passes += u32::from(pass);
        head.arrivals += 1;
        head.bound = bound;
        head.config = Config::new(joined.state.clone(), joined.env.clone(), false);
        let widened = if widen { ", widened" } else { "" };
        self.diagnose(
            Severity::Imprecision,
            "undecided-loop",
            span,
            format!(
                "\\{} decides a loop and could not be decided. Every number of passes is joined{widened}",
                self.name(by)
            ),
        );
        self.resume_config(&fork, joined);
        self.explore(paths, false)
    }

    /// A `widen` trace event per number the head's join widened: what the head held ∇ what the pass
    /// brought = what it holds now, a bound that stayed kept.
    fn trace_widening(
        &mut self,
        fork: &Fork,
        by: Sym,
        span: Span,
        (head, pass, now): (&PathEnv, &PathEnv, &PathEnv),
        slots: &[Sym],
    ) {
        let held = |m: &Self, e: &PathEnv, s: Sym| {
            let b = e.slots.get(&s.0).map_or_else(|| m.env.at_fork(fork, s.0), |(b, _)| b.clone())?;
            let (_, n) = b.value.num()?;
            Some(if n.lo == n.hi { n.lo.to_string() } else { format!("{}..{}", n.lo, n.hi) })
        };
        for &s in slots {
            let [Some(a), Some(b), Some(c)] = [head, pass, now].map(|e| held(self, e, s)) else { continue };
            let name = self.name(s).trim_start_matches(|c: char| c < ' ').to_string();
            self.record_with(Step::Widen, by, span, || Some(format!("{name} {a} ∇ {b} = {c}")));
        }
    }

    /// Two paths at one place that differ only in how many groups or conditionals of one kind they have open above a
    /// common base. Both are widened to "any number of that kind" from there (stacks as intervals,
    /// [`crate::engine::env::PathEnv::many_from`]). Only for groups opened since the fork, plain ones with the same
    /// tokens waiting.
    fn widen_stacks(&mut self, fork: &Fork, a: &Config, b: &Config) -> Option<(Config, Config)> {
        let (x, y) = (&a.key, &b.key);
        if (x.progress, &x.places, &x.scans) != (y.progress, &y.places, &y.scans)
            || (x.conds == y.conds && x.groups == y.groups)
        {
            return None;
        }
        let groups = match x.groups == y.groups {
            true => None,
            false => {
                let (ga, gb) = (a.env.groups(), b.env.groups());
                let (ma, mb) = (a.env.group_marks(), b.env.group_marks());
                // Shared groups lie below the difference. Innermost groups opened by the same code on both (a macro's
                // own group, met by sibling paths) stay above it.
                let shared = ma.iter().zip(&mb).take_while(|(p, q)| p.0 == q.0).count();
                let (na, nb) = (ga.len() - shared, gb.len() - shared);
                let same = |k: usize| {
                    let (i, j) = (ga.len() - 1 - k, gb.len() - 1 - k);
                    ma[i].1 == mb[j].1 && ga[i] == gb[j]
                };
                let top = (0..na.min(nb)).take_while(|&k| same(k)).count();
                let (la, lb) = (ga.len() - top, gb.len() - top);
                let (from, kind) = many_from(&x.groups[..la], &y.groups[..lb])?;
                let after = ga.get(from).or(gb.get(from)).map(|g| g.2.clone()).unwrap_or_default();
                let fits = from >= fork.depth()
                    && ga[from..la].iter().chain(&gb[from..lb]).all(|g| g.2 == after)
                    && a.env.plain_from(from)
                    && b.env.plain_from(from);
                let waiting = if la > from { a.env.after_at(from) } else { b.env.after_at(from) };
                Some(fits.then(|| (from, [la, lb], kind, waiting, self.env.next_group_id()))?)
            }
        };
        let conds = match x.conds == y.conds {
            true => None,
            false => {
                let (from, _) = many_from(&x.conds, &y.conds)?;
                let frame = a.state.conds.get(from).or(b.state.conds.get(from))?.clone();
                let kind = |c: &[CondFrame]| c[from.min(c.len())..].iter().all(|f| f.kind == frame.kind);
                Some((kind(&a.state.conds) && kind(&b.state.conds)).then_some((from, frame))?)
            }
        };
        if let Some((from, to, ..)) = &groups {
            self.env.merge_recent(from + 1, to[0].max(to[1]));
        }
        let widen = |c: &Config, side: usize| {
            let mut env = c.env.clone();
            if let Some((from, to, kind, waiting, id)) = &groups {
                env.many_from(*from, to[side], *kind, waiting, *id, &self.env.walked);
            }
            let mut state = c.state.clone();
            if let Some((from, frame)) = &conds {
                let frames = Rc::make_mut(&mut state.conds);
                let deps = frames.iter().skip(from + 1).filter(|f| f.dep).count();
                match frames.get_mut(*from) {
                    Some(f) => f.many = true,
                    None => frames.push(CondFrame { many: true, dep: false, ..frame.clone() }),
                }
                frames.truncate(from + 1);
                let cds = Rc::make_mut(&mut state.cds);
                cds.truncate(cds.len().saturating_sub(deps));
            }
            Config::new(state, env, c.ended)
        };
        Some((widen(a, 0), widen(b, 1)))
    }

    /// Summarizes a loop met `widen_after` times. What it wrote becomes
    /// unknown, and its body runs once more from there (with `cut`, it is cut
    /// right away). Then its input unwinds to the entry and reads one unknown
    /// token, and the conditionals and groups it opened are assumed closed.
    /// If met again in this drive, the path stops.
    #[allow(clippy::too_many_arguments)]
    fn summarize(
        &mut self,
        paths: &mut Paths,
        fork: &Fork,
        here: Config,
        id: LoopId,
        span: Span,
        by: Sym,
        cut: bool,
    ) -> Next {
        // The entry of this path's lineage.
        let stamp = here.state.loop_bounds.get(&id).map(|b| b.1.0);
        let of_id = |l: &Loop| l.id == id;
        let entry = paths.loops.iter().position(|l| of_id(l) && Some(l.recent) == stamp);
        let Some(l) = entry.or_else(|| paths.loops.iter().position(of_id)) else { return Next::None };
        let mut summarized = paths.loops.swap_remove_back(l).expect("found above");
        let depth = summarized.depth;
        if self.cfg.verbose >= 4 {
            crate::util::progress::note!(
                "satex: loop \\{} at {span:?} summarized, entered at {depth:?}",
                self.name(by)
            );
        }
        self.scratch.loop_summaries.entry(id).or_default().0 += 1;
        // Join and widen the states the passes started in. A name they agree on keeps its value; one they differ in may
        // hold any of their values or more. `here` goes first, as the summary continues in its groups. Without `cut`,
        // the body runs once more from this join, and what that pass writes is widened when it meets the loop again
        // ([`Machine::end_covered`], [`Reach::Joined`]). With `cut`, no pass runs.
        let reach = if cut { Reach::Havoc } else { Reach::Joined };
        let (joined, _) = self.join_passes(fork, &here, &summarized.joined, Some(reach), true);
        // Names the first pass and this one disagree on are unknown after the skipped passes. The passes may not have
        // met a head to widen at (each deeper in conditionals or groups), so their join lists only the values seen so
        // far.
        summarized.joined = here.clone_config();
        summarized.summed = self.env.assignments;
        let since = summarized.recent;
        let began = summarized.entry.clone();
        let written = here.env.differing_over(&began, |s| Some(self.env.at_fork(fork, s)), &self.env.walked);
        paths.stopped.push_back(summarized);
        keep_last(&mut paths.stopped, self.limits.loop_heads);
        self.resume_config(fork, Config::new(here.state, joined.env, false));
        // A bound no pass changed stays. One that changed is widened to its end.
        let syms = self.typed_syms();
        self.env.widen(&written, Some((&began, fork)), since, &crate::engine::env::typed!(self, syms));
        self.mint();
        let here = self.save_config(fork, false);
        let env = here.env.clone();
        self.cut_loop(paths, fork, here, env, id, depth, span, by, cut)
    }

    /// Called when a pass of an already summarized loop is met again, past its summary path. What this pass wrote
    /// becomes unknown on every waiting path (they carry the summary's continuation). Then the pass ends.
    fn end_covered(
        &mut self,
        paths: &mut Paths,
        fork: &Fork,
        l: usize,
        here: Config,
        span: Span,
        depth: (usize, usize, usize),
    ) -> Next {
        // A name the pass wrote but certainly restored to the summary's value (a nesting depth up and down again) keeps
        // it. An unknown or joined value equal to the summary's does not count: it may stand for something else, with
        // the names it correlates with.
        let summary = paths.stopped[l].joined.env.clone();
        let differ: std::collections::HashSet<Sym> = self
            .env
            .path(fork)
            .differing_over(&summary, |s| Some(self.env.at_fork(fork, s)), &self.env.walked)
            .into_iter()
            .collect();
        let since = paths.stopped[l].recent;
        let mut written = self.env.recent_since(since);
        written.retain(|s| differ.contains(s) || !self.env.slot(*s).is_some_and(|b| b.certain));
        let syms = self.typed_syms();
        if self.cfg.verbose >= 4 {
            crate::util::progress::note!("satex: loop at {span:?} met again at {depth:?}, covered by its summary");
        }
        // No waiting path continued past the summary (it ended, or they are other arms). So this pass is the only
        // continuation: it is cut, widened, and continues with an unknown token.
        let id = paths.stopped[l].id;
        let carried = paths.waiting().any(|p| p.state.summary_of.contains(&id));
        if !carried {
            let mut entry = paths.stopped[l].depth;
            // Met again at a head cut since source was last read, with the same text left: the cuts left the text that
            // leads back here. Each such meeting drops one more input level. When only source is left, the line is
            // skipped. Heads of one loop may take turns (an `\if` in a loop's body that also calls it), so any head
            // counts.
            let (progress, at) = (here.key.progress, (span, here.key.places.clone()));
            let again = match &mut self.scratch.recut {
                Some((p, heads, k)) if *p == progress => {
                    match heads.contains(&at) {
                        true => *k += 1,
                        false => heads.push_back(at),
                    }
                    keep_last(heads, self.limits.loop_heads);
                    *k
                }
                recut => {
                    *recut = Some((progress, [at].into(), 0));
                    0
                }
            };
            entry.0 = entry.0.min(depth.0).saturating_sub(again as usize);
            // On the path that runs on, else the line stays to be read.
            self.resume_config(fork, here);
            if again > 0
                && entry.0
                    < self.input.iter().filter(|f| matches!(f, Frame::File { .. } | Frame::Pseudo { .. })).count()
            {
                let at = self.position_span();
                self.skip_line(at);
            }
            self.env.widen(&written, Some((&summary, fork)), since, &crate::engine::env::typed!(self, syms));
            self.mint();
            let here = self.save_config(fork, false);
            let env = here.env.clone();
            return self.cut_loop(paths, fork, here, env, id, entry, span, id.1, true);
        }
        for c in paths.parked.iter_mut().chain(&mut paths.arrived).chain(&mut paths.done) {
            let ended = c.ended;
            let carries = c.state.summary_of.contains(&id) && c.key.groups.len() <= here.key.groups.len();
            self.resume_config(fork, c.clone_config());
            // The summary's path comes after every pass, so code it wrote since (a dispatching `\next`) stays. In a
            // group opened since, the saved code is older and is widened.
            let after = paths.stopped[l].summed;
            let data: Vec<Sym> = (written.iter().copied())
                .filter(|&s| {
                    !carries
                        || self.env.stamp_of(s) <= after
                        || !self.env.slot(s).is_some_and(crate::engine::env::is_code)
                })
                .collect();
            self.env.widen(&data, Some((&summary, fork)), since, &crate::engine::env::typed!(self, syms));
            self.mint();
            self.wild.union(&here.state.wild, self.env.sets.meanings);
            *c = self.save_config(fork, ended);
        }
        self.resume_config(fork, here);
        Next::None
    }

    /// Cuts a loop the verification pass did not close. If a pass already
    /// left it, continue there ([`Machine::exits_carry`]). Otherwise its
    /// input unwinds to the entry and reads one unknown token.
    #[allow(clippy::too_many_arguments)]
    fn cut_loop(
        &mut self,
        paths: &mut Paths,
        fork: &Fork,
        here: Config,
        env: PathEnv,
        id: LoopId,
        depth: (usize, usize, usize),
        span: Span,
        by: Sym,
        cut: bool,
    ) -> Next {
        let progress = here.key.progress;
        self.resume_config(fork, Config::new(here.state, env, false));
        let l = paths.stopped.iter().rposition(|l| l.id == id);
        let carried = cut && l.is_some_and(|l| self.exits_carry(paths, fork, l, progress, span));
        let dropped = cut && !carried && self.unwind(depth, span);
        self.diagnose(
            Severity::Imprecision,
            "recursion-widened",
            span,
            format!(
                "\\{} decides a loop met {} times. It is summarized, so what it writes may hold anything",
                self.name(by),
                self.limits.widen_after
            ),
        );
        self.approximated = true;
        self.taint_after_cut();
        self.scratch.summarized.insert(span);
        if !self.scratch.summary_of.contains(&id) {
            Rc::make_mut(&mut self.scratch.summary_of).push(id);
        }
        if carried {
            return Next::None;
        }
        // The unknown token stands for the text the cut dropped. Outside a text scan, with nothing dropped, it would
        // add a token no run has: the path runs on from the widened state instead. In a text scan it stands for the
        // rest of that text.
        let text = matches!(self.unit, Unit::Body { .. } | Unit::Expand);
        if cut && (text || dropped) {
            self.read_unknown_from(span, !dropped);
        }
        self.explore(paths, false)
    }

    /// Finds paths that left stopped loop `l` by ending the text scan it ran in (its `}` from `\prg_break_point: }` or
    /// the loop's own code). The summary continues there, with what the loop writes and what the scan produced since
    /// the entry unknown. Returns whether any did.
    fn exits_carry(&mut self, paths: &mut Paths, fork: &Fork, l: usize, progress: u64, span: Span) -> bool {
        let Some(made) = paths.stopped[l].made else { return false };
        let id = paths.stopped[l].id;
        let made_toks = |a: &Accum| a.to_vec().into_iter().take(made).map(|t| t.tok).collect::<Vec<_>>();
        let before = self.scans.last().map(made_toks);
        let exits: Vec<usize> = (0..paths.done.len())
            .filter(|&i| {
                let c = &paths.done[i];
                c.key.progress == progress
                    && c.state.loop_bounds.contains(&id)
                    && c.state.scans.last().map(made_toks) == before
            })
            .collect();
        if exits.is_empty() {
            return false;
        }
        let (entry, since) = (paths.stopped[l].entry.clone(), paths.stopped[l].recent);
        let summary = self.save_config(fork, false);
        // What the passes wrote: as the summary widens ([`Machine::summarize`]).
        let written = summary.env.differing_over(&entry, |s| Some(self.env.at_fork(fork, s)), &self.env.walked);
        let unknown = self.unknown_text(Unk::Any, span);
        let syms = self.typed_syms();
        for i in exits {
            self.resume_config(fork, paths.done[i].clone_config());
            self.env.widen(&written, Some((&entry, fork)), since, &crate::engine::env::typed!(self, syms));
            self.mint();
            self.wild.union(&summary.state.wild, self.env.sets.meanings);
            if let Some(acc) = self.scans.last_mut() {
                acc.widen_from(made, unknown);
            }
            if !self.scratch.summary_of.contains(&id) {
                Rc::make_mut(&mut self.scratch.summary_of).push(id);
            }
            paths.done[i] = self.save_config(fork, false);
        }
        self.resume_config(fork, summary);
        true
    }

    /// How many conditionals and groups `t` closes, less those it opens.
    /// `memo` holds the macros counted already: one per text whose meanings stay.
    pub(super) fn closing(&self, t: &Token, memo: &mut Closing) -> (i64, i64) {
        self.closing_in(t, &mut Vec::new(), memo)
    }

    /// Charges `n` texts a walk opens: whether the step's walks stay within `limits.walk_texts`. Walks through macro
    /// bodies or one-of texts pay here, so their work counts against the line ([`Machine::charge`]). Past the budget,
    /// the walk over-approximates.
    pub(crate) fn walk(&self, n: usize) -> bool {
        self.env.walked.spend(n, self.limits.walk_texts)
    }

    /// [`Machine::closing`], looking through parameterless macros (`\close` for `\endgroup`) not already in `seen`.
    /// Each macro is counted once (`memo`): a body naming one macro many times (acmart's `\@currentaffiliation`, grown
    /// per `\and`) was walked once per path, exponentially.
    fn closing_in(&self, t: &Token, seen: &mut Vec<Sym>, memo: &mut Closing) -> (i64, i64) {
        use crate::engine::builtins::Primitive as P;
        let char_group = |cat: crate::engine::tex::Catcode| match cat {
            crate::engine::tex::Catcode::Begin => (0, -1),
            crate::engine::tex::Catcode::End => (0, 1),
            _ => (0, 0),
        };
        match t.tok {
            Tok::Chr(_, cat) => char_group(cat),
            Tok::Cs(sym) => match self.env.meaning(sym) {
                Meaning::Primitive(P::Fi) => (1, 0),
                Meaning::Primitive(P::If(_)) => (-1, 0),
                Meaning::Primitive(P::BeginGroup) => (0, -1),
                Meaning::Primitive(P::EndGroup) => (0, 1),
                Meaning::Char(_, cat) => char_group(cat),
                Meaning::Macro(m) if m.parameter_text.items.is_empty() && !seen.contains(&sym) => {
                    if let Some(&known) = memo.get(&sym) {
                        return known;
                    }
                    // Paid, never cut: a cut would miscount.
                    self.walk(1);
                    seen.push(sym);
                    let mut sum = (0, 0);
                    for t in m.replacement_text.iter() {
                        let (a, b) = self.closing_in(t, seen, memo);
                        sum = (sum.0 + a, sum.1 + b);
                    }
                    seen.pop();
                    memo.insert(sym, sum);
                    sum
                }
                _ => (0, 0),
            },
            _ => (0, 0),
        }
    }

    /// Drops the token lists above `depth.0` input levels (never source text)
    /// and closes what they opened: the conditionals and groups opened since
    /// the lowest dropped list was pushed ([`Machine::close_since`]). If no
    /// list was dropped, those above `depth.1` conditionals and `depth.2` groups. Returns whether one was.
    pub(super) fn unwind(&mut self, depth: (usize, usize, usize), span: Span) -> bool {
        self.soften_call_recs();
        let (mut at, mut dropped) = (None, Vec::new());
        while self.input.iter().filter_map(place).count() > depth.0
            && matches!(self.input.last(), Some(Frame::Tokens { .. } | Frame::Returned(_)))
        {
            at = lower(at, self.input.last());
            self.drop_list(&mut dropped);
        }
        self.mark_cut_scans();
        self.keep_braces(&dropped);
        // What the dropped text closes itself is what running it would do, so it is no assumption.
        let memo = &mut Closing::default();
        let closes = dropped.iter().map(|t| self.closing(t, memo)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let any = at.is_some();
        let at = at.unwrap_or((depth.1, self.env.group_id_at(depth.2), 0));
        // What the dropped text leaves open becomes "any number" of one kind (stacks as intervals).
        let from = self.env.depth_upto(at.1);
        let open = (self.conds.len().saturating_sub(at.0) as i64, (self.env.depth() - from) as i64);
        if (open.0 > closes.0 || open.1 > closes.1) && self.many_since(at.0, from) {
            self.may_run_dropped(&dropped, 0, &[], span);
            return any;
        }
        let (groups, conds) = self.close_since(at, false);
        self.may_run_dropped(&dropped, groups, &[], span);
        if (groups, conds) != (0, 0) && (conds as i64 > closes.0 || groups as i64 > closes.1) {
            self.diagnose(
                Severity::Assumption,
                "unbalanced-path",
                span,
                "a loop opened conditionals or groups it was summarized in. They are assumed closed".into(),
            );
        }
        any
    }

    /// Collapses the conditionals above `conds` and the groups from `groups`
    /// up into one entry each standing for any number, if each is of one
    /// kind. Returns whether it did.
    fn many_since(&mut self, conds: usize, groups: usize) -> bool {
        let frames = &self.conds[conds.min(self.conds.len())..];
        let alike = frames.iter().all(|f| (f.limit, f.at, f.kind) == (frames[0].limit, frames[0].at, frames[0].kind));
        if !alike || !self.env.many_since(groups) {
            return false;
        }
        if conds < self.conds.len() {
            let frames = Rc::make_mut(&mut self.conds);
            let deps = frames.iter().skip(conds + 1).filter(|f| f.dep).count();
            frames[conds].many = true;
            frames.truncate(conds + 1);
            let cds = Rc::make_mut(&mut self.cds);
            cds.truncate(cds.len().saturating_sub(deps));
        }
        true
    }

    /// The closers in `text` of conditionals opened before it (`\fi`,
    /// `\else`, `\or`), and how many conditionals it leaves open.
    fn strays(&self, text: &[Token]) -> (Vec<usize>, usize) {
        strays_of(&self.cond_prims(text))
    }

    /// What skipped text sees of each token of `text` ([`Machine::cond_prim`]).
    fn cond_prims(&self, text: &[Token]) -> Vec<Option<Primitive>> {
        text.iter().map(|&t| self.cond_prim(t)).collect()
    }

    /// Whether `text` can be replaced by one token: its braces and
    /// conditionals all close inside it.
    pub(super) fn whole(&self, text: &[Token]) -> bool {
        self.strays(text) == (Vec::new(), 0) && balanced(text)
    }

    /// Per length `k`, whether `text[..k]` is [`Self::whole`], in one pass.
    fn whole_prefixes(&self, text: &[Token]) -> Vec<bool> {
        let (mut open, mut depth, mut broken) = (crate::analysis::machine::CondDepth::default(), 0i64, false);
        let mut out = vec![true];
        for t in text {
            broken |= open.feed(self.cond_prim(*t)).is_some();
            depth += match t.tok {
                Tok::Chr(_, Catcode::Begin) => 1,
                Tok::Chr(_, Catcode::End) => -1,
                _ => 0,
            };
            broken |= depth < 0;
            out.push(!broken && depth == 0 && open.0 == 0);
        }
        out
    }

    /// Settles paths dropped for an error in a file the running path has since closed, or read on past the line they
    /// stood in. TeX reads the next line only once the lists above the file are used up (tex.web §§ 357-360), so the
    /// running path got through that line without the error. The dropped paths settle as at the drive's end
    /// ([`Machine::settle`]). Kept, they would hold the fork open: every later load would run on several paths, and no
    /// later line of a package would be a checkpoint of its cache.
    fn settle_closed(&mut self, paths: &mut Paths) {
        if paths.failed || paths.shelved.is_empty() {
            return;
        }
        let open: Vec<(FileId, usize)> = self
            .input
            .iter()
            .filter_map(|f| match f {
                Frame::File { mouth, .. } => Some((mouth.file, mouth.offset())),
                _ => None,
            })
            .collect();
        let closed = |s: &Shelved| {
            s.config
                .key
                .places
                .iter()
                .rev()
                .find_map(|p| match p {
                    Place::File(file, offset, _, source) => Some((*file, *offset, source)),
                    _ => None,
                })
                .is_some_and(|(file, offset, source)| match open.iter().rev().find(|o| o.0 == file) {
                    // Read on into a later line: the dropped path's line is done.
                    Some(&(_, read)) => {
                        source.get(offset..read.saturating_sub(1)).is_some_and(|text| text.contains(&'\n'))
                    }
                    None => true,
                })
        };
        let (gone, kept): (Vec<Shelved>, Vec<Shelved>) =
            std::mem::take(&mut paths.shelved).into_iter().partition(closed);
        paths.shelved = kept;
        self.report_shelved(gone);
    }

    /// `analysis.assume_compiles`: a path that raised a certain error was dropped.
    fn report_dropped(&mut self, error: &str, span: Span) {
        self.diagnose(
            Severity::Assumption,
            "assumed-compiles",
            span,
            format!("a path raising {error} was dropped: the document is assumed to compile"),
        );
    }

    /// Called when every path is at a join point (`analysis.join_paths_at`).
    /// Paths with the same conditionals, groups and scans whose inputs can be
    /// merged are joined. The first continues, the rest keep waiting.
    fn join_arrived(&mut self, paths: &mut Paths, fork: &Fork) -> Config {
        let arrived = std::mem::take(&mut paths.arrived);
        paths.at_output = false;
        let count = arrived.len();
        let span = self.position_span();
        let (groups, growth) = self.fold(fork, arrived, 1, |a, b| same_stacks(a, b) && same_code(&a.tag, &b.tag));
        let (mut slots, mut parts) = (growth.slots, growth.parts);
        slots.sort_by_key(|s| s.0);
        slots.dedup();
        parts.sort_unstable();
        parts.dedup();
        let mut groups = groups.into_iter();
        let first = groups.next().expect("a path arrived");
        let left = groups.len();
        paths.parked.extend(groups);
        let mut names: Vec<String> = slots.iter().take(8).map(|&s| format!("\\{}", self.name(s))).collect();
        if slots.len() > 8 {
            names.push(format!("{} more", slots.len() - 8));
        }
        names.extend(parts.iter().map(|p| p.to_string()));
        let apart = if names.is_empty() { "nothing".to_string() } else { names.join(", ") };
        let kept = if left == 0 { String::new() } else { format!(", {} stay apart", left + 1) };
        if count > 1 {
            self.diagnose(
                Severity::Imprecision,
                "paths-joined-at",
                span,
                format!("{count} paths arrived at a join point and were joined{kept}. They differed in {apart}"),
            );
        }
        first
    }

    /// Joins each of `configs` into the first earlier one that `same` accepts
    /// and whose input can be merged with it ([`Machine::join_two`]), until at
    /// most `limit` are left. Also returns what the joins added.
    fn fold(
        &mut self,
        fork: &Fork,
        configs: Vec<Config>,
        limit: usize,
        same: impl Fn(&Config, &Config) -> bool,
    ) -> (Vec<Config>, Growth) {
        let mut growth = Growth::default();
        let mut out: Vec<Config> = Vec::new();
        let mut rest = configs.into_iter();
        while let Some(b) = rest.next() {
            if out.len() + rest.len() < limit {
                out.push(b);
                continue;
            }
            let joined = (0..out.len())
                .filter(|&i| same(&out[i], &b))
                .find_map(|i| Some((i, self.join_two(fork, &out[i], &b)?)));
            match joined {
                Some((i, (c, g))) => {
                    out[i] = c;
                    growth.slots.extend(g.slots);
                    growth.parts.extend(g.parts);
                }
                None => out.push(b),
            }
        }
        (out, growth)
    }

    /// Joins two paths ([`Machine::join_configs`]) including their input: kept
    /// as is where both read the same, else merged into one text
    /// ([`Machine::widen_input`]). `None` when they cannot be joined.
    fn join_two(&mut self, fork: &Fork, a: &Config, b: &Config) -> Option<(Config, Growth)> {
        let input = match a.key.places == b.key.places {
            true => None,
            false => Some(self.widen_input(&a.state.input, &b.state.input, self.position_span(), false, false)?),
        };
        let (joined, mut growth) = self.join_configs(fork, a, b, None, true);
        if a.tag.mode != b.tag.mode {
            growth.parts.push("mode");
        }
        let Some(input) = input else { return Some((joined, growth)) };
        growth.parts.push("input");
        Some((Config::new(PathState { input, ..joined.state }, joined.env, joined.ended), growth))
    }

    /// Whether the running path passed every path waiting at a join point
    /// ([`Paths::arrived`]).
    fn passed(&self, paths: &Paths) -> bool {
        let file = |p: &Place| matches!(p, Place::File(..) | Place::Pseudo(..));
        self.input.iter().filter_map(place).all(|p| file(&p))
            && paths.arrived.iter().all(|a| {
                a.key.progress < self.place_progress()
                    && a.tag.mode == self.mode
                    && (!paths.at_output || a.key.places.iter().all(file))
            })
    }

    /// The running path's source position, as [`Key`] counts it.
    fn place_progress(&self) -> u64 {
        self.source_progress - self.lines_read
    }

    /// How many paths must wait at the place before two arms of a digit split join. 0 if no path holds a split number
    /// differently ([`partner`]). Otherwise the largest number of arms a split made among the names they hold
    /// differently. Arms differing only in satex's own slots (register values) count the running arm too, so they join
    /// once all arms stand there. Arms differing in a macro or meaning (code or digits still to read, pgfmath parser
    /// states) wait for one more. If their macros hold different digits of a split number (a lookahead `\def`d from
    /// it), they stay apart until the statement ends (`usize::MAX`). Paths whose stack of groups (a toks or macro text
    /// of `{…}` only, pgfmath's operation stack) differs in depth stay apart: a join would pop one of both tops, which
    /// neither path holds with its rest.
    fn digits_apart(&self, a: &Config, b: &Config) -> usize {
        // Both run a switch next, each set to another test (`\let\ifx\iftrue` on one, `\iffalse` on the other): joined,
        // the test parts them again.
        let test = |c: &Config, s| {
            c.env
                .changed(s)
                .is_some_and(|b| matches!(b.meaning, Meaning::Primitive(crate::engine::builtins::Primitive::If(_))))
        };
        if next_token(&a.state.input)
            .and_then(|t| t.cs())
            .is_some_and(|s| test(a, s) && test(b, s) && !a.env.binds_alike(&b.env, s))
        {
            return usize::MAX;
        }
        let differing = a.env.differing(&b.env, &self.env.walked);
        let depth = |c: &Config, sym: Sym| c.env.changed(sym).and_then(stack_depth);
        if differing.iter().any(|&sym| matches!((depth(a, sym), depth(b, sym)), (Some(x), Some(y)) if x != y)) {
            return usize::MAX;
        }
        if self.scratch.split_digits.is_empty() {
            return 0;
        }
        if self.split_digits_apart(a, b, &differing) {
            return usize::MAX;
        }
        let most = differing.iter().filter_map(|sym| self.scratch.split_digits.get(sym)).copied().max().unwrap_or(0);
        let slot = |sym: &Sym| self.name(*sym).starts_with(|c: char| c < ' ');
        if most > 0 && differing.iter().all(slot) { most - 1 } else { most }
    }

    /// Whether the macros two paths bind apart hold different digits of a split number (a lookahead `\def`d from it):
    /// the paths are at different stages of reading it.
    fn split_digits_apart(&self, a: &Config, b: &Config, differing: &[Sym]) -> bool {
        let texts = |c: &Config, sym: Sym| {
            let b = c.env.changed(sym);
            let may = b.and_then(|b| b.may.as_deref()).unwrap_or_default();
            let text = b.into_iter().map(|b| &b.meaning).chain(may).filter_map(|m| m.as_macro());
            self.digits_read(text.flat_map(|m| m.replacement_text.iter()))
        };
        differing.iter().any(|&sym| texts(a, sym) != texts(b, sym))
    }

    /// Joins the running path with a parked one at the same place ([`partner`]).
    fn meet(&mut self, paths: &mut Paths, fork: &Fork) {
        // Cheap check first: a full key copies the path's state at every step.
        let (progress, conds, groups) = (self.place_progress(), self.conds.len(), self.env.depth());
        if paths
            .parked
            .iter()
            .any(|p| p.key.progress == progress && p.key.conds.len() == conds && p.key.groups.len() == groups)
        {
            // Only a path with a parked one's key has a partner: the bindings are copied for no other.
            let (state, groups) = (self.save_path(), self.env.groups());
            let key = Key::new(&state, &groups);
            if !paths.parked.iter().any(|p| !p.ended && p.key == key) {
                return;
            }
            let live = Config::new(state, self.env.path(fork), false);
            if partner(&paths.parked, &live, &|a, b| self.digits_apart(a, b)).is_some() {
                let joined = self.absorb(paths, fork, live, true);
                self.resume_config(fork, joined);
            }
        }
    }

    /// Between two lines of a file, if a parked path is at the same place and in the same conditionals but in more
    /// groups, both are widened to "any number" of the extra groups ([`Machine::widen_stacks`]) so they can join. In a
    /// package, under `analysis.assume_packages_close_groups`, the extra groups are assumed closed, as a package closes
    /// what it opens.
    fn close_extra_groups(&mut self, paths: &mut Paths, fork: &Fork) {
        let progress = self.place_progress();
        if !paths.parked.iter().any(|p| p.key.progress == progress && p.key.groups.len() != self.env.depth()) {
            return;
        }
        let places: Vec<Place> = self.input.iter().filter_map(place).collect();
        if !places.iter().all(|p| matches!(p, Place::File(..) | Place::Pseudo(..))) {
            return;
        }
        let here: Vec<(GroupKind, bool)> = self.env.groups().into_iter().map(|g| (g.0, g.1)).collect();
        let conds: Vec<((CondLimit, Span), bool)> = self.conds.iter().map(|c| ((c.limit, c.at), c.many)).collect();
        let Some(i) = paths.parked.iter().position(|p| {
            let k = &p.key;
            let n = k.groups.len().min(here.len());
            k.progress == progress
                && k.places == places
                && k.conds == conds
                && k.groups.len() != here.len()
                && k.groups[..n] == here[..n]
        }) else {
            return;
        };
        let span = self.position_span();
        if self.own_file(span.file) || !self.assumes("assume_packages_close_groups", |a| a.assume_packages_close_groups)
        {
            let live = self.save_config(fork, false);
            if let Some((parked, live)) = self.widen_stacks(fork, &paths.parked[i], &live) {
                paths.parked[i] = parked;
                self.resume_config(fork, live);
            }
            return;
        }
        let keep = paths.parked[i].key.groups.len().min(here.len());
        if paths.parked[i].key.groups.len() > here.len() {
            // The waiting path is the deeper one, so it continues from here.
            let other = paths.parked.swap_remove(i);
            paths.parked.push(self.save_config(fork, false));
            self.resume_config(fork, other);
        }
        while self.env.depth() > keep {
            let nest = self.env.nest();
            let mut catcodes = std::mem::take(&mut self.catcodes);
            self.env.pop_group(&mut catcodes);
            self.catcodes = catcodes;
            self.group_dropped(nest, span);
        }
        self.diagnose(
            Severity::Assumption,
            "unbalanced-path",
            span,
            "a path stood here in more groups than another. The groups are assumed closed, as a package closes what it opens".into(),
        );
    }

    /// How many paths a drive keeps apart before it joins those that are
    /// alike (see [`Machine::crowd`]). At most [`Machine::path_bound`].
    fn alike_bound(&self) -> usize {
        usize::from(self.limits.alike).min(self.path_bound())
    }

    /// How many paths a drive keeps apart: `limits.paths` between commands,
    /// `limits.choices` inside a scan, where the arms of a choice should join
    /// as soon as they can.
    fn path_bound(&self) -> usize {
        match self.unit {
            Unit::Command => usize::from(self.limits.paths),
            _ => usize::from(self.limits.choices),
        }
    }

    /// Called when more than `alike_bound` paths wait. Joins pairs that are
    /// `alike` (same stacks, texts may differ) with their input widened
    /// ([`widen_input`]), until the count is in bounds or no pair can be
    /// joined. Arms at different stages of reading a split number (a parser
    /// reading it char by char) never join here: joined, the parser meets
    /// text no arm holds. Paths that are not alike keep
    /// waiting; this is reported once.
    fn crowd(&mut self, paths: &mut Paths, fork: &Fork) {
        let bound = self.alike_bound();
        let span = self.position_span();
        let (mut i, before) = (0, paths.parked.len());
        // Each pair tried is work, charged as a step: a crowd of many paths spends the line's budget.
        let mut tried = 0;
        while paths.parked.len() > bound && i < paths.parked.len() {
            let joined = (i + 1..paths.parked.len()).find_map(|j| {
                let (a, b) = (&paths.parked[i], &paths.parked[j]);
                if a.crowded && b.crowded {
                    return None;
                }
                tried += 1;
                if !alike(a, b) || !self.reads_alike(a, b) {
                    return None;
                }
                if !self.scratch.split_digits.is_empty()
                    && self.split_digits_apart(a, b, &a.env.differing(&b.env, &self.env.walked))
                {
                    return None;
                }
                let input = self.widen_input(&a.state.input, &b.state.input, span, false, false)?;
                Some((j, input))
            });
            let Some((j, input)) = joined else {
                i += 1;
                continue;
            };
            let b = paths.parked.swap_remove(j);
            let a = paths.parked.swap_remove(i);
            let widen = |c: Config| Config::new(PathState { input: input.clone(), ..c.state }, c.env, c.ended);
            let (joined, _) = self.join_configs(fork, &widen(a), &widen(b), None, true);
            paths.parked.push(joined);
        }
        self.env.walked.add(tried);
        // The rest cannot be joined now. Try again only when more paths wait.
        paths.parked.iter_mut().for_each(|c| c.crowded = true);
        paths.crowded = paths.parked.len();
        if paths.parked.len() == before {
            return;
        }
        self.diagnose(
            Severity::Imprecision,
            "paths-widened",
            self.own_site(span),
            format!("more than {bound} paths waited. Those at one point were joined"),
        );
    }

    /// Whether the code two paths share above their differing inputs means the same on both. A name bound differently
    /// there (a parser's `\next` in two states) makes the paths read what follows at different points of one run, so
    /// they cannot join.
    fn reads_alike(&self, a: &Config, b: &Config) -> bool {
        let (x, y) = (live_frames(&a.state.input), live_frames(&b.state.input));
        let ahead: Vec<&Frame> =
            x.iter().rev().zip(y.iter().rev()).take_while(|(p, q)| place(p) == place(q)).map(|(p, _)| *p).collect();
        if ahead.len() == x.len() && x.len() == y.len() {
            return true;
        }
        frames_text(&ahead).all(|t| {
            t.cs().is_none_or(|s| {
                self.typed_text_of(*t).is_some() || self.one_of_members(*t).is_some() || a.env.binds_alike(&b.env, s)
            })
        })
    }

    /// Joins two texts by keeping their common prefix and suffix and replacing
    /// the differing middle with one token. If the middle has unbalanced
    /// braces or conditionals, the prefix and suffix shrink until it is whole.
    fn widen_middle(&mut self, p: &[Token], q: &[Token], span: Span, widen: bool, pass: bool) -> Option<Vec<Token>> {
        let pre = p.iter().zip(q).take_while(|(x, y)| x.tok == y.tok).count();
        let suf = p.iter().rev().zip(q.iter().rev()).take_while(|(x, y)| x.tok == y.tok).count();
        let (mut pre, mut suf) = crate::engine::env::keep_ends(pre, suf, p.len().min(q.len()));
        // Each shrink step rechecks the middle, so each token's meaning is looked up once ([`Machine::cond_prim`]).
        let (mut cp, mut cq) = (vec![None; p.len()], vec![None; q.len()]);
        let (a, b) = loop {
            let (a, b) = (&p[pre..p.len() - suf], &q[pre..q.len() - suf]);
            let prims = |memo: &mut Vec<Option<Option<Primitive>>>, text: &[Token], range: std::ops::Range<usize>| {
                range.map(|i| *memo[i].get_or_insert_with(|| self.cond_prim(text[i]))).collect::<Vec<_>>()
            };
            let (la, ra) = unclosed_of(a, &prims(&mut cp, p, pre..p.len() - suf));
            let (lb, rb) = unclosed_of(b, &prims(&mut cq, q, pre..q.len() - suf));
            let (l, r) = (la || lb, ra || rb);
            if !l && !r {
                break (a, b);
            }
            if (l && pre == 0) || (r && suf == 0) {
                return None;
            }
            pre -= usize::from(l);
            suf -= usize::from(r);
        };
        let mut text = p[..pre].to_vec();
        text.push(self.join_texts(a, b, widen, pass, span)?);
        text.extend_from_slice(&p[p.len() - suf..]);
        Some(text)
    }

    /// Joins the input stacks of two alike paths. When they are equally deep,
    /// go level by level: equal levels are kept, and two token lists become
    /// one token standing for either beginning ([`Machine::one_of`]) followed
    /// by their common end. Otherwise keep the shared bottom levels and merge
    /// everything above them into one such text, except the unread end of a
    /// lowest list both read on in, which stays that list ([`keep_list`]).
    /// `None` when a file or a boundary differs, or when code differs between
    /// two paths that are not two passes of one loop (`pass`): they are at
    /// different points.
    fn widen_input(&mut self, a: &Input, b: &Input, span: Span, widen: bool, pass: bool) -> Option<Input> {
        let (a, b) = (live_frames(a), live_frames(b));
        // Paths at different digits of one number are at different stages of reading it, and join only once it is read.
        // Levels at one place hold the same text.
        let same = a.iter().zip(&b).take_while(|(x, y)| place(x) == place(y)).count();
        if self.digits_read(frames_text(&a[same..])) != self.digits_read(frames_text(&b[same..])) {
            return None;
        }
        let now = (self.conds.len(), self.env.group_id(), self.env.assignments);
        let tokens = |text: Vec<Token>, at| Frame::Tokens {
            held: text.len(),
            toks: Rc::from(text),
            pos: 0,
            expanding: None,
            upper: false,
            at,
        };
        if a.len() == b.len() {
            let mut input = Vec::with_capacity(a.len());
            for (x, y) in a.iter().zip(&b) {
                let frame = match (pending(&[x]), pending(&[y])) {
                    _ if place(x) == place(y) => (*x).clone(),
                    (Some(p), Some(q)) => tokens(self.widen_text(&p, &q, span, widen, pass)?, stamp(&[x, y], now)),
                    _ => return None,
                };
                input.push(frame);
            }
            return Some(input.into_iter().collect());
        }
        let shared = a.iter().zip(&b).take_while(|(x, y)| place(x) == place(y)).count();
        let (p, q) = (pending(&a[shared..])?, pending(&b[shared..])?);
        let mut input: Vec<Frame> = a[..shared].iter().map(|f| (*f).clone()).collect();
        let at = stamp(&a[shared..].iter().chain(&b[shared..]).copied().collect::<Vec<_>>(), now);
        let mut text = self.widen_text(&p, &q, span, widen, pass)?;
        let kept = a.get(shared).zip(b.get(shared)).and_then(|(x, y)| keep_list(x, y, &mut text));
        input.extend(kept);
        input.push(tokens(text, at));
        Some(input.into_iter().collect())
    }

    /// The digits of split numbers ([`Machine::digit_arms`]) that `text`
    /// holds: each number and which slice of its spelling (the whole number
    /// as `0, 0, 0`). Paths that differ here are at different stages of
    /// reading the number.
    fn digits_read<'t>(&self, text: impl Iterator<Item = &'t Token>) -> Vec<(Sym, u32, u32, u32)> {
        let split = &self.scratch.split_digits;
        if split.is_empty() {
            return Vec::new();
        }
        let mut read: Vec<_> = text
            .filter_map(|t| t.cs())
            .filter_map(|s| match self.typed_slice(s) {
                Some(slice) => split.contains_key(&slice.0).then_some(slice),
                None => split.contains_key(&s).then_some((s, 0, 0, 0)),
            })
            .collect();
        read.sort_unstable_by_key(|&(s, k, i, j)| (s.0, k, i, j));
        read.dedup();
        read
    }

    /// Joins two texts still to be read: one token standing for either
    /// beginning, followed by their common end. `None` when a beginning is not
    /// brace balanced, since one token cannot stand for a `}` that closes a
    /// group opened before it.
    fn widen_text(&mut self, p: &[Token], q: &[Token], span: Span, widen: bool, pass: bool) -> Option<Vec<Token>> {
        let mut common = p.iter().rev().zip(q.iter().rev()).take_while(|(x, y)| x.tok == y.tok).count();
        if common == p.len() && common == q.len() {
            return Some(p.to_vec());
        }
        // Shorten the common end until the differing beginnings are balanced,
        // so an argument that grows inside its braces becomes one text.
        let (wp, wq) = (self.whole_prefixes(p), self.whole_prefixes(q));
        while common > 0 && !(wp[p.len() - common] && wq[q.len() - common]) {
            common -= 1;
        }
        let (head, tail) = (&p[..p.len() - common], &p[p.len() - common..]);
        let other = &q[..q.len() - common];
        if !self.whole(head) || !self.whole(other) {
            return self.widen_middle(p, q, span, widen, pass);
        }
        // Passes differing only in digits (a loop counter) become text with unknown digits, which the next pass meets
        // unchanged. Between different paths, digits in code are code: one of either ([`Machine::join_texts`]), unknown
        // once widened. Passes differing only in numbers (`\int_step`'s counter) keep their hull as typed digits: as
        // digit text they would lose the sign and the bounds.
        if pass && let Some(mut text) = self.join_numbers_in(head, other, widen, true, span) {
            text.extend_from_slice(tail);
            return Some(text);
        }
        let syms = self.typed_syms();
        let typed = crate::engine::env::typed!(self, syms);
        let (p, q) = (crate::engine::env::unknown_runs(head, &typed), crate::engine::env::unknown_runs(other, &typed));
        if pass && same_text(&p, &q) {
            let apart = crate::engine::env::unknown_runs_apart(head, other, &typed);
            let mut text = apart.unwrap_or_else(|| p.to_vec());
            text.extend_from_slice(tail);
            return Some(text);
        }
        // Keep the common beginning when the differing rest is balanced. A recursion whose passes differ in a letter at
        // the end of their input (`\__int_to_Base:nnnN`) joins at that letter, and its calls stay text a scan can read.
        let shared = head.iter().zip(other).take_while(|(x, y)| x.tok == y.tok).count();
        let shared = if self.whole(&head[shared..]) && self.whole(&other[shared..]) { shared } else { 0 };
        // At the end of a number scan, texts differing only in numbers become the digits of each hull.
        if matches!(self.unit, Unit::Number)
            && let Some(mut text) = self.join_numbers_in(head, other, widen, false, span)
        {
            text.extend_from_slice(tail);
            return Some(text);
        }
        // Data that code still to run will read is code, so paths differing there differ in code. Data read first (a
        // value being scanned) is just data.
        if !pass && self.holds_code(&head[..shared]) {
            return None;
        }
        let one = self.join_texts(&head[shared..], &other[shared..], widen, pass, span)?;
        let mut text = head[..shared].to_vec();
        text.push(one);
        text.extend_from_slice(tail);
        Some(text)
    }

    /// Reads `\\fi`s that are next in token lists now, as TeX's main loop
    /// would. Arms that leave a recursion at different depths then end up at
    /// one place and join when parked.
    fn read_pending_fis(&mut self) {
        while self.conds.last().is_some_and(|c| !c.many) && self.testing.last() != Some(&self.conds.len()) {
            let next = self.input.iter().rev().find_map(|f| match f {
                Frame::Tokens { toks, pos, .. } if *pos < toks.len() => Some(Some(toks[*pos])),
                Frame::Returned(t) if !t.is_empty() => Some(t.last().copied()),
                Frame::Tokens { .. } | Frame::Returned(_) => None,
                _ => Some(None),
            });
            let fi = next
                .flatten()
                .filter(|t| t.cs().is_some_and(|s| matches!(self.env.meaning(s), Meaning::Primitive(Primitive::Fi))));
            let Some(fi) = fi else { break };
            // Stop when the read is refused (cut or budget) or the `\fi` cannot
            // be closed here (output routine): no progress.
            let open = self.conds.len();
            if self.next_token().is_none() {
                break;
            }
            self.conditional_fi(fi.span);
            if self.conds.len() >= open {
                break;
            }
        }
    }

    /// Parks `config`, joined with any parked path at its place ([`partner`]).
    fn park(&mut self, paths: &mut Paths, fork: &Fork, config: Config) {
        let config = self.absorb(paths, fork, config, false);
        paths.parked.push(config);
    }

    /// Joins `config` with every parked path at its place ([`partner`]) and
    /// removes those from the parked list. With `first`, `config`'s state is
    /// the one kept.
    fn absorb(&mut self, paths: &mut Paths, fork: &Fork, mut config: Config, first: bool) -> Config {
        while !config.ended
            && let Some(i) = partner(&paths.parked, &config, &|a, b| self.digits_apart(a, b))
        {
            let other = paths.parked.swap_remove(i);
            let (a, b) = if first { (&config, &other) } else { (&other, &config) };
            config = self.join_configs(fork, a, b, None, true).0;
        }
        config
    }

    /// The parked path to run next, if the running one is ahead of it: the one
    /// furthest back, by source position and then input. Paths ahead thus
    /// wait where the others will reach them and join.
    fn behind(&self, paths: &Paths, live: bool) -> Option<usize> {
        let i = (0..paths.parked.len()).min_by(|&i, &j| {
            let (a, b) = (&paths.parked[i].key, &paths.parked[j].key);
            a.progress.cmp(&b.progress).then_with(|| place_order(&a.places, &b.places))
        })?;
        let p = &paths.parked[i].key;
        if !live || p.progress < self.place_progress() {
            return Some(i);
        }
        let here: Vec<Place> = self.input.iter().filter_map(place).collect();
        (p.progress == self.place_progress() && place_order(&p.places, &here).is_lt()).then_some(i)
    }

    /// Restores the counters that decide when the run gives up to their
    /// values at the start of the running command.
    pub(super) fn undo_counters(
        &mut self,
        (mark, assignments, gaps, gap_depth, errors): (usize, u64, u64, Option<usize>, u32),
    ) {
        while self.undo.len() > mark {
            match self.undo.pop().expect("length checked") {
                Undo::Site(key, site) => {
                    self.expansion_sites.insert_mut(key, site);
                }
                Undo::Head(key, head) => match self.expansion_sites.get_mut(&key) {
                    Some(site) => *site = site.with_head(head),
                    None => self.expansion_sites.insert_mut(key, Site::fresh(head.fact as usize).with_head(head)),
                },
                Undo::Count(i, count) => self.out.facts.diagnostics[i].count = count,
            }
        }
        self.undo_kept = self.undo_kept.min(self.undo.len());
        (self.env.assignments, self.gaps_raised, self.gap_depth, self.tex_errors, self.scratch.repeat_cut) =
            (assignments, gaps, gap_depth, errors, None);
        (self.scratch.page_assumed, self.scratch.page_flip) = (None, None);
    }

    /// A token that stands for one of `texts`. Each text is one of its
    /// meanings, as a parameterless macro. A path that executes it splits per
    /// text; anything else sees unknown text. A member that is itself such a
    /// token contributes its own texts. The name encodes the set, so every
    /// path and pass that builds the same set gets the same token with the
    /// same meaning. With more than `meaning_set` texts it is unknown text.
    pub(crate) fn one_of(&mut self, texts: Vec<Rc<[Token]>>, span: Span) -> Token {
        let prefix = format!("{UNKNOWN_NAME}{ONE_OF}");
        // Unknown text already contains every text.
        if texts.iter().any(|text| matches!(&**text, [t] if t.tok == Tok::Cs(self.unknown))) {
            let texts: Vec<&[Token]> = texts.iter().map(|t| &**t).collect();
            return self.unknown_of(&texts, span);
        }
        let mut members: Vec<Rc<[Token]>> = Vec::new();
        for text in texts {
            let set = match &*text {
                [t] => t
                    .cs()
                    .filter(|&sym| self.name(sym).starts_with(&prefix))
                    .and_then(|sym| self.env.slot(sym)?.may.clone()),
                _ => None,
            };
            let texts = match set {
                Some(may) => may.iter().filter_map(|m| m.as_macro().map(|m| m.replacement_text.rc())).collect(),
                None => vec![text],
            };
            for text in texts {
                if !members.iter().any(|t| same_text(t, &text)) {
                    members.push(text);
                }
            }
        }
        // Texts that are all numbers become the typed digits of their hull,
        // so the bounds survive the join. While few, the digits keep each
        // number: a test reads the set, not the hull.
        let numbers: Option<Vec<Num>> = members.iter().map(|t| printed_number(t, &self.out.interner)).collect();
        if members.len() > 1
            && let Some(numbers) = numbers
            && let Some(hull) = numbers.iter().copied().reduce(|a, b| a.join(&b))
            && let Some(set) = (numbers.iter().map(|n| Value::from_num(crate::engine::value::Quantity::Int, *n)))
                .reduce(|a, b| a.join(&b, self.env.sets))
            && let [token] = self.digits_set(hull, Some(set), span)[..]
        {
            return token;
        }
        // Hex-like texts with an unknown part become typed text of their class and longest length, as numbers become
        // the digits of their hull.
        let hex = TextClass::new(TextClass::DIGIT.0 | TextClass::LETTER.0 | TextClass::OTHER.0 | TextClass::HEX.0);
        let data = |m: &Self, t: &Token| matches!(t.tok, Tok::Chr(..)) || m.typed_text_of(*t).is_some();
        if members.len() > 1
            && members.iter().any(|t| self.has_unknown(t))
            && members.iter().all(|t| t.iter().all(|x| data(self, x)))
        {
            let texts: Vec<&[Token]> = members.iter().map(|t| &**t).collect();
            if self.cover(&texts).is_some_and(|(class, ..)| hex.contains(class) && class.0 & TextClass::HEX.0 != 0) {
                return self.unknown_text(Unk::Of(&texts), span);
            }
        }
        if members.len() > usize::from(self.limits.meaning_set) {
            // Too many texts: first join those of one shape, keeping their unknown runs apart and the tokens between
            // ([`crate::engine::env::unknown_runs_apart`]). Decimals split by spaces stay so.
            let syms = self.typed_syms();
            let typed = crate::engine::env::typed!(self, syms);
            let mut shapes: Vec<Vec<Token>> = Vec::new();
            for text in &members {
                match shapes
                    .iter_mut()
                    .find_map(|s| crate::engine::env::unknown_runs_apart(s, text, &typed).map(|j| (s, j)))
                {
                    Some((shape, joined)) => *shape = joined,
                    None => shapes.push(text.to_vec()),
                }
            }
            self.mint();
            if shapes.len() < members.len() {
                return self.one_of(shapes.into_iter().map(Rc::from).collect(), span);
            }
            let texts: Vec<&[Token]> = members.iter().map(|t| &**t).collect();
            return self.unknown_text(Unk::Of(&texts), span);
        }
        let (sym, may) = self.one_of_sym(members);
        let now = self.carried.passes_joined;
        self.carried.made.entry(sym).and_modify(|m| m.1 = true).or_insert((now, false));
        let owner = self.scratch.owning.take();
        self.carried.owners.entry(sym).and_modify(|o| *o = o.filter(|o| Some(*o) == owner)).or_insert(owner);
        match self.env.slot(sym).and_then(|b| b.may.clone()) {
            // Rebuilt on a path that had narrowed it: restore all its texts.
            Some(had) if had.len() != may.len() => self.env.refine_may(sym, &may, &[]),
            Some(_) => {}
            None => {
                let mut binding = Binding::builtin(Meaning::Unknown);
                binding.may = Some(may.into());
                self.env.constant(sym, binding);
            }
        }
        Token::new(Tok::Cs(sym), span)
    }

    /// The name of the one-of token for `members`, and its meanings.
    pub(crate) fn one_of_sym(&mut self, members: Vec<Rc<[Token]>>) -> (Sym, Vec<Meaning>) {
        let mut named: Vec<(u128, Rc<[Token]>)> =
            members.into_iter().map(|t| (text_hash(&t, |s| self.name(s).to_owned()), t)).collect();
        named.sort_by_key(|n| n.0);
        let class = self.class_name(named.iter().map(|n| &n.1[..]));
        let ids = named.iter().map(|n| n.0).collect::<Vec<_>>();
        let sym = self.intern(&format!("{UNKNOWN_NAME}{ONE_OF}{ids:x?}{class}"));
        // The name spells the set. The arms stand in the order of their texts,
        // which tokens TeX ignores before the command leave as it is.
        named.sort_by(|a, b| self.text_order(&a.1, &b.1, 0).then(a.0.cmp(&b.0)));
        (sym, named.into_iter().map(|(_, text)| text_meaning(text)).collect())
    }

    /// The order of two texts by what they spell: characters before names, a
    /// one-of token by its texts, other names by their spelling with numbers
    /// as numbers ([`natural_order`]). A number's name counts the steps of its
    /// line, so a hash of the names would order the same texts another way
    /// after a `\relax` more.
    fn text_order(&self, a: &[Token], b: &[Token], depth: u16) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        for (x, y) in a.iter().zip(b) {
            let order = match (x.tok, y.tok) {
                (Tok::Cs(s), Tok::Cs(t)) if s == t => Ordering::Equal,
                (Tok::Cs(s), Tok::Cs(t)) => match (self.one_of_members(*x), self.one_of_members(*y)) {
                    (Some(xs), Some(ys)) if depth < self.limits.meaning_set => (xs.iter().zip(&ys))
                        .map(|(x, y)| self.text_order(x, y, depth + 1))
                        .find(|o| o.is_ne())
                        .unwrap_or(xs.len().cmp(&ys.len())),
                    (Some(_), None) => Ordering::Greater,
                    (None, Some(_)) => Ordering::Less,
                    _ => natural_order(self.name(s), self.name(t)),
                },
                (x, y) => x.word().cmp(&y.word()),
            };
            if order.is_ne() {
                return order;
            }
        }
        a.len().cmp(&b.len())
    }

    /// One token for either of two balanced texts. Data with unknown parts
    /// becomes typed text, so a loop over it ends. Other data becomes a
    /// one-of token. Differing code is only joined between two passes of one
    /// loop (`pass`), as unknown text that may hold either. Two paths that
    /// differ in code are at different points and never join (`None`).
    fn join_texts(&mut self, x: &[Token], y: &[Token], widen: bool, pass: bool, span: Span) -> Option<Token> {
        // The token gets the span of the text it replaces, so its gaps are
        // distinguished from those of other joins in the same call.
        let span = x.first().or(y.first()).map_or(span, |t| t.span);
        if self.holds_code(x) || self.holds_code(y) {
            return pass.then(|| self.unknown_text(Unk::Of(&[x, y]), span));
        }
        // Data, typed or not: a one-of token, exact until widened.
        let marked = |t: &[Token]| {
            t.iter().any(|t| t.cs().is_some() && self.typed_text_of(*t).is_none() && self.one_of_members(*t).is_none())
        };
        if !widen && !marked(x) && !marked(y) {
            return Some(self.one_of(vec![Rc::from(x), Rc::from(y)], span));
        }
        // Flatten one-of tokens into their texts. The class is the union,
        // and the result may be empty if a member is.
        let mut texts: Vec<Vec<Token>> = Vec::new();
        for text in [x, y] {
            let mut flat = Vec::new();
            for t in text {
                match self.one_of_members(*t) {
                    Some(members) => {
                        if members.iter().any(|m| m.is_empty()) {
                            texts.push(Vec::new());
                        }
                        members.iter().for_each(|m| flat.extend_from_slice(m));
                    }
                    None => flat.push(*t),
                }
            }
            // If every token is typed text that may be empty, the text may be empty.
            if flat.iter().all(|t| self.typed_shape(*t).is_some_and(|(_, one, _)| !one)) {
                texts.push(Vec::new());
            }
            texts.push(flat);
        }
        let texts: Vec<&[Token]> = texts.iter().map(Vec::as_slice).collect();
        Some(self.unknown_text(Unk::Of(&texts), span))
    }

    /// Joins `x` and `y` token by token, replacing places where both spell
    /// numbers ([`printed_number`]) with the digits of their hull. `None`
    /// when they differ in anything else, or no number is typed digits unless `plain`.
    fn join_numbers_in(
        &mut self,
        x: &[Token],
        y: &[Token],
        widen: bool,
        plain: bool,
        span: Span,
    ) -> Option<Vec<Token>> {
        let typed = |m: &Self, t: &Token| t.cs().is_some_and(|s| m.is_unknown_digits(s));
        // Length of the number at the start: the sign `\the` prints, then one
        // typed token or a run of digits.
        let run = |m: &Self, t: &[Token]| {
            let sign = usize::from(t.first().is_some_and(|t| t.tok == Tok::Chr('-', Catcode::Other)));
            let digits = match t.get(sign) {
                Some(f) if typed(m, f) => 1,
                _ => t[sign..].iter().take_while(|t| matches!(t.tok, Tok::Chr('0'..='9', Catcode::Other))).count(),
            };
            if digits == 0 { 0 } else { sign + digits }
        };
        let (mut out, mut i, mut j, mut any) = (Vec::new(), 0, 0, false);
        while i < x.len() || j < y.len() {
            if let (Some(a), Some(b)) = (x.get(i), y.get(j))
                && a.tok == b.tok
            {
                out.push(*a);
                (i, j) = (i + 1, j + 1);
                continue;
            }
            let (m, n) = (run(self, &x[i..]), run(self, &y[j..]));
            let (p, q) = (&x[i..i + m], &y[j..j + n]);
            let (a, b) = (printed_number(p, &self.out.interner)?, printed_number(q, &self.out.interner)?);
            // When widening, a hull that grew jumps to the end of its range.
            let hull = if widen { a.widen(&a.join(&b)) } else { a.join(&b) };
            any |= p.iter().chain(q).any(|t| typed(self, t));
            // A token this join made and that holds the hull stays, so the passes settle. Any other names one number
            // (`\the\K` of the first pass): kept for both, a test of the hull would decide that number too.
            match p {
                [t] if a == hull && t.cs().is_some_and(|s| self.scratch.hull_digits.contains(&s)) => out.push(*t),
                _ => {
                    let made = self.digits_in(hull, span);
                    self.scratch.hull_digits.extend(made.iter().filter_map(Token::cs));
                    out.extend(made);
                }
            }
            (i, j) = (i + m, j + n);
        }
        (any || plain).then_some(out)
    }

    /// Whether `text` holds code still to run: a control sequence or an active
    /// character, except typed data or a one-of token of data texts.
    fn holds_code(&self, text: &[Token]) -> bool {
        let code = |t: &Token| match t.tok {
            Tok::Chr(_, Catcode::Active) => true,
            Tok::Cs(_) => self.typed_text_of(*t).is_none(),
            _ => false,
        };
        // One level is enough, since `one_of` keeps its members flat.
        text.iter().any(|t| code(t) && self.one_of_members(*t).is_none_or(|ms| ms.iter().any(|m| m.iter().any(code))))
    }

    /// Widens a text that grows at its end (an `\\aftergroup` per pass, an
    /// append) to the common part followed by "any number of repetitions" of
    /// what one side adds ([`Machine::repeat_token`]). An existing repetition
    /// absorbs one more. Any other difference becomes unknown text.
    pub(crate) fn repeat_join(&mut self, x: &[Token], y: &[Token], span: Span) -> Vec<Token> {
        let (short, long) = if x.len() <= y.len() { (x, y) } else { (y, x) };
        if !same_text(short, &long[..short.len()]) || !balanced(&long[short.len()..]) {
            return vec![self.unknown_of(&[x, y], span)];
        }
        let added = &long[short.len()..];
        let rep = self.repeat_token(added, span);
        let mut text = short.to_vec();
        // `D* D` is `D*`, and so is `D* D*`.
        if text.last().is_none_or(|t| t.tok != rep.tok) {
            text.push(rep);
        }
        text
    }

    /// The name part that spells the class of `texts` for a one-of token
    /// ([`crate::engine::env::Typed::one_of_class`]): the mark, the class, `+` when no
    /// text is empty.
    fn class_name<'t>(&mut self, texts: impl Iterator<Item = &'t [Token]>) -> String {
        let syms = self.typed_syms();
        let typed = crate::engine::env::typed!(self, syms);
        let texts: Vec<&[Token]> = texts.collect();
        let (mut class, mut one) = (crate::engine::tex::TextClass::EMPTY, true);
        for text in &texts {
            one &= typed.holds_one(text);
            for t in *text {
                class =
                    class.union(typed.class_of(t).map_or_else(|| crate::engine::tex::TextClass::of(t.tok), |c| c.0));
            }
        }
        let mut name = format!("{}{}{}", crate::engine::env::CLASS_MARK, class.spell(), if one { '+' } else { '_' });
        // For lists of names, the name also lists which names they may hold.
        for n in typed.names_of(&texts, self.env.sets.text_names).map(|(n, _)| n).unwrap_or_default() {
            name.push(UNKNOWN_NAME_GAP);
            name.push_str(&n);
        }
        name
    }

    /// A token for any number of repetitions of `text` (`text*`): either the
    /// empty text, or `text` followed by the token itself. When executed it
    /// splits like any [`Machine::one_of`] token, and the resulting loop
    /// converges by fixpoint.
    pub(crate) fn repeat_token(&mut self, text: &[Token], span: Span) -> Token {
        if let [t] = text
            && self.name(t.cs().unwrap_or(self.unknown)).starts_with(&format!("{UNKNOWN_NAME}{ONE_OF}*"))
        {
            return *t;
        }
        let class = self.class_name([&[][..], text].into_iter());
        let sym =
            self.intern(&format!("{UNKNOWN_NAME}{ONE_OF}*{:x}{class}", text_hash(text, |s| self.name(s).to_owned())));
        let token = Token::new(Tok::Cs(sym), span);
        if self.env.slot(sym).is_none() {
            let mut binding = Binding::builtin(Meaning::Unknown);
            let texts = [Vec::new(), [text, &[token]].concat()];
            binding.may = Some(texts.map(|t| text_meaning(t.into())).into_iter().collect::<Vec<_>>().into());
            self.env.constant(sym, binding);
        }
        token
    }

    /// The texts a token from [`Machine::one_of`] stands for. `None` for
    /// any other token.
    pub(crate) fn one_of_members(&self, t: Token) -> Option<Vec<Rc<[Token]>>> {
        let sym = t.cs().filter(|&sym| {
            self.out.interner.own(sym)
                && self.name(sym).starts_with(UNKNOWN_NAME)
                && self.name(sym)[UNKNOWN_NAME.len()..].starts_with(ONE_OF)
        })?;
        let may = self.env.slot(sym)?.may.as_ref()?;
        Some(may.iter().filter_map(|m| m.as_macro().map(|m| m.replacement_text.rc())).collect())
    }

    /// [`Machine::case_shifted`] of text that is not known: each text it may be, or its class.
    pub(crate) fn unknown_shifted(&mut self, table: CodeTable, t: Token) -> Token {
        use crate::engine::tex::{UNKNOWN_ANY, UNKNOWN_LETTER};
        const NUMBER: TextClass = TextClass(TextClass::NUMBER.0 | TextClass::SPACE.0);
        const PLAIN: TextClass = TextClass(TextClass::NUMBER.0 | TextClass::OTHER.0);
        let (class, one, len, cs) = match (t.tok, self.one_of_nested(t)) {
            (_, Nested::Open(open)) => {
                let each = |m: &mut Self, x: &Rc<[Token]>| x.iter().map(|x| m.case_shifted(table, *x)).collect();
                let texts = open.texts.iter().map(|x| each(self, x)).collect();
                return self.one_of(texts, t.span);
            }
            (_, Nested::Again | Nested::Deep) => (TextClass::ANY, false, None, Vec::new()),
            (Tok::Chr(_, Catcode::Other), _) => (TextClass::of(t.tok), true, Some(1), Vec::new()),
            (Tok::Chr(_, cat), _) => {
                let any = if cat == Catcode::Letter { UNKNOWN_LETTER } else { UNKNOWN_ANY };
                return Token::new(Tok::Chr(any, cat), t.span);
            }
            _ => match self.typed_shape(t) {
                Some((class, one, cs)) => (class, one, self.text_len(t), cs),
                None => return t,
            },
        };
        let stays = |c| self.char_code_known(table, c).is_some_and(|code| shifted_char(c, code) == c);
        // A number whose characters all stay is the same text. Other text is any of its categories, no longer itself.
        if NUMBER.contains(class) && "0123456789+-., ".chars().all(stays) {
            return t;
        }
        let kept = class.0 & !TextClass::HEX.0 | if class.meets(PLAIN) { PLAIN.0 } else { 0 };
        self.unknown_text(Unk::Class(TextClass(kept), one, len, &cs), t.span)
    }

    /// [`Machine::one_of_members`] for a walk that goes into the texts. A text may hold its own token (a repetition,
    /// [`Machine::repeat_token`]) or nest one-of tokens pass by pass, so the walk ends at a token it is already inside
    /// ([`Nested::Again`]), one past `limits.meaning_set` levels ([`Nested::Deep`]), or past the step's walk budget
    /// ([`Machine::walk`]). Texts naming a one-of many times would make a tree far larger than the texts. The texts
    /// stay open until the value is dropped.
    pub(crate) fn one_of_nested(&self, t: Token) -> Nested {
        let Some(texts) = self.one_of_members(t) else { return Nested::No };
        let sym = t.cs().expect("a one-of token is a name");
        let mut open = self.one_of_open.0.borrow_mut();
        if open.contains(&sym) {
            return Nested::Again;
        }
        if open.len() >= usize::from(self.limits.meaning_set) || !self.walk(texts.len()) {
            return Nested::Deep;
        }
        open.push(sym);
        Nested::Open(Opened { texts, open: Open(self.one_of_open.0.clone()) })
    }

    /// At `-vvvv`, prints the sizes of the main tables at each new 256 MiB high.
    fn report_memory(&mut self, paths: &Paths) {
        let mb = crate::analysis::budget::in_use() >> 28;
        if mb <= self.out.memory_reported {
            return;
        }
        self.out.memory_reported = mb;
        let sum = |cs: &mut dyn Iterator<Item = &Config>| {
            cs.fold([0usize; 4], |mut a, c| {
                a[0] += 1;
                a[1] += c.env.len();
                a[2] += c
                    .state
                    .input
                    .iter()
                    .map(|f| match f {
                        Frame::Returned(t) => t.len(),
                        _ => 1,
                    })
                    .sum::<usize>();
                a[3] += c.state.call_recs.len() + c.state.scans.len();
                a
            })
        };
        let groups = [
            ("parked", sum(&mut paths.parked.iter())),
            ("done", sum(&mut paths.done.iter())),
            ("arrived", sum(&mut paths.arrived.iter())),
            ("heads", sum(&mut paths.heads.iter().map(|h| &h.config))),
            ("loops", sum(&mut paths.loops.iter().chain(&paths.stopped).map(|l| &l.joined))),
            ("cut", sum(&mut paths.cut.iter().map(|c| &c.1))),
            ("shelved", sum(&mut paths.shelved.iter().map(|s| &s.config))),
        ];
        let facts = &self.out.facts;
        crate::util::progress::note!(
            "satex: memory {} MiB at {:?}: paths {:?} | env trail/journal/recent/forks {:?} | defs {} exps {} occs {} diags {} | graph {} {} | names {} | calls {} {} memo {} MiB | sites {} {} {} diag_seen {} | undo {} copies {} written {} reads {} keys {} | summaries {} {} gaps {}",
            crate::analysis::budget::in_use() >> 20,
            self.position_span(),
            groups,
            self.env.sizes(),
            facts.defs.len(),
            facts.expansions.len(),
            facts.occurrences.len(),
            facts.diagnostics.len(),
            self.out.graph.len(),
            self.out.graph.edge_count(),
            self.out.interner.len(),
            self.call_runs.size(),
            self.call_recs.len(),
            self.memos.bytes >> 20,
            self.definition_sites.size(),
            self.expansion_sites.size(),
            self.cond_sites.len(),
            self.diag_seen.len(),
            self.undo.len(),
            self.copies.len(),
            self.written_lines.len(),
            self.name_reads.list.len(),
            self.key_names.len(),
            self.scratch.loop_summaries.len(),
            self.scratch.summarized.len(),
            self.scratch.cond_gaps.len(),
        );
    }

    /// At `-vvvv`, prints where the waiting paths are, most crowded places
    /// first, to show why they do not join.
    fn report_paths(&self, paths: &Paths, commands: u64) {
        /// Commands between two reports.
        const EVERY: u64 = 20_000;
        /// Places a report names.
        const SHOWN: usize = 6;
        if paths.parked.is_empty() || !commands.is_multiple_of(EVERY) {
            return;
        }
        let mut places: HashMap<String, Vec<usize>> = HashMap::default();
        for (i, p) in paths.parked.iter().enumerate() {
            let top: Vec<String> = p.key.places.iter().rev().take(2).map(|place| self.describe_place(place)).collect();
            let at = format!(
                "progress {} depth {} groups {} conds {} mode {:?}: {}",
                p.key.progress,
                p.key.places.len(),
                p.key.groups.len(),
                p.key.conds.len(),
                p.tag.mode,
                top.join(" <- ")
            );
            places.entry(at).or_default().push(i);
        }
        // The openers of groups that some paths are in but the shallowest is not.
        let floor = paths.parked.iter().map(|p| p.key.groups.len()).min().unwrap_or(0);
        let mut openers: HashMap<String, usize> = HashMap::default();
        for p in &paths.parked {
            for at in p.env.openers().into_iter().skip(floor) {
                *openers.entry(format!("{}:{}", self.out.short_name(at.file), at.line)).or_default() += 1;
            }
        }
        let mut openers: Vec<(String, usize)> = openers.into_iter().collect();
        openers.sort_by_key(|o| std::cmp::Reverse(o.1));
        if !openers.is_empty() {
            crate::util::progress::note!(
                "satex: groups open on some paths only, by opener: {:?}",
                &openers[..openers.len().min(SHOWN)]
            );
        }
        let mut places: Vec<(String, Vec<usize>)> = places.into_iter().collect();
        places.sort_by_key(|p| std::cmp::Reverse(p.1.len()));
        crate::util::progress::note!(
            "satex: {} waiting, at {}:",
            crate::util::plural(paths.parked.len(), "path"),
            crate::util::plural(places.len(), "place")
        );
        for (at, which) in places.into_iter().take(SHOWN) {
            // What keeps the first two paths apart.
            let apart = match which.as_slice() {
                [x, y, ..] => {
                    let (a, b) = (&paths.parked[*x], &paths.parked[*y]);
                    let parts = [
                        ("places", a.key.places == b.key.places),
                        ("conds", a.key.conds == b.key.conds),
                        ("groups", a.key.groups == b.key.groups),
                        ("tag", a.tag == b.tag),
                    ];
                    let differ: Vec<&str> = parts.iter().filter(|p| !p.1).map(|p| p.0).collect();
                    let conds = |c: &Config| -> Vec<String> {
                        c.key
                            .conds
                            .iter()
                            .map(|((limit, at), _)| format!("{limit:?}@{}:{}", self.out.short_name(at.file), at.line))
                            .collect()
                    };
                    let detail = if differ.contains(&"conds") {
                        format!(" {:?} vs {:?}", conds(a), conds(b))
                    } else {
                        String::new()
                    };
                    format!(" (apart by {differ:?}{detail})")
                }
                _ => String::new(),
            };
            crate::util::progress::note!("  {}x {at}{apart}", which.len());
        }
    }

    fn describe_place(&self, place: &Place) -> String {
        /// How many tokens of a list a report shows.
        const TOKENS: usize = 8;
        match place {
            Place::File(file, offset, ..) => format!("{}@{offset}", self.out.short_name(*file)),
            Place::Tokens(toks, pos) => {
                format!(
                    "[{}]",
                    crate::engine::tex::detokenize(&toks[*pos..toks.len().min(pos + TOKENS)], &self.out.interner)
                )
            }
            Place::Returned(toks) => {
                format!("back[{}]", crate::engine::tex::detokenize(&toks[..toks.len().min(TOKENS)], &self.out.interner))
            }
            Place::Pseudo(id, _, at) => format!("scantokens {}:{}:{}@{at}", id.file, id.line, id.col),
            Place::Boundary => "boundary".into(),
        }
    }

    /// Continues as `config`.
    fn resume_config(&mut self, fork: &Fork, config: Config) {
        self.restore_path(config.state);
        self.env.resume(fork, config.env);
        (self.scratch.page_assumed, self.scratch.page_flip) = (None, None);
    }

    /// [`Machine::join_configs`] for passes of one loop or recursion. After
    /// such a join, an earlier one-of token mixes several passes' choices, so
    /// later splits must no longer narrow it ([`Machine::split_one_of_groups`]).
    fn join_passes(
        &mut self,
        fork: &Fork,
        a: &Config,
        b: &Config,
        widen: Option<Reach>,
        paired: bool,
    ) -> (Config, Growth) {
        self.carried.passes_joined = self.carried.passes_joined.wrapping_add(1);
        self.join_configs(fork, a, b, widen, paired)
    }

    /// The least upper bound of two paths at one place, and what it adds over
    /// `a`. The bindings stay relative to `fork`.
    fn join_configs(
        &mut self,
        fork: &Fork,
        a: &Config,
        b: &Config,
        reach: Option<Reach>,
        paired: bool,
    ) -> (Config, Growth) {
        let widen = reach.is_some();
        let span = self.position_span();
        self.out.heat(|h| &mut h.joins, span);
        // Many joins can run in one step, so check `limits.memory` here too.
        if crate::analysis::budget::over() {
            self.check_budget();
        }
        let after: Vec<Option<Vec<Token>>> = a
            .env
            .after()
            .into_iter()
            .zip(b.env.after())
            .map(|(x, y)| {
                (!same_text(x, y)).then(|| match widen {
                    true => self.repeat_join(x, y, span),
                    // Paths that differ in this code never join ([`same_code`]),
                    // so only passes of one loop get here.
                    false => self.join_texts(x, y, false, true, span).into_iter().collect(),
                })
            })
            .collect();
        let syms = self.typed_syms();
        let typed = crate::engine::env::typed!(self, syms);
        self.out.joined_slots += (a.env.len() + b.env.len()) as u64;
        let (env, slots, waiting) = self.env.join_paths(fork, &a.env, &b.env, &typed, (reach, paired), &after);
        self.mint();
        // When widening, a name built from a number (`\csname f\the\i`) belongs to a family that may be defined
        // ([`Wild`]). Its members stay defined, and one more member is no growth, or a loop defining one more such name
        // per pass never converges.
        let slots = match widen {
            false => slots,
            true => slots
                .into_iter()
                .filter(|&sym| {
                    let name = self.name(sym).to_string();
                    if name.contains(crate::analysis::machine::NAME_NUMBER) {
                        return false;
                    }
                    match digit_run(&name).filter(|_| !self.is_unknown_name(sym)) {
                        Some((prefix, suffix)) => {
                            let meaning = self.env.at_fork(fork, sym.0).map_or(Meaning::Undefined, |b| b.meaning);
                            let real = !matches!(meaning, Meaning::Primitive(Primitive::Relax));
                            self.wild.add(prefix, suffix, true, real.then_some(meaning), self.env.sets.meanings);
                            false
                        }
                        None => true,
                    }
                })
                .collect(),
        };
        let mut growth = Growth { slots, parts: Vec::new() };
        if waiting {
            growth.parts.push("aftergroup");
        }
        let mut state = a.state.clone();
        let (x, y) = (&mut state, &b.state);
        // Every field is listed, so a new one must say how two paths join in it.
        #[rustfmt::skip]
        let PathState {
            // Joined below.
            mode: _, list: _, cds: _, conds: _, parted_by: _, material: _, call_recs: _, learn_forks: _,
            approximated: _, blind: _, on_joined: _, arm: _, read_outside: _, ran_off: _, dropping: _, scan_starts: _,
            loop_bounds: _, cut_taint: _, page_touched: _, page_grew: _, outputs: _, pending: _, natural: _,
            main_tail: _, main_depth: _, wild: _, scans: _, catcodes: _, end_line: _, streams: _,
            after_assignment: _, script_pending: _, math_operand: _, halted: _, align_state: _, cell_base: _,
            last_named_cs: _, doc_mark: _,
            // Alike, or the caller's to join ([`Key`], [`same_code`], [`Machine::widen_input`]).
            input: _, source_progress: _, lines_read: _, prefixes: _, script_groups: _, job_ended: _,
            // Follow the input's files and calls.
            packages: _, file_depth: _, within: _, env_stack: _, file_calls: _, identifying: _,
            // Set around the scan both run in, or used up by its command.
            par: _, long_argument: _, runaway: _, edef_depth: _, pdf_string: _, noexpanded: _,
            // Where paths part, meet and are cut: the analysis' own, no TeX state.
            summary_of: _, at_join: _, fi_mark: _, mode_split: _, guard_seen: _, path_id: _, saved: _,
            // Only place or describe what is reported.
            section: _, call_shape: _, last_file: _, file_call: _, pages: _, loaded: _, quantity: _,
            recent_file_spans: _, reader: _,
        } = y;
        let mode = (x.mode.union(y.mode), x.list.union(y.list));
        if mode != (x.mode, x.list) {
            growth.parts.push("mode");
        }
        (x.mode, x.list) = mode;
        // Keep the longer dependency list whole, with the conditionals that
        // pushed it, so their `\fi`s pop it in step.
        if y.cds.len() > x.cds.len() {
            (x.cds, x.conds) = (y.cds.clone(), y.conds.clone());
        }
        if x.parted_by != y.parted_by {
            x.parted_by = None;
        }
        *x.material |= *y.material;
        Self::join_call_recs(&mut x.call_recs, &y.call_recs);
        x.learn_forks = x.learn_forks.max(y.learn_forks);
        x.approximated |= y.approximated;
        x.blind |= y.blind;
        x.on_joined |= y.on_joined;
        x.arm |= y.arm;
        x.read_outside |= y.read_outside;
        x.ran_off = x.ran_off.or(y.ran_off);
        // The join keeps a pending error only if every joined path has one.
        // A path without one is a feasible run that covers the other's recovery.
        x.dropping = match (x.dropping.0.take(), &y.dropping) {
            (Some(e), (Some(_), p, b, n)) => (Some(e), x.dropping.1 || *p, x.dropping.2 || *b, x.dropping.3 || *n),
            _ => (None, false, false, false),
        };
        for (p, q) in x.scan_starts.iter_mut().zip(&y.scan_starts) {
            p.1 |= q.1;
        }
        // For each loop, keep the larger bound its last pass started with, so a
        // pass counts as shrinking only if it is below both.
        x.loop_bounds.join(&y.loop_bounds);
        x.cut_taint = match (x.cut_taint, y.cut_taint) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        x.page_touched |= y.page_touched;
        x.page_grew |= y.page_grew;
        // The files may hold what either path wrote (tex.web § 1370).
        self.note_parted(&x.outputs, &y.outputs, &x.pending, &y.pending);
        x.outputs = super::join_outputs(&x.outputs, &y.outputs, usize::from(self.limits.meaning_set));
        x.pending = super::join_pending(&x.pending, &y.pending, usize::from(self.limits.meaning_set));
        // A word still being set on one path and finished on the other: settle
        // the pending characters on both, so the sizes join instead of widening.
        let (p, q) = match (*x.natural.peek(), *y.natural.peek()) {
            (Some(p), Some(q)) if p.pending != q.pending => {
                (Some(self.settled_for_join(p)), Some(self.settled_for_join(q)))
            }
            pair => pair,
        };
        // The join looks at both paths' lists.
        x.natural.adopt(&y.natural);
        *x.natural = crate::engine::mode::join_natural(p, q);
        // A pass that changed the list's length may run any number of times.
        if widen && let (Some(p), Some(q), Some(n)) = (p, q, x.natural.as_mut()) {
            if p.along != q.along {
                n.along = crate::engine::mode::Dim::ANY;
            }
            if p.para.along != q.para.along {
                n.para.along = crate::engine::mode::Dim::ANY;
            }
        }
        *x.main_tail = x.main_tail.merge(*y.main_tail);
        *x.main_depth =
            crate::engine::mode::Dim::range(x.main_depth.lo.min(y.main_depth.lo), x.main_depth.hi.max(y.main_depth.hi));
        // The length of the list a pass built is state like a binding. A join
        // that grew it (a page with one more rule) runs another pass, so the
        // skipped passes are covered by the widened one.
        let length = |n: Option<crate::engine::mode::Natural>| n.map(|n| (n.along, n.para.along));
        if length(*x.natural.peek()) != length(*a.state.natural.peek()) {
            growth.parts.push("list");
        }
        // A new family of names defined by a pass is growth, since the join's
        // bindings do not contain it.
        if x.wild.lacks(&y.wild) {
            growth.parts.push("names");
        }
        x.wild.union(&y.wild, self.env.sets.meanings);
        // Join what the scans in progress produced: the common beginning and
        // end, with one token for either middle.
        for (p, q) in x.scans.iter_mut().zip(&y.scans) {
            p.paired.retain(|l| q.paired.contains(l));
            if let Some(joined) = self.join_accum(p, q, widen, span) {
                *p = joined;
                growth.parts.push("scan");
            }
        }
        // Category codes (tex.web § 232), the line end (§ 240), a waiting token
        // (§ 1269) and `\openin` streams (§ 480) that differ become unknown.
        let catcodes = x.catcodes.clone();
        x.catcodes.join_widen(&y.catcodes, widen);
        if x.catcodes != catcodes {
            growth.parts.push("catcodes");
        }
        let end_line = x.end_line.join(y.end_line);
        if end_line != x.end_line {
            growth.parts.push("endlinechar");
        }
        x.end_line = end_line;
        let streams = join_streams(&x.streams, &y.streams, widen, usize::from(self.limits.value_set));
        if !same_streams(&x.streams, &streams) {
            growth.parts.push("streams");
        }
        x.streams = streams;
        // A waiting `\afterassignment` token (tex.web § 1269) joins like the
        // `\aftergroup` ones: one token for either, or none.
        if x.after_assignment.map(|t| t.tok) != y.after_assignment.map(|t| t.tok) {
            let text = |t: Option<Token>| -> Rc<[Token]> { Rc::from(t.into_iter().collect::<Vec<_>>()) };
            let joined = match widen {
                true => {
                    self.unknown_text(Unk::Of(&[&text(x.after_assignment)[..], &text(y.after_assignment)[..]]), span)
                }
                false => self.one_of(vec![text(x.after_assignment), text(y.after_assignment)], span),
            };
            if x.after_assignment.map(|t| t.tok) != Some(joined.tok) {
                growth.parts.push("afterassignment");
            }
            x.after_assignment = Some(joined);
        }
        // Passes that differ in what they await of the next token await nothing:
        // no path is charged another's missing operand.
        if a.tag.awaited != b.tag.awaited {
            (x.script_pending, x.math_operand) = (None, None);
        }
        // Passes that end their cell at different `&`: which one does is not known, so none is
        // taken for it as it is read.
        if a.tag.braces != b.tag.braces && x.cell_base.take().is_some() {
            growth.parts.push("cell");
        }
        if x.last_named_cs != y.last_named_cs {
            x.last_named_cs = Some(self.unknown);
        }
        // Either may have written since its own mark.
        x.doc_mark = x.doc_mark.min(y.doc_mark);
        x.halted = false;
        (Config::new(state, env, a.ended && b.ended), growth)
    }
}

impl Machine<'_> {
    /// Joins what two paths produced in one scan. `None` when the texts are
    /// equal. When widening, or when the differing middle is not brace balanced
    /// (one token cannot stand for a `}`), the middle becomes unknown text. An
    /// unknown token already there absorbs what follows, so the join settles.
    fn join_accum(&mut self, a: &Accum, b: &Accum, widen: bool, span: Span) -> Option<Accum> {
        if a.name.is_some() || b.name.is_some() {
            return join_names(a, b, usize::from(self.limits.meaning_set));
        }
        if a.number.is_some() || b.number.is_some() {
            let number = join_numbers(a.number, b.number);
            let spell = a.spell.filter(|_| a.spell == b.spell);
            return (number != a.number || spell != a.spell).then(|| Accum { number, spell, ..a.clone() });
        }
        let (p, q) = (a.to_vec(), b.to_vec());
        if same_text(&p, &q) {
            return None;
        }
        // Two typed-digit numbers count as alike, and their hull replaces them.
        let typed =
            |m: &Self, t: &Token| t.cs().filter(|&s| m.typed_slice(s).is_none()).and_then(|s| m.typed_digits_of(s));
        let alike = |m: &Self, x: &Token, y: &Token| x.tok == y.tok || (typed(m, x).is_some() && typed(m, y).is_some());
        let head = p.iter().zip(&q).take_while(|(x, y)| alike(self, x, y)).count();
        let tail = p[head..].iter().rev().zip(q[head..].iter().rev()).take_while(|(x, y)| alike(self, x, y)).count();
        let (orig, mut p, q) = (p.clone(), p, q);
        let aligned: Vec<usize> = (0..head).chain(p.len() - tail..p.len()).collect();
        for i in aligned {
            let j = if i < head { i } else { q.len() - (p.len() - i) };
            // When widening, a hull that grew jumps to the end of its range.
            if p[i].tok != q[j].tok
                && let (Some(x), Some(y)) = (typed(self, &p[i]), typed(self, &q[j]))
                && let hull = if widen { x.widen(&x.join(&y)) } else { x.join(&y) }
                && hull != x
                && let [t] = self.digits_in(hull, p[i].span)[..]
            {
                p[i] = t;
            }
        }
        // When widening, unknown and typed text next to the change is included
        // in it, so repeated growth is absorbed by one token.
        let (mut head, mut tail) = (head, tail);
        if widen {
            let open = |m: &Self, t: &Token| {
                matches!(t.tok, Tok::Cs(s) if m.is_unknown_marker(s)) || m.typed_shape(*t).is_some()
            };
            while head > 0 && open(self, &p[head - 1]) {
                head -= 1;
            }
            while tail > 0 && open(self, &p[p.len() - tail]) && open(self, &q[q.len() - tail]) {
                tail -= 1;
            }
        }
        let (head, tail) = whole_middles(&p, &q, head, tail);
        let (mp, mq) = (&p[head..p.len() - tail], &q[head..q.len() - tail]);
        if mp.is_empty() && mq.is_empty() {
            return (!same_text(&p, &orig)).then(|| a.with(p));
        }
        let mut text = p[..head].to_vec();
        let unknown = Tok::Cs(self.unknown);
        let last_unknown = text.last().is_some_and(|t| t.tok == unknown);
        if last_unknown {
        } else if widen && mp.iter().chain(mq).any(|t| t.tok == unknown) {
            text.push(self.unknown_of(&[mp, mq], span));
        } else if !balanced(mp) || !balanced(mq) {
            // One token cannot stand for a brace. It covers the characters of
            // both sides, with braces counted as other characters.
            let brace = |t: &&Token| matches!(t.tok, Tok::Chr(_, Catcode::Begin | Catcode::End));
            let bare = |t: &[Token]| -> Vec<Token> { t.iter().filter(|t| !brace(t)).copied().collect() };
            let braces = mp.iter().chain(mq).any(|t| brace(&t));
            let token = match self.cover(&[&bare(mp), &bare(mq)]) {
                Some((class, one, _, cs)) => {
                    let class = if braces { class.union(TextClass::OTHER) } else { class };
                    self.unknown_text(Unk::Class(class, one, None, &cs), span)
                }
                None => self.unknown_of(&[mp, mq], span),
            };
            text.push(token);
        } else if widen {
            let token = self.unknown_text(Unk::Of(&[mp, mq]), span);
            text.push(token);
        } else {
            let token = self.one_of(vec![Rc::from(mp), Rc::from(mq)], span);
            text.push(token);
        }
        text.extend_from_slice(&p[p.len() - tail..]);
        (!same_text(&text, &orig)).then(|| a.with(text))
    }
}

/// Joins two [`Unit::Number`] results: the value if equal, else their hull,
/// else unknown.
fn join_numbers(
    a: Option<(Option<i64>, Option<Num>)>,
    b: Option<(Option<i64>, Option<Num>)>,
) -> Option<(Option<i64>, Option<Num>)> {
    let hull = |n: Option<(Option<i64>, Option<Num>)>| n.and_then(|(v, abs)| v.map(Num::exact).or(abs));
    match (a, b) {
        (Some(x), Some(y)) if x == y => Some(x),
        _ => Some((None, hull(a).zip(hull(b)).map(|(x, y)| x.join(&y)))),
    }
}

/// Joins two names being built. `None` when they are equal. Otherwise the
/// set of names either built, up to `meaning_set` of them, and beyond that
/// one name with an unknown part ([`join_name_parts`]).
fn join_names(a: &Accum, b: &Accum, limit: usize) -> Option<Accum> {
    let mut n = a.name.as_deref().cloned().unwrap_or_default();
    let other = b.name.as_deref().cloned().unwrap_or_default();
    let mut all = n.names.clone();
    let mut grew = false;
    for (name, took) in other.names.into_iter().zip(other.took) {
        match all.iter().position(|x| *x == name) {
            Some(i) => {
                let joined = super::join_took(&n.took[i], &took);
                grew |= joined.len() != n.took[i].len();
                n.took[i] = joined;
            }
            None => {
                all.push(name);
                n.took.push(took);
                grew = true;
            }
        }
    }
    if !grew && n.files == other.files && n.closed == other.closed && n.gap.contains(other.gap) {
        return None;
    }
    for file in other.files {
        if !n.files.contains(&file) {
            n.files.push(file);
        }
    }
    n.at = n.at.or(other.at);
    n.closed = n.closed && other.closed;
    n.stopped = n.stopped.or(other.stopped);
    n.gap = n.gap.union(other.gap);
    if n.number != other.number {
        n.number = None;
    }
    n.names = all;
    if n.names.len() > limit {
        n.collapse();
    }
    Some(Accum { name: Some(Box::new(n)), ..a.with(Vec::new()) })
}

/// Joins two names, each `(prefix, name)` (the prefix is set once an unknown
/// part was met), into the common beginning, an unknown part, and the common
/// end after it.
pub(crate) fn join_name_parts(x: (&Option<String>, &String), y: (&Option<String>, &String)) -> (String, String) {
    let (px, sx) = (x.0.as_deref().unwrap_or(x.1), x.1.as_str());
    let (py, sy) = (y.0.as_deref().unwrap_or(y.1), y.1.as_str());
    let prefix: String = px.chars().zip(py.chars()).take_while(|(c, d)| c == d).map(|(c, _)| c).collect();
    // Compare the ends only after the shared beginning, so the two do not overlap.
    let rest = |whole: bool, s: &str| if whole { s[prefix.len().min(s.len())..].to_string() } else { s.to_string() };
    let (sx, sy) = (rest(x.0.is_none(), sx), rest(y.0.is_none(), sy));
    let mut suffix: Vec<char> =
        sx.chars().rev().zip(sy.chars().rev()).take_while(|(c, d)| c == d).map(|(c, _)| c).collect();
    suffix.reverse();
    (prefix, suffix.into_iter().collect())
}

/// Whether two parked paths are alike except for the text they still read
/// before reaching their common input: same source place, same conditionals
/// and groups, same code waiting.
fn alike(a: &Config, b: &Config) -> bool {
    same_code(&a.tag, &b.tag) && !a.ended && !b.ended && a.key.progress == b.key.progress && same_stacks(a, b)
}

/// Whether two paths are in the same conditionals, groups and scans.
fn same_stacks(a: &Config, b: &Config) -> bool {
    let (x, y) = (&a.key, &b.key);
    x.conds == y.conds && x.groups == y.groups && x.scans == y.scans
}

/// The text the input levels hold, in reading order. `None` when one of
/// them is a file, which is not a token list.
fn pending(frames: &[&Frame]) -> Option<Vec<Token>> {
    let mut text = Vec::new();
    for frame in frames.iter().rev() {
        match frame {
            Frame::Tokens { toks, pos, .. } => text.extend_from_slice(&toks[*pos..]),
            Frame::Returned(tokens) => text.extend(tokens.iter().rev().copied()),
            _ => return None,
        }
    }
    Some(text)
}

/// Which of two input stacks (bottom first) is further back. At the first
/// level where they differ: the earlier position in the same file or list, or
/// the longer remaining text of two lists. If one is a prefix of the other,
/// the deeper one is further back, since it has more to read first.
fn place_order(a: &[Place], b: &[Place]) -> std::cmp::Ordering {
    // One key per level, compared in order, giving the total order `sort_by`
    // needs. Text further back (more left to read) comes first.
    let key = |p: &Place| match p {
        Place::File(f, i, ..) => (0, *f as usize, (*i as u64, 0)),
        Place::Pseudo(at, _, i) => (1, at.file as usize, (u64::from(at.line) << 32 | u64::from(at.col), *i)),
        Place::Tokens(t, i) => (2, usize::MAX - (t.len() - i), (0, 0)),
        Place::Returned(t) => (2, usize::MAX - t.len(), (0, 0)),
        Place::Boundary => (3, 0, (0, 0)),
    };
    let n = a.len().min(b.len());
    a[..n].iter().map(key).cmp(b[..n].iter().map(key)).then_with(|| b.len().cmp(&a.len()))
}

/// The componentwise minimum of `at` and the stamp of `frame`, if it is a token list.
pub(super) fn lower(at: Option<(usize, u64, u64)>, frame: Option<&Frame>) -> Option<(usize, u64, u64)> {
    let Some(Frame::Tokens { at: b, .. }) = frame else { return at };
    Some(at.map_or(*b, |a| (a.0.min(b.0), a.1.min(b.1), a.2.min(b.2))))
}

/// The stamp for a list joined from `frames`: the lowest of theirs, or `now`
/// for put-back text (dropping it loses no earlier writes).
fn stamp(frames: &[&Frame], now: (usize, u64, u64)) -> (usize, u64, u64) {
    frames.iter().fold(None, |at, f| lower(at, Some(f))).unwrap_or(now)
}

/// The input levels that still have something to read.
fn live_frames(input: &Input) -> Vec<&Frame> {
    input.iter().filter(|frame| place(frame).is_some()).collect()
}

/// The token an expansion reads next, `None` at a file.
fn next_token(input: &Input) -> Option<Token> {
    match live_frames(input).last()? {
        Frame::Tokens { toks, pos, .. } => toks.get(*pos).copied(),
        Frame::Returned(tokens) => tokens.last().copied(),
        _ => None,
    }
}

/// The tokens the token lists of `frames` still have to read.
fn frames_text<'f>(frames: &'f [&Frame]) -> impl Iterator<Item = &'f Token> {
    frames.iter().flat_map(|f| match f {
        Frame::Tokens { toks, pos, .. } => &toks[*pos..],
        Frame::Returned(tokens) => &tokens[..],
        _ => &[],
    })
}

/// How much each input level has left to read, the outermost first: what stands further out counts more, as reading it
/// ends all that stands in it. A file is told by [`Machine::source_progress`].
fn text_left<'f>(input: impl Iterator<Item = &'f Frame>) -> Vec<usize> {
    let left = |f: &Frame| match f {
        Frame::Tokens { toks, pos, .. } => toks.len() - pos,
        Frame::Pseudo { mouth, pos, .. } => mouth.text().len().saturating_sub(mouth.offset() + pos),
        Frame::Returned(tokens) => tokens.len(),
        Frame::File { .. } | Frame::Boundary => 0,
    };
    input.map(left).filter(|&n| n > 0).collect()
}

/// The position of one input level, `None` once it is used up.
pub(super) fn place(frame: &Frame) -> Option<Place> {
    match frame {
        Frame::File { mouth, .. } => Some(Place::File(
            mouth.file,
            mouth.offset(),
            (mouth.ending(), mouth.readings.clone()),
            mouth.source().clone(),
        )),
        Frame::Tokens { toks, pos, .. } => (*pos < toks.len()).then(|| Place::Tokens(toks.clone(), *pos)),
        Frame::Pseudo { mouth, at, pos, .. } => Some(Place::Pseudo(*at, mouth.text().clone(), mouth.offset() + pos)),
        Frame::Returned(tokens) => (!tokens.is_empty()).then(|| Place::Returned(tokens.clone())),
        Frame::Boundary => Some(Place::Boundary),
    }
}

/// A 128-bit hash of a text, used to name it (collisions are not expected in
/// practice). Control sequences hash by name, not symbol number, so names and
/// set order do not depend on what the run interned before.
pub(super) fn text_hash(text: &[Token], name: impl Fn(Sym) -> String) -> u128 {
    use std::hash::{Hash, Hasher};
    let half = |salt: u8| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        salt.hash(&mut hasher);
        for token in text {
            match token.tok {
                Tok::Cs(sym) => (0u8, name(sym)).hash(&mut hasher),
                tok => (1u8, tok).hash(&mut hasher),
            }
        }
        hasher.finish()
    };
    (u128::from(half(0)) << 64) | u128::from(half(1))
}

/// Two names in order, their runs of digits compared as numbers.
fn natural_order(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut x, mut y) = (a.as_bytes(), b.as_bytes());
    let digits = |s: &[u8]| s.iter().take_while(|c| c.is_ascii_digit()).count();
    loop {
        let (i, j) = (digits(x), digits(y));
        let order = match (i, j) {
            (0, _) | (_, 0) => match (x.first(), y.first()) {
                (Some(c), Some(d)) => c.cmp(d),
                (c, d) => return c.cmp(&d),
            },
            _ => {
                let lead = |s: &[u8]| s.iter().take_while(|&&c| c == b'0').count();
                let (p, q) = (&x[lead(&x[..i]).min(i)..i], &y[lead(&y[..j]).min(j)..j]);
                p.len().cmp(&q.len()).then_with(|| p.cmp(q))
            }
        };
        if order.is_ne() {
            return order;
        }
        (x, y) = (&x[i.max(1)..], &y[j.max(1)..]);
    }
}

/// Splits a name that ends in digits (a loop counter, `l_test_flag12`)
/// before the digits: the prefix, and an empty suffix.
fn digit_run(name: &str) -> Option<(String, String)> {
    // satex's own names (`\count10`'s slot, markers) are not a generated family.
    if name.starts_with('\u{2}') {
        return None;
    }
    let prefix = name.trim_end_matches(|c: char| c.is_ascii_digit());
    (!prefix.is_empty() && prefix.len() < name.len()).then(|| (prefix.to_string(), String::new()))
}

/// Whether two keys are at the same place except for digits in their token
/// lists: same number of levels, same conditionals and groups, and every
/// level equal or the same text once runs of digits are collapsed.
fn alike_places(a: &Key, b: &Key, typed: &crate::engine::env::Typed) -> bool {
    a.progress == b.progress
        && a.conds == b.conds
        && a.groups == b.groups
        && a.scans == b.scans
        && a.places.len() == b.places.len()
        && a.places.iter().zip(&b.places).all(|(x, y)| same_place(x, y, typed))
}

/// `key` without the token lists above the entry's `places` levels that hold
/// only `\fi`, and without the conditionals they close. `None` unless they
/// close every conditional opened after the entry's `conds`.
fn fi_tail(key: &Key, (places, conds): (usize, usize), is_fi: &dyn Fn(Tok) -> bool) -> Option<Key> {
    let mut fis = 0;
    let mut kept = Vec::with_capacity(key.places.len());
    for (i, p) in key.places.iter().enumerate() {
        match place_text(p) {
            Some(t) if i >= places && !t.is_empty() && t.iter().all(|x| is_fi(x.tok)) => fis += t.len(),
            _ => kept.push((*p).clone()),
        }
    }
    (fis > 0 && key.conds.len() == conds + fis).then(|| Key {
        progress: key.progress,
        places: kept,
        conds: key.conds[..conds].to_vec(),
        groups: key.groups.clone(),
        scans: key.scans.clone(),
    })
}

/// `input` without the `\fi`-only token lists above `places` live levels.
fn fi_frames_dropped(input: &Input, places: usize, is_fi: &dyn Fn(Tok) -> bool) -> Input {
    let mut live = 0;
    let mut out = Vec::with_capacity(input.len());
    for frame in &input.0 {
        if let Some(p) = place(frame) {
            live += 1;
            if live > places && place_text(&p).is_some_and(|t| !t.is_empty() && t.iter().all(|x| is_fi(x.tok))) {
                continue;
            }
        }
        out.push(frame.clone());
    }
    Input(out, Default::default(), Default::default())
}

/// The text a token-list level still has to read.
fn place_text(p: &Place) -> Option<&[Token]> {
    match p {
        Place::Tokens(t, i) => Some(&t[*i..]),
        Place::Returned(t) => Some(&t[..]),
        _ => None,
    }
}

/// Whether `x` and `y` read the same text, ignoring unknown digits.
fn same_place(x: &Place, y: &Place, typed: &crate::engine::env::Typed) -> bool {
    if x == y {
        return true;
    }
    let (Some(p), Some(q)) = (place_text(x), place_text(y)) else { return false };
    // Before the first unknown text, the runs are the texts: known tokens apart there set the places apart without
    // building runs.
    let plain = |t: &Token| typed.classify(t).is_none();
    let first = p.iter().zip(q).position(|(a, b)| a.tok != b.tok || !plain(a) || !plain(b));
    match first {
        Some(k) if plain(&p[k]) && plain(&q[k]) => return false,
        None if p.len() == q.len() => return true,
        _ => {}
    }
    let runs = |t| crate::engine::env::unknown_runs(t, typed);
    same_text(&runs(p), &runs(q))
}

/// Whether `key` has moved past a frame below the head `head`: at the first
/// level where they differ, it is further on in the same file or token list.
/// Only that is final. A frame popped and pushed again (a tail call,
/// `\unspace`'s loop) may bring the head back, so it stays.
fn left(head: &Key, key: &Key, typed: &crate::engine::env::Typed) -> bool {
    let below = &head.places[..head.places.len().saturating_sub(1)];
    below.iter().zip(&key.places).find(|(x, y)| !same_place(x, y, typed)).is_some_and(|(x, y)| further(x, y))
}

/// Whether `y` is `x` read further: the same file or token list, further on.
fn further(x: &Place, y: &Place) -> bool {
    match (x, y) {
        (Place::File(f, i, ..), Place::File(g, j, ..)) => f == g && j > i,
        (Place::Tokens(a, i), Place::Tokens(b, j)) => Rc::ptr_eq(a, b) && j > i,
        (Place::Pseudo(_, a, i), Place::Pseudo(_, b, j)) => Rc::ptr_eq(a, b) && j > i,
        _ => false,
    }
}

/// Shortens the common `tail` of `p` and `q`, else their common `head`, until both middles are balanced: `\out{a}` and
/// `\gdef\x{}` share a `}`, but each closes a brace of its own. Both stay where no shortening does.
fn whole_middles(p: &[Token], q: &[Token], head: usize, tail: usize) -> (usize, usize) {
    let depth = |t: &Token| match t.tok {
        Tok::Chr(_, Catcode::Begin) => 1i64,
        Tok::Chr(_, Catcode::End) => -1,
        _ => 0,
    };
    // The braces a middle leaves open, and the lowest depth in it.
    let level = |text: &[Token]| {
        text.iter().fold((0i64, 0i64), |(open, low), t| {
            let open = open + depth(t);
            (open, low.min(open))
        })
    };
    let whole = [(0, 0); 2];
    let start = [level(&p[head..p.len() - tail]), level(&q[head..q.len() - tail])];
    let (mut now, mut kept) = (start, tail);
    while now != whole && kept > 0 && now.iter().all(|l| l.1 == 0) {
        for (l, text) in now.iter_mut().zip([p, q]) {
            let open = l.0 + depth(&text[text.len() - kept]);
            *l = (open, l.1.min(open));
        }
        kept -= 1;
    }
    if now == whole {
        return (head, kept);
    }
    (now, kept) = (start, head);
    while now != whole && kept > 0 {
        kept -= 1;
        for (l, text) in now.iter_mut().zip([p, q]) {
            let first = depth(&text[kept]);
            *l = (first + l.0, (first + l.1).min(0));
        }
    }
    if now == whole { (kept, tail) } else { (head, tail) }
}

/// Whether every `{` in `text` is closed in it and every `}` opened.
pub(crate) fn balanced(text: &[Token]) -> bool {
    let mut depth = 0i64;
    for t in text {
        match t.tok {
            Tok::Chr(_, Catcode::Begin) => depth += 1,
            Tok::Chr(_, Catcode::End) => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    depth == 0
}

/// Keeps only the newest `n` entries of a drive's loop table ([`crate::project::config::Limits::loop_heads`]).
/// A deque: entries hold path states, and dropping the front moves none of the others.
fn keep_last<T>(table: &mut std::collections::VecDeque<T>, n: u16) {
    let excess = table.len().saturating_sub(usize::from(n.max(1)));
    table.drain(..excess);
}

/// Whether two token lists are the same text.
pub(crate) fn same_text(a: &[Token], b: &[Token]) -> bool {
    a.iter().map(|t| t.tok).eq(b.iter().map(|t| t.tok))
}

/// The meaning a one-of token has for one of its texts: a parameterless
/// macro ([`Machine::one_of`]).
pub(crate) fn text_meaning(text: Rc<[Token]>) -> Meaning {
    Meaning::Macro(Rc::new(MacroDef {
        parameter_text: Default::default(),
        arg_spec: None,
        replacement_text: text.into(),
        long: false,
        outer: false,
        protected: false,
    }))
}

/// Whether two paths run the same code at their group ends and after the next assignment (same prefixes: `\global` on
/// one path only is another assignment), await the same of the next token (a script's operand), and end an alignment's
/// cell at the same `&` (§ 342). If not, they are at different points.
fn same_code(a: &Tag, b: &Tag) -> bool {
    let code = |t: &Tag| (t.after_assignment, t.prefixes, t.awaited, t.braces);
    a.after == b.after && a.ends == b.ends && code(a) == code(b)
}

/// The groups a stack holds: a toks or macro text of top-level `{…}`
/// groups only, at least one.
fn stack_depth(b: &Binding) -> Option<usize> {
    let text: &[Token] = match (&b.value, &b.meaning) {
        (Value::Toks(t), _) => t,
        (_, Meaning::Macro(m)) if m.arity() == 0 => &m.replacement_text,
        _ => return None,
    };
    let (mut level, mut groups) = (0usize, 0usize);
    for t in text {
        match t.tok {
            Tok::Chr(_, Catcode::Begin) => {
                groups += usize::from(level == 0);
                level += 1;
            }
            Tok::Chr(_, Catcode::End) => level = level.checked_sub(1)?,
            _ if level == 0 => return None,
            _ => {}
        }
    }
    (groups > 0 && level == 0).then_some(groups)
}

/// The parked path that `config` joins at its place: one with the same tag, or one running the same code that either
/// closed the same conditional last (both arms of an `\if…` meet after its `\fi`), or the first there once
/// [`PARTITIONS`] tags in its mode are at the place, or any path between two lines of a file. Paths in other modes stay
/// apart: a join would pair either mode with either path's next code. Digit-split arms join only once as many paths
/// wait as the split made (`apart`), or the statement is over. Joined earlier, a 1-digit arm would pair with a 2-digit
/// arm a pass behind.
fn partner(parked: &[Config], config: &Config, apart: &dyn Fn(&Config, &Config) -> usize) -> Option<usize> {
    let (key, tag) = (&config.key, &config.tag);
    let here: Vec<usize> = (0..parked.len()).filter(|&i| !parked[i].ended && parked[i].key == *key).collect();
    let fi = |i: usize| {
        config.state.fi_mark.is_some()
            && parked[i].state.fi_mark == config.state.fi_mark
            && (config.state.fi_mark.is_none_or(|m| !m.2) || parked[i].state.mode == config.state.mode)
    };
    // Arms of one mode split join once they are in the same mode (see `Machine::mode_split`).
    let arms = |i: usize| {
        config.state.mode_split.is_some()
            && parked[i].state.mode_split == config.state.mode_split
            && parked[i].state.mode == config.state.mode
    };
    let file = key.places.iter().all(|p| matches!(p, Place::File(..) | Place::Pseudo(..)));
    let merge = here.len() >= PARTITIONS || file;
    // Arms of a digit split wait for as many paths as the split made.
    let own = |i: usize| file || here.len() >= apart(&parked[i], config);
    here.iter().copied().find(|&i| parked[i].tag == *tag && own(i)).or_else(|| {
        here.iter().copied().find(|&i| {
            let modes = file || parked[i].tag.mode == tag.mode;
            same_code(&parked[i].tag, tag) && own(i) && ((merge && modes) || fi(i) || arms(i))
        })
    })
}

/// The arms for the next run of a command: the last choice with an arm left
/// advances to it, and the choices after it start over. With `absent`, the
/// last choice's arm did not exist, nor does any later one.
fn next_script(choices: &[Choice], absent: bool) -> Option<Vec<Choice>> {
    let mut script = choices.to_vec();
    if absent {
        script.pop();
    }
    while let Some(last) = script.pop() {
        if last.arm + 1 < last.arms {
            script.push(Choice { arm: last.arm + 1, ..last });
            return Some(script);
        }
    }
    None
}

/// Whether two paths differ only in data: satex's internal names (`slot`: a
/// register's or a code table's entry) and macros whose texts are numbers.
/// Any other difference is code the paths will run: a macro's text, a
/// meaning given to a name, or a name left undefined or unknown.
fn data_apart(
    a: &Config,
    b: &Config,
    typed: &crate::engine::env::Typed,
    slot: &dyn Fn(Sym) -> bool,
    walked: &crate::engine::env::Walked,
) -> bool {
    let number = |t: &Token| match t.tok {
        Tok::Chr(c, Catcode::Other) => {
            c.is_ascii_digit() || "+-.,".contains(c) || crate::engine::tex::is_unknown_digit(c)
        }
        _ => typed.classify(t).is_some_and(|(c, _)| TextClass::NUMBER.contains(c)),
    };
    let code = |sym: Sym, binding: Option<&crate::engine::env::Binding>| match binding.map(|b| &b.meaning) {
        None | Some(Meaning::Register(..)) => false,
        Some(Meaning::Macro(d)) => !(d.parameter_text.items.is_empty() && d.replacement_text.iter().all(number)),
        Some(_) => !slot(sym),
    };
    a.env.differing(&b.env, walked).into_iter().all(|sym| {
        let (x, y) = (a.env.changed(sym), b.env.changed(sym));
        x.zip(y).is_some_and(|(x, y)| x.meaning == y.meaning) || !code(sym, x) && !code(sym, y)
    })
}

/// Where two stacks differ, if every frame above that point is the same kind
/// (ignoring whether it stands for many). Returns the kind and the index where
/// "any number of it" starts, one lower if the last shared frame already
/// stands for many. `None` when the stacks are equal or differ otherwise.
fn many_from<T: PartialEq + Copy>(a: &[(T, bool)], b: &[(T, bool)]) -> Option<(usize, T)> {
    let n = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let t = a.get(n).or(b.get(n))?.0;
    if !a[n..].iter().chain(&b[n..]).all(|f| f.0 == t) {
        return None;
    }
    Some((if n > 0 && a[n - 1] == (t, true) { n - 1 } else { n }, t))
}

/// What keeps the waiting paths from joining. `SATEX_WHY_APART` prints it,
/// and dev mode (`trace_state`) shows it per trace step.
fn why_apart(paths: &Paths, at: Span, out: &Analysis) -> String {
    let s = |s: Span| format!("{}:{}", out.short_name(s.file), s.line);
    let p = &paths.parked;
    let (mut progress, mut stacks, mut tags, mut ended) = (0, 0, 0, 0);
    let (mut conds, mut groups, mut scans, mut first) = (0, 0, 0, None::<String>);
    let mut sample = None::<String>;
    let pairs = p.len() * p.len().saturating_sub(1) / 2;
    for (i, a) in p.iter().enumerate() {
        for b in &p[i + 1..] {
            if a.ended || b.ended {
                ended += 1;
            } else if a.key.progress != b.key.progress {
                progress += 1;
            } else if !same_stacks(a, b) {
                stacks += 1;
                let (x, y) = (&a.key, &b.key);
                if x.conds != y.conds {
                    conds += 1;
                }
                if x.groups != y.groups {
                    groups += 1;
                }
                if x.scans != y.scans {
                    scans += 1;
                }
                if first.is_none() {
                    first = Some(format!(
                        "conds {:?} vs {:?} | groups {:?} vs {:?}",
                        x.conds.iter().map(|c| s(c.0.1)).collect::<Vec<_>>(),
                        y.conds.iter().map(|c| s(c.0.1)).collect::<Vec<_>>(),
                        x.groups,
                        y.groups
                    ));
                }
            } else if !same_code(&a.tag, &b.tag) {
                tags += 1;
            } else if sample.is_none() {
                let text = |c: &Config| {
                    let frames = live_frames(&c.state.input);
                    match pending(&frames) {
                        Some(t) => crate::engine::tex::detokenize(&t[..t.len().min(24)], &out.interner),
                        None => format!("<{} frames, a file below>", frames.len()),
                    }
                };
                sample = Some(format!("A: {} || B: {}", text(a), text(b)));
            }
        }
    }
    let at_progress: std::collections::BTreeSet<u64> = p.iter().map(|c| c.key.progress).collect();
    format!(
        "why-apart {}: {} waiting, {pairs} pairs: progress {progress} ({} places), stacks {stacks}, tags {tags}, ended {ended}, rest (alike) {}",
        s(at),
        p.len(),
        at_progress.len(),
        pairs - progress - stacks - tags - ended
    ) + &format!(
        "\nwhy-apart   alike pair input: {}\nwhy-apart   stacks differ in: conds {conds}, groups {groups}, scans {scans}, e.g. {}",
        sample.unwrap_or_default(),
        first.unwrap_or_default()
    )
}

/// The closers in a text of conditionals opened before it (`\fi`, `\else`,
/// `\or`), and how many it leaves open, from its tokens' [`Machine::cond_prim`].
fn strays_of(prims: &[Option<Primitive>]) -> (Vec<usize>, usize) {
    let mut open = crate::analysis::machine::CondDepth::default();
    let strays = (0..prims.len()).filter(|&i| open.feed(prims[i]).is_some()).collect();
    (strays, open.0)
}

/// Whether `text` closes a brace or conditional opened before it, and
/// whether it leaves one open; `prims` are its tokens' [`Machine::cond_prim`].
fn unclosed_of(text: &[Token], prims: &[Option<Primitive>]) -> (bool, bool) {
    let (strays, open) = strays_of(prims);
    let (mut depth, mut low) = (0i64, 0i64);
    for t in text {
        match t.tok {
            Tok::Chr(_, Catcode::Begin) => depth += 1,
            Tok::Chr(_, Catcode::End) => depth -= 1,
            _ => {}
        }
        low = low.min(depth);
    }
    (!strays.is_empty() || low < 0, open > 0 || depth > low)
}

/// When two joined paths both read on in one token list `x`, `y`, its unread
/// end stays that list, so the list keeps its identity and a later call read
/// from it is no loop pass ([`Machine::loop_head`]). `text` is the joined
/// text of the levels from `x` up, and keeps only what lies before that end.
fn keep_list(x: &Frame, y: &Frame, text: &mut Vec<Token>) -> Option<Frame> {
    let (Frame::Tokens { toks: t, pos: i, .. }, Frame::Tokens { toks: u, pos: j, .. }) = (x, y) else { return None };
    if !Rc::ptr_eq(t, u) {
        return None;
    }
    let rest = &t[*i.max(j)..];
    if text.len() <= rest.len() || !text.ends_with(rest) {
        return None;
    }
    text.truncate(text.len() - rest.len());
    Some(if i >= j { x.clone() } else { y.clone() })
}

#[cfg(test)]
mod order_tests {
    use super::natural_order;
    use std::cmp::Ordering;

    #[test]
    fn names_order_by_their_numbers() {
        assert_eq!(natural_order("0..9#6.99.0", "0..9#6.100.0"), Ordering::Less);
        assert_eq!(natural_order("0..9#6.100.0", "0..9#6.101.0"), Ordering::Less);
        assert_eq!(natural_order("0..9#6.007.0", "0..9#6.7.0"), Ordering::Equal);
        assert_eq!(natural_order("a1", "a"), Ordering::Greater);
        assert_eq!(natural_order("a1b", "a1c"), Ordering::Less);
        assert_eq!(natural_order("x", "x"), Ordering::Equal);
    }
}

#[cfg(test)]
mod place_tests {
    use crate::engine::env::{TYPED_NAMES, Typed, unknown_runs};
    use crate::engine::tex::{Catcode, Interner, Span, Sym, Tok, Token};

    #[test]
    fn places_compare_as_their_runs() {
        let mut interner = Interner::default();
        let a = Token::new(Tok::Cs(interner.intern("a")), Span::default());
        let syms: Vec<Sym> = (0..TYPED_NAMES as u32).map(|i| Sym(1000 + i)).collect();
        let minted = Default::default();
        let typed =
            Typed { interner: &interner, syms: &syms, digits: Sym(1), more: Sym(2), minted: &minted, serial: (0, 0) };
        let c = |c: char| {
            Token::new(Tok::Chr(c, if c.is_ascii_digit() { Catcode::Other } else { Catcode::Letter }), Span::default())
        };
        let texts: Vec<Vec<Token>> = ["", "x", "xy", "xz", "1", "12", "x1", "x12", "x1y", "x2y", "y1", "1x", "12x"]
            .iter()
            .map(|t| t.chars().map(c).collect())
            .chain([vec![a], vec![a, c('1')], vec![c('x'), a]])
            .collect();
        for p in &texts {
            for q in &texts {
                let (x, y) = (super::Place::Returned(p.clone()), super::Place::Returned(q.clone()));
                let want = super::same_text(&unknown_runs(p, &typed), &unknown_runs(q, &typed));
                assert_eq!(super::same_place(&x, &y, &typed), want, "{p:?} vs {q:?}");
            }
        }
    }
}

#[cfg(test)]
mod loop_table_tests {
    #[test]
    fn forgetting_the_oldest_loop_moves_no_other() {
        let mut table: std::collections::VecDeque<[u64; 64]> = (0..4).map(|i| [i; 64]).collect();
        let newest: *const [u64; 64] = table.back().expect("four");
        super::keep_last(&mut table, 3);
        assert_eq!(table.iter().map(|e| e[0]).collect::<Vec<_>>(), [1, 2, 3], "the oldest goes");
        assert!(std::ptr::eq(table.back().expect("three"), newest), "the others stay where they are");
    }

    #[test]
    fn a_head_is_refused_by_its_meaning_unless_a_certain_command_may_have_it() {
        use crate::engine::builtins::{Arith, Cond, Prefix, Primitive as P};
        use crate::engine::tex::{MacroDef, Meaning, RegKind};
        let mac = Meaning::Macro(std::rc::Rc::new(MacroDef {
            parameter_text: Default::default(),
            arg_spec: None,
            replacement_text: Default::default(),
            long: false,
            outer: false,
            protected: false,
        }));
        let may = [
            mac,
            Meaning::Register(RegKind::Count, 3),
            Meaning::Register(RegKind::Dimen, 3),
            Meaning::Primitive(P::Relax),
            Meaning::Primitive(P::BeginGroup),
            Meaning::Primitive(P::EndGroup),
            Meaning::Primitive(P::Prefix(Prefix::Global)),
            Meaning::Primitive(P::Let { global: false, future: false }),
            Meaning::Primitive(P::Def { global: false, expand: true }),
            Meaning::Primitive(P::Arith(Arith::Advance)),
            Meaning::Primitive(P::Register(RegKind::Count)),
            Meaning::Primitive(P::Register(RegKind::Dimen)),
        ];
        let refused = [
            Meaning::Undefined,
            Meaning::Unknown,
            Meaning::Register(RegKind::Skip, 3),
            Meaning::Primitive(P::Prefix(Prefix::Long)),
            Meaning::Primitive(P::Register(RegKind::Skip)),
            Meaning::Primitive(P::ExpandAfter),
            Meaning::Primitive(P::Fi),
            Meaning::Primitive(P::If(Cond::IfX)),
        ];
        assert!(may.iter().all(super::may_be_certain), "{may:?}");
        assert!(!refused.iter().any(super::may_be_certain), "{refused:?}");
    }
}

/// Tokens [`Machine::certain_head`] looks ahead at most: operands beyond are not certain.
const AHEAD: usize = 48;

/// How deep [`Machine::certain_expansion`] follows macros in an `\edef` body, and the tokens it looks at. Past either,
/// the body is not certain, which keeps the check cheap.
const EXPANSION_DEPTH: u8 = 4;

const EXPANSION_TOKENS: u16 = 256;

/// Whether a command meaning `m` may be one [`Machine::certain_command`] accepts.
#[inline]
fn may_be_certain(m: &Meaning) -> bool {
    use crate::engine::tex::RegKind::{Count, Dimen};
    matches!(
        m,
        Meaning::Macro(_)
            | Meaning::Register(Count | Dimen, _)
            | Meaning::Primitive(
                Primitive::Relax
                    | Primitive::BeginGroup
                    | Primitive::EndGroup
                    | Primitive::Prefix(crate::engine::builtins::Prefix::Global)
                    | Primitive::Let { .. }
                    | Primitive::Def { .. }
                    | Primitive::Arith(_)
                    | Primitive::Register(Count | Dimen)
            )
    )
}

/// Commands whose run makes no choice ([`Machine::explore_command`] runs them with no start).
impl Machine<'_> {
    /// Whether the command on top of a list makes no choice: a `\relax`, characters in horizontal mode (also typed in a
    /// file), a macro call whose arguments lie whole in the list, `\let` or `\def` with operands there, or a count
    /// register set by digits ending in the list. Its meanings and operands are certain and nothing is pending, so the
    /// main loop needs no start to rerun it.
    pub(super) fn certain_head(&self) -> bool {
        // Most refused heads (`\ifx`, `\expandafter`, `\fi`, `\begingroup`) fail on their meaning alone, before state
        // or tokens are read.
        let top = match self.input.last() {
            Some(Frame::Tokens { toks, pos, .. }) => toks.get(*pos..).filter(|t| !t.is_empty()),
            _ => None,
        };
        // Plain text typed in a file: a character reads no further than itself.
        let typed = matches!(self.input.last(), Some(Frame::File { mouth, .. })
            if mouth.types_next(&self.catcodes) && self.mode.within(crate::engine::mode::Modes::ANY_HORIZONTAL));
        // A command typed in a file: only its head is looked at, and the read that follows takes it.
        let looked = match self.file_ahead() {
            Some(mouth)
                if !typed
                    && self.cfg.fast
                    && self.catcodes.all_known()
                    && self.package_capture.is_none()
                    && self.suspended.is_empty() =>
            {
                let looked = mouth.looked(&self.catcodes, &self.out.interner);
                if looked.is_none() {
                    return false;
                }
                looked
            }
            _ => None,
        };
        self.looked.set(looked);
        let found = looked;
        let looked = looked.map(|l| Token::new(Tok::Cs(l.sym), Span::default()));
        let head = top.map(|t| t[0]).or(looked).or_else(|| if typed { None } else { self.token_ahead() });
        if let Some(s) = head.and_then(|t| t.cs())
            && !self.certain_meaning(s).is_some_and(may_be_certain)
        {
            return false;
        }
        if !self.cfg.fast
            || !matches!(self.unit, Unit::Command)
            || self.step_depth > 0
            || self.scanner != Scanner::Normal
            || self.runaway != Runaway::No
            || self.halted
            || self.scan_stop.is_some()
            || self.scan_cut
            || self.guard_seen.cut
            || self.loop_cut.is_some()
            || self.cell_base.is_some()
            || !self.cds.is_empty()
            || self.package_capture.is_some()
            || !self.suspended.is_empty()
            || !self.script.is_empty()
            || self.math_operand.is_some()
        {
            return false;
        }
        if typed {
            return true;
        }
        if let (Some(t), Some(l)) = (looked, found) {
            return self.certain_list(&[t]) || self.certain_typed(l);
        }
        // Most heads and their operands stand in the list on top: a copy across frames only where
        // the top list ends before an operand that needs reading (a call whose arguments follow it).
        if let Some(top) = top {
            if self.certain_list(top) {
                return true;
            }
            if top.len() >= AHEAD || !self.reads_on(top[0]) {
                return false;
            }
        }
        let mut ahead = smallvec::SmallVec::new();
        self.tokens_ahead(&mut ahead);
        self.certain_list(&ahead)
    }

    /// The file the next command is read from, past the lists read out above it. Those go with its read
    /// ([`Machine::take_token`]), as a command that parts starts in front of it.
    fn file_ahead(&self) -> Option<&crate::engine::tex::Mouth> {
        self.input.iter().rev().find_map(|f| match f {
            Frame::File { mouth, .. } => Some(Some(&**mouth)),
            Frame::Tokens { expanding, .. }
                if super::read_out(f)
                    && *expanding != Some(self.pseudo_file)
                    && *expanding != Some(self.output_sym) =>
            {
                None
            }
            Frame::Returned(back) if back.is_empty() => None,
            _ => Some(None),
        })?
    }

    /// Whether the call typed in a file that `l` found reads undelimited arguments lying whole in its line, by their
    /// characters: what [`Machine::certain_call`] asks of list tokens.
    fn certain_typed(&self, l: crate::engine::tex::Looked) -> bool {
        let Some(Meaning::Macro(m)) = self.certain_meaning(l.sym) else { return false };
        let Some(mouth) = self.file_ahead() else { return false };
        let plain = |s: Sym| {
            (m.long || s != self.par)
                && !self.out.interner.own(s)
                && self
                    .env
                    .peek(s.0)
                    .is_none_or(|b| b.certain && b.may.is_none() && !matches!(&b.meaning, Meaning::Macro(d) if d.outer))
        };
        m.arg_spec.is_none()
            && !m.parameter_text.brace_end
            && m.parameter_text.items.iter().all(|i| matches!(i, ParamItem::Param(..)))
            && !self.call_hooked(l.sym, m)
            && mouth.holds_arguments(l, m.parameter_text.arity, &self.catcodes, &self.out.interner, plain)
    }

    /// Whether the head of `ahead` reads operands after it: a command [`Machine::certain_list`] may
    /// accept once more tokens are seen.
    fn reads_on(&self, t: Token) -> bool {
        t.cs().and_then(|s| self.certain_meaning(s)).is_some_and(|m| {
            !matches!(m, Meaning::Primitive(p) if crate::engine::builtins::expandable(*p)
                || matches!(p, Primitive::Relax | Primitive::BeginGroup | Primitive::EndGroup))
        })
    }

    /// [`Machine::certain_head`] on the tokens `ahead` of the main loop.
    fn certain_list(&self, ahead: &[Token]) -> bool {
        let Some((&t, rest)) = ahead.split_first() else { return false };
        let Tok::Cs(sym) = t.tok else { return self.certain_chars(t, rest) };
        self.certain_meaning(sym)
            .filter(|_| !self.read_noexpanded(t))
            .is_some_and(|m| self.certain_command(sym, m, rest, false))
    }

    /// Whether the command `sym` meaning `m`, read before `rest`, makes no choice; `global` when
    /// `\global` stands before it (tex.web § 1211).
    fn certain_command(&self, sym: Sym, m: &Meaning, rest: &[Token], global: bool) -> bool {
        use crate::engine::builtins::Prefix;
        match m {
            Meaning::Primitive(Primitive::Relax | Primitive::BeginGroup) => !global,
            // It ends the group on top, known to be a `\begingroup`'s with no list of its own (tex.web § 1063).
            Meaning::Primitive(Primitive::EndGroup) => {
                !global
                    && self.env.group_kind() == Some(GroupKind::SemiSimple)
                    && !self.env.top_many()
                    && self.env.nest().is_none()
            }
            Meaning::Macro(m) => !global && self.certain_call(sym, m, rest),
            Meaning::Primitive(Primitive::Prefix(Prefix::Global)) => {
                !global
                    && rest.split_first().is_some_and(|(&t, rest)| {
                        t.cs().filter(|_| self.concrete(&t) && !self.read_noexpanded(t)).is_some_and(|s| {
                            self.certain_meaning(s).is_some_and(|m| self.certain_command(s, m, rest, true))
                        })
                    })
            }
            Meaning::Primitive(Primitive::Let { future: false, .. }) => self.certain_let(rest),
            Meaning::Primitive(Primitive::Let { future: true, .. }) => self.certain_futurelet(rest),
            Meaning::Primitive(Primitive::Def { expand, .. }) => self.certain_def(rest, *expand),
            m => self.certain_write(m, rest),
        }
    }

    /// Whether `t` is concrete and means for certain what it means, if anything.
    fn certain_operand(&self, t: &Token) -> bool {
        self.concrete(t) && t.cs().is_none_or(|s| self.env.peek(s.0).is_none_or(|b| b.certain && b.may.is_none()))
    }

    /// Whether `\futurelet` reads a name and two tokens of certain meaning from `rest` (tex.web § 1221).
    fn certain_futurelet(&self, rest: &[Token]) -> bool {
        matches!(rest, [n, a, b, ..] if n.cs().is_some() && self.concrete(n) && self.certain_operand(a) && self.certain_operand(b))
    }

    /// Whether expanding `toks` as an `\edef` body does (tex.web § 478) makes no choice: characters,
    /// unexpandable commands, protected macros, `\noexpand` and `\unexpanded` texts, and
    /// parameterless macros whose texts are such. `top` reads `toks` up to the body's `}` and
    /// gives the tokens read; a macro's text is read whole. `budget` bounds the tokens looked at.
    fn certain_expansion(&self, toks: &[Token], top: bool, depth: u8, budget: &mut u16) -> Option<usize> {
        let (mut level, mut i) = (0usize, 0);
        while let Some(t) = toks.get(i) {
            i += 1;
            *budget = budget.checked_sub(1)?;
            if !self.concrete(t) {
                return None;
            }
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => level += 1,
                Tok::Chr(_, Catcode::End) if level == 0 => return top.then_some(i),
                Tok::Chr(_, Catcode::End) => level -= 1,
                Tok::Chr(..) | Tok::Param(_) => {}
                Tok::Cs(s) => match self.certain_meaning(s)? {
                    Meaning::Macro(m) if m.protected => {}
                    Meaning::Macro(m)
                        if depth > 0
                            && m.parameter_text.items.is_empty()
                            && m.arg_spec.is_none()
                            && !m.outer
                            && !self.call_hooked(s, m) =>
                    {
                        self.certain_expansion(&m.replacement_text, false, depth - 1, budget)?;
                    }
                    Meaning::Primitive(Primitive::NoExpand) => i += usize::from(self.concrete(toks.get(i)?)),
                    // `\unexpanded` takes a balanced text that follows at once (eTeX manual § 3.4).
                    Meaning::Primitive(Primitive::Reinject) => {
                        toks.get(i).filter(|t| matches!(t.tok, Tok::Chr(_, Catcode::Begin)))?;
                        let mut d = 0usize;
                        loop {
                            let t = toks.get(i)?;
                            i += 1;
                            *budget = budget.checked_sub(1)?;
                            match t.tok {
                                Tok::Chr(_, Catcode::Begin) => d += 1,
                                Tok::Chr(_, Catcode::End) if d == 1 => break,
                                Tok::Chr(_, Catcode::End) => d -= 1,
                                _ if !self.concrete(t) => return None,
                                _ => {}
                            }
                        }
                    }
                    Meaning::Primitive(p) if !crate::engine::builtins::expandable(*p) => {}
                    Meaning::Char(..) => {}
                    _ => return None,
                },
            }
        }
        (!top && level == 0).then_some(i)
    }

    /// The lists the main loop reads next, through tokens given back (`true`: last one first) and
    /// lists used up, up to the first file, pseudo file or the output routine's text ([`Machine::read`]).
    fn lists_ahead(&self) -> impl Iterator<Item = (&[Token], bool)> {
        self.input.iter().rev().map_while(|frame| match frame {
            Frame::Returned(back) => Some((&back[..], true)),
            Frame::Tokens { toks, pos, expanding, upper, .. }
                if *expanding != Some(self.pseudo_file)
                    && !(*expanding == Some(self.output_sym) && !*upper && self.output_active()) =>
            {
                Some((toks.get(*pos..).unwrap_or_default(), false))
            }
            _ => None,
        })
    }

    /// The next token of [`Machine::lists_ahead`].
    fn token_ahead(&self) -> Option<Token> {
        self.lists_ahead().find_map(|(list, back)| if back { list.last() } else { list.first() }.copied())
    }

    /// Adds the next [`AHEAD`] tokens of [`Machine::lists_ahead`] to `out`, fewer where they end.
    fn tokens_ahead(&self, out: &mut smallvec::SmallVec<[Token; AHEAD]>) {
        for (list, back) in self.lists_ahead() {
            let room = AHEAD - out.len();
            match back {
                true => out.extend(list.iter().rev().take(room).copied()),
                false => out.extend_from_slice(&list[..list.len().min(room)]),
            }
            if out.len() >= AHEAD {
                break;
            }
        }
    }

    /// The meaning of `sym` where it is one, read unlogged: the command's run logs its own reads.
    fn certain_meaning(&self, sym: Sym) -> Option<&Meaning> {
        self.env.peek(sym.0).filter(|b| b.certain && b.may.is_none()).map(|b| &b.meaning)
    }

    /// Whether `s` certainly means an unexpandable primitive.
    fn unexpandable(&self, s: Sym) -> bool {
        matches!(self.certain_meaning(s), Some(Meaning::Primitive(p)) if !crate::engine::builtins::expandable(*p))
    }

    /// Whether `t` is a token whose read decides nothing: no unknown character or name, no active character.
    fn concrete(&self, t: &Token) -> bool {
        match t.tok {
            Tok::Cs(s) => !self.out.interner.own(s),
            Tok::Chr(c, cat) => cat != Catcode::Active && !crate::engine::tex::is_unknown_char(c),
            Tok::Param(_) => true,
        }
    }

    /// Whether `t` and the characters after it are typeset in horizontal mode up to a token that
    /// ends the main loop's lookahead without expanding (tex.web § 1038): a brace or a primitive.
    fn certain_chars(&self, t: Token, rest: &[Token]) -> bool {
        let text = |t: &Token| {
            matches!(t.tok, Tok::Chr(_, Catcode::Letter | Catcode::Other | Catcode::Space)) && self.concrete(t)
        };
        // `{` opens a simple group (tex.web § 1063).
        if matches!(t.tok, Tok::Chr(_, Catcode::Begin)) {
            return !self.between_rows();
        }
        text(&t)
            && self.mode.within(crate::engine::mode::Modes::ANY_HORIZONTAL)
            && rest.iter().find(|t| !text(t)).is_some_and(|t| match t.tok {
                Tok::Chr(_, cat) => matches!(cat, Catcode::Begin | Catcode::End),
                Tok::Cs(s) => self.unexpandable(s),
                Tok::Param(_) => false,
            })
    }

    /// Whether `\let` reads a name, an optional `=` and one space, and a token of certain meaning
    /// from `rest` (tex.web § 1221).
    fn certain_let(&self, rest: &[Token]) -> bool {
        let Some((_, mut rest)) = rest.split_first().filter(|(n, _)| n.cs().is_some() && self.concrete(n)) else {
            return false;
        };
        let space = |t: &Token| matches!(t.tok, Tok::Chr(_, Catcode::Space));
        rest = &rest[rest.iter().take_while(|t| space(t)).count()..];
        if rest.first().is_some_and(|t| t.tok == Tok::Chr('=', Catcode::Other)) {
            rest = &rest[1 + usize::from(rest.get(1).is_some_and(space))..];
        }
        rest.first().is_some_and(|t| self.certain_operand(t))
    }

    /// Whether `\def` reads a name, a parameter text and a balanced text that lie whole and
    /// concrete in `rest` (tex.web § 473); `expand` (`\edef`) whose expansion makes no choice.
    fn certain_def(&self, rest: &[Token], expand: bool) -> bool {
        if rest.first().is_none_or(|n| n.cs().is_none_or(|s| self.is_one_of_names(s))) {
            return false;
        }
        if expand {
            let params =
                rest[1..].iter().take_while(|t| !matches!(t.tok, Tok::Chr(_, Catcode::Begin | Catcode::End))).count();
            let body = &rest[1 + params..];
            return rest[1..1 + params].iter().all(|t| self.concrete(t))
                && body.first().is_some_and(|t| matches!(t.tok, Tok::Chr(_, Catcode::Begin)))
                && self.certain_expansion(&body[1..], true, EXPANSION_DEPTH, &mut { EXPANSION_TOKENS }).is_some();
        }
        let mut depth = 0usize;
        for t in &rest[1..] {
            if !self.concrete(t) {
                return false;
            }
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) if depth == 0 => return false,
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ => {}
            }
            if depth == 0 && matches!(t.tok, Tok::Chr(_, Catcode::End)) {
                return true;
            }
        }
        false
    }

    /// Whether a call of `m` reads arguments that lie whole in `rest`, concrete, of certain
    /// meaning, with no `\outer` name and, unless `\long`, no `\par` (tex.web §§ 336, 392).
    fn certain_call(&self, sym: Sym, m: &Rc<MacroDef>, rest: &[Token]) -> bool {
        let text = &m.parameter_text;
        if m.arg_spec.is_some() || text.brace_end || self.call_hooked(sym, m) {
            return false;
        }
        let Some((_, read)) = super::gullet::matched(text.items.as_slice(), rest) else { return false };
        rest[..read].iter().all(|t| match t.tok {
            Tok::Cs(s) => {
                !self.out.interner.own(s)
                    && (m.long || s != self.par)
                    && self.env.peek(s.0).is_none_or(|b| {
                        b.certain && b.may.is_none() && !matches!(&b.meaning, Meaning::Macro(d) if d.outer)
                    })
            }
            _ => self.concrete(t),
        })
    }

    /// Whether `m` sets or changes a count register (tex.web §§ 1224, 1236) by a number written in
    /// digits that ends in `rest`, before a token that does not expand (§ 444).
    fn certain_write(&self, m: &Meaning, mut rest: &[Token]) -> bool {
        let operand = |r: &[Token]| r.first().and_then(|t| t.cs()).and_then(|s| self.certain_meaning(s));
        use crate::engine::tex::RegKind;
        let (m, arith) = match m {
            Meaning::Primitive(Primitive::Arith(op)) => (operand(rest), Some(*op)),
            m => (Some(m), None),
        };
        rest = &rest[usize::from(arith.is_some()).min(rest.len())..];
        let (named, kind) = match m {
            Some(Meaning::Register(kind @ (RegKind::Count | RegKind::Dimen), _)) => (true, *kind),
            Some(Meaning::Primitive(Primitive::Register(kind @ (RegKind::Count | RegKind::Dimen)))) => (false, *kind),
            _ => return false,
        };
        // A dimension is set or advanced by one; any register is multiplied or divided by a number.
        let dimen = kind == RegKind::Dimen && matches!(arith, None | Some(crate::engine::builtins::Arith::Advance));
        if self.after_assignment.is_some() || self.mode.meets(crate::engine::mode::Modes::ANY_MATH) {
            return false;
        }
        let is = |t: Option<&Token>, c: char, cat: Catcode| t.is_some_and(|t| t.tok == Tok::Chr(c, cat));
        let skip = |r: &mut &[Token], f: &dyn Fn(&Token) -> bool| {
            let n = r.iter().take_while(|t| f(t)).count();
            *r = &r[n..];
            n
        };
        let digit = |t: &Token| matches!(t.tok, Tok::Chr('0'..='9', Catcode::Other));
        let space = |t: &Token| matches!(t.tok, Tok::Chr(' ', Catcode::Space));
        // The register's number, then blanks: its optional space and those before `=` or `by`.
        if !named && skip(&mut rest, &digit) == 0 {
            return false;
        }
        skip(&mut rest, &space);
        match arith.is_some() {
            true if is(rest.first(), 'b', Catcode::Letter) && is(rest.get(1), 'y', Catcode::Letter) => {
                rest = &rest[2..]
            }
            false if is(rest.first(), '=', Catcode::Other) => rest = &rest[1..],
            _ => {}
        }
        let sign = |t: &Token| space(t) || is(Some(t), '-', Catcode::Other) || is(Some(t), '+', Catcode::Other);
        skip(&mut rest, &sign);
        if skip(&mut rest, &digit) == 0 {
            return false;
        }
        // A dimension's fraction and unit (tex.web §§ 448, 458), then its optional space.
        if dimen {
            if is(rest.first(), '.', Catcode::Other) || is(rest.first(), ',', Catcode::Other) {
                rest = &rest[1..];
                skip(&mut rest, &digit);
            }
            skip(&mut rest, &space);
            let letter = |i: usize| match rest.get(i).map(|t| t.tok) {
                Some(Tok::Chr(c, Catcode::Letter | Catcode::Other)) => c.to_ascii_lowercase(),
                _ => ' ',
            };
            let unit = [letter(0), letter(1)];
            if !["pt", "pc", "in", "bp", "cm", "mm", "dd", "cc", "sp"].iter().any(|u| u.chars().eq(unit)) {
                return false;
            }
            rest = &rest[2..];
        }
        rest.first().is_some_and(|t| match t.tok {
            Tok::Chr(c, cat) => cat != Catcode::Active && !crate::engine::tex::is_unknown_char(c),
            Tok::Cs(s) => self.unexpandable(s),
            Tok::Param(_) => false,
        })
    }
}
