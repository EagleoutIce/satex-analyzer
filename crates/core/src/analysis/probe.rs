//! What a command takes, found by running it. A sandbox copy of the machine
//! reads the command followed by probe characters; what the main loop does
//! not typeset is the command's. Runs offering `*`, `[P]` or nothing before a
//! row of `X`s tell a star, an optional and a mandatory argument apart, whatever
//! reads them (`\@ifstar`, `\@testopt`, ltcmd, a parameter text, a primitive).

use super::answers::{Asked as Ask, Said};
use crate::analysis::machine::{Analysis, Machine};
use crate::project::config::{Config, Limits};
pub(crate) use crate::project::overlay::Read;
use crate::project::overlay::{Asked, logged};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::engine::tex::{ArgSpec, ArgType, FileId, LeftOut, Optional, Span, Sym, Token};

/// Runs' worth of tokens one question may read (each run up to `limits.probe_steps`), plus one run.
const QUESTION_RUNS: u64 = 8;

/// Set while a request waits for the engine: [`background`] probes stop, and what they found is not kept.
pub static WANTED: AtomicBool = AtomicBool::new(false);

static STOPPING: AtomicBool = AtomicBool::new(false);

/// What the work under way on this thread is: what may stop its probes early.
#[derive(Default)]
struct Context {
    /// Nobody waits for it: [`background`].
    background: bool,
    /// When the lint's run began: its probes share `limits.seconds` rather than each starting afresh.
    started: Option<std::time::Instant>,
    /// Whether the run is no longer wanted (a newer edit came): [`cancellable`].
    cancel: Option<Rc<dyn Fn() -> bool>>,
    /// A stale [`cancel`](Context::cancel) unwinds the work whole: [`abandonable`].
    abandon: bool,
    /// The trial documents it wants are left to a later pass: [`leaving_trials`].
    leave: bool,
}

thread_local! {
    static CONTEXT: std::cell::RefCell<Context> = std::cell::RefCell::new(Context::default());
    static POLLS: Cell<u32> = const { Cell::new(0) };
}

/// `f` in the context `set` makes of this thread's, restored after.
fn within<T>(set: impl FnOnce(&mut Context), f: impl FnOnce() -> T) -> T {
    struct Restore(Option<Context>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CONTEXT.set(self.0.take().unwrap_or_default());
        }
    }
    let mut inner = CONTEXT.with_borrow(|c| Context { cancel: c.cancel.clone(), ..*c });
    set(&mut inner);
    let _restore = Restore(Some(CONTEXT.replace(inner)));
    f()
}

pub fn run_started() -> Option<std::time::Instant> {
    CONTEXT.with_borrow(|c| c.started)
}

/// `f`, its probes held to the time budget of the run begun at `started`.
pub fn within_run<T>(started: Option<std::time::Instant>, f: impl FnOnce() -> T) -> T {
    within(|c| c.started = started, f)
}

/// `f` run as work nobody waits for: `None` when a request came first.
pub fn background<T>(f: impl FnOnce() -> T) -> Option<T> {
    within(
        |c| c.background = true,
        || {
            let out = f();
            (!preempted()).then_some(out)
        },
    )
}

/// `f`, stopped at its next budget check once `cancelled` says so; also whether it was.
/// Its leftovers are no analysis: the caller drops them.
pub fn cancellable<T>(cancelled: Box<dyn Fn() -> bool>, f: impl FnOnce() -> T) -> (T, bool) {
    within(
        |c| c.cancel = Some(cancelled.into()),
        || {
            let out = f();
            (out, stale())
        },
    )
}

/// `f`, which a newer text stops only after `grace`: what it makes serves that text too.
pub(crate) fn outlasting<T>(grace: std::time::Duration, f: impl FnOnce() -> T) -> T {
    let began = std::time::Instant::now();
    let later = |cancel: Rc<dyn Fn() -> bool>| -> Rc<dyn Fn() -> bool> {
        Rc::new(move || began.elapsed() >= grace && cancel())
    };
    within(|c| c.cancel = c.cancel.take().map(later), f)
}

/// `f`, whose trial documents not made yet are left: a later pass makes them.
pub fn leaving_trials<T>(f: impl FnOnce() -> T) -> T {
    within(|c| c.leave = true, f)
}

pub fn leaves_trials() -> bool {
    CONTEXT.with_borrow(|c| c.leave)
}

/// What unwinds a request [`abandonable`] once a newer text made it stale.
pub struct Abandoned;

/// `f`, a question nobody waits for: `None` once `cancelled` says a newer text came, and not begun if it already does.
/// It unwinds at its next budget check or pause rather than returning a half answer, so no cache keeps one
/// (a `OnceLock` whose init unwinds stays empty), and the newer text's run starts at once.
pub fn abandonable<T>(cancelled: Box<dyn Fn() -> bool>, f: impl FnOnce() -> T) -> Option<T> {
    // stale before it began: not begun
    if cancelled() {
        return None;
    }
    let set = |c: &mut Context| (c.cancel, c.abandon) = (Some(cancelled.into()), true);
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

/// `f`, a question about `sym`, left at its next budget check once the time the answer has is over
/// ([`crate::util::progress::late`]): then `None`, and the idle work ends it ([`Sandboxes::left`]).
pub fn in_time<T>(analysis: &Analysis, sym: Sym, f: impl FnOnce() -> T) -> Option<T> {
    if !crate::util::progress::timed() {
        return Some(f());
    }
    let outer = CONTEXT.with_borrow(|c| c.cancel.clone());
    let over = move || crate::util::progress::late() || outer.as_ref().is_some_and(|c| c());
    let found = abandonable(Box::new(over), f);
    if found.is_none() {
        let mut left = crate::util::lock(&analysis.sandboxes.left);
        left.retain(|s| *s != sym);
        left.push(sym);
    }
    found
}

/// Hands `new` the questions `old` left.
pub fn carry_left(old: &Analysis, new: &Analysis) {
    let left = std::mem::take(&mut *crate::util::lock(&old.sandboxes.left));
    let names = left.into_iter().filter_map(|sym| new.interner.lookup(old.interner.name(sym)));
    crate::util::lock(&new.sandboxes.left).extend(names);
}

/// Unwinds an [`abandonable`] question that went stale. `resume_unwind` runs no panic hook.
pub fn abandon_if_stale() {
    if CONTEXT.with_borrow(|c| c.abandon) && stale() {
        std::panic::resume_unwind(Box::new(Abandoned));
    }
}

/// `f`, a request answered in another work's pause: that work's background, deadline and cancellation do not apply.
pub fn apart<T>(f: impl FnOnce() -> T) -> T {
    within(|c| *c = Context::default(), f)
}

fn stale() -> bool {
    CONTEXT.with_borrow(|c| c.cancel.clone()).is_some_and(|c| c())
}

/// Whether the work under way may be stopped from this thread alone: none of it goes to others.
pub fn held_here() -> bool {
    CONTEXT.with_borrow(|c| c.background || c.cancel.is_some())
}

/// Whether a run that ended now may have been stopped as unwanted: what it says is nobody's to keep.
pub fn unwanted() -> bool {
    preempted() || stale()
}

/// Budget checks per call of [`cancellable`]'s test, which may call out of the wasm module.
const POLL_EVERY: u32 = 16;

/// Asked at budget checks; every [`POLL_EVERY`]th asks whether the run was cancelled.
pub(crate) fn run_cancelled() -> bool {
    let n = POLLS.get().wrapping_add(1);
    POLLS.set(n);
    let stale = n.is_multiple_of(POLL_EVERY) && stale();
    if stale {
        abandon_if_stale();
    }
    stale
}

/// Stops every run at its next budget check (the server's `exit`).
pub fn stop_all() {
    STOPPING.store(true, Ordering::Relaxed);
}

/// The process exits, or a request waits and this is [`background`] work.
pub(crate) fn preempted() -> bool {
    STOPPING.load(Ordering::Relaxed) || (CONTEXT.with_borrow(|c| c.background) && WANTED.load(Ordering::Relaxed))
}

/// Whether the probes' findings are whole, nothing having stopped them early. Only then are they cached.
pub fn whole(cfg: &Config) -> bool {
    !preempted() && !past_run_deadline(cfg) && !stale()
}

/// Tokens the runs of one question read so far, and what they may read ([`QUESTION_RUNS`]).
struct Spent {
    read: Cell<u64>,
    budget: u64,
    /// The budget is a share of a rule's ([`shares`]).
    shared: bool,
}

impl Spent {
    /// The tokens of one question, or the `share` it has of a rule's where that is less.
    fn within(cfg: &Config, share: u64) -> Self {
        let whole = Spent::of(cfg);
        if share < whole.budget { Spent { budget: share, shared: true, ..whole } } else { whole }
    }

    /// What the next run may read, of a share: its end is as strict as the share's.
    fn cap(&self) -> u64 {
        if self.shared { self.budget.saturating_sub(self.read.get()) } else { u64::MAX }
    }

    fn of(cfg: &Config) -> Self {
        Spent { read: Cell::new(0), budget: QUESTION_RUNS * cfg.limits.probe_steps, shared: false }
    }

    /// What `run` watched, unless the question has read its tokens.
    fn run(&self, run: impl FnOnce() -> Option<Watch>) -> Option<Watch> {
        // many short runs read few tokens each: a server answers between them
        crate::util::progress::pause();
        if self.read.get() >= self.budget || preempted() {
            return None;
        }
        let watch = run()?;
        crate::util::work::add("probe token", watch.steps);
        self.read.set(self.read.get() + watch.steps);
        Some(watch)
    }

    /// Charges a run made before, of `steps`; whether the question has the tokens for it.
    fn again(&self, steps: u64) -> bool {
        let left = self.read.get() < self.budget;
        self.read.set(self.read.get() + if left { steps } else { 0 });
        left
    }
}
/// Mandatory arguments offered. TeX's parameter texts stop at nine (The TeXbook, chapter 20), so reading all of them means reading on.
const TAIL: usize = 10;
/// One mandatory argument as a call writes it: a group reads the same to an undelimited parameter, a verbatim reader and a box.
const ARG: &str = "{X}";
/// Arguments looked for, star and optional ones included.
const MAX_ITEMS: usize = 12;
/// Macro arguments one run remembers, for finding a default.
const MAX_BOUND: usize = 4096;

/// A probed signature. `complete` is false where the probe could not tell what follows the items.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Probed {
    pub spec: ArgSpec,
    pub complete: bool,
    /// The `\errmessage` raised when called with no optional arguments, as `\usepackage` does once the document has begun.
    pub error: Option<String>,
    /// Other forms a call may take where an item leads elsewhere: a star's own arguments (`\@ifstar\a\b`),
    /// or the text read when an optional argument is left out (`\b` delimited).
    pub forms: Vec<ArgSpec>,
    /// An environment's reading ended at a grab of its body up to `\end` (`\collect@@body`, xparse `+b`):
    /// the items are `\begin` reads, the body is none of them.
    pub body: bool,
    /// The items a primitive reads straight from the call, by place: no braces may hold them (`\let`). One a macro's
    /// own parameter took may stand in a group (`\newcommand{\x}`).
    pub bare: Vec<usize>,
}

impl Probed {
    /// Whether the call raised an error before it read anything: what it read after is the recovery's, and says
    /// nothing of what the command takes (`\caption` outside a float gobbles one group).
    pub fn refused(&self) -> bool {
        self.error.is_some()
    }

    /// The items where they are all a call reads.
    pub fn whole(self) -> Option<Vec<ArgType>> {
        (self.complete && !self.refused()).then_some(self.spec.items)
    }
}

/// One macro argument a probe run bound: its probe characters, or its text when it has none.
#[derive(Clone, Debug)]
pub struct Bound {
    pub mac: Sym,
    pub call: usize,
    pub param: usize,
    pub positions: Vec<usize>,
    /// `None` where the text cannot be typed. Of an argument with one probe character, what surrounds it.
    pub text: Option<String>,
    /// It is ltcmd's marker for no value (`\c_novalue_tl`).
    pub no_value: bool,
}

/// What a parameter text wanted where the probe offered something else (tex.web §§ 392, 398).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// Required text: `\def\a x#1{…}` called without the `x`.
    Literal,
    /// A delimiter the argument starting here runs to, which never came.
    Until,
    /// The `{` a `#{` parameter text ends with.
    Group,
}

/// The first place a probe run failed a parameter text: the probe character's offset and the wanted text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Demand {
    pub at: usize,
    pub text: String,
    pub want: Want,
}

/// What a sandbox run watches: the probe file, the first of its characters the main loop took, and the macro arguments bound.
#[derive(Clone)]
pub struct Watch {
    pub(crate) file: FileId,
    pub(crate) sym: Sym,
    pub demand: Option<Demand>,
    /// Names `\let` or `\futurelet` to a probe character, by its offset.
    peeked: crate::fixed::HashMap<Sym, usize>,
    /// Whether a lookahead saw a probe character.
    ahead: bool,
    /// What the command looks for at a peeked probe character, compared by `\ifx`
    /// (`\@ifnextchar`, ltcmd's `t`, `d`, `e`), by offset.
    pub looked_for: Vec<(usize, char)>,
    /// What TeX's scanners read a probe character as, by offset: a keyword
    /// (`to`, `plus`, `=`) or a quantity (`number`, `dimen`, `glue`).
    pub scanned: Vec<(usize, String)>,
    /// Probe characters some macro took as part of a delimited argument.
    pub delimited: Vec<usize>,
    /// How many errors the run raised.
    pub errors: usize,
    pub reached: Option<usize>,
    /// Reached inside a list the command opened (a box), not the main loop's group.
    pub boxed: bool,
    pub exhausted: bool,
    /// One past the last probe character a parameter text took (tex.web § 391): read, whatever its macro does with
    /// it. The main loop meets it only given back.
    pub(crate) taken: usize,
    /// How deep in a math field the command took the main loop reads (tex.web § 1151 `scan_math`).
    pub(crate) operand: Option<i32>,
    /// Probe characters read when the budget cut the run: a lower bound.
    pub read: usize,
    /// The first error came before a probe character was read: what is read after it is the recovery's.
    pub early: bool,
    /// The run ended where the probed conditional's test did: what it read are tokens, never a group.
    pub(crate) tested: bool,
    /// Tokens the sandbox read up to the end of this run.
    pub steps: u64,
    pub error: Option<String>,
    /// The engine's errors the run raised, each flagged certain if no approximation was on the way ([`call_fault`]).
    pub raised: Vec<(String, bool)>,
    /// The run left the probe name a conditional (`\newif\ifP` made it one).
    pub switch: bool,
    raw: Vec<(Sym, usize, usize, Vec<Token>)>,
    calls: usize,
    pub bound: Vec<Bound>,
}

impl Watch {
    pub(crate) fn new(file: FileId, sym: Sym) -> Self {
        Watch {
            file,
            sym,
            demand: None,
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
            raised: Vec::new(),
            switch: false,
            raw: Vec::new(),
            calls: 0,
            bound: Vec::new(),
        }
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

    /// `text` is `None` for tokens no call can write.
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

/// Which state of the run a probe starts from.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum State {
    /// The end of the run.
    End,
    /// Its end, inside an environment that takes the call ([`takes`]).
    Inside,
    /// Its end, inside this one environment.
    Within(Sym),
    /// `\begin{document}`.
    Preamble,
    /// The document's start: the format's meanings.
    Start,
}

impl State {
    /// Which sandbox it starts from: the end's, `\begin{document}`'s or the start's.
    pub(super) fn starts(self) -> usize {
        match self {
            State::End | State::Inside | State::Within(_) => 0,
            State::Preamble => 1,
            State::Start => 2,
        }
    }

    /// The bindings and category codes `analysis` kept of it.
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

/// What is known of `sym` at `at` without a run: an answer kept, or that there is none to ask for.
fn known(analysis: &Analysis, sym: Sym, at: State) -> Option<Option<Probed>> {
    // A name of the document's own is none yet at a state before its definition, and one an environment makes is none
    // after it (TikZ's `\\node`): that says nothing of it.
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

/// What an earlier run's trial said ([`super::answers`]), with what it stands on.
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

/// Keeps `said` for the runs to come, unless a limit cut the work.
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

/// What `sym` takes at state `at`, computed once per name and view.
pub fn probe(analysis: &Analysis, sym: Sym, at: State) -> Option<Probed> {
    known(analysis, sym, at).unwrap_or_else(|| probe_on(analysis, sym, &Base::of(analysis, at)))
}

/// [`probe`] in copies of `base`.
fn probe_on(analysis: &Analysis, sym: Sym, base: &Base) -> Option<Probed> {
    probe_within(analysis, sym, base, u64::MAX).and_then(|kept| kept.found)
}

/// [`probe_on`] by calls that read fewer than `share` tokens together; `None` where they read as many. An answer
/// known from before counts what it cost then, so whether it is known changes nothing.
fn probe_within(analysis: &Analysis, sym: Sym, base: &Base, share: u64) -> Option<Found> {
    let fits = |kept: &Found| kept.steps < share;
    if let Some(found) = known(analysis, sym, base.at) {
        let kept = crate::util::lock(&analysis.probes).get(&(sym, base.at)).cloned();
        return Some(kept.unwrap_or(Kept { found, reads: None, files: Vec::new(), steps: 0 })).filter(fits);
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

/// The sandboxes of a run, one a state, made when first asked and kept with it: an answer asks many commands, and
/// making one costs as much as many calls. Each call goes on a copy, so no answer hangs on what was asked before it.
#[derive(Default)]
pub struct Sandboxes {
    /// What the answers kept of other runs are asked by ([`super::answers`]).
    pub(crate) asks: super::answers::Asks,
    /// How many were made.
    pub count: std::sync::Mutex<u32>,
    /// The names a question had no time for ([`in_time`]).
    pub left: std::sync::Mutex<Vec<Sym>>,
    /// What calls with nothing after them raised, alone or in an environment ([`probe_bare_error`]), and their tokens.
    bare: BareCalls,
    cfg: std::sync::OnceLock<&'static Config>,
    /// Which commands need math ([`needs_math`]), `None` where a run could not say.
    math: std::sync::Mutex<crate::fixed::HashMap<Sym, Kept<Option<bool>>>>,
    /// The document's body inside a paragraph and inside a formula ([`Base::inside`]).
    bodies: [std::sync::OnceLock<Option<Body>>; 2],
    /// At the end, `\begin{document}` and the document's start, each with what making it read.
    made: [std::sync::OnceLock<Made>; 3],
}

/// A machine, if its start ran, and what making it read.
type Made = (Option<Box<Machine<'static>>>, Vec<Read>);

/// A machine to call commands on, with what getting there read.
type Body = (Box<Machine<'static>>, Reads, Vec<Read>);

type BareCalls = std::sync::Mutex<crate::fixed::HashMap<(Sym, Option<Sym>), Kept<(Option<String>, u64)>>>;

/// A copy of a run makes its own.
impl Clone for Sandboxes {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// One state of a run, to call commands at.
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
        // an answer stands on what the sandbox read, too, whoever had it made
        made.get().into_iter().for_each(|(_, reads)| crate::project::overlay::logged_again(reads));
        let make = || logged(|| Machine::sandbox(self.cfg, self.analysis, self.at).map(Box::new));
        Some(crate::util::progress::built(made, make).0.as_ref()?.beside())
    }

    /// The document's body once it has read `text`.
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

    /// The body inside a paragraph, or inside a formula of it, kept with the run.
    fn inside(&self, math: bool) -> Option<&'b Body> {
        let text = if math { "x$" } else { "x" };
        crate::util::progress::built(&self.analysis.sandboxes.bodies[usize::from(math)], || self.body(text)).as_ref()
    }
}

/// [`sandbox_config`] of `base`, kept for good as a kept sandbox holds it: equal settings are one, so an edit's run
/// takes no more memory.
fn settled(base: &Config) -> &'static Config {
    static KEPT: std::sync::Mutex<std::collections::BTreeMap<String, &'static Config>> =
        std::sync::Mutex::new(std::collections::BTreeMap::new());
    // where they were read from is not in their text
    let text = |c: &Config| format!("{:?} {}", c.source, serde_json::to_string(c).unwrap_or_default());
    let key = text(base) + &base.user.as_deref().map(text).unwrap_or_default();
    crate::util::lock(&KEPT).entry(key).or_insert_with(|| Box::leak(Box::new(sandbox_config(base))))
}

/// The names a probe's runs read. Its answer holds in a later run that binds them all alike.
#[derive(Clone, Debug, Default)]
pub struct Reads {
    /// Names the analysis has.
    syms: crate::fixed::HashSet<u32>,
    /// Those read by their kind ([`crate::engine::env::Env::kind`]), as each token a definition takes is: whether it is
    /// `\outer`.
    kinds: crate::fixed::HashSet<u32>,
    /// Names the probe made up, undefined in the analysis (`\csname`).
    made: std::collections::BTreeSet<String>,
    /// Whether they asked the installation.
    asked_installation: bool,
}

impl Reads {
    /// Adds what `machine` read since it noted its reads ([`Machine::note_reads`]), over `analysis`' names.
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

/// An answer with all it was read from.
#[derive(Clone, Debug)]
pub struct Kept<T> {
    pub found: T,
    /// The names; `None` where it also rests on more than bindings.
    reads: Option<Reads>,
    /// The files its runs read or looked for (`\openin`).
    files: Vec<Read>,
    /// The tokens those runs read, for a question with a share of a rule's ([`shares`]).
    steps: u64,
}

impl Kept<()> {
    fn of<T>(self, found: T) -> Kept<T> {
        Kept { found, reads: self.reads, files: self.files, steps: self.steps }
    }
}

/// What a name's probe kept.
pub type Found = Kept<Option<Probed>>;

/// Hands `new` each answer of `old` whose names `new` binds alike at the state it was asked of.
pub fn carry_ends(old: &Analysis, new: &Analysis) {
    // all a sandbox starts from beside the bindings and category codes ([`Machine::sandbox`])
    if !new.interner.holds(&old.interner) || old.document_depth != new.document_depth {
        return;
    }
    let Some(standing) = Standing::between(old, new) else { return };
    let bindings = [State::End, State::Preamble, State::Start].map(|at| {
        let ((was, codes), (is, now)) = (at.bindings(old)?, at.bindings(new)?);
        let differs = || is.bound_otherwise(was).into_iter().collect::<crate::fixed::HashSet<u32>>();
        (codes == now).then(|| {
            let differs = differs();
            let by_kind = |s: &&u32| is.kind(**s).is_none_or(|k| was.kind(**s) != Some(k));
            let kinds = differs.iter().filter(by_kind).copied().collect::<crate::fixed::HashSet<u32>>();
            (differs, kinds, is)
        })
    });
    let rebound = std::cell::RefCell::new(std::collections::BTreeSet::new());
    standing.hand(old, new, |at, reads| {
        // which environments the document's text has tried is no name's to say
        let Some((differs, kinds, env)) = bindings[at.starts()].as_ref().filter(|_| at != State::Inside) else {
            return false;
        };
        let undefined = |name: &String| new.interner.lookup(name).is_none_or(|s| env.peek(s.0).is_none());
        let alike = |r: &Reads| differs.is_disjoint(&r.syms) && kinds.is_disjoint(&r.kinds);
        let stands = reads.is_some_and(|r| alike(r) && r.made.iter().all(undefined));
        if let Some(reads) = reads.filter(|_| !stands && new.settings.verbose >= 2) {
            rebound
                .borrow_mut()
                .extend(reads.syms.intersection(differs).map(|s| new.interner.name(Sym(*s)).to_string()));
        }
        stands
    });
    const SHOWN: usize = 12;
    let rebound: Vec<String> = rebound.into_inner().into_iter().take(SHOWN).collect();
    if !rebound.is_empty() {
        crate::util::progress::note!("satex: probes made anew, as the edit bound otherwise: {}", rebound.join(" "));
    }
}

/// Which answers of one run may stand in the next: none where the settings or the trees differ, else those whose
/// files hold what they held, each file looked up once.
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

    /// Hands `new` the answers of `old` that `bound` takes too: by state, and what they read.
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

/// Hands `new`, `old` but for typeset text, the answers whose files hold what they held.
pub(crate) fn carry_all(old: &Analysis, new: &Analysis) {
    if let Some(standing) = Standing::between(old, new) {
        standing.hand(old, new, |_, _| true);
    }
}

/// Keeps `found` under `key`. One cut by a lint's deadline is no answer for a later hover.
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

/// The states before the run's end a command may read its arguments in: only the preamble's (`\@onlypreamble` makes it
/// an error at `\begin{document}`), or only the document's first line (`\documentclass`, an error once it ran).
pub const EARLIER: [State; 2] = [State::Preamble, State::Start];

/// What a command refused at the run's end read before it, `ask`ed of each state of [`EARLIER`]: the fullest reading.
/// Once the class is read `\documentclass` is an error that takes a group, and `\LoadClassWithOptions` ends in one.
pub(crate) fn earlier(ask: impl FnMut(State) -> Option<Probed>) -> Option<Probed> {
    let read = EARLIER.into_iter().filter_map(ask).filter(|p| p.complete && !p.refused());
    read.reduce(|a, b| if b.spec.items.len() > a.spec.items.len() { b } else { a })
}

/// What a call of `sym` reads: the one routine every caller asks, worked out now. [`probe`] at the run's end. For a
/// command that raises an error before reading anything, the one at a state before it ([`EARLIER`]), else (`\caption`
/// outside a float) the first complete probe inside an environment whose code shares the rarest part of its reach.
/// Kept beside the bare one, whose answer a later question gets as before.
pub fn takes(analysis: &Analysis, sym: Sym) -> Option<Probed> {
    if let Some(found) = known(analysis, sym, State::Inside) {
        return found;
    }
    let bare = probe(analysis, sym, State::End);
    if !bare.as_ref().is_some_and(Probed::refused) {
        return bare;
    }
    if let Some(before) = earlier(|at| probe(analysis, sym, at)) {
        return Some(before);
    }
    let base = Base::of(analysis, State::Inside);
    // each kept with what it read, so the next run asks only which environments to try ([`carry_ends`])
    let inside = |env| {
        let at = State::Within(env);
        let found = probe_on(analysis, sym, &Base { at, ..base }).filter(|p| p.complete && !p.refused());
        let files = crate::util::lock(&analysis.probes).get(&(sym, at)).map(|kept| kept.files.clone());
        crate::project::overlay::logged_again(&files.unwrap_or_default());
        found
    };
    // where the document calls it first, then the closest by code
    let tried = || called_in(analysis, sym).into_iter().chain(rare_environments(analysis, sym));
    // An environment where the call raises the same error lets nobody call it: one run says so, before the many of a
    // trial. So the trials go to the first that do, however far down the order they stand (`figure` for `\caption`
    // in a document without a float, where no run recorded what `\@float` defines).
    let refusal = bare.as_ref().and_then(|b| b.error.clone());
    let spent = Spent::of(base.cfg);
    let refuses = |env: &Sym| {
        let raised = probe_bare_error(&base, sym, Some(*env), &spent);
        raised.is_some() && raised.as_deref().and_then(|e| e.lines().next()).map(str::trim) == refusal.as_deref()
    };
    let callable = || tried().filter(|env| !refuses(env));
    let (found, files) = logged(|| callable().take(analysis.settings.limits.probe_contexts).find_map(inside));
    // nowhere to call it: the refusal is the answer
    let found = found.or(bare);
    // which environment answers is the document's to say, not the names'
    remember(
        &analysis.probes,
        base.cfg,
        (sym, State::Inside),
        Kept { found: found.clone(), reads: None, files, steps: 0 },
    );
    found
}

/// What one of `n` commands a lint rule calls may read, of the rule's `limits.rule_steps`. An even part, not what the
/// others left: so an answer hangs on nothing asked before it.
fn shares(cfg: &Config, n: usize) -> u64 {
    cfg.limits.rule_steps / n.max(1) as u64
}

const SHARED: &str = "limits.rule_steps, shared by all such commands, stopped its trial calls";

/// How deep [`told`] follows the commands a text calls.
const TOLD_DEPTH: u8 = 8;
/// How many tokens it looks at, over all of them.
const TOLD_TOKENS: u32 = 4096;

/// How many arguments a call of `sym` reads as its definition tells: those of its parameter text, and what the last
/// command of its text still lacks there. `None` where a command on the way may read otherwise, which only a call
/// shows. An expl3 function of a library reads what its name says (interface3, "Naming conventions").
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

/// How many arguments the last command of `text` lacks in it. `types`: the argument types in the name of the function
/// whose text it is.
fn lacks(analysis: &Analysis, text: &[Token], types: &str, depth: u8, left: &Cell<u32>) -> Option<u8> {
    use crate::engine::tex::{Catcode, Meaning, Tok, expl3_arity};
    let own =
        |sym| analysis.defs_of(sym).last().is_some_and(|&i| analysis.project_file(analysis.facts.defs[i].span.file));
    let named = |sym| expl3_arity(analysis.interner.name(sym));
    let reads = |sym: Sym| match (named(sym), analysis.env.meaning(sym)) {
        (_, Meaning::Char(_, Catcode::Letter | Catcode::Other | Catcode::Space)) => Some(0),
        // no command yet, or any: its name tells nothing
        (_, Meaning::Undefined | Meaning::Unknown) => None,
        // a name built of an argument may be any command (`\use:c`)
        (Some(_), _) if analysis.interner.name(sym).rsplit(':').next()?.contains('c') => None,
        (Some(n), _) if !own(sym) => Some(n),
        (_, Meaning::Macro(_)) => told_to(analysis, sym, depth, left),
        _ => None,
    };
    // A parameter without braces is as many arguments as its text has (`#1` of `{a}{b}`): one only for the type `N`.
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
                // an argument may be run last, where what it lacks is read from behind the call
                lacks(analysis, &text[from..at - 1], types, depth.checked_sub(1)?, left).filter(|&n| n == 0)
            }
            Tok::Param(n) => {
                loose |= lacking > 0 && !single(n);
                Some(0)
            }
            Tok::Chr(_, Catcode::Letter | Catcode::Other) => Some(0),
            // a variable given to a command is no call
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
    /// The names whose trials an answer shows ([`showing`]); without a set, any that is kept.
    static SHOWN: std::cell::RefCell<Option<crate::fixed::HashSet<Sym>>> = const { std::cell::RefCell::new(None) };
}

/// While `f` answers, [`taken`] and [`known_math`] know the trials of `syms` alone, those the answer asked for: what an
/// earlier command kept of others is no part of it, so it is the same whatever ran before.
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

/// The answer being [`showing`] asks for `sym` too: its later rows may show it.
pub fn show(sym: Sym) {
    SHOWN.with_borrow_mut(|shown| _ = shown.as_mut().map(|all| all.insert(sym)));
}

fn shown(sym: Sym) -> bool {
    SHOWN.with_borrow(|shown| shown.as_ref().is_none_or(|all| all.contains(&sym)))
}

/// [`takes`] as far as it is worked out, with no run: `None` while it is not known yet, which is never "takes
/// nothing".
pub fn taken(analysis: &Analysis, sym: Sym) -> Option<Option<Probed>> {
    if !shown(sym) {
        return None;
    }
    if let Some(found) = known(analysis, sym, State::Inside) {
        return Some(found);
    }
    let bare = known(analysis, sym, State::End)?;
    if !bare.as_ref().is_some_and(Probed::refused) {
        return Some(bare);
    }
    let before: Option<Vec<_>> = EARLIER.into_iter().map(|at| known(analysis, sym, at)).collect();
    earlier(|at| before.as_ref()?[EARLIER.iter().position(|e| *e == at)?].clone()).map(Some)
}

/// [`takes`] of each of `syms` in turn, for answers nobody waits for: a pause between two, where a request is served
/// or newer work takes over ([`abandonable`]). What is worked out stays.
pub fn work_out(analysis: &Analysis, syms: impl IntoIterator<Item = Sym>) {
    for sym in syms {
        if taken(analysis, sym).is_none() {
            takes(analysis, sym);
        }
        crate::util::progress::pause();
    }
}

/// What `\begin{env}` reads, `sym` being `\env`: its call's answer at the run's end, read up to the body. One refused
/// before its body (`alignedat` outside math) is asked where it can be called.
pub fn begun(analysis: &Analysis, sym: Sym) -> Option<Probed> {
    let called = probe(analysis, sym, State::End);
    match called.as_ref().is_some_and(|p| p.refused() && !p.body) {
        true => takes(analysis, sym),
        false => called,
    }
}

/// [`begun`] as far as it is kept, with no run: `None` while it is not known.
pub fn begun_known(analysis: &Analysis, sym: Sym) -> Option<Option<Probed>> {
    match known(analysis, sym, State::End)? {
        Some(p) if p.refused() && !p.body => taken(analysis, sym),
        called => Some(called),
    }
}

/// The innermost environments the document's calls of `sym` stand in: each call's place inside its file's `\begin`/`\end` pairs.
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

/// Environments whose code sets up what `sym` reads: names their reach defines (`\@float` defines `\@captype`)
/// or calls `sym`'s reach expands, weighted by how few environments reach them, so common machinery (`\@ifnextchar`) counts little.
fn rare_environments(analysis: &Analysis, sym: Sym) -> Vec<Sym> {
    // and the names a reach's texts name without calling them (`\ifx\@captype\@undefined`, `\def\@captype`)
    let named = |reach: &crate::fixed::HashSet<Sym>| -> Vec<Sym> {
        (reach.iter())
            .filter_map(|&m| analysis.env.meaning(m).as_macro().cloned())
            .flat_map(|m| m.replacement_text.iter().filter_map(|t| t.cs()).collect::<Vec<_>>())
            .collect()
    };
    let mut reach = closure(analysis, sym);
    reach.extend(named(&reach));
    // the names each macro defines while it expands (`via`)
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
            // an environment no run entered defines nothing on record: its texts say what it would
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

/// The environments sharing something, the most first, then by name.
fn by_shared<T: Ord + Default + Copy>(analysis: &Analysis, shared: impl Iterator<Item = (T, Sym)>) -> Vec<Sym> {
    let mut ranked: Vec<(T, Sym)> = shared.filter(|&(shared, _)| shared > T::default()).collect();
    ranked.sort_by_key(|&(shared, env)| (std::cmp::Reverse(shared), analysis.interner.name(env).to_string()));
    ranked.into_iter().map(|(_, env)| env).collect()
}

/// What `sym`'s braced arguments are, for a command the run never called: one probe call with a marker in each argument,
/// and what the code made of the text around each marker: an occurrence (`\ref{m}` reads the label `m`), a load or a file
/// looked for and not found (`\usetikzlibrary{m}` looks for `tikzlibrarym.code.tex`), or a color looked up. Cached per analysis.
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
        // a citation shows only once what the call wrote is set against what it read
        crate::analysis::observe::relate(&mut machine);
        let facts = &machine.out.facts;
        let keys = (facts.occurrences.iter().map(|o| (o.key.as_str(), RoleKind::Occ(o.kind))))
            .chain(facts.loads.iter().map(|l| (l.name.as_str(), RoleKind::Load(l.kind))))
            .chain(facts.absent.iter().map(|a| (a.as_str(), RoleKind::Load(LoadKind::Conditional))))
            .chain(facts.color_uses.iter().map(|u| (u.name.as_str(), RoleKind::Type(Ty::Key(KeyKind::Color)))))
            // A color the call defines (`\colorlet`, `\definecolor`): a name, no declared key.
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

/// Whether a call of `sym` looks an argument's text up as a key: one probe call with a marker there, after `groups`
/// (the call's arguments before it), and whether the code formed a key store's name of it
/// ([`key_stored`]). Keys are offered on that evidence alone: a call that runs out of steps before it forms one (a
/// long body that reads nothing) shows none. True where there is no call to make: no macro (TikZ's `\fill` is one only
/// inside a picture, the kernel's is a length).
pub fn reads_keys(analysis: &Analysis, sym: Sym, groups: &str, open: char) -> bool {
    use crate::analysis::roles::{KeyKind, Role, RoleKind, Ty};
    const MARKER: &str = "satexprobekey";
    if analysis.env.meaning(sym).as_macro().is_none() {
        return true;
    }
    let close = if open == '[' { ']' } else { '}' };
    let text = format!("{groups}{open}{MARKER}{close}{}", "{x}".repeat(TAIL));
    let name = format!("{}{text}", analysis.interner.name(sym));
    if let Some(found) = crate::util::lock(&analysis.probed_roles).get(&name).cloned() {
        return !found.is_empty();
    }
    let base = Base::of(analysis, State::End);
    let Some(mut machine) = base.copy() else { return true };
    let watch = machine.run_probe(sym, &text);
    let names = &machine.out.interner;
    let store = (analysis.interner.len() as u32..names.len() as u32).find_map(|i| {
        let (prefix, suffix) = names.name(Sym(i)).split_once(MARKER)?;
        key_stored(analysis, prefix).then(|| (prefix.to_string(), suffix.to_string()))
    });
    let kind = RoleKind::Type(Ty::Key(KeyKind::Option));
    let found: Vec<Role> = store.map(|(prefix, suffix)| Role { arg: 0, kind, prefix, suffix }).into_iter().collect();
    if !(found.is_empty() && watch.exhausted) {
        remember(&analysis.probed_roles, base.cfg, name, found.clone());
    }
    !found.is_empty()
}

fn past_run_deadline(cfg: &Config) -> bool {
    cfg.limits.seconds > 0 && run_started().is_some_and(|s| s.elapsed().as_secs() >= cfg.limits.seconds)
}

/// Environments worth calling `sym` inside: kernel, class or package environments whose begin-code reach
/// (the static call graph, `record_calls`) overlaps `sym`'s. Never a table of names. Bounded for cost.
const MAX_CONTEXTS: usize = 16;
/// How far the static call graph is walked from a name, and how many
/// names that walk may collect, on both sides of the comparison.
const CLOSURE_DEPTH: usize = 8;
const CLOSURE_CAP: usize = 500;

/// The names reachable from `start` in `analysis.calls`, breadth first,
/// bounded by `CLOSURE_DEPTH`/`CLOSURE_CAP`.
pub(crate) fn closure(analysis: &Analysis, start: Sym) -> crate::fixed::HashSet<Sym> {
    closure_bounded(analysis, start, CLOSURE_DEPTH, CLOSURE_CAP)
}

/// [`closure`] with its own bounds. A shallow walk finds a name's direct machinery (`itemize` calling `\list`),
/// a deep one its last resorts (`\@ifdefinable`, reached by nearly every definer). The mechanism a definition
/// site is specific to needs the shallow one.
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

/// Bound on how many environments [`all_environments`] enumerates, for cost.
const MAX_ENVIRONMENTS: usize = 4096;

/// Every name the loaded kernel, class or packages made an environment: both `\⟨name⟩` and `\end⟨name⟩` defined.
/// `explain` derives "which environments reach this" from it, not from a table.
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
    // the environments sharing most of `sym`'s reach first: the cap keeps the closest, never an arbitrary few
    let envs = all_environments(analysis).into_iter().filter(|&env| env != sym);
    let mut ranked = by_shared(analysis, envs.map(|env| (closure(analysis, env).intersection(&reach).count(), env)));
    ranked.truncate(MAX_CONTEXTS);
    ranked
}

/// The `\errmessage` a bare call to `sym` reaches: nothing follows it, as `\item` alone in a document. Outside any
/// environment when `context` is `None`, else after really entering it (`\begin{name}`, run to completion).
/// Asks what a real use answers (`raised`), not the signature: an optional item the run decides on no longer counts as the plain call taking nothing.
/// Kept with what it read, so neither the next run ([`carry_ends`]) nor a question left half way ([`in_time`]) asks anew.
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
        // the budget is the question's, whoever made the run
        return spent.again(steps).then(|| crate::project::overlay::logged_again(&files)).and(error);
    }
    let mut reads = Reads::default();
    let (watch, files) = logged(|| {
        spent.run(|| {
            crate::util::work::did("probe");
            let mut machine = base.copy()?;
            // Something always follows a real call (at least `\end{…}`), and a lookahead such as `\@ifnextchar[` needs a real token to compare.
            // `.` is inert as text and, at catcode 12, never a delimiter.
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

/// The errors TeX raises when each of `syms` is called on unknown arguments in the document body: mandatory and
/// required delimited arguments hold unknown text, optional items are left out. Only an error certain whatever
/// the arguments are counts. A name whose call ran clean, ran out of budget, or has an item no call text spells
/// (a `\def`'s parameter text) gives none: no guess.
pub fn call_faults(analysis: &Analysis, syms: &[(Sym, Span)]) -> Vec<(Sym, String)> {
    let kept = |sym| crate::util::lock(&analysis.faults).get(&sym).cloned();
    let base = Base::of(analysis, State::End);
    let share = shares(base.cfg, syms.len());
    // the document's body, where each call starts, and what getting there read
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

/// [`needs_math`] as far as it is worked out, with no run. What the engine itself refuses in text (tex.web § 1046) is
/// known from the meaning.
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

/// Whether `sym` needs math: called on unknown arguments inside a paragraph it raises an error (`Missing $ inserted`,
/// `\mathbb allowed only in math mode`), and the same call inside a formula raises none. `None` where a run could not
/// say ([`call_faults`]).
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

/// The error a call of `sym` from `body` raises, with what the runs that say so read. `Err`: why none could say,
/// and whether a limit stopped them. They read what is `left`, which ends above 0 where they read fewer tokens.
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
        // the shape's own reads: it may have been known before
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
    // `\end⟨x⟩` closes what `\⟨x⟩` opened (latex.ltx `\end`): only what it raises after its other half too is its own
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

/// The command that opens the environment `sym` closes: `\⟨x⟩` for `\end⟨x⟩`.
fn other_half(body: &Machine, sym: Sym) -> Option<Sym> {
    let begin = body.out.interner.lookup(body.name(sym).strip_prefix("end")?)?;
    body.env.meaning(begin).as_macro().map(|_| begin)
}

/// A call's arguments for `items`: unknown text for the mandatory and required ones, the others left out. `None`
/// where one has no unknown spelling.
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

/// What the parameter text of the macro `sym` takes, where that is undelimited arguments alone.
fn plain_items(body: &Machine, sym: Sym) -> Option<Vec<ArgType>> {
    use crate::engine::tex::ParamItem;
    let meaning = body.env.meaning(sym);
    let mac = meaning.as_macro().filter(|m| m.arg_spec.is_none() && !m.parameter_text.brace_end)?;
    let plain = |i: &ParamItem| matches!(i, ParamItem::Param(..)).then_some(ArgType::Mandatory);
    mac.parameter_text.items.iter().map(plain).collect()
}

/// Whether a call on what the parameter text takes ([`plain_items`]) raised nothing and looked at nothing after it.
/// Those are then all the arguments the command takes, so the runs that find its shape would add none.
fn runs_clean(watch: &Watch) -> bool {
    let read_on = watch.ahead || watch.demand.is_some() || !watch.scanned.is_empty() || !watch.looked_for.is_empty();
    watch.reached == Some(0) && !read_on && watch.error.is_none() && watch.raised.is_empty()
}

/// A call [`call_faults`] could not make whole: [`unchecked`], the clock named where it ran out.
fn unchecked_call(analysis: &Analysis, cfg: &Config, sym: Sym, at: Span, why: &str, cut: bool) {
    let late = past_run_deadline(cfg) || preempted();
    let why = match late {
        true => format!("limits.seconds = {} stopped the lint", cfg.limits.seconds),
        false => why.to_string(),
    };
    let what = format!("`{}`", analysis.interner.cs(sym));
    unchecked(Unchecked { at: Some(at), what, why, cut: cut || late, clock: late });
}

/// Something a lint rule meant to check and could not, as the rule's findings stand without it: a probe a
/// limit stopped, a call whose arguments could not be spelled. The rule's report says so ([`collecting`]),
/// so "checked, nothing found" never stands for "not checked".
#[derive(Clone, Debug)]
pub struct Unchecked {
    pub at: Option<Span>,
    /// What was not checked: a command, a package.
    pub what: String,
    pub why: String,
    /// A limit (clock, steps) stopped it: higher limits may check it. Else the analysis cannot.
    pub cut: bool,
    /// The clock was that limit: another run may get further, so what the rule found is not kept.
    pub clock: bool,
}

thread_local! {
    /// What the rule that runs left unchecked: `None` outside [`collecting`].
    static UNCHECKED: std::cell::RefCell<Option<Vec<Unchecked>>> = const { std::cell::RefCell::new(None) };
    static CLOCKED: Cell<bool> = const { Cell::new(false) };
}

/// Notes `gap` for the rule that runs.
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

/// `f`, and what it left unchecked ([`unchecked`]).
pub fn collecting<T>(f: impl FnOnce() -> T) -> (T, Vec<Unchecked>) {
    let (out, gaps) = crate::util::slot::within(&UNCHECKED, Some(Vec::new()), f);
    (out, gaps.unwrap_or_default())
}

/// Whether the clock left something unchecked since the last ask.
pub fn clocked() -> bool {
    CLOCKED.replace(false)
}

/// What calling `sym` alone raises outside any environment (`None`), and inside each [`candidate_environments`]
/// worth trying: the run's own kernel code, not a guess. Cached per name.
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

/// `sym` run on `text`, inside `context` if there is one. Entering it counts as read.
fn run_in(machine: &mut Machine, context: Option<Sym>, sym: Sym, text: &str) -> Watch {
    let entered = context.map_or(0, |env| enter_environment(machine, env));
    let mut watch = machine.run_probe(sym, text);
    watch.steps += entered;
    watch
}

/// Really `\begin{env}` in `machine`, for its side effects: what a later probe sees. Reuses `run_probe`: nothing
/// follows `{name}`, so the main loop runs the begin-code to completion and then finds EOF. Returns the tokens it read.
fn enter_environment(machine: &mut Machine, env: Sym) -> u64 {
    let Some(begin) = machine.out.interner.lookup("begin") else { return 0 };
    let name = machine.out.interner.name(env).to_string();
    // As in `probe_bare_error`: a lookahead needs a token to compare.
    machine.run_probe(begin, &format!("{{{name}}}\\relax ")).steps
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
        // Within a lint the run's own clock bounds them (`within_run`).
        limits: Limits { steps: base.limits.probe_steps, ..base.limits.clone() },
        ..base.clone()
    }
}

struct Prober<'b> {
    base: Base<'b>,
    analysis: &'b Analysis,
    sym: Sym,
    /// An environment to really `\begin` in the sandbox before probing `sym`: what `sym` takes and raises inside it.
    context: Option<Sym>,
    /// Runs already made, by probe text: those a budget cut too.
    seen: std::cell::RefCell<crate::fixed::HashMap<String, Option<Rc<Watch>>>>,
    spent: Spent,
    /// The reading ended at a body grab ([`Probed::body`]).
    body: std::cell::Cell<bool>,
    /// The bare call's first error came before it read anything ([`Watch::early`]).
    early: std::cell::Cell<bool>,
    /// [`Probed::bare`].
    bare: std::cell::RefCell<Vec<usize>>,
    reads: std::cell::RefCell<Reads>,
}

impl<'b> Prober<'b> {
    /// Finds what `sym` takes in copies of `base`.
    fn new(base: Base<'b>, sym: Sym) -> Self {
        let context = if let State::Within(env) = base.at { Some(env) } else { None };
        let (seen, body, early, bare, reads) = Default::default();
        let spent = Spent::of(base.cfg);
        Prober { base, analysis: base.analysis, sym, context, seen, spent, body, early, bare, reads }
    }

    /// What `sym` takes, with what that was read from.
    fn answer(self) -> Kept<Option<Probed>> {
        let (found, files) = logged(|| self.derive());
        let mut reads = self.reads.into_inner();
        reads.syms.insert(self.sym.0);
        // what [`Prober::closer`] asks for
        let end = format!("end{}", self.analysis.interner.name(self.sym));
        match self.analysis.interner.lookup(&end) {
            Some(end) => _ = reads.syms.insert(end.0),
            None => _ = reads.made.insert(end),
        }
        Kept { found, reads: Some(reads), files, steps: self.spent.read.get() }
    }

    /// Characters of `prefix` + `extra` + the `X`s the command consumed beyond `prefix`, and what the run bound; `None` if it could not say.
    fn run(&self, prefix: &str, extra: &str) -> Option<(usize, Rc<Watch>)> {
        self.run_on(prefix, format!("{prefix}{extra}{}{}", ARG.repeat(TAIL), self.closer().unwrap_or_default()))
    }

    /// Whether the reading from `prefix` on is the body: `\end{name}` right there ends it, read whole with nothing wanted.
    /// (An argument still to come takes `\end` and runs on.)
    fn body_at(&self, prefix: &str) -> bool {
        let Some(end) = self.closer() else { return false };
        let text = format!("{prefix}{end}");
        self.run_on(prefix, text.clone()).is_some_and(|(n, w)| w.demand.is_none() && prefix.len() + n >= text.len())
    }

    /// [`Prober::run`] on the whole probe text `text`.
    fn run_on(&self, prefix: &str, text: String) -> Option<(usize, Rc<Watch>)> {
        let known = self.seen.borrow().get(&text).cloned();
        let watch = match known {
            Some(watch) => watch?,
            None => {
                let watch = self
                    .spent
                    .run(|| {
                        crate::util::work::did("probe");
                        let mut machine = self.base.copy()?;
                        // a run reads no more than its question may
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
            return None;
        }
        let consumed = watch.reached.unwrap_or(text.len());
        // An argument a parameter text wanted delimited, and did not get,
        // was not read (tex.web § 398).
        // An empty text up to a `{` that the prefix offers is read: the reading goes on behind it (`\def\a#1#{\b}`).
        let met = |d: &&Demand| d.at < prefix.len() && d.want == Want::Until && d.text == "{";
        let consumed = watch.demand.as_ref().filter(|d| !met(d)).map_or(consumed, |d| consumed.min(d.at));
        // Stopped inside the prefix: the command handed what it was offered to the main loop (a box's contents).
        Some((consumed.saturating_sub(prefix.len()), watch))
    }

    /// Whole groups the plain call from `prefix` on had read when its budget cut it: its arguments at least
    /// (tex.web § 391 reads them before the body runs).
    fn cut(&self, prefix: &str) -> usize {
        let text = format!("{prefix}{}{}", ARG.repeat(TAIL), self.closer().unwrap_or_default());
        let read = self.seen.borrow().get(&text).cloned().flatten().filter(|w| w.exhausted).map_or(0, |w| w.read);
        read.saturating_sub(prefix.len()) / ARG.len()
    }

    /// `\end{name}` where `sym` opens environment `name` (macros `\name` and `\endname`): offered after the arguments,
    /// so a body grab ends where a document's does.
    fn closer(&self) -> Option<String> {
        let name = self.analysis.interner.name(self.sym);
        let end = self.analysis.interner.lookup(&format!("end{name}"))?;
        let mac = |s: Sym| self.analysis.env.meaning(s).as_macro().is_some();
        (mac(self.sym) && mac(end)).then(|| format!("\\end{{{name}}}"))
    }

    fn derive(&self) -> Option<Probed> {
        let (items, complete, error, forms) = self.derive_from(String::new(), Vec::new(), None, true);
        if items.is_empty() && !complete {
            return None;
        }
        // An error is the command's own answer only when it takes nothing or came before it read:
        // one raised on the way through its arguments is about them.
        let error = error.filter(|_| items.is_empty() || self.early.get());
        let raw = raw_of(&items);
        let bare = self.bare.take();
        Some(Probed { spec: ArgSpec { items, raw }, complete, error, forms, body: self.body.get(), bare })
    }

    /// What an optional argument holds when a call leaves it out: what a macro gets that gets the given one as often in
    /// both runs, so they went the same way. First the command's own body (a macro its definition made with it), then
    /// the last call handed what follows too. `items` stand before the argument.
    fn left_out(&self, given: &Watch, plain: &Watch, at: usize, items: &[ArgType]) -> Optional {
        let site = |s: Sym| match self.analysis.defs_of(s).last() {
            Some(&i) => Some(self.analysis.facts.defs[i].span),
            None => self.analysis.kernel_sites.get(&s).copied(),
        };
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
        // `={key}` hands `key={P}` on
        let around = slot.text.as_deref().and_then(|t| t.split_once('\0'));
        let key = around.and_then(|(before, after)| {
            let key = before.trim_end_matches('{').strip_suffix('=')?;
            (!key.is_empty() && after.chars().all(|c| c == '}')).then(|| key.to_string())
        });
        let left_out = match (&held.positions[..], &held.text) {
            _ if held.no_value => LeftOut::NoValue,
            ([], Some(text)) => {
                let own = around.filter(|_| key.is_some()).and_then(|(b, a)| text.strip_prefix(b)?.strip_suffix(a));
                LeftOut::Default(own.unwrap_or(text).trim_end().to_string())
            }
            // what the next argument holds (`O{#2}m`), with text around it (`O{see #2}m`)
            ([p], Some(text)) if *p == at || *p + 1 == at => {
                let whole = text.split_once('\0').unwrap_or_default();
                let inner = around.filter(|_| key.is_some());
                let inner = inner.and_then(|(b, a)| Some((whole.0.strip_prefix(b)?, whole.1.strip_suffix(a)?)));
                let (before, after) = inner.unwrap_or(whole);
                LeftOut::Default(format!("{before}#{}{after}", numbered(items) + 2))
            }
            _ => LeftOut::Unknown,
        };
        Optional { left_out, key, tight: false }
    }

    /// Items from `prefix` on, after `items` found before it; `bare` is where an optional argument is left out.
    /// With `branch`, the forms an item leads to are derived too.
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
        // A star is not given on the way on: a starred form may take other arguments (`\section*`).
        let mut star_seen = false;
        // A `#{` delimiter wants a group next, which is the probe's to offer.
        let mut group_next = false;
        let mut error = None;
        'items: while items.len() < MAX_ITEMS {
            if std::mem::take(&mut group_next) {
                let Some((clipped, w)) = self.run(&prefix, ARG) else {
                    complete = false;
                    break;
                };
                // The offered `{` may still open a group read whole (xparse `lm`) or handed on (`\def\a#1#{\hbox#1}`);
                // only a bare `{` read is put back (`\def\a#1#{`).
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
                // Put back and left to the caller, or read as an argument.
                if n == 0 {
                    break;
                }
                items.push(ArgType::Mandatory);
                prefix.push_str(ARG);
                star_seen = false;
                continue;
            }
            let Some((base, plain)) = self.run(&prefix, "") else {
                items.extend(std::iter::repeat_n(ArgType::Mandatory, self.cut(&prefix)));
                complete = false;
                break;
            };
            if prefix.is_empty() {
                error = plain.error.as_deref().and_then(|e| e.lines().next()).map(|e| e.trim().to_string());
            }
            // Parameter texts took every group offered (`\@slowromancap` reads to an `@`): the call wants more than
            // a trial offers, and what it took is a lower bound.
            let offered = prefix.len() + ARG.len() * TAIL;
            if plain.reached.is_none()
                && plain.demand.is_none()
                && plain.taken + 1 >= offered
                && self.closer().is_none()
            {
                complete = false;
                break;
            }
            // the call given all found so far decides: one that asked for other input first raised its error for that
            if branch {
                self.early.set(plain.early);
            }
            // what a conditional's test read and no scanner took: a token each (tex.web §§ 506, 507)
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
            // An empty text up to a `{` found earlier is an item already taken.
            let demand =
                plain.demand.clone().filter(|d| !(d.at < prefix.len() && d.want == Want::Until && d.text == "{"));
            // What was offered so far is not what the command wants.
            if demand.as_ref().is_some_and(|d| d.at < prefix.len()) {
                complete = false;
                break;
            }
            // An optional item adds just itself, or leads elsewhere (`\@ifnextchar[\a\b`),
            // unless the plain call was refused for it (`\def\a[#1]`).
            let at = prefix.len();
            let refused = |extra: &str| {
                plain.demand.as_ref().is_some_and(|d| {
                    d.at == at && d.want == Want::Literal && d.text.chars().next() == extra.chars().next()
                })
            };
            let adds = |extra: &str| {
                self.run(&prefix, extra)
                    .filter(|(n, w)| {
                        // Taken as text of a delimited argument, it is no item (`\def\a#1#{…}` reads `*` as well).
                        !w.delimited.contains(&at)
                            && *n == base + extra.len()
                            && (same_demand(&plain, w, extra.len())
                                || (!refused(extra) && w.demand.as_ref().is_none_or(|d| d.at >= at + extra.len())))
                    })
                    .map(|(_, w)| w)
            };
            // Text read whatever it is (a letter as well, and more follows): the parameter text of a `\def` the call ends
            // in, all up to its group (`\csdef{a}#1{…}`), or an environment's body, where a star or `[P]` is none.
            let any = base > 0
                && plain.demand.is_none()
                && !plain.looked_for.iter().any(|(p, _)| *p == at)
                && adds("P").is_some();
            if any && base == ARG.len() {
                items.push(ArgType::Until("{".to_string()));
                group_next = true;
                continue;
            }
            // A star form may read other arguments (`\@ifstar\a\b`). Where a control sequence is wanted (`\newif`),
            // a star is no form unless looked for.
            let looked = plain.looked_for.contains(&(at, '*'));
            let cs_here = plain.demand.is_none() && wants_cs(&plain, at);
            let star_same = !star_seen && !any && (!cs_here || looked) && adds("*").is_some();
            // Or it reads other arguments than the plain form (`\@ifstar\a\b`,
            // `\a` taking two): the star was looked for, and taken.
            let star_own = !star_seen
                && !any
                && !star_same
                && (!cs_here || looked)
                && (plain.demand.is_none() || looked)
                && self.run(&prefix, "*").is_some_and(|(n, w)| {
                    n >= 1
                        && !w.delimited.contains(&at)
                        && (looked || w.demand.as_ref().is_some_and(|d| d.at == at + 1 && d.want == Want::Until))
                });
            let star = star_same || star_own;
            let optional = if bare == Some(at) || cs_here || any { None } else { adds("[P]") };
            let optional_first = star && optional.is_some() && adds("[P]*").is_some() && adds("*[P]").is_none();
            if star && !optional_first {
                items.push(ArgType::Star);
                star_seen = true;
                if star_own {
                    form(format!("{prefix}*"), items.clone(), None);
                }
                continue;
            }
            // Characters the command looked for here, in its order: an optional argument, a flag,
            // an embellishment followed by an argument, or the opening of a delimited argument.
            let mut order: Vec<char> =
                plain.looked_for.iter().filter(|(p, c)| *p == at && *c != '*').map(|(_, c)| *c).collect();
            if !order.contains(&'[') {
                order.push('[');
            }
            let mut found = None;
            for c in order {
                if c == '[' {
                    if let Some(given) = &optional {
                        // Left out, the call reads on elsewhere (`\@ifnextchar[\a\b`, `\b` delimited): a form of its own.
                        if !same_demand(&plain, given, 3) {
                            form(prefix.clone(), items.clone(), Some(at));
                        }
                        let mut optional = self.left_out(given, &plain, at + 1, &items);
                        // the space a control word ends with is no answer
                        optional.tight = !prefix.is_empty()
                            && self.run(&prefix, " [P]").is_some_and(|(n, _)| n < base + " [P]".len());
                        found = Some((ArgType::Optional(optional), "[P]".to_string()));
                        break;
                    }
                    continue;
                }
                let open = c.to_string();
                // A character after which a delimiter is wanted opens a delimited argument (ltcmd `d()`).
                // Taken alone it only seems a flag.
                let close = self.run(&prefix, &open).and_then(|(_, w)| {
                    w.demand.clone().filter(|d| d.at == at + 1 && d.want == Want::Until).map(|d| d.text)
                });
                if close.is_none() && adds(&open).is_some() {
                    found = Some((ArgType::TokenFlag(c), open));
                    break;
                }
                let embellished = format!("{c}{ARG}");
                if let Some(given) = adds(&embellished).filter(|_| close.is_none()) {
                    let holds = self.left_out(&given, &plain, at + 2, &items).left_out;
                    // one `e{^_}` takes them in any order, `e{^}e{_}` in this one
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
            // A keyword a scanner tried here, with the quantity after it.
            let quantity = |w: &Watch, p: usize| {
                w.scanned
                    .iter()
                    .find(|(q, k)| *q == p && QUANTITIES.contains(&k.as_str()))
                    .map(|(_, k)| k.clone())
                    .or_else(|| wants_cs(w, p).then(|| "cs".to_string()))
            };
            // A scan the macro's own text began and has all it needs: what TeX still looks for (`plus` after `\hskip 1pt`)
            // is no argument. One begun in the call goes on there.
            let begun = base == 0
                && matches!(self.analysis.env.meaning(self.sym), crate::engine::tex::Meaning::Macro(_))
                && demand.is_none()
                && quantity(&plain, at).is_none()
                && !plain.scanned.iter().any(|(p, k)| *p < at && k.ends_with("glue"));
            // Those tried after a quantity began here are its own (units,
            // `true`); those before it are the command's (`=`, `to`).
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
                // A quantity read whether or not the keyword is there is not
                // the keyword's own (`\count0=1`, `\count0 1`).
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
                // A unit still missing (`\dimen0=3`) is an error without it.
                if adds(&text).is_some_and(|given| !begun || given.errors < plain.errors) {
                    // Keywords taken here are alternatives, each with its own
                    // quantity (`\font… at ⟨dimen⟩|scaled ⟨number⟩`).
                    let others: Vec<(String, Option<String>)> = plain
                        .scanned
                        .iter()
                        .filter(|(p, k)| *p == at && *k != word && !QUANTITIES.contains(&k.as_str()))
                        // Still looked for after it, it may follow instead
                        // (`plus … minus …`).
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
                // A control sequence the run left a conditional is one.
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
                // Required text right here: TeX's parameter matching wanted
                // it where the probe offered an `X`.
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
                        // Text up to a `#{` is empty here: what the macro
                        // hands it to (`\hbox`, `\def`) wants no `X`.
                        Want::Until => {
                            if d.text == "{" {
                                group_next = true;
                            } else {
                                prefix.push('X');
                                prefix.push_str(&d.text);
                            }
                            items.push(ArgType::Until(d.text));
                        }
                        Want::Group => group_next = true,
                    }
                    star_seen = false;
                    continue;
                }
                // Wanted further on: what comes before it is read first.
                Some(_) => {}
                None if base == 0 => {
                    // One it looks for and reads on from, in no form found above (TikZ's `\\node` goes on through its
                    // whole path): what a call reads is open.
                    let looked = plain.looked_for.iter().filter(|(p, _)| *p == at).map(|(_, c)| *c);
                    let left = |c: &char| !(*c == '*' && star_seen || *c == '[' && bare == Some(at));
                    let reads_on = |c: char| {
                        let given = if c == '[' { "[P]".to_string() } else { c.to_string() };
                        self.run(&prefix, &given).is_some_and(|(n, _)| n > 0)
                    };
                    complete = !std::iter::once('[').chain(looked).filter(left).any(reads_on);
                    break;
                }
                // Everything offered was read up to the environment's `\end`: from here its body, no argument,
                // or an argument before it
                None if base >= TAIL * ARG.len() && self.body_at(&prefix) => {
                    self.body.set(self.body.get() || branch);
                    break;
                }
                // an argument comes first only where the body follows right after it
                None if base >= TAIL * ARG.len()
                    && (self.closer().is_none() || !self.body_at(&format!("{prefix}{ARG}"))) =>
                {
                    items.push(ArgType::Mandatory);
                    complete = false;
                    break;
                }
                None => {}
            }
            // A group whose text was scanned as a quantity holds one from here on: what TeX reads after "Missing
            // number" is its recovery's, not the command's (`\def\a#1{\ifnum#1>0 \a{…}\fi}` never ends on an `X`).
            let typed = plain.scanned.iter().find(|(p, k)| *p == at + 1 && VALUES.contains(&k.as_str()));
            match typed {
                Some((_, kind)) => prefix.push_str(&format!("{{{}}}", sample(kind))),
                None => prefix.push_str(ARG),
            }
            items.push(ArgType::Mandatory);
            star_seen = false;
        }
        (items, complete, error, forms)
    }
}

/// Whether a control sequence is read at `at`, or inside the group the
/// probe offered there: a macro's argument it hands to `\let`.
fn wants_cs(w: &Watch, at: usize) -> bool {
    w.scanned.iter().any(|(q, k)| k == "cs" && (*q == at || *q == at + 1))
}

/// What `Machine::probe_scans` calls the quantities it reads.
const QUANTITIES: [&str; 8] = ["number", "dimen", "glue", "mudimen", "muglue", "cs", RELATION, TOKEN];

/// Those of [`QUANTITIES`] a group may hold as its text.
const VALUES: [&str; 5] = ["number", "dimen", "glue", "mudimen", "muglue"];

/// The `<`, `=` or `>` of a test (tex.web § 503).
pub const RELATION: &str = "relation";
/// One token a conditional's test reads (§§ 506, 507).
pub const TOKEN: &str = "token";

/// The control sequence a `\newif` reads, as its signature writes it.
pub const SWITCH: &str = "\\if⟨name⟩";

/// A value of each quantity, as a call writes it.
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

/// Whether `variant` wants what `plain` wants, `by` characters on.
fn same_demand(plain: &Watch, variant: &Watch, by: usize) -> bool {
    match (&plain.demand, &variant.demand) {
        (None, None) => true,
        (Some(a), Some(b)) => b.at == a.at + by && b.text == a.text && b.want == a.want,
        _ => false,
    }
}

/// Items as an xparse argument specification, with `u{…}` for text up to
/// a delimiter and required text in `‹…›`, so its letters are not read as
/// argument types (`‹super›u{\; }`). A letter tells no value, an empty default and one taken from another argument not
/// apart: [`Optional::left_out`] does.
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

/// How many numbered arguments `items` are.
fn numbered(items: &[ArgType]) -> usize {
    (items.iter())
        .map(|i| match i {
            ArgType::Mandatory | ArgType::Optional(_) | ArgType::Delimited { .. } | ArgType::Until(_) => 1,
            ArgType::Embellishment(marks) => marks.len(),
            _ => 0,
        })
        .sum()
}

/// Whether a name starting with `prefix` stores a key: pgfkeys' `pgfk@⟨path⟩`, l3keys' `key code > `, or a keyval
/// store's `⟨store⟩⟨family⟩@` with keys in it.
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

/// Whether `key`, the rest of a name after its keyval `store`, is a key and no helper of one.
pub fn is_key(analysis: &Analysis, store: &str, key: &str) -> bool {
    !key.is_empty() && !key.contains('@') && !is_if_setter(analysis, store, key)
}

/// Whether `⟨store⟩⟨name⟩` is the `true` or `false` setter `\newif` made for the switch
/// `\if⟨store⟩⟨stem⟩`, not a key: xkeyval's `\define@boolkey` makes `\ifKV@fam@key` beside
/// `\KV@fam@key`, pgfkeys' `.is if` the same under `\pgfk@`.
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

    /// Pins [`abandonable`]: before, a stale hover or completion held the page's single worker up to 0.3 s while the
    /// next keystroke's run waited.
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
        // the context is the caller's again: an outer run is not abandoned
        assert!(!CONTEXT.with_borrow(|c| c.abandon));
    }

    /// Bug: an answer taken from the store no longer said so, and one kept on it outlived the index.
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

    /// What a trial found serves another TeX Live, unless the trial asked the engine for its release.
    #[test]
    fn an_answer_serves_another_release_that_binds_its_names_alike() {
        let dir = crate::util::TestDir::new("releases");
        // no format: braces and `#` are the source's to give their meaning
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
