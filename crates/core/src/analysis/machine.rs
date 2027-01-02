//! The interpreter: expands macros, runs primitives, and runs both arms of an undecided conditional before
//! joining them. Start at [`Machine`].

use crate::analysis::facts::Placed;
use crate::analysis::facts::{Code, Fault};
use crate::analysis::facts::{
    Definition, Diagnostic, Expansion, Facts, Load, LoadStatus, MeaningKind, Occurrence, Severity, Wrote,
};
use crate::analysis::graph::{CallGraph, ControlDep, DependencyGraph, EdgeKind, Parted, VertexTag};
use crate::caches::format::{self, Format};
use crate::engine::builtins::{
    DefMode, LoadKind, OccKind, Primitive, Typeset, category, kernel_meanings, pdf_string_skip,
};
use crate::engine::env::{Binding, Env, GroupKind, NodeId};
use crate::engine::loader::Resolver;
pub use crate::engine::tex::line_key;
use crate::engine::tex::{
    ArgSpec, Catcode, CatcodeTable, EndLineChar, FileId, Interner, MacroDef, Meaning, Mouth, Names, ParamItem,
    ParameterText, Span, Sym, TextClass, Tok, Token, text_of,
};
use crate::fixed::{HashMap, HashSet, LookupMap};
use crate::plugins::Plugins;
use crate::project::build_files::Project;
use crate::project::config::{Clock, Config, stack_here};
pub use crate::project::overlay::NO_FILE;
use crate::util::seen::{self, Seen};
use crate::util::timing::{Phase, Timings};
pub(crate) use calls::{Deed, WriteText};
pub use checkpoint::setup_key;
pub use checkpoint::{BetweenRuns, Checkpoints, Lax, Packing, Preview, RunHooks, same_file};
pub(crate) use classes::decide;
use explore::Choice;
pub(crate) use may_run::{LuaKey, LuaSet};
use package_cache::Delta;
pub use package_cache::prune as prune_caches;
pub use package_cache::served as cache_served;
pub use package_cache::{TreeSize, tree_sizes};
pub use satex_tex::analysis::machine::*;
pub use start::Deferred;
pub use start::Doubt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
pub use stream::{PREFIX, Passed, Stream, passing, streaming};

pub(crate) mod classes;

mod calls;

mod checkpoint;

mod clock;
pub use clock::ClockUse;
pub(crate) use install::clock_said;

pub mod directive;

mod gullet;

mod apart;

pub mod explore;

mod inspect;

mod package_cache;

mod provisional;

mod stream;

named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
    pub enum Step {
        Expand => "expand",
        Execute => "execute",
        Define => "define",
        Assign => "assign",
        OpenGroup => "open-group",
        CloseGroup => "close-group",
        Condition => "condition",
        Branch => "branch",
        OpenFile => "open-file",
        CloseFile => "close-file",
        Widen => "widen",
        Undefined => "undefined",
    }
}

#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Event {
    /// `None` in a run gone on from a state that counted no steps.
    pub index: Option<u32>,
    pub nth: u32,
    pub depth: u16,
    pub kind: Step,
    pub name: Sym,
    pub span: Span,
    pub detail: Option<Box<str>>,
    pub ahead: Option<Box<str>>,
    pub fork: Box<str>,
    pub queued: Box<[(Box<str>, u8)]>,
    pub meanings: Box<[(Sym, Box<str>)]>,
    pub state: Option<Box<serde_json::Value>>,
    #[serde(default)]
    pub set: u32,
    #[serde(default)]
    pub call: Option<Box<TracedCall>>,
}

#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct TracedCall {
    pub parameters: Box<str>,
    pub body: Box<str>,
    pub arguments: Box<[Box<str>]>,
}

#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct FileInfo {
    pub path: String,
    pub kind: LoadKind,
    /// The name diagnostics use: path below the main file's folder, else base name (with directory if two files share it).
    pub short: String,
    #[serde(default)]
    pub built: bool,
    #[serde(default)]
    pub sought: bool,
    /// The document's own files read it as text, and no TeX tree holds it: the author's, wherever it lies.
    #[serde(default)]
    pub authored: bool,
    #[serde(skip)]
    pub(crate) below: Below,
}

/// A main file's path and whether [`FileInfo::path`] lies in its folder. A cache of an answer the two paths
/// decide, so it takes no part in comparing files.
#[derive(Clone, Default)]
pub(crate) struct Below(std::sync::OnceLock<(std::sync::Arc<str>, bool)>);

impl PartialEq for Below {
    fn eq(&self, _: &Below) -> bool {
        true
    }
}

pub(crate) fn named(dir: &Path, name: &str, path: &Path) -> bool {
    if Path::new(name).file_name() != path.file_name() {
        return false;
    }
    plain(&dir.join(name)) == plain(path)
}

fn plain(path: &Path) -> PathBuf {
    path.components().filter(|c| *c != std::path::Component::CurDir).collect()
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct BuildPending {
    pub run: u32,
    pub files: Vec<(PathBuf, String)>,
    pub widened: Vec<PathBuf>,
    pub written: Vec<(PathBuf, Vec<String>)>,
    pub runs: Vec<RunFiles>,
}

/// Kept encoded or as files to rerun from: a whole `Analysis` kept would double the memory.
enum Report {
    /// The build files before that run. Running it again from them rebuilds it. Used because encoding every
    /// run is slow.
    Files(Vec<(PathBuf, Option<String>)>),
    Encoded(Box<Encoded>),
}

struct Encoded {
    bytes: Vec<u8>,
    timings: Timings,
    started: Option<std::time::Instant>,
    caching: std::time::Duration,
    hot: Option<Box<Hot>>,
    run: u64,
}

impl Report {
    fn keep(mut a: Analysis, verbose: bool) -> Option<Report> {
        let clock = std::time::Instant::now();
        let bytes = match crate::fixed::shared::with(|| postcard::to_allocvec(&a)) {
            Ok(bytes) => bytes,
            Err(e) => {
                crate::util::progress::note!("satex: the build run's report was not kept: {e}");
                return None;
            }
        };
        if verbose {
            let (mib, took) = (bytes.len() >> 20, clock.elapsed().as_secs_f64());
            crate::util::progress::note!("satex: build run kept as its report, {mib} MiB in {took:.2}s");
        }
        let (timings, hot) = (std::mem::take(&mut a.timings), a.hot.take());
        let encoded = Encoded { bytes, timings, started: a.started, caching: a.caching, hot, run: a.run };
        Some(Report::Encoded(Box::new(encoded)))
    }
}

impl Encoded {
    fn open(self) -> Option<Analysis> {
        let mut a: Analysis = crate::fixed::shared::with(|| postcard::from_bytes(&self.bytes)).ok()?;
        (a.timings, a.started, a.caching, a.hot, a.run) =
            (self.timings, self.started, self.caching, self.hot, self.run);
        Some(a)
    }
}

thread_local! {
    /// For tests: the build's time counts as used up after this run (0: the clock decides).
    #[doc(hidden)]
    pub static BUILD_CUT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    #[doc(hidden)]
    pub static RUN_CUT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// For tests: [`RUN_CUT`]'s run is cut after this many steps.
    #[doc(hidden)]
    pub static RUN_CUT_AFTER: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    #[doc(hidden)]
    pub static BUGS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static CUT_NOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    static IN_BUILD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub type Unfinished = (Option<Box<Analysis>>, BuildPending);

#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct LimitHit {
    #[serde(with = "crate::fixed::leaked")]
    pub key: crate::fixed::Str,
    pub value: u64,
    pub at: Span,
    pub count: u32,
}

impl LimitHit {
    pub fn shown(&self) -> String {
        match self.key == "memory" {
            true => bytesize::ByteSize::b(self.value).display().iec().to_string(),
            false => self.value.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Gap<'a> {
    Fatal(Span),
    Skipped(&'a Diagnostic),
    IncludeOnly,
    Budget(Option<&'a LimitHit>),
}

impl Gap<'_> {
    fn ends(&self) -> bool {
        match self {
            Gap::Fatal(_) | Gap::Budget(_) => true,
            Gap::Skipped(d) => {
                d.code == Code::AnalysisEndedEarly || d.code == Code::UnresolvedInput && d.rest().is_some()
            }
            Gap::IncludeOnly => false,
        }
    }
}

#[derive(Debug)]
pub struct Coverage<'a>(pub Vec<Gap<'a>>);

impl<'a> Coverage<'a> {
    pub fn complete(&self) -> bool {
        self.0.is_empty()
    }

    pub fn ended(&self) -> bool {
        !self.0.iter().any(Gap::ends)
    }

    pub fn partial(&self) -> bool {
        self.0.iter().any(|g| !matches!(g, Gap::IncludeOnly))
    }

    pub fn first(&self) -> Option<Gap<'a>> {
        self.0.first().copied()
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct FormatInfo {
    pub source: String,
    pub definitions: usize,
    pub cached: bool,
    pub cache: Option<String>,
    pub reached: u32,
    pub lines: u32,
    pub steps: u64,
    pub fast: u64,
    pub rebuilt: Option<String>,
    pub definers: Vec<String>,
    #[serde(default)]
    pub catcodes: Vec<(char, u8)>,
}

impl FormatInfo {
    pub(crate) fn read(&self) -> impl serde::Serialize + '_ {
        (&self.source, self.definitions, &self.definers, &self.catcodes)
    }

    pub fn complete(&self) -> bool {
        self.lines == 0 || self.reached * 10 >= self.lines * 9
    }

    pub fn table(format: Option<&Self>) -> CatcodeTable {
        let mut table = CatcodeTable::latex();
        table.apply(format.map_or(&[][..], |f| &f.catcodes));
        table
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Metadata {
    #[serde(with = "crate::fixed::leaked")]
    pub field: crate::fixed::Str,
    pub text: String,
    pub source: String,
}

pub type ContextProbes = HashMap<Sym, Vec<(Option<Sym>, Option<String>)>>;

#[derive(Clone, Default)]
pub(crate) struct FontWatch {
    pub(crate) names: Option<[Option<Sym>; crate::engine::commands::NFSS.len()]>,
    /// Held, not only pointed at, so a reused address cannot pass for an unchanged body.
    pub(crate) bodies: [Option<crate::engine::tex::Body>; crate::engine::commands::NFSS.len()],
    pub(crate) at: [Option<*const [Token]>; crate::engine::commands::NFSS.len()],
    pub(crate) state: u16,
    pub(crate) font: u16,
    pub(crate) stop: Option<Sym>,
    pub(crate) french: bool,
    pub(crate) pick: Option<(Sym, Sym, Sym)>,
}

/// Name and size of a `\font` (tex.web § 1257).
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct FontUse {
    pub name: String,
    pub size: crate::engine::value::Scaled,
    #[serde(default)]
    pub native: bool,
}

pub static HOT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! {
    static COUNTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn counting<T>(f: impl FnOnce() -> T) -> T {
    crate::util::slot::within(&COUNTING, true, f).0
}

fn counted() -> bool {
    HOT.load(std::sync::atomic::Ordering::Relaxed) || COUNTING.get()
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Hot {
    pub steps: LookupMap<(FileId, u32), u64>,
    pub forks: LookupMap<(FileId, u32), u64>,
    pub joins: LookupMap<(FileId, u32), u64>,
    pub heads: LookupMap<(FileId, u32), u64>,
    line: Option<((FileId, u32), u64)>,
    read: LookupMap<(FileId, u32), u64>,
    reading: Option<((FileId, u32), u64)>,
    #[serde(with = "crate::fixed::leaked_map")]
    pub untyped: HashMap<(&'static str, u32), u64>,
    pub by_paths: [u64; 8],
    pub replayed: u64,
}

impl Analysis {
    pub fn spelled(&self, toks: &[Token]) -> String {
        self.spelled_in(&self.env, toks, 0)
    }

    pub(crate) fn spelled_in(&self, env: &Env, toks: &[Token], depth: u16) -> String {
        const DEEP: u16 = 4;
        const HOLE: &str = "⟨?⟩";
        let own = |t: &Token| match t.tok {
            Tok::Cs(sym) => self.interner.name(sym).starts_with('\u{2}'),
            Tok::Chr(c, _) => crate::engine::tex::is_unknown_char(c),
            _ => false,
        };
        let mut out = String::new();
        for run in toks.chunk_by(|a, b| !own(a) && !own(b)) {
            if !own(&run[0]) {
                out.push_str(&crate::engine::tex::detokenize(run, &self.interner));
                continue;
            }
            let slot = run[0].cs().and_then(|sym| Some((self.interner.name(sym), env.slot(sym)?)));
            let one_of = |name: &str| name.strip_prefix(UNKNOWN_NAME).is_some_and(|n| n.starts_with(explore::ONE_OF));
            let text = match slot {
                Some((name, Binding { may: Some(may), .. })) if one_of(name) && depth < DEEP => {
                    let mut texts: Vec<String> = (may.iter().filter_map(|m| m.as_macro()))
                        .map(|m| self.spelled_in(env, &m.replacement_text, depth + 1))
                        .collect();
                    texts.dedup();
                    format!("{{{}}}", texts.join("|"))
                }
                _ => {
                    let name = run[0].cs().map_or("", |sym| self.interner.name(sym));
                    crate::engine::scan::typed_range(name).map_or(HOLE.into(), |n| n.shown(false))
                }
            };
            if text != HOLE || !out.ends_with(HOLE) {
                out.push_str(&text);
            }
        }
        out
    }

    pub(crate) fn heat(&mut self, table: fn(&mut Hot) -> &mut LookupMap<(FileId, u32), u64>, span: Span) {
        if let Some(hot) = &mut self.hot {
            *table(hot).entry((span.file, span.line)).or_default() += 1;
        }
    }

    pub(crate) fn heat_step(&mut self, span: Span, reading: Option<(FileId, u32)>) {
        let now = self.steps;
        let Some(hot) = &mut self.hot else { return };
        let on = |line, last: &mut Option<((FileId, u32), u64)>, table: &mut LookupMap<(FileId, u32), u64>| {
            if last.is_none_or(|l| l.0 != line)
                && let Some((was, from)) = last.replace((line, now))
            {
                *table.entry(was).or_default() += now.saturating_sub(from);
            }
        };
        on((span.file, span.line), &mut hot.line, &mut hot.steps);
        if let Some(reading) = reading {
            on(reading, &mut hot.reading, &mut hot.read);
        }
    }

    pub fn line_steps(&self) -> LookupMap<(FileId, u32), u64> {
        self.hot.as_ref().map(|hot| self.steps_to_here(&hot.steps, hot.line)).unwrap_or_default()
    }

    pub fn read_steps(&self) -> LookupMap<(FileId, u32), u64> {
        self.hot.as_ref().map(|hot| self.steps_to_here(&hot.read, hot.reading)).unwrap_or_default()
    }

    fn steps_to_here(
        &self,
        table: &LookupMap<(FileId, u32), u64>,
        last: Option<((FileId, u32), u64)>,
    ) -> LookupMap<(FileId, u32), u64> {
        let mut steps = table.clone();
        if let Some((line, from)) = last {
            *steps.entry(line).or_default() += self.steps.saturating_sub(from);
        }
        steps.retain(|_, n| *n > 0);
        steps
    }

    pub fn hotspots(&self, n: usize) -> Vec<String> {
        let Some(hot) = &self.hot else { return Vec::new() };
        let steps = self.line_steps();
        let forks: u64 = hot.forks.values().sum();
        let (r, slots) = (
            crate::engine::env::RESUMES.load(std::sync::atomic::Ordering::Relaxed),
            crate::engine::env::RESUME_SLOTS.load(std::sync::atomic::Ordering::Relaxed),
        );
        let by: Vec<String> =
            hot.by_paths.iter().enumerate().map(|(i, n)| format!("{}:{}", i + 1, compact_count(*n))).collect();
        let switches = format!(
            "  paths: {} forks, {} resumes carrying {} slots\n  steps by live paths {}, replayed {}",
            compact_count(forks),
            compact_count(r),
            compact_count(slots),
            by.join(" "),
            compact_count(hot.replayed)
        );
        let tables = [("steps", &steps), ("forks", &hot.forks), ("joins", &hot.joins), ("heads", &hot.heads)];
        tables
            .iter()
            .filter(|(_, t)| !t.is_empty())
            .map(|(name, t)| {
                let mut rows: Vec<_> = t.iter().collect();
                rows.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
                let at = rows.iter().take(n).map(|((f, l), c)| {
                    let file = self.file_name(*f);
                    let l = self.shown_line(*f, *l);
                    format!("{} {}:{l}", compact_count(**c), file.rsplit('/').next().unwrap_or(file))
                });
                format!("  hot {name} {}", at.collect::<Vec<_>>().join("  "))
            })
            .chain(std::iter::once(switches))
            .chain({
                let mut rows: Vec<_> = hot.untyped.iter().collect();
                rows.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
                rows.into_iter()
                    .map(|(at, n)| format!("  untyped-unknown made at {}:{}: {n}", at.0, at.1))
                    .collect::<Vec<_>>()
            })
            .collect()
    }
}

pub fn compact_count(n: u64) -> String {
    crate::util::progress::compact(n)
}

pub type RunFiles = Vec<(String, Option<String>)>;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Analysis {
    pub interner: Interner,
    pub graph: DependencyGraph,
    pub calls: Seen<CallGraph, { seen::CALLS }>,
    pub observed: Seen<CallGraph, { seen::CALLS }>,
    pub files: Vec<FileInfo>,
    pub main_file: FileId,
    pub literate: Option<crate::project::literate::Literate>,
    pub project: Project,
    pub plugins: Plugins,
    pub distribution: crate::caches::distribution::Distribution,
    pub document_depth: Option<u16>,
    pub preamble_cost: Option<(usize, u64)>,
    pub entry: Vec<Option<Span>>,
    pub format: Option<FormatInfo>,
    pub config: Option<PathBuf>,
    #[serde(with = "crate::fixed::json")]
    pub settings: Config,
    pub metadata: Vec<Metadata>,
    pub kernel_sites: Rc<HashMap<Sym, Span>>,
    pub fonts: std::collections::BTreeMap<u32, FontUse>,
    pub font_states: Vec<crate::analysis::facts::FontState>,
    pub env: Seen<Env, { seen::ENV }>,
    #[serde(default)]
    pub wild: Wild,
    pub catcodes: CatcodeTable,
    #[serde(skip)]
    pub timings: Timings,
    pub facts: Facts,
    pub trace: crate::fixed::Chunked<Event>,
    pub typeset: String,
    pub steps: u64,
    /// Bumped when `steps` is set instead of counted. Steps of different epochs cannot be subtracted.
    #[serde(default)]
    pub step_epoch: u64,
    pub load_steps: u64,
    pub served_steps: u64,
    pub limits: Vec<LimitHit>,
    pub lines: u64,
    pub exhausted: bool,
    /// Where TeX's fatal stop left each open file, outermost first. Findings past these are dropped.
    #[serde(default)]
    pub stopped: Vec<Span>,
    #[serde(skip)]
    pub started: Option<std::time::Instant>,
    /// Not counted towards `limits.seconds`.
    #[serde(skip)]
    pub caching: std::time::Duration,
    pub journal_size: usize,
    pub held_tokens_left: usize,
    pub loop_heads: usize,
    pub peak_paths: usize,
    pub peak_output_paths: usize,
    /// `steps` counts only part of the work of paths.
    pub forks: u64,
    pub output_forks: u64,
    #[serde(default)]
    pub call_memo: [u64; 4],
    #[serde(default)]
    pub call_memo_carried: [u64; 3],
    #[serde(default)]
    pub hot: Option<Box<Hot>>,
    pub joined_slots: u64,
    pub memory_reported: usize,
    pub untyped: u64,
    pub package_caches: Vec<(String, String, String)>,
    pub written: RunFiles,
    pub origins: Option<std::collections::BTreeMap<String, Vec<Span>>>,
    pub written_runs: Seen<Vec<RunFiles>, { seen::BUILD }>,
    pub build_runs: u32,
    #[serde(skip)]
    pub build_pending: Option<Box<BuildPending>>,
    #[serde(skip)]
    pub build_files: Vec<(PathBuf, String)>,
    pub class_caches: std::collections::BTreeSet<String>,
    #[serde(default)]
    pub clock: ClockUse,
    /// A test compared text the files of an earlier run gave, such as the page of a label.
    #[serde(default)]
    pub labels_tested: bool,
    pub cached_files: crate::fixed::HashSet<FileId>,
    pub preamble: Option<Box<(Env, CatcodeTable)>>,
    pub kernel: Option<Box<Env>>,
    #[serde(default)]
    pub lua: Rc<crate::plugins::lua::run::Record>,
    #[serde(skip)]
    pub probes: Seen<
        crate::fixed::Mutex<HashMap<(Sym, crate::analysis::probe::State), crate::analysis::probe::Found>>,
        { seen::OPEN },
    >,
    #[serde(skip)]
    pub faults: Seen<crate::fixed::Mutex<HashMap<Sym, crate::analysis::probe::Kept<Option<String>>>>, { seen::OPEN }>,
    #[serde(skip)]
    pub sandboxes: crate::analysis::probe::Sandboxes,
    #[serde(skip)]
    pub context_probes: Seen<crate::fixed::Mutex<ContextProbes>, { seen::OPEN }>,
    #[serde(skip)]
    pub role_sources: crate::project::told::Told<crate::analysis::roles::Sources>,
    #[serde(skip)]
    pub tagging: crate::project::told::Told<Option<Box<crate::analysis::tagging::Tagging>>>,
    #[serde(skip)]
    pub probed_roles:
        Seen<crate::fixed::Mutex<crate::fixed::HashMap<String, Vec<crate::analysis::roles::Role>>>, { seen::OPEN }>,
    #[serde(skip)]
    pub bib: crate::project::told::Told<Vec<crate::plugins::bib::Entry>>,
    #[serde(skip)]
    pub defined: std::sync::OnceLock<(usize, crate::fixed::HashMap<Sym, Vec<usize>>)>,
    #[serde(skip)]
    pub scope_rows: Seen<std::sync::OnceLock<crate::project::told::Kept>, { seen::OPEN }>,
    #[serde(skip)]
    pub explained: Seen<std::sync::OnceLock<crate::project::told::Kept>, { seen::OPEN }>,
    #[serde(skip)]
    pub said: crate::project::told::Told<crate::project::told::Kept>,
    #[serde(skip)]
    pub run: u64,
    #[serde(skip)]
    pub since: Option<Since>,
    #[serde(skip)]
    pub stored: Option<u64>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Since {
    pub run: u64,
    pub window: Option<(FileId, u32, u32)>,
    pub bindings: bool,
    pub rows: Option<[(usize, usize); 3]>,
    pub lines: Rc<[LineShape]>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LineShape {
    pub line: u32,
    pub kept: u32,
    pub gone: u32,
    pub by: i64,
}

impl Since {
    pub fn moved(&self, was: Span, now: Span) -> bool {
        let edited = |s: Span| self.window.is_some_and(|(file, lo, hi)| s.file == file && (lo..=hi).contains(&s.line));
        if !edited(was) && !edited(now) {
            return was == now;
        }
        let Some(shape) = self.lines.iter().find(|s| s.line == was.line) else { return false };
        (was.file, was.line) == (now.file, now.line)
            && match was.col <= shape.kept {
                true => now.col == was.col,
                false => was.col > shape.kept + shape.gone && i64::from(now.col) == i64::from(was.col) + shape.by,
            }
    }

    fn alike<T: Placed + Clone + PartialEq>(
        &self,
        new: &crate::fixed::Chunked<T>,
        old: &crate::fixed::Chunked<T>,
        rows: (usize, usize),
    ) -> bool {
        new.differing(old, |a, b| a == b).iter().all(|i| (rows.0..rows.1).contains(i))
            && (rows.0..rows.1).all(|i| new.get(i).zip(old.get(i)).is_some_and(|(a, b)| self.moved_row(a, b)))
    }

    fn listed<T: Placed + Clone + PartialEq>(&self, new: &[T], old: &[T]) -> bool {
        new.len() == old.len() && new.iter().zip(old).all(|(a, b)| self.moved_row(a, b))
    }

    fn moved_row<T: Placed + Clone + PartialEq>(&self, new: &T, old: &T) -> bool {
        let (mut a, mut b) = (new.clone(), old.clone());
        let (mut now, mut was) = (Vec::new(), Vec::new());
        for (row, at) in [(&mut a, &mut now), (&mut b, &mut was)] {
            row.places(&mut |s| at.push(std::mem::take(s)));
        }
        a == b && now.len() == was.len() && was.iter().zip(&now).all(|(was, now)| self.moved(*was, *now))
    }
}

static RUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

const PAUSE_MASK: u64 = (1 << 10) - 1;

const CHECK_INTERVAL: u64 = 256;

/// An identity key for a call's shape, not a limit on what runs.
const SHAPE_TOKENS: usize = 64;

/// A cached load leaves out the last two where it never looked at them.
type ListsState = (ModesState, Option<ListState>, Option<(crate::engine::mode::Last, crate::engine::mode::Dim)>);

type ModesState = (crate::engine::mode::Modes, Option<(Span, u32)>, crate::engine::mode::Modes, bool, bool);

type ListState = (u16, Option<crate::engine::mode::Natural>);

const NAME_ROOM: usize = 48;

const SHAPE_MEMO: usize = 1024;

const UNWRITTEN: usize = 1024;

const SPARE_TOKENS: usize = 64;

/// The hashes are exact and ignoring unknown-text serials (the second filled at the first approximated read).
type ShapeSlot = Option<(Rc<[Token]>, usize, u64, Option<Option<u64>>)>;

pub fn peak_memory() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|l| l.strip_prefix("VmHWM:")).and_then(|v| v.split_whitespace().next()?.parse().ok())
}

pub struct Recursion {
    pub name: Sym,
    pub cycle: Vec<Sym>,
    pub observed: bool,
}

pub fn counter_prefix(interner: &Interner, env: &Env) -> Option<String> {
    let value = env.meaning(interner.lookup("value")?);
    let m = value.as_macro()?;
    let is = |t: &Token, p: Primitive| t.cs().is_some_and(|s| env.meaning(s).prim() == Some(p));
    let [open, prefix @ .., last, close] = &m.replacement_text[..] else { return None };
    let simple = m.parameter_text.arity == 1 && m.parameter_text.items.len() == 1;
    if !(simple && is(open, Primitive::Csname) && last.tok == Tok::Param(1) && is(close, Primitive::Endcsname)) {
        return None;
    }
    let chr = |t: &Token| match t.tok {
        Tok::Chr(c, Catcode::Letter | Catcode::Other) => Some(c),
        _ => None,
    };
    prefix.iter().map(chr).collect()
}

pub struct Counters {
    prefix: String,
    names: crate::fixed::HashMap<u16, Vec<String>>,
}

impl Counters {
    pub fn of(analysis: &Analysis) -> Counters {
        let prefix = counter_prefix(&analysis.interner, &analysis.env).filter(|p| !p.is_empty()).unwrap_or_default();
        let mut names: crate::fixed::HashMap<u16, Vec<String>> = Default::default();
        for sym in (0..analysis.interner.len() as u32).map(Sym).filter(|_| !prefix.is_empty()) {
            let Some(name) = analysis.interner.name(sym).strip_prefix(prefix.as_str()) else { continue };
            if let Some(n) = register(&analysis.env.meaning(sym)).filter(|_| !name.is_empty()) {
                names.entry(n).or_default().push(name.to_string());
            }
        }
        names.values_mut().for_each(|n| n.sort());
        Counters { prefix, names }
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.values().flatten().map(String::as_str)
    }

    pub fn others(&self, name: &str) -> Vec<&str> {
        let same = self.names.values().find(|n| n.iter().any(|n| n == name));
        same.into_iter().flatten().map(String::as_str).filter(|n| *n != name).collect()
    }

    pub fn others_of_register(&self, name: &str) -> Vec<&str> {
        name.strip_prefix(self.prefix.as_str()).map(|n| self.others(n)).unwrap_or_default()
    }
}

fn register(meaning: &Meaning) -> Option<u16> {
    match meaning {
        Meaning::Register(crate::engine::tex::RegKind::Count, n) if *n != crate::engine::tex::UNNUMBERED => Some(*n),
        _ => None,
    }
}

impl Analysis {
    pub fn tex_steps(&self) -> u64 {
        seen::note(seen::STEPS);
        self.steps + self.call_memo[2]
    }

    fn main_dir(&self) -> PathBuf {
        let main = self.files.get(usize::from(self.main_file)).map(|f| f.path.as_str()).unwrap_or_default();
        crate::project::paths::dir_of(Path::new(main))
    }

    pub fn defs_of(&self, name: Sym) -> std::borrow::Cow<'_, [usize]> {
        let defs = &self.facts.defs;
        let (of, index) = crate::util::progress::built(&self.defined, || {
            let mut index: crate::fixed::HashMap<Sym, Vec<usize>> = Default::default();
            defs.iter().enumerate().for_each(|(i, d)| index.entry(d.name).or_default().push(i));
            (defs.len(), index)
        });
        match *of == defs.len() {
            true => index.get(&name).map(Vec::as_slice).unwrap_or_default().into(),
            false => defs.iter().enumerate().filter(|(_, d)| d.name == name).map(|(i, _)| i).collect(),
        }
    }

    /// In the installation, or in a folder laid out as a TeX tree (`texmf`, `texmf-dist`, ...).
    pub fn in_tex_tree(&self, path: &Path) -> bool {
        let real = std::fs::canonicalize(path);
        let path = real.as_deref().unwrap_or(path);
        let texmf =
            |c: std::path::Component| c.as_os_str().to_str().is_some_and(|c| c == "texmf" || c.starts_with("texmf-"));
        path.components().any(texmf)
            || self
                .distribution
                .roots
                .iter()
                .any(|r| path.starts_with(std::fs::canonicalize(r).as_deref().unwrap_or(r)))
    }

    /// Whether the text of `file` is the author's: what is found in it is shown. Whether a fix may change it is
    /// asked separately.
    pub fn project_file(&self, file: FileId) -> bool {
        // a text of satex's own (U+0002) stands for what an author types, from whatever folder satex is started
        if file == self.main_file || self.files.get(usize::from(file)).is_some_and(|f| f.path.starts_with('\u{2}')) {
            return true;
        }
        self.files.get(usize::from(file)).is_some_and(|f| {
            let main = self.file_name(self.main_file);
            let ask = || crate::project::paths::within(&self.main_dir(), Path::new(&f.path));
            let (of, below) = f.below.0.get_or_init(|| (main.into(), ask()));
            let below = if **of == *main { *below } else { ask() };
            (below || f.authored) && !f.built && !self.built_path(&self.main_dir(), Path::new(&f.path))
        })
    }

    /// A build file is one that the run or a program it ran writes. Reading it reads the run's own output.
    pub fn build_file(&self, path: &Path) -> bool {
        let dir = self.main_dir();
        self.built_path(&dir, path) || self.files.iter().any(|f| f.built && Path::new(&f.path) == path)
    }

    /// [`Analysis::build_file`] of every file at once. The disk is asked last.
    pub fn build_files_read(&self) -> Vec<bool> {
        let dir = self.main_dir();
        let built: HashSet<&Path> = self.files.iter().filter(|f| f.built).map(|f| Path::new(&f.path)).collect();
        let written: HashSet<PathBuf> = self.written.iter().map(|(name, _)| plain(&dir.join(name))).collect();
        let of = |path: &Path| {
            built.contains(path) || written.contains(&plain(path)) || self.settings.load.is_build_file(path)
        };
        self.files.iter().map(|f| of(Path::new(&f.path))).collect()
    }

    fn built_path(&self, dir: &Path, path: &Path) -> bool {
        self.settings.load.is_build_file(path) || self.written.iter().any(|(name, _)| named(dir, name, path))
    }

    /// Whether the next build starts without `build_files`: a document that tests a value of theirs can settle on what
    /// only they say. One that ends on a join swings between its values: the join is all of them, no old one.
    pub fn starts_anew(&self) -> bool {
        let joined = |t: &str| t.chars().any(crate::engine::tex::written_join);
        self.labels_tested && !self.build_files.iter().any(|(_, text)| joined(text))
    }

    pub fn shown_line(&self, file: FileId, line: u32) -> u32 {
        if line & Span::KEPT == 0 {
            return line;
        }
        let Some(path) = self.file_path(file) else { return 1 };
        let held = |text: &str| crate::engine::tex::kept_line(text, line);
        let dir = self.main_dir();
        let written = self.written.iter().filter(|(name, _)| named(&dir, name, path));
        (written.filter_map(|(_, text)| text.as_deref()).find_map(held))
            .or_else(|| self.build_files.iter().find(|(at, _)| at == path).and_then(|(_, text)| held(text)))
            .or_else(|| held(&crate::project::overlay::text(path)?))
            .unwrap_or(1)
    }

    pub fn defined(&self, name: &str) -> bool {
        self.interner.lookup(name).is_some_and(|sym| self.env.is_defined(sym))
    }

    pub fn file_path(&self, file: FileId) -> Option<&Path> {
        self.files.get(usize::from(file)).map(|f| Path::new(f.path.as_str()))
    }
}

pub fn loaded(analysis: &Analysis, name: &str) -> bool {
    let missing = crate::analysis::facts::LoadStatus::NotFound;
    analysis.facts.loads.iter().any(|load| load.kind.is_package() && load.name == name && load.status != missing)
}

pub fn macro_text(analysis: &Analysis, name: &str) -> Option<String> {
    let sym = analysis.interner.lookup(name)?;
    match analysis.env.meaning(sym) {
        crate::engine::tex::Meaning::Macro(m) if m.arity() == 0 => {
            Some(crate::engine::tex::text_of(&m.replacement_text, &analysis.interner))
        }
        _ => None,
    }
}

fn bare_config() -> Config {
    Config {
        load: crate::project::config::Load { format: false, ..Default::default() },
        texmf: crate::project::config::Texmf { kpsewhich: false, ..Default::default() },
        ..Config::default()
    }
}

impl Analysis {
    pub fn recursion(&self) -> Vec<Recursion> {
        let expanded: crate::fixed::HashSet<Sym> = self.facts.expansions.iter().map(|e| e.name).collect();
        let in_document: crate::fixed::HashSet<Sym> =
            self.facts.defs.iter().filter(|d| d.span.file == self.main_file).map(|d| d.name).collect();
        let mut out: Vec<Recursion> = self
            .observed
            .recursive()
            .into_iter()
            .map(|(name, cycle)| Recursion { name, cycle, observed: true })
            .collect();
        let unread = in_document.into_iter().filter(|s| !expanded.contains(s));
        let cycles = self.calls.recursive_among(unread).into_iter();
        out.extend(cycles.map(|(name, cycle)| Recursion { name, cycle, observed: false }));
        out
    }

    pub fn empty() -> Analysis {
        Machine::new(&bare_config(), PathBuf::new()).out
    }

    pub fn sketch(source: &str, files: &[PathBuf], cfg: &Config, mut loads: Vec<Load>) -> Analysis {
        let main = files.first().map(PathBuf::as_path);
        let mut m = Machine::new(cfg, Machine::base_of(main));
        for path in files {
            let kind = match crate::project::config::Profile::of_name(Some(path)) {
                Some(crate::project::config::Profile::Package) => LoadKind::Package,
                Some(crate::project::config::Profile::Class) => LoadKind::Class,
                _ => LoadKind::Input,
            };
            m.register_file(path.display().to_string(), kind);
        }
        start::as_settled(source, main, cfg, || m.read_plugins(source, main));
        let base = m.base.clone();
        let mut seen = HashSet::default();
        for load in loads.iter_mut().filter(|l| l.kind.is_package()) {
            load.path = m.resolver.resolve(&load.name, load.kind, &base).map(|p| p.display().to_string());
            load.status = match load.path.is_some() {
                true if !seen.insert(load.name.clone()) => LoadStatus::AlreadyLoaded,
                true => LoadStatus::Read,
                false => LoadStatus::NotFound,
            };
        }
        m.out.facts.loads = loads;
        m.out.distribution = m.resolver.distribution().clone();
        m.out
    }

    /// Both places are first traced to a file they share: an `\input` file's definition stands at its `\input`.
    pub fn visible_in(&self, span: Span, file: FileId, line: u32, col: u32) -> bool {
        let entry = |id: FileId| self.entry.get(id as usize).copied().flatten();
        let (mut file, mut line, mut col) = (file, line, col);
        loop {
            if span.file == file {
                return span.before(line, col);
            }
            match entry(file) {
                Some(call) if file != self.main_file => (file, line, col) = (call.file, call.line, call.col),
                _ => break,
            }
        }
        match entry(span.file) {
            Some(call) if span.file != self.main_file => self.visible_in(call, file, line, col),
            _ => false,
        }
    }

    pub fn stopped(&self) -> bool {
        self.exhausted || self.limits.iter().any(|l| matches!(l.key, "seconds" | "memory"))
    }

    pub fn may_be_named(&self, name: &str) -> bool {
        self.wild.matches(name)
    }

    /// A run that a bug of satex ended: nothing of it is kept, and no later run goes on from it.
    pub fn crashed(&self) -> bool {
        self.facts.diagnostics.iter().any(|d| d.code == Code::InternalError)
    }

    pub fn includeonly(&self) -> bool {
        self.interner.lookup("if@partsw").is_some_and(|sym| {
            self.env.meaning(sym).prim() != Some(Primitive::If(crate::engine::builtins::Cond::False))
        })
    }

    /// Every claim that something is absent, unused or never closed rests on this.
    pub fn coverage(&self) -> Coverage<'_> {
        let mut gaps: Vec<Gap<'_>> = self.stopped.first().map(|&at| Gap::Fatal(at)).into_iter().collect();
        let cut = |code: Code| matches!(code, Code::AnalysisEndedEarly | Code::LimitReached);
        let skipped = |d: &&Diagnostic| cut(d.code) || d.code.meaning().reach == crate::analysis::facts::Reach::Lacks;
        gaps.extend(self.facts.diagnostics.iter().filter(skipped).map(Gap::Skipped));
        if self.includeonly() {
            gaps.push(Gap::IncludeOnly);
        }
        if self.stopped() {
            let budget = self.limits.iter().rfind(|l| matches!(l.key, "seconds" | "memory"));
            gaps.push(Gap::Budget(budget.or_else(|| self.limits.last())));
        }
        Coverage(gaps)
    }

    pub fn preamble_unknown(&self) -> Option<&Diagnostic> {
        self.facts.diagnostics.iter().find(|d| d.code == Code::PreambleUnknown)
    }

    pub fn same_but_text(&self, prior: &Analysis) -> bool {
        let Some(since) = self.since.as_ref().filter(|s| s.run == prior.run && !s.bindings) else { return false };
        let (new, old) = (&self.facts, &prior.facts);
        let rows = since.rows.unwrap_or_default();
        (since.window.is_none() || since.rows.is_some())
            && self.interner.len() == prior.interner.len()
            && self.interner.holds(&prior.interner)
            && self.calls == prior.calls
            && self.observed == prior.observed
            && self.graph.alike_but_places(&prior.graph)
            && since.alike(&new.expansions, &old.expansions, rows[0])
            && since.alike(&new.occurrences, &old.occurrences, rows[1])
            && since.alike(&new.defs, &old.defs, rows[2])
            && since.listed(&new.loads, &old.loads)
            && since.listed(&new.diagnostics, &old.diagnostics)
    }

    pub fn carry(&self, prior: &Analysis) -> bool {
        if !self.same_but_text(prior) {
            return false;
        }
        crate::analysis::probe::carry_all(prior, self);
        fn take<T: Clone>(to: &std::sync::OnceLock<T>, from: &std::sync::OnceLock<T>) {
            if let Some(built) = from.get() {
                let _ = to.set(built.clone());
            }
        }
        self.tagging.take(&prior.tagging);
        take(&self.scope_rows, &prior.scope_rows);
        take(&self.explained, &prior.explained);
        true
    }

    pub fn caches_built(&self) -> usize {
        let packages =
            self.package_caches.iter().filter(|(name, _, state)| name != "document" && state.ends_with("stored"));
        packages.count() + usize::from(self.format.as_ref().is_some_and(|f| f.rebuilt.is_some()))
    }

    pub fn limit_notes(&self) -> Vec<String> {
        let built = self.caches_built();
        let document = |state: &str| self.package_caches.iter().any(|(name, _, s)| name == "document" && s == state);
        self.limits
            .iter()
            .map(|hit| {
                let at = match (hit.at.line, built) {
                    (0, _) if hit.key == "seconds" && self.build_pending.is_some() => {
                        let run = self.build_pending.as_ref().map_or(0, |p| p.run);
                        let next = if document("stored") { ": the next run of satex goes on from here" } else { "" };
                        format!("after run {run} of the build, with no time left for run {}{next}", run + 1)
                    }
                    (0, n) if n > 0 => format!("while building {n} package caches, one-time work the next run reuses"),
                    (0, _) => "before the document began".to_string(),
                    (line, _) => format!("first at {}:{line}", self.short_name(hit.at.file)),
                };
                let kept = if document("cached") {
                    ". This is the stored result of that run: --set cache.document=false runs again"
                } else {
                    ""
                };
                format!(
                    "limits.{} = {} was reached {}× ({at}). Raise it with --set limits.{}=<larger>{kept}",
                    hit.key,
                    hit.shown(),
                    hit.count,
                    hit.key
                )
            })
            .collect()
    }

    pub fn stats(&self, elapsed: std::time::Duration) -> String {
        let facts = &self.facts;
        let c = |n: usize| compact_count(n as u64);
        let peak = peak_memory().map_or(String::new(), |kb| format!("  {} MiB peak", kb / 1024));
        let exhausted = if self.exhausted { "  |  budget exhausted" } else { "" };
        let took = |lint: bool| -> f64 {
            let phases = self.timings.phases().into_iter();
            phases
                .filter(|(p, _)| (*p == crate::util::timing::Phase::Lint) == lint)
                .map(|(_, d)| d.as_secs_f64())
                .sum::<f64>()
                + 0.0
        };
        let (lint, run) = (took(true), took(false));
        let write = (elapsed.as_secs_f64() - lint - run).max(0.0);
        [
            format!(
                "{:.3}s (run {run:.3}s, lint {lint:.3}s, write {write:.3}s){peak}{exhausted}",
                elapsed.as_secs_f64()
            ),
            format!(
                "{} files  {} lines  {} tokens ({} loading, {} replayed from caches)",
                c(self.files.len()),
                compact_count(self.lines),
                compact_count(self.steps),
                compact_count(self.load_steps),
                compact_count(self.served_steps)
            ),
            format!(
                "{} definitions  {} expansions  {} occurrences  {} diagnostics",
                c(facts.defs.len()),
                c(facts.expansions.len()),
                c(facts.occurrences.len()),
                c(facts.diagnostics.len())
            ),
            format!("{} vertices  {} edges", c(self.graph.len()), c(self.graph.edge_count())),
            format!(
                "{} names  {} save-stack  {} held  {} loop heads",
                c(self.interner.len()),
                c(self.journal_size),
                c(self.held_tokens_left),
                c(self.loop_heads)
            ),
            format!(
                "{} kept call effects  {} replayed  {} steps saved",
                c(self.call_memo[0] as usize),
                c(self.call_memo[1] as usize),
                compact_count(self.call_memo[2])
            ),
        ]
        .join("  |  ")
    }

    pub fn cache_report(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(f) = &self.format {
            let engine = self.plugins.format_engine();
            lines.push(match &f.rebuilt {
                None => format!("cache kernel {engine}: reused"),
                Some(why) => format!("cache kernel {engine}: rebuilt ({why})"),
            });
        }
        let mut last: Vec<(&str, &str)> = Vec::new();
        for (name, _, state) in &self.package_caches {
            match last.iter_mut().find(|(n, _)| n == name) {
                Some(entry) if state == "stored" && entry.1.starts_with("stale: ") => {}
                Some(entry) => entry.1 = state,
                None => last.push((name, state)),
            }
        }
        let mut reused = 0;
        for (name, state) in last {
            if name == "document" && package_cache::served(state) {
                lines.push("cache document: reused".to_string());
                continue;
            }
            let kind = if self.class_caches.contains(name) { "class" } else { "package" };
            let verdict = match state {
                "cached" => None,
                "stored" => Some("missing".to_string()),
                s if s.starts_with("stale: ") => Some(s["stale: ".len()..].to_string()),
                s if s.starts_with("not stored: ") => Some(format!("not stored, {}", &s["not stored: ".len()..])),
                s => Some(match s.split_once(" cached (") {
                    Some((pct, why)) => format!("{pct} reused, {}", why.split(')').next().unwrap_or(why)),
                    None => s.replace(", rest stored", ""),
                }),
            };
            let word = if package_cache::served(state) { "reused" } else { "rebuilt" };
            match verdict {
                None if kind == "package" => reused += 1,
                None => lines.push(format!("cache {kind} {name}: reused")),
                Some(why) => lines.push(format!("cache {kind} {name}: {word} ({why})")),
            }
        }
        if reused > 0 {
            lines.push(format!("cache package segments: {reused} reused"));
        }
        lines
    }

    pub fn file_name(&self, id: FileId) -> &str {
        self.files.get(id as usize).map_or(NO_FILE, |f| f.path.as_str())
    }
    pub fn main_path(&self) -> &std::path::Path {
        self.file_name(self.main_file).as_ref()
    }
    pub fn read_as(&self, id: FileId) -> &str {
        match id == self.main_file && self.literate.is_some() && !self.settings.load.product.is_empty() {
            true => &self.settings.load.product,
            false => self.file_name(id),
        }
    }
    pub fn short_name(&self, id: FileId) -> &str {
        self.files.get(id as usize).map_or(NO_FILE, |f| f.short.as_str())
    }
    pub fn file_names(&self) -> Vec<String> {
        self.files.iter().map(|f| f.path.clone()).collect()
    }
}

/// Within this many given-back tokens a token read again still counts as the file's.
pub(crate) const RECENT_FILE_SPANS: usize = 64;

fn set_primitive_aliases(env: &mut Env, interner: &mut Interner, engine: crate::project::config::Engine) {
    for (alias, primitive) in crate::engine::builtins::primitive_aliases(engine) {
        env.aliases.insert(interner.intern(alias), interner.intern(primitive));
    }
}

pub(crate) type LoopId = (Span, Sym, u64);

/// `source_progress` counts `\read` lines too, so counts must be looked up with the key they were counted under.
pub(crate) fn loop_id(at: Span, by: Sym, source_progress: u64) -> LoopId {
    (at, by, source_progress)
}

pub(crate) type PassOf = (u64, u32);

/// Only loops at the current source progress are kept: no other can be met again.
#[derive(Clone, PartialEq)]
pub(crate) struct LoopBounds {
    progress: u64,
    loops: rpds::HashTrieMap<LoopId, (Option<u64>, PassOf), archery::RcK, crate::engine::tex::NameHash>,
}

impl Default for LoopBounds {
    fn default() -> Self {
        LoopBounds::at(0)
    }
}

impl LoopBounds {
    fn at(progress: u64) -> Self {
        let loops = rpds::HashTrieMap::new_with_hasher_and_ptr_kind(crate::engine::tex::NameHash);
        LoopBounds { progress, loops }
    }

    pub(crate) fn get(&self, id: &LoopId) -> Option<(Option<u64>, PassOf)> {
        self.loops.get(id).copied()
    }

    pub(crate) fn contains(&self, id: &LoopId) -> bool {
        self.loops.contains_key(id)
    }

    pub(crate) fn insert(&mut self, id: LoopId, bound: Option<u64>, of: PassOf) {
        if id.2 != self.progress {
            *self = LoopBounds::at(id.2);
        }
        self.loops.insert_mut(id, (bound, of));
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (LoopId, Option<u64>, PassOf)> + '_ {
        self.loops.iter().map(|(&id, &(b, of))| (id, b, of))
    }

    fn same(&self, other: &Self) -> bool {
        self.loops.ptr_eq(&other.loops)
    }

    fn join(&mut self, other: &Self) {
        if self.same(other) || other.progress < self.progress {
            return;
        }
        if other.progress > self.progress {
            return self.clone_from(other);
        }
        for (id, b, of) in other.iter() {
            let new = match self.get(&id) {
                Some((a, mine)) => (a.max(b), mine.max(of)),
                None => (b, of),
            };
            if self.get(&id) != Some(new) {
                self.insert(id, new.0, new.1);
            }
        }
    }

    fn sorted(&self) -> Vec<(LoopId, Option<u64>, PassOf)> {
        let mut all: Vec<_> = self.iter().collect();
        all.sort_unstable_by_key(|e| e.0);
        all
    }
}

impl FromIterator<(LoopId, Option<u64>, PassOf)> for LoopBounds {
    fn from_iter<I: IntoIterator<Item = (LoopId, Option<u64>, PassOf)>>(iter: I) -> Self {
        let mut map = LoopBounds::default();
        iter.into_iter().for_each(|(id, b, of)| map.insert(id, b, of));
        map
    }
}

impl std::fmt::Debug for LoopBounds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.sorted().fmt(f)
    }
}

impl serde::Serialize for LoopBounds {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.sorted().serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for LoopBounds {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Vec::<(LoopId, Option<u64>, PassOf)>::deserialize(d)?.into_iter().collect())
    }
}

impl Refresh for LoopBounds {
    fn refresh(&mut self, live: &LoopBounds) {
        if !self.same(live) {
            self.clone_from(live);
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum Frame {
    File {
        #[serde(with = "crate::fixed::shared")]
        mouth: Rc<Mouth>,
        package: Option<Sym>,
        depth: usize,
        conds: usize,
        eof_seen: bool,
        ends_at: Option<u64>,
        calls: usize,
    },
    /// A long argument is shared, not copied, so one expansion may be several lists, the lowest first.
    /// `held` counts in `held_tokens`: a shared argument counts at its first use only. The expansion ends with its
    /// lowest list.
    Tokens {
        #[serde(with = "crate::fixed::shared")]
        toks: Rc<[Token]>,
        pos: usize,
        expanding: Option<Sym>,
        held: usize,
        upper: bool,
        at: (usize, u64, u64),
    },
    Pseudo {
        #[serde(with = "crate::fixed::shared")]
        mouth: Rc<Mouth>,
        at: Span,
        #[serde(with = "crate::fixed::shared")]
        eof: Rc<[Token]>,
        pos: usize,
        text: bool,
    },
    /// A frame of its own, so a file opened after a lookahead is read before these tokens, as in TeX.
    Returned(Vec<Token>),
    Boundary,
}

impl Frame {
    pub(crate) fn file(mouth: Mouth) -> Frame {
        Frame::File {
            mouth: Rc::new(mouth),
            package: None,
            depth: 0,
            conds: 0,
            eof_seen: false,
            ends_at: None,
            calls: 0,
        }
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Input(Vec<Frame>, Shapes, #[serde(skip)] Trail);

/// Undo log instead of a stack copy per command. Every write to `frames` must go through [`Input`]'s methods, or it is not undone.
/// A copy holds no trail: a copied machine has no command open.
#[derive(Debug, Default)]
struct Trail {
    entries: Vec<(usize, Frame)>,
    epochs: Vec<Epoch>,
    /// The lowest frame written in the innermost epoch: it and all above are logged or new. 0 with no epoch open.
    low: usize,
    spare: Vec<Vec<Token>>,
    check: bool,
}

impl Clone for Trail {
    fn clone(&self) -> Trail {
        Trail::default()
    }
}

#[derive(Debug)]
struct Epoch {
    start: usize,
    len: usize,
    low: usize,
    copy: Option<Vec<Frame>>,
}

type ShapeLists<'a> = (std::cell::RefMut<'a, Vec<(u64, usize)>>, std::cell::RefMut<'a, Vec<(u64, bool)>>);

const SPARE_LISTS: usize = 64;

fn recycle(spare: &mut Vec<Vec<Token>>, frame: Frame) {
    if let Frame::Returned(mut toks) = frame
        && spare.len() < SPARE_LISTS
    {
        toks.clear();
        spare.push(toks);
    }
}

/// Entries from `valid` on may be stale: a read only lowers the mark, and the next call drops them.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct Shapes(std::cell::RefCell<Vec<(u64, usize)>>, std::cell::RefCell<Vec<(u64, bool)>>, std::cell::Cell<usize>);

impl Clone for Shapes {
    fn clone(&self) -> Shapes {
        Shapes::default()
    }
}

impl Shapes {
    fn keep(&mut self, frames: usize) {
        let valid = self.2.get_mut();
        *valid = (*valid).min(frames);
    }
}

fn note_lines(out: &mut Analysis, own_files: &[u8], mouth: &mut Mouth) {
    if mouth.lines.is_empty() {
        return;
    }
    let lines = std::mem::take(&mut mouth.lines);
    if own_files.get(usize::from(mouth.file)) != Some(&1) {
        out.facts.note_reads(mouth.file, lines);
    }
}

/// An engine error keys on the place in the user's files too, so that each cause shows.
pub(crate) fn diag_key(code: Code, span: Span, message: &str, origin: Option<Span>) -> (Code, Span, u64) {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    message.hash(&mut hasher);
    if matches!(code.meaning().fault, Fault::Tex(_)) || code == Code::MissingDollar {
        origin.hash(&mut hasher);
    }
    (code, span, hasher.finish())
}

impl Input {
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn shapes(&self) -> ShapeLists<'_> {
        let (mut shapes, mut loose) = (self.1.0.borrow_mut(), self.1.1.borrow_mut());
        shapes.truncate(self.1.2.get());
        loose.truncate(self.1.2.get());
        self.1.2.set(self.0.len());
        (shapes, loose)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn iter(&self) -> std::slice::Iter<'_, Frame> {
        self.0.iter()
    }

    pub(crate) fn iter_mut(&mut self) -> std::slice::IterMut<'_, Frame> {
        self.write(0);
        self.0.iter_mut()
    }

    pub(crate) fn get(&self, i: usize) -> Option<&Frame> {
        self.0.get(i)
    }

    pub(crate) fn last(&self) -> Option<&Frame> {
        self.0.last()
    }

    #[inline]
    pub(crate) fn last_mut(&mut self) -> Option<&mut Frame> {
        self.write(self.0.len().saturating_sub(1));
        self.0.last_mut()
    }

    pub(crate) fn ahead_tokenized(&self) -> bool {
        self.tokenized_under(0)
    }

    pub(crate) fn tokenized_under(&self, top: usize) -> bool {
        self.0
            .iter()
            .rev()
            .skip(top)
            .find(|f| !read_out(f))
            .is_some_and(|f| matches!(f, Frame::Tokens { .. } | Frame::Returned(_)))
    }

    #[inline]
    pub(crate) fn next_in_list(&mut self) -> Option<Token> {
        let Some(Frame::Tokens { toks, pos, .. }) = self.0.last() else { return None };
        let t = *toks.get(*pos)?;
        if let Some(Frame::Tokens { pos, .. }) = self.last_mut() {
            *pos += 1;
        }
        Some(t)
    }

    #[inline]
    pub(crate) fn get_mut(&mut self, i: usize) -> Option<&mut Frame> {
        self.write(i);
        self.0.get_mut(i)
    }

    pub(crate) fn push(&mut self, frame: Frame) {
        self.0.push(frame);
    }

    #[inline]
    pub(crate) fn pop(&mut self) -> Option<Frame> {
        self.write(self.0.len().saturating_sub(1));
        self.0.pop()
    }

    #[inline]
    fn write(&mut self, i: usize) {
        self.1.keep(i);
        if i < self.2.low {
            self.log_from(i);
        }
    }

    #[inline(never)]
    fn log_from(&mut self, i: usize) {
        let Trail { entries, low, spare, .. } = &mut self.2;
        for (j, frame) in self.0.iter().enumerate().take(*low).skip(i) {
            let frame = match frame {
                Frame::Returned(toks) => {
                    let mut copy = spare.pop().unwrap_or_default();
                    copy.extend_from_slice(toks);
                    Frame::Returned(copy)
                }
                frame => frame.clone(),
            };
            entries.push((j, frame));
        }
        *low = i;
    }

    pub(crate) fn replace(&mut self, input: Input) {
        self.write(0);
        (self.0, self.1) = (input.0, input.1);
    }

    pub(crate) fn begin(&mut self) -> usize {
        let len = self.0.len();
        let copy = self.2.check.then(|| self.0.clone());
        let t = &mut self.2;
        if let Some(outer) = t.epochs.last_mut() {
            outer.low = t.low;
        }
        t.epochs.push(Epoch { start: t.entries.len(), len, low: len, copy });
        t.low = len;
        t.epochs.len()
    }

    pub(crate) fn depth(&self) -> usize {
        self.2.epochs.len()
    }

    pub(crate) fn at(&self, epoch: usize) -> Input {
        let e = &self.2.epochs[epoch - 1];
        let mut was: Vec<Option<&Frame>> = vec![None; e.len];
        for (j, frame) in &self.2.entries[e.start..] {
            if let Some(slot) = was.get_mut(*j)
                && slot.is_none()
            {
                *slot = Some(frame);
            }
        }
        let frames = was.into_iter().enumerate().map(|(j, f)| f.unwrap_or_else(|| &self.0[j]).clone()).collect();
        Input(frames, Shapes::default(), Trail::default())
    }

    pub(crate) fn read_since(&self, epoch: usize) -> usize {
        if epoch == 0 || epoch > self.2.epochs.len() {
            return self.0.len();
        }
        let was = self.at(epoch);
        let unread = |a: &Frame, b: &Frame| match (a, b) {
            (Frame::Tokens { toks: x, pos: i, .. }, Frame::Tokens { toks: y, pos: j, .. }) => {
                Rc::ptr_eq(x, y) && i == j
            }
            (Frame::Returned(x), Frame::Returned(y)) => x.iter().map(|t| t.tok).eq(y.iter().map(|t| t.tok)),
            (Frame::Tokens { .. } | Frame::Returned(_), _) | (_, Frame::Tokens { .. } | Frame::Returned(_)) => false,
            _ => true,
        };
        let mut from = was.0.iter().zip(&self.0).take_while(|(a, b)| unread(a, b)).count();
        while from > 0 && matches!(self.0.get(from), Some(Frame::Tokens { upper: true, .. })) {
            from -= 1;
        }
        from
    }

    pub(crate) fn end_to(&mut self, depth: usize) {
        while self.2.epochs.len() > depth {
            if let Some(copy) = &self.2.epochs.last().expect("deeper").copy {
                let show = |frames: &[Frame]| format!("{frames:?}");
                assert_eq!(show(&self.at(self.2.epochs.len()).0), show(copy), "the trail rebuilds the start");
            }
            let Trail { entries, epochs, low, spare, .. } = &mut self.2;
            let e = epochs.pop().expect("deeper");
            let Some(outer) = epochs.last() else {
                entries.drain(..).for_each(|(_, f)| recycle(spare, f));
                *low = 0;
                continue;
            };
            let mut kept = e.start;
            for r in e.start..entries.len() {
                if entries[r].0 < outer.low {
                    entries.swap(kept, r);
                    kept += 1;
                }
            }
            entries.drain(kept..).for_each(|(_, f)| recycle(spare, f));
            *low = outer.low.min(*low);
        }
    }
}

impl<'a> IntoIterator for &'a Input {
    type Item = &'a Frame;
    type IntoIter = std::slice::Iter<'a, Frame>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl FromIterator<Frame> for Input {
    fn from_iter<I: IntoIterator<Item = Frame>>(frames: I) -> Input {
        Input(frames.into_iter().collect(), Shapes::default(), Trail::default())
    }
}

impl std::ops::Index<usize> for Input {
    type Output = Frame;
    fn index(&self, i: usize) -> &Frame {
        &self.0[i]
    }
}

impl std::ops::IndexMut<usize> for Input {
    fn index_mut(&mut self, i: usize) -> &mut Frame {
        self.write(i);
        &mut self.0[i]
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Prefixes {
    pub global: bool,
    pub either: bool,
    pub long: bool,
    pub outer: bool,
    pub protected: bool,
    pub immediate: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum CondLimit {
    Else,
    Or,
    Fi,
}

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct StateUsed {
    outputs: std::cell::Cell<u64>,
    pending: std::cell::Cell<u64>,
    conds: std::cell::Cell<u64>,
}

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct CondFrame {
    pub limit: CondLimit,
    pub dep: bool,
    pub at: Span,
    pub kind: Option<i8>,
    pub many: bool,
    pub site: CondSite,
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct CondSite(pub Span);

impl PartialEq for CondSite {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Scanner {
    Normal,
    Skipping,
    Defining,
    Matching(Sym),
    Absorbing,
}

/// tex.web § 392 `long_state`.
/// `Cut` and `Ended` are satex's own: the call is dropped, but no error is TeX's there.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Runaway {
    #[default]
    No,
    Par,
    Outer,
    FileEnded,
    Cut,
    Ended,
    Mismatch,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) enum Unit {
    Command,
    Body { opened_in: Option<FileId>, gaps: u64 },
    Expand,
    Name,
    Number,
}

pub(crate) fn written_by(call: Option<(Sym, Span)>, span: Span) -> bool {
    call.is_some_and(|(_, call)| call.file == span.file && (span.line, span.col) >= (call.line, call.col))
}

/// Where a name's characters were read: each run of neighbours in one source line, by its first character.
#[derive(Debug, Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) struct Runs {
    at: [(u32, Span); Runs::MOST],
    used: u8,
    last: Span,
    /// The run whose characters the innermost file call wrote, if any did.
    pub(crate) written: Option<u8>,
}

impl Runs {
    /// A name read from more places keeps the first ones and what the call wrote.
    const MOST: usize = 4;

    pub(crate) fn take(&mut self, index: usize, span: Span, written: bool) {
        let last = std::mem::replace(&mut self.last, span);
        let next =
            last.line > 0 && (last.file, last.line) == (span.file, span.line) && span.col.wrapping_sub(last.col) <= 1;
        let first = written && self.written.is_none();
        if span.line == 0 || next && !first || !first && usize::from(self.used) == Runs::MOST {
            return;
        }
        self.used = self.used.min(Runs::MOST as u8 - 1);
        if first {
            self.written = Some(self.used);
        }
        self.at[usize::from(self.used)] = (index as u32, span);
        self.used += 1;
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (u32, Span, bool)> + use<> {
        let runs = *self;
        (0..usize::from(runs.used)).map(move |i| (runs.at[i].0, runs.at[i].1, runs.written == Some(i as u8)))
    }
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct NameAccum {
    pub(crate) names: Vec<(Option<String>, String)>,
    /// The split per name narrows the one-of tokens and typed digits to these again.
    pub(crate) took: Vec<Took>,
    pub(crate) at: Option<Span>,
    pub(crate) at_written: bool,
    pub(crate) runs: Runs,
    pub(crate) files: Vec<FileId>,
    pub(crate) closed: bool,
    pub(crate) stopped: Option<Sym>,
    pub(crate) gap: TextClass,
    pub(crate) number: Option<Sym>,
    pub(crate) site: Span,
    pub(crate) keep_spelled: bool,
}

impl Clone for NameAccum {
    fn clone(&self) -> NameAccum {
        NameAccum { names: self.names.clone(), took: self.took.clone(), files: self.files.clone(), ..*self }
    }

    fn clone_from(&mut self, o: &NameAccum) {
        let NameAccum { names, took, files, .. } = self;
        names.clone_from(&o.names);
        took.clone_from(&o.took);
        files.clone_from(&o.files);
        let (names, took, files) = (std::mem::take(names), std::mem::take(took), std::mem::take(files));
        *self = NameAccum { names, took, files, ..*o };
    }
}

impl Default for NameAccum {
    fn default() -> NameAccum {
        NameAccum {
            names: vec![(None, String::with_capacity(NAME_ROOM))],
            took: vec![Took::new()],
            at: None,
            at_written: false,
            runs: Runs::default(),
            files: Vec::new(),
            closed: false,
            stopped: None,
            gap: TextClass::EMPTY,
            number: None,
            site: Span::default(),
            keep_spelled: false,
        }
    }
}

impl NameAccum {
    pub(crate) fn push(&mut self, c: char) {
        for (_, name) in &mut self.names {
            name.push(c);
        }
    }

    pub(crate) fn take_char(&mut self, c: char, span: Span, file_call: Option<(Sym, Span)>) {
        self.push(crate::engine::tex::named_char(c));
        if !self.files.contains(&span.file) {
            self.files.push(span.file);
        }
        let written = written_by(file_call, span);
        if span.line > 0 && (self.at.is_none() || written && !self.at_written) {
            (self.at, self.at_written) = (Some(span), written);
        }
        self.runs.take(self.names[0].1.chars().count() - 1, span, written);
    }

    pub(crate) fn unknown_part(&mut self, class: TextClass, number: Option<Sym>) {
        self.gap = self.gap.union(class);
        self.number = if self.names.iter().all(|(p, _)| p.is_none()) { number } else { None };
        for (prefix, name) in &mut self.names {
            if prefix.is_some() {
                self.gap = name.chars().fold(self.gap, |g, c| g.union(name_char_class(c)));
            }
            prefix.get_or_insert_with(|| name.clone());
            name.clear();
        }
    }

    pub(crate) fn collapse(&mut self) {
        if let [_] = self.names[..] {
            self.took.clear();
            self.took.push(Took::new());
            return;
        }
        let names = std::mem::take(&mut self.names);
        if names.len() > 1 {
            self.number = None;
        }
        let mut all = names.iter();
        let mut one = all.next().expect("a name").clone();
        for other in all {
            let (p, n) = explore::join_name_parts((&one.0, &one.1), (&other.0, &other.1));
            one = (Some(p), n);
        }
        if let (Some(p), n) = &one {
            for (prefix, name) in &names {
                let text = prefix.as_deref().map_or_else(|| name.clone(), |prefix| format!("{prefix}{name}"));
                let middle = text.strip_prefix(p.as_str()).and_then(|t| t.strip_suffix(n.as_str()));
                self.gap =
                    middle.map_or(TextClass::ANY, |m| m.chars().fold(self.gap, |g, c| g.union(name_char_class(c))));
            }
        }
        self.names = vec![one];
        self.took = vec![Took::new()];
    }

    pub(crate) fn spell(&mut self, texts: &[String]) {
        self.spell_taking(texts.iter().map(|t| (t.clone(), Took::new())).collect());
    }

    pub(crate) fn spell_number(&mut self, sym: Sym, values: std::ops::RangeInclusive<i64>) {
        let num = |v| vec![(sym, Narrowed::Number(crate::engine::value::Num::exact(v)))];
        self.spell_taking(values.map(|v| (v.to_string(), num(v))).collect());
    }

    fn spell_taking(&mut self, texts: Vec<(String, Took)>) {
        let (names, took) = (std::mem::take(&mut self.names), std::mem::take(&mut self.took));
        for (i, (prefix, name)) in names.into_iter().enumerate() {
            for (t, narrowed) in &texts {
                let mut took = took.get(i).cloned().unwrap_or_default();
                if took.iter().any(|(s, x)| narrowed.iter().any(|(sym, y)| s == sym && x.excludes(y))) {
                    continue;
                }
                took.retain(|(s, _)| !narrowed.iter().any(|(sym, _)| s == sym));
                took.extend(narrowed.iter().cloned());
                self.names.push((prefix.clone(), format!("{name}{t}")));
                self.took.push(took);
            }
        }
    }

    pub(crate) fn keep(&mut self, i: usize) -> Option<Took> {
        let one = self.names.get(i)?.clone();
        let took = self.took.get(i).cloned().unwrap_or_default();
        (self.names, self.took) = (vec![one], vec![took.clone()]);
        Some(took)
    }
}

pub(crate) type Took = Vec<(Sym, Narrowed)>;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Narrowed {
    Texts(Rc<[Meaning]>),
    Number(crate::engine::value::Num),
}

impl Narrowed {
    fn excludes(&self, other: &Narrowed) -> bool {
        match (self, other) {
            (Narrowed::Texts(x), Narrowed::Texts(y)) => !x.iter().any(|m| y.contains(m)),
            _ => false,
        }
    }
}

pub(crate) fn join_took(a: &Took, b: &Took) -> Took {
    let mut out = Took::new();
    for (sym, x) in a {
        let Some((_, y)) = b.iter().find(|(s, _)| s == sym) else { continue };
        let joined = match (x, y) {
            (Narrowed::Texts(x), Narrowed::Texts(y)) => {
                Narrowed::Texts(x.iter().chain(y.iter().filter(|m| !x.contains(m))).cloned().collect())
            }
            (Narrowed::Number(x), Narrowed::Number(y)) => Narrowed::Number(x.join(y)),
            _ => continue,
        };
        out.push((*sym, joined));
    }
    out
}

pub(crate) type Gapped = (String, String, TextClass, Option<Sym>);

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Accum {
    chunks: Vec<Rc<[Token]>>,
    tail: Vec<Token>,
    depth: usize,
    own: usize,
    done: bool,
    pub(crate) name: Option<Box<NameAccum>>,
    pub(crate) number: Option<(Option<i64>, Option<crate::engine::value::Num>)>,
    pub(crate) spell: Option<crate::engine::exec::Spell>,
    base: usize,
    conds: usize,
    /// Such a scan may end as a whole in unknown text.
    pub(crate) text: bool,
    list: bool,
    pub(crate) hole: bool,
    pub(crate) paired: Vec<(usize, Sym, Tok)>,
    born: u64,
    epoch: usize,
}

impl Clone for Accum {
    fn clone(&self) -> Accum {
        let mut copy = Accum::default();
        copy.clone_from(self);
        copy
    }

    fn clone_from(&mut self, o: &Accum) {
        let Accum { chunks, tail, name, spell, paired, .. } = self;
        if chunks.len() != o.chunks.len() || !chunks.iter().zip(&o.chunks).all(|(a, b)| Rc::ptr_eq(a, b)) {
            chunks.clone_from(&o.chunks);
        }
        tail.clone_from(&o.tail);
        name.clone_from(&o.name);
        spell.clone_from(&o.spell);
        paired.clone_from(&o.paired);
        (self.depth, self.own, self.done, self.number) = (o.depth, o.own, o.done, o.number);
        (self.base, self.conds, self.text, self.list, self.hole) = (o.base, o.conds, o.text, o.list, o.hole);
        (self.born, self.epoch) = (o.born, o.epoch);
    }
}

impl Accum {
    const CHUNK: usize = 32;

    pub(crate) fn len(&self) -> usize {
        self.chunks.iter().map(|c| c.len()).sum::<usize>() + self.tail.len()
    }

    fn freeze(&mut self) {
        if self.tail.len() >= Self::CHUNK {
            self.chunks.push(Rc::from(std::mem::take(&mut self.tail)));
        }
    }

    fn frozen(&self) -> usize {
        self.chunks.iter().map(|c| c.len()).sum()
    }

    pub(crate) fn widen_from(&mut self, len: usize, unknown: Token) {
        self.truncate(len);
        self.tail.push(unknown);
    }

    fn truncate(&mut self, len: usize) {
        let mut text = self.to_vec();
        text.truncate(len);
        self.paired.retain(|&(at, ..)| at < len);
        (self.chunks, self.tail) = (vec![Rc::from(text)], Vec::new());
    }

    pub(crate) fn to_vec(&self) -> Vec<Token> {
        let mut out = Vec::with_capacity(self.len());
        for chunk in &self.chunks {
            out.extend_from_slice(chunk);
        }
        out.extend_from_slice(&self.tail);
        out
    }

    pub(crate) fn for_name() -> Accum {
        Accum { name: Some(Box::default()), ..Default::default() }
    }

    pub(crate) fn with(&self, toks: Vec<Token>) -> Accum {
        let (depth, done, number, spell, base) = (self.depth, self.done, self.number, self.spell, self.base);
        Accum {
            own: self.own,
            conds: self.conds,
            chunks: Vec::new(),
            tail: toks,
            depth,
            done,
            name: None,
            number,
            spell,
            base,
            paired: Vec::new(),
            text: self.text,
            list: self.list,
            hole: self.hole,
            born: self.born,
            epoch: self.epoch,
        }
    }

    pub(crate) fn built(self) -> Result<String, Gapped> {
        let mut n = self.name.unwrap_or_default();
        n.collapse();
        match n.names.remove(0) {
            (None, name) => Ok(name),
            (Some(prefix), name) => Err((prefix, name, n.gap, n.number.filter(|_| TextClass::DIGIT.contains(n.gap)))),
        }
    }

    pub(crate) fn spelled(&self) -> Option<Vec<String>> {
        let n = self.name.as_deref().filter(|n| n.names.len() > 1)?;
        let mut names: Vec<String> =
            n.names.iter().map(|(p, name)| p.is_none().then(|| name.clone())).collect::<Option<_>>()?;
        names.sort_unstable();
        names.dedup();
        (names.len() > 1).then_some(names)
    }

    pub(crate) fn shape(&self) -> (usize, bool) {
        (self.depth, self.done)
    }
}

const REGISTER: char = '\u{2}';

pub const REGISTER_PREFIX: char = REGISTER;

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct CopyEvent {
    pub sym: Sym,
    pub at: usize,
    pub len: usize,
    pub room: i64,
    pub fresh: bool,
}

/// Before line `lo` up to `hi`, `CLOSED` past the text. One text and `lo == hi` is exact.
#[derive(Clone, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct At {
    pub(crate) lines: Rc<Vec<String>>,
    pub(crate) lo: usize,
    pub(crate) hi: usize,
    pub(crate) file: Option<Rc<str>>,
}

impl At {
    fn exact(lines: Rc<Vec<String>>, at: usize) -> At {
        At { lines, lo: at, hi: at, file: None }
    }

    fn closed() -> At {
        At::exact(Rc::new(Vec::new()), CLOSED)
    }

    fn places(&self) -> impl Iterator<Item = At> + '_ {
        let open = (self.lo..=self.hi.min(self.lines.len())).filter(|_| self.lo != CLOSED);
        let open = open.map(|i| At { file: self.file.clone(), ..At::exact(self.lines.clone(), i) });
        open.chain((self.hi == CLOSED).then(At::closed))
    }
}

type Streams = Rc<HashMap<i64, Rc<Vec<At>>>>;

const STREAMS: i64 = 16;

const STREAM_SLOTS: usize = STREAMS as usize + 1;

fn stream_slot(n: i64) -> usize {
    usize::try_from(n).ok().filter(|&n| n < STREAM_SLOTS - 1).unwrap_or(STREAM_SLOTS - 1)
}

type Written = Vec<(Sym, Option<Binding>)>;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct RoundWrites {
    at: u64,
    rounds: u32,
    names: Written,
    categories: (u64, Option<Box<CatcodeTable>>),
}

/// Ordered, because states are compared as printed and a hash table prints by how it grew.
type Outputs = Rc<std::collections::BTreeMap<String, Option<String>>>;

/// Counts of one run: where two of its states agree, the stretch between them only added to the file.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct OutputUses {
    opened: std::collections::BTreeMap<String, u64>,
    read: std::cell::RefCell<std::collections::BTreeMap<String, u64>>,
}

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum Whatsit {
    Open(Option<i64>, String),
    Write {
        stream: Option<i64>,
        text: Rc<[Token]>,
        span: Span,
        at: WriteAt,
        /// Of a box used once more: its facts are not taken yet.
        copy: bool,
    },
    Close(Option<i64>),
    Lost(Vec<Whatsit>),
    /// A node pdfTeX ends the run at, with its message.
    Fatal(String, Span),
    /// `\latelua`: any later shipout may run it, several times.
    Lua {
        code: LateLua,
        by: Sym,
        span: Span,
    },
}

impl Whatsit {
    /// This on one path or `other` on another, where they write the same.
    fn or_later(&self, other: &Whatsit) -> Option<Whatsit> {
        use WriteAt::{Box, Here, Out, Page};
        if self == other {
            return Some(self.clone());
        }
        let (
            Whatsit::Write { stream, text, span, at, copy },
            Whatsit::Write { stream: s, text: t, at: to, copy: c, .. },
        ) = (self, other)
        else {
            return None;
        };
        let at = match (*at, *to) {
            (a, b) if a == b => a,
            (Page(a), Page(b)) => Page(a.zip(b).map(|(a, b)| a.max(b))),
            (Out(a), Out(b)) => Out(a.zip(b).map(|(a, b)| a.max(b))),
            (Here, Page(_)) | (Page(_), Here) => Page(None),
            (Here | Page(_), Out(_)) | (Out(_), Here | Page(_)) => Out(None),
            (Box(_), Box(_)) => Box(None),
            _ => return None,
        };
        (stream == s && text == t && copy == c).then(|| Whatsit::Write {
            stream: *stream,
            text: text.clone(),
            span: *span,
            at,
            copy: *copy,
        })
    }
}

/// Where a deferred `\write` stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum WriteAt {
    /// On the current page, which was not broken since: how far down at most, if known.
    Page(Option<crate::engine::value::Scaled>),
    /// In the page the output routine has, which may put it back.
    Out(Option<crate::engine::value::Scaled>),
    /// On the page made now, although a later part of it may be the next page.
    Here,
    /// In an open list, or on the page the output routine makes.
    List,
    /// In a box register. Only what uses the box ships it (tex.web § 1374). With a number, the output routine could place
    /// it on that page, counted from 0, before the page was full.
    Box(Option<u32>),
    /// In a register, and a box of unknown content was used, so any page from the next on may ship it.
    Loose,
    /// Moved on with its box.
    Taken,
}

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum LateLua {
    Chunk(Rc<str>),
    Function(Option<i64>),
}

pub(crate) trait LateRun {
    fn shipped(&self, m: &mut Machine, by: Sym, span: Span);
}

/// Persistent, so that a `\write` appends without copying what saved states share.
type Pending = Rc<Vec<rpds::Vector<Whatsit>>>;

pub(crate) fn plain_pending(pending: &Pending) -> Vec<Vec<Whatsit>> {
    pending.iter().map(|alt| alt.iter().cloned().collect()).collect()
}

pub(crate) fn pending_of(lists: &[Vec<Whatsit>]) -> Pending {
    Rc::new(lists.iter().map(|alt| alt.iter().cloned().collect()).collect())
}

const ANY_STREAM: i64 = i64::MIN;

/// A stream missing from the table is also closed, except after a widening, where nothing is known of it (tex.web § 480).
const CLOSED: usize = usize::MAX;

fn same_streams(a: &Streams, b: &Streams) -> bool {
    Rc::ptr_eq(a, b) || a == b
}

/// tex.web § 480. A stream keeps the texts either side may read, each with the interval of lines it may stand at.
fn join_streams(a: &Streams, b: &Streams, widen: bool, most: usize) -> Streams {
    if same_streams(a, b) {
        return a.clone();
    }
    let state = |t: &Streams, s: i64| match t.get(&s) {
        None if !t.contains_key(&ANY_STREAM) => Some(Rc::new(vec![At::closed()])),
        known => known.cloned(),
    };
    let union = |x: Rc<Vec<At>>, y: Rc<Vec<At>>| {
        let mut texts = (*x).clone();
        for at in y.iter() {
            match texts.iter_mut().find(|t| t.lines == at.lines) {
                Some(t) => {
                    let (lo, hi) = (t.lo.min(at.lo), t.hi.max(at.hi));
                    let moved = (lo, hi) != (t.lo, t.hi);
                    (t.lo, t.hi) = (lo, if widen && moved { CLOSED } else { hi });
                }
                None => texts.push(at.clone()),
            }
        }
        texts
    };
    let mut joined = HashMap::default();
    let mut unknown = a.contains_key(&ANY_STREAM) || b.contains_key(&ANY_STREAM);
    for s in 0..STREAMS {
        let texts = state(a, s).zip(state(b, s)).map(|(x, y)| union(x, y)).filter(|t| t.len() <= most);
        match texts {
            Some(texts) => drop(joined.insert(s, Rc::new(texts))),
            None => unknown = true,
        }
    }
    match unknown {
        true => drop(joined.insert(ANY_STREAM, Rc::new(Vec::new()))),
        false => joined.retain(|_, t: &mut Rc<Vec<At>>| **t != [At::closed()]),
    }
    Rc::new(joined)
}

macro_rules! carried {
    ($($(#[$doc:meta])* pub(crate) $field:ident: $ty:ty,)*) => {
        #[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
        pub(crate) struct Carried { $($(#[$doc])* pub(crate) $field: $ty,)* }

        #[derive(Default, Debug, serde::Serialize, serde::Deserialize)]
        pub(crate) struct CarriedDelta { $($field: <$ty as Delta>::Change,)* }

        impl Carried {
            pub(crate) fn delta(&self, before: &Self) -> CarriedDelta {
                CarriedDelta { $($field: self.$field.delta(&before.$field),)* }
            }

            pub(crate) fn apply(&mut self, change: &CarriedDelta) {
                $(self.$field.apply(&change.$field);)*
            }
        }
    };
}

carried! {
    pub(crate) own_switches: HashSet<Sym>,
    pub(crate) foreign_names: HashSet<(Sym, Span)>,
    /// Once a path made a token again, its copies may stand for different choices, so a split must narrow none.
    pub(crate) made: HashMap<Sym, (u32, bool)>,
    pub(crate) owners: HashMap<Sym, Option<(Sym, u64)>>,
    pub(crate) passes_joined: u32,
    pub(crate) stream_paths: HashMap<i64, String>,
    pub(crate) stream_read: Option<(i64, usize, usize, u64)>,
    pub(crate) rest_serial: u32,
    pub(crate) absorbed: Option<Span>,
}

/// The text from before any path ran the site is under `BEFORE_PATHS`.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct SiteRuns {
    runs: Vec<(u64, Option<Rc<MacroDef>>, u64)>,
    joined: Vec<Rc<MacroDef>>,
    every: bool,
    result: Option<Option<Rc<MacroDef>>>,
}

const BEFORE_PATHS: u64 = u64::MAX;

const END_TEMPLATE: &str = "\u{2}endtemplate:";

fn same_text_def(a: &MacroDef, b: &MacroDef) -> bool {
    a.parameter_text == b.parameter_text && explore::same_text(&a.replacement_text, &b.replacement_text)
}

fn identical_text(a: &MacroDef, b: &MacroDef) -> bool {
    same_text_def(a, b)
        && (a.arg_spec == b.arg_spec && (a.long, a.outer, a.protected) == (b.long, b.outer, b.protected))
        && a.replacement_text.iter().zip(b.replacement_text.iter()).all(|(x, y)| x.span == y.span)
}

fn site_key(d: &MacroDef) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    let mut h = crate::engine::tex::NameHash.build_hasher();
    d.parameter_text.items.len().hash(&mut h);
    d.replacement_text.iter().for_each(|t| t.tok.hash(&mut h));
    h.finish()
}

pub(crate) type FoundFont = (String, Option<Rc<crate::engine::tfm::Metrics>>);

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) struct PageArm {
    pub(crate) span: Span,
    pub(crate) arms: usize,
    pub(crate) step: u64,
    pub(crate) choices: usize,
}

/// Which arm an undecided choice of page building takes until new source is read.
#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct PageTurn {
    pub(crate) read: u64,
    pub(crate) turn: usize,
    pub(crate) met: usize,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Numbered {
    families: Vec<(String, String, Vec<Sym>)>,
    all: HashSet<Sym>,
}

impl Numbered {
    pub(crate) fn add(&mut self, sym: Sym, (prefix, suffix): (String, String)) {
        if !self.all.insert(sym) {
            return;
        }
        match self.families.iter_mut().find(|f| f.0 == prefix && f.1 == suffix) {
            Some(f) => f.2.push(sym),
            None => self.families.push((prefix, suffix, vec![sym])),
        }
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Scratch {
    /// Per package file: the places in the project's text that each name it read from outside holds.
    #[serde(skip)]
    pub(crate) load_places: HashMap<FileId, Vec<package_cache::Place>>,
    #[serde(skip)]
    pub(crate) fil_order: u8,
    #[serde(skip)]
    pub(crate) cut_calls: Vec<Token>,
    #[serde(skip)]
    pub(crate) sites_met: Vec<u32>,
    #[serde(skip)]
    pub(crate) box_stage: Option<Box<crate::engine::mode::BoxStage>>,
    #[serde(skip)]
    pub(crate) predisplay: crate::engine::mode::Dim,
    #[serde(skip)]
    pub(crate) lines: Vec<(
        crate::engine::value::Scaled,
        crate::engine::value::Scaled,
        Option<crate::engine::value::Scaled>,
        bool,
        usize,
    )>,
    /// The glue just scanned is a new specification, not the one a register holds.
    #[serde(skip)]
    pub(crate) own_glue: bool,
    #[serde(skip)]
    pub(crate) box_ends: [crate::engine::linebreak::End; 2],
    /// How many `\write`s were held before the box fetched last gave its own.
    pub(crate) box_writes_from: Option<u32>,
    /// The box used next is shipped at once.
    pub(crate) box_ships: bool,
    /// Pages shipped when the output routine began.
    pub(crate) output_from: u32,
    /// The boxes its rounds for one page surely set (`\@holdpg`), with the pages surely shipped before.
    pub(crate) output_boxes: Vec<(u32, i64)>,
    /// Pages surely shipped, and how far the glue seen since may shrink and stretch, on any path: a state of its own would part the paths.
    pub(crate) page_give: (u32, [crate::engine::value::Scaled; 2]),
    /// The `\write` run now may be on a later page than its text says.
    pub(crate) ships_later: bool,
    #[serde(skip)]
    pub(crate) formula_end: Option<(crate::engine::mode::Dim, bool, crate::engine::linebreak::Kind)>,
    #[serde(skip)]
    pub(crate) max_depth: Option<crate::engine::mode::Dim>,
    #[serde(skip)]
    pub(crate) ambiguous: bool,
    pub(crate) tfm: HashMap<String, Option<FoundFont>>,
    pub(crate) tfm_file: Option<FileId>,
    pub(crate) tfm_last: Option<(Rc<[crate::engine::tex::Token]>, Option<FoundFont>)>,
    #[serde(skip)]
    pub(crate) shapings:
        HashMap<(String, Option<crate::engine::value::Scaled>, bool), Option<Rc<crate::engine::native::Shaping>>>,
    #[serde(skip)]
    pub(crate) named_faces:
        HashMap<(String, Option<crate::engine::value::Scaled>), Vec<Rc<crate::engine::native::Shaping>>>,
    pub(crate) tfm_spaced:
        Option<(Rc<crate::engine::tfm::Metrics>, crate::engine::value::Scaled, Rc<crate::engine::tfm::Metrics>)>,
    pub(crate) line_print: bool,
    #[serde(skip)]
    pub(crate) line_prints: Option<(usize, Vec<(u32, u32)>)>,
    #[serde(skip)]
    pub(crate) shipping: Option<Span>,
    pub(crate) scan_left: bool,
    pub(crate) scan_doubt: bool,
    pub(crate) scan_skipped: u32,
    pub(crate) arg_site: Option<Span>,
    pub(crate) fork_needed: bool,
    pub(crate) owning: Option<(Sym, u64)>,
    pub(crate) ran_out: u32,
    pub(crate) family_call: bool,
    pub(crate) lists_ended: u32,
    pub(crate) member: bool,
    pub(crate) rejoined: (u32, bool),
    pub(crate) blind_box: bool,
    pub(crate) assumed_arm: bool,
    /// The assumed arms by the step their site was last met.
    pub(crate) page_assumed: Vec<PageArm>,
    pub(crate) page_turned: u64,
    pub(crate) page_turns: HashMap<Span, PageTurn>,
    pub(crate) page_asked: Option<Span>,
    pub(crate) page_fed: u64,
    pub(crate) split_rests: HashMap<(Span, Tok), u16>,
    pub(crate) one_choice: HashSet<(Span, Tok)>,
    /// Places where an effect summary covers the unknown text left there, so running it adds nothing.
    pub(crate) summarized: HashSet<Span>,
    /// Counted on every path and never undone.
    pub(crate) deep_cuts: HashMap<(Span, Sym), u8>,
    pub(crate) loop_summaries: HashMap<LoopId, (u32, u32)>,
    pub(crate) loop_copies: HashMap<LoopId, u32>,
    pub(crate) met: (u64, u64),
    pub(crate) numbers: HashSet<(Span, i64, i64)>,
    pub(crate) followed: HashMap<LoopId, explore::Followed>,
    pub(crate) summary_of: Rc<Vec<LoopId>>,
    pub(crate) loop_bounds: LoopBounds,
    pub(crate) recut: Option<Recut>,
    pub(crate) repeat_cut: Option<(Code, Span)>,
    /// Two live frames on one key that differ are `UNSURE`.
    pub(crate) cond_gaps: LookupMap<(usize, Span), (u64, u64)>,
    pub(crate) site_texts: crate::fixed::LookupMap<usize, SiteRuns>,
    pub(crate) defs_made: crate::fixed::Chunked<u64>,
    pub(crate) numbered: Numbered,
    pub(crate) split_digits: HashMap<Sym, usize>,
    pub(crate) read_digits: HashMap<(Sym, u64, i64, i64), Sym>,
    pub(crate) digits_of_reg: HashMap<Sym, (Sym, u64)>,
    pub(crate) hull_digits: HashSet<Sym>,
    #[serde(skip)]
    pub(crate) dropped_text: Vec<Token>,
    /// Only ever grows.
    pub approximations: u64,
    pub(crate) box_number: bool,
    pub(crate) approximations_at_command: u64,
    pub(crate) skip_ended: bool,
    pub(crate) skipping: Option<(u32, Option<i8>)>,
    /// The entry holds the definition, so its address names no other.
    #[serde(skip)]
    pub(crate) unwritten: Vec<Option<(Rc<crate::engine::tex::MacroDef>, Sym, Span)>>,
}

/// Names are only appended, so it catches up with the new ones and drops those another run numbered.
#[derive(Default)]
pub(crate) struct NameIndex {
    covered: Names,
    forward: std::collections::BTreeSet<(Rc<str>, u32)>,
    backward: std::collections::BTreeSet<(Box<[u8]>, u32)>,
}

pub(crate) type CharRanges = Vec<(u32, u32)>;

fn empty_shape_memo() -> std::cell::RefCell<Vec<ShapeSlot>> {
    std::cell::RefCell::new(vec![None; SHAPE_MEMO])
}

/// The last token list TeX put in itself (`\everypar`), and the calls that had set it.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Inserted {
    sym: Sym,
    toks: Rc<[Token]>,
    node: NodeId,
    path: u64,
    makers: smallvec::SmallVec<[NodeId; 2]>,
}

impl Inserted {
    /// Whether each of `makers` read this very list while it ran, so that what it set is what it found.
    fn leaves(&self, sym: Sym, toks: &[Token], path: u64, makers: &[NodeId]) -> bool {
        self.sym == sym && self.path == path && makers.iter().all(|&maker| maker < self.node) && *self.toks == *toks
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Machine<'a> {
    #[serde(with = "checkpoint::disk::own_cfg")]
    pub cfg: std::borrow::Cow<'a, Config>,
    #[serde(skip, default = "checkpoint::disk::placeholder")]
    pub(crate) base_cfg: &'a Config,
    pub(crate) settings_scopes: Vec<(usize, std::borrow::Cow<'a, Config>, crate::project::config::Limits)>,
    pub(crate) carried: Carried,
    pub scratch: Scratch,
    pub(crate) limits: crate::project::config::Limits,
    #[serde(with = "crate::fixed::leaked_first")]
    degraded_at: Option<(&'static str, Span)>,
    pub(crate) pressure: u8,
    #[serde(skip)]
    pub(crate) hyph_cache: Option<(Rc<str>, Rc<crate::engine::hyph::Patterns>)>,
    pub(crate) one_of_open: explore::Open,
    #[serde(skip)]
    pub(crate) name_index: Rc<std::cell::RefCell<NameIndex>>,
    pub(crate) kp: crate::engine::linebreak::Arena,
    pub out: Analysis,
    pub env: Env,
    pub catcodes: Kept<CatcodeTable>,
    pub lua: crate::plugins::lua::Lua,
    pub(crate) end_line: EndLineChar,
    input: Input,
    pub prefixes: Prefixes,
    pub after_assignment: Option<Token>,
    long_argument: bool,
    runaway: Runaway,
    scan_abandoned: bool,
    unknown_chars: HashMap<Span, char>,
    pub cds: Kept<Rc<Vec<ControlDep>>>,
    /// What parted this path from the others still apart from it: text it sets is of these arms.
    pub(crate) parted_by: Option<Rc<Parted>>,
    pub conds: Kept<Rc<Vec<CondFrame>>>,
    pub testing: Vec<usize>,
    pub testing_kind: Vec<Option<i8>>,
    pub verbatim_environments: crate::fixed::HashSet<String>,
    section: Option<Rc<str>>,
    streams: Streams,
    /// The `*_used` counters below: a package recording during which one did not move leaves that state out of its cache key.
    pub(super) streams_used: std::cell::Cell<u64>,
    pub(super) streams_read: [std::cell::Cell<u64>; STREAM_SLOTS],
    pub(super) outer_calls_used: std::cell::Cell<u64>,
    pub(super) recent_sites_used: std::cell::Cell<u64>,
    pub(super) shell_escape_used: std::cell::Cell<u64>,
    pub(super) state_used: StateUsed,
    stream_writes: u64,
    streams_written: Rc<HashMap<i64, u64>>,
    pub(crate) outputs: Outputs,
    output_uses: OutputUses,
    pub(crate) pending: Pending,
    alone: Option<(Rc<str>, Calls)>,
    /// These keep satex's meaning whatever a file defines.
    pinned: crate::fixed::HashSet<Sym>,
    within: Kept<Calls>,
    pub(crate) env_stack: Rc<Vec<Sym>>,
    pub(crate) quantity: Kept<crate::analysis::observe::Quantities>,
    pub(crate) text_broken: bool,
    pub(crate) box_chars: crate::fixed::HashMap<i64, CharRanges>,
    /// tex.web § 283: unsave puts them back.
    pub(crate) box_saves: Vec<(usize, i64, Option<CharRanges>)>,
    /// Text set before this many characters may be held where satex cannot see it.
    pub(crate) box_inexact: u32,
    pub(crate) fetched: Vec<(u32, u32)>,
    pub(crate) carried_chars: Vec<(u32, u32)>,
    pub(crate) aside: Vec<(u32, u32)>,
    pub(crate) script_pending: Option<bool>,
    pub(crate) math_operand: Option<Span>,
    pub(crate) script_groups: Kept<Vec<usize>>,
    pub(crate) redefines_hint: Option<(Sym, (bool, bool))>,
    pub(crate) text_apart: bool,
    pub(crate) text_breaks: [u64; 3],
    pub(crate) text_fill: Option<crate::analysis::observe::Fill>,
    pub(crate) text_pose: Option<[i32; 4]>,
    packages: Rc<Vec<(Sym, Vec<String>)>>,
    load_start: Option<u64>,
    pub(crate) expanding: Vec<u16>,
    pub loaded: Rc<Vec<String>>,
    /// Not TeX state, so no path holds it and no rerun is held apart by it.
    readers: Rc<Vec<(crate::engine::tex::Meaning, LoadKind)>>,
    pub class_options: Vec<String>,
    identifying: Option<usize>,
    base: PathBuf,
    resolver: Resolver,
    asked_installation: bool,
    pub(crate) file_depth: u16,
    script: Vec<Choice>,
    choices: Vec<Choice>,
    runs: usize,
    replayable: bool,
    pub(crate) unit: Unit,
    pub(crate) lone: bool,
    pub(crate) scans: Scans,
    fate: Fate,
    undo: Vec<Undo>,
    /// `NO_UNDO` while no running command can be run again.
    undo_mark: usize,
    undo_kept: usize,
    waiting: usize,
    loop_cut: Option<(Sym, bool)>,
    loop_watch: LoopWatch,
    fast_loop: fast::LoopRing,
    pub(crate) fast: fast::Lists,
    apart: Option<(usize, Rc<str>)>,
    parted: bool,
    pub(crate) abs: Option<crate::engine::value::Num>,
    /// The exact members while there are few. Set and cleared with `abs`.
    pub(crate) abs_exact: Option<crate::engine::value::Exacts>,
    pub(crate) abs_odd: Option<bool>,
    graph_full_noted: bool,
    /// Only the number scan that read it may leave it: `scan_int` clears it first.
    pub(crate) abs_parts: Option<Vec<crate::engine::value::Num>>,
    pub(crate) abs_from: Option<crate::engine::exec::From>,
    pub(crate) abs_lin: Option<(crate::engine::value::Num, crate::engine::value::Lin)>,
    pub(crate) amb: Option<crate::engine::env::Scanned>,
    pub(crate) amb_base: Option<(Sym, crate::engine::env::Scanned)>,
    pub(crate) abs_whole: bool,
    pub(crate) abs_spell: Option<(u64, crate::engine::exec::Spell)>,
    pub(crate) spell_owner: (u64, u64),
    pub(crate) read_whole: HashSet<Sym>,
    pub(crate) compared: Option<String>,
    pub(crate) ranged: Option<crate::engine::value::Num>,
    #[allow(clippy::type_complexity)]
    pub(crate) narrowing: Option<crate::engine::exec::Narrowing>,
    pub(crate) relating: Option<crate::engine::exec::Narrowing>,
    pub(crate) diag_seen: crate::fixed::LookupMap<(Code, Span, u64), usize>,
    /// The row of every raise, in order: a run's raises are a range of it.
    /// Raises before `diag_raised_base` that no range reaches are dropped, so the log stays bounded.
    diag_raised: Vec<usize>,
    diag_raised_base: usize,
    raise_marks: Vec<usize>,
    /// A row raised again in the innermost run in flight is not logged again.
    row_logged_at: Vec<usize>,
    last_raised: usize,
    diag_live: Vec<u32>,
    pub halted: bool,
    pub(crate) missing_prompt: bool,
    kernel_lacks: bool,
    /// Only the ends of groups at least this deep may have a punctuation character's letter status to restore.
    letters_depth: Option<usize>,
    #[allow(clippy::type_complexity)]
    pub(crate) currenvir: (Option<Sym>, Option<(Rc<MacroDef>, Rc<str>)>),
    budget: Option<u64>,
    /// Only a loop that made an undecided choice since source was last read can be stalled.
    region: Region,
    guard: LineGuard,
    scan_starts: Kept<Vec<(usize, bool, Span)>>,
    /// Every reader but the main loop finds the input ended until it reads the file again.
    scan_cut: bool,
    pub(crate) scan_stop: Option<usize>,
    pub(crate) skip_log: Option<Vec<Token>>,
    pub(crate) cached_lines: u64,
    pub(crate) progress_next: u64,
    /// Display only: no result may depend on how often the bar is drawn.
    pub(crate) lines_seen: HashMap<FileId, u32>,
    pub(crate) stream_lines: HashMap<String, u64>,
    format_progress: Option<usize>,
    /// What only a document's run reads must not be read while the kernel builds.
    pub(crate) building_kernel: bool,
    pub(crate) opened_names: std::cell::RefCell<HashMap<String, (usize, Vec<String>)>>,
    pub(crate) unrecorded: bool,
    held_tokens: usize,
    /// tex.web § 309 `align_state` (§§ 325, 347, 357).
    /// The `{` read less the `}`, less what goes back (tex.web § 325).
    pub(crate) align_state: i64,
    pub(crate) uncounted: Vec<Token>,
    /// Their records are made already, so the full machine must make none.
    pub(crate) noted: Vec<(Sym, Span)>,
    pub(crate) reread: bool,
    pub(crate) cell_base: Option<i64>,
    /// tex.web § 358 `frozen_dont_expand`.
    pub(crate) noexpanded: Option<Token>,
    pub(crate) read_at: Span,
    pub(crate) reading: Option<Span>,
    pub(crate) last_named_cs: Option<Sym>,
    pub(crate) name_slot: Runs,
    #[serde(skip)]
    pub(crate) font_watch: FontWatch,
    pub(crate) dont_expand: Sym,
    pub(crate) par: Sym,
    pub(crate) end_template: Sym,
    pub(crate) unknown: Sym,
    scan_fuzzy: Option<Span>,
    delimiter_met: bool,
    arm_assumed: bool,
    call_runs: crate::fixed::HotMap<calls::CallKey, Rc<calls::CallRuns>>,
    memos: calls::Memos,
    memo_codes: LookupMap<u64, calls::MemoCode>,
    memo_seen: crate::fixed::LookupSet<u64>,
    memo_carry: Option<Rc<calls::MemoCarry>>,
    pub(crate) memo_stats: [u64; calls::MEMO_STATS.len()],
    memo_said: Vec<calls::Again>,
    memo_ops: Vec<calls::ListOp>,
    /// A site met again right away is counted in its run: a replay needs the count.
    memo_uses: Vec<(calls::Use, u32)>,
    memo_uses_open: usize,
    memo_uses_base: usize,
    #[allow(clippy::type_complexity)]
    memo_use_parts: std::collections::BTreeMap<usize, (usize, Rc<[(calls::Use, u32)]>)>,
    #[serde(skip, default = "calls::recent_uses")]
    memo_use_recent: Box<[usize; calls::RECENT]>,
    /// What `limits.call_memo_uses` bounds.
    memo_uses_count: (usize, Option<calls::Use>),
    pub(crate) side_effects: u64,
    pub(crate) mints: u64,
    pub(crate) file_writes: u64,
    call_recs: Kept<Rc<Vec<Rc<calls::CallRec>>>>,
    learn_forks: u64,
    guard_seen: GuardSeen,
    pub(crate) job_ended: bool,
    /// Per path, so that a refuted path takes it along.
    pub(crate) ran_off: Option<Span>,
    pub(crate) path_id: u64,
    pub(crate) path_ids: u64,
    /// Compare by distance: a read can jump over a multiple.
    checked_at: u64,
    /// In map entries, `limits.walk_per_step` of them one step.
    walked: u64,
    cacheable_load: Option<FileId>,
    watched: Vec<(FileId, crate::engine::env::Touched)>,
    pub(super) served_inside: Option<(FileId, FileId)>,
    #[serde(skip)]
    building: Option<(FileId, Rc<crate::caches::format::BuildLock>)>,
    pub(crate) par_kept: bool,
    pub(crate) open_spaces: Vec<Span>,
    pub(crate) taken_space: Option<Span>,
    inserted: Option<Box<Inserted>>,
    pub(crate) unknown_digits: Sym,
    pub(crate) unknown_more: Sym,
    pub(crate) cut_texts: Sym,
    typed_syms: Option<Rc<[Sym]>>,
    kind_constants: (u32, Vec<Sym>),
    pub(crate) minted: std::cell::RefCell<crate::engine::env::Minted>,
    def_body_depth: Option<usize>,
    definition_sites: crate::fixed::HotMap<DefSite, usize>,
    site_one_ofs: crate::fixed::SharedMap<Sym, Rc<[Rc<MacroDef>]>>,
    expansion_sites: Sites,
    site_writes: crate::fixed::LookupMap<(Span, Sym), RoundWrites>,
    #[serde(skip, default = "empty_shape_memo")]
    shape_memo: std::cell::RefCell<Vec<ShapeSlot>>,
    #[serde(skip)]
    spare_tokens: Vec<Token>,
    /// One per drive nesting level. The next command's start state at that level is written over it.
    #[serde(skip)]
    spare_start: Spare<Box<PathState>>,
    cond_sites: crate::fixed::LookupMap<Span, usize>,
    source_progress: u64,
    pub(crate) pages: u64,
    doc_mark: u64,
    /// Counted in `source_progress` but not in a path's place in the source.
    lines_read: u64,
    call_shape: Option<Rc<(Sym, Span, String, usize)>>,
    /// A conditional there makes text, so it takes one arm instead of forking.
    pub edef_depth: usize,
    pub(crate) copy_target: Option<(Sym, usize)>,
    pub(crate) copies: Vec<CopyEvent>,
    pub(crate) holes: Vec<crate::engine::env::Hole>,
    pub(crate) moving: Option<u32>,
    pub scanning: usize,
    pub scan_undecided: bool,
    pub(crate) gaps: HashSet<(Code, Sym)>,
    pdf_string: bool,
    pub(crate) last_file: Option<FileId>,
    /// Tokens the document's run has read: what `--steps` counts, the
    /// first token being step 0.
    read: u64,
    may_have_ended: HashSet<FileId>,
    recent_file_spans: Kept<Vec<Span>>,
    pub file_call: Option<(Sym, Span)>,
    pub(crate) color_specs: crate::analysis::observe::ColorSpecs,
    project_site: Option<Span>,
    project_call: Option<(Sym, Span)>,
    pub(crate) typed_at: Option<Span>,
    text_site: Option<(Sym, Span)>,
    text_depth: usize,
    /// Definitions ([`Definition::lent`]) still open to it, with where the name stands.
    lent: Vec<(usize, Span)>,
    pub(crate) built_name: Option<(Sym, Span)>,
    file_calls: Kept<Vec<FileCall>>,
    pub written_lines: Vec<crate::analysis::observe::WrittenLine>,
    pub name_reads: crate::analysis::observe::NameReads,
    #[serde(skip)]
    pub line_sandbox: Option<Option<Box<Machine<'a>>>>,
    pub line_defined: Option<Vec<Sym>>,
    pub call_parts: Option<(Span, Span, std::rc::Rc<[crate::analysis::observe::Part]>)>,
    pub(crate) nullfont_ends: Rc<Vec<Rc<str>>>,
    body: Vec<Token>,
    #[serde(skip)]
    spare_args: Spare<Vec<Token>>,
    pub key_names: Vec<crate::analysis::observe::KeyName>,
    pub stream_files: HashMap<i64, String>,
    pub held: Vec<(Token, Option<Token>)>,
    pub command_level: bool,
    #[serde(skip)]
    package_capture: Option<Box<package_cache::Recorder>>,
    #[serde(skip)]
    suspended: Vec<package_cache::Suspended>,
    #[serde(skip)]
    rehearsals: package_cache::Rehearsals<'a>,
    #[serde(skip)]
    rehearsal: Option<package_cache::Following>,
    /// Asked by the last command of the main loop, which reads it next.
    #[serde(skip)]
    asked_load: Option<Box<Asked>>,
    popping_in_read: bool,
    reading_command: bool,
    head_call: bool,
    trace_full: bool,
    traced: Option<u32>,
    pub(crate) name_token: Option<Token>,
    pub(crate) def_command: Option<(Span, Span)>,
    own_files: Vec<u8>,
    /// Per file: 0 not asked, 1 no build file, 2 one.
    build_ids: Vec<u8>,
    /// The conditional that reads its test now.
    pub(crate) test_at: Option<Span>,
    /// The document's last own command was expanded in a text, name, number or test, so its value goes on to what asked.
    asked: bool,
    /// The name last built from characters that start in the document (`\csname r@key\endcsname`).
    named: Option<Sym>,
    #[serde(skip)]
    looked: std::cell::Cell<Option<crate::engine::tex::Looked>>,
    hash_files: std::cell::RefCell<(Vec<Rc<str>>, Vec<bool>)>,
    file_ids: HashMap<PathBuf, usize>,
    /// A kernel cache whose files changed while the run read them holds the old text's meanings under the new hashes.
    read_marks: HashMap<String, crate::caches::distribution::Mark>,
    /// Digit names must not depend on how many names the run interned.
    pub(crate) digits_made: DigitsMade,
    /// Editing another line leaves this unchanged, so digit names stay stable.
    pub(crate) line_seq: LineSeq,
    /// An expansion that hit a gap puts unknown text back, since what it assembled is not TeX's.
    pub(crate) gaps_raised: u64,
    pub(crate) tex_errors: u32,
    join_commands: Vec<Sym>,
    join_hooks: Vec<Sym>,
    pub(crate) at_join: Option<JoinAt>,
    pub(crate) fi_mark: Option<(Span, usize, bool)>,
    pub(crate) mode_split: Option<(Span, usize)>,
    pub(crate) dropping: Option<String>,
    pub(crate) dropping_possible: bool,
    pub(crate) dropping_breaks: bool,
    pub(crate) dropping_nested: bool,
    pub(crate) keep_errors: bool,
    pub(crate) approximated: bool,
    pub(crate) stack_cut: bool,
    pub(crate) blind: bool,
    pub(crate) on_joined: bool,
    /// A rerun starts without it, so that what the command does before its first choice is judged alike.
    pub(crate) arm: bool,
    pub(crate) read_outside: bool,
    pub(crate) enclosing_unknown_arm: bool,
    /// The input depth of the file under the token lists a cut left behind. The cut code may have taken them as arguments.
    pub(crate) cut_taint: Option<usize>,
    gap_depth: Option<usize>,
    #[serde(skip, default = "std::time::Instant::now")]
    started: std::time::Instant,
    #[serde(with = "crate::fixed::datetime")]
    pub(crate) clock: Option<time::OffsetDateTime>,
    clock_read_at: Option<Span>,
    clock_uses: std::cell::RefCell<clock::ClockUses>,
    stubs: Option<Rc<HashMap<Sym, crate::project::config::Stub>>>,
    stub_said: HashSet<Sym>,
    pub(crate) mode: crate::engine::mode::Modes,
    pub(crate) par_inserted: Option<(Span, u32)>,
    pub(crate) list: crate::engine::mode::Modes,
    pub(crate) material: crate::engine::mode::Looked<u16>,
    pub(crate) page_touched: bool,
    pub(crate) page_grew: bool,
    pub(crate) natural: crate::engine::mode::Looked<Option<crate::engine::mode::Natural>>,
    pub(crate) main_tail: crate::engine::mode::Looked<crate::engine::mode::Last>,
    pub(crate) main_depth: crate::engine::mode::Looked<crate::engine::mode::Dim>,
    pub wild: Wild,
    step_depth: u32,
    read_depth: u32,
    pub(crate) quantity_depth: u32,
    stack_base: usize,
    pub(crate) scanner: Scanner,
    pub(crate) pseudo_file: Sym,
    pub(crate) output_sym: Sym,
    call_in_library: bool,
    ending_output: bool,
    #[serde(skip)]
    pub(crate) probe: Option<Box<crate::analysis::probe::Watch>>,
    pub(crate) probe_cap: u64,
    #[serde(skip)]
    pub(crate) command_text: Option<Box<crate::plugins::typeset::commands::Recorder>>,
    #[serde(skip)]
    checkpoints: checkpoint::Taker<'a>,
}

type Asked = (String, LoadKind, Span, Vec<String>, Option<String>);

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum JoinAt {
    Command,
    Output,
}

/// Every write through it must forget which save holds it, or the snapshot goes stale.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Kept<T> {
    value: T,
    #[serde(skip)]
    saved: std::cell::Cell<u64>,
}

impl<T> Kept<T> {
    pub(crate) fn new(value: T) -> Kept<T> {
        Kept { value, saved: std::cell::Cell::new(0) }
    }

    fn save(&self, (was, now): (u64, u64)) -> bool {
        let copy = was == 0 || self.saved.get() != was;
        self.saved.set(now);
        copy
    }
}

impl<T: Clone> Clone for Kept<T> {
    fn clone(&self) -> Kept<T> {
        Kept::new(self.value.clone())
    }
}

impl<T> std::ops::Deref for Kept<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> std::ops::DerefMut for Kept<T> {
    fn deref_mut(&mut self) -> &mut T {
        *self.saved.get_mut() = 0;
        &mut self.value
    }
}

/// A start snapshot copies only the scans from the lowest one written since its last save, so every write must lower
/// that mark.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(crate) struct Scans {
    list: Vec<Accum>,
    #[serde(skip)]
    saved: std::cell::Cell<(u64, usize)>,
}

impl Clone for Scans {
    fn clone(&self) -> Scans {
        Scans { list: self.list.clone(), saved: Default::default() }
    }
}

impl std::ops::Deref for Scans {
    type Target = Vec<Accum>;
    fn deref(&self) -> &Vec<Accum> {
        &self.list
    }
}

impl Scans {
    fn touch(&mut self, i: usize) {
        let low = &mut self.saved.get_mut().1;
        *low = (*low).min(i);
    }

    pub(crate) fn last_mut(&mut self) -> Option<&mut Accum> {
        self.touch(self.list.len().saturating_sub(1));
        self.list.last_mut()
    }

    pub(crate) fn iter_mut(&mut self) -> std::slice::IterMut<'_, Accum> {
        self.touch(0);
        self.list.iter_mut()
    }

    pub(crate) fn push(&mut self, acc: Accum) {
        self.touch(self.list.len());
        self.list.push(acc);
    }

    pub(crate) fn pop(&mut self) -> Option<Accum> {
        self.touch(self.list.len().saturating_sub(1));
        self.list.pop()
    }

    pub(crate) fn truncate(&mut self, n: usize) {
        self.touch(n);
        self.list.truncate(n);
    }

    pub(crate) fn set(&mut self, list: Vec<Accum>) {
        self.list = list;
        *self.saved.get_mut() = (0, 0);
    }

    fn save_into(&self, mine: &mut Vec<Accum>, (was, now): (u64, u64)) {
        let (save, low) = self.saved.get();
        let from = if was != 0 && save == was { low } else { 0 };
        self.saved.set((now, self.list.len()));
        own_scans(mine, &self.list, from);
    }
}

#[cfg(test)]
mod project_files {
    use super::*;

    #[test]
    fn a_file_s_place_is_asked_once() {
        let dir = crate::util::TestDir::new("place");
        let inside = dir.join("project/part");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::write(inside.join("inner.tex"), "\\relax\n").unwrap();
        std::fs::write(dir.join("out.tex"), "\\relax\n").unwrap();
        let mut cfg = Config::default();
        cfg.load.format = false;
        let source = "\\input part/inner \\input ../out \\input part/inner\n";
        let mut run = Machine::analyze(source, Some(&dir.join("project/main.tex")), &cfg);
        let own = |run: &Analysis| (0..run.files.len()).map(|f| run.project_file(f as FileId)).collect::<Vec<_>>();
        let first = own(&run);
        let before = crate::project::paths::WITHIN.get();
        assert!((0..100).all(|_| own(&run) == first));
        assert_eq!(crate::project::paths::WITHIN.get(), before);
        let is = |run: &Analysis, name: &str| {
            let file = run.files.iter().position(|f| f.path.ends_with(name)).expect(name);
            run.project_file(file as FileId)
        };
        // both are read by the document itself, wherever they lie
        assert!(is(&run, "inner.tex") && is(&run, "out.tex"));
        run.main_file = run.files.iter().position(|f| f.path.ends_with("inner.tex")).unwrap() as FileId;
        // a file nothing reads is the project's by its place alone
        assert!(!is(&run, "main.tex") && is(&run, "inner.tex"));
    }
}

#[cfg(test)]
mod scans_save {
    use super::*;

    fn acc(chars: &str) -> Accum {
        let tok = |c| Token { tok: Tok::Chr(c, Catcode::Letter), span: Span::default() };
        Accum { tail: chars.chars().map(tok).collect(), ..Accum::default() }
    }

    fn texts(scans: &[Accum]) -> Vec<String> {
        let chr = |t: Token| match t.tok {
            Tok::Chr(c, _) => c,
            _ => '?',
        };
        scans.iter().map(|a| a.to_vec().into_iter().map(chr).collect()).collect()
    }

    /// Every write must lower the mark of copied scans: a scan popped and pushed anew, the top one grown, or the list replaced.
    #[test]
    fn a_save_copies_every_scan_written_since() {
        let mut live = Scans::default();
        for s in ["ab", "cd", "ef"] {
            live.push(acc(s));
        }
        let mut mine = Vec::new();
        live.save_into(&mut mine, (0, 1));
        assert_eq!(texts(&mine), texts(&live));
        live.last_mut().expect("three").tail.push(acc("g").tail[0]);
        live.save_into(&mut mine, (1, 2));
        assert_eq!(texts(&mine), ["ab", "cd", "efg"]);
        live.truncate(live.len() - 2);
        live.push(acc("xy"));
        live.save_into(&mut mine, (2, 3));
        assert_eq!(texts(&mine), ["ab", "xy"]);
        live.iter_mut().for_each(|a| a.tail.push(acc("z").tail[0]));
        live.save_into(&mut mine, (3, 4));
        assert_eq!(texts(&mine), ["abz", "xyz"]);
        live.truncate(1);
        live.push(acc("q"));
        live.save_into(&mut mine, (4, 5));
        assert_eq!(texts(&mine), ["abz", "q"]);
        let mut other = vec![acc("stale"), acc("old"), acc("x")];
        live.save_into(&mut other, (9, 6));
        assert_eq!(texts(&other), ["abz", "q"]);
        live.set(vec![acc("new")]);
        live.save_into(&mut mine, (5, 7));
        assert_eq!(texts(&mine), ["new"]);
    }
}

#[derive(Debug, Default)]
struct SaveId(u64);

impl Clone for SaveId {
    fn clone(&self) -> SaveId {
        SaveId(0)
    }
}

fn next_save() -> u64 {
    static SAVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

macro_rules! path_fields {
    ($($kind:ident $field:ident: $($live:ident).+;)*) => {
        pub(super) fn save_path(&self) -> PathState {
            // Charged, since copying an input that grows each step took time quadratic in the steps.
            self.env.walked.add(self.input.len());
            let dropping = (self.dropping.clone(), self.dropping_possible, self.dropping_breaks, self.dropping_nested);
            PathState { $($field: path_fields!(@get $kind self.$($live).+),)* dropping, saved: SaveId(0) }
        }

        pub(super) fn save_into(&self, state: &mut PathState) {
            let PathState { $($field,)* dropping, saved } = state;
            let (was, now) = (saved.0, next_save());
            saved.0 = now;
            $(path_fields!(@$kind $field, self.$($live).+, (was, now));)*
            dropping.0.clone_from(&self.dropping);
            (dropping.1, dropping.2, dropping.3) = (self.dropping_possible, self.dropping_breaks, self.dropping_nested);
        }
    };
    (@get copy $live:expr) => { $live };
    (@get trail $live:expr) => { $live.clone() };
    (@get share $live:expr) => { $live.clone() };
    (@get $kind:ident $live:expr) => { (*$live).clone() };
    (@copy $mine:ident, $live:expr, $s:expr) => { *$mine = $live };
    (@trail $mine:ident, $live:expr, $s:expr) => { let _ = $mine; };
    (@share $mine:ident, $live:expr, $s:expr) => { $mine.refresh(&$live) };
    (@own $mine:ident, $live:expr, $s:expr) => { if $live.save($s) { $mine.clone_from(&$live) } };
    (@table $mine:ident, $live:expr, $s:expr) => { if $live.save($s) { $mine.refresh(&$live) } };
    (@pool $mine:ident, $live:expr, $s:expr) => { $live.save_into($mine, $s) };
    (@stack $mine:ident, $live:expr, $s:expr) => {
        if $live.save($s) {
            match Rc::ptr_eq($mine, &$live) {
                true => *$mine = Rc::new((**$live).clone()),
                false => Rc::make_mut($mine).clone_from(&$live),
            }
        }
    };
}

type DefSite = (Span, Sym, Option<Sym>, u32);

pub(crate) fn nest_id(nest: &[Sym]) -> u32 {
    use std::hash::BuildHasher;
    match nest {
        [] => 0,
        _ => crate::fixed::Hasher::default().hash_one(nest) as u32,
    }
}

thread_local! {
    static SPARE_SCANS: std::cell::RefCell<Vec<Accum>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn own_scans(mine: &mut Vec<Accum>, live: &[Accum], from: usize) {
    if mine.len() == live.len() {
        let from = from.min(live.len());
        return mine[from..].iter_mut().zip(&live[from..]).for_each(|(m, l)| m.clone_from(l));
    }
    SPARE_SCANS.with_borrow_mut(|spare| {
        while mine.len() > live.len() {
            let mut a = mine.pop().expect("longer");
            a.chunks.clear();
            a.tail.clear();
            a.paired.clear();
            spare.push(a);
        }
        let n = mine.len();
        let from = from.min(n);
        mine[from..].iter_mut().zip(&live[from..]).for_each(|(m, l)| m.clone_from(l));
        for l in &live[n..] {
            match spare.pop() {
                Some(mut a) => {
                    a.clone_from(l);
                    mine.push(a);
                }
                None => mine.push(l.clone()),
            }
        }
    });
}

trait Refresh {
    fn refresh(&mut self, live: &Self);
}

impl<T: ?Sized> Refresh for Rc<T> {
    fn refresh(&mut self, live: &Rc<T>) {
        if !Rc::ptr_eq(self, live) {
            *self = live.clone();
        }
    }
}

impl<T: ?Sized> Refresh for Option<Rc<T>> {
    fn refresh(&mut self, live: &Option<Rc<T>>) {
        match (self.as_mut(), live) {
            (Some(mine), Some(theirs)) => mine.refresh(theirs),
            _ => self.clone_from(live),
        }
    }
}

impl<T: Clone> Refresh for crate::engine::mode::Looked<T> {
    /// A saved value at the live count was taken from the live one, since every write counts and a restore goes above both counts.
    fn refresh(&mut self, live: &Self) {
        if self.looks() != live.looks() {
            self.clone_from(live);
        }
    }
}

impl Refresh for Wild {
    fn refresh(&mut self, live: &Wild) {
        self.0.refresh(&live.0);
    }
}

struct Spare<T>(Vec<T>);

impl<T> Default for Spare<T> {
    fn default() -> Spare<T> {
        Spare(Vec::new())
    }
}

impl<T> Clone for Spare<T> {
    fn clone(&self) -> Spare<T> {
        Spare(Vec::new())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
enum Fate {
    #[default]
    Open,
    Refuted,
    Absent,
    Ended,
}

impl Fate {
    fn refuted(self) -> bool {
        matches!(self, Fate::Refuted | Fate::Absent)
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct PathState {
    input: Input,
    catcodes: CatcodeTable,
    end_line: EndLineChar,
    par: Sym,
    prefixes: Prefixes,
    after_assignment: Option<Token>,
    long_argument: bool,
    runaway: Runaway,
    cds: Rc<Vec<ControlDep>>,
    parted_by: Option<Rc<Parted>>,
    conds: Rc<Vec<CondFrame>>,
    within: Calls,
    env_stack: Rc<Vec<Sym>>,
    nullfont_ends: Rc<Vec<Rc<str>>>,
    packages: Rc<Vec<(Sym, Vec<String>)>>,
    align_state: i64,
    cell_base: Option<i64>,
    section: Option<Rc<str>>,
    call_shape: Option<Rc<(Sym, Span, String, usize)>>,
    pub(crate) summary_of: Rc<Vec<LoopId>>,
    pub(crate) loop_bounds: LoopBounds,
    edef_depth: usize,
    pdf_string: bool,
    last_file: Option<FileId>,
    file_call: Option<(Sym, Span)>,
    source_progress: u64,
    pages: u64,
    doc_mark: u64,
    lines_read: u64,
    file_depth: u16,
    pub(crate) halted: bool,
    streams: Streams,
    outputs: Outputs,
    pending: Pending,
    loaded: Rc<Vec<String>>,
    mode: crate::engine::mode::Modes,
    list: crate::engine::mode::Modes,
    material: crate::engine::mode::Looked<u16>,
    page_touched: bool,
    page_grew: bool,
    natural: crate::engine::mode::Looked<Option<crate::engine::mode::Natural>>,
    main_tail: crate::engine::mode::Looked<crate::engine::mode::Last>,
    main_depth: crate::engine::mode::Looked<crate::engine::mode::Dim>,
    wild: Wild,
    quantity: crate::analysis::observe::Quantities,
    noexpanded: Option<Token>,
    last_named_cs: Option<Sym>,
    identifying: Option<usize>,
    recent_file_spans: Vec<Span>,
    file_calls: Vec<FileCall>,
    reader: Option<NodeId>,
    scans: Vec<Accum>,
    at_join: Option<JoinAt>,
    fi_mark: Option<(Span, usize, bool)>,
    mode_split: Option<(Span, usize)>,
    approximated: bool,
    blind: bool,
    on_joined: bool,
    arm: bool,
    read_outside: bool,
    dropping: (Option<String>, bool, bool, bool),
    cut_taint: Option<usize>,
    call_recs: Rc<Vec<Rc<calls::CallRec>>>,
    learn_forks: u64,
    guard_seen: GuardSeen,
    job_ended: bool,
    ran_off: Option<Span>,
    path_id: u64,
    scan_starts: Vec<(usize, bool, Span)>,
    script_pending: Option<bool>,
    math_operand: Option<Span>,
    script_groups: Vec<usize>,
    #[serde(skip)]
    saved: SaveId,
}

impl PathState {
    /// tex.web § 324. Wrapping: the base is `i64::MIN` outside a cell.
    fn cell_braces(&self) -> Option<i64> {
        self.cell_base.map(|base| self.align_state.wrapping_sub(base))
    }
}

pub(crate) type LineSeq = ((FileId, u32), u64, u64);

pub(crate) type DigitsMade = (u64, u32);

pub(crate) type Recut = (u64, std::collections::VecDeque<(Span, Vec<Place>)>, u32);

/// By what is left to read, since paths may read different texts of a file a run wrote.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum Place {
    File(
        FileId,
        usize,
        (bool, Vec<crate::engine::source::Reading>),
        #[serde(with = "crate::fixed::shared")] Rc<[char]>,
    ),
    Tokens(#[serde(with = "crate::fixed::shared")] Rc<[Token]>, usize),
    Pseudo(Span, #[serde(with = "crate::fixed::shared")] Rc<[char]>, usize),
    Returned(Vec<Token>),
    Boundary,
}

impl PartialEq for Place {
    fn eq(&self, other: &Place) -> bool {
        match (self, other) {
            (Place::File(f, i, e, a), Place::File(g, j, d, b)) => {
                (f, e) == (g, d)
                    && match Rc::ptr_eq(a, b) {
                        true => i == j,
                        false => a.len() - i.min(&a.len()) == b.len() - j.min(&b.len()) && a.get(*i..) == b.get(*j..),
                    }
            }
            (Place::Tokens(a, i), Place::Tokens(b, j)) => (Rc::ptr_eq(a, b) && i == j) || a[*i..] == b[*j..],
            (Place::Pseudo(_, a, i), Place::Pseudo(_, b, j)) => Rc::ptr_eq(a, b) && i == j,
            (Place::Returned(a), Place::Returned(b)) => a == b,
            (Place::Boundary, Place::Boundary) => true,
            _ => false,
        }
    }
}

type Sites = crate::fixed::HotMap<(Span, Sym), Site>;

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct LoopWatch {
    progress: u64,
    quiet_from: u64,
    since: u64,
    reread: usize,
    off: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[repr(C)]
#[cfg_attr(test, derive(PartialEq, Debug))]
struct Site {
    fact: u32,
    saved: u32,
    repeats: u32,
    unread: u32,
    progress: u64,
    /// An assignment does not reset this, unlike `repeats`, so a recursion that only assigns cannot hide from it.
    source: u64,
    recent: u64,
    rest: Rest,
}

const _: () = assert!(std::mem::size_of::<((Span, Sym), Site)>() == 64);

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(test, derive(PartialEq, Debug))]
struct SiteRest {
    size: usize,
    written: usize,
    longer: u32,
    shape: u64,
    levels: usize,
    nest: (usize, usize),
    group: u64,
    scans: u32,
    deeper: u32,
    /// TeX repeats such rounds until its stacks overflow (tex.web § 94).
    stacked: u32,
    effective: u64,
    cycled: u32,
    vague: u64,
    vagued: u32,
    other: u64,
    assigned: u64,
    under: (u32, u64),
    stepped: u64,
    #[serde(default)]
    erred: (u32, u32),
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
struct Rest(Option<Rc<SiteRest>>);

impl std::ops::Deref for Rest {
    type Target = SiteRest;
    fn deref(&self) -> &SiteRest {
        self.0.as_deref().unwrap_or(&SiteRest::FRESH)
    }
}

impl std::ops::DerefMut for Rest {
    fn deref_mut(&mut self) -> &mut SiteRest {
        Rc::make_mut(self.0.get_or_insert_with(|| Rc::new(SiteRest::FRESH)))
    }
}

#[cfg(test)]
impl PartialEq for Rest {
    fn eq(&self, other: &Rest) -> bool {
        **self == **other
    }
}

#[cfg(test)]
impl std::fmt::Debug for Rest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

impl SiteRest {
    const FRESH: SiteRest = SiteRest {
        size: usize::MAX,
        written: usize::MAX,
        longer: 0,
        shape: 0,
        levels: usize::MAX,
        nest: (0, 0),
        group: 0,
        scans: 0,
        deeper: 0,
        stacked: 0,
        effective: u64::MAX,
        cycled: 0,
        vague: 0,
        vagued: 0,
        other: u64::MAX,
        assigned: u64::MAX,
        under: (u32::MAX, 0),
        stepped: 0,
        erred: (0, 0),
    };
}

impl Site {
    fn fresh(fact: usize) -> Site {
        Site {
            fact: u32::try_from(fact).expect("facts fit u32"),
            repeats: 0,
            progress: u64::MAX,
            source: u64::MAX,
            unread: 0,
            recent: 0,
            saved: u32::MAX,
            rest: Rest::default(),
        }
    }

    /// Restoring goes back to each site's first save since the command began, so a later save is not needed.
    /// Only the head fields are saved, so whoever writes the rest without the log must call `keep_site_rests` first.
    fn save(&mut self, key: (Span, Sym), undo: &mut Vec<Undo>, mark: usize, whole: bool) {
        if mark == NO_UNDO {
            return;
        }
        let (at, whole) = (self.saved as usize, whole || undo_all());
        let saved = at >= mark
            && match undo.get(at) {
                Some(Undo::Site(k, _)) => *k == key,
                Some(Undo::Head(k, _)) => *k == key && !whole,
                _ => false,
            };
        if saved && !undo_all() {
            return;
        }
        let old = if whole { Undo::Site(key, self.clone()) } else { Undo::Head(key, self.head()) };
        self.saved = u32::try_from(undo.len()).unwrap_or(u32::MAX);
        undo.push(old);
    }

    fn fact(&self) -> usize {
        self.fact as usize
    }

    fn head(&self) -> SiteHead {
        let Site { fact, repeats, unread, progress, source, recent, saved, .. } = *self;
        SiteHead { fact, repeats, unread, progress, source, recent, saved }
    }

    fn with_head(&self, head: SiteHead) -> Site {
        let SiteHead { fact, repeats, unread, progress, source, recent, saved } = head;
        Site { fact, repeats, unread, progress, source, recent, saved, rest: self.rest.clone() }
    }
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct SiteHead {
    fact: u32,
    saved: u32,
    repeats: u32,
    unread: u32,
    progress: u64,
    source: u64,
    recent: u64,
}

#[cfg(test)]
thread_local! { static UNDO_ALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

fn undo_all() -> bool {
    #[cfg(test)]
    return UNDO_ALL.get();
    #[cfg(not(test))]
    false
}

const NO_UNDO: usize = usize::MAX;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
enum Undo {
    Site((Span, Sym), Site),
    Head((Span, Sym), SiteHead),
    Count(usize, u32),
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
struct SiteForks {
    all: u32,
    fresh: u32,
}

const SPLIT_CATS: u32 = 4;

type HeldCharges = (LookupMap<GuardKey, (u64, u8)>, LookupMap<(GuardKey, Span), SiteForks>);

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct LineGuard {
    body: Option<(GuardKey, u32)>,
    step: u64,
    lines: LookupMap<GuardKey, (u64, u8)>,
    cuts: u32,
    forks: LookupMap<(GuardKey, Span), SiteForks>,
    /// The line whose undecided choices passed `limits.site_forks` last.
    widened: Option<GuardKey>,
    held: HeldCharges,
    peak: u64,
    tally: LookupMap<(FileId, u32), u64>,
    choices: LookupMap<(FileId, u32), u64>,
    scan: (u64, u32),
}

/// The `\read` line is part of the key, so a loop over a data file gets a budget per data line.
type GuardKey = (FileId, u32, i64, usize);

/// A path parked before a cut takes the overrun when it runs.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct GuardSeen {
    line: GuardKey,
    level: u8,
    cut: bool,
    budget: bool,
    scan: Option<(usize, bool)>,
    call_cut: Option<usize>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Region {
    progress: u64,
    span: Span,
    catcodes: Vec<(char, Catcode, crate::engine::tex::Cats)>,
    depth: usize,
}

type FileCall = (FileId, Option<(Sym, Span)>, usize);

fn list_files(frame: &Frame) -> Option<Vec<FileId>> {
    match frame {
        Frame::Tokens { toks, pos, .. } => Some(toks[(*pos).min(toks.len())..].iter().map(|t| t.span.file).collect()),
        Frame::Returned(t) => Some(t.iter().map(|t| t.span.file).collect()),
        _ => None,
    }
}

pub const TERMINAL_READ: &str = "*** (cannot \\read from terminal in nonstop modes)";

const ANY_OUTPUT: &str = "\u{2}any";

const MOVED: &str = "\u{2}moved";

const MAY_OUTPUT: &str = "\u{2}may:";

/// tex.web § 82.
const MAX_ERRORS: u32 = 100;

const HUNDREDTH: &str = "That makes 100 errors; please try again";

fn opened_by(kind: GroupKind) -> &'static str {
    match kind {
        GroupKind::Simple => "{",
        GroupKind::SemiSimple => "\\begingroup",
        GroupKind::Math { .. } => "$",
        GroupKind::MathLeft => "\\left",
    }
}

fn base_name(path: &str) -> &str {
    Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path)
}

fn qualified_name(path: &str) -> String {
    let base = base_name(path);
    match Path::new(path).parent().and_then(Path::file_name).and_then(|n| n.to_str()) {
        Some(dir) if !dir.is_empty() => format!("{dir}/{base}"),
        _ => base.to_string(),
    }
}

fn name_of(kind: GroupKind) -> &'static str {
    match kind {
        GroupKind::Simple => "}",
        GroupKind::SemiSimple => "\\endgroup",
        GroupKind::Math { .. } => "$",
        GroupKind::MathLeft => "\\right",
    }
}

fn strip_braces(mut toks: Vec<Token>) -> Vec<Token> {
    if toks.len() < 2 || !toks[0].is_cat(Catcode::Begin) || !toks[toks.len() - 1].is_cat(Catcode::End) {
        return toks;
    }
    let mut depth = 0usize;
    for (i, t) in toks.iter().enumerate() {
        match t.tok {
            Tok::Chr(_, Catcode::Begin) => depth += 1,
            Tok::Chr(_, Catcode::End) => {
                depth -= 1;
                if depth == 0 && i + 1 != toks.len() {
                    return toks;
                }
            }
            _ => {}
        }
    }
    toks.pop();
    toks.remove(0);
    toks
}

pub fn substitute(m: &MacroDef, args: &[Vec<Token>], limit: usize) -> Option<Rc<[Token]>> {
    let parts = substitute_parts(m, args, limit)?;
    match &parts[..] {
        [(text, _)] => Some(text.clone()),
        _ => Some(parts.iter().flat_map(|(text, _)| text.iter().copied()).collect()),
    }
}

pub type Parts = smallvec::SmallVec<[(Rc<[Token]>, usize); 1]>;

const SHARED_ARGUMENT: usize = 4096;

/// `limit` bounds what is held, not the copies it stands for.
pub fn substitute_parts(m: &MacroDef, args: &[Vec<Token>], limit: usize) -> Option<Parts> {
    if args.is_empty() || !m.replacement_text.iter().any(|t| matches!(t.tok, Tok::Param(_))) {
        return Some(smallvec::smallvec![(m.replacement_text.rc(), m.replacement_text.len())]);
    }
    fn text<'t>(t: &'t Token, args: &'t [Vec<Token>]) -> &'t [Token] {
        match t.tok {
            Tok::Param(n) => args.get(n as usize - 1).map_or(std::slice::from_ref(t), Vec::as_slice),
            _ => std::slice::from_ref(t),
        }
    }
    if args.iter().all(|a| a.len() < SHARED_ARGUMENT) {
        let len: usize = m.replacement_text.iter().map(|t| text(t, args).len()).sum();
        if len > limit {
            return None;
        }
        let mut list = Rc::<[Token]>::new_uninit_slice(len);
        let mut rest = &mut Rc::get_mut(&mut list).expect("new")[..];
        for t in m.replacement_text.iter() {
            let part = text(t, args);
            let (now, after) = std::mem::take(&mut rest).split_at_mut(part.len());
            now.write_copy_of_slice(part);
            rest = after;
        }
        assert!(rest.is_empty(), "len counts every token");
        // SAFETY: the parts are `text` of each token, whose lengths sum to `len`, each written to its own slots in turn. `rest` is empty, so every slot is written.
        let list = unsafe { list.assume_init() };
        return Some(smallvec::smallvec![(list, len)]);
    }
    let mut shared: Vec<Option<Rc<[Token]>>> = vec![None; args.len()];
    let mut parts = Parts::new();
    let copied: usize = args.iter().map(Vec::len).filter(|&n| n < SHARED_ARGUMENT).sum();
    let mut run: Vec<Token> = Vec::with_capacity(m.replacement_text.len() + copied);
    let mut held = 0;
    for t in m.replacement_text.iter() {
        match t.tok {
            Tok::Param(n) => match args.get(n as usize - 1) {
                Some(arg) if arg.len() >= SHARED_ARGUMENT => {
                    if !run.is_empty() {
                        parts.push((Rc::from(std::mem::take(&mut run)), 0));
                    }
                    let slot = &mut shared[n as usize - 1];
                    let first = if slot.is_none() { arg.len() } else { 0 };
                    held += first;
                    parts.push((slot.get_or_insert_with(|| Rc::from(arg.as_slice())).clone(), first));
                }
                Some(arg) => {
                    held += arg.len();
                    run.extend_from_slice(arg);
                }
                None => {
                    held += 1;
                    run.push(*t);
                }
            },
            _ => {
                held += 1;
                run.push(*t);
            }
        }
        if held > limit {
            return None;
        }
    }
    if !run.is_empty() || parts.is_empty() {
        parts.push((Rc::from(run), 0));
    }
    for (text, n) in &mut parts {
        if !shared.iter().flatten().any(|s| Rc::ptr_eq(s, text)) {
            *n = text.len();
        }
    }
    Some(parts)
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text_catcode(c: char) -> Catcode {
    match c {
        ' ' => Catcode::Space,
        c if c.is_alphabetic() => Catcode::Letter,
        _ => Catcode::Other,
    }
}

fn skip_scanned(tokens: &[Token], i: &mut usize, scan: Typeset) {
    match scan {
        Typeset::Plain => {}
        Typeset::Number => skip_value(tokens, i, false),
        Typeset::Dimen => skip_value(tokens, i, true),
        Typeset::Glue => {
            skip_value(tokens, i, true);
            for keyword in ["plus", "minus"] {
                if skip_keyword(tokens, i, keyword) {
                    skip_value(tokens, i, true);
                }
            }
        }
        Typeset::Delimiter => {
            *i += usize::from(i < &mut tokens.len());
        }
    }
}

fn skip_value(tokens: &[Token], i: &mut usize, dimen: bool) {
    skip_spaces(tokens, i);
    while tokens.get(*i).is_some_and(|t| t.is_char('+') || t.is_char('-')) {
        *i += 1;
        skip_spaces(tokens, i);
    }
    if matches!(tokens.get(*i).map(|t| t.tok), Some(Tok::Cs(_))) {
        *i += 1;
        return;
    }
    while let Some(token) = tokens.get(*i) {
        match token.tok {
            Tok::Chr(c, _) if c.is_ascii_digit() || (dimen && (c == '.' || c == ',')) => *i += 1,
            _ => break,
        }
    }
    if !dimen {
        skip_spaces(tokens, i);
        return;
    }
    skip_spaces(tokens, i);
    skip_keyword(tokens, i, "true");
    if matches!(tokens.get(*i).map(|t| t.tok), Some(Tok::Cs(_))) {
        *i += 1;
        return;
    }
    for _ in 0..2 {
        if tokens.get(*i).is_some_and(|t| matches!(t.tok, Tok::Chr(c, _) if c.is_alphabetic())) {
            *i += 1;
        }
    }
    while tokens.get(*i).is_some_and(|t| t.is_char('l')) {
        *i += 1;
    }
    skip_spaces(tokens, i);
}

fn decode_pdf_string(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            continue;
        }
        match chars.next() {
            Some(d @ '0'..='7') => {
                let mut value = d.to_digit(8).unwrap_or(0);
                for _ in 0..2 {
                    match chars.peek() {
                        Some(&e @ '0'..='7') => {
                            value = value * 8 + e.to_digit(8).unwrap_or(0);
                            chars.next();
                        }
                        _ => break,
                    }
                }
                bytes.push(value as u8);
            }
            Some('n') => bytes.push(b'\n'),
            Some('r') => bytes.push(b'\r'),
            Some('t') => bytes.push(b'\t'),
            Some('b') => bytes.push(8),
            Some('f') => bytes.push(12),
            Some(other) => bytes.extend_from_slice(other.encode_utf8(&mut [0; 4]).as_bytes()),
            None => {}
        }
    }
    if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        let units: Vec<u16> = rest.chunks(2).map(|p| u16::from_be_bytes([p[0], *p.get(1).unwrap_or(&0)])).collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8(bytes.clone()).unwrap_or_else(|_| bytes.iter().map(|&b| b as char).collect())
}

fn skip_spaces(tokens: &[Token], i: &mut usize) {
    while tokens.get(*i).is_some_and(Token::is_space) {
        *i += 1;
    }
}

fn skip_keyword(tokens: &[Token], i: &mut usize, keyword: &str) -> bool {
    skip_spaces(tokens, i);
    let mut at = *i;
    for wanted in keyword.chars() {
        let matched =
            tokens.get(at).is_some_and(|t| matches!(t.tok, Tok::Chr(c, _) if c.eq_ignore_ascii_case(&wanted)));
        if !matched {
            return false;
        }
        at += 1;
    }
    *i = at;
    skip_spaces(tokens, i);
    true
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Wild(#[serde(with = "crate::fixed::shared")] Rc<Vec<Pattern>>);

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Between {
    None,
    Number(i64, i64),
    Digits,
    Any,
}

impl From<bool> for Between {
    fn from(digits: bool) -> Between {
        if digits { Between::Digits } else { Between::Any }
    }
}

fn around_number(name: &str) -> (String, String, Between) {
    let digit = |b: u8| b.is_ascii_digit();
    let Some(last) = name.bytes().rposition(digit) else { return (name.to_string(), String::new(), Between::None) };
    let end = last + 1;
    let mut start = end - name[..end].bytes().rev().take(18).take_while(|&b| digit(b)).count();
    while start < last && name.as_bytes()[start] == b'0' {
        start += 1;
    }
    let n = name[start..end].parse().expect("at most 18 digits");
    (name[..start].to_string(), name[end..].to_string(), Between::Number(n, n))
}

/// `may` is `None` for any meaning. A cache keeps none, a checkpoint on disk does.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Pattern {
    prefix: String,
    suffix: String,
    gap: Between,
    real: bool,
    #[serde(with = "crate::fixed::shared::in_states")]
    meanings: Option<Rc<[Meaning]>>,
}

impl Pattern {
    fn may(&self) -> Option<&[Meaning]> {
        if self.real { self.meanings.as_deref() } else { Some(&[]) }
    }

    fn fits(&self, name: &str) -> bool {
        let (p, s) = (self.prefix.as_str(), self.suffix.as_str());
        if name.len() < p.len() + s.len() || !name.starts_with(p) || !name.ends_with(s) {
            return false;
        }
        let text = &name[p.len()..name.len() - s.len()];
        match self.gap {
            Between::None => text.is_empty(),
            Between::Number(lo, hi) => text.parse().is_ok_and(|n: i64| (lo..=hi).contains(&n) && n.to_string() == text),
            Between::Digits => text.bytes().all(|b| b.is_ascii_digit()),
            Between::Any => true,
        }
    }

    fn spells(&self, other: &Pattern) -> bool {
        let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        let rest = other.prefix.strip_prefix(self.prefix.as_str()).zip(other.suffix.strip_suffix(self.suffix.as_str()));
        match (self.gap, other.gap) {
            (_, Between::None) => self.fits(&format!("{}{}", other.prefix, other.suffix)),
            (Between::Number(lo, hi), Between::Number(a, b)) => rest == Some(("", "")) && lo <= a && b <= hi,
            (Between::Digits, Between::Number(0.., _) | Between::Digits) => {
                rest.is_some_and(|(p, s)| digits(p) && digits(s))
            }
            (Between::Any, _) => rest.is_some(),
            _ => false,
        }
    }

    fn covers(&self, other: &Pattern) -> bool {
        self.spells(other)
            && match (self.may(), other.may()) {
                (None, _) => true,
                (Some(_), None) => false,
                (Some(a), Some(b)) => b.iter().all(|m| a.contains(m)),
            }
    }
}

fn join_may(a: Option<&[Meaning]>, b: Option<&[Meaning]>, limit: usize) -> Option<Rc<[Meaning]>> {
    let mut all = a?.to_vec();
    for m in b? {
        if !all.contains(m) {
            all.push(m.clone());
        }
    }
    (all.len() <= limit).then(|| all.into())
}

fn joined_may<'a>(mut patterns: impl Iterator<Item = &'a Pattern>, limit: usize) -> Option<Vec<Meaning>> {
    patterns.try_fold(Vec::new(), |all, p| Some(join_may(Some(&all), p.may(), limit)?.to_vec()))
}

impl Wild {
    const MAX: usize = 1024;

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn add(
        &mut self,
        prefix: String,
        suffix: String,
        gap: impl Into<Between>,
        meaning: Option<Meaning>,
        limit: usize,
    ) {
        let gap = gap.into();
        if prefix.is_empty() && suffix.is_empty() && gap == Between::Any {
            return;
        }
        let meanings: Option<Rc<[Meaning]>> = match meaning {
            None => Some(Rc::from([])),
            Some(Meaning::Unknown) => None,
            Some(m) => Some(Rc::from([m])),
        };
        self.put(
            Pattern { prefix, suffix, gap, real: meanings.as_ref().is_none_or(|m| !m.is_empty()), meanings },
            limit,
        );
    }

    pub(crate) fn add_names(&mut self, names: &[&str], most: usize, limit: usize) {
        let mut families: Vec<(String, String, Between)> = Vec::new();
        for (prefix, suffix, gap) in names.iter().map(|name| around_number(name)) {
            let same = families.iter_mut().find(|f| names.len() > most && f.0 == prefix && f.1 == suffix);
            match (same, gap) {
                (Some((.., Between::Number(lo, hi))), Between::Number(n, _)) => (*lo, *hi) = (n.min(*lo), n.max(*hi)),
                _ => families.push((prefix, suffix, gap)),
            }
        }
        families.into_iter().for_each(|(prefix, suffix, gap)| self.add(prefix, suffix, gap, None, limit));
    }

    fn put(&mut self, new: Pattern, limit: usize) {
        if let Some(old) = Rc::make_mut(&mut self.0)
            .iter_mut()
            .find(|p| (&p.prefix, &p.suffix, p.gap) == (&new.prefix, &new.suffix, new.gap))
        {
            old.meanings = join_may(old.may(), new.may(), limit);
            old.real = old.meanings.as_ref().is_none_or(|m| !m.is_empty());
            return;
        }
        if self.0.iter().any(|p| p.covers(&new)) {
            return;
        }
        let numbered =
            |p: &&Pattern| matches!(p.gap, Between::Number(..)) && (&p.prefix, &p.suffix) == (&new.prefix, &new.suffix);
        if numbered(&&new) && self.0.iter().filter(numbered).count() >= limit {
            let all = |p: &Pattern| matches!(p.gap, Between::Number(0.., _));
            let gap = Between::from(all(&new) && self.0.iter().filter(numbered).all(all));
            let meanings = self
                .0
                .iter()
                .filter(numbered)
                .try_fold(new.may().map(Rc::from), |m, p| Some(join_may(m.as_deref(), p.may(), limit)));
            let meanings = meanings.flatten();
            let real = meanings.as_ref().is_none_or(|m| !m.is_empty());
            return self.put(Pattern { gap, real, meanings, ..new }, limit);
        }
        Rc::make_mut(&mut self.0).retain(|p| !new.covers(p));
        Rc::make_mut(&mut self.0).push(new);
        if self.0.len() > Self::MAX {
            let mut all = self.0[0].clone();
            for q in &self.0[1..] {
                let old = all.clone();
                let p = &mut all.prefix;
                p.truncate(
                    p.chars().zip(q.prefix.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum(),
                );
                let s = &all.suffix;
                let keep: usize = s
                    .chars()
                    .rev()
                    .zip(q.suffix.chars().rev())
                    .take_while(|(a, b)| a == b)
                    .map(|(a, _)| a.len_utf8())
                    .sum();
                all.suffix = s[s.len() - keep..].to_string();
                all.gap = Between::Digits;
                all.gap = Between::from(all.spells(&old) && all.spells(q));
                all.meanings = join_may(all.may(), q.may(), limit);
                all.real |= q.real;
            }
            self.0 = Rc::new(vec![all]);
        }
    }

    pub(crate) fn lacks(&self, other: &Wild) -> bool {
        other.0.iter().any(|p| !self.0.iter().any(|q| q.spells(p)))
    }

    pub(crate) fn union(&mut self, other: &Wild, limit: usize) {
        for p in other.0.iter() {
            self.put(p.clone(), limit);
        }
    }

    /// A widening, so that texts written per record read do not grow the set with the input.
    pub(crate) fn widen(&mut self, hull: impl Fn(&[Meaning]) -> Option<Meaning>) {
        for p in Rc::make_mut(&mut self.0) {
            if let Some(h) = p.meanings.as_deref().and_then(&hull) {
                p.meanings = Some(Rc::from([h]));
            }
        }
    }

    pub(crate) fn any() -> Self {
        let all =
            Pattern { prefix: String::new(), suffix: String::new(), gap: Between::Any, real: true, meanings: None };
        Wild(Rc::new(vec![all]))
    }

    pub(crate) fn matches(&self, name: &str) -> bool {
        self.0.iter().any(|p| p.fits(name))
    }

    pub(crate) fn real(&self, name: &str) -> bool {
        self.0.iter().any(|p| p.real && p.fits(name))
    }

    pub(crate) fn meanings(&self, name: &str, limit: usize) -> Option<Vec<Meaning>> {
        joined_may(self.0.iter().filter(|p| p.fits(name)), limit)
    }

    pub(crate) fn overlap_meanings(&self, prefix: &str, suffix: &str, limit: usize) -> Option<Vec<Meaning>> {
        joined_may(
            self.0.iter().filter(|p| {
                (p.prefix.starts_with(prefix) || prefix.starts_with(p.prefix.as_str()))
                    && (p.suffix.ends_with(suffix) || suffix.ends_with(p.suffix.as_str()))
            }),
            limit,
        )
    }
}

enum OneOfScan {
    Argument(Vec<Token>),
    Unknown,
    Refused,
    Pass,
    Again,
}

pub(crate) struct SourceMark {
    at: usize,
    level: usize,
    mouth: Rc<Mouth>,
    eof_seen: bool,
    progress: u64,
    lines: u64,
}

fn read_out(f: &Frame) -> bool {
    match f {
        Frame::Tokens { toks, pos, .. } => *pos >= toks.len(),
        Frame::Returned(t) => t.is_empty(),
        _ => false,
    }
}

type Calls = Rc<Vec<(Sym, NodeId)>>;

pub const ALONE: &str = "<load.alone>";

pub(crate) const UNSURE: (u64, u64) = (u64::MAX, u64::MAX);

fn set_limits(limits: &crate::project::config::Limits) -> crate::engine::env::SetLimits {
    crate::engine::env::SetLimits {
        meanings: usize::from(limits.meaning_set).max(1),
        arms: usize::from(limits.join_arms),
        names: usize::from(limits.join_names),
        values: usize::from(limits.value_set).max(1),
        intervals: usize::from(limits.interval_set).max(1),
        text_names: usize::from(limits.text_names),
        write_log: usize::try_from(limits.write_log).unwrap_or(usize::MAX),
    }
}

pub(crate) const CREATION_DATE: &str = "\u{2}creation date";

pub(crate) const JOB_NAME: &str = "\u{2}job name";

pub(crate) const AMBIENT: [&str; 2] = [CREATION_DATE, JOB_NAME];

pub(crate) const AMBIENT_SPAN: usize = 4096;

fn ambient_name(tag: u32) -> &'static str {
    AMBIENT[(tag as usize / AMBIENT_SPAN).min(AMBIENT.len() - 1)]
}

/// tex.web § 241: the clock parameters, each with its range, so a test on an unknown date is still decided.
#[allow(clippy::type_complexity)]
const CLOCK: [(&str, fn(&time::OffsetDateTime) -> i64, i64, i64); 4] = [
    ("year", |at| i64::from(at.year()), 1970, 9999),
    ("month", |at| i64::from(u8::from(at.month())), 1, 12),
    ("day", |at| i64::from(at.day()), 1, 31),
    ("time", |at| i64::from(at.hour()) * 60 + i64::from(at.minute()), 0, 24 * 60 - 1),
];

fn clock_unknown(lo: i64, hi: i64) -> crate::engine::value::Value {
    crate::engine::value::Value::interval(crate::engine::value::Quantity::Int, crate::engine::value::Num::range(lo, hi))
}

pub const ONE_OF_NAMES: &str = "\u{2}one of names:";

const NAMES_SEP: char = '\u{0}';

pub(crate) fn one_of_names_text(names: &[String]) -> String {
    names.iter().fold(ONE_OF_NAMES.to_string(), |mut s, n| {
        s.push(NAMES_SEP);
        s.push_str(n);
        s
    })
}

pub(crate) fn spelled_names(name: &str) -> Option<impl Iterator<Item = &str>> {
    Some(name.strip_prefix(ONE_OF_NAMES)?.split(NAMES_SEP).skip(1))
}

pub(crate) const UNKNOWN_DIGITS_GAP: char = '\u{7}';

/// In plane 16's private use area, with room for every class byte.
const NUMBER_GAPS: u32 = 0x10_FD00;

pub(crate) fn gap_marker(class: TextClass) -> char {
    match class {
        c if TextClass::DIGIT.contains(c) => UNKNOWN_DIGITS_GAP,
        c if TextClass::NUMBER.contains(c) => char::from_u32(NUMBER_GAPS + u32::from(c.0)).expect("a private use char"),
        _ => UNKNOWN_NAME_GAP,
    }
}

pub(crate) fn gap_class(c: char) -> Option<TextClass> {
    match c {
        UNKNOWN_DIGITS_GAP => Some(TextClass::DIGIT),
        UNKNOWN_NAME_GAP => Some(TextClass::ANY),
        c => (c as u32)
            .checked_sub(NUMBER_GAPS)
            .filter(|&k| k <= u32::from(TextClass::NUMBER.0))
            .map(|k| TextClass(k as u8)),
    }
}

pub fn is_gap(c: char) -> bool {
    gap_class(c).is_some()
}

fn text_rest(rest: &str) -> bool {
    rest.starts_with(TYPED_TEXT) || rest.starts_with(explore::ONE_OF)
}

fn name_char_class(c: char) -> TextClass {
    match c {
        c if c.is_ascii_digit() => TextClass::DIGIT,
        '+' | '-' | '.' | ',' => TextClass::SIGN,
        c => crate::engine::tex::unknown_number_chars(c)
            .map_or(TextClass::ANY, |cs| cs.chars().fold(TextClass::EMPTY, |k, c| k.union(name_char_class(c)))),
    }
}

fn gap_fits(gap: &str, class: TextClass, num: Option<crate::engine::value::Num>) -> bool {
    if !TextClass::DIGIT.contains(class) {
        return !TextClass::NUMBER.contains(class) || gap.chars().all(|c| class.contains(name_char_class(c)));
    }
    let Some(num) = num else { return gap.bytes().all(|b| b.is_ascii_digit()) };
    let magnitude = gap.strip_prefix('-').unwrap_or(gap);
    let spelled = !magnitude.is_empty()
        && magnitude.bytes().all(|b| b.is_ascii_digit())
        && (magnitude == "0" || !magnitude.starts_with('0'));
    spelled && gap.parse::<i64>().is_ok_and(|v| num.lo <= v && v <= num.hi)
}

fn shown_unknowns(text: &str) -> String {
    without_serials(text).replace('\u{2}', "?")
}

pub(crate) fn without_serials(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains(crate::engine::scan::TYPED_DIGITS) {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(crate::engine::scan::TYPED_DIGITS) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        out.push_str(crate::engine::scan::TYPED_DIGITS);
        let name = &from[crate::engine::scan::TYPED_DIGITS.len()..];
        let (range, tail) =
            name.split_at(name.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(name.len()));
        out.push_str(range);
        let serial = tail
            .strip_prefix('#')
            .map_or(0, |t| 1 + t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len()));
        rest = &tail[serial..];
    }
    out.push_str(rest);
    out.into()
}

pub const NAME_NUMBER: char = '\u{5}';

/// Between two marks: the dimension's magnitude in sp, then the name of the typed number that is its integer part.
pub(crate) const FRACTION_MARK: char = '\u{e}';

#[derive(Clone, Copy)]
pub enum Unk<'a> {
    Any,
    Code,
    Class(TextClass, bool, Option<u32>, &'a [Sym]),
    Of(&'a [&'a [Token]]),
}

impl Machine<'_> {
    /// Defining unknown text must define a fresh name, never the token, whose expansion would then name itself.
    pub(crate) fn unknown_text_name(&self, sym: Sym) -> bool {
        let rest = self.out.interner.own(sym).then(|| self.name(sym)).and_then(|n| n.strip_prefix(UNKNOWN_NAME));
        rest.is_some_and(|rest| text_rest(rest) || !rest.contains(is_gap))
    }

    pub(crate) fn name_pattern(&self, sym: Sym) -> Option<(String, String)> {
        let rest = self.out.interner.own(sym).then(|| self.name(sym))?.strip_prefix(UNKNOWN_NAME)?;
        let rest = Some(rest).filter(|rest| !text_rest(rest))?;
        let rest = rest.split_once(NAME_NUMBER).map_or(rest, |(family, _)| family);
        let (prefix, suffix) = rest.split_once(is_gap)?;
        Some((prefix.to_string(), suffix.to_string()))
    }

    fn name_number(&self, sym: Sym) -> Option<crate::engine::value::Num> {
        let rest = self.out.interner.name(sym).strip_prefix(UNKNOWN_NAME)?;
        let (_, id) = rest.split_once(NAME_NUMBER)?;
        self.typed_digits_of(self.out.interner.lookup(&format!("{}{id}", crate::engine::scan::TYPED_DIGITS))?)
    }

    pub(crate) fn name_gap_is_digits(&self, sym: Sym) -> bool {
        TextClass::DIGIT.contains(self.name_gap_class(sym))
    }

    pub(crate) fn name_gap_class(&self, sym: Sym) -> TextClass {
        let name = self.out.interner.name(sym).strip_prefix(UNKNOWN_NAME).unwrap_or_default();
        name.chars().find_map(gap_class).unwrap_or(TextClass::ANY)
    }

    pub(crate) fn widen_since(&mut self, mark: u64) {
        let written = self.env.written_after(mark);
        let syms = self.typed_syms();
        self.env.widen(&written, None, mark, &crate::engine::env::typed!(self, syms));
        self.mint();
        for sym in written {
            self.shape_by_kind(sym);
        }
        self.env.clear_recent();
    }

    pub(crate) fn widen_wild(&mut self) {
        let syms = self.typed_syms();
        let limit = self.env.sets.text_names;
        let typed = crate::engine::env::typed!(self, syms);
        self.wild.widen(|ms| crate::engine::env::macros_hull(ms, &typed, limit));
        self.mint();
    }

    pub(crate) fn typed_syms(&mut self) -> Rc<[Sym]> {
        self.mint();
        // A path resumed from before the bindings were made lost them.
        if let Some(syms) = &self.typed_syms
            && self.env.peek(syms[0].0).is_some()
            && self.env.peek(syms[syms.len() - 1].0).is_some()
        {
            return syms.clone();
        }
        let mut syms = Vec::with_capacity(BOUNDED_BASE);
        for i in 0..2 * TextClass::COUNT {
            let (class, one) = (TextClass((i / 2) as u8), i % 2 == 1);
            let sym = self.intern(&crate::engine::env::named_text(class, one, std::iter::empty::<&str>()));
            let meaning = match class.one_char() {
                Some(Tok::Chr(c, cat)) => Meaning::Char(c, cat),
                _ => Meaning::Unknown,
            };
            if self.env.meaning(sym) != meaning {
                self.env.constant(sym, Binding::builtin(meaning));
            }
            syms.push(sym);
        }
        for i in 0..=TextClass::COUNT {
            let base = if i < TextClass::COUNT { syms[i * 2] } else { self.unknown_more };
            let meaning = self.env.meaning(base);
            let spelled = self.name(base).to_string();
            for k in 0..REST_SERIALS {
                syms.push(self.intern_bound(&format!("{spelled}{REST_SERIAL}{k}"), &meaning));
            }
        }
        for class in crate::engine::env::BOUNDED {
            for one in [false, true] {
                let base = self.typed_base(class, one, &syms);
                let meaning = self.env.meaning(base);
                let spelled = self.name(base).to_string();
                for len in 1..=crate::engine::env::MAX_LEN {
                    for k in 0..=REST_SERIALS {
                        let name = format!("{spelled}{REST_SERIAL}{k}{}{len}", crate::engine::env::LEN_MARK);
                        let sym = self.intern_bound(&name, &meaning);
                        crate::invariant!(Some(syms.len()) == crate::engine::env::bounded_index(class, one, len, k));
                        syms.push(sym);
                    }
                }
            }
        }
        for one in [false, true] {
            for len in 1..=crate::engine::env::MAX_LEN {
                let base = syms[crate::engine::env::bounded_index(TextClass::DIGIT, one, len, 0).expect("bounded")];
                let lead = self.lead_name(base);
                crate::invariant!(Some(syms.len()) == crate::engine::env::lead_index(one, len));
                syms.push(lead);
            }
        }
        let syms: Rc<[Sym]> = syms.into();
        self.typed_syms = Some(syms.clone());
        syms
    }

    fn intern_bound(&mut self, name: &str, meaning: &Meaning) -> Sym {
        let sym = self.intern(name);
        if self.env.meaning(sym) != *meaning {
            self.env.constant(sym, Binding::builtin(meaning.clone()));
        }
        sym
    }

    fn typed_named(&mut self, name: &str) -> Sym {
        self.intern_bound(name, &Meaning::Unknown)
    }

    pub(crate) fn mint(&mut self) {
        if self.minted.get_mut().is_empty() {
            return;
        }
        let crate::engine::env::Minted { new, known } = std::mem::take(self.minted.get_mut());
        for name in new {
            let at = self.out.interner.len();
            let sym = self.minted_name(&name);
            crate::invariant!(sym.0 as usize == at, "minted name interned in order");
        }
        for sym in known {
            if self.env.peek(sym.0).is_none() {
                let name = self.name(sym).to_string();
                self.minted_name(&name);
            }
        }
    }

    fn minted_name(&mut self, name: &str) -> Sym {
        match crate::engine::scan::typed_range(name) {
            Some(num) => {
                self.digits_of(num, name.split_once('#').map_or("", |n| n.1), Span::default())[0].cs().expect("digits")
            }
            None => self.typed_named(name),
        }
    }

    /// The only constructor of unknown text.
    #[track_caller]
    pub fn unknown_text(&mut self, of: Unk<'_>, span: Span) -> Token {
        let (class, one, len, cs) = match of {
            Unk::Any | Unk::Code => {
                self.scratch.approximations += 1;
                self.approximated = true;
                (if matches!(of, Unk::Code) { TextClass::ANY } else { TextClass::WIDE }, false, None, Vec::new())
            }
            Unk::Class(class, one, len, cs) => (class, one, len, cs.to_vec()),
            Unk::Of(texts) => match self.cover(texts) {
                Some(shape) => shape,
                None => return self.untyped(span),
            },
        };
        let (class, one) = match class == TextClass::EMPTY && cs.is_empty() {
            true => (TextClass::DIGIT, false),
            false => (class, one),
        };
        if !cs.is_empty() {
            let names: std::collections::BTreeSet<String> = cs.iter().map(|sym| self.name(*sym).to_string()).collect();
            return Token::new(
                Tok::Cs(self.typed_named(&crate::engine::env::named_text(class, one, names.iter()))),
                span,
            );
        }
        let syms = self.typed_syms();
        // A name of its own, so a test on one teaches nothing about another from the same place.
        let pool: Vec<Sym> = match len.and_then(|len| crate::engine::env::bounded_index(class, one, len, 1)) {
            Some(i) => syms[i..i + REST_SERIALS].to_vec(),
            None if one && class == TextClass::DIGIT => return self.unknown_digits_token(span),
            None if one => return Token::new(Tok::Cs(syms[class.0 as usize * 2 + 1]), span),
            None => {
                let i = 2 * TextClass::COUNT
                    + REST_SERIALS * if class == TextClass::DIGIT { TextClass::COUNT } else { class.0 as usize };
                syms[i..i + REST_SERIALS].to_vec()
            }
        };
        self.mints += 1;
        let waiting = self.serials_waiting(&pool);
        let mut rest = pool[0];
        for _ in 0..REST_SERIALS {
            self.carried.rest_serial = (self.carried.rest_serial + 1) % REST_SERIALS as u32;
            rest = pool[self.carried.rest_serial as usize];
            if waiting & (1 << self.carried.rest_serial) == 0 {
                break;
            }
        }
        Token::new(Tok::Cs(rest), span)
    }

    /// Paid like a walk: the lists may hold many tokens.
    fn serials_waiting(&self, pool: &[Sym]) -> u64 {
        let (lo, hi) = pool.iter().fold((u32::MAX, 0), |(lo, hi), s| (lo.min(s.0), hi.max(s.0)));
        let mut waiting = 0u64;
        for frame in self.input.iter().rev() {
            let toks: &[Token] = match frame {
                Frame::Tokens { toks, pos, .. } => &toks[*pos..],
                Frame::Returned(t) => t,
                _ => break,
            };
            self.env.walked.add(toks.len());
            for t in toks {
                if let Tok::Cs(s) = t.tok
                    && (lo..=hi).contains(&s.0)
                    && let Some(i) = pool.iter().position(|&p| p == s)
                {
                    waiting |= 1 << i;
                }
            }
        }
        waiting
    }

    /// tex.web § 392: only the text before the first delimiter is free of it.
    /// The rest may hold the delimiter again.
    fn unread_rest(&mut self, t: Token, delimiter: &[Tok], span: Span) {
        let Some((class, _, len, cs)) = self.cover(&[&[t], &[]]) else {
            let rest = self.unknown_text(Unk::Of(&[&[t], &[]]), span);
            return self.unread(rest);
        };
        let len = len.map(|n| n.saturating_sub(delimiter.len() as u32));
        if len != Some(0) && (class != TextClass::EMPTY || !cs.is_empty()) {
            let rest = self.unknown_text(Unk::Class(class, false, len, &cs), span);
            if let Some(site) = self.scratch.arg_site {
                self.scratch.split_rests.entry((site, rest.tok)).or_default();
            }
            self.unread(rest);
        }
    }

    fn split_prefix(&mut self, t: Token, delimiter: &[Tok]) -> Token {
        let Some(texts) = self.one_of_members(t) else { return t };
        let cut =
            |x: &Rc<[Token]>| Self::find_delimiter(x, delimiter).map_or_else(|| x.clone(), |at| Rc::from(&x[..at]));
        self.one_of(texts.iter().map(cut).collect(), t.span)
    }

    pub(crate) fn printed(&mut self, t: Token, first: bool, span: Span) -> Token {
        let (class, one, len) = match self.typed_shape(t) {
            Some((class, one, cs)) if cs.is_empty() => (class, one, self.text_len(t)),
            Some((class, one, _)) => (class.union(TextClass::CS), one, None),
            None => (TextClass::ANY, false, None),
        };
        let class = match first && len != Some(1) {
            true => class.union(class.printed()),
            false => class.printed(),
        };
        let len = len.filter(|_| !class.meets(TextClass::CS));
        self.unknown_text(Unk::Class(class, one, len, &[]), span)
    }

    pub fn braced_unknown(&mut self) -> [Token; 3] {
        let brace = |c, cat| Token::new(Tok::Chr(c, cat), Span::default());
        [brace('{', Catcode::Begin), self.untyped(Span::default()), brace('}', Catcode::End)]
    }

    #[track_caller]
    fn untyped(&mut self, span: Span) -> Token {
        let at = std::panic::Location::caller();
        self.out.untyped += 1;
        self.mints += 1;
        if let Some(hot) = &mut self.out.hot {
            *hot.untyped.entry((at.file(), at.line())).or_insert(0) += 1;
        }
        self.scratch.approximations += 1;
        self.approximated = true;
        if !matches!(self.env.meaning(self.unknown), Meaning::Unknown) {
            self.env.set(self.unknown, crate::engine::env::Binding::builtin(Meaning::Unknown), true);
        }
        Token::new(Tok::Cs(self.unknown), span)
    }

    /// A one-of text that holds its own token adds nothing by it: that is the least fixpoint.
    fn cover(&self, texts: &[&[Token]]) -> Option<(TextClass, bool, Option<u32>, Vec<Sym>)> {
        let syms = self.typed_syms.clone().unwrap_or_default();
        let typed = crate::engine::env::typed!(self, syms);
        let (mut class, mut cs, mut len, mut one) = (TextClass::EMPTY, Vec::new(), Some(0u32), true);
        for text in texts {
            let (mut n, mut some) = (Some(0u32), false);
            for t in *text {
                let listed = typed.one_of_names(t).zip(typed.one_of_class(t));
                let (c, k, s) = match (t.tok, self.typed_shape(*t)) {
                    (_, Some((c, s, named))) => {
                        cs.extend(named);
                        let negative = t.cs().and_then(|sym| self.typed_digits_of(sym)).is_some_and(|n| n.lo < 0);
                        let c = if negative { c.union(TextClass::SIGN) } else { c };
                        (c, self.text_len(*t), s)
                    }
                    _ if let Some((names, (_, s))) = listed => {
                        cs.extend(names.iter().filter_map(|n| self.out.interner.lookup(n)));
                        (TextClass::EMPTY, None, s)
                    }
                    (Tok::Cs(sym), None) if !self.is_unknown_marker(sym) => {
                        cs.push(sym);
                        (TextClass::EMPTY, Some(1), true)
                    }
                    _ => match self.one_of_nested(*t) {
                        explore::Nested::Again => (TextClass::EMPTY, None, false),
                        explore::Nested::Deep => return None,
                        explore::Nested::Open(inner) => {
                            let members: Vec<&[Token]> = inner.texts.iter().map(|m| &m[..]).collect();
                            let (c, s, _, named) = self.cover(&members)?;
                            cs.extend(named);
                            // A join of loop passes would grow the length every pass.
                            (c, None, s)
                        }
                        explore::Nested::No if t.cs().is_some() => (TextClass::ANY, None, false),
                        explore::Nested::No => (TextClass::of(t.tok), Some(1), true),
                    },
                };
                some |= s;
                class = class.union(c);
                n = n.zip(k).map(|(n, k)| n.saturating_add(k));
                cs.sort_unstable();
                cs.dedup();
                if cs.len() > self.env.sets.text_names || class.meets(TextClass::CS) {
                    class = class.union(TextClass::CS);
                    cs.clear();
                }
            }
            len = len.zip(n).map(|(a, b)| a.max(b));
            one &= some;
        }
        Some((class, one, len.filter(|&n| n <= crate::engine::env::MAX_LEN), cs))
    }

    pub(crate) fn lead_digits(&mut self, one: bool, len: u32, span: Span) -> Token {
        let base = self.unknown_text(Unk::Class(TextClass::DIGIT, one, Some(len), &[]), span);
        match base.cs().filter(|&sym| self.name(sym).contains(crate::engine::env::LEN_MARK)) {
            Some(sym) => Token::new(Tok::Cs(self.lead_name(sym)), span),
            None => base,
        }
    }

    fn lead_name(&mut self, sym: Sym) -> Sym {
        let (head, len) = self.name(sym).rsplit_once(crate::engine::env::LEN_MARK).expect("a bounded name");
        let name = format!("{head}{LEAD_MARK}{}{len}", crate::engine::env::LEN_MARK);
        let lead = self.intern(&name);
        if self.env.slot(lead).is_none() {
            let meaning = self.env.meaning(sym);
            self.env.constant(lead, Binding::builtin(meaning));
        }
        lead
    }

    /// The number is made once per print, so the name is this print's own.
    pub(crate) fn fraction_of(&mut self, fraction: Token, whole: Sym, mag: crate::engine::value::Num) -> Token {
        let Some(sym) = fraction.cs() else { return fraction };
        let Some((head, len)) = self.name(sym).rsplit_once(crate::engine::env::LEN_MARK) else { return fraction };
        let whole = &self.name(whole)[crate::engine::scan::TYPED_DIGITS.len()..];
        let name = format!(
            "{head}{FRACTION_MARK}{}..{}{FRACTION_MARK}{whole}{}{len}",
            mag.lo,
            mag.hi,
            crate::engine::env::LEN_MARK
        );
        let of = self.intern(&name);
        if self.env.slot(of).is_none() {
            let meaning = self.env.meaning(sym);
            self.env.constant(of, Binding::builtin(meaning));
        }
        Token::new(Tok::Cs(of), fraction.span)
    }

    pub(crate) fn printed_fraction(&self, sym: Sym) -> Option<(Sym, crate::engine::value::Num)> {
        let (_, tail) = self.name(sym).split_once(FRACTION_MARK)?;
        let (mag, whole) = tail.rsplit_once(crate::engine::env::LEN_MARK)?.0.split_once(FRACTION_MARK)?;
        let (lo, hi) = mag.split_once("..")?;
        let whole = self.out.interner.lookup(&format!("{}{whole}", crate::engine::scan::TYPED_DIGITS))?;
        Some((whole, crate::engine::value::Num::range(lo.parse().ok()?, hi.parse().ok()?)))
    }

    fn is_lead(&self, t: Token) -> bool {
        t.cs().is_some_and(|sym| self.name(sym).contains(LEAD_MARK))
    }

    fn typed_base(&self, class: TextClass, one: bool, syms: &[Sym]) -> Sym {
        match (class == TextClass::DIGIT, one) {
            (true, true) => self.unknown_digits,
            (true, false) => self.unknown_more,
            _ => syms[class.0 as usize * 2 + usize::from(one)],
        }
    }

    pub(crate) fn text_len(&self, t: Token) -> Option<u32> {
        crate::engine::env::text_len(&self.out.interner, &t)
    }

    pub(crate) fn is_more_digits(&self, sym: Sym) -> bool {
        sym == self.unknown_more || self.out.interner.own(sym) && self.name(sym).starts_with(MORE_DIGITS)
    }

    pub(crate) fn typed_shape(&self, t: Token) -> Option<(TextClass, bool, Vec<Sym>)> {
        let sym = t.cs().filter(|&sym| self.out.interner.own(sym))?;
        if self.is_more_digits(sym) {
            return Some((TextClass::DIGIT, false, Vec::new()));
        }
        if sym == self.unknown_digits || self.name(sym).starts_with(crate::engine::scan::TYPED_DIGITS) {
            return Some((TextClass::DIGIT, true, Vec::new()));
        }
        let (class, one, cs) = crate::engine::env::Typed::parse_name(self.name(sym))?;
        let cs = cs.iter().filter_map(|name| self.out.interner.lookup(name)).collect();
        Some((class, one, cs))
    }

    pub(crate) fn typed_text_of(&self, t: Token) -> Option<(TextClass, bool)> {
        match self.typed_shape(t)? {
            (class, one, cs) if cs.is_empty() => Some((class, one)),
            _ => None,
        }
    }

    /// `t` spells `-?[0-9]*`, so `delimiter` may only begin at its end.
    fn digits_pass(&self, t: Token, delimiter: &[Tok]) -> bool {
        delimiter.len() > 1
            && !delimiter.iter().any(|d| matches!(d, Tok::Chr(c, _) if c.is_ascii_digit()))
            && t.cs().is_some_and(|sym| self.is_unknown_digits(sym))
    }

    fn typed_may_hold(&self, t: Token, prev: Option<Option<Token>>, delimiter: &[Tok]) -> bool {
        if !self.digits_pass(t, delimiter) && self.may_hold(t, &delimiter[..1.min(delimiter.len())]) != Some(false) {
            return true;
        }
        let continues = match prev {
            None => true,
            Some(None) => false,
            Some(Some(p)) => delimiter_prefix(delimiter).contains(&p.tok) || self.may_hold(p, delimiter).is_some(),
        };
        delimiter.len() > 1 && continues && self.may_hold(t, &delimiter[1..]) != Some(false)
    }

    pub(crate) fn may_hold(&self, t: Token, needle: &[Tok]) -> Option<bool> {
        let class = match t.tok {
            Tok::Chr(c, Catcode::Other) if crate::engine::tex::unknown_number_chars(c).is_some() => {
                return Some(needle.iter().any(|d| {
                    matches!(*d, Tok::Chr(e, Catcode::Other) if e == c || crate::engine::tex::may_equal_unknown_char(c as u32, e as u32))
                }));
            }
            Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c) => {
                classes::TokenClass::of_text(TextClass::of(t.tok), true, Vec::new())
            }
            Tok::Cs(_) if self.typed_shape(t).is_some() => self.token_class(t, false),
            _ => return None,
        };
        Some(class.may_brace() || needle.iter().any(|d| class.may_be(*d)))
    }

    fn may_begin(&self, t: Token, needle: &[Tok]) -> bool {
        let class = match t.tok {
            Tok::Cs(sym) if sym == self.unknown => return true,
            Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c) => match needle.len() {
                1 => classes::TokenClass::of_text(TextClass::of(t.tok), true, Vec::new()),
                _ => return false,
            },
            Tok::Cs(_) if self.typed_shape(t).is_some() || self.one_of_members(t).is_some() => {
                self.token_class(t, false)
            }
            _ => return false,
        };
        needle.iter().all(|d| class.may_be(*d))
    }

    pub(crate) fn typed_text_expands(&self, t: Token) -> bool {
        self.typed_shape(t).is_none_or(|(_, _, cs)| cs.iter().any(|sym| self.expandable(*sym)))
    }

    pub(crate) fn class_chars(class: TextClass) -> Vec<Tok> {
        if let Some(c) = class.one_char() {
            return vec![c];
        }
        let others = class.without(TextClass::LETTER);
        let letters = class.without(others);
        match (letters.one_char(), others.one_char()) {
            (Some(l), Some(o)) => vec![l, o],
            _ => Vec::new(),
        }
    }

    fn numbered_may_be(&mut self, name: Sym, meaning: &Meaning, shares: impl Fn(&str, &str) -> bool) {
        let families = &self.scratch.numbered.families;
        let met: Vec<Sym> = (families.iter().filter(|f| shares(&f.0, &f.1)))
            .flat_map(|f| f.2.iter().copied().filter(|&s| s != name))
            .collect();
        self.env.walked.add(families.len() + met.len());
        for sym in met {
            let Some(b) = self.env.slot(sym).filter(|b| !b.defs.is_empty()).cloned() else { continue };
            if !b.certain
                && matches!(b.meaning, Meaning::Unknown)
                && b.may.as_deref().is_some_and(|m| m.contains(meaning))
            {
                continue;
            }
            let global = b.global;
            self.may_also(sym, b, meaning, global);
        }
    }

    /// `false`, and nothing is touched, past `limits.text_names` names.
    fn may_reach(
        &mut self,
        prefix: &str,
        suffix: &str,
        class: TextClass,
        len: (usize, Option<usize>),
        meaning: &Meaning,
        global: bool,
    ) -> bool {
        let cats = [Catcode::Letter, Catcode::Other, Catcode::Space, Catcode::Begin, Catcode::Param];
        let spells = |n: &str| {
            let gap = &n[prefix.len()..n.len() - suffix.len()];
            let count = gap.chars().count();
            let holds = |c| cats.iter().any(|&k| class.holds(Tok::Chr(c, k)));
            count >= len.0 && len.1.is_none_or(|most| count <= most) && gap.chars().all(holds)
        };
        let bound = |m: &Self, s: Sym| m.env.slot(s).filter(|b| !matches!(b.meaning, Meaning::Undefined)).cloned();
        let limit = self.env.sets.text_names;
        let reached: Vec<(Sym, Binding)> = (self.bound_names(prefix, suffix))
            .filter(|&s| !self.out.interner.own(s) && spells(self.name(s)))
            .filter_map(|s| Some((s, bound(self, s)?)))
            .take(limit + 1)
            .collect();
        if reached.len() > limit {
            return false;
        }
        let syms = self.typed_syms();
        for (sym, b) in reached {
            self.may_also(sym, b, meaning, global);
            let Some(mut b) = self.env.slot(sym).cloned() else { continue };
            let typed = crate::engine::env::typed!(self, syms);
            if let Some(h) = b.may.as_deref().and_then(|ms| crate::engine::env::macros_hull(ms, &typed, limit)) {
                (b.meaning, b.may) = (h, None);
                self.env.set(sym, b, global);
            }
        }
        self.mint();
        true
    }

    pub(crate) fn may_also(&mut self, sym: Sym, mut b: Binding, meaning: &Meaning, global: bool) {
        let mut may: Vec<Meaning> = b.may.as_deref().map_or_else(|| vec![b.meaning.clone()], <[Meaning]>::to_vec);
        if !may.contains(meaning) {
            may.push(meaning.clone());
        }
        b.meaning = Meaning::Unknown;
        b.may = (may.len() <= self.env.sets.meanings && !may.contains(&Meaning::Unknown)).then(|| may.into());
        b.certain = false;
        self.env.set(sym, b, global);
    }

    pub(crate) fn names_of_one(&self, sym: Sym) -> Option<Vec<String>> {
        self.is_one_of_names(sym)
            .then(|| spelled_names(self.name(sym)).into_iter().flatten().map(str::to_string).collect())
    }

    pub(crate) fn is_one_of_names(&self, sym: Sym) -> bool {
        self.out.interner.own(sym) && self.out.interner.name(sym).starts_with(ONE_OF_NAMES)
    }

    pub(crate) fn is_unknown_name(&self, sym: Sym) -> bool {
        if !self.out.interner.own(sym) {
            return false;
        }
        let name = self.out.interner.name(sym);
        name.starts_with(UNKNOWN_NAME)
            && !(name.contains(NAME_NUMBER) && self.env.slot(sym).is_some_and(|b| !b.defs.is_empty()))
    }

    /// Candidates come from the index side with the shorter range, so the cost is that of the narrower family.
    pub(crate) fn bound_shaped(&self, prefix: &str, suffix: &str) -> Vec<Sym> {
        use std::ops::Bound::{Included, Unbounded};
        let names = self.out.interner.names();
        let mut index = self.name_index.borrow_mut();
        let ix = &mut *index;
        let known = ix.covered.alike(&names);
        let backward = |name: &str| name.bytes().rev().collect();
        for (i, name) in (known..ix.covered.len()).filter_map(|i| Some((i as u32, ix.covered.get(i)?))) {
            ix.forward.remove(&(name.into(), i));
            ix.backward.remove(&(backward(name), i));
        }
        for (i, name) in (known..names.len()).filter_map(|i| Some((i as u32, names.get(i)?))) {
            ix.forward.insert((name.into(), i));
            ix.backward.insert((backward(name), i));
        }
        if known < ix.covered.len().max(names.len()) {
            ix.covered.follow(&names, known);
        }
        let rev: Box<[u8]> = suffix.bytes().rev().collect();
        let mut ahead = (ix.forward.range((Included((Rc::<str>::from(prefix), 0)), Unbounded)))
            .take_while(|(n, _)| n.starts_with(prefix))
            .map(|e| e.1);
        let mut behind = (ix.backward.range((Included((rev.clone(), 0)), Unbounded)))
            .take_while(|(n, _)| n.starts_with(&rev))
            .map(|e| e.1);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let mut found = loop {
            match ahead.next() {
                Some(s) => a.push(s),
                None => break a,
            }
            match behind.next() {
                Some(s) => b.push(s),
                None => break b,
            }
        };
        found.retain(|&s| {
            let name = &names[s as usize];
            name.len() >= prefix.len() + suffix.len()
                && name.starts_with(prefix)
                && name.ends_with(suffix)
                && self.env.slot(Sym(s)).is_some()
        });
        // Paid by the names found, not the names read: an earlier run may have interned names this one does not bind.
        self.env.walked.add(found.len());
        found.sort_unstable();
        found.into_iter().map(Sym).collect()
    }

    pub(crate) fn bound_names<'s>(&'s self, prefix: &str, suffix: &str) -> Box<dyn Iterator<Item = Sym> + 's> {
        if prefix.is_empty() && suffix.is_empty() {
            let names = (0..self.out.interner.len() as u32).map(Sym);
            return Box::new(names.filter(|&s| self.env.slot(s).is_some()).inspect(|_| self.env.walked.add(1)));
        }
        Box::new(self.bound_shaped(prefix, suffix).into_iter())
    }

    pub(crate) fn unknown_name_token(
        &mut self,
        prefix: &str,
        suffix: &str,
        class: TextClass,
        number: Option<Sym>,
        span: Span,
    ) -> Token {
        let (gap, digits) = (gap_marker(class), TextClass::DIGIT.contains(class));
        let family = format!("{UNKNOWN_NAME}{prefix}{gap}{suffix}");
        let sym = match number {
            Some(n) => {
                // By name, not index: a resumed run numbers its names after the last run's.
                let id = self.name(n);
                let id = id.strip_prefix(crate::engine::scan::TYPED_DIGITS).unwrap_or(id).to_string();
                let sym = self.intern(&format!("{family}{NAME_NUMBER}{id}"));
                if let Some(b) = self.env.slot(sym).filter(|b| !b.defs.is_empty()) {
                    let Some(own) = b.may.as_deref().filter(|m| m.contains(&Meaning::Undefined)) else {
                        return Token::new(Tok::Cs(sym), span);
                    };
                    let mut b = b.clone();
                    let mut all: Vec<Meaning> = own.iter().filter(|m| **m != Meaning::Undefined).cloned().collect();
                    let num = self.typed_digits_of(n);
                    match self.spelled_meanings(prefix, suffix, class, num) {
                        Some(ms) => {
                            for m in std::iter::once(Meaning::Primitive(Primitive::Relax)).chain(ms) {
                                if !all.contains(&m) {
                                    all.push(m);
                                }
                            }
                            b.meaning = Meaning::Unknown;
                            b.may = Some(all.into());
                        }
                        None => (b.meaning, b.may) = (Meaning::Unknown, None),
                    }
                    self.env.set(sym, b, false);
                    return Token::new(Tok::Cs(sym), span);
                }
                sym
            }
            None => self.intern(&family),
        };
        // tex.web § 372.
        let num = number.and_then(|n| self.typed_digits_of(n));
        if !(prefix.is_empty() && suffix.is_empty()) {
            let gap = num.map_or(Between::from(digits), |n| Between::Number(n.lo, n.hi));
            self.wild.add(prefix.to_string(), suffix.to_string(), gap, None, self.env.sets.meanings);
        }
        let relax = Meaning::Primitive(Primitive::Relax);
        let binding = match self.spelled_meanings(prefix, suffix, class, num) {
            Some(ms) if ms.is_empty() => Binding::builtin(relax),
            Some(mut ms) if ms.len() < usize::from(self.limits.meaning_set) => {
                ms.insert(0, relax);
                let mut b = Binding::builtin(Meaning::Unknown);
                b.may = Some(ms.into());
                b
            }
            _ => Binding::builtin(Meaning::Unknown),
        };
        if self.env.slot(sym).is_none_or(|b| b.meaning != binding.meaning || b.may != binding.may) {
            self.env.set(sym, binding, false);
        }
        Token::new(Tok::Cs(sym), span)
    }

    fn spelled_meanings(
        &self,
        prefix: &str,
        suffix: &str,
        class: TextClass,
        num: Option<crate::engine::value::Num>,
    ) -> Option<Vec<Meaning>> {
        let mut all = self.wild.overlap_meanings(prefix, suffix, self.env.sets.meanings)?;
        for s in self.bound_names(prefix, suffix) {
            if all.len() >= usize::from(self.limits.meaning_set) {
                return None;
            }
            let name = self.out.interner.name(s);
            if !gap_fits(&name[prefix.len()..name.len() - suffix.len()], class, num) || self.is_unknown_name(s) {
                continue;
            }
            let slot = self.env.slot(s)?;
            let may = slot.may.as_deref().unwrap_or(std::slice::from_ref(&slot.meaning));
            for m in may {
                match m {
                    Meaning::Unknown => return None,
                    Meaning::Undefined | Meaning::Primitive(Primitive::Relax) => {}
                    m if !all.contains(m) => all.push(m.clone()),
                    _ => {}
                }
            }
        }
        Some(all)
    }

    pub(crate) fn may_be_defined(&self, sym: Sym) -> bool {
        !self.wild.is_empty() && self.wild.matches(self.out.interner.name(sym))
    }

    pub(crate) fn may_be_real(&self, sym: Sym) -> bool {
        !self.wild.is_empty() && self.wild.real(self.out.interner.name(sym))
    }
}

fn same_toks(text: &[Token], toks: &[Tok]) -> bool {
    text.iter().map(|t| t.tok).eq(toks.iter().copied())
}

fn delimiter_prefix(delimiter: &[Tok]) -> &[Tok] {
    &delimiter[..delimiter.len().saturating_sub(1)]
}

fn unknown_line(file: &mut Option<String>) {
    if let Some(file) = file {
        let line = format!("{}\n", crate::engine::tex::UNKNOWN_ANY);
        each_text(file, |text| {
            if !text.ends_with(&line) {
                text.push_str(&line);
            }
        });
    }
}

fn is_unknown_line(line: &str) -> bool {
    line.trim_end() == crate::engine::tex::UNKNOWN_ANY.to_string()
}

/// No line of a file contains `\n`, so this cannot be mistaken for one.
pub(crate) fn deferred_line(path: &Path) -> String {
    format!("\n{}", path.display())
}

fn deferred_file(at: &At) -> Option<&str> {
    (at.lo == 0 && at.hi == 0 && at.lines.len() == 1).then(|| at.lines[0].strip_prefix('\n')).flatten()
}

pub(crate) fn texts_of(file: &str) -> Vec<&str> {
    file.split(&text_or_line()).collect()
}

fn text_or_line() -> String {
    format!("{}\n", crate::engine::tex::TEXT_OR)
}

fn join_texts(texts: &[String]) -> String {
    texts.join(&text_or_line())
}

fn each_text(file: &mut String, mut f: impl FnMut(&mut String)) {
    if !file.contains(crate::engine::tex::TEXT_OR) {
        return f(file);
    }
    let mut texts: Vec<String> = texts_of(file).into_iter().map(str::to_string).collect();
    texts.iter_mut().for_each(&mut f);
    *file = join_texts(&texts);
}

fn line_changes(old: &str, new: &str) -> HashSet<String> {
    let (a, b): (HashSet<&str>, HashSet<&str>) = (old.lines().collect(), new.lines().collect());
    let added: HashSet<&str> = b.difference(&a).map(|l| line_key(l)).collect();
    a.difference(&b).map(|l| line_key(l)).filter(|k| added.contains(k)).map(str::to_string).collect()
}

fn data_lines<'a>(old: &str, new: &'a str) -> impl Iterator<Item = &'a str> {
    let had: HashSet<&str> = old.lines().collect();
    new.lines().filter(move |l| !l.trim().is_empty() && line_key(l) == *l && !had.contains(l))
}

/// Each new text goes into its nearest old one, so the file does not grow by a copy per run.
/// Only the last run's text must be held by the result.
fn widen_text(old: &str, new: &str, seen: impl Fn(&str) -> bool, ordered: impl Fn(&str) -> bool) -> String {
    let mut texts: Vec<String> = texts_of(old).into_iter().map(str::to_string).collect();
    let mut taken = vec![false; texts.len()];
    for t in texts_of(new) {
        match (0..texts.len()).max_by_key(|&i| nearness(&texts[i], t)) {
            Some(i) if texts[i] == t => taken[i] = true,
            Some(i) if taken[i] => texts[i] = join_written(&texts[i], t, true),
            Some(i) => {
                let x = &texts[i];
                texts[i] = match seen(t) || nearness(x, t).0 || ordered(t) {
                    true => join_written(x, t, seen(t)),
                    false => follow_written(x, t),
                };
                taken[i] = true;
            }
            None => {
                texts.push(t.to_string());
                taken.push(true);
            }
        }
    }
    join_texts(&texts)
}

fn line_order(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    text.lines().for_each(|l| line_key(l).hash(&mut hasher));
    hasher.finish()
}

fn follow_written(old: &str, new: &str) -> String {
    let mut left: HashMap<&str, std::collections::VecDeque<&str>> = HashMap::default();
    old.lines().for_each(|l| left.entry(line_key(l)).or_default().push_back(l));
    let mut out = String::with_capacity(new.len());
    for q in new.lines() {
        let waiting = left.get_mut(line_key(q));
        let joined = waiting.and_then(|w| {
            let near = |p: &&str| !p.contains(crate::engine::tex::LINE_OR) && !wide(&join_line(p, q, false));
            let at = w.iter().position(|p| *p == q).or_else(|| w.iter().position(|p| wide(p) || near(p)))?;
            w.remove(at).map(|p| pair_lines(p, q, false))
        });
        out.push_str(joined.as_deref().unwrap_or(q));
        out.push('\n');
    }
    out
}

fn nearness(a: &str, b: &str) -> (bool, usize) {
    let lines: HashSet<&str> = b.lines().collect();
    (a.lines().map(line_key).eq(b.lines().map(line_key)), a.lines().filter(|l| lines.contains(l)).count())
}

/// Texts whose lines pair one by one join line by line, so the file is not kept once per combination of values.
fn either_text(a: &str, b: &str, bound: usize) -> String {
    let mut texts: Vec<String> = Vec::new();
    for t in texts_of(a).into_iter().chain(texts_of(b)) {
        if texts.iter().any(|x| x == t) {
            continue;
        }
        if let Some(x) = texts.iter_mut().find(|x| nearness(x, t).0) {
            *x = join_written(x, t, true);
            continue;
        }
        texts.push(t.to_string());
        if texts.len() > bound.max(1) {
            let n = texts.len();
            let pairs = (0..n).flat_map(|i| (i + 1..n).map(move |j| (i, j)));
            if let Some((i, j)) = pairs.max_by_key(|&(i, j)| nearness(&texts[i], &texts[j])) {
                let x = texts.remove(j);
                texts[i] = join_written(&texts[i], &x, true);
            }
        }
    }
    join_texts(&texts)
}

/// A file only one path wrote may not exist (`MAY_OUTPUT`).
fn join_outputs(a: &Outputs, b: &Outputs, bound: usize) -> Outputs {
    if a == b {
        return a.clone();
    }
    let names: HashSet<&String> = a.keys().chain(b.keys()).collect();
    Rc::new(
        names
            .into_iter()
            .map(|n| match (a.get(n), b.get(n)) {
                (Some(x), Some(y)) => (n.clone(), x.as_ref().zip(y.as_ref()).map(|(x, y)| either_text(x, y, bound))),
                _ if n == ANY_OUTPUT || n == MOVED || n.starts_with(MAY_OUTPUT) => (n.clone(), None),
                _ => (format!("{MAY_OUTPUT}{n}"), None),
            })
            .collect(),
    )
}

/// Whether two lists differ at most in how sure the page of a `\write` is, so that one list stands for both.
fn same_writes(a: &rpds::Vector<Whatsit>, b: &rpds::Vector<Whatsit>) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| a.or_later(b).is_some())
}

fn join_pending(a: &Pending, b: &Pending, bound: usize) -> Pending {
    if a == b {
        return a.clone();
    }
    let none = [rpds::Vector::new()];
    let alts = |p: &Pending| if p.is_empty() { none.to_vec() } else { p.to_vec() };
    let mut all: Vec<rpds::Vector<Whatsit>> = Vec::new();
    for alt in alts(a).into_iter().chain(alts(b)) {
        if all.contains(&alt) {
            continue;
        }
        match all.iter().position(|known| same_writes(known, &alt)) {
            Some(i) => all[i] = all[i].iter().zip(alt.iter()).filter_map(|(a, b)| a.or_later(b)).collect(),
            None => all.push(alt),
        }
    }
    if all.len() > bound.max(1) {
        let mut held: Vec<Whatsit> = Vec::new();
        for w in all
            .iter()
            .flat_map(|alt| alt.iter().cloned())
            .flat_map(|w| if let Whatsit::Lost(h) = w { h } else { vec![w] })
        {
            if !matches!(w, Whatsit::Write { .. }) && !held.contains(&w) {
                held.push(w);
            }
        }
        all = vec![rpds::Vector::new().push_back(Whatsit::Lost(held))];
    }
    Rc::new(all)
}

/// An unknown line absorbs the one before it, so that joins settle.
fn join_written(a: &str, b: &str, digits: bool) -> String {
    if a == b {
        return a.to_string();
    }
    let (x, y): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let head = x.iter().zip(&y).take_while(|(p, q)| p == q).count();
    let tail = x[head..].iter().rev().zip(y[head..].iter().rev()).take_while(|(p, q)| p == q).count();
    let (mx, my) = (&x[head..x.len() - tail], &y[head..y.len() - tail]);
    let mut out: Vec<String> = x[..head].iter().map(|s| s.to_string()).collect();
    let push = |out: &mut Vec<String>, line: String| match (
        out.last().and_then(|l| unknown_line_class(l)),
        unknown_line_class(&line),
    ) {
        (Some(p), Some(q)) => *out.last_mut().expect("a last line") = written_char(p | q, false).to_string(),
        _ => out.push(line),
    };
    // Aligns on a longest common subsequence, so one moved line leaves the rest exact.
    let mut common = vec![vec![0u32; my.len() + 1]; mx.len() + 1];
    for i in (0..mx.len()).rev() {
        for j in (0..my.len()).rev() {
            common[i][j] = match line_key(mx[i]) == line_key(my[j]) {
                true => common[i + 1][j + 1] + 1,
                false => common[i + 1][j].max(common[i][j + 1]),
            };
        }
    }
    let stretch = |out: &mut Vec<String>, p: &[&str], q: &[&str]| {
        let alike =
            |p: &&str, q: &&str| line_key(p) == line_key(q) || wide(p) || wide(q) || !wide(&join_line(p, q, digits));
        if p.len() == q.len() && p.iter().zip(q).all(|(p, q)| alike(p, q)) {
            p.iter().zip(q).for_each(|(p, q)| push(out, pair_lines(p, q, digits)));
        } else if let Some(lines) = optional_lines(p, q) {
            lines.into_iter().for_each(|l| push(out, l));
        } else {
            let class = p.iter().chain(q).fold(crate::engine::tex::TextClass::SPACE.0, |c, l| {
                c | l.chars().map(char_class).fold(if l.is_empty() { 127 } else { 0 }, |c, d| c | d)
            });
            push(out, written_char(class, false).to_string());
        }
    };
    let (mut i, mut j, mut from) = (0, 0, (0, 0));
    while i < mx.len() && j < my.len() {
        if line_key(mx[i]) == line_key(my[j]) {
            stretch(&mut out, &mx[from.0..i], &my[from.1..j]);
            push(&mut out, pair_lines(mx[i], my[j], digits));
            (i, j) = (i + 1, j + 1);
            from = (i, j);
        } else if common[i + 1][j] >= common[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    stretch(&mut out, &mx[from.0..], &my[from.1..]);
    x[x.len() - tail..].iter().for_each(|l| push(&mut out, l.to_string()));
    out.into_iter().map(|l| l + "\n").collect()
}

thread_local! {
    static LINE_CHOICES: std::cell::Cell<usize> = const { std::cell::Cell::new(4) };
    /// For the build's last run two numbers apart become any number, not their hull: no later run can see them move.
    static LAST_JOIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn wide(line: &str) -> bool {
    use crate::engine::tex::TextClass as T;
    let named = T::LETTER.0 | T::CS.0;
    line.chars().any(|c| {
        c == crate::engine::tex::UNKNOWN_ANY
            || crate::engine::tex::written_class(c).is_some_and(|(class, _)| class.0 & named != 0)
    })
}

fn line_choices(line: &str) -> Vec<&str> {
    line.split(crate::engine::tex::LINE_OR).collect()
}

fn choice_of(alts: &[&str], digits: bool) -> Option<String> {
    let mut kept: Vec<String> = Vec::new();
    for &a in alts {
        if kept.iter().any(|k| k == a) {
            continue;
        }
        if unknown_line_class(a).is_some() || a.trim().is_empty() && !a.is_empty() {
            return None;
        }
        let near = (!a.is_empty()).then(|| kept.iter().position(|k| !k.is_empty() && line_key(k) == line_key(a)));
        match near.flatten().map(|i| (i, join_line(&kept[i], a, digits))) {
            Some((i, j)) if !(wide(&j) && !wide(&kept[i]) && !wide(a)) => kept[i] = j,
            _ => kept.push(a.to_string()),
        }
    }
    (kept.len() <= LINE_CHOICES.get()).then(|| kept.join(&crate::engine::tex::LINE_OR.to_string()))
}

fn same_names(p: &str, q: &str) -> bool {
    let names = |l: &str| {
        l.split('\\')
            .skip(1)
            .map(|c| c.chars().take_while(|ch| ch.is_alphabetic() || *ch == '@').collect::<String>())
            .collect::<Vec<_>>()
    };
    names(p) == names(q)
}

fn pair_lines(p: &str, q: &str, digits: bool) -> String {
    let or = crate::engine::tex::LINE_OR;
    if covers(p, q) {
        return p.to_string();
    }
    if covers(q, p) {
        return q.to_string();
    }
    let joined = (!p.contains(or) && !q.contains(or)).then(|| join_line(p, q, digits));
    // Unknown text over a group that only one line has would hide where arguments end, so such lines become a choice.
    let groups = |s: &str| s.matches(['{', '}']).count();
    if let Some(j) = &joined
        && (!wide(j) || wide(p) || wide(q) || same_names(p, q) && groups(j) >= groups(p).max(groups(q)))
    {
        return j.clone();
    }
    let alts: Vec<&str> = line_choices(p).into_iter().chain(line_choices(q)).collect();
    choice_of(&alts, digits).or(joined).unwrap_or_else(|| {
        let class = p.chars().chain(q.chars()).filter(|&c| c != or).fold(0, |c, ch| c | char_class(ch));
        written_char(class, false).to_string()
    })
}

/// Sound: either text is all of its own lines and none of the other's.
fn optional_lines(p: &[&str], q: &[&str]) -> Option<Vec<String>> {
    if p.len() + q.len() > LINE_CHOICES.get() {
        return None;
    }
    (p.iter().chain(q))
        .map(|l| {
            (!l.is_empty())
                .then(|| choice_of(&line_choices(l).into_iter().chain([""]).collect::<Vec<_>>(), false))
                .flatten()
        })
        .collect()
}

fn unknown_line_class(line: &str) -> Option<u8> {
    let mut chars = line.chars();
    let c = chars.next().filter(|_| chars.next().is_none())?;
    (c == crate::engine::tex::UNKNOWN_ANY || crate::engine::tex::written_class(c).is_some()).then(|| char_class(c))
}

fn written_char(class: u8, one: bool) -> char {
    match class & crate::engine::tex::TextClass::CS.0 {
        0 => crate::engine::tex::written_unknown(crate::engine::tex::TextClass(class), one),
        _ => crate::engine::tex::UNKNOWN_ANY,
    }
}

fn join_line(p: &str, q: &str, digits: bool) -> String {
    if p == q || covers(p, q) {
        return p.to_string();
    }
    if covers(q, p) {
        return q.to_string();
    }
    if let Some(joined) = join_numbers(p, q, digits) {
        return joined;
    }
    let (p, q) = (&*plain_numbers(p), &*plain_numbers(q));
    let (x, y): (Vec<char>, Vec<char>) = (p.chars().collect(), q.chars().collect());
    let letter = |c: &char| c.is_ascii_alphabetic() || *c == '@';
    let open = |c: &char| *c == crate::engine::tex::UNKNOWN_ANY || crate::engine::tex::written_class(*c).is_some();
    let mut head = x.iter().zip(&y).take_while(|(a, b)| a == b).count();
    let room = x.len().min(y.len()) - head;
    let mut tail = x.iter().rev().zip(y.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
    let word = x[..head].iter().rposition(|c| !letter(c)).map_or(0, |i| i + 1);
    if word > 0 && x[word - 1] == '\\' {
        head = word - 1;
    }
    head -= x[..head].iter().rev().take_while(|c| open(c)).count();
    tail -= x[x.len() - tail..].iter().take_while(|c| open(c)).count();
    let part = |head: usize, tail: usize| [&x[head..x.len() - tail], &y[head..y.len() - tail]];
    let balanced = |s: &[char]| {
        s.iter().try_fold(0i32, |d, &c| Some(d + i32::from(c == '{') - i32::from(c == '}')).filter(|d| *d >= 0))
            == Some(0)
    };
    if !part(head, tail).iter().all(|s| balanced(s)) {
        let braces = |s: &[char]| s.iter().filter(|c| matches!(c, '{' | '}')).copied().collect::<Vec<_>>();
        let escaped = |s: &[char]| s.windows(2).any(|w| w[0] == '\\' && matches!(w[1], '{' | '}'));
        if braces(&x) == braces(&y) && !escaped(&x) && !escaped(&y) {
            let mut out = String::new();
            let ends = braces(&x).into_iter().map(Some).chain([None]);
            for ((a, b), brace) in p.split(['{', '}']).zip(q.split(['{', '}'])).zip(ends) {
                out.push_str(&join_line(a, b, digits));
                out.extend(brace);
            }
            return out;
        }
        (head, tail) = (0, 0);
    }
    if part(head, tail).iter().any(|s| s.contains(&'\\')) {
        tail -= x[x.len() - tail..].iter().take_while(|c| letter(c)).count();
    }
    let parts = part(head, tail);
    let class = parts.iter().flat_map(|s| s.iter()).fold(0, |c, &ch| c | char_class(ch));
    let one = parts
        .iter()
        .all(|s| s.iter().any(|c| !open(c) || crate::engine::tex::written_class(*c).is_some_and(|(_, one)| one)));
    x[..head].iter().copied().chain([written_char(class, one)]).chain(x[x.len() - tail..].iter().copied()).collect()
}

#[derive(PartialEq)]
enum Part {
    Char(char),
    Number(i64, i64),
}

/// A digit run is a whole number only as `\number` prints it: no leading zero, and no digit, point, comma,
/// escape or radix sign beside it.
fn number_parts(line: &str, spans: bool) -> Option<Vec<Part>> {
    use crate::engine::tex::{UNKNOWN_DIGIT, UNKNOWN_NONZERO, WRITTEN_NUMBER, read_written_number};
    let chars: Vec<char> = line.chars().collect();
    let digit = |c: &char| c.is_ascii_digit() || crate::engine::tex::is_unknown_digit(*c);
    let digitlike = |c: Option<&char>| {
        c.is_some_and(|&c| {
            c.is_ascii_digit()
                || matches!(c, '.' | ',' | WRITTEN_NUMBER)
                || crate::engine::tex::is_unknown_char(c)
                || crate::engine::tex::written_class(c).is_some()
        })
    };
    let (mut parts, mut i) = (Vec::new(), 0);
    while i < chars.len() {
        let before = i.checked_sub(1).and_then(|b| chars.get(b));
        let bounded = |end: usize| {
            !digitlike(before) && !matches!(before, Some('\\' | '"' | '\'' | '`')) && !digitlike(chars.get(end))
        };
        if chars[i] == WRITTEN_NUMBER {
            let ((lo, hi), n) = read_written_number(&chars[i + 1..])?;
            bounded(i + 1 + n).then_some(())?;
            parts.push(Part::Number(lo, hi));
            i += 1 + n;
        } else if digit(&chars[i]) {
            let n = chars[i..].iter().take_while(|c| digit(c)).count();
            let run = &chars[i..i + n];
            let bound = |any: char, nonzero: char| -> Option<i64> {
                let text: String = run
                    .iter()
                    .map(|&c| {
                        if c == UNKNOWN_DIGIT {
                            any
                        } else if c == UNKNOWN_NONZERO {
                            nonzero
                        } else {
                            c
                        }
                    })
                    .collect();
                text.parse().ok().filter(|v| *v <= crate::engine::value::MAX_INT)
            };
            let whole = n == 1 || !matches!(run[0], '0' | UNKNOWN_DIGIT);
            match (bound('0', '1'), bound('9', '9')) {
                (Some(lo), Some(hi)) if whole && bounded(i + n) && (spans || lo == hi) => {
                    parts.push(Part::Number(lo, hi))
                }
                _ => parts.extend(run.iter().map(|&c| Part::Char(c))),
            }
            i += n;
        } else {
            parts.push(Part::Char(chars[i]));
            i += 1;
        }
    }
    Some(parts)
}

fn covers(p: &str, q: &str) -> bool {
    use crate::engine::tex::{LINE_OR, TextClass, UNKNOWN_ANY, written_class};
    let line = |p: &str, q: &str| {
        let (Some(x), Some(y)) = (number_parts(p, false), number_parts(q, true)) else { return false };
        let holder = |a: &Part| match a {
            Part::Char(UNKNOWN_ANY) => Some((TextClass::ANY.0, false)),
            &Part::Char(c) => {
                written_class(c).filter(|(class, _)| class.0 & TextClass::HEX.0 == 0).map(|(class, one)| (class.0, one))
            }
            Part::Number(..) => None,
        };
        let class_of = |b: &Part| match *b {
            Part::Char(c) => char_class(c),
            Part::Number(lo, _) => TextClass::DIGIT.0 | if lo < 0 { TextClass::SIGN.0 } else { 0 },
        };
        let held = |a: &Part, b: &Part| match (a, b) {
            (Part::Char(a), Part::Char(b)) => a == b,
            (&Part::Number(al, ah), &Part::Number(bl, bh)) => al <= bl && bh <= ah,
            _ => false,
        };
        let mut fits = vec![vec![false; y.len() + 1]; x.len() + 1];
        fits[x.len()][y.len()] = true;
        for i in (0..x.len()).rev() {
            for j in (0..=y.len()).rev() {
                fits[i][j] = match holder(&x[i]) {
                    Some((class, one)) => {
                        let (mut k, mut sure, mut fit) = (j, false, !one && fits[i + 1][j]);
                        while !fit && k < y.len() && class_of(&y[k]) & !class == 0 {
                            sure |= holder(&y[k]).is_none_or(|(_, one)| one);
                            k += 1;
                            fit = (sure || !one) && fits[i + 1][k];
                        }
                        fit
                    }
                    None => j < y.len() && held(&x[i], &y[j]) && fits[i + 1][j + 1],
                };
            }
        }
        fits[0][0]
    };
    let choices: Vec<&str> = p.split(LINE_OR).collect();
    q.split(LINE_OR).all(|b| choices.iter().any(|a| *a == b || !a.is_empty() && !b.is_empty() && line(a, b)))
}

/// Past `LINE_CHOICES` numbers the hull is any number, so that joins settle.
fn join_numbers(p: &str, q: &str, digits: bool) -> Option<String> {
    let (x, y) = (number_parts(p, true)?, number_parts(q, true)?);
    if x.len() != y.len() {
        return None;
    }
    let mut out = String::with_capacity(p.len());
    for (a, b) in x.iter().zip(&y) {
        match (a, b) {
            (Part::Char(a), Part::Char(b)) if a == b => out.push(*a),
            (&Part::Char(c), &Part::Number(lo, _)) | (&Part::Number(lo, _), &Part::Char(c))
                if c == crate::engine::tex::UNKNOWN_ANY
                    || crate::engine::tex::written_class(c).is_some_and(|(class, _)| {
                        class.0 & crate::engine::tex::TextClass::DIGIT.0 != 0
                            && (lo >= 0 || class.0 & crate::engine::tex::TextClass::SIGN.0 != 0)
                    }) =>
            {
                out.push(c)
            }
            (&Part::Number(al, ah), &Part::Number(bl, bh)) => {
                let (lo, hi) = match () {
                    _ if al <= bl && bh <= ah => (al, ah),
                    _ if bl <= al && ah <= bh => (bl, bh),
                    _ if al == ah && bl == bh && !LAST_JOIN.get()
                        || digits && al.min(bl).abs_diff(ah.max(bh)) < LINE_CHOICES.get() as u64 =>
                    {
                        (al.min(bl), ah.max(bh))
                    }
                    _ => (
                        if al.min(bl) >= 0 { 0 } else { -crate::engine::value::MAX_INT },
                        crate::engine::value::MAX_INT,
                    ),
                };
                out.push_str(&crate::engine::tex::written_number(lo, hi));
            }
            _ => return None,
        }
    }
    Some(out)
}

fn plain_numbers(line: &str) -> std::borrow::Cow<'_, str> {
    use crate::engine::tex::{TextClass as T, WRITTEN_NUMBER, read_written_number};
    if !line.contains(WRITTEN_NUMBER) {
        return line.into();
    }
    let chars: Vec<char> = line.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < chars.len() {
        match (chars[i] == WRITTEN_NUMBER).then(|| read_written_number(&chars[i + 1..])).flatten() {
            Some(((lo, _), n)) => {
                let class = if lo < 0 { T::DIGIT.0 | T::SIGN.0 } else { T::DIGIT.0 };
                out.push(crate::engine::tex::written_unknown(T(class), true));
                i += 1 + n;
            }
            None => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out.into()
}

fn char_class(c: char) -> u8 {
    use crate::engine::tex::{Catcode as C, TextClass as T};
    if let Some((class, _)) = crate::engine::tex::written_class(c) {
        return class.0;
    }
    if crate::engine::tex::is_unknown_digit(c) {
        return T::DIGIT.0;
    }
    if c == crate::engine::tex::WRITTEN_NUMBER {
        return T::DIGIT.0 | T::SIGN.0;
    }
    let cat = match c {
        '@' => return T::LETTER.0 | T::OTHER.0,
        ' ' => C::Space,
        '{' => C::Begin,
        '}' => C::End,
        '\\' | '%' | '#' | '&' | '$' | '^' | '_' | '~' => C::Active,
        _ if c.is_ascii_alphabetic() => C::Letter,
        _ if c.is_ascii_graphic() => C::Other,
        _ => C::Active,
    };
    T::of(crate::engine::tex::Tok::Chr(c, cat)).0 & !T::HEX.0
}

#[cfg(test)]
mod written {
    use super::{either_text, join_line, join_written, texts_of, widen_text};
    use crate::engine::tex::{LINE_OR, UNKNOWN_ANY};

    #[test]
    fn a_line_one_text_lacks_is_that_line_or_none() {
        let joined = join_written("\\a{1}\n\\b{2}\n\\c{3}\n", "\\a{1}\n\\c{3}\n", true);
        assert_eq!(joined, format!("\\a{{1}}\n\\b{{2}}{LINE_OR}\n\\c{{3}}\n"));
        assert!(!joined.contains(UNKNOWN_ANY), "{joined:?}");
    }

    #[test]
    fn lines_apart_in_their_control_sequences_are_a_choice_of_both() {
        let joined = join_written("\\note{p}{\\cite{x}}\n", "\\note{p}{\\textsc{y}}\n", true);
        assert_eq!(joined, format!("\\note{{p}}{{\\cite{{x}}}}{LINE_OR}\\note{{p}}{{\\textsc{{y}}}}\n"));
        let digits = join_written("\\note{p}{1}\n", "\\note{p}{2}\n", true);
        assert!(!digits.contains(LINE_OR), "{digits:?}");
    }

    #[test]
    fn lines_apart_in_a_group_are_a_choice_of_both() {
        let (p, q) = ("\\BKM@entry{id=1,srcline={83}}{5C}\n", "\\BKM@entry{id=1,srcline={83},srcfile={2E2F}}{5C}\n");
        let joined = join_written(p, q, true);
        assert!(joined.contains(LINE_OR) && !joined.contains(UNKNOWN_ANY), "{joined:?}");
    }

    #[test]
    fn a_choice_past_the_bound_is_an_unknown_line() {
        let mut joined = "\\note{p}{\\a}\n".to_string();
        for cs in ["b", "c", "d", "e"] {
            joined = join_written(&joined, &format!("\\note{{p}}{{\\{cs}}}\n"), true);
        }
        assert!(!joined.contains(LINE_OR) && joined.contains(UNKNOWN_ANY), "{joined:?}");
    }

    #[test]
    fn pages_two_paths_wrote_join_to_their_interval() {
        use crate::engine::tex::{UNKNOWN_DIGIT as D, UNKNOWN_NONZERO as N, written_number};
        let line = |page: &str| format!("\\newlabel{{x}}{{{{}}{{{page}}}{{}}{{}}{{}}}}");
        assert_eq!(join_line(&line("1"), &line("2"), true), line(&written_number(1, 2)));
        assert_eq!(join_line(&line("9"), &line("10"), true), line(&written_number(9, 10)));
        assert_eq!(join_line(&line(&format!("{N}0")), &line("15"), true), line(&written_number(10, 90)));
        assert_eq!(join_line(&line(&format!("{N}{D}")), &line("30"), true), line(&written_number(10, 99)));
        assert!(!join_line(&line(&format!("{D}5")), &line("15"), true).contains(crate::engine::tex::WRITTEN_NUMBER));
    }

    #[test]
    fn numbers_a_run_wrote_apart_join_to_an_interval_that_settles() {
        use crate::engine::tex::written_number;
        use crate::engine::value::MAX_INT;
        let line = |n: &str| format!("\\gdef\\pg{{{n}}}");
        let both = join_line(&line("40"), &line("41"), false);
        assert_eq!(both, line(&written_number(40, 41)));
        assert_eq!(join_line(&both, &line("41"), false), both);
        assert_eq!(join_line(&line("40"), &both, false), both);
        assert_eq!(join_line(&both, &line("42"), true), line(&written_number(40, 42)));
        assert_eq!(join_line(&both, &line("42"), false), line(&written_number(0, MAX_INT)));
        assert_eq!(join_line(&both, &line("90"), true), line(&written_number(0, MAX_INT)));
        for (a, b) in [("05", "06"), ("1.5", "1.7"), ("\\1", "\\2")] {
            let joined = join_line(&line(a), &line(b), true);
            assert!(!joined.contains(crate::engine::tex::WRITTEN_NUMBER), "{joined:?}");
        }
    }

    #[test]
    fn a_rerun_of_two_texts_keeps_both() {
        use crate::engine::tex::{LINE_OR, TEXT_OR};
        let text = |n: usize| format!("\\a{{1}}\n{}\\end\n", "\\addvspace {10\\p@ }\n".repeat(n));
        let both = format!("{}{TEXT_OR}\n{}", text(7), text(6));
        let widened = widen_text(&text(7), &both, |_| false, |_| false);
        assert!(widened.contains(LINE_OR), "{widened:?}");
        assert_eq!(widen_text(&widened, &both, |_| false, |_| false), widened);
    }

    #[test]
    fn a_line_the_file_holds_leaves_it_as_it_is() {
        use crate::engine::tex::{TextClass, written_number, written_unknown};
        let digits = written_unknown(TextClass::DIGIT, true);
        let held = format!("\\contentsline{{chapter}}{{G}}{{{}}}{{chapter*.{digits}}}%", written_number(9, 10));
        let run = "\\contentsline{chapter}{G}{10}{chapter*.40}%";
        assert_eq!(join_line(&held, run, false), held);
        assert_eq!(join_line(run, &held, false), held);
        assert!(!super::covers(&held, "\\contentsline{chapter}{G}{11}{chapter*.40}%"));
        assert!(!super::covers(&held, "\\contentsline{chapter}{G}{10}{chapter*.x}%"));
        let n = crate::engine::tex::UNKNOWN_NONZERO;
        assert!(!super::covers(&format!("p{{{n}0}}"), "p{15}"));
        assert!(!super::covers(&held, "\\contentsline{chapter}{G}{10}{chapter*.}%"));
    }

    #[test]
    fn a_rerun_keeps_an_interval_while_the_runs_cycle() {
        use crate::engine::tex::written_number;
        use crate::engine::value::MAX_INT;
        let line = |page: &str| format!("\\newlabel{{x}}{{{{}}{{{page}}}{{}}{{}}{{}}}}\n");
        let earlier = [line("1"), line("2")];
        let seen = |t: &str| earlier.iter().any(|e| e == t);
        let cycled = widen_text(&line("2"), &line("1"), seen, |_| true);
        assert_eq!(cycled, line(&written_number(1, 2)));
        assert_eq!(widen_text(&cycled, &line("3"), seen, |_| true), line(&written_number(0, MAX_INT)));
    }

    #[test]
    fn a_rerun_in_a_new_order_keeps_its_own_lines_and_joins_the_numbers() {
        let old = "\\newlabel{x}{{1}{5}}\n\\cite{0}{a}\n\\entry{id=1}\n\\cite{0}{b}\n\\gone{1}\n";
        let new = "\\cite{0}{a}\n\\newlabel{x}{{1}{6}}\n\\cite{0}{c}\n\\entry{id=1}\n";
        let widened = widen_text(old, new, |_| false, |_| false);
        let lines: Vec<&str> = widened.lines().collect();
        assert!(!widened.contains(LINE_OR) && !widened.contains(UNKNOWN_ANY), "{widened:?}");
        assert_eq!((lines.len(), lines[0], lines[2], lines[3]), (4, "\\cite{0}{a}", "\\cite{0}{c}", "\\entry{id=1}"));
        let page = crate::engine::tex::written_number(5, 6);
        assert_eq!(lines[1], format!("\\newlabel{{x}}{{{{1}}{{{page}}}}}"), "{widened:?}");
        assert_eq!(widen_text(&widened, new, |_| false, |_| false), widened);
    }

    #[test]
    fn a_rerun_in_an_order_seen_before_joins() {
        let (old, new) = ("\\a{1}\n\\b{2}\n", "\\b{2}\n\\a{1}\n");
        let widened = widen_text(old, new, |_| false, |_| true);
        assert_eq!(widened, join_written(old, new, false));
        assert!(widened.contains(LINE_OR), "{widened:?}");
    }

    #[test]
    fn lines_that_name_what_they_set_pair_by_that_name() {
        let line = |name: &str, width: &str| format!("\\global\\@namedef{{scr@dte@{name}@w}}{{{width}pt}}\n");
        let old = format!("{}{}", line("figure", "14.6"), line("table", "14.4"));
        let new = format!("{}{}", line("table", "14.4"), line("figure", "15.2"));
        for joined in [join_written(&old, &new, false), widen_text(&old, &new, |_| false, |_| false)] {
            for l in joined.lines().flat_map(|l| l.split(LINE_OR)).filter(|l| !l.is_empty()) {
                assert!(l.contains("{scr@dte@figure@w}") || l.contains("{scr@dte@table@w}"), "{joined:?}");
            }
        }
        assert_eq!(super::line_key("\\gdef \\@abspage@last{10}"), "\\gdef \\@abspage@last");
    }

    #[test]
    fn unknown_digits_in_one_place_keep_the_other_numbers() {
        use crate::engine::tex::{TextClass, written_number, written_unknown};
        let (page, any) = (written_number(1, 2), written_unknown(TextClass::WIDE, true));
        let old = format!("\\numberline {{\\f {{{page}}}{{2}}}}{{{page}}}{{figure.5}}%");
        let new = format!("\\numberline {{\\f {{{page}}}{{{any}}}}}{{1}}{{figure.5}}%");
        assert_eq!(
            join_line(&old, &new, false),
            format!("\\numberline {{\\f {{{page}}}{{{any}}}}}{{{page}}}{{figure.5}}%")
        );
    }

    #[test]
    fn a_line_two_paths_wrote_apart_in_two_places_keeps_its_braces() {
        let joined = join_line(
            "\\newlabel{n.5}{{2}{\\numexpr +\\z@ \\relax }}",
            "\\newlabel{n.5}{{3}{\\numexpr +\\@ne \\relax }}",
            true,
        );
        assert!(joined.starts_with("\\newlabel{n.5}{{") && joined.ends_with(" \\relax }}"), "{joined:?}");
        assert!(joined.contains("{\\numexpr +"), "{joined:?}");
    }

    #[test]
    fn texts_that_pair_line_by_line_are_one_text() {
        let text = |page: u8| format!("\\newlabel{{x}}{{{{1}}}}\n\\gdef \\@abspage@last{{{page}}}\n");
        let either = (1..=9).map(text).fold(String::new(), |all, t| match all.is_empty() {
            true => t,
            false => either_text(&all, &t, 8),
        });
        assert_eq!(texts_of(&either).len(), 1, "{either:?}");
        assert!(either.starts_with("\\newlabel{x}{{1}}\n"), "{either:?}");
    }

    #[test]
    fn past_the_bound_only_the_nearest_texts_join() {
        let l = |k: &str, v: u8| format!("\\newlabel{{{k}}}{{{{{v}}}}}\n");
        let texts = [l("x", 1) + &l("y", 1), l("x", 2) + &l("y", 1), l("x", 1) + &l("y", 1) + &l("z", 1)];
        let either =
            texts.iter().fold(String::new(), |all, t| if all.is_empty() { t.clone() } else { either_text(&all, t, 2) });
        let kept = texts_of(&either);
        assert_eq!(kept.len(), 2, "{either:?}");
        assert!(kept.iter().all(|t| !t.contains(UNKNOWN_ANY)), "{either:?}");
    }
}

#[cfg(test)]
mod shape {
    use super::{Machine, REST_SERIAL, Rc, bare_config};
    use crate::engine::tex::{Tok, Token};

    /// A shape must depend only on the input pending, never on what the memo of list hashes saw before.
    #[test]
    fn a_shape_does_not_depend_on_what_the_memo_saw() {
        let cfg = bare_config();
        let shape = |seen_exact: bool| {
            let mut m = Machine::new(&cfg, std::path::PathBuf::new());
            let rest = Token { tok: Tok::Cs(m.intern(&format!("\u{2}text{REST_SERIAL}7"))), span: Default::default() };
            m.push_tokens(Rc::from(vec![rest, rest]));
            if seen_exact {
                m.call_shape_hash(&[vec![rest]], 0);
            }
            m.approximated = true;
            m.call_shape_hash(&[vec![rest]], 0)
        };
        assert_eq!(shape(true), shape(false));
    }

    #[test]
    fn a_typed_name_of_an_earlier_run_is_bound_again() {
        use crate::engine::env::named_text;
        use crate::engine::tex::{Meaning, TextClass};
        let cfg = bare_config();
        let names = std::collections::BTreeSet::from(["a".to_string(), "b".to_string()]);
        let meaning = |interned: bool| {
            let mut m = Machine::new(&cfg, std::path::PathBuf::new());
            let syms = m.typed_syms();
            if interned {
                m.intern(&named_text(TextClass::EMPTY, true, names.iter()));
            }
            let sym = crate::engine::env::typed!(m, syms).named(true, &names);
            m.mint();
            m.env.meaning(sym)
        };
        assert_eq!(meaning(false), Meaning::Unknown);
        assert_eq!(meaning(true), Meaning::Unknown);
    }
}

#[cfg(test)]
mod refresh_tests {
    use super::Refresh;
    use crate::engine::mode::Looked;

    #[test]
    fn a_start_state_holds_the_live_value_after_every_save() {
        const STEPS: u64 = 10_000;
        let mut live = Looked::new(0u64);
        let mut starts = [live.clone(), live.clone()];
        let mut old = live.clone();
        let (mut seed, mut skipped) = (1u64, 0);
        for step in 1..=STEPS {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let which = (seed >> 40) as usize % starts.len();
            match (seed >> 33) % 8 {
                0 => *live = step,
                1 => _ = *live,
                2 => old = live.clone(),
                3 => live.adopt(&old),
                4 => live.adopt(&starts[which]),
                _ => {
                    skipped += u32::from(starts[which].looks() == live.looks());
                    starts[which].refresh(&live);
                    assert_eq!(starts[which].peek(), live.peek(), "step {step}");
                }
            }
            let shared = live.shared();
            assert_eq!((*shared, live.shares(&shared)), (*live.peek(), true), "step {step}");
            assert!(std::rc::Rc::ptr_eq(&shared, &live.shared()));
            assert_eq!(*starts[which].shared(), *starts[which].peek());
        }
        assert!(skipped > 0, "the walk saved twice with no look between");
    }
}

#[cfg(test)]
mod kept_tests {
    use super::{Frame, Input, Kept, bare_config, next_save};
    use crate::engine::tex::{Catcode, Span, Tok, Token};
    use std::rc::Rc;

    fn walk(seed: u64) -> u64 {
        seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407)
    }

    #[test]
    fn a_kept_field_is_copied_unless_unwritten_since_this_save() {
        let mut live: Kept<Vec<u64>> = Kept::default();
        let mut starts = [(Vec::new(), 0u64), (Vec::new(), 0u64)];
        let (mut seed, mut skipped) = (1u64, 0);
        for step in 1..=10_000u64 {
            seed = walk(seed);
            let which = (seed >> 40) as usize % starts.len();
            match (seed >> 33) % 8 {
                0 => live.push(step),
                1 => _ = live.pop(),
                2 => _ = live.len(),
                3 => live = live.clone(),
                4 => {
                    let (value, _) = std::mem::take(&mut starts[which]);
                    *live = value;
                }
                _ => {
                    let (mine, was) = &mut starts[which];
                    let now = next_save();
                    match live.save((*was, now)) {
                        true => mine.clone_from(&live),
                        false => skipped += 1,
                    }
                    *was = now;
                    assert_eq!(*mine, *live, "step {step}");
                }
            }
        }
        assert!(skipped > 0, "the walk saved twice with no write between");
    }

    #[test]
    fn every_open_command_rebuilds_the_input_it_began_with() {
        let text: Rc<[Token]> =
            (0..8).map(|i| Token::new(Tok::Chr(char::from(b'a' + i), Catcode::Letter), Span::default())).collect();
        let frame =
            |pos| Frame::Tokens { toks: text.clone(), pos, expanding: None, held: 0, upper: false, at: (0, 0, 0) };
        let show = |input: &Input| format!("{:?}", input.iter().collect::<Vec<_>>());
        let bump = |f: &mut Frame| {
            if let Frame::Tokens { pos, .. } = f {
                *pos = (*pos + 1) % 8;
            }
        };
        let mut live: Input = [frame(0)].into_iter().collect();
        let mut begun: Vec<(usize, String)> = Vec::new();
        let (mut seed, mut deepest) = (7u64, 0);
        for step in 1..=20_000u64 {
            seed = walk(seed);
            let at = (seed >> 20) as usize % 8;
            match (seed >> 33) % 11 {
                0 | 1 => live.push(frame(at)),
                2 => _ = live.pop(),
                3 => live.last_mut().into_iter().for_each(bump),
                4 => live.get_mut(at % live.len().max(1)).into_iter().for_each(bump),
                5 if !live.is_empty() => {
                    let i = at % live.len();
                    bump(&mut live[i]);
                }
                6 => live.iter_mut().filter(|_| at < 2).for_each(bump),
                7 => live.replace((0..at % 4).map(frame).collect()),
                8 if begun.len() < 4 => begun.push((live.begin(), show(&live))),
                9 if !begun.is_empty() => {
                    let (epoch, _) = begun.pop().expect("open");
                    live.end_to(epoch - 1);
                }
                _ => {}
            }
            deepest = deepest.max(begun.len());
            for (epoch, was) in &begun {
                assert_eq!(show(&live.at(*epoch)), *was, "step {step}, epoch {epoch}");
            }
        }
        assert!(deepest >= 3, "the walk nested commands");
    }

    #[test]
    fn the_trail_of_every_command_rebuilds_its_start_on_a_document_with_choices() {
        let cfg = bare_config();
        let source = r"\count1=\pdfuniformdeviate 1000 \count2=\pdfuniformdeviate 3
\def\a#1{\ifnum\count1>#1 x\else yy\fi}\def\b{\a{100}\a{700}}
\ifnum\count2>1 \def\c{\b\b}\else\def\c{\b}\fi
\c \edef\d{\ifnum\count1<5 p\else q\fi}\d
\setbox0\hbox{\c\d}\ifdim\wd0>1pt a\else b\fi
";
        let (mut m, _) = super::Machine::begin(source, None, &cfg);
        m.input.2.check = true;
        m.run_guarded();
        assert!(m.out.forks > 0, "the document makes choices");
    }
}

#[cfg(test)]
mod outputs_tests {
    /// States are compared as written out, so no table in them may print by how it grew.
    #[test]
    fn written_files_print_alike_however_the_table_grew() {
        let file = |i: u32| (format!("p{i}.aux"), Some(format!("\\relax {i}\n")));
        let mut live = super::Outputs::default();
        for i in 0..40 {
            let (name, text) = file(i);
            std::rc::Rc::make_mut(&mut live).insert(name, text);
        }
        let bytes = postcard::to_allocvec(&*live).unwrap();
        let read: super::Outputs = std::rc::Rc::new(postcard::from_bytes(&bytes).unwrap());
        assert_eq!(live, read);
        assert_eq!(format!("{live:?}"), format!("{read:?}"));
        let names: Vec<&String> = live.keys().collect();
        assert!(names.is_sorted(), "{names:?}");
    }
}

#[cfg(test)]
mod kp_tests {
    use super::{Machine, bare_config};
    use crate::engine::linebreak::Kp;

    #[test]
    fn a_pushed_list_is_named_by_its_items_alone() {
        let cfg = bare_config();
        let mut m = Machine::new(&cfg, std::path::PathBuf::new());
        let text = |m: &mut Machine, items: &[i64]| {
            let mut list = Some(0);
            let ids: Vec<u32> = items
                .iter()
                .map(|&p| {
                    m.kp_push(&mut list, Kp::Penalty(p));
                    list.expect("recorded")
                })
                .collect();
            ids
        };
        let first = text(&mut m, &[1, 2, 3, 4]);
        let other = text(&mut m, &[1, 2, 9, 4]);
        assert_eq!(other[..2], first[..2]);
        assert_ne!(other[2], first[2]);
        assert_eq!(text(&mut m, &[1, 2, 3, 4]), first);
        let mut copy = Machine::new(&cfg, std::path::PathBuf::new());
        copy.kp = m.kp.clone();
        let apart = text(&mut copy, &[1, 2, 7]);
        assert_eq!(text(&mut m, &[1, 2, 9, 4]), other);
        assert_eq!(text(&mut copy, &[1, 2, 3, 4]), first);
        assert_eq!(text(&mut copy, &[1, 2, 7]), apart);
        assert_eq!(m.kp_list(first[3]), [1, 2, 3, 4].map(Kp::Penalty));
    }
}

#[cfg(test)]
mod cover_tests {
    use super::{Binding, Machine, Meaning, Rc, bare_config};
    use crate::engine::tex::{Catcode, Tok, Token};

    #[test]
    fn the_cover_of_a_one_of_holding_itself_ends() {
        let cfg = bare_config();
        let mut m = Machine::new(&cfg, std::path::PathBuf::new());
        let chr = |c| Token::new(Tok::Chr(c, Catcode::Letter), Default::default());
        let one = m.one_of(vec![Rc::from([chr('a')]), Rc::from([chr('b')])], Default::default());
        let sym = one.cs().expect("a one-of token is a name");
        let mut binding = Binding::builtin(Meaning::Unknown);
        let texts: [Rc<[Token]>; 2] = [Rc::from([one, chr('a')]), Rc::from([chr('b')])];
        binding.may = Some(texts.into_iter().map(super::explore::text_meaning).collect::<Vec<_>>().into());
        m.env.constant(sym, binding);
        let (class, _, len, _) = m.cover(&[&[one]]).expect("a cover");
        assert!(class.meets(crate::engine::tex::TextClass::of(Tok::Chr('a', Catcode::Letter))));
        assert_eq!(len, None, "a text holding itself has no length bound");
        let mut nested = one;
        for c in 0..usize::from(m.limits.meaning_set) + 4 {
            let other = char::from(b'c' + (c % 20) as u8);
            nested = m.one_of(vec![Rc::from([nested, chr(other)]), Rc::from([chr(other)])], Default::default());
        }
        assert!(m.cover(&[&[nested]]).is_none());
    }

    #[test]
    fn a_joined_macro_that_calls_itself_expands_to_an_end() {
        let run = || {
            let mut cfg = bare_config();
            (cfg.limits.meaning_splits, cfg.limits.choices) = (0, 0);
            let mut m = Machine::new(&cfg, std::path::PathBuf::new());
            let chr = |c, cat| Token::new(Tok::Chr(c, cat), Default::default());
            let [a, b, r, edef] = ["a", "b", "r", "edef"].map(|n| Token::new(Tok::Cs(m.intern(n)), Default::default()));
            let mut binding = Binding::builtin(Meaning::Unknown);
            let letter = |c| chr(c, Catcode::Letter);
            let texts: [Rc<[Token]>; 2] = [Rc::from([letter('x')]), Rc::from([r, letter('y'), r])];
            binding.may = Some(texts.into_iter().map(super::explore::text_meaning).collect::<Vec<_>>().into());
            m.env.set(a.cs().expect("a name"), binding, true);
            m.env.set(r.cs().expect("a name"), Binding::builtin(super::explore::text_meaning(Rc::from([a]))), true);
            m.push_tokens(Rc::from([edef, b, chr('{', Catcode::Begin), a, chr('}', Catcode::End)]));
            while m.command() {}
            // Retrying every text at every level took 102000 steps.
            assert!(m.out.steps < 100, "{} steps", m.out.steps);
            let Meaning::Macro(def) = m.env.meaning(b.cs().expect("a name")) else { panic!("\\b is defined") };
            let (class, ..) = m.cover(&[&def.replacement_text.rc()]).expect("a cover");
            for c in ['x', 'y'] {
                assert!(
                    class.meets(crate::engine::tex::TextClass::of(Tok::Chr(c, Catcode::Letter))),
                    "{c} is possible"
                );
            }
        };
        std::thread::Builder::new().stack_size(2 << 20).spawn(run).expect("a thread").join().expect("no panic");
    }

    #[test]
    fn tokens_read_outside_a_run_stop_at_the_stacks_backstop() {
        let run = || {
            let cfg = bare_config();
            let mut m = Machine::new(&cfg, std::path::PathBuf::new());
            let chr = |c, cat| Token::new(Tok::Chr(c, cat), Default::default());
            let cs = |m: &mut Machine, n: &str| Token::new(Tok::Cs(m.intern(n)), Default::default());
            let (def, number, a) = (cs(&mut m, "def"), cs(&mut m, "number"), cs(&mut m, "a"));
            m.push_tokens(Rc::from([def, a, chr('{', Catcode::Begin), number, a, chr('}', Catcode::End)]));
            while m.command() {}
            m.run_tokens(Rc::from([a]));
        };
        std::thread::Builder::new().stack_size(2 << 20).spawn(run).expect("a thread").join().expect("no panic");
    }

    #[test]
    fn every_primitive_ends_on_a_text_that_holds_itself() {
        let run = || {
            let cfg = bare_config();
            let mut base = Machine::new(&cfg, std::path::PathBuf::new());
            let chr = |c, cat| Token::new(Tok::Chr(c, cat), Default::default());
            let star = base.repeat_token(&[chr('a', Catcode::Letter)], Default::default());
            let either = base.one_of(
                vec![Rc::from([star, chr('1', Catcode::Other)]), Rc::from([chr('2', Catcode::Other), star])],
                Default::default(),
            );
            let mut deep = either;
            for c in 0..usize::from(base.limits.meaning_set) * 4 {
                let digit = chr(char::from(b'0' + (c % 10) as u8), Catcode::Other);
                deep = base.one_of(vec![Rc::from([deep, digit]), Rc::from([digit])], Default::default());
            }
            let (open, close, dot) = (chr('{', Catcode::Begin), chr('}', Catcode::End), chr('.', Catcode::Other));
            let name = |m: &mut Machine, n: &str| Token::new(Tok::Cs(m.intern(n)), Default::default());
            let reader = name(&mut base, "reader");
            let (relax, def, edef, x) =
                (name(&mut base, "relax"), name(&mut base, "def"), name(&mut base, "edef"), name(&mut base, "x"));
            let (hash, one, two) = (chr('#', Catcode::Param), chr('1', Catcode::Other), chr('2', Catcode::Other));
            let text = [def, reader, hash, one, dot, hash, two, relax, open, hash, two, hash, one, close];
            base.push_tokens(Rc::from(text));
            while base.command() {}
            assert!(matches!(base.env.meaning(reader.cs().expect("a name")), Meaning::Macro(_)));
            let mut names: Vec<&String> =
                crate::engine::builtins::primitive_names(base.out.plugins.engine).keys().collect();
            names.sort();
            for prim in names {
                for o in [star, either, deep] {
                    let cs = name(&mut base, prim);
                    let layouts: [&[Token]; 4] = [
                        &[cs, o, o, open, o, close, o, relax, relax],
                        &[cs, open, o, close, open, o, close, o, relax, relax],
                        &[edef, x, open, cs, o, o, close, x, relax],
                        &[reader, o, cs, o, dot, o, cs, relax, relax],
                    ];
                    for layout in layouts {
                        let mut m = base.clone();
                        m.push_tokens(Rc::from(layout));
                        let mut steps = 0;
                        while steps < STEPS && m.command() {
                            steps += 1;
                        }
                    }
                }
            }
        };
        const STEPS: u32 = 64;
        std::thread::Builder::new().stack_size(2 << 20).spawn(run).expect("a thread").join().expect("no panic");
    }
}

#[cfg(test)]
mod log_bound_tests {
    use super::{Machine, bare_config};

    #[test]
    fn the_raise_log_stays_bounded_over_a_long_run() {
        let cfg = bare_config();
        const PASSES: usize = 2000;
        let source = "\\endcsname\n\n".repeat(PASSES);
        let (mut m, _) = Machine::begin(&source, None, &cfg);
        m.run_guarded();
        let raised = m.raised_mark();
        assert!(raised >= PASSES, "every line raised: {raised}");
        assert!(m.diag_raised.len() < PASSES / 10, "{} raises kept of {raised}", m.diag_raised.len());
    }

    #[test]
    fn the_write_log_stays_bounded_over_a_long_call() {
        const WRITES: usize = 3000;
        const LOG: u64 = 64;
        let define = format!("\\def\\a{{{}}}", "\\count1=1 \\count2=2 ".repeat(WRITES));
        let ran = |source: &str, write_log: u64, steps: Option<u64>| {
            let mut cfg = bare_config();
            cfg.limits.write_log = write_log;
            cfg.limits.steps = steps.unwrap_or(cfg.limits.steps);
            let (mut m, _) = Machine::begin(source, None, &cfg);
            let before = m.env.assignments;
            m.run_guarded();
            (m.env.assignments - before, m.out.steps, m.env.sizes()[2])
        };
        let call = format!("{define}\\a");
        let inside = Some((ran(&define, u64::MAX, None).1 + ran(&call, u64::MAX, None).1) / 2);
        let (whole, folded) = (ran(&call, u64::MAX, inside), ran(&call, LOG, inside));
        assert!(whole.0 > 4 * LOG && whole.2 as u64 >= whole.0, "every write was logged: {whole:?}");
        assert_eq!((folded.0, folded.1), (whole.0, whole.1), "the same run");
        assert!(folded.2 as u64 <= 2 * LOG, "{} writes kept of {}", folded.2, folded.0);
    }
}

#[cfg(test)]
mod shape_tests {
    use super::{Frame, Machine, bare_config};
    use crate::engine::tex::{Catcode, Tok, Token};

    #[test]
    fn a_call_shape_is_the_one_of_a_fresh_copy() {
        let cfg = bare_config();
        let mut m = Machine::new(&cfg, std::path::PathBuf::new());
        let list = |from: char| -> std::rc::Rc<[Token]> {
            (from..).take(4).map(|c| Token::new(Tok::Chr(c, Catcode::Letter), Default::default())).collect()
        };
        let shape = |m: &mut Machine, below: usize| {
            let kept = m.call_shape_hash(&[], below);
            m.approximated = !m.approximated;
            let other = m.call_shape_hash(&[], below);
            m.input = m.input.clone();
            assert_eq!(other, m.call_shape_hash(&[], below), "kept hashes against a fresh copy's");
            m.approximated = !m.approximated;
            assert_eq!(kept, m.call_shape_hash(&[], below), "kept hashes against a fresh copy's");
            kept
        };
        m.push_tokens(list('a'));
        m.push_tokens(list('e'));
        let two = shape(&mut m, 0);
        m.push_tokens(list('i'));
        let three = shape(&mut m, two.1);
        assert_eq!((three.1, three.2), (two.1 + 1, Some(two.0)), "the levels under the new list are the old shape");
        let read = m.next_token().expect("a token of the top list");
        assert_ne!(shape(&mut m, 0).0, three.0, "a read changes the shape");
        m.unread(read);
        shape(&mut m, 0);
        while m.input.len() > 2 {
            m.input.pop();
        }
        assert_eq!(shape(&mut m, 0), two, "the lists above gone, the shape is the old one");
        if let Some(Frame::Tokens { pos, .. }) = m.input.get_mut(0) {
            *pos += 1;
        }
        assert_ne!(shape(&mut m, 0).0, two.0, "a change below the top changes the shape");
    }
}

#[cfg(test)]
mod undo_tests {
    use super::{Machine, Site, UNDO_ALL, Undo, bare_config};
    use crate::analysis::facts::MeaningKind;
    use crate::engine::tex::{Span, Sym};
    use crate::project::config::Config;

    /// Compared with a log that saves the whole site every time.
    #[test]
    fn a_site_saved_once_per_command_reruns_as_one_saved_every_time() {
        const SITES: u32 = 5;
        const STEPS: u32 = 20_000;
        let cfg = bare_config();
        let mut machines = [
            (Machine::new(&cfg, Default::default()), Vec::new()),
            (Machine::new(&cfg, Default::default()), Vec::new()),
        ];
        let key = |k: u32| (Span { line: k + 1, ..Span::default() }, Sym(k));
        let table = |m: &Machine| -> Vec<Option<Site>> {
            (0..SITES).map(|k| m.expansion_sites.get(&key(k)).map(|s| Site { saved: 0, ..s.clone() })).collect()
        };
        let mut seed = 1u64;
        let mut shorter = false;
        for step in 0..STEPS {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let (op, k) = ((seed >> 33) % 16, ((seed >> 40) % u64::from(SITES)) as u32);
            for (every, (m, marks)) in machines.iter_mut().enumerate() {
                UNDO_ALL.set(every == 1);
                match op {
                    0 | 1 => {
                        marks.push(m.undo.len());
                        m.undo_mark = m.undo.len();
                    }
                    2 | 3 => {
                        marks.pop();
                        m.undo_mark = marks.last().copied().unwrap_or(0);
                        if marks.is_empty() {
                            m.undo.clear();
                            m.undo_kept = 0;
                        }
                    }
                    4 => {
                        let mark = marks.last().copied().unwrap_or(0);
                        m.undo_counters((mark, m.env.assignments, m.gaps_raised, m.gap_depth, m.tex_errors));
                    }
                    5 => m.forget_site_rounds(),
                    6..=8 => {
                        if let Some(site) = m.expansion_sites.get_mut(&key(k)) {
                            site.save(key(k), &mut m.undo, m.undo_mark, true);
                            site.rest.shape = u64::from(step);
                        }
                    }
                    _ => {
                        m.source_progress = u64::from(step % 3);
                        let (span, name) = key(k);
                        m.count_expansion(name, span, MeaningKind::Primitive, None, Vec::new());
                    }
                }
            }
            UNDO_ALL.set(false);
            let [(once, _), (every, _)] = &machines;
            assert_eq!(table(once), table(every), "after step {step} ({op} on site {k})");
            let sites = |m: &Machine| m.undo.iter().filter(|u| matches!(u, Undo::Site(..) | Undo::Head(..))).count();
            assert!(sites(once) <= sites(every));
            shorter |= sites(once) < sites(every);
        }
        assert!(shorter, "the walk saved a site twice in one command");
    }

    #[test]
    fn a_site_holds_a_rest_only_once_written() {
        let cfg = Config::default();
        let mut m = Machine::new(&cfg, Default::default());
        let key = (Span { line: 1, ..Span::default() }, Sym(1));
        m.count_expansion(key.1, key.0, MeaningKind::Primitive, None, Vec::new());
        let site = m.expansion_sites.get_mut(&key).expect("counted");
        assert!(site.rest.0.is_none(), "a primitive made a rest");
        site.rest.shape = 7;
        let saved = site.clone();
        site.rest.shape = 8;
        assert_eq!((saved.rest.shape, site.rest.shape), (7, 8));
        assert_eq!(Site::fresh(0).rest.shape, super::SiteRest::FRESH.shape);
    }
}

mod arguments;

mod assign;

mod define;

mod delimited;

mod drive;

mod expand;

mod fast;

mod install;

mod interchar;

mod load;

mod may_run;

mod mouth;

mod output;

mod paths;

mod record;

mod recorder;

mod scan;

mod start;

mod stepping;

mod values;

#[cfg(test)]
mod wild_tests {
    use super::Wild;
    use crate::engine::tex::{Catcode, Meaning};
    use crate::fixed::shared;

    #[test]
    fn a_run_state_keeps_a_patterns_meanings() {
        const LIMIT: usize = 8;
        let mut wild = Wild::default();
        wild.add("a@".into(), String::new(), false, Some(Meaning::Char('x', Catcode::Letter)), LIMIT);
        let bytes = shared::with_states(|| postcard::to_allocvec(&wild)).expect("encodes");
        let state: Wild = shared::with_states(|| postcard::from_bytes(&bytes)).expect("decodes");
        assert_eq!(state, wild);
        assert_eq!(state.meanings("a@b", LIMIT), Some(vec![Meaning::Char('x', Catcode::Letter)]));
        let cached: Wild = postcard::from_bytes(&postcard::to_allocvec(&wild).expect("encodes")).expect("decodes");
        assert_eq!(cached.meanings("a@b", LIMIT), None, "a cache keeps no meanings");
    }

    #[test]
    fn a_family_holds_as_many_meanings_as_the_limit_says() {
        const LIMIT: usize = 12;
        let meanings: Vec<Meaning> = ('a'..).take(LIMIT + 1).map(|c| Meaning::Char(c, Catcode::Letter)).collect();
        let mut wild = Wild::default();
        let mut add = |m: &Meaning| {
            wild.add("a@".into(), String::new(), false, Some(m.clone()), LIMIT);
            wild.meanings("a@b", LIMIT)
        };
        let last = meanings[..LIMIT].iter().map(&mut add).last().flatten();
        assert_eq!(last.as_deref(), Some(&meanings[..LIMIT]));
        assert_eq!(add(&meanings[LIMIT]), None);
    }

    #[test]
    fn a_family_of_numbered_names_covers_only_numbers() {
        let family = |names: &[(&str, &str, bool)]| {
            let mut wild = Wild::default();
            names.iter().for_each(|(p, s, digits)| wild.add(p.to_string(), s.to_string(), *digits, None, 8));
            wild
        };
        for names in [[("a", "", true), ("ab", "", true)], [("", "a", true), ("", "ba", true)]] {
            let both = family(&names);
            assert!(names.iter().all(|(p, s, _)| both.matches(&format!("{p}1{s}"))), "{names:?}");
            assert!(family(&names[..1]).lacks(&family(&names[1..])), "{names:?}");
        }
        assert!(!family(&[("a", "", true)]).lacks(&family(&[("a1", "2", true)])));
        let many: Vec<String> = (0..=Wild::MAX).map(|i| format!("a{}@", "b".repeat(i))).collect();
        let all = family(&many.iter().map(|p| (p.as_str(), "", true)).collect::<Vec<_>>());
        assert!(many.iter().all(|p| all.matches(&format!("{p}1"))));
    }
}

#[cfg(test)]
mod loop_bounds_tests {
    use super::{LoopBounds, LoopId};
    use crate::engine::tex::{Span, Sym};

    fn id(n: u32) -> LoopId {
        (Span::default(), Sym(n), 0)
    }

    #[test]
    fn loop_bounds_join_by_maximum_share_copies_and_write_out_in_one_order() {
        const N: u32 = 1000;
        let up: LoopBounds = (0..N).map(|n| (id(n), Some(u64::from(n)), (1, n))).collect();
        let down: LoopBounds = (0..N).rev().map(|n| (id(n), Some(u64::from(n)), (1, n))).collect();
        assert_eq!(postcard::to_allocvec(&up).unwrap(), postcard::to_allocvec(&down).unwrap());
        let (mut x, mut y) = (up.clone(), up.clone());
        assert!(x.same(&y));
        x.join(&y);
        assert!(x.same(&up), "a join of shared tables copies nothing");
        x.insert(id(1), Some(0), (1, 9));
        y.insert(id(1), Some(7), (0, 2));
        y.insert(id(N), None, (3, 0));
        x.join(&y);
        assert_eq!(x.get(&id(1)), Some((Some(7), (1, 9))));
        assert_eq!(x.get(&id(N)), Some((None, (3, 0))));
        assert_eq!(x.iter().count(), N as usize + 1);
        assert_eq!(up.get(&id(1)), Some((Some(1), (1, 1))), "copies leave the original alone");
    }

    #[test]
    fn loop_bounds_hold_only_the_loops_where_the_source_stands() {
        let at = |read: u64, n: u32| (Span::default(), Sym(n), read);
        let mut path = LoopBounds::default();
        for read in 0..1000 {
            path.insert(at(read, 1), Some(read), (read, 0));
            path.insert(at(read, 2), None, (read, 1));
        }
        assert_eq!(path.iter().count(), 2);
        let (mut behind, mut ahead) = (LoopBounds::default(), path.clone());
        behind.insert(at(5, 1), Some(5), (5, 0));
        ahead.join(&behind);
        behind.join(&path);
        assert!(behind == path && ahead == path, "a join stands at the later place");
    }
}

#[cfg(test)]
mod name_accum_tests {
    use super::{NameAccum, Narrowed};
    use crate::engine::tex::Sym;
    use crate::engine::value::Num;

    #[test]
    fn a_name_goes_on_with_each_spelling_and_each_value_it_took() {
        let mut n = NameAccum::default();
        n.push('l');
        n.spell(&["a".to_string(), "b".to_string()]);
        let names = |n: &NameAccum| n.names.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>();
        assert_eq!(names(&n), ["la", "lb"]);
        n.spell_number(Sym(9), 3..=4);
        assert_eq!(names(&n), ["la3", "la4", "lb3", "lb4"], "each name with each value, in order");
        let took = |v| (Sym(9), Narrowed::Number(Num::exact(v)));
        assert_eq!(n.took, [vec![took(3)], vec![took(4)], vec![took(3)], vec![took(4)]]);
    }
}
