//! What a command takes, found by running it: a sandbox copy of the machine
//! reads the command followed by probe characters, and whatever the main
//! loop does not get to typeset itself the command consumed.  Comparing runs
//! that offer `*`, `[P]` or neither in front of a row of `X`s tells a star,
//! an optional and a mandatory argument apart without knowing how the
//! command reads them (`\@ifstar`, `\@testopt`, ltcmd, a parameter text, a
//! primitive — all look the same from here).

use crate::analysis::machine::{Analysis, Machine};
use crate::project::config::{Config, Limits};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::engine::tex::{ArgSpec, ArgType, FileId, Sym, Token};

/// Runs one question may take, each up to `limits.probe_steps`: a question costs at most this many
/// runs' tokens plus one run.
const QUESTION_RUNS: u64 = 8;

/// Set while a request waits for the engine: probes run in the
/// [`background`] stop, and what they found is not kept.
pub static WANTED: AtomicBool = AtomicBool::new(false);

static STOPPING: AtomicBool = AtomicBool::new(false);

/// What the work under way on this thread is: what may stop its probes early.
#[derive(Default)]
struct Context {
    /// Nobody waits for it: [`background`].
    background: bool,
    /// When the run a lint reads began: its probes share the run's
    /// `limits.seconds` instead of each starting afresh.
    started: Option<std::time::Instant>,
    /// Whether the run is no longer wanted (a newer edit came): [`cancellable`].
    cancel: Option<Rc<dyn Fn() -> bool>>,
    /// A stale [`cancel`](Context::cancel) unwinds the work whole: [`abandonable`].
    abandon: bool,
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

pub(crate) fn run_started() -> Option<std::time::Instant> {
    CONTEXT.with_borrow(|c| c.started)
}

/// `f` with the probes it runs held to the time budget of the run that
/// began at `started`.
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

/// `f`, a run that stops at its next budget check once `cancelled` says so; whether it did.
/// What such a run leaves is no analysis of anything: the caller drops it.
pub fn cancellable<T>(cancelled: Box<dyn Fn() -> bool>, f: impl FnOnce() -> T) -> (T, bool) {
    within(
        |c| c.cancel = Some(cancelled.into()),
        || {
            let out = f();
            (out, stale())
        },
    )
}

/// What unwinds a request [`abandonable`] once a newer text made it stale.
pub struct Abandoned;

/// `f`, a question nobody waits for once `cancelled` says a newer text came: `None` then, and
/// not begun when it says so already. It unwinds at its next budget check or pause instead of returning what its stopped probes
/// found, so no cache along the way keeps a half answer (a `OnceLock` whose init unwinds stays
/// empty), and the newer text's run starts at once.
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

/// Unwinds an [`abandonable`] question that went stale. `resume_unwind` runs no panic hook.
pub(crate) fn abandon_if_stale() {
    if CONTEXT.with_borrow(|c| c.abandon) && stale() {
        std::panic::resume_unwind(Box::new(Abandoned));
    }
}

/// A catch of all panics lets an [`Abandoned`] question's unwinding through.
pub(crate) fn pass_abandoned(payload: Box<dyn std::any::Any + Send>) -> Box<dyn std::any::Any + Send> {
    if payload.is::<Abandoned>() {
        std::panic::resume_unwind(payload);
    }
    payload
}

/// `f`, a request answered in a pause of other work: none of that work's background,
/// deadline or cancellation holds for it.
pub fn apart<T>(f: impl FnOnce() -> T) -> T {
    within(|c| *c = Context::default(), f)
}

fn stale() -> bool {
    CONTEXT.with_borrow(|c| c.cancel.clone()).is_some_and(|c| c())
}

/// Asked at the machine's budget checks: every 16th asks [`cancellable`]'s test, which may
/// call out of the wasm module.
pub(crate) fn run_cancelled() -> bool {
    let n = POLLS.get().wrapping_add(1);
    POLLS.set(n);
    let stale = n.is_multiple_of(16) && stale();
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

/// Whether what the probes under `cfg` just found is whole: nothing stopped them early.
/// Only then is it cached.
fn whole(cfg: &Config) -> bool {
    !preempted() && !past_run_deadline(cfg) && !stale()
}

/// Tokens the runs of one question read so far, and what they may read ([`QUESTION_RUNS`]).
struct Spent {
    read: Cell<u64>,
    budget: u64,
}

impl Spent {
    fn of(cfg: &Config) -> Self {
        Spent { read: Cell::new(0), budget: QUESTION_RUNS * cfg.limits.probe_steps }
    }

    /// What `run` watched, unless the question has read its tokens.
    fn run(&self, run: impl FnOnce() -> Option<Watch>) -> Option<Watch> {
        // many short runs read few tokens each: a server answers between them
        crate::util::progress::pause_if_due();
        if self.read.get() >= self.budget || preempted() {
            return None;
        }
        let watch = run()?;
        self.read.set(self.read.get() + watch.steps);
        Some(watch)
    }
}
/// Mandatory arguments offered: TeX's parameter texts stop at nine (The
/// TeXbook, chapter 20), so reading all of these means reading on.
const TAIL: usize = 10;
/// One mandatory argument as a call writes it: a group reads the same to
/// an undelimited parameter, a verbatim reader and a box.
const ARG: &str = "{X}";
/// Arguments looked for, star and optional ones included.
const MAX_ITEMS: usize = 12;
/// Macro arguments one run remembers, for finding a default.
const MAX_BOUND: usize = 4096;

/// A probed signature: `complete` is false where the probe could not tell
/// what follows the items it found.
#[derive(Clone, Debug)]
pub struct Probed {
    pub spec: ArgSpec,
    pub complete: bool,
    /// The `\errmessage` the command raises when called with no optional
    /// arguments, as `\usepackage` does once the document has begun.
    pub error: Option<String>,
    /// The other forms a call may take where the item that picks one
    /// leads elsewhere: a star's own arguments (`\@ifstar\a\b`), the
    /// text read when an optional argument is left out (`\b` delimited).
    pub forms: Vec<ArgSpec>,
    /// An environment's reading ended at a grab of its body, up to its `\end` (`\collect@@body`,
    /// xparse `+b`): the items are all `\begin` reads, the body is none of them.
    pub body: bool,
}

/// One macro argument a probe run bound: which probe characters it holds,
/// and its text when it holds none.
#[derive(Clone, Debug)]
pub struct Bound {
    pub mac: Sym,
    pub call: usize,
    pub param: usize,
    pub positions: Vec<usize>,
    /// `None` where the text cannot be typed.
    pub text: Option<String>,
}

/// What a sandbox run watches: the probe file, the first of its characters
/// the main loop took itself, and the macro arguments bound on the way.
/// What a parameter text wanted where the probe offered something else
/// (tex.web §§ 392, 398).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// Required text: `\def\a x#1{…}` called without the `x`.
    Literal,
    /// A delimiter the argument starting here runs to, which never came.
    Until,
    /// The `{` a `#{` parameter text ends with.
    Group,
}

/// The first place a probe run failed a parameter text: the offset of the
/// probe character, and the wanted text as it is written.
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
    /// Names `\let` or `\futurelet` to a probe character, by its offset.
    peeked: crate::fixed::HashMap<Sym, usize>,
    /// Characters a peeked probe character was compared with by `\ifx`:
    /// what the command looks for there (`\@ifnextchar`, ltcmd's `t`, `d`,
    /// `e`), by offset.
    pub looked_for: Vec<(usize, char)>,
    /// What TeX's scanners read a probe character as, by offset: a keyword
    /// (`to`, `plus`, `=`) or a quantity (`number`, `dimen`, `glue`).
    pub scanned: Vec<(usize, String)>,
    /// Probe characters some macro took as part of a delimited argument.
    pub delimited: Vec<usize>,
    /// How many errors the run raised.
    pub errors: usize,
    pub reached: Option<usize>,
    /// Reached inside a list the command opened (a box), not a group of
    /// the main loop's own.
    pub boxed: bool,
    pub exhausted: bool,
    /// Tokens the sandbox read up to the end of this run.
    pub steps: u64,
    pub error: Option<String>,
    /// The engine's own errors the run raised, each with whether it is
    /// certain (no approximation on the way), for [`call_fault`].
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
            looked_for: Vec::new(),
            scanned: Vec::new(),
            delimited: Vec::new(),
            errors: 0,
            reached: None,
            boxed: false,
            exhausted: false,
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

    /// `text` is `None` for tokens no call can write (a marker such as
    /// ltcmd's `-NoValue-`, whose first `-` is a letter).
    pub(crate) fn render(&mut self, text: impl Fn(&[Token]) -> Option<String>) {
        let file = self.file;
        self.bound = std::mem::take(&mut self.raw)
            .into_iter()
            .map(|(mac, call, param, toks)| {
                let positions: Vec<usize> = toks
                    .iter()
                    .filter(|t| t.span.file == file)
                    .map(|t| t.span.col.saturating_sub(1) as usize)
                    .collect();
                let text = if positions.is_empty() { text(&toks) } else { Some(String::new()) };
                Bound { mac, call, param, positions, text }
            })
            .collect();
    }
}

/// What `sym` takes where the run ended, or at `\begin{document}` with
/// `preamble`; computed once per name and view.
/// Which state of the run a probe starts from.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum State {
    /// The end of the run.
    End,
    /// `\begin{document}`.
    Preamble,
    /// The document's start: the format's meanings.
    Start,
}

pub fn probe(analysis: &Analysis, sym: Sym, at: State) -> Option<Probed> {
    // A conditional reads a test, then skips text (tex.web §§ 494-500):
    // what it skips is no argument (a `\newif` switch is `\iffalse`).
    if matches!(analysis.env.meaning(sym).prim(), Some(crate::engine::builtins::Primitive::If(_))) {
        return None;
    }
    if let Some(found) = analysis.probes.lock().ok().and_then(|p| p.get(&(sym, at)).cloned()) {
        return found;
    }
    let cfg = sandbox_config(&analysis.settings);
    let found = crate::util::progress::because("its arguments", || {
        Prober {
            cfg: &cfg,
            analysis,
            sym,
            at,
            context: None,
            seen: Default::default(),
            spent: Spent::of(&cfg),
            body: Default::default(),
        }
        .derive()
    });
    // One cut by a lint's deadline is no answer for a later hover.
    if whole(&cfg)
        && let Ok(mut probes) = analysis.probes.lock()
    {
        probes.insert((sym, at), found.clone());
    }
    found
}

/// [`probe`] at the run's end, and for a command that raises an error alone before it reads its
/// arguments (`\caption` outside a float) the first complete probe inside the environments whose
/// code shares the rarest part of its reach: what a completion shows. Kept as that probe.
pub fn probe_inside(analysis: &Analysis, sym: Sym) -> Option<Probed> {
    let bare = probe(analysis, sym, State::End);
    if !bare.as_ref().is_some_and(|p| p.error.is_some() && (!p.complete || p.spec.items.is_empty())) {
        return bare;
    }
    let cfg = sandbox_config(&analysis.settings);
    let inside = |env: Sym| {
        Prober {
            cfg: &cfg,
            analysis,
            sym,
            at: State::End,
            context: Some(env),
            seen: Default::default(),
            spent: Spent::of(&cfg),
            body: Default::default(),
        }
        .derive()
        .filter(|p| p.complete)
    };
    // where the document calls it first, then the closest by code
    let tried = called_in(analysis, sym).into_iter().chain(rare_environments(analysis, sym));
    let found = tried.take(analysis.settings.limits.probe_contexts).find_map(inside)?;
    if whole(&cfg)
        && let Ok(mut probes) = analysis.probes.lock()
    {
        probes.insert((sym, State::End), Some(found.clone()));
    }
    Some(found)
}

/// The innermost environments the document's own calls of `sym` stand in: each call's place
/// inside the `\begin`/`\end` pairs of its file.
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

/// The environments whose code sets up what `sym` reads: names their reach defines (`\@float`
/// defines `\@captype`) or calls that `sym`'s reach expands, each weighted by how few
/// environments reach it, so machinery every one reaches (`\@ifnextchar`) says little.
fn rare_environments(analysis: &Analysis, sym: Sym) -> Vec<Sym> {
    let mut reach = closure(analysis, sym);
    // and the names its macros' texts name without calling them (`\ifx\@captype\@undefined`)
    let named: Vec<Sym> = (reach.iter())
        .filter_map(|&m| analysis.env.meaning(m).as_macro().cloned())
        .flat_map(|m| m.replacement_text.iter().filter_map(|t| t.cs()).collect::<Vec<_>>())
        .collect();
    reach.extend(named);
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
            (env, c.intersection(&reach).copied().collect())
        })
        .collect();
    let mut reached: crate::fixed::HashMap<Sym, u64> = crate::fixed::HashMap::default();
    for n in envs.iter().flat_map(|(_, c)| c) {
        *reached.entry(*n).or_default() += 1;
    }
    let mut ranked: Vec<(u64, Sym)> = (envs.iter())
        .map(|(env, c)| (c.iter().map(|n| 1_000_000 / reached[n]).sum(), *env))
        .filter(|&(shared, _)| shared > 0)
        .collect();
    ranked.sort_by_key(|&(shared, env)| (std::cmp::Reverse(shared), analysis.interner.name(env).to_string()));
    ranked.into_iter().map(|(_, env)| env).collect()
}

/// What `sym`'s braced arguments are, for a command the run never called:
/// one probe call with a marker in each argument, and what it made of the
/// text that holds a marker, with what the code put around it: an
/// occurrence (`\ref{m}` reads the label `m`), a load or a file looked for
/// and not found (`\usetikzlibrary{m}` looks for `tikzlibrarym.code.tex`),
/// a color looked up. Cached per analysis.
pub fn argument_roles(analysis: &Analysis, sym: Sym) -> Vec<crate::analysis::roles::Role> {
    use crate::analysis::roles::{KeyKind, RoleKind, Ty};
    use crate::engine::builtins::LoadKind;
    let name = analysis.interner.name(sym).to_string();
    if let Some(found) = analysis.probed_roles.lock().ok().and_then(|c| c.get(&name).cloned()) {
        return found;
    }
    let cfg = sandbox_config(&analysis.settings);
    let markers: Vec<String> = (0..TAIL).map(|i| format!("satexprobe{}", char::from(b'a' + i as u8))).collect();
    let text: String = markers.iter().map(|m| format!("{{{m}}}")).collect();
    let mut found = Vec::new();
    if let Some(mut machine) = Machine::sandbox(&cfg, analysis, State::End) {
        machine.run_probe(sym, &text);
        // a citation shows only once what the call wrote is set against what it read
        crate::analysis::observe::relate(&mut machine);
        let facts = &machine.out.facts;
        let keys = (facts.occurrences.iter().map(|o| (o.key.as_str(), RoleKind::Occ(o.kind))))
            .chain(facts.loads.iter().map(|l| (l.name.as_str(), RoleKind::Load(l.kind))))
            .chain(facts.absent.iter().map(|a| (a.as_str(), RoleKind::Load(LoadKind::Conditional))))
            .chain(facts.color_uses.iter().map(|u| (u.name.as_str(), RoleKind::Type(Ty::Key(KeyKind::Color)))))
            // a color the call defined (`\colorlet{⟨name⟩}`, `\definecolor`): a color's name, no declared key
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
    if whole(&cfg)
        && let Ok(mut cache) = analysis.probed_roles.lock()
    {
        cache.insert(name, found.clone());
    }
    found
}

fn past_run_deadline(cfg: &Config) -> bool {
    cfg.limits.seconds > 0 && run_started().is_some_and(|s| s.elapsed().as_secs() >= cfg.limits.seconds)
}

/// Environments worth calling `sym` inside, generically: names the loaded
/// kernel, class or packages made an environment (both `\⟨name⟩` and
/// `\end⟨name⟩` defined) whose begin-code's own reach (the static call
/// graph, `record_calls`) overlaps what `sym`'s reach already touches —
/// never a table of environment names. Bounded in count for cost.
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

/// [`closure`], with its own depth and count bound: a shallow walk finds
/// only a name's direct machinery (`itemize` calling `\list`), a deep one
/// its every last resort (`\@ifdefinable`, which nearly everything that
/// defines a command reaches eventually) — the two answer different
/// questions, so callers that want "the mechanism a definition site is
/// specific to" ask shallow.
pub(crate) fn closure_bounded(analysis: &Analysis, start: Sym, depth: usize, cap: usize) -> crate::fixed::HashSet<Sym> {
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

/// Every name the loaded kernel, class or packages made an environment:
/// both `\⟨name⟩` and `\end⟨name⟩` defined. What `explain` derives "which
/// environments reach this" from, generically, instead of a table of
/// environment names.
pub(crate) fn all_environments(analysis: &Analysis) -> Vec<Sym> {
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
    let mut ranked: Vec<(usize, Sym)> = all_environments(analysis)
        .into_iter()
        .filter(|&env| env != sym)
        .map(|env| (closure(analysis, env).intersection(&reach).count(), env))
        .filter(|&(shared, _)| shared > 0)
        .collect();
    ranked.sort_by_key(|&(shared, env)| (std::cmp::Reverse(shared), analysis.interner.name(env).to_string()));
    ranked.into_iter().take(MAX_CONTEXTS).map(|(_, env)| env).collect()
}

/// What a bare call to `sym` does — nothing follows it, the way `\item`
/// alone in a document does — outside any environment when `context` is
/// `None`, or after really entering it there (`\begin{name}`, run to
/// completion, real kernel code): the `\errmessage` it reaches, if any.
/// This asks the same question a real use in the run answers (`raised`),
/// not what the command's signature is — a probe run that decides `\item`
/// takes an optional argument no longer counts as "the plain call took
/// nothing", the signature probe's own condition for reporting an error.
fn probe_bare_error(analysis: &Analysis, sym: Sym, context: Option<Sym>, spent: &Spent) -> Option<String> {
    let cfg = sandbox_config(&analysis.settings);
    let watch = spent.run(|| {
        let mut machine = Machine::sandbox(&cfg, analysis, State::End)?;
        // A real `\item` alone in a document is never truly at EOF right after
        // it — something else always follows, even if only `\end{…}` — and a
        // lookahead such as `\@ifnextchar[` needs a real token to compare, not
        // an empty file, to take the branch a real call would. `.` is inert to
        // read as text and, in `catcode 12`, never a delimiter of its own.
        Some(run_in(&mut machine, context, sym, "."))
    })?;
    if watch.exhausted {
        return None;
    }
    watch.error
}

/// The errors TeX raises when each of `syms` is called like a function on
/// unknown arguments in the document body: each mandatory argument (and a
/// required delimited one) holds unknown text, every optional item is left
/// out. Only an error certain whatever the arguments are counts. A name whose
/// call ran clean, ran out of budget, or has an item no call text spells (a
/// `\def`'s parameter text) gives none: no guess.
pub fn call_faults(analysis: &Analysis, syms: &[Sym]) -> Vec<(Sym, String)> {
    let shapes: Vec<(Sym, Vec<ArgType>)> = syms
        .iter()
        .filter_map(|&s| probe(analysis, s, State::End).filter(|p| p.complete).map(|p| (s, p.spec.items)))
        .collect();
    let cfg = sandbox_config(&analysis.settings);
    let Some(mut machine) = Machine::sandbox(&cfg, analysis, State::End) else { return Vec::new() };
    let state = machine.document_state();
    let mut out = Vec::new();
    for (sym, items) in shapes {
        let mut args = Vec::new();
        let spelled = items.iter().all(|item| {
            match item {
                ArgType::Mandatory => args.extend(machine.braced_unknown()),
                ArgType::Delimited { open, close, required: true, .. } => {
                    let [_, unknown, _] = machine.braced_unknown();
                    let chr = |c: char| {
                        Token::new(
                            crate::engine::tex::Tok::Chr(c, crate::engine::tex::Catcode::Other),
                            Default::default(),
                        )
                    };
                    args.extend([chr(*open), unknown, chr(*close)]);
                }
                ArgType::Optional(_)
                | ArgType::Star
                | ArgType::TokenFlag(_)
                | ArgType::Embellishment(_)
                | ArgType::Delimited { .. } => {}
                _ => return false,
            }
            true
        });
        if !spelled {
            continue;
        }
        let watch = machine.call_from(&state, sym, &args);
        if watch.exhausted {
            continue;
        }
        let certain = watch.raised.into_iter().find(|(_, c)| *c).map(|(t, _)| t);
        if let Some(error) = certain.or(watch.error.filter(|e| !e.contains('\u{2}'))) {
            out.push((sym, error));
        }
    }
    out
}

/// What calling `sym` alone raises outside any environment (`None`), and
/// inside each environment [`candidate_environments`] found worth trying —
/// the run's own kernel code, not a guess. Computed once per name and
/// cached.
pub fn probe_contexts(analysis: &Analysis, sym: Sym) -> Vec<(Option<Sym>, Option<String>)> {
    if let Some(found) = analysis.context_probes.lock().ok().and_then(|p| p.get(&sym).cloned()) {
        return found;
    }
    let spent = Spent::of(&analysis.settings);
    let bare = |env: Option<Sym>| {
        let why = env
            .map_or("what it raises alone".into(), |e| format!("what it raises in {{{}}}", analysis.interner.name(e)));
        (env, crate::util::progress::because(why, || probe_bare_error(analysis, sym, env, &spent)))
    };
    let mut found = vec![bare(None)];
    found.extend(candidate_environments(analysis, sym).into_iter().map(|env| bare(Some(env))));
    if whole(&analysis.settings)
        && let Ok(mut cache) = analysis.context_probes.lock()
    {
        cache.insert(sym, found.clone());
    }
    found
}

/// `sym` run on `text`, inside `context` if there is one. Entering it counts as read.
fn run_in(machine: &mut Machine, context: Option<Sym>, sym: Sym, text: &str) -> Watch {
    let entered = context.map_or(0, |env| enter_environment(machine, env));
    let mut watch = machine.run_probe(sym, text);
    watch.steps += entered;
    watch
}

/// Really `\begin{env}` in `machine`, for its side effects only: what a
/// probe run afterwards sees. Reuses `run_probe`'s own plumbing — nothing
/// follows `{name}` in the file it reads, so the main loop just runs the
/// environment's begin-code to completion and then finds it at EOF.
/// The tokens it read.
fn enter_environment(machine: &mut Machine, env: Sym) -> u64 {
    let Some(begin) = machine.out.interner.lookup("begin") else { return 0 };
    let name = machine.out.interner.name(env).to_string();
    // a lookahead (`\@ifnextchar[` in `\@float`) needs a token to compare, as in `probe_bare_error`
    machine.run_probe(begin, &format!("{{{name}}}\\relax ")).steps
}

pub(crate) fn sandbox_config(base: &Config) -> Config {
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

struct Prober<'c, 'a> {
    cfg: &'c Config,
    analysis: &'a Analysis,
    sym: Sym,
    at: State,
    /// An environment to really `\begin` in the sandbox, real kernel code
    /// and all, before probing `sym`: what it takes and raises inside
    /// that environment instead of outside every one.
    context: Option<Sym>,
    /// Runs already made, by probe text.
    seen: std::cell::RefCell<crate::fixed::HashMap<String, Option<Rc<Watch>>>>,
    spent: Spent,
    /// The reading ended at a body grab ([`Probed::body`]).
    body: std::cell::Cell<bool>,
}

impl Prober<'_, '_> {
    /// How many characters of `prefix` + `extra` + the `X`s the command
    /// consumed beyond `prefix`, and what the run bound; `None` when the
    /// run could not say.
    fn run(&self, prefix: &str, extra: &str) -> Option<(usize, Rc<Watch>)> {
        self.run_on(prefix, format!("{prefix}{extra}{}{}", ARG.repeat(TAIL), self.closer().unwrap_or_default()))
    }

    /// Whether the call's reading from `prefix` on is its body: `\end{name}` right there ends it, read
    /// whole and nothing wanted (an argument still to come takes `\end` itself and runs on).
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
                        let mut machine = Machine::sandbox(self.cfg, self.analysis, self.at)?;
                        Some(run_in(&mut machine, self.context, self.sym, &text))
                    })
                    .filter(|watch| !watch.exhausted)
                    .map(Rc::new);
                self.seen.borrow_mut().insert(text.clone(), watch.clone());
                watch?
            }
        };
        let consumed = watch.reached.unwrap_or(text.len());
        // An argument a parameter text wanted delimited, and did not get,
        // was not read (tex.web § 398).
        let consumed = watch.demand.as_ref().map_or(consumed, |d| consumed.min(d.at));
        // Stopped inside the prefix: the command handed what the probe
        // offered to the main loop (a box's contents), and read no further.
        Some((consumed.saturating_sub(prefix.len()), watch))
    }

    /// `\end{name}` where `sym` opens environment `name` (a macro `\name` beside a macro `\endname`, as
    /// `\begin` and `\end` call them): offered after the arguments, so a body grab ends where a document's does.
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
        // An error is the command's own answer only when it takes nothing:
        // one raised on the way through its arguments is about them.
        let error = error.filter(|_| items.is_empty());
        let raw = raw_of(&items);
        Some(Probed { spec: ArgSpec { items, raw }, complete, error, forms, body: self.body.get() })
    }

    /// Items from `prefix` on, with `items` found before it; `bare` is where
    /// an optional argument is left out. With `branch`, forms an item leads
    /// to are derived as well.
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
        // A star is not given on the way on: the starred form of a command
        // may take other arguments than the one described (`\section*`).
        let mut star_seen = false;
        // A `#{` delimiter wants a group next, which is the probe's to offer.
        let mut group_next = false;
        let mut error = None;
        while items.len() < MAX_ITEMS {
            if std::mem::take(&mut group_next) {
                let Some((clipped, w)) = self.run(&prefix, ARG) else {
                    complete = false;
                    break;
                };
                // The `{` that ended the text before it is the one offered,
                // so the group it opens may still be read whole (xparse
                // `lm`) or by what it is handed to (`\def\a#1#{\hbox#1}`); only
                // that `{` read is it put back (`\def\a#1#{`).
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
                complete = false;
                break;
            };
            if prefix.is_empty() {
                error = plain.error.as_deref().and_then(|e| e.lines().next()).map(|e| e.trim().to_string());
            }
            // An empty text up to a `{` found earlier is an item already
            // taken; it wants nothing more.
            let demand =
                plain.demand.clone().filter(|d| !(d.at < prefix.len() && d.want == Want::Until && d.text == "{"));
            // What was offered so far is not what the command wants.
            if demand.as_ref().is_some_and(|d| d.at < prefix.len()) {
                complete = false;
                break;
            }
            // An optional item adds just itself to what is consumed, or leads
            // elsewhere (`\@ifnextchar[\a\b`), unless it is what the plain
            // call was refused for (`\def\a[#1]`).
            let at = prefix.len();
            let refused = |extra: &str| {
                plain.demand.as_ref().is_some_and(|d| {
                    d.at == at && d.want == Want::Literal && d.text.chars().next() == extra.chars().next()
                })
            };
            let adds = |extra: &str| {
                self.run(&prefix, extra)
                    .filter(|(n, w)| {
                        // Taken as text of a delimited argument, it is no item
                        // of its own (`\def\a#1#{…}` reads `*` as well).
                        !w.delimited.contains(&at)
                            && *n == base + extra.len()
                            && (same_demand(&plain, w, extra.len())
                                || (!refused(extra) && w.demand.as_ref().is_none_or(|d| d.at >= at + extra.len())))
                    })
                    .map(|(_, w)| w)
            };
            // A star form may read other arguments (`\@ifstar\a\b`). Where a
            // control sequence is wanted (`\newif`) a star is no form, unless
            // the command looks for one there itself.
            let looked = plain.looked_for.contains(&(at, '*'));
            let cs_here = plain.demand.is_none() && wants_cs(&plain, at);
            let star_same = !star_seen && (!cs_here || looked) && adds("*").is_some();
            // Or it reads other arguments than the plain form (`\@ifstar\a\b`,
            // `\a` taking two): the star was looked for, and taken.
            let star_own = !star_seen
                && !star_same
                && (!cs_here || looked)
                && (plain.demand.is_none() || looked)
                && self.run(&prefix, "*").is_some_and(|(n, w)| {
                    n >= 1
                        && !w.delimited.contains(&at)
                        && (looked || w.demand.as_ref().is_some_and(|d| d.at == at + 1 && d.want == Want::Until))
                });
            let star = star_same || star_own;
            let optional = if bare == Some(at) || cs_here { None } else { adds("[P]") };
            let optional_first = star && optional.is_some() && adds("[P]*").is_some() && adds("*[P]").is_none();
            if star && !optional_first {
                items.push(ArgType::Star);
                star_seen = true;
                if star_own {
                    form(format!("{prefix}*"), items.clone(), None);
                }
                continue;
            }
            // Characters the command looked for here, in the order it did:
            // an optional argument, a flag taken alone, an embellishment
            // followed by an argument, or the opening of a delimited
            // argument whose closing it then wants.
            let mut order: Vec<char> =
                plain.looked_for.iter().filter(|(p, c)| *p == at && *c != '*').map(|(_, c)| *c).collect();
            if !order.contains(&'[') {
                order.push('[');
            }
            let mut found = None;
            for c in order {
                if c == '[' {
                    if let Some(given) = &optional {
                        // Left out, the call reads on elsewhere (`\@ifnextchar[\a\b`,
                        // `\b` delimited): that is a form of its own.
                        if !same_demand(&plain, given, 3) {
                            form(prefix.clone(), items.clone(), Some(at));
                        }
                        found = Some((ArgType::Optional(default(given, &plain, at + 1)), "[P]".to_string()));
                        break;
                    }
                    continue;
                }
                let open = c.to_string();
                // A character after which the command wants a delimiter opens a delimited argument
                // (ltcmd `d()`): taken alone it only seems a flag, its argument running to the end.
                let close = self.run(&prefix, &open).and_then(|(_, w)| {
                    w.demand.clone().filter(|d| d.at == at + 1 && d.want == Want::Until).map(|d| d.text)
                });
                if close.is_none() && adds(&open).is_some() {
                    found = Some((ArgType::TokenFlag(c), open));
                    break;
                }
                let embellished = format!("{c}{ARG}");
                if close.is_none() && adds(&embellished).is_some() {
                    found = Some((ArgType::Embellishment(open), embellished));
                    break;
                }
                if let Some(close) = close {
                    let text = format!("{c}P{close}");
                    if let Some(given) = adds(&text) {
                        let required = plain.errors > given.errors;
                        let default = default(&given, &plain, at + 1);
                        if let [close] = close.chars().collect::<Vec<_>>()[..] {
                            found = Some((ArgType::Delimited { open: c, close, required, default }, text));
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
            // A scan the macro's own text began and that has all it needs: what TeX still looks for
            // (`plus` after `\hskip 1pt`) is no argument. One that began in the call goes on there.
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
                None if base == 0 => break,
                // all that was offered read up to the environment's `\end`: from here its body, no
                // argument, or an argument before it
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
            items.push(ArgType::Mandatory);
            prefix.push_str(ARG);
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
const QUANTITIES: [&str; 6] = ["number", "dimen", "glue", "mudimen", "muglue", "cs"];

/// The control sequence a `\newif` reads, as its signature writes it.
pub const SWITCH: &str = "\\if⟨name⟩";

/// A value of each quantity, as a call writes it.
fn sample(kind: &str) -> &'static str {
    match kind {
        "number" => "1",
        "mudimen" | "muglue" => "1mu",
        "cs" => "\\ifP",
        k if k == SWITCH => "\\ifP",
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
/// argument types (`‹super›u{\; }`).
pub fn raw_of(items: &[ArgType]) -> String {
    let mut raw = String::new();
    for item in items {
        match item {
            ArgType::Mandatory => raw.push('m'),
            ArgType::Star => raw.push('s'),
            ArgType::Optional(None) => raw.push('o'),
            ArgType::Optional(Some(d)) => raw.push_str(&format!("O{{{d}}}")),
            ArgType::Until(d) if d == "{" => raw.push('l'),
            ArgType::Until(d) => raw.push_str(&format!("u{{{d}}}")),
            ArgType::Literal(text) => raw.push_str(&format!("‹{text}›")),
            ArgType::Keyword { word, value: Some(value) } => raw.push_str(&format!("[{word} ⟨{value}⟩]")),
            ArgType::Keyword { word, value: None } => raw.push_str(&format!("[{word}]")),
            ArgType::Quantity(value) if value == SWITCH => raw.push_str(value),
            ArgType::Quantity(value) => raw.push_str(&format!("⟨{value}⟩")),
            ArgType::TokenFlag(c) => raw.push_str(&format!("t{c}")),
            ArgType::Delimited { open, close, required, default } => {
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
            ArgType::Embellishment(e) => raw.push_str(&format!("e{{{e}}}")),
        }
    }
    raw
}

/// The default an optional argument has, when it shows: the argument that
/// holds the given `[P]` (of the last call that is handed what follows it
/// as well, when there is one: the call the arguments are delivered to)
/// holds text of its own when `[P]` is left out.  The macro must be called
/// as often in both runs, or they did not go the same way through it.
fn default(given: &Watch, plain: &Watch, at: usize) -> Option<String> {
    let calls = |w: &Watch, b: &Bound| w.bound.iter().filter(|c| c.mac == b.mac && c.param == b.param).count();
    let holds = |b: &Bound| b.positions == [at];
    let delivered = given.bound.iter().rposition(|b| {
        holds(b) && given.bound.iter().any(|c| c.call == b.call && c.positions.iter().any(|p| *p > at + 1))
    });
    let found = delivered.or_else(|| given.bound.iter().position(holds))?;
    let slot = &given.bound[found];
    if calls(given, slot) != calls(plain, slot) {
        return None;
    }
    let same = |b: &&Bound| b.mac == slot.mac && b.param == slot.param;
    let nth = given.bound[..found].iter().filter(same).count();
    let left_out = plain.bound.iter().filter(same).nth(nth)?;
    // No text to show: an empty default, or the marker ltcmd hands a
    // left-out `o` (`\NoValue` since the 2026-06-01 kernel).
    let text = left_out.text.as_deref()?;
    let marker = matches!(text.trim(), r"\NoValue" | r"\c_novalue_tl");
    (left_out.positions.is_empty() && !text.trim().is_empty() && !marker).then(|| text.trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Intuition: a question about an older text gives way to the newer text at its next pause,
    /// whole: nothing it was building is kept. Pins [`abandonable`]: before, a hover or a
    /// completion asked after a run held the page's single worker up to 0.3 s while the next
    /// keystroke's run waited; a `OnceLock` filled on the way stays empty, a fresh question answers.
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
}
