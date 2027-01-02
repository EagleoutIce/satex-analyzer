//! What arguments a command takes, found by running it: a sandbox reads the command and probe characters, and what the
//! main loop does not typeset is the command's. Runs offering `*`, `[P]` or nothing before the characters tell the
//! argument kinds apart.

use super::answers::{Asked as Ask, Said};
use crate::analysis::machine::{Analysis, Machine};
use crate::project::config::{Config, Limits};
pub(crate) use crate::project::overlay::Read;
use crate::project::overlay::{Asked, logged};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::engine::tex::{
    ArgSpec, ArgType, Catcode, FileId, Interner, LeftOut, Optional, Span, Sym, Tok, Token, detokenize,
};

const QUESTION_RUNS: u64 = 8;

/// Set while a request waits for the engine: [`background`] probes stop and keep nothing.
pub static WANTED: AtomicBool = AtomicBool::new(false);

static STOPPING: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Context {
    background: bool,
    started: Option<std::time::Instant>,
    cancel: Option<Rc<dyn Fn() -> bool>>,
    /// Says that nobody waits for the answer any more. The end of the trials' time sets only `cancel`.
    abandon: Option<Rc<dyn Fn() -> bool>>,
    leave: bool,
    /// When the trials of packages of this lint run end, from its first one on.
    trials: Option<Rc<Cell<Option<std::time::Instant>>>>,
}

thread_local! {
    static CONTEXT: std::cell::RefCell<Context> = std::cell::RefCell::new(Context::default());
    static POLLS: Cell<u32> = const { Cell::new(0) };
}

fn within<T>(set: impl FnOnce(&mut Context), f: impl FnOnce() -> T) -> T {
    struct Restore(Option<Context>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CONTEXT.set(self.0.take().unwrap_or_default());
        }
    }
    let mut inner = CONTEXT.with_borrow(|c| Context {
        cancel: c.cancel.clone(),
        abandon: c.abandon.clone(),
        trials: c.trials.clone(),
        ..*c
    });
    set(&mut inner);
    let _restore = Restore(Some(CONTEXT.replace(inner)));
    f()
}

pub fn run_started() -> Option<std::time::Instant> {
    CONTEXT.with_borrow(|c| c.started)
}

pub fn within_run<T>(started: Option<std::time::Instant>, f: impl FnOnce() -> T) -> T {
    within(
        |c| {
            c.started = started;
            c.trials.get_or_insert_default();
        },
        f,
    )
}

/// When the trials of this run, `seconds` for all of them (0: no limit), end. The first call starts them.
pub fn trials_end(seconds: u64) -> Option<std::time::Instant> {
    let trials = CONTEXT.with_borrow(|c| c.trials.clone()).filter(|_| seconds > 0)?;
    let end = trials.get().unwrap_or_else(|| std::time::Instant::now() + std::time::Duration::from_secs(seconds));
    trials.set(Some(end));
    Some(end)
}

pub fn trials_over(seconds: u64) -> bool {
    trials_end(seconds).is_some_and(|end| std::time::Instant::now() >= end)
}

/// Stops `f` at `end`, and says whether that passed. The caller drops what was left.
pub fn until<T>(end: Option<std::time::Instant>, f: impl FnOnce() -> T) -> (T, bool) {
    let Some(end) = end else { return (f(), false) };
    within(
        |c| {
            let outer = c.cancel.take();
            let over = move || std::time::Instant::now() >= end || outer.as_ref().is_some_and(|c| c());
            c.cancel = Some(Rc::new(over));
        },
        || (f(), std::time::Instant::now() >= end),
    )
}

pub fn background<T>(f: impl FnOnce() -> T) -> Option<T> {
    within(
        |c| c.background = true,
        || {
            let out = f();
            (!preempted()).then_some(out)
        },
    )
}

/// Stops `f` at its next budget check once `cancelled`, and says whether it was. The caller drops what was left.
pub fn cancellable<T>(cancelled: Box<dyn Fn() -> bool>, f: impl FnOnce() -> T) -> (T, bool) {
    within(
        |c| c.cancel = Some(cancelled.into()),
        || {
            let out = f();
            (out, stale())
        },
    )
}

pub(crate) fn outlasting<T>(grace: std::time::Duration, f: impl FnOnce() -> T) -> T {
    let began = std::time::Instant::now();
    let later =
        |ends: Rc<dyn Fn() -> bool>| -> Rc<dyn Fn() -> bool> { Rc::new(move || began.elapsed() >= grace && ends()) };
    within(
        |c| {
            c.cancel = c.cancel.take().map(later);
            c.abandon = c.abandon.take().map(later);
        },
        f,
    )
}

pub fn leaving_trials<T>(f: impl FnOnce() -> T) -> T {
    within(|c| c.leave = true, f)
}

pub fn leaves_trials() -> bool {
    CONTEXT.with_borrow(|c| c.leave)
}

pub struct Abandoned;

/// A question nobody waits for. It unwinds rather than return a half answer, so no cache keeps one, and is not begun if
/// already stale.
pub fn abandonable<T>(cancelled: Box<dyn Fn() -> bool>, f: impl FnOnce() -> T) -> Option<T> {
    if cancelled() {
        return None;
    }
    let cancelled: Rc<dyn Fn() -> bool> = cancelled.into();
    let set = |c: &mut Context| (c.cancel, c.abandon) = (Some(cancelled.clone()), Some(cancelled));
    let pause: crate::util::progress::Pause = Box::new(abandon_if_stale);
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        within(set, || crate::util::progress::pausing(pause, f))
    }));
    match run {
        Ok(out) => Some(out),
        Err(payload) if payload.is::<Abandoned>() => None,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

pub fn in_time<T>(analysis: &Analysis, sym: Sym, f: impl FnOnce() -> T) -> Option<T> {
    if !crate::util::progress::timed() {
        return Some(f());
    }
    let outer = CONTEXT.with_borrow(|c| c.cancel.clone());
    let over = move || crate::util::progress::late() || outer.as_ref().is_some_and(|c| c());
    let found = abandonable(Box::new(over), f);
    if found.is_none() {
        leave(analysis, vec![sym]);
    }
    found
}

/// Names to probe while nobody waits for an answer, the first of them first.
pub fn leave(analysis: &Analysis, syms: Vec<Sym>) {
    let mut left = crate::util::lock(&analysis.sandboxes.left);
    left.retain(|s| !syms.contains(s));
    left.extend(syms.into_iter().rev());
}

pub fn carry_left(old: &Analysis, new: &Analysis) {
    let left = std::mem::take(&mut *crate::util::lock(&old.sandboxes.left));
    let names = left.into_iter().filter_map(|sym| new.interner.lookup(old.interner.name(sym)));
    crate::util::lock(&new.sandboxes.left).extend(names);
    let packages = std::mem::take(&mut *crate::util::lock(&old.sandboxes.packages));
    crate::util::lock(&new.sandboxes.packages).extend(packages);
    let alike = new.interner.alike(&old.interner) as u32;
    let mut before = std::mem::take(&mut *crate::util::lock(&old.sandboxes.before));
    let asked: Vec<Sym> = crate::util::lock(&old.probes).keys().map(|(sym, _)| *sym).collect();
    let said = asked.into_iter().filter_map(|sym| Some((sym, taken(old, sym).flatten()?)));
    before.extend(said.filter(|(_, found)| found.complete && !found.refused()));
    before.retain(|sym, _| sym.0 < alike && old.env.meaning(*sym) == new.env.meaning(*sym));
    *crate::util::lock(&new.sandboxes.before) = before;
}

/// What a call of `sym` read in a run before this one, where `sym` is still defined the same. The state it reads may
/// differ now (`\footnote` after an edit), so this serves an offer until the probe has answered, and no finding.
pub fn taken_before(analysis: &Analysis, sym: Sym) -> Option<Probed> {
    crate::util::lock(&analysis.sandboxes.before).get(&sym).cloned()
}

pub fn abandon_if_stale() {
    if CONTEXT.with_borrow(|c| c.abandon.clone()).is_some_and(|gone| gone()) {
        std::panic::resume_unwind(Box::new(Abandoned));
    }
}

pub fn apart<T>(f: impl FnOnce() -> T) -> T {
    within(|c| *c = Context::default(), f)
}

fn stale() -> bool {
    CONTEXT.with_borrow(|c| c.cancel.clone()).is_some_and(|c| c())
}

pub fn held_here() -> bool {
    CONTEXT.with_borrow(|c| c.background || c.cancel.is_some())
}

/// What a stopped run says must not be kept.
pub fn unwanted() -> bool {
    preempted() || stale()
}

const POLL_EVERY: u32 = 16;

pub(crate) fn run_cancelled() -> bool {
    let n = POLLS.get().wrapping_add(1);
    POLLS.set(n);
    let stale = n.is_multiple_of(POLL_EVERY) && stale();
    if stale {
        abandon_if_stale();
    }
    stale
}

pub fn stop_all() {
    STOPPING.store(true, Ordering::Relaxed);
}

pub(crate) fn preempted() -> bool {
    STOPPING.load(Ordering::Relaxed) || (CONTEXT.with_borrow(|c| c.background) && WANTED.load(Ordering::Relaxed))
}

pub fn whole(cfg: &Config) -> bool {
    !preempted() && !past_run_deadline(cfg) && !stale()
}

struct Spent {
    read: Cell<u64>,
    budget: u64,
    shared: bool,
}

impl Spent {
    fn within(cfg: &Config, share: u64) -> Self {
        let whole = Spent::of(cfg);
        if share < whole.budget { Spent { budget: share, shared: true, ..whole } } else { whole }
    }

    fn cap(&self) -> u64 {
        if self.shared { self.budget.saturating_sub(self.read.get()) } else { u64::MAX }
    }

    fn of(cfg: &Config) -> Self {
        Spent { read: Cell::new(0), budget: QUESTION_RUNS * cfg.limits.probe_steps, shared: false }
    }

    fn run(&self, run: impl FnOnce() -> Option<Watch>) -> Option<Watch> {
        crate::util::progress::pause();
        if self.read.get() >= self.budget || preempted() {
            return None;
        }
        let watch = run()?;
        crate::util::work::add("probe token", watch.steps);
        self.read.set(self.read.get() + watch.steps);
        Some(watch)
    }

    fn again(&self, steps: u64) -> bool {
        let left = self.read.get() < self.budget;
        self.read.set(self.read.get() + if left { steps } else { 0 });
        left
    }
}
const TAIL: usize = 10;
const ARG: &str = "{X}";
const MAX_ITEMS: usize = 12;
const MAX_BOUND: usize = 4096;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Probed {
    pub spec: ArgSpec,
    pub complete: bool,
    pub error: Option<String>,
    pub forms: Vec<ArgSpec>,
    pub body: bool,
    /// A trial was stopped while it still read, so what follows is not known.
    pub stopped: bool,
    /// Items a primitive reads straight from the call, which no braces may enclose (`\let`).
    pub bare: Vec<usize>,
}

impl Probed {
    /// An error before anything was read means what it read after is recovery (`\caption` outside a float).
    pub fn refused(&self) -> bool {
        self.error.is_some()
    }

    pub fn whole(self) -> Option<Vec<ArgType>> {
        (self.complete && !self.refused()).then_some(self.spec.items)
    }
}

#[derive(Clone, Debug)]
pub struct Bound {
    pub mac: Sym,
    pub call: usize,
    pub param: usize,
    pub positions: Vec<usize>,
    pub text: Option<String>,
    pub no_value: bool,
}

/// tex.web §§ 392, 398
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Literal,
    Until,
    Group,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Demand {
    pub at: usize,
    pub text: String,
    pub want: Want,
}

#[derive(Clone)]
pub struct Watch {
    pub(crate) file: FileId,
    pub(crate) sym: Sym,
    pub demand: Option<Demand>,
    /// What a scan begun in library code lacked at the end. Its text was given back, so it is a demand on what stands
    /// there only if the scan began with it: it may read an earlier argument again (`\includegraphics[a][b]`).
    pub lacked: Option<Demand>,
    /// An error came before it: a loop that missed its end looks for what no call has to give.
    pub(crate) lacked_astray: bool,
    peeked: crate::fixed::HashMap<Sym, usize>,
    ahead: bool,
    pub looked_for: Vec<(usize, char)>,
    pub scanned: Vec<(usize, String)>,
    pub delimited: Vec<usize>,
    pub errors: usize,
    pub reached: Option<usize>,
    pub boxed: bool,
    pub exhausted: bool,
    /// One past the last probe character a parameter text took (tex.web § 391).
    pub(crate) taken: usize,
    /// tex.web § 1151
    pub(crate) operand: Option<i32>,
    pub read: usize,
    pub early: bool,
    pub(crate) tested: bool,
    pub steps: u64,
    pub error: Option<String>,
    /// [`Watch::taken`] at that error.
    pub(crate) taken_then: usize,
    pub raised: Vec<(String, bool)>,
    pub switch: bool,
    raw: Vec<(Sym, usize, usize, Vec<Token>)>,
    calls: usize,
    pub bound: Vec<Bound>,
    /// Texts compared with one that holds [`VALUE`].
    pub(crate) compared_with: Vec<String>,
}

impl Watch {
    pub(crate) fn new(file: FileId, sym: Sym) -> Self {
        Watch {
            file,
            sym,
            demand: None,
            lacked: None,
            lacked_astray: false,
            peeked: Default::default(),
            ahead: false,
            looked_for: Vec::new(),
            scanned: Vec::new(),
            delimited: Vec::new(),
            errors: 0,
            reached: None,
            boxed: false,
            exhausted: false,
            taken: 0,
            operand: None,
            read: 0,
            early: false,
            tested: false,
            steps: 0,
            error: None,
            taken_then: 0,
            raised: Vec::new(),
            switch: false,
            raw: Vec::new(),
            calls: 0,
            bound: Vec::new(),
            compared_with: Vec::new(),
        }
    }

    pub(crate) fn compared_texts(&mut self, texts: [&[Token]; 2]) {
        if texts.iter().all(|t| t.len() < VALUE.len()) {
            return;
        }
        let plain = |t: &[Token]| -> Option<String> {
            t.iter().map(|t| if let crate::engine::tex::Tok::Chr(c, _) = t.tok { Some(c) } else { None }).collect()
        };
        let [Some(a), Some(b)] = texts.map(plain) else { return };
        let other = |held: &str, other: &str| {
            let (before, after) = held.split_once(VALUE)?;
            Some(other.strip_prefix(before)?.strip_suffix(after)?.to_string())
        };
        self.compared_with.extend(other(&a, &b).or_else(|| other(&b, &a)).filter(|v| !v.contains(VALUE)));
    }

    pub(crate) fn peek(&mut self, name: Sym, source: Token) {
        self.ahead |= source.span.file == self.file;
        match source.span.file == self.file {
            true => self.peeked.insert(name, source.span.col.saturating_sub(1) as usize),
            false => self.peeked.remove(&name),
        };
    }

    pub(crate) fn compared(&mut self, token: Token, other: &crate::engine::tex::Meaning) {
        use crate::engine::tex::{Catcode, Meaning, Tok};
        let at = match token.tok {
            Tok::Cs(sym) => self.peeked.get(&sym).copied(),
            Tok::Chr(..) if token.span.file == self.file => Some(token.span.col.saturating_sub(1) as usize),
            _ => None,
        };
        if let (Some(at), Meaning::Char(c, cat)) = (at, other)
            && !matches!(cat, Catcode::Begin | Catcode::End | Catcode::Space)
            && !self.looked_for.contains(&(at, *c))
        {
            self.looked_for.push((at, *c));
        }
    }

    pub(crate) fn bound(&mut self, mac: Sym, arguments: &[Vec<Token>], delimited: &[bool]) {
        self.calls += 1;
        let here = |t: &&Token| t.span.file == self.file;
        let last = arguments.iter().flatten().filter(here).map(|t| t.span.col as usize).max();
        self.taken = self.taken.max(last.unwrap_or(0));
        for (param, argument) in arguments.iter().enumerate() {
            if delimited.get(param).copied().unwrap_or(false) {
                self.delimited.extend(
                    argument.iter().filter(|t| t.span.file == self.file).map(|t| t.span.col.saturating_sub(1) as usize),
                );
            }
            if self.raw.len() < MAX_BOUND {
                self.raw.push((mac, self.calls, param, argument.clone()));
            }
        }
    }

    pub(crate) fn render(&mut self, text: impl Fn(&[Token]) -> Option<String>, no_value: impl Fn(&[Token]) -> bool) {
        let file = self.file;
        self.bound = std::mem::take(&mut self.raw)
            .into_iter()
            .map(|(mac, call, param, toks)| {
                let positions: Vec<usize> = toks
                    .iter()
                    .filter(|t| t.span.file == file)
                    .map(|t| t.span.col.saturating_sub(1) as usize)
                    .collect();
                let text = match positions[..] {
                    [_] if toks.len() > 1 => {
                        let at = toks.iter().position(|t| t.span.file == file).expect("one of the file");
                        text(&toks[..at]).zip(text(&toks[at + 1..])).map(|(before, after)| format!("{before}\0{after}"))
                    }
                    [] => text(&toks),
                    _ => Some(String::new()),
                };
                let no_value = no_value(&toks);
                Bound { mac, call, param, positions, text, no_value }
            })
            .collect();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum State {
    End,
    Inside,
    Within(Sym),
    Preamble,
    Start,
}

impl State {
    pub(super) fn starts(self) -> usize {
        match self {
            State::End | State::Inside | State::Within(_) => 0,
            State::Preamble => 1,
            State::Start => 2,
        }
    }

    pub(crate) fn bindings(
        self,
        analysis: &Analysis,
    ) -> Option<(&crate::engine::env::Env, &crate::engine::tex::CatcodeTable)> {
        match (self.starts(), &analysis.preamble, &analysis.kernel) {
            (0, ..) => Some((&analysis.env, &analysis.catcodes)),
            (1, Some(state), _) => Some((&state.0, &state.1)),
            (_, Some(state), Some(kernel)) => Some((&**kernel, &state.1)),
            _ => None,
        }
    }
}

fn known(analysis: &Analysis, sym: Sym, at: State) -> Option<Option<Probed>> {
    // A document's own name does not exist before its definition, nor an environment's own name (TikZ's `\node`) after
    // it.
    let env = match at {
        State::Preamble => analysis.preamble.as_ref().map(|state| &state.0),
        State::Start => analysis.kernel.as_deref(),
        State::End => Some(&*analysis.env),
        State::Inside | State::Within(_) => None,
    };
    if env.is_some_and(|env| !env.defined_unread(sym)) {
        return Some(None);
    }
    if let Some(kept) = crate::util::lock(&analysis.probes).get(&(sym, at)) {
        return Some(kept.found.clone());
    }
    let (Said::Takes(found, _), kept) = recalled(analysis, Ask::Takes, sym, at)? else { return None };
    crate::util::lock(&analysis.probes).insert((sym, at), kept.of(found.clone()));
    Some(found)
}

fn recalled(analysis: &Analysis, ask: Ask, sym: Sym, at: State) -> Option<(Said, Kept<()>)> {
    if at == State::Inside {
        return None;
    }
    let found = super::answers::find(analysis, ask, sym, at)?;
    let reads = Reads {
        syms: found.syms.iter().map(|s| s.0).collect(),
        kinds: found.kinds.iter().map(|s| s.0).collect(),
        made: found.made.into_iter().collect(),
        asked_installation: found.asked_installation,
    };
    let steps = if let Said::Takes(_, steps) = found.said { steps } else { 0 };
    Some((found.said, Kept { found: (), reads: Some(reads), files: found.files, steps }))
}

fn keep<T>(base: &Base, ask: Ask, (sym, at): (Sym, State), said: Said, kept: &Kept<T>) {
    if let Some(reads) = kept.reads.as_ref().filter(|_| whole(base.cfg)) {
        let syms = reads.syms.iter().map(|s| Sym(*s)).collect();
        let made = reads.made.iter().cloned().collect();
        let kinds = reads.kinds.difference(&reads.syms).map(|s| Sym(*s)).collect();
        let found = super::answers::Found {
            said,
            syms,
            kinds,
            made,
            files: kept.files.clone(),
            asked_installation: reads.asked_installation,
        };
        super::answers::add(base.analysis, ask, (sym, at), found);
    }
}

pub fn probe(analysis: &Analysis, sym: Sym, at: State) -> Option<Probed> {
    known(analysis, sym, at).unwrap_or_else(|| probe_on(analysis, sym, &Base::of(analysis, at)))
}

fn probe_on(analysis: &Analysis, sym: Sym, base: &Base) -> Option<Probed> {
    probe_within(analysis, sym, base, u64::MAX).and_then(|kept| kept.found)
}

/// `None` if the calls read `share` tokens or more. A known answer counts its old cost, so that knowing it changes
/// nothing.
fn probe_within(analysis: &Analysis, sym: Sym, base: &Base, share: u64) -> Option<Found> {
    let fits = |kept: &Found| kept.steps < share;
    if let Some(found) = known(analysis, sym, base.at) {
        let kept = crate::util::lock(&analysis.probes).get(&(sym, base.at)).cloned();
        return Some(kept.unwrap_or(Kept { found, reads: None, files: Vec::new(), steps: 0 })).filter(fits);
    }
    // a short trial ends before it ever looks at the clock
    if past_run_deadline(&analysis.settings) {
        return None;
    }
    let spent = Spent::within(base.cfg, share);
    let prober = Prober { spent, ..Prober::new(*base, sym) };
    let kept = crate::util::progress::because("its arguments", || prober.answer());
    if !fits(&kept) {
        return None;
    }
    remember(&analysis.probes, base.cfg, (sym, base.at), kept.clone());
    keep(base, Ask::Takes, (sym, base.at), Said::Takes(kept.found.clone(), kept.steps), &kept);
    Some(kept)
}

/// One sandbox per state, made on first use, since making one costs as much as many calls. Each call runs on a copy.
#[derive(Default)]
pub struct Sandboxes {
    pub(crate) asks: super::answers::Asks,
    pub count: std::sync::Mutex<u32>,
    pub left: std::sync::Mutex<Vec<Sym>>,
    /// Packages whose options are still to be tried while nobody waits.
    pub packages: std::sync::Mutex<Vec<String>>,
    before: std::sync::Mutex<crate::fixed::HashMap<Sym, Probed>>,
    bare: BareCalls,
    cfg: std::sync::OnceLock<&'static Config>,
    math: std::sync::Mutex<crate::fixed::HashMap<Sym, Kept<Option<bool>>>>,
    values: std::sync::Mutex<crate::fixed::HashMap<String, Values>>,
    bodies: [std::sync::OnceLock<Option<Body>>; 3],
    made: [std::sync::OnceLock<Made>; 3],
}

type Made = (Option<Box<Machine<'static>>>, Vec<Read>);

type Body = (Box<Machine<'static>>, Reads, Vec<Read>);

type BareCalls = std::sync::Mutex<crate::fixed::HashMap<(Sym, Option<Sym>), Kept<(Option<String>, u64)>>>;

impl Clone for Sandboxes {
    fn clone(&self) -> Self {
        Self::default()
    }
}

#[derive(Clone, Copy)]
struct Base<'b> {
    cfg: &'static Config,
    analysis: &'b Analysis,
    at: State,
}

impl<'b> Base<'b> {
    fn of(analysis: &'b Analysis, at: State) -> Self {
        let cfg = analysis.sandboxes.cfg.get_or_init(|| settled(&analysis.settings));
        Base { cfg, analysis, at }
    }

    fn copy(&self) -> Option<Machine<'static>> {
        let made = &self.analysis.sandboxes.made[self.at.starts()];
        made.get().into_iter().for_each(|(_, reads)| crate::project::overlay::logged_again(reads));
        let make = || logged(|| Machine::sandbox(self.cfg, self.analysis, self.at).map(Box::new));
        Some(crate::util::progress::built(made, make).0.as_ref()?.beside())
    }

    /// A copy to try `sym` on. Inside an environment it starts in the document's body, where `sym` means the same there:
    /// after `\end{document}` the end hooks have changed how LaTeX writes, and calls break that work in the body.
    fn trial(&self, sym: Sym) -> Option<Machine<'static>> {
        if matches!(self.at, State::Within(_)) && self.analysis.preamble.is_some() {
            let start = Base { at: State::Preamble, ..*self };
            let body = &self.analysis.sandboxes.bodies[2];
            if let Some((body, _, files)) = crate::util::progress::built(body, || start.body("")).as_ref()
                && body.env.meaning(sym) == self.analysis.env.meaning(sym)
            {
                crate::project::overlay::logged_again(files);
                return Some(body.beside());
            }
        }
        self.copy()
    }

    fn body(&self, text: &str) -> Option<Body> {
        let mut machine = self.copy()?;
        let ((), files) = logged(|| {
            machine.note_reads();
            machine.enter_document();
            if !text.is_empty() {
                machine.run_line_budget(text, self.cfg.limits.probe_steps);
            }
        });
        let mut reads = Reads::default();
        reads.add(self.analysis, &machine);
        Some((Box::new(machine), reads, files))
    }

    fn inside(&self, math: bool) -> Option<&'b Body> {
        let text = if math { "x$" } else { "x" };
        crate::util::progress::built(&self.analysis.sandboxes.bodies[usize::from(math)], || self.body(text)).as_ref()
    }
}

/// Equal configs are interned, so that an edit's run takes no more memory.
fn settled(base: &Config) -> &'static Config {
    static KEPT: std::sync::Mutex<std::collections::BTreeMap<String, &'static Config>> =
        std::sync::Mutex::new(std::collections::BTreeMap::new());
    let text = |c: &Config| format!("{:?} {}", c.source, serde_json::to_string(c).unwrap_or_default());
    let key = text(base) + &base.user.as_deref().map(text).unwrap_or_default();
    crate::util::lock(&KEPT).entry(key).or_insert_with(|| Box::leak(Box::new(sandbox_config(base))))
}

/// The names a probe read. Its answer holds in a later run that binds them alike.
#[derive(Clone, Debug, Default)]
pub struct Reads {
    syms: crate::fixed::HashSet<u32>,
    kinds: crate::fixed::HashSet<u32>,
    made: std::collections::BTreeSet<String>,
    asked_installation: bool,
}

impl Reads {
    fn add(&mut self, analysis: &Analysis, machine: &Machine) {
        self.asked_installation |= machine.asked_installation();
        let known = analysis.interner.len();
        for (of, used) in [&mut self.syms, &mut self.kinds].into_iter().zip(machine.env.used()) {
            for i in used {
                if i < known {
                    of.insert(i as u32);
                } else if i < machine.out.interner.len() {
                    self.made.insert(machine.out.interner.name(Sym(i as u32)).to_string());
                }
            }
        }
    }

    fn join(&mut self, other: &Reads) {
        self.asked_installation |= other.asked_installation;
        self.syms.extend(&other.syms);
        self.kinds.extend(&other.kinds);
        self.made.extend(other.made.iter().cloned());
    }
}

#[derive(Clone, Debug)]
pub struct Kept<T> {
    pub found: T,
    reads: Option<Reads>,
    files: Vec<Read>,
    steps: u64,
}

impl Kept<()> {
    fn of<T>(self, found: T) -> Kept<T> {
        Kept { found, reads: self.reads, files: self.files, steps: self.steps }
    }
}

pub type Found = Kept<Option<Probed>>;

pub fn carry_ends(old: &Analysis, new: &Analysis) {
    if old.document_depth != new.document_depth {
        return;
    }
    // A command name being typed is another name with each key: what stands on the names before it stays
    let alike = new.interner.alike(&old.interner) as u32;
    let Some(standing) = Standing::between(old, new) else { return };
    let bindings = [State::End, State::Preamble, State::Start].map(|at| {
        let ((was, codes), (is, now)) = (at.bindings(old)?, at.bindings(new)?);
        let differs = || is.bound_otherwise(was, alike).into_iter().collect::<crate::fixed::HashSet<u32>>();
        (codes == now).then(|| {
            let differs = differs();
            let by_kind = |s: &&u32| is.kind(**s).is_none_or(|k| was.kind(**s) != Some(k));
            let kinds = differs.iter().filter(by_kind).copied().collect::<crate::fixed::HashSet<u32>>();
            (differs, kinds, is)
        })
    });
    let rebound = std::cell::RefCell::new(std::collections::BTreeSet::new());
    standing.hand(old, new, |at, reads| {
        let Some((differs, kinds, env)) = bindings[at.starts()].as_ref().filter(|_| at != State::Inside) else {
            return false;
        };
        let undefined = |name: &String| new.interner.lookup(name).is_none_or(|s| env.peek(s.0).is_none());
        let shared = |r: &Reads| r.syms.iter().chain(&r.kinds).all(|s| *s < alike);
        let same = |r: &Reads| shared(r) && differs.is_disjoint(&r.syms) && kinds.is_disjoint(&r.kinds);
        let stands = reads.is_some_and(|r| same(r) && r.made.iter().all(undefined));
        if let Some(reads) = reads.filter(|_| !stands && new.settings.verbose >= 2) {
            rebound.borrow_mut().extend(
                reads
                    .syms
                    .intersection(differs)
                    .filter(|s| **s < alike)
                    .map(|s| new.interner.name(Sym(*s)).to_string()),
            );
        }
        stands
    });
    const SHOWN: usize = 12;
    let rebound: Vec<String> = rebound.into_inner().into_iter().take(SHOWN).collect();
    if !rebound.is_empty() {
        crate::util::progress::note!("satex: probes made anew, as the edit bound otherwise: {}", rebound.join(" "));
    }
}

/// Answers carry over only with the same settings and trees, and where their files are unchanged.
pub struct Standing(std::cell::RefCell<crate::fixed::HashMap<(std::path::PathBuf, Asked, u64), bool>>);

impl Standing {
    pub fn between(old: &Analysis, new: &Analysis) -> Option<Standing> {
        let any = !crate::util::lock(&old.probes).is_empty() || !crate::util::lock(&old.faults).is_empty();
        let same = || {
            old.distribution.installation == new.distribution.installation
                && old.settings.analysis_key() == new.settings.analysis_key()
        };
        (any && same()).then(|| Standing(Default::default()))
    }

    pub fn holds<T>(&self, kept: &Kept<T>) -> bool {
        let mut known = self.0.borrow_mut();
        kept.files.iter().all(|r| *known.entry((r.path.clone(), r.asked, r.print)).or_insert_with(|| r.holds()))
    }

    fn hand(&self, old: &Analysis, new: &Analysis, bound: impl Fn(State, Option<&Reads>) -> bool) {
        self.pass(&old.probes, &new.probes, |(_, at), reads| bound(*at, reads));
        self.pass(&old.faults, &new.faults, |_, reads| bound(State::End, reads));
        self.pass(&old.sandboxes.math, &new.sandboxes.math, |_, reads| bound(State::End, reads));
        self.pass(&old.sandboxes.bare, &new.sandboxes.bare, |_, reads| bound(State::End, reads));
    }

    fn pass<K: std::hash::Hash + Eq + Copy, T: Clone, S: std::hash::BuildHasher>(
        &self,
        old: &std::sync::Mutex<std::collections::HashMap<K, Kept<T>, S>>,
        new: &std::sync::Mutex<std::collections::HashMap<K, Kept<T>, S>>,
        bound: impl Fn(&K, Option<&Reads>) -> bool,
    ) {
        let (from, mut to) = (crate::util::lock(old), crate::util::lock(new));
        for (key, kept) in from.iter().filter(|(key, k)| bound(key, k.reads.as_ref()) && self.holds(k)) {
            to.entry(*key).or_insert_with(|| kept.clone());
        }
    }
}

pub(crate) fn carry_all(old: &Analysis, new: &Analysis) {
    if let Some(standing) = Standing::between(old, new) {
        standing.hand(old, new, |_, _| true);
    }
}

fn remember<K: std::hash::Hash + Eq, V, S: std::hash::BuildHasher>(
    cache: &std::sync::Mutex<std::collections::HashMap<K, V, S>>,
    cfg: &Config,
    key: K,
    found: V,
) {
    if whole(cfg) {
        crate::util::lock(cache).insert(key, found);
    }
}

pub const EARLIER: [State; 2] = [State::Preamble, State::Start];

pub(crate) fn earlier(ask: impl FnMut(State) -> Option<Probed>) -> Option<Probed> {
    let read = EARLIER.into_iter().filter_map(ask).filter(|p| p.complete && !p.refused());
    read.reduce(|a, b| if b.spec.items.len() > a.spec.items.len() { b } else { a })
}

/// What a call of `sym` reads. A command that errs before reading is asked at an earlier state ([`EARLIER`]), else
/// (`\caption` outside a float) inside environments sharing its code.
pub fn takes(analysis: &Analysis, sym: Sym) -> Option<Probed> {
    takes_where(analysis, sym, |_| true)
}

/// [`takes`] of the meaning `sym` has: an earlier state that binds it otherwise says nothing of this one.
pub fn takes_meant(analysis: &Analysis, sym: Sym) -> Option<Probed> {
    let meaning = analysis.env.meaning(sym);
    takes_where(analysis, sym, |at| at.bindings(analysis).is_some_and(|(env, _)| env.meaning(sym) == meaning))
}

fn takes_where(analysis: &Analysis, sym: Sym, asked: impl Fn(State) -> bool) -> Option<Probed> {
    let bare = probe(analysis, sym, State::End);
    let refused = bare.as_ref().is_some_and(Probed::refused);
    let stopped = bare.as_ref().is_some_and(|p| p.stopped && !p.complete);
    if !refused && !stopped {
        return bare;
    }
    if refused && let Some(before) = earlier(|at| asked(at).then(|| probe(analysis, sym, at)).flatten()) {
        return Some(before);
    }
    // Only now: [`takes_meant`] gets here where an earlier state answers [`takes`].
    if let Some(found) = known(analysis, sym, State::Inside) {
        return found;
    }
    let base = Base::of(analysis, State::Inside);
    let inside = |env| {
        let at = State::Within(env);
        let found = probe_on(analysis, sym, &Base { at, ..base }).filter(|p| p.complete && !p.refused());
        let files = crate::util::lock(&analysis.probes).get(&(sym, at)).map(|kept| kept.files.clone());
        crate::project::overlay::logged_again(&files.unwrap_or_default());
        found
    };
    // a call stopped after `\end{document}` may end in the body, which then says more, never less
    if !refused {
        let read = bare.as_ref().map_or(&[][..], |p| &p.spec.items);
        let kind = std::mem::discriminant::<ArgType>;
        let holds = |found: &Probed| {
            let mut more = found.spec.items.iter();
            read.iter().all(|item| more.any(|m| kind(m) == kind(item)))
        };
        let found = analysis.interner.lookup("document").and_then(inside).filter(holds);
        if found.is_some() {
            let kept = Kept { found: found.clone(), reads: None, files: Vec::new(), steps: 0 };
            remember(&analysis.probes, base.cfg, (sym, State::Inside), kept);
        }
        return found.or(bare);
    }
    let tried = || called_in(analysis, sym).into_iter().chain(rare_environments(analysis, sym));
    // An environment where the call raises the same error does not help, so one run rules it out before a whole trial.
    let refusal = bare.as_ref().and_then(|b| b.error.clone());
    let spent = Spent::of(base.cfg);
    let refuses = |env: &Sym| {
        let raised = probe_bare_error(&base, sym, Some(*env), &spent);
        raised.is_some() && raised.as_deref().and_then(|e| e.lines().next()).map(str::trim) == refusal.as_deref()
    };
    let callable = || tried().filter(|env| !refuses(env));
    let (found, files) = logged(|| callable().take(analysis.settings.limits.probe_contexts).find_map(inside));
    let found = found.or(bare);
    remember(
        &analysis.probes,
        base.cfg,
        (sym, State::Inside),
        Kept { found: found.clone(), reads: None, files, steps: 0 },
    );
    found
}

/// An even part of the rule's `limits.rule_steps`, so that an answer depends on nothing asked before.
fn shares(cfg: &Config, n: usize) -> u64 {
    cfg.limits.rule_steps / n.max(1) as u64
}

const SHARED: &str = "limits.rule_steps, shared by all such commands, stopped its trial calls";

const TOLD_DEPTH: u8 = 8;
const TOLD_TOKENS: u32 = 4096;

/// How many arguments the definition shows: its parameter text plus what the last command of its body still lacks.
/// `None` where only a call can tell. An expl3 library function's name says it (interface3, "Naming conventions").
pub fn told(analysis: &Analysis, sym: Sym) -> Option<u8> {
    told_to(analysis, sym, TOLD_DEPTH, &Cell::new(TOLD_TOKENS))
}

fn told_to(analysis: &Analysis, sym: Sym, depth: u8, left: &Cell<u32>) -> Option<u8> {
    let depth = depth.checked_sub(1)?;
    let meaning = analysis.env.meaning(sym);
    let mac = meaning.as_macro()?;
    let types = analysis.interner.name(sym).rsplit_once(':').map_or("", |(_, types)| types);
    Some(mac.undelimited()? + lacks(analysis, &mac.replacement_text, types, depth, left)?)
}

fn lacks(analysis: &Analysis, text: &[Token], types: &str, depth: u8, left: &Cell<u32>) -> Option<u8> {
    use crate::engine::tex::{Catcode, Meaning, Tok, expl3_arity};
    let own =
        |sym| analysis.defs_of(sym).last().is_some_and(|&i| analysis.project_file(analysis.facts.defs[i].span.file));
    let named = |sym| expl3_arity(analysis.interner.name(sym));
    let reads = |sym: Sym| match (named(sym), analysis.env.meaning(sym)) {
        (_, Meaning::Char(_, Catcode::Letter | Catcode::Other | Catcode::Space)) => Some(0),
        (_, Meaning::Undefined | Meaning::Unknown) => None,
        (Some(_), _) if analysis.interner.name(sym).rsplit(':').next()?.contains('c') => None,
        (Some(n), _) if !own(sym) => Some(n),
        (_, Meaning::Macro(_)) => told_to(analysis, sym, depth, left),
        _ => None,
    };
    let single = |n: u8| types.as_bytes().get(usize::from(n).wrapping_sub(1)) == Some(&b'N');
    let (mut lacking, mut at, mut loose) = (0u8, 0, false);
    while let Some(token) = text.get(at) {
        at += 1;
        left.set(left.get().checked_sub(1)?);
        let reads = match token.tok {
            Tok::Chr(_, Catcode::Space) => continue,
            Tok::Chr(_, Catcode::Begin) => {
                let from = at;
                let mut open = 1;
                while open > 0 {
                    open += match text.get(at)?.tok {
                        Tok::Chr(_, Catcode::Begin) => 1,
                        Tok::Chr(_, Catcode::End) => -1,
                        _ => 0,
                    };
                    at += 1;
                }
                lacks(analysis, &text[from..at - 1], types, depth.checked_sub(1)?, left).filter(|&n| n == 0)
            }
            Tok::Param(n) => {
                loose |= lacking > 0 && !single(n);
                Some(0)
            }
            Tok::Chr(_, Catcode::Letter | Catcode::Other) => Some(0),
            Tok::Cs(sym) if lacking > 0 && named(sym).is_none() => match analysis.env.meaning(sym) {
                Meaning::Macro(mac) => mac.undelimited().filter(|&n| n == 0),
                Meaning::Primitive(_) | Meaning::Unknown => None,
                _ => Some(0),
            },
            Tok::Cs(sym) if lacking > 0 => reads(sym).filter(|&n| n == 0),
            Tok::Cs(sym) => reads(sym),
            _ => None,
        }?;
        lacking = if lacking > 0 { lacking - 1 } else { reads };
    }
    (lacking == 0 || !loose).then_some(lacking)
}

thread_local! {
    static SHOWN: std::cell::RefCell<Option<crate::fixed::HashSet<Sym>>> = const { std::cell::RefCell::new(None) };
}

/// While `f` answers, only trials of `syms` count, so the answer does not depend on earlier commands.
pub fn showing<T>(syms: impl IntoIterator<Item = Sym>, f: impl FnOnce() -> T) -> T {
    struct Back(Option<crate::fixed::HashSet<Sym>>);
    impl Drop for Back {
        fn drop(&mut self) {
            SHOWN.set(self.0.take());
        }
    }
    let _back = Back(SHOWN.replace(Some(syms.into_iter().collect())));
    f()
}

pub fn show(sym: Sym) {
    SHOWN.with_borrow_mut(|shown| _ = shown.as_mut().map(|all| all.insert(sym)));
}

fn shown(sym: Sym) -> bool {
    SHOWN.with_borrow(|shown| shown.as_ref().is_none_or(|all| all.contains(&sym)))
}

/// No run: `None` means not known yet, never "takes nothing".
pub fn taken(analysis: &Analysis, sym: Sym) -> Option<Option<Probed>> {
    if !shown(sym) {
        return None;
    }
    let inside = || known(analysis, sym, State::Inside);
    let bare = known(analysis, sym, State::End)?;
    if !bare.as_ref().is_some_and(Probed::refused) {
        return inside().or(Some(bare));
    }
    let before: Vec<_> = EARLIER.into_iter().map(|at| known(analysis, sym, at)).collect::<Option<_>>()?;
    earlier(|at| before[EARLIER.iter().position(|e| *e == at)?].clone()).map(Some).or_else(inside)
}

pub fn work_out(analysis: &Analysis, syms: impl IntoIterator<Item = Sym>) {
    for sym in syms {
        if taken(analysis, sym).is_none() {
            takes(analysis, sym);
        }
        crate::util::progress::pause();
    }
}

pub fn begun(analysis: &Analysis, sym: Sym) -> Option<Probed> {
    let called = probe(analysis, sym, State::End);
    match called.as_ref().is_some_and(|p| p.refused() && !p.body) {
        true => takes(analysis, sym),
        false => called,
    }
}

pub fn begun_known(analysis: &Analysis, sym: Sym) -> Option<Option<Probed>> {
    match known(analysis, sym, State::End)? {
        Some(p) if p.refused() && !p.body => taken(analysis, sym),
        called => Some(called),
    }
}

fn called_in(analysis: &Analysis, sym: Sym) -> Vec<Sym> {
    use crate::engine::builtins::OccKind;
    let key = |s: crate::engine::tex::Span| (s.line, s.col);
    let mut out: Vec<Sym> = Vec::new();
    for call in analysis.facts.expansions.iter().filter(|e| e.name == sym && e.package.is_none()) {
        let mut open: Vec<&str> = Vec::new();
        for o in
            analysis.facts.occurrences.iter().filter(|o| o.span.file == call.span.file && key(o.span) < key(call.span))
        {
            match o.kind {
                OccKind::BeginEnvironment => open.push(&o.key),
                OccKind::EndEnvironment => _ = open.pop(),
                _ => {}
            }
        }
        let env = open.iter().rev().find(|e| **e != "document").and_then(|e| analysis.interner.lookup(e));
        if let Some(env) = env.filter(|e| !out.contains(e)) {
            out.push(env);
        }
    }
    out
}

fn rare_environments(analysis: &Analysis, sym: Sym) -> Vec<Sym> {
    let named = |reach: &crate::fixed::HashSet<Sym>| -> Vec<Sym> {
        (reach.iter())
            .filter_map(|&m| analysis.env.meaning(m).as_macro().cloned())
            .flat_map(|m| m.replacement_text.iter().filter_map(|t| t.cs()).collect::<Vec<_>>())
            .collect()
    };
    let mut reach = closure(analysis, sym);
    reach.extend(named(&reach));
    let mut defines: crate::fixed::HashMap<Sym, Vec<Sym>> = crate::fixed::HashMap::default();
    for def in &analysis.facts.defs {
        if let Some(via) = def.via.filter(|_| reach.contains(&def.name)) {
            defines.entry(via).or_default().push(def.name);
        }
    }
    let envs: Vec<(Sym, crate::fixed::HashSet<Sym>)> = (all_environments(analysis).into_iter())
        .filter(|&env| env != sym)
        .map(|env| {
            let mut c = closure(analysis, env);
            let made: Vec<Sym> = c.iter().filter_map(|m| defines.get(m)).flatten().copied().collect();
            c.extend(made);
            c.extend(named(&c));
            (env, c.intersection(&reach).copied().collect())
        })
        .collect();
    let mut reached: crate::fixed::HashMap<Sym, u64> = crate::fixed::HashMap::default();
    for n in envs.iter().flat_map(|(_, c)| c) {
        *reached.entry(*n).or_default() += 1;
    }
    by_shared(analysis, envs.iter().map(|(env, c)| (c.iter().map(|n| 1_000_000 / reached[n]).sum::<u64>(), *env)))
}

fn by_shared<T: Ord + Default + Copy>(analysis: &Analysis, shared: impl Iterator<Item = (T, Sym)>) -> Vec<Sym> {
    let mut ranked: Vec<(T, Sym)> = shared.filter(|&(shared, _)| shared > T::default()).collect();
    ranked.sort_by_key(|&(shared, env)| (std::cmp::Reverse(shared), analysis.interner.name(env).to_string()));
    ranked.into_iter().map(|(_, env)| env).collect()
}

/// For a command never called: one probe call with a marker per argument shows what the code did with each, such as
/// `\ref{m}` reading label `m` or `\usetikzlibrary{m}` looking for a file.
pub fn argument_roles(analysis: &Analysis, sym: Sym) -> Vec<crate::analysis::roles::Role> {
    use crate::analysis::roles::{KeyKind, RoleKind, Ty};
    use crate::engine::builtins::LoadKind;
    let name = analysis.interner.name(sym).to_string();
    if let Some(found) = crate::util::lock(&analysis.probed_roles).get(&name).cloned() {
        return found;
    }
    let base = Base::of(analysis, State::End);
    let markers: Vec<String> = (0..TAIL).map(|i| format!("satexprobe{}", char::from(b'a' + i as u8))).collect();
    let text: String = markers.iter().map(|m| format!("{{{m}}}")).collect();
    let mut found = Vec::new();
    if let Some(mut machine) = base.copy() {
        machine.run_probe(sym, &text);
        crate::analysis::observe::relate(&mut machine);
        let facts = &machine.out.facts;
        let keys = (facts.occurrences.iter().map(|o| (o.key.as_str(), RoleKind::Occ(o.kind))))
            .chain(facts.loads.iter().map(|l| (l.name.as_str(), RoleKind::Load(l.kind))))
            .chain(facts.absent.iter().map(|a| (a.as_str(), RoleKind::Load(LoadKind::Conditional))))
            .chain(facts.color_uses.iter().map(|u| (u.name.as_str(), RoleKind::Type(Ty::Key(KeyKind::Color)))))
            .chain(facts.colors.iter().map(|c| (c.name.as_str(), RoleKind::Type(Ty::Key(KeyKind::Color)))));
        for (key, kind) in keys {
            let Some((arg, marker)) = markers.iter().enumerate().find(|(_, m)| key.contains(m.as_str())) else {
                continue;
            };
            let (prefix, suffix) = key.split_once(marker.as_str()).expect("holds the marker");
            let role =
                crate::analysis::roles::Role { arg, kind, prefix: prefix.to_string(), suffix: suffix.to_string() };
            if !found.contains(&role) {
                found.push(role);
            }
        }
    }
    remember(&analysis.probed_roles, base.cfg, name, found.clone());
    found
}

/// Whether a probe call with a marker forms a key store's name of it ([`key_stored`]). Keys are offered only on that
/// evidence. True where there is no macro to call (`\fill`).
pub fn reads_keys(analysis: &Analysis, sym: Sym, groups: &str, open: char, behind: &str) -> bool {
    analysis.env.meaning(sym).as_macro().is_none() || !set_stores(analysis, sym, groups, open, behind).is_empty()
}

/// The key stores (`KV@⟨family⟩@`, `pgfk@⟨path⟩/`) that `sym` looks a key of its argument up in: the argument opened
/// by `open` behind `groups`. `behind` holds the arguments after it: `\gls` reads its keys only for an entry there is.
pub fn set_stores(analysis: &Analysis, sym: Sym, groups: &str, open: char, behind: &str) -> Vec<String> {
    stores_at(analysis, sym, groups, open, behind, State::End)
}

/// [`set_stores`] for a call in the preamble, where the body no longer lets it run.
pub fn preamble_stores(analysis: &Analysis, sym: Sym, groups: &str, open: char) -> Vec<String> {
    stores_at(analysis, sym, groups, open, "", State::Preamble)
}

fn stores_at(analysis: &Analysis, sym: Sym, groups: &str, open: char, behind: &str, state: State) -> Vec<String> {
    use crate::analysis::roles::{KeyKind, Role, RoleKind, Ty};
    const MARKER: &str = "satexprobekey";
    let env = state.bindings(analysis).map(|(env, _)| env);
    if env.is_none_or(|env| env.meaning(sym).as_macro().is_none()) {
        return Vec::new();
    }
    let close = if open == '[' { ']' } else { '}' };
    let text = format!("{groups}{open}{MARKER}{close}{behind}{}", "{x}".repeat(TAIL));
    let name = format!("{}{text}{}", analysis.interner.name(sym), state.starts());
    let stores = |found: &[Role]| found.iter().map(|r| r.prefix.clone()).collect();
    if let Some(found) = crate::util::lock(&analysis.probed_roles).get(&name) {
        return stores(found);
    }
    let base = Base::of(analysis, state);
    let Some(mut machine) = base.copy() else { return Vec::new() };
    let watch = machine.run_probe(sym, &text);
    let names = &machine.out.interner;
    let kind = RoleKind::Type(Ty::Key(KeyKind::Option));
    let mut found: Vec<Role> = Vec::new();
    for i in analysis.interner.len() as u32..names.len() as u32 {
        let Some((prefix, suffix)) = names.name(Sym(i)).split_once(MARKER) else { continue };
        let role = Role { arg: 0, kind, prefix: prefix.to_string(), suffix: suffix.to_string() };
        if !found.iter().any(|r| r.prefix == role.prefix) && key_stored(analysis, prefix) {
            found.push(role);
        }
    }
    let out = stores(&found);
    if !(found.is_empty() && watch.exhausted) {
        remember(&analysis.probed_roles, base.cfg, name, found);
    }
    out
}

/// The value a trial hands a key's code.
const VALUE: &str = "satexprobevalue";
const MAX_VALUES: usize = 512;

/// The values a key's code accepts.
#[derive(Clone, Debug, Default)]
pub struct Values {
    pub accepted: std::collections::BTreeSet<String>,
    /// The code refuses an invented value with a message of its own, and every value it tests was tried.
    pub complete: bool,
}

/// What `sym`, called on `before`⟨value⟩`after`, accepts. A trial with an invented value shows the names its code forms
/// from it and the texts it compares it with. Each defined name of that form, and each such text, is then tried itself:
/// a value is accepted if its call raises no error and none of the messages the invented one raised. So is each of
/// `given`, for code that reads a value by its characters. One of `named`, words of the code, may be no value at all, so
/// the code must also treat it unlike an invented one as long. `early` is a macro and what it was while the package
/// loaded.
pub fn accepted_values(
    analysis: &Analysis,
    sym: Sym,
    (before, after): (&str, &str),
    given: &[String],
    named: &std::collections::BTreeSet<String>,
    early: Option<(Sym, &Rc<crate::engine::tex::MacroDef>)>,
) -> Values {
    let asked = format!("{}\0{before}\0{after}\0{}", sym.0, early.is_some());
    if let Some(found) = crate::util::lock(&analysis.sandboxes.values).get(&asked) {
        return found.clone();
    }
    let state = if analysis.preamble.is_some() { State::Preamble } else { State::End };
    let base = Base::of(analysis, state);
    // What goes to the log alone (stream -1) informs and refuses nothing.
    let call = |value: &str| {
        let mut machine = base.copy()?;
        if let Some((code, mac)) = early {
            let meaning = crate::engine::tex::Meaning::Macro(mac.clone());
            let binding = crate::engine::env::Binding { global: true, ..crate::engine::env::Binding::builtin(meaning) };
            machine.env.set(code, binding, true);
        }
        let watch = machine.run_probe(sym, &format!("{before}{value}{after}"));
        let said: Vec<String> = (machine.out.facts.occurrences.iter())
            .filter(|o| o.kind == crate::engine::builtins::OccKind::Message)
            .filter(|o| o.detail.as_deref() != Some("stream -1"))
            .map(|o| o.key.to_string())
            .collect();
        Some((machine, watch, said))
    };
    let Some((machine, watch, mut refusal)) = call(VALUE) else { return Values::default() };
    refusal.retain(|text| text.contains(VALUE));
    let names = &machine.out.interner;
    let forms: std::collections::BTreeSet<(&str, &str)> = (analysis.interner.len() as u32..names.len() as u32)
        .filter_map(|i| names.name(Sym(i)).split_once(VALUE))
        .filter(|(prefix, suffix)| !(prefix.is_empty() && suffix.is_empty()))
        .collect();
    let typable = |v: &&str| {
        !v.is_empty() && v.trim() == *v && !v.contains(|c: char| c.is_control() || "@,:=[]{}\\#%".contains(c))
    };
    let mut tried: std::collections::BTreeSet<&str> =
        watch.compared_with.iter().map(String::as_str).filter(typable).collect();
    // `\csname if⟨value⟩\endcsname` selects a switch, and TeX's own tests are none
    let tests = |m: &crate::engine::tex::Meaning| {
        use crate::engine::builtins::{Cond, Primitive};
        let crate::engine::tex::Meaning::Primitive(Primitive::If(cond)) = m else { return false };
        !matches!(cond, Cond::True | Cond::False)
    };
    let defined = (analysis.facts.defs.iter().map(|d| d.name))
        .chain((0..analysis.interner.len() as u32).map(Sym).filter(|s| machine.env.is_defined(*s)))
        .filter(|s| !tests(&machine.env.meaning(*s)));
    for name in defined.map(|sym| analysis.interner.name(sym)) {
        let values = forms.iter().filter_map(|(prefix, suffix)| name.strip_prefix(prefix)?.strip_suffix(suffix));
        tried.extend(values.filter(typable));
    }
    let tested = tried.clone();
    tried.extend(given.iter().map(String::as_str).filter(typable));
    let sure = tried.clone();
    tried.extend(named.iter().map(String::as_str).filter(typable));
    let mut plain: crate::fixed::HashMap<usize, Option<u64>> = Default::default();
    // An error of TeX itself says how the value is read (a number), not which ones there are.
    let refuses = watch.raised.is_empty() && (watch.error.is_some() || !refusal.is_empty());
    let mut complete = refuses && !watch.exhausted && !tested.is_empty() && tried.len() <= MAX_VALUES;
    let accepted: std::collections::BTreeSet<String> = (tried.iter().take(MAX_VALUES))
        .filter(|value| {
            let Some((_, watch, said)) = call(value) else { return false };
            complete &= !watch.exhausted;
            if !sure.contains(**value) {
                let length = value.chars().count();
                let invented = || VALUE.chars().cycle().take(length).collect::<String>();
                let steps = *plain.entry(length).or_insert_with(|| Some(call(&invented())?.1.steps));
                if steps == Some(watch.steps) {
                    return false;
                }
            }
            let refused = |text: &String| said.contains(&text.replace(VALUE, value));
            !watch.exhausted && watch.error.is_none() && watch.raised.is_empty() && !refusal.iter().any(refused)
        })
        .map(|value| value.to_string())
        .collect();
    complete &= accepted.iter().all(|value| tested.contains(value.as_str()));
    let found = Values { accepted, complete };
    remember(&analysis.sandboxes.values, base.cfg, asked, found.clone());
    found
}

const NAME_MARKER: &str = "satexprobename";

/// What a call of `sym` puts before its argument to form a name (`ps@` a page style, `th@` a theorem style): the first such name
/// a probe call with a marker there forms. It answers for an argument nothing is written in yet, which the run of the
/// document says nothing about.
pub fn name_prefix(analysis: &Analysis, sym: Sym, groups: &str) -> Option<String> {
    use crate::analysis::roles::{Role, RoleKind, Ty};
    analysis.env.meaning(sym).as_macro()?;
    let text = format!("{groups}{{{NAME_MARKER}}}{}", "{x}".repeat(TAIL));
    let name = format!("{}{text}\u{3}", analysis.interner.name(sym));
    if let Some(found) = crate::util::lock(&analysis.probed_roles).get(&name).cloned() {
        return found.into_iter().next().map(|r| r.prefix);
    }
    let base = Base::of(analysis, State::End);
    let mut machine = base.copy()?;
    let watch = machine.run_probe(sym, &text);
    let names = &machine.out.interner;
    let prefix = (analysis.interner.len() as u32..names.len() as u32).find_map(|i| {
        // one character before the marker is no namespace (`\@arabic`)
        names.name(Sym(i)).strip_suffix(NAME_MARKER).filter(|p| p.chars().count() > 1).map(str::to_string)
    });
    let found: Vec<Role> = (prefix.iter())
        .map(|p| Role { arg: 0, kind: RoleKind::Type(Ty::Name), prefix: p.clone(), suffix: String::new() })
        .collect();
    if !(found.is_empty() && watch.exhausted) {
        remember(&analysis.probed_roles, base.cfg, name, found);
    }
    prefix
}

/// Whether the optional argument of the environment `sym` begins reaches a float's placement: LaTeX's `\@xfloat` keeps
/// it in `\@fps` (latex.ltx). A body that only reaches `\@float` through an option of its own does not. True where there
/// is no run to probe.
pub fn places_float(analysis: &Analysis, sym: Sym) -> bool {
    use crate::analysis::roles::{Role, RoleKind, Ty};
    const MARKER: &str = "satexfps";
    let text = format!("[{MARKER}]{}", "{x}".repeat(TAIL));
    let name = format!("{}{text}", analysis.interner.name(sym));
    if let Some(found) = crate::util::lock(&analysis.probed_roles).get(&name).cloned() {
        return !found.is_empty();
    }
    let base = Base::of(analysis, State::End);
    let Some(mut machine) = base.copy() else { return true };
    let watch = machine.run_probe(sym, &text);
    let Some(fps) = machine.out.interner.lookup("@fps") else { return true };
    let kept = machine.env.meaning(fps).as_macro().is_some_and(|m| {
        let chars = m.replacement_text.iter().filter_map(|t| match t.tok {
            crate::engine::tex::Tok::Chr(c, _) => Some(c),
            _ => None,
        });
        chars.collect::<String>().contains(MARKER)
    });
    let kind = RoleKind::Type(Ty::Name);
    let found: Vec<Role> =
        kept.then(|| Role { arg: 0, kind, prefix: String::new(), suffix: String::new() }).into_iter().collect();
    if !(found.is_empty() && watch.exhausted) {
        remember(&analysis.probed_roles, base.cfg, name, found);
    }
    kept
}

fn past_run_deadline(cfg: &Config) -> bool {
    cfg.limits.seconds > 0 && run_started().is_some_and(|s| s.elapsed().as_secs() >= cfg.limits.seconds)
}

const MAX_CONTEXTS: usize = 16;
const CLOSURE_DEPTH: usize = 8;
const CLOSURE_CAP: usize = 500;

pub(crate) fn closure(analysis: &Analysis, start: Sym) -> crate::fixed::HashSet<Sym> {
    closure_bounded(analysis, start, CLOSURE_DEPTH, CLOSURE_CAP)
}

pub fn closure_bounded(analysis: &Analysis, start: Sym, depth: usize, cap: usize) -> crate::fixed::HashSet<Sym> {
    let mut seen = crate::fixed::HashSet::default();
    seen.insert(start);
    let mut frontier = vec![start];
    for _ in 0..depth {
        if seen.len() >= cap || frontier.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for sym in frontier {
            let Some(i) = analysis.calls.get(sym) else { continue };
            for &t in analysis.calls.calls(i) {
                let callee = analysis.calls.name(t as usize);
                if seen.insert(callee) {
                    next.push(callee);
                    if seen.len() >= cap {
                        break;
                    }
                }
            }
        }
        frontier = next;
    }
    seen
}

const MAX_ENVIRONMENTS: usize = 4096;

pub fn all_environments(analysis: &Analysis) -> Vec<Sym> {
    let mut found = Vec::new();
    for i in 0..analysis.interner.len() as u32 {
        if found.len() >= MAX_ENVIRONMENTS {
            break;
        }
        let env = crate::engine::tex::Sym(i);
        if !matches!(analysis.env.meaning(env), crate::engine::tex::Meaning::Macro(_)) {
            continue;
        }
        let name = analysis.interner.name(env);
        if name.is_empty() || name.starts_with("end") {
            continue;
        }
        let Some(end) = analysis.interner.lookup(&format!("end{name}")) else { continue };
        if analysis.env.is_defined(end) {
            found.push(env);
        }
    }
    found
}

fn candidate_environments(analysis: &Analysis, sym: Sym) -> Vec<Sym> {
    let reach = closure(analysis, sym);
    let envs = all_environments(analysis).into_iter().filter(|&env| env != sym);
    let mut ranked = by_shared(analysis, envs.map(|env| (closure(analysis, env).intersection(&reach).count(), env)));
    ranked.truncate(MAX_CONTEXTS);
    ranked
}

fn probe_bare_error(base: &Base, sym: Sym, context: Option<Sym>, spent: &Spent) -> Option<String> {
    let at = context.map_or(State::End, State::Within);
    let kept = crate::util::lock(&base.analysis.sandboxes.bare).get(&(sym, context)).cloned();
    let kept = kept.or_else(|| {
        let (Said::Bare(error, steps), kept) = recalled(base.analysis, Ask::Bare, sym, at)? else { return None };
        let kept = kept.of((error, steps));
        crate::util::lock(&base.analysis.sandboxes.bare).insert((sym, context), kept.clone());
        Some(kept)
    });
    if let Some(Kept { found: (error, steps), files, .. }) = kept {
        return spent.again(steps).then(|| crate::project::overlay::logged_again(&files)).and(error);
    }
    let mut reads = Reads::default();
    let (watch, files) = logged(|| {
        spent.run(|| {
            crate::util::work::did("probe");
            let base = context.map_or(*base, |env| Base { at: State::Within(env), ..*base });
            let mut machine = base.trial(sym)?;
            let watch = run_in(&mut machine, context, sym, ".");
            reads.add(base.analysis, &machine);
            Some(watch)
        })
    });
    let watch = watch?;
    reads.syms.extend([Some(sym), context].into_iter().flatten().map(|s| s.0));
    let error = watch.error.filter(|_| !watch.exhausted);
    let kept = Kept { found: (error.clone(), watch.steps), reads: Some(reads), files, steps: 0 };
    keep(base, Ask::Bare, (sym, at), Said::Bare(error.clone(), watch.steps), &kept);
    remember(&base.analysis.sandboxes.bare, base.cfg, (sym, context), kept);
    error
}

/// Errors certain whatever the arguments are, for calls on unknown arguments in the document body. A name whose call
/// ran out of budget or cannot be spelled gives none.
pub fn call_faults(analysis: &Analysis, syms: &[(Sym, Span)]) -> Vec<(Sym, String)> {
    let kept = |sym| crate::util::lock(&analysis.faults).get(&sym).cloned();
    let base = Base::of(analysis, State::End);
    let share = shares(base.cfg, syms.len());
    let body = std::cell::LazyCell::new(|| base.body(""));
    let mut out = Vec::new();
    for &(sym, at) in syms {
        if let Some(kept) = kept(sym) {
            match kept.steps < share {
                true => out.extend(kept.found.map(|error| (sym, error))),
                false => unchecked_call(analysis, base.cfg, sym, at, SHARED, true),
            }
            continue;
        }
        let Some((machine, read, looked)) = &*body else { return out };
        let (mut reads, mut files) = (read.clone(), looked.clone());
        let left = Cell::new(share);
        let (found, looked) = logged(|| call_fault(&base, machine, sym, &left, &mut reads, &mut files));
        match found {
            Ok(found) => {
                files.extend(looked);
                let steps = share - left.get();
                let kept = Kept { found: found.clone(), reads: Some(reads), files, steps };
                remember(&analysis.faults, base.cfg, sym, kept);
                out.extend(found.map(|error| (sym, error)));
            }
            Err((why, cut)) => unchecked_call(analysis, base.cfg, sym, at, why, cut),
        }
    }
    out
}

/// tex.web § 1046
pub fn known_math(analysis: &Analysis, sym: Sym) -> Option<bool> {
    use crate::engine::tex::{Meaning, RegKind};
    match analysis.env.meaning(sym) {
        Meaning::Register(RegKind::MathChar | RegKind::UMathChar, _) => Some(true),
        Meaning::Primitive(_) => {
            let name = analysis.interner.name(analysis.env.identity(sym));
            Some(crate::engine::builtins::math_material(name) == Some(true))
        }
        Meaning::Macro(_) => {
            if !shown(sym) {
                return None;
            }
            if let Some(kept) = crate::util::lock(&analysis.sandboxes.math).get(&sym) {
                return kept.found;
            }
            let (Said::Math(math), kept) = recalled(analysis, Ask::Math, sym, State::End)? else { return None };
            crate::util::lock(&analysis.sandboxes.math).insert(sym, kept.of(Some(math)));
            Some(math)
        }
        _ => Some(false),
    }
}

pub fn needs_math(analysis: &Analysis, sym: Sym) -> Option<bool> {
    if let Some(known) = known_math(analysis, sym) {
        return Some(known);
    }
    if crate::util::lock(&analysis.sandboxes.math).contains_key(&sym) {
        return None;
    }
    let base = Base::of(analysis, State::End);
    let (mut reads, mut files) = (Reads::default(), Vec::new());
    let mut fails = |math: bool| {
        let (machine, read, looked) = base.inside(math)?;
        reads.join(read);
        files.extend(looked.iter().cloned());
        let (found, looked) = logged(|| call_fault(&base, machine, sym, &Cell::new(u64::MAX), &mut reads, &mut files));
        files.extend(looked);
        Some(found.ok()?.is_some())
    };
    let found = fails(false).and_then(|text| Some(text && !fails(true)?));
    let kept = Kept { found, reads: Some(reads), files, steps: 0 };
    if let Some(found) = found {
        keep(&base, Ask::Math, (sym, State::End), Said::Math(found), &kept);
    }
    remember(&analysis.sandboxes.math, base.cfg, sym, kept);
    found
}

fn call_fault(
    base: &Base,
    body: &Machine,
    sym: Sym,
    left: &Cell<u64>,
    reads: &mut Reads,
    files: &mut Vec<Read>,
) -> Result<Option<String>, (&'static str, bool)> {
    let mut shaped = Reads::default();
    let mut call = |sym: Sym, items: &[ArgType], then: Option<Sym>| {
        let mut machine = body.beside();
        let mut args = spelled(&mut machine, items)?;
        args.extend(then.map(|sym| Token::new(crate::engine::tex::Tok::Cs(sym), Default::default())));
        machine.probe_cap = left.get();
        let watch = machine.run_call(sym, &args, ".");
        crate::util::work::add("probe token", watch.steps);
        left.set(left.get().saturating_sub(watch.steps));
        reads.add(base.analysis, &machine);
        Some(watch)
    };
    if plain_items(body, sym).and_then(|items| call(sym, &items, None)).is_some_and(|w| runs_clean(&w)) {
        return if left.get() > 0 { Ok(None) } else { Err((SHARED, true)) };
    }
    let mut takes = |sym| {
        let kept = probe_within(base.analysis, sym, base, left.get()).ok_or((SHARED, true))?;
        left.set(left.get().saturating_sub(kept.steps));
        let shape = kept.found.filter(|p| p.complete);
        if let Some(kept) = crate::util::lock(&base.analysis.probes).get(&(sym, base.at))
            && let Some(read) = &kept.reads
        {
            shaped.join(read);
            files.extend(kept.files.iter().cloned());
        }
        shape.map(|p| p.spec.items).ok_or(("what it takes could not be found", false))
    };
    const SPELLING: (&str, bool) = ("an argument it takes has no unknown spelling", false);
    const STOPPED: (&str, bool) = ("limits.probe_steps stopped the call", true);
    let watch = call(sym, &takes(sym)?, None).ok_or(SPELLING)?;
    // `\end⟨x⟩` closes what `\⟨x⟩` opened (latex.ltx `\end`), so only errors raised after its other half count.
    let after = match watch.raised.is_empty() && watch.error.is_none() {
        true => None,
        false => {
            other_half(body, sym).map(|begin| call(begin, &takes(begin)?, Some(sym)).ok_or(SPELLING)).transpose()?
        }
    };
    reads.join(&shaped);
    if left.get() == 0 {
        return Err((SHARED, true));
    }
    if watch.exhausted || after.as_ref().is_some_and(|w| w.exhausted) {
        return Err(STOPPED);
    }
    let own = |error: &String| {
        let raised = |w: &Watch| w.error.as_ref() == Some(error) || w.raised.iter().any(|(t, _)| t == error);
        after.as_ref().is_none_or(raised)
    };
    let certain = watch.raised.iter().find(|(t, c)| *c && own(t)).map(|(t, _)| t.clone());
    Ok(certain.or(watch.error.filter(|e| !e.contains('\u{2}') && own(e))))
}

fn other_half(body: &Machine, sym: Sym) -> Option<Sym> {
    let begin = body.out.interner.lookup(body.name(sym).strip_prefix("end")?)?;
    body.env.meaning(begin).as_macro().map(|_| begin)
}

fn spelled(machine: &mut Machine, items: &[ArgType]) -> Option<Vec<Token>> {
    let mut args = Vec::new();
    for item in items {
        match item {
            ArgType::Mandatory => args.extend(machine.braced_unknown()),
            ArgType::Delimited { open, close, required: true, .. } => {
                let [_, unknown, _] = machine.braced_unknown();
                let chr = |c: char| {
                    Token::new(crate::engine::tex::Tok::Chr(c, crate::engine::tex::Catcode::Other), Default::default())
                };
                args.extend([chr(*open), unknown, chr(*close)]);
            }
            ArgType::Optional(_)
            | ArgType::Star
            | ArgType::TokenFlag(_)
            | ArgType::Embellishment(_)
            | ArgType::Delimited { .. } => {}
            _ => return None,
        }
    }
    Some(args)
}

fn plain_items(body: &Machine, sym: Sym) -> Option<Vec<ArgType>> {
    use crate::engine::tex::ParamItem;
    let meaning = body.env.meaning(sym);
    let mac = meaning.as_macro().filter(|m| m.arg_spec.is_none() && !m.parameter_text.brace_end)?;
    let plain = |i: &ParamItem| matches!(i, ParamItem::Param(..)).then_some(ArgType::Mandatory);
    mac.parameter_text.items.iter().map(plain).collect()
}

fn runs_clean(watch: &Watch) -> bool {
    let read_on = watch.ahead || watch.demand.is_some() || !watch.scanned.is_empty() || !watch.looked_for.is_empty();
    watch.reached == Some(0) && !read_on && watch.error.is_none() && watch.raised.is_empty()
}

fn unchecked_call(analysis: &Analysis, cfg: &Config, sym: Sym, at: Span, why: &str, cut: bool) {
    let late = past_run_deadline(cfg) || preempted();
    let why = match late {
        true => format!("limits.seconds = {} stopped the lint", cfg.limits.seconds),
        false => why.to_string(),
    };
    let what = format!("`{}`", analysis.interner.cs(sym));
    unchecked(Unchecked { at: Some(at), what, why, cut: cut || late, clock: late });
}

/// What a lint rule meant to check and could not. The report says so, so that "no finding" is not taken for "checked".
#[derive(Clone, Debug)]
pub struct Unchecked {
    pub at: Option<Span>,
    pub what: String,
    pub why: String,
    pub cut: bool,
    pub clock: bool,
}

thread_local! {
    static UNCHECKED: std::cell::RefCell<Option<Vec<Unchecked>>> = const { std::cell::RefCell::new(None) };
    static CLOCKED: Cell<bool> = const { Cell::new(false) };
}

pub fn unchecked(gap: Unchecked) {
    UNCHECKED.with_borrow_mut(|u| {
        if let Some(u) = u {
            CLOCKED.set(CLOCKED.get() || gap.clock);
            if gap.cut || gap.clock {
                crate::util::seen::note(crate::util::seen::OPEN);
            }
            u.push(gap);
        }
    });
}

pub fn collecting<T>(f: impl FnOnce() -> T) -> (T, Vec<Unchecked>) {
    let (out, gaps) = crate::util::slot::within(&UNCHECKED, Some(Vec::new()), f);
    (out, gaps.unwrap_or_default())
}

pub fn clocked() -> bool {
    CLOCKED.replace(false)
}

pub fn probe_contexts(analysis: &Analysis, sym: Sym) -> Vec<(Option<Sym>, Option<String>)> {
    if let Some(found) = crate::util::lock(&analysis.context_probes).get(&sym).cloned() {
        return found;
    }
    let (base, spent) = (Base::of(analysis, State::End), Spent::of(&analysis.settings));
    let bare = |env: Option<Sym>| {
        let why = env
            .map_or("what it raises alone".into(), |e| format!("what it raises in {{{}}}", analysis.interner.name(e)));
        (env, crate::util::progress::because(why, || probe_bare_error(&base, sym, env, &spent)))
    };
    let mut found = vec![bare(None)];
    found.extend(candidate_environments(analysis, sym).into_iter().map(|env| bare(Some(env))));
    remember(&analysis.context_probes, &analysis.settings, sym, found.clone());
    found
}

fn run_in(machine: &mut Machine, context: Option<Sym>, sym: Sym, text: &str) -> Watch {
    let entered = context.map_or(0, |env| enter_environment(machine, env));
    let mut watch = machine.run_probe(sym, text);
    watch.steps += entered;
    watch
}

fn enter_environment(machine: &mut Machine, env: Sym) -> u64 {
    let Some(begin) = machine.out.interner.lookup("begin") else { return 0 };
    let name = machine.out.interner.name(env).to_string();
    // without arguments of its own it would take the call for one
    let own = machine.env.meaning(env).as_macro().and_then(|mac| mac.undelimited()).unwrap_or(0);
    machine.run_probe(begin, &format!("{{{name}}}{}\\relax ", ARG.repeat(own.into()))).steps
}

pub fn sandbox_config(base: &Config) -> Config {
    Config {
        load: crate::project::config::Load {
            packages: false,
            classes: false,
            inputs: false,
            format: false,
            ..Default::default()
        },
        texmf: crate::project::config::Texmf { kpsewhich: false, ..base.texmf.clone() },
        cache: crate::project::config::Cache { enabled: false, ..base.cache.clone() },
        record_arguments: false,
        verbose: 0,
        trace: false,
        timings: false,
        limits: Limits { steps: base.limits.probe_steps, ..base.limits.clone() },
        ..base.clone()
    }
}

struct Prober<'b> {
    base: Base<'b>,
    analysis: &'b Analysis,
    sym: Sym,
    context: Option<Sym>,
    seen: std::cell::RefCell<crate::fixed::HashMap<String, Option<Rc<Watch>>>>,
    spent: Spent,
    body: std::cell::Cell<bool>,
    stopped: std::cell::Cell<bool>,
    early: std::cell::Cell<bool>,
    /// The groups a call had read at its first error, if it raised one.
    groups: std::cell::Cell<Option<usize>>,
    bare: std::cell::RefCell<Vec<usize>>,
    reads: std::cell::RefCell<Reads>,
}

impl<'b> Prober<'b> {
    fn new(base: Base<'b>, sym: Sym) -> Self {
        let body_env = base.analysis.interner.lookup("document");
        let context = if let State::Within(env) = base.at { Some(env).filter(|e| Some(*e) != body_env) } else { None };
        let (seen, body, early, groups, bare, reads) = Default::default();
        let stopped = Default::default();
        let spent = Spent::of(base.cfg);
        Prober { base, analysis: base.analysis, sym, context, seen, spent, body, stopped, early, groups, bare, reads }
    }

    fn answer(self) -> Kept<Option<Probed>> {
        let (found, files) = logged(|| self.derive());
        let mut reads = self.reads.into_inner();
        reads.syms.insert(self.sym.0);
        let end = format!("end{}", self.analysis.interner.name(self.sym));
        match self.analysis.interner.lookup(&end) {
            Some(end) => _ = reads.syms.insert(end.0),
            None => _ = reads.made.insert(end),
        }
        Kept { found, reads: Some(reads), files, steps: self.spent.read.get() }
    }

    fn run(&self, prefix: &str, extra: &str) -> Option<(usize, Rc<Watch>)> {
        self.run_on(prefix, format!("{prefix}{extra}{}{}", ARG.repeat(TAIL), self.closer().unwrap_or_default()))
    }

    fn body_at(&self, prefix: &str) -> bool {
        let Some(end) = self.closer() else { return false };
        let text = format!("{prefix}{end}");
        self.run_on(prefix, text.clone()).is_some_and(|(n, w)| w.demand.is_none() && prefix.len() + n >= text.len())
    }

    fn run_on(&self, prefix: &str, text: String) -> Option<(usize, Rc<Watch>)> {
        let known = self.seen.borrow().get(&text).cloned();
        let watch = match known {
            Some(watch) => watch?,
            None => {
                let watch = self
                    .spent
                    .run(|| {
                        crate::util::work::did("probe");
                        let mut machine = self.base.trial(self.sym)?;
                        machine.probe_cap = self.spent.cap();
                        let watch = run_in(&mut machine, self.context, self.sym, &text);
                        self.reads.borrow_mut().add(self.analysis, &machine);
                        Some(watch)
                    })
                    .map(Rc::new);
                self.seen.borrow_mut().insert(text.clone(), watch.clone());
                watch?
            }
        };
        if watch.exhausted {
            self.stopped.set(true);
            return None;
        }
        let consumed = watch.reached.unwrap_or(text.len());
        // tex.web § 398: a delimited argument that never ended was not read. An empty text up to an offered `{` was
        // (`\def\a#1#{\b}`).
        let met = |d: &&Demand| d.at < prefix.len() && d.want == Want::Until && d.text == "{";
        let consumed = watch.demand.as_ref().filter(|d| !met(d)).map_or(consumed, |d| consumed.min(d.at));
        Some((consumed.saturating_sub(prefix.len()), watch))
    }

    /// tex.web § 391
    fn cut(&self, prefix: &str) -> usize {
        let text = format!("{prefix}{}{}", ARG.repeat(TAIL), self.closer().unwrap_or_default());
        let read = self.seen.borrow().get(&text).cloned().flatten().filter(|w| w.exhausted).map_or(0, |w| w.read);
        read.saturating_sub(prefix.len()) / ARG.len()
    }

    fn closer(&self) -> Option<String> {
        let name = self.analysis.interner.name(self.sym);
        let end = self.analysis.interner.lookup(&format!("end{name}"))?;
        let mac = |s: Sym| self.analysis.env.meaning(s).as_macro().is_some();
        (mac(self.sym) && mac(end)).then(|| format!("\\end{{{name}}}"))
    }

    fn derive(&self) -> Option<Probed> {
        let (mut items, mut complete, error, forms) = self.derive_from(String::new(), Vec::new(), None, true);
        let kept = error.clone().filter(|_| items.is_empty() || self.early.get());
        if let Some(declared) = self.declared() {
            items = bounded(declared, items, self.groups.get());
            complete = true;
        }
        if items.is_empty() && !complete && error.is_none() {
            return None;
        }
        let error = kept;
        let raw = raw_of(&items);
        let bare = self.bare.take();
        Some(Probed {
            spec: ArgSpec { items, raw },
            complete,
            error,
            forms,
            body: self.body.get(),
            stopped: self.stopped.get(),
            bare,
        })
    }

    /// The arguments an ltcmd command declares, read off its meaning.
    fn declared(&self) -> Option<Vec<ArgType>> {
        // the state asked about: a preamble command is an error by the end
        let (env, _) = self.base.at.bindings(self.analysis)?;
        let mac = env.meaning(self.sym).as_macro()?.clone();
        let (first, body) = mac.replacement_text.split_first()?;
        let Tok::Cs(start) = first.tok else { return None };
        let start = self.analysis.interner.name(start);
        start.starts_with("__cmd_start").then_some(())?;
        // Where every argument is an `m`, no specification is kept: the `code` macro takes them as parameters.
        if start == "__cmd_start_optimized:" {
            let Tok::Cs(code) = body.first()?.tok else { return None };
            let arity = env.meaning(code).as_macro()?.parameter_text.arity;
            return Some(vec![ArgType::Mandatory; usize::from(arity)]);
        }
        xparse_items(one_of(&mut &body[..])?, &self.analysis.interner)
    }

    /// Where the definition that made `sym` stands: a command and its helpers share it.
    fn site(&self, sym: Sym) -> Option<Span> {
        match self.analysis.defs_of(sym).last() {
            Some(&i) => Some(self.analysis.facts.defs[i].span),
            None => self.analysis.kernel_sites.get(&sym).copied(),
        }
    }

    /// The command's own parameter text took the `c` at `at` as an argument without looking for it
    /// (tex.web § 391), as `\def\a#1{\b{#1}}` does. No optional argument starts there: what `\b`
    /// then finds in the caller's text is past the text of `\a` that follows its call.
    fn takes_itself(&self, w: &Watch, at: usize, c: char) -> bool {
        let own = self.site(self.sym);
        !w.looked_for.contains(&(at, c))
            && w.bound.iter().any(|b| {
                let mine = b.mac == self.sym || own.is_some() && self.site(b.mac) == own;
                mine && b.positions == [at] && b.text.as_deref() == Some("")
            })
    }

    /// The value of a left out optional argument, read off a macro that is called as often with the argument given as
    /// without it.
    fn left_out(&self, given: &Watch, plain: &Watch, at: usize, items: &[ArgType]) -> Optional {
        let site = |s: Sym| self.site(s);
        let own = site(self.sym);
        let calls = |w: &Watch, b: &Bound| w.bound.iter().filter(|c| c.mac == b.mac && c.param == b.param).count();
        let holding = || given.bound.iter().enumerate().filter(|(_, b)| b.positions == [at]);
        let bodies = holding().rev().filter(|(_, b)| own.is_some() && site(b.mac) == own);
        let delivered = holding()
            .rev()
            .find(|(_, b)| given.bound.iter().any(|c| c.call == b.call && c.positions.iter().any(|p| *p > at + 1)));
        let mut found = bodies.chain(delivered).chain(holding()).filter(|(_, b)| calls(given, b) == calls(plain, b));
        let Some((nth, slot)) = found.next() else { return Optional::default() };
        let same = |b: &&Bound| b.mac == slot.mac && b.param == slot.param;
        let nth = given.bound[..nth].iter().filter(same).count();
        let Some(held) = plain.bound.iter().filter(same).nth(nth) else { return Optional::default() };
        let around = slot.text.as_deref().and_then(|t| t.split_once('\0'));
        let key = around.and_then(|(before, after)| {
            let key = before.trim_end_matches('{').strip_suffix('=')?;
            (!key.is_empty() && after.chars().all(|c| c == '}')).then(|| key.to_string())
        });
        // What the slot holds around the argument is typeset by the branch that got it. A default stands alone, or in
        // the same surroundings: anything else is that other branch's own text.
        let left_out = match (&held.positions[..], &held.text) {
            _ if held.no_value => LeftOut::NoValue,
            ([], Some(text)) => {
                let own = match around {
                    Some((b, a)) => text.strip_prefix(b).and_then(|t| t.strip_suffix(a)),
                    None => Some(text.as_str()),
                };
                own.map_or(LeftOut::Unknown, |own| LeftOut::Default(own.trim_end().to_string()))
            }
            ([p], Some(text)) if *p == at || *p + 1 == at => {
                let whole = text.split_once('\0').unwrap_or_default();
                let inner = match around {
                    Some((b, a)) => whole.0.strip_prefix(b).zip(whole.1.strip_suffix(a)),
                    None => Some(whole),
                };
                inner.map_or(LeftOut::Unknown, |(before, after)| {
                    LeftOut::Default(format!("{before}#{}{after}", numbered(items) + 2))
                })
            }
            _ => LeftOut::Unknown,
        };
        Optional { left_out, key, tight: false }
    }

    /// The text up to a brace (`\def\a#1#{`) may be handed on to a command that looks for a `[` there.
    fn before_brace(&self, prefix: &str) -> ArgType {
        let at = prefix.len();
        match self.run(prefix, "[P]").is_some_and(|(_, w)| w.looked_for.contains(&(at, '['))) {
            true => ArgType::Optional(Optional::default()),
            false => ArgType::Until("{".to_string()),
        }
    }

    fn derive_from(
        &self,
        mut prefix: String,
        mut items: Vec<ArgType>,
        bare: Option<usize>,
        branch: bool,
    ) -> (Vec<ArgType>, bool, Option<String>, Vec<ArgSpec>) {
        let mut forms = Vec::new();
        let mut form = |prefix: String, items: Vec<ArgType>, bare: Option<usize>| {
            if branch {
                let (items, complete, _, _) = self.derive_from(prefix, items, bare, false);
                if complete {
                    let raw = raw_of(&items);
                    forms.push(ArgSpec { items, raw });
                }
            }
        };
        let mut complete = true;
        let mut star_seen = false;
        let mut group_next = false;
        let mut error = None;
        'items: while items.len() < MAX_ITEMS {
            if std::mem::take(&mut group_next) {
                let Some((clipped, w)) = self.run(&prefix, ARG) else {
                    complete = false;
                    break;
                };
                let n = match (&w.demand, w.reached) {
                    (Some(d), Some(reached))
                        if d.at == prefix.len()
                            && d.want == Want::Until
                            && d.text == "{"
                            && (reached >= prefix.len() + ARG.len() || (w.boxed && reached > prefix.len())) =>
                    {
                        reached - prefix.len()
                    }
                    _ => clipped,
                };
                if n == 0 {
                    break;
                }
                items.push(ArgType::Mandatory);
                prefix.push_str(ARG);
                star_seen = false;
                continue;
            }
            let Some((base, mut plain)) = self.run(&prefix, "") else {
                items.extend(std::iter::repeat_n(ArgType::Mandatory, self.cut(&prefix)));
                complete = false;
                break;
            };
            if prefix.is_empty() {
                error = plain.error.as_deref().and_then(|e| e.lines().next()).map(|e| e.trim().to_string());
                self.groups.set(error.is_some().then(|| plain.taken_then.div_ceil(ARG.len())));
            }
            if plain.demand.is_none()
                && !plain.lacked_astray
                && let Some(lacked) = plain.lacked.clone().filter(|d| d.at >= prefix.len())
            {
                Rc::make_mut(&mut plain).demand = Some(lacked);
            }
            let offered = prefix.len() + ARG.len() * TAIL;
            if plain.reached.is_none()
                && plain.demand.is_none()
                && plain.taken + 1 >= offered
                && self.closer().is_none()
            {
                complete = false;
                break;
            }
            if branch {
                self.early.set(plain.early);
            }
            // tex.web §§ 506, 507
            if plain.tested
                && base > 0
                && plain.demand.is_none()
                && !plain.scanned.iter().any(|(p, _)| *p == prefix.len())
            {
                items.push(ArgType::Quantity(TOKEN.to_string()));
                prefix.push_str(sample(TOKEN));
                prefix.push(' ');
                continue;
            }
            let demand =
                plain.demand.clone().filter(|d| !(d.at < prefix.len() && d.want == Want::Until && d.text == "{"));
            if demand.as_ref().is_some_and(|d| d.at < prefix.len()) {
                complete = false;
                break;
            }
            let at = prefix.len();
            let refused = |extra: &str| {
                plain.demand.as_ref().is_some_and(|d| {
                    d.at == at && d.want == Want::Literal && d.text.chars().next() == extra.chars().next()
                })
            };
            // What stands before a text up to a brace was read by itself: an extra that ends the demand went into it.
            let before_brace =
                plain.demand.as_ref().is_some_and(|d| d.at > at && d.want == Want::Until && d.text == "{");
            let adds = |extra: &str| {
                self.run(&prefix, extra)
                    .filter(|(n, w)| {
                        !w.delimited.contains(&at)
                            && !extra.chars().next().is_some_and(|c| self.takes_itself(w, at, c))
                            && *n == base + extra.len()
                            && (same_demand(&plain, w, extra.len())
                                || (!before_brace
                                    && !refused(extra)
                                    && w.demand.as_ref().is_none_or(|d| d.at >= at + extra.len())))
                    })
                    .map(|(_, w)| w)
            };
            let any = base > 0
                && plain.demand.is_none()
                && !plain.looked_for.iter().any(|(p, _)| *p == at)
                && adds("P").is_some();
            if any && base == ARG.len() {
                items.push(self.before_brace(&prefix));
                group_next = true;
                continue;
            }
            let looked = plain.looked_for.contains(&(at, '*'));
            let cs_here = plain.demand.is_none() && wants_cs(&plain, at);
            let star_same = !star_seen && !any && (!cs_here || looked) && adds("*").is_some();
            let star_own = !star_seen
                && !any
                && !star_same
                && (!cs_here || looked)
                && (plain.demand.is_none() || looked)
                && self.run(&prefix, "*").is_some_and(|(n, w)| {
                    n >= 1
                        && !w.delimited.contains(&at)
                        && !self.takes_itself(&w, at, '*')
                        && (looked || w.demand.as_ref().is_some_and(|d| d.at == at + 1 && d.want == Want::Until))
                });
            let star = star_same || star_own;
            let named = cs_here && !plain.looked_for.contains(&(at, '['));
            let optional = if bare == Some(at) || named || any { None } else { adds("[P]") };
            let optional_first = star && optional.is_some() && adds("[P]*").is_some() && adds("*[P]").is_none();
            if star && !optional_first {
                items.push(ArgType::Star);
                star_seen = true;
                if star_own {
                    form(format!("{prefix}*"), items.clone(), None);
                }
                continue;
            }
            let mut order: Vec<char> =
                plain.looked_for.iter().filter(|(p, c)| *p == at && *c != '*').map(|(_, c)| *c).collect();
            if !order.contains(&'[') {
                order.push('[');
            }
            let mut found = None;
            for c in order {
                if c == '[' {
                    if let Some(given) = &optional {
                        if !same_demand(&plain, given, 3) {
                            form(prefix.clone(), items.clone(), Some(at));
                        }
                        let mut optional = self.left_out(given, &plain, at + 1, &items);
                        optional.tight = !prefix.is_empty()
                            && self.run(&prefix, " [P]").is_some_and(|(n, _)| n < base + " [P]".len());
                        found = Some((ArgType::Optional(optional), "[P]".to_string()));
                        break;
                    }
                    continue;
                }
                let open = c.to_string();
                let close = self.run(&prefix, &open).and_then(|(_, w)| {
                    // A lack makes the form once: a command that reads it any number of times (`\node (a) (b)`)
                    // would else take every place and hide what stands behind.
                    let had = items.iter().any(|i| matches!(i, ArgType::Delimited { open, .. } if *open == c));
                    let wanted = w.demand.as_ref().or(w.lacked.as_ref().filter(|_| !had));
                    wanted.filter(|d| d.at == at + 1 && d.want == Want::Until).map(|d| d.text.clone())
                });
                if close.is_none() && adds(&open).is_some() {
                    found = Some((ArgType::TokenFlag(c), open));
                    break;
                }
                let embellished = format!("{c}{ARG}");
                if let Some(given) = adds(&embellished).filter(|_| close.is_none()) {
                    let holds = self.left_out(&given, &plain, at + 2, &items).left_out;
                    if let Some(ArgType::Embellishment(marks)) = items.last_mut()
                        && let Some((last, _)) = marks.last()
                        && let earlier = format!("{last}{ARG}")
                        && let Some(before) = prefix.strip_suffix(&earlier)
                        && let swapped = format!("{embellished}{earlier}")
                        && self.run(before, &swapped).is_some_and(|(n, _)| n == base + swapped.len())
                    {
                        marks.push((c, holds));
                        prefix.push_str(&embellished);
                        continue 'items;
                    }
                    found = Some((ArgType::Embellishment(vec![(c, holds)]), embellished));
                    break;
                }
                if let Some(close) = close {
                    let text = format!("{c}P{close}");
                    if let Some(given) = adds(&text) {
                        let required = plain.errors > given.errors;
                        let optional = self.left_out(&given, &plain, at + 1, &items);
                        if let [close] = close.chars().collect::<Vec<_>>()[..] {
                            found = Some((ArgType::Delimited { open: c, close, required, optional }, text));
                            break;
                        }
                    }
                }
            }
            let quantity = |w: &Watch, p: usize| {
                w.scanned
                    .iter()
                    .find(|(q, k)| *q == p && QUANTITIES.contains(&k.as_str()))
                    .map(|(_, k)| k.clone())
                    .or_else(|| wants_cs(w, p).then(|| "cs".to_string()))
            };
            let begun = base == 0
                && matches!(self.analysis.env.meaning(self.sym), crate::engine::tex::Meaning::Macro(_))
                && demand.is_none()
                && quantity(&plain, at).is_none()
                && !plain.scanned.iter().any(|(p, k)| *p < at && k.ends_with("glue"));
            let keywords: Vec<String> = plain
                .scanned
                .iter()
                .filter(|(p, _)| *p == at)
                .take_while(|(_, k)| !QUANTITIES.contains(&k.as_str()))
                .filter(|(_, k)| {
                    !items.iter().any(|i| {
                        matches!(i, ArgType::Keyword { word, .. } if word.split('|').any(|w| w.split(' ').next() == Some(k.as_str())))
                    })
                })
                .map(|(_, k)| k.clone())
                .collect();
            for word in keywords {
                if found.is_some() {
                    break;
                }
                let valued = |word: &str| {
                    let spaced = format!("{word} ");
                    let value = match quantity(&plain, at) {
                        Some(_) => None,
                        None => self.run(&prefix, &spaced).and_then(|(_, w)| quantity(&w, at + spaced.len())),
                    };
                    let text = match &value {
                        Some(kind) => format!("{spaced}{} ", sample(kind)),
                        None => spaced,
                    };
                    (value, text)
                };
                let (value, text) = valued(&word);
                if adds(&text).is_some_and(|given| !begun || given.errors < plain.errors) {
                    let others: Vec<(String, Option<String>)> = plain
                        .scanned
                        .iter()
                        .filter(|(p, k)| *p == at && *k != word && !QUANTITIES.contains(&k.as_str()))
                        .filter(|(_, k)| {
                            self.run(&prefix, &text)
                                .is_none_or(|(_, w)| !w.scanned.contains(&(at + text.len(), k.clone())))
                        })
                        .filter_map(|(_, k)| {
                            let (v, t) = valued(k);
                            adds(&t).is_some().then(|| (k.clone(), v))
                        })
                        .collect();
                    let item = if others.iter().all(|(_, v)| *v == value) {
                        let word = std::iter::once(word.clone())
                            .chain(others.into_iter().map(|(k, _)| k))
                            .collect::<Vec<_>>()
                            .join("|");
                        ArgType::Keyword { word, value }
                    } else {
                        let shown = |k: &str, v: &Option<String>| match v {
                            Some(v) => format!("{k} ⟨{v}⟩"),
                            None => k.to_string(),
                        };
                        let word = std::iter::once(shown(&word, &value))
                            .chain(others.iter().map(|(k, v)| shown(k, v)))
                            .collect::<Vec<_>>()
                            .join("|");
                        ArgType::Keyword { word, value: None }
                    };
                    found = Some((item, text));
                }
            }
            if found.is_none()
                && demand.is_none()
                && let Some(kind) = quantity(&plain, at)
            {
                let spelled = format!("{} ", sample(&kind));
                let kind = match kind.as_str() {
                    "cs" if self.run(&prefix, &spelled).is_some_and(|(_, w)| w.switch) => SWITCH.to_string(),
                    _ => kind,
                };
                if branch && kind == "cs" && plain.scanned.iter().any(|(p, k)| *p == at && k == "cs") {
                    self.bare.borrow_mut().push(items.len());
                }
                found = Some((ArgType::Quantity(kind), spelled));
            }
            if let Some((item, text)) = found {
                items.push(item);
                prefix.push_str(&text);
                continue;
            }
            match demand {
                Some(d) if d.at == prefix.len() => {
                    if d.text.is_empty() && d.want != Want::Group {
                        complete = false;
                        break;
                    }
                    match d.want {
                        Want::Literal => {
                            prefix.push_str(&d.text);
                            items.push(ArgType::Literal(d.text));
                        }
                        Want::Until => {
                            if d.text == "{" {
                                group_next = true;
                            } else {
                                prefix.push('X');
                                prefix.push_str(&d.text);
                            }
                            let brace = d.text == "{";
                            items.push(if brace { self.before_brace(&prefix) } else { ArgType::Until(d.text) });
                        }
                        Want::Group => group_next = true,
                    }
                    star_seen = false;
                    continue;
                }
                Some(_) => {}
                None if base == 0 => {
                    let looked = plain.looked_for.iter().filter(|(p, _)| *p == at).map(|(_, c)| *c);
                    let left = |c: &char| !(*c == '*' && star_seen || *c == '[' && bare == Some(at));
                    let reads_on = |c: char| {
                        let given = if c == '[' { "[P]".to_string() } else { c.to_string() };
                        self.run(&prefix, &given).is_some_and(|(n, _)| n > 0)
                    };
                    complete = !std::iter::once('[').chain(looked).filter(left).any(reads_on);
                    break;
                }
                None if base >= TAIL * ARG.len() && self.body_at(&prefix) => {
                    self.body.set(self.body.get() || branch);
                    break;
                }
                None if base >= TAIL * ARG.len()
                    && (self.closer().is_none() || !self.body_at(&format!("{prefix}{ARG}"))) =>
                {
                    items.push(ArgType::Mandatory);
                    complete = false;
                    break;
                }
                None => {}
            }
            // A group scanned as a quantity holds one, since what follows "Missing number" is recovery
            // (`\def\a#1{\ifnum#1>0 \a{…}\fi}`).
            let typed = plain.scanned.iter().find(|(p, k)| *p == at + 1 && VALUES.contains(&k.as_str()));
            match typed {
                Some((_, kind)) => prefix.push_str(&format!("{{{}}}", sample(kind))),
                None => prefix.push_str(ARG),
            }
            items.push(ArgType::Mandatory);
            star_seen = false;
        }
        // calls that never stop reading say nothing of the arguments
        if items.len() >= MAX_ITEMS {
            return (Vec::new(), false, error, forms);
        }
        (items, complete, error, forms)
    }
}

fn wants_cs(w: &Watch, at: usize) -> bool {
    w.scanned.iter().any(|(q, k)| k == "cs" && (*q == at || *q == at + 1))
}

const QUANTITIES: [&str; 8] = ["number", "dimen", "glue", "mudimen", "muglue", "cs", RELATION, TOKEN];

const VALUES: [&str; 5] = ["number", "dimen", "glue", "mudimen", "muglue"];

/// tex.web § 503
pub const RELATION: &str = "relation";
/// tex.web §§ 506, 507
pub const TOKEN: &str = "token";

pub const SWITCH: &str = "\\if⟨name⟩";

fn sample(kind: &str) -> &'static str {
    match kind {
        "number" => "1",
        "mudimen" | "muglue" => "1mu",
        "cs" | SWITCH => "\\ifP",
        RELATION => "=",
        TOKEN => "\\relax",
        _ => "1pt",
    }
}

fn same_demand(plain: &Watch, variant: &Watch, by: usize) -> bool {
    match (&plain.demand, &variant.demand) {
        (None, None) => true,
        (Some(a), Some(b)) => b.at == a.at + by && b.text == a.text && b.want == a.want,
        _ => false,
    }
}

/// The next undelimited argument of `text`, without its braces (tex.web § 392).
fn one_of<'t>(text: &mut &'t [Token]) -> Option<&'t [Token]> {
    while let Some((t, rest)) = text.split_first() {
        if !matches!(t.tok, Tok::Chr(_, Catcode::Space)) {
            break;
        }
        *text = rest;
    }
    let mut depth = 0usize;
    for (i, t) in text.iter().enumerate() {
        match t.tok {
            Tok::Chr(_, Catcode::Begin) => depth += 1,
            Tok::Chr(_, Catcode::End) => depth = depth.checked_sub(1)?,
            _ => {}
        }
        if depth == 0 {
            let (found, rest) = text.split_at(i + 1);
            *text = rest;
            return Some(if found.len() > 1 { &found[1..found.len() - 1] } else { found });
        }
    }
    None
}

/// An ltcmd argument specification (usrguide, "Creating document commands and environments").
fn xparse_items(mut spec: &[Token], interner: &Interner) -> Option<Vec<ArgType>> {
    let mut items = Vec::new();
    let text = |toks: &[Token]| detokenize(toks, interner).trim_end().to_string();
    let single = |toks: &[Token]| match toks {
        [Token { tok: Tok::Chr(c, _), .. }] => Some(*c),
        _ => None,
    };
    let given = |left_out| Optional { left_out, key: None, tight: false };
    while let Some(kind) = one_of(&mut spec) {
        let kind = single(kind)?;
        let mut next = || one_of(&mut spec);
        items.push(match kind {
            '+' | '!' => continue,
            '>' | '=' => {
                next()?;
                continue;
            }
            'b' => continue,
            'm' | 'v' => ArgType::Mandatory,
            'l' => ArgType::Until("{".to_string()),
            'u' => ArgType::Until(text(next()?)),
            's' => ArgType::Star,
            't' => ArgType::TokenFlag(single(next()?)?),
            'o' => ArgType::Optional(given(LeftOut::NoValue)),
            'O' => ArgType::Optional(given(LeftOut::Default(text(next()?)))),
            'd' | 'D' | 'r' | 'R' | 'g' | 'G' => {
                let (open, close) = match kind {
                    'g' | 'G' => ('{', '}'),
                    _ => (single(next()?)?, single(next()?)?),
                };
                let left_out = match kind {
                    'D' | 'R' | 'G' => LeftOut::Default(text(next()?)),
                    _ => LeftOut::NoValue,
                };
                ArgType::Delimited { open, close, required: matches!(kind, 'r' | 'R'), optional: given(left_out) }
            }
            'e' | 'E' => {
                let mut marks = next()?;
                let mut defaults = if kind == 'E' { next()? } else { &[] };
                let mut found = Vec::new();
                while let Some(mark) = one_of(&mut marks) {
                    let left_out = one_of(&mut defaults).map_or(LeftOut::NoValue, |d| LeftOut::Default(text(d)));
                    found.push((single(mark)?, left_out));
                }
                ArgType::Embellishment(found)
            }
            _ => return None,
        });
    }
    Some(items)
}

/// The declared arguments are the command's. A run fills in defaults, and adds what the code reads after them: all of it
/// if it raised no error, else up to the `groups` it had read by then, since what follows an error is recovery (siunitx's
/// "Invalid number").
fn bounded(declared: Vec<ArgType>, seen: Vec<ArgType>, groups: Option<usize>) -> Vec<ArgType> {
    use ArgType::*;
    // A run that did not see a declared optional argument read the next mandatory one in its place.
    let unseen = |d: &ArgType, s: &ArgType| {
        matches!(d, Optional(_) | Star | TokenFlag(_) | Embellishment(_) | Delimited { required: false, .. })
            && matches!(s, Mandatory)
    };
    let mut seen = seen.into_iter().peekable();
    let mut items: Vec<ArgType> = declared
        .into_iter()
        .map(|d| match seen.next_if(|s| !unseen(&d, s)) {
            Some(s) if std::mem::discriminant(&s) == std::mem::discriminant(&d) => s,
            _ => d,
        })
        .collect();
    let group = |item: &ArgType| matches!(item, Mandatory);
    let read = items.iter().filter(|item| group(item)).count();
    let mut left = groups.map_or(usize::MAX, |n| n.saturating_sub(read));
    while left > 0
        && let Some(item) = seen.next()
    {
        left -= usize::from(group(&item));
        items.push(item);
    }
    items
}

pub fn raw_of(items: &[ArgType]) -> String {
    let mut raw = String::new();
    for item in items {
        match item {
            ArgType::Mandatory => raw.push('m'),
            ArgType::Star => raw.push('s'),
            ArgType::Optional(o) => match o.left_out.text() {
                Some(d) => raw.push_str(&format!("O{{{d}}}")),
                None => raw.push('o'),
            },
            ArgType::Until(d) if d == "{" => raw.push('l'),
            ArgType::Until(d) => raw.push_str(&format!("u{{{d}}}")),
            ArgType::Literal(text) => raw.push_str(&format!("‹{text}›")),
            ArgType::Keyword { word, value: Some(value) } => raw.push_str(&format!("[{word} ⟨{value}⟩]")),
            ArgType::Keyword { word, value: None } => raw.push_str(&format!("[{word}]")),
            ArgType::Quantity(value) if value == SWITCH => raw.push_str(value),
            ArgType::Quantity(value) => raw.push_str(&format!("⟨{value}⟩")),
            ArgType::TokenFlag(c) => raw.push_str(&format!("t{c}")),
            ArgType::Delimited { open, close, required, optional } => {
                let default = optional.left_out.text();
                let letter = match (required, default) {
                    (true, None) => 'r',
                    (true, Some(_)) => 'R',
                    (false, None) => 'd',
                    (false, Some(_)) => 'D',
                };
                raw.push_str(&format!("{letter}{open}{close}"));
                if let Some(d) = default {
                    raw.push_str(&format!("{{{d}}}"));
                }
            }
            ArgType::Embellishment(marks) => marks.iter().for_each(|(c, _)| raw.push_str(&format!("e{{{c}}}"))),
        }
    }
    raw
}

fn numbered(items: &[ArgType]) -> usize {
    (items.iter())
        .map(|i| match i {
            ArgType::Mandatory | ArgType::Optional(_) | ArgType::Delimited { .. } | ArgType::Until(_) => 1,
            ArgType::Embellishment(marks) => marks.len(),
            _ => 0,
        })
        .sum()
}

pub(crate) fn key_stored(analysis: &Analysis, prefix: &str) -> bool {
    if prefix.starts_with("pgfk@") || prefix.starts_with("key code > ") {
        return true;
    }
    let store = prefix.split_inclusive('@').next().unwrap_or_default();
    let setter = if store == "KV@" { "setkeys".to_string() } else { format!("{store}setkeys") };
    prefix.len() > store.len()
        && prefix.ends_with('@')
        && analysis.interner.lookup(&setter).is_some_and(|s| analysis.env.is_defined(s))
        && analysis.facts.defs.iter().filter(|def| def.mac.is_some()).any(|def| {
            analysis.interner.name(def.name).strip_prefix(prefix).is_some_and(|key| is_key(analysis, prefix, key))
        })
}

pub fn is_key(analysis: &Analysis, store: &str, key: &str) -> bool {
    !key.is_empty() && !key.contains('@') && !is_if_setter(analysis, store, key)
}

/// `\newif` setters are no keys: xkeyval's `\define@boolkey` makes `\ifKV@fam@key` beside `\KV@fam@key`, pgfkeys' `.is
/// if` likewise.
pub fn is_if_setter(analysis: &Analysis, store: &str, name: &str) -> bool {
    ["true", "false"].iter().any(|suffix| {
        name.strip_suffix(suffix).is_some_and(|stem| {
            analysis.interner.lookup(&format!("if{store}{stem}")).is_some_and(|s| analysis.env.is_defined(s))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_a_newer_text_made_stale_unwinds_whole() {
        let cell = std::sync::OnceLock::<u32>::new();
        let stale = Rc::new(Cell::new(false));
        let flag = stale.clone();
        let asked = abandonable(Box::new(move || flag.get()), || {
            *cell.get_or_init(|| {
                stale.set(true);
                loop {
                    crate::util::progress::pause();
                }
            })
        });
        assert!(asked.is_none());
        assert!(cell.get().is_none(), "a half answer was kept");
        assert_eq!(abandonable(Box::new(|| false), || 7), Some(7));
        assert!(!CONTEXT.with_borrow(|c| c.abandon.is_some()));
    }

    #[test]
    fn the_end_of_the_trials_time_leaves_the_answer() {
        let asked = abandonable(Box::new(|| false), || {
            let (stopped, over) = until(Some(std::time::Instant::now()), || {
                crate::util::progress::pause();
                abandon_if_stale();
                unwanted()
            });
            (stopped, over, unwanted())
        });
        assert_eq!(asked, Some((true, true, false)));
    }

    #[test]
    fn an_answer_taken_from_the_store_still_stands_on_the_index() {
        let dir = crate::util::TestDir::new("recalled");
        let mut cfg = Config::default();
        (cfg.load.format, cfg.texmf.kpsewhich) = (false, false);
        (cfg.cache.enabled, cfg.cache.answers, cfg.cache.dir) = (true, true, Some(dir.to_path_buf()));
        let analysis = Machine::analyze("\\def\\looks{}\\def\\plain{}", None, &cfg);
        for (name, asked_installation) in [("looks", true), ("plain", false)] {
            let sym = analysis.interner.lookup(name).expect("a name of the run");
            let reads = Some(Reads { syms: [sym.0].into_iter().collect(), asked_installation, ..Default::default() });
            let kept = Kept { found: (), reads, files: Vec::new(), steps: 0 };
            keep(&Base::of(&analysis, State::End), Ask::Math, (sym, State::End), Said::Math(false), &kept);
            let (_, back) = recalled(&analysis, Ask::Math, sym, State::End).expect("kept");
            assert_eq!(back.reads.expect("its names").asked_installation, asked_installation, "\\{name}");
        }
    }

    #[test]
    fn an_answer_serves_another_release_that_binds_its_names_alike() {
        let dir = crate::util::TestDir::new("releases");
        let source = concat!(
            "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 ",
            "\\def\\plain#1{#1}\\def\\asks#1{\\number\\pdftexversion #1}",
        );
        let of = |year: u32| {
            let mut cfg = Config::default();
            (cfg.load.format, cfg.texmf.kpsewhich, cfg.texlive.year) = (false, false, Some(year));
            (cfg.cache.enabled, cfg.cache.answers, cfg.cache.dir) = (true, true, Some(dir.to_path_buf()));
            let analysis = Machine::analyze(source, None, &cfg);
            (cfg, analysis)
        };
        let (_cfg, analysis) = of(2026);
        for (name, asked) in [("plain", false), ("asks", true)] {
            let sym = analysis.interner.lookup(name).expect("a name of the run");
            probe(&analysis, sym, State::End).expect("what it takes");
            let probes = crate::util::lock(&analysis.probes);
            let reads = probes[&(sym, State::End)].reads.as_ref().expect("its reads");
            assert_eq!(reads.asked_installation, asked, "\\{name}");
        }
        let (_cfg, older) = of(2023);
        let sym = older.interner.lookup("plain").expect("a name of the run");
        assert!(recalled(&older, Ask::Takes, sym, State::End).is_some(), "asked anew");
        let sym = older.interner.lookup("asks").expect("a name of the run");
        assert!(recalled(&older, Ask::Takes, sym, State::End).is_none(), "another release's answer");
    }
}
