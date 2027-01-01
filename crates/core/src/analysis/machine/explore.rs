//! Undecided choices (SEMANTICS.md § 14). Start at [`Machine::branch`].

use super::*;
use crate::analysis::facts::Code;
use crate::engine::builtins::CodeTable;
use crate::engine::env::{Fork, PathEnv, Reach};
use crate::engine::exec::codes::shifted_char;
use crate::engine::scan::printed_number;
use crate::engine::value::{Num, Value};
pub use satex_tex::analysis::machine::explore::*;

/// Maximum reruns of one command before the caller widens the choice, as past `limits.choices`.
const RUNS: usize = 64;

/// Paths at one place inside an expansion that stay apart because a join would lose a difference in
/// their [`Tag`].
const PARTITIONS: usize = 2;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(super) struct Choice {
    pub(super) span: Span,
    pub(super) by: Sym,
    pub(super) arms: usize,
    pub(super) arm: usize,
    /// The arm picks one of the values a join left, so no test decided it.
    pub(super) joined: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Config {
    state: PathState,
    env: PathEnv,
    key: Key,
    tag: Tag,
    ended: bool,
    crowded: bool,
}

/// Where a path stands, used to decide which paths join. The input stack is bottom first, without
/// exhausted levels.
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
struct Key {
    progress: u64,
    places: Vec<Place>,
    conds: Vec<((CondLimit, Span), bool)>,
    groups: Vec<(GroupKind, bool)>,
    scans: Vec<(usize, bool)>,
}

// Joining paths whose tags differ loses which mode, switches and waiting tokens go together.
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
struct Tag {
    mode: crate::engine::mode::Modes,
    catcodes: CatcodeTable,
    end_line: EndLineChar,
    after_assignment: Option<Tok>,
    prefixes: crate::analysis::machine::Prefixes,
    streams: Streams,
    after: Vec<Vec<Tok>>,
    ends: Vec<Option<crate::engine::mode::GroupEnd>>,
    awaited: (bool, bool),
    braces: Option<i64>,
}

pub(super) type Closing = crate::fixed::HashMap<Sym, (i64, i64)>;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Open(Rc<std::cell::RefCell<Vec<Sym>>>);

impl Clone for Open {
    fn clone(&self) -> Self {
        Open::default()
    }
}

pub(crate) enum Nested {
    No,
    Again,
    Deep,
    Open(Opened),
}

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

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Head {
    span: Span,
    progress: u64,
    config: Config,
    passes: u32,
    arrivals: u32,
    bound: u64,
    /// The numbers whose ends the last pass moved.
    moved: Vec<Moved>,
}

/// A number and how many passes in a row moved its lower end down and its upper end up.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Moved {
    sym: Sym,
    down: u32,
    up: u32,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Loop {
    id: LoopId,
    depth: (usize, usize, usize),
    passes: u32,
    arrivals: u32,
    /// Output routines fired when last met ([`Machine::pages`]).
    pages: u64,
    recent: u64,
    levels: Vec<Level>,
    places: Vec<Place>,
    top: Option<(Level, Place)>,
    joined: Config,
    /// A summary widens against these, since `joined` already contains the last pass.
    entry: PathEnv,
    /// A write to a name the widening made unknown (`\csname a\the\n`) is only found by running the
    /// body once more.
    rerun: bool,
    /// The assignment count at the summary. Later writes on the path come after every pass.
    summed: u64,
    made: Option<usize>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Followed {
    meets: u32,
    numbers: usize,
    least: Option<Vec<usize>>,
    idle: bool,
    renewed: bool,
    round: Option<Round>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Round {
    places: Vec<Place>,
    nest: (usize, usize),
    at: u64,
    catcodes: crate::engine::tex::CatcodeTable,
    end_line: crate::engine::tex::EndLineChar,
    streams: Streams,
    natural: Option<crate::engine::mode::Natural>,
    written: Option<Vec<(Sym, Option<crate::engine::env::Binding>)>>,
}

/// The list is held because a freed address is reused, so a bare address is no identity.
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

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Paths {
    /// The paths' bindings are stored as changes relative to it.
    fork: Option<Fork>,
    parked: Vec<Config>,
    done: Vec<Config>,
    heads: std::collections::VecDeque<Head>,
    crowded: usize,
    loops: std::collections::VecDeque<Loop>,
    stopped: std::collections::VecDeque<Loop>,
    /// Recursions widened past `recursion_depth`, each with the join of every path cut there. A
    /// path that adds nothing to the join stops.
    cut: Vec<(Span, Config)>,
    top: bool,
    arrived: Vec<Config>,
    at_output: bool,
    /// Paths dropped for a certain error (`analysis.assume_compiles`). If no other path compiles,
    /// they continue ([`Machine::settle`]).
    shelved: Vec<Shelved>,
    failed: bool,
    /// The run ends in these rather than in `input_ends`.
    job_ends: Vec<Config>,
    input_ends: Vec<Config>,
}

impl Paths {
    fn one(&self) -> bool {
        let all = [&self.parked, &self.done, &self.arrived, &self.job_ends, &self.input_ends];
        self.fork.is_none() && self.shelved.is_empty() && all.iter().all(|paths| paths.is_empty())
    }

    fn waiting(&self) -> impl Iterator<Item = &Config> {
        self.parked.iter().chain(&self.arrived).chain(&self.done)
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Shelved {
    config: Config,
    error: String,
    at: Span,
    counts: Counts,
    rows: Vec<usize>,
}

type Counts = Vec<(usize, u32)>;

enum Next {
    One,
    Ended,
    Many(Vec<Config>),
    None,
}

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
    pub(crate) fn replaying(&self) -> bool {
        self.script.len() > self.choices.len()
    }

    /// `None` when the command may make no more choices, and the caller must handle it another way.
    pub(crate) fn branch(&mut self, by: Sym, arms: usize, span: Span) -> Option<usize> {
        self.branch_at(by, arms, span, false)
    }

    /// [`Machine::branch`] where no one-path summary is sound, so a hot site does not refuse it.
    pub(crate) fn branch_needed(&mut self, by: Sym, arms: usize, span: Span) -> Option<usize> {
        self.branch_at(by, arms, span, true)
    }

    fn branch_at(&mut self, by: Sym, arms: usize, span: Span, needed: bool) -> Option<usize> {
        if arms < 2 {
            return (arms == 1).then_some(0);
        }
        self.scratch.assumed_arm = false;
        if !needed
            && !self.replaying()
            && !self.arms_only_space(by)
            && let Some(arm) = self.page_arm(by, span, arms)
        {
            self.scratch.assumed_arm = true;
            return Some(arm);
        }
        if !self.cutting() && self.learned_cut() {
            return None;
        }
        let i = self.choices.len();
        // A replay that meets another choice than its run did went another way, so its choices from
        // here on are new.
        if self.script.get(i).is_some_and(|s| (s.arms, s.span) != (arms, span)) {
            self.script.truncate(i);
        }
        let scripted = i < self.script.len();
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
        // Only new choices are refused, so a replay follows its run.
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

    pub(super) fn page_building(&mut self, span: Span) -> Option<bool> {
        if !self.assumes("assume_page_one_arm", |a| a.assume_page_one_arm) {
            return None;
        }
        let building = self.output_active() || self.clearing_page();
        ((building || self.placing(span)) && self.out.output_forks >= self.limits.output_forks).then_some(building)
    }

    /// Whether both arms of the conditional `by` of the output routine at most add or drop space, as LaTeX's
    /// `\addpenalty` does. They place no box, so both run and join at the `\fi`, and none is assumed.
    fn arms_only_space(&self, by: Sym) -> bool {
        use crate::engine::{
            builtins::{Material, ModeCmd},
            tex::RegKind,
        };
        let test = |m: &Meaning| matches!(m, Meaning::Primitive(Primitive::If(_)));
        if !self.output_active() || !self.certain_meaning(by).is_some_and(test) {
            return false;
        }
        let mut depth = CondDepth::default();
        for (list, back) in self.lists_ahead() {
            for i in 0..list.len() {
                let t = list[if back { list.len() - 1 - i } else { i }];
                let space = match t.tok {
                    Tok::Chr(_, cat) => matches!(cat, Catcode::Other | Catcode::Space),
                    Tok::Cs(s) => match self.certain_meaning(s) {
                        Some(Meaning::Register(kind, _)) => !matches!(kind, RegKind::Toks | RegKind::Box),
                        Some(Meaning::Primitive(p)) => matches!(
                            p,
                            Primitive::If(_)
                                | Primitive::Else
                                | Primitive::Fi
                                | Primitive::Arith(_)
                                | Primitive::IntegerParameter
                                | Primitive::DimenParameter
                                | Primitive::GlueParameter { .. }
                                | Primitive::Relax
                                | Primitive::Mode(ModeCmd::Vertical(Material::Glue | Material::Discards(_)))
                        ),
                        _ => false,
                    },
                    Tok::Param(_) => false,
                };
                if !space {
                    return false;
                }
                if depth.feed(self.cond_prim(t)) == Some(Primitive::Fi) {
                    return true;
                }
            }
        }
        false
    }

    /// Under `analysis.assume_page_one_arm`, after `limits.output_forks` page choices no further
    /// one forks, since forking every time widens all the output routine writes. Page building
    /// starts at the first arm (the float fits), a command asking how full the page is at the last
    /// (its box fits), and a site met repeatedly without new source moves to its next arm.
    fn page_arm(&mut self, by: Sym, span: Span, arms: usize) -> Option<usize> {
        let building = self.page_building(span)?;
        self.diagnose(
            Code::PageOneArm,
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
        // The other arm may place a box or end a page elsewhere, so no page is stated from here on. A question that
        // compares no size, such as LaTeX's about a page's marks, does so only for a box that waits.
        use crate::engine::builtins::Cond;
        let sized = self.env.get(by).is_some_and(|b| match &b.meaning {
            Meaning::Primitive(Primitive::If(c)) => {
                !matches!(c, Cond::Box | Cond::IfX | Cond::Chars | Cond::Catcodes | Cond::Defined | Cond::Csname)
            }
            Meaning::Primitive(_) => true,
            _ => false,
        });
        let places = sized || self.box_write_waits();
        if places && !building {
            self.set_engine("page.later", Value::Int(1), true);
        } else if places && self.fixed_engine_int("page.assumed") == Some(0) {
            let met = self.fixed_engine_int("page.met").unwrap_or(0);
            self.set_engine("page.assumed", Value::Int(met + 1), true);
        }
        let read = self.source_progress - self.lines_read;
        let site = self.scratch.page_turns.entry(span).or_default();
        if site.read != read {
            *site = PageTurn { read, ..PageTurn::default() };
        } else if site.met >= usize::from(self.limits.heads_apart).max(1) {
            (site.turn, site.met) = ((site.turn + 1) % arms, 0);
        }
        site.met += 1;
        let turn = site.turn.min(arms - 1);
        let (step, choices) = (self.out.steps, self.choices.len());
        self.scratch.page_assumed.retain(|a| a.span != span);
        self.scratch.page_assumed.push(PageArm { span, arms, step, choices });
        Some(if building { turn } else { arms - 1 - turn })
    }

    pub(super) fn assumed_page_arm_since(&self, step: u64) -> bool {
        self.scratch.page_assumed.last().is_some_and(|a| a.step > step)
    }

    /// A loop that came back to its state since `step` tries the next combination of the arms assumed in that
    /// round, the last choice first. `false` once all were tried.
    pub(super) fn turn_page_arms(&mut self, step: u64) -> bool {
        if self.scratch.page_turned > step {
            return true;
        }
        let (choices, most) = (self.choices.len(), usize::from(self.limits.choices));
        let Scratch { page_assumed, page_turned, page_turns, .. } = &mut self.scratch;
        let round = page_assumed.iter().rev().take_while(|a| a.step > step && a.choices == choices).take(most);
        let mut later = Vec::new();
        for PageArm { span, arms, .. } in round {
            let site = page_turns.get_mut(span).expect("an assumed arm has its turn");
            if site.turn + 1 < *arms {
                (site.turn, site.met) = (site.turn + 1, 0);
                for span in later {
                    page_turns.entry(span).and_modify(|site| (site.turn, site.met) = (0, 0));
                }
                *page_turned = self.out.steps;
                return true;
            }
            later.push(*span);
        }
        false
    }

    fn placing(&mut self, span: Span) -> bool {
        self.scratch.page_asked == Some(self.position_span()) && !self.own_file(span.file)
    }

    fn clearing_page(&self) -> bool {
        let Some(clear) = self.out.interner.lookup("clearpage") else { return false };
        self.input.iter().any(|f| matches!(f, Frame::Tokens { expanding: Some(s), .. } if *s == clear))
    }

    pub(crate) fn no_arm(&mut self) {
        self.meet_fate(Fate::Absent);
    }

    pub(crate) fn refute(&mut self) {
        self.meet_fate(Fate::Refuted);
    }

    fn meet_fate(&mut self, fate: Fate) {
        (self.fate, self.halted) = (self.fate.max(fate), true);
    }

    /// Unlike [`Machine::refute`], the path's diagnostics stay.
    pub(crate) fn end_path(&mut self) {
        self.meet_fate(Fate::Ended);
    }

    /// What follows such an arm holds only where the unknown or joined text has the arm's shape.
    pub(crate) fn took_unknown_arm(&self) -> bool {
        self.enclosing_unknown_arm
            || self.choices.iter().any(|c| c.joined || c.by == self.unknown || self.is_unknown_name(c.by))
    }

    pub(crate) fn joined_arm(&mut self) {
        if let Some(c) = self.choices.last_mut() {
            c.joined = true;
        }
        self.on_joined = true;
    }

    pub(crate) fn on_paths(&self) -> bool {
        self.parted || self.arm
    }

    /// Other paths are live, unlike where one ended long ago ([`Self::on_paths`]).
    pub(super) fn beside_paths(&self) -> bool {
        self.arm || self.parted && !(self.lone && self.waiting == 0)
    }

    pub(super) fn drive(&mut self, unit: Unit, done: impl Fn(&Self) -> bool) {
        // A nested drive runs on its enclosing path, so that path's arms hold here too.
        let enclosing = self.enclosing_unknown_arm;
        let Drive { mut outer, outer_unit, nested, mut paths, keep_errors, mut mark, mut commands } =
            self.checkpoints.resume().unwrap_or_else(|| {
                self.enclosing_unknown_arm = self.took_unknown_arm();
                let outer =
                    (std::mem::take(&mut self.script), std::mem::take(&mut self.choices), self.runs, self.replayable);
                let outer_unit = (std::mem::replace(&mut self.unit, unit), self.lone);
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
        let entered_by = self.parted_by.clone().filter(|_| !paths.top);
        let mut ended = false;
        while !self.out.exhausted {
            let main = !ended && paths.top && self.step_depth == 0 && paths.one();
            if !main && let Some(asked) = self.asked_load.take() {
                let (name, kind, span, options, required) = *asked;
                self.load_file(&name, kind, span, options, required);
            }
            if main {
                if self.rehearsal.is_some_and(|r| r.until.is_some_and(|open| self.file_depth <= open))
                    && self.asked_load.is_none()
                {
                    break;
                }
                if self.take_over() {
                    mark = self.out.steps;
                }
            }
            if !ended && paths.top {
                crate::util::progress::pause();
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
            if (finished || paths.failed) && !paths.shelved.is_empty() && paths.waiting().next().is_none() {
                self.settle(&mut paths, ended);
            }
            self.lone = paths.fork.is_none();
            // One path again: the next choice is what parts it from others.
            if self.lone && self.parted_by != entered_by {
                self.parted_by.clone_from(&entered_by);
            }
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
            // A path waiting at the end of an output routine inside a command keeps waiting, as the
            // command may fire the routine again.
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
                    let drive_end = done(self) && matches!(self.input.last(), Some(Frame::Boundary));
                    if ended && !drive_end && !self.out.exhausted {
                        self.end_with_the_job(&mut paths, &fork);
                    }
                    // Paths that ran out of input halt nothing: a missing `\end{document}` is still to be said.
                    self.halted |= !drive_end && (!ended || self.input_left());
                    self.env.unfork(fork);
                    break;
                }
                // A path cut in the scan leaves unknown text, which stands for what the others made
                // too.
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
                // Paths that cannot join become a choice of the enclosing command. Once it may make
                // none they are joined anyway, the deepest conditional and group stacks standing
                // for all.
                let joined = match joined {
                    Some(joined) => joined,
                    None => {
                        let span = self.position_span();
                        self.swap_choices(&mut outer);
                        let arm = self.branch_at(self.unknown, configs.len(), span, true);
                        self.swap_choices(&mut outer);
                        refused = self.cutting();
                        // A rerun with another number of paths (a shared count refused a choice or
                        // summarized a loop) cannot follow a replay's index. It takes the join of
                        // all paths, which covers whichever arm was meant.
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
                                self.diagnose_as(
                                    Severity::Assumption,
                                    Code::UnjoinedLookahead,
                                    span,
                                    "too many undecided choices in one command: the paths of a look ahead end apart and are joined, as deep in conditionals and groups as the deepest".into(),
                                );
                                joined
                            }
                            None => {
                                if arm.is_none() || stale {
                                    self.diagnose(Code::UnjoinedLookahead,
                                        span,
                                        "too many undecided choices in one command: the paths of a look ahead end in different files, and only the first is followed".into(),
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
                // Rebased so later forks start here, or a join compares everything the document did
                // since the dropped path's command.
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

    /// All paths are one again. The passes are followed exactly only while the loop gets somewhere
    /// (known numbers not compared before, or less text left than ever), and summarized after that.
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
            if self.scratch.summary_of.contains(&id) {
                Rc::make_mut(&mut self.scratch.summary_of).retain(|&s| s != id);
            }
        }
        paths.loops.retain(|l| idle.contains(&l.id));
        paths.stopped.retain(|l| idle.contains(&l.id));
    }

    fn renew_forks(&mut self, site: (GuardKey, Span)) {
        if let Some(forks) = self.guard.forks.get_mut(&site) {
            forks.fresh = 0;
        }
    }

    fn passes_spent(&mut self) -> bool {
        if self.source_progress > self.scratch.met.0 {
            self.scratch.met = (self.source_progress, self.out.steps);
            self.scratch.followed.clear();
            self.scratch.numbers.clear();
        }
        self.out.steps.saturating_sub(self.scratch.met.1) >= self.limits.loop_steps
    }

    /// A refused choice parts no path, so no loop head would stand there and nothing else would end
    /// a loop around it.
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

    /// Whether `f` came back to an earlier state but for unknown text, so that it never ends by
    /// itself (tex.web § 366). Groups and conditionals left open change no value it reads, and a
    /// wrong yes only costs precision.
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

    fn one_place(&self, a: &Place, b: &Place) -> bool {
        a == b || place_text(a).zip(place_text(b)).is_some_and(|(p, q)| self.same_round(p, q))
    }

    fn same_round(&self, a: &[Token], b: &[Token]) -> bool {
        a.len() == b.len()
            && a.iter().zip(b).all(|(x, y)| {
                x.tok == y.tok || self.serial_free(x.tok).is_some_and(|w| self.serial_free(y.tok) == Some(w))
            })
    }

    /// A rest or typed digits without its serial. Digits keep their range, since a count that grows
    /// is no round.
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

    fn save_config(&mut self, fork: &Fork, ended: bool) -> Config {
        Config::new(self.save_path(), self.env.path(fork), ended)
    }

    /// The run ends in the join of all paths that ended as the last one did, never in one alone. If
    /// some ran `\end`, the others hit TeX's fatal error (tex.web § 360), so their state is no end
    /// of the run.
    fn end_with_the_job(&mut self, paths: &mut Paths, fork: &Fork) {
        let (jobs, inputs) = (std::mem::take(&mut paths.job_ends), std::mem::take(&mut paths.input_ends));
        let aborted = !self.job_ended && !jobs.is_empty();
        if aborted {
            self.may_lack_end(self.parted_by.clone(), self.ran_off);
        } else if self.job_ended {
            inputs.iter().for_each(|c| self.may_lack_end(c.state.parted_by.clone(), c.state.ran_off));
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
        let last = match self.join_done(fork, &ends, false) {
            Some(joined) => joined,
            None => {
                let (last, rest) = ends.split_last().expect("not empty");
                rest.iter().fold(last.clone_config(), |a, b| self.join_configs(fork, &a, b, (None, true, &[])).0)
            }
        };
        self.resume_config(fork, last);
    }

    fn may_lack_end(&mut self, by: Option<Rc<Parted>>, ran_off: Option<Span>) {
        let text = "*** (job aborted, no legal \\end found)";
        let at = by.as_ref().and_then(|by| self.out.graph.vertex(by.on)).map(|v| v.span);
        let said =
            at.is_some_and(|at| self.own_file(at.file)) || !self.assumes("assume_compiles", |a| a.assume_compiles);
        let at = at.unwrap_or_else(|| self.position_span());
        if !said || ran_off.is_some() || self.probe.is_some() {
            return self.report_dropped(text, at);
        }
        if self.said_before(OccKind::Message, text, at).is_none() {
            let (cds, here) = (by.iter().flat_map(|by| by.deps()).collect(), self.occurrence_context());
            let context = crate::analysis::observe::OccContext { certain: false, call: None, site: None, cds, ..here };
            self.occurrence_in(OccKind::Message, text.into(), Some("errmessage".into()), at, &context);
        }
    }

    pub(super) fn input_left(&self) -> bool {
        !self.out.exhausted && self.input.iter().any(|f| matches!(f, Frame::File { mouth, .. } if !mouth.ending()))
    }

    /// Every path was dropped before the input ended, so an approximation went wrong. What the last
    /// path wrote since the fork becomes unknown and it reads on as after a cut.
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
        self.diagnose_as(
            Severity::Imprecision,
            Code::AnalysisEndedEarly,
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

    fn swap_choices(&mut self, outer: &mut (Vec<Choice>, Vec<Choice>, usize, bool)) {
        std::mem::swap(&mut self.script, &mut outer.0);
        std::mem::swap(&mut self.choices, &mut outer.1);
        std::mem::swap(&mut self.runs, &mut outer.2);
        std::mem::swap(&mut self.replayable, &mut outer.3);
    }

    /// It keeps its own place and scans, since the unknown text is read there.
    fn cover_paths<'a>(&mut self, fork: &Fork, path: Config, others: impl Iterator<Item = &'a Config>) -> Config {
        others.fold(path, |path, other| {
            let (joined, _) = self.join_passes(fork, &path, other, (None, false, &[]));
            let PathState { mut scans, scan_starts, conds, cds, halted, .. } = path.state;
            for (own, met) in scans.iter_mut().zip(&joined.state.scans) {
                own.paired.retain(|l| met.paired.contains(l));
            }
            let state = PathState { scans, scan_starts, conds, cds, halted, ..joined.state };
            Config::new(state, joined.env, path.ended)
        })
    }

    /// A number scan and a definition body join only paths with equal conditionals, groups and
    /// scans.
    fn join_done(&mut self, fork: &Fork, configs: &[Config], strict: bool) -> Option<Config> {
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

    fn explore(&mut self, paths: &mut Paths, head: bool) -> Next {
        let (outer, depth) = (self.undo_mark, self.input.depth());
        let alone = paths.top && paths.fork.is_none() && paths.parked.is_empty() && paths.arrived.is_empty();
        let next = match (head && alone).then(|| self.run_lone(paths)).flatten() {
            Some(next) => next,
            None => self.explore_command(paths, head),
        };
        self.undo_mark = outer;
        self.input.end_to(depth);
        next
    }

    fn start_input(&self, start: &mut PathState, epoch: usize, rebuilt: &mut bool) {
        if !std::mem::replace(rebuilt, true) {
            start.input = self.input.at(epoch);
        }
    }

    /// `None`: the next command may make a choice.
    fn run_lone(&mut self, paths: &mut Paths) -> Option<Next> {
        loop {
            let start = self.out.steps;
            let next = self.run_certain(paths)?;
            if !matches!(next, Next::One) || paths.failed || !self.nothing_due(start) {
                return Some(next);
            }
        }
    }

    fn nothing_due(&mut self, start: u64) -> bool {
        let steps = self.out.steps;
        let left = |f: &Frame| match f {
            Frame::Tokens { toks, pos, .. } => Some(toks.len() - pos),
            Frame::Returned(back) => Some(back.len().min(1)),
            _ => None,
        };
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
            || self.asked_load.is_some()
            || self.may_take_over()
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

    /// The main loop runs this command on one path, and nothing of it is left after a load.
    pub(super) fn at_command(&self) -> bool {
        self.step_depth <= 1
            && self.lone
            && matches!(self.unit, Unit::Command)
            && self.scans.is_empty()
            && self.script.is_empty()
            && self.choices.is_empty()
    }

    fn run_certain(&mut self, paths: &mut Paths) -> Option<Next> {
        let asked = self.asked_load.take();
        let copy = (asked.is_some() && self.rehearsable()).then(|| self.copied());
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
        let going = match asked.is_some() || self.fast_lone() {
            true => {
                if let Some(asked) = asked {
                    let (name, kind, span, options, required) = (*asked).clone();
                    self.load_file(&name, kind, span, options, required);
                    if let Some(copy) = copy {
                        self.keep_rehearsal(copy, *asked, true);
                    }
                }
                true
            }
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

    fn outcome(&self, going: bool) -> Next {
        match (self.fate != Fate::Open, going) {
            (true, _) => Next::None,
            (false, true) => Next::One,
            (false, false) => Next::Ended,
        }
    }

    fn explore_command(&mut self, paths: &mut Paths, head: bool) -> Next {
        let own = paths.fork.is_none();
        self.undo_mark = self.undo.len();
        let mut start = self.save_start();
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
            (self.dropping, self.dropping_possible, self.dropping_breaks, self.dropping_nested) = match paths.top {
                true => Default::default(),
                false => start.dropping.clone(),
            };
            let rows_from = self.raised_mark();
            self.raise_run(true);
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
            let refuted = self.fate.refuted();
            let next = next_script(&self.choices, self.fate == Fate::Absent);
            self.raise_run(false);
            let rows = rows_from..self.raised_mark();
            if refuted {
                let raised = self.raised_rows(rows.clone());
                self.retract(&raised);
            }
            // In a nested drive a path keeps an error only if TeX's recovery would break library
            // code's brackets.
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
            // An error may come from an approximation, so it drops its path only if a path exact
            // since the fork remains. This is unsound where the document's values take the dropped
            // path.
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
                    if !own || paths.fork.is_none() {
                        self.env.unfork(fork);
                    }
                    self.undo_counters(counters);
                    return Next::None;
                }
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
        // The command goes on as its outcomes, so an enclosing run must not take a refuted last arm
        // for its own.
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

    fn site_affords(&self, span: Span) -> bool {
        let limit = self.limits.site_forks;
        limit == 0 || self.site_forks(span).fresh < limit
    }

    pub(crate) fn loop_capped(&self, span: Span, by: Sym) -> bool {
        let id = loop_id(span, by, self.source_progress);
        self.scratch.loop_summaries.get(&id).is_some_and(|c| c.1 > u32::from(self.cfg.limits.loop_entries))
    }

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
                let (joined, _) = self.join_passes(&fork, &paths.loops[l].joined, &here, (None, true, &[]));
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
                    Code::RecursionWidened,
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
                let (joined, _) =
                    self.join_passes(&fork, &paths.heads[level].config, &here, (Some(Reach::Havoc), false, &[]));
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
                let (joined, growth) = self.join_passes(&fork, &paths.cut[i].1, &cut, (Some(Reach::Havoc), false, &[]));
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
            paths.heads.push_back(Head { span, progress, config: here, passes: 0, arrivals: 0, bound, moved: vec![] });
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
        // The first of `widen_after` passes moves nothing. A number each later one moved the same way is widened now,
        // while the others are still joined.
        let moved = if pass { self.moved(&fork, &paths.heads[h], &here.env) } else { vec![] };
        let steady = widen_after.saturating_sub(1).max(1);
        let moving: Vec<Sym> = moved.iter().filter(|m| m.down.max(m.up) >= steady).map(|m| m.sym).collect();
        let how = (reach, !widen, &moving[..]);
        let (joined, mut growth) = self.join_passes(&fork, &paths.heads[h].config, &here, how);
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
        let widen = widen || !moving.is_empty();
        if widen && self.cfg.trace {
            self.trace_widening(&fork, by, span, (&paths.heads[h].config.env, &here.env, &joined.env), &growth.slots);
        }
        // `limits.site_forks` counts anew after a join that grew only the text left to read: such joins are bounded
        // themselves. A join that also grew the state (a name, an arm, a scan) can be followed by any number of them.
        if (pass || !crowd) && growth.slots.is_empty() && growth.parts == ["input"] {
            self.renew_forks((self.guard_key(self.position_span()), span));
        }
        let head = &mut paths.heads[h];
        head.passes += u32::from(pass);
        if pass {
            head.moved = moved;
        }
        head.arrivals += 1;
        head.bound = bound;
        head.config = Config::new(joined.state.clone(), joined.env.clone(), false);
        let widened = if widen { ", widened" } else { "" };
        self.diagnose(
            Code::UndecidedLoop,
            span,
            format!(
                "\\{} decides a loop and could not be decided. Every number of passes is joined{widened}",
                self.name(by)
            ),
        );
        self.resume_config(&fork, joined);
        self.explore(paths, false)
    }

    /// The numbers whose ends the pass `now` moves past what `head` holds.
    fn moved(&self, fork: &Fork, head: &Head, now: &PathEnv) -> Vec<Moved> {
        let (last, head) = (&head.moved, &head.config.env);
        let at_fork = |s| Some(self.env.at_fork(fork, s));
        let held = |e: &PathEnv, s: Sym| {
            let b = e.slots.get(&s.0).map_or_else(|| self.env.at_fork(fork, s.0), |(b, _)| b.clone());
            b.map(|b| b.value).and_then(|v| v.num()).map(|(_, n)| n)
        };
        let ends = |sym: Sym| {
            let ((a, b), kind) = ((held(head, sym), held(now, sym)?), self.out.interner.register_kind(sym));
            let a = a.or_else(|| Value::unassigned(kind?).num().map(|(_, n)| n))?;
            let (down, up) = last.iter().find(|m| m.sym == sym).map_or((0, 0), |m| (m.down, m.up));
            let row = |moves: bool, before: u32| if moves { before + 1 } else { 0 };
            Some(Moved { sym, down: row(b.lo < a.lo, down), up: row(b.hi > a.hi, up) }).filter(|m| m.down + m.up > 0)
        };
        head.differing_over(now, at_fork, &self.env.walked).into_iter().filter_map(|s| ends(Sym(s.0))).collect()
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
        let (joined, _) = self.join_passes(fork, &here, &summarized.joined, (Some(reach), true, &[]));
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
            Code::RecursionWidened,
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

    pub(super) fn closing(&self, t: &Token, memo: &mut Closing) -> (i64, i64) {
        self.closing_in(t, &mut Vec::new(), memo)
    }

    /// Walks through macro bodies or one-of texts charge their work here against
    /// `limits.walk_texts`; past it the walk over-approximates.
    pub(crate) fn walk(&self, n: usize) -> bool {
        self.env.walked.spend(n, self.limits.walk_texts)
    }

    /// `memo` counts each macro once, or a body naming one macro many times is walked exponentially
    /// often (acmart's `\@currentaffiliation`).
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

    /// Never drops source text.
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
        let memo = &mut Closing::default();
        let closes = dropped.iter().map(|t| self.closing(t, memo)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let any = at.is_some();
        let at = at.unwrap_or((depth.1, self.env.group_id_at(depth.2), 0));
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
                Code::UnbalancedPath,
                span,
                "a loop opened conditionals or groups it was summarized in. They are assumed closed".into(),
            );
        }
        any
    }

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

    fn strays(&self, text: &[Token]) -> (Vec<usize>, usize) {
        strays_of(&self.cond_prims(text))
    }

    fn cond_prims(&self, text: &[Token]) -> Vec<Option<Primitive>> {
        text.iter().map(|&t| self.cond_prim(t)).collect()
    }

    pub(super) fn whole(&self, text: &[Token]) -> bool {
        self.strays(text) == (Vec::new(), 0) && balanced(text)
    }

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

    /// TeX reads a file's next line only once the lists above it are used up (tex.web §§ 357-360),
    /// so the running path got past the dropped path's line without the error. Kept, such paths
    /// would hold the fork open through every later load.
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

    fn report_dropped(&mut self, error: &str, span: Span) {
        self.diagnose(
            Code::AssumedCompiles,
            span,
            format!("a path raising {error} was dropped: the document is assumed to compile"),
        );
    }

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
                Code::PathsJoinedAt,
                span,
                format!("{count} paths arrived at a join point and were joined{kept}. They differed in {apart}"),
            );
        }
        first
    }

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

    fn join_two(&mut self, fork: &Fork, a: &Config, b: &Config) -> Option<(Config, Growth)> {
        let input = match a.key.places == b.key.places {
            true => None,
            false => Some(self.widen_input(&a.state.input, &b.state.input, self.position_span(), false, false)?),
        };
        let (joined, mut growth) = self.join_configs(fork, a, b, (None, true, &[]));
        if a.tag.mode != b.tag.mode {
            growth.parts.push("mode");
        }
        let Some(input) = input else { return Some((joined, growth)) };
        growth.parts.push("input");
        Some((Config::new(PathState { input, ..joined.state }, joined.env, joined.ended), growth))
    }

    fn passed(&self, paths: &Paths) -> bool {
        let file = |p: &Place| matches!(p, Place::File(..) | Place::Pseudo(..));
        self.input.iter().filter_map(place).all(|p| file(&p))
            && paths.arrived.iter().all(|a| {
                a.key.progress < self.place_progress()
                    && a.tag.mode == self.mode
                    && (!paths.at_output || a.key.places.iter().all(file))
            })
    }

    fn place_progress(&self) -> u64 {
        self.source_progress - self.lines_read
    }

    /// `usize::MAX`: they join only where all input is files. That holds for paths whose stacks
    /// differ in depth, or a join would pop a top neither holds with that rest.
    fn digits_apart(&self, a: &Config, b: &Config) -> usize {
        // Both run a switch next, each set to another test (`\let\ifx\iftrue` against `\iffalse`).
        // Joined, the test would part them again.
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

    fn split_digits_apart(&self, a: &Config, b: &Config, differing: &[Sym]) -> bool {
        let texts = |c: &Config, sym: Sym| {
            let b = c.env.changed(sym);
            let may = b.and_then(|b| b.may.as_deref()).unwrap_or_default();
            let text = b.into_iter().map(|b| &b.meaning).chain(may).filter_map(|m| m.as_macro());
            self.digits_read(text.flat_map(|m| m.replacement_text.iter()))
        };
        differing.iter().any(|&sym| texts(a, sym) != texts(b, sym))
    }

    fn meet(&mut self, paths: &mut Paths, fork: &Fork) {
        let (progress, conds, groups) = (self.place_progress(), self.conds.len(), self.env.depth());
        if paths
            .parked
            .iter()
            .any(|p| p.key.progress == progress && p.key.conds.len() == conds && p.key.groups.len() == groups)
        {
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

    /// Lets a parked path at the same place but in more groups join, by widening both to any number
    /// of the extra groups.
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
        self.diagnose(Code::UnbalancedPath,
            span,
            "a path stood here in more groups than another. The groups are assumed closed, as a package closes what it opens".into(),
        );
    }

    fn alike_bound(&self) -> usize {
        usize::from(self.limits.alike).min(self.path_bound())
    }

    fn path_bound(&self) -> usize {
        match self.unit {
            Unit::Command => usize::from(self.limits.paths),
            _ => usize::from(self.limits.choices),
        }
    }

    /// Arms at different stages of reading a split number never join here, or the parser reading it
    /// meets text no arm holds.
    fn crowd(&mut self, paths: &mut Paths, fork: &Fork) {
        let bound = self.alike_bound();
        let span = self.position_span();
        let (mut i, before) = (0, paths.parked.len());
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
            let (joined, _) = self.join_configs(fork, &widen(a), &widen(b), (None, true, &[]));
            paths.parked.push(joined);
        }
        self.env.walked.add(tried);
        paths.parked.iter_mut().for_each(|c| c.crowded = true);
        paths.crowded = paths.parked.len();
        if paths.parked.len() == before {
            return;
        }
        self.diagnose(
            Code::PathsWidened,
            self.own_site(span),
            format!("more than {bound} paths waited. Those at one point were joined"),
        );
    }

    /// A name bound differently in the code both still read (a parser's `\next` in two states)
    /// means the paths read it at different points of one run, so they cannot join.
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

    /// The middle must have balanced braces and conditionals.
    fn widen_middle(&mut self, p: &[Token], q: &[Token], span: Span, widen: bool, pass: bool) -> Option<Vec<Token>> {
        let pre = p.iter().zip(q).take_while(|(x, y)| x.tok == y.tok).count();
        let suf = p.iter().rev().zip(q.iter().rev()).take_while(|(x, y)| x.tok == y.tok).count();
        let (mut pre, mut suf) = crate::engine::env::keep_ends(pre, suf, p.len().min(q.len()));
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

    /// `None` when a file or boundary differs, or code differs between paths that are not two
    /// passes of one loop (`pass`), since they are at different points.
    fn widen_input(&mut self, a: &Input, b: &Input, span: Span, widen: bool, pass: bool) -> Option<Input> {
        let (a, b) = (live_frames(a), live_frames(b));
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

    /// The beginnings must be brace balanced, since one token cannot stand for a `}` that closes an
    /// earlier group. Otherwise the middle is widened.
    fn widen_text(&mut self, p: &[Token], q: &[Token], span: Span, widen: bool, pass: bool) -> Option<Vec<Token>> {
        let mut common = p.iter().rev().zip(q.iter().rev()).take_while(|(x, y)| x.tok == y.tok).count();
        if common == p.len() && common == q.len() {
            return Some(p.to_vec());
        }
        let (wp, wq) = (self.whole_prefixes(p), self.whole_prefixes(q));
        while common > 0 && !(wp[p.len() - common] && wq[q.len() - common]) {
            common -= 1;
        }
        let (head, tail) = (&p[..p.len() - common], &p[p.len() - common..]);
        let other = &q[..q.len() - common];
        if !self.whole(head) || !self.whole(other) {
            return self.widen_middle(p, q, span, widen, pass);
        }
        // Numbers keep their hull as typed digits, since digit text would lose sign and bounds.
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
        let shared = head.iter().zip(other).take_while(|(x, y)| x.tok == y.tok).count();
        let shared = if self.whole(&head[shared..]) && self.whole(&other[shared..]) { shared } else { 0 };
        if matches!(self.unit, Unit::Number)
            && let Some(mut text) = self.join_numbers_in(head, other, widen, false, span)
        {
            text.extend_from_slice(tail);
            return Some(text);
        }
        // Data that code still to run will read is code, so paths differing there differ in code.
        if !pass && self.holds_code(&head[..shared]) {
            return None;
        }
        let one = self.join_texts(&head[shared..], &other[shared..], widen, pass, span)?;
        let mut text = head[..shared].to_vec();
        text.push(one);
        text.extend_from_slice(tail);
        Some(text)
    }

    /// A `\fi` next in a list is read now, so arms that leave a recursion at different depths end
    /// up at one place and join.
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

    fn park(&mut self, paths: &mut Paths, fork: &Fork, config: Config) {
        let config = self.absorb(paths, fork, config, false);
        paths.parked.push(config);
    }

    fn absorb(&mut self, paths: &mut Paths, fork: &Fork, mut config: Config, first: bool) -> Config {
        while !config.ended
            && let Some(i) = partner(&paths.parked, &config, &|a, b| self.digits_apart(a, b))
        {
            let other = paths.parked.swap_remove(i);
            let (a, b) = if first { (&config, &other) } else { (&other, &config) };
            config = self.join_configs(fork, a, b, (None, true, &[])).0;
        }
        config
    }

    /// Paths ahead wait, so the others reach them and join.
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
        (self.scratch.page_assumed, self.scratch.page_turned) = (Vec::new(), 0);
    }

    /// A token standing for one of `texts`, each a meaning of it. The name encodes the set, so
    /// every path and pass gets the same token for it. Past `limits.meaning_set` texts, those
    /// differing only in unknown runs merge, and if that merges none the result is unknown text.
    pub(crate) fn one_of(&mut self, texts: Vec<Rc<[Token]>>, span: Span) -> Token {
        let prefix = format!("{UNKNOWN_NAME}{ONE_OF}");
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

    pub(crate) fn one_of_sym(&mut self, members: Vec<Rc<[Token]>>) -> (Sym, Vec<Meaning>) {
        let mut named: Vec<(u128, Rc<[Token]>)> =
            members.into_iter().map(|t| (text_hash(&t, |s| self.name(s).to_owned()), t)).collect();
        named.sort_by_key(|n| n.0);
        let class = self.class_name(named.iter().map(|n| &n.1[..]));
        let ids = named.iter().map(|n| n.0).collect::<Vec<_>>();
        let sym = self.intern(&format!("{UNKNOWN_NAME}{ONE_OF}{ids:x?}{class}"));
        named.sort_by(|a, b| self.text_order(&a.1, &b.1, 0).then(a.0.cmp(&b.0)));
        (sym, named.into_iter().map(|(_, text)| text_meaning(text)).collect())
    }

    /// By what the texts spell, not by hash: a number's name counts the steps of its line, so one
    /// more `\relax` would reorder the same texts.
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

    /// `None` for code that differs outside two passes of one loop (`pass`): those paths are at
    /// different points.
    fn join_texts(&mut self, x: &[Token], y: &[Token], widen: bool, pass: bool, span: Span) -> Option<Token> {
        let span = x.first().or(y.first()).map_or(span, |t| t.span);
        if self.holds_code(x) || self.holds_code(y) {
            return pass.then(|| self.unknown_text(Unk::Of(&[x, y]), span));
        }
        let marked = |t: &[Token]| {
            t.iter().any(|t| t.cs().is_some() && self.typed_text_of(*t).is_none() && self.one_of_members(*t).is_none())
        };
        if !widen && !marked(x) && !marked(y) {
            return Some(self.one_of(vec![Rc::from(x), Rc::from(y)], span));
        }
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
            if flat.iter().all(|t| self.typed_shape(*t).is_some_and(|(_, one, _)| !one)) {
                texts.push(Vec::new());
            }
            texts.push(flat);
        }
        let texts: Vec<&[Token]> = texts.iter().map(Vec::as_slice).collect();
        Some(self.unknown_text(Unk::Of(&texts), span))
    }

    fn join_numbers_in(
        &mut self,
        x: &[Token],
        y: &[Token],
        widen: bool,
        plain: bool,
        span: Span,
    ) -> Option<Vec<Token>> {
        let typed = |m: &Self, t: &Token| t.cs().is_some_and(|s| m.is_unknown_digits(s));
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
            let hull = if widen { a.widen(&a.join(&b)) } else { a.join(&b) };
            any |= p.iter().chain(q).any(|t| typed(self, t));
            // A token made by this join that already holds the hull stays, so the passes settle.
            // Any other names one number, and keeping it for both would let a test decide that
            // number too.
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

    fn holds_code(&self, text: &[Token]) -> bool {
        let code = |t: &Token| match t.tok {
            Tok::Chr(_, Catcode::Active) => true,
            Tok::Cs(_) => self.typed_text_of(*t).is_none(),
            _ => false,
        };
        text.iter().any(|t| code(t) && self.one_of_members(*t).is_none_or(|ms| ms.iter().any(|m| m.iter().any(code))))
    }

    pub(crate) fn repeat_join(&mut self, x: &[Token], y: &[Token], span: Span) -> Vec<Token> {
        let (short, long) = if x.len() <= y.len() { (x, y) } else { (y, x) };
        if !same_text(short, &long[..short.len()]) || !balanced(&long[short.len()..]) {
            return vec![self.unknown_of(&[x, y], span)];
        }
        let added = &long[short.len()..];
        let rep = self.repeat_token(added, span);
        let mut text = short.to_vec();
        if text.last().is_none_or(|t| t.tok != rep.tok) {
            text.push(rep);
        }
        text
    }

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
        for n in typed.names_of(&texts, self.env.sets.text_names).map(|(n, _)| n).unwrap_or_default() {
            name.push(UNKNOWN_NAME_GAP);
            name.push_str(&n);
        }
        name
    }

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

    pub(crate) fn one_of_members(&self, t: Token) -> Option<Vec<Rc<[Token]>>> {
        let sym = t.cs().filter(|&sym| {
            self.out.interner.own(sym)
                && self.name(sym).starts_with(UNKNOWN_NAME)
                && self.name(sym)[UNKNOWN_NAME.len()..].starts_with(ONE_OF)
        })?;
        let may = self.env.slot(sym)?.may.as_ref()?;
        Some(may.iter().filter_map(|m| m.as_macro().map(|m| m.replacement_text.rc())).collect())
    }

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
        if NUMBER.contains(class) && "0123456789+-., ".chars().all(stays) {
            return t;
        }
        let kept = class.0 & !TextClass::HEX.0 | if class.meets(PLAIN) { PLAIN.0 } else { 0 };
        self.unknown_text(Unk::Class(TextClass(kept), one, len, &cs), t.span)
    }

    /// A text may hold its own token or nest one-of tokens each pass, so the walk ends at a token
    /// it is already inside, past `limits.meaning_set` levels or past the walk budget.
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

    fn report_paths(&self, paths: &Paths, commands: u64) {
        const EVERY: u64 = 20_000;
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

    fn resume_config(&mut self, fork: &Fork, config: Config) {
        self.restore_path(config.state);
        self.env.resume(fork, config.env);
        (self.scratch.page_assumed, self.scratch.page_turned) = (Vec::new(), 0);
    }

    /// After a join of passes an earlier one-of token mixes several passes' choices, so later
    /// splits must not narrow it.
    fn join_passes(
        &mut self,
        fork: &Fork,
        a: &Config,
        b: &Config,
        how: (Option<Reach>, bool, &[Sym]),
    ) -> (Config, Growth) {
        self.carried.passes_joined = self.carried.passes_joined.wrapping_add(1);
        self.join_configs(fork, a, b, how)
    }

    /// The bindings of the result stay relative to `fork`.
    fn join_configs(
        &mut self,
        fork: &Fork,
        a: &Config,
        b: &Config,
        how: (Option<Reach>, bool, &[Sym]),
    ) -> (Config, Growth) {
        let widen = how.0.is_some();
        let span = self.position_span();
        self.out.heat(|h| &mut h.joins, span);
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
                    false => self.join_texts(x, y, false, true, span).into_iter().collect(),
                })
            })
            .collect();
        let syms = self.typed_syms();
        let typed = crate::engine::env::typed!(self, syms);
        self.out.joined_slots += (a.env.len() + b.env.len()) as u64;
        let (env, slots, waiting) = self.env.join_paths(fork, &a.env, &b.env, &typed, how, &after);
        self.mint();
        // A name built from a number (`\csname f\the\i`) may gain members without that being
        // growth, or a loop defining one per pass never converges.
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
            mode: _, list: _, cds: _, conds: _, parted_by: _, material: _, call_recs: _, learn_forks: _,
            approximated: _, blind: _, on_joined: _, arm: _, read_outside: _, ran_off: _, dropping: _, scan_starts: _,
            loop_bounds: _, cut_taint: _, page_touched: _, page_grew: _, outputs: _, pending: _, natural: _,
            main_tail: _, main_depth: _, wild: _, scans: _, catcodes: _, end_line: _, streams: _,
            after_assignment: _, script_pending: _, math_operand: _, halted: _, align_state: _, cell_base: _,
            last_named_cs: _, doc_mark: _,
            input: _, source_progress: _, lines_read: _, prefixes: _, script_groups: _, job_ended: _,
            packages: _, file_depth: _, within: _, env_stack: _, nullfont_ends: _, file_calls: _, identifying: _,
            par: _, long_argument: _, runaway: _, edef_depth: _, pdf_string: _, noexpanded: _,
            summary_of: _, at_join: _, fi_mark: _, mode_split: _, guard_seen: _, path_id: _, saved: _,
            section: _, call_shape: _, last_file: _, file_call: _, pages: _, loaded: _, quantity: _,
            recent_file_spans: _, reader: _,
        } = y;
        let mode = (x.mode.union(y.mode), x.list.union(y.list));
        if mode != (x.mode, x.list) {
            growth.parts.push("mode");
        }
        (x.mode, x.list) = mode;
        // The longer dependency list is kept together with its conditionals, so their `\fi`s pop it
        // in step.
        if y.cds.len() > x.cds.len() {
            (x.cds, x.conds) = (y.cds.clone(), y.conds.clone());
        }
        if x.parted_by != y.parted_by {
            x.parted_by = x.parted_by.as_ref().zip(y.parted_by.as_ref()).and_then(|(p, q)| p.join(q)).map(Rc::new);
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
        // A path without a pending error is a feasible run that covers the other's recovery.
        x.dropping = match (x.dropping.0.take(), &y.dropping) {
            (Some(e), (Some(_), p, b, n)) => (Some(e), x.dropping.1 || *p, x.dropping.2 || *b, x.dropping.3 || *n),
            _ => (None, false, false, false),
        };
        for (p, q) in x.scan_starts.iter_mut().zip(&y.scan_starts) {
            p.1 |= q.1;
        }
        x.loop_bounds.join(&y.loop_bounds);
        x.cut_taint = match (x.cut_taint, y.cut_taint) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        x.page_touched |= y.page_touched;
        x.page_grew |= y.page_grew;
        self.note_parted(&x.outputs, &y.outputs, &x.pending, &y.pending);
        x.outputs = super::join_outputs(&x.outputs, &y.outputs, usize::from(self.limits.meaning_set));
        x.pending = super::join_pending(&x.pending, &y.pending, usize::from(self.limits.meaning_set));
        // A word unfinished on one path and finished on the other is settled on both, so their
        // sizes join instead of widening.
        let (p, q) = match (*x.natural.peek(), *y.natural.peek()) {
            (Some(p), Some(q)) if p.pending != q.pending => {
                (Some(self.settled_for_join(p)), Some(self.settled_for_join(q)))
            }
            pair => pair,
        };
        x.natural.adopt(&y.natural);
        *x.natural = crate::engine::mode::join_natural(p, q);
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
        // A list of another length counts as growth, so the loop runs another pass.
        let length = |n: Option<crate::engine::mode::Natural>| n.map(|n| (n.along, n.para.along));
        if length(*x.natural.peek()) != length(*a.state.natural.peek()) {
            growth.parts.push("list");
        }
        if x.wild.lacks(&y.wild) {
            growth.parts.push("names");
        }
        x.wild.union(&y.wild, self.env.sets.meanings);
        for (p, q) in x.scans.iter_mut().zip(&y.scans) {
            p.paired.retain(|l| q.paired.contains(l));
            if let Some(joined) = self.join_accum(p, q, widen, span) {
                *p = joined;
                growth.parts.push("scan");
            }
        }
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
        if a.tag.awaited != b.tag.awaited {
            (x.script_pending, x.math_operand) = (None, None);
        }
        if a.tag.braces != b.tag.braces && x.cell_base.take().is_some() {
            growth.parts.push("cell");
        }
        if x.last_named_cs != y.last_named_cs {
            x.last_named_cs = Some(self.unknown);
        }
        x.doc_mark = x.doc_mark.min(y.doc_mark);
        x.halted = false;
        (Config::new(state, env, a.ended && b.ended), growth)
    }
}

impl Machine<'_> {
    /// Widening, or a middle that is not brace balanced, gives unknown text. An unknown token
    /// already there absorbs what follows, so the join settles.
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
        let typed =
            |m: &Self, t: &Token| t.cs().filter(|&s| m.typed_slice(s).is_none()).and_then(|s| m.typed_digits_of(s));
        let alike = |m: &Self, x: &Token, y: &Token| x.tok == y.tok || (typed(m, x).is_some() && typed(m, y).is_some());
        let head = p.iter().zip(&q).take_while(|(x, y)| alike(self, x, y)).count();
        let tail = p[head..].iter().rev().zip(q[head..].iter().rev()).take_while(|(x, y)| alike(self, x, y)).count();
        let (orig, mut p, q) = (p.clone(), p, q);
        let aligned: Vec<usize> = (0..head).chain(p.len() - tail..p.len()).collect();
        for i in aligned {
            let j = if i < head { i } else { q.len() - (p.len() - i) };
            if p[i].tok != q[j].tok
                && let (Some(x), Some(y)) = (typed(self, &p[i]), typed(self, &q[j]))
                && let hull = if widen { x.widen(&x.join(&y)) } else { x.join(&y) }
                && hull != x
                && let [t] = self.digits_in(hull, p[i].span)[..]
            {
                p[i] = t;
            }
        }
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
            // One token cannot stand for a brace.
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

pub(crate) fn join_name_parts(x: (&Option<String>, &String), y: (&Option<String>, &String)) -> (String, String) {
    let (px, sx) = (x.0.as_deref().unwrap_or(x.1), x.1.as_str());
    let (py, sy) = (y.0.as_deref().unwrap_or(y.1), y.1.as_str());
    let prefix: String = px.chars().zip(py.chars()).take_while(|(c, d)| c == d).map(|(c, _)| c).collect();
    let rest = |whole: bool, s: &str| if whole { s[prefix.len().min(s.len())..].to_string() } else { s.to_string() };
    let (sx, sy) = (rest(x.0.is_none(), sx), rest(y.0.is_none(), sy));
    let mut suffix: Vec<char> =
        sx.chars().rev().zip(sy.chars().rev()).take_while(|(c, d)| c == d).map(|(c, _)| c).collect();
    suffix.reverse();
    (prefix, suffix.into_iter().collect())
}

fn alike(a: &Config, b: &Config) -> bool {
    same_code(&a.tag, &b.tag) && !a.ended && !b.ended && a.key.progress == b.key.progress && same_stacks(a, b)
}

fn same_stacks(a: &Config, b: &Config) -> bool {
    let (x, y) = (&a.key, &b.key);
    x.conds == y.conds && x.groups == y.groups && x.scans == y.scans
}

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

fn place_order(a: &[Place], b: &[Place]) -> std::cmp::Ordering {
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

pub(super) fn lower(at: Option<(usize, u64, u64)>, frame: Option<&Frame>) -> Option<(usize, u64, u64)> {
    let Some(Frame::Tokens { at: b, .. }) = frame else { return at };
    Some(at.map_or(*b, |a| (a.0.min(b.0), a.1.min(b.1), a.2.min(b.2))))
}

/// Put-back text takes `now`, since dropping it loses no earlier writes.
fn stamp(frames: &[&Frame], now: (usize, u64, u64)) -> (usize, u64, u64) {
    frames.iter().fold(None, |at, f| lower(at, Some(f))).unwrap_or(now)
}

fn live_frames(input: &Input) -> Vec<&Frame> {
    input.iter().filter(|frame| place(frame).is_some()).collect()
}

fn next_token(input: &Input) -> Option<Token> {
    match live_frames(input).last()? {
        Frame::Tokens { toks, pos, .. } => toks.get(*pos).copied(),
        Frame::Returned(tokens) => tokens.last().copied(),
        _ => None,
    }
}

fn frames_text<'f>(frames: &'f [&Frame]) -> impl Iterator<Item = &'f Token> {
    frames.iter().flat_map(|f| match f {
        Frame::Tokens { toks, pos, .. } => &toks[*pos..],
        Frame::Returned(tokens) => &tokens[..],
        _ => &[],
    })
}

/// Outermost first, since reading an outer level ends all that stands in it.
fn text_left<'f>(input: impl Iterator<Item = &'f Frame>) -> Vec<usize> {
    let left = |f: &Frame| match f {
        Frame::Tokens { toks, pos, .. } => toks.len() - pos,
        Frame::Pseudo { mouth, pos, .. } => mouth.text().len().saturating_sub(mouth.offset() + pos),
        Frame::Returned(tokens) => tokens.len(),
        Frame::File { .. } | Frame::Boundary => 0,
    };
    input.map(left).filter(|&n| n > 0).collect()
}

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

/// Control sequences hash by name, not symbol number, so names and set order do not depend on what
/// was interned before.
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

fn digit_run(name: &str) -> Option<(String, String)> {
    if name.starts_with('\u{2}') {
        return None;
    }
    let prefix = name.trim_end_matches(|c: char| c.is_ascii_digit());
    (!prefix.is_empty() && prefix.len() < name.len()).then(|| (prefix.to_string(), String::new()))
}

fn alike_places(a: &Key, b: &Key, typed: &crate::engine::env::Typed) -> bool {
    a.progress == b.progress
        && a.conds == b.conds
        && a.groups == b.groups
        && a.scans == b.scans
        && a.places.len() == b.places.len()
        && a.places.iter().zip(&b.places).all(|(x, y)| same_place(x, y, typed))
}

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

fn place_text(p: &Place) -> Option<&[Token]> {
    match p {
        Place::Tokens(t, i) => Some(&t[*i..]),
        Place::Returned(t) => Some(&t[..]),
        _ => None,
    }
}

fn same_place(x: &Place, y: &Place, typed: &crate::engine::env::Typed) -> bool {
    if x == y {
        return true;
    }
    let (Some(p), Some(q)) = (place_text(x), place_text(y)) else { return false };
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

/// Only a position further on in the same list is final, since a popped frame may be pushed again
/// (a tail call).
fn left(head: &Key, key: &Key, typed: &crate::engine::env::Typed) -> bool {
    let below = &head.places[..head.places.len().saturating_sub(1)];
    below.iter().zip(&key.places).find(|(x, y)| !same_place(x, y, typed)).is_some_and(|(x, y)| further(x, y))
}

fn further(x: &Place, y: &Place) -> bool {
    match (x, y) {
        (Place::File(f, i, ..), Place::File(g, j, ..)) => f == g && j > i,
        (Place::Tokens(a, i), Place::Tokens(b, j)) => Rc::ptr_eq(a, b) && j > i,
        (Place::Pseudo(_, a, i), Place::Pseudo(_, b, j)) => Rc::ptr_eq(a, b) && j > i,
        _ => false,
    }
}

fn whole_middles(p: &[Token], q: &[Token], head: usize, tail: usize) -> (usize, usize) {
    let depth = |t: &Token| match t.tok {
        Tok::Chr(_, Catcode::Begin) => 1i64,
        Tok::Chr(_, Catcode::End) => -1,
        _ => 0,
    };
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

/// A deque, since entries hold path states and dropping the front moves none of the others.
fn keep_last<T>(table: &mut std::collections::VecDeque<T>, n: u16) {
    let excess = table.len().saturating_sub(usize::from(n.max(1)));
    table.drain(..excess);
}

pub(crate) fn same_text(a: &[Token], b: &[Token]) -> bool {
    a.iter().map(|t| t.tok).eq(b.iter().map(|t| t.tok))
}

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

/// Paths that differ in this are at different points of the program.
fn same_code(a: &Tag, b: &Tag) -> bool {
    let code = |t: &Tag| (t.after_assignment, t.prefixes, t.awaited, t.braces);
    a.after == b.after && a.ends == b.ends && code(a) == code(b)
}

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

/// Inside an expansion, paths in other modes stay apart, or either mode would get the other's next
/// code. Digit-split arms wait for all the split made, or a 1-digit arm pairs with a 2-digit arm a
/// pass behind.
fn partner(parked: &[Config], config: &Config, apart: &dyn Fn(&Config, &Config) -> usize) -> Option<usize> {
    let (key, tag) = (&config.key, &config.tag);
    let here: Vec<usize> = (0..parked.len()).filter(|&i| !parked[i].ended && parked[i].key == *key).collect();
    let fi = |i: usize| {
        config.state.fi_mark.is_some()
            && parked[i].state.fi_mark == config.state.fi_mark
            && (config.state.fi_mark.is_none_or(|m| !m.2) || parked[i].state.mode == config.state.mode)
    };
    let arms = |i: usize| {
        config.state.mode_split.is_some()
            && parked[i].state.mode_split == config.state.mode_split
            && parked[i].state.mode == config.state.mode
    };
    let file = key.places.iter().all(|p| matches!(p, Place::File(..) | Place::Pseudo(..)));
    let merge = here.len() >= PARTITIONS || file;
    let own = |i: usize| file || here.len() >= apart(&parked[i], config);
    here.iter().copied().find(|&i| parked[i].tag == *tag && own(i)).or_else(|| {
        here.iter().copied().find(|&i| {
            let modes = file || parked[i].tag.mode == tag.mode;
            same_code(&parked[i].tag, tag) && own(i) && ((merge && modes) || fi(i) || arms(i))
        })
    })
}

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

fn many_from<T: PartialEq + Copy>(a: &[(T, bool)], b: &[(T, bool)]) -> Option<(usize, T)> {
    let n = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let t = a.get(n).or(b.get(n))?.0;
    if !a[n..].iter().chain(&b[n..]).all(|f| f.0 == t) {
        return None;
    }
    Some((if n > 0 && a[n - 1] == (t, true) { n - 1 } else { n }, t))
}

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

fn strays_of(prims: &[Option<Primitive>]) -> (Vec<usize>, usize) {
    let mut open = crate::analysis::machine::CondDepth::default();
    let strays = (0..prims.len()).filter(|&i| open.feed(prims[i]).is_some()).collect();
    (strays, open.0)
}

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

/// Keeping the unread end as the same list keeps its identity, so a later call read from it is no
/// loop pass.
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

const AHEAD: usize = 48;

/// Keeps the check cheap: past either bound the body is not certain.
/// Most characters looked past for what ends a run of text. Asked at each character, so unbounded it is
/// quadratic in the run.
const TEXT_AHEAD: usize = 1024;

const EXPANSION_DEPTH: u8 = 4;

const EXPANSION_TOKENS: u16 = 256;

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

impl Machine<'_> {
    /// A certain head needs no saved start, so nothing about its operands may be open.
    pub(super) fn certain_head(&self) -> bool {
        let top = match self.input.last() {
            Some(Frame::Tokens { toks, pos, .. }) => toks.get(*pos..).filter(|t| !t.is_empty()),
            _ => None,
        };
        let typed = matches!(self.input.last(), Some(Frame::File { mouth, .. })
            if mouth.types_next(&self.catcodes) && self.mode.within(crate::engine::mode::Modes::ANY_HORIZONTAL));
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

    fn reads_on(&self, t: Token) -> bool {
        t.cs().and_then(|s| self.certain_meaning(s)).is_some_and(|m| {
            !matches!(m, Meaning::Primitive(p) if crate::engine::builtins::expandable(*p)
                || matches!(p, Primitive::Relax | Primitive::BeginGroup | Primitive::EndGroup))
        })
    }

    fn certain_list(&self, ahead: &[Token]) -> bool {
        let Some((&t, rest)) = ahead.split_first() else { return false };
        let Tok::Cs(sym) = t.tok else { return self.certain_chars(t, rest) };
        self.certain_meaning(sym)
            .filter(|_| !self.read_noexpanded(t))
            .is_some_and(|m| self.certain_command(sym, m, rest, false))
    }

    /// `global`: `\global` stands before it (tex.web § 1211).
    fn certain_command(&self, sym: Sym, m: &Meaning, rest: &[Token], global: bool) -> bool {
        use crate::engine::builtins::Prefix;
        match m {
            Meaning::Primitive(Primitive::Relax | Primitive::BeginGroup) => !global,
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

    fn certain_operand(&self, t: &Token) -> bool {
        self.concrete(t) && t.cs().is_none_or(|s| self.env.peek(s.0).is_none_or(|b| b.certain && b.may.is_none()))
    }

    fn certain_futurelet(&self, rest: &[Token]) -> bool {
        matches!(rest, [n, a, b, ..] if n.cs().is_some() && self.concrete(n) && self.certain_operand(a) && self.certain_operand(b))
    }

    /// As an `\edef` body expands (tex.web § 478). With `top`, reads up to the body's `}`.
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

    fn token_ahead(&self) -> Option<Token> {
        self.lists_ahead().find_map(|(list, back)| if back { list.last() } else { list.first() }.copied())
    }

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

    fn certain_meaning(&self, sym: Sym) -> Option<&Meaning> {
        self.env.peek(sym.0).filter(|b| b.certain && b.may.is_none()).map(|b| &b.meaning)
    }

    fn unexpandable(&self, s: Sym) -> bool {
        matches!(self.certain_meaning(s), Some(Meaning::Primitive(p)) if !crate::engine::builtins::expandable(*p))
    }

    fn concrete(&self, t: &Token) -> bool {
        match t.tok {
            Tok::Cs(s) => !self.out.interner.own(s),
            Tok::Chr(c, cat) => cat != Catcode::Active && !crate::engine::tex::is_unknown_char(c),
            Tok::Param(_) => true,
        }
    }

    fn certain_chars(&self, t: Token, rest: &[Token]) -> bool {
        let text = |t: &Token| {
            matches!(t.tok, Tok::Chr(_, Catcode::Letter | Catcode::Other | Catcode::Space)) && self.concrete(t)
        };
        if matches!(t.tok, Tok::Chr(_, Catcode::Begin)) {
            return !self.between_rows();
        }
        text(&t)
            && self.mode.within(crate::engine::mode::Modes::ANY_HORIZONTAL)
            && rest.iter().take(TEXT_AHEAD).find(|t| !text(t)).is_some_and(|t| match t.tok {
                Tok::Chr(_, cat) => matches!(cat, Catcode::Begin | Catcode::End),
                Tok::Cs(s) => self.unexpandable(s),
                Tok::Param(_) => false,
            })
    }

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

    /// tex.web §§ 336, 392.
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
