//! The mouth, the gullet and the stomach.
//!
//! `Machine` reads tokens from an input stack, expands macros, executes the
//! primitives `builtins` declares, and maintains the save stack. Where TeX
//! needs runtime information the interpreter abstracts: an undecided
//! conditional is analyzed branch by branch and the environments merged, and
//! a macro re-entering itself past `Config::max_expansions` is widened
//! instead of unfolded.

use crate::fixed::{HashMap, HashSet, LookupMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

thread_local! {
    /// Where a panic inside [`Machine::run_guarded`] happened; `None` outside it.
    static PANIC_AT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Panics inside a guarded run are reported as a gap, not printed.
fn guard_panics() {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let printed = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let guarded = PANIC_AT.with(|cell| {
                let mut cell = cell.borrow_mut();
                let guarded = cell.is_some();
                if guarded {
                    *cell = Some(info.location().map(|l| l.to_string()).unwrap_or_default());
                }
                guarded
            });
            if !guarded || std::env::var_os("RUST_BACKTRACE").is_some() {
                printed(info);
            }
        }));
    });
}

use crate::analysis::facts::Placed;
use crate::analysis::facts::{
    Definition, Diagnostic, Expansion, Facts, Load, LoadStatus, MeaningKind, Occurrence, Severity,
};
use crate::analysis::graph::{CallGraph, ControlDep, DependencyGraph, EdgeKind, VertexTag};
use crate::caches::format::{self, Format};
use crate::engine::builtins::{
    DefMode, LoadKind, OccKind, Primitive, Typeset, category, initial_meanings, kernel_meanings, pdf_string_skip,
};
use crate::engine::env::{Binding, Env, GroupKind, NodeId};
use crate::engine::loader::Resolver;
use crate::engine::tex::{
    ArgSpec, Catcode, CatcodeTable, EndLineChar, FileId, Interner, MacroDef, Meaning, Mouth, ParamItem, ParameterText,
    Span, Sym, TextClass, Tok, Token, text_of,
};
use crate::plugins::Plugins;
use crate::project::build_files::Project;
use crate::project::config::Config;
use crate::util::timing::{Phase, Timings};
use explore::Choice;

pub(crate) mod classes;
pub(crate) use classes::decide;
mod calls;
mod checkpoint;
pub mod directive;
mod gullet;
pub(crate) use checkpoint::setup_key;
pub use checkpoint::{BetweenRuns, Checkpoints, Lax, Preview, RunHooks};
pub(crate) mod explore;
mod inspect;
mod package_cache;
mod provisional;
mod stream;
use package_cache::Delta;
pub use package_cache::prune as prune_caches;
pub use package_cache::served as cache_served;
pub use package_cache::{TreeSize, tree_sizes};
pub use stream::{PREFIX, Stream, streaming};

/// One kind of thing the interpreter did, recorded as an [`Event`] in the
/// trace.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Step {
    Expand,
    Execute,
    Define,
    Assign,
    OpenGroup,
    CloseGroup,
    Condition,
    Branch,
    OpenFile,
    CloseFile,
    Widen,
    Undefined,
}

impl Step {
    pub const ALL: [Step; 12] = [
        Step::Expand,
        Step::Execute,
        Step::Define,
        Step::Assign,
        Step::OpenGroup,
        Step::CloseGroup,
        Step::Condition,
        Step::Branch,
        Step::OpenFile,
        Step::CloseFile,
        Step::Widen,
        Step::Undefined,
    ];

    /// The step a record's `step` field names.
    pub fn named(name: &str) -> Option<Step> {
        Step::ALL.into_iter().find(|s| s.as_str() == name)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Step::Expand => "expand",
            Step::Execute => "execute",
            Step::Define => "define",
            Step::Assign => "assign",
            Step::OpenGroup => "open-group",
            Step::CloseGroup => "close-group",
            Step::Condition => "condition",
            Step::Branch => "branch",
            Step::OpenFile => "open-file",
            Step::CloseFile => "close-file",
            Step::Widen => "widen",
            Step::Undefined => "undefined",
        }
    }
}

/// One entry of the execution trace: what [`Step`] happened, to which name,
/// at which [`Span`]. Held by [`Analysis::trace`], the sequence `satex trace` prints.
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Event {
    pub index: u32,
    pub depth: u16,
    pub kind: Step,
    pub name: Sym,
    pub span: Span,
    pub detail: Option<Box<str>>,
    /// What the input still holds at this step, nearest first: the tokens
    /// queued to be read, then the file text after them.
    pub ahead: Option<Box<str>>,
    /// The arms the path took at each undecided choice so far, as `1.0`.
    pub fork: Box<str>,
    /// The queued tokens with their catcodes (16: a control sequence), and the
    /// `\meaning` of the names among them.
    pub queued: Box<[(Box<str>, u8)]>,
    pub meanings: Box<[(Sym, Box<str>)]>,
    /// Dev mode (`trace_state`): the abstract state at this step ([`Machine::snapshot`]).
    pub state: Option<Box<serde_json::Value>>,
    /// The characters set before this step ([`crate::analysis::facts::Text::at`]).
    #[serde(default)]
    pub set: u32,
    /// A macro call's definition and arguments, as written: this call's, where a site's fact
    /// holds its first call's.
    #[serde(default)]
    pub call: Option<Box<TracedCall>>,
}

/// What [`Event::call`] holds.
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct TracedCall {
    pub parameters: Box<str>,
    pub body: Box<str>,
    pub arguments: Box<[Box<str>]>,
}

/// A loaded file: its path and its [`LoadKind`] (input, package, class).
/// [`Analysis::files`] is indexed by [`FileId`].
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct FileInfo {
    pub path: String,
    pub kind: LoadKind,
    /// The name a diagnostic gives this file: its base name, or base name
    /// under its directory when another file of the run shares the base
    /// name (else two same-named files read as one that cannot balance).
    pub short: String,
}

/// A build between two of its runs: the runs done, the build's files as the
/// next run reads them, and what the build knows of their history.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct BuildPending {
    pub run: u32,
    pub files: Vec<(PathBuf, String)>,
    pub widened: Vec<PathBuf>,
    pub written: Vec<(PathBuf, Vec<String>)>,
}

/// A build run kept while the next one runs, for the report should a budget stop that one.
/// Encoded as the document cache stores it: its tables share no chunks with the next
/// run's, so held whole the build held two runs at once (Lars: run 1's 5 GB under run 2).
struct Report {
    bytes: Vec<u8>,
    /// What the encoding leaves out that the report shows (`--stats`).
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
        Some(Report { bytes, timings, started: a.started, caching: a.caching, hot, run: a.run })
    }

    fn open(self) -> Option<Analysis> {
        let mut a: Analysis = crate::fixed::shared::with(|| postcard::from_bytes(&self.bytes)).ok()?;
        (a.timings, a.started, a.caching, a.hot, a.run) =
            (self.timings, self.started, self.caching, self.hot, self.run);
        Some(a)
    }
}

thread_local! {
    /// For tests: the build takes its time as used up after this run (0: the clock decides).
    #[doc(hidden)]
    pub static BUILD_CUT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// For tests: the build's time ends inside this run (0: the clock decides).
    #[doc(hidden)]
    pub static RUN_CUT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Whether the run on this thread is the one [`RUN_CUT`] names.
    static CUT_NOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// Whether a build runs on this thread: its runs may make a tool's file themselves
    /// ([`Machine::early_tool_file`]), which the build then checks and clears.
    static IN_BUILD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A build to go on with: its last run's analysis, and where it stood. Without an analysis: the
/// files a finished build of an earlier text left, which this build starts from.
pub type Unfinished = (Option<Box<Analysis>>, BuildPending);

/// A limit (`limits.<key>` in the configuration) that cut the run.
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct LimitHit {
    #[serde(with = "crate::fixed::leaked")]
    pub key: crate::fixed::Str,
    pub value: u64,
    pub at: Span,
    pub count: u32,
}

/// Where the LaTeX2e kernel came from for this run: the `latex.ltx` path,
/// whether it was read from a [`Format`] cache, and how far interpretation of
/// it got.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct FormatInfo {
    pub source: String,
    pub definitions: usize,
    pub cached: bool,
    /// The cache file this format was read from or written to.
    pub cache: Option<String>,
    /// The last line of the format that produced a definition, and how many
    /// lines it has. A large gap means the kernel was only partly read.
    pub reached: u32,
    pub lines: u32,
    /// Tokens the kernel build took (0 when read from a cache).
    pub steps: u64,
    /// Why the kernel was built and not read from its cache, when it was.
    pub rebuilt: Option<String>,
    /// The commands the kernel wrote its definitions with ([`crate::caches::exports::written`]).
    pub definers: Vec<String>,
    /// The codes the kernel run set, against [`CatcodeTable::latex`].
    #[serde(default)]
    pub catcodes: Vec<(char, u8)>,
}

impl FormatInfo {
    pub fn complete(&self) -> bool {
        self.lines == 0 || self.reached * 10 >= self.lines * 9
    }

    /// The table the format hands to a document.
    pub fn table(format: Option<&Self>) -> CatcodeTable {
        let mut table = CatcodeTable::latex();
        table.apply(format.map_or(&[][..], |f| &f.catcodes));
        table
    }
}

/// One of the document's properties as hyperref writes it into the PDF.
/// `text` is what `\pdfstringdef` makes of the value, `source` the token
/// list it was made from, which the rendering drops parts of.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Metadata {
    /// `title`, `author` or `date`.
    #[serde(with = "crate::fixed::leaked")]
    pub field: crate::fixed::Str,
    pub text: String,
    pub source: String,
}

/// Per name, the probes run in each context it was called from.
pub type ContextProbes = HashMap<Sym, Vec<(Option<Sym>, Option<String>)>>;

/// Cached per-character font state: the [`crate::engine::commands::NFSS`] names, the bodies they
/// had when last resolved, and the resolved row. Costs a few pointer
/// comparisons instead of five macro lookups.
#[derive(Clone, Default)]
pub(crate) struct FontWatch {
    pub(crate) names: Option<[Option<Sym>; crate::engine::commands::NFSS.len()]>,
    /// Held, not just pointed at, so a freed body cannot be mistaken for
    /// an unchanged one through a reused address.
    pub(crate) bodies: [Option<std::rc::Rc<[Token]>>; crate::engine::commands::NFSS.len()],
    /// The same bodies as bare addresses, which is what the per-character
    /// comparison reads.
    pub(crate) at: [Option<*const u8>; crate::engine::commands::NFSS.len()],
    pub(crate) state: u16,
    /// `\pickup@font` and `\font@name`.
    pub(crate) pick: Option<(Sym, Sym, Sym)>,
}

/// A font `\font` loaded: the TFM name it was given and the size it was
/// loaded at (tex.web § 1257), which together locate its metrics.
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct FontUse {
    pub name: String,
    pub size: crate::engine::value::Scaled,
}

/// Set by `--stats`: the run then counts its work per source line.
pub static HOT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Work per source line, keyed by file and line.
#[derive(Clone, Default)]
pub struct Hot {
    pub steps: LookupMap<(FileId, u32), u64>,
    pub forks: LookupMap<(FileId, u32), u64>,
    pub joins: LookupMap<(FileId, u32), u64>,
    pub heads: LookupMap<(FileId, u32), u64>,
    /// The line the last steps stood on and how many: in `steps` once another line is met.
    line: ((FileId, u32), u64),
    /// Untyped unknown text made, per place in satex's source that made it.
    pub untyped: HashMap<(&'static str, u32), u64>,
    /// Steps of the run's commands by how many paths were live (index 7: more).
    pub by_paths: [u64; 8],
    /// Steps of top-level command runs that replay an earlier run's prefix.
    pub replayed: u64,
}

impl Analysis {
    /// Counts one unit of work at `span` in a hotspot table, when `--stats` is on.
    pub(crate) fn heat(&mut self, table: fn(&mut Hot) -> &mut LookupMap<(FileId, u32), u64>, span: Span) {
        if let Some(hot) = &mut self.hot {
            *table(hot).entry((span.file, span.line)).or_default() += 1;
        }
    }

    /// One step at `span`, when `--stats` is on: a run of steps on one line is one write.
    pub(crate) fn heat_step(&mut self, span: Span) {
        let Some(hot) = &mut self.hot else { return };
        if hot.line.0 != (span.file, span.line) {
            let (line, n) = std::mem::replace(&mut hot.line, ((span.file, span.line), 0));
            *hot.steps.entry(line).or_default() += n;
        }
        hot.line.1 += 1;
    }

    /// The `n` hottest lines of each table, one line per table.
    pub fn hotspots(&self, n: usize) -> Vec<String> {
        let Some(hot) = &self.hot else { return Vec::new() };
        let mut steps = hot.steps.clone();
        *steps.entry(hot.line.0).or_default() += hot.line.1;
        steps.retain(|_, n| *n > 0);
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

pub(crate) fn compact_count(n: u64) -> String {
    crate::util::progress::compact(n)
}

/// Everything a run produced: the ending [`Env`] and [`CatcodeTable`], the
/// recorded [`Facts`] and [`DependencyGraph`], and the bookkeeping every
/// `satex` command reads instead of the live [`Machine`].
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Analysis {
    pub interner: Interner,
    pub graph: DependencyGraph,
    pub calls: CallGraph,
    /// Which macro's replacement text each expansion was written in, in the
    /// order met: what recursion is read from.
    pub observed: CallGraph,
    pub files: Vec<FileInfo>,
    /// The file the user asked about, as opposed to everything it loads.
    pub main_file: FileId,
    /// Whether that file is a literate source, and which kind. What satex
    /// read is then docstrip's view of it, not the file itself.
    pub literate: Option<crate::project::literate::Literate>,
    /// The build-system files that surround the document.
    pub project: Project,
    /// The provider, platform and output target this run assumed.
    pub plugins: Plugins,
    /// The TeX installation the run resolved files against.
    pub distribution: crate::caches::distribution::Distribution,
    /// Group depth at `\begin{document}`, the baseline for "this definition
    /// is local to a group".
    pub document_depth: Option<u16>,
    /// Files read and tokens taken at `\begin{document}`: the preamble's
    /// share of the build.
    pub preamble_cost: Option<(usize, u64)>,
    /// Characters set in the body's justified paragraphs.
    pub justified_text: u64,
    /// For each file, the position in the main file where its contents
    /// become visible: a definition in it is in scope from there.
    pub entry: Vec<Option<Span>>,
    /// Where the LaTeX2e kernel came from, and whether it was cached.
    pub format: Option<FormatInfo>,
    /// The `satex.yaml` in force, when one was read, and the settings it made.
    pub config: Option<PathBuf>,
    #[serde(with = "crate::fixed::json")]
    pub settings: Config,
    /// `\title`, `\author` and `\date` as PDF document properties, each
    /// with the token list it was made from.
    pub metadata: Vec<Metadata>,
    /// Where the kernel defined each name it brought in, so a name with no
    /// definition site in this run still points at `latex.ltx`.
    pub kernel_sites: HashMap<Sym, Span>,
    /// The fonts the run loaded, by number (what [`crate::analysis::facts::FontState::font`] names).
    pub fonts: std::collections::BTreeMap<u32, FontUse>,
    /// The distinct font states passed through, row 0 the unknown one:
    /// what [`crate::analysis::facts::Spot::font_state`] indexes.
    pub font_states: Vec<crate::analysis::facts::FontState>,
    /// The meaning of every control sequence at the end of the run.
    pub env: Env,
    /// The category codes in force at the end of the run.
    pub catcodes: CatcodeTable,
    #[serde(skip)]
    pub timings: Timings,
    pub facts: Facts,
    pub trace: Vec<Event>,
    /// The characters typeset from the lines a filtered trace covers.
    pub typeset: String,
    pub steps: u64,
    /// The part of `steps` spent in outermost class and package loads, read or replayed.
    pub load_steps: u64,
    /// The part of `steps` replayed from package caches, not run.
    pub served_steps: u64,
    /// The limits that cut the run somewhere, in the order first reached.
    pub limits: Vec<LimitHit>,
    /// Source lines read from files, each counted to where it stopped.
    pub lines: u64,
    pub exhausted: bool,
    /// When the run's time budget began (`limits.seconds`).
    #[serde(skip)]
    pub started: Option<std::time::Instant>,
    /// The time this run spent building package caches, one-time work: no part of
    /// `limits.seconds`, which bounds the analysis (a cold start caches every package).
    #[serde(skip)]
    pub caching: std::time::Duration,
    /// Final sizes of the interpreter's working sets.
    pub journal_size: usize,
    pub held_tokens_left: usize,
    /// The most loop heads one drive kept at once.
    pub loop_heads: usize,
    /// The most paths one drive held at once, the running one included,
    /// while the document's own text ran.
    pub peak_paths: usize,
    /// The same while the output routine ran (tex.web § 1025), which
    /// LaTeX's page code makes on a page satex does not know.
    pub peak_output_paths: usize,
    /// Undecided choices made, each replay of one included: the work of
    /// the paths, which `steps` counts only in part. Those the output
    /// routine makes on a page satex does not know are `output_forks`.
    pub forks: u64,
    pub output_forks: u64,
    /// Kept call effects: kept, replayed, steps the replays saved.
    #[serde(default)]
    pub call_memo: [u64; 3],
    /// Kept call effects of the build run before ([`calls::MemoCarry`]): handed on, replayed, steps saved.
    #[serde(default)]
    pub call_memo_carried: [u64; 3],
    /// Where the run spent itself, counted only under `--stats`.
    #[serde(skip)]
    pub hot: Option<Box<Hot>>,
    /// Slots the joins of paths compared: their work, which `steps` leaves out.
    pub joined_slots: u64,
    /// The last 256 MiB step the memory report named.
    pub memory_reported: usize,
    /// Untyped unknown text made: text no typed text covers.
    pub untyped: u64,
    /// The package caches this run met: package, cache file, and whether it
    /// was `cached` (read), `stored`, or `stale: …` and read again.
    pub package_caches: Vec<(String, String, String)>,
    /// What the run wrote to each file, by name: `None` where not known.
    pub written: Vec<(String, Option<String>)>,
    /// `written` of each run of the build, first run first.
    pub written_runs: Vec<Vec<(String, Option<String>)>>,
    /// How many runs of the build it took to reach the fixpoint
    /// ([`Machine::analyze_build`]).
    pub build_runs: u32,
    /// Set when `limits.seconds` left no time for the build's next run:
    /// what that run starts from ([`crate::caches::document`] keeps it).
    #[serde(skip)]
    pub build_pending: Option<Box<BuildPending>>,
    /// The files a finished build left for its runs to read back: the next build of the
    /// document starts from them ([`crate::caches::document`] keeps them).
    #[serde(skip)]
    pub build_files: Vec<(PathBuf, String)>,
    /// The packages among them that were classes.
    pub class_caches: std::collections::BTreeSet<String>,
    /// Files served at least in part from a package cache replay rather
    /// than read token by token: what `summary --timings` marks as cached
    /// instead of pricing at zero.
    pub cached_files: crate::fixed::HashSet<FileId>,
    /// The bindings and category codes at `\begin{document}`, for probing
    /// what a command takes in the preamble.
    pub preamble: Option<Box<(Env, CatcodeTable)>>,
    /// The bindings the document started with, the format's: what a name
    /// means where the document uses it before anything redefines it.
    pub kernel: Option<Box<Env>>,
    /// What [`crate::analysis::probe`] found per name and view, computed on demand.
    #[serde(skip)]
    pub probes:
        crate::fixed::Mutex<HashMap<(Sym, crate::analysis::probe::State), Option<crate::analysis::probe::Probed>>>,
    /// Environments worth probing a name inside, and what that found: cache
    /// for [`crate::analysis::probe::probe_contexts`].
    #[serde(skip)]
    pub context_probes: crate::fixed::Mutex<ContextProbes>,
    /// The fewest arguments each defined name takes, for completion: built
    /// once, from the definitions query.
    #[serde(skip)]
    pub takes: std::sync::OnceLock<crate::fixed::HashMap<String, u8>>,
    /// What [`crate::analysis::roles`] reads of the sources: read once.
    #[serde(skip)]
    pub role_sources: std::sync::OnceLock<crate::analysis::roles::Sources>,
    /// What [`crate::analysis::tagging::of`] reads of the run: read once.
    #[serde(skip)]
    pub tagging: std::sync::OnceLock<Option<Box<crate::analysis::tagging::Tagging>>>,
    /// The roles a probe call found for commands the run never called, by name:
    /// cache for [`crate::analysis::probe::argument_roles`].
    #[serde(skip)]
    pub probed_roles: crate::fixed::Mutex<crate::fixed::HashMap<String, Vec<crate::analysis::roles::Role>>>,
    /// The entries of the bibliography databases the document names, for
    /// completion: read once.
    #[serde(skip)]
    pub bib: std::sync::OnceLock<Vec<crate::plugins::bib::Entry>>,
    /// What [`crate::queries::query::scope`] shows of each name: built once.
    #[serde(skip)]
    pub scope_rows: std::sync::OnceLock<crate::queries::query::ScopeRows>,
    /// What [`crate::queries::said`] reads of the run: built once.
    #[serde(skip)]
    pub said: std::sync::OnceLock<crate::queries::said::Run>,
    /// The run's number among this process's runs, from 1: what [`Since::run`] names.
    #[serde(skip)]
    pub run: u64,
    /// How the run differs from the one before it, when it is that run apart from an edit
    /// ([`Checkpoints::analyze`]): what the last run built of its whole document may be kept.
    #[serde(skip)]
    pub since: Option<Since>,
}

/// A run that took the last run's rest after an edit ([`Machine::splice`]), or its whole end
/// (nothing it read changed): it holds what that run held apart from what the edited lines
/// recorded and where on them a place stands.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Since {
    /// That run's [`Analysis::run`].
    pub run: u64,
    /// The edited lines of one file, first and last. `None`: no line changed.
    pub window: Option<(FileId, u32, u32)>,
    /// Whether the edited lines left a name bound otherwise than that run had it at its end.
    pub bindings: bool,
    /// The expansions, occurrences and definitions the edited lines recorded, as index ranges,
    /// when both runs recorded as many: every other row is the last run's.
    pub rows: Option<[(usize, usize); 3]>,
    /// How each edited line changed. Empty when the runs' texts were not at hand.
    pub lines: Rc<[LineShape]>,
}

/// One edited line: its first `kept` characters stand, the last run's next `gone` are replaced,
/// and what follows them stands `by` columns further on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LineShape {
    pub line: u32,
    pub kept: u32,
    pub gone: u32,
    pub by: i64,
}

impl Since {
    /// Whether a place the last run had at `was` is the one this run has at `now`: off the
    /// edited lines, before the edit where it was, or after it and moved with the text. Places
    /// that all hold this stand in both runs in the same order.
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

    /// Whether `new` holds `old`'s rows, apart from where on the edited lines a row of
    /// `rows` stands: there each place moved with the text ([`Since::moved`]).
    fn alike<T: Placed + Clone + PartialEq>(
        &self,
        new: &crate::fixed::Chunked<T>,
        old: &crate::fixed::Chunked<T>,
        rows: (usize, usize),
    ) -> bool {
        new.differing(old, |a, b| a == b).iter().all(|i| (rows.0..rows.1).contains(i))
            && (rows.0..rows.1).all(|i| new.get(i).zip(old.get(i)).is_some_and(|(a, b)| self.moved_row(a, b)))
    }

    /// [`Since::alike`] for a short list, every row of it looked at.
    fn listed<T: Placed + Clone + PartialEq>(&self, new: &[T], old: &[T]) -> bool {
        new.len() == old.len() && new.iter().zip(old).all(|(a, b)| self.moved_row(a, b))
    }

    /// Whether `new` is `old` with each place moved with the text.
    fn moved_row<T: Placed + Clone + PartialEq>(&self, new: &T, old: &T) -> bool {
        let (mut a, mut b) = (new.clone(), old.clone());
        let (mut now, mut was) = (Vec::new(), Vec::new());
        for (row, at) in [(&mut a, &mut now), (&mut b, &mut was)] {
            row.places(&mut |s| at.push(std::mem::take(s)));
        }
        a == b && now.len() == was.len() && was.iter().zip(&now).all(|(was, now)| self.moved(*was, *now))
    }
}

/// How many runs this process concluded: the next [`Analysis::run`].
static RUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Collection sizes change slowly. Checking them on every token would
/// cost more than it saves.
/// Steps between two looks at the clock: a language server answers requests in a pause
/// once [`crate::util::progress::pause_if_due`] finds the last one long enough ago.
const PAUSE_MASK: u64 = (1 << 10) - 1;
const CHECK_INTERVAL: u64 = 256;

/// How many tokens of an input list a call's shape hashes: an identity
/// key, not a limit on what runs.
const SHAPE_TOKENS: usize = 64;
/// What [`Machine::lists_state`] returns.
type ListsState = (
    crate::engine::mode::Modes,
    Option<(Span, u32)>,
    crate::engine::mode::Modes,
    u8,
    bool,
    bool,
    Option<crate::engine::mode::Natural>,
    crate::engine::mode::Last,
    crate::engine::mode::Dim,
);

/// Bytes a `\csname`'s name gets up front ([`NameAccum`]).
const NAME_ROOM: usize = 48;
/// Slots of [`Machine::shape_memo`].
const SHAPE_MEMO: usize = 1024;

/// The most put-back tokens a spare frame keeps room for ([`Machine::push_returned`]).
const SPARE_TOKENS: usize = 64;
/// One slot of [`Machine::shape_memo`]: the list, the position in it, and
/// the hashes of what is pending there (exact, and with unknown text's
/// serials dropped where it holds some).
/// The loose hash is filled in at the first approximated read.
/// At position `usize::MAX`: a macro body's hash for [`Machine::call_key`].
type ShapeSlot = Option<(Rc<[Token]>, usize, u64, Option<Option<u64>>)>;

/// Peak resident set size in kibibytes, where the platform reports it.
pub fn peak_memory() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|l| l.strip_prefix("VmHWM:")).and_then(|v| v.split_whitespace().next()?.parse().ok())
}

/// A macro found to reach itself.
pub struct Recursion {
    pub name: Sym,
    /// The names of the cycle, `name` among them.
    pub cycle: Vec<Sym>,
    /// The run expanded the cycle. Otherwise it is read off replacement
    /// texts of macros nothing expanded, which only says the names are
    /// there, not that expansion reaches them.
    pub observed: bool,
}

impl Analysis {
    /// The steps TeX takes: those run, and those kept call effects stood for.
    pub fn tex_steps(&self) -> u64 {
        self.steps + self.call_memo[2]
    }

    /// Whether `file` is the main file or lies in its directory tree.
    pub fn project_file(&self, file: FileId) -> bool {
        if file == self.main_file {
            return true;
        }
        let main = self.files.get(usize::from(self.main_file)).map(|f| f.path.as_str()).unwrap_or_default();
        let dir = crate::project::paths::dir_of(Path::new(main));
        self.files.get(usize::from(file)).is_some_and(|f| {
            let path = Path::new(&f.path);
            crate::project::paths::within(&dir, path) && !self.build_file(path)
        })
    }

    /// Whether `path` is a build file (`.aux`, `.bbl`) or any the run
    /// writes: its own output read back, derived from the sources.
    pub fn build_file(&self, path: &Path) -> bool {
        self.settings.load.is_build_file(path) || self.written.iter().any(|(name, _)| path.ends_with(name))
    }

    /// Whether the run left `\name` defined.
    pub fn defined(&self, name: &str) -> bool {
        self.interner.lookup(name).is_some_and(|sym| self.env.is_defined(sym))
    }

    /// The path of `file`, as the run read it.
    pub fn file_path(&self, file: FileId) -> Option<&Path> {
        self.files.get(usize::from(file)).map(|f| Path::new(f.path.as_str()))
    }
}

/// Whether the document loaded a package.
pub fn loaded(analysis: &Analysis, name: &str) -> bool {
    analysis.facts.loads.iter().any(|load| load.kind.is_package() && load.name == name)
}

/// The text a parameterless macro stands for at the end of the run.
pub fn macro_text(analysis: &Analysis, name: &str) -> Option<String> {
    let sym = analysis.interner.lookup(name)?;
    match analysis.env.meaning(sym) {
        crate::engine::tex::Meaning::Macro(m) if m.arity() == 0 => {
            Some(crate::engine::tex::text_of(&m.replacement_text, &analysis.interner))
        }
        _ => None,
    }
}

impl Analysis {
    /// Macros whose expansion was seen to reach themselves, and, for macros
    /// the run never expanded, the cycles their replacement texts name.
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
        for (name, cycle) in self.calls.recursive() {
            if cycle.iter().all(|s| !expanded.contains(s) && in_document.contains(s)) {
                out.push(Recursion { name, cycle, observed: false });
            }
        }
        out
    }

    /// For commands that read the source without interpreting it.
    pub fn empty() -> Analysis {
        let cfg = Config {
            load: crate::project::config::Load { format: false, ..Default::default() },
            texmf: crate::project::config::Texmf { kpsewhich: false, ..Default::default() },
            ..Config::default()
        };
        Machine::new(&cfg, PathBuf::new()).out
    }

    /// A run that reads nothing: `files` registered, the main one first, beside the build files and
    /// magic comments. What the early lint rules read ([`crate::linter::early`]).
    /// A package of `loads` is looked up as a run would, and is `NotFound` when it is not there.
    pub fn sketch(source: &str, files: &[PathBuf], cfg: &Config, mut loads: Vec<Load>) -> Analysis {
        let main = files.first().map(PathBuf::as_path);
        let mut m = Machine::new(cfg, Machine::base_of(main));
        for path in files {
            let kind = match crate::project::config::Profile::of_name(Some(path), "") {
                Some(crate::project::config::Profile::Package) => LoadKind::Package,
                Some(crate::project::config::Profile::Class) => LoadKind::Class,
                _ => LoadKind::Input,
            };
            m.register_file(path.display().to_string(), kind);
        }
        m.read_plugins(source, main);
        let base = m.base.clone();
        for load in loads.iter_mut().filter(|l| l.kind.is_package()) {
            load.path = m.resolver.resolve(&load.name, load.kind, &base).map(|p| p.display().to_string());
            load.status = if load.path.is_some() { LoadStatus::Read } else { LoadStatus::NotFound };
        }
        m.out.facts.loads = loads;
        m.out.distribution = m.resolver.distribution().clone();
        m.out
    }

    /// Is a definition made at `span` in scope at `line:col` of `file`? Both
    /// climb to the file they share: a subfile position sees what its
    /// `\input` call saw, and a definition sits where its call does.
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
        // The definition's file is no ancestor of the position: it stands
        // where the call that read it does.
        match entry(span.file) {
            Some(call) if span.file != self.main_file => self.visible_in(call, file, line, col),
            _ => false,
        }
    }

    /// One line per limit that cut the run: which, where first, and how to
    /// raise it.
    /// A budget that depends on the machine stopped the run: it read part of the
    /// document, or left the build's passes unsettled.
    pub fn stopped(&self) -> bool {
        self.exhausted || self.limits.iter().any(|l| matches!(l.key, "seconds" | "memory"))
    }

    /// Whether this run is `prior` apart from what its edited lines typeset: it took `prior`'s
    /// rest ([`Since`]), names and binds every name as `prior` does, and holds `prior`'s
    /// calls, graph (vertices and edges), definitions, loads, diagnostics, expansions and
    /// occurrences, apart from places on the edited lines, which moved with the text
    /// ([`Since::moved`]). What is built from those alone, reading places only to compare them
    /// with each other, is built alike for both runs, and so is what it says off the edited lines.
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

    /// Takes over what `prior` built of its whole run for requests (the probes, the fewest
    /// arguments each name takes, the tagging state, the rows of the names in scope), where
    /// this run is `prior` apart from the text typeset ([`Analysis::same_but_text`]): each reads
    /// the bindings, the definitions, the loads and the calls, and places only in their order.
    /// Whether it did.
    pub fn carry(&self, prior: &Analysis) -> bool {
        if !self.same_but_text(prior) {
            return false;
        }
        if let (Ok(from), Ok(mut to)) = (prior.probes.lock(), self.probes.lock()) {
            from.iter().for_each(|(key, probed)| _ = to.entry(*key).or_insert_with(|| probed.clone()));
        }
        fn take<T: Clone>(to: &std::sync::OnceLock<T>, from: &std::sync::OnceLock<T>) {
            if let Some(built) = from.get() {
                let _ = to.set(built.clone());
            }
        }
        take(&self.takes, &prior.takes);
        take(&self.tagging, &prior.tagging);
        take(&self.scope_rows, &prior.scope_rows);
        true
    }

    /// Kernels and package caches this run built: one-time work the next run reuses.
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
                    hit.key, hit.value, hit.count, hit.key
                )
            })
            .collect()
    }

    /// One line of resource accounting, for benchmarking and for the budgets.
    pub fn stats(&self, elapsed: std::time::Duration) -> String {
        let facts = &self.facts;
        let c = |n: usize| compact_count(n as u64);
        let peak = peak_memory().map_or(String::new(), |kb| format!("  {} MiB peak", kb / 1024));
        let exhausted = if self.exhausted { "  |  budget exhausted" } else { "" };
        [
            format!("{:.3}s{peak}{exhausted}", elapsed.as_secs_f64()),
            // A replayed cache segment counts the steps its build ran: say how many, so warm work reads apart.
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

    /// One line per cache this run met: kernel, class, hooks and package
    /// segments, whether reused or rebuilt and why.  Reused packages are counted.
    pub fn cache_report(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(f) = &self.format {
            let engine = self.plugins.engine.as_str();
            lines.push(match &f.rebuilt {
                None => format!("cache kernel {engine}: reused"),
                Some(why) => format!("cache kernel {engine}: rebuilt ({why})"),
            });
        }
        let mut last: Vec<(&str, &str)> = Vec::new();
        for (name, _, state) in &self.package_caches {
            match last.iter_mut().find(|(n, _)| n == name) {
                // A stale cache read again and stored: the reason is why it was read.
                Some(entry) if state == "stored" && entry.1.starts_with("stale: ") => {}
                Some(entry) => entry.1 = state,
                None => last.push((name, state)),
            }
        }
        let mut reused = 0;
        for (name, state) in last {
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
            // Replayed as far as any run can: the rest has no line at rest to record from.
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
    pub fn short_name(&self, id: FileId) -> &str {
        self.files.get(id as usize).map_or(NO_FILE, |f| f.short.as_str())
    }
    pub fn file_names(&self) -> Vec<String> {
        self.files.iter().map(|f| f.path.clone()).collect()
    }
}

/// How many positions of tokens given back are remembered per file: the
/// window a lookahead's token has to be read again within to still count
/// as the file's.
pub(crate) const RECENT_FILE_SPANS: usize = 64;

/// Records which primitive each of the engine's second spellings copies,
/// so that `\meaning` names the primitive, as it does for a `\let` copy.
fn set_primitive_aliases(env: &mut Env, interner: &mut Interner, engine: crate::project::config::Engine) {
    for (alias, primitive) in crate::engine::builtins::primitive_aliases(engine) {
        env.aliases.insert(interner.intern(alias), interner.intern(primitive));
    }
}

/// A loop head without its content: call site, deciding command, source
/// progress.
pub(crate) type LoopId = (Span, Sym, u64);

#[derive(Debug, Clone)]
pub(crate) enum Frame {
    /// A file being read. `depth` is the group nesting the file started
    /// at, so a group it leaves open can be reported and given up.
    File {
        mouth: Rc<Mouth>,
        package: Option<Sym>,
        depth: usize,
        /// The conditional nesting the file started at, so that one it leaves
        /// open does not govern the rest of the run.
        conds: usize,
        /// Whether `\everyeof` was inserted at its end (etex.ch `eof_seen`).
        eof_seen: bool,
        /// The source progress past a file of several texts: the same
        /// whichever text a path read, so the paths join after it.
        ends_at: Option<u64>,
    },
    /// A token list. One expansion may stand on several: a long argument
    /// is shared, not copied, into its replacement text
    /// ([`substitute_parts`]). Its lowest list is the expansion's own, and
    /// the ones above it are `upper`: their tokens are its tokens, but the
    /// expansion ends with the lowest. `held` is what the list counts in
    /// `held_tokens`: a shared argument counts at its first use only.
    Tokens {
        toks: Rc<[Token]>,
        pos: usize,
        expanding: Option<Sym>,
        held: usize,
        upper: bool,
        /// The conditionals, the innermost group and the assignment count
        /// when it was pushed: what its text opened and wrote lies above.
        at: (usize, u64, u64),
    },
    /// A `\scantokens` pseudo file.  Its characters are tokenized as they
    /// are read, so a catcode change inside it governs the rest of it
    /// (etex.ch `pseudo_input`). `eof` is the `\everyeof` read at its end.
    Pseudo { mouth: Rc<Mouth>, at: Span, eof: Rc<[Token]>, pos: usize },
    /// Tokens a lookahead read and gave back, newest last.  It lives on the
    /// input stack so that a file opened after the lookahead is still read
    /// before them, which is where TeX inserts it.
    Returned(Vec<Token>),
    /// Nothing is read across this: it ends a token list that is being run to
    /// completion on its own, such as an option body or a conditional arm.
    Boundary,
}

/// The input stack (tex.web § 300), its frames shared with the path
/// snapshots that saw them: a snapshot is taken before every command, and
/// copies pointers. A frame is copied only when a command reads on in it
/// while a snapshot still holds it. A file's reader is shared once more, so
/// that copy is small.
#[derive(Debug, Clone, Default)]
pub(crate) struct Input(Vec<Rc<Frame>>, Shapes);

/// Per frame of an [`Input`], the hash of the levels up to it and their
/// number ([`Machine::call_shape_hash`]), for the lowest frames unchanged
/// since: a call hashes the frames above them only. A copy starts without.
#[derive(Debug, Default)]
struct Shapes(std::cell::RefCell<Vec<(u64, usize)>>);

impl Clone for Shapes {
    fn clone(&self) -> Shapes {
        Shapes::default()
    }
}

impl Shapes {
    /// The frames from `frames` on may have changed.
    fn keep(&mut self, frames: usize) {
        self.0.get_mut().truncate(frames);
    }
}

/// Notes the lines `mouth` read to their end: of the user's files, as
/// [`Machine::own_file`] decided at the open (undecided ones are kept).
fn note_lines(out: &mut Analysis, own_files: &[u8], mouth: &mut Mouth) {
    if mouth.lines.is_empty() {
        return;
    }
    let lines = std::mem::take(&mut mouth.lines);
    if own_files.get(usize::from(mouth.file)) != Some(&1) {
        out.facts.note_reads(mouth.file, lines);
    }
}

/// What makes two diagnostics one row: code, place, message, and for an
/// engine error the place in the user's files it came from, so each cause is shown.
pub(crate) fn diag_key(
    code: &'static str,
    span: Span,
    message: &str,
    origin: Option<Span>,
) -> (&'static str, Span, u64) {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    message.hash(&mut hasher);
    if TEX_ERRORS.iter().any(|(c, _)| *c == code) {
        origin.hash(&mut hasher);
    }
    (code, span, hasher.finish())
}

impl Input {
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = &Frame> + ExactSizeIterator {
        self.0.iter().map(|f| &**f)
    }

    pub(crate) fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut Frame> {
        self.1.keep(0);
        self.0.iter_mut().map(Rc::make_mut)
    }

    pub(crate) fn get(&self, i: usize) -> Option<&Frame> {
        self.0.get(i).map(|f| &**f)
    }

    pub(crate) fn last(&self) -> Option<&Frame> {
        self.0.last().map(|f| &**f)
    }

    pub(crate) fn last_mut(&mut self) -> Option<&mut Frame> {
        self.1.keep(self.0.len().saturating_sub(1));
        self.0.last_mut().map(Rc::make_mut)
    }

    pub(crate) fn get_mut(&mut self, i: usize) -> Option<&mut Frame> {
        self.1.keep(i);
        self.0.get_mut(i).map(Rc::make_mut)
    }

    pub(crate) fn push(&mut self, frame: Frame) {
        self.0.push(Rc::new(frame));
    }

    pub(crate) fn push_shared(&mut self, frame: Rc<Frame>) {
        self.0.push(frame);
    }

    /// The top frame, still shared with the states that hold it: a frame
    /// popped is mostly looked at, not changed.
    pub(crate) fn pop(&mut self) -> Option<Rc<Frame>> {
        self.1.keep(self.0.len().saturating_sub(1));
        self.0.pop()
    }
}

impl<'a> IntoIterator for &'a Input {
    type Item = &'a Frame;
    type IntoIter = std::iter::Map<std::slice::Iter<'a, Rc<Frame>>, fn(&Rc<Frame>) -> &Frame>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter().map(|f| &**f)
    }
}

impl FromIterator<Frame> for Input {
    fn from_iter<I: IntoIterator<Item = Frame>>(frames: I) -> Input {
        Input(frames.into_iter().map(Rc::new).collect(), Shapes::default())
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
        self.1.keep(i);
        Rc::make_mut(&mut self.0[i])
    }
}

/// The `\global`, `\long`, `\outer` and `\protected` prefixes waiting to
/// apply to the next definition or assignment. [`Machine::define`] consumes
/// and resets them.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Prefixes {
    pub global: bool,
    pub long: bool,
    pub outer: bool,
    pub protected: bool,
    /// `\immediate`: the next `\write`, `\openout` or `\closeout` acts now
    /// (tex.web § 1375).
    pub immediate: bool,
}

/// How a conditional level ends (tex.web § 489: `if_limit`). [`CondFrame::limit`]
/// holds it while the level is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CondLimit {
    /// The `\else` of this level is still to come.
    Else,
    /// An `\or` or the `\else` of an `\ifcase`.
    Or,
    /// Only `\fi` may still turn up.
    Fi,
}

/// One entry of the condition stack ([`Machine::conds`]), tracking whether
/// `\else` is still to come and whether the branch taken is decided yet.
#[derive(Clone, Debug)]
pub struct CondFrame {
    pub limit: CondLimit,
    /// Whether this level pushed a control dependency.
    pub dep: bool,
    /// Where the `\if…` stood, so that its `\fi` can close the construct.
    pub at: Span,
    /// e-TeX's `\currentiftype`, `None` where satex cannot tell.
    pub kind: Option<i8>,
    /// It stands for any number of such conditionals, none too (a widened
    /// stack).
    pub many: bool,
}

/// tex.web § 305 `scanner_status`: what a scan that meets the end of a
/// file is in the middle of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scanner {
    Normal,
    Skipping,
    Defining,
    /// The macro whose arguments are read: TeX's `warning_index`.
    Matching(Sym),
    Absorbing,
}

/// tex.web § 392 `long_state`: why an argument scan ran away. Only `\par`
/// in a macro that is not `\long` prints "Paragraph ended" (§ 396); an
/// `\outer` token or the file's end set `outer_call` and report their own
/// error (§§ 336-338). `Cut` is satex's own: an argument met a `}` in
/// text a cut left after its `\unknown` ([`Machine::after_cut`]), whose `{`
/// the summarized code may have taken. The call is dropped as TeX's
/// recovery would drop it, but no error is TeX's there.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize)]
pub enum Runaway {
    #[default]
    No,
    Par,
    Outer,
    FileEnded,
    Cut,
    /// tex.web § 398: a token that is not the parameter text's.
    Mismatch,
}

/// One run of [`Machine::drive`]: a main-loop command, or one token of
/// the expanding scan on top of [`Machine::scans`].
#[derive(Clone, Copy)]
pub(crate) enum Unit {
    /// A main-loop command.
    Command,
    /// One token of a body read while expanding (tex.web § 477), which ends
    /// at its `}`. `opened_in` and `gaps` are for `body_lost_its_end`.
    Body { opened_in: Option<FileId>, gaps: u64 },
    /// One token of a list expanded to its end.
    Expand,
    /// One token of the name `\csname` builds (tex.web § 372).
    Name,
    /// A whole ⟨number⟩ scan in one run (`\number`, `\romannumeral`). Arms
    /// that end it in one place join, their values one hull.
    Number,
}

/// The name a `\csname` has built so far ([`Machine::scan_csname_chars`]).
#[derive(Debug)]
pub(crate) struct NameAccum {
    /// The names the joined paths built, each the text before its first
    /// unknown part (once it has one) and the text after its last. The
    /// name is one of them, split again once it is complete.
    pub(crate) names: Vec<(Option<String>, String)>,
    /// Per name, what the one-of tokens and typed digits it read were
    /// narrowed to on the paths that built it ([`Machine::note_took`]):
    /// the split per name narrows them again.
    pub(crate) took: Vec<Took>,
    pub(crate) at: Option<Span>,
    pub(crate) at_written: bool,
    /// How many characters of the name came before the first one the
    /// calling file wrote: what the code put in front of the user's text.
    pub(crate) written_from: Option<usize>,
    pub(crate) files: Vec<FileId>,
    pub(crate) closed: bool,
    pub(crate) stopped: Option<Sym>,
    /// What the unknown parts, and what the names differ in, may hold:
    /// digits make the name the text around a number.
    pub(crate) gap: TextClass,
    /// The typed digits that are its one unknown part.
    pub(crate) number: Option<Sym>,
    /// The `\csname` that reads it: where its choices are made.
    pub(crate) site: Span,
}

impl Clone for NameAccum {
    fn clone(&self) -> NameAccum {
        NameAccum { names: self.names.clone(), took: self.took.clone(), files: self.files.clone(), ..*self }
    }

    /// Into the buffers it has ([`Accum::clone_from`]).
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
            // Room for most names: growing a byte at a time reallocates.
            names: vec![(None, String::with_capacity(NAME_ROOM))],
            took: vec![Took::new()],
            at: None,
            at_written: false,
            written_from: None,
            files: Vec::new(),
            closed: false,
            stopped: None,
            gap: TextClass::EMPTY,
            number: None,
            site: Span::default(),
        }
    }
}

impl NameAccum {
    pub(crate) fn push(&mut self, c: char) {
        for (_, name) in &mut self.names {
            name.push(c);
        }
    }

    /// An unknown part, digits or not: what came before it is the
    /// prefix, and the name goes on after it. Text between two unknown
    /// parts becomes part of the gap.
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

    /// The names as one: what they all begin with, an unknown part, and
    /// what they all end with after it.
    pub(crate) fn collapse(&mut self) {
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
        // What a name has between the shared ends is the gap, too.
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

    /// A token that is one of `texts`: each name goes on with each.
    pub(crate) fn spell(&mut self, texts: &[String]) {
        let (names, took) = (std::mem::take(&mut self.names), std::mem::take(&mut self.took));
        for (i, (prefix, name)) in names.into_iter().enumerate() {
            for t in texts {
                self.names.push((prefix.clone(), format!("{name}{t}")));
                self.took.push(took.get(i).cloned().unwrap_or_default());
            }
        }
    }

    /// Only the name at `i`, with what its paths took.
    pub(crate) fn keep(&mut self, i: usize) -> Option<Took> {
        let one = self.names.get(i)?.clone();
        let took = self.took.get(i).cloned().unwrap_or_default();
        (self.names, self.took) = (vec![one], vec![took.clone()]);
        Some(took)
    }
}

/// Tokens a path narrowed: a one-of token to the texts it still stands
/// for, typed digits to the numbers they still are.
pub(crate) type Took = Vec<(Sym, Narrowed)>;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Narrowed {
    Texts(Rc<[Meaning]>),
    Number(crate::engine::value::Num),
}

/// What two paths that built one name took: the tokens both narrowed,
/// each to what either left.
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

/// A name built around unknown text: its prefix, its suffix, whether the
/// gap is digits, and the number they are when one number.
pub(crate) type Gapped = (String, String, TextClass, Option<Sym>);

/// What an expanding scan has made so far. It goes with the path, so the
/// arms of a choice inside the scan join where they meet again. Older
/// tokens are frozen in shared chunks, so saving a path costs little.
#[derive(Debug, Default)]
pub(crate) struct Accum {
    chunks: Vec<Rc<[Token]>>,
    tail: Vec<Token>,
    /// Braces open inside the body.
    depth: usize,
    /// Those of them its own text opened, not text its expansions made.
    own: usize,
    /// The scan reached its end.
    done: bool,
    /// Set for a name scan, which holds text instead of tokens.
    pub(crate) name: Option<Box<NameAccum>>,
    /// What a [`Unit::Number`] scan read: its value, else its hull.
    pub(crate) number: Option<(Option<i64>, Option<crate::engine::value::Num>)>,
    /// And how it is spelled, where it is known ([`Machine::abs_spell`]).
    pub(crate) spell: Option<crate::engine::exec::Spell>,
    /// The input levels where the scan began: its text is above them.
    base: usize,
    /// The conditionals open where the scan began.
    conds: usize,
    /// A scan of text ([`Unit::Expand`], [`Unit::Body`]), which may end as
    /// a whole in unknown text ([`Machine::end_text_scan`]).
    pub(crate) text: bool,
    /// It ended in unknown text ([`Machine::end_text_scan`]), which stands
    /// for what every path of it makes.
    pub(crate) hole: bool,
    /// Where it holds the expansion of a name a join left paired, and the
    /// name ([`Machine::settle_paired`]).
    pub(crate) paired: Vec<(usize, Sym, Tok)>,
    /// The step it began at: its name over reruns of what it encloses ([`Machine::scan_spent`]).
    born: u64,
}

impl Clone for Accum {
    fn clone(&self) -> Accum {
        let mut copy = Accum::default();
        copy.clone_from(self);
        copy
    }

    /// Into the buffers it has: a path's start is saved before every command
    /// and scan ([`Machine::save_start`]), with every scan open around it.
    fn clone_from(&mut self, o: &Accum) {
        let Accum { chunks, tail, name, spell, paired, .. } = self;
        // An enclosing scan stands still while one inside it runs: the same chunks stay, uncounted.
        if chunks.len() != o.chunks.len() || !chunks.iter().zip(&o.chunks).all(|(a, b)| Rc::ptr_eq(a, b)) {
            chunks.clone_from(&o.chunks);
        }
        tail.clone_from(&o.tail);
        name.clone_from(&o.name);
        spell.clone_from(&o.spell);
        paired.clone_from(&o.paired);
        (self.depth, self.own, self.done, self.number) = (o.depth, o.own, o.done, o.number);
        (self.base, self.conds, self.text, self.hole) = (o.base, o.conds, o.text, o.hole);
        self.born = o.born;
    }
}

impl Accum {
    /// Tokens the tail holds before it is frozen into a chunk. Small, since
    /// every path snapshot clones the tail.
    const CHUNK: usize = 32;

    pub(crate) fn len(&self) -> usize {
        self.chunks.iter().map(|c| c.len()).sum::<usize>() + self.tail.len()
    }

    fn freeze(&mut self) {
        if self.tail.len() >= Self::CHUNK {
            self.chunks.push(Rc::from(std::mem::take(&mut self.tail)));
        }
    }

    /// What it made past `len` tokens, as one `unknown` token.
    pub(crate) fn widen_from(&mut self, len: usize, unknown: Token) {
        self.truncate(len);
        self.tail.push(unknown);
    }

    /// What it made before `len` tokens.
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

    /// An empty name scan.
    pub(crate) fn for_name() -> Accum {
        Accum { name: Some(Box::default()), ..Default::default() }
    }

    /// One built from `toks`, standing as this one does.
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
            hole: self.hole,
            born: self.born,
        }
    }

    /// The name a name scan built: what stands around its unknown part
    /// when it has one.
    /// The name built, or the text around its unknown part and whether
    /// that part is digits.
    pub(crate) fn built(&self) -> Result<String, Gapped> {
        let mut n = self.name.as_deref().cloned().unwrap_or_default();
        n.collapse();
        match n.names.remove(0) {
            (None, name) => Ok(name),
            (Some(prefix), name) => Err((prefix, name, n.gap, n.number.filter(|_| TextClass::DIGIT.contains(n.gap)))),
        }
    }

    /// The names of a name scan that is one of several known names.
    pub(crate) fn spelled(&self) -> Option<Vec<String>> {
        let n = self.name.as_deref()?;
        let mut names: Vec<String> =
            n.names.iter().map(|(p, name)| p.is_none().then(|| name.clone())).collect::<Option<_>>()?;
        names.sort_unstable();
        names.dedup();
        (names.len() > 1).then_some(names)
    }

    /// What a join keeps apart: how deep in braces, and whether it is over.
    pub(crate) fn shape(&self) -> (usize, bool) {
        (self.depth, self.done)
    }
}

/// Where the stack is now: the address of a local.
#[inline(always)]
fn stack_here() -> usize {
    let marker = 0u8;
    std::hint::black_box(std::ptr::addr_of!(marker)) as usize
}

/// Prefix for the names under which registers addressed by number are kept.
const REGISTER: char = '\u{2}';
/// What a register's own name starts with: `\u{2}count3`.
pub const REGISTER_PREFIX: char = REGISTER;

/// A text copied through into an `\edef` body ([`Machine::copy_through`]):
/// whose, where in the body and how long, how much longer it could have
/// been within the limits met, and whether it predates the load recorded.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CopyEvent {
    pub sym: Sym,
    pub at: usize,
    pub len: usize,
    pub room: i64,
    pub fresh: bool,
}

/// Where an `\openin` stream may stand in one text: before line `lo` up
/// to `hi`, [`CLOSED`] past the text.  One text and `lo == hi` is exact.
#[derive(Clone, PartialEq, Eq, Hash, Debug, serde::Serialize)]
pub(crate) struct At {
    pub(crate) lines: Rc<Vec<String>>,
    pub(crate) lo: usize,
    pub(crate) hi: usize,
}

impl At {
    fn exact(lines: Rc<Vec<String>>, at: usize) -> At {
        At { lines, lo: at, hi: at }
    }

    fn closed() -> At {
        At::exact(Rc::new(Vec::new()), CLOSED)
    }

    /// The places it may stand at, each exact: lines up to the text's
    /// end, then closed.
    fn places(&self) -> impl Iterator<Item = At> + '_ {
        let open = (self.lo..=self.hi.min(self.lines.len())).filter(|_| self.lo != CLOSED);
        let open = open.map(|i| At::exact(self.lines.clone(), i));
        open.chain((self.hi == CLOSED).then(At::closed))
    }
}

/// `\openin` streams by number: the texts each may read and where in them
/// it may stand (tex.web § 480).
type Streams = Rc<HashMap<i64, Rc<Vec<At>>>>;

/// The files this run opened with `\openout`, by name: the text written so
/// far, or `None` once what they hold is unknown (a deferred `\write`, an
/// unpinned stream).
/// Names written and what they held then.
type Written = Rc<[(Sym, Option<Binding>)]>;
type Outputs = Rc<HashMap<String, Option<String>>>;
/// A deferred `\openout`, `\write` or `\closeout` (tex.web §§ 1341, 1350-1356),
/// run at the next shipout (§ 1374): the stream is read now, a write's text
/// expanded then (§ 1370). `Lost`: more alternatives than `limits.meaning_set`,
/// any open file may get any lines, the opens and closes held may happen.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum Whatsit {
    Open(Option<i64>, String),
    Write { stream: Option<i64>, text: Rc<[Token]>, span: Span },
    Close(Option<i64>),
    Lost(Vec<Whatsit>),
}

/// The whatsits waiting for the next shipout, one list per alternative the
/// joined paths left (none: nothing waits). A list is persistent: a `\write`
/// appends without copying what saved states share.
type Pending = Rc<Vec<rpds::Vector<Whatsit>>>;

/// `pending` as plain lists, as package caches store and hash them.
pub(crate) fn plain_pending(pending: &Pending) -> Vec<Vec<Whatsit>> {
    pending.iter().map(|alt| alt.iter().cloned().collect()).collect()
}

/// Plain lists as [`Pending`].
pub(crate) fn pending_of(lists: &[Vec<Whatsit>]) -> Pending {
    Rc::new(lists.iter().map(|alt| alt.iter().cloned().collect()).collect())
}

/// The stream a number satex could not pin down names.  `i64::MIN` is past
/// what `scan_int` can give (tex.web § 445), so no source reaches it.
const ANY_STREAM: i64 = i64::MIN;

/// Where a stream known to be closed stands: past lines it does not have,
/// which no open stream is.  Absence says the same, except after a
/// widening, where it only means nothing is known (tex.web § 1275).
const CLOSED: usize = usize::MAX;

/// Whether two paths know the same of the `\openin` streams (tex.web
/// § 480).  The tables are shared, so the pointers usually settle it.
fn same_streams(a: &Streams, b: &Streams) -> bool {
    Rc::ptr_eq(a, b) || a == b
}

/// The join of two stream states (tex.web § 480): a stream keeps the
/// texts either side may read, each with the hull of where it stands
/// (an interval of lines); widened, a place that moved may be anywhere
/// to the text's end.  Past `most` texts, or where one side does not know
/// the stream, it is unknown.
fn join_streams(a: &Streams, b: &Streams, widen: bool, most: usize) -> Streams {
    if same_streams(a, b) {
        return a.clone();
    }
    // A stream absent from a table that was never widened is closed.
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
    for s in 0..16 {
        let texts = state(a, s).zip(state(b, s)).map(|(x, y)| union(x, y)).filter(|t| t.len() <= most);
        match texts {
            Some(texts) => drop(joined.insert(s, Rc::new(texts))),
            None => unknown = true,
        }
    }
    // Widened, a closed stream says so; otherwise absence does.
    match unknown {
        true => drop(joined.insert(ANY_STREAM, Rc::new(Vec::new()))),
        false => joined.retain(|_, t: &mut Rc<Vec<At>>| **t != [At::closed()]),
    }
    Rc::new(joined)
}

/// One struct of per-load fields and its [`Delta`]: what a load changed in
/// each, so a cache stores the change and a replay applies it.
macro_rules! carried {
    ($($(#[$doc:meta])* pub(crate) $field:ident: $ty:ty,)*) => {
        #[derive(Default, Clone)]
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

// Per-load state a package cache stores as part of a load's effect:
// what the load changed is kept and a replay applies it.
carried! {
    /// The switches the document's own files declare (`\newif` and the
    /// like): the ones `satex controls` leaves undecided without a name.
    pub(crate) own_switches: HashSet<Sym>,
    /// Names `\csname` built where the document wrote only part of them.
    pub(crate) foreign_names: HashSet<(Sym, Span)>,
    /// The one-of tokens made ([`Machine::one_of`]): `passes_joined` then,
    /// and whether a path made one again. Its copies may then stand for
    /// different choices, and a split narrows none
    /// ([`Machine::split_one_of_groups`]).
    pub(crate) made: HashMap<Sym, (u32, bool)>,
    /// The name a one-of token was each time read from, with that name's
    /// last write then; `None` once one make had another source. A path
    /// that splits the token keeps the name at the texts it took
    /// ([`Machine::narrow_owner`]).
    pub(crate) owners: HashMap<Sym, Option<(Sym, u64)>>,
    /// How often passes of a loop or recursion were joined.
    pub(crate) passes_joined: u32,
    /// The files the `\read` streams are open on, by stream number.
    pub(crate) stream_paths: HashMap<i64, String>,
    /// The stream a `\read` last took a line from, its line, its length and
    /// the step it was read at: shown under the progress bar while it is read.
    pub(crate) stream_read: Option<(i64, usize, usize, u64)>,
    /// The serial of the last rest made ([`Machine::unknown_text`]).
    pub(crate) rest_serial: u32,
    /// The last control sequence a call took from a project file as an
    /// argument delimiter (tex.web § 392): read, but never run, so it is
    /// not a `file_call` of its own.
    pub(crate) absorbed: Option<Span>,
}

/// The text each path last gave a definition site, by path id, with each
/// text's key, and the distinct texts last joined with their result. The
/// text it held before any of them ran it stands under [`BEFORE_PATHS`].
#[derive(Clone, Default)]
pub(crate) struct SiteRuns {
    runs: Vec<(u64, Option<Rc<MacroDef>>, u64)>,
    joined: Vec<Rc<MacroDef>>,
    every: bool,
    result: Option<Option<Rc<MacroDef>>>,
}

/// No path's id: the paths that have not run a site since they parted.
const BEFORE_PATHS: u64 = u64::MAX;

/// The name of [`Machine::end_template`]: no file can spell it.
const END_TEMPLATE: &str = "\u{2}endtemplate:";

/// Whether two definitions take the same parameters and hold the same text.
fn same_text_def(a: &MacroDef, b: &MacroDef) -> bool {
    a.parameter_text == b.parameter_text && explore::same_text(&a.replacement_text, &b.replacement_text)
}

/// [`same_text_def`], prefixes and where each token was read too: nothing tells them apart.
fn identical_text(a: &MacroDef, b: &MacroDef) -> bool {
    same_text_def(a, b)
        && (a.arg_spec == b.arg_spec && (a.long, a.outer, a.protected) == (b.long, b.outer, b.protected))
        && a.replacement_text.iter().zip(b.replacement_text.iter()).all(|(x, y)| x.span == y.span)
}

/// A hash of a text's tokens, so [`Machine::site_text`] compares in full
/// only texts whose keys are alike.
fn site_key(d: &MacroDef) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    let mut h = crate::engine::tex::NameHash.build_hasher();
    d.parameter_text.items.len().hash(&mut h);
    d.replacement_text.iter().for_each(|t| t.tok.hash(&mut h));
    h.finish()
}

/// Per-load state every cacheable load forgets at its end, read or
/// replayed alike ([`Machine::end_cacheable_load`]).
/// A TFM font's path, and its metrics when they parse.
pub(crate) type FoundFont = (String, Option<Rc<crate::engine::tfm::Metrics>>);

#[derive(Clone, Default)]
pub(crate) struct Scratch {
    /// Each TFM font found this run, by name, with its path: a font is
    /// looked up per character set, and each lookup asks the file system.
    pub(crate) tfm: HashMap<String, Option<FoundFont>>,
    /// The file the last TFM lookup registered: a font's characters look it up again and again.
    pub(crate) tfm_file: Option<FileId>,
    /// The font name text the last lookup read, and the entry of `tfm` for it: the
    /// characters of a font read the same name value again and again.
    pub(crate) tfm_last: Option<(Rc<[crate::engine::tex::Token]>, Option<FoundFont>)>,
    /// A widened conditional's code may leave text past the value being scanned.
    pub(crate) scan_left: bool,
    /// The call whose arguments are being read, and the typed rests each
    /// call site put back after taking a delimiter to end inside unknown
    /// text ([`Machine::unread_rest`]): the same site meeting its own rest
    /// again (a recursion that peels it) forks as one loop head per pair.
    pub(crate) arg_site: Option<Span>,
    /// Splits made now leave the input at different places on their arms,
    /// which no one path covers: a hot site does not refuse them
    /// ([`Machine::needed`]).
    pub(crate) fork_needed: bool,
    /// The name the one-of token being made is read from ([`Carried::owners`]).
    pub(crate) owning: Option<(Sym, u64)>,
    /// The macro being called goes by a name of unknown spelling.
    pub(crate) family_call: bool,
    /// The undelimited parameters of the macro whose arguments are read
    /// that it puts back together ([`Machine::rejoined_params`]), and
    /// whether the one read now is such.
    pub(crate) rejoined: (u32, bool),
    /// The test just read a box whose kind the run does not know: its arms
    /// rest on contents the run cannot see.
    pub(crate) blind_box: bool,
    /// The arm [`Machine::branch`] gave last was assumed (`page-one-arm`), no path parted.
    pub(crate) assumed_arm: bool,
    pub(crate) split_rests: HashMap<(Span, Tok), u16>,
    /// The marks of one-of arguments used more than once
    /// ([`Machine::mark_one_choice`]).
    pub(crate) one_choice: HashSet<(Span, Tok)>,
    /// Where a region's effect summary stands for the unknown text it left
    /// (a recursion cut: its widened fixpoint holds every deeper level's
    /// writes), so running that text adds nothing. Elsewhere unknown text
    /// runs under a reported assumption.
    pub(crate) summarized: HashSet<Span>,
    /// Per loop identity, across drives: how often it was summarized, and
    /// how often it was entered afresh (capped in explore.rs).
    pub(crate) loop_summaries: HashMap<LoopId, (u32, u32)>,
    /// Per loop point: how often a call met in a copy of its caller's text (an enclosing
    /// loop's next pass replays it) counted as another call ([`Machine::loop_head`]).
    pub(crate) loop_copies: HashMap<LoopId, u32>,
    /// The loops this path continues the summary of: never dropped as
    /// their re-entry.
    pub(crate) summary_of: Rc<Vec<LoopId>>,
    /// Per loop, what this path's last pass began with
    /// ([`Machine::pass_bound`]).
    pub(crate) loop_bounds: Rc<Vec<(LoopId, Option<u64>)>>,
    /// Loops cut with no path waiting since source was last read: the source
    /// progress, each head with the text left to read there, and how often
    /// one was met again ([`Machine::end_covered`]).
    pub(crate) recut: Option<Recut>,
    /// The gap that has now been met `limits.repeat_failures` times at one
    /// place: said at the next step.
    pub(crate) repeat_cut: Option<(&'static str, Span)>,
    /// `gaps_raised` and `approximations` when each open conditional's test
    /// was read, by its frame's level on the stack and its `\if…`
    /// ([`Machine::skip_unsure`]). Two live frames on one key (paths, a
    /// test nesting itself) that differ: [`UNSURE`].
    pub(crate) cond_gaps: LookupMap<(usize, Span), (u64, u64)>,
    /// Per definition fact run by a path besides the first, the text each
    /// path last gave it, by [`Machine::path_id`].
    pub(crate) site_texts: HashMap<usize, SiteRuns>,
    /// The families of names built from unknown digits whose number's own
    /// name was defined ([`Machine::unknown_name_token`]).
    pub(crate) numbered: Vec<Sym>,
    /// The typed numbers a read split into digit arms, with how many
    /// ([`Machine::digit_arms`]): paths apart on one join late.
    pub(crate) split_digits: HashMap<Sym, usize>,
    /// The typed digits `\the` gave per count register, last write and
    /// interval ([`Machine::register_digits`]).
    pub(crate) read_digits: HashMap<(Sym, u64, i64, i64), Sym>,
    /// Those typed digits back to their register and its last write then.
    pub(crate) digits_of_reg: HashMap<Sym, (Sym, u64)>,
    /// How often satex approximated so far: a limitation reported, a
    /// widening, unknown text made. Only monotone.
    pub(crate) approximations: u64,
    /// The number being scanned names a box register.
    pub(crate) box_number: bool,
    /// [`Scratch::approximations`] when the main loop took its command.
    pub(crate) approximations_at_command: u64,
    /// A file ended while a conditional's text was skipped (tex.web § 336).
    pub(crate) skip_ended: bool,
}

/// The interned names sorted by their text and by their reversed text: a
/// family of names (`prefix…suffix`) is found without a sweep over all.
/// Names are only appended, so it catches up with the new ones; a rebuilt
/// interner (other text at its last indexed place) is indexed afresh.
#[derive(Default)]
pub(crate) struct NameIndex {
    last: Option<Rc<str>>,
    covered: usize,
    forward: std::collections::BTreeSet<(Rc<str>, u32)>,
    backward: std::collections::BTreeSet<(Box<[u8]>, u32)>,
}

/// Character ranges of set text, as a box register holds them.
pub(crate) type CharRanges = Vec<(u32, u32)>;

/// The interpreter itself: reads [`Token`]s from the input stack, expands
/// macros, executes primitives, changes [`Env`] and [`CatcodeTable`], and
/// records what it saw into [`Analysis`].
#[derive(Clone)]
pub struct Machine<'a> {
    /// The settings in force: the run's, or what a `%\satex@configure`
    /// changed of them ([`Machine::settings_scopes`]).
    pub cfg: std::borrow::Cow<'a, Config>,
    /// The run's settings, before any `%\satex@configure`.
    pub(crate) base_cfg: &'a Config,
    /// The settings and limits each group a `%\satex@configure` changed
    /// them in restores at its end, with that group's depth.
    pub(crate) settings_scopes: Vec<(usize, std::borrow::Cow<'a, Config>, crate::project::config::Limits)>,
    /// What a load changes that its cache carries.
    pub(crate) carried: Carried,
    /// What every cacheable load forgets at its end.
    pub(crate) scratch: Scratch,
    /// The precision limits in force: `cfg.limits` until [`Machine::degrade`]
    /// lowers them.
    pub(crate) limits: crate::project::config::Limits,
    /// Where and why the precision limits were first lowered, reported at
    /// the end.
    degraded_at: Option<(&'static str, Span)>,
    /// How often the precision limits were halved (`precision-degraded`):
    /// 0 for full precision.
    pub(crate) pressure: u8,
    /// The last language's patterns [`crate::engine::hyph`] parsed, by their text.
    pub(crate) hyph_cache: Option<(Rc<[Token]>, Rc<crate::engine::hyph::Patterns>)>,
    /// The one-of tokens a walk into their texts is inside of ([`Machine::one_of_nested`]).
    pub(crate) one_of_open: explore::Open,
    /// The interned names sorted forwards and backwards ([`Machine::bound_shaped`]).
    pub(crate) name_index: Rc<std::cell::RefCell<NameIndex>>,
    /// The paragraphs' recorded item lists, for the line breaker.
    pub(crate) kp: crate::engine::linebreak::Arena,
    pub out: Analysis,
    pub env: Env,
    pub catcodes: CatcodeTable,
    /// LuaTeX's catcode tables and what the Lua chunks read.
    pub lua: crate::plugins::lua::Lua,
    /// `\endlinechar`, which expl3 changes.
    pub(crate) end_line: EndLineChar,
    input: Input,
    pub prefixes: Prefixes,
    /// tex.web § 1269 (`after_token`): the one token `\afterassignment`
    /// holds until the next assignment is complete.  A second
    /// `\afterassignment` before that assignment overwrites it.
    pub after_assignment: Option<Token>,
    /// tex.web § 389 (`long_state`): whether the macro whose arguments are
    /// being read was declared `\long`, and so may have `\par` in them.
    /// Outside a macro call nothing is restricted.
    long_argument: bool,
    /// Set when the argument scan ran away (tex.web § 396), which abandons the call.
    runaway: Runaway,
    /// Set when an argument scan was abandoned: the call did not get the
    /// argument it was written for, so a loop around it is not converging.
    scan_abandoned: bool,
    /// Where an unknown-text token stood for one character, and which.
    unknown_chars: HashMap<Span, char>,
    pub cds: Rc<Vec<ControlDep>>,
    /// The undecided conditional arm that parted this path from the others
    /// still apart from it: text it sets is that arm's.
    pub(crate) parted_by: Option<ControlDep>,
    /// The conditionals being read, innermost last (tex.web § 489).
    pub conds: Rc<Vec<CondFrame>>,
    /// For each conditional whose test is still being read, how many levels
    /// stood below it: its level's `if_limit` is `if_code` (tex.web § 489).
    pub testing: Vec<usize>,
    /// The `\currentiftype` of each conditional whose test is being read.
    pub testing_kind: Vec<Option<i8>>,
    /// Environments declared verbatim while the run went on, beside the ones
    /// the configuration names: `\newtcblisting` makes one.
    pub verbatim_environments: crate::fixed::HashSet<String>,
    /// The innermost sectioning unit seen so far.  The interpreter runs in
    /// document order, so the last `\section`-family occurrence is the one
    /// everything recorded after it stands in.
    section: Option<Rc<str>>,
    /// `\openin` streams: the lines each one still has to give.
    streams: Streams,
    /// How often the streams were read or written: a package recording
    /// that never moved it leaves its cache's stream key open.
    pub(super) streams_used: std::cell::Cell<u64>,
    /// How often a stream was set, and the count at each stream's last setting.
    stream_writes: u64,
    streams_written: Rc<HashMap<i64, u64>>,
    /// What this run has written to its `\openout` files.
    pub(crate) outputs: Outputs,
    pending: Pending,
    /// The `\usedir` of a docstrip batch file: where what it generates next
    /// belongs in a distribution's tree.
    pub docstrip_dir: Option<String>,
    /// Whether the docstrip commands are the ones satex models.
    docstrip: bool,
    /// The main file's text where a document made for it loads it (`load.alone`), and the
    /// calls that load is made within: none of them is the file's own while it is read.
    alone: Option<(Rc<str>, Calls)>,
    /// Names whose modeled meaning stands whatever a file defines: interfaces
    /// satex implements itself because their own definition is written in a
    /// dialect it would have to typeset to follow.
    pinned: crate::fixed::HashSet<Sym>,
    /// The macro whose replacement text is currently being read.
    within: Calls,
    /// Environments open on this path, outermost first (`document` excluded:
    /// `document_depth` already answers that axis). What `explain` reads to
    /// tell a definition made inside `enumerate` from one made outside.
    pub(crate) env_stack: Rc<Vec<Sym>>,
    pub(crate) quantity: crate::analysis::observe::Quantities,
    /// Whether something that is not a character was digested since the
    /// last one, so the next breaks the word (tex.web § 1034).
    pub(crate) text_broken: bool,
    /// The character ranges of the text each box register holds.
    pub(crate) box_chars: crate::fixed::HashMap<i64, CharRanges>,
    /// `box_chars` entries a local `\setbox` saved: the group depth, the register and its old ranges
    /// (tex.web § 283 `unsave` puts them back).
    pub(crate) box_saves: Vec<(usize, i64, Option<CharRanges>)>,
    /// How many characters were set when a box register was last used or set while paths
    /// parted, or through a number not known: text set before may be held where satex cannot see.
    pub(crate) box_inexact: u32,
    /// The ranges of the box the last fetch took, until it is used.
    pub(crate) fetched: Vec<(u32, u32)>,
    /// Ranges of boxes used inside a box that is not placed yet.
    pub(crate) carried_chars: Vec<(u32, u32)>,
    /// Ranges of boxes set into a register, disjoint and ascending: a box
    /// enclosing them carries them only if the register is used in it.
    pub(crate) aside: Vec<(u32, u32)>,
    /// A `^` or `_` waiting for its script: whether a superscript.
    pub(crate) script_pending: Option<bool>,
    /// The command (`^`, `_`, `\mathaccent`, …) whose math operand comes next
    /// (tex.web § 1151 `scan_math`), at its place.
    pub(crate) math_operand: Option<Span>,
    /// The group depths of the `{…}` scripts open, innermost last.
    pub(crate) script_groups: Vec<usize>,
    /// What a shorthand definition's name meant before § 1224 made it
    /// `\relax` for the number scan, for [`Machine::define`].
    pub(crate) redefines_hint: Option<(Sym, (bool, bool))>,
    /// See [`crate::analysis::facts::Spot::apart`].
    pub(crate) text_apart: bool,
    /// What was drawn since the last character: the next box placed with characters stands
    /// on it ([`crate::analysis::facts::Text::backgrounds`]).
    pub(crate) text_fill: Option<crate::analysis::observe::Fill>,
    /// The macro whose expansion the last token read came from. A list
    /// pushed or given back while it is processed keeps it.  `None`: a file.
    source: Option<Sym>,
    /// Package context: the name and the options it was given.
    packages: Rc<Vec<(Sym, Vec<String>)>>,
    /// `out.steps` when the outermost package load began.
    load_start: Option<u64>,
    /// How often each control sequence is currently being expanded.
    pub(crate) expanding: Vec<u16>,
    pub loaded: Rc<Vec<String>>,
    /// Options given to `\documentclass`, which packages also see.
    pub class_options: Vec<String>,
    /// The load whose `\Provides…` line has not been seen yet.
    identifying: Option<usize>,
    base: PathBuf,
    resolver: Resolver,
    pub(crate) file_depth: u16,
    /// Arms the running command takes at its choices, each with the number
    /// of arms the run it repeats met there ([`Machine::branch`]).
    script: Vec<(usize, usize)>,
    /// The choices the running command met.
    choices: Vec<Choice>,
    /// Runs of the running command so far.
    runs: usize,
    /// Commands run under [`Machine::drive`], which can run them again.
    replayable: bool,
    /// What one run of [`Machine::drive`] is.
    pub(crate) unit: Unit,
    /// The innermost drive runs one path: a scan steps on through its
    /// tokens until one of them makes a choice.
    pub(crate) lone: bool,
    /// Expanding scans in flight, innermost last.
    pub(crate) scans: Vec<Accum>,
    /// The running command's path is no run of the document: its arm does
    /// not exist, or it was refuted.
    infeasible: bool,
    /// Its arm did not exist, nor does any later one ([`Machine::no_arm`]): a
    /// refuted arm ([`Machine::refute`]) leaves the later arms to be run.
    absent: bool,
    /// The running path ended as a run of its own ([`Machine::end_path`]).
    ended_run: bool,
    /// What the running command changed of the counters in [`Undo`].
    undo: Vec<Undo>,
    /// Where in `undo` the innermost running command began ([`Machine::explore`]).
    undo_mark: usize,
    /// Up to where `undo` holds no save of a site's first fields alone ([`Machine::keep_site_rests`]).
    undo_kept: usize,
    /// Paths waiting in the innermost drive, for progress reports.
    waiting: usize,
    /// The expansion that carries a loop whose body met a state it was in
    /// before: cut at its next call.
    loop_cut: Option<Sym>,
    /// The body the fast path expanded last, the assignment count then, and how often in a
    /// row it met both again without reading a token ([`Machine::expand_concrete`]).
    fast_loop: (usize, u64, u32),
    /// Dev mode: the waiting paths it was taken at, and why they stay apart.
    apart: Option<(usize, Rc<str>)>,
    /// A path ended while others went on: what the run does from then on
    /// happens only in some runs.
    parted: bool,
    /// The abstract number a scan just read from a register whose value
    /// is not known (a [`crate::engine::value::Value::Num`]): what a test compares
    /// by interval, and an assignment stores.  With it, the register read
    /// as the whole value and a test on it narrows it on each arm.
    pub(crate) abs: Option<crate::engine::value::Num>,
    /// [`Machine::abs`]'s exact members, while a join left it few of them
    /// (the set lift): `\advance`/`\multiply`/`\divide`, `\ifnum`/`\ifodd`
    /// and `\numexpr` apply the operation member by member before falling
    /// back to the interval. Always set or cleared together with `abs`.
    pub(crate) abs_exact: Option<Vec<i64>>,
    /// Whether the constant the last digit scan read is odd, when its
    /// value is unknown but its last digit is not (`?14` is even).
    pub(crate) abs_odd: Option<bool>,
    /// Whether the run said the dependency graph is full.
    graph_full_noted: bool,
    /// [`Machine::abs`] as the few intervals it is the hull of, when an
    /// expression left a set of them (`\numexpr` past its range is 0, not
    /// every number down to 0). Only the number scan that read it may
    /// leave it: [`Machine::scan_int`] clears it first.
    pub(crate) abs_parts: Option<Vec<crate::engine::value::Num>>,
    /// The register that interval was read from, what quantity it is, and
    /// what was added to it (`\numexpr x-10`).
    pub(crate) abs_from: Option<crate::engine::exec::From>,
    /// The last number scan read exactly one integer quantity, known as an expression over
    /// the leaves of the load being recorded ([`crate::engine::env::Scanned`]). Its
    /// consumer keeps the expression or leaves the exact read the scan logged.
    pub(crate) amb: Option<crate::engine::env::Scanned>,
    /// What the number scan under way prepared for the slot its first token names
    /// ([`crate::engine::env::Env::scanning`]), for the read of that slot to complete.
    pub(crate) amb_base: Option<(Sym, crate::engine::env::Scanned)>,
    pub(crate) abs_whole: bool,
    /// How the constant [`Machine::abs`] was read from is spelled: digits,
    /// then typed digits, so `\number` prints both, not a fresh number of
    /// their hull. Tagged with the [`Machine::scan_int`] that owns it.
    pub(crate) abs_spell: Option<(u64, crate::engine::exec::Spell)>,
    /// The innermost [`Machine::scan_int`] running, and the last one begun.
    pub(crate) spell_owner: (u64, u64),
    /// Typed digits read as one argument ([`Machine::read_undelimited`]):
    /// a macro is assumed to put them back together whole.
    pub(crate) read_whole: HashSet<Sym>,
    /// The operands a traced numeric test compared (`1900 = 1900`), for its branch step.
    pub(crate) compared: Option<String>,
    /// A unit's value over an interval of numbers (see `scan_units`).
    pub(crate) ranged: Option<crate::engine::value::Num>,
    /// An undecided `\ifnum`/`\ifdim` of such a register against a known
    /// number: the register, its quantity, its interval, the relation and
    /// the bound, from which each arm learns.
    #[allow(clippy::type_complexity)]
    pub(crate) narrowing: Option<crate::engine::exec::Narrowing>,
    /// Where each diagnostic was first raised, by code, place and message
    /// hash, so that a repeat is counted and not stored again.
    pub(crate) diag_seen: crate::fixed::LookupMap<(&'static str, Span, u64), usize>,
    /// The row of every raise, in order: a run's raises are a range of it.
    /// Raises before [`Machine::diag_raised_base`] no range reaches any more
    /// are dropped ([`Machine::trim_raised`]), so the log is bounded by what
    /// runs in flight raised, not by the length of the document.
    diag_raised: Vec<usize>,
    /// How many raises were dropped from the front of `diag_raised`.
    diag_raised_base: usize,
    /// Where each run in flight began in `diag_raised`, innermost last.
    raise_marks: Vec<usize>,
    /// Per row, where it was last put in `diag_raised`: a row raised again
    /// in the innermost run in flight is not logged again ([`Machine::log_raise`]).
    row_logged_at: Vec<usize>,
    /// The row the last raise counted into.
    last_raised: usize,
    /// Per row, its raises on paths not refuted ([`Machine::retract`]).
    diag_live: Vec<u32>,
    pub(crate) halted: bool,
    /// A missing package or class was just reported: its prompt skips it.
    pub(crate) missing_prompt: bool,
    /// The group depth a punctuation character's letter status first changed
    /// at: group ends from there may restore it ([`Machine::letters`]).
    letters_depth: Option<usize>,
    /// Replaces `Config::max_steps` while the format is being read.
    budget: Option<u64>,
    /// Lines in `latex.ltx`, while it is being interpreted: the denominator
    /// for the progress bar `report_progress` draws. 0 outside a build.
    /// The step of the last undecided choice: only a loop that made one since
    /// it last read input can be stalled. Code that decides everything runs
    /// as TeX runs it, however long.
    /// Where the run last read further into the source than before.
    region: Region,
    guard: LineGuard,
    /// Rust-level scans in flight: the live input depth each began at,
    /// whether a cut since dropped the text it began in, and the token
    /// read last as it began ([`Machine::read_at`]).
    scan_starts: Vec<(usize, bool, Span)>,
    /// A cut dropped the text a scan in flight began in: every reader but
    /// the main loop finds the input ended until it reads the file again.
    scan_cut: bool,
    /// A choice inside the text scan at this index of [`Machine::scans`]
    /// was refused: every reader finds the input ended until that scan's
    /// step ends ([`Machine::end_text_scan`]).
    pub(crate) scan_stop: Option<usize>,
    /// What the conditional being widened skipped, to do what its arms
    /// may do ([`Machine::may_run`]).
    pub(crate) skip_log: Option<Vec<Token>>,
    /// Lines the kernel and package caches stood for instead of reading.
    pub(crate) cached_lines: u64,
    /// The step count at which the progress bar is drawn next. Per machine,
    /// so a run samples its lines at the same steps whatever ran before it.
    pub(crate) progress_next: u64,
    /// The furthest line the progress bar saw read in each file, and by
    /// `\read` in each data file. Display only: no analysis state, so a run
    /// gives the same result however often the bar is drawn.
    pub(crate) lines_seen: HashMap<FileId, u32>,
    pub(crate) stream_lines: HashMap<String, u64>,
    /// While the format builds: its file's input frame.
    format_progress: Option<usize>,
    /// While the kernel builds: its graph is dropped and its calls are replayed from the
    /// installed format once it ends ([`Machine::replay_calls`]), so none is recorded on the way.
    /// What only a document's run reads is not read meanwhile ([`Machine::kernel_keys`]).
    pub(crate) building_kernel: bool,
    /// Tokens the input stack currently holds, so that deep nesting of large
    /// replacement texts cannot grow without bound.
    held_tokens: usize,
    /// tex.web § 309 `align_state`: the explicit `{` read less the `}`,
    /// whatever reads them (§§ 347, 357) and less what goes back (§ 325).
    /// A cell's `&` or `\cr` read where it is as at the cell's start ends
    /// the cell there (§ 342): [`Machine::template_end_read`].
    pub(crate) align_state: i64,
    /// The `align_state` the cell being read began with, while its `v`
    /// part is still to come: where a read may end the cell.
    pub(crate) cell_base: Option<i64>,
    /// tex.web § 358: the token the last read took from behind a
    /// `\noexpand` marker (`frozen_dont_expand`), which the gullet then treats
    /// as `\relax` with `no_expand_flag`, however it is defined.
    pub(crate) noexpanded: Option<Token>,
    /// Where the token read last stands: what a scan beginning now was
    /// opened by ([`Machine::scan_begin`]).
    read_at: Span,
    /// The call whose arguments are being read: its code is the library's
    /// where the call stands in a file not the project's.
    pub(crate) reading: Option<Span>,
    /// LuaTeX's `\lastnamedcs`: the name the last `\csname`,
    /// `\begincsname` or `\ifcsname` built.
    pub(crate) last_named_cs: Option<Sym>,
    /// The last `\csname` scan's user text: how many characters came before
    /// it and where it stands ([`crate::analysis::observe::slot`]).
    pub(crate) name_slot: Option<(usize, Span)>,
    /// What `observed_font_state` needs to stamp every character with its
    /// font without resolving the state again.
    pub(crate) font_watch: FontWatch,
    /// The marker `\noexpand` puts in front of the token it guards.
    pub(crate) dont_expand: Sym,
    /// `\par`: every token of an argument that is not `\long` is compared with it.
    pub(crate) par: Sym,
    /// `\endtemplate`, the token a cell's `v` part ends in (tex.web § 780):
    /// it stands in front of the `&` or `\cr` given back behind that part.
    pub(crate) end_template: Sym,
    /// A token standing for text satex cannot know, such as what
    /// `\pdfuniformdeviate` expands to: it has an unknown meaning, so a
    /// value scanned from it is unknown, and so is text built with it.
    pub(crate) unknown: Sym,
    /// Where an undelimited parameter read unknown text: the scan's place
    /// in the input is not known from there on, so the next delimited scan
    /// starts fuzzy (see [`Machine::read_delimited`]).
    scan_fuzzy: Option<Span>,
    /// The last delimited scan ended at its delimiter, read from the input.
    delimiter_met: bool,
    /// A scan of this call's arguments took the arm where unknown text
    /// holds no delimiter: a runaway after it refutes that arm.
    arm_assumed: bool,
    /// Recorded runs per call ([`calls`]).
    call_runs: crate::fixed::HotMap<calls::CallKey, Rc<calls::CallRuns>>,
    /// Kept effects of calls, by code and arguments ([`calls`]).
    memos: LookupMap<u64, Vec<Rc<calls::Memo>>>,
    memo_codes: LookupMap<u64, calls::MemoCode>,
    /// Keys of calls met once ([`calls`]).
    memo_seen: crate::fixed::LookupSet<u64>,
    /// The kept effects of the build run before ([`calls::MemoCarry`]).
    memo_carry: Option<Rc<calls::MemoCarry>>,
    /// Why kept effects of the run before did not stand, by [`calls::MISFITS`].
    pub(crate) memo_misses: [u64; calls::MISFITS.len()],
    /// What the kept effects hold, about ([`calls::Memo::bytes`]).
    memo_bytes: usize,
    /// A hit that `limits.call_memo_verify` runs for real, compared at its end.
    memo_verify: Option<(Rc<calls::Memo>, Sym)>,
    /// Occurrences recorded calls said again, each already said ([`calls`]).
    memo_said: Vec<(OccKind, String, Span)>,
    /// Sites recorded calls met, once per use: a replay needs and counts them again ([`calls::Use`]).
    memo_uses: Vec<calls::Use>,
    /// How many uses were dropped from the front of `memo_uses`: the ones
    /// before every open recording began ([`Machine::set_memo_floor`]).
    memo_uses_base: usize,
    /// Changes outside the slots no kept effect replays: boxes' text,
    /// outputs, streams, reads of the clock, the generator, the input line.
    pub(crate) side_effects: u64,
    /// Unknown values given a name of their own so far ([`Machine::digits_in`], a rest of
    /// unknown text): a kept effect that named one stands for that value alone.
    pub(crate) mints: u64,
    /// Lines written to output files (not the terminal or log): a call that
    /// wrote one is no summary of its name writes.
    pub(crate) file_writes: u64,
    /// Calls being recorded, innermost last.
    call_recs: Rc<Vec<Rc<calls::CallRec>>>,
    /// Undecided choices this path made: a call's own are those since its record.
    learn_forks: u64,
    guard_seen: GuardSeen,
    /// This path ran `\end` (tex.web § 1054), not off the end of its input.
    pub(crate) job_ended: bool,
    /// Where a scan library code opened on this path ran on to the end of
    /// the main file: the run's end there is the analysis', not the
    /// document's. Per path: a refuted path takes it along.
    pub(crate) ran_off: Option<Span>,
    /// Which path runs: each run of a command past its first is a new one.
    pub(crate) path_id: u64,
    /// The last path id handed out.
    pub(crate) path_ids: u64,
    /// The step count the budget was last checked at. A distance, not a
    /// multiple: a read can step onto a multiple the charge then passes.
    checked_at: u64,
    /// Map entries walked and not yet charged to a line: path work between
    /// steps, `limits.walk_per_step` of them one step ([`Machine::charge`]).
    walked: u64,
    /// The cacheable package or class being loaded: its end forgets what a
    /// replay of it would not bring ([`Machine::end_cacheable_load`]).
    cacheable_load: Option<FileId>,
    /// A nested load served whole inside a recording, and the recorded load its end hands
    /// back to ([`Machine::open_package`]).
    pub(super) served_inside: Option<(FileId, FileId)>,
    /// The outermost cacheable load and the lock other processes building
    /// its cache wait on, until its file closes ([`crate::caches::format::build_lock`]).
    building: Option<(FileId, Rc<crate::caches::format::BuildLock>)>,
    /// A paragraph just ended and no space followed it yet: a `\penalty`
    /// of 10000 now keeps it with what comes next ([`crate::analysis::facts::Text::kept`]).
    pub(crate) par_kept: bool,
    /// The spaces outside package code whose glue no material followed yet on its list.
    pub(crate) open_spaces: Vec<Span>,
    /// The open space an `\unskip` took last: glue appended next is it put back,
    /// as LaTeX's `\sw@slant` does around an italic correction.
    pub(crate) taken_space: Option<Span>,
    /// Digits satex does not know, such as `\the\count0` of an unknown
    /// count: unknown text to a scan, but character tokens of category 12
    /// to `\ifx`, `\if`, `\ifcat`, `\let` and `\futurelet` (their
    /// meaning is [`UNKNOWN_CHAR`](crate::engine::tex::UNKNOWN_CHAR)).
    pub(crate) unknown_digits: Sym,
    /// Unknown digits that may be none: what is left of unknown digits
    /// once one of them was taken as a token.
    pub(crate) unknown_more: Sym,
    /// The names of typed unknown text ([`Machine::unknown_text`]), one
    /// per class and lower bound, once made: widening at a loop head names
    /// them without the interner.
    typed_syms: Option<Rc<[Sym]>>,
    /// The interned names of expl3 constants (`\c_zero_fp`) and how many
    /// names were looked at for them ([`Machine::kind_shape`]).
    kind_constants: (u32, Vec<Sym>),
    /// Typed names an env call made, interned by [`Machine::mint`].
    pub(crate) minted: std::cell::RefCell<Vec<String>>,
    /// The `edef_depth` of the expansion that makes a definition's
    /// replacement text: what `\the` and `\unexpanded` give it is stored as
    /// it stands (tex.web § 478), so a `#` among it is no parameter.
    def_body_depth: Option<usize>,
    /// Fact index by source site and package, so that re-analyzing a file
    /// does not duplicate what it observed. Packages running one kernel site
    /// (`\DeclareOption*`'s `\edef\default@ds`) each keep their own fact.
    definition_sites: crate::fixed::SharedMap<(Span, Sym, Option<Sym>), usize>,
    /// The one-of tokens of joined definition facts, with their texts: bound only
    /// when the run ends ([`Machine::conclude`]), so no path meets them.
    site_one_ofs: crate::fixed::SharedMap<Sym, Rc<[Rc<MacroDef>]>>,
    /// Persistent, so a checkpoint or a fork shares it instead of copying it.
    expansion_sites: crate::fixed::HotMap<(Span, Sym), Site>,
    /// Per site, the names written in the round before its last expansion
    /// and what they held then, under [`Site::assigned`] of that one.
    site_writes: crate::fixed::LookupMap<(Span, Sym), (u64, Written)>,
    /// Hashes of input lists' pending heads, by list and position: a deep
    /// input below a call is hashed once, not at every call.
    shape_memo: std::cell::RefCell<Vec<ShapeSlot>>,
    /// A put-back frame read out, kept to hold the next put-back.
    spare_frame: Option<Rc<Frame>>,
    /// A token list's frame read out, emptied, to hold the next pushed one
    /// ([`Machine::push_frame`]).
    spare_box: Option<Rc<Frame>>,
    /// Unused start states, one per drive nesting level, newest last: the next
    /// command's at that level is written over it ([`Machine::save_start`]).
    spare_start: Spare,
    /// Each evaluated conditional's fact, by its `\if…`.
    cond_sites: crate::fixed::LookupMap<Span, usize>,
    /// Tokens taken from a file so far: the measure of progress through the
    /// source that tells a loop from a helper called again further down.
    source_progress: u64,
    /// Output routines fired so far: a loop met again across one is page
    /// construction's.
    pub(crate) pages: u64,
    /// The assignment count when the document's own text was last read:
    /// a list entered before it called that text, and reads on past a cut.
    doc_mark: u64,
    /// Of those, lines read by `\read`: a path's place in the source
    /// leaves them out, as it does the stream position ([`Streams`]).
    lines_read: u64,
    /// The call being described right now: a control sequence taken
    /// straight from a file, where it stood, and the arguments read since
    /// from that same file. Arguments a macro's body reads from itself
    /// don't count, so `\section*[short]{title}` comes out of `\@ifstar`
    /// and friends without naming them.
    call_shape: Option<Rc<(Sym, Span, String, usize)>>,
    /// How deep the run is inside an `\edef` body: a conditional there makes
    /// text, not definitions, so it is resolved to one arm rather than
    /// analyzed arm by arm, which would reach past the body.
    pub edef_depth: usize,
    /// The name an `\edef` body being scanned defines, and the depth the
    /// body is scanned at: its own text met there is copied through.
    pub(crate) copy_target: Option<(Sym, usize)>,
    /// Texts copied through into the bodies being scanned.
    pub(crate) copies: Vec<CopyEvent>,
    /// Parts of the `\edef` bodies being scanned that stand for a value the recorded load
    /// only passes on ([`crate::engine::env::Hole`]): kept by the definition or read exactly.
    pub(crate) holes: Vec<crate::engine::env::Hole>,
    /// How many value scans (⟨number⟩, ⟨dimen⟩, ⟨glue⟩) are running, and
    /// whether one of them met a condition it could not decide: the arms of
    /// such a condition are operands, so one is read and the value is
    /// unknown, rather than the others running as commands.
    pub scanning: usize,
    pub scan_undecided: bool,
    /// Gaps already reported, so one unmodeled name is named once.
    pub(crate) gaps: HashSet<(&'static str, Sym)>,
    /// Whether the current expansion is building a PDF string, where even a
    /// robust command is expanded: that is why hyperref needs
    /// `\texorpdfstring` at all (hyperref manual, "Special characters").
    pdf_string: bool,
    /// The file the token just read came from, or `None` when it came from a
    /// macro body.
    pub(crate) last_file: Option<FileId>,
    /// Tokens the document's run has read: what `--steps` counts, the
    /// first token being step 0.
    read: u64,
    /// Files code that may have run (a widened conditional's arms) could
    /// have ended with `\endinput`: what they hold after is not certain.
    may_have_ended: HashSet<FileId>,
    /// Where the file tokens given back and not yet read again stood.
    recent_file_spans: Vec<Span>,
    /// The last control sequence taken straight from a file, and where it
    /// stood: the call everything its expansion does is part of.
    pub file_call: Option<(Sym, Span)>,
    /// `\XC@definec@lor` calls by color name ([`crate::analysis::observe::ColorSpecs`]).
    pub(crate) color_specs: crate::analysis::observe::ColorSpecs,
    /// The last control sequence run whose token stands in a project file,
    /// a macro body of the project's included: where its own text put what
    /// the call `file_call` does.
    project_site: Option<Span>,
    /// The control sequence run last at [`Machine::project_site`]'s kind of
    /// spot: the call the project's own text made, as it wrote it.
    project_call: Option<(Sym, Span)>,
    /// The last character the main loop took straight from a project file: text the
    /// document itself sets, where an error it raises (`Missing \begin{document}`) stands.
    typed_at: Option<Span>,
    /// The innermost command of the file call's own text: the last control
    /// sequence run that stands after the call in its file.
    text_site: Option<(Sym, Span)>,
    /// The name `\csname` built last, at the text its name came from: no
    /// command the document wrote there.
    pub(crate) built_name: Option<(Sym, Span)>,
    /// The file call each open file was pushed under: when the file ends,
    /// the call that read it is the file call again.
    file_calls: Vec<(FileId, Option<(Sym, Span)>)>,
    /// The lines `\write`s handed files and the names body calls read,
    /// related once the run ends (`observe::relate`).
    pub written_lines: Vec<crate::analysis::observe::WrittenLine>,
    pub name_reads: crate::analysis::observe::NameReads,
    /// A copy of the kernel state at `\begin{document}` that written lines
    /// run in. `Some(None)` once none could be made.
    pub line_sandbox: Option<Option<Box<Machine<'a>>>>,
    /// In that copy: the names the running line defined.
    pub line_defined: Option<Vec<Sym>>,
    /// The call whose argument parts [`crate::analysis::observe::defined_name`] last
    /// computed, and those parts.
    pub call_parts: Option<(Span, Span, std::rc::Rc<[String]>)>,
    /// Where [`Machine::read_group_body`] collects a body, kept between
    /// calls so a long body is not grown anew each time.
    body: Vec<Token>,
    /// Names document calls defined from their arguments: the name, the key,
    /// the calling command and the call.
    pub key_names: Vec<crate::analysis::observe::KeyName>,
    /// The file each open `\openout` stream writes.
    pub stream_files: HashMap<i64, String>,
    /// The prefix of LaTeX's counter registers, once learnt.
    counter_namespace: Option<String>,
    /// What each `\expandafter` being carried out holds back, innermost
    /// last, with the token it expands meanwhile (tex.web § 368).
    pub held: Vec<(Token, Option<Token>)>,
    /// Set while the main loop, not a reader, expands the token in hand: only
    /// a conditional met there can run its arms as paths of their own.
    pub command_level: bool,
    /// The cacheable load whose file is being read, and the state it began in.
    package_capture: Option<Box<package_cache::Recorder>>,
    /// Loads whose recording waits for a nested load to end.
    suspended: Vec<package_cache::Suspended>,
    /// Set while a read pops the frame it ran out of: that read has counted
    /// the token it goes on to return from the frame below.
    popping_in_read: bool,
    /// Set while the main loop reads the token it will act on: a package
    /// file that ends there ends at rest.
    reading_command: bool,
    /// Set while the main loop expands the macro it read: only such a call
    /// keeps or replays its effect ([`calls`]), not one an `\\expandafter` or a scan expands.
    head_call: bool,
    /// The token count when the run last read from a file, which tells a
    /// loop that makes no progress from a long one that does.
    /// The trace reached `limits.trace` and its truncation was reported.
    trace_full: bool,
    /// The token the last `get_r_token` read: the name a definition makes.
    pub(crate) name_token: Option<Token>,
    /// A definition [`Machine::definition_site`] placed at its name: the
    /// name's place and the defining command's, which keys its fact.
    pub(crate) def_command: Option<(Span, Span)>,
    /// [`Machine::project_file`] per file: 0 not asked, 1 no, 2 yes.
    own_files: Vec<u8>,
    /// `out.files` by path ([`Machine::file_index`]): a font's metrics are
    /// looked up per space.
    file_ids: HashMap<PathBuf, usize>,
    /// Each file's stamp (size, times) when the run first opened it: a kernel cache whose files
    /// changed while the run read them holds the old text's meanings under the new text's hashes.
    read_stamps: HashMap<String, Option<(u64, u64)>>,
    /// The step the last typed digits were made at, and how many then: their
    /// names, so a name never depends on how many names the run interned.
    pub(crate) digits_made: DigitsMade,
    /// The line of the user's files the run last read a token from, how many times that line changed, and
    /// TeX's steps then: a time an edit on another line leaves as it was ([`Machine::digits_in`]).
    pub(crate) line_seq: LineSeq,
    /// The group depth and the open conditionals when the run last read from
    /// a file: the state a cut rolls back to.
    /// How many gaps (`Severity::Unsupported`) the run has raised, and the
    /// shallowest `edef_depth` one was raised at since an expansion gave up
    /// over it. An expansion that hit a gap cannot stand behind the text it
    /// assembled, since that's only what satex got past the gap, not what
    /// the engine would make, so unknown text goes back in its place.
    pub(crate) gaps_raised: u64,
    /// tex.web § 82 `error_count`: the engine's errors since the last
    /// paragraph ended. At [`MAX_ERRORS`] the run stops as TeX does.
    pub(crate) tex_errors: u32,
    /// `analysis.join_paths_at`, resolved: commands, whose meaning joins
    /// when it runs, and the code macros of hooks.
    join_commands: Vec<Sym>,
    join_hooks: Vec<Sym>,
    /// The running path reached a join point: it waits there for the others.
    pub(crate) at_join: Option<JoinAt>,
    /// The conditional the running path closed last, by its `\if…` and the
    /// stack depth below it: paths that closed the same one and stand at
    /// one place join there whatever else tells them apart.
    pub(crate) fi_mark: Option<(Span, usize, bool)>,
    /// The mode split the running path is an arm of: arms that stand at one
    /// place in one mode join, whatever conditionals one of them closed since.
    pub(crate) mode_split: Option<(Span, usize)>,
    /// A certain TeX error the running command raised: under
    /// `analysis.assume_compiles` its path is no run of the document.
    pub(crate) dropping: Option<String>,
    /// `dropping` is an error reached only past an approximation, which
    /// may not be TeX's ([`Machine::certain_error`]).
    pub(crate) dropping_possible: bool,
    /// `dropping` is a possible engine error whose recovery breaks the
    /// code's brackets ([`BREAKING`]): its path is contained, not run on.
    pub(crate) dropping_breaks: bool,
    /// `dropping` came out of a nested drive: the enclosing run drops its
    /// path where another is surely a run, but contains nothing for it.
    pub(crate) dropping_nested: bool,
    /// Paths with certain errors run on: no path compiles
    /// ([`Machine::settle`]).
    pub(crate) keep_errors: bool,
    /// The running path approximated since the paths parted: its errors
    /// are not certain.
    pub(crate) approximated: bool,
    /// The Rust stack cut an expansion ([`Machine::nested_out`]): what was read depends on
    /// the build's frames, so no cache keeps it.
    pub(crate) stack_cut: bool,
    /// The running path took an arm of a box test whose box it cannot see
    /// into: a library fault on it is no run (`analysis.assume_compiles`).
    pub(crate) blind: bool,
    /// The running path took an arm of a choice since the paths parted:
    /// what it does happens in some runs only ([`Machine::on_paths`]). A
    /// rerun of a command starts without it, so what the command does before
    /// its first choice is judged alike in every rerun.
    pub(crate) arm: bool,
    /// The path read a file a shell program may have written: what it holds
    /// is outside the run, so no later error on the path is certain.
    pub(crate) read_outside: bool,
    /// The path a nested drive runs on took an arm over unknown text before
    /// the drive began ([`Machine::took_unknown_arm`]).
    pub(crate) enclosing_unknown_arm: bool,
    /// Set by a cut ([`crate::analysis::machine::explore`]): the input depth of the
    /// file under the token lists the cut left after its `\unknown`. Those
    /// lists were arguments the dropped code may have taken, so what TeX
    /// does with them is not known until the file is read again.
    pub(crate) cut_taint: Option<usize>,
    gap_depth: Option<usize>,
    started: std::time::Instant,
    /// The date-time the run compiles at (`clock:` in `satex.yaml`), or
    /// `None` when the date is left unknown.
    pub(crate) clock: Option<time::OffsetDateTime>,
    /// Where the clock was first read, if it was: said once as an
    /// assumption when the run ends ([`Machine::say_clock`]).
    clock_read_at: Option<Span>,
    stubs: Option<Rc<HashMap<Sym, crate::project::config::Stub>>>,
    stub_said: HashSet<Sym>,
    /// The modes the run may be in, and those of the list the current
    /// paragraph belongs to (tex.web § 211).
    pub(crate) mode: crate::engine::mode::Modes,
    /// The vertical command a `\par` was last put in front of (tex.web
    /// § 1094) and how often in a row, while horizontal mode lasts.
    pub(crate) par_inserted: Option<(Span, u32)>,
    pub(crate) list: crate::engine::mode::Modes,
    /// Whether anything may have been put on a list: until then e-TeX's
    /// `\lastnodetype` of the empty main vertical list is -1.
    pub(crate) material: u8,
    /// Whether a box or a rule may have reached the main vertical list, so
    /// that the page builder has frozen the page dimensions (tex.web
    /// §§ 987, 1000).  Until then `\pagegoal` reads `\maxdimen` and the
    /// other seven page dimensions read zero.
    pub(crate) page_touched: bool,
    /// Whether material reached the page since the page builder last looked.
    pub(crate) page_grew: bool,
    /// The natural size of the current list, where known.
    pub(crate) natural: crate::engine::mode::Looked<Option<crate::engine::mode::Natural>>,
    /// The last item put on the main vertical list, where known: what
    /// `\lastskip` and `\lastkern` read there, whether the page builder has
    /// taken it or not (tex.web §§ 424, 996: `last_glue` and `last_kern` are
    /// the last item it moved, and an output routine leaves the items from
    /// the break on, the last one among them, after its own).
    pub(crate) main_tail: crate::engine::mode::Last,
    /// The depth the page would be packed with (tex.web § 669 `vpack`):
    /// the last box's where only penalties and the like follow it, zero
    /// after glue or a kern.
    pub(crate) main_depth: crate::engine::mode::Dim,
    /// The names a definition of a name built from unknown text may have
    /// made: one that seems undefined and matches may be defined.
    pub(crate) wild: Wild,
    /// How deeply `step` is nested on the Rust stack.
    step_depth: u32,
    /// How deeply argument reads are nested in one another ([`Machine::read_undelimited`]).
    read_depth: u32,
    /// How many quantities are being read inside one another ([`Machine::internal_quantity`]).
    pub(crate) quantity_depth: u32,
    /// Where on the stack the run began ([`Machine::run`]). Outside one it is 0: no backstop.
    stack_base: usize,
    pub(crate) scanner: Scanner,
    /// What a `\scantokens` pseudo file is expanded as, so that its end
    /// can be told (see [`Machine::bump_expanding`]).
    pub(crate) pseudo_file: Sym,
    /// `\output`, whose inserted list is the output routine's text.
    pub(crate) output_sym: Sym,
    /// Whether the call whose arguments are being read stands in library
    /// code (its token is not the document's own).
    call_in_library: bool,
    /// Set while the output routine ends ([`Machine::end_output`]): its
    /// own list goes then, not one read to its end.
    ending_output: bool,
    /// Set in a sandbox run by [`crate::analysis::probe`]: what it watches for.
    pub(crate) probe: Option<Box<crate::analysis::probe::Watch>>,
    /// Set in a sandbox run of `satex/commandText`: each character and box it sets.
    pub(crate) command_text: Option<Box<crate::plugins::typeset::commands::Recorder>>,
    /// Where this run keeps its checkpoints, if anywhere ([`Checkpoints`]).
    checkpoints: checkpoint::Taker<'a>,
}

/// A join point (`analysis.join_paths_at`): a command, or the end of an
/// output routine (tex.web § 1026), which the command that fired it may
/// reach again (a `\clearpage` loop).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum JoinAt {
    Command,
    Output,
}

/// [`Machine::save_path`] and [`Machine::save_into`] from one field list:
/// `copy` fields are copied, `share` ones kept where the saved state already
/// points at the live value, `own` ones copied into the saved buffers.
/// `stack` ones, shared lists a command pushes and pops, are copied into the
/// saved state's own list, so the live one stays unshared and is changed in place.
macro_rules! path_fields {
    ($($kind:ident $field:ident: $($live:ident).+;)*) => {
        fn save_path(&self) -> PathState {
            let dropping = (self.dropping.clone(), self.dropping_possible, self.dropping_breaks, self.dropping_nested);
            PathState { $($field: path_fields!(@get $kind self.$($live).+),)* dropping }
        }

        fn save_into(&self, state: &mut PathState) {
            let PathState { $($field,)* dropping } = state;
            $(path_fields!(@$kind $field, self.$($live).+);)*
            dropping.0.clone_from(&self.dropping);
            (dropping.1, dropping.2, dropping.3) = (self.dropping_possible, self.dropping_breaks, self.dropping_nested);
        }
    };
    (@get copy $live:expr) => { $live };
    (@get $kind:ident $live:expr) => { $live.clone() };
    (@copy $mine:ident, $live:expr) => { *$mine = $live };
    (@share $mine:ident, $live:expr) => { $mine.refresh(&$live) };
    (@own $mine:ident, $live:expr) => { $mine.clone_from(&$live) };
    (@stack $mine:ident, $live:expr) => {
        match Rc::ptr_eq($mine, &$live) {
            true => *$mine = Rc::new((*$live).clone()),
            false => Rc::make_mut($mine).clone_from(&$live),
        }
    };
}

/// A saved value brought up to the live one. What it still shares costs no
/// reference count: touching the counts of cold boxes is most of a copy.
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

impl Refresh for CatcodeTable {
    fn refresh(&mut self, live: &CatcodeTable) {
        CatcodeTable::refresh(self, live);
    }
}

impl<T: Clone> Refresh for crate::engine::mode::Looked<T> {
    /// A saved value at the live count was taken from the live one and nothing
    /// looked since: every write counts, and a restore goes above both counts.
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

impl Refresh for Input {
    /// The top frame is copied into the saved state's own box, not shared: the
    /// command reads on in it, and a shared frame would be copied into a new
    /// box then ([`Input::last_mut`]). The frames below are shared.
    fn refresh(&mut self, live: &Input) {
        self.1.keep(0);
        self.0.truncate(live.0.len());
        let top = live.0.len().wrapping_sub(1);
        for (i, frame) in live.0.iter().enumerate() {
            match self.0.get_mut(i) {
                Some(mine) if i == top => match Rc::get_mut(mine) {
                    Some(own) => own.clone_from(frame),
                    None => *mine = Rc::new(Frame::clone(frame)),
                },
                Some(mine) => mine.refresh(frame),
                None if i == top => self.0.push(Rc::new(Frame::clone(frame))),
                None => self.0.push(frame.clone()),
            }
        }
    }
}

/// Start states kept for reuse. A copy of the machine keeps none.
#[derive(Default)]
struct Spare(Vec<Box<PathState>>);

impl Clone for Spare {
    fn clone(&self) -> Spare {
        Spare(Vec::new())
    }
}

/// Everything besides the bindings that a path through an undecided
/// conditional changes, so each arm starts where the test was. What the run
/// records (facts, graph, hooks, loaded files) is shared: analysis reports
/// the union of the paths.
#[derive(Debug, Clone)]
struct PathState {
    input: Input,
    catcodes: CatcodeTable,
    end_line: EndLineChar,
    prefixes: Prefixes,
    after_assignment: Option<Token>,
    long_argument: bool,
    runaway: Runaway,
    cds: Rc<Vec<ControlDep>>,
    parted_by: Option<ControlDep>,
    conds: Rc<Vec<CondFrame>>,
    within: Calls,
    env_stack: Rc<Vec<Sym>>,
    packages: Rc<Vec<(Sym, Vec<String>)>>,
    align_state: i64,
    cell_base: Option<i64>,
    section: Option<Rc<str>>,
    call_shape: Option<Rc<(Sym, Span, String, usize)>>,
    /// The loops this path continues the summary of: never dropped as
    /// their re-entry.
    pub(crate) summary_of: Rc<Vec<LoopId>>,
    /// Per loop, what this path's last pass began with
    /// ([`Machine::pass_bound`]).
    pub(crate) loop_bounds: Rc<Vec<(LoopId, Option<u64>)>>,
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
    material: u8,
    page_touched: bool,
    page_grew: bool,
    natural: crate::engine::mode::Looked<Option<crate::engine::mode::Natural>>,
    main_tail: crate::engine::mode::Last,
    main_depth: crate::engine::mode::Dim,
    wild: Wild,
    quantity: crate::analysis::observe::Quantities,
    noexpanded: Option<Token>,
    last_named_cs: Option<Sym>,
    source: Option<Sym>,
    identifying: Option<usize>,
    recent_file_spans: Vec<Span>,
    file_calls: Vec<(FileId, Option<(Sym, Span)>)>,
    reader: Option<NodeId>,
    scans: Vec<Accum>,
    at_join: Option<JoinAt>,
    fi_mark: Option<(Span, usize, bool)>,
    mode_split: Option<(Span, usize)>,
    approximated: bool,
    blind: bool,
    arm: bool,
    read_outside: bool,
    /// An error a nested drive's path raised: it is the enclosing
    /// command's run's to drop or contain ([`Machine::explore`]).
    dropping: (Option<String>, bool, bool, bool),
    cut_taint: Option<usize>,
    call_recs: Rc<Vec<Rc<calls::CallRec>>>,
    /// Undecided choices this path made: a call's own are those since its record.
    learn_forks: u64,
    guard_seen: GuardSeen,
    job_ended: bool,
    ran_off: Option<Span>,
    path_id: u64,
    /// The path's own scans in flight ([`Machine::scan_begin`]): a cut on
    /// one path ends no other path's scan.
    scan_starts: Vec<(usize, bool, Span)>,
}
/// Where a path stands in the input, for telling when two paths meet: a
/// file or a token list by what is left to read in it (paths may read
/// different texts of a file a run wrote). Two expansions
/// of one macro are separate lists but the same continuation.
/// [`Machine::line_seq`]: the line a name is made on, and steps since it began.
pub(crate) type LineSeq = ((FileId, u32), u64, u64);
/// [`Machine::digits_made`].
pub(crate) type DigitsMade = (u64, u32);

/// [`Scratch::recut`]: source progress, each cut head with its text left, times met again.
pub(crate) type Recut = (u64, Vec<(Span, Vec<Place>)>, u32);

#[derive(Debug, Clone)]
pub(crate) enum Place {
    File(FileId, usize, bool, Rc<[char]>),
    Tokens(Rc<[Token]>, usize),
    Pseudo(Span, Rc<[char]>, usize),
    Returned(Vec<Token>),
    Boundary,
}

impl PartialEq for Place {
    fn eq(&self, other: &Place) -> bool {
        match (self, other) {
            // The same file with the same text still to read: paths reading
            // different texts of a file a run wrote stay apart, a resumed run
            // whose edit lies before the position does not.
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

/// What one call site has done so far.
/// The fields every expansion reads and writes come first, in one cache line: a primitive's
/// expansion touches no other.
#[derive(Clone, Copy)]
#[repr(C)]
#[cfg_attr(test, derive(PartialEq, Debug))]
struct Site {
    fact: usize,
    /// Expansions since the last one that read something new from a file.
    repeats: u32,
    unread: u32,
    progress: u64,
    /// The source position of the last expansion here, and how many have
    /// happened since it moved.  Unlike `repeats` an assignment does not
    /// reset this, so a recursion that only assigns cannot hide from it.
    source: u64,
    /// [`Env::assignments`] when the recursion through this site began:
    /// a cut widens only what was written after it.
    recent: u64,
    /// Where in [`Machine::undo`] the site was last saved ([`Site::save`]).
    saved: u32,
    /// How many tokens the last expansion here was handed.  A recursion
    /// that does not make this smaller has no measure that is running out.
    size: usize,
    /// The arguments and the input the last expansion here had, hashed,
    /// with how many input levels that input stood on and its conditional
    /// and group depth.
    shape: u64,
    levels: usize,
    nest: (usize, usize),
    /// The innermost group open at the last expansion here. A round nested
    /// deeper in groups runs inside it; a sibling path's call does not.
    group: u64,
    /// How many scans the last expansion here was nested in: one met by
    /// a scan the last one began (`\def\a{\number\a}`) is a level deeper
    /// in TeX's own recursion (tex.web § 366 `expand`), never the state
    /// that one was in.
    scans: u32,
    /// Expansions in a row that had that shape, each nested deeper: in
    /// conditionals or groups, or on the input stack, with that input
    /// still below.
    deeper: u32,
    /// Of those, the rounds in a row that stacked with no binding changed:
    /// each reads what the last one did in the same state, so TeX repeats
    /// them until its stacks overflow (tex.web § 94).
    stacked: u32,
    /// [`Env::effective`] at the last expansion here, and how many in a
    /// row met the same shape, nesting and bindings.
    effective: u64,
    cycled: u32,
    /// The shape as [`Machine::vague_hash`] sees it, where the shape held
    /// unknown text, and how many expansions in a row met it while only
    /// fresh rests differed: a loop over unknown text.
    vague: u64,
    vagued: u32,
    /// [`Env::effective`] less its slot writes and [`Env::assignments`]
    /// at the last expansion here.
    other: u64,
    assigned: u64,
}

impl Site {
    /// The site as a first expansion finds it.
    fn fresh(fact: usize) -> Site {
        Site {
            fact,
            repeats: 0,
            progress: u64::MAX,
            size: usize::MAX,
            source: u64::MAX,
            unread: 0,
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
            recent: 0,
            saved: u32::MAX,
        }
    }

    /// Saves the site for a rerun of the running command, unless it holds a save
    /// of it already: going back to where a command began ends at each site's
    /// first save since, so a later one is never the last word. A loop inside one
    /// command then keeps one entry per site, not one per round.
    /// Not `whole`: only the first fields change, which is all an expansion that is
    /// no macro call does, so the rest is neither read nor copied. Whoever writes
    /// the rest without the log calls [`Machine::keep_site_rests`] first.
    fn save(&mut self, key: (Span, Sym), undo: &mut Vec<Undo>, mark: usize, whole: bool) {
        let (at, whole) = (self.saved as usize, whole || undo_all());
        let saved = match undo.get(at) {
            Some(Undo::Site(k, _)) => *k == key,
            Some(Undo::Head(k, _)) => *k == key && !whole,
            _ => false,
        };
        if saved && at >= mark && !undo_all() {
            return;
        }
        let old = if whole { Undo::Site(key, *self) } else { Undo::Head(key, self.head()) };
        self.saved = u32::try_from(undo.len()).unwrap_or(u32::MAX);
        undo.push(old);
    }

    fn head(&self) -> SiteHead {
        let Site { fact, repeats, unread, progress, source, recent, saved, .. } = *self;
        SiteHead { fact, repeats, unread, progress, source, recent, saved }
    }

    /// The site with `head` for its first fields.
    fn with_head(self, head: SiteHead) -> Site {
        let SiteHead { fact, repeats, unread, progress, source, recent, saved } = head;
        Site { fact, repeats, unread, progress, source, recent, saved, ..self }
    }
}

/// The first fields of a [`Site`], as [`Site::save`] saves them alone.
#[derive(Clone, Copy)]
struct SiteHead {
    fact: usize,
    repeats: u32,
    unread: u32,
    progress: u64,
    source: u64,
    recent: u64,
    saved: u32,
}

// Tests switch the check in [`Site::save`] off to compare a run with one that saves the whole site every time.
#[cfg(test)]
thread_local! { static UNDO_ALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

fn undo_all() -> bool {
    #[cfg(test)]
    return UNDO_ALL.get();
    #[cfg(not(test))]
    false
}

/// A counter that decides when the run gives up, as the running command
/// found it: running the command again starts from it ([`Machine::branch`]).
#[derive(Clone)]
enum Undo {
    Site((Span, Sym), Site),
    Head((Span, Sym), SiteHead),
    Count(usize, u32),
}

/// The most categories the reader splits a path on, one per path; past
/// them the character stands for unknown text.
const SPLIT_CATS: u32 = 4;

/// Gaps the repeated-failure cut leaves alone: the ones it would raise
/// itself, the ones that already end the run, unknown text that ran, and
/// a summary's own assumption that a loop closed its levels. A path always
/// gets past those, and a loop around them is bounded by its summary, so
/// cutting there only drops the callers' code that follows.
const CUT_EXEMPT: [&str; 10] = [
    "repeated-failure",
    "budget-exhausted",
    "limit-reached",
    "unknown-text-run",
    "unbalanced-path",
    "line-budget-cut",
    "region-skipped",
    "region-catcodes",
    "region-groups",
    "region-writes",
];

/// [`LineGuard`]'s line and fork charges, held over a cacheable load.
type HeldCharges = (LookupMap<GuardKey, (u64, u8)>, LookupMap<(GuardKey, Span), u32>);

/// The termination guard: the steps spent while the run reads each source
/// line, and how often that line overran `limits.line_steps`.
#[derive(Clone, Default)]
struct LineGuard {
    /// The line after which the document's body has begun.
    body: Option<GuardKey>,
    /// The step the last check charged up to.
    step: u64,
    lines: LookupMap<GuardKey, (u64, u8)>,
    /// The undecided choices made at each site while the run read each
    /// source line, over all paths ([`Machine::hot_site`]).
    forks: LookupMap<(GuardKey, Span), u32>,
    /// `lines` and `forks` before the cacheable load under way: a replay
    /// charges none of its lines, so a read forgets them too
    /// ([`Machine::end_cacheable_load`]).
    held: HeldCharges,
    /// The most one line took, for `-vvvv`.
    peak: u64,
    /// Steps per source line over the run, never reset, for `-vv`.
    tally: LookupMap<(FileId, u32), u64>,
    /// Undecided choices per site over the run, never reset, for `-vv`.
    choices: LookupMap<(FileId, u32), u64>,
    /// The number scan last charged a choice ([`Accum::born`]) and the
    /// choices met in it since it began ([`Machine::scan_spent`]).
    scan: (u64, u32),
}

/// A path's view of the guard: the line it stands on, the overruns of it
/// it has taken (a path parked before a cut takes it when it runs), and
/// whether its cut is still unwinding to the main loop.
/// The line a step is charged to: the source line, and the line `\read`
/// last took (stream, line), so a loop over a data file gets a budget per
/// data line; a finite file still gives finitely many keys.
type GuardKey = (FileId, u32, i64, usize);

#[derive(Debug, Clone, Copy, Default)]
struct GuardSeen {
    line: GuardKey,
    level: u8,
    cut: bool,
    /// The cut is a line-budget overrun: it gives up the document's whole command.
    budget: bool,
    /// The cut ends this running call with its learned effect.
    call_cut: Option<usize>,
}

/// The stretch since the run last read source further than before: where
/// a guard cut reads on, and the categories it puts back.
#[derive(Clone, Default)]
struct Region {
    progress: u64,
    span: Span,
    /// Characters whose category changed since the last source token, with
    /// the category they had then.
    catcodes: Vec<(char, Catcode, u16)>,
    /// The group depth at the last source token.
    depth: usize,
}

/// Gaps the repeated-failure cut takes although they are satex's own
/// imprecision, not a fault of the document (`argument-ends-in-unknown`: a
/// scan gave up where unknown text may have opened the group). A path that
/// meets it over and over is as stuck as one meeting a real error, so it is
/// given up the same way.
const CUT_IMPRECISE: [&str; 1] = ["argument-ends-in-unknown"];

/// Gaps meaning satex lost the thread of the text it was assembling, as
/// against the engine's own error faithfully reproduced. A `\csname` hitting
/// an unexpandable token is the engine's error with defined recovery
/// (tex.web § 372: `\endcsname` is inserted), so satex knows what follows
/// and the assembled text matches the engine's. A scan that gave up, a file
/// ending inside a group, a widened loop: there satex doesn't know what the
/// engine would have read, so the fragment assembled is its own and unknown
/// text goes back instead.
/// The engine's own errors, each with the recovery tex.web defines: the
/// run goes on exactly as TeX does, and never widens for them. Each is
/// raised as the error TeX prints (`raised-error`) and counts toward
/// [`MAX_ERRORS`] (tex.web § 82).
pub(crate) const TEX_ERRORS: [(&str, Option<&str>); 17] = [
    ("missing-endcsname", Some("Missing \\endcsname inserted")),
    ("missing-sharp", Some("Missing # inserted in alignment preamble")),
    ("extra-sharp", Some("Only one # is allowed per tab")),
    ("extra-alignment-tab", Some("Extra alignment tab has been changed to \\cr")),
    ("misplaced-tab", Some("Misplaced alignment tab character &")),
    ("extra-endcsname", Some("Extra \\endcsname")),
    ("extra-else", Some("Extra \\else")),
    ("extra-fi", Some("Extra \\fi")),
    ("too-many-braces", Some("Too many }'s")),
    ("script-outside-math", Some("Missing $ inserted")),
    // tex.web § 1177: the message names the kind of script
    ("double-script", None),
    ("illegal-unit", None),
    ("missing-number", Some("Missing number, treated as zero")),
    // Named after the macro in the message itself.
    ("extra-right-brace", None),
    ("runaway-argument", None),
    // tex.web § 1045 `report_illegal_case`: the message names the mode
    ("macro-parameter-character", None),
    // tex.web § 479: the message names the macro
    ("illegal-parameter-number", None),
];

/// The files of the tokens a token list still holds, `None` for a file.
fn list_files(frame: &Frame) -> Option<Vec<FileId>> {
    match frame {
        Frame::Tokens { toks, pos, .. } => Some(toks[(*pos).min(toks.len())..].iter().map(|t| t.span.file).collect()),
        Frame::Returned(t) => Some(t.iter().map(|t| t.span.file).collect()),
        _ => None,
    }
}

/// Engine errors whose recovery drops or inserts brackets (§§ 395-396,
/// 1069, 510, 1135): the code after one reads text it never meant to.
/// So does a misread number ([`Machine::misread`]).
pub(crate) const BREAKING: [&str; 6] =
    ["extra-right-brace", "runaway-argument", "too-many-braces", "extra-fi", "extra-else", "extra-endcsname"];

/// Errors and stops of the engine that satex reports as warnings of its
/// own, not through [`TEX_ERRORS`].
const ENGINE_WARNINGS: [&str; 8] = [
    "mismatched-group",
    "file-ended",
    "wrong-mode",
    "arithmetic-overflow",
    "number-too-big",
    "dimension-too-large",
    "endless-loop",
    "terminal-read-fatal",
];

/// Errors of the engine that keep TeX's recovery but carry satex's wording:
/// raised like [`TEX_ERRORS`] where the path is TeX's, a note otherwise.
/// The arithmetic ones (tex.web §§ 445, 448, 1236, 1240 and e-TeX's
/// expressions) leave the limit, or the register as it was.
const ENGINE_ERRORS: [&str; 15] = [
    // tex.web § 484: "*** (cannot \read from terminal in nonstop modes)"
    "terminal-read-fatal",
    // tex.web § 336: "Incomplete \if...", "Forbidden control sequence found"
    "forbidden-outer",
    // tex.web § 338: "File ended while scanning ..."
    "file-ended",
    "wrong-mode",
    "arithmetic-overflow",
    "number-too-big",
    "dimension-too-large",
    "mismatched-group",
    "missing-box",
    "missing-left-brace",
    // tex.web § 1161
    "missing-delimiter",
    // tex.web § 94 `overflow`, of a recursion that never returns
    "capacity-exceeded",
    "illegal-in-mode",
    "invalid-code",
    "misnumbered-parameter",
];

/// The key of [`Machine::outputs`] that stands for every file a shell
/// program may have written without naming it.
const ANY_OUTPUT: &str = "\u{2}any";

/// tex.web § 82: after this many errors in one paragraph TeX gives up
/// ("That makes 100 errors; please try again").
const MAX_ERRORS: u32 = 100;

pub(crate) const WIDEN_ON: [&str; 6] = [
    "argument-ends-in-unknown",
    "unbalanced-conditional",
    "unbalanced-file",
    "unbalanced-group",
    "unterminated-conditional",
    "repeated-failure",
];

impl<'a> Machine<'a> {
    pub fn new(cfg: &'a Config, base: PathBuf) -> Self {
        crate::analysis::graph::edges::use_worker(cfg.edge_worker);
        crate::analysis::graph::use_call_rows(cfg.call_rows);
        let project = Project::discover_with(&base, &cfg.l3build);
        let plugins = Plugins::resolve(cfg, &project);
        // TEXINPUTS etc., in kpathsea's own precedence: environment, then
        // the project's `latexmkrc`/Makefile, then `satex.yaml`'s `paths.*`.
        let resolver = Resolver::for_project(cfg, &project);
        let engine = plugins.engine;
        let mut interner = Interner::default();
        // Sym(0) is the empty name, used where an event has no subject.
        interner.intern("");
        // No file can spell this name with the catcodes a run starts with.
        let (dont_expand, par) = (interner.intern("\u{2}notexpanded:"), interner.intern("par"));
        let end_template = interner.intern(END_TEMPLATE);
        let unknown = interner.intern(crate::engine::tex::UNKNOWN_CS);
        let unknown_digits = interner.intern("\u{2}unknown digits:");
        let unknown_more = interner.intern("\u{2}unknown more digits:");
        let pseudo_file = interner.intern("\u{2}pseudo file:");
        let output_sym = interner.intern("output");
        let table = kernel_meanings(&mut interner, engine);
        let mut env = Env::with_capacity(interner.len());
        for (sym, meaning) in table {
            env.set(sym, Binding::builtin(meaning), true);
        }
        set_primitive_aliases(&mut env, &mut interner, engine);
        env.set(unknown, Binding::builtin(Meaning::Unknown), true);
        env.set(
            unknown_digits,
            Binding::builtin(Meaning::Char(crate::engine::tex::UNKNOWN_CHAR, Catcode::Other)),
            true,
        );
        env.set(unknown_more, Binding::builtin(Meaning::Char(crate::engine::tex::UNKNOWN_CHAR, Catcode::Other)), true);
        // No format yet: INITEX's table. A format installs its own.
        let mut catcodes = CatcodeTable::initex();
        catcodes.at_letter(cfg.at_letter);
        Self {
            cfg: std::borrow::Cow::Borrowed(cfg),
            base_cfg: cfg,
            settings_scopes: Vec::new(),
            carried: Carried::default(),
            scratch: Scratch::default(),
            limits: cfg.limits.clone(),
            pressure: 0,
            hyph_cache: None,
            name_index: Default::default(),
            one_of_open: Default::default(),
            kp: Default::default(),
            degraded_at: None,
            out: Analysis {
                config: cfg.source.clone(),
                settings: cfg.clone(),
                metadata: Vec::new(),
                kernel_sites: HashMap::default(),
                interner,
                graph: DependencyGraph::with_cap(cfg.limits.vertices),
                calls: CallGraph::default(),
                observed: CallGraph::default(),
                files: Vec::new(),
                literate: None,
                main_file: 0,
                project,
                plugins,
                distribution: crate::caches::distribution::Distribution {
                    index_cache: None,
                    roots: Vec::new(),
                    discovery: crate::caches::distribution::Discovery::None,
                    year: None,
                    format_version: None,
                    indexed: 0,
                    index_cached: false,
                    bundle: None,
                },
                document_depth: None,
                preamble_cost: None,
                justified_text: 0,
                entry: Vec::new(),
                format: None,
                fonts: Default::default(),
                font_states: vec![crate::analysis::facts::FontState::default()],
                env: Env::default(),
                catcodes: CatcodeTable::latex(),
                timings: Timings::new(cfg.timings),
                facts: Facts::default(),
                trace: Vec::new(),
                typeset: String::new(),
                steps: 0,
                load_steps: 0,
                served_steps: 0,
                limits: Vec::new(),
                lines: 0,
                exhausted: false,
                started: None,
                caching: std::time::Duration::ZERO,
                journal_size: 0,
                held_tokens_left: 0,
                loop_heads: 0,
                peak_paths: 0,
                peak_output_paths: 0,
                forks: 0,
                output_forks: 0,
                call_memo: [0; 3],
                call_memo_carried: [0; 3],
                hot: HOT.load(std::sync::atomic::Ordering::Relaxed).then(Default::default),
                joined_slots: 0,
                memory_reported: 0,
                untyped: 0,
                package_caches: Vec::new(),
                written: Vec::new(),
                written_runs: Vec::new(),
                build_runs: 1,
                build_pending: None,
                build_files: Vec::new(),
                class_caches: Default::default(),
                cached_files: Default::default(),
                preamble: None,
                kernel: None,
                probes: Default::default(),
                context_probes: Default::default(),
                takes: Default::default(),
                role_sources: Default::default(),
                tagging: Default::default(),
                probed_roles: Default::default(),
                bib: Default::default(),
                scope_rows: Default::default(),
                said: Default::default(),
                run: 0,
                since: None,
            },
            env,
            catcodes,
            end_line: EndLineChar::default(),
            input: Input::default(),
            prefixes: Prefixes::default(),
            after_assignment: None,
            long_argument: true,
            runaway: Runaway::No,
            scan_abandoned: false,
            scan_fuzzy: None,
            delimiter_met: false,
            arm_assumed: false,
            unknown_chars: HashMap::default(),
            cds: Rc::default(),
            parted_by: None,
            within: Rc::default(),
            env_stack: Rc::default(),
            quantity: crate::analysis::observe::Quantities::default(),
            text_broken: true,
            box_chars: Default::default(),
            box_saves: Vec::new(),
            box_inexact: 0,
            fetched: Vec::new(),
            carried_chars: Vec::new(),
            aside: Vec::new(),
            script_pending: None,
            math_operand: None,
            script_groups: Vec::new(),
            redefines_hint: None,
            text_apart: false,
            text_fill: None,
            source: None,
            packages: Rc::default(),
            load_start: None,
            expanding: Vec::new(),
            loaded: Rc::default(),
            class_options: Vec::new(),
            identifying: None,
            resolver,
            base,
            file_depth: 0,
            script: Vec::new(),
            choices: Vec::new(),
            runs: 0,
            replayable: false,
            unit: Unit::Command,
            lone: false,
            scans: Vec::new(),
            infeasible: false,
            absent: false,
            ended_run: false,
            undo: Vec::new(),
            undo_mark: 0,
            undo_kept: 0,
            waiting: 0,
            loop_cut: None,
            fast_loop: (0, 0, 0),
            apart: None,
            parted: false,
            abs: None,
            abs_exact: None,
            abs_odd: None,
            graph_full_noted: false,
            abs_parts: None,
            abs_from: None,
            amb: None,
            amb_base: None,
            compared: None,
            abs_whole: false,
            abs_spell: None,
            spell_owner: (0, 0),
            read_whole: Default::default(),
            ranged: None,
            narrowing: None,
            diag_seen: Default::default(),
            diag_raised: Vec::new(),
            diag_raised_base: 0,
            raise_marks: Vec::new(),
            row_logged_at: Vec::new(),
            last_raised: 0,
            diag_live: Vec::new(),
            conds: Rc::default(),
            testing: Vec::new(),
            testing_kind: Vec::new(),
            verbatim_environments: crate::fixed::HashSet::default(),
            section: None,
            streams: Rc::default(),
            streams_used: Default::default(),
            stream_writes: 0,
            streams_written: Rc::default(),
            outputs: Rc::default(),
            pending: Rc::default(),
            docstrip_dir: None,
            docstrip: false,
            alone: None,
            lua: Default::default(),
            pinned: crate::fixed::HashSet::default(),
            halted: false,
            missing_prompt: false,
            letters_depth: None,
            budget: None,
            format_progress: None,
            building_kernel: false,
            cached_lines: 0,
            progress_next: 0,
            lines_seen: HashMap::default(),
            stream_lines: HashMap::default(),
            held_tokens: 0,
            align_state: 0,
            cell_base: None,
            noexpanded: None,
            read_at: Span::default(),
            reading: None,
            last_named_cs: None,
            name_slot: None,
            font_watch: FontWatch::default(),
            dont_expand,
            par,
            end_template,
            unknown,
            call_runs: Default::default(),
            memos: Default::default(),
            memo_codes: Default::default(),
            memo_seen: Default::default(),
            memo_carry: None,
            memo_misses: Default::default(),
            memo_bytes: 0,
            memo_verify: None,
            memo_said: Vec::new(),
            memo_uses: Vec::new(),
            memo_uses_base: 0,
            side_effects: 0,
            mints: 0,
            file_writes: 0,
            call_recs: Rc::default(),
            learn_forks: 0,
            guard_seen: GuardSeen::default(),
            job_ended: false,
            ran_off: None,
            path_id: 0,
            path_ids: 0,
            checked_at: 0,
            walked: 0,
            unknown_digits,
            unknown_more,
            typed_syms: None,
            kind_constants: Default::default(),
            minted: Default::default(),
            def_body_depth: None,
            definition_sites: Default::default(),
            site_one_ofs: Default::default(),
            expansion_sites: Default::default(),
            site_writes: Default::default(),
            shape_memo: std::cell::RefCell::new(vec![None; SHAPE_MEMO]),
            spare_frame: None,
            spare_box: None,
            spare_start: Spare(Vec::new()),
            cond_sites: Default::default(),
            source_progress: 0,
            pages: 0,
            doc_mark: 0,
            lines_read: 0,
            call_shape: None,
            edef_depth: 0,
            copy_target: None,
            copies: Vec::new(),
            holes: Vec::new(),
            scanning: 0,
            scan_undecided: false,
            cacheable_load: None,
            served_inside: None,
            building: None,
            par_kept: false,
            open_spaces: Vec::new(),
            taken_space: None,
            gaps: HashSet::default(),
            pdf_string: false,
            last_file: None,
            read: 0,
            may_have_ended: HashSet::default(),
            recent_file_spans: Vec::new(),
            file_call: None,
            color_specs: Default::default(),
            project_site: None,
            project_call: None,
            typed_at: None,
            text_site: None,
            built_name: None,
            file_calls: Vec::new(),
            written_lines: Vec::new(),
            name_reads: Default::default(),
            line_sandbox: None,
            line_defined: None,
            stream_files: HashMap::default(),
            call_parts: None,
            body: Vec::new(),
            key_names: Vec::new(),
            counter_namespace: None,
            held: Vec::new(),
            command_level: false,
            package_capture: None,
            suspended: Vec::new(),
            popping_in_read: false,
            reading_command: false,
            head_call: false,
            name_token: None,
            def_command: None,
            own_files: Vec::new(),
            file_ids: HashMap::default(),
            read_stamps: HashMap::default(),
            digits_made: (0, 0),
            line_seq: Default::default(),
            gaps_raised: 0,
            tex_errors: 0,
            join_commands: Vec::new(),
            join_hooks: Vec::new(),
            at_join: None,
            fi_mark: None,
            mode_split: None,
            dropping: None,
            dropping_possible: false,
            dropping_breaks: false,
            dropping_nested: false,
            keep_errors: false,
            approximated: false,
            stack_cut: false,
            blind: false,
            arm: false,
            enclosing_unknown_arm: false,
            read_outside: false,
            cut_taint: None,
            gap_depth: None,
            started: std::time::Instant::now(),
            region: Region::default(),
            guard: LineGuard::default(),
            scan_starts: Vec::new(),
            scan_cut: false,
            scan_stop: None,
            skip_log: None,
            clock: None,
            clock_read_at: None,
            stubs: None,
            stub_said: HashSet::default(),
            mode: crate::engine::mode::Modes::VERTICAL,
            par_inserted: None,
            list: crate::engine::mode::Modes::VERTICAL,
            step_depth: 0,
            read_depth: 0,
            quantity_depth: 0,
            stack_base: 0,
            scanner: Scanner::Normal,
            pseudo_file,
            output_sym,
            call_in_library: false,
            ending_output: false,
            probe: None,
            command_text: None,
            material: 0,
            page_touched: false,
            page_grew: false,
            // tex.web § 991: the job starts with an empty page.
            // Its items are recorded for the page's marks.
            natural: crate::engine::mode::Looked::new(Some({
                let mut n = crate::engine::mode::Natural {
                    tail: [crate::engine::mode::Last::Empty; crate::engine::mode::TAIL],
                    ..Default::default()
                };
                n.para.items = Some(0);
                n
            })),
            main_tail: crate::engine::mode::Last::UNKNOWN,
            main_depth: crate::engine::mode::Dim::ANY,
            wild: Wild::default(),
            trace_full: false,
            checkpoints: Default::default(),
        }
    }

    /// [`Machine::run`], where a bug in satex ends the run with a gap
    /// instead of a crash: what was read so far is still reported.
    fn run_guarded(&mut self) {
        guard_panics();
        // Nested runs (package caches) restore the outer run's guard.
        let outer = PANIC_AT.with(|cell| cell.replace(Some(String::new())));
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run()));
        let at = PANIC_AT.with(|cell| cell.replace(outer)).unwrap_or_default();
        let Err(payload) = run else { return };
        let payload = crate::analysis::probe::pass_abandoned(payload);
        let what = payload
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        self.out.exhausted = true;
        let span = self.position_span();
        self.diagnose(
            Severity::Unsupported,
            "internal-error",
            span,
            format!("satex hit a bug here and stopped ({what} at {at}). Please report it"),
        );
    }

    /// [`Machine::analyze_expecting`], or what the document cache
    /// ([`crate::caches::document`]) holds of it.
    pub fn analyze(source: &str, path: Option<&Path>, cfg: &'a Config) -> Analysis {
        use crate::caches::document::{Lookup, lookup};
        match lookup(source, path, cfg) {
            Lookup::Served(analysis) => *analysis,
            Lookup::Record(recording, pending) => {
                let mut analysis = Machine::analyze_expecting(source, path, cfg, pending);
                recording.store(&mut analysis);
                analysis
            }
            Lookup::Off => Machine::analyze_expecting(source, path, cfg, None),
        }
    }

    /// [`Machine::analyze_once`], and for a package or class that uses
    /// names it never defines, once more after what the packages on disk
    /// say it expects loaded (`load.expect_detect`), kept when that run
    /// defines more of them.
    fn analyze_expecting(source: &str, path: Option<&Path>, cfg: &'a Config, pending: Option<Unfinished>) -> Analysis {
        let first = match (path.filter(|_| cfg.limits.build_runs > 1), pending) {
            (Some(path), Some(pending)) => {
                let mut checkpoints = checkpoint::Checkpoints::new(cfg);
                checkpoints.pending = Some(pending);
                Machine::build(&mut checkpoints, source, path, cfg, false)
            }
            _ => Machine::analyze_build(source, path, cfg),
        };
        let own = matches!(
            crate::project::config::Profile::of_name(path, source),
            Some(crate::project::config::Profile::Package | crate::project::config::Profile::Class)
        );
        if !own || !cfg.load.expect.is_empty() || !cfg.load.expect_detect {
            return first;
        }
        let missing = |a: &Analysis| -> Vec<String> {
            let mut names: Vec<String> = a
                .facts
                .expansions
                .iter()
                .filter(|e| e.meaning == MeaningKind::Undefined && e.cds.is_empty() && e.span.file == a.main_file)
                .map(|e| a.interner.name(e.name).to_string())
                .collect();
            names.sort();
            names.dedup();
            names
        };
        let names = missing(&first);
        if names.is_empty() {
            return first;
        }
        let cache = cfg.cache.enabled.then(|| cfg.cache.dir.clone().or_else(format::default_cache_dir)).flatten();
        let exports = crate::caches::exports::Exports::of(
            &first.distribution.roots,
            cache.as_deref(),
            &crate::caches::exports::definers(&first, &cfg.conventions.definers),
        );
        for (file, _) in exports.providers(&names).into_iter().take(3) {
            let name = file.trim_end_matches(".sty").trim_end_matches(".cls").to_string();
            let mut with = cfg.clone();
            with.load.expect = vec![name.clone()];
            let mut second = Machine::analyze_once(source, path, &with);
            let left = missing(&second).len();
            if left >= names.len() {
                continue;
            }
            let message = format!(
                "read after {name}, which defines {} of the {} names this file uses without defining them. \
                 Set `load.expect: [{name}]` to say so, or `load.expect_detect: false`",
                names.len() - left,
                names.len()
            );
            second.facts.diagnostics.push(crate::analysis::facts::Diagnostic {
                severity: Severity::Assumption,
                code: "expected-load",
                message,
                span: Span { file: second.main_file, line: 1, col: 1 },
                count: 1,
                origin: None,
                after: 0,
            });
            return second;
        }
        first
    }

    /// The build as latexmk runs it (challenge 11): runs of the document
    /// until the files it reads back (`.aux`, `.toc`, ...) are what the run
    /// before wrote. The files live in the overlay, never on disk. A run
    /// resumes from the last checkpoint before the first read of a file
    /// that changed. Past `limits.build_runs` the files that still change
    /// are read as unknown text.
    pub fn analyze_build(source: &str, path: Option<&Path>, cfg: &'a Config) -> Analysis {
        match path.filter(|_| cfg.limits.build_runs > 1) {
            Some(path) => Machine::build(&mut checkpoint::Checkpoints::new(cfg), source, path, cfg, false),
            None => Machine::analyze_once(source, path, cfg),
        }
    }

    /// [`Machine::analyze_build`] from `checkpoints`. With `keep`, the build's
    /// files stay in the overlay, so the next build of an edit starts from
    /// them (the language server's).
    pub fn build(
        checkpoints: &mut checkpoint::Checkpoints<'a>,
        source: &str,
        path: &Path,
        cfg: &'a Config,
        keep: bool,
    ) -> Analysis {
        let runs = u32::from(cfg.limits.build_runs).max(1);
        let base = Machine::base_of(Some(path));
        let mut placed: Vec<PathBuf> = Vec::new();
        let mut widened: HashSet<PathBuf> = HashSet::default();
        // Each file's texts the runs wrote, to tell a cycle from growth.
        let mut written: HashMap<PathBuf, HashSet<String>> = HashMap::default();
        let mut run = 1;
        // `limits.seconds` bounds the build, not each run: a run starts only
        // while the time left would let one more as long as the last finish.
        // The clock starts once the first run has its kernel in place.
        // Package caching is one-time work, no part of the budget ([`Analysis::caching`]).
        (checkpoints.build_started, checkpoints.build_caching) = (None, std::time::Duration::ZERO);
        let elapsed = |c: &Checkpoints| {
            c.build_started.map_or(std::time::Duration::ZERO, |s| s.elapsed()).saturating_sub(c.build_caching)
        };
        let budget = std::time::Duration::from_secs(cfg.limits.seconds);
        // Later runs replay the caches the first stored: the build reports the first.
        let mut caches = None;
        // The last run that was not stopped by a budget, encoded ([`Report`]).
        let mut complete: Option<Report> = None;
        let mut history = Vec::new();
        // A build an earlier process left between two runs goes on from there. One it finished
        // left its files, as latexmk finds the last build's on disk: run 1 reads them.
        if let Some((earlier, pending)) = checkpoints.pending.take() {
            run = (pending.run + 1).min(runs);
            for (at, text) in pending.files {
                crate::project::overlay::set(&at, text);
                placed.push(at);
            }
            widened = pending.widened.into_iter().collect();
            written = pending.written.into_iter().map(|(at, texts)| (at, texts.into_iter().collect())).collect();
            history = earlier.as_ref().map(|e| e.written_runs.clone()).unwrap_or_default();
            complete = earlier.and_then(|e| Report::keep(*e, cfg.verbose >= 2));
        }
        let was = IN_BUILD.replace(true);
        let choices = LINE_CHOICES.replace(cfg.limits.line_choices.into());
        let mut analysis = loop {
            let before = elapsed(checkpoints);
            crate::util::progress::set_run(run, runs);
            let mut laps = crate::util::progress::Laps::new(cfg.verbose >= 2, "build run");
            let bbl = Machine::bbl_path(&base, path);
            let early = bbl.as_ref().filter(|at| !crate::project::overlay::holds(at));
            CUT_NOW.set(RUN_CUT.get() == run);
            let mut analysis = checkpoints.analyze(source, path);
            CUT_NOW.set(false);
            laps.lap("run");
            analysis.build_runs = run;
            // A `.bbl` the run made itself when it looked for one ([`Machine::early_tool_file`]) is
            // the build's. One the run then did not read is no file of this run: gone, so the one
            // made below from the whole run counts as new, as it did before runs made any.
            if let Some(at) = early.filter(|at| crate::project::overlay::holds(at)) {
                placed.push(at.clone());
                if !analysis.files.iter().any(|f| Path::new(&f.path).components().eq(at.components())) {
                    crate::project::overlay::remove(at);
                }
            }
            // The bibliography tool's and makeindex's files, made from what the run wrote. One a
            // tool makes no more is gone, as in a fresh build: a copy an earlier build left stays
            // no input (an entry removed from the `.bib` leaves its `\cite` undefined).
            let mut gone: Vec<PathBuf> = Vec::new();
            for (at, text) in [Machine::virtual_bbl(&analysis, &base, path), Machine::virtual_ind(&analysis, path)]
                .into_iter()
                .flatten()
            {
                match (text, at.file_name()) {
                    (Some(text), Some(name)) => analysis.written.push((name.to_string_lossy().into(), Some(text))),
                    (None, _) if crate::project::overlay::holds(&at) => gone.push(at),
                    _ => {}
                }
            }
            laps.lap("bibliography, index");
            history.push(analysis.written.clone());
            caches.get_or_insert_with(|| (analysis.package_caches.clone(), analysis.format.clone()));
            // A budget stopped it: no other run, and the last one that ran
            // to its end says more than this one.
            if analysis.exhausted {
                let Some(mut earlier) = complete.take().and_then(Report::open) else { break analysis };
                // Not a green: the file table may differ, so said at no place.
                // A hit's place names a file of this run's table: map it by path.
                for mut hit in std::mem::take(&mut analysis.limits) {
                    let path = analysis.files.get(hit.at.file as usize).map(|f| &f.path);
                    hit.at = match earlier.files.iter().position(|f| Some(&f.path) == path) {
                        Some(id) => Span { file: id as FileId, ..hit.at },
                        None => Span::default(),
                    };
                    earlier.limits.push(hit);
                }
                earlier.exhausted = true;
                // Time cut the run, not the build: a later process starts this run again
                // from the files it read, with its own time.
                if cfg.limits.seconds > 0 && earlier.limits.iter().any(|hit| hit.key == "seconds") {
                    earlier.build_pending = Some(Box::new(Machine::pending(run - 1, &mut placed, &widened, &written)));
                }
                earlier.facts.diagnostics.push(crate::analysis::facts::Diagnostic {
                    severity: Severity::Imprecision,
                    code: "budget-exhausted",
                    message: format!(
                        "build run {run} stopped at a budget. This report is of run {} of the build, which read an older state of the build's files",
                        run - 1
                    ),
                    span: Span::default(),
                    count: 1,
                    origin: None,
                    after: 0,
                });
                break earlier;
            }
            // the run started with the earlier runs' caching ([`Checkpoints::build_caching`])
            checkpoints.build_caching = analysis.caching;
            let took = elapsed(checkpoints).saturating_sub(before);
            // What this run read that a build file defines: the keys it
            // referenced (`\ref` tests `\r@⟨key⟩`) and the macros it expanded
            // (`\@abspage@last` at each shipout) or defined (a note column's
            // `\slnc@note`, for the lines its read loop would execute). A
            // changed line naming none of them changes nothing the run depends on.
            // Built for the first changed line: a run that left its files as they were asks for neither.
            let referenced = std::cell::LazyCell::new(|| -> crate::fixed::HashSet<String> {
                let read = |o: &&Occurrence| matches!(o.kind, OccKind::Ref | OccKind::Cite | OccKind::KeyUse);
                analysis.facts.occurrences.iter().filter(read).map(|o| format!("{{{}}}", o.key)).collect()
            });
            let expanded = std::cell::LazyCell::new(|| -> crate::fixed::HashSet<&str> {
                (analysis.facts.expansions.iter().map(|e| e.name))
                    .chain(analysis.facts.defs.iter().map(|d| d.name))
                    .map(|n| analysis.interner.name(n))
                    .collect()
            });
            // A line that names nothing (counttexruns' run count) is data a `\read`
            // takes as it stands: what the run made of it is not seen here.
            let reads = |line: &str| {
                !line.trim().is_empty() && !line.contains('\\')
                    || referenced.iter().any(|key| line.contains(key.as_str()))
                    || line.split('\\').skip(1).any(|cs| {
                        let end = cs.find(|c: char| !(c.is_ascii_alphabetic() || c == '@')).unwrap_or(cs.len());
                        end > 0 && expanded.contains(&cs[..end])
                    })
            };
            let matters = |old: &str, new: &str| {
                let (old, new): (crate::fixed::HashSet<&str>, crate::fixed::HashSet<&str>) =
                    (old.lines().collect(), new.lines().collect());
                old.symmetric_difference(&new).any(|line| reads(line))
            };
            // Only a file the run read, or looked for, sends it round again.
            // Still goes to the overlay, as TeX leaves it on disk.
            let looked = checkpoints.looked();
            let read_files: Vec<&Path> = analysis.files.iter().map(|f| Path::new(&f.path)).collect();
            let missing = |at: &Path| !read_files.iter().any(|p| p.components().eq(at.components()));
            // Files this run left changed, and whether that means another run.
            let mut changed: Vec<(PathBuf, Option<String>, bool)> = analysis
                .written
                .iter()
                // A file a program made (`\write18`) is not text the run wrote:
                // what is known of it (a PDF's size) is kept apart, not in the overlay.
                .filter(|(name, text)| text.is_some() || cfg.load.is_build_file(&base.join(name)))
                .filter_map(|(name, text)| {
                    let at = base.join(name);
                    // The run's own copy only: one on disk is an engine's.
                    let now = crate::project::overlay::text(&at);
                    // A file not there yet is an empty one. One the run looked
                    // for and did not find gets read whole next time: the commands
                    // in it (`\contentsline`) were never expanded, so no line of it
                    // can be judged by what the run read.
                    let again = text.as_ref().is_none_or(|new| {
                        let old = now.as_deref().unwrap_or_default();
                        looked.iter().any(|p| p.components().eq(at.components()))
                            && (missing(&at) && !new.trim().is_empty() || matters(old, new))
                    });
                    // A line a rerun changed again (a label's page that moves on),
                    // or anything before the last run, is read as the join of both
                    // texts: a widening, so the build settles. The first run read no
                    // file, so its lines changing is the usual second run. Lines only
                    // added (`\bibcite`) stay exact. Once widened, a file is only
                    // joined, so its text only grows.
                    let widen = widened.contains(&at)
                        || run > u32::from(cfg.limits.build_widen_after)
                            && text
                                .as_ref()
                                .is_some_and(|t| !line_changes(now.as_deref().unwrap_or_default(), t).is_empty());
                    if widen {
                        widened.insert(at.clone());
                    }
                    let fresh: Vec<String> = text.iter().flat_map(|t| texts_of(t)).map(str::to_string).collect();
                    let seen = written.entry(at.clone()).or_default();
                    let text = match text {
                        Some(t) if run + 1 < runs && !widen => t.clone(),
                        Some(t) => {
                            let orders: HashSet<u64> = seen.iter().map(|x| line_order(x)).collect();
                            let ordered = |x: &str| orders.contains(&line_order(x));
                            widen_text(now.as_deref().unwrap_or_default(), t, |x| seen.contains(x), ordered)
                        }
                        None => crate::engine::tex::UNKNOWN_ANY.to_string(),
                    };
                    seen.extend(fresh);
                    (now.as_deref() != Some(text.as_str())).then_some((at, Some(text), again))
                })
                .collect();
            for at in gone {
                let again = looked.iter().any(|p| p.components().eq(at.components()));
                changed.push((at, None, again));
            }
            laps.lap("files changed");
            drop(laps);
            if cfg.verbose >= 1 {
                let names: Vec<_> = (changed.iter().filter(|c| c.2).filter_map(|(at, ..)| at.file_name()))
                    .map(|n| n.to_string_lossy())
                    .collect();
                crate::util::progress::note!(
                    "satex: build run {run} took {:.1}s, changed: {}",
                    took.as_secs_f64(),
                    names.join(", ")
                );
            }
            if cfg.verbose >= 2 {
                for (at, text, _) in &changed {
                    let text = text.as_deref().unwrap_or_default();
                    let now = crate::project::overlay::text(at).unwrap_or_default();
                    let old: HashSet<&str> = now.lines().collect();
                    text.lines().filter(|l| !old.contains(l)).for_each(|l| crate::util::progress::note!("  + {l}"));
                    let new: HashSet<&str> = text.lines().collect();
                    now.lines().filter(|l| !new.contains(l)).for_each(|l| crate::util::progress::note!("  - {l}"));
                }
            }
            if !changed.iter().any(|c| c.2) || run == runs {
                break analysis;
            }
            for (at, text, _) in changed {
                match text {
                    Some(text) => crate::project::overlay::set(&at, text),
                    None => crate::project::overlay::remove(&at),
                }
                placed.push(at);
            }
            // No time for a run as long as the last: the build stops between
            // two runs, and a later process goes on from its files.
            if cfg.limits.seconds > 0 && (elapsed(checkpoints) + took > budget || BUILD_CUT.get() == run) {
                analysis.limits.push(LimitHit {
                    key: "seconds",
                    value: cfg.limits.seconds,
                    at: Span::default(),
                    count: 1,
                });
                analysis.build_pending = Some(Box::new(Machine::pending(run, &mut placed, &widened, &written)));
                break analysis;
            }
            if let Some(hear) = &checkpoints.between_runs {
                hear(&analysis);
            }
            run += 1;
            // Its tables would stay beside the next run's: only the report is kept.
            complete = Report::keep(analysis, cfg.verbose >= 2);
            checkpoints.meet = false;
        };
        IN_BUILD.set(was);
        LINE_CHOICES.set(choices);
        checkpoints.meet = true;
        checkpoints.memo_carry = None;
        crate::util::progress::set_run(1, 1);
        if !analysis.stopped() {
            analysis.build_files = Machine::build_files(&mut placed);
        }
        if !keep {
            placed.iter().for_each(|p| crate::project::overlay::remove(p));
        }
        (analysis.package_caches, analysis.format) = caches.unwrap_or_default();
        analysis.written_runs = history;
        analysis
    }

    /// The build after its run `run`, for a later process to go on from.
    fn pending(
        run: u32,
        placed: &mut Vec<PathBuf>,
        widened: &HashSet<PathBuf>,
        written: &HashMap<PathBuf, HashSet<String>>,
    ) -> BuildPending {
        let mut written: Vec<_> =
            written.iter().map(|(at, texts)| (at.clone(), texts.iter().cloned().collect::<Vec<_>>())).collect();
        written.iter_mut().for_each(|(_, texts)| texts.sort());
        written.sort();
        let mut widened: Vec<_> = widened.iter().cloned().collect();
        widened.sort();
        BuildPending { run, files: Machine::build_files(placed), widened, written }
    }

    /// The build's files in the overlay, by path.
    fn build_files(placed: &mut Vec<PathBuf>) -> Vec<(PathBuf, String)> {
        placed.sort();
        placed.dedup();
        placed.iter().filter_map(|at| Some((at.clone(), crate::project::overlay::text(at)?))).collect()
    }

    /// Where the build's bibliography tool leaves its `.bbl`.
    fn bbl_path(base: &Path, path: &Path) -> Option<PathBuf> {
        Some(base.join(path.file_stem()?).with_extension("bbl"))
    }

    /// The build's `.bbl`, made when its first run looks for it, from what the run cited so
    /// far: where `\bibliography` stands after the citations, the bibliography tool's input
    /// is complete, so the run that writes the citations reads their entries too and the
    /// build needs a run less. At the run's end the build makes the file from the whole run
    /// and compares: a citation that came later changes it, and the build goes round again.
    pub(crate) fn early_tool_file(&mut self, name: &str) {
        let name = name.trim();
        if self.building_kernel
            || !name.ends_with(".bbl")
            || !IN_BUILD.get()
            || !self.cfg.bib.early
            || self.cfg.load.build_files
        {
            return;
        }
        let Some(main) = self.out.file_path(self.out.main_file).map(Path::to_path_buf) else { return };
        let base = Machine::base_of(Some(&main));
        let Some(at) = Machine::bbl_path(&base, &main) else { return };
        if at.file_name() != Path::new(name).file_name() || crate::project::overlay::holds(&at) {
            return;
        }
        // What the run wrote so far, related as its end relates it: the same keys, the same file.
        let mut so_far = self.clone();
        crate::analysis::observe::relate(&mut so_far);
        if let Some((at, Some(text))) = Machine::virtual_bbl(&so_far.out, &base, &main) {
            crate::project::overlay::set(&at, text);
        }
    }

    /// The `.bbl` the build's bibliography tool would make from the
    /// entries the document cites, as satex writes it: where it goes and
    /// its text. None without a bibliography database or a citation.
    fn virtual_bbl(analysis: &Analysis, base: &Path, path: &Path) -> Option<(PathBuf, Option<String>)> {
        let mut keys: Vec<&str> = Vec::new();
        for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Cite) {
            if !keys.contains(&o.key.as_str()) {
                keys.push(&o.key);
            }
        }
        let mut databases: Vec<&str> = Vec::new();
        for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Bibliography) {
            if !databases.contains(&o.key.as_str()) {
                databases.push(&o.key);
            }
        }
        let known: Vec<crate::plugins::bib::Entry> = databases
            .iter()
            .filter_map(|name| crate::plugins::bib::resolve(analysis, name))
            // An open `.bib` is read as the editor holds it.
            .filter_map(|file| crate::project::overlay::read_to_string(&file).ok())
            .flat_map(|text| crate::plugins::bib::entries(&text))
            .collect();
        let all = keys.contains(&"*");
        let cited: Vec<&crate::plugins::bib::Entry> = if all {
            known.iter().collect()
        } else {
            keys.iter().filter_map(|k| known.iter().find(|e| e.key == *k)).collect()
        };
        let at = Machine::bbl_path(base, path)?;
        if cited.is_empty() {
            return Some((at, None));
        }
        let loaded = |name: &str| analysis.facts.loads.iter().any(|l| l.name == name);
        // biblatex names its list in the `.bcf` it wrote.
        let list = loaded("biblatex").then(|| {
            let bcf = analysis.written.iter().find(|(name, _)| name.ends_with(".bcf")).and_then(|(_, t)| t.as_deref());
            bcf.and_then(|t| t.split("<bcf:datalist").nth(1)?.split("name=\"").nth(1)?.split('"').next())
                .unwrap_or("nty/global//global/global/global")
        });
        let text = crate::plugins::bib::virtual_bbl(&cited, list, loaded("natbib"));
        Some((at, Some(text)))
    }

    /// The `.ind` makeindex would make from the `.idx` the run wrote, in its default style:
    /// entries sorted by their sort key (`key@shown`), sub-entries after `!`, the pages of one
    /// entry merged, a page's format after `|` (`|textbf`). None without index entries.
    fn virtual_ind(analysis: &Analysis, path: &Path) -> Option<(PathBuf, Option<String>)> {
        let at = path.with_extension("ind");
        let idx = analysis.written.iter().find(|(name, _)| name.ends_with(".idx")).and_then(|(_, t)| t.as_deref());
        let Some(idx) = idx else { return Some((at, None)) };
        // (sort keys, shown levels, page as printed)
        let mut entries: Vec<(Vec<String>, Vec<String>, String)> = Vec::new();
        for line in idx.lines() {
            let Some(rest) = line.trim().strip_prefix("\\indexentry{") else { continue };
            let Some((entry, page)) = rest.rsplit_once("}{") else { continue };
            let page = page.trim_end_matches('}');
            let (entry, format) = entry.split_once('|').map_or((entry, None), |(e, f)| (e, Some(f)));
            let (keys, shown): (Vec<String>, Vec<String>) = entry
                .split('!')
                .map(|level| match level.split_once('@') {
                    Some((key, shown)) => (key.to_lowercase(), shown.to_string()),
                    None => (level.to_lowercase(), level.to_string()),
                })
                .unzip();
            let page = match format {
                Some(f) if !f.starts_with('(') && !f.starts_with(')') => format!("\\{f}{{{page}}}"),
                _ => page.to_string(),
            };
            entries.push((keys, shown, page));
        }
        if entries.is_empty() {
            return Some((at, None));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let mut text = String::from("\\begin{theindex}\n");
        let (mut last, mut letter): (Vec<String>, Option<char>) = (Vec::new(), None);
        for (keys, shown, page) in &entries {
            let first = keys[0].chars().next();
            if letter.is_some() && first != letter {
                text.push_str("\n  \\indexspace\n");
            }
            letter = first;
            if *keys == last {
                // another page of the same entry
                if !text.ends_with(&format!(", {page}")) {
                    text.push_str(&format!(", {page}"));
                }
                continue;
            }
            for (level, item) in
                shown.iter().enumerate().skip(keys.iter().zip(&last).take_while(|(a, b)| a == b).count())
            {
                let cmd = ["item", "subitem", "subsubitem"][level.min(2)];
                text.push_str(&format!("\n  \\{cmd} {item}"));
                if level + 1 < shown.len() {
                    continue;
                }
                text.push_str(&format!(", {page}"));
            }
            last.clone_from(keys);
        }
        text.push_str("\n\n\\end{theindex}\n");
        Some((at, Some(text)))
    }

    /// The directory a run of the file at `path` reads from. `-f doc.tex`
    /// has an empty parent, not a missing one, so the filter is what keeps
    /// a bare name rooted at the working directory.
    fn base_of(path: Option<&Path>) -> PathBuf {
        path.and_then(|p| p.parent().map(Path::to_path_buf))
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
    }

    pub fn analyze_once(source: &str, path: Option<&Path>, cfg: &'a Config) -> Analysis {
        // Memory is counted per run, apart from runs beside it in the process.
        let (_run, _entered) = crate::analysis::budget::Run::start();
        let (mut m, id) = Machine::begin(source, path, cfg);
        m.stream(id, source);
        m.run_guarded();
        m.stream_end();
        m.conclude(id, source)
    }

    /// A run of `source` set up to read it: the format installed, the
    /// file's frame pushed, `\everyjob` run.
    fn begin(source: &str, path: Option<&Path>, cfg: &'a Config) -> (Self, FileId) {
        let mut m = Machine::new(cfg, Machine::base_of(path));
        let engine = m.out.plugins.engine;
        // A `.dtx` is documentation with code in it; docstrip decides which
        // is which. satex interprets the code, line for line where it
        // stands in the `.dtx`. A `.ins` is a batch file and runs as written.
        let literate = path.and_then(crate::project::literate::Literate::of);
        let stripped = (literate == Some(crate::project::literate::Literate::Dtx))
            .then(|| crate::project::literate::code_view(source, &crate::project::literate::Guards::AllButDriver));
        // The magic comments and what the plugins read stay with the file as
        // it was written: they live in comment lines, which is where a `.dtx`
        // keeps its documentation.
        let code = stripped.as_deref().unwrap_or(source);
        m.out.timings.start(Phase::Discovery);
        m.out.distribution = m.resolver.distribution().clone();
        m.out.timings.start(Phase::Format);
        let kind = match crate::project::config::Profile::of_name(path, code) {
            Some(crate::project::config::Profile::Package) => LoadKind::Package,
            Some(crate::project::config::Profile::Class) => LoadKind::Class,
            _ => LoadKind::Input,
        };
        let name = path.map_or_else(|| NO_FILE.to_string(), |p| p.display().to_string());
        let id = m.register_file(name, kind);
        m.out.main_file = id;
        m.out.literate = literate;
        if kind.is_package() {
            m.catcodes.at_letter(true);
        }
        if m.cfg.plugins.discovery {
            m.out.plugins.discovery =
                crate::plugins::discovery::scan_with(&m.base, m.cfg.limits.thread_count(), &m.cfg);
        }
        m.read_plugins(source, path);
        // `Plugins::resolve` ran before the source was read, so a magic
        // comment may have named a different engine than the table installed
        // in `Machine::new` assumed.
        if m.out.plugins.engine != engine {
            let table = kernel_meanings(&mut m.out.interner, m.out.plugins.engine);
            // The other engine's own primitives are not there at all:
            // XeTeX has no `\pdftexversion`.
            for sym in kernel_meanings(&mut m.out.interner, engine).into_keys() {
                if !table.contains_key(&sym) {
                    m.env.set(sym, Binding::builtin(Meaning::Undefined), true);
                }
            }
            for (sym, meaning) in table {
                m.env.set(sym, Binding::builtin(meaning), true);
            }
            set_primitive_aliases(&mut m.env, &mut m.out.interner, m.out.plugins.engine);
        }
        // The engine is settled: every source read from here on, the kernel
        // and the document included, is decoded the way it reads a file.
        crate::engine::source::set_encoding(m.out.plugins.engine.encoding());
        let code = crate::engine::source::recode(code);
        let code = code.as_ref();
        if m.cfg.plugins.preload {
            let project = m.out.project.clone();
            let base = m.base.clone();
            let configured = m.cfg.preload.clone();
            m.out.plugins.read_preload(source, &project, &base, configured.as_deref());
        }
        m.install_parameters();
        m.install_clock();
        m.install_format();
        m.install_clock();
        m.env.sets = set_limits(&m.cfg.limits);
        // What the kernel wrote (latex.ltx's `texsys.aux` holds the clock) is the
        // format build's, not the document's: kept, it made every package cache
        // root differ from one minute to the next.
        m.outputs = Rc::default();
        // Building the kernel is its own phase and happens once, so the
        // document's time budget starts once the format is in place. A cold
        // run charging it to the document reported a `budget-exhausted` gap
        // a warm run never had.
        m.started = std::time::Instant::now();
        // The engine's `-interaction` overrides what the format dumped
        // (tex.web § 1337).
        let mode = m.intern("interactionmode");
        m.env.set_value(mode, crate::engine::value::Value::Int(m.cfg.interaction as i64), true);
        m.install_output();
        m.out.kernel = Some(Box::new(m.env.snapshot()));
        if literate == Some(crate::project::literate::Literate::Ins) {
            m.install_docstrip();
        }
        m.out.timings.start(Phase::Document);
        m.out.timings.enter_file(id);
        // A package or class alone is loaded by a document made for it, which the load then reads.
        let around = path.filter(|_| literate.is_none()).and_then(|path| m.document_around(path, kind));
        let (text, file) = match &around {
            Some(document) => {
                m.alone = Some((code.into(), Rc::default()));
                (document.as_str(), m.register_file(ALONE.to_string(), LoadKind::Input))
            }
            None => (code, id),
        };
        m.input.push(Frame::File {
            mouth: Rc::new(Mouth::file(text, file)),
            package: None,
            depth: 0,
            conds: 0,
            eof_seen: false,
            ends_at: None,
        });
        if around.is_none() {
            m.push_expected(kind);
        }
        // tex.web § 1337: `\everyjob` is read first, after the format is in
        // place: what it sets from the clock (expl3's `\c_sys_year_int`) is
        // the run's, not the kernel cache's.
        let job = m.intern("everyjob");
        if let crate::engine::value::Value::Toks(toks) = m.env.value(job)
            && !toks.is_empty()
        {
            m.run_tokens(toks);
            m.out.steps = 0;
        }
        let cfg = m.base_cfg;
        if !cfg.pretex.is_empty() {
            let toks = m.tokenize(&cfg.pretex);
            m.push_tokens(toks.into());
        }
        // `--steps` counts the document's tokens, not the job's nor what
        // installing the format took.
        m.read = 0;
        (m, id)
    }

    /// What the document's run leaves, once it ran: the hooks after it,
    /// and the facts drawn from all it recorded.
    fn conclude(self, id: FileId, source: &str) -> Analysis {
        let mut m = self;
        let mut laps = crate::util::progress::Laps::new(m.cfg.verbose >= 2, "conclude");
        m.out.graph.sync_edges();
        m.out.run = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        m.out.started = Some(m.started);
        m.report_missing_end(source);
        // tex.web § 1054: `\end` ships out what is left, deferred writes too.
        m.ship_pending();
        let mut written: Vec<(String, Option<String>)> =
            m.outputs.iter().filter(|(n, _)| *n != ANY_OUTPUT).map(|(n, t)| (n.clone(), t.clone())).collect();
        written.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        m.out.written = written;
        // The document's own run only: nested runs read part of it.
        m.report_unread_inputs();
        crate::analysis::observe::text_break(&mut m);
        laps.lap("end");
        m.out.timings.enter_file(id);
        m.out.timings.leave_file();
        m.out.timings.start(Phase::Hooks);
        m.out.journal_size = m.env.journal_len();
        m.out.held_tokens_left = m.held_tokens;
        if let Some(start) = m.load_start.take() {
            m.out.load_steps += m.out.steps.saturating_sub(start);
        }
        if m.cfg.plugins.tools {
            let loads: Vec<(String, Vec<String>)> = m
                .out
                .facts
                .loads
                .iter()
                .filter(|load| load.kind.is_package())
                .map(|load| (load.name.clone(), load.options.clone()))
                .collect();
            let project = m.out.project.clone();
            m.out.plugins.read_tools(&loads, &project, m.cfg.bib.backend);
        }
        crate::util::progress::clear();
        if let Some((key, at)) = m.degraded_at {
            let (percent, times) = (m.limits.degrade_at_percent, m.pressure);
            m.diagnose(
                Severity::Imprecision,
                "precision-degraded",
                at,
                format!(
                    "{percent}% of limits.{key} used: the limits that only cost time (paths, sets, choices, \
                     loop and recursion widening, fork and line budgets) were halved {times} time(s) from here \
                     so the run finishes"
                ),
            );
        }
        laps.lap("tools");
        m.out.plugins.depp = crate::plugins::depp::Depp::read(&m.out);
        m.say_clock();
        m.out.timings.finish();
        laps.lap("depp");
        m.link_csname_calls();
        laps.lap("csname calls");
        m.out.calls.finish();
        m.out.observed.finish();
        laps.lap("call graphs");
        crate::analysis::observe::relate(&mut m);
        laps.lap("relate");
        m.link_cross_references();
        laps.lap("cross references");
        m.collect_fonts();
        laps.lap("fonts");
        // Hover and `explain` read a joined fact's texts from its token's binding.
        let joined: Vec<(Sym, Rc<[Rc<MacroDef>]>)> = m.site_one_ofs.iter().map(|(s, d)| (*s, d.clone())).collect();
        for (sym, defs) in joined {
            let may = defs.iter().map(|d| explore::text_meaning(d.replacement_text.clone())).collect::<Vec<_>>();
            m.env.constant(sym, Binding { may: Some(may.into()), ..Binding::builtin(Meaning::Unknown) });
        }
        m.out.env = std::mem::take(&mut m.env);
        m.out.catcodes = m.catcodes.clone();
        let live = std::mem::take(&mut m.diag_live);
        let mut row = 0..;
        m.out.facts.diagnostics.retain(|_| live.get(row.next().unwrap_or_default()).is_none_or(|&n| n > 0));
        laps.lap("diagnostics");
        drop(laps);
        m.out
    }

    /// Expand a value for reporting. With no list, everything the gullet can
    /// expand is expanded. A list narrows that to the macros it names.
    fn expand_reported(&mut self, tokens: &[Token]) -> Vec<Token> {
        let allowed = self.cfg.expand_in_reports.clone();
        if allowed.is_empty() {
            return self.expand_tokens(Rc::from(tokens.to_vec()));
        }
        let mut out = Vec::with_capacity(tokens.len());
        for token in tokens {
            let Tok::Cs(sym) = token.tok else {
                out.push(*token);
                continue;
            };
            if !allowed.iter().any(|name| name == self.name(sym)) {
                out.push(*token);
                continue;
            }
            let body = Rc::from(vec![*token]);
            out.extend(self.expand_tokens(body));
        }
        out
    }

    /// The field name and the internal macro `\title`, `\author` and `\date`
    /// store their argument in. Rendered through hyperref's
    /// `\pdfstringdef` when loaded, which expands what it can and drops
    /// what only sets type; `Metadata::source` keeps the raw token list.
    /// `\maketitle` reads them inside the document body, so satex renders
    /// each as it is set: a macro the body defines is still defined then,
    /// gone once the environment closes.
    const METADATA: [(&'static str, &'static str); 3] = [("title", "@title"), ("author", "@author"), ("date", "@date")];

    /// Render one metadata field, if this name is one.
    fn record_metadata(&mut self, sym: Sym) {
        let Some((field, _)) = Self::METADATA.iter().find(|(_, name)| self.name(sym) == *name) else {
            return;
        };
        self.render_metadata(field, sym);
    }

    fn render_metadata(&mut self, field: &'static str, sym: Sym) {
        {
            let Some(macro_def) = self.env.meaning(sym).as_macro().cloned() else { return };
            let source = crate::engine::tex::detokenize(&macro_def.replacement_text, &self.out.interner);
            let source = squeeze(&source);
            let tokens = macro_def.replacement_text.to_vec();
            // A field the run never set holds the format's default. Its own
            // definitions stand where the field was set (`\gdef\@title`).
            let Some(at) = self.out.facts.defs.iter().rev().find(|d| d.name == sym).map(|d| d.span) else { return };
            let expanded = self.aside(|m| m.expand_as_pdf_string(&tokens, at));
            let text = squeeze(&self.pdf_string_text(&expanded));
            // `\maketitle` empties `\@title` once it has set it. The title
            // is what it held before.
            if text.is_empty() {
                return;
            }
            self.out.metadata.retain(|entry| entry.field != field);
            self.out.metadata.push(Metadata { field, text, source });
        }
    }

    /// `f`, run as satex's own work that no TeX run does (`\title` rendered
    /// as a PDF string), then the path put back as it was: the groups and
    /// conditionals it left open, its writes, cuts and errors (siunitx's
    /// `\day` is `d` in a PDF string) are not the document's.
    fn aside<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let (state, env, limits) = (self.save_path(), self.env.clone(), self.out.limits.clone());
        let facts = &self.out.facts;
        let kept = (facts.diagnostics.clone(), facts.occurrences.len(), facts.raised.len(), self.tex_errors);
        let out = f(self);
        self.restore_path(state);
        // The uses go on: a copy starts without them ([`crate::engine::env::LastUse`]).
        let touched = std::mem::take(&mut self.env.touched);
        (self.env, self.out.limits) = (env, limits);
        self.env.touched = touched;
        let facts = &mut self.out.facts;
        facts.diagnostics = kept.0;
        facts.occurrences.truncate(kept.1);
        facts.raised.truncate(kept.2);
        self.tex_errors = kept.3;
        out
    }

    /// The document-properties form of a token list.  With hyperref loaded
    /// its own `\pdfstringdef\⟨cs⟩{⟨text⟩}` makes it (hyperref manual,
    /// "PDF strings"), and `\⟨cs⟩` is read back.  Without it the list is
    /// expanded, and what is left of it as characters is the text. Run it
    /// [`Machine::aside`]: it changes the state.
    fn expand_as_pdf_string(&mut self, tokens: &[Token], span: Span) -> Vec<Token> {
        // hyperref's PDF string, else what LaTeX writes text with
        // (`\protected@edef`, `\protect` as `\noexpand`): a robust `\\`
        // stays a command.
        let definer = ["pdfstringdef", "protected@edef"]
            .into_iter()
            .filter_map(|name| self.out.interner.lookup(name))
            .find(|&sym| self.env.meaning(sym).as_macro().is_some());
        if let Some(define) = definer {
            // A name of satex's own (`\u{4}`), which no query shows.
            let target = self.intern("\u{4}pdfstring");

            let mut run = vec![Token::new(Tok::Cs(define), span), Token::new(Tok::Cs(target), span)];
            run.push(Token::new(Tok::Chr('{', Catcode::Begin), span));
            run.extend_from_slice(tokens);
            run.push(Token::new(Tok::Chr('}', Catcode::End), span));
            self.run_tokens(Rc::from(run));
            let body = self.env.meaning(target).as_macro().map(|m| m.replacement_text.to_vec()).unwrap_or_default();
            if self.name(define) != "pdfstringdef" {
                return body;
            }
            return decode_pdf_string(&self.text_of(&body))
                .chars()
                .map(|c| Token::new(Tok::Chr(c, text_catcode(c)), span))
                .collect();
        }
        self.pdf_string = true;
        let expanded = self.expand_reported(tokens);
        self.pdf_string = false;
        expanded
    }

    /// The text an expanded token list contributes to a PDF string.
    ///
    /// A PDF string holds characters, so that is what survives: letters,
    /// other characters and spaces. Everything else sets type rather than
    /// text and hyperref removes it after expanding what it can
    /// (hyperref.sty, `\HyPsd@CheckCatcodes`). Math is dropped with its
    /// delimiters, since a formula is not text either.
    fn pdf_string_text(&self, tokens: &[Token]) -> String {
        let mut out = String::new();
        let mut i = 0;
        while i < tokens.len() {
            let token = tokens[i];
            i += 1;
            match token.tok {
                Tok::Chr(c, Catcode::Letter | Catcode::Other | Catcode::Active) => out.push(c),
                Tok::Chr(_, Catcode::Space | Catcode::Eol) => out.push(' '),
                Tok::Chr(_, Catcode::Math) => {
                    while let Some(token) = tokens.get(i) {
                        i += 1;
                        if token.is_cat(Catcode::Math) {
                            break;
                        }
                    }
                }
                // A command that survived expansion, a parameter, a brace, a
                // sub- or superscript: none of them is a character.
                Tok::Cs(sym) => {
                    let scan = self.env.meaning(sym).prim().and_then(pdf_string_skip);
                    if let Some(scan) = scan {
                        skip_scanned(tokens, &mut i, scan);
                    }
                }
                Tok::Chr(..) | Tok::Param(_) => {}
            }
        }
        out
    }

    /// A `.ins` batch file is written in docstrip's commands.  satex models
    /// them and keeps its models pinned: `\input docstrip` reads a program
    /// whose own definitions write files.
    fn install_docstrip(&mut self) {
        self.docstrip = true;
        for (sym, meaning) in crate::engine::builtins::docstrip_meanings(&mut self.out.interner) {
            self.pinned.insert(sym);
            self.env.set(sym, Binding::builtin(meaning), true);
        }
    }

    /// tex.web §§ 222-240: INITEX starts every parameter at zero, glue at
    /// zero glue and token lists empty, and then sets the few that are not.
    fn install_parameters(&mut self) {
        use crate::engine::builtins::Primitive as P;
        use crate::engine::value::Value;
        let engine = self.out.plugins.engine;
        let table = initial_meanings(&mut self.out.interner, engine);
        for (sym, meaning) in table {
            let zero = match meaning {
                // A parameter the engine range-checks starts where the
                // engine starts it, which is not always zero.
                Meaning::Primitive(P::IntegerParameter) => {
                    let name = self.out.interner.name(sym);
                    Value::Int(
                        crate::engine::builtins::limit(name, engine)
                            .and_then(|l| l.start())
                            .or_else(|| crate::engine::builtins::initial(name, engine))
                            .unwrap_or(0),
                    )
                }
                // tex.web § 215: the main vertical list also starts with
                // `\prevdepth` at `ignore_depth`.
                Meaning::Primitive(P::DimenParameter) => {
                    let name = self.out.interner.name(sym);
                    Value::Dimen(match crate::engine::builtins::owned(name) {
                        Some(crate::engine::builtins::Owned::List { fresh, .. }) => fresh,
                        _ => crate::engine::builtins::initial(name, engine).unwrap_or(0),
                    })
                }
                Meaning::Primitive(P::GlueParameter { mu: false }) => Value::Glue(Default::default()),
                Meaning::Primitive(P::GlueParameter { mu: true }) => Value::MuGlue(Default::default()),
                Meaning::Primitive(P::TokensParameter) => Value::Toks(Rc::from(Vec::new())),
                _ => continue,
            };
            if matches!(self.env.value(sym), Value::Unknown) {
                self.env.set_value(sym, zero, true);
            }
        }
        for (name, value) in [
            ("escapechar", i64::from(b'\\')),
            ("endlinechar", 13),
            ("tolerance", 10_000),
            ("hangafter", 1),
            ("maxdeadcycles", 25),
            ("mag", 1000),
        ] {
            let sym = self.intern(name);
            self.env.set_value(sym, crate::engine::value::Value::Int(value), true);
        }
        if self.out.plugins.engine.has_luatex()
            && let Some(version) = crate::plugins::lua::engine_version(&self.cfg)
        {
            let sym = self.intern("luatexversion");
            self.env.set_value(sym, crate::engine::value::Value::Int(version), true);
        }
    }

    /// tex.web § 241: a job starts with `\year`, `\month`, `\day` and
    /// `\time` set from the clock, which is what `\today` prints.
    /// `clock: unknown` leaves them unknown: a document may never rely on
    /// the date it is compiled at. Installed again once the format is in
    /// place: what the kernel build read of the clock is the kernel's, the
    /// document's first read is its own.
    pub(super) fn install_clock(&mut self) {
        let clock = self.cfg.clock.resolve();
        self.clock = clock;
        self.clock_read_at = None;
        for (name, part, lo, hi) in CLOCK {
            let value = clock.map_or_else(|| clock_unknown(lo, hi), |at| crate::engine::value::Value::Int(part(&at)));
            let sym = self.intern(name);
            self.env.set_value(sym, value, true);
        }
        // pdfTeX manual: `\pdfcreationdate` is `D:YYYYMMDDHHmmSS` followed by `Z` or `±HH'mm'`.
        let span = Span { file: self.out.main_file, ..Span::default() };
        let date = match clock {
            Some(at) => {
                let (h, m, _) = at.offset().as_hms();
                let zone = if (h, m) == (0, 0) {
                    "Z".to_string()
                } else {
                    format!("{}{:02}'{:02}'", if h < 0 || m < 0 { '-' } else { '+' }, h.abs(), m.abs())
                };
                let (date, time) = (at.date(), at.time());
                let (y, mo, d) = (date.year(), u8::from(date.month()), date.day());
                let text =
                    format!("D:{y:04}{mo:02}{d:02}{:02}{:02}{:02}{zone}", time.hour(), time.minute(), time.second());
                self.text_tokens(&text, span)
            }
            None => self.unknown_pdf_date(span),
        };
        let job = self.job_name();
        let job = self.text_tokens(&job, span);
        for (name, text) in [(CREATION_DATE, date), (JOB_NAME, job)] {
            let meaning = self.make_macro(Default::default(), text);
            let sym = self.intern(name);
            self.env.set(sym, Binding { global: true, ..Binding::builtin(meaning) }, true);
        }
    }

    /// The text of the engine input `name` ([`CREATION_DATE`], [`JOB_NAME`]) at `span`, read
    /// as the meaning of a name no document spells: a package cache keys a segment that
    /// looks at the text on it, and fills it in where an `\edef` only stores it.
    pub(crate) fn ambient_text(&mut self, name: &str, span: Span) -> Option<Vec<Token>> {
        let sym = self.intern(name);
        let text = self.env.meaning(sym).as_macro()?.replacement_text.clone();
        Some(text.iter().map(|t| Token::new(t.tok, span)).collect())
    }

    /// The name whose text an expandable primitive of meaning `meaning` prints, if it
    /// prints an engine input ([`Machine::ambient_text`]).
    fn ambient_source(&mut self, meaning: &Meaning) -> Option<Sym> {
        use crate::engine::builtins::{Convert, TextOf};
        let name = match meaning.prim()? {
            Primitive::Text(TextOf::JobName) => JOB_NAME,
            // an older XeTeX's date is no copy of the input ([`Machine::creation_date`])
            Primitive::Convert(Convert::CreationDate) if !self.date_overreads() => CREATION_DATE,
            _ => return None,
        };
        Some(self.intern(name))
    }

    /// Whether the token being expanded stands in the body of the `\edef` being defined,
    /// not in a scan inside it.
    fn own_edef_body(&self) -> bool {
        self.def_body_depth == Some(self.edef_depth)
            && self.copy_target.is_some_and(|(_, depth)| depth == self.edef_depth)
    }

    /// A read of the parameter `sym`: a clock parameter's read is noted ([`Machine::clock_read`]).
    /// A package reads the job's clock like the document: its cache keys the read on the value,
    /// so a segment that read one date replays only at that date.
    pub(crate) fn note_clock(&mut self, sym: Sym, span: Span) {
        if CLOCK.iter().any(|(n, ..)| *n == self.out.interner.name(sym)) {
            self.clock_read(span);
        }
    }

    /// The clock was read: the document is analyzed as if compiled now (or
    /// at the configured date), which [`Machine::say_clock`] says once.
    pub(crate) fn clock_read(&mut self, span: Span) {
        self.clock_read_at.get_or_insert(span);
    }

    /// The clock assumption, once, where the run ends: not while the kernel
    /// or a package cache is built, whose diagnostics are kept and replayed.
    fn say_clock(&mut self) {
        let Some(span) = self.clock_read_at.take() else { return };
        let at = match self.cfg.clock {
            crate::project::config::Clock::At(at) => crate::project::config::Clock::At(at).to_string(),
            _ => self.clock.map(|at| crate::project::config::Clock::At(at).to_string()).unwrap_or_default(),
        };
        if at.is_empty() {
            return;
        }
        self.diagnose(
            Severity::Assumption,
            "clock-assumed",
            span,
            format!("the document is assumed to be compiled at {at} (`clock:` in satex.yaml sets or unsets the date)"),
        );
    }

    /// `\pdfcreationdate`: the date the job started at ([`Machine::install_clock`]), which
    /// assignments to `\year` and its like do not move (pdfTeX manual).
    pub(crate) fn creation_date(&mut self, span: Span) -> Vec<Token> {
        self.clock_read(span);
        let mut text = match self.ambient_text(CREATION_DATE, span) {
            Some(text) => text,
            None => self.unknown_pdf_date(span),
        };
        // an older XeTeX's date runs on into the string pool: printed characters, perhaps none
        if self.date_overreads() {
            let printed = crate::engine::tex::TextClass::PRINTED;
            text.push(self.unknown_text(Unk::Class(printed, false, None, &[]), span));
        }
        text
    }

    /// Whether `\creationdate` prints more than the date ([`crate::engine::commands::xetex_date_overreads`]).
    fn date_overreads(&self) -> bool {
        self.out.plugins.engine == crate::project::config::Engine::XeTeX
            && crate::engine::commands::xetex_date_overreads()
    }

    /// A date of the form `\pdfcreationdate` gives, its digits unknown:
    /// fourteen digits, then one of the three zone forms.
    pub(crate) fn unknown_pdf_date(&mut self, span: Span) -> Vec<Token> {
        let unknown_digits = |n: usize| -> Vec<Token> {
            vec![Token::new(Tok::Chr(crate::engine::tex::UNKNOWN_DIGIT, Catcode::Other), span); n]
        };
        let mut out = self.text_tokens("D:", span);
        out.extend(unknown_digits(14));
        let mut plus = self.text_tokens("+", span);
        plus.extend(unknown_digits(2));
        plus.extend(self.text_tokens("'", span));
        plus.extend(unknown_digits(2));
        plus.extend(self.text_tokens("'", span));
        let mut minus = plus.clone();
        minus[0] = Token::new(Tok::Chr('-', Catcode::Other), span);
        let zone = self.text_tokens("Z", span);
        let zone = self.one_of(vec![Rc::from(zone), Rc::from(plus), Rc::from(minus)], span);
        out.push(zone);
        out
    }

    /// What the output target decides before the document is read: the value
    /// of `\pdfoutput`, which every `\ifpdf` and driver test is built on.
    fn install_output(&mut self) {
        let output = self.out.plugins.output;
        let value = crate::engine::value::Value::Int(output.pdfoutput());
        for name in ["pdfoutput", "outputmode"] {
            let sym = self.intern(name);
            if self.env.is_defined(sym) {
                self.env.set_value(sym, value.clone(), true);
            }
        }
    }

    fn install_format(&mut self) {
        // A ConTeXt run never reads a kernel file: its format is built from
        // `cont-en` on top of ConTeXt's own Lua layer, which satex does not
        // interpret.  `none` asks for the same thing deliberately.
        let kernel = self.out.plugins.kernel;
        let Some(kernel_file) = kernel.source() else {
            if kernel == crate::plugins::Kernel::Context {
                self.diagnose(
                    Severity::Info,
                    "context-kernel",
                    Span::default(),
                    "ConTeXt support is experimental: its kernel is not interpreted, so only \
                     the engine primitives are known here"
                        .into(),
                );
            }
            self.run_without_format();
            return;
        };
        let source = self
            .cfg
            .load
            .format
            .then(|| {
                let base = self.base.clone();
                self.resolver.resolve(kernel_file, LoadKind::Input, &base)
            })
            .flatten();
        let Some(source) = source else {
            self.run_without_format();
            return;
        };
        let cache_dir = self.cache_dir();
        let roots = self.cache_roots();

        // A missing or stale cache is rebuilt below. It says nothing about
        // the document, so it is no finding, only a notice on stderr.
        // One build at a time, in this process and across processes: runs
        // that miss together wait for it and read what it stored.
        let (mut _building, mut _across) = (None, None);
        let mut rebuilt: Option<String> = if cache_dir.is_none() {
            Some("cache disabled".into())
        } else {
            self.cfg.cache.rebuild.then(|| "asked for (cache.rebuild)".into())
        };
        let keys = self.kernel_keys();
        if let (Some(directory), false) = (&cache_dir, self.cfg.cache.rebuild) {
            let mut cached = self.load_format(directory, &source, keys);
            if cached.is_err() {
                _building = Some(crate::caches::format::BUILDING.lock().unwrap_or_else(|e| e.into_inner()));
                let target = crate::caches::format::cache_file(
                    directory,
                    &source,
                    self.out.plugins.engine.as_str(),
                    keys[0],
                    &roots,
                );
                // The background builder takes none: no run waits on it.
                _across = (!self.cfg.cache.index.background)
                    .then(|| {
                        crate::caches::format::build_lock(
                            &target,
                            std::time::Duration::from_secs(self.cfg.limits.lock_seconds),
                        )
                    })
                    .flatten();
                cached = self.load_format(directory, &source, keys);
            }
            match cached {
                Err(reason) => {
                    // The reason is said at every verbosity: a rebuild costs
                    // minutes, so a run that asks for one says why.
                    let name = source.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                    rebuilt = Some(reason.clone());
                    crate::util::progress::step(
                        &format!("building kernel cache from {name}"),
                        &reason,
                        "this may take a couple of minutes",
                    );
                }
                Ok((cached, key)) => {
                    let definitions = cached.definitions();
                    for (path, kind) in cached.files().to_vec() {
                        self.cached_lines +=
                            std::fs::read(&path).map_or(0, |b| b.iter().filter(|&&c| c == b'\n').count() as u64);
                        self.register_file(path, kind);
                    }
                    self.out.kernel_sites = cached
                        .sites()
                        .iter()
                        .map(|&(sym, file, line, col)| (Sym(sym), Span::new(file, line, col)))
                        .collect();
                    self.wild = cached.wild().clone();
                    // The cache carries what the kernel build diagnosed.
                    self.restore_format_diagnostics(&cached);
                    let definers = cached.definers().to_vec();
                    self.lua.dumped = Rc::new(cached.lua().to_vec());
                    let deltas = cached.install(&mut self.out.interner, &mut self.env);
                    self.catcodes = self.format_catcodes(&deltas);
                    self.replay_calls();
                    self.out.format = Some(FormatInfo {
                        source: source.display().to_string(),
                        definitions,
                        cached: true,
                        cache: Some(
                            crate::caches::format::cache_file(
                                directory,
                                &source,
                                self.out.plugins.engine.as_str(),
                                key,
                                &roots,
                            )
                            .display()
                            .to_string(),
                        ),
                        reached: 0,
                        lines: 0,
                        steps: 0,
                        rebuilt: None,
                        definers,
                        catcodes: deltas,
                    });
                    return;
                }
            }
        }

        let Ok(text) = crate::project::overlay::read_bytes(&source).map(|b| crate::engine::source::decode(&b)) else {
            self.run_without_format();
            return;
        };
        // What the run looked up before is the document's, not the kernel's.
        let asked: HashSet<(String, LoadKind)> = self.resolver.lookups().map(|(key, _)| key.clone()).collect();
        let plain = self.format_catcodes(&[]);
        // The kernel is read under the table it hands on (see below).
        self.catcodes = plain.clone();
        self.catcodes.at_letter(true);
        let id = self.register_file(source.display().to_string(), LoadKind::Input);
        let below = self.input.len();
        self.input.push(Frame::File {
            mouth: Rc::new(Mouth::file(&text, id)),
            package: None,
            depth: 0,
            conds: 0,
            eof_seen: false,
            ends_at: None,
        });
        // A format is dumped by a job of its own, named after the program (tex.web § 1337), not
        // by the document: `hyphen.cfg` asks for `babel-\jobname.cfg`.
        let job = self.text_tokens(self.out.plugins.engine.program(), Span::default());
        let (job, name) = (self.make_macro(Default::default(), job), self.intern(JOB_NAME));
        self.env.set(name, Binding { global: true, ..Binding::builtin(job) }, true);
        self.budget = Some(self.cfg.limits.format_steps);
        let lines = text.lines().count() as u32;
        self.format_progress = Some(self.input.len() - 1);
        let job_lists = self.lists_state();
        // The kernel's graph and call graphs are dropped below, cached or not: build only the vertices.
        (self.building_kernel, self.out.graph.vertices_only) = (true, true);
        self.run();
        (self.building_kernel, self.out.graph.vertices_only) = (false, false);
        // A kernel cut short leaves its files open: the format ends where the cut was, and the
        // document never reads the rest of latex.ltx as its own text.
        while self.input.len() > below {
            self.pop_frame();
        }
        // tex.web § 1335: `\dump` ended the format's job, not the document's.
        self.job_ended = false;
        let kernel_steps = self.out.steps;
        self.budget = None;
        let engine = self.out.plugins.engine.as_str();
        crate::util::progress::done(&format!("built {engine} kernel cache"), self.started.elapsed());
        // The kernel build has a clock of its own; the document's starts after it.
        self.started = std::time::Instant::now();
        self.format_progress = None;

        let truncated = self.halted;
        // Stopped by anything but its own step budget (a newer text, time, memory): no job without
        // a loaded format (tex.web § 1337 `final_end`), else the document finds kernel names undefined.
        let stopped = truncated && kernel_steps < self.cfg.limits.format_steps;
        let reached =
            self.out.facts.defs.iter().filter(|def| def.span.file == id).map(|def| def.span.line).max().unwrap_or(0);
        // latex.ltx's own loops set the ASCII codes it dumps (`^^@` 15, `^^L` and
        // 1-31 active on pdfTeX). 128-255 stay letters: satex reads characters,
        // where utf8.def makes the bytes active.
        let kernel: Vec<(char, u8)> = self.catcodes.diff(&plain).into_iter().filter(|(c, _)| c.is_ascii()).collect();
        self.catcodes = self.format_catcodes(&kernel);
        let preload_truncated = self.run_preload();
        let sites: Vec<(u32, u16, u32, u32)> = {
            let mut seen: HashMap<Sym, Span> = HashMap::default();
            for def in &self.out.facts.defs {
                seen.insert(def.name, def.span);
            }
            self.out.kernel_sites = seen.clone();
            seen.into_iter().map(|(sym, span)| (sym.0, span.file, span.line, span.col)).collect()
        };
        let definers = {
            let files = &self.out.files;
            crate::caches::exports::written(&self.out.facts.defs, &self.out.interner, |f| {
                files.get(usize::from(f)).map(|f| f.path.clone())
            })
        };
        self.forget_facts();
        (self.halted, self.out.exhausted) = (stopped, stopped);
        let format = FormatInfo {
            source: source.display().to_string(),
            definitions: self.env.meaning_count(),
            cached: false,
            cache: None,
            reached,
            lines,
            steps: kernel_steps,
            rebuilt,
            definers: definers.clone(),
            catcodes: kernel.clone(),
        };
        if truncated {
            self.diagnose(
                Severity::Unsupported,
                "format-truncated",
                Span::default(),
                format!("{} was not read to the end", source.display()),
            );
        } else if !format.complete() {
            self.diagnose(
                Severity::Unsupported,
                "format-incomplete",
                Span::default(),
                format!(
                    "{} was interpreted to line {reached} of {lines}. Names defined after that \
will look undefined",
                    source.display()
                ),
            );
        }
        // A kernel read only partly is not kept: a later run, perhaps of a
        // build that reads it to the end, would install it as the format.
        let complete = format.complete();
        self.out.format = Some(format);
        self.pinned.clear();
        // A format carries no open files or streams (tex.web § 1299): the run
        // that built it goes on as one that loads it, else cold and warm
        // runs key their package caches apart.
        self.streams = Rc::default();
        self.outputs = Rc::default();
        self.pending = Rc::default();
        self.carried.stream_paths.clear();
        self.carried.stream_read = None;
        self.stream_files.clear();
        self.section = None;
        self.docstrip_dir = None;
        // Nor lists: the job starts on the empty page a loaded format starts on.
        self.set_lists_state(job_lists);
        // The kernel stops at `\dump` inside its own `\input` call: leaving
        // it set would date `\everyjob`'s messages to latex.ltx.
        self.file_call = None;
        self.file_calls.clear();

        // LuaTeX dumps no Lua state: a job starts with a fresh one, and `\everyjob`
        // runs `ltluatex`, luaotfload and expl3's Lua again (LuaTeX manual, "Lua
        // general"). So the cache, which carries no Lua state, loses nothing.
        crate::plugins::lua::fresh(self);
        // A kernel the stack cut is this build's, not the kernel's.
        let cacheable = self.cfg.cache.enabled && !truncated && !preload_truncated && complete && !self.stack_cut;
        // Every file the kernel was read from, in order, minus the document itself,
        // so installing this cache hands out the same file numbers the cached spans carry.
        let files: Vec<(String, LoadKind)> =
            self.out.files.iter().skip(1).map(|file| (file.path.clone(), file.kind)).collect();
        // a file that changed while the run read it: what the run built is no cache of either text
        let still = |f: &(String, LoadKind)| {
            self.read_stamps.get(&f.0).is_none_or(|&then| then == crate::caches::format::stamp(Path::new(&f.0)))
        };
        let cacheable = cacheable && files.iter().all(still);
        let captured =
            Format::capture(&source, &self.out.interner, &self.env, files, sites, &self.wild, &roots).map(|format| {
                format
                    .diagnosed(&self.out.facts.diagnostics, &self.gaps)
                    .with_definers(definers)
                    .with_lua(self.lua.dumped.to_vec())
                    .with_catcodes(kernel.clone())
                    .with_lookups(self.resolver.lookups().filter(|(key, _)| !asked.contains(*key)), &roots)
            });
        // A kernel that read a file outside the TeX trees is this project's own.
        let preload_key = keys[usize::from(!captured.as_ref().is_some_and(Format::shared))];
        if let (Some(format), Some(dir)) = (&mut self.out.format, &cache_dir) {
            let engine = self.out.plugins.engine.as_str();
            format.cache = Some(
                crate::caches::format::cache_file(dir, &source, engine, preload_key, &roots).display().to_string(),
            );
        }
        // Go on from the captured format whether it is stored or not, as a run that reads the
        // cache does: a cache never changes an answer, and cold, warm and uncached runs start the
        // document from the same state. Read back from disk where it was stored: the bytes share
        // no macro body between names, the capture does, and kept call effects are keyed by body.
        if let Some(captured) = captured {
            let stored = match (cacheable, &cache_dir) {
                (true, Some(directory)) => {
                    let stored = captured.store(
                        directory,
                        &source,
                        self.out.plugins.engine.as_str(),
                        preload_key,
                        self.cfg.eviction_bound(),
                        &roots,
                    );
                    if let (Err(e), true) = (&stored, self.cfg.verbose >= 1) {
                        crate::util::progress::note!("satex: the kernel cache could not be written: {e}");
                    }
                    let engine = self.out.plugins.engine.as_str();
                    let bound = self.cfg.eviction_bound();
                    stored.ok().and_then(|_| Format::load(directory, &source, engine, preload_key, bound, &roots).ok())
                }
                _ => None,
            };
            stored.unwrap_or(captured).install(&mut self.out.interner, &mut self.env);
            // the installed bindings name no vertex of the kernel's graph
            self.out.graph = self.out.graph.cleared();
        }
        self.out.calls = CallGraph::default();
        self.out.observed = CallGraph::default();
        self.replay_calls();
        if self.cfg.verbose >= 1 && self.cfg.cache.enabled && !cacheable {
            crate::util::progress::note!(
                "satex: the kernel is not cached: {}",
                if truncated {
                    "latex.ltx was not read to the end"
                } else if preload_truncated {
                    "the preloaded format was cut short"
                } else {
                    "latex.ltx was interpreted only in part"
                }
            );
        }
    }

    /// The keys a kernel cache is stored under beside its source and engine: the one every
    /// project shares, and this project's own for a kernel that read a file outside the TeX
    /// trees. Both hold the configuration it was interpreted under and the names the run had
    /// before it (a [`Sym`] made earlier must stay the same name after the install). The shared
    /// one of a stock kernel leaves out what only a document's run reads
    /// ([`crate::project::config::Config::kernel`]). A preloaded format keys both: a document
    /// starting from its own format cannot share a cache with one starting from the stock kernel.
    fn kernel_keys(&self) -> [u64; 2] {
        use crate::caches::format::digest;
        let roots = self.cache_roots();
        let local = |p: &PathBuf| PathBuf::from(roots.canonical(&p.display().to_string()));
        let settings = self.cfg.interpretation(&local, self.out.plugins.shell_escape);
        let of = |c: &crate::project::config::Config| digest(serde_json::to_string(c).unwrap_or_default().as_bytes());
        let names = (0..self.out.interner.len())
            .fold(0, |h: u64, i| h.rotate_left(5) ^ digest(self.out.interner.name(Sym(i as u32)).as_bytes()));
        let mut own = of(&settings) ^ names;
        let shared = match self.out.plugins.preload.as_ref().and_then(|p| p.source.as_ref()) {
            Some(source) => {
                own ^= digest(roots.encode(&source.display().to_string()).as_bytes());
                if let Some(content) = crate::caches::format::content_hash(source) {
                    own ^= digest(&content.to_le_bytes());
                }
                own
            }
            None => of(&settings.kernel(self.out.plugins.engine != crate::project::config::Engine::LuaTeX)) ^ names,
        };
        [shared, own ^ digest(self.base.display().to_string().as_bytes()).rotate_left(1)]
    }

    /// The kernel cache this run may install and the key it has: one whose every file lookup
    /// finds here what it found where the kernel was read.
    fn load_format(&mut self, dir: &Path, source: &Path, keys: [u64; 2]) -> Result<(Format, u64), String> {
        let (roots, base, bound) = (self.cache_roots(), self.base.clone(), self.cfg.eviction_bound());
        let mut miss = None;
        for key in keys {
            let loaded = Format::load(dir, source, self.out.plugins.engine.as_str(), key, bound, &roots);
            let other = loaded.as_ref().ok().and_then(|format| {
                let mut all = format.lookups(&roots);
                all.find(|(name, kind, found)| self.resolver.resolve(name, *kind, &base) != *found)
                    .map(|l| l.0.to_string())
            });
            match (loaded, other) {
                (Ok(format), None) => return Ok((format, key)),
                (Ok(_), Some(name)) => miss = Some(format!("{name} is another file here")),
                (Err(reason), _) => miss = miss.or(Some(reason)),
            }
        }
        Err(miss.unwrap_or_default())
    }

    /// Interpret the preamble a project dumps into its own format (what a `.fmt`
    /// built by `mylatexformat` holds), so its definitions are in place before the
    /// document is read. Returns whether it was cut short, leaving the format incomplete.
    /// The document that loads the package or class at `path` as any document does
    /// (`load.alone`): what the file expects first, a package under a class, then an empty
    /// body. `None` where the setting is empty, or the name does not find this very file.
    fn document_around(&mut self, path: &Path, kind: LoadKind) -> Option<String> {
        let class = self.cfg.load.alone.clone();
        let name = path.file_stem().filter(|_| kind.is_package() || kind == LoadKind::Class)?.to_str()?.to_string();
        let found = self.resolver.resolve(&name, kind, &self.base.clone()).filter(|_| !class.is_empty())?;
        let same = |a: &Path, b: &Path| a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(a, b)| a == b);
        if !same(&found, path) {
            return None;
        }
        let mut text = self.expected(kind);
        if kind == LoadKind::Class {
            text.push_str(&format!("\\documentclass{{{name}}}\n"));
        } else {
            if !text.starts_with("\\documentclass") {
                text.insert_str(0, &format!("\\documentclass{{{class}}}\n"));
            }
            text.push_str(&format!("\\usepackage{{{name}}}\n"));
        }
        Some(text + "\\begin{document}\n\\end{document}\n")
    }

    /// What the file expects loaded before it (`load.expect`), as a document
    /// would write it: a class by `\documentclass` where the file is no
    /// document itself, the rest by `\RequirePackage`.
    fn expected(&mut self, kind: LoadKind) -> String {
        let expect = self.cfg.load.expect.clone();
        let base = self.base.clone();
        let mut text = String::new();
        for name in &expect {
            let class = kind != LoadKind::Input
                && text.is_empty()
                && self.resolver.resolve(name, LoadKind::Class, &base).is_some();
            let command = if class { "documentclass" } else { "RequirePackage" };
            text.push_str(&format!("\\{command}{{{name}}}\n"));
        }
        text
    }

    /// [`Machine::expected`], read first.
    fn push_expected(&mut self, kind: LoadKind) {
        let text = self.expected(kind);
        if text.is_empty() {
            return;
        }
        let id = self.register_file("<load.expect>".to_string(), LoadKind::Input);
        self.input.push(Frame::File {
            mouth: Rc::new(Mouth::file(&text, id)),
            package: None,
            depth: 0,
            conds: 0,
            eof_seen: false,
            ends_at: None,
        });
    }

    fn run_preload(&mut self) -> bool {
        let Some(source) = self.out.plugins.preload.as_ref().and_then(|p| p.source.clone()) else {
            return false;
        };
        let Ok(text) = crate::project::overlay::read_bytes(&source).map(|b| crate::engine::source::decode(&b)) else {
            self.diagnose(
                Severity::Warning,
                "preload-unreadable",
                Span::default(),
                format!("cannot read {}", source.display()),
            );
            return false;
        };
        let text = crate::plugins::preload::dumped_part(&text).to_string();
        let id = self.register_file(source.display().to_string(), LoadKind::Input);
        // A run of its own: the preamble neither inherits the kernel's spent steps
        // nor leaves anything on the input stack for the document to read as its own.
        (self.out.steps, self.out.load_steps, self.out.served_steps) = (0, 0, 0);
        self.halted = false;
        self.input.push(Frame::Boundary);
        let base = self.input.len();
        self.input.push(Frame::File {
            mouth: Rc::new(Mouth::file(&text, id)),
            package: None,
            depth: 0,
            conds: 0,
            eof_seen: false,
            ends_at: None,
        });
        self.budget = Some(self.cfg.limits.format_steps);
        self.run();
        self.budget = None;
        while self.input.len() >= base {
            self.pop_frame();
        }
        if !self.halted {
            return false;
        }
        self.diagnose(
            Severity::Unsupported,
            "preload-truncated",
            Span::default(),
            format!("{} was not read to the end", source.display()),
        );
        true
    }

    fn cache_dir(&self) -> Option<PathBuf> {
        if !self.cfg.cache.enabled {
            return None;
        }
        self.cfg.cache.dir.clone().or_else(format::default_cache_dir)
    }

    /// The table a LaTeX format hands to a document. A package or class
    /// read as the main file has `@` a letter, as `\usepackage` gives it.
    fn format_catcodes(&self, kernel: &[(char, u8)]) -> CatcodeTable {
        let mut table = CatcodeTable::latex();
        table.apply(kernel);
        let package = self.out.files.get(self.out.main_file as usize).is_some_and(|f| f.kind.is_package());
        table.at_letter(self.cfg.at_letter || package);
        table
    }

    /// No format: the run starts from the engine's primitives, as `initex`
    /// does.  Only a format that was asked for and not found is reported.
    fn run_without_format(&mut self) {
        if self.cfg.load.format {
            self.diagnose(
                Severity::Warning,
                "no-format",
                Span::default(),
                "no latex.ltx was found, only the engine's primitives are known".into(),
            );
        }
    }

    /// The kernel is not the user's code, so it contributes meanings but no
    /// findings.
    fn forget_facts(&mut self) {
        // Definitions and uses belong to the kernel, not the document. Diagnostics
        // about how well it was read do not. The budget starts again for the document.
        self.halted = false;
        // A run that installs the kernel from its cache has not learnt the
        // counter namespace yet either. Both learn it the same way.
        self.counter_namespace = None;
        self.out.exhausted = false;
        (self.out.steps, self.out.load_steps, self.out.served_steps) = (0, 0, 0);
        // A cached kernel brings no charged lines: the guard starts as it does there.
        self.guard = LineGuard {
            tally: std::mem::take(&mut self.guard.tally),
            choices: std::mem::take(&mut self.guard.choices),
            ..Default::default()
        };
        self.settle_guard();
        // Steps of the kernel's: a build would otherwise leave the document's
        // loops open to the stall check a cached kernel leaves them closed to.
        self.region = Region::default();
        self.out.facts.defs.clear();
        self.out.facts.expansions.clear();
        self.color_specs = Default::default();
        self.out.facts.occurrences.clear();
        self.out.facts.loads.clear();
        self.out.facts.shapes.clear();
        self.call_shape = None;
        self.definition_sites = Default::default();
        self.site_one_ofs = Default::default();
        self.keep_site_rests();
        self.expansion_sites = Default::default();
        self.out.facts.spaces.clear();
        self.out.facts.kept_spaces.clear();
        self.out.facts.overfull.clear();
        self.out.facts.text = crate::analysis::facts::Text::default();
        self.out.font_states.truncate(1);
        self.font_watch = FontWatch::default();
        self.out.facts.conditionals.clear();
        self.cond_sites.clear();
        // What the kernel run left that a cached kernel does not bring:
        // visit counts, summaries, counters and the typed-name table (kept,
        // a built run forked 50x more than a cached one on the same document).
        self.call_runs = Default::default();
        (self.memos, self.memo_codes, self.memo_seen, self.memo_bytes) = Default::default();
        self.call_recs = Rc::default();
        self.set_memo_floor(None);
        self.scratch = Scratch::default();
        self.carried = Carried::default();
        self.unknown_chars.clear();
        (self.source_progress, self.lines_read) = (0, 0);
        // The counters names are made of, as a cached kernel leaves them.
        (self.digits_made, self.line_seq) = Default::default();
        self.own_files.clear();
        self.last_file = None;
        self.join_commands.clear();
        self.join_hooks.clear();
        // Bound before any path parts, so every path has them.
        self.typed_syms = None;
        self.typed_syms();
        self.kind_constants = Default::default();
    }

    /// A package read and the same package replayed from its cache must
    /// leave the same state. The cache carries meanings, not the
    /// termination tables or site counts, so both forget those here, as
    /// the document start does for the kernel's ([`Machine::forget_facts`]).
    pub(crate) fn end_cacheable_load(&mut self) {
        self.cacheable_load = None;
        (self.guard.lines, self.guard.forks) = std::mem::take(&mut self.guard.held);
        self.settle_guard();
        #[cfg(test)]
        package_cache::note_load_end(&self.carried, self.guard.lines.len(), (self.line_seq, self.digits_made));
        self.leave_load();
    }

    /// Called before the site table is written without the log (a load ends, a replay
    /// brings its sites): a save of a site's first fields becomes one of the whole site,
    /// with the rest it had then, which is the one of its next whole save, else the one
    /// it has now. So a rerun still starts from every site as the command found it.
    pub(crate) fn keep_site_rests(&mut self) {
        let mut heads: LookupMap<(Span, Sym), Vec<usize>> = LookupMap::default();
        let whole = |undo: &mut Vec<Undo>, at: usize, rest: Site| {
            if let Undo::Head(key, head) = undo[at] {
                undo[at] = Undo::Site(key, rest.with_head(head));
            }
        };
        for i in self.undo_kept.min(self.undo.len())..self.undo.len() {
            match self.undo[i] {
                Undo::Head(key, _) => heads.entry(key).or_default().push(i),
                Undo::Site(key, rest) => {
                    for at in heads.remove(&key).unwrap_or_default() {
                        whole(&mut self.undo, at, rest);
                    }
                }
                Undo::Count(..) => {}
            }
        }
        for (key, places) in heads {
            for at in places {
                let rest = self.expansion_sites.get(&key).copied().unwrap_or(Site::fresh(0));
                whole(&mut self.undo, at, rest);
            }
        }
        self.undo_kept = self.undo.len();
    }

    /// Every site as a first expansion finds it.
    pub(super) fn forget_site_rounds(&mut self) {
        self.keep_site_rests();
        let fresh = self.expansion_sites.iter().map(|(k, s)| (*k, Site::fresh(s.fact)));
        self.expansion_sites = fresh.collect();
    }

    /// What the end of a cacheable load leaves alike after a read and after a replay: also
    /// where a replayed segment spans a nested load's end.
    pub(crate) fn leave_load(&mut self) {
        self.drop_call_recs();
        self.forget_settled_calls();
        self.scratch = Scratch::default();
        // The places the run keeps of what it read last stand in the load's own call (its
        // options) after a read, and where they were after a replay: a later row is raised
        // at the call either way ([`Machine::raised_at`]).
        (self.project_site, self.project_call, self.typed_at, self.text_site, self.built_name) = Default::default();
        self.forget_site_rounds();
    }

    /// `\count5` and the rest: a register addressed by number keeps its value
    /// where a named one does, so a group undoes it the same way.
    pub fn register_sym(&mut self, kind: crate::engine::tex::RegKind, index: i64) -> Sym {
        self.out.interner.register(REGISTER, kind.as_str(), index)
    }

    /// Where a register name's value lives: `\countdef\x=20` makes `\x` another name
    /// for `\count20` (tex.web § 1224), so both read and write the same register.
    /// A `\chardef` constant and anything satex could not number keep their value on their own name.
    pub fn storage(&mut self, sym: Sym) -> Sym {
        match self.env.meaning(sym) {
            Meaning::Register(
                kind @ (crate::engine::tex::RegKind::Count
                | crate::engine::tex::RegKind::Dimen
                | crate::engine::tex::RegKind::Skip
                | crate::engine::tex::RegKind::MuSkip
                | crate::engine::tex::RegKind::Toks),
                index,
            ) if index != crate::engine::tex::UNNUMBERED => self.register_sym(kind, i64::from(index)),
            _ => sym,
        }
    }

    /// The name `\openout` writes: `.tex` added when it has none (tex.web
    /// § 1374).
    fn output_name(name: &str) -> String {
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        let file = name.rsplit('/').next().unwrap_or(name);
        if file.contains('.') { name.to_string() } else { format!("{name}.tex") }
    }

    /// `\immediate\openout`: the file is there, empty, from here on. With
    /// the stream unpinned, what it gets is unknown.
    pub(crate) fn open_output(&mut self, name: &str, known: bool) {
        self.side_effects += 1;
        let name = Self::output_name(name);
        for k in ["w", "h"] {
            let sym = self.engine_sym_fmt(format_args!("produced.{name}.{k}"));
            if self.env.get(sym).is_some() {
                self.set_engine(&format!("produced.{name}.{k}"), crate::engine::value::Value::Unknown, true);
            }
        }
        Rc::make_mut(&mut self.outputs).insert(name, known.then(String::new));
    }

    /// `\immediate\write18{command}`: a program the engine may run makes the
    /// files its `--outfile=` or `-o` options name, with content unknown,
    /// when every other argument names a file there (a converter such as
    /// `repstopdf` given its input). Under `-shell-restricted` only the
    /// programs of TeX Live's `shell_escape_commands` run.
    pub(crate) fn run_shell(&mut self, command: &str) {
        self.side_effects += 1;
        use crate::project::config::ShellEscape;
        const RESTRICTED: &str = "bibtex bibtex8 extractbb gregorio kpsewhich l3sys-query latexminted makeindex \
            memoize-extract.pl memoize-extract.py repstopdf r-mpost texosquery-jre8";
        let mut words = command.split_whitespace().map(|w| w.trim_matches(|c| c == '"' || c == '\''));
        let Some(program) = words.next() else { return };
        let runs = match self.out.plugins.shell_escape {
            ShellEscape::None => false,
            ShellEscape::Restricted => RESTRICTED.split_whitespace().any(|p| p == program),
            ShellEscape::Full => true,
        };
        if !runs {
            return;
        }
        let (mut outputs, mut inputs, mut options) = (Vec::new(), Vec::new(), false);
        while let Some(word) = words.next() {
            match word.split_once('=') {
                Some(("--outfile" | "-outfile", file)) => outputs.push(file.to_string()),
                _ if word == "-o" => outputs.extend(words.next().map(str::to_string)),
                _ if word.starts_with('-') => options = true,
                _ => inputs.push(word.to_string()),
            }
        }
        // A command line that names no output may write any file (latexminted's
        // config): from now on any file may be there, with unknown text.
        if outputs.is_empty() || command.chars().any(crate::engine::tex::is_unknown_char) {
            Rc::make_mut(&mut self.outputs).insert(ANY_OUTPUT.to_string(), None);
        }
        if command.chars().any(crate::engine::tex::is_unknown_char) {
            return;
        }
        let bytes: Vec<_> = inputs.iter().map(|name| self.input_bytes(name)).collect();
        if bytes.contains(&Some(None)) {
            return;
        }
        // epstopdf's page is the EPS bounding box (`Self::produced_page`);
        // `repstopdf` writes only where kpathsea's `openout_any=p` lets it.
        let page = match (&bytes[..], &outputs[..]) {
            ([Some(Some(eps))], [out]) if !options && matches!(program, "epstopdf" | "repstopdf") => {
                let safe = program == "epstopdf" || !(out.starts_with('/') || out.split('/').any(|c| c == ".."));
                crate::engine::pdfbox::eps_page_size(eps).filter(|_| safe)
            }
            _ => None,
        };
        for name in outputs {
            let name = name.strip_prefix("./").unwrap_or(&name).to_string();
            for (k, sp) in [("w", page.map(|p| p.0)), ("h", page.map(|p| p.1))] {
                self.set_engine(
                    &format!("produced.{name}.{k}"),
                    sp.map_or(crate::engine::value::Value::Unknown, crate::engine::value::Value::Int),
                    true,
                );
            }
            Rc::make_mut(&mut self.outputs).insert(name, None);
        }
    }

    /// The page size of the PDF file `name` this run made through
    /// `\write18` (`Self::run_shell`), where it is known: `Some(None)` when
    /// the run made that file with its size unknown, `None` when the run
    /// did not make it that way.
    pub(crate) fn produced_page(&mut self, name: &str) -> Option<Option<(i64, i64)>> {
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        if self.written_text(name)?.is_some() {
            return None;
        }
        // A stream still open on it may have written there since.
        if self.stream_files.values().any(|n| Self::output_name(n) == Self::output_name(name)) {
            return Some(None);
        }
        let w = self.engine_int(&format!("produced.{name}.w"));
        let h = self.engine_int(&format!("produced.{name}.h"));
        Some(w.zip(h))
    }

    /// A `\write` of `text` to `stream`: a `deferred` one waits for the
    /// next shipout. An unpinned stream may be any file.
    pub(crate) fn write_output(&mut self, stream: Option<i64>, text: &str) {
        self.side_effects += 1;
        // Any stream: each file open may get a line of unknown text.
        let Some(stream) = stream else {
            let open: Vec<String> = self.stream_files.values().map(|n| Self::output_name(n)).collect();
            self.file_writes += u64::from(!open.is_empty());
            let outputs = Rc::make_mut(&mut self.outputs);
            for name in &open {
                if let Some(slot) = outputs.get_mut(name) {
                    unknown_line(slot);
                }
            }
            return;
        };
        let Some(name) = self.stream_files.get(&stream).map(|n| Self::output_name(n)) else { return };
        let open = self.engine_int(&format!("write_open.{stream}"));
        if let Some(slot) = Rc::make_mut(&mut self.outputs).get_mut(&name) {
            self.file_writes += 1;
            match (open, slot.as_mut()) {
                (Some(0), _) => {}
                (Some(1), Some(file)) => each_text(file, |t| {
                    t.push_str(text);
                    t.push('\n');
                }),
                _ => unknown_line(slot),
            }
        }
    }

    /// A deferred `\openout`, `\write` or `\closeout`: a whatsit on every
    /// alternative (tex.web § 1341).
    pub(crate) fn defer(&mut self, what: Whatsit) {
        let pending = Rc::make_mut(&mut self.pending);
        if pending.is_empty() {
            pending.push(rpds::Vector::new());
        }
        pending.iter_mut().for_each(|alt| alt.push_back_mut(what.clone()));
    }

    /// tex.web § 1374: a shipout runs the whatsits deferred to it, in order,
    /// in the environment then (§ 1370). Alternatives run apart.
    pub(crate) fn ship_pending(&mut self) {
        // tex.web § 638: a page shipped, no output is dead.
        let dead = self.intern("deadcycles");
        self.env.set_value(dead, crate::engine::value::Value::Int(0), true);
        let alts = std::mem::take(&mut self.pending);
        let maybe = alts.len() > 1;
        self.apart(alts.iter(), |m, alt| alt.iter().for_each(|w| m.run_whatsit(w, maybe)));
    }

    /// One whatsit at shipout; `maybe`: an open or close may not happen.
    fn run_whatsit(&mut self, what: &Whatsit, maybe: bool) {
        match what {
            Whatsit::Write { stream, text, span } => {
                // The written file grows: state no slot holds. Two writes of
                // one text in a row are not a loop that met its state again.
                self.env.effective += 1;
                let text = crate::analysis::observe::shipped(self, text);
                self.write_text(*stream, text, false, *span);
            }
            Whatsit::Open(stream, name) => self.open_or_close(stream.filter(|_| !maybe), Some(name)),
            Whatsit::Close(stream) => self.open_or_close(stream.filter(|_| !maybe), None),
            Whatsit::Lost(held) => {
                held.iter().for_each(|w| self.run_whatsit(w, true));
                self.write_output(None, "");
            }
        }
    }

    /// `f` for each item, each from the same files, which then join.
    pub(crate) fn apart<T>(&mut self, items: impl IntoIterator<Item = T>, mut f: impl FnMut(&mut Self, T)) {
        let bound = usize::from(self.cfg.limits.meaning_set);
        let start = self.outputs.clone();
        let mut joined: Option<Outputs> = None;
        for item in items {
            self.outputs = start.clone();
            f(self, item);
            joined = Some(joined.map_or_else(|| self.outputs.clone(), |j| join_outputs(&j, &self.outputs, bound)));
        }
        if let Some(joined) = joined {
            self.outputs = joined;
        }
    }

    /// What this run wrote to the file `\input` or `\openin` names: `None`
    /// when it wrote no such file, `Some(None)` when what it holds is unknown.
    /// The job's log is open from the first line on (tex.web § 534), its text unknown.
    pub(crate) fn written_text(&self, name: &str) -> Option<Option<String>> {
        self.written_named(name).or_else(|| self.outputs.get(ANY_OUTPUT).cloned().filter(|_| !name.trim().is_empty()))
    }

    /// [`Machine::written_text`] of a file the run surely made: not one a command that
    /// may write any file may have made.
    pub(crate) fn written_named(&self, name: &str) -> Option<Option<String>> {
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        [Self::output_name(name), name.to_string()]
            .into_iter()
            .find_map(|n| self.outputs.get(&n).cloned())
            .or_else(|| (name.strip_suffix(".log") == Some(&self.job_name())).then_some(None))
    }

    /// Counts a read or write of the `\read` streams: a package cache
    /// recorded without one serves every stream state ([`Machine::streams_used`]).
    fn use_streams(&self) {
        self.streams_used.set(self.streams_used.get() + 1);
    }

    /// Reads stream `n`'s state: a use, unless the recording load set the stream itself
    /// before, so what it reads is its own doing whatever stream it began with.
    fn use_stream(&self, n: i64) {
        let own = self.package_capture.as_ref().map(|c| c.stream_writes_from);
        if own.is_none_or(|from| self.streams_written.get(&n).is_none_or(|&at| at <= from)) {
            self.use_streams();
        }
    }

    /// Stream `n` is set (opened, closed, moved on): a recording stores its state as it ends.
    fn wrote_stream(&mut self, n: i64) {
        self.stream_writes += 1;
        Rc::make_mut(&mut self.streams_written).insert(n, self.stream_writes);
    }

    /// The streams set since write `from` ([`Machine::wrote_stream`]).
    pub(super) fn streams_written_since(&self, from: u64) -> impl Iterator<Item = i64> + '_ {
        self.streams_written.iter().filter(move |&(_, &at)| at > from).map(|(&n, _)| n)
    }

    pub fn set_stream(&mut self, stream: Option<i64>, lines: Option<Vec<String>>) {
        self.side_effects += 1;
        let Some(stream) = stream else { return self.forget_streams() };
        self.wrote_stream(stream);
        match lines {
            Some(lines) => {
                Rc::make_mut(&mut self.streams).insert(stream, Rc::new(vec![At::exact(Rc::new(lines), 0)]));
            }
            // tex.web § 1275: a file that is not there leaves the stream
            // closed, which `\ifeof` reads as true.
            None => self.mark_closed(stream),
        }
    }

    /// What stream `stream` reads is not known; the others stay as known.
    pub fn unknown_stream(&mut self, stream: Option<i64>) {
        self.use_streams();
        self.side_effects += 1;
        let Some(stream) = stream else { return self.forget_streams() };
        let streams = Rc::make_mut(&mut self.streams);
        // Widened, an absent stream is unknown: a closed one says so.
        if !streams.contains_key(&ANY_STREAM) {
            for s in 0..16 {
                streams.entry(s).or_insert_with(|| Rc::new(vec![At::closed()]));
            }
            streams.insert(ANY_STREAM, Rc::new(Vec::new()));
        }
        streams.remove(&stream);
    }

    pub fn close_in(&mut self, stream: Option<i64>) {
        self.side_effects += 1;
        let Some(stream) = stream else { return self.forget_streams() };
        self.mark_closed(stream);
    }

    /// A stream is closed. Dropping it says so, except after a widening, where the
    /// table has to say it outright, keeping it unchanged when no widening happened.
    fn mark_closed(&mut self, stream: i64) {
        self.side_effects += 1;
        self.wrote_stream(stream);
        let widened = self.streams.contains_key(&ANY_STREAM);
        if widened {
            self.use_streams();
        }
        let streams = Rc::make_mut(&mut self.streams);
        match widened {
            true => {
                streams.insert(stream, Rc::new(vec![At::closed()]));
            }
            false => {
                streams.remove(&stream);
            }
        }
    }

    /// `\openin` or `\closein` through a number satex could not pin down: it may have
    /// reached any stream, so no stream's state is known from here on (tex.web § 1275).
    pub fn forget_streams(&mut self) {
        self.use_streams();
        let streams = Rc::make_mut(&mut self.streams);
        streams.clear();
        streams.insert(ANY_STREAM, Rc::new(Vec::new()));
    }

    /// A stream that was never opened, or whose file was not found, is at
    /// end. An open one is at end only once a read has found no line left
    /// (tex.web § 485 closes it then), so the last line is read with
    /// `\ifeof` false.
    /// `None` once a number satex could not pin down opened or closed one.
    pub fn stream_at_end(&self, stream: i64) -> Option<bool> {
        self.use_stream(stream);
        // What the table holds was learned after the last widening.
        if let Some(texts) = self.streams.get(&stream) {
            // Only a `\read` past the last line closes it (tex.web § 486): a read of an
            // unknown line counts the closed place among its places ([`Machine::take_stream_line`]).
            let mut ends = texts.iter().flat_map(|t| t.places().map(|p| p.lo == CLOSED).collect::<Vec<_>>());
            let first = ends.next()?;
            return ends.all(|e| e == first).then_some(first);
        }
        if self.streams.contains_key(&ANY_STREAM) {
            return None;
        }
        Some(true)
    }

    /// Whether `\read` and `\readline` take a line from the stream rather
    /// than from the terminal (tex.web § 484). `None` where the number or
    /// the stream's state is not known.
    pub(crate) fn stream_open(&mut self, stream: Option<i64>) -> Option<bool> {
        let n = stream?;
        if !(0..16).contains(&n) {
            return Some(false);
        }
        self.stream_at_end(n).map(|at_end| !at_end)
    }

    /// A stream that may stand at several places, read or tested: a path
    /// for each place (a text and a line of it), exact on it. Past the
    /// paths a choice may part into, it is unknown.
    pub(crate) fn pin_stream(&mut self, stream: Option<i64>, by: Sym, span: Option<Span>) {
        match stream {
            Some(n) => self.use_stream(n),
            None => self.use_streams(),
        }
        let span = span.unwrap_or(self.region.span);
        let Some(texts) = stream.and_then(|n| self.streams.get(&n)).cloned() else { return };
        let mut places: Vec<At> = Vec::new();
        for p in texts.iter().flat_map(At::places) {
            if !places.contains(&p) {
                places.push(p);
            }
        }
        if places.len() < 2 {
            return;
        }
        let n = stream.expect("a stream the table holds has a number");
        let pinned = places.len() <= usize::from(self.cfg.limits.value_set)
            && self.split(by, span, places.len(), |m, arm| {
                // Places a join or an unknown line left: the arm holds only
                // where the other facts fit this place.
                m.joined_arm();
                Rc::make_mut(&mut m.streams).insert(n, Rc::new(vec![places[arm].clone()]));
                true
            });
        if !pinned {
            self.unknown_stream(stream);
        }
    }

    /// A pinned stream `\openin` left unread takes its file's text now, at its first
    /// `\read` (tex.web § 483): the run depends on what the file holds from here on.
    pub(crate) fn load_stream(&mut self, stream: Option<i64>, by: Sym, span: Span) {
        let Some(n) = stream else { return };
        let file = self.streams.get(&n).and_then(|t| match &t[..] {
            [at] => deferred_file(at).map(std::path::PathBuf::from),
            _ => None,
        });
        let Some(path) = file else { return };
        let bytes = crate::project::overlay::read_bytes(&path).unwrap_or_default();
        let text = self.pick_text(by, span, crate::engine::source::decode(&bytes));
        let lines = text.lines().map(str::to_string).collect();
        Rc::make_mut(&mut self.streams).insert(n, Rc::new(vec![At::exact(Rc::new(lines), 0)]));
    }

    pub fn take_stream_line(&mut self, stream: i64) -> Option<String> {
        self.choose_stream_line(stream);
        self.use_stream(stream);
        // The lines stay shared. Only the position moves, so a snapshot of
        // the streams costs nothing however long the file is.
        let texts = Rc::make_mut(&mut self.streams).get_mut(&stream)?;
        let [At { lines, lo: next, hi }] = &mut Rc::make_mut(texts)[..] else { return None };
        if next != hi {
            return None;
        }
        let Some(line) = lines.get(*next).cloned() else {
            self.close_in(Some(stream));
            return None;
        };
        *next += 1;
        *hi = *next;
        // An unknown line stands for any number of lines, none too: past it
        // the stream stands on it, after it, or a line further, closed past
        // the end ([`unknown_line`]).
        if is_unknown_line(&line) {
            *next -= 1;
            *hi = if *next + 2 >= lines.len() { CLOSED } else { *next + 2 };
        }
        self.carried.stream_read = Some((stream, *next, lines.len(), self.out.steps));
        // A line read from a file is input read, as one the mouth reads is:
        // a loop over a data file (expl3's `\ior_map_variable:NNn` over
        // UnicodeData.txt) makes progress with every line.
        self.source_progress += 1;
        self.lines_read += 1;
        self.env.clear_recent();
        self.read_on(self.region.span, true);
        // tex.web § 31 `input_ln`: trailing spaces are dropped.
        Some(line.trim_end_matches(' ').to_string())
    }

    /// The line at the stream's place, when a join of build runs left it one of
    /// several ([`crate::engine::tex::LINE_OR`]): a path per line, on which the
    /// stream holds it. No line moves the stream past it, to the next. Where no
    /// more paths may part, it is an unknown line: any lines, none too.
    fn choose_stream_line(&mut self, stream: i64) {
        loop {
            let Some([At { lines, lo, hi }]) = self.streams.get(&stream).map(|t| &t[..]) else { return };
            let Some(line) = (lo == hi).then(|| lines.get(*lo)).flatten() else { return };
            if !line.contains(crate::engine::tex::LINE_OR) {
                return;
            }
            let choices: Vec<String> = line.split(crate::engine::tex::LINE_OR).map(str::to_string).collect();
            let at = *lo;
            let span = self.region.span;
            let mut taken = None;
            let parted = self.split(self.unknown, span, choices.len(), |_, arm| {
                taken = Some(arm);
                true
            });
            let chosen = match taken.filter(|_| parted) {
                Some(i) => choices[i].clone(),
                None => crate::engine::tex::UNKNOWN_ANY.to_string(),
            };
            let Some(texts) = Rc::make_mut(&mut self.streams).get_mut(&stream) else { return };
            let [At { lines, lo, hi }] = &mut Rc::make_mut(texts)[..] else { return };
            if chosen.is_empty() {
                (*lo, *hi) = (at + 1, at + 1);
                self.source_progress += 1;
                continue;
            }
            Rc::make_mut(lines)[at] = chosen;
            return;
        }
    }

    /// A line of a file the mouth reads, when a join of build runs left it one
    /// of several ([`crate::engine::tex::LINE_OR`]): read as `\\ifcase` over an
    /// unknown number with an arm per line (an empty one for no line), so the arms
    /// part and join at its `\\fi` like any undecided conditional, inside the
    /// command that reads the file too. The line itself reads as an empty comment,
    /// so the lines keep their numbers. A line holding a conditional, or read where
    /// `%` is no comment, is a line of unknown text.
    fn choose_line(&mut self, choices: &[String]) {
        let Some(Frame::File { mouth, .. }) = self.input.last() else { return };
        let span = mouth.here();
        let comment = self.catcodes.get('%') == Catcode::Comment;
        let arms: Vec<Vec<Token>> = choices.iter().map(|c| self.tokenize_written(c, span)).collect();
        let conditional = |m: &Self, t: &Token| {
            t.cs().is_some_and(|s| {
                matches!(
                    m.env.meaning(s).prim(),
                    Some(Primitive::If(_) | Primitive::Fi | Primitive::Else | Primitive::Or)
                )
            })
        };
        let plain = comment && !arms.iter().flatten().any(|t| conditional(self, t));
        let text = if plain { "%".to_string() } else { crate::engine::tex::UNKNOWN_ANY.to_string() };
        if let Some(Frame::File { mouth, .. }) = self.input.last_mut() {
            Rc::make_mut(mouth).put_line(&text);
        }
        if !plain {
            return;
        }
        let prim = |m: &mut Self, name: &str, p: Primitive| {
            let sym = m.intern(&format!("\u{2}line choice:{name}"));
            if m.env.slot(sym).is_none() {
                m.env.constant(sym, crate::engine::env::Binding::builtin(Meaning::Primitive(p)));
            }
            Token::new(Tok::Cs(sym), span)
        };
        let num = crate::engine::value::Num::range(0, arms.len() as i64 - 1);
        let mut toks = vec![prim(self, "ifcase", Primitive::If(crate::engine::builtins::Cond::Case))];
        toks.extend(self.digits_in(num, span));
        toks.push(Token::new(Tok::Chr(' ', Catcode::Space), span));
        for (i, arm) in arms.into_iter().enumerate() {
            if i > 0 {
                toks.push(prim(self, "or", Primitive::Or));
            }
            toks.extend(arm);
        }
        toks.push(prim(self, "fi", Primitive::Fi));
        self.push_tokens(toks.into());
    }

    /// Whether the kernel is being read, as an `-ini` run reads it.
    pub(crate) fn in_format(&self) -> bool {
        self.budget.is_some()
    }

    pub fn intern(&mut self, s: &str) -> Sym {
        if !self.minted.get_mut().is_empty() {
            self.mint();
        }
        self.out.interner.intern(s)
    }

    /// [`Machine::intern`] of the name `key` stands for ([`crate::engine::tex::Interner::keyed`]).
    pub(crate) fn intern_keyed(&mut self, key: crate::engine::tex::NameKey, name: impl FnOnce(&mut String)) -> Sym {
        if !self.minted.get_mut().is_empty() {
            self.mint();
        }
        let cell = crate::engine::commands::name_cell(&key);
        self.out.interner.keyed(key, cell, name)
    }

    pub fn name(&self, s: Sym) -> &str {
        self.out.interner.name(s)
    }

    pub fn base(&self) -> &Path {
        &self.base
    }

    /// The line of the innermost file being read (`\inputlineno`).
    pub fn input_line(&self) -> Option<u32> {
        self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } => Some(mouth.here().line),
            Frame::Pseudo { mouth, .. } => Some(mouth.here().line),
            _ => None,
        })
    }

    pub fn resolver_mut(&mut self) -> &mut Resolver {
        &mut self.resolver
    }

    pub fn package(&self) -> Option<Sym> {
        self.packages.last().map(|(name, _)| *name)
    }

    /// The next token, ending a scan that the end of a file interrupts.
    ///
    /// tex.web §§ 336-339: a file ending mid-scan (definition, argument, skipped
    /// conditional) ends that scan and returns nothing. A read outside a scan
    /// goes on in the file that opened this one, so `\futurelet` in `\@ifnextchar`
    /// sees past the end of an `\input` file.
    pub fn next_token(&mut self) -> Option<Token> {
        self.read(false)
    }

    /// Every token read counts against the budget, so that a runaway loop in
    /// any reader terminates and not just the main one.
    fn read(&mut self, across_files: bool) -> Option<Token> {
        let token = match self.list_token() {
            Some(token) => token,
            None => self.read_token(across_files)?,
        };
        self.count_brace(&token, 1);
        if self.template_end_read(token) {
            return self.read(across_files);
        }
        // tex.web § 336: `check_outer_validity` runs on every token `get_next`
        // reads, not only where a file ends.
        if let Some(space) = self.outer_while_scanning(token) {
            return Some(space);
        }
        // tex.web § 780: outside a scan `\endtemplate` only says the cell's
        // `v` part is over; the `&` or `\cr` behind it ends the cell.
        if token.tok == Tok::Cs(self.end_template) {
            return self.read(across_files);
        }
        if token.tok != Tok::Cs(self.dont_expand) {
            self.noexpanded = None;
            return Some(token);
        }
        // tex.web § 358: the marker goes, and the token after it is read as
        // `\relax` would be, whatever its meaning.
        let token = self.read_token(across_files)?;
        self.count_brace(&token, 1);
        self.noexpanded = Some(token);
        Some(token)
    }

    /// Whether the token the last read returned stood behind a `\noexpand`
    /// marker and would otherwise have been expanded.
    pub fn read_noexpanded(&self, token: Token) -> bool {
        self.noexpanded.is_some_and(|t| t.tok == token.tok && t.span == token.span)
    }

    /// [`Machine::read_token`] where a token list is on top and nothing else decides the read:
    /// no budget check or pause due, no cut, no recording that ends. `None` leaves
    /// the read to it, with nothing changed but a top frame no longer shared.
    #[inline]
    fn list_token(&mut self) -> Option<Token> {
        let steps = self.out.steps;
        if self.halted
            || steps >= self.cfg.limits.steps
            || steps.wrapping_sub(self.checked_at) >= CHECK_INTERVAL
            || (steps + 1) & PAUSE_MASK == 0
            || self.scan_stop.is_some()
            || self.scan_cut
            || self.guard_seen.cut
            || self.call_rec_ends()
        {
            return None;
        }
        let Some(Frame::Tokens { toks, pos, expanding, .. }) = self.input.last_mut() else { return None };
        let t = *toks.get(*pos)?;
        *pos += 1;
        if expanding.is_some() {
            self.source = *expanding;
        }
        self.out.steps += 1;
        self.read += 1;
        if self.out.timings.is_enabled() {
            self.out.timings.count_token();
        }
        self.out.timings.count_main_token();
        (self.last_file, self.read_at) = (None, t.span);
        if t.span.file == self.out.main_file {
            self.out.timings.at_main_line(t.span.line);
        }
        Some(t)
    }

    fn read_token(&mut self, across_files: bool) -> Option<Token> {
        let t = self.take_token(across_files);
        if let Some(t) = t {
            self.read_at = t.span;
        }
        if self.out.timings.is_enabled()
            && let Some(t) = t
            && self.last_file.is_some()
            && self.own_file(t.span.file)
        {
            self.out.timings.at_site(t.span.file, t.span.line);
        }
        if let Some(t) = t
            && t.span.file == self.out.main_file
        {
            self.out.timings.at_main_line(t.span.line);
        }
        t
    }

    fn take_token(&mut self, across_files: bool) -> Option<Token> {
        if self.over_budget() || self.scan_stop.is_some_and(|j| self.scans.len() > j) {
            return None;
        }
        self.out.steps += 1;
        self.read += 1;
        // a language server answers from its last analysis meanwhile, even inside one long command
        if self.out.steps & PAUSE_MASK == 0 {
            crate::util::progress::pause_if_due();
        }
        if self.out.timings.is_enabled() {
            self.out.timings.count_token();
        }
        self.out.timings.count_main_token();
        // A scan that began in text a cut dropped ends there: it never
        // reads on into the file below ([`Machine::scan_end`]).
        if self.scan_cut {
            if !(self.reading_command && self.step_depth == 1) {
                return None;
            }
            self.scan_cut = false;
            self.scan_starts.clear();
        }
        loop {
            // A skipped region's readers find the input ended, as at the
            // budget: only the main loop reads on.
            if self.guard_seen.cut {
                if !(self.reading_command && self.step_depth == 1) {
                    return None;
                }
                if self.guard_seen.call_cut.take().is_some_and(|at| self.end_learned_call(at)) {
                    self.guard_seen.budget = false;
                } else {
                    self.resync();
                }
            }
            if !self.call_recs.is_empty() {
                if self.call_rec_ends() {
                    self.end_call_recs();
                }
                if matches!(self.input.last(), Some(Frame::File { .. } | Frame::Pseudo { .. })) {
                    self.leak_call_recs();
                }
            }
            if let Some(Frame::File { mouth, .. }) = self.input.last()
                && let Some(choices) = mouth.line_choices()
            {
                self.choose_line(&choices);
            }
            let Self { input, catcodes, end_line, out, own_files, .. } = self;
            match input.last_mut() {
                None => return None,
                Some(Frame::Boundary) => return None,
                Some(Frame::Returned(tokens)) => {
                    if let Some(t) = tokens.pop() {
                        self.held_tokens = self.held_tokens.saturating_sub(1);
                        // Given back by a lookahead: it came from the file
                        // being read when that file is where it stands.
                        let given = self.recent_file_spans.iter().rposition(|s| *s == t.span);
                        let from_file = given.map(|i| self.recent_file_spans.swap_remove(i)).is_some();
                        self.last_file = from_file.then_some(t.span.file);
                        return Some(t);
                    }
                }
                Some(Frame::Tokens { toks, pos, expanding, .. }) => {
                    if let Some(t) = toks.get(*pos) {
                        *pos += 1;
                        let t = *t;
                        if expanding.is_some() {
                            self.source = *expanding;
                        }
                        self.last_file = None;
                        return Some(t);
                    }
                    // A `\scantokens` pseudo file ends like a file.
                    if *expanding == Some(self.pseudo_file) && !across_files && self.scanner != Scanner::Normal {
                        if self.file_ended_while_scanning(None) {
                            continue;
                        }
                        return None;
                    }
                }
                Some(Frame::Pseudo { mouth, at, eof, pos }) => {
                    let mut load = false;
                    let mouth = Rc::make_mut(mouth);
                    let next = match mouth.next_with(catcodes, &mut out.interner, *end_line) {
                        Some(t) => Some((
                            Token::new(t.tok, *at),
                            mouth.written.take(),
                            (mouth.digit.take(), mouth.number.take()),
                        )),
                        None => {
                            load = *pos == 0 && eof.is_empty();
                            eof.get(*pos).copied().inspect(|_| *pos += 1).map(|t| (t, None, (None, None)))
                        }
                    };
                    if let Some((t, written, digit)) = next {
                        let t = self.read_back(t, written, digit);
                        self.source = Some(self.pseudo_file);
                        self.last_file = None;
                        return Some(t);
                    }
                    // etex.ch: `\everyeof` is read as the pseudo file ends, so the
                    // value its own text set counts.
                    if load {
                        let sym = self.intern("everyeof");
                        if let crate::engine::value::Value::Toks(toks) = self.env.value(sym)
                            && !toks.is_empty()
                        {
                            let toks = toks.clone();
                            if let Some(Frame::Pseudo { eof, .. }) = self.input.last_mut() {
                                *eof = toks;
                            }
                            continue;
                        }
                    }
                    // A pseudo file ends like a file.
                    if !across_files && self.scanner != Scanner::Normal {
                        if self.file_ended_while_scanning(None) {
                            continue;
                        }
                        return None;
                    }
                }
                Some(Frame::File { mouth: rc, eof_seen, .. }) => {
                    // Kept for a reread only where a category may be undecided.
                    let mut before = (!catcodes.all_known()).then(|| rc.clone());
                    let mouth = Rc::make_mut(rc);
                    mouth.choices = true;
                    let next = mouth.next_with(catcodes, &mut out.interner, *end_line);
                    note_lines(out, own_files, mouth);
                    // A line of choices this read ran into: taken apart at the loop's top.
                    if !mouth.choices {
                        continue;
                    }
                    if let Some(t) = next {
                        // A character that may be structural: a path for each
                        // category, on which it has that one, reads it again.
                        if let Some(c) = mouth.undecided.take() {
                            let cats = catcodes.cats(c);
                            let plain = (1 << Catcode::Letter as u8) | (1 << Catcode::Other as u8);
                            if cats.count_ones() <= SPLIT_CATS
                                && cats & !plain != 0
                                && let Some(before) = before.take()
                            {
                                let after = std::mem::replace(mouth, Rc::unwrap_or_clone(before));
                                if self.split_catcode(c, cats, t.span) {
                                    continue;
                                }
                                if let Some(Frame::File { mouth, .. }) = self.input.last_mut() {
                                    *mouth = Rc::new(after);
                                }
                            }
                        }
                        // Unshared again, so the reads below change it in place.
                        drop(before);
                        if self.scanner == Scanner::Skipping {
                            self.skip_directives();
                        }
                        let Some(Frame::File { mouth, .. }) = self.input.last_mut() else { return Some(t) };
                        let mouth = Rc::make_mut(mouth);
                        let here = mouth.here();
                        // The character an unknown-text token stood for, so
                        // that executing it later can be bounded by what
                        // that character could mean (tex.web §§ 232, 344).
                        let unknown = mouth.last_unknown.take();
                        let written = mouth.written.take();
                        let digit = (mouth.digit.take(), mouth.number.take());
                        if let Some(c) = unknown {
                            self.unknown_chars.insert(t.span, c);
                        }
                        let t = self.read_back(t, written, digit);
                        // A letter or an other character either way: one of the two tokens.
                        let plain = (1 << Catcode::Letter as u8) | (1 << Catcode::Other as u8);
                        let chars = unknown.filter(|&c| self.catcodes.cats(c) & !plain == 0);
                        // A path takes the guard's cuts made on its line before it came.
                        let key = self.guard_key(here);
                        if self.guard_seen.line != key {
                            self.guard_seen.line = key;
                            self.guard_seen.level = self.guard.lines.get(&key).map_or(0, |e| e.1);
                        }
                        self.source_progress += 1;
                        if self.own_file(t.span.file) {
                            // Of the user's files only: a package served from its cache reads no line.
                            if self.line_seq.0 != (t.span.file, t.span.line) {
                                self.line_seq = ((t.span.file, t.span.line), self.line_seq.1 + 1, self.out.tex_steps());
                            }
                            self.doc_mark = self.env.assignments;
                        }
                        self.env.clear_recent();
                        let main = self.reading_command && self.step_depth == 1;
                        self.read_on(t.span, main);
                        // What an expansion reads from the file itself (an
                        // argument, verbatim text) is part of its call.
                        if !self.reading_command
                            && let Some(call) = self.out.graph.reader.and_then(|r| self.out.graph.vertex(r))
                            && call.span.file == t.span.file
                            && t.span.line > call.span.line
                        {
                            let at = call.span;
                            self.out.graph.note_extent(at, t.span.line);
                        }
                        self.last_file = Some(t.span.file);
                        self.source = None;
                        if let Some(c) = chars {
                            let texts = [Catcode::Letter, Catcode::Other]
                                .map(|cat| Rc::from([Token::new(Tok::Chr(c, cat), t.span)]) as Rc<[Token]>);
                            return Some(self.one_of(texts.into(), t.span));
                        }
                        return Some(t);
                    }
                    // etex.ch § 362: `\everyeof` is read before the file ends, so a scan may
                    // find its delimiter there. Only on running out; `\endinput` skips it.
                    if !mouth.ending() && !std::mem::replace(eof_seen, true) {
                        let eof = self.intern("everyeof");
                        if let crate::engine::value::Value::Toks(toks) = self.env.value(eof)
                            && !toks.is_empty()
                        {
                            let toks = toks.clone();
                            self.push_tokens(toks);
                            continue;
                        }
                    }
                    let Some(Frame::File { mouth, .. }) = self.input.last() else { continue };
                    // tex.web §§ 336-339: the file ends only a scan in progress. A read
                    // outside one goes on in the file that opened this one, so `\usepackage`
                    // on the last line of an `\input` file still loads.
                    if !across_files && self.scanner != Scanner::Normal {
                        self.file_ended_while_scanning(Some(mouth.file));
                        return None;
                    }
                }
            }
            // The end of a captured package's file is a checkpoint when the main
            // loop reads past it. A look-ahead past it (`\@ifnextchar` after a
            // `\RequirePackage` on the last line) is a command still running,
            // which a replay to that end would drop.
            self.end_input_frame();
        }
    }

    /// Pops the frame whose input ran out, as a read past its end does.
    fn end_input_frame(&mut self) {
        if self.package_capture.is_some() && self.reading_command {
            self.checkpoint_at_end();
        }
        let outer = std::mem::replace(&mut self.popping_in_read, true);
        self.pop_frame();
        self.popping_in_read = outer;
    }

    /// tex.web §§ 336-339 `check_outer_validity`: an `\outer` control sequence met while
    /// scanning a definition, use, conditional text or token list is forbidden there.
    /// The scan is abandoned with the token that would have ended it, and the control
    /// sequence is read again as a command. A space takes its place.
    fn outer_while_scanning(&mut self, token: Token) -> Option<Token> {
        if self.scanner == Scanner::Normal {
            return None;
        }
        let end_template = self.end_template_read(token);
        let sym = token.cs().filter(|&sym| self.env.is_outer(sym));
        if sym.is_none() && !end_template {
            return None;
        }
        let (what, recovery) = match self.scanner {
            Scanner::Normal => return None,
            Scanner::Skipping => ("conditional text", Tok::Cs(self.intern("fi"))),
            Scanner::Defining => ("definition", Tok::Chr('}', Catcode::End)),
            Scanner::Matching(_) => ("use", Tok::Cs(self.par)),
            Scanner::Absorbing => ("text", Tok::Chr('}', Catcode::End)),
        };
        let of = match self.scanner {
            Scanner::Matching(call) => {
                self.runaway = Runaway::Outer;
                format!(" of \\{}", self.name(call))
            }
            _ => String::new(),
        };
        let name = sym.map_or_else(|| "endtemplate".to_string(), |sym| self.name(sym).to_string());
        self.diagnose(
            Severity::Warning,
            "forbidden-outer",
            token.span,
            format!("Forbidden control sequence found while scanning {what}{of}: \\{name} is \\outer, so the scan stops here"),
        );
        self.unread(token);
        self.unread(Token::new(recovery, token.span));
        Some(Token::new(Tok::Chr(' ', Catcode::Space), token.span))
    }

    /// tex.web §§ 336-339 `check_outer_validity`: a file ending mid-scan ends it.
    /// The definition or text gets its `}`, the skipped conditional its `\fi`, and a
    /// macro call is abandoned, as `\par` with `long_state = outer_call` abandons it.
    /// `true` when a `\scantokens` pseudo file (`file` `None`) closed and its `}` was
    /// put back behind it (§ 362: the file closes, then the check inserts): an
    /// `\ifcat` in an `\xdef` body may take it as its operand. A real file's end
    /// ends the scan where it stands, as the inserted `}` would.
    fn file_ended_while_scanning(&mut self, file: Option<FileId>) -> bool {
        let (what, recovery) = match self.scanner {
            Scanner::Normal => return false,
            Scanner::Skipping => ("conditional text", "\\fi"),
            Scanner::Defining => ("definition", "}"),
            Scanner::Matching(_) => ("use", "\\par"),
            Scanner::Absorbing => ("text", "}"),
        };
        // A macro call reports it at the call, named (tex.web § 338).
        if matches!(self.scanner, Scanner::Matching(_)) {
            self.runaway = Runaway::FileEnded;
            return false;
        }
        self.scratch.skip_ended = self.scanner == Scanner::Skipping;
        let span = file.map_or_else(|| self.position_span(), |f| Span::new(f, 0, 0));
        // A scan library code opened ran to the end of the document's file:
        // TeX stops with an error there (§ 338), a fault of library code.
        // Only the main file's end is the document's: past a chapter's TeX
        // goes on.
        let opener = self.scan_starts.last().map(|s| s.2);
        if let Some(opener) = opener.filter(|o| !self.own_file(o.file))
            && file.is_some_and(|f| self.own_file(f))
        {
            if file == Some(self.out.main_file) {
                self.ran_off.get_or_insert(opener);
            }
            self.library_runaway(&format!("File ended while scanning {what}"), opener);
        }
        self.diagnose(
            Severity::Warning,
            "file-ended",
            span,
            format!("file ended while scanning {what}; {recovery} inserted"),
        );
        if recovery != "}" || file.is_some() {
            return false;
        }
        self.end_input_frame();
        self.unread(Token::new(Tok::Chr('}', Catcode::End), span));
        true
    }

    /// How many frames the input stack holds.
    pub(crate) fn input_depth(&self) -> usize {
        self.input.len()
    }

    fn pop_frame(&mut self) {
        let Some(frame) = self.input.pop() else { return };
        if self.cell_base.is_some() && matches!(&*frame, Frame::Tokens { .. }) {
            self.u_part_ended(self.input.len() + 1);
        }
        match &*frame {
            Frame::Boundary => {}
            Frame::Returned(tokens) => {
                self.held_tokens = self.held_tokens.saturating_sub(tokens.len());
                if Rc::strong_count(&frame) == 1 && tokens.capacity() <= SPARE_TOKENS {
                    self.spare_frame = Some(frame);
                }
            }
            &Frame::Tokens { expanding, held, upper, .. } => {
                self.held_tokens = self.held_tokens.saturating_sub(held);
                // § 1025: the output routine's text is used up but its group is
                // still open (a cut dropped the closing brace). End the routine
                // with its text, before the caller continues.
                if !self.ending_output && expanding == Some(self.output_sym) && !upper && self.output_active() {
                    let nests: Vec<_> = self.env.nests().collect();
                    let output = nests
                        .iter()
                        .position(|n| n.is_some_and(|n| n.code == Some(crate::engine::mode::group::OUTPUT)));
                    if let Some(p) = output {
                        let conds = nests[p].map_or(0, |n| n.conds as usize);
                        self.close_since((conds, self.env.group_id_at(p), self.env.assignments), false);
                    }
                }
                if let Some(sym) = expanding.filter(|_| !upper) {
                    if let Some(n) = self.expanding.get_mut(sym.0 as usize) {
                        *n = n.saturating_sub(1);
                    }
                    Rc::make_mut(&mut self.within).pop();
                    // The call's expansion is over, so it has read all its input.
                    if self.call_shape.as_deref().is_some_and(|(.., depth)| self.within.len() < *depth) {
                        self.finish_shape();
                    }
                }
                self.keep_frame_box(frame);
            }
            Frame::Pseudo { .. } => self.bump_expanding(self.pseudo_file, -1),
            Frame::File { .. } => {
                let Frame::File { mouth, package, depth, conds, ends_at, .. } = Rc::unwrap_or_clone(frame) else {
                    unreachable!("matched a file")
                };
                let mut mouth = Rc::unwrap_or_clone(mouth);
                self.pass_directives_on(&mut mouth);
                self.source_progress = self.source_progress.max(ends_at.unwrap_or_default());
                self.out.timings.leave_file();
                self.out.lines += u64::from(mouth.here().line);
                self.balance_file(mouth.file, depth);
                self.balance_conditionals(mouth.file, conds);
                if let Some((_, outer)) = self.alone.as_ref().filter(|_| mouth.file == self.out.main_file) {
                    self.within = outer.clone();
                }
                if package.is_some() {
                    Rc::make_mut(&mut self.packages).pop();
                    if self.packages.is_empty()
                        && let Some(start) = self.load_start.take()
                    {
                        self.out.load_steps += self.out.steps.saturating_sub(start);
                    }
                }
                let name = package.unwrap_or(Sym(0));
                self.record(Step::CloseFile, name, Span::new(mouth.file, 0, 0));
                if self.file_calls.last().is_some_and(|(file, _)| *file == mouth.file) {
                    self.file_call = self.file_calls.pop().and_then(|(_, call)| call);
                }
                self.file_depth = self.file_depth.saturating_sub(1);
                if self.package_capture.as_ref().is_some_and(|c| c.file == mouth.file) {
                    self.finish_recording(false);
                }
                if self.suspended.last().is_some_and(|s| s.file == mouth.file) {
                    self.suspended.pop();
                }
                if self.cacheable_load == Some(mouth.file) {
                    self.end_nested_load(mouth.file);
                }
                if self.building.as_ref().is_some_and(|(file, _)| *file == mouth.file) {
                    self.building = None;
                }
            }
        }
    }

    /// TeX reports groups still open when a job ends (tex.web § 1335). satex checks
    /// this at every file boundary: a file returning at deeper nesting than it began
    /// has lost a `}` or `\endgroup` to an approximation, and leaving the level open
    /// would make a later unrelated `}` undo definitions made since. The level is
    /// given up without restoring, so those definitions survive.
    /// A file ending inside a conditional leaves it open, reported as an incomplete
    /// `\if` (tex.web § 336). Its levels go with it: what follows is not governed by
    /// a test the file never finished.
    fn balance_conditionals(&mut self, file: FileId, depth: usize) {
        if self.conds.len() <= depth {
            return;
        }
        let open = self.conds.len() - depth;
        let opened = self.conds[depth].at;
        self.drop_conditionals(depth);
        let name = self.out.short_name(file).to_string();
        let at = format!("{}:{}", self.out.short_name(opened.file), opened.line);
        self.diagnose(
            Severity::Unsupported,
            "unbalanced-conditional",
            Span::new(file, 0, 0),
            format!("end of {name} occurred inside {open} unfinished conditional(s), the outermost begun at {at}"),
        );
    }

    fn balance_file(&mut self, file: FileId, depth: usize) {
        let spans = self.env.open_group_spans();
        let mut open = 0;
        while self.env.depth() > depth && self.env.discard_group() {
            open += 1;
        }
        if open == 0 {
            return;
        }
        let name = self.out.short_name(file).to_string();
        let where_from: Vec<String> = spans
            .iter()
            .rev()
            .take(3)
            .map(|(kind, span)| format!("{} at {}:{}", opened_by(*kind), self.out.short_name(span.file), span.line))
            .collect();
        // Assumption: a finished package closes the groups it opened.
        self.diagnose(
            Severity::Assumption,
            "unbalanced-file",
            Span::new(file, 0, 0),
            format!("end of {name} occurred inside a group at level {open}; opened by {}", where_from.join(", ")),
        );
    }

    /// tex.web § 325: before anything is pushed back into the input, used-up
    /// token lists are popped, so a macro whose expansion is over no longer
    /// counts as expanding. A loop that re-expands its result with
    /// `\expandafter` therefore does not nest.
    fn end_used_up_lists(&mut self) {
        // A pseudo file stays until a read reaches its end (tex.web § 362).
        // The open output routine's text stays too: its `}` may be the token
        // put back, which closes the group from there (§ 1100).
        // An emptied put-back frame goes too (§ 325): a call pushed on it
        // would share it with its caller, who then reads what the call puts back.
        while match self.input.last() {
            Some(Frame::Tokens { toks, pos, expanding, upper, .. }) => {
                *pos >= toks.len()
                    && *expanding != Some(self.pseudo_file)
                    && !(*expanding == Some(self.output_sym) && !*upper && self.output_active())
            }
            Some(Frame::Returned(t)) => t.is_empty(),
            _ => false,
        } {
            self.pop_frame();
        }
    }

    /// `\noexpand`'s put-back (tex.web § 369): `token` goes back behind the
    /// `dont_expand` marker, so its next read acts as `\relax` (§ 358). A
    /// lookahead that TeX does not make uses it to leave a marked token as it was.
    pub fn unread_noexpanded(&mut self, token: Token) {
        self.unread(token);
        self.unread(Token::new(Tok::Cs(self.dont_expand), token.span));
    }

    /// `back_input` (tex.web § 325). A token read from behind `\noexpand`'s
    /// marker goes back without the marker, since the read consumed it. So
    /// `\count1=1\noexpand\x` expands `\x` afterwards.
    pub fn unread(&mut self, token: Token) {
        self.count_brace(&token, -1);
        if self.read_noexpanded(token) {
            self.noexpanded = None;
        }
        if self.last_file == Some(token.span.file) {
            self.note_given_back(token.span);
        }
        self.end_used_up_lists();
        self.held_tokens += 1;
        self.push_returned(std::slice::from_ref(&token));
    }

    /// Puts `tokens` back in reverse, into the top frame if it holds
    /// put-back tokens, else into a new one, reusing the last such frame
    /// read out: a lookahead's put-back is one token most of the time.
    fn push_returned(&mut self, tokens: &[Token]) {
        // Only a frame that takes them is unshared.
        if matches!(self.input.last(), Some(Frame::Returned(_)))
            && let Some(Frame::Returned(top)) = self.input.last_mut()
        {
            return top.extend(tokens.iter().rev().copied());
        }
        let mut frame = self.spare_frame.take().filter(|f| Rc::strong_count(f) == 1);
        match frame.as_mut().and_then(Rc::get_mut) {
            Some(Frame::Returned(list)) => {
                list.clear();
                list.extend(tokens.iter().rev().copied());
            }
            _ => frame = Some(Rc::new(Frame::Returned(tokens.iter().rev().copied().collect()))),
        }
        self.input.push_shared(frame.expect("set above"));
    }

    /// Keeps a token list's frame read out, emptied, to hold the next pushed
    /// frame: a macro call pushes and pops one, and the box is reused.
    fn keep_frame_box(&mut self, mut frame: Rc<Frame>) {
        if let Some(own) = Rc::get_mut(&mut frame) {
            *own = Frame::Boundary;
            self.spare_box = Some(frame);
        }
    }

    /// Pushes `frame`, in the box of the last one read out when there is one.
    fn push_frame(&mut self, frame: Frame) {
        let Some(mut spare) = self.spare_box.take() else { return self.input.push(frame) };
        match Rc::get_mut(&mut spare) {
            Some(own) => *own = frame,
            None => spare = Rc::new(frame),
        }
        self.input.push_shared(spare);
    }

    /// Records where a put-back token came from, one entry per position. Text a
    /// primitive produces has its operand's span (tex.web § 465, `\string`), so
    /// `\string` puts back a whole name at one span. Counting each token would
    /// push out the positions of real peeks.
    fn note_given_back(&mut self, span: Span) {
        if self.recent_file_spans.contains(&span) {
            return;
        }
        // A file waiting below keeps its peeks: the window is each file's own.
        let mut own = self.recent_file_spans.iter().enumerate().filter(|(_, s)| s.file == span.file).map(|(i, _)| i);
        if let Some(oldest) = own.next()
            && own.count() + 1 >= RECENT_FILE_SPANS
        {
            self.recent_file_spans.remove(oldest);
        }
        self.recent_file_spans.push(span);
    }

    pub fn unread_all(&mut self, tokens: &[Token]) {
        if tokens.is_empty() {
            return;
        }
        for t in tokens {
            self.count_brace(t, -1);
        }
        // Put back by a keyword scan (tex.web § 407): still counts as the file's.
        let last_file = self.last_file;
        for t in tokens.iter().filter(|t| last_file == Some(t.span.file)) {
            self.note_given_back(t.span);
        }
        self.end_used_up_lists();
        self.held_tokens += tokens.len();
        self.push_returned(tokens);
    }

    /// The position of the file the next read takes from, when no token list
    /// is left above it, with `at` tokens of the scan read.
    fn source_mark(&self, at: usize) -> Option<SourceMark> {
        let level = self.input.iter().rposition(|f| !read_out(f))?;
        let Frame::File { mouth, eof_seen, .. } = &self.input[level] else { return None };
        let (mouth, eof_seen) = (mouth.clone(), *eof_seen);
        Some(SourceMark { at, level, mouth, eof_seen, progress: self.source_progress, lines: self.lines_read })
    }

    /// Puts back what an abandoned scan read from `out[k]` on. File text read
    /// since `mark` is reread from the file instead, so the path ends up where
    /// a path that never read it would be.
    fn give_back(&mut self, out: &mut Vec<Token>, k: usize, mark: Option<&SourceMark>) {
        let tail = out.split_off(k);
        let read = mark.map_or(0, |m| (k + tail.len()).saturating_sub(m.at).min(tail.len()));
        let split = tail.len() - read;
        let rewinds = mark.is_some_and(|m| {
            read > 0
                && self.source_progress - m.progress == read as u64
                && self.input.iter().rposition(|f| !read_out(f)) == Some(m.level)
                && matches!(&self.input[m.level], Frame::File { mouth, .. } if mouth.file == m.mouth.file)
                && tail[split..].iter().all(|t| t.span.file == m.mouth.file)
        });
        let Some(m) = mark.filter(|_| rewinds) else { return self.unread_all(&tail) };
        for t in &tail[split..] {
            self.count_brace(t, -1);
        }
        if let Frame::File { mouth, eof_seen, .. } = &mut self.input[m.level] {
            (*mouth, *eof_seen) = (m.mouth.clone(), m.eof_seen);
        }
        (self.source_progress, self.lines_read) = (m.progress, m.lines);
        self.unread_all(&tail[..split]);
    }

    /// tex.web §§ 325, 347, 357: reading an explicit brace adds `by` to
    /// `align_state`, putting one back adds `-by`.
    pub(crate) fn count_brace(&mut self, token: &Token, by: i64) {
        match token.tok {
            Tok::Chr(_, Catcode::Begin) => self.align_state += by,
            Tok::Chr(_, Catcode::End) => self.align_state -= by,
            _ => {}
        }
    }

    pub fn peek(&mut self) -> Option<Token> {
        let t = self.next_token()?;
        self.unread(t);
        Some(t)
    }

    pub fn push_tokens(&mut self, toks: Rc<[Token]>) {
        if toks.is_empty() || self.held_tokens + toks.len() > self.cfg.limits.held_tokens {
            if !toks.is_empty() {
                let at = toks[0].span;
                self.limit_reached("held_tokens", at);
            }
            return;
        }
        self.held_tokens += toks.len();
        self.end_used_up_lists();
        let held = toks.len();
        let at = (self.conds.len(), self.env.group_id(), self.env.assignments);
        self.push_frame(Frame::Tokens { toks, pos: 0, expanding: None, held, upper: false, at });
    }

    /// Pushes a token list TeX inserts on its own, such as `\everypar`
    /// (tex.web § 323 `begin_token_list`). What it expands is attributed to
    /// the list, not to the macro whose text triggered it.
    pub(crate) fn push_inserted(&mut self, sym: Sym, toks: Rc<[Token]>, span: Span) {
        let node = self.force_reference(sym, span);
        // The list is read here, so this place depends on the call that set
        // it, however often the name is rewritten.
        for def in self.env.link_defs(sym) {
            self.out.graph.add_raw_edge(node, def, EdgeKind::READS);
            if let Some(maker) = self.out.graph.maker(def) {
                self.out.graph.add_raw_edge(node, maker, EdgeKind::SIDE_EFFECT_ON_CALL);
            }
        }
        self.end_used_up_lists();
        self.bump_expanding(sym, 1);
        crate::push_shared(&mut self.within, (sym, node));
        let before = self.input.len();
        let held = toks.len();
        self.push_parts(vec![(toks, held)], sym);
        if self.input.len() == before {
            Rc::make_mut(&mut self.within).pop();
        }
    }

    /// [`Machine::push_tokens`] for an expansion made of several lists, in
    /// reading order. Either all are pushed (and held as one) or none.
    fn push_parts(&mut self, mut parts: Vec<(Rc<[Token]>, usize)>, sym: Sym) {
        parts.retain(|(toks, _)| !toks.is_empty());
        let held: usize = parts.iter().map(|(_, n)| n).sum();
        if parts.is_empty() || self.held_tokens + held > self.cfg.limits.held_tokens {
            self.bump_expanding(sym, -1);
            if let Some((toks, _)) = parts.first() {
                self.limit_reached("held_tokens", toks[0].span);
            }
            return;
        }
        self.held_tokens += held;
        let last = parts.len() - 1;
        let at = (self.conds.len(), self.env.group_id(), self.env.assignments);
        for (i, (toks, held)) in parts.into_iter().enumerate().rev() {
            self.push_frame(Frame::Tokens { toks, pos: 0, expanding: Some(sym), held, upper: i < last, at });
        }
    }

    pub(crate) fn push_pseudo(&mut self, mut mouth: Box<Mouth>, at: Span, eof: Rc<[Token]>) {
        self.end_used_up_lists();
        // A pseudo file reads its first line right away, so a pending
        // `\endinput` removes that line and the pseudo file is empty (etex.ch § 362).
        if self.take_pending_eof() {
            mouth.inherit_eof(true);
        }
        self.input.push(Frame::Pseudo { mouth: Rc::from(mouth), at, eof, pos: 0 });
    }

    pub(crate) fn bump_expanding(&mut self, sym: Sym, delta: i32) {
        let i = sym.0 as usize;
        if self.expanding.len() <= i {
            self.expanding.resize(i + 1, 0);
        }
        self.expanding[i] = if delta < 0 { self.expanding[i].saturating_sub(1) } else { self.expanding[i] + 1 };
    }

    pub fn open_group(&mut self, kind: GroupKind, span: Span) {
        self.env.push_group(kind, span);
    }

    /// A closer meets a group that stands for any number of groups: a path
    /// where one of them closes, and one where there are none. Where no
    /// more paths may part, the group below joins it, so one path covers
    /// both.
    fn unfold_group(&mut self, token: Token) {
        let syms = self.typed_syms();
        let by = token.cs().unwrap_or(self.unknown);
        if self.split(by, token.span, 2, |m, arm| {
            let typed = crate::engine::env::typed!(m, syms);
            m.env.unfold(arm == 0, &mut m.catcodes, &typed);
            true
        }) {
            return;
        }
        // The group below joins it, when of its kind: one path covers both.
        let kinds: Vec<GroupKind> = self.env.groups().iter().rev().take(2).map(|g| g.0).collect();
        let typed = crate::engine::env::typed!(self, syms);
        if let [top, below] = kinds[..]
            && top == below
        {
            self.env.unfold(false, &mut self.catcodes, &typed);
            self.mint();
            self.env.set_top_many();
        } else {
            self.diagnose(
                Severity::Assumption,
                "unbalanced-path",
                token.span,
                "a closer met any number of open groups and no more paths could part; one of them is assumed to close"
                    .into(),
            );
        }
        let typed = crate::engine::env::typed!(self, syms);
        self.env.unfold(true, &mut self.catcodes, &typed);
        self.mint();
    }

    /// `}`, `\endgroup` or a closing `$`. Each ends only the kind of group its opener
    /// made (tex.web § 269). A closer with no group to end, or one that would
    /// close a group opened outside the analyzed region, is ignored: nothing to restore.
    pub fn close_group(&mut self, closer: GroupKind, token: Token) {
        let span = token.span;
        if self.env.top_many() {
            self.unfold_group(token);
        }
        let Some(kind) = self.env.group_kind() else {
            // tex.web § 1068: a `}` at the bottom level is deleted.
            if closer == GroupKind::Simple {
                // The brace is the document's command: the error is raised at it.
                if self.own_file(span.file) {
                    self.project_site = Some(span);
                }
                self.diagnose(Severity::Warning, "too-many-braces", span, "`}` closes no group".into());
            }
            // § 1066 `off_save`: so is an `\endgroup`, "Extra \endgroup". After
            // a cut the group it closes may have opened in the text cut.
            if closer == GroupKind::SemiSimple && !self.after_cut() && !self.approximated {
                if self.own_file(span.file) {
                    self.project_site = Some(span);
                }
                self.diagnose(Severity::Warning, "mismatched-group", span, "Extra \\endgroup".into());
            }
            return;
        };
        if !closer.closes(kind) {
            if closer == GroupKind::Simple {
                // tex.web § 1069: a `}` that meets `\begingroup` or `$` is deleted.
                let msg = format!("extra }}, or forgotten {}", name_of(kind));
                self.diagnose(Severity::Warning, "mismatched-group", span, msg);
                return;
            }
            // tex.web § 1064 `off_save`: the closer the open group waits for is
            // inserted before this one, which is read again.
            let msg = format!("missing {} inserted before {}", name_of(kind), name_of(closer));
            self.diagnose(Severity::Warning, "mismatched-group", span, msg);
            self.unread(token);
            return self.close_group(kind, token);
        }
        if closer == GroupKind::SemiSimple
            && self.within.is_empty()
            && let Some((_, opened)) = self.env.open_group_spans().last().copied()
            && opened.file == span.file
            && opened.line < span.line
            && self.own_file(span.file)
        {
            self.out.facts.groups.push((opened, span));
        }
        let inner = crate::analysis::observe::current_environment(self);
        let nest = self.env.nest();
        if let Some(n) = nest.filter(|n| n.code == Some(crate::engine::mode::group::OUTPUT)) {
            self.end_output(n, span);
        }
        // tex.web §§ 1100, 1133: a box's paragraph ends before `unsave`,
        // so it is broken with the box's own `\hsize`.
        if nest.is_some_and(|n| n.level) && self.mode.meets(crate::engine::mode::Modes::HORIZONTAL) {
            self.end_graf();
        }
        let before = self.letters_depth.map(|_| self.letters());
        let level = self.env.group_level();
        let popped = self.env.pop_group(&mut self.catcodes);
        let plain = kind == GroupKind::SemiSimple && nest.is_none() && popped.as_ref().is_some_and(Vec::is_empty);
        self.restore_box_chars();
        if let Some(before) = before {
            let now = self.letters();
            for c in before.iter().filter(|c| !now.contains(c)) {
                self.note_letter(*c, false);
            }
            for c in now.iter().filter(|c| !before.contains(c)) {
                self.note_letter(*c, true);
            }
            if self.letters_depth.is_some_and(|d| self.env.depth() < d) {
                self.letters_depth = None;
            }
        }
        if let Some(after) = popped {
            self.unread_all(&after);
            self.group_closed(nest, span);
        }
        if closer == GroupKind::SemiSimple {
            crate::analysis::observe::environment_closed(self, inner, span);
        }
        if !self.call_recs.is_empty() {
            self.note_group_closed(level, token, plain);
        }
        self.sync_end_line();
    }

    /// The next token if it is a math shift character, explicit or implicit.
    /// tex.web § 1138 reads the token after the first `$` and starts display math
    /// when it is another; § 1197 asks for the second `$` again at the end, so
    /// `$$ … $$` is one group, not two.
    pub(crate) fn take_math_shift(&mut self) -> bool {
        let Some(token) = self.next_token() else { return false };
        if self.category_of(token) == Some(Catcode::Math) {
            return true;
        }
        self.unread(token);
        false
    }

    /// The category a token acts with.  A control sequence `\let` to a
    /// character carries that character's category and behaves exactly like
    /// it (tex.web § 1063, The TeXbook ch. 24: `\bgroup` is an implicit `{`).
    pub fn category_of(&self, token: Token) -> Option<Catcode> {
        match token.tok {
            Tok::Chr(_, catcode) => Some(catcode),
            Tok::Cs(sym) => match self.env.meaning(sym) {
                Meaning::Char(_, catcode) => Some(catcode),
                _ => None,
            },
            Tok::Param(_) => None,
        }
    }

    /// `\aftergroup⟨token⟩` (tex.web § 326).
    pub fn defer_after_group(&mut self) {
        let Some(token) = self.next_token() else { return };
        self.env.save_after(token);
    }

    /// Give a register a value: a definition of that register at this point.
    /// The value does not depend on the one it held, so a scratch register
    /// written here does not drag in whatever wrote it last.
    pub fn assign(&mut self, name: Sym, value: crate::engine::value::Value, global: bool, span: Span) {
        self.assign_through(name, name, value, global, span);
    }

    /// An assignment written as `via` that stores into `name`: `\gap=1pt`
    /// after `\skipdef\gap=44` sets `\skip44`, and the vertex keeps the
    /// name the source used.
    pub fn assign_through(
        &mut self,
        via: Sym,
        name: Sym,
        value: crate::engine::value::Value,
        global: bool,
        span: Span,
    ) {
        self.assign_with(via, name, value, global, span, false);
    }

    /// An assignment built out of the old value: `\advance`, `\multiply`,
    /// `\divide`.  It reads the definitions in force.
    pub fn assign_from_old(
        &mut self,
        via: Sym,
        name: Sym,
        value: crate::engine::value::Value,
        global: bool,
        span: Span,
    ) {
        self.assign_with(via, name, value, global, span, true);
    }

    fn assign_with(
        &mut self,
        via: Sym,
        name: Sym,
        value: crate::engine::value::Value,
        global: bool,
        span: Span,
        derived: bool,
    ) {
        // An assignment a macro makes on behalf of a register the file named
        // (`\setlength{\gap}` running `\gap#2`) happens at that call.
        let span = match self.file_call {
            Some((_, call)) if via != name && call.file != span.file => call,
            _ => span,
        };
        if let Some(line) = self.source_extent(span) {
            self.out.graph.note_extent(span, line);
        }
        let within = self.within.last().map(|(_, node)| *node);
        let node = self.out.graph.push(VertexTag::VariableDefinition, via, span, within, &self.cds);
        if via != name {
            let defs = self.env.link_defs(via);
            self.link_reads(node, via, &defs);
        }
        // Assigning a register reads nothing of the value it held. A package
        // cache counts it as a read only when the name means something else.
        let tracking = self.env.track_reads(false);
        let mut binding = self.env.kept(name).cloned().unwrap_or_else(|| Binding::builtin(Meaning::Unknown));
        self.env.track_reads(tracking);
        self.env.note_read(name, crate::engine::env::ReadKind::Kept);
        if derived {
            let defs = binding.defs.clone();
            self.link_reads(node, name, &defs);
        }
        // A global assignment made while expanding outlives the expansion.
        if let (true, Some(caller)) = (global, within) {
            self.out.graph.edge(node, caller, EdgeKind::SIDE_EFFECT_ON_CALL);
        }
        if let Some(call) = self.out.graph.reader {
            self.out.graph.made_by(node, call);
        }
        let shown = self.cfg.trace.then(|| match derived {
            true => format!("{} → {}", binding.value.render(), value.render()),
            false => value.render(),
        });
        binding.value = value;
        binding.defs = self.def_sites(name, node).into();
        binding.certain = self.cds.is_empty();
        self.env.set(name, binding, global);
        self.record_with(Step::Assign, name, span, || shown);
    }

    /// The graph side of an assignment whose value is already in place: a
    /// definition of `name` here that reads the ones it replaces, as
    /// [`Machine::assign`] records one.
    pub fn note_assignment(&mut self, name: Sym, global: bool, span: Span) {
        let within = self.within.last().map(|(_, node)| *node);
        let node = self.out.graph.push(VertexTag::VariableDefinition, name, span, within, &self.cds);
        let defs = self.env.link_defs(name);
        self.link_reads(node, name, &defs);
        if let Some(call) = self.out.graph.reader {
            self.out.graph.made_by(node, call);
        }
        let sites = self.def_sites(name, node);
        if let Some(mut binding) = self.env.get(name).cloned() {
            binding.defs = sites.into();
            self.env.set(name, binding, global);
        }
    }

    /// `\catcode` is a local assignment, so the old value goes on the save
    /// stack and the enclosing group restores it.
    pub fn set_catcode(&mut self, character: char, catcode: Catcode) {
        self.leak_catcode_recs();
        self.region_catcode(character);
        let was = self.catcodes.get(character) == Catcode::Letter;
        if character.is_ascii_punctuation() && was != (catcode == Catcode::Letter) {
            let depth = self.env.depth();
            self.letters_depth = Some(self.letters_depth.map_or(depth, |d| d.min(depth)));
            self.note_letter(character, !was);
        }
        self.env.save_catcode_state(character, self.catcodes.get(character), self.catcodes.may(character));
        self.catcodes.set(character, catcode);
    }

    /// The punctuation characters that are letters now: `@` after `\makeatletter`.
    fn letters(&self) -> Vec<char> {
        (b'!'..=b'~')
            .map(char::from)
            .filter(|c| c.is_ascii_punctuation() && self.catcodes.get(*c) == Catcode::Letter)
            .collect()
    }

    /// `character` became a letter or stopped being one, at the user's line that caused it.
    fn note_letter(&mut self, character: char, letter: bool) {
        let site = self.call_site(Span::default());
        if self.own_file(site.file) && self.out.facts.letters.len() < self.cfg.limits.facts {
            self.out.facts.letters.push((site, character, letter));
        }
    }

    /// `\catcode` through a character number satex could not pin down
    /// (tex.web § 1232): each character `abs` spans (all for `None`) keeps
    /// its old category or takes one of `cats`. The save stack cannot put
    /// back what was never one character's, so the enclosing group does not end it.
    /// Under `analysis.assume_unknown_char_catcode` a structural character
    /// (category neither letter nor other) is assumed not to be the one.
    pub fn set_catcodes_reach(&mut self, abs: Option<crate::engine::value::Num>, cats: u16, span: Span) {
        let top = i64::from(char::MAX as u32);
        let (lo, hi) = abs.map_or((0, top), |n| (n.lo.clamp(0, top), n.hi.clamp(0, top)));
        self.leak_call_recs();
        self.catcodes.set_reach(lo as u32, hi as u32, cats);
        if self.cfg.analysis.assume_unknown_char_catcode && self.catcodes.keep_structural(lo as u32, hi as u32) {
            self.diagnose(
                Severity::Assumption,
                "unknown-char-catcode",
                span,
                "\\catcode of a character satex could not pin down: structural characters are assumed to keep their categories (`analysis.assume_unknown_char_catcode`)".into(),
            );
        }
    }

    /// A cut unwinds to the main loop: readers find the input ended.
    pub(crate) fn cutting(&self) -> bool {
        self.guard_seen.cut
    }

    /// The reader met `c`, whose category is one of `cats`: a path for
    /// each, on which `c` has that one. `false` when no more paths may part here.
    fn split_catcode(&mut self, c: char, cats: u16, span: Span) -> bool {
        let arms: Vec<Catcode> = (0..16).filter(|k| cats & 1 << k != 0).filter_map(Catcode::from_u8).collect();
        let mut taken = None;
        if !self.split(self.unknown, span, arms.len(), |_, arm| {
            taken = Some(arms[arm]);
            true
        }) {
            return false;
        }
        if let Some(cat) = taken {
            self.env.save_catcode_state(c, self.catcodes.get(c), self.catcodes.may(c));
            self.catcodes.set(c, cat);
        }
        true
    }

    /// The character's category is one of `cats`, one bit each.
    pub fn set_catcode_may(&mut self, character: char, cats: u16) {
        if self.catcodes.cats(character) == cats {
            return;
        }
        self.leak_call_recs();
        self.region_catcode(character);
        self.env.save_catcode_state(character, self.catcodes.get(character), self.catcodes.may(character));
        self.catcodes.set_may(character, cats);
    }

    /// The modes and what the lists hold: everything `\lastskip`,
    /// `\lastnodetype` and the page builder read.
    fn lists_state(&self) -> ListsState {
        (
            self.mode,
            self.par_inserted,
            self.list,
            self.material,
            self.page_touched,
            self.page_grew,
            *self.natural,
            self.main_tail,
            self.main_depth,
        )
    }

    fn set_lists_state(&mut self, state: ListsState) {
        (
            self.mode,
            self.par_inserted,
            self.list,
            self.material,
            self.page_touched,
            self.page_grew,
            *self.natural,
            self.main_tail,
            self.main_depth,
        ) = state;
    }

    /// Steps a cached segment replayed at once are not spent in the region,
    /// nor on the line that asked for it: they were the segment's own lines.
    pub(crate) fn skip_replayed_steps(&mut self, steps: u64) {
        self.guard.step = self.guard.step.saturating_add(steps).min(self.out.steps);
    }

    fn region_catcode(&mut self, c: char) {
        if !self.region.catcodes.iter().any(|r| r.0 == c) {
            self.region.catcodes.push((c, self.catcodes.get(c), self.catcodes.may(c)));
        }
    }

    /// The group depth at the last source token: groups past it were opened
    /// by the code that token started.
    pub(crate) fn source_depth(&self) -> usize {
        self.region.depth
    }

    /// A source token was read. The main loop reading a command from a file
    /// further than any path read before begins a region: paths behind it
    /// and replays go on in the region it began. A lone path is the furthest.
    fn read_on(&mut self, span: Span, main: bool) {
        self.region.catcodes.clear();
        self.region.depth = self.env.depth();
        let progress = self.source_progress;
        if main && (progress > self.region.progress || (self.waiting == 0 && progress != self.region.progress)) {
            self.region = Region { progress: self.source_progress, span, depth: self.env.depth(), ..Region::default() };
        }
    }

    pub fn set_end_line(&mut self, value: i32) {
        self.end_line = EndLineChar(value);
    }

    /// `\endlinechar` is an integer parameter like any other, so the end of
    /// a group restores it (tex.web § 236). The mouth follows the table.
    pub(crate) fn sync_end_line(&mut self) {
        let sym = self.intern("endlinechar");
        // A copy kept in step with the parameter, not a use of it: a package
        // cache keys on the copy itself.
        if let Some(value) = self.env.slot_value(sym).and_then(|v| i32::try_from(v).ok()) {
            self.end_line = EndLineChar(value);
        }
    }

    /// Appends to the execution trace when `trace` is on.  The kernel is not
    /// traced: a cached one brings no events, so the trace is the document's
    /// whatever state the cache was in.
    pub fn record(&mut self, kind: Step, name: Sym, span: Span) {
        self.record_with(kind, name, span, || None::<&str>);
    }

    /// Whether the innermost file being read lies outside the main file's
    /// directory: a package or kernel file.
    fn reading_library(&self) -> bool {
        let file = self.input.iter().rev().find_map(|f| match f {
            Frame::File { mouth, .. } => Some(mouth.here().file),
            _ => None,
        });
        let path = |id: FileId| self.out.files.get(id as usize).map(|f| std::path::Path::new(&f.path));
        file.is_some_and(|file| {
            file != self.out.main_file
                && !matches!((path(file), path(self.out.main_file)),
                    (Some(f), Some(main)) if crate::project::paths::within(&crate::project::paths::dir_of(main), f))
        })
    }

    /// The file a trace's line and position range refers to.
    fn is_trace_file(&self, file: FileId) -> bool {
        match &self.cfg.trace_file {
            None => file == self.out.main_file,
            Some(name) => {
                self.out.files.get(file as usize).is_some_and(|f| crate::project::config::names_file(&f.path, name))
            }
        }
    }

    /// Whether `--lines`/`--steps` keep an event at `span`: a line range
    /// keeps the main file's tokens on those lines and everything the calls
    /// there do, in macro bodies and in the files they read.
    pub(super) fn in_trace_range(&self, span: Span) -> bool {
        let steps = self.cfg.trace_steps.is_none_or(|(a, b)| (a..=b).contains(&self.read.saturating_sub(1)));
        let lines = self.cfg.trace_lines.is_none_or(|(a, b)| {
            let main = |s: &Span| self.is_trace_file(s.file);
            let anchor = match self.last_file == Some(span.file) && main(&span) {
                true => Some(span),
                false => self
                    .file_calls
                    .iter()
                    .filter_map(|(_, call)| *call)
                    .chain(self.file_call)
                    .map(|(_, s)| s)
                    .find(main),
            };
            anchor.is_some_and(|s| {
                (a..=b).contains(&s.line)
                    && (s.line > a || s.col >= self.cfg.trace_col)
                    && (s.line < b || s.col <= self.cfg.trace_end_col)
            })
        });
        steps && lines
    }

    /// A math atom of math code `code` set at `span` ([`crate::analysis::observe::math_atom`]).
    pub(crate) fn note_math(&mut self, code: i64, span: Span) {
        if !self.output_active() {
            crate::analysis::observe::math_atom(self, code, span);
        }
    }

    /// A character typeset at `span`, kept when a trace range asks what its
    /// lines produce.
    pub(crate) fn note_text(&mut self, c: char, span: Span) {
        const LIMIT: usize = 1 << 16;
        // Heads and feet the output routine sets are no text of the document.
        if self.output_active() {
            return;
        }
        let before = self.out.facts.text.at.len();
        crate::analysis::observe::typeset(self, c, span);
        if self.command_text.is_some() {
            self.command_char(c, before);
        }
        if self.cfg.trace
            && self.cfg.trace_lines.is_some()
            && self.out.typeset.len() < LIMIT
            && !self.reading_format()
            && self.in_trace_range(span)
        {
            self.out.typeset.push(c);
        }
    }

    /// The files the macro bodies now being read live in.
    pub(crate) fn within_files(&self) -> Rc<[FileId]> {
        /// Macro bodies looked through for them.
        const DEPTH: usize = 16;
        let mut files: Vec<FileId> = Vec::new();
        for (sym, _) in self.within.iter().rev().take(DEPTH) {
            let Meaning::Macro(m) = self.env.meaning(*sym) else { continue };
            if let Some(file) = m.replacement_text.first().map(|t| t.span.file)
                && !files.contains(&file)
            {
                files.push(file);
            }
        }
        files.into()
    }

    /// [`Machine::record`] with a detail, only built when the trace is kept so
    /// a run without one does not pay for its text.
    pub fn record_with<D: Into<Box<str>>>(
        &mut self,
        kind: Step,
        name: Sym,
        span: Span,
        detail: impl FnOnce() -> Option<D>,
    ) {
        if !self.cfg.trace || self.trace_full || self.reading_format() || !self.in_trace_range(span) {
            return;
        }
        if self.cfg.trace_document_only && self.reading_library() {
            return;
        }
        if self.out.trace.len() >= self.cfg.limits.trace {
            self.trace_full = true;
            self.diagnose(
                Severity::Unsupported,
                "trace-truncated",
                span,
                format!("trace stopped after {} events (limits.trace)", self.cfg.limits.trace),
            );
            self.limit_reached("trace", span);
            return;
        }
        let index = self.out.trace.len() as u32;
        let (queued, text) = self.ahead(24, 80);
        let ahead = Some(format!("{}{text}", crate::engine::tex::detokenize(&queued, &self.out.interner)).into());
        let mut names: Vec<Sym> = Vec::new();
        for t in &queued {
            if let Tok::Cs(sym) = t.tok
                && !names.contains(&sym)
                && names.len() < 12
            {
                names.push(sym);
            }
        }
        let state = self.cfg.trace_state.then(|| Box::new(self.snapshot(&[&[name][..], &names[..]].concat(), &text)));
        let meanings =
            names.into_iter().map(|sym| (sym, self.meaning_text(sym).chars().take(inspect::TEXT).collect())).collect();
        let queued = queued
            .iter()
            .map(|t| match t.tok {
                Tok::Chr(_, cat) => {
                    (crate::engine::tex::detokenize(std::slice::from_ref(t), &self.out.interner).into(), cat as u8)
                }
                _ => {
                    (crate::engine::tex::detokenize(std::slice::from_ref(t), &self.out.interner).trim_end().into(), 16)
                }
            })
            .collect();
        let fork = self.choices.iter().map(|c| c.arm.to_string()).collect::<Vec<_>>().join(".").into();
        self.out.trace.push(Event {
            index,
            depth: self.within.len() as u16,
            kind,
            name,
            span,
            detail: detail().map(Into::into),
            ahead,
            fork,
            queued,
            meanings,
            state,
            set: self.out.facts.text.at.len() as u32,
            call: None,
        });
        if self.cfg.trace_stop == Some(index) {
            self.halted = true;
        }
    }

    /// The input still to be read: up to `tokens` queued tokens, top of
    /// the input stack first, then up to `chars` of the file being read.
    fn ahead(&self, tokens: usize, chars: usize) -> (Vec<Token>, String) {
        let mut queued: Vec<Token> = Vec::new();
        for frame in self.input.iter().rev() {
            if queued.len() >= tokens {
                break;
            }
            match frame {
                Frame::Returned(toks) => queued.extend(toks.iter().rev().take(tokens - queued.len())),
                Frame::Tokens { toks, pos, .. } => {
                    queued.extend(toks.get(*pos..).unwrap_or_default().iter().take(tokens - queued.len()))
                }
                Frame::File { mouth, .. } => {
                    return (queued, mouth.source().iter().skip(mouth.offset()).take(chars).collect());
                }
                _ => {}
            }
        }
        (queued, String::new())
    }

    /// Record a construct satex cannot follow yet, once per name and code:
    /// the run reports what it could not do instead of quietly doing nothing.
    pub fn note_gap(&mut self, code: &'static str, name: Sym, span: Span) {
        let cs = self.out.interner.cs(name).to_string();
        let message = format!("{cs} is not interpreted here, so its effect is not in this analysis");
        self.note_gap_with(code, name, span, Severity::Imprecision, message);
    }

    /// A gap whose subject is not a control sequence, so it brings its own
    /// message and severity.  `name` still keys it, so one subject is
    /// recorded once.
    pub fn note_gap_with(&mut self, code: &'static str, name: Sym, span: Span, severity: Severity, message: String) {
        if !self.gaps.insert((code, name)) {
            self.raise_gap(severity, code);
            if let Some(capture) = &mut self.package_capture {
                capture.log.gaps_seen.push((code, name));
            }
            return;
        }
        self.diagnose(severity, code, span, message);
        let row = self.last_raised;
        if let Some(capture) = &mut self.package_capture {
            capture.log.gaps_new.push((code, name, row));
        }
    }

    /// A gap the constructs around it widen for, whether or not it was
    /// reported before.
    fn raise_gap(&mut self, severity: Severity, code: &'static str) {
        if matches!(severity, Severity::Unsupported | Severity::Assumption) && WIDEN_ON.contains(&code) {
            self.gaps_raised = self.gaps_raised.saturating_add(1);
            let depth = self.edef_depth;
            self.gap_depth = Some(self.gap_depth.map_or(depth, |at| at.min(depth)));
        }
    }

    pub fn diagnose(&mut self, mut severity: Severity, code: &'static str, span: Span, message: String) {
        // Text a refused choice gave up ([`Machine::scan_stop`]) is not read.
        if self.scan_stop.is_some() {
            return;
        }
        // Said again, a finding only counts up: a kept effect does not replay that.
        self.env.memo_odd();
        // What TeX would say about text a cut left after its `\unknown` is
        // not known: that text may have been taken as arguments.
        if severity == Severity::Warning && self.after_cut() {
            severity = Severity::Imprecision;
        }
        // The engine's errors satex reports itself, met on a path that
        // approximated since the paths parted: the approximation may be
        // what led there, so they are not TeX's for certain.
        if severity == Severity::Warning && self.approximated && ENGINE_WARNINGS.contains(&code) {
            severity = Severity::Imprecision;
        }
        self.raise_gap(severity, code);
        match TEX_ERRORS.iter().find(|(c, _)| *c == code) {
            // An engine error on a command satex approximated: the run may
            // not be TeX's there, so it is satex's gap, cut when it repeats.
            // On a path that approximated since the paths parted the error
            // may be the approximation's, as [`Machine::certain_error`]
            // judges it: a possible error, not TeX's.
            Some((_, text))
                if self.scratch.approximations != self.scratch.approximations_at_command
                    || self.after_cut()
                    || self.approximated =>
            {
                severity = Severity::Unsupported;
                let text = text.map_or_else(|| message.clone(), str::to_string);
                self.certain_error(&text, false, span);
                self.dropping_breaks |= self.dropping_possible && BREAKING.contains(&code);
            }
            Some((_, text)) => {
                let text = text.map_or_else(|| message.clone(), str::to_string);
                self.certain_error(&text, false, span);
                self.tex_error(&text, span);
            }
            // The engine's other errors, on a path TeX takes: raised as TeX prints them.
            None if severity == Severity::Warning
                && ENGINE_ERRORS.contains(&code)
                && self.scratch.approximations == self.scratch.approximations_at_command
                && !self.approximated =>
            {
                let mut text = message.clone();
                if let Some(first) = text.get(..1) {
                    text.replace_range(..1, &first.to_uppercase());
                }
                self.tex_error(&text, span);
            }
            // An assumption that is no premise marks its path like a gap.
            None if crate::analysis::facts::approximates(severity, code) => {
                self.scratch.approximations += 1;
                self.approximated = true;
            }
            None => {}
        }
        // What TeX does on an arm (raised above as it may be) it does not do
        // in every run ([`Machine::exact`]): its row is no certain one.
        if severity == Severity::Warning && !self.exact() {
            severity = Severity::Imprecision;
        }
        // A runaway has read its file to where it gave up: the command in
        // the user's files that started it is the place, not that end.
        let origin = match code {
            "runaway-argument" if !self.own_file(span.file) => self.project_site.or_else(|| self.user_origin(span)),
            _ => self.user_origin(span),
        };
        let key = diag_key(code, span, &message, origin);
        if let Some(i) = self.diag_row(key, severity, &message) {
            self.note_row(i);
            self.log_raise(i);
            let d = &mut self.out.facts.diagnostics[i];
            // The same gap at the same place over and over is one path
            // repeating itself, not new information: it is counted up to
            // `limits.repeat_failures`, and then the path is given up.
            let bound = self.cfg.limits.repeat_failures;
            let cuts =
                matches!(severity, Severity::Unsupported | Severity::Assumption) || CUT_IMPRECISE.contains(&code);
            self.undo.push(Undo::Count(i, d.count));
            if cuts && bound > 0 && !CUT_EXEMPT.contains(&code) {
                if d.count >= bound {
                    return;
                }
                d.count += 1;
                // A named assumption met again is as sound as the first time
                // (TeX's own error cascade repeats one): only a gap is said.
                if d.count == bound && severity != Severity::Assumption {
                    self.scratch.repeat_cut = Some((code, span));
                }
                return;
            }
            d.count = d.count.saturating_add(1);
            return;
        }
        let n = self.out.facts.diagnostics.len();
        self.log_raise(n);
        let after = self.out.facts.occurrences.len();
        self.push_row(key, Diagnostic { severity, code, message, span, count: 1, origin, after });
    }

    /// A new row, counted into from now on. Rows made before without a
    /// raise (a cached package's) stay.
    pub(crate) fn push_row(&mut self, key: (&'static str, Span, u64), row: Diagnostic) {
        let n = self.out.facts.diagnostics.len();
        self.diag_seen.insert(key, n);
        self.diag_live.resize(n + 1, 1);
        self.out.facts.diagnostics.push(row);
    }

    /// The row a diagnostic with `key` counts into, if there is one.
    pub(crate) fn diag_row(&self, key: (&'static str, Span, u64), severity: Severity, message: &str) -> Option<usize> {
        let i = *self.diag_seen.get(&key)?;
        let d = self.out.facts.diagnostics.get(i)?;
        (d.severity == severity && d.message == message).then_some(i)
    }

    /// The raises of `rows` ([`Machine::raised_rows`]) were made on a
    /// path refuted as no run of the document: a row only such raises
    /// made is not reported. Rows still count, so repeats are cut as before.
    pub(crate) fn retract(&mut self, rows: &[usize]) {
        for &i in rows {
            self.diag_live[i] = self.diag_live[i].saturating_sub(1);
        }
    }

    /// The rows of the raises `raised` ([`Machine::raised_mark`] on), kept by a
    /// path that is shelved, so the log need not keep them.
    pub(crate) fn raised_rows(&self, raised: std::ops::Range<usize>) -> Vec<usize> {
        let base = self.diag_raised_base;
        self.diag_raised[raised.start - base..raised.end - base].to_vec()
    }

    /// The row just pushed is reported only if a raise later makes it live.
    pub(crate) fn retract_row(&mut self) {
        if let Some(n) = self.diag_live.last_mut() {
            *n = 0;
        }
    }

    /// Where the next raise goes in the log [`Machine::retract`] reads.
    pub(crate) fn raised_mark(&self) -> usize {
        self.diag_raised_base + self.diag_raised.len()
    }

    /// Logs a raise of row `i` for [`Machine::retract`]. Only whether a row has
    /// a raise left counts, so a row the innermost run in flight already
    /// logged is not logged or counted again: a run's log holds each row once,
    /// however often its code repeats the raise.
    fn log_raise(&mut self, i: usize) {
        self.last_raised = i;
        if self.row_logged_at.len() <= i {
            self.row_logged_at.resize(i + 1, usize::MAX);
        }
        let mark = self.raise_marks.last().copied();
        if mark.is_some_and(|m| self.row_logged_at[i] != usize::MAX && self.row_logged_at[i] >= m) {
            return;
        }
        self.row_logged_at[i] = self.raised_mark();
        self.diag_raised.push(i);
        if let Some(n) = self.diag_live.get_mut(i) {
            *n += 1;
        }
    }

    /// A run begins (`true`) or ends: its raises are a range of the log.
    pub(crate) fn raise_run(&mut self, begins: bool) {
        match begins {
            true => self.raise_marks.push(self.raised_mark()),
            false => {
                self.raise_marks.pop();
            }
        }
    }

    /// Drops the raises before mark `floor`, which no range to retract
    /// reaches any more. The last raise stays: it names the row just raised.
    pub(crate) fn trim_raised(&mut self, floor: usize) {
        let drop = floor.saturating_sub(self.diag_raised_base).min(self.diag_raised.len().saturating_sub(1));
        if drop > 0 {
            self.diag_raised.drain(..drop);
            self.diag_raised_base += drop;
        }
    }

    /// The innermost place in the user's own files on the input stack:
    /// `span` itself when it is one. A package being loaded ends the
    /// search, as its errors are its own.
    fn user_origin(&mut self, span: Span) -> Option<Span> {
        /// Frames looked through.
        const DEPTH: usize = 64;
        if self.own_file(span.file) {
            return Some(span);
        }
        let mut places: Vec<(Span, bool)> = Vec::new();
        for frame in self.input.iter().rev().take(DEPTH) {
            match frame {
                Frame::Tokens { toks, pos, .. } => {
                    if let Some(t) = toks.get(pos.saturating_sub(1)) {
                        places.push((t.span, false));
                    }
                }
                Frame::File { mouth, package, .. } => places.push((mouth.tex_here(), package.is_some())),
                Frame::Pseudo { at, .. } => places.push((*at, false)),
                _ => {}
            }
        }
        for (place, package) in places {
            if self.own_file(place.file) {
                return Some(place);
            }
            if package {
                return None;
            }
        }
        None
    }

    /// The place in the user's own files being read right now, the
    /// innermost such file frame: where the call that led to `span` stands.
    /// `span` itself where no such frame is open.
    pub(crate) fn call_site(&mut self, span: Span) -> Span {
        /// Frames looked through.
        const DEPTH: usize = 256;
        let mut places: Vec<Span> = Vec::new();
        for frame in self.input.iter().rev().take(DEPTH) {
            if let Frame::File { mouth, .. } = frame {
                places.push(mouth.here());
            }
        }
        places.into_iter().find(|p| self.own_file(p.file)).unwrap_or(span)
    }

    /// Named things get a vertex too, so that a label, a citation or a
    /// section heading can be a slicing criterion.  The vertex is returned so
    /// that the caller can wire it to what the name stands for.
    pub fn occurrence(&mut self, kind: OccKind, key: String, detail: Option<String>, span: Span) -> Option<NodeId> {
        // A command that has acted has read its arguments.
        self.finish_shape();
        // A call that records the same key twice made one occurrence, but
        // every literal a call hands the PDF writer is content of its own:
        // `q … q … Q … Q` from one `\tcolorbox` must stay balanced.
        let seen = self.said_before(kind, &key, span);
        if seen.is_some() {
            // A kept effect says it again where it is replayed ([`calls`]).
            if self.call_recs.iter().any(|r| r.memo_mark().is_some()) {
                self.memo_said.push((kind, key, span));
            }
            return seen;
        }
        let context = self.occurrence_context();
        let node = self.occurrence_in(kind, key, detail, span, &context);
        Some(node)
    }

    /// The occurrence a call recording `kind` and `key` at `span` again makes no new one for.
    pub(crate) fn said_before(&self, kind: OccKind, key: &str, span: Span) -> Option<NodeId> {
        let mut recent = self.out.facts.occurrences.iter().rev().take(32).filter(|_| kind != OccKind::Pdf);
        recent.find(|o| o.span == span && o.kind == kind && o.key == key && o.call == self.file_call).map(|o| o.node)
    }

    /// Where what the running call does stands: the innermost command the
    /// file call's own text wrote (`\ref` in `\footnote{see \ref{a}}`),
    /// else the file call, else `span`.
    pub fn own_site(&self, span: Span) -> Span {
        self.text_site.or(self.file_call).map_or(span, |(_, at)| at)
    }

    /// What an occurrence recorded now would be attributed to. Kept for one
    /// recorded once the run has ended.
    pub fn occurrence_context(&self) -> crate::analysis::observe::OccContext {
        crate::analysis::observe::OccContext {
            package: self.package(),
            expanded: self.project_site,
            call: self.file_call,
            site: self.text_site,
            within: self.within.last().map(|(_, node)| *node),
            cds: self.cds.to_vec(),
            section: self.section.clone(),
            certain: self.exact(),
        }
    }

    /// An occurrence in `context`.
    pub fn occurrence_in(
        &mut self,
        kind: OccKind,
        key: String,
        detail: Option<String>,
        span: Span,
        context: &crate::analysis::observe::OccContext,
    ) -> NodeId {
        // a key an 8-bit engine read byte by byte is the one the file wrote (`\\cite{Härer2020}`)
        let key = match crate::engine::source::as_written(&key) {
            std::borrow::Cow::Owned(written) => written,
            std::borrow::Cow::Borrowed(_) => key,
        };
        let name = self.intern(&key);
        // A `\label` declares a key. A `\ref` or `\cite` uses one.
        let tag = match kind {
            OccKind::Label | OccKind::BibItem => VertexTag::VariableDefinition,
            _ => VertexTag::Use,
        };
        let node = self.out.graph.push_key(tag, name, span, context.within, &context.cds);
        if kind == OccKind::Section {
            self.section = Some(Rc::from(key.as_str()));
        }
        self.out.facts.occurrences.push(Occurrence {
            kind,
            key,
            detail,
            span,
            expanded: context.expanded.filter(|e| *e != span),
            call: context.call,
            site: context.site.filter(|s| s.1 != span),
            package: context.package,
            node,
            section: context.section.clone(),
            certain: context.certain,
        });
        node
    }

    /// Whether what happens now happens in every run: no undecided
    /// conditional or split path encloses it, and the mode is one mode.
    pub(crate) fn exact(&self) -> bool {
        self.cds.is_empty() && !self.on_paths() && self.mode.is_known() && !self.after_maybe_end() && !self.read_outside
    }

    /// The file being read may have ended before here ([`Machine::may_run`]).
    fn after_maybe_end(&self) -> bool {
        !self.may_have_ended.is_empty() && self.innermost_file().is_some_and(|f| self.may_have_ended.contains(&f))
    }

    fn innermost_file(&self) -> Option<FileId> {
        self.input.iter().rev().find_map(|f| match f {
            Frame::File { mouth, .. } => Some(mouth.here().file),
            _ => None,
        })
    }

    /// The macros currently expanding, outermost first: what `\errmessage`
    /// reached during any of these ran while they were on the way.
    pub(crate) fn call_stack(&self) -> impl Iterator<Item = Sym> + '_ {
        self.within.iter().map(|(sym, _)| *sym)
    }

    /// A `use` vertex for `sym`, wired to whatever currently defines it.
    ///
    /// Names that carry no definition site (the primitives the format
    /// provides, and undefined names) get no vertex: they would dominate the
    /// graph without adding an edge to it.
    pub fn reference(&mut self, sym: Sym, span: Span) -> Option<NodeId> {
        let defs = self.env.defs(sym);
        if defs.is_empty() {
            return None;
        }
        let node = self.force_reference(sym, span);
        self.link_reads(node, sym, &defs);
        Some(node)
    }

    /// Make `node` depend on whatever currently defines `sym`.
    pub fn reads_definition_of(&mut self, node: NodeId, sym: Sym) {
        let defs = self.env.link_defs(sym);
        self.link_reads(node, sym, &defs);
    }

    /// A `use` vertex even for a name with no definition site, for the places
    /// that need something to hang a control dependency on.
    pub fn force_reference(&mut self, sym: Sym, span: Span) -> NodeId {
        let within = self.within.last().map(|(_, n)| *n);
        self.out.graph.push(VertexTag::Use, sym, span, within, &self.cds)
    }

    fn take_prefixes(&mut self) -> Prefixes {
        std::mem::take(&mut self.prefixes)
    }

    /// The definition sites a binding carries once `node` has defined `name`:
    /// just `node`, or `node` added to the sites already there when the
    /// definition is made under an undecided condition and the analysis has
    /// to keep the arms it has already walked as possible.
    fn def_sites(&self, name: Sym, node: NodeId) -> Vec<NodeId> {
        if self.cds.is_empty() {
            return vec![node];
        }
        let mut defs = self.env.link_defs(name);
        if !defs.contains(&node) {
            defs.push(node);
        }
        defs.into_vec()
    }

    /// `\⟨x⟩` and `\end⟨x⟩` defined at one place are an environment
    /// (ltdefns, `\newenvironment`): the half defined first is retagged
    /// when the second arrives.
    fn environment_half(&mut self, spelled: &str, span: Span) -> Option<Sym> {
        let (base, partner) = match spelled.strip_prefix("end") {
            Some(base) if !base.is_empty() => (base.to_string(), base.to_string()),
            _ => (spelled.to_string(), format!("end{spelled}")),
        };
        let partner = self.out.interner.lookup(&partner)?;
        /// How far back the half defined first may stand.
        const WINDOW: usize = 64;
        let defs = &mut self.out.facts.defs;
        let from = defs.len().saturating_sub(WINDOW);
        let mut found = false;
        for def in defs.iter_mut_from(from).filter(|d| d.name == partner && d.span == span) {
            if matches!(def.tag, "macro" | "alias" | "environment") {
                def.tag = "environment";
                found = true;
            }
        }
        // A capture logs a definition as it is made, so the retag above
        // would not reach it: a run that loaded the cache would call the
        // half the macro it was first taken for.
        if let Some(capture) = &mut self.package_capture {
            let log = &mut capture.log.definitions;
            let from = log.len().saturating_sub(WINDOW);
            for (def, _) in log[from..].iter_mut().filter(|(d, _)| d.name == partner && d.span == span) {
                if matches!(def.tag, "macro" | "alias" | "environment") {
                    def.tag = "environment";
                }
            }
        }
        found.then(|| self.intern(&base))
    }

    /// What `\newif\if⟨x⟩` makes (ltdefns): `\if⟨x⟩`, a name `\let` to
    /// `\iftrue` or `\iffalse`, and `\⟨x⟩true` and `\⟨x⟩false`, macros
    /// whose whole body is such a `\let`.  The switch is named by `⟨x⟩`.
    fn switch_of(&mut self, meaning: &Meaning, spelled: &str) -> Option<Sym> {
        use crate::engine::builtins::Cond;
        let base = match meaning {
            Meaning::Primitive(Primitive::If(Cond::True | Cond::False)) => {
                spelled.strip_prefix("if").filter(|b| !matches!(*b, "true" | "false"))?.to_string()
            }
            Meaning::Macro(m) if m.parameter_text.items.is_empty() => {
                let [a, b, c] = &m.replacement_text[..] else { return None };
                let (Tok::Cs(a), Tok::Cs(b), Tok::Cs(c)) = (a.tok, b.tok, c.tok) else { return None };
                let target = self.name(b).strip_prefix("if")?.to_string();
                let value = self.name(c);
                let ok = self.name(a) == "let"
                    && matches!(value, "iftrue" | "iffalse")
                    && spelled == format!("{target}{}", &value[2..]);
                ok.then_some(target)?
            }
            _ => return None,
        };
        Some(self.intern(&base))
    }

    /// The names the kernel keeps counters under, learnt by running its
    /// own `\value{⟨counter⟩}` (ltcounts: `\csname c@#1\endcsname`) on a
    /// probe. None while `\value` is not a macro.
    fn counter_namespace(&mut self) -> Option<String> {
        const PROBE: &str = "satex@probe";
        let value = self.out.interner.lookup("value")?;
        self.env.meaning(value).as_macro()?;
        if let Some(known) = &self.counter_namespace {
            return Some(known.clone());
        }
        let span = Span::default();
        let mut tokens = vec![Token::new(Tok::Cs(value), span), Token::new(Tok::Chr('{', Catcode::Begin), span)];
        tokens.extend(PROBE.chars().map(|c| Token::new(Tok::Chr(c, Catcode::Letter), span)));
        tokens.push(Token::new(Tok::Chr('}', Catcode::End), span));
        let expanded = self.expand_tokens(Rc::from(tokens));
        let [only] = expanded.as_slice() else { return None };
        let name = self.name(only.cs()?).to_string();
        let prefix = name.strip_suffix(PROBE)?.to_string();
        self.counter_namespace = Some(prefix.clone());
        Some(prefix)
    }

    /// The texts `body` spells when each one-of token in it is one of its
    /// texts, at most `limits.meaning_set` of them; `None` without such a
    /// token or past the bound.
    fn spelled_bodies(&self, body: &[Token]) -> Option<Vec<Rc<[Token]>>> {
        let limit = usize::from(self.limits.meaning_set);
        let mut bodies: Vec<Vec<Token>> = vec![Vec::new()];
        let mut split = false;
        for t in body {
            match self.one_of_members(*t) {
                Some(texts) => {
                    split = true;
                    if bodies.len() * texts.len() > limit {
                        return None;
                    }
                    bodies = bodies
                        .iter()
                        .flat_map(|b| texts.iter().map(move |x| b.iter().chain(x.iter()).copied().collect()))
                        .collect();
                }
                None => bodies.iter_mut().for_each(|b| b.push(*t)),
            }
        }
        if !split {
            return None;
        }
        bodies.dedup();
        Some(bodies.into_iter().map(Rc::from).collect())
    }

    /// A macro whose body holds texts a join left is one of the bodies
    /// they spell where a test asks whether it is empty (`\ifx` with an
    /// empty macro, tex.web § 507, as LaTeX's list loops do): the test
    /// then splits per body, and each arm keeps its own.
    pub(crate) fn spread_joined_body(&mut self, t: Token) {
        let Some(sym) = t.cs() else { return };
        let Meaning::Macro(m) = self.env.meaning(sym) else { return };
        let Some(bodies) = self.spelled_bodies(&m.replacement_text) else { return };
        let may: Vec<Meaning> = bodies
            .into_iter()
            .map(|text| {
                Meaning::Macro(Rc::new(crate::engine::tex::MacroDef { replacement_text: text, ..(*m).clone() }))
            })
            .collect();
        if may.len() > 1 {
            self.refine_to(sym, &may);
        }
    }

    pub fn define(&mut self, name: Sym, meaning: Meaning, by: Sym, mode: DefMode, span: Span) -> NodeId {
        // A command that has defined something has read its arguments.
        self.finish_shape();
        // tex.web §§ 489-510: `\fi`, `\else` and `\or` close conditionals;
        // library code of a document that compiles never makes them
        // anything else. Here an approximation fed it the name: the path
        // is no run of the document.
        // The names themselves: a name `\let` to one may be redefined.
        if matches!(self.name(name), "fi" | "else" | "or")
            && !self.own_file(span.file)
            && self.cfg.compiles()
            && self.probe.is_none()
        {
            self.dropping = Some(format!("library code redefines \\{}", self.name(name)));
            self.dropping_possible = false;
        }
        if let Meaning::Register(kind, index) = &meaning {
            self.note_register_origin(*kind, *index);
        }
        // A name made `\relax` reads as undefined (`\@ifundefined`): a
        // reference to a missing label leaves its `\r@⟨key⟩` so (hyperref's
        // `\NR@@setref`), which declares no key.
        if meaning.prim() != Some(Primitive::Relax) {
            crate::analysis::observe::defined_name(self, name);
        }
        let spelled = self.name(name).to_string();
        crate::analysis::observe::version_record(self, &spelled, &meaning);
        crate::analysis::observe::color_def(self, &spelled, &meaning, by, span);
        crate::analysis::observe::list_item(self, &spelled, &meaning);
        if let Some(line) = self.source_extent(span) {
            self.out.graph.note_extent(span, line);
        }
        let prefixes = self.take_prefixes();
        let global = prefixes.global;
        let own_name = self.name_token.take().is_some_and(|t| {
            let named = match t.tok {
                Tok::Cs(sym) => sym == name,
                Tok::Chr(c, Catcode::Active) => self.active_sym(c) == name,
                _ => false,
            };
            named
                && self.own_file(t.span.file)
                && !self.carried.foreign_names.contains(&(name, t.span))
                && self.written_since(t.span, name)
        });
        let (redefines, relative) = match self.redefines_hint.take() {
            Some((hinted, before)) if hinted == name => before,
            _ => self.redefines(name),
        };
        let register = match &meaning {
            Meaning::Register(kind, _) => Some(*kind),
            _ => None,
        };
        let within = self.within.last().map(|(_, n)| *n);
        let node = self.out.graph.push(VertexTag::VariableDefinition, name, span, within, &self.cds);

        let switch = self.switch_of(&meaning, &spelled);
        let mac = meaning.as_macro().cloned();
        if let Some(m) = &mac {
            let body = self.out.graph.push(VertexTag::MacroDefinition, name, span, within, &self.cds);
            self.out.graph.edge(node, body, EdgeKind::DEFINED_BY);
            let replacement = m.replacement_text.clone();
            self.record_calls(name, &replacement);
            // What the body names, it depends on, whether or not it is ever
            // expanded.
            for token in replacement.iter() {
                let Tok::Cs(callee) = token.tok else { continue };
                let defs = self.env.link_defs(callee);
                self.link_mentions(body, callee, &defs);
            }
        }

        // `\renewcommand` and friends test that the name is already there
        // (latex.ltx, `\@ifundefined`), so they read the definition they
        // replace. `\def` and `\newcommand` do not.
        if mode == DefMode::Renew {
            let defs = self.env.link_defs(name);
            self.link_reads(node, name, &defs);
        }

        // A replacement text with unknown text in it is one of many.
        // So is one made on a path before it has met the others again.
        let certain = self.cds.is_empty()
            && !self.on_paths()
            && !self.after_maybe_end()
            && !mac.as_ref().is_some_and(|m| self.has_unknown(&m.replacement_text));
        let environment = (spelled == "@currenvir").then(|| crate::analysis::observe::current_environment(self));
        // One of several names was defined: each may now mean it. So may
        // each name typed text lists: its first token is one of them.
        let token = Token::new(Tok::Cs(name), span);
        let typed = self.typed_shape(token).map(|(_, _, cs)| cs).unwrap_or_default();
        let mut names: Vec<String> = spelled_names(&spelled).into_iter().flatten().map(str::to_string).collect();
        names.extend(typed.iter().map(|&cs| self.name(cs).to_string()));
        // A name over unknown digits stands for the names they spell: a lookup reads those.
        if spelled.contains(|c| crate::engine::tex::unknown_number_chars(c).is_some()) {
            names.extend(crate::engine::exec::number_spellings(&spelled));
        }
        for n in names {
            let sym = self.intern(&n);
            let b = self.env.slot(sym).cloned().unwrap_or_else(|| Binding::builtin(Meaning::Undefined));
            self.may_also(sym, b, &meaning, global);
        }
        let pattern = if name == self.unknown
            || name == self.unknown_digits
            || self.is_more_digits(name)
            || self.unknown_text_name(name)
        {
            Some((String::new(), String::new()))
        } else {
            self.name_pattern(name)
        };
        if pattern.as_ref().is_some_and(|(p, s)| p.is_empty() && s.is_empty()) {
            // Typed text of bounded length may spell names that have a
            // meaning: each may now mean this one too.
            let len = self.text_length(&[token]);
            let class = self.typed_shape(token).filter(|_| len.1.is_some()).map(|shape| shape.0);
            let reached = class.is_some_and(|class| self.may_reach("", "", class, len, &meaning, global));
            // Assumption: the name is a fresh one. It redefines no name
            // spelled out elsewhere and, unless reached above, none that has
            // a meaning; a lookup of unknown text stays unknown.
            let said = match reached {
                true => "names with a meaning it may spell may mean it now, any other is assumed new",
                false => "it is assumed to be a new name",
            };
            self.diagnose(
                Severity::Assumption,
                "unknown-name-defines-fresh",
                span,
                format!("a name built from unknown text was defined; {said}"),
            );
        } else if let Some((prefix, suffix)) = pattern {
            let digits = self.name_gap_is_digits(name);
            // Assumption past the bound: it redefines no name with a meaning.
            if !self.may_reach(&prefix, &suffix, self.name_gap_class(name), (0, None), &meaning, global) {
                let said = "past limits.text_names names it may spell, it is assumed to redefine none of them";
                self.diagnose(Severity::Assumption, "unknown-name-defines-fresh", span, said.into());
            }
            self.numbered_may_be(name, &meaning, |p, s| {
                (p.starts_with(prefix.as_str()) || prefix.starts_with(p))
                    && (s.ends_with(suffix.as_str()) || suffix.ends_with(s))
            });
            if self.name(name).contains(NAME_NUMBER) {
                let mut binding = Binding::new(meaning.clone(), node);
                binding.certain = false;
                self.env.set(name, binding, global);
                if !self.scratch.numbered.contains(&name) {
                    self.scratch.numbered.push(name);
                }
            }
            self.wild.add(prefix, suffix, digits, Some(meaning.clone()));
            self.widen_wild();
            self.diagnose(
                Severity::Imprecision,
                "unknown-name",
                span,
                "a name built from unknown text was defined; which one is not known".into(),
            );
        } else if !self.pinned.contains(&name) {
            self.numbered_may_be(name, &meaning, |p, s| {
                spelled.len() >= p.len() + s.len() && spelled.starts_with(p) && spelled.ends_with(s)
            });
            let mut binding = Binding::new(meaning, node);
            // An engine parameter's value stays with the parameter: latex.ltx
            // makes `\everypar` a `\newtoks` and sets the primitive through
            // `\tex_everypar:D` from then on.
            if let Some(old) = self.env.slot(name)
                && matches!(
                    old.meaning.prim(),
                    Some(
                        Primitive::IntegerParameter
                            | Primitive::DimenParameter
                            | Primitive::GlueParameter { .. }
                            | Primitive::TokensParameter
                    )
                )
            {
                binding.value = old.value.clone();
            }
            binding.certain = certain;
            binding.defs = self.def_sites(name, node).into();
            self.env.set(name, binding, global);
        }
        if let Some(outer) = environment {
            crate::analysis::observe::environment_opened(self, outer, span);
        }
        // A global definition made while expanding outlives the expansion,
        // which is the effect worth tracking.
        if let (true, Some(caller)) = (global, within) {
            self.out.graph.edge(node, caller, EdgeKind::SIDE_EFFECT_ON_CALL);
        }
        if let Some(call) = self.out.graph.reader {
            self.out.graph.made_by(node, call);
            // Placed at the file's call (see `register_def`), the definition
            // is that call's effect.
            if self.out.graph.vertex(call).is_some_and(|v| v.span.file == span.file && v.span != span) {
                self.out.graph.edge(node, call, EdgeKind::SIDE_EFFECT_ON_CALL);
            }
        }

        let shown = self.cfg.trace.then(|| self.meaning_text(name));
        self.record_with(Step::Define, name, span, || shown);
        // The fact's site is the defining command's even where it is shown
        // at the name: one command defining names handed from many places
        // stays one site, as the run's joins of its texts expect.
        let site = match self.def_command.take() {
            Some((place, command)) if place == span => command,
            _ => span,
        };
        let existing = self.definition_sites.get(&(site, name, self.package())).copied();
        if self.env.memo_recording() {
            self.memo_uses.push(calls::Use::Definition(site, name, self.package()));
        }
        // Kernel code re-run in a new environment (`\list`'s own `\def\@itemlabel{#1}`,
        // once per `\begin{itemize}`/`\begin{enumerate}`) hits the same site every time.
        // Without this, the first context seen there would be the only one `explain`
        // ever finds, so a context not already on record gets its own fact.
        let current_context = self.env_stack.clone();
        let context_is_new =
            existing.is_some_and(|i| self.context_is_new(i, name, span, self.package(), &current_context));
        // A package being cached records the fact it would have made even
        // where this run already has one for the site: a run that replays
        // it may not.
        if existing.is_none() || self.package_capture.is_some() || context_is_new {
            {
                // What LaTeX calls a counter is a count register in the
                // namespace `\value` reads (ltcounts), and a length is a
                // skip register (`\newlength` is `\newskip`).
                let counter = match register {
                    Some(crate::engine::tex::RegKind::Count) => {
                        let prefix = self.counter_namespace();
                        prefix.and_then(|p| self.name(name).strip_prefix(p.as_str()).map(str::to_string))
                    }
                    _ => None,
                };
                let (tag, subject) = match (register, counter) {
                    (_, Some(rest)) => ("counter", Some(self.intern(&rest))),
                    _ if switch.is_some() => ("switch", switch),
                    (Some(crate::engine::tex::RegKind::Skip), None) => ("length", None),
                    // clsguide § 4.5: `\DeclareOption{⟨option⟩}` stores the
                    // option's code as `\ds@⟨option⟩`, which `\ProcessOptions`
                    // runs.
                    _ if mac.is_some() && spelled.starts_with("ds@") && spelled.len() > 3 => {
                        ("option", Some(self.intern(&spelled[3..])))
                    }
                    _ => (self.env.meaning(by).prim().map_or("macro", category), None),
                };
                let (tag, subject) = match self.environment_half(&spelled, span) {
                    Some(base) if matches!(tag, "macro" | "alias") => ("environment", Some(base)),
                    _ => (tag, subject),
                };
                // Made by the command the file called: `\newcommand` runs
                // `\def` and `\newbool` runs `\newif`.
                let by = match self.file_call {
                    Some((call, at))
                        if call != name && at.file == span.file && self.env.meaning(call).as_macro().is_some() =>
                    {
                        call
                    }
                    _ => by,
                };
                let fact = Definition {
                    key: site,
                    name,
                    by,
                    tag,
                    subject,
                    mode,
                    span,
                    package: self.package(),
                    node,
                    mac: mac.clone(),
                    depth: self.env.group_level() as u16,
                    global,
                    redefines,
                    certain,
                    cds: self.cds.to_vec(),
                    context: Rc::from(current_context.as_slice()),
                    via: self.within.last().map(|(sym, _)| *sym),
                    spelled: own_name,
                    // A macro body stands before the call that runs it.
                    stated: self.file_call.is_some_and(|(_, at)| at == span) || self.after_file_call(span),
                };
                if let Some(capture) = &mut self.package_capture {
                    capture.log.definitions.push((fact.clone(), relative));
                }
                let declared = self.name(by);
                if fact.mac.is_none()
                    && self.name(name).len() > 2
                    && self.name(name).starts_with("if")
                    && (declared.starts_with("new") || declared.starts_with("provide"))
                    && self.project_file(span.file)
                {
                    self.carried.own_switches.insert(name);
                }
                if existing.is_none() {
                    // A site without a record holds one text for every path.
                    if self.on_paths() {
                        let key = mac.as_deref().map_or(0, site_key);
                        let runs = SiteRuns { runs: vec![(self.path_id, mac.clone(), key)], ..SiteRuns::default() };
                        self.scratch.site_texts.insert(self.out.facts.defs.len(), runs);
                    }
                    self.definition_sites.insert_mut((site, name, fact.package), self.out.facts.defs.len());
                    self.out.facts.defs.push(fact);
                } else if context_is_new {
                    self.out.facts.defs.push(fact);
                }
            }
        }
        // A new context got its own fact above. Else the site's fact holds
        // the text each path last gave it: a path running it again replaces
        // its own, another path's is an alternative (`one of`).
        if let Some(i) = existing
            && !context_is_new
        {
            let (id, had) = (self.path_id, self.out.facts.defs[i].mac.clone());
            let mac = match self.on_paths() {
                // Every run takes this path: its text replaces what the paths before gave.
                false => {
                    self.scratch.site_texts.remove(&i);
                    mac
                }
                true => {
                    let key = mac.as_deref().map_or(0, site_key);
                    if !self.scratch.site_texts.contains_key(&i) {
                        let runs = (self.site_members(had).into_iter())
                            .map(|d| (BEFORE_PATHS, d.clone(), d.as_deref().map_or(0, site_key)))
                            .collect();
                        self.scratch.site_texts.insert(i, SiteRuns { runs, ..SiteRuns::default() });
                    }
                    let site = self.scratch.site_texts.get_mut(&i).expect("recorded");
                    // One copy per text, spans and all: paths that ran the same code hold the same
                    // one, so the join below compares addresses, not texts, however many paths passed.
                    let held = |d: &Rc<MacroDef>| {
                        let known = site.runs.iter().filter(|r| r.2 == key).filter_map(|r| r.1.as_ref());
                        known.into_iter().find(|k| identical_text(k, d)).cloned()
                    };
                    let mac = mac.map(|d| held(&d).unwrap_or(d));
                    let was = match site.runs.iter_mut().find(|r| r.0 == id) {
                        Some(run) => Some(std::mem::replace(run, (id, mac.clone(), key)).1),
                        None => {
                            site.runs.push((id, mac.clone(), key));
                            None
                        }
                    };
                    // The path's text is the one it gave last: the join stands.
                    let stands = was.is_some_and(|was| match (&was, &mac) {
                        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                        (a, b) => a.is_none() && b.is_none(),
                    });
                    self.site_text(i, span, stands)
                }
            };
            crate::analysis::facts::Definition::rerun(&mut self.out.facts.defs, i, certain, mac);
        }
        // The kernel's own run defines nothing a document reports.
        if self.budget.is_none() {
            self.record_metadata(name);
        }
        node
    }

    /// The texts paths gave one definition site, as one: the text they
    /// share, else a one-of token of them, past `limits.meaning_set` or for
    /// differing parameters unknown text. Made with no effect on the run.
    /// `stands`: no path's text changed since the last join.
    fn site_text(&mut self, i: usize, span: Span, stands: bool) -> Option<Rc<MacroDef>> {
        let site = self.scratch.site_texts.get_mut(&i).expect("recorded");
        if let Some(mac) = site.result.clone().filter(|_| stands) {
            return mac;
        }
        let same = same_text_def;
        // Many paths hold few distinct texts: compare in full only texts whose keys are alike.
        let mut defs: Vec<Rc<MacroDef>> = Vec::new();
        let mut seen: crate::fixed::LookupMap<u64, Vec<usize>> = Default::default();
        for (_, d, key) in &site.runs {
            let Some(d) = d else { continue };
            let alike = seen.entry(*key).or_default();
            if !alike.iter().any(|&i| Rc::ptr_eq(&defs[i], d) || same(&defs[i], d)) {
                alike.push(defs.len());
                defs.push(d.clone());
            }
        }
        let every = site.runs.iter().all(|r| r.1.is_some());
        // The same distinct texts as last time, spans and all, join to the same text.
        let again = site.every == every
            && site.joined.len() == defs.len()
            && site.joined.iter().zip(&defs).all(|(a, b)| Rc::ptr_eq(a, b) || identical_text(a, b));
        match (again, &site.result) {
            (true, Some(result)) => result.clone(),
            _ => {
                let result = self.join_site_texts(&defs, every, span);
                let site = self.scratch.site_texts.get_mut(&i).expect("recorded");
                (site.joined, site.every, site.result) = (defs, every, Some(result.clone()));
                result
            }
        }
    }

    /// The texts a site's fact stands for: each of its one-of token's
    /// ([`Self::join_site_texts`]), else its own. A site whose record a load's end
    /// dropped starts from them.
    fn site_members(&self, mac: Option<Rc<MacroDef>>) -> Vec<Option<Rc<MacroDef>>> {
        let one_of = |d: &MacroDef| match &*d.replacement_text {
            [t] => self.site_one_ofs.get(&t.cs()?).cloned(),
            _ => None,
        };
        match mac.as_deref().and_then(|d| Some((d, one_of(d)?))) {
            // With this site's parameters: another site may have named the same texts.
            Some((joined, defs)) => (defs.iter())
                .map(|d| Some(Rc::new(MacroDef { replacement_text: d.replacement_text.clone(), ..joined.clone() })))
                .collect(),
            None => vec![mac],
        }
    }

    /// [`Self::site_text`]'s join of the distinct texts. The one-of token it
    /// names is kept apart from the run's bindings ([`Machine::site_one_ofs`]):
    /// bound now, a run's own one-of of the same texts would take its texts.
    fn join_site_texts(&mut self, defs: &[Rc<MacroDef>], every: bool, span: Span) -> Option<Rc<MacroDef>> {
        let last = match defs.len() {
            0 => return None,
            1 if every => return defs.last().cloned(),
            _ => defs.last().cloned().expect("not empty"),
        };
        let alike = every && defs.iter().all(|d| d.parameter_text == last.parameter_text);
        let sym = match alike && defs.len() <= usize::from(self.limits.meaning_set) {
            true => {
                // Named by its texts alone, without the class a run's one-of name
                // ends with ([`Self::one_of_sym`]): read from no state, met by no path.
                let mut ids: Vec<u128> =
                    defs.iter().map(|d| explore::text_hash(&d.replacement_text, |s| self.name(s).to_owned())).collect();
                ids.sort_unstable();
                let sym = self.intern(&format!("{UNKNOWN_NAME}{}{ids:x?}", explore::ONE_OF));
                if self.site_one_ofs.get(&sym).is_none() {
                    self.site_one_ofs.insert_mut(sym, Rc::from(defs));
                }
                sym
            }
            false => self.unknown,
        };
        let mac = MacroDef { replacement_text: Rc::from([Token::new(Tok::Cs(sym), span)]), ..(*last).clone() };
        Some(Rc::new(mac))
    }

    /// `\ref{k}` depends on `\label{k}`, wherever it is.
    fn link_cross_references(&mut self) {
        // `\cite{k}` depends on the `\bibitem{k}` that declares it.
        let declares = |kind| match kind {
            OccKind::Ref => Some(OccKind::Label),
            OccKind::Cite => Some(OccKind::BibItem),
            _ => None,
        };
        let mut labels: HashMap<(OccKind, &str), NodeId> = HashMap::default();
        for occurrence in &self.out.facts.occurrences {
            if matches!(occurrence.kind, OccKind::Label | OccKind::BibItem) {
                labels.entry((occurrence.kind, &occurrence.key)).or_insert(occurrence.node);
            }
        }
        let links: Vec<(NodeId, NodeId)> = self
            .out
            .facts
            .occurrences
            .iter()
            .filter_map(|o| {
                let target = labels.get(&(declares(o.kind)?, o.key.as_str()))?;
                Some((o.node, *target))
            })
            .collect();
        for (from, to) in links {
            self.out.graph.edge(from, to, EdgeKind::READS);
        }
    }

    /// Whether the expansion was written in the source macro's replacement
    /// text, not handed to it as an argument: its expansion reached this one.
    fn observe_call(&mut self, sym: Sym, span: Span) {
        let Some(source) = self.source.filter(|_| span != Span::default() && !self.building_kernel) else {
            return;
        };
        let meaning = self.env.meaning(source);
        if self.out.observed.has(source, sym) {
            return;
        }
        let written = match meaning {
            Meaning::Macro(m) => m.replacement_text.iter().any(|t| t.span == span && t.cs() == Some(sym)),
            _ => false,
        };
        if written {
            self.out.observed.add(source, sym);
        }
    }

    /// Calls a body makes through `\csname…\endcsname` of characters
    /// (`\csname lstlisting@\endcsname`), added at the run's end when every
    /// name is interned: only names the run left defined, so no name is made.
    /// A name the body defines (`\expandafter\def\csname…`) is no call.
    fn link_csname_calls(&mut self) {
        let prim = |m: &Self, t: &Token| t.cs().and_then(|cs| m.env.meaning(cs).prim());
        let mut edges = Vec::new();
        for &name in &self.out.calls.nodes {
            let Some(m) = self.env.meaning(name).as_macro().cloned() else { continue };
            let body = &m.replacement_text;
            for (i, token) in body.iter().enumerate() {
                if prim(self, token) != Some(Primitive::Csname) {
                    continue;
                }
                let defines = body[..i]
                    .iter()
                    .rev()
                    .find(|u| prim(self, u) != Some(Primitive::ExpandAfter))
                    .is_some_and(|u| matches!(prim(self, u), Some(Primitive::Def { .. } | Primitive::Let { .. })));
                let chars: Option<String> = body[i + 1..]
                    .iter()
                    .take_while(|u| prim(self, u) != Some(Primitive::Endcsname))
                    .map(|u| match u.tok {
                        Tok::Chr(c, _) => Some(c),
                        _ => None,
                    })
                    .collect();
                // A name with a meaning: one only numbered (by an earlier run's text) calls nothing.
                let callee = chars.filter(|_| !defines).and_then(|c| self.out.interner.lookup(&c));
                if let Some(callee) = callee.filter(|&c| self.env.is_defined(c)) {
                    edges.push((name, callee));
                }
            }
        }
        for (name, callee) in edges {
            self.out.calls.add(name, callee);
        }
    }

    fn record_calls(&mut self, name: Sym, body: &[Token]) {
        if self.building_kernel {
            return;
        }
        // A redefinition replaces what the name calls. Without clearing, a
        // scratch name the kernel reuses (`\reserved@a`, `\@gtempa`, ...)
        // would keep every callee any of its bodies ever had, inventing
        // cycles that `unguarded-recursion` and `recursion` report as real.
        self.out.calls.node(name);
        self.out.calls.clear(name);
        // What an earlier definition was seen to reach is not this one's.
        self.out.observed.clear(name);
        for token in body {
            if let Tok::Cs(callee) = token.tok {
                self.out.calls.add(name, callee);
            }
        }
    }

    /// A machine that starts where `analysis` ended, or at its
    /// `\begin{document}` with `preamble`, to run [`crate::analysis::probe`]s in:
    /// what it finds is not recorded anywhere, and `cfg` bounds it.
    pub fn sandbox(cfg: &'a Config, analysis: &Analysis, at: crate::analysis::probe::State) -> Option<Self> {
        use crate::analysis::probe::State;
        let (env, catcodes) = match (at, &analysis.preamble, &analysis.kernel) {
            (State::Preamble, Some(state), _) => (state.0.snapshot(), state.1.clone()),
            (State::Start, Some(state), Some(kernel)) => (kernel.snapshot(), state.1.clone()),
            (State::Preamble | State::Start, ..) => return None,
            (State::End, ..) => (analysis.env.snapshot(), analysis.catcodes.clone()),
        };
        let mut m = Machine::new(cfg, PathBuf::new());
        if let Some(started) = crate::analysis::probe::run_started() {
            m.started = started;
        }
        m.out.interner = analysis.interner.clone();
        m.out.files = analysis.files.clone();
        m.out.entry = analysis.entry.clone();
        m.out.document_depth = analysis.document_depth;
        m.env = env;
        m.catcodes = catcodes;
        m.dont_expand = m.out.interner.intern("\u{2}notexpanded:");
        m.par = m.out.interner.intern("par");
        m.end_template = m.out.interner.intern(END_TEMPLATE);
        m.unknown = m.out.interner.intern(crate::engine::tex::UNKNOWN_CS);
        m.unknown_digits = m.out.interner.intern("\u{2}unknown digits:");
        m.unknown_more = m.out.interner.intern("\u{2}unknown more digits:");
        m.typed_syms = None;
        m.typed_syms();
        m.kind_constants = Default::default();
        m.pseudo_file = m.out.interner.intern("\u{2}pseudo file:");
        m.output_sym = m.out.interner.intern("output");
        m.halted = false;
        m.out.steps = 0;
        // Nobody is there to answer, but a read from the terminal (a file
        // the probe named that does not exist) must not end the run.
        let mode = m.intern("interactionmode");
        m.env.set_value(mode, crate::engine::value::Value::Unknown, true);
        Some(m)
    }

    /// Runs `text` as a file of its own, with `@` a letter as while
    /// `\document` reads the `.aux` file, and returns the names it defined
    /// that are still defined. A line stopped by its budget leaves input,
    /// conditionals and groups behind. They are dropped, or every later line
    /// would run inside them. Frames go through `pop_frame`, which also
    /// stops counting their calls as open.
    pub fn run_line(&mut self, text: &str) -> Vec<String> {
        self.run_line_budget(text, self.cfg.limits.replay_steps)
    }

    /// [`Machine::run_line`] with its own step budget.
    pub fn run_line_budget(&mut self, text: &str, budget: u64) -> Vec<String> {
        let file = self.register_file("\u{2}line".into(), LoadKind::Input);
        let (input, conds, groups) = (self.input.len(), self.conds.len(), self.env.group_level());
        self.catcodes.set('@', Catcode::Letter);
        self.line_defined = Some(Vec::new());
        self.input.push(Frame::File {
            mouth: Rc::new(Mouth::new(text, file)),
            package: None,
            depth: 0,
            conds: 0,
            eof_seen: false,
            ends_at: None,
        });
        self.halted = false;
        self.out.exhausted = false;
        self.out.steps = 0;
        self.budget = Some(budget);
        self.run();
        self.budget = None;
        let defined = self.line_defined.take().unwrap_or_default();
        let defined: Vec<_> = defined
            .into_iter()
            .filter(|&sym| self.env.is_defined(sym))
            .map(|sym| self.out.interner.name(sym).to_string())
            .collect();
        while self.input.len() > input {
            self.pop_frame();
        }
        self.drop_conditionals(conds);
        while self.env.group_level() > groups {
            self.env.pop_group(&mut self.catcodes);
        }
        defined
    }

    /// Run `sym` on `text` read from a file of its own, until the main loop
    /// takes one of those characters itself or the input or budget ends.
    pub fn run_probe(&mut self, sym: Sym, text: &str) -> crate::analysis::probe::Watch {
        self.run_call(sym, &[], text)
    }

    /// Enters the document body once (a package's run ends in its preamble),
    /// with a budget a `\begin{document}` needs, and returns the state to
    /// start each [`Machine::call_from`] in.
    pub fn document_state(&mut self) -> (crate::engine::env::Env, CatcodeTable) {
        if self.out.interner.lookup("document").is_some_and(|d| self.env.is_defined(d)) {
            let budget = self.cfg.limits.replay_steps.max(self.cfg.limits.probe_steps.saturating_mul(20));
            self.run_line_budget("\\begin{document}", budget);
        }
        (self.env.snapshot(), self.catcodes.clone())
    }

    /// [`Machine::run_call`] from `state`, leaving no input behind for the next call.
    pub fn call_from(
        &mut self,
        state: &(crate::engine::env::Env, CatcodeTable),
        sym: Sym,
        args: &[Token],
    ) -> crate::analysis::probe::Watch {
        (self.env, self.catcodes) = (state.0.snapshot(), state.1.clone());
        let (input, conds) = (self.input.len(), self.conds.len());
        let watch = self.run_call(sym, args, ".");
        while self.input.len() > input {
            self.pop_frame();
        }
        self.drop_conditionals(conds);
        watch
    }

    /// [`Machine::run_probe`] with `args` read right after the name: a call
    /// whose arguments hold unknown text ([`Machine::braced_unknown`]).
    pub fn run_call(&mut self, sym: Sym, args: &[Token], text: &str) -> crate::analysis::probe::Watch {
        let file = self.register_file("\u{2}probe".into(), LoadKind::Input);
        // the call's own budget: what ran before (`\begin{document}`) is not its
        (self.out.steps, self.halted, self.out.exhausted) = (0, false, false);
        self.probe = Some(Box::new(crate::analysis::probe::Watch::new(file, sym)));
        self.input.push(Frame::File {
            mouth: Rc::new(Mouth::new(text, file)),
            package: None,
            depth: 0,
            conds: 0,
            eof_seen: false,
            ends_at: None,
        });
        let call = Token { tok: Tok::Cs(sym), span: Span::default() };
        self.push_tokens(std::iter::once(call).chain(args.iter().copied()).collect());
        self.run();
        let mut watch = *self.probe.take().expect("set above");
        watch.exhausted = watch.reached.is_none() && (self.halted || self.out.exhausted);
        watch.steps = self.out.steps;
        watch.switch = self.out.interner.lookup("ifP").is_some_and(|s| self.is_switch(s));
        let interner = &self.out.interner;
        let catcodes = &self.catcodes;
        let typable = |t: &Token| match t.tok {
            Tok::Chr(c, cat) => cat == Catcode::Space || catcodes.get(c) == cat,
            _ => true,
        };
        watch.render(|toks| toks.iter().all(typable).then(|| crate::engine::tex::detokenize(toks, interner)));
        watch
    }

    /// A probe run reached a prompt: the command read what its file has
    /// read so far, less what a lookahead gave back (§ 325), and the run
    /// ends there.
    pub(crate) fn probe_waits(&mut self) {
        let Some(file) = self.probe.as_ref().map(|w| w.file) else { return };
        let given = self.input.iter().filter_map(|f| if let Frame::Returned(ts) = f { Some(ts) } else { None });
        let given = given.flatten().filter(|t| t.span.file == file && self.recent_file_spans.contains(&t.span));
        let read = given
            .map(|t| t.span.col.saturating_sub(1) as usize)
            .min()
            .or_else(|| self.reading(file).map(|mouth| mouth.here().col.saturating_sub(1) as usize));
        if let Some(watch) = &mut self.probe {
            watch.reached = watch.reached.or(read);
        }
        self.halted = true;
    }

    /// Whether the main loop took a probe character straight from its file:
    /// the command being probed did not consume it.
    fn probe_reached(&mut self, token: Token) -> bool {
        let boxed = self.env.nest().is_some_and(|n| n.level);
        let Some(watch) = &mut self.probe else { return false };
        if token.span.file != watch.file || self.last_file != Some(watch.file) {
            return false;
        }
        watch.reached = Some(token.span.col.saturating_sub(1) as usize);
        watch.boxed = boxed;
        self.halted = true;
        true
    }

    /// What the build configuration and the source say about the run: its engine, magic
    /// comments, shell escape and kernel. One reader for a run and a [`Analysis::sketch`], so a
    /// build and its analysis choose the same engine.
    fn read_plugins(&mut self, source: &str, path: Option<&Path>) {
        self.out.plugins.read_build(&self.cfg, &self.out.project, path);
        if self.cfg.plugins.magic {
            self.out.plugins.read_magic(source, &self.cfg.magic);
        }
        self.out.plugins.read_shell_escape(&self.cfg, &self.out.project);
        self.out.plugins.read_kernel(&self.cfg, source);
    }

    /// A format installed from its bindings brings no definitions with it:
    /// what each kernel macro's replacement text names is read off again.
    fn replay_calls(&mut self) {
        for i in 0..self.out.interner.len() as u32 {
            if let Some(m) = self.env.meaning(Sym(i)).as_macro() {
                let body = m.replacement_text.clone();
                self.record_calls(Sym(i), &body);
            }
        }
    }

    pub fn run(&mut self) {
        // Resolved afresh: a sandbox runs once per written line.
        self.join_commands.clear();
        self.join_hooks.clear();
        let points = self.cfg.analysis.join_paths_at.clone();
        for point in points {
            if let Some(name) = point.command {
                let sym = self.intern(name.strip_prefix('\\').unwrap_or(&name));
                self.join_commands.push(sym);
            }
            if let Some(hook) = point.hook {
                let sym = self.intern(&format!("__hook {hook}"));
                self.join_hooks.push(sym);
            }
        }
        // Every run starts here, on whatever thread its caller has. The stack's backstop
        // counts from here ([`Machine::nested_out`]).
        crate::project::config::on_stack(self.cfg.limits.stack, || {
            let outer = std::mem::replace(&mut self.stack_base, stack_here());
            self.drive(Unit::Command, |_| false);
            self.stack_base = outer;
        });
        // Never silent: every path ended while a file was still being read,
        // with no fatal end and no budget hit.
        let open = self.input.iter().rev().find_map(|f| match f {
            Frame::File { mouth, .. } if !mouth.ending() => Some(mouth.here()),
            _ => None,
        });
        if self.cfg.verbose >= 2 && self.budget.is_none() {
            let mut lines: Vec<_> = self.guard.tally.iter().map(|(k, v)| (*v, *k)).collect();
            lines.sort_unstable_by(|a, b| b.cmp(a));
            for (steps, (file, line)) in lines.into_iter().take(20) {
                crate::util::progress::note!("satex: line steps {steps} at {}:{line}", self.out.short_name(file));
            }
            let mut sites: Vec<_> = self.guard.choices.iter().map(|(k, v)| (*v, *k)).collect();
            sites.sort_unstable_by(|a, b| b.cmp(a));
            for (choices, (file, line)) in sites.into_iter().take(20) {
                crate::util::progress::note!("satex: choices {choices} at {}:{line}", self.out.short_name(file));
            }
        }
        if self.cfg.verbose >= 4 {
            crate::util::progress::note!(
                "satex: run ended: halted {} exhausted {} levels {} open file {:?}",
                self.halted,
                self.out.exhausted,
                self.input.len(),
                open.map(|o| (o.file, o.line))
            );
        }
        if let Some(at) = open.filter(|_| !self.halted && !self.out.exhausted) {
            let span = Span { file: at.file, line: at.line, col: at.col };
            self.diagnose(
                Severity::Unsupported,
                "analysis-ended-early",
                span,
                "analysis ended early here: all paths were dropped before the input ended".into(),
            );
        }
    }

    /// Never silent: a project file an `\input`, `\include` or `\subfile`
    /// of the document's own files names, which exists but was never
    /// opened, is said where it is named.
    /// A document whose every path ran off its input without `\end`
    /// (`\bye`, `\end{document}`): TeX stops with "*** (job aborted, no
    /// legal \end found)" (tex.web § 360). A file that is no document of its
    /// own (a chapter, a package) ends that way by design.
    fn report_missing_end(&mut self, source: &str) {
        // only a kernel satex reads says how a document ends (ConTeXt's `\\stoptext` is not read)
        let read =
            self.out.plugins.kernel.source().is_some() || self.out.plugins.kernel == crate::plugins::Kernel::None;
        if self.job_ended
            || self.halted
            || self.out.exhausted
            || !read
            || !crate::plugins::discovery::is_document(source)
        {
            return;
        }
        let latex = self.out.plugins.kernel == crate::plugins::Kernel::Latex;
        let end = if latex { "`\\end{document}`" } else { "`\\bye`" };
        // A scan library code opened ran on past the end: the document's end
        // was read as its text, not run. That is the analysis' end. Never silent.
        if let Some(opener) = self.ran_off {
            let name = self.out.short_name(opener.file).to_string();
            self.diagnose(
                Severity::Unsupported,
                "analysis-ended-early",
                opener,
                format!(
                    "analysis ended early: a scan begun at {name}:{} read on to the end of the document, past its {end}",
                    opener.line
                ),
            );
            return;
        }
        // Text the guard skipped may have held the closers the end needed:
        // the analysis' end, not the document's.
        if let Some(skip) = self.out.facts.diagnostics.iter().find(|d| d.code == "stalled-line-skipped") {
            let (span, name) = (skip.span, self.out.short_name(skip.span.file).to_string());
            self.diagnose(
                Severity::Unsupported,
                "analysis-ended-early",
                span,
                format!(
                    "analysis ended early: text skipped at {name}:{} may have held what reaches the {end}",
                    span.line
                ),
            );
            return;
        }
        // Said already (all paths dropped): no second finding. Any other row
        // the run rests on (an approximated scan, unknown text run as a no-op,
        // which may be the end itself) leaves the missing end a possible one:
        // the linter's one rule says so ([`Diagnostic::rest`]).
        if self.out.facts.diagnostics.iter().any(|d| d.code == "analysis-ended-early") {
            return;
        }
        let (lines, last) = (source.lines().count().max(1) as u32, source.lines().last().unwrap_or_default());
        let span = Span { file: self.out.main_file, line: lines, col: last.chars().count() as u32 + 1 };
        self.diagnose(
            Severity::Warning,
            "missing-end",
            span,
            format!("the document ends without {end}: TeX stops with \"*** (job aborted, no legal \\end found)\""),
        );
    }

    fn report_unread_inputs(&mut self) {
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        // Read as input: a file `\openin` only tested (an older `\IfFileExists`) was not.
        let read: HashSet<PathBuf> = (self.out.facts.loads.iter())
            .filter(|l| l.status == LoadStatus::Read)
            .filter_map(|l| l.file)
            .chain([self.out.main_file])
            .filter_map(|f| self.out.files.get(usize::from(f)))
            .map(|f| real(Path::new(&f.path)))
            .collect();
        let main = self
            .out
            .files
            .get(usize::from(self.out.main_file))
            .map(|f| crate::project::paths::dir_of(Path::new(&f.path)));
        let Some(main) = main else { return };
        let mut unread = Vec::new();
        let mut only = false;
        for id in 0..self.out.files.len() {
            let Ok(file) = FileId::try_from(id) else { break };
            if !self.project_file(file) {
                continue;
            }
            let path = PathBuf::from(&self.out.files[id].path);
            let Some(text) = crate::project::overlay::peek(&path) else { continue };
            only |= text.lines().any(|l| l.split('%').next().is_some_and(|c| c.contains("\\includeonly")));
            let dirs = [crate::project::paths::dir_of(&path), main.clone()];
            for (n, line) in text.lines().enumerate() {
                let code = line
                    .char_indices()
                    .find(|&(i, c)| c == '%' && !line[..i].ends_with('\\'))
                    .map_or(line, |(i, _)| &line[..i]);
                for cmd in ["\\input{", "\\include{", "\\subfile{"] {
                    for (at, _) in code.match_indices(cmd) {
                        let Some(name) = code[at + cmd.len()..].split('}').next().map(str::trim) else { continue };
                        // `\\includeonly` leaves the others out on purpose.
                        if name.is_empty() || name.contains(['#', '\\']) || (cmd == "\\include{" && only) {
                            continue;
                        }
                        let names = [format!("{name}.tex"), name.to_string()];
                        let found =
                            dirs.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file());
                        let Some(found) = found else { continue };
                        if !read.contains(&real(&found)) {
                            let span = Span { file, line: n as u32 + 1, col: at as u32 + 1 };
                            unread.push((span, name.to_string()));
                        }
                    }
                }
            }
        }
        if self.cfg.verbose >= 4 {
            crate::util::progress::note!("satex: {} project inputs never read", unread.len());
        }
        for (span, name) in unread {
            self.diagnose(
                Severity::Unsupported,
                "file-not-read",
                span,
                format!("{name} exists but the analysis never read it: what it defines and typesets is missing"),
            );
        }
    }

    /// Whether the kernel format is being read: what it observes is not
    /// kept (only its meanings are), so per-token records can be skipped.
    pub(crate) fn reading_format(&self) -> bool {
        self.budget.is_some()
    }

    /// What a call site's repeat count is measured against: input read,
    /// or any assignment.  Only reading on is progress (tex.web § 366),
    /// but an assignment is what tells apart the many calls one site sees
    /// between two tokens of a file, which are not one loop.
    pub(super) fn site_progress(&self) -> u64 {
        self.source_progress ^ self.env.assignments.rotate_left(32)
    }

    /// `-vv` and `-vvv`: say where the run is, so a long one does not look
    /// like a hang.
    fn report_progress(&mut self) {
        // Progress shows regardless of `--verbose`: of the one-time caching
        // work, or else of the document. A written line replayed for what
        // it names is no part of that.
        if self.line_defined.is_some() {
            return;
        }
        // Steps jump by more than one (a replay, a summary): every 2048th
        // step on, not on its exact multiple, or the bar stands still.
        let steps = self.out.steps;
        let due = steps >= self.progress_next || self.progress_next > steps + 4096;
        if due {
            self.progress_next = steps + 2048;
            let probing = self.probe.as_ref().map(|w| w.sym);
            let (label, frame, phase) = match (self.format_progress, self.recording_package()) {
                (Some(frame), _) => (format!("caching {} kernel", self.out.plugins.engine.as_str()), frame, "format"),
                (None, Some((name, frame))) => (format!("caching {name}"), frame, "package"),
                (None, None) => {
                    let Some(frame) = self.input.iter().position(|f| matches!(f, Frame::File { .. })) else { return };
                    let phase = match probing {
                        Some(_) => "probe",
                        None if self.out.document_depth.is_some() => "document",
                        None => "preamble",
                    };
                    (String::new(), frame, phase)
                }
            };
            let caching = !label.is_empty();
            // The file read now, when it is another one than the bar's.
            let (file, line) = self.position();
            // A package's frame may be gone while its recording ends.
            let own = match self.input.get(frame) {
                Some(Frame::File { mouth, .. }) => self.out.short_name(mouth.here().file).to_string(),
                _ => String::new(),
            };
            let label = match (label.is_empty(), probing) {
                (false, _) => label,
                // A hover tries the command out on typed arguments to learn what it does.
                (true, Some(sym)) => format!("learning what \\{} does", self.name(sym)),
                (true, None) => format!("analyzing {own} ({})", self.phase()),
            };
            // A trial run reads no file of the document: no share of it is done.
            let (read, all) = match probing {
                Some(_) => (0, 0),
                // A cache build reads files inside files and data by `\read`: the progress layer sums them.
                None if caching => {
                    let mut open: Vec<_> = (self.input.iter().skip(frame))
                        .filter_map(|f| match f {
                            Frame::File { mouth, .. } => {
                                let (read, all) = mouth.read();
                                Some((self.out.files.get(mouth.file as usize)?.path.clone(), read, all))
                            }
                            _ => None,
                        })
                        .collect();
                    if let Some((stream, at, lines, _)) = self.carried.stream_read
                        && let Some(path) = self.carried.stream_paths.get(&stream)
                    {
                        open.push((path.clone(), at, lines));
                    }
                    crate::util::progress::share(&open)
                }
                None => self.frame_read(frame).unwrap_or((1, 1)),
            };
            // Past the last line there is no share left to show: the steps show it moving.
            let past = all > 0 && read >= all && probing.is_none();
            let (read, all) = if past { (0, 0) } else { (read, all) };
            let label = if past { format!("{label} · {} steps", compact_count(self.out.steps)) } else { label };
            let limit = self.cfg.limits.seconds;
            let clock = (limit > 0).then(|| (self.started.elapsed().saturating_sub(self.out.caching).as_secs(), limit));
            // Lines read so far: the furthest line seen in every file.
            for f in &self.input {
                if let Frame::File { mouth, .. } = f {
                    let here = mouth.here();
                    let seen = self.lines_seen.entry(here.file).or_default();
                    *seen = (*seen).max(here.line);
                }
            }
            // Data files read with `\read` count as read lines too.
            if let Some((stream, at, _, _)) = self.carried.stream_read
                && let Some(path) = self.carried.stream_paths.get(&stream)
            {
                let seen = self.stream_lines.entry(path.clone()).or_default();
                *seen = (*seen).max(at as u64);
            }
            let lines: u64 = self.lines_seen.values().map(|&l| u64::from(l)).sum::<u64>()
                + self.stream_lines.values().sum::<u64>()
                + self.cached_lines;
            let lines = (lines, self.cached_lines);
            // The innermost file, when it is another than the job's own.
            let inner = self.input.iter().rposition(|f| matches!(f, Frame::File { .. }));
            let elsewhere = !(file == own || file.is_empty()) && inner.is_some_and(|i| i != frame);
            let path = match inner.and_then(|i| self.input.get(i)) {
                Some(Frame::File { mouth, .. }) => {
                    self.out.files.get(mouth.here().file as usize).map(|f| f.path.clone())
                }
                _ => None,
            }
            .unwrap_or_default();
            let mut subs = Vec::new();
            if let Some((reached, total)) = inner.filter(|_| elsewhere).and_then(|i| self.frame_read(i)) {
                subs.push(crate::util::progress::Sub { file: file.clone(), path: path.clone(), line, reached, total });
            }
            // A data file read line by line with `\read`, while it is being read.
            if let Some((stream, at, total, step)) = self.carried.stream_read
                && self.out.steps.saturating_sub(step) < 1_000_000
                && let Some(full) = self.carried.stream_paths.get(&stream)
            {
                let name =
                    std::path::Path::new(full).file_name().map_or(full.clone(), |n| n.to_string_lossy().into_owned());
                subs.push(crate::util::progress::Sub {
                    file: name,
                    path: full.clone(),
                    line: at as u32,
                    reached: at,
                    total,
                });
            }
            crate::util::progress::tell(crate::util::progress::Status {
                text: label.clone(),
                phase: phase.into(),
                file: if file.starts_with('\u{2}') { String::new() } else { file.clone() },
                line: line.into(),
                files: (self.lines_seen.len() + self.stream_lines.len()) as u64,
                lines: lines.0,
                cached: lines.1,
                reached: read as u64,
                total: all as u64,
                ms: self.started.elapsed().as_millis() as u64,
                paths: self.waiting as u64 + 1,
                probe: probing.map(|sym| format!("\\{}", self.name(sym))).unwrap_or_default(),
                why: if probing.is_some() { crate::util::progress::why() } else { String::new() },
                ..Default::default()
            });
            let label = if subs.is_empty() && !file.is_empty() { format!("{label}:{line}") } else { label };
            let at = self.guard_key(self.position_span());
            let here = self.guard.lines.get(&at).map_or(0, |e| e.0);
            crate::util::progress::bar(&label, read, all, lines, (self.out.steps, here), clock, &subs);
        }
        let every = match self.cfg.verbose {
            0 | 1 => return,
            2 => 100_000,
            _ => 1_000,
        };
        if !self.out.steps.is_multiple_of(every) {
            return;
        }
        let (file, line) = self.position();
        let within: Vec<&str> = self.within.iter().rev().take(4).map(|(sym, _)| self.name(*sym)).collect();
        let paths = if self.waiting > 0 { format!(", {} paths waiting", self.waiting) } else { String::new() };
        crate::util::progress::note!(
            "satex: {} tokens, {} MB ({} MB live), at {file}:{line} in {}{paths}",
            self.out.steps,
            crate::analysis::budget::charged() >> 20,
            crate::analysis::budget::live() >> 20,
            within.join(" < ")
        );
    }

    /// How far into the file a construct that began at `span` has read.
    /// Only meaningful when the tokens really came from that file: arguments
    /// taken from an expansion say nothing about the source.
    pub(crate) fn source_extent(&self, span: Span) -> Option<u32> {
        if self.last_file != Some(span.file) {
            return None;
        }
        self.input
            .iter()
            .rev()
            .find_map(|frame| match frame {
                Frame::File { mouth, .. } => Some(mouth.here()),
                _ => None,
            })
            .filter(|here| here.file == span.file && here.line > span.line)
            .map(|here| here.line)
    }

    /// Whether a definition at the site of fact `i` is made in environments no recent fact
    /// of the name there is on record with: it then gets a fact of its own, read or served.
    fn context_is_new(&self, i: usize, name: Sym, span: Span, package: Option<Sym>, context: &[Sym]) -> bool {
        let defs = &self.out.facts.defs;
        defs[i].context.as_ref() != context
            && !defs
                .iter()
                .rev()
                .take(256)
                .any(|d| d.name == name && d.span == span && d.package == package && d.context.as_ref() == context)
    }

    /// Whether `file` is the document's own: the main file, or one beside
    /// it or below its directory.
    pub fn project_file(&self, file: FileId) -> bool {
        // What the run writes is listed in `written` only once it ends.
        let path = self.out.file_path(file);
        self.out.project_file(file) && !path.is_some_and(|p| self.outputs.keys().any(|name| p.ends_with(name)))
    }

    /// Notes the lines every file being read has read to their end so far.
    pub(crate) fn note_pending_lines(&mut self) {
        for i in 0..self.input.len() {
            if matches!(self.input.get(i), Some(Frame::File { mouth, .. }) if !mouth.lines.is_empty())
                && let Some(Frame::File { mouth, .. }) = self.input.get_mut(i)
            {
                note_lines(&mut self.out, &self.own_files, Rc::make_mut(mouth));
            }
        }
    }

    /// [`Machine::project_file`], asked once per file.
    pub(crate) fn own_file(&mut self, file: FileId) -> bool {
        let i = usize::from(file);
        if self.own_files.len() <= i {
            self.own_files.resize(i + 1, 0);
        }
        if self.own_files[i] == 0 {
            self.own_files[i] = if self.project_file(file) { 2 } else { 1 };
        }
        self.own_files[i] == 2
    }

    /// Where the file of `span` is being read, and the text from `span` to
    /// there: what the call at `span` has read of it so far.
    pub fn call_extent(&self, span: Span) -> Option<(Span, String)> {
        self.reading(span.file).map(|mouth| (mouth.here(), mouth.since(span.line, span.col)))
    }

    /// The innermost input level reading `file`.
    pub(crate) fn reading(&self, file: FileId) -> Option<&Mouth> {
        self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } if mouth.here().file == file => Some(&**mouth),
            _ => None,
        })
    }

    /// Where in the document the run is, for the progress bar: the preamble,
    /// the begin- or end-document hooks, or the body, and the environment
    /// it is in (`document · tikzpicture`).
    fn phase(&mut self) -> String {
        let hook = self.within.iter().rev().find_map(|(sym, _)| {
            let name = self.name(*sym);
            if name.contains("begindocument") || name == "@begindocumenthook" {
                Some("begin-document hooks")
            } else if name.contains("enddocument") || name == "@enddocumenthook" {
                Some("end-document hooks")
            } else {
                None
            }
        });
        let part = hook.unwrap_or(if self.out.document_depth.is_some() { "document" } else { "preamble" });
        // Peeked: what the progress bar shows is no read of the run. Logged, it entered kept
        // call effects and segments at whichever step the bar was drawn.
        let environment = self.out.interner.lookup("@currenvir").and_then(|sym| self.env.peek(sym.0));
        let environment = environment.and_then(|b| b.meaning.as_macro()).map(|m| m.replacement_text.clone());
        match environment.map(|text| self.text_of(&text)).filter(|e| e != "document" && !e.is_empty()) {
            Some(env) => format!("{part} · {env}"),
            None => part.to_string(),
        }
    }

    /// How much of its file input frame `i` has read, if it reads one.
    fn frame_read(&self, i: usize) -> Option<(usize, usize)> {
        match self.input.get(i)? {
            Frame::File { mouth, .. } => Some(mouth.read()),
            _ => None,
        }
    }

    /// The file and line the run is reading.
    fn position(&self) -> (String, u32) {
        for frame in self.input.iter().rev() {
            if let Frame::File { mouth, .. } = frame {
                let span = mouth.here();
                return (self.out.short_name(span.file).to_string(), span.line);
            }
        }
        (String::new(), 0)
    }

    /// One token as the main loop reads it, where a conditional may split the
    /// run into paths.
    pub fn command(&mut self) -> bool {
        self.command_level = true;
        self.scratch.approximations_at_command = self.scratch.approximations;
        self.step()
    }

    /// One token from the input.  Returns `false` at end of input or budget.
    pub fn step(&mut self) -> bool {
        // A scan that expands what makes it scan again (`\def\a{\number\a}`)
        // nests without end. TeX runs out of input stack there (tex.web § 321,
        // "TeX capacity exceeded"), and so does the run, at `limits.nesting`.
        if self.nested_out(self.step_depth) {
            // This is satex's own nesting bound, not the document's. The
            // expansion that nests too deeply is given up like a stalled loop,
            // and the run continues. Returning `false` ends this nested step,
            // so the caller one level up continues; staying at this depth
            // would give up again on every step.
            return false;
        }
        self.step_depth += 1;
        let stepped = self.step_once();
        self.step_depth -= 1;
        stepped
    }

    /// Where the innermost file being read stands.
    pub(crate) fn position_span(&self) -> Span {
        self.input
            .iter()
            .rev()
            .find_map(|frame| match frame {
                Frame::File { mouth, .. } => Some(mouth.here()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Records that limit `limits.<key>` cut the run at `at`. Once per key,
    /// with a count, so the run can say which limit to raise.
    pub(crate) fn limit_reached(&mut self, key: &'static str, at: Span) {
        if let Some(hit) = self.out.limits.iter_mut().find(|h| h.key == key) {
            hit.count += 1;
            return;
        }
        let value = self.cfg.limits.value(key).unwrap_or_default();
        self.out.limits.push(LimitHit { key, value, at, count: 1 });
        self.diagnose(
            Severity::Unsupported,
            "limit-reached",
            at,
            format!("limits.{key} ({value}) was reached; what it cut is not in this analysis"),
        );
    }

    /// Called before a cut pushes its `\unknown` over the token lists it kept.
    /// Those lists stay tainted until the file below them is read again.
    pub(crate) fn taint_after_cut(&mut self) {
        self.soften_call_recs();
        let file = self
            .input
            .iter()
            .rposition(|f| matches!(f, Frame::File { .. } | Frame::Pseudo { .. }))
            .map_or(0, |i| i + 1);
        self.cut_taint = Some(self.cut_taint.map_or(file, |t| t.min(file)));
    }

    /// Whether the input still holds token lists a cut left after its
    /// `\unknown` (see [`Machine::cut_taint`]).
    pub(crate) fn after_cut(&mut self) -> bool {
        match self.cut_taint {
            Some(floor)
                if self.input.len() > floor
                    && !matches!(self.input.last(), Some(Frame::File { .. } | Frame::Pseudo { .. })) =>
            {
                true
            }
            Some(_) => {
                self.cut_taint = None;
                false
            }
            None => false,
        }
    }

    /// A TeX error on a path that approximated nothing, or with a cause that
    /// is exact regardless (a name certainly undefined). Under
    /// `analysis.assume_compiles` the path is infeasible and dropped
    /// ([`Machine::explore`]).
    ///
    /// An error reached only after an approximation may not be real. It is a
    /// possible error, and its path is dropped the same way if another path is
    /// exact ([`Machine::explore`]). So what it left open (a group, a
    /// conditional, an argument scan that ran to its file's end) does not
    /// affect the paths without the error. If no path continues without an
    /// error, the dropped ones continue with TeX's recovery ([`Machine::settle`]).
    pub(crate) fn certain_error(&mut self, text: &str, exact: bool, span: Span) {
        if let Some(watch) = &mut self.probe {
            let certain =
                exact || (self.scratch.approximations == self.scratch.approximations_at_command && !self.approximated);
            watch.raised.push((text.to_string(), certain && !text.contains('\u{2}')));
        }
        if !self.halted
            && self.scan_stop.is_none()
            && !self.reading_format()
            && self.dropping.is_none()
            && self.may_refute(span)
        {
            let certain = exact
                || (self.scratch.approximations == self.scratch.approximations_at_command
                    && !self.approximated
                    && !self.read_outside
                    && !self.after_cut());
            // A message that prints unknown text was built from approximated state.
            let certain = certain && !text.contains('\u{2}');
            // Keep errors from the document's own text, possible or certain:
            // they are the ones to report and fix. Also keep certain errors
            // that library code raises while the document is read. Only
            // library code is assumed to compile.
            if certain && !self.reading_library() {
                return;
            }
            self.dropping_possible = !certain;
            self.dropping = Some(match certain {
                true => text.to_string(),
                false => {
                    format!("{} (the analysis approximated on the way: may not be TeX's)", shown_unknowns(text))
                }
            });
        }
    }

    /// The place an error or message is reported at: the command in the
    /// document's text that led to it, which may be inside the argument of
    /// the file call (a frame's body), else that call.
    pub(crate) fn raised_at(&self, span: Span) -> Span {
        let Some((_, call)) = self.file_call else { return span };
        // The latest of: the call, the document command it ran, and the document text it set.
        [self.project_site, self.typed_at]
            .into_iter()
            .flatten()
            .filter(|s| s.file == call.file && (s.line, s.col) > (call.line, call.col))
            .max_by_key(|s| (s.line, s.col))
            .unwrap_or(call)
    }

    /// Raises one of the engine's own errors, `text` as TeX prints it, at the
    /// document command that led to it, like `\errmessage`.
    fn tex_error(&mut self, text: &str, span: Span) {
        if let Some(watch) = &mut self.probe {
            let certain = self.scratch.approximations == self.scratch.approximations_at_command && !self.approximated;
            watch.raised.push((text.to_string(), certain && !text.contains('\u{2}')));
        }
        if self.probe.is_some() || self.halted {
            return;
        }
        let at = self.raised_at(span);
        self.note_raised(text, at);
        // Reported like `\errmessage` errors (`raised-error`).
        self.occurrence(OccKind::Message, text.to_string(), Some("errmessage".to_string()), at);
        self.count_error(at);
    }

    /// An engine error some concrete runs of this path raise and others do
    /// not (an interval whose members err only in part): a possible error.
    /// The path stays exact, its value covers both outcomes. Only for the
    /// document's own code on a path that did not approximate: library code
    /// over an approximated or decorrelated value would only say satex's gap.
    /// `span` is the erring command's token, so whose code it is: the file
    /// being read is the document's while any library macro runs from it.
    pub(crate) fn possible_tex_error(&mut self, text: &str, span: Span) {
        let tex_path = !self.approximated && self.scratch.approximations == self.scratch.approximations_at_command;
        if self.probe.is_some() || self.halted || self.scan_stop.is_some() || !tex_path || !self.own_file(span.file) {
            return;
        }
        let at = self.raised_at(span);
        if self.said_before(OccKind::Message, text, at).is_none() {
            let mut context = self.occurrence_context();
            context.certain = false;
            self.occurrence_in(OccKind::Message, text.to_string(), Some("errmessage".to_string()), at, &context);
        }
    }

    /// tex.web § 82 `error`: counts one more error. The count is per paragraph
    /// (§ 1096 clears it), and TeX ends the run at the hundredth. satex ends
    /// only the current expansion, like a stalled loop, and continues from the
    /// file. Errors caused by its own approximations must not end the analysis
    /// of a document TeX compiles, and a loop of real errors still ends.
    pub(crate) fn count_error(&mut self, at: Span) {
        if self.probe.is_some() || self.halted {
            return;
        }
        self.tex_errors += 1;
        if self.tex_errors == MAX_ERRORS {
            let text = "That makes 100 errors; please try again";
            self.note_raised(text, at);
            self.occurrence(OccKind::Message, text.to_string(), Some("errmessage".to_string()), at);
            self.diagnose(
                Severity::Warning,
                "too-many-errors",
                at,
                "That makes 100 errors; please try again: TeX would stop here (tex.web § 82); satex gives up the expansion and reads on".into(),
            );
            self.tex_errors = 0;
            // The give-up is no segment's effect: a load recorded to here is stored up to its
            // last checkpoint, and every run reads on to the hundredth error itself.
            self.spoil_recording("the hundredth error gave up the text");
            // The document's command keeps its closing code (`\\include`).
            self.give_up_lists(false, true, false);
        }
    }

    /// tex.web § 395: an argument ran into a `}` that closes a group it did
    /// not open. TeX reports "Argument of \x has an extra }", puts the
    /// brace back and inserts `\par` before it, and makes the call not
    /// `\long` (`long_state:=call`), so the `\par` ends it as a runaway
    /// (§ 396): the call is dropped, and `\par }` is read next.
    fn extra_right_brace(&mut self, t: Token) {
        self.unread(t);
        self.unread(Token::new(Tok::Cs(self.par), t.span));
        self.long_argument = false;
        let of = match self.scanner {
            Scanner::Matching(call) => format!(" of \\{}", self.name(call)),
            _ => String::new(),
        };
        self.diagnose(Severity::Warning, "extra-right-brace", t.span, format!("Argument{of} has an extra }}"));
    }

    /// An argument scan meets an unmatched `}` in text a cut left after its
    /// `\unknown` ([`Machine::after_cut`]). The summarized code may have taken
    /// the matching `{` as an argument, so this is not an engine error. As in
    /// TeX's recovery (§ 395), the call is dropped and `\par }` is read next,
    /// but no error is raised. The `}` is put back. What the scan read is
    /// returned as the argument, for [`Machine::loosen_lost_closers`].
    fn cut_right_brace(&mut self, at: Span, read: Vec<Token>) -> Vec<Token> {
        self.unread(Token::new(Tok::Cs(self.par), at));
        self.runaway = Runaway::Cut;
        self.diagnose(
            Severity::Imprecision,
            "argument-ends-in-unknown",
            at,
            "an argument ran into a `}` of text a cut left, which the code cut may have taken; the call is dropped"
                .into(),
        );
        read
    }

    /// A call dropped in text a cut left ([`Machine::cut_right_brace`]) took
    /// `dropped` with it. A `\fi` in it that closes a conditional opened below
    /// may be TeX's or the cut code's, so each such level may be closed or
    /// still open, and stands for any number (`many`).
    fn loosen_lost_closers(&mut self, arguments: &[Vec<Token>], delimiters: &[Tok], at: Span) {
        let (mut depth, mut lost) = (0usize, 0usize);
        for &tok in arguments.iter().flatten().map(|t| &t.tok).chain(delimiters) {
            match CondDepth::role(self.cond_prim(Token::new(tok, at))) {
                1 => depth += 1,
                2 if depth > 0 => depth -= 1,
                2 => lost += 1,
                _ => {}
            }
        }
        let n = self.conds.len();
        if lost == 0 || n == 0 {
            return;
        }
        let from = n - lost.min(n);
        for frame in &mut Rc::make_mut(&mut self.conds)[from..] {
            frame.many = true;
        }
        let opened = self.conds[from].at;
        let name = self.out.short_name(opened.file).to_string();
        self.diagnose(
            Severity::Assumption,
            "unbalanced-conditional",
            at,
            format!(
                "a call a cut dropped took {lost} `\\fi` of conditionals open around it, the outermost begun at {name}:{}; each may be closed or still open",
                opened.line
            ),
        );
    }

    /// tex.web § 94 `overflow`: "TeX capacity exceeded", which ends the run.
    pub(crate) fn halt_capacity(&mut self, what: &str) {
        if !self.halted {
            self.halted = true;
            self.out.exhausted = true;
            self.diagnose(
                Severity::Unsupported,
                "budget-exhausted",
                Span::default(),
                format!("analysis stopped: TeX capacity exceeded ({what})"),
            );
        }
    }

    fn step_once(&mut self) -> bool {
        if let Some((code, at)) = self.scratch.repeat_cut.take() {
            self.abandon_repeat(code, at);
        }
        if self.over_budget() {
            return false;
        }
        let command = std::mem::take(&mut self.command_level);
        if command && (self.package_capture.is_some() || !self.suspended.is_empty()) {
            self.unpeek_line();
        }
        if command && self.package_capture.is_some() {
            self.maybe_checkpoint();
        } else if command && !self.suspended.is_empty() {
            self.maybe_resume();
        }
        self.reading_command = command;
        let token = self.read(true);
        self.reading_command = false;
        let Some(token) = token else { return false };
        if command && self.run_directives(token) {
            return true;
        }
        self.out.heat_step(token.span);
        if self.probe_reached(token) {
            return false;
        }
        // tex.web § 358: behind a `\noexpand` marker an expandable token
        // acts as `\relax`, which does nothing.
        if self.read_noexpanded(token)
            && token.cs().or_else(|| self.active_cs(token)).is_some_and(|sym| self.expandable(sym))
        {
            return true;
        }
        // A command the main loop takes from a file is read on no call's
        // behalf, also in a file an expansion still running opened (`\input`).
        // A package's lines, and the library files they read, stay their load's.
        let input = |m: &mut Self, file: FileId| {
            m.own_file(file) && !m.out.files.get(usize::from(file)).is_some_and(|f| f.kind.is_package())
        };
        if command
            && self.last_file == Some(token.span.file)
            && (self.within.is_empty() || input(self, token.span.file))
        {
            self.out.graph.set_reader(None);
        }
        if self.last_file == Some(token.span.file) && token.cs().is_none() && self.own_file(token.span.file) {
            self.typed_at = Some(token.span);
        }
        if self.math_operand.is_some() && self.math_operand(token) {
            return true;
        }
        // Inline math whose size is followed holds only characters: any
        // other command may add atoms of unknown size.
        if self.mode.meets(crate::engine::mode::Modes::ANY_MATH) && self.natural.is_some() {
            let plain = match token.tok {
                Tok::Cs(sym) => self.adds_no_atom(sym),
                Tok::Chr(c, Catcode::Active) => {
                    let sym = self.active_sym(c);
                    self.adds_no_atom(sym)
                }
                _ => matches!(
                    self.category_of(token),
                    Some(
                        Catcode::Letter
                            | Catcode::Other
                            | Catcode::Space
                            | Catcode::Math
                            | Catcode::Begin
                            | Catcode::End
                    )
                ),
            };
            // A script is one character here: expansion, spaces and
            // `\relax` may come before it (tex.web §§ 404, 1151). A math
            // character given by name is that character (§ 1151).
            let script = self.natural.is_some_and(|n| n.script.is_some() || n.accent.is_some())
                && match token.tok {
                    // an implicit `{` opens a script group as `{` does (§ 1153)
                    Tok::Cs(sym) if self.category_of(token) != Some(Catcode::Begin) => {
                        !self.expandable(sym)
                            && self.env.meaning(sym) != Meaning::Primitive(crate::engine::builtins::Primitive::Relax)
                            && !self.script_transparent(sym)
                            && !self.names_math_char(sym)
                    }
                    // `{` opens a script group (`SCRIPT_GROUP` in `crate::engine::mode`).
                    _ => !matches!(
                        self.category_of(token),
                        Some(Catcode::Letter | Catcode::Other | Catcode::Space | Catcode::Begin)
                    ),
                };
            match self.category_of(token) {
                Some(c @ (Catcode::Sup | Catcode::Sub)) => {
                    if self.math_script(c == Catcode::Sup) {
                        let kind = if c == Catcode::Sup { "superscript" } else { "subscript" };
                        self.diagnose(Severity::Warning, "double-script", token.span, format!("Double {kind}"));
                    }
                }
                _ if !plain || script => *self.natural = None,
                _ => {}
            }
        }
        if self.mode.meets(crate::engine::mode::Modes::ANY_MATH)
            && let Some(c @ (Catcode::Sup | Catcode::Sub)) = self.category_of(token)
        {
            self.note_script(c == Catcode::Sup);
            self.await_math_operand(token.span);
        }
        match token.tok {
            Tok::Cs(sym) => {
                // A built name parts per meaning and goes on in this step:
                // given back, its paths would join at once, undoing it.
                // Letters in a paragraph: typed text of their class, one path.
                if command && self.characters_in_a_paragraph(token) {
                    let texts = self.one_of_members(token).unwrap_or_default();
                    // One letter or other character each (`\alphalph`'s letters): one
                    // character of unknown code, horizontal material that keeps the
                    // mode (tex.web § 1090). Typed text may be code, which may end the
                    // paragraph, and the next letter parted the paths by mode.
                    let one = |t: &Rc<[Token]>, cat: &[Catcode]| matches!(&t[..], [x] if matches!(x.tok, Tok::Chr(_, c) if cat.contains(&c)));
                    if texts.iter().all(|t| one(t, &[Catcode::Letter, Catcode::Other])) {
                        let tok = match texts.iter().all(|t| one(t, &[Catcode::Letter])) {
                            true => Tok::Chr(crate::engine::tex::UNKNOWN_LETTER, Catcode::Letter),
                            false => Tok::Chr(crate::engine::tex::UNKNOWN_OTHER, Catcode::Other),
                        };
                        self.unread(Token::new(tok, token.span));
                        return true;
                    }
                    let refs: Vec<&[Token]> = texts.iter().map(|t| &t[..]).collect();
                    let typed = self.unknown_text(Unk::Of(&refs), token.span);
                    self.unread(typed);
                    return true;
                }
                if command && !self.split_family(sym, token.span) && self.split_one_of(token) {
                    return true;
                }
                if command {
                    self.split_meaning(sym, token.span);
                }
                self.command_level = command
                    && matches!(self.env.meaning(sym).prim(), Some(Primitive::If(_) | Primitive::SkipCrossing { .. }));
                self.head_call = command;
                self.do_control_sequence(sym, token.span);
                self.command_level = false;
            }
            // tex.web § 344: an active character acts as the control sequence
            // of that single character, while staying a character token.
            Tok::Chr(c, Catcode::Active) => {
                let sym = self.active_sym(c);
                if command {
                    self.split_meaning(sym, token.span);
                }
                self.head_call = command;
                self.do_control_sequence(sym, token.span);
            }
            _ => self.do_character(token),
        }
        true
    }

    /// A character token that is not typeset material: the ones that open and
    /// close a group.  A control sequence `\let` to such a character comes
    /// here too (tex.web § 1063).
    fn do_character(&mut self, token: Token) {
        // tex.web § 1211 skips spaces after a prefix.
        if self.category_of(token) != Some(Catcode::Space) {
            self.drop_prefixes(None);
        }
        match self.category_of(token) {
            Some(Catcode::Begin) => {
                self.end_word();
                crate::analysis::observe::word_break(self);
                // tex.web § 785: a `{` between an `\halign`'s rows begins
                // a row, and its group is in that row's first cell.
                self.align_cell(false);
                self.open_group(GroupKind::Simple, token.span);
                self.record(Step::OpenGroup, Sym(0), token.span);
                self.simple_group_opened();
            }
            Some(Catcode::End) => {
                self.end_word();
                // A plain group in text sets nothing between its characters
                // and the next (`12{,}5`, the `{}` of `~`); the end of a
                // list's group or a math group does (`\sum_{i=1}^{N}`).
                let plain = self.env.group_kind() == Some(GroupKind::Simple)
                    && self.env.nest().is_none()
                    && !self.mode.meets(crate::engine::mode::Modes::ANY_MATH);
                match plain {
                    true => crate::analysis::observe::word_break(self),
                    false => crate::analysis::observe::text_break(self),
                }
                self.close_group(GroupKind::Simple, token);
                self.record(Step::CloseGroup, Sym(0), token.span);
            }
            Some(Catcode::Math) => {
                crate::analysis::observe::text_break(self);
                // tex.web § 785: so does a `$`.
                self.align_cell(false);
                self.math_shift_token(token)
            }
            // tex.web § 1128: an `&` with no alignment open is deleted.
            Some(Catcode::Tab) if !self.mode.is_empty() && !self.env.in_alignment() => {
                self.diagnose(
                    Severity::Warning,
                    "misplaced-tab",
                    token.span,
                    "an `&` stands where no alignment is open".into(),
                );
            }
            // tex.web § 785: an `&` ends a cell, and between rows begins one.
            Some(Catcode::Tab) => {
                if !self.template_cell_end(token, false) {
                    self.end_word();
                    self.align_cell(true);
                    self.template_next_cell(false, token.span);
                }
            }
            Some(Catcode::Sup | Catcode::Sub) if self.insert_dollar(token, None) => {}
            // tex.web § 1045: a `#` is illegal in every mode, and ignored
            Some(Catcode::Param) if !self.mode.is_empty() => {
                crate::analysis::observe::text_break(self);
                self.end_word();
                let modes = self.mode.names();
                let mode = if modes.len() == 1 { modes[0] } else { "this" };
                let msg = format!("You can't use `macro parameter character #' in {mode} mode");
                self.diagnose(Severity::Warning, "macro-parameter-character", token.span, msg);
            }
            // tex.web § 785: spaces between rows are skipped.
            Some(Catcode::Space) if self.between_rows() => {}
            // tex.web § 1043: a space in horizontal mode is glue; vertical
            // mode ignores it, so it sets nothing.
            Some(Catcode::Space) => {
                if !self.mode.within(crate::engine::mode::Modes::ANY_VERTICAL) {
                    self.note_text(' ', token.span);
                }
                let glue = self.mode.meets(crate::engine::mode::Modes::ANY_HORIZONTAL).then(|| self.space_glue(false));
                if self.packages.is_empty() {
                    // A space of zero glue sets nothing, whatever the mode.
                    let void = glue.is_some_and(|(_, spec)| spec == Some(crate::engine::value::Glue::default()));
                    let modes = self.out.facts.spaces.entry(token.span).or_default();
                    if !void {
                        *modes = modes.union(self.mode);
                    }
                }
                if let Some((width, spec)) = glue {
                    self.append_item(crate::engine::mode::Item::glue(width, spec));
                    if self.packages.is_empty() {
                        self.open_spaces.push(token.span);
                    }
                }
            }
            // tex.web § 1090: a letter or other character is horizontal
            // material.
            Some(Catcode::Letter | Catcode::Other) => {
                // tex.web § 1151: in math, a character of the active math code
                // is its active character
                let c = match token.tok {
                    Tok::Chr(c, _) => Some(c),
                    Tok::Cs(sym) => match self.env.meaning(sym) {
                        Meaning::Char(c, _) => Some(c),
                        _ => None,
                    },
                    Tok::Param(_) => None,
                };
                let engine = self.out.plugins.engine;
                if self.mode.within(crate::engine::mode::Modes::ANY_MATH)
                    && let Some(c) = c
                    && self
                        .char_code_known(crate::engine::builtins::CodeTable::Math, c)
                        .is_some_and(|code| crate::engine::builtins::math_code_is_active(code, engine))
                {
                    self.unread(Token::new(Tok::Chr(c, Catcode::Active), token.span));
                } else if !self.horizontal_material(token) {
                    if let Some(c) = self.typeset_code(token).and_then(char::from_u32) {
                        self.note_text(c, token.span);
                    }
                    match self.typeset_code(token) {
                        Some(c) => self.append_char(c),
                        None => self.append_item(crate::engine::mode::Item::Unknown),
                    }
                }
            }
            // A command whose meaning is unknown may do anything to the mode.
            None if token.cs().is_some_and(|sym| matches!(self.env.meaning(sym), Meaning::Unknown)) => {
                // Characters put no penalty on a list (§ 1090), but a math
                // shift among them may set a display (§ 1145).
                let breaks = match self.typed_text_of(token) {
                    Some((class, _)) if !class.meets(TextClass::CS) => {
                        class.meets(TextClass::OTHER) && self.display_may_force()
                    }
                    _ => true,
                };
                self.widen_mode(breaks);
            }
            _ => {
                crate::analysis::observe::text_break(self);
                self.end_word()
            }
        }
    }

    /// The code of a character token, or of the character a control
    /// sequence is `\let` to.
    fn typeset_code(&self, token: Token) -> Option<u32> {
        match token.tok {
            Tok::Chr(c, _) => Some(u32::from(c)),
            Tok::Cs(sym) => match self.env.meaning(sym) {
                Meaning::Char(c, _) => Some(u32::from(c)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Every collection the run appends to has a ceiling. The first one that
    /// is reached stops the analysis instead of growing the process.
    /// Trade precision for finishing, as the budget runs low (off by
    /// default): past `degrade_at_percent` of `limits.steps`, and again
    /// at each further third of what is left, every limit that only costs
    /// time is halved from what `cfg.limits` says (down to 1): paths and
    /// sets kept apart, choices per command, loop and recursion widening,
    /// call summaries and the fork and line budgets. So the work left per
    /// line shrinks as the budget does and the run converges instead of
    /// stopping. Every result stays an over-approximation: a lower limit
    /// only joins, widens or cuts sooner.
    fn degrade(&mut self, key: &'static str, used: u64) {
        let start = u64::from(self.limits.degrade_at_percent);
        if start >= 100 || used < start {
            return;
        }
        let stage = (1 + (used - start) * 3 / (100 - start)).min(3) as u8;
        if stage <= self.pressure {
            return;
        }
        self.pressure = stage;
        let base = &self.cfg.limits;
        let half = |n: u16| (n >> stage).max(1);
        let limits = &mut self.limits;
        limits.paths = half(base.paths);
        limits.alike = half(base.alike);
        limits.heads_apart = half(base.heads_apart);
        limits.choices = half(base.choices);
        limits.meaning_splits = base.meaning_splits >> stage;
        limits.widen_after = half(base.widen_after);
        limits.recursion_depth = half(base.recursion_depth);
        limits.call_summary_after = match base.call_summary_after {
            0 => 0,
            n => half(n),
        };
        limits.meaning_set = half(base.meaning_set);
        limits.value_set = half(base.value_set);
        limits.interval_set = half(base.interval_set);
        limits.join_arms = half(base.join_arms);
        // The budgets halve twice as fast: they bound work, not precision.
        limits.site_forks = match base.site_forks {
            0 => 0,
            n => (n >> (2 * stage)).max(1),
        };
        limits.line_steps = match base.line_steps {
            0 => 0,
            n => (n >> (2 * stage)).max(1),
        };
        limits.text_line_steps = match base.text_line_steps {
            0 => 0,
            n => (n >> (2 * stage)).max(1),
        };
        self.env.sets = set_limits(limits);
        // Reported when the run ends: a replayed command rolls back what it
        // diagnosed, and this must not be rolled back with it.
        if self.degraded_at.is_none() {
            self.degraded_at = Some((key, self.position_span()));
        }
    }

    /// The one place work besides reading tokens is paid: a driver
    /// iteration that read no token (a re-meet, a summary pass, a join, a
    /// resume) costs one step. So `limits.steps` bounds every loop.
    /// The map entries a join, compare or resume walks are paid too, to the
    /// line, so many paths waiting at one line cannot stall it.
    pub(super) fn charge(&mut self, mark: &mut u64) {
        if self.out.steps == *mark {
            self.out.steps += 1;
        }
        *mark = self.out.steps;
        self.walked += self.env.walked.take();
        if self.out.steps.wrapping_sub(self.checked_at) >= CHECK_INTERVAL
            || self.walked >= CHECK_INTERVAL.saturating_mul(self.walk_per_step())
            || self.out.steps >= self.cfg.limits.steps
            || crate::analysis::budget::over()
        {
            self.checked_at = self.out.steps;
            self.check_budget();
        }
    }

    /// The guard as if it had just checked. A read load is checked every `CHECK_INTERVAL`
    /// steps and a replayed one not at all, so where the next check falls, and with it where
    /// a line is cut, would depend on the cache: both start counting anew at the load's end.
    /// What is dropped (under one interval of steps, and the walks) was the load's own.
    fn settle_guard(&mut self) {
        (self.guard.step, self.checked_at, self.walked) = (self.out.steps, self.out.steps, 0);
        self.env.walked.take();
    }

    fn walk_per_step(&self) -> u64 {
        self.limits.walk_per_step.max(1)
    }

    pub(crate) fn over_budget(&mut self) -> bool {
        if self.halted {
            return true;
        }
        if self.out.steps < self.cfg.limits.steps && self.out.steps.wrapping_sub(self.checked_at) < CHECK_INTERVAL {
            return false;
        }
        self.checked_at = self.out.steps;
        self.check_budget()
    }

    pub(crate) fn check_budget(&mut self) -> bool {
        if self.halted {
            return true;
        }
        if crate::analysis::probe::preempted() || crate::analysis::probe::run_cancelled() {
            self.halted = true;
            self.out.exhausted = true;
            return true;
        }
        if self.guard_line() {
            return true;
        }
        // Degraded at a share of the steps only: seconds and memory differ
        // between runs, so they only stop the run, never steer it.
        if self.budget.is_none() {
            let used = u128::from(self.out.steps) * 100 / u128::from(self.cfg.limits.steps.max(1));
            self.degrade("steps", used.min(100) as u64);
        }
        // Sizes a region can grow and give back: past them the region is
        // cut as the guard cuts a line, and the run reads on.
        let limits = &self.cfg.limits;
        let size = [
            (self.input.len() >= limits.expansion_stack, "expansion_stack"),
            (self.held_tokens >= limits.held_tokens, "held_tokens"),
            (self.env.journal_len() >= limits.save_stack, "save_stack"),
        ]
        .into_iter()
        .find_map(|(over, key)| over.then_some(key));
        if let Some(key) = size {
            self.cut_region(key);
        }
        // A full graph only stops growing: the analysis goes on.
        if self.out.graph.full() && !self.graph_full_noted {
            self.graph_full_noted = true;
            let at = self.input.iter().rev().find_map(|f| match f {
                Frame::File { mouth, .. } => Some(mouth.here()),
                _ => None,
            });
            self.limit_reached("vertices", at.unwrap_or_default());
        }
        let facts = &self.out.facts;
        let used = facts.defs.len() + facts.expansions.len() + facts.occurrences.len();
        let max_steps = self.budget.unwrap_or(self.cfg.limits.steps);
        let (reason, key) = if self.out.steps >= max_steps {
            ("token budget", if self.budget.is_some() { "format_steps" } else { "steps" })
        } else if used >= self.cfg.limits.facts {
            ("fact budget", "facts")
        } else if self.cfg.limits.seconds > 0
            && (self.started.elapsed().saturating_sub(self.out.caching).as_secs() >= self.cfg.limits.seconds
                || CUT_NOW.get() && !self.reading_format())
        {
            ("time limit", "seconds")
        } else if self.cfg.limits.memory.as_u64() > 0
            && crate::analysis::budget::charged() as u64 >= self.cfg.limits.memory.as_u64()
        {
            ("memory limit", "memory")
        } else {
            return false;
        };
        self.halted = true;
        self.out.exhausted = true;
        let at = self.position_span();
        self.diagnose(
            Severity::Unsupported,
            "budget-exhausted",
            Span::default(),
            format!("analysis stopped: {reason} (limits.{key}) exceeded"),
        );
        self.limit_reached(key, at);
        true
    }

    /// Drops every token list being read, down to the file, and closes what
    /// their text opened ([`Machine::close_since`]). Their closers are dropped
    /// with them, so otherwise the file's next `}` or `\fi` would close one of
    /// their levels instead of its own (tex.web § 336 balances a file end the
    /// same way). With `own`, stop at the first list that still holds the
    /// document's text. With `called`, stop at the first list entered before
    /// the document's text was last read: a command the document called
    /// continues, so its closers and resets stay (`\include` resets
    /// `\@auxout`). Without `whole`, also at a library list holding tokens
    /// placed at the document's text beside its own. The list the cut command
    /// reads from always goes, since its rest is mid-command. Returns the
    /// groups and conditionals closed.
    fn give_up_lists(&mut self, own: bool, called: bool, whole: bool) -> (usize, usize) {
        let mut at = None;
        // The list the cut command read from is cut mid-command, so it always goes.
        let mut reading = true;
        loop {
            let pending = match self.input.last() {
                Some(Frame::Pseudo { .. }) if !own => Vec::new(),
                last => match last.and_then(list_files) {
                    Some(files) => files,
                    None => break,
                },
            };
            let mine = pending.iter().filter(|&&f| self.own_file(f)).count();
            if own && mine > 0 {
                break;
            }
            // A list below it that was entered before the document's text was
            // last read is a caller of that text (`\include` around a chapter):
            // it continues. A line-budget cut (`whole`) gives up the rest of the
            // command: a list entered since is part of it, also when it holds
            // document tokens (an argument, a map's items). Any other cut gives
            // up only the expansion it is in, so library code holding such
            // tokens (or the unknowns an earlier cut left there) continues, and
            // the command around it still runs its closers (a tagged graphic's
            // structure end).
            let entered = matches!(self.input.last(), Some(Frame::Tokens { at, .. }) if at.2 < self.doc_mark);
            let holds = !whole && mine > 0 && mine < pending.len();
            if called && !reading && (entered || holds) {
                break;
            }
            reading &= self.input.last().is_some_and(read_out);
            // tex.web § 1100: the output routine ends as a unit, and the code
            // that called the page builder continues.
            let output = matches!(self.input.last(), Some(Frame::Tokens { expanding: Some(s), upper: false, .. }) if *s == self.output_sym)
                && self.output_active();
            at = explore::lower(at, self.input.last());
            self.pop_frame();
            if output {
                break;
            }
        }
        self.mark_cut_scans();
        // Nothing dropped. The cut still left the expansions since the
        // document's last token unfinished, so only their writes become unknown.
        let Some(at) = at else {
            self.widen_since(self.doc_mark);
            return (0, 0);
        };
        // A cut leaves the groups its region opened open (`resync`).
        let closed = self.close_since(at, called);
        // What the dropped calls assigned and the closed groups left becomes
        // unknown; values the groups restored stay.
        self.widen_since(at.2);
        closed
    }

    /// Closes the conditionals above `at.0` and the groups opened after group
    /// `at.1`, as their closers would (tex.web §§ 281-283, 496). Restored
    /// values that were written after assignment `at.2` are widened
    /// ([`crate::engine::env::Env::close_since`]). Returns the groups and
    /// conditionals closed.
    pub(crate) fn close_since(&mut self, at: (usize, u64, u64), keep_many: bool) -> (usize, usize) {
        let conds = self.conds.len().saturating_sub(at.0);
        for _ in 0..conds {
            self.pop_conditional();
        }
        // A list's group restores the surrounding modes (tex.web § 1085). What
        // the dropped text would have added to the list is unknown.
        let span = self.position_span();
        let mut groups = 0;
        loop {
            let nest = self.env.nest();
            let syms = self.typed_syms();
            let typed = crate::engine::env::typed!(self, syms);
            let closed = self.env.close_since(at.1, at.2, keep_many, &mut self.catcodes, &typed);
            self.mint();
            if !closed {
                break;
            }
            self.group_dropped(nest, span);
            groups += 1;
        }
        (groups, conds)
    }

    /// A group closed without reading its closer. It restores the modes
    /// around its list, whose contents are unknown (tex.web § 1085), and an
    /// output routine ends with it, the rest of its list unread (§ 1100).
    pub(crate) fn group_dropped(&mut self, nest: Option<crate::engine::mode::Nest>, span: Span) {
        if let Some(n) = nest.filter(|n| n.code == Some(crate::engine::mode::group::OUTPUT)) {
            self.end_output(n, span);
        }
        if nest.is_some() {
            *self.natural = None;
            self.group_closed(nest, span);
        }
    }

    /// tex.web § 989 `output_active`: an output group is open (§§ 1025, 1100).
    /// Whether the page being made passed `\vsize` while pages break only where forced
    /// (`analysis.assume_forced_page_breaks`): it stands for several of TeX's pages, so what an
    /// output routine splits off to a page's height (a note column, an insert) is spread over
    /// them. The assumption then covers the split too: nothing is left over for a next page.
    /// Else a column of all the page's notes overflows, the class adds a page for the rest,
    /// and the next run places every note anew: the build never settles.
    pub(crate) fn page_holds_several(&self) -> bool {
        let text = &self.out.facts.text;
        let shipped = text.pages.len() as u32;
        self.cfg.analysis.assume_forced_page_breaks
            && self.output_active()
            && (text.fills.iter().any(|f| f.2 == shipped) || text.open_pages.contains(&shipped))
    }

    pub(crate) fn output_active(&self) -> bool {
        self.env.nests().flatten().any(|n| n.code == Some(crate::engine::mode::group::OUTPUT))
    }

    /// tex.web § 1100: the output routine ends as one unit. The rest of its
    /// list is flushed, and the conditionals it opened close with it, since a
    /// cut inside it may have dropped their `\fi`.
    pub(crate) fn end_output(&mut self, nest: crate::engine::mode::Nest, span: Span) {
        let sym = self.intern("output");
        let list = self.input.iter().rposition(|f| matches!(f, Frame::Tokens { expanding: Some(s), .. } if *s == sym));
        let outer = std::mem::replace(&mut self.ending_output, true);
        while list.is_some_and(|i| self.input.len() > i) {
            self.pop_frame();
        }
        self.ending_output = outer;
        if self.conds.len() > nest.conds as usize {
            while self.conds.len() > nest.conds as usize {
                self.pop_conditional();
            }
            self.diagnose(
                Severity::Assumption,
                "unbalanced-path",
                span,
                "the output routine ended inside conditionals it opened; they are assumed closed with it".into(),
            );
        }
    }

    /// Any value of `name`'s expl3 kind (`\l_x_fp` is an fp): the ends the
    /// kind's constants (`\c_zero_fp`, `\c_nan_fp`, ...) share around typed
    /// text of their middles' classes ([`crate::engine::env::ends_hull`]).
    /// `None` for other names or kinds whose constants share no ends.
    fn kind_shape(&mut self, name: Sym) -> Option<Vec<Token>> {
        if !self.cfg.analysis.assume_variable_kind_shape {
            return None;
        }
        let full = self.name(name);
        let rest = full.strip_prefix(['l', 'g', 'c']).and_then(|r| r.strip_prefix('_'))?;
        let kind = rest.rsplit_once('_')?.1;
        let kind = crate::analysis::roles::VarKind::ALL.into_iter().find(|k| k.as_str() == kind)?.as_str();
        let suffix = format!("_{kind}");
        let interner = &self.out.interner;
        let (seen, names) = &mut self.kind_constants;
        names.extend((*seen..interner.len() as u32).map(Sym).filter(|&s| interner.name(s).starts_with("c_")));
        *seen = interner.len() as u32;
        let constants: Vec<Rc<[Token]>> = (names.iter().copied())
            .filter(|&s| interner.name(s).ends_with(&suffix))
            .filter_map(|s| match self.env.meaning(s) {
                Meaning::Macro(d) if d.plain() => Some(d.replacement_text.clone()),
                _ => None,
            })
            .collect();
        let syms = self.typed_syms();
        let texts: Vec<&[Token]> = constants.iter().map(|t| &t[..]).collect();
        crate::engine::env::ends_hull(&texts, &crate::engine::env::typed!(self, syms))
    }

    /// A widened expl3 variable whose text lost its kind's shape
    /// ([`Machine::kind_shape`]) is assumed to hold a value of its kind, as
    /// only the module's functions write one (`variable-kind-shape`).
    fn shape_by_kind(&mut self, sym: Sym) {
        let Meaning::Macro(def) = self.env.meaning(sym) else { return };
        if !def.plain() {
            return;
        }
        let Some(shape) = self.kind_shape(sym) else { return };
        let (head, tail) = (shape.first().map(|t| t.tok), shape.last().map(|t| t.tok));
        let text = &def.replacement_text;
        if text.first().map(|t| t.tok) == head && text.last().map(|t| t.tok) == tail {
            return;
        }
        let shown = self.out.interner.cs(sym);
        self.diagnose(
            Severity::Assumption,
            "variable-kind-shape",
            self.position_span(),
            format!("{shown} was widened past its kind's shape; it is assumed to hold a value of its kind, as the module's functions write"),
        );
        let meaning = Meaning::Macro(Rc::new(MacroDef { replacement_text: shape.into(), ..(*def).clone() }));
        self.env.refine(sym, meaning, &[]);
    }

    /// Called when a scan begins: records the input depth, not counting used-up levels.
    pub(crate) fn scan_begin(&mut self) -> usize {
        let n = self.live_levels();
        self.scan_starts.push((n, false, self.read_at));
        self.scan_starts.len() - 1
    }

    /// Whether `analysis.assume_compiles` applies to a fault opened at
    /// `opener`. Only library code is assumed to compile, never the document's text.
    fn may_refute(&mut self, opener: Span) -> bool {
        self.cfg.compiles() && self.probe.is_none() && !self.keep_errors && !self.own_file(opener.file)
    }

    /// A fault opened by library code at `opener` (a runaway scan) on an arm
    /// over unknown text. Under `analysis.assume_compiles` the arm is refuted,
    /// whatever error it raised before: it is dropped while another path
    /// continues, or kept with TeX's recovery if it is the last. Each drop is
    /// reported (`assumed-compiles`). Returns whether it was refuted.
    pub(crate) fn refute_library_fault(&mut self, text: &str, opener: Span) -> bool {
        let unknown_arm = self.took_unknown_arm();
        self.refute_if(unknown_arm, text, opener)
    }

    /// [`Self::refute_library_fault`] on a path known to rest on an approximation.
    pub(crate) fn refute_if(&mut self, approximated: bool, text: &str, opener: Span) -> bool {
        let refuted = self.may_refute(opener) && approximated;
        if refuted {
            self.dropping = Some(text.to_string());
            self.dropping_possible = false;
            self.dropping_breaks = true;
        }
        refuted
    }

    /// A scan opened by library code at `at` ran to the end of the document's
    /// file. Refuted on an arm over unknown text, else a possible library
    /// error that [`Machine::certain_error`] judges.
    fn library_runaway(&mut self, text: &str, at: Span) {
        if !self.refute_library_fault(text, at) {
            self.certain_error(text, false, at);
            self.dropping_breaks |= self.dropping_possible;
        }
    }

    /// The input depth, not counting used-up levels.
    fn live_levels(&self) -> usize {
        self.input.len() - self.input.iter().rev().take_while(|f| read_out(f)).count()
    }

    /// The number of expansions left to read. A list that is part of a
    /// multi-list expansion ([`Frame::Tokens`] `upper`) counts with it.
    fn text_levels(&self) -> usize {
        let (mut n, mut live) = (0, false);
        for f in self.input.iter() {
            if !matches!(f, Frame::Tokens { upper: true, .. }) {
                n += usize::from(live);
                live = false;
            }
            live |= !read_out(f);
        }
        n + usize::from(live)
    }

    /// Called when a scan ends: whether a cut dropped the text it began in.
    /// Its reads then found the input ended, as at the budget, so it keeps
    /// what it read before the cut and the rest is unknown.
    pub(crate) fn scan_end(&mut self, id: usize) -> bool {
        let cut = self.scan_starts.get(id).is_some_and(|s| s.1);
        self.scan_starts.truncate(id);
        // The enclosing scans continue: their text is still there.
        self.scan_cut = self.scan_starts.iter().any(|s| s.1);
        if cut {
            let at = self.position_span();
            self.diagnose(
                Severity::Imprecision,
                "scan-cut-at-resync",
                at,
                "a scan that began in text the analysis gave up ends there; what it would have read is unknown".into(),
            );
        }
        cut
    }

    /// The scans that began in token lists a cut just dropped.
    pub(super) fn mark_cut_scans(&mut self) {
        let n = self.input.len();
        for s in &mut self.scan_starts {
            s.1 |= s.0 > n;
            self.scan_cut |= s.1;
        }
    }

    /// The note added to a diagnostic for what [`Machine::give_up_lists`] closed.
    fn closed_note((groups, closed): (usize, usize)) -> String {
        match (groups, closed) {
            (0, 0) => String::new(),
            (g, 0) => format!(", and the {g} group(s) it opened were closed"),
            (0, c) => format!(", and the {c} conditional(s) it opened were closed"),
            (g, c) => format!(", and the {g} group(s) and {c} conditional(s) it opened were closed"),
        }
    }

    /// The input stack index of the innermost file being read.
    pub(crate) fn file_level(&self) -> Option<usize> {
        self.input.iter().rposition(|f| matches!(f, Frame::File { .. } | Frame::Pseudo { .. }))
    }

    /// A possible `error` raised by library code on an approximated path, with
    /// no exact path beside it. TeX's recovery would continue into the caller's
    /// text. Instead the call is summarized: its pending lists are dropped down
    /// to the file or a list holding the document's text, what it assigned
    /// becomes unknown, and an unknown token stands for the rest.
    pub(crate) fn contain_fault(&mut self, error: &str, file: Option<usize>) {
        // None of the call's code is left to read (its file ended and its lists
        // are used up, apart from put-back tokens), so TeX's recovery is all there is.
        if self.file_level() < file {
            return;
        }
        let lists = self.input.iter().rev().take_while(|f| list_files(f).is_some());
        let pending =
            lists.filter(|f| matches!(f, Frame::Tokens { .. })).filter_map(list_files).find(|t| !t.is_empty());
        if pending.is_none_or(|files| files.into_iter().any(|f| self.own_file(f))) {
            return;
        }
        let span = self.position_span();
        let balanced = Self::closed_note(self.give_up_lists(true, false, false));
        self.diagnose(
            Severity::Imprecision,
            "fault-contained",
            span,
            format!(
                "library code raised `{}`, maybe only on approximated values; the call is summarized: what it assigned is unknown{balanced}",
                error.lines().next().unwrap_or_default()
            ),
        );
        self.approximated = true;
        self.taint_after_cut();
        let unknown = self.unknown_text(Unk::Any, span);
        self.push_tokens(Rc::from(vec![unknown]));
    }

    /// Whether a recursion that follows the document's own nesting is given up at `depth`
    /// levels: a step inside a scan ([`Machine::step`]), a quantity inside a quantity
    /// ([`Machine::internal_quantity`]). Then what the expansion assigned becomes unknown, its
    /// pending lists are dropped, and the run continues.
    /// `limits.nesting` decides, the same on every thread and build. The stack is the backstop
    /// for levels of unusual size and for what nests without a step (a loop's passes): a quarter
    /// of `limits.stack` used since the run began ([`crate::project::config::on_stack`] left half free).
    pub(crate) fn nested_out(&mut self, depth: u32) -> bool {
        let stack = self.stack_spent();
        if depth < self.cfg.limits.nesting && !stack {
            return false;
        }
        // How deep the package's load stood is no part of its cache's key.
        self.spoil_recording("an expansion nested too deeply");
        // A kernel without what the cut expansion defined is none, and reading on in it finds
        // unknown names at every turn: the format ends here, as at its step budget.
        self.halted |= self.building_kernel;
        let balanced = Self::closed_note(self.give_up_lists(false, true, false));
        if stack {
            self.stack_cut = true;
            self.limit_reached("stack", self.position_span());
            return true;
        }
        let (file, line) = self.position();
        self.diagnose(
            Severity::Unsupported,
            "nesting-widened",
            Span::default(),
            format!(
                "an expansion at {file}:{line} nested deeper than limits.nesting ({}); what it assigned is unknown{balanced}",
                self.cfg.limits.nesting
            ),
        );
        true
    }

    /// Drops the rest of the line at `at` and warns about it. Returns whether
    /// anything was left on the line.
    pub(crate) fn skip_line(&mut self, at: Span) -> bool {
        let Some(i) = self.input.iter().rposition(|f| matches!(f, Frame::File { .. })) else { return false };
        let Frame::File { mouth, .. } = &mut self.input[i] else { return false };
        if mouth.file != at.file {
            return false;
        }
        let Some((line, col)) = Rc::make_mut(mouth).skip_line() else { return false };
        let file = self.out.short_name(at.file).to_string();
        self.diagnose(
            Severity::Warning,
            "stalled-line-skipped",
            Span::new(at.file, line, col),
            format!("analysis was cut twice at {file}:{line}; the rest of the line from column {col} was not analyzed"),
        );
        true
    }

    fn guard_key(&self, at: Span) -> GuardKey {
        let (stream, line) = self.carried.stream_read.map_or((0, 0), |(s, l, ..)| (s, l));
        (at.file, at.line, stream, line)
    }

    /// LaTeX's own test: `\\@nodocument` is `\\relax` once the body began.
    pub(crate) fn in_preamble(&mut self) -> bool {
        let name = self.intern("@nodocument");
        matches!(self.env.observed_meaning(name), Meaning::Macro(_))
    }

    /// The termination guard. It runs on every check, whatever path, scan or
    /// replay the step is in. The steps since the last check are charged to
    /// the source line being read (and the line `\read` took last), summed
    /// over all paths. Past `limits.line_steps`, the expansion above the line
    /// is cut (skipped, and continued with an unknown token). Past it again,
    /// the rest of the line is skipped. A third time, or with no line left to
    /// skip, the run stops. A path parked on the line before a cut gets the
    /// cut when it runs again. Returns whether the run stopped.
    fn guard_line(&mut self) -> bool {
        self.walked += self.env.walked.take();
        let per = self.walk_per_step();
        let spent = self.out.steps.saturating_sub(self.guard.step) + self.walked / per;
        (self.guard.step, self.walked) = (self.out.steps, self.walked % per);
        let at = self.position_span();
        let key = self.guard_key(at);
        // The line of `\\begin{document}` still runs the end-of-preamble hooks.
        if self.guard.body.is_none() && at.file == self.out.main_file && !self.in_preamble() {
            self.guard.body = Some(key);
        }
        let limit = match (self.limits.line_steps, self.limits.text_line_steps) {
            (line, text) if text > 0 && line > 0 && self.guard.body.is_some_and(|b| b != key) => line.min(text),
            (line, _) => line,
        };
        if limit == 0 || self.budget.is_some() || self.halted {
            return false;
        }
        if self.cfg.verbose >= 2 {
            *self.guard.tally.entry((at.file, at.line)).or_default() += spent;
        }
        let entry = self.guard.lines.entry(key).or_default();
        entry.0 += spent;
        if entry.0 > self.guard.peak {
            let crossed = entry.0.ilog2() > self.guard.peak.max(1).ilog2();
            self.guard.peak = entry.0;
            if self.cfg.verbose >= 4 && crossed {
                crate::util::progress::note!("satex: line {at:?} took {} steps", entry.0);
            }
        }
        if self.guard_seen.line != key {
            self.guard_seen.line = key;
            self.guard_seen.level = entry.1;
        }
        let behind = self.guard_seen.level < entry.1;
        if !behind && entry.0 <= limit {
            return false;
        }
        if !behind {
            entry.0 = 0;
            entry.1 += 1;
        }
        let level = entry.1;
        self.guard_seen.level = level;
        let file = self.out.short_name(at.file).to_string();
        if !behind {
            self.limit_reached("line_steps", at);
        }
        if level == 1 && !behind {
            self.diagnose(
                Severity::Unsupported,
                "line-budget-cut",
                at,
                format!("analysis spent more than {limit} steps at {file}:{}; the expansion it was in was cut: what it assigned is unknown", at.line),
            );
        }
        let skipped = level >= 2 && self.skip_line(at);
        // The cut drops the lists, so a file with text left continues. A line
        // still stuck after `line_overruns` cuts ends the run: the hard bound.
        let stuck = !skipped && !self.input_left() || u32::from(level) >= self.limits.line_overruns;
        if !behind && level >= 2 && stuck {
            self.halted = true;
            self.out.exhausted = true;
            self.diagnose(
                Severity::Unsupported,
                "budget-exhausted",
                at,
                format!("analysis stopped: {file}:{} overran limits.line_steps after its rest was skipped", at.line),
            );
            return true;
        }
        self.guard_seen.budget = true;
        self.cut();
        false
    }

    /// The number of choices made at `site` while this source line is read,
    /// as [`Machine::hot_site`] counts them.
    pub(crate) fn site_forked(&self, site: Span) -> u32 {
        self.guard.forks.get(&(self.guard_key(self.position_span()), site)).copied().unwrap_or(0)
    }

    /// Counts a choice at `site`, per source line, over all paths and replays.
    /// Past `limits.site_forks` no path forks there again and the caller
    /// widens instead (an undecided conditional skips its arms and applies
    /// what they may do). Returns whether the limit is passed.
    pub(crate) fn hot_site(&mut self, site: Span) -> bool {
        // An undecided choice is decided by counts of the line, not by names read.
        self.env.memo_odd();
        if self.cfg.verbose >= 2 {
            *self.guard.choices.entry((site.file, site.line)).or_default() += 1;
        }
        let limit = self.limits.site_forks;
        // A choice inside a value scan may fork more, since its arms join where
        // the scan ends. A walker over unknown text forks per token, so even
        // there the count is bounded.
        let limit = if self.scanning > 0 { limit.saturating_mul(self.limits.scan_site_factor) } else { limit };
        if limit == 0 || self.budget.is_some() {
            return false;
        }
        let key = (self.guard_key(self.position_span()), site);
        let count = self.guard.forks.entry(key).or_default();
        *count = count.saturating_add(1);
        if *count <= limit {
            return false;
        }
        if *count == limit + 1 {
            let file = self.out.short_name(site.file).to_string();
            let at = self.position_span();
            self.diagnose(
                Severity::Imprecision,
                "site-forks-widened",
                site,
                format!(
                    "more than {limit} undecided choices were made at {file}:{} while line {} was read; later ones there are widened",
                    site.line, at.line
                ),
            );
        }
        true
    }

    /// Cuts the region past a size limit ([`Machine::cut`]) and reports it once.
    fn cut_region(&mut self, key: &'static str) {
        if !self.guard_seen.cut {
            let at = self.region.span;
            let file = self.out.short_name(at.file).to_string();
            self.diagnose(
                Severity::Imprecision,
                "region-skipped",
                at,
                format!("analysis skipped the rest of the expansion after {file}:{}: it passed limits.{key}; what it assigned is unknown", at.line),
            );
            self.limit_reached(key, at);
        }
        self.cut();
    }

    /// Unwinds to the main loop, which continues after an unknown token
    /// ([`Machine::resync`]). If called again before that, it resyncs right there.
    fn cut(&mut self) {
        if std::mem::replace(&mut self.guard_seen.cut, true) {
            self.resync();
        }
    }

    /// Cuts where the run is and continues right away ([`Machine::resync`]).
    pub(super) fn resync_now(&mut self) {
        self.guard_seen.cut = true;
        self.resync();
    }

    /// The main loop continues after a skipped region. What was assigned
    /// since the last source token becomes unknown, the remaining token lists
    /// are dropped down to the file, and categories changed since are either
    /// their old or new value. Changes the skipped rest would make are assumed
    /// not made.
    fn resync(&mut self) {
        self.guard_seen.call_cut = None;
        self.leak_call_recs();
        let output = self.output_active();
        // Groups the skipped expansion opened stand for any number of them
        // (P6), since its rest may close them or open more. Dropping the
        // lists leaves them open.
        let from = self.region.depth.min(self.env.depth());
        if self.env.depth() > from && !self.env.many_since(from) {
            self.diagnose(
                Severity::Assumption,
                "region-groups",
                self.region.span,
                "a skipped expansion opened groups of different kinds; they are closed as its rest might, and assumed not left open".to_string(),
            );
        }
        let whole = std::mem::take(&mut self.guard_seen.budget);
        self.give_up_lists(false, true, whole);
        // An output routine's text goes nowhere, so it gets no unknown token.
        if std::mem::take(&mut self.guard_seen.cut) && !(output && !self.output_active()) {
            let at = self.position_span();
            let unknown = self.unknown_text(Unk::Any, at);
            self.push_tokens(Rc::from(vec![unknown]));
        }
        // A category the skipped expansion changed is either its old value or
        // the one it set (P6): the rest of the expansion may or may not restore it.
        let changed = std::mem::take(&mut self.region.catcodes);
        for &(c, cat, may) in &changed {
            let now = self.catcodes.cats(c);
            self.catcodes.restore(c, cat, may);
            let cats = self.catcodes.cats(c) | now;
            self.set_catcode_may(c, cats);
        }
        if !changed.is_empty() {
            let chars: String = changed.iter().map(|r| r.0).collect();
            self.diagnose(
                Severity::Assumption,
                "region-catcodes",
                self.region.span,
                format!("a skipped expansion changed the category of {chars:?}; each is its old one or the one set, and later changes the cut skipped are assumed not made"),
            );
        }
        // Lines the skipped rest would write are unknown (P6). Adding a line of
        // unknown text to every file open for writing would make each later read
        // unknown, so instead this is an assumption and is reported.
        if !self.stream_files.is_empty() {
            self.diagnose(
                Severity::Assumption,
                "region-writes",
                self.region.span,
                "a skipped expansion may have written more to the files open for writing; that is assumed not done"
                    .to_string(),
            );
        }
    }

    /// A gap met `limits.repeat_failures` times at one place: said once.
    /// The loop it is in is bounded by the loop summaries, the stall cut
    /// and the region share, which keep a continuation.
    fn abandon_repeat(&mut self, code: &'static str, at: Span) {
        let file = self.out.short_name(at.file).to_string();
        self.diagnose(
            Severity::Unsupported,
            "repeated-failure",
            at,
            format!("{code} at {file}:{} was met {} times", at.line, self.cfg.limits.repeat_failures),
        );
    }

    /// Run a token list to completion, then return.
    pub fn run_tokens(&mut self, toks: Rc<[Token]>) {
        if toks.is_empty() {
            return;
        }
        self.input.push(Frame::Boundary);
        let base = self.input.len();
        self.push_tokens(toks);
        self.drive(Unit::Command, |m| m.input.len() <= base);
        while self.input.len() >= base {
            self.pop_frame();
        }
    }

    /// Whether the gullet expands this control sequence: TeX calls `expand`
    /// only for the commands above `max_command` (tex.web § 366).
    /// A command that puts nothing on a math list: an expansion, an
    /// assignment other than a math character, a prefix, `\relax`, a
    /// semi-simple group, a message or a deferred token.
    /// Before a script: what adds nothing to the list, so the script is
    /// still the next atom (whatsits, assignments, prefixes).
    fn script_transparent(&self, sym: Sym) -> bool {
        use crate::engine::builtins::{PdfOp, Primitive as P, Syntax};
        match self.env.meaning(sym) {
            Meaning::Primitive(
                P::Pdf(PdfOp::Literal | PdfOp::Special)
                | P::Command(Syntax::PdfColorStack | Syntax::Whatsit | Syntax::OpenOut | Syntax::CloseOut)
                | P::Prefix(_)
                | P::IgnoreSpaces
                | P::Write
                | P::Message { .. },
            ) => true,
            Meaning::Primitive(p) => crate::engine::builtins::assignment(p),
            Meaning::Register(kind, _) => {
                !matches!(kind, crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar)
            }
            _ => false,
        }
    }

    /// tex.web §§ 1151, 1158, 1163, 1165, 1176: a script, `\underline`, `\overline`,
    /// `\mathord` … `\mathinner`, `\radical` and `\mathaccent` take the next token
    /// as their operand ([`Machine::math_operand`]), also a library macro's
    /// (`\sqrt`'s `\radical`), whose operand the document may give.
    pub(crate) fn await_math_operand(&mut self, at: Span) {
        if self.mode.meets(crate::engine::mode::Modes::ANY_MATH) && !self.reading_format() {
            self.math_operand = Some(at);
        }
    }

    /// tex.web § 1151 `scan_math`: after expansion, spaces and `\relax`, the
    /// operand must be a character, a math character or a `{` (explicit or
    /// implicit). Anything else is "Missing { inserted" (§ 403): TeX reads it
    /// again inside the math group it opened, as this does. Where the token's
    /// meaning or the mode is undecided the error is possible, and the path,
    /// read on without the group, approximates. `true` when the group opened.
    fn math_operand(&mut self, token: Token) -> bool {
        let Some(at) = self.math_operand else { return false };
        let fits = match token.tok {
            Tok::Cs(sym) if self.is_unknown_marker(sym) => Some(None),
            Tok::Cs(sym) => self.operand_meaning(sym),
            Tok::Chr(c, Catcode::Active) => {
                let sym = self.active_sym(c);
                self.operand_meaning(sym)
            }
            Tok::Chr(crate::engine::tex::UNKNOWN_ANY, _) => Some(None),
            Tok::Param(_) => None,
            Tok::Chr(c, _) => match self.category_of(token) {
                Some(Catcode::Space) => None,
                Some(Catcode::Begin) => Some(Some(true)),
                Some(Catcode::Letter | Catcode::Other) => self.math_char_operand(c),
                Some(_) => Some(Some(false)),
                None => Some(None),
            },
        };
        let Some(fits) = fits else { return false };
        self.math_operand = None;
        let math = self.mode.within(crate::engine::mode::Modes::ANY_MATH);
        match fits {
            Some(true) => false,
            Some(false) if math => {
                self.diagnose(Severity::Warning, "missing-left-brace", token.span, "missing { inserted".into());
                self.unread(token);
                self.unread(Token::new(Tok::Chr('{', Catcode::Begin), token.span));
                true
            }
            _ => {
                self.possible_tex_error("Missing { inserted", at);
                self.diagnose(
                    Severity::Imprecision,
                    "math-operand-undecided",
                    at,
                    "the operand after this may be no character or `{`: TeX may insert a `{` here".into(),
                );
                false
            }
        }
    }

    /// What `sym`'s meaning is to `scan_math` ([`Machine::math_operand`]):
    /// `None` when skipped or expanded on the way, else whether it is an
    /// operand, `Some(None)` when its meanings disagree.
    fn operand_meaning(&mut self, sym: Sym) -> Option<Option<bool>> {
        use crate::engine::tex::RegKind;
        let of = |m: &mut Self, meaning: &Meaning| match meaning {
            Meaning::Undefined | Meaning::Primitive(Primitive::Relax) | Meaning::Char(_, Catcode::Space) => None,
            meaning if m.expandable_meaning(meaning) => None,
            Meaning::Char(_, Catcode::Begin)
            | Meaning::Register(RegKind::Char | RegKind::MathChar | RegKind::UMathChar, _) => Some(Some(true)),
            Meaning::Char(c, Catcode::Letter | Catcode::Other) => m.math_char_operand(*c),
            Meaning::Primitive(_) => {
                let name = m.name(m.env.identity(sym));
                Some(Some(matches!(
                    name,
                    "char" | "mathchar" | "delimiter" | "Umathchar" | "Umathcharnum" | "Udelimiter"
                )))
            }
            Meaning::Unknown => Some(None),
            _ => Some(Some(false)),
        };
        // A name with a meaning of its own is read with it ([`Machine::split_meaning`]).
        let meaning = self.env.meaning(sym);
        let may = self.env.slot(sym).and_then(|b| b.may.clone()).filter(|_| matches!(meaning, Meaning::Unknown));
        let Some(may) = may else { return of(self, &meaning) };
        let mut classes = may.iter().map(|m| of(self, m)).collect::<Vec<_>>();
        classes.sort();
        classes.dedup();
        match classes[..] {
            [one] => one,
            _ => Some(None),
        }
    }

    /// A letter or other character as an operand (§ 1151): a math character,
    /// unless its `\mathcode` is active, when its active character is read
    /// in its place and is the operand to judge (`None`), as the main loop
    /// does in math. An unknown code, or one active where the mode may not be
    /// math, is undecided.
    fn math_char_operand(&mut self, c: char) -> Option<Option<bool>> {
        let engine = self.out.plugins.engine;
        let math = self.mode.within(crate::engine::mode::Modes::ANY_MATH);
        match self.char_code_known(crate::engine::builtins::CodeTable::Math, c) {
            Some(code) if crate::engine::builtins::math_code_is_active(code, engine) => (!math).then_some(None),
            Some(_) => Some(Some(true)),
            None => Some(None),
        }
    }

    /// A `\mathchardef` constant, `\mathchar` or `\delimiter`: one math
    /// character, which `math_code_char` sets (tex.web § 1151).
    fn names_math_char(&self, sym: Sym) -> bool {
        matches!(self.env.meaning(sym), Meaning::Register(crate::engine::tex::RegKind::MathChar, _))
            || self.math_char_command(sym).is_some()
    }

    fn adds_no_atom(&self, sym: Sym) -> bool {
        use crate::engine::builtins::Primitive as P;
        match self.env.meaning(sym) {
            Meaning::Primitive(P::Register(
                crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar,
            )) => false,
            // A `\mathchardef` constant is one atom, which `math_code_char`
            // adds, and so are `\mathchar` and `\delimiter` in inline math.
            Meaning::Register(crate::engine::tex::RegKind::MathChar, _) => true,
            Meaning::Primitive(P::Command(crate::engine::builtins::Syntax::Number))
                if self.math_char_command(sym).is_some() || self.name(self.env.identity(sym)) == "mathaccent" =>
            {
                true
            }
            Meaning::Primitive(
                P::Prefix(_)
                | P::BeginGroup
                | P::EndGroup
                | P::Relax
                | P::Message { .. }
                | P::Defer(_)
                | P::IgnoreSpaces
                | P::Write,
            ) => true,
            // tex.web §§ 1275, 1285-1288: `\openin`, `\closein` and a case
            // change act at once and leave no node.
            Meaning::Primitive(P::OpenIn | P::CloseIn | P::CaseShift(_)) => true,
            // A type for the next atom, or limits on the last (tex.web §§ 1156, 1159), or a
            // fraction of the list so far, which `math_fraction` follows (§ 1181).
            Meaning::Primitive(P::Command(
                crate::engine::builtins::Syntax::MathComp(_)
                | crate::engine::builtins::Syntax::Limits
                | crate::engine::builtins::Syntax::Fraction { .. },
            )) => true,
            // Glue and kerns, `\mskip` and `\mkern` in math units, are no
            // atoms: `append_item` adds their width (tex.web §§ 732, 761).
            // A penalty is none either and has no width (§ 730).
            // `\unskip`, `\unkern` and `\unpenalty` take an item away or
            // nothing, which `remove_item` follows (tex.web § 1105).
            Meaning::Primitive(
                P::Typeset(
                    crate::engine::builtins::Typeset::Glue
                    | crate::engine::builtins::Typeset::Dimen
                    | crate::engine::builtins::Typeset::Number
                    | crate::engine::builtins::Typeset::Plain,
                )
                | P::Mode(crate::engine::builtins::ModeCmd::Horizontal(
                    crate::engine::builtins::Material::Glue | crate::engine::builtins::Material::Space,
                )),
            ) => true,
            // A whatsit is no atom and has no size (tex.web § 730).
            Meaning::Primitive(
                P::Pdf(
                    crate::engine::builtins::PdfOp::Literal
                    | crate::engine::builtins::PdfOp::Special
                    | crate::engine::builtins::PdfOp::Object
                    | crate::engine::builtins::PdfOp::Resources,
                )
                | P::Command(
                    crate::engine::builtins::Syntax::PdfColorStack
                    | crate::engine::builtins::Syntax::PdfStartLink
                    | crate::engine::builtins::Syntax::Whatsit
                    | crate::engine::builtins::Syntax::NonScript
                    | crate::engine::builtins::Syntax::OpenOut
                    | crate::engine::builtins::Syntax::CloseOut,
                ),
            ) => true,
            // `\leavevmode`'s `\unhbox` of a void box adds nothing; any
            // other unpacking in math loses the size where it runs (§ 1110).
            Meaning::Primitive(P::Mode(crate::engine::builtins::ModeCmd::Horizontal(
                crate::engine::builtins::Material::Unpackage { .. },
            ))) => true,
            // A style node, and a choice of lists the style picks, which
            // `mode_command` follows (tex.web §§ 731, 1171-1174); an equation
            // number, a formula of its own (§ 1142).
            Meaning::Primitive(P::Mode(
                crate::engine::builtins::ModeCmd::MathStyle(_)
                | crate::engine::builtins::ModeCmd::MathChoice
                | crate::engine::builtins::ModeCmd::EqNo
                | crate::engine::builtins::ModeCmd::LeftRight { .. },
            )) => true,
            // A box is an ordinary atom, whose size `append_item` adds, also
            // raised or lowered (tex.web § 1076).
            Meaning::Primitive(P::Mode(
                crate::engine::builtins::ModeCmd::Box(
                    crate::engine::builtins::BoxCmd::HBox
                    | crate::engine::builtins::BoxCmd::VBox
                    | crate::engine::builtins::BoxCmd::VTop
                    | crate::engine::builtins::BoxCmd::VCenter,
                )
                | crate::engine::builtins::ModeCmd::Shift { vertical: true },
            )) => true,
            // What puts nothing on any list puts none on a math list: a font's settings
            // (`\pdfnobuiltintounicode`, `\pdffontattr`, `\pdffontexpand`; pdfTeX manual).
            Meaning::Primitive(p) => {
                crate::engine::builtins::expandable(p)
                    || crate::engine::builtins::assignment(p)
                    || self.appends_nothing(p)
            }
            Meaning::Register(kind, _) => {
                !matches!(kind, crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar)
            }
            // tex.web § 370: an undefined name is an error and adds nothing.
            Meaning::Undefined => !self.may_be_defined(sym),
            // An implicit brace, `$` or space acts as the character it was
            // `\let` to (§ 1063): `\bgroup` opens a math group as `{` does.
            Meaning::Char(_, Catcode::Begin | Catcode::End | Catcode::Math | Catcode::Space) => true,
            meaning => self.expandable_meaning(&meaning),
        }
    }

    /// Whether `sym` has one known meaning, and one that does not expand.
    fn one_unexpandable(&self, sym: Sym) -> bool {
        self.env.slot(sym).is_some_and(|b| {
            b.may.is_none()
                && !matches!(b.meaning, Meaning::Unknown | Meaning::Undefined)
                && !self.expandable_meaning(&b.meaning)
        })
    }

    pub fn expandable(&self, sym: Sym) -> bool {
        self.expandable_meaning(&self.env.meaning(sym))
    }

    /// The meaning an active character carries (tex.web § 344).  Active
    /// characters have their own region of the table of equivalents
    /// (tex.web § 222, `active_base`), apart from the control symbol of the
    /// same character: `~` and `\~` are two meanings, and `\csname ~\endcsname`
    /// is the control symbol.
    pub fn active_sym(&mut self, c: char) -> Sym {
        self.intern(&format!("{}{c}", crate::engine::tex::ACTIVE))
    }

    pub fn active_cs(&mut self, token: Token) -> Option<Sym> {
        match token.tok {
            Tok::Chr(c, Catcode::Active) => Some(self.active_sym(c)),
            _ => None,
        }
    }

    /// The same test on a meaning already in hand.
    /// A name a join left only meanings that never expand (a font or
    /// `\relax`): expanding reads it as itself.
    pub(crate) fn joined_unexpandable(&self, sym: Sym) -> bool {
        self.env.slot(sym).filter(|b| matches!(b.meaning, Meaning::Unknown)).and_then(|b| b.may.as_ref()).is_some_and(
            |may| {
                may.iter().all(|m| !matches!(m, Meaning::Unknown | Meaning::Undefined) && !self.expandable_meaning(m))
            },
        )
    }

    /// tex.web § 358: behind `\noexpand`'s marker a token whose command is
    /// past `max_command` reads as `relax`: every expandable meaning and
    /// `undefined_cs` (`max_command + 1`).
    pub fn relax_when_noexpanded(&self, meaning: &Meaning) -> bool {
        matches!(meaning, Meaning::Undefined) || self.expandable_meaning(meaning)
    }

    pub fn expandable_meaning(&self, meaning: &Meaning) -> bool {
        match meaning {
            Meaning::Macro(_) => true,
            Meaning::Primitive(p) => crate::engine::builtins::expandable(*p),
            _ => false,
        }
    }

    /// tex.web § 477: `\edef`'s body is read fully expanded; unexpandable tokens are
    /// kept, `\noexpand` passes the next token through unchanged (§ 369), and
    /// e-TeX's `\protected` macros are copied, not expanded. tex.web § 478: appended
    /// tokens are stored without inspection; a `#` among them is doubled so a later
    /// parameter scan reads it back as one character.
    fn store_literally(&mut self, out: &mut Vec<Token>, tokens: Vec<Token>) {
        if self.def_body_depth != Some(self.edef_depth) {
            out.extend(tokens);
            return;
        }
        for t in tokens {
            if t.is_cat(Catcode::Param) {
                out.push(t);
            }
            out.push(t);
        }
    }

    pub fn expand_tokens(&mut self, toks: Rc<[Token]>) -> Vec<Token> {
        if toks.is_empty() {
            return Vec::new();
        }
        let gaps = self.gaps_raised;
        let at = toks[0].span;
        self.edef_depth += 1;
        let depth = self.edef_depth;
        self.input.push(Frame::Boundary);
        let base = self.input.len();
        self.push_tokens(toks);
        let out = match self.cfg.arm_joins {
            true => self.scan_as_paths(Unit::Expand),
            false => {
                let mut out = Vec::new();
                while out.len() < self.cfg.limits.expansion_tokens {
                    let Some(token) = self.read(false) else { break };
                    if !self.expand_into(token, &mut out) {
                        break;
                    }
                }
                out
            }
        };
        while self.input.len() >= base {
            self.pop_frame();
        }
        self.edef_depth -= 1;
        if self.ran_into_gap(gaps, depth) {
            return vec![self.unknown_text(Unk::Any, at)];
        }
        out
    }

    /// Run an expanding scan as paths: one token per run of
    /// [`Machine::drive`], what it made so far on the path ([`Accum`]), so
    /// the arms of a choice inside it join where they meet again.
    fn scan_as_paths(&mut self, unit: Unit) -> Vec<Token> {
        let acc = self.scan_paths(unit, Accum::default());
        self.settle_paired(acc.to_vec(), &acc.paired)
    }

    /// Text holding the expansions of names a join left paired (`Corr` in
    /// [`crate::engine::env`]): each made on its own, they would pair
    /// arms no run has. Where every arm gives the same text, with each
    /// such name's inert text (it would expand no further) in its place,
    /// that text. Else each name stays its own one-of token.
    pub(crate) fn settle_paired(&mut self, text: Vec<Token>, links: &[(usize, Sym, Tok)]) -> Vec<Token> {
        let inert = |m: &Self, t: &Token| match t.tok {
            Tok::Cs(s) => !matches!(m.env.meaning(s), Meaning::Unknown | Meaning::Undefined) && !m.expandable(s),
            Tok::Chr(_, c) => c != Catcode::Active,
            _ => false,
        };
        // An arm's text, if inert and one the token made at `tok` holds:
        // a name written during the scan has other arms.
        let plain = |m: &Self, b: &Option<Binding>, tok: Tok| {
            let d = b.as_ref()?.meaning.as_macro()?;
            let Tok::Cs(made) = tok else { return None };
            let made = m.env.slot(made)?.may.as_ref()?;
            let held = made
                .iter()
                .any(|x| x.as_macro().is_some_and(|x| explore::same_text(&x.replacement_text, &d.replacement_text)));
            (held
                && d.parameter_text.items.is_empty()
                && !d.parameter_text.brace_end
                && d.replacement_text.iter().all(|t| inert(m, t)))
            .then(|| d.replacement_text.clone())
        };
        let cols: Vec<(usize, Vec<Rc<[Token]>>)> = links
            .iter()
            .filter(|&&(at, _, tok)| text.get(at).is_some_and(|t| t.tok == tok))
            .filter_map(|&(at, sym, tok)| {
                let arms = self.env.arms(sym).iter().map(|b| plain(self, b, tok)).collect::<Option<Vec<_>>>()?;
                (!arms.is_empty()).then_some((at, arms))
            })
            .collect();
        let body = |k: usize| -> Vec<Token> {
            let at = |i| cols.iter().find(|c| c.0 == i).map(|c| &c.1[k]);
            text.iter()
                .enumerate()
                .flat_map(|(i, t)| at(i).map_or(std::slice::from_ref(t), |a| &a[..]))
                .copied()
                .collect()
        };
        let rows = cols.first().map_or(0, |c| c.1.len());
        if rows == 0 {
            return text;
        }
        let first = body(0);
        if (1..rows).all(|k| explore::same_text(&body(k), &first)) { first } else { text }
    }

    /// Run `acc`'s scan as paths ([`Machine::scan_as_paths`]).
    pub(crate) fn scan_paths(&mut self, unit: Unit, acc: Accum) -> Accum {
        let depth = self.scans.len();
        let text = matches!(unit, Unit::Expand | Unit::Body { .. });
        let born = self.out.steps;
        self.scans.push(Accum { base: self.text_levels(), conds: self.conds.len(), text, born, ..acc });
        self.drive(unit, |m| m.scans.get(depth).is_none_or(|a| a.done));
        if self.scan_stop.is_some_and(|j| j >= depth) {
            self.scan_stop = None;
        }
        let acc = self.scans.get(depth).cloned().unwrap_or_default();
        self.scans.truncate(depth);
        acc
    }

    /// One run of the scan on top of `scans` ([`Unit`]): one token, or
    /// while the drive runs one path, tokens up to the first that makes a
    /// choice, so a scan that never branches is one run.
    pub(super) fn scan_step(&mut self, unit: Unit) -> bool {
        if matches!(unit, Unit::Number) {
            let value = self.scan_number();
            let abs = if value.is_none() { self.abs.take() } else { None };
            let spell = self.abs_spell.take().filter(|_| abs.is_some()).map(|(_, s)| s);
            if let Some(acc) = self.scans.last_mut() {
                (acc.number, acc.spell, acc.done) = (Some((value, abs)), spell, true);
            }
            return true;
        }
        loop {
            let done = self.scan_token(unit);
            if done || !self.lone || !self.choices.is_empty() || self.halted || self.out.exhausted {
                return true;
            }
        }
    }

    /// ⟨number⟩ scanned as paths ([`Unit::Number`]): arms of choices inside
    /// it join where it ends, so a test on a bounded value leaves one path
    /// and the value's hull ([`Machine::abs`]) instead of a path per arm.
    /// With `arm_joins` off it is a plain [`Machine::scan_number`].
    pub(crate) fn scan_number_joined(&mut self) -> Option<i64> {
        if !self.cfg.arm_joins {
            return self.scan_number();
        }
        let acc = self.scan_paths(Unit::Number, Accum::default());
        let (value, abs) = acc.number.unwrap_or((None, None));
        self.abs_spell = acc.spell.map(|s| (0, s));
        self.abs = abs;
        self.abs_exact = None;
        value
    }

    /// One token of the scan on top of `scans`: whether the scan is over.
    fn scan_token(&mut self, unit: Unit) -> bool {
        let Some(acc) = self.scans.last_mut() else { return true };
        if acc.done {
            return true;
        }
        if matches!(unit, Unit::Name) {
            let done = self.name_step();
            if let Some(acc) = self.scans.last_mut() {
                acc.done |= done;
            }
            return done;
        }
        let (mut out, mut depth, mut own) = (std::mem::take(&mut acc.tail), acc.depth, acc.own);
        let frozen = acc.len();
        let before = frozen + out.len();
        let base = acc.base;
        let done = 'step: {
            if frozen + out.len() >= self.cfg.limits.expansion_tokens {
                break 'step true;
            }
            let mine = self.text_levels() <= base;
            let Some(token) = self.read(false) else { break 'step true };
            let Unit::Body { opened_in, gaps } = unit else {
                break 'step !self.expand_into(token, &mut out);
            };
            if opened_in.is_none() && self.gaps_raised != gaps && self.reading_document_text(token) {
                self.unread(token);
                self.body_lost_its_end(token.span, &mut out);
                break 'step true;
            }
            match token.tok {
                Tok::Chr(_, Catcode::Begin) => (depth, own) = (depth + 1, own + usize::from(mine)),
                Tok::Chr(_, Catcode::End) if depth == 0 => break 'step true,
                Tok::Chr(_, Catcode::End) => (depth, own) = (depth - 1, own.saturating_sub(usize::from(mine))),
                _ => break 'step !self.expand_into(token, &mut out),
            }
            out.push(token);
            false
        };
        let acc = self.scans.last_mut().expect("the scan is in flight");
        acc.tail = out;
        (acc.depth, acc.own) = (depth, own);
        acc.done |= done;
        acc.freeze();
        if self.scan_stop == Some(self.scans.len() - 1) {
            self.end_text_scan(before);
            return true;
        }
        done
    }

    /// Counts an undecided choice, a replayed one (`scripted`) too, toward the
    /// outermost number scan in flight inside the innermost text scan. Past
    /// `limits.scan_forks` a new choice is refused and `true` returned.
    /// Inside a text scan that scan ends in unknown text ([`Machine::end_text_scan`]):
    /// what took the number is text of it too. Else the expansion around it is
    /// cut ([`Machine::cut`]): what takes the number would run on text no arm made.
    pub(crate) fn scan_spent(&mut self, scripted: bool) -> bool {
        let limit = self.limits.scan_forks;
        let text = self.scans.iter().rposition(|a| a.text);
        let from = text.map_or(0, |t| t + 1);
        let Some(j) = (from..self.scans.len()).find(|&j| self.scans[j].name.is_none()) else { return false };
        if limit == 0 || self.budget.is_some() {
            return false;
        }
        let born = self.scans[j].born;
        let n = if self.guard.scan.0 == born { self.guard.scan.1 + 1 } else { 1 };
        self.guard.scan = (born, n);
        if n <= limit || scripted {
            return false;
        }
        let span = self.position_span();
        self.diagnose(
            Severity::Assumption,
            "undecided-number",
            span,
            format!("a number was scanned through more than {limit} undecided choices (limits.scan_forks): the expansion around it leaves unknown text, and what it assigned is unknown"),
        );
        match text {
            Some(t) => self.scan_stop = Some(t),
            None => self.cut(),
        }
        true
    }

    /// Ends the text scan on top of `scans` whose step met a choice past the
    /// choices it may make ([`Machine::scan_stop`]): what the step made goes,
    /// and the rest of the scan is one unknown token ([`Machine::read_unknown`]).
    /// Sound: an expanding scan assigns nothing, so the token stands for all
    /// the arms could have made.
    fn end_text_scan(&mut self, before: usize) {
        self.scan_stop = None;
        // What the given-up text refuted or ended is not known.
        if !self.out.exhausted {
            (self.infeasible, self.halted, self.ended_run) = (false, false, false);
        }
        let span = self.position_span();
        let acc = self.scans.last_mut().expect("the scan is in flight");
        acc.truncate(before);
        acc.hole = true;
        // Its expansions' text goes with what they opened: braces, conditionals.
        (acc.done, acc.depth) = (false, acc.own);
        let (base, conds) = (acc.base, acc.conds);
        while self.text_levels() > base && matches!(self.input.last(), Some(Frame::Tokens { .. } | Frame::Returned(_)))
        {
            self.pop_frame();
        }
        while self.conds.len() > conds {
            self.pop_conditional();
        }
        self.read_unknown(span);
        // Code on the path read past the scan's own text: what the scan
        // opened is closed, as its text was balanced.
        let acc = self.scans.last_mut().expect("the scan is in flight");
        let open = std::mem::take(&mut acc.depth);
        acc.tail.extend((0..open).map(|_| Token::new(Tok::Chr('}', Catcode::End), span)));
        acc.freeze();
    }

    /// Text a cut gave up, standing for one unknown token. In a scan of
    /// text the cut loop may read the scan's text to its end: the scan
    /// holds the token, and its text is read unexpanded to its end, its
    /// `\fi`s beyond its own conditionals closing what opened since it began.
    pub(crate) fn read_unknown(&mut self, span: Span) {
        self.read_unknown_from(span, false);
    }

    /// [`Machine::read_unknown`]. `fresh`: the cut dropped no expansion in
    /// flight, so the scan reads its own text next. The braces and characters
    /// it copies before its first expandable token are kept as TeX copies
    /// them, and the unknown token stands for the rest: a cut keeps the
    /// bracket structure of the scan (`\expanded{{…}}` stays one group).
    pub(crate) fn read_unknown_from(&mut self, span: Span, fresh: bool) {
        let unknown = self.unknown_text(Unk::Any, span);
        let body = matches!(self.unit, Unit::Body { .. });
        let Some(acc) = self.scans.last().filter(|_| body || matches!(self.unit, Unit::Expand)) else {
            return self.push_tokens(Rc::from(vec![unknown]));
        };
        let (base, mut depth, mut own) = (acc.base, acc.depth, acc.own);
        let mut kept = Vec::new();
        while fresh && self.text_levels() <= base {
            let Some(t) = self.read(false) else { break };
            match t.tok {
                Tok::Chr(_, Catcode::Begin) if body => (depth, own) = (depth + 1, own + 1),
                Tok::Chr(_, Catcode::End) if body && depth > 0 => (depth, own) = (depth - 1, own.saturating_sub(1)),
                Tok::Chr(_, Catcode::Letter | Catcode::Other | Catcode::Space) => {}
                _ => {
                    self.unread(t);
                    break;
                }
            }
            kept.push(t);
        }
        let acc = self.scans.last_mut().expect("the scan is in flight");
        acc.tail.extend(kept);
        (acc.depth, acc.own) = (depth, own);
        acc.tail.push(unknown);
        let (base, own, mut depth) = (acc.base, acc.conds, acc.depth);
        let (mut pops, mut closers) = (0, Vec::new());
        let closed = self.skip_unknown_text(body, &mut depth, &mut pops, &mut closers, |m| m.text_levels() >= base);
        // Past the scan's own a `\fi` is the cut code's: what was open before stays.
        for _ in 0..pops.min(self.conds.len().saturating_sub(own)) {
            self.pop_conditional();
        }
        // A `}` closing a brace the scan made before the cut is its own:
        // kept, text after it unknown again.
        for closer in closers {
            let t = closer.unwrap_or_else(|| self.unknown_text(Unk::Any, span));
            self.scans.last_mut().expect("the scan is in flight").tail.push(t);
        }
        // Its `}` comes from code below the scan (`\if_false: { \fi: }`).
        if body && !closed && depth == 0 {
            self.close_from_below(span);
        }
        let acc = self.scans.last_mut().expect("the scan is in flight");
        (acc.depth, acc.done) = (depth, true);
        acc.freeze();
    }

    /// Reads text unexpanded while `more`, to a `}` at `depth` 0 (counted
    /// only in a `body`): whether it met one. `pops` counts the
    /// conditionals its `\fi`s close beyond its own. `closers` gets the
    /// `}`s that close braces opened before it began, and `None` for text
    /// read after one.
    fn skip_unknown_text(
        &mut self,
        body: bool,
        depth: &mut usize,
        pops: &mut usize,
        closers: &mut Vec<Option<Token>>,
        more: impl Fn(&Self) -> bool,
    ) -> bool {
        let (mut fis, mut floor) = (0, *depth);
        while more(self)
            && let Some(t) = self.read(false)
        {
            match t.tok {
                Tok::Chr(_, Catcode::Begin) if body => *depth += 1,
                Tok::Chr(_, Catcode::End) if body && *depth == 0 => return true,
                Tok::Chr(_, Catcode::End) if body => {
                    *depth -= 1;
                    if *depth < floor {
                        floor = *depth;
                        closers.push(Some(t));
                        continue;
                    }
                }
                _ => fis += self.closing(&t, &mut Default::default()).0,
            }
            if fis > 0 {
                *pops += 1;
                fis = 0;
            }
            if matches!(closers.last(), Some(Some(_))) {
                closers.push(None);
            }
        }
        false
    }

    /// A cut body scan whose `}` its own text lacks: the code below emits
    /// it (`\if_false: { \fi: }`). Its lists are read on, unexpanded, to
    /// the first call whose text closes a group it never opened: its
    /// arguments are unknown, and its text after that `}` runs. Never
    /// reads source; finding no such call, what it read goes back.
    fn close_from_below(&mut self, span: Span) {
        let lists = |m: &Self| {
            matches!(m.input.iter().rev().find(|f| !read_out(f)), Some(Frame::Tokens { .. } | Frame::Returned(_)))
        };
        let (mut read, mut depth, mut fis, mut pops) = (Vec::new(), 0usize, 0, 0);
        while lists(self)
            && let Some(t) = self.read(false)
        {
            read.push(t);
            let call = match t.tok {
                Tok::Cs(s) if depth == 0 => self.env.meaning(s).as_macro().cloned(),
                _ => None,
            };
            let Some((m, at)) = call.and_then(|m| Some((m.clone(), self.emitted_close(&m.replacement_text)?))) else {
                match t.tok {
                    Tok::Chr(_, Catcode::Begin) => depth += 1,
                    // A `}` of its own ends the scan, as in TeX.
                    Tok::Chr(_, Catcode::End) if depth == 0 => return (0..pops).for_each(|_| self.pop_conditional()),
                    Tok::Chr(_, Catcode::End) => depth -= 1,
                    _ => fis += self.closing(&t, &mut Default::default()).0,
                }
                if fis > 0 {
                    (pops, fis) = (pops + 1, 0);
                }
                continue;
            };
            // Its arguments: through its last delimiter, then one per
            // undelimited parameter after it.
            let items = &m.parameter_text.items;
            let last = items.iter().rposition(|i| matches!(i, ParamItem::Lit(_)));
            if let Some(&ParamItem::Lit(stop)) = last.map(|l| &items[l]) {
                let mut depth = 0usize;
                while lists(self)
                    && let Some(t) = self.read(false)
                {
                    match t.tok {
                        Tok::Chr(_, Catcode::Begin) => depth += 1,
                        Tok::Chr(_, Catcode::End) => depth = depth.saturating_sub(1),
                        tok if tok == stop && depth == 0 => break,
                        _ => {}
                    }
                }
            }
            for _ in items[last.map_or(0, |l| l + 1)..].iter() {
                if self.read(false).is_some_and(|t| matches!(t.tok, Tok::Chr(_, Catcode::Begin))) {
                    self.skip_unknown_text(true, &mut 0, &mut 0, &mut Vec::new(), lists);
                }
            }
            (0..pops).for_each(|_| self.pop_conditional());
            let unknown = self.unknown_text(Unk::Any, span);
            let rest: Vec<Token> = m.replacement_text[at + 1..]
                .iter()
                .map(|t| if matches!(t.tok, Tok::Param(_)) { unknown } else { *t })
                .collect();
            return self.push_tokens(Rc::from(rest));
        }
        if !read.is_empty() {
            self.push_tokens(Rc::from(read));
        }
    }

    /// Where `text` closes a group it never opened, `\iffalse` spans not
    /// counted (`\if_false: { \fi: }`): the `}`'s index.
    fn emitted_close(&self, text: &[Token]) -> Option<usize> {
        use crate::engine::builtins::Cond;
        let (mut ifs, memo) = (0i64, &mut Default::default());
        for (i, t) in text.iter().enumerate() {
            let c = self.closing(t, memo).0;
            let prim = |p: Primitive| matches!(t.tok, Tok::Cs(s) if self.env.meaning(s).prim() == Some(p));
            if ifs > 0 {
                // `\else` at its own level ends the skipped span.
                ifs = if ifs == 1 && (prim(Primitive::Else) || prim(Primitive::Or)) { 0 } else { ifs - c };
                continue;
            }
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => return None,
                Tok::Chr(_, Catcode::End) => return Some(i),
                _ if prim(Primitive::If(Cond::False)) => ifs = 1,
                _ => {}
            }
        }
        None
    }

    /// Whether the expansion that began with `gaps` raised, running at `depth`, ran
    /// into one of its own. Only the innermost expansion gives up over a gap: taking
    /// the mark clears it, so callers keep the unknown text instead of widening again.
    /// A probe run is left alone: it measures satex against the engine.
    fn ran_into_gap(&mut self, gaps: u64, depth: usize) -> bool {
        if self.probe.is_some() || self.gaps_raised == gaps {
            return false;
        }
        match self.gap_depth {
            Some(at) if at >= depth => {
                self.gap_depth = None;
                true
            }
            _ => false,
        }
    }

    /// One token of an expanding scan (tex.web § 477): an expandable one is
    /// expanded, anything else is appended to `out` as it stands.  `false`
    /// when the run cannot go on.
    fn expand_into(&mut self, token: Token, out: &mut Vec<Token>) -> bool {
        let cs = match token.tok {
            Tok::Cs(sym) => Some(sym),
            _ => self.active_cs(token),
        };
        let Some(sym) = cs else {
            out.push(token);
            return true;
        };
        if self.read_noexpanded(token) {
            out.push(token);
            return true;
        }
        if self.copy_target == Some((sym, self.edef_depth))
            && self.def_body_depth == Some(self.edef_depth)
            && let Some(going) = self.copy_through(sym, token, out)
        {
            return going;
        }
        match self.env.meaning(sym) {
            // tex.web § 367: only a control sequence or active character is
            // marked. Any other token goes back unchanged.
            Meaning::Primitive(Primitive::NoExpand) => {
                // tex.web § 367: read with the scanner normal.
                let outer = std::mem::replace(&mut self.scanner, Scanner::Normal);
                let next = self.read(false);
                self.scanner = outer;
                if let Some(next) = next {
                    if next.cs().is_some() || self.active_cs(next).is_some() {
                        out.push(next);
                    } else {
                        self.unread(next);
                    }
                }
            }
            Meaning::Macro(m) if m.protected && !self.pdf_string => out.push(token),
            // A name of unknown meaning expands to unknown text. One a join left as
            // one of several macros expands to one of their texts. A token
            // for one of several texts is those texts already: it is stored
            // as `\expandafter` would leave it, not widened to unknown text.
            Meaning::Unknown
                if self.one_of_members(token).is_some()
                    || (self.typed_shape(token).is_some() && !self.typed_text_expands(token)) =>
            {
                out.push(token)
            }
            Meaning::Unknown if self.joined_unexpandable(sym) => out.push(token),
            Meaning::Unknown if self.is_unknown_marker(sym) => out.push(self.unknown_text(Unk::Any, token.span)),
            Meaning::Unknown => {
                self.approximated = true;
                let text = self.one_of_texts(sym, token.span);
                // Paired by a join: the scan settles it per arm at its end.
                if self.cfg.arm_joins
                    && !self.env.arms(sym).is_empty()
                    && let Some(acc) = self.scans.last_mut().filter(|a| a.name.is_none() && a.number.is_none())
                {
                    acc.paired.push((acc.len() + out.len(), sym, text.tok));
                }
                out.push(text);
            }
            Meaning::Undefined if self.may_be_defined(sym) => out.push(self.unknown_text(Unk::Any, token.span)),
            // Kept, `\edef\x{\x}` would make `\x` its own text.
            Meaning::Undefined => self.undefined(sym, token.span, false),
            // `\unexpanded{…}` contributes its group to the result with
            // nothing expanded, which is what `\edef` stores (eTeX manual
            // § 3.4).
            Meaning::Primitive(Primitive::Reinject) => {
                let body = self.read_general_text();
                self.store_literally(out, body);
            }
            // tex.web § 478: what `\the` yields is stored, not expanded
            // again.
            Meaning::Primitive(Primitive::Text(crate::engine::builtins::TextOf::The)) => {
                let tokens = self.the_tokens(token.span);
                // A count the recorded load knows as an expression over its leaves, printed
                // into the body being defined: a hole the definition may keep.
                let scanned = self.amb.take().filter(|a| {
                    self.own_edef_body()
                        && self.env.symbolic()
                        && a.value
                            .to_string()
                            .chars()
                            .map(|c| Tok::Chr(c, Catcode::Other))
                            .eq(tokens.iter().map(|t| t.tok))
                        && self.env.retract(a)
                });
                if let Some(a) = scanned {
                    let (at, len) = (out.len() as u32, tokens.len() as u32);
                    self.holes.push(crate::engine::env::Hole { at, len, src: crate::engine::env::Src::Dec(a.expr) });
                }
                self.store_literally(out, tokens);
            }
            meaning if self.expandable_meaning(&meaning) => {
                // An engine input's text printed into the body being defined is stored as it
                // is: its characters do nothing. A recorded load keeps it as a hole, and its
                // read of the text as a copy ([`Machine::keep_holes`]).
                if self.own_edef_body()
                    && let Some(sym) = self.ambient_source(&meaning)
                {
                    let before = self.env.read_parts(sym);
                    if sym == self.intern(CREATION_DATE) {
                        self.clock_read(token.span);
                    }
                    let text = self.ambient_text(self.out.interner.name(sym).to_string().as_str(), token.span);
                    if let Some(text) = text {
                        let copied =
                            self.env.peek(sym.0).is_some_and(|b| crate::engine::env::copied_text(&b.meaning).is_some());
                        if copied && self.env.symbolic() {
                            let (at, len) = (out.len() as u32, text.len() as u32);
                            self.env.copied_not_read(sym, before);
                            self.holes.push(crate::engine::env::Hole {
                                at,
                                len,
                                src: crate::engine::env::Src::TextOf(sym),
                            });
                        }
                        out.extend(text);
                        return true;
                    }
                }
                self.unread(token);
                return self.step();
            }
            _ => out.push(token),
        }
        true
    }

    /// `\edef\x{…\x…}` where `\x`'s text is a copied text ([`crate::engine::env::copied_text`]):
    /// the call runs as any does and its text is appended at once, which is what
    /// token-by-token reading would do anyway since none of its tokens act. Its
    /// meaning reads as [`ReadKind::Copy`](crate::engine::env::ReadKind::Copy). `None` when
    /// the text is not a copied text or does not fit the limits; then it is read as usual.
    fn copy_through(&mut self, sym: Sym, token: Token, out: &mut Vec<Token>) -> Option<bool> {
        if self.on_paths() {
            return None;
        }
        let text = self.env.slot(sym).and_then(|b| crate::engine::env::copied_text(&b.meaning)).cloned()?;
        let limits = &self.cfg.limits;
        let len = text.len() as i64;
        let room =
            (limits.expansion_tokens as i64 - len).min(limits.held_tokens as i64 - self.held_tokens as i64 - len);
        if out.len() + text.len() >= limits.expansion_tokens || room < 0 {
            return None;
        }
        let fresh = self.env.meaning_fresh(sym);
        self.env.set_copying(Some(sym));
        self.unread(token);
        let going = self.step();
        self.env.set_copying(None);
        let pushed = matches!(
            self.input.last(),
            Some(Frame::Tokens { toks, pos: 0, expanding: Some(s), upper: false, .. })
                if *s == sym && toks.len() == text.len()
                    && toks.iter().zip(text.iter()).all(|(a, b)| a.tok == b.tok && a.span == b.span)
        );
        if !pushed {
            // Widened or abandoned: its tokens are read as they come.
            self.env.note_read(sym, crate::engine::env::ReadKind::Meaning);
            return Some(going);
        }
        self.pop_frame();
        self.copies.push(CopyEvent { sym, at: out.len(), len: text.len(), room, fresh });
        out.extend(text.iter().copied());
        Some(going)
    }

    /// The ⟨balanced text⟩ after a `{` that `\expanded`, `\message` and
    /// their relatives read while expanding it (tex.web § 473, `scan_toks`
    /// with `xpand`): a replacement text when `def`, whose `#`s from `\the`
    /// and `\unexpanded` stay characters. The text ends at the `}` balancing
    /// the braces expansion leaves (tex.web § 477), so `{\iffalse}\fi … }`
    /// spans what follows, which expl3's `\tex_edef:D … { \if_false: } \fi:`
    /// relies on.
    pub fn scan_expanded_body(&mut self, def: bool) -> Vec<Token> {
        let scanner = std::mem::replace(&mut self.scanner, if def { Scanner::Defining } else { Scanner::Absorbing });
        let id = self.scan_begin();
        let mut body = self.scan_expanded_body_in(def);
        if self.scan_end(id) {
            body.push(self.unknown_text(Unk::Any, self.position_span()));
        }
        self.scanner = scanner;
        body
    }

    /// Whether `token` is the document's own text rather than a macro's.
    ///
    /// [`Machine::last_file`] answers this for a token straight from the
    /// mouth, but a lookahead token loses that once it falls out of the
    /// window satex keeps, which an argument scan that reads and unreads a
    /// token several times will hit. A token on the line the file's mouth
    /// currently stands on is that file's text either way; a macro body's
    /// span is behind the mouth, except when defined and called on one line.
    fn reading_document_text(&self, token: Token) -> bool {
        let Some(at) = self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } => Some(mouth.here()),
            _ => None,
        }) else {
            return false;
        };
        if !self.project_file(at.file) || at.file != token.span.file {
            return false;
        }
        self.last_file == Some(token.span.file) || at.line == token.span.line
    }

    /// A body that reached the document's own text although its `{` came from a
    /// macro, which a balanced replacement text never does (tex.web § 476), so the
    /// `}` satex lost is inserted here.
    ///
    /// Cut only when a gap was raised while the scan ran and the document's own
    /// text is about to go in: satex knows it lost the `}` itself, and reading on
    /// would otherwise absorb the rest of the document into the body (as seen with
    /// `\IfFileExists@` swallowing hundreds of lines after a lost argument,
    /// reported only as `file-ended`). A package's own text absorbed into a
    /// package's own definition stays a gap.
    ///
    /// tex.web § 336 inserts the missing `}` where the file ends; satex inserts it
    /// at the boundary instead, so text after it still reads as the document's own.
    /// What the body would have held past this point is unknown, so it ends in
    /// unknown text and the gap is recorded.
    fn body_lost_its_end(&mut self, at: Span, out: &mut Vec<Token>) {
        let name = self.out.short_name(at.file).to_string();
        self.diagnose(
            Severity::Unsupported,
            "body-crosses-file",
            at,
            format!(
                "a definition body that began in a macro reached the text of {name} at line {}, after a gap: \
                 the `}}` it is missing is inserted here rather than at the end of the file, and what it \
                 would have held is unknown",
                at.line
            ),
        );
        out.push(self.unknown_text(Unk::Any, at));
    }

    fn scan_expanded_body_in(&mut self, def: bool) -> Vec<Token> {
        let gaps = self.gaps_raised;
        let saved = if def { self.def_body_depth.replace(self.edef_depth + 1) } else { self.def_body_depth.take() };
        self.edef_depth += 1;
        let scanning = self.edef_depth;
        // Where the `{` came from, so that a body which lost its `}` over a gap
        // is not left to absorb the document (see `body_lost_its_end`).
        let opened_in = self.last_file;
        let out = match self.cfg.arm_joins {
            true => self.scan_as_paths(Unit::Body { opened_in, gaps }),
            false => self.scan_expanded_body_replaying(opened_in, gaps),
        };
        self.edef_depth -= 1;
        self.def_body_depth = saved;
        if self.ran_into_gap(gaps, scanning) {
            let at = out.first().map_or_else(Span::default, |t| t.span);
            return vec![self.unknown_text(Unk::Any, at)];
        }
        out
    }

    /// The body read token by token in one run, a choice inside it re-running
    /// the whole command (`arm_joins` off).
    fn scan_expanded_body_replaying(&mut self, opened_in: Option<FileId>, gaps: u64) -> Vec<Token> {
        let mut out = Vec::new();
        let mut depth = 0usize;
        while out.len() < self.cfg.limits.expansion_tokens {
            let Some(token) = self.read(false) else { break };
            if opened_in.is_none() && self.gaps_raised != gaps && self.reading_document_text(token) {
                self.unread(token);
                self.body_lost_its_end(token.span, &mut out);
                break;
            }
            match token.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) if depth == 0 => break,
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ => {
                    if !self.expand_into(token, &mut out) {
                        break;
                    }
                    continue;
                }
            }
            out.push(token);
        }
        out
    }

    /// tex.web §§ 1046-1047 `insert_dollar_sign`: math material outside
    /// math, or `\\par`, `\\end` and vertical material inside it, puts the
    /// `$` TeX lacks before `token`, which is read again. Entering math only
    /// outside alignments, in library text too (`\\sec` in text is `\\mathop`).
    fn insert_dollar(&mut self, token: Token, meaning: Option<&Meaning>) -> bool {
        use crate::engine::mode::Modes;
        // Neither arm can insert in no known mode: skip the name lookup.
        if self.mode.is_empty() {
            return false;
        }
        let math = match (token.tok, meaning) {
            (Tok::Chr(_, Catcode::Sup | Catcode::Sub), _) => true,
            (
                _,
                Some(Meaning::Register(
                    crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar,
                    _,
                )),
            ) => true,
            (Tok::Cs(sym), Some(Meaning::Primitive(p))) if crate::engine::builtins::math_kind(*p) => {
                match crate::engine::builtins::math_material(self.name(self.env.identity(sym))) {
                    Some(math) => math,
                    None => return false,
                }
            }
            _ => return false,
        };
        let insert = match math {
            true => !self.mode.is_empty() && !self.mode.meets(Modes::ANY_MATH) && !self.env.in_alignment(),
            false => self.mode.within(Modes::ANY_MATH) && !self.mode.is_empty(),
        };
        if !insert {
            return false;
        }
        if self.own_file(token.span.file) {
            self.project_site = Some(token.span);
        }
        // the primitive's own name: `\par`, not expl3's `\tex_par:D` for it
        let what = match token.tok {
            Tok::Cs(sym) => format!("\\{}", self.name(self.env.identity(sym))),
            _ => "a script".into(),
        };
        let code = if math { "script-outside-math" } else { "missing-dollar" };
        self.diagnose(Severity::Warning, code, token.span, format!("missing $ inserted before {what}"));
        self.unread(token);
        self.unread(Token::new(Tok::Chr('$', Catcode::Math), token.span));
        true
    }

    /// Whether the file holds `sym` as written at `span`, not a name
    /// `\csname` built from the text there.
    fn written_here(&self, sym: Sym, span: Span) -> bool {
        self.built_name != Some((sym, span))
    }

    /// Whether `span` stands after the file call in the call's own file:
    /// part of the text the call reads.
    fn after_file_call(&self, span: Span) -> bool {
        self.file_call.is_some_and(|(_, call)| call.file == span.file && (span.line, span.col) > (call.line, call.col))
    }

    fn do_control_sequence(&mut self, sym: Sym, span: Span) {
        let head = std::mem::take(&mut self.head_call);
        let written = self.written_here(sym, span);
        if self.own_file(span.file) && written {
            self.project_site = Some(span);
        }
        // A control sequence read straight from a file starts a new call. One
        // that came out of a macro body is part of the call already running.
        if self.last_file == Some(span.file) {
            self.text_site = None;
            // Text set before the new call is never raised at again ([`Machine::raised_at`]):
            // a file reads on, and no call before it comes back while the file is open once.
            let once = self.file_calls.iter().filter(|(f, _)| *f == span.file).count() <= 1;
            if once && self.typed_at.is_some_and(|t| t.file == span.file && (t.line, t.col) <= (span.line, span.col)) {
                self.typed_at = None;
            }
            self.file_call = Some((sym, span));
            self.finish_shape();
            self.call_shape = Some(Rc::new((sym, span, String::new(), self.within.len())));
        } else if written && self.after_file_call(span) {
            self.text_site = Some((sym, span));
        }
        // Text a join or a gap left: what the path does next is not known exactly.
        // What it may do is done: the names its text holds, or the macros a
        // join left it one of (D11); a name of no known shape is reported.
        let meaning = self.env.meaning(sym);
        let unknown = matches!(meaning, Meaning::Unknown);
        if unknown {
            self.approximated = true;
            let may = self.env.slot(sym).and_then(|b| b.may.clone());
            if let Some((_, _, named)) = self.typed_shape(Token::new(Tok::Cs(sym), span))
                && !named.is_empty()
            {
                self.may_run(sym, &named, &[], span);
            } else if let Some(may) = may {
                let bodies: Vec<Rc<[Token]>> = may
                    .iter()
                    .filter_map(|m| match m {
                        Meaning::Macro(m) => Some(m.replacement_text.clone()),
                        _ => None,
                    })
                    .collect();
                let texts: Vec<&[Token]> = bodies.iter().map(|b| &b[..]).collect();
                self.may_run(sym, &[], &texts, span);
            } else if sym != self.unknown
                && !self.is_unknown_marker(sym)
                && self.typed_shape(Token::new(Tok::Cs(sym), span)).is_none()
                && !self.scratch.summarized.contains(&span)
            {
                let message =
                    format!("\\{} of unknown meaning runs here; it is assumed to change no state", self.name(sym));
                self.diagnose(Severity::Assumption, "unknown-text-run", span, message);
            }
        }
        // What ran for an unknown meaning may have given it one.
        let meaning = if unknown { self.env.meaning(sym) } else { meaning };
        if self.insert_dollar(Token::new(Tok::Cs(sym), span), Some(&meaning)) {
            return;
        }
        match meaning {
            Meaning::Primitive(p) => {
                self.record(Step::Execute, sym, span);
                let node = self.reference(sym, span);
                self.count_expansion(sym, span, MeaningKind::Primitive, node, Vec::new());
                // tex.web § 1038: a command that is neither a character nor
                // expands ends the word being set.
                if !crate::engine::builtins::expandable(p)
                    && p != Primitive::Mode(crate::engine::builtins::ModeCmd::Horizontal(
                        crate::engine::builtins::Material::Char,
                    ))
                {
                    self.end_word();
                }
                self.execute(p, sym, span);
                // A primitive reads everything it takes while it runs.
                self.finish_shape();
            }
            Meaning::Macro(m) => {
                self.head_call = head;
                self.expand_macro(sym, m, span)
            }
            Meaning::Undefined if self.may_be_defined(sym) => self.widen_mode(true),
            Meaning::Undefined => {
                // An expl3 name carries its own arity in its signature, so a
                // kernel function this build does not model can still be
                // stepped over correctly instead of reported as undefined.
                match crate::engine::tex::expl3_arity(self.name(sym)) {
                    Some(arity) => {
                        let node = self.reference(sym, span);
                        self.count_expansion(sym, span, MeaningKind::Unknown, node, Vec::new());
                        self.read_call_arguments(sym, arity as usize, span);
                    }
                    None => self.undefined(sym, span, true),
                }
            }
            Meaning::Register(kind, _) => {
                let node = self.reference(sym, span);
                let named = if kind.is_constant() { MeaningKind::Char } else { MeaningKind::Register };
                self.count_expansion(sym, span, named, node, Vec::new());
                // A `\chardef` constant in the stomach typesets its character (tex.web
                // § 1038); only a register takes an assignment. `\newbox` makes a
                // `\chardef` (plain.tex `\alloc@`), which also typesets its character.
                if matches!(kind, crate::engine::tex::RegKind::Char | crate::engine::tex::RegKind::Box) {
                    if !self.horizontal_material(Token::new(Tok::Cs(sym), span)) {
                        match self.env.value(sym).as_int().and_then(|c| u32::try_from(c).ok()) {
                            Some(c) => {
                                if let Some(ch) = char::from_u32(c) {
                                    // A name code built around the document's text (`\T1\textquotedbl`
                                    // from the encoding it chose) sets a character of the code's, not
                                    // one the document wrote: it is no part of the document's text.
                                    match self.carried.foreign_names.contains(&(sym, span)) {
                                        true => crate::analysis::observe::word_break(self),
                                        false => self.note_text(ch, span),
                                    }
                                }
                                self.append_char(c)
                            }
                            None => self.append_item(crate::engine::mode::Item::Unknown),
                        }
                    }
                } else if kind == crate::engine::tex::RegKind::MathChar
                    && self.mode.within(crate::engine::mode::Modes::ANY_MATH)
                {
                    let code = self.env.value(sym).as_int();
                    if let Some(c) = code {
                        self.note_math(c, span);
                    }
                    if self.mode.within(crate::engine::mode::Modes::ANY_MATH) {
                        self.math_code_char(code);
                    }
                } else if !matches!(
                    kind,
                    crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar
                ) {
                    self.end_word();
                    let scope = self.apply_global_defs();
                    let recent = scope.then(|| {
                        let recent = self.env.recent();
                        self.env.clear_recent();
                        recent
                    });
                    self.assign_register(sym, kind, span);
                    if let Some(recent) = recent {
                        self.widen_recent();
                        self.env.set_recent(recent);
                    }
                    // tex.web § 1269: a register assignment is a prefixed
                    // command too, and hands back the `\afterassignment`
                    // token once it is done (`\@defaultunits`).
                    if let Some(token) = self.after_assignment.take() {
                        self.unread(token);
                    }
                }
            }
            other => {
                // tex.web § 1211: whatever the command is, a prefix before it
                // is spent.
                self.prefixes = Default::default();
                let node = self.reference(sym, span);
                // tex.web § 232: only category 13 runs a meaning, bound to that
                // character (§ 344). A marker standing for a name has no such bound;
                // `domains.md` records that as a limit.
                if let Some(c) = self.unknown_chars.get(&span).copied() {
                    self.force_reference(sym, span);
                    let bound = self.active_sym(c);
                    let runs = !matches!(self.env.meaning(bound), Meaning::Undefined | Meaning::Unknown);
                    if runs && self.branch(sym, 2, span) == Some(1) {
                        self.push_tokens(Rc::from(vec![Token::new(Tok::Cs(bound), span)]));
                        return;
                    }
                }
                let kind = match other {
                    Meaning::Char(..) => MeaningKind::Char,
                    _ => MeaningKind::Unknown,
                };
                // Unknown text run where no region's summary bounds it: what
                // it does is not known, and assumed to touch nothing.
                if sym == self.unknown && !self.scratch.summarized.contains(&span) {
                    self.diagnose(
                        Severity::Assumption,
                        "unknown-text-run",
                        span,
                        "unknown text runs here; it is assumed to change no state".into(),
                    );
                }
                self.count_expansion(sym, span, kind, node, Vec::new());
                // An implicit `{`, `}` or `$` acts like the character it was
                // `\let` to (tex.web § 1063): `\bgroup` opens a group.
                self.do_character(Token::new(Tok::Cs(sym), span));
            }
        }
    }

    /// tex.web § 370: expanding an undefined name, in the stomach or in any
    /// expanding scan, is an error, and the name expands to nothing. `raise`
    /// where the run's own path ends on it: a scan of text reads on.
    pub(crate) fn undefined(&mut self, sym: Sym, span: Span, raise: bool) {
        let node = self.reference(sym, span);
        let kind = self.undefined_kind();
        self.count_expansion(sym, span, kind, node, Vec::new());
        self.record(Step::Undefined, sym, span);
        if raise {
            let text = format!("Undefined control sequence \\{}", self.name(sym));
            self.certain_error(&text, true, span);
        }
    }

    /// An undefined name met here: [`MeaningKind::UndefinedApproximated`]
    /// on a path that approximated since the paths parted, where the
    /// engine's error is a possible one ([`Machine::certain_error`]). On an
    /// arm no undecided conditional names (a joined value read apart) it is
    /// TeX's in some runs.
    pub(crate) fn undefined_kind(&mut self) -> MeaningKind {
        match (self.approximated || self.after_cut(), self.cds.is_empty() && self.on_paths()) {
            (true, _) => MeaningKind::UndefinedApproximated,
            (false, true) => MeaningKind::UndefinedOnArm,
            (false, false) => MeaningKind::Undefined,
        }
    }

    /// [`Machine::count_expansion`], and the site as it left it.
    fn note_expansion(
        &mut self,
        name: Sym,
        span: Span,
        meaning: MeaningKind,
        node: Option<NodeId>,
        arguments: Vec<Box<[Token]>>,
    ) -> Site {
        self.count_expansion(name, span, meaning, node, arguments);
        *self.expansion_sites.get(&(span, name)).expect("counted above")
    }

    fn count_expansion(
        &mut self,
        name: Sym,
        span: Span,
        meaning: MeaningKind,
        node: Option<NodeId>,
        arguments: Vec<Box<[Token]>>,
    ) {
        // A join left the name undefined on some arm (env.rs `join`): it runs
        // with the meaning it has elsewhere, and where it was undefined TeX
        // stops here (tex.web § 370), as the conditionals its definitions
        // hang on decide. A possible error, never a certain one.
        // Only a new fact asks: a site met again keeps its first.
        let fact_of = |m: &Self| match m.env.peek(name.0) {
            Some(b) if b.may.as_ref().is_some_and(|m| m.contains(&Meaning::Undefined)) && !meaning.undefined() => {
                let graph = &m.out.graph;
                let mut deps = m.cds.to_vec();
                deps.extend(b.defs.iter().filter_map(|&d| graph.vertex(d)).flat_map(|v| v.cds.iter().copied()));
                deps.dedup();
                (if deps.is_empty() { MeaningKind::UndefinedOnArm } else { MeaningKind::Undefined }, deps)
            }
            _ => (meaning, m.cds.to_vec()),
        };
        self.note_site(span, name);
        if self.env.memo_recording() {
            self.memo_uses.push(calls::Use::Expansion(span, name));
        }
        let progress = self.site_progress();
        // The macro whose text held the call, as its vertex was made: a list
        // used up by the call's last token has ended since (tex.web § 390).
        // Only a new fact needs it: a site met again keeps its first.
        let within = |m: &Self| match node.and_then(|n| m.out.graph.vertex(n)) {
            Some(v) => v.within.and_then(|w| m.out.graph.vertex(w)).map(|w| w.name),
            None => m.within.last().map(|(sym, _)| *sym),
        };
        let captured = self.package_capture.is_some().then(|| (within(self), fact_of(self)));
        // A site this run already had before a package being cached reached
        // it: the package records the fact it would have made, for a run
        // that does not have the site.
        if let (Some(capture), Some((within, (meaning, cds)))) = (&mut self.package_capture, captured)
            && self.expansion_sites.get(&(span, name)).is_some_and(|site| site.fact < capture.expansions_start)
            && !capture.log.touched.contains_key(&(span, name))
        {
            let fact = Expansion {
                name,
                span,
                package: self.packages.last().map(|(sym, _)| *sym),
                node,
                meaning,
                within,
                arguments: arguments.clone(),
                cds,
                count: 0,
                mode: self.mode,
                depth: self.env.group_level() as u16,
            };
            let count =
                self.expansion_sites.get(&(span, name)).map_or(0, |site| self.out.facts.expansions[site.fact].count);
            capture.log.touched.insert((span, name), (fact, count));
        }
        let (active, written) = (self.expanding.get(name.0 as usize).is_some_and(|&d| d > 0), self.env.assignments);
        if let Some(site) = self.expansion_sites.get_mut(&(span, name)) {
            site.save((span, name), &mut self.undo, self.undo_mark, false);
            // A loop re-expands one site while the source stands still
            // (`\loop … \repeat`, expl3's mapping functions). A helper
            // called again from a later line has made progress, so its
            // count starts over — the per-site bound only bites a loop.
            site.repeats = if site.progress == progress { site.repeats.saturating_add(1) } else { 1 };
            // A recursion begins where no expansion of this name is open
            // and the site starts a new run of repeats, or where the site
            // was forgotten ([`Site::fresh`]): a cut never widens what was
            // written before it was met again.
            if (!active || site.progress == u64::MAX) && site.repeats == 1 {
                site.recent = written;
            }
            site.progress = progress;
            let read = self.source_progress;
            site.unread = if site.source == read { site.unread.saturating_add(1) } else { 1 };
            site.source = read;
            let previous = &mut self.out.facts.expansions[site.fact];
            previous.count = previous.count.saturating_add(1);
            previous.mode = previous.mode.union(self.mode);
            return;
        }
        let (package, within, (meaning, cds)) = (self.package(), within(self), fact_of(self));
        let fact = self.out.facts.expansions.len();
        let site = Site {
            repeats: 1,
            progress,
            source: self.source_progress,
            unread: 1,
            recent: self.env.assignments,
            saved: u32::try_from(self.undo.len()).unwrap_or(u32::MAX),
            ..Site::fresh(fact)
        };
        self.expansion_sites.insert_mut((span, name), site);
        self.undo.push(Undo::Site((span, name), Site::fresh(fact)));
        self.out.facts.expansions.push(Expansion {
            name,
            span,
            package,
            node,
            meaning,
            within,
            arguments,
            cds,
            count: 1,
            mode: self.mode,
            depth: self.env.group_level() as u16,
        });
    }

    /// A conditional at `at` was evaluated: `taken` is the arm its test
    /// selected, `None` when undecided.  Package code is left out, as a
    /// cached package's run would not see it.
    pub(crate) fn note_conditional(&mut self, name: Sym, at: Span, taken: Option<Option<u32>>) {
        if !self.packages.is_empty() {
            return;
        }
        let facts = &mut self.out.facts.conditionals;
        let index = *self.cond_sites.entry(at).or_insert_with(|| {
            facts.push(crate::analysis::facts::Conditional {
                name,
                at,
                arms: Vec::new(),
                fi: None,
                taken: Vec::new(),
                undecided: false,
                test_end: None,
            });
            facts.len() - 1
        });
        let fact = &mut facts[index];
        match taken {
            Some(arm) if !fact.taken.contains(&arm) => fact.taken.push(arm),
            Some(_) => {}
            None => fact.undecided = true,
        }
    }

    /// Where the undecided test of the conditional at `at` ended: the top
    /// frame's next place, looked at without reading. A peek would give
    /// the token back as a frame of its own, and loop keys see it.
    pub(crate) fn note_test_end(&mut self, at: Span) {
        if !self.packages.is_empty() {
            return;
        }
        let Some(&index) = self.cond_sites.get(&at) else { return };
        let end = match self.input.last() {
            Some(Frame::Tokens { toks, pos, .. }) => toks.get(*pos).map(|t| t.span),
            Some(Frame::Returned(back)) => back.last().map(|t| t.span),
            Some(Frame::File { mouth, .. }) => Some(mouth.here()),
            _ => None,
        };
        self.out.facts.conditionals[index].test_end.get_or_insert(end.unwrap_or_default());
    }

    /// The `\else`, `\or` or (`fi`) `\fi` at `mark` of the conditional at
    /// `at`. One in another file does not make the two one construct.
    pub(crate) fn note_cond_mark(&mut self, at: Span, mark: Span, fi: bool) {
        // As [`Machine::note_conditional`]: what package code meets, a replay of it would not.
        if !self.packages.is_empty() {
            return;
        }
        let Some(&index) = self.cond_sites.get(&at).filter(|_| mark.file == at.file) else { return };
        let fact = &mut self.out.facts.conditionals[index];
        if fi {
            fact.fi = Some(mark);
        } else if !fact.arms.contains(&mark) {
            fact.arms.push(mark);
        }
    }

    /// `\pickup@font` over a font name with unknown parts (an unknown size,
    /// family or shape): the font is some font of unknown metrics. Loading
    /// `<enc>/<family>/…` would search every file name the unknown text
    /// could spell, on every path.
    fn unknown_font_pick(&mut self, sym: Sym, span: Span) -> bool {
        let (pick, name, load) = match self.font_watch.pick {
            Some(pair) => pair,
            None => {
                let pair = (self.intern("pickup@font"), self.intern("font@name"), self.intern("try@load@fontshape"));
                self.font_watch.pick = Some(pair);
                pair
            }
        };
        if sym != pick && sym != load {
            return false;
        }
        let of = |this: &Self, name: Sym| match &this.env.slot(name).map(|b| &b.meaning) {
            Some(Meaning::Macro(m)) => {
                this.has_unknown(&m.replacement_text)
                    || m.replacement_text.iter().any(|t| t.cs().is_some_and(|c| this.name(c).starts_with(ONE_OF_NAMES)))
            }
            Some(Meaning::Unknown) => true,
            _ => false,
        };
        let unknown = if sym == pick {
            of(self, name)
        } else {
            // the page color, last, picks no font
            crate::engine::commands::NFSS[..crate::engine::commands::NFSS.len() - 1]
                .iter()
                .chain(&["f@encoding"])
                .any(|n| self.out.interner.lookup(n).is_some_and(|n| of(self, n)))
        };
        if !unknown {
            return false;
        }
        let font = self.intern("\u{4}font");
        self.env.set_value(font, crate::engine::value::Value::Unknown, false);
        self.diagnose(
            Severity::Imprecision,
            "unknown-font",
            span,
            "a font selected by an unknown size, family or shape: some font with unknown metrics".to_string(),
        );
        true
    }

    /// A hash of a call's arguments and of the input left after them, the
    /// number of input levels that input stands on, and the same hash of
    /// its lowest `below` levels, if it has that many: what a call met a
    /// level deeper would hash to if the input under it were unchanged.
    /// A level is a list with tokens left, a file or a boundary; a used-up
    /// list holds nothing a later read could meet.
    /// A token list counts by its length and first [`SHAPE_TOKENS`] tokens.
    /// Last, on an approximated path, the shape as [`Machine::vague_hash`]
    /// sees it, if the arguments hold rests of unknown text: the call walks it.
    fn call_shape_hash(&self, arguments: &[Vec<Token>], below: usize) -> (u64, usize, Option<u64>, Option<u64>) {
        use std::hash::{BuildHasher, Hash, Hasher};
        let mut h = crate::engine::tex::NameHash.build_hasher();
        let (vague, mut v, mut walks) = (self.approximated, crate::engine::tex::NameHash.build_hasher(), false);
        for a in arguments {
            a.len().hash(&mut h);
            a.iter().for_each(|t| h.write_u64(t.tok.word()));
            walks |= vague && self.vague_hash(a, &mut v);
        }
        // Each level's hash is chained onto the levels under it and kept with its frame
        // ([`Shapes`]): only the frames read or pushed since the last call are hashed.
        // The loose hash reads every level, so an approximated path keeps none.
        let mut shapes = self.input.1.0.borrow_mut();
        if vague {
            shapes.clear();
        }
        for (i, frame) in self.input.iter().enumerate().skip(shapes.len()) {
            let (under, levels) = i.checked_sub(1).map_or((0, 0), |i| shapes[i]);
            let level = match frame {
                Frame::Tokens { toks, pos, .. } => *pos < toks.len(),
                Frame::Returned(t) => !t.is_empty(),
                _ => true,
            };
            if !level {
                shapes.push((under, levels));
                continue;
            }
            let mut g = crate::engine::tex::NameHash.build_hasher();
            g.write_u64(under);
            match frame {
                // By content, never by address: a freed list's address is
                // reused, and where depends on allocation order.
                Frame::Tokens { toks, pos, .. } => {
                    // The memo holds the list, so its address names this content.
                    let slot = ((toks.as_ptr() as usize / 8) ^ pos.wrapping_mul(0x9e37)) % SHAPE_MEMO;
                    let mut memo = self.shape_memo.borrow_mut();
                    let rest = &toks[*pos..];
                    let window = &rest[..rest.len().min(SHAPE_TOKENS)];
                    let entry = match &mut memo[slot] {
                        Some(e) if e.1 == *pos && Rc::ptr_eq(&e.0, toks) => e,
                        e => {
                            let mut g = crate::engine::tex::NameHash.build_hasher();
                            rest.len().hash(&mut g);
                            window.iter().for_each(|t| g.write_u64(t.tok.word()));
                            e.insert((toks.clone(), *pos, g.finish(), None))
                        }
                    };
                    entry.2.hash(&mut g);
                    // Only an approximated path reads the loose hash. It is a function of the
                    // window alone, so computing it at the first such read gives what an
                    // eager one would.
                    if vague {
                        let loose = *entry.3.get_or_insert_with(|| {
                            // Without the length: a pile of rests in front grows every round.
                            let mut g = crate::engine::tex::NameHash.build_hasher();
                            self.vague_hash(window, &mut g).then(|| g.finish())
                        });
                        loose.unwrap_or(entry.2).hash(&mut v);
                    }
                }
                Frame::Returned(t) => {
                    t.iter().for_each(|t| g.write_u64(t.tok.word()));
                    if vague {
                        self.vague_hash(t, &mut v);
                    }
                }
                Frame::File { mouth, .. } => (mouth.file, mouth.offset()).hash(&mut g),
                Frame::Pseudo { mouth, at, pos, .. } => (at, mouth.offset() + pos).hash(&mut g),
                Frame::Boundary => 0u8.hash(&mut g),
            }
            if let Frame::File { mouth, .. } | Frame::Pseudo { mouth, .. } = frame {
                (mouth.file, mouth.offset()).hash(&mut v);
            }
            shapes.push((g.finish(), levels + 1));
        }
        let (all, levels) = shapes.last().copied().unwrap_or((0, 0));
        // The arguments with the levels of hash `under`.
        let arguments = h.finish();
        let on = |under: u64| {
            let mut h = crate::engine::tex::NameHash.build_hasher();
            h.write_u64(arguments);
            h.write_u64(under);
            h.finish()
        };
        let lowest = |below| if below == 0 { 0 } else { shapes[shapes.partition_point(|s| s.1 < below)].0 };
        (on(all), levels, (levels > below).then(|| on(lowest(below))), walks.then(|| v.finish()))
    }

    /// Hashes `toks` into `v` as a loop over unknown text sees them: a rest
    /// of unknown text by its class, never its serial (each round splits
    /// off a fresh one), and a run of rests of one class as one. Whether
    /// `toks` held a rest.
    fn vague_hash(&self, toks: &[Token], v: &mut impl std::hash::Hasher) -> bool {
        let (mut last, mut any) = (None, false);
        for t in toks {
            let word = self.rest_word(t.tok);
            if word.is_none() || word != last {
                v.write_u64(word.unwrap_or_else(|| t.tok.word()));
            }
            any |= word.is_some();
            last = word;
        }
        any
    }

    /// A rest of unknown text ([`REST_SERIAL`]) as its name without the serial.
    fn rest_word(&self, tok: Tok) -> Option<u64> {
        use std::hash::BuildHasher;
        let Tok::Cs(sym) = tok else { return None };
        if !self.out.interner.own(sym) {
            return None;
        }
        let (class, tail) = self.out.interner.name(sym).strip_prefix('\u{2}')?.split_once(REST_SERIAL)?;
        Some(crate::engine::tex::NameHash.hash_one((class, tail.trim_start_matches(|c: char| c.is_ascii_digit()))))
    }

    /// The one summary of a call: what it would expand to is unknown text,
    /// and what the rounds before it assigned may hold anything of its
    /// kind (tex.web § 366: the call is replaced by its expansion, so
    /// dropping it would claim it expanded to nothing).
    /// Whether the round since the last expansion at `key`, with the same
    /// arguments, input and nesting and no file read, wrote the names the
    /// round before it wrote, back to what they held then, and changed
    /// nothing else: TeX is in the state it was in, though it assigned
    /// (tex.web § 366). Notes this round's writes for the next.
    fn rewrites_last_round(&mut self, key: (Span, Sym), site: Site, shape: u64, nest: (usize, usize)) -> bool {
        let repeat = site.shape == shape && site.nest == nest && site.unread > 1;
        if !repeat || site.effective == self.env.effective {
            return false;
        }
        // The count first: the names are every write of the round, gathered for nothing otherwise.
        let counted = site.other == self.env.effective - self.env.slot_changes;
        let Some(names) = counted.then(|| self.env.written_since(site.assigned)).flatten() else {
            self.site_writes.remove(&key);
            return false;
        };
        let now: Rc<[(Sym, Option<Binding>)]> = names.into_iter().map(|s| (s, self.env.slot_at(s.0))).collect();
        let same = self.site_writes.get(&key).is_some_and(|(at, then)| {
            *at == site.assigned
                && then.len() == now.len()
                && then.iter().zip(now.iter()).all(|((a, x), (b, y))| a == b && crate::engine::env::same_slot(x, y))
        });
        self.site_writes.insert(key, (self.env.assignments, now));
        same
    }

    fn cut_call(&mut self, sym: Sym, span: Span, key: &'static str, nested: bool, reason: String) {
        self.record_with(Step::Widen, sym, span, || Some("recursion"));
        if self.cfg.verbose >= 4 {
            crate::util::progress::note!("satex: call \\{} at {span:?} cut: {reason}", self.name(sym));
            {
                // Print the open expansions, innermost first, with repeats counted, to show what a nesting cycles through.
                let mut chain: Vec<(Sym, usize)> = Vec::new();
                for f in &self.input {
                    if let Frame::Tokens { expanding: Some(s), .. } = f {
                        match chain.last_mut() {
                            Some((last, n)) if last == s => *n += 1,
                            _ => chain.push((*s, 1)),
                        }
                    }
                }
                // Both ends: a deep recursion hides where it was entered.
                let show = |c: &[(Sym, usize)]| -> String {
                    c.iter().rev().map(|(s, n)| format!("\\{}×{n}", self.name(*s))).collect::<Vec<_>>().join(" ")
                };
                let text = match chain.len() {
                    n if n > 80 => format!("{} … {}", show(&chain[n - 60..]), show(&chain[..20])),
                    _ => show(&chain),
                };
                crate::util::progress::note!("satex:   open, innermost first: {text}");
                if let Some(m) = self.env.meaning(sym).as_macro() {
                    let body = crate::engine::tex::detokenize(&m.replacement_text, &self.out.interner);
                    let body: String = body.chars().take(300).collect();
                    crate::util::progress::note!("satex:   its text: {body}");
                }
            }
        }
        self.diagnose(
            Severity::Imprecision,
            "recursion-widened",
            span,
            format!("\\{}: {reason}; what it would expand to and what it would assign are not known", self.name(sym)),
        );
        // A nesting recursion is cut back to where it began, but never past
        // the current file. The text its rounds stacked up would only run
        // after it returned, which it never does. Hitting `expansion_depth`
        // is also reported as a limit. A call site that repeats without
        // nesting is summarized like a loop.
        if key == "expansion_depth" {
            self.limit_reached(key, span);
        }
        if nested {
            let file = self.input.iter().rposition(|f| matches!(f, Frame::File { .. })).map_or(0, |i| i + 1);
            let first =
                self.input.iter().position(|f| matches!(f, Frame::Tokens { expanding: Some(s), .. } if *s == sym));
            if let Some(i) = first.map(|i| i.max(file)) {
                let places = self.input.iter().take(i).filter_map(explore::place).count();
                self.unwind((places, self.conds.len(), self.env.depth()), span);
            }
        }
        self.approximated = true;
        self.scratch.summarized.insert(span);
        // The skipped rounds would write the same names as the rounds that ran,
        // so widen only the names written since the recursion began. Writes
        // before it, or undone by a closed group, are not the call's.
        let mark = self.expansion_sites.get(&(span, sym)).map_or(0, |site| site.recent);
        self.widen_since(mark);
        self.taint_after_cut();
        let unknown = self.unknown_text(Unk::Any, span);
        self.push_tokens(Rc::from(vec![unknown]));
    }

    fn expand_macro(&mut self, sym: Sym, m: Rc<MacroDef>, span: Span) {
        let head = std::mem::take(&mut self.head_call);
        if self.out.timings.is_enabled() {
            self.out.timings.count_call(sym);
        }
        if self.join_hooks.contains(&sym)
            // The analysis's own look, not TeX's: no read is logged.
            || self.join_commands.iter().any(|&c| {
                self.env.peek(c.0).and_then(|b| b.meaning.as_macro()).is_some_and(|d| Rc::ptr_eq(d, &m))
            })
        {
            self.at_join = Some(JoinAt::Command);
        }
        let (within, defs) = (self.within.last().map(|(_, n)| *n), self.env.link_defs(sym));
        let definition = defs.first().copied();
        // A package being cached logs the read by name ([`Machine::link_reads`]).
        let node = match self.package_capture.is_some() {
            true => self.out.graph.push(VertexTag::MacroCall, sym, span, within, &self.cds),
            false => self.out.graph.call(sym, span, within, &self.cds, &defs),
        };
        if self.package_capture.is_some() {
            self.link_reads(node, sym, &defs);
        }
        if let Some(caller) = self.within.last().map(|(name, _)| *name).filter(|_| !self.building_kernel) {
            self.out.calls.add(caller, sym);
        }
        self.observe_call(sym, span);
        if self.unknown_font_pick(sym, span) {
            return;
        }
        if self.stubbed(sym, &defs) {
            self.expand_stub(sym, node, span);
            return;
        }
        if self.message_output_only(sym, &m, span) {
            return;
        }
        if self.building_kernel && self.cfg.fast && self.expand_concrete(sym, &m, span, node) {
            return;
        }

        // Decide on widening before reading the arguments. Otherwise a cut
        // tail-recursive loop would have already consumed the next round's
        // tokens, and with them the rest of the file.
        self.end_used_up_lists();
        let depth = self.expanding.get(sym.0 as usize).copied().unwrap_or(0);
        // The repeat count only counts while the source position does not move.
        // Otherwise a site that tripped once would stay tripped (it once stopped
        // `\DeclareMathSymbol` after 32 calls).
        let site = self
            .expansion_sites
            .get(&(span, sym))
            .filter(|site| site.progress == self.site_progress())
            .map_or(0, |site| site.repeats);
        // On an approximated path, a call site open more than `recursion_depth`
        // times at once is a recursion over unknown values that nests instead
        // of reading on, and no round would end it. With known values it runs
        // as in TeX.
        let rounds = usize::from(self.limits.recursion_depth);
        if usize::from(depth) > rounds && self.approximated {
            let graph = &self.out.graph;
            let here =
                self.within.iter().filter(|(s, n)| *s == sym && graph.vertex(*n).is_some_and(|v| v.span == span));
            let nested = here.count();
            if nested > rounds {
                self.cut_call(sym, span, "recursion_depth", true, format!("open {nested} times at this call"));
                return;
            }
        }
        if depth >= self.limits.expansion_depth || site > self.limits.site_expansions {
            let key = if depth >= self.limits.expansion_depth { "expansion_depth" } else { "site_expansions" };
            let nested = depth >= self.limits.expansion_depth;
            self.cut_call(
                sym,
                span,
                key,
                nested,
                format!("re-entered {depth} times, expanded {site} times at this call"),
            );
            return;
        }

        self.scan_abandoned = false;
        self.arm_assumed = false;
        self.call_in_library = !self.own_file(span.file);
        // The macro, by where its body was defined: call spans of library
        // code may all be the document command's.
        let at = m.replacement_text.first().map_or(span, |t| t.span);
        let site = self.scratch.arg_site.replace(at);
        let outer_reading = self.reading.replace(span);
        self.scratch.family_call = self.is_unknown_name(sym);
        let mut arguments = self.read_arguments(sym, &m);
        self.mark_one_choice(&m, &mut arguments);
        self.reading = outer_reading;
        self.scratch.arg_site = site;
        crate::analysis::observe::between_angles(self, &m.parameter_text, &arguments);
        let abandoned = self.scan_abandoned;
        if let Some(watch) = &mut self.probe {
            let text = &m.parameter_text;
            let delimited: Vec<bool> = (1..=arguments.len())
                .map(|n| {
                    let at = text.items.iter().position(|i| matches!(i, ParamItem::Param(k, _) if *k as usize == n));
                    at.is_some_and(|at| match text.items.get(at + 1) {
                        Some(ParamItem::Lit(_)) => true,
                        None => text.brace_end,
                        _ => false,
                    })
                })
                .collect();
            watch.bound(sym, &arguments, &delimited);
        }
        // tex.web §§ 395-396: a runaway after a scan took unknown text to hold
        // no delimiter refutes that arm, satex's own split: the other arm ended
        // the argument in that text.
        if self.runaway != Runaway::No && std::mem::take(&mut self.arm_assumed) && self.may_refute(span) {
            self.runaway = Runaway::No;
            self.refute();
            return;
        }
        if self.runaway != Runaway::No {
            let text = match self.runaway {
                Runaway::Mismatch => format!("Use of \\{} doesn't match its definition", self.name(sym)),
                _ => format!("Paragraph ended before \\{} was complete", self.name(sym)),
            };
            let unknown_arm = self.blind || self.took_unknown_arm();
            self.refute_if(unknown_arm, &text, span);
        }
        let runaway = std::mem::take(&mut self.runaway);
        if runaway != Runaway::No {
            if self.cfg.verbose >= 4 {
                let read: Vec<String> = arguments
                    .iter()
                    .map(|a| crate::engine::tex::detokenize(&a[..a.len().min(48)], &self.out.interner))
                    .collect();
                let pending = self.pending_lists();
                let ahead = crate::engine::tex::detokenize(&pending[..pending.len().min(48)], &self.out.interner);
                let unk = self.unknown;
                let from: Vec<String> = arguments
                    .iter()
                    .flatten()
                    .filter(|t| matches!(t.tok, Tok::Cs(c) if c == unk))
                    .map(|t| {
                        let f = self.out.file_name(t.span.file);
                        format!("{}:{}:{}", f.rsplit('/').next().unwrap_or(f), t.span.line, t.span.col)
                    })
                    .collect();
                crate::util::progress::note!(
                    "satex: runaway in \\{}: arguments {read:?}; unknown from {from:?}; ahead: {ahead}",
                    self.name(sym)
                );
            }
            // tex.web § 396: the call is dropped. Only a `\par` in a non-`\long`
            // macro reports it here; `\outer` was reported where it was met.
            if runaway == Runaway::Cut {
                // The delimiters of the arguments read before the last one.
                let last = u8::try_from(arguments.len()).unwrap_or(u8::MAX);
                let items =
                    m.parameter_text.items.iter().take_while(|i| !matches!(i, ParamItem::Param(k, _) if *k >= last));
                let delimiters: Vec<Tok> =
                    items.filter_map(|i| if let ParamItem::Lit(t) = i { Some(*t) } else { None }).collect();
                self.loosen_lost_closers(&arguments, &delimiters, span);
            }
            let name = self.name(sym).to_string();
            let message = match runaway {
                Runaway::Par => format!("Paragraph ended before \\{name} was complete; the call is abandoned"),
                Runaway::FileEnded => format!("File ended while scanning use of \\{name}: its argument never closes"),
                Runaway::Mismatch => format!("Use of \\{name} doesn't match its definition; the call is abandoned"),
                _ => return,
            };
            self.diagnose(Severity::Warning, "runaway-argument", span, message);
            return;
        }
        self.record_argument_values(sym, node, &arguments);
        let recorded = if self.cfg.record_arguments {
            arguments.iter().map(|a| a.clone().into_boxed_slice()).collect()
        } else {
            Vec::new()
        };
        let resolved = MeaningKind::Macro(definition.unwrap_or(node));
        // The site as the rest of this call finds it: nothing before the round's own update
        // below writes it.
        let last = self.note_expansion(sym, span, resolved, Some(node), recorded);
        let visits = last.repeats;
        self.note_repeated_load(sym, &arguments);
        let call_key = self.call_key(definition.unwrap_or(node), &m, span, &arguments);
        if head && self.replay_memo(sym, &m, &arguments) {
            return;
        }
        if self.summarize_call(call_key, &arguments) {
            return;
        }
        let unknown_operands = arguments.iter().any(|a| self.has_unknown(a));

        let depth = self.expanding.get(sym.0 as usize).copied().unwrap_or(0);
        // Compare this expansion's arguments with the last one at this site. A
        // recursion that re-enters the same site without reading further only
        // terminates if its arguments get smaller.
        let size: usize = arguments.iter().map(Vec::len).sum();
        let below = last.levels;
        let (shape, levels, under, vague) = self.call_shape_hash(&arguments, below);
        let nest = (self.conds.len(), self.env.depth());
        let effective = self.env.effective;
        let rewritten = self.rewrites_last_round((span, sym), last, shape, nest);
        let (other, assigned) = (effective - self.env.slot_changes, self.env.assignments);
        let (shrinking, unread, deeper, cycled, vagued, since) = match self.expansion_sites.get_mut(&(span, sym)) {
            Some(site) => {
                let since = site.assigned;
                site.save((span, sym), &mut self.undo, self.undo_mark, true);
                let outside = nest.0 >= site.nest.0 && nest.1 >= site.nest.1;
                // Deeper on the input stack, with the last round's input still
                // unread below what that round left on top, and nothing written
                // since: this round reads what the last one did and stacks the
                // same again (tex.web § 366).
                let stacked = under == Some(site.shape) && levels > site.levels && site.effective == effective;
                // At a shallower scan than the last round: nested scans are
                // unwinding (l3fp's `\__fp_fixed_div_int_pack:Nw` closes one
                // `\numexpr` each time), which ends with the scans. The count is
                // kept, so a recursion that dips between rounds still counts.
                let unwinding = self.step_depth < site.scans;
                // Deeper in groups only counts inside the last round's innermost
                // group: a sibling path met the site in groups of its own.
                let inside = self.env.group_id_at(site.nest.1) == site.group;
                let grew = outside && inside && !unwinding && (stacked || site.shape == shape && nest != site.nest);
                site.deeper = if grew {
                    site.deeper + 1
                } else if unwinding {
                    site.deeper
                } else {
                    0
                };
                site.stacked = if grew && stacked { site.stacked + 1 } else { 0 };
                let same = site.shape == shape
                    && nest == site.nest
                    && (site.effective == effective || rewritten)
                    && site.scans == self.step_depth;
                // Only fresh rests differ: the round split them off the text it walks.
                let alike = vague.is_some_and(|v| v == site.vague)
                    && shape != site.shape
                    && nest == site.nest
                    && site.scans == self.step_depth;
                site.vagued = if alike { site.vagued + 1 } else { 0 };
                site.vague = vague.unwrap_or(0);
                site.scans = self.step_depth;
                site.cycled = if same { site.cycled + 1 } else { 0 };
                (site.shape, site.levels, site.nest, site.effective) = (shape, levels, nest, effective);
                site.group = self.env.group_id();
                (site.other, site.assigned) = (other, assigned);
                let shrank = size < std::mem::replace(&mut site.size, size);
                (shrank, site.unread, (site.deeper, site.stacked), site.cycled, site.vagued, since)
            }
            None => (true, 1, (0, 0), 0, 0, u64::MAX),
        };
        if self.loop_cut.take_if(|s| *s == sym).is_some() {
            self.cut_call(
                sym,
                span,
                "cycle_after",
                false,
                "it carries a loop that meets a state it was in before".into(),
            );
            return;
        }
        // A state seen before repeats forever (tex.web § 366). The path ends if
        // another one waits; otherwise it is summarized and the run continues.
        if self.limits.cycle_after > 0 && cycled >= u32::from(self.limits.cycle_after) {
            let alone = !self.on_paths() || self.waiting == 0;
            self.diagnose(
                Severity::Warning,
                "endless-loop",
                span,
                format!("\\{} meets the state it was in before: possible endless loop", self.name(sym)),
            );
            // A call in a loop's body (`\null` in `\@whilesw`) repeats with
            // the loop, and cutting it leaves the loop running. The loop is
            // the outermost expansion opened since this call's last round. A
            // carrier that is not called again leaves the cut to the next
            // round here.
            let carrier = self.input.iter().find_map(|f| match f {
                Frame::Tokens { expanding: Some(s), upper: false, at, .. } if at.2 > since => Some(*s),
                _ => None,
            });
            match (alone, carrier) {
                (true, Some(carrier)) if carrier != sym && cycled == u32::from(self.limits.cycle_after) => {
                    self.loop_cut = Some(carrier)
                }
                (true, _) => {
                    return self.cut_call(
                        sym,
                        span,
                        "cycle_after",
                        false,
                        "it meets the state it was in before".into(),
                    );
                }
                (false, _) => return self.end_path(),
            }
        }
        // The state of the last round but for the rests of unknown text the
        // call walks, `widen_after` rounds in a row: a loop over unknown text
        // that need not fork. Cut like a loop (forced convergence), never an
        // endless loop: TeX may end it.
        // At least one repeat: `widen_after: 0` must not cut calls that never recurred.
        if vagued >= u32::from(self.limits.widen_after).max(1) {
            let reason = "re-entered in the state it was in but for which unknown text it walks".into();
            return self.cut_call(sym, span, "widen_after", false, reason);
        }
        // Same arguments and input, only deeper in conditionals or groups each
        // time: every round repeats the last, so none ends it.
        let (deeper, stacked) = deeper;
        let nesting = deeper > u32::from(self.limits.widen_after);
        // A re-entry with an abandoned scan and no shrinking argument looks in
        // the same place again, so widen at `recursion_depth`, not the site bound.
        let rounds = u32::from(self.limits.recursion_depth);
        // A quark (`\q_nil`) expands to itself: a fixed point, cut after `rounds`.
        let self_fixed_point = arguments.is_empty()
            && m.replacement_text.len() == 1
            && matches!(m.replacement_text[0].tok, Tok::Cs(s) if s == sym);
        // `abandoned` cuts even while the arguments shrink: the remainder of a
        // guessed split can shrink forever (a corrupted `array` column preamble).
        let stuck = nesting
            || (abandoned && visits > rounds && visits <= self.limits.site_expansions)
            || (self_fixed_point && !shrinking && visits > rounds && visits <= self.limits.site_expansions);
        // A recursion that assigns in every round escapes `repeats`, so also
        // count rounds that read nothing new (tex.web § 366). The factor 16 was
        // measured.
        let never_read = self.limits.site_expansions.saturating_mul(16);
        let spinning = self.approximated && unread > never_read;
        if depth >= self.limits.expansion_depth || visits > self.limits.site_expansions || stuck || spinning {
            // No counts in the message, so the same cut met again is one finding.
            let reason = if depth >= self.limits.expansion_depth {
                "re-entered past limits.expansion_depth".to_string()
            } else if spinning {
                "expanded again and again without reading on, whatever it assigned".to_string()
            } else if nesting {
                "re-entered with the same arguments and input, nested deeper each time".to_string()
            } else if self_fixed_point {
                "expanded again and again into itself".to_string()
            } else if stuck {
                "expanded again and again without finding the delimiter its argument ends at".to_string()
            } else {
                "expanded past limits.site_expansions without reading on".to_string()
            };
            let key = match () {
                _ if depth >= self.limits.expansion_depth => "expansion_depth",
                _ if stuck => "recursion_depth",
                _ => "site_expansions",
            };
            // Every round the same, in the same state, each on the last one's
            // input: on a path TeX takes this never returns, and TeX's stacks
            // overflow (tex.web § 94), a fatal error.
            if nesting && stacked > u32::from(self.limits.widen_after) {
                let msg = format!("TeX capacity exceeded, sorry (\\{} never returns)", self.name(sym));
                self.diagnose(Severity::Warning, "capacity-exceeded", span, msg);
            }
            self.cut_call(sym, span, key, nesting || depth >= self.limits.expansion_depth, reason);
            return;
        }

        // The detail is what this exact definition inserts; later definitions
        // of the same name must not replace it.
        let interner = &self.out.interner;
        let inserts = (self.cfg.trace)
            .then(|| substitute(&m, &arguments, 512).map(|b| crate::engine::tex::detokenize(&b, interner)))
            .flatten();
        let traced = self.out.trace.len();
        self.record_with(Step::Expand, sym, span, || inserts);
        if let Some(event) = self.out.trace.get_mut(traced) {
            let interner = &self.out.interner;
            let text = |t: &[Token]| crate::engine::tex::detokenize(t, interner).into();
            event.call = Some(Box::new(TracedCall {
                parameters: m.parameter_text.render(interner).into(),
                body: text(&m.replacement_text),
                arguments: arguments.iter().map(|a| text(a)).collect(),
            }));
        }
        // The budget bounds what an expansion adds. Its arguments were already
        // in the input (a `filecontents` line read from the file is one
        // argument, however long), and each `#n` copies one.
        let handed: usize = arguments.iter().map(Vec::len).max().unwrap_or(0);
        let copies = m.replacement_text.iter().filter(|t| matches!(t.tok, Tok::Param(_))).count();
        let limit = self.cfg.limits.expansion_tokens.saturating_add(handed.saturating_mul(copies));
        let Some(body) = substitute_parts(&m, &arguments, limit) else {
            self.diagnose(
                Severity::Unsupported,
                "expansion-too-large",
                span,
                format!("\\{} would expand beyond the token limit", self.name(sym)),
            );
            self.limit_reached("expansion_tokens", span);
            return;
        };
        self.end_used_up_lists();
        self.bump_expanding(sym, 1);
        // Until the file is read again, everything is attributed to the last
        // call read from the file: what an expansion leaves for the main loop
        // is still that call's doing.
        if self.out.graph.reader.is_none() {
            self.out.graph.set_reader(Some(node));
        }
        crate::push_shared(&mut self.within, (sym, node));
        let before = self.input.len();
        self.record_call(call_key, &m, unknown_operands, &arguments, head);
        self.push_parts(body, sym);
        if self.input.len() == before {
            Rc::make_mut(&mut self.within).pop();
        }
    }

    fn record_argument_values(&mut self, sym: Sym, node: NodeId, arguments: &[Vec<Token>]) {
        let called = self.out.graph.vertex(node).map(|v| v.span.file);
        if let Some(first) = arguments.first().and_then(|a| a.first())
            && called.is_some_and(|f| self.own_file(f))
        {
            self.project_call = Some((sym, first.span));
        }
        if self.cfg.record_arguments {
            // Only arguments the document wrote. Library calls would fill
            // `limits.vertices` before the document is read.
            for argument in arguments.iter().filter(|a| !a.is_empty()) {
                let first = argument[0];
                if !self.own_file(first.span.file) {
                    continue;
                }
                let named = argument.iter().find_map(Token::cs).unwrap_or(sym);
                let value = self.out.graph.push(VertexTag::Value, named, first.span, Some(node), &self.cds);
                self.out.graph.edge(node, value, EdgeKind::ARGUMENT);
                // An argument depends on whatever its tokens name.
                for token in argument.iter() {
                    let Tok::Cs(referenced) = token.tok else { continue };
                    let defs = self.env.link_defs(referenced);
                    self.link_reads(value, referenced, &defs);
                }
            }
        }
    }

    /// Whether `sym`'s expansion is a configured stub (`stubs:`): only while
    /// its definition is not the document's own.
    fn stubbed(&mut self, sym: Sym, defs: &[NodeId]) -> bool {
        if self.cfg.stubs.is_empty() || self.building_kernel {
            return false;
        }
        if self.stubs.is_none() {
            let stubs = self.cfg.stubs.clone();
            let table = stubs
                .into_iter()
                .map(|(name, stub)| (self.intern(crate::engine::tex::bare_name(&name)), stub))
                .collect();
            self.stubs = Some(Rc::new(table));
        }
        if !self.stubs.as_ref().is_some_and(|t| t.contains_key(&sym)) {
            return false;
        }
        // Only a stub looks at whether the name has definition sites.
        self.env.defs(sym);
        let Some(file) = defs.first().and_then(|d| self.out.graph.vertex(*d)).map(|v| v.span.file) else {
            return true;
        };
        let files = &self.out.files;
        let own = |kind| matches!(kind, LoadKind::Input | LoadKind::Include | LoadKind::Conditional);
        let absolute = |p: &std::path::Path| {
            let p = if p.as_os_str().is_empty() { std::path::Path::new(".") } else { p };
            std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
        };
        let root = files.first().map(|f| std::path::Path::new(&f.path).parent().map(absolute));
        let info = files.get(file as usize);
        !info.is_some_and(|f| {
            own(f.kind)
                && root
                    .as_ref()
                    .is_some_and(|r| r.as_ref().is_none_or(|r| absolute(std::path::Path::new(&f.path)).starts_with(r)))
        })
    }

    /// A stub (`stubs:`) in place of the expansion: the arguments are read
    /// and recorded, the result left, and `sets` made unknown.
    fn expand_stub(&mut self, sym: Sym, node: NodeId, span: Span) {
        use crate::engine::tex::ArgType;
        use crate::project::config::{StubKind, StubResult};
        let Some(stub) = self.stubs.as_ref().and_then(|t| t.get(&sym)).cloned() else { return };
        let outer = std::mem::replace(&mut self.long_argument, true);
        let arguments = match (&stub.until, &stub.args) {
            (Some(until), _) => {
                let mut delimiter = Vec::new();
                let mut rest = until.chars().peekable();
                while let Some(c) = rest.next() {
                    if c == '\\' {
                        let mut name = String::new();
                        while let Some(&l) = rest.peek().filter(|l| l.is_alphabetic() || matches!(l, '@' | '_' | ':')) {
                            name.push(l);
                            rest.next();
                        }
                        let sym = self.intern(&name);
                        delimiter.push(Tok::Cs(sym));
                    } else {
                        delimiter.push(Tok::Chr(c, if c.is_alphabetic() { Catcode::Letter } else { Catcode::Other }));
                    }
                }
                vec![self.read_delimited(&delimiter, true)]
            }
            (None, args) => {
                let items = args
                    .as_deref()
                    .unwrap_or("")
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .map(|c| match c {
                        's' => ArgType::Star,
                        'o' => ArgType::Optional(None),
                        _ => ArgType::Mandatory,
                    })
                    .collect();
                self.read_signature(&ArgSpec { items, raw: String::new() })
            }
        };
        self.long_argument = outer;
        self.record_argument_values(sym, node, &arguments);
        let recorded = if self.cfg.record_arguments {
            arguments.iter().map(|a| a.clone().into_boxed_slice()).collect()
        } else {
            Vec::new()
        };
        self.count_expansion(sym, span, MeaningKind::Macro(node), Some(node), recorded);
        let sets: Vec<(String, Option<crate::project::config::StubResult>)> = match &stub.sets {
            crate::project::config::StubSets::Names(names) => names.iter().map(|n| (n.clone(), None)).collect(),
            crate::project::config::StubSets::Typed(map) => map.iter().map(|(n, r)| (n.clone(), r.clone())).collect(),
        };
        for (name, typed) in sets {
            let target = self.intern(crate::engine::tex::bare_name(&name));
            let text = typed.as_ref().and_then(|r| self.stub_text(r, span));
            match (self.env.meaning(target), text) {
                // A register keeps its meaning, only what it holds is lost.
                (Meaning::Register(kind, n), _) => {
                    let cell = self.register_sym(kind, i64::from(n));
                    let value = match typed {
                        Some(StubResult::Number { number: [lo, hi] }) => crate::engine::value::Value::Num {
                            quantity: crate::engine::value::Quantity::Int,
                            num: crate::engine::value::Num::range(lo, hi),
                        },
                        _ => crate::engine::value::Value::Unknown,
                    };
                    self.env.set_value(cell, value, true);
                }
                (_, Some(body)) => {
                    let meaning = self.make_macro(crate::engine::tex::ParameterText::default(), body);
                    self.env.set(target, crate::engine::env::Binding::new(meaning, node), true);
                }
                _ => self.env.set(target, crate::engine::env::Binding::new(Meaning::Unknown, node), true),
            }
        }
        match &stub.result {
            StubResult::Plain(StubKind::Box) => {
                self.append_item(crate::engine::mode::Item::Unknown);
            }
            StubResult::Box { bounds } => {
                let dims = [&bounds.width, &bounds.height, &bounds.depth].map(|b| self.stub_dim(b));
                self.append_item(crate::engine::mode::Item::Box(dims));
            }
            result => {
                if let Some(text) = self.stub_text(result, span).filter(|t| !t.is_empty()) {
                    self.push_tokens(Rc::from(text));
                }
            }
        }
        if self.stub_said.insert(sym) {
            let name = self.name(sym).to_string();
            self.diagnose(
                Severity::Assumption,
                "stubbed",
                span,
                format!("\\{name} was stubbed: its internals were not followed (`stubs:` in satex.yaml)"),
            );
        }
    }

    /// The unknown text a stub result stands for, typed with the narrowest
    /// class the configuration names. `None` for a box.
    fn stub_text(&mut self, result: &crate::project::config::StubResult, span: Span) -> Option<Vec<Token>> {
        use crate::project::config::{StubKind, StubResult};
        let dimension = TextClass::NUMBER.union(TextClass::LETTER);
        Some(match result {
            StubResult::Plain(StubKind::Nothing) => Vec::new(),
            StubResult::Plain(StubKind::Number) => {
                self.digits_in(crate::engine::value::Num::range(-2_147_483_647, 2_147_483_647), span)
            }
            StubResult::Number { number: [lo, hi] } => self.digits_in(crate::engine::value::Num::range(*lo, *hi), span),
            StubResult::Plain(StubKind::Dimen) => vec![self.unknown_text(Unk::Class(dimension, true, None, &[]), span)],
            StubResult::Plain(StubKind::Text) => vec![self.unknown_text(Unk::Any, span)],
            StubResult::Text { text } => {
                let (class, one) = match text.as_str() {
                    "digits" => (TextClass::DIGIT, true),
                    "number" => (TextClass::NUMBER, true),
                    "dimension" => (dimension, true),
                    "cs-free" => (TextClass(TextClass::ANY.0 & !TextClass::CS.0), false),
                    _ => (TextClass::ANY, false),
                };
                vec![self.unknown_text(Unk::Class(class, one, None, &[]), span)]
            }
            StubResult::Plain(StubKind::Box) | StubResult::Box { .. } => return None,
        })
    }

    /// A box side's interval from its two bounds; unbounded when absent.
    fn stub_dim(&mut self, bounds: &Option<[String; 2]>) -> crate::engine::mode::Dim {
        let Some([lo, hi]) = bounds else { return crate::engine::mode::Dim::ANY };
        let (lo, hi) = (self.stub_bound(lo, true), self.stub_bound(hi, false));
        crate::engine::mode::Dim::range(lo, hi)
    }

    /// One bound: a length register's current interval end, or a dimension
    /// in `pt`, `bp`, `in`, `cm`, `mm` or `sp` (a bare number is `pt`).
    fn stub_bound(&mut self, text: &str, low: bool) -> i64 {
        let max = crate::engine::value::MAX_DIMEN;
        let text = text.trim();
        if let Some(name) = text.strip_prefix('\\') {
            let sym = self.intern(name);
            let cell = match self.env.meaning(sym) {
                Meaning::Register(kind, n) => self.register_sym(kind, i64::from(n)),
                _ => sym,
            };
            return match self.env.num(cell) {
                Some((_, num)) => {
                    if low {
                        num.lo
                    } else {
                        num.hi
                    }
                }
                None => {
                    if low {
                        -max
                    } else {
                        max
                    }
                }
            };
        }
        let split = text.find(|c: char| c.is_alphabetic()).unwrap_or(text.len());
        let (number, unit) = text.split_at(split);
        let ratio = crate::engine::value::UNITS.iter().find(|(u, _, _)| *u == unit.trim() && *u != "mu");
        let per_pt = match (unit.trim(), ratio) {
            ("", _) => 65536.0,
            (_, Some(&(_, n, d))) => 65536.0 * n as f64 / d as f64,
            _ => return if low { -max } else { max },
        };
        match number.trim().parse::<f64>() {
            Ok(n) if low => (n * per_pt).floor() as i64,
            Ok(n) => (n * per_pt).ceil() as i64,
            Err(_) => {
                if low {
                    -max
                } else {
                    max
                }
            }
        }
    }

    fn read_arguments(&mut self, sym: Sym, m: &MacroDef) -> Vec<Vec<Token>> {
        let outer = std::mem::replace(&mut self.long_argument, m.long);
        let interrupted = std::mem::take(&mut self.runaway);
        let scanner = std::mem::replace(&mut self.scanner, Scanner::Matching(sym));
        let id = self.scan_begin();
        let mut arguments = match &m.arg_spec {
            Some(spec) => self.read_signature(spec),
            None => {
                let mask = self.rejoined_params(m);
                let outer = std::mem::replace(&mut self.scratch.rejoined, (mask, false));
                let arguments = self.match_parameter_text(&m.parameter_text);
                self.scratch.rejoined = outer;
                arguments
            }
        };
        if self.scan_end(id) {
            let unknown = self.unknown_text(Unk::Any, self.position_span());
            if let Some(last) = arguments.last_mut() {
                last.push(unknown);
            }
        }
        self.scanner = scanner;
        self.long_argument = outer;
        if self.runaway == Runaway::No {
            self.runaway = interrupted;
        }
        arguments
    }

    /// The `n` undelimited arguments of a call satex runs without its
    /// macro (an expl3 function it steps over, a modeled `\use:…`), read
    /// as TeX reads a `\long` macro's (tex.web §§ 336-339, 392): a file
    /// ending first ends the scan there, a runaway, and the call is
    /// dropped. `None` then, said as TeX says it.
    pub(crate) fn read_call_arguments(&mut self, sym: Sym, n: usize, span: Span) -> Option<Vec<Vec<Token>>> {
        let outer = std::mem::replace(&mut self.long_argument, true);
        let interrupted = std::mem::take(&mut self.runaway);
        let scanner = std::mem::replace(&mut self.scanner, Scanner::Matching(sym));
        let id = self.scan_begin();
        let mut arguments: Vec<Vec<Token>> = Vec::with_capacity(n);
        for _ in 0..n {
            if self.runaway != Runaway::No {
                break;
            }
            arguments.push(self.read_undelimited());
        }
        if self.scan_end(id) {
            let unknown = self.unknown_text(Unk::Any, self.position_span());
            if let Some(last) = arguments.last_mut() {
                last.push(unknown);
            }
        }
        self.scanner = scanner;
        self.long_argument = outer;
        let runaway = std::mem::replace(&mut self.runaway, interrupted);
        if runaway == Runaway::No {
            return Some(arguments);
        }
        if runaway == Runaway::Cut {
            self.loosen_lost_closers(&arguments, &[], span);
        }
        if runaway == Runaway::FileEnded {
            let name = self.name(sym).to_string();
            let message = format!("File ended while scanning use of \\{name}: its argument never closes");
            self.diagnose(Severity::Warning, "runaway-argument", span, message);
        }
        None
    }

    /// tex.web § 392/396: a macro not declared `\long` may not have `\par`
    /// in an argument.  TeX puts the `\par` back, reports "Paragraph ended
    /// before … was complete", and abandons the call, so nothing is
    /// substituted and the tokens read so far are dropped.
    /// After an `\outer` token (`long_state = outer_call`) the inserted `\par`
    /// ends even a `\long` call, silently: the outer token was reported.
    fn runaway_argument(&mut self, t: Token) -> bool {
        let outer = self.runaway == Runaway::Outer;
        if self.long_argument && !outer {
            return false;
        }
        let Tok::Cs(sym) = t.tok else { return false };
        if sym != self.par {
            return false;
        }
        self.unread(t);
        if !outer {
            self.runaway = Runaway::Par;
        }
        true
    }

    pub fn skip_spaces(&mut self) {
        while let Some(t) = self.next_token() {
            if !t.is_space() {
                self.unread(t);
                return;
            }
        }
    }

    /// The contents of a `{…}` group, braces stripped, nesting preserved.
    ///
    /// tex.web § 392: the group ends at the matching `}`, however far away.
    /// Argument scans expand nothing, so they read only what the input
    /// stack already holds or a file: they cannot run away, and no token
    /// budget cuts them short. Every read still costs a step.
    pub fn read_group_body(&mut self) -> Vec<Token> {
        let mut out = std::mem::take(&mut self.body);
        out.clear();
        let mut depth = 1usize;
        while let Some(t) = self.next_token() {
            if self.runaway_argument(t) {
                let unknown = self.unknown_argument(&out, t.span);
                self.body = out;
                return unknown;
            }
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) => {
                    depth -= 1;
                    if depth == 0 {
                        let body = out.to_vec();
                        self.body = out;
                        return body;
                    }
                }
                _ => {}
            }
            out.push(t);
        }
        let at = out.first().map(|t| t.span).unwrap_or_default();
        // A file that ended the scan is the call's error, reported there.
        if self.runaway != Runaway::FileEnded {
            self.diagnose(Severity::Unsupported, "unbalanced-group", at, "group never closes".into());
        }
        self.unread_all(&out);
        let unknown = self.unknown_argument(&out, at);
        self.body = out;
        unknown
    }

    /// Note an argument the call being described just read, if it read it
    /// from the file the call itself stands in and after the call.
    fn note_shape(&mut self, at: Span, item: &str) {
        let from_file = self.last_file;
        let Some(cs) = &mut self.call_shape else { return };
        let (_, call, shape, _) = Rc::make_mut(cs);
        if from_file != Some(call.file) || at.file != call.file {
            return;
        }
        if (at.line, at.col) < (call.line, call.col) {
            return;
        }
        shape.push_str(item);
    }

    /// Keep the fullest shape seen for a command: a call that leaves an
    /// optional argument out reads fewer items than one that gives it, and
    /// the fuller call is the one that describes the command.
    fn finish_shape(&mut self) {
        let Some(cs) = self.call_shape.take() else { return };
        let (sym, span, shape, _) = Rc::try_unwrap(cs).unwrap_or_else(|rc| (*rc).clone());
        self.note_call_finished(sym, span);
        if shape.is_empty() {
            return;
        }
        if let Some(capture) = &mut self.package_capture
            && capture.seg_call != Some((sym, span))
        {
            capture.log.shapes.push((sym, shape.clone()));
        }
        let slot = self.out.facts.shapes.entry(sym).or_default();
        if shape.len() > slot.len() {
            *slot = shape;
        }
    }

    /// TeX's undelimited argument: one token, or a braced group with the outer
    /// braces removed (The TeXbook, ch. 20).
    /// Takes the next token when it is one digit, known or not.
    fn digit_follows(&mut self) -> bool {
        use crate::engine::tex::{UNKNOWN_DIGIT, UNKNOWN_NONZERO};
        let Some(d) = self.next_token() else { return false };
        let digit = matches!(d.tok, Tok::Chr('0'..='9' | UNKNOWN_DIGIT | UNKNOWN_NONZERO, Catcode::Other));
        if !digit {
            self.unread(d);
        }
        digit
    }

    /// Whether a quarter of `limits.stack` is used since the run began ([`Machine::nested_out`]).
    fn stack_spent(&self) -> bool {
        self.stack_base.saturating_sub(stack_here()) > self.cfg.limits.stack.as_u64() as usize / 4
    }

    /// An undelimited argument (tex.web § 392). Its reads nest: typed text that may be empty
    /// takes the argument after it, and that read may meet such text again. Each level is
    /// counted with the steps around it against `limits.nesting`, the stack is the backstop.
    /// Past them the argument is unknown text and nothing more is read: what TeX takes stays in
    /// the input, read again as the next argument, as for text that may be empty.
    pub fn read_undelimited(&mut self) -> Vec<Token> {
        if self.step_depth + self.read_depth >= self.cfg.limits.nesting || self.stack_spent() {
            let span = self.position_span();
            self.diagnose(
                Severity::Unsupported,
                "argument-nesting-widened",
                span,
                format!("argument reads nested deeper than limits.nesting ({}): the argument is unknown text, and what it would take stays to be read", self.cfg.limits.nesting),
            );
            self.approximated = true;
            return vec![self.unknown_text(Unk::Any, span)];
        }
        self.read_depth += 1;
        let read = self.read_argument();
        self.read_depth -= 1;
        read
    }

    fn read_argument(&mut self) -> Vec<Token> {
        self.skip_spaces();
        match self.next_token() {
            None => Vec::new(),
            Some(t) if t.is_cat(Catcode::Begin) => {
                self.note_shape(t.span, "{}");

                self.read_group_body()
            }
            // In text a cut left, no error ([`Machine::cut_right_brace`]).
            Some(t) if t.is_cat(Catcode::End) && self.after_cut() => {
                self.unread(t);
                self.cut_right_brace(t.span, Vec::new())
            }
            // An unmatched `}` can never become an argument (tex.web § 395):
            // the `\par` inserted before it is read instead.
            Some(t) if t.is_cat(Catcode::End) => {
                self.extra_right_brace(t);
                self.read_undelimited()
            }
            Some(t) if self.runaway_argument(t) => Vec::new(),
            // TeX reads the first digit (or `-`). A slice of several places
            // is its first place and the rest; a number is a path per sign,
            // zero and length, on which it is a first place and the rest,
            // slices of it, so `\__int_div_truncate:NwNw #1#2` puts it back
            // together whole ([`Machine::digit_arms`]).
            Some(t) if let Some(num) = t.cs().and_then(|sym| self.typed_digits_of(sym)) => {
                let sym = t.cs().expect("typed digits are a name");
                if let Some((whole, k, i, j)) = self.typed_slice(sym) {
                    // The rest of a number whose length is open: a path per length.
                    if k == crate::engine::scan::OPEN && j == crate::engine::scan::OPEN && i > 0 {
                        let whole_num = self.typed_digits_of(whole).unwrap_or(num);
                        let arms = self.rest_arms(whole, whole_num, i, t.span);
                        if let [(_, text)] = &arms[..] {
                            let text = text.clone();
                            self.unread_all(&text);
                            return self.read_undelimited();
                        }
                        if self.split(sym, t.span, arms.len(), |m, arm| {
                            let (part, text) = &arms[arm];
                            let value =
                                crate::engine::value::Value::from_num(crate::engine::value::Quantity::Int, *part);
                            let live = m.refine_value(whole, value);
                            m.unread_all(text);
                            live
                        }) {
                            return self.read_undelimited();
                        }
                        self.longest_digits(t);
                        let Some((_, text)) = arms.last() else { return vec![t] };
                        self.unread_all(text);
                        return self.read_undelimited();
                    }
                    if j - i > 1 {
                        let whole_num = self.typed_digits_of(whole).unwrap_or(num);
                        let first = self.slice_token(whole, whole_num, (k, i, i + 1), t.span);
                        let rest = self.slice_token(whole, whole_num, (k, i + 1, j), t.span);
                        self.unread_all(&[first, rest]);
                        return self.read_undelimited();
                    }
                    return vec![t];
                }
                if (0..=9).contains(&num.lo) && num.hi <= 9 {
                    return vec![t];
                }
                // A test narrowed it to one number: its digits.
                if num.lo == num.hi {
                    let digits = self.text_tokens(&num.lo.to_string(), t.span);
                    self.unread_all(&digits);
                    return self.read_undelimited();
                }
                if self.part_digits(t, num) {
                    return self.read_undelimited();
                }
                // A macro that puts them back together reads them whole, as TeX
                // gives them. Else digits of any length part as TeX reads them
                // (tex.web § 392, one token per parameter): a `-` alone, the
                // magnitude after it, a `0` alone ([`Machine::part_signs`]),
                // then digits 1 to 9 first, by length as bounded ones.
                if self.scratch.rejoined.1 {
                    self.read_whole.insert(sym);
                    return vec![t];
                }
                if num.lo <= 0 && self.part_signs(t, num, true) || num.lo > 0 && self.part_lengths(t, num) {
                    return self.read_undelimited();
                }
                // No more paths may part by sign: whole, said so.
                self.read_whole.insert(sym);
                self.diagnose(
                    Severity::Assumption,
                    "digits-read-as-one-token",
                    t.span,
                    "a number of unknown digits was read as one argument where TeX reads its first digit, since no more paths may part; the macro is assumed to put it back together whole".into(),
                );
                vec![t]
            }
            // The rest of unknown text, perhaps none: a path where it is
            // empty, one where it is not ([`Machine::one_token`] reads that).
            Some(t) if let Some((class, false)) = self.typed_text_of(t) => {
                // Digits, perhaps none, before a digit (padding, as `#1.#2#3#4#5#6` over a printed
                // dimension and `00000` reads it): the argument is a digit either way, and what
                // stays is such digits again, the read digit their last. No path parts.
                if class == TextClass::DIGIT && self.digit_follows() {
                    let rest = self.unknown_text(Unk::Class(class, false, self.text_len(t), &[]), t.span);
                    self.unread(rest);
                    return vec![Token::new(Tok::Chr(crate::engine::tex::UNKNOWN_DIGIT, Catcode::Other), t.span)];
                }
                if self.split_rest(t, class) {
                    return self.read_undelimited();
                }
                // Digits of a bounded length: the longest spelling, read on.
                if class == TextClass::DIGIT && self.text_len(t).is_some() {
                    self.longest_digits(t);
                    let full = self.unknown_text(Unk::Class(class, true, self.text_len(t), &[]), t.span);
                    self.narrow_pending(t, &[full], false);
                    self.unread(full);
                    return self.read_undelimited();
                }
                // No more paths may part. TeX's argument is the text's first
                // token or, on its empty text, the next argument (tex.web
                // § 392): one argument covers both. Nothing behind the text
                // is taken, which may hold more: the next argument stays to
                // be read, a second time where the text was empty.
                let whole = class.meets(TextClass::new(TextClass::BRACE.0 | TextClass::CS.0));
                let first = match whole {
                    true => self.unknown_text(Unk::Of(&[&[t]]), t.span),
                    false => self.unknown_text(Unk::Class(class, true, Some(1), &[]), t.span),
                };
                let next = self.next_argument();
                if let Some((_, text)) = &next {
                    self.unread_all(text);
                }
                let len = self.text_len(t).map(|n| n.saturating_sub(1));
                if len != Some(0) {
                    let rest = self.unknown_text(Unk::Class(class, false, len, &[]), t.span);
                    self.unread(rest);
                }
                self.diagnose(
                    Severity::Assumption,
                    "rest-or-next-argument",
                    t.span,
                    "unknown text that may be empty was read as an argument where no more paths may part: the argument is its first token or the argument after it, which stays to be read".into(),
                );
                match next {
                    Some((read, _)) => vec![self.unknown_text(Unk::Of(&[&[first], &read]), t.span)],
                    None => vec![first],
                }
            }
            // One of several texts: the argument is that text's first token.
            Some(t) if self.one_of_matters(t) => match self.split_one_of(t) {
                true => self.read_undelimited(),
                // No more paths may part here: the argument is one of the
                // texts' first arguments, the rest one of their rests, both
                // still known. Unpaired, so it over-approximates.
                false if let Some((head, rest)) = self.one_of_first(t) => {
                    self.unread_all(&rest);
                    head
                }
                // A text with no token (empty, spaces only) takes the next
                // argument: each text gets that argument's text after it.
                false if let Some(u) = self.one_of_then_next(t) => {
                    self.unread(u);
                    self.read_undelimited()
                }
                // A text with no first argument of its own: the token stands
                // for its texts as one argument, and said so.
                false => {
                    self.diagnose(
                        Severity::Assumption,
                        "one-of-read-as-one-token",
                        t.span,
                        "text that is one of several was read as one argument; where its texts have more tokens than one, the rest is assumed not to matter".into(),
                    );
                    vec![t]
                }
            },
            // A printed number's sign or first digit, its digits after it
            // ([`LEAD_MARK`]).
            Some(t) if t.tok == Tok::Chr(crate::engine::tex::UNKNOWN_CHAR, Catcode::Other) => {
                let Some(rest) = self.next_token() else { return vec![t] };
                let first =
                    self.text_len(rest).filter(|_| self.is_lead(rest)).and_then(|n| self.lead_first(rest, true, n));
                if first.is_none() {
                    self.unread(rest);
                }
                vec![Token::new(first.unwrap_or(t.tok), t.span)]
            }
            // Typed text of one token or more is its first character, then
            // a rest of one character or none ([`Machine::one_token`]).
            Some(t) => {
                self.note_shape(t.span, "{}");
                match self.one_token(t, true) {
                    Some(t) => vec![t],
                    None => self.read_undelimited(),
                }
            }
        }
    }

    /// Typed digits `t` in `num` as TeX reads them, put back on a path per
    /// sign and length ([`Machine::digit_arms`]). `false` for digits of any
    /// length (a 32-bit value nothing bounds: a split keeps nothing of their
    /// bound), or where no more paths may part.
    pub(crate) fn part_digits(&mut self, t: Token, num: crate::engine::value::Num) -> bool {
        !crate::engine::scan::unbounded_digits(num) && self.part_lengths(t, num)
    }

    /// [`Machine::part_digits`] for digits of any length too.
    fn part_lengths(&mut self, t: Token, num: crate::engine::value::Num) -> bool {
        let Some(sym) = t.cs() else { return false };
        let arms = self.digit_arms(sym, num, t.span);
        if let [(_, text)] = &arms[..] {
            self.unread_all(text);
            return true;
        }
        if self.split(sym, t.span, arms.len(), |m, arm| {
            let (part, text) = &arms[arm];
            let live =
                m.refine_value(sym, crate::engine::value::Value::from_num(crate::engine::value::Quantity::Int, *part));
            m.unread_all(text);
            live
        }) {
            return true;
        }
        match arms.last() {
            Some((_, text)) if text.iter().all(|x| x.tok != t.tok) => {
                self.longest_digits(t);
                self.unread_all(text);
                true
            }
            _ => false,
        }
    }

    /// No more paths may part over digits `t` a read takes apart: it takes
    /// the longest spelling, one place per read, and says so.
    fn longest_digits(&mut self, t: Token) {
        self.diagnose(
            Severity::Assumption,
            "digits-read-longest",
            t.span,
            "no more paths may part over unknown digits read one by one: they are taken to have the most digits they may".into(),
        );
    }

    /// The undelimited parameters `#k` of `m` (bit k) that its body only
    /// puts back together with a delimited `#k+1` (`#1#2\sep`) or tests by
    /// the first character (`\if #1-`), `#k+1` only after `#k`: typed digits
    /// read there whole give the text TeX gives, and the test narrows them.
    fn rejoined_params(&self, m: &MacroDef) -> u32 {
        let items = &m.parameter_text.items;
        let body = &m.replacement_text;
        let tests = |t: &Token| {
            t.cs().is_some_and(|sym| {
                matches!(
                    self.env.meaning(sym),
                    Meaning::Primitive(Primitive::If(
                        crate::engine::builtins::Cond::Chars | crate::engine::builtins::Cond::Catcodes
                    ))
                )
            })
        };
        let mut mask = 0;
        for w in items.windows(3) {
            let [ParamItem::Param(k, _), ParamItem::Param(l, _), ParamItem::Lit(_)] = w else { continue };
            let (k, l) = (*k, *l);
            let rejoins = body.iter().enumerate().all(|(i, t)| match t.tok {
                Tok::Param(n) if n == k => {
                    body.get(i + 1).is_some_and(|x| x.tok == Tok::Param(l)) || i > 0 && tests(&body[i - 1])
                }
                Tok::Param(n) if n == l => i > 0 && body[i - 1].tok == Tok::Param(k),
                _ => true,
            });
            if rejoins && k < 32 {
                mask |= 1 << k;
            }
        }
        mask
    }

    /// Typed digits `t` in `num`, some negative, put back on a path each:
    /// `-` and their magnitude, or `t` without its negative part.
    pub(crate) fn part_sign(&mut self, t: Token, num: crate::engine::value::Num) -> bool {
        self.part_signs(t, num, false)
    }

    /// Typed digits `t` in `num` put back on a path per sign: `-` and their
    /// magnitude, `t` without its negative part. With `zero`, `0` is a path
    /// of its own, so `t` on the last one begins with a digit 1 to 9.
    fn part_signs(&mut self, t: Token, num: crate::engine::value::Num, zero: bool) -> bool {
        use crate::engine::value::{Num, Quantity, Value};
        let Some(sym) = t.cs() else { return false };
        let zero = zero && num.lo <= 0 && num.hi >= 0;
        let from = if zero { 1 } else { 0 };
        let arms: Vec<u8> = [(num.lo < 0, 0), (zero, 1), (num.hi >= from, 2)]
            .into_iter()
            .filter_map(|(on, arm)| on.then_some(arm))
            .collect();
        let arm_of = |m: &mut Self, arm: u8| match arm {
            0 => {
                let mut text = m.text_tokens("-", t.span);
                // A negative integer's magnitude is 1 or more: `\number` never prints `-0`. The
                // values from 0 up are the other arms', with zero parted off or not.
                let negative = Num::range(num.lo, num.hi.min(-1));
                text.extend(m.digits_in(crate::engine::scan::magnitude(negative), t.span));
                // Not narrowed: pgfmath's parser reads the same digits again
                // where a narrowed copy loses its operator (tikz bend).
                m.unread_all(&text);
                true
            }
            1 => {
                let text = m.text_tokens("0", t.span);
                m.unread_all(&text);
                m.refine_value(sym, Value::from_num(Quantity::Int, Num::range(0, 0)))
            }
            _ => {
                let live = m.refine_value(sym, Value::from_num(Quantity::Int, Num::range(from.max(num.lo), num.hi)));
                m.unread(t);
                live
            }
        };
        match arms[..] {
            [] => false,
            [0] => {
                arm_of(self, 0);
                true
            }
            [_] if !zero => false,
            [arm] => {
                arm_of(self, arm);
                true
            }
            _ => self.split(sym, t.span, arms.len(), |m, i| arm_of(m, arms[i])),
        }
    }

    /// Unknown digits taken as one token (an undelimited argument, the
    /// token `\futurelet` looks at) are their first digit, one character
    /// of category 12. The rest, perhaps none, is read next (tex.web § 465
    /// prints a number as characters). Read as an undelimited argument
    /// (`skip`), spaces go first (tex.web § 393): text that may hold them
    /// is its first other character, or, spaces only, none (`None`).
    pub(crate) fn one_token(&mut self, t: Token, skip: bool) -> Option<Token> {
        let Some((class, true)) = self.typed_text_of(t) else { return Some(t) };
        if let Some(c) = self.text_len(t).filter(|_| self.is_lead(t)).and_then(|n| self.lead_first(t, false, n)) {
            return Some(Token::new(c, t.span));
        }
        // One token read, the rest holds one fewer: none at a bound of 1.
        let len = self.text_len(t).map(|n| n - 1);
        let rest = (len != Some(0)).then(|| self.unknown_text(Unk::Class(class, false, len, &[]), t.span));
        let spaces = skip && class.meets(TextClass::SPACE);
        if let Some(c) = class.one_char() {
            if let Some(rest) = rest {
                self.unread(rest);
            }
            return Some(Token::new(c, t.span));
        }
        // Text over two categories: a path per category of its first
        // character, and one for spaces only. Braces and names stay one token.
        let chars = Self::class_chars(if spaces { class.without(TextClass::SPACE) } else { class });
        let arms = chars.len() + usize::from(spaces);
        let Some(sym) = t.cs().filter(|_| !chars.is_empty() && arms > 1) else { return Some(t) };
        let mut first = None;
        if !self.split(sym, t.span, arms, |_, arm| {
            first = chars.get(arm).copied();
            true
        }) {
            // No more paths may part: one character of the class, the rest
            // put back. Braces or names may make the first more: read whole.
            let head = if spaces { class.without(TextClass::SPACE) } else { class };
            if head.meets(TextClass::new(TextClass::BRACE.0 | TextClass::CS.0)) {
                return Some(t);
            }
            if let Some(rest) = rest {
                self.unread(rest);
            }
            return Some(self.unknown_text(Unk::Class(head, true, Some(1), &[]), t.span));
        }
        let first = first?;
        if let Some(rest) = rest {
            self.unread(rest);
        }
        Some(Token::new(first, t.span))
    }

    /// The first character of the integer digits `t` ([`LEAD_MARK`]), at
    /// most `n` of them, after a sign or digit where `sign`: a path for
    /// `-` (every digit still to come), for `0` (nothing after it, no
    /// leading zero) and for 1-9 (at most `n - 1` digits after it), the
    /// rest put back. `None` where no more paths may part.
    fn lead_first(&mut self, t: Token, sign: bool, n: u32) -> Option<Tok> {
        let span = t.span;
        let other = |c| Tok::Chr(c, Catcode::Other);
        let mut first = None;
        // The rest is made on the path that takes it: made before, it would
        // spend a rest serial ([`REST_SERIALS`]) where no path parts.
        let parted = self.split(t.cs()?, span, 2 + usize::from(sign), |m, arm| {
            let rest = match arm {
                0 => None,
                1 => (n > 1).then(|| m.unknown_text(Unk::Class(TextClass::DIGIT, false, Some(n - 1), &[]), span)),
                _ => Some(m.lead_digits(true, n, span)),
            };
            first = Some(other(['0', crate::engine::tex::UNKNOWN_NONZERO, '-'][arm]));
            if let Some(rest) = rest {
                m.unread(rest);
            }
            true
        });
        parted.then_some(first).flatten()
    }

    /// What a scan gives when it cannot stand behind what it read: text
    /// that is not known (tex.web § 392).  Dropping it would say the
    /// argument was empty, which the scan never earned.
    fn unknown_argument(&mut self, read: &[Token], span: Span) -> Vec<Token> {
        self.scan_abandoned = true;
        // A runaway scan drops the call and its arguments (tex.web § 396).
        if read.is_empty() || self.runaway != Runaway::No {
            return Vec::new();
        }
        // Typed by what the scan read: its classes and control sequences.
        vec![self.unknown_text(Unk::Of(&[read]), span)]
    }

    /// Whether `t` is wholly unknown text to a scan for `needle`: the
    /// unknown marker, or an unknown character that may be a token of
    /// `needle`. Not the rest of unknown text a scan split off: that is
    /// taken to hold no delimiter, so a loop that takes text apart ends
    /// (parting there again spends the command's choices on every pass,
    /// and hyperref's space loop then runs out of them).
    fn is_unknown_text(&self, t: Token, needle: &[Tok]) -> bool {
        t.tok == Tok::Cs(self.unknown)
            || matches!(t.tok, Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c))
                && self.may_hold(t, needle) == Some(true)
    }

    /// Whether the argument a scan reads ends inside the wholly unknown
    /// text `t`: a path each way ([`Machine::branch`]). `None` where no
    /// more paths may part: the caller reads on and over-approximates
    /// the other end ([`Machine::unforked_end`]).
    fn unknown_ends_argument(&mut self, t: Token) -> Option<bool> {
        let arm = match self.scratch.fork_needed {
            true => self.branch_needed(self.unknown, 2, t.span),
            false => self.branch(self.unknown, 2, t.span),
        };
        arm.map(|arm| arm == 0)
    }

    /// No path parted where the argument `out` may end at `out[at]`, inside
    /// it or before it: the scan read on to the real end, whose delimiter
    /// `after` it took. The argument from `out[at]` on is unknown text
    /// covering both ends, and what the other end leaves to run after the
    /// call (the tail, the delimiter) may run (D8). Its effects are done
    /// before the call's body, not after it.
    fn unforked_end(&mut self, mut out: Vec<Token>, at: Option<usize>, after: &[Token], span: Span) -> Vec<Token> {
        let Some(at) = at else { return out };
        let tail = out.split_off(at.min(out.len()));
        self.may_run_rest(&tail, after, span);
        if !tail.is_empty() {
            out.push(self.unknown_text(Unk::Of(&[&tail, &[]]), span));
        }
        self.diagnose(
            Severity::Imprecision,
            "unforked-argument-end",
            span,
            "an argument may end inside unknown text, but no more paths may part: it is read to its real end, as unknown text, and what the other end runs may have run".into(),
        );
        out
    }

    /// What an argument end no path took leaves to run: `tail`, the unknown
    /// or one-of tokens in it standing for any of their texts, then `after`.
    fn may_run_rest(&mut self, tail: &[Token], after: &[Token], span: Span) {
        let mut named = Vec::new();
        let mut texts: Vec<Rc<[Token]>> = vec![Rc::from([tail, after].concat())];
        for &x in tail {
            named.extend(self.typed_shape(x).map(|(_, _, n)| n).unwrap_or_default());
            texts.extend(self.one_of_members(x).unwrap_or_default());
        }
        let texts: Vec<&[Token]> = texts.iter().map(|x| &x[..]).collect();
        self.may_run(self.unknown, &named, &texts, span);
    }

    /// What a test or read taught one arm of unknown `from` (a typed rest,
    /// one of several texts): its copies in the lists waiting above the
    /// nearest file, or in the call read now where `one_call`, become `to`.
    /// A copy is the same token from the same place.
    pub(crate) fn narrow_pending(&mut self, from: Token, to: &[Token], one_call: bool) {
        let same = |t: &Token| t.tok == from.tok && t.span == from.span;
        let swap = |toks: &[Token]| -> Vec<Token> {
            toks.iter().flat_map(|t| if same(t) { to } else { std::slice::from_ref(t) }).copied().collect()
        };
        for frame in self.input.iter_mut().rev() {
            match frame {
                Frame::Tokens { toks, pos, .. } => {
                    if toks[*pos..].iter().any(same) {
                        let mut new = toks[..*pos].to_vec();
                        new.extend(swap(&toks[*pos..]));
                        *toks = Rc::from(new);
                    }
                    if one_call {
                        break;
                    }
                }
                Frame::Returned(tokens) => {
                    let before = tokens.len();
                    *tokens = swap(tokens);
                    self.held_tokens = (self.held_tokens + tokens.len()).saturating_sub(before);
                }
                _ => break,
            }
        }
    }

    /// An argument that is one one-of token, used more than once, is one
    /// choice: its copies carry one mark ([`Machine::narrow_one_of_copies`]).
    fn mark_one_choice(&mut self, m: &MacroDef, arguments: &mut [Vec<Token>]) {
        for (k, argument) in arguments.iter_mut().enumerate() {
            let [t] = &mut argument[..] else { continue };
            let mut uses = m.replacement_text.iter().filter(|x| x.tok == Tok::Param(k as u8 + 1));
            if let (Some(first), Some(_), true) = (uses.next(), uses.next(), self.one_of_members(*t).is_some()) {
                t.span = first.span;
                self.scratch.one_choice.insert((t.span, t.tok));
            }
        }
    }

    /// A path took `text` of one-of `t`. Copies of one argument waiting in
    /// the call read now took it too. Other tokens of the same texts may be
    /// other choices ([`Machine::one_of`] names a token by its texts).
    pub(crate) fn narrow_one_of_copies(&mut self, t: Token, text: &[Token]) {
        if self.scratch.one_choice.contains(&(t.span, t.tok)) {
            self.narrow_pending(t, text, true);
        }
    }

    /// The token lists waiting to be read above the nearest file, in
    /// reading order: what a scan sees without opening a file.
    fn pending_lists(&self) -> Vec<Token> {
        Self::pending_in(&self.input)
    }

    /// What a loop pass has left to read, ordered: first the lines its
    /// streams have left (a pass that reads a line of a known file is one
    /// of finitely many), then [`Machine::input_bound`], each `u32::MAX`
    /// where unbounded. A pass that begins with less ends by construction.
    /// Only a change of the stream half between passes reads the streams
    /// ([`Machine::compare_bounds`]): its value alone keys no package cache.
    pub(crate) fn pass_bound(&self, input: &Input, streams: &Streams) -> u64 {
        let lines = (!streams.contains_key(&ANY_STREAM)).then(|| {
            // An unread stream ([`deferred_line`]) may hold any number of lines.
            let left = |a: &At| match (a.lo == CLOSED, deferred_file(a)) {
                (true, _) => 0,
                (_, Some(_)) => u32::MAX as usize,
                _ => a.lines.len().saturating_sub(a.lo),
            };
            streams.values().map(|t| t.iter().map(left).max().unwrap_or(0)).sum::<usize>()
        });
        let tokens = self.input_bound(input);
        let lines = lines.map(|n| u32::try_from(n).unwrap_or(u32::MAX - 1));
        u64::from(lines.unwrap_or(u32::MAX)) << 32 | u64::from(tokens.unwrap_or(u32::MAX))
    }

    /// Reads the streams if a pass bound `bound` is compared with one of
    /// `before`, whose stream halves differ ([`Machine::pass_bound`]). Equal
    /// halves leave the tokens to decide, whatever the streams hold.
    pub(crate) fn compare_bounds(&self, before: impl IntoIterator<Item = u64>, bound: u64) {
        if before.into_iter().any(|b| b >> 32 != bound >> 32) {
            self.use_streams();
        }
    }

    /// The most tokens `input`'s token lists may hold, typed text by its
    /// bound; `None` when none of it is bounded.
    pub(crate) fn input_bound(&self, input: &Input) -> Option<u32> {
        let lists = input.iter().rev().map_while(|frame| match frame {
            Frame::Tokens { toks, pos, .. } => Some(&toks[*pos..]),
            Frame::Returned(tokens) => Some(&tokens[..]),
            _ => None,
        });
        let (sum, bounded) = self.tokens_bound(lists.flatten())?;
        bounded.then_some(sum)
    }

    /// The most tokens `text` may hold and whether unknown text is among
    /// them: typed text by its bound, one of several texts by the longest.
    fn tokens_bound<'t>(&self, text: impl Iterator<Item = &'t Token>) -> Option<(u32, bool)> {
        let (mut sum, mut bounded) = (0u32, false);
        for t in text {
            let n = match self.text_len(*t) {
                Some(n) => n,
                None => match self.one_of_nested(*t) {
                    explore::Nested::Open(inner) => {
                        let lens: Option<Vec<u32>> =
                            inner.texts.iter().map(|m| Some(self.tokens_bound(m.iter())?.0)).collect();
                        lens?.into_iter().max().unwrap_or(0)
                    }
                    explore::Nested::No if self.typed_shape(*t).is_none() && t.cs() != Some(self.unknown) => {
                        sum = sum.saturating_add(1);
                        continue;
                    }
                    // Unknown text, or a text that holds itself: no bound.
                    _ => return None,
                },
            };
            (sum, bounded) = (sum.saturating_add(n), true);
        }
        Some((sum, bounded))
    }

    fn pending_in(input: &Input) -> Vec<Token> {
        let mut rest = Vec::new();
        for frame in input.iter().rev() {
            match frame {
                Frame::Tokens { toks, pos, .. } => rest.extend_from_slice(&toks[*pos..]),
                Frame::Returned(tokens) => rest.extend(tokens.iter().rev().copied()),
                _ => break,
            }
        }
        rest
    }

    /// A scan for `delimiter` at level 0 over `text`: where the delimiter
    /// starts, or `None` when a `}` at level 0 comes first or it is not
    /// there.
    fn find_delimiter(text: &[Token], delimiter: &[Tok]) -> Option<usize> {
        let mut depth = 0usize;
        for (i, t) in text.iter().enumerate() {
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) if depth == 0 => return None,
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ => {}
            }
            if depth == 0 && text[i..].iter().zip(delimiter).filter(|(t, d)| t.tok == **d).count() == delimiter.len() {
                return Some(i);
            }
        }
        None
    }

    /// A delimited scan that read `out` and now meets `t`, one of several
    /// texts that may hold `delimiter`: each text is looked at in its
    /// place. A text the delimiter lies inside ends the argument there,
    /// with the text's prefix in it and its rest read next. A delimiter
    /// that only straddles a text's end is the caller's
    /// ([`Machine::straddles`]). `Unknown` when a text is not known in full,
    /// its unknown text may hold the delimiter, or no more paths may part:
    /// the caller then ends the argument at `t`, read as unknown text.
    fn scan_one_of(&mut self, t: Token, delimiter: &[Tok], out: &[Token], tail_free: bool) -> OneOfScan {
        let Some(texts) = self.one_of_members(t) else { return OneOfScan::Unknown };
        // Unknown text in a text may hold the delimiter, or go on one the
        // argument may end in.
        let continues = |m: &Self, x: &[Token]| {
            !tail_free && delimiter.len() > 1 && x.first().is_some_and(|f| m.hole(*f).is_some())
        };
        // Texts with unknown text that may hold the delimiter, known texts
        // without it, and known texts with it.
        let [mut dark, mut far, mut inside]: [Vec<usize>; 3] = Default::default();
        for (i, text) in texts.iter().enumerate() {
            match Self::find_delimiter(text, delimiter) {
                _ if continues(self, text) || self.hides_delimiter(text, delimiter) => dark.push(i),
                Some(_) => inside.push(i),
                None if explore::balanced(text) => far.push(i),
                None => return OneOfScan::Unknown,
            }
        }
        if !far.is_empty() {
            // No text holds it: the token is one more token of the argument,
            // unless a text ends in the delimiter's first tokens, which may
            // run on into what comes after (tex.web § 392): a path per text.
            if inside.is_empty() && dark.is_empty() {
                let begins = |x: &[Token]| {
                    let seen: Vec<Tok> = out.iter().chain(x).map(|t| t.tok).collect();
                    (1..delimiter.len().min(seen.len() + 1)).any(|j| seen[seen.len() - j..] == delimiter[..j])
                };
                if !far.iter().any(|&i| !texts[i].is_empty() && begins(&texts[i])) {
                    return OneOfScan::Pass;
                }
                return if self.split_one_of(t) { OneOfScan::Again } else { OneOfScan::Refused };
            }
            // The argument never ends in a text without the delimiter: a
            // path per kind, each with the token for its texts. Read as
            // unknown text instead, the scan would end in it on every pass
            // of a loop over it and never get past.
            let parts: Vec<Vec<usize>> = [dark, far, inside].into_iter().filter(|g| !g.is_empty()).collect();
            let parted = self.split_one_of_groups(t, t.span, &parts, |m, arm| {
                match &parts[arm][..] {
                    [one] => m.unread_all(&texts[*one]),
                    group => {
                        let token = m.one_of(group.iter().map(|&i| texts[i].clone()).collect(), t.span);
                        m.unread(token);
                    }
                }
                true
            });
            return if parted { OneOfScan::Again } else { OneOfScan::Refused };
        }
        // Unknown text may hold the delimiter or go on one: read as unknown.
        if !dark.is_empty() {
            return OneOfScan::Unknown;
        }
        let one = |m: &mut Self, parts: Vec<Rc<[Token]>>| -> Vec<Token> {
            let first = &parts[0];
            match parts.iter().all(|p| p.iter().map(|t| t.tok).eq(first.iter().map(|t| t.tok))) {
                true => first.to_vec(),
                false => vec![m.one_of(parts, t.span)],
            }
        };
        // The text before and after the delimiter part as two tokens of their
        // own, which lose which goes with which: a path per text instead
        // where the token is a macro's value read again later.
        if inside.len() > 1 && t.cs().is_some_and(|sym| self.one_of_owner(sym).is_some()) && self.code_apart(&texts) {
            return if self.split_one_of(t) { OneOfScan::Again } else { OneOfScan::Refused };
        }
        let mut argument = out.to_vec();
        let mut prefixes = Vec::new();
        let mut rests = Vec::new();
        for &i in &inside {
            let at = Self::find_delimiter(&texts[i], delimiter).expect("found above");
            prefixes.push(Rc::from(&texts[i][..at]));
            rests.push(Rc::from(&texts[i][at + delimiter.len()..]));
        }
        let back = one(self, rests);
        self.unread_all(&back);
        argument.extend(one(self, prefixes));
        OneOfScan::Argument(strip_braces(argument))
    }

    /// Whether `t` stands for one of several texts ([`Machine::one_of`])
    /// that a scan for `needle` cannot pass as one token: one of them may
    /// hold a token of the delimiter, or may be empty, so the delimiter
    /// could straddle it.
    fn one_of_hides(&self, t: Token, needle: &[Tok], before: Option<Option<Token>>) -> bool {
        let Some(texts) = self.one_of_members(t) else { return false };
        // A text that may be empty lets the delimiter straddle it, where
        // what came before may begin the delimiter.
        let straddles = match before {
            None => true,
            Some(None) => false,
            Some(Some(p)) => {
                delimiter_prefix(needle).contains(&p.tok) || self.may_hold(p, needle).is_some_and(|may| may)
            }
        };
        if straddles && (before.is_none() || needle.len() > 1) && self.token_class(t, false).empty {
            return true;
        }
        texts.iter().any(|text| {
            text.iter().enumerate().any(|(i, x)| match x.tok {
                _ if self.may_hold(*x, needle).is_some() => {
                    let prev = if i == 0 { before } else { Some(text.get(i - 1).copied()) };
                    self.typed_may_hold(*x, prev, needle)
                }
                _ => {
                    let class = self.token_class(*x, false);
                    class.empty || needle.iter().any(|d| class.may_be(*d))
                }
            })
        })
    }

    /// Everything up to the next occurrence of `delimiter` at brace level 0.
    /// `last`: no parameter of the call follows, so an end no path took is
    /// covered on one path ([`Machine::unforked_end`]). Before another
    /// parameter the ends leave the input at different places, which no one
    /// path covers: a hot site does not refuse that fork.
    fn read_delimited(&mut self, delimiter: &[Tok], last: bool) -> Vec<Token> {
        let mut out: Vec<Token> = Vec::new();
        let mut depth = 0usize;
        // Set once unknown text is read inside a group: it may hold a `{`
        // or `}`, so `depth` is only a guess from there on and the
        // delimiter found later is not known to be the real one.
        let mut fuzzy: Option<Span> = self.scan_fuzzy.take();
        // Where in `out` the argument first may have ended on a fork no
        // path took: the real end then runs what that end leaves too.
        let mut unforked: Option<usize> = None;
        let fork_end = |m: &mut Self, span: Span| match last {
            true => m.branch(m.unknown, 2, span),
            false => m.branch_needed(m.unknown, 2, span),
        };
        // Where unknown text at level 0 stands in `out`, on the path that
        // reads on past it: a `}` met before the delimiter then means the
        // argument ended in that text after all.
        let mut unknown_at: Option<usize> = None;
        // How many of the tokens just read stand in a project file.
        let mut from_file = 0usize;
        // Read on past unknown text at level 0 and no delimiter before a
        // `\par` or the end of the file: the argument ended in that text
        // after all (the other way TeX stops with an error), so what was
        // read after it goes back, for the scans it belongs to. The call
        // thus ends in its own text instead of eating the file.
        // Where the file stood before the scan first read from it ([`Machine::give_back`]).
        let mut mark: Option<SourceMark> = None;
        let ends_in_unknown = |m: &mut Self,
                               out: &mut Vec<Token>,
                               k: usize,
                               span: Span,
                               end: &str,
                               mark: &Option<SourceMark>|
         -> Vec<Token> {
            m.give_back(out, k + 1, mark.as_ref());
            m.unread_rest(out[k], delimiter, span);
            m.scan_abandoned = true;
            m.diagnose(
                Severity::Imprecision,
                "argument-ends-in-unknown",
                span,
                format!("a delimited argument ran on to {end} after unknown text; it is taken to end in that text"),
            );
            strip_braces(std::mem::take(out))
        };
        // Where a one-of-several token stands in `out`: reading past it into
        // an enclosing `\fi` is a join artifact, so the argument ends there.
        let mut joined_at: Option<usize> = None;
        let mut nesting = CondDepth::default();
        // Where short typed text stands in `out` ([`Machine::straddles`]).
        let mut straddled: Vec<usize> = Vec::new();
        // Unknown or one-of tokens of the delimiter match any token they
        // may be, so the argument ends at the earliest possible end.
        let span = self.position_span();
        let vague: Vec<Option<classes::TokenClass>> = (delimiter.iter())
            .map(|&d| Token::new(d, span))
            .map(|d| d.cs().filter(|&s| self.is_unknown_marker(s)).map(|_| self.token_class(d, false)))
            .collect();
        let matches = |i: usize, t: &Token| {
            t.tok == delimiter[i]
                || vague[i]
                    .as_ref()
                    .is_some_and(|c| !matches!(t.tok, Tok::Chr(_, Catcode::Begin | Catcode::End)) && c.may_be(t.tok))
        };
        // Where the argument of a call begun in library code first took the
        // document's own text. Run on to the file's end, the scan is no run
        // of the document: refuted where the document is assumed to
        // compile, else the text is given back and the argument is
        // unknown, so the document is still read.
        let mut source_at: Option<usize> = None;
        let begun_in_library = self.call_in_library;
        // Looked at only: asking [`Machine::after_cut`] at a file would end the taint.
        let behind_cut = self.cut_taint.is_some_and(|floor| {
            self.input.len() > floor && !matches!(self.input.last(), Some(Frame::File { .. } | Frame::Pseudo { .. }))
        });
        let gives_back = |m: &mut Self,
                          out: &mut Vec<Token>,
                          k: usize,
                          span: Span,
                          end: &str,
                          mark: &Option<SourceMark>,
                          fuzzy: Option<Span>|
         -> Vec<Token> {
            // Joined where the document goes on, such a path would carry
            // what library code did on no run into it. Past a refused fork
            // (`fuzzy`) the argument may have ended sooner: a run, kept.
            if m.cfg.compiles() && m.probe.is_none() && fuzzy.is_none() {
                m.refute();
                return Vec::new();
            }
            m.give_back(out, k, mark.as_ref());
            m.runaway = Runaway::No;
            m.scan_abandoned = true;
            m.diagnose(
                Severity::Warning,
                "argument-ends-in-unknown",
                span,
                format!("a delimited argument begun in library code ran on through the document to {end}; the document text is given back and the argument is unknown"),
            );
            out.push(m.unknown_text(Unk::Any, span));
            strip_braces(std::mem::take(out))
        };
        loop {
            if mark.is_none() {
                mark = self.source_mark(out.len());
            }
            let Some(t) = self.next_token() else {
                if let Some(k) = unknown_at
                    && k < out.len()
                {
                    let span = out[k].span;
                    return ends_in_unknown(self, &mut out, k, span, "the end of the file", &mark);
                }
                // Library code runs through the rest of the document only on
                // a run TeX would stop with an error: never the document's.
                if let Some(k) = source_at.filter(|_| self.runaway == Runaway::FileEnded) {
                    let span = out[k].span;
                    // An argument the document's own text began (`\cite[p.~3` never closed): the
                    // document opened what never closes, and TeX stops there (tex.web § 338).
                    // Not where the scan began behind a cut: its lists hold text no run has there.
                    if k == 0 && !behind_cut {
                        self.tex_error("File ended while scanning use of an argument begun here", span);
                    }
                    // Past the main file's end the document's end was read as
                    // an argument, not run: that is where the analysis ends.
                    if !self.input.iter().any(|f| matches!(f, Frame::File { .. })) {
                        let opener = self.scan_starts.last().map_or(span, |s| s.2);
                        self.ran_off.get_or_insert(opener);
                    }
                    return gives_back(self, &mut out, k, span, "the end of the file", &mark, fuzzy);
                }
                break;
            };
            // A placeholder stands where it was made: no text the document wrote.
            let placed = t.cs().is_some_and(|sym| self.is_unknown_marker(sym));
            if begun_in_library && source_at.is_none() && self.own_file(t.span.file) && !placed {
                source_at = Some(out.len());
            }
            // Past unknown text at level 0, source text is never read into
            // the argument: it ends in that text, so an approximation
            // gobbles no file.
            if self.last_file == Some(t.span.file)
                && let Some(k) = unknown_at
                && k < out.len()
            {
                out.push(t);
                let span = out[k].span;
                return ends_in_unknown(self, &mut out, k, span, "source text", &mark);
            }
            from_file = match self.last_file == Some(t.span.file) && self.own_file(t.span.file) {
                true => from_file + 1,
                false => 0,
            };
            if self.runaway_argument(t) {
                if let Some(k) = unknown_at
                    && k < out.len()
                {
                    self.runaway = Runaway::No;
                    return ends_in_unknown(self, &mut out, k, t.span, "a paragraph end", &mark);
                }
                return self.unknown_argument(&out, t.span);
            }
            // Unknown text (unknown digits too) may hold the delimiter: cut the
            // argument there once and read the rest as delimiter-free. Typed
            // text counts only where its class may hold a brace or `first`.
            let first = &delimiter[..1.min(delimiter.len())];
            let digits_pass = self.digits_pass(t, delimiter);
            // In a group no delimiter matches (tex.web § 392). Typed text
            // (balanced) that cannot hold all of the delimiter can only straddle
            // it ([`straddles`]), so it is read on as it is: its most tokens.
            let short = match (depth, self.typed_shape(t)) {
                // one at a time: two close ones may hold it between them
                (0, Some(_))
                    if !digits_pass
                        && self.may_hold(t, delimiter) == Some(true)
                        && !self.hides_delimiter(&[t], delimiter)
                        && straddled.last().is_none_or(|&q| out.len() - q >= delimiter.len()) =>
                {
                    Some(self.text_len(t).map_or(usize::MAX, |n| n as usize))
                }
                _ => None,
            };
            let unknown_text = short.is_none()
                && !digits_pass
                && (self.is_unknown_text(t, first) || (t.cs().is_some() && self.may_hold(t, first) == Some(true)))
                && (depth == 0 || self.may_hold(t, &[]) != Some(false));
            // A rest this call site put back itself: its fork is keyed by
            // (site, rest), not by where the text came from, so the levels
            // of a recursion that peels it are passes of one loop head and
            // forced convergence ends them (both arms kept).
            let own_rest = (unknown_text && depth == 0)
                .then_some(self.scratch.arg_site)
                .flatten()
                .filter(|&site| self.scratch.split_rests.contains_key(&(site, t.tok)));
            // The argument read so far ends in the delimiter's first `j`
            // tokens and the text may begin with the rest (tex.web § 392):
            // the delimiter ends in it, a path each way. Text too short for
            // the rest leaves it to what comes after.
            let mut tail_free = true;
            if depth == 0
                && let Some(j) = (1..delimiter.len()).rev().find(|&j| {
                    out.len() >= j
                        && short.is_none_or(|n| delimiter.len() - j <= n)
                        && out[out.len() - j..].iter().zip(delimiter).all(|(o, d)| o.tok == *d)
                        && self.may_begin(t, &delimiter[j..])
                })
            {
                let ends = match self.digits_all_begin(t, &delimiter[j..]) {
                    true => Some(0),
                    false => fork_end(self, t.span),
                };
                match ends {
                    Some(0) => {
                        out.truncate(out.len() - j);
                        // Digits of a known length keep their places after the delimiter's.
                        match self.digits_after(t, &delimiter[j..]) {
                            Some(Some(rest)) => self.unread_all(&rest),
                            Some(None) => {
                                self.refute();
                                return Vec::new();
                            }
                            None => self.unread_rest(t, &delimiter[j..], t.span),
                        }
                        self.scan_abandoned = true;
                        return strip_braces(out);
                    }
                    Some(_) => self.arm_assumed = true,
                    None => {
                        fuzzy = fuzzy.or(Some(t.span));
                        unforked.get_or_insert(out.len() - j);
                        tail_free = false;
                    }
                }
            }
            // Past that test the delimiter cannot begin before `t`.
            let before = match tail_free {
                true => Some(None),
                false => Some(out.last().copied()),
            };
            // A token for one of several texts is balanced, but at level 0
            // the delimiter may be among its texts. A path per text would
            // be exact, but multiplies the paths of every loop over such a
            // text (pgfmath's long division), so it is read as unknown text.
            let (mut passes, mut refused) = (false, false);
            if !unknown_text && depth == 0 && self.one_of_hides(t, delimiter, before) {
                match self.needed(!last, |m| m.scan_one_of(t, delimiter, &out, tail_free)) {
                    OneOfScan::Argument(argument) => return argument,
                    OneOfScan::Pass => passes = true,
                    OneOfScan::Again => continue,
                    // Read on: the end in it is covered where the scan ends.
                    OneOfScan::Refused => {
                        (passes, refused) = (true, true);
                        fuzzy = fuzzy.or(Some(t.span));
                        unforked.get_or_insert(out.len());
                        unknown_at = unknown_at.or(Some(out.len()));
                    }
                    OneOfScan::Unknown => {}
                }
            }
            if !passes && (unknown_text || (depth == 0 && self.one_of_hides(t, delimiter, before))) {
                // Wholly unknown text at level 0 may end the argument or be
                // part of it, the delimiter after: a path each way, and the
                // second where no more paths may part, since it never leaves
                // the real delimiter behind to run as text. One of several
                // texts ends it: the rest of the text is read next.
                let ends = match depth == 0 && unknown_text {
                    true => match (own_rest, t.cs()) {
                        // Forced convergence: past its budget a walk over this
                        // rest finds no more delimiters in it.
                        // The end in it is covered where the scan ends.
                        (Some(site), Some(_))
                            if self.scratch.split_rests[&(site, t.tok)] >= self.limits.rest_splits =>
                        {
                            unforked.get_or_insert(out.len());
                            Some(1)
                        }
                        (Some(site), Some(rest)) => {
                            *self.scratch.split_rests.get_mut(&(site, t.tok)).expect("own rest") += 1;
                            self.branch(rest, 2, site)
                        }
                        _ => fork_end(self, t.span),
                    },
                    false => None,
                };
                if depth == 0 && (!unknown_text || ends == Some(0)) {
                    out.push(self.split_prefix(t, delimiter));
                    self.unread_rest(t, delimiter, t.span);
                    // The delimiter may be inside the unknown text just
                    // split off: this scan gave up, not found it. A caller
                    // that keeps re-entering without shrinking is the
                    // unknown marker expanding into itself, caught cheaply
                    // by `abandon_repeat` rather than the full recursion budget.
                    self.scan_abandoned = true;
                    return strip_braces(out);
                }
                // Inside a group the text may hold the `}` that closes it,
                // so where the argument ends is not known from here on. At
                // level 0 the arm that holds no delimiter reads on exactly:
                // the other arm took the split.
                match ends {
                    Some(1) => self.arm_assumed = true,
                    _ => fuzzy = fuzzy.or(Some(t.span)),
                }
                if depth == 0 && unknown_text && ends.is_none() {
                    unforked.get_or_insert(out.len());
                }
                if depth == 0 && unknown_text {
                    unknown_at = unknown_at.or(Some(out.len()));
                }
            }
            if nesting.feed(self.cond_prim(t)).is_some()
                && !self.conds.is_empty()
                && let Some(k) = joined_at.or(unknown_at)
            {
                out.push(t);
                return ends_in_unknown(self, &mut out, k, t.span, "the end of a conditional open around it", &mark);
            }
            // One of several texts, one of which may hold the delimiter: a
            // path per text, each matched token by token (tex.web § 392).
            if !refused
                && !passes
                && self.one_of_members(t).is_some_and(|texts| texts.iter().any(|x| x.iter().any(|y| matches(0, y))))
                && self.needed(!last, |m| m.split_one_of(t))
            {
                continue;
            }
            if depth == 0 && joined_at.is_none() && self.one_of_members(t).is_some() {
                joined_at = Some(out.len());
            }
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                // A `}` that closes a group the argument did not open ends the
                // call: TeX reports "Argument of \x has an extra }" and
                // abandons it (tex.web § 395).  Reading on would swallow the
                // rest of the file looking for a delimiter that is not there.
                Tok::Chr(_, Catcode::End) if depth == 0 => {
                    // Read on past unknown text at level 0 and no delimiter
                    // before this `}`: the argument ended in that text (the
                    // other way TeX stops with an error), so what was read
                    // after it goes back, for the scans it belongs to.
                    if let Some(k) = unknown_at {
                        out.push(t);
                        self.give_back(&mut out, k + 1, mark.as_ref());
                        self.unread_rest(out[k], delimiter, t.span);
                        self.scan_abandoned = true;
                        self.diagnose(
                            Severity::Imprecision,
                            "argument-ends-in-unknown",
                            t.span,
                            "a delimited argument ran into the end of a group after unknown text; it is taken to end in that text".into(),
                        );
                        return strip_braces(out);
                    }
                    self.unread(t);
                    // Unknown text was read here, so this `}` may close a
                    // group that text opened. The engine never met this
                    // end; reporting it as the engine's error would be one
                    // satex invented.
                    if fuzzy.is_none() {
                        if self.after_cut() {
                            return self.cut_right_brace(t.span, out);
                        }
                        self.extra_right_brace(t);
                        continue;
                    }
                    self.diagnose(
                        Severity::Imprecision,
                        "argument-ends-in-unknown",
                        t.span,
                        "a delimited argument ran into the end of a group after unknown text; \
                         where it really ends is not known"
                            .into(),
                    );
                    return self.unknown_argument(&out, t.span);
                }
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ => {}
            }
            if short.is_some() || passes {
                straddled.push(out.len());
            }
            out.push(t);
            // A delimiter that straddles short typed text read before: a
            // path where it ends here, and one where the text holds other
            // characters.
            if depth == 0 {
                let found: Vec<(usize, (usize, usize))> = (straddled.iter().rev())
                    .flat_map(|&p| self.straddles(&out, p, delimiter).into_iter().map(move |c| (p, c)))
                    .collect();
                if let Some((p, (j, rest, others))) = found.into_iter().find_map(|(p, (j, m))| {
                    let need = &delimiter[j..j + m];
                    self.tail_split(out[p], need, j > 0).map(|(rest, others)| (p, (j, rest, others)))
                }) {
                    let ends = match others {
                        None => Some(0),
                        Some(_) => fork_end(self, t.span),
                    };
                    match ends {
                        Some(0) => {
                            let after = out.split_off(p - j);
                            out.extend(rest);
                            self.delimiter_met = true;
                            return self.found_end(out, &after, unforked, fuzzy);
                        }
                        // The texts that do not end so read on.
                        Some(_) => {
                            self.arm_assumed = true;
                            out[p] = others.expect("forked on it");
                        }
                        None => {
                            fuzzy = fuzzy.or(Some(t.span));
                            unforked.get_or_insert(p - j);
                        }
                    }
                }
            }
            if depth == 0 && out.len() >= delimiter.len() {
                let at = out.len() - delimiter.len();
                // A delimiter token of several values may match here or not
                // (tex.web § 392): a path each way, the second reads on.
                // Where no path may part, read on and keep the argument unknown.
                let vaguely = out[at..].iter().zip(delimiter).any(|(t, d)| t.tok != *d);
                let fits = out[at..].iter().enumerate().all(|(i, t)| matches(i, t));
                // A number as the one open token: each arm knows what it is then.
                let mut open = out[at..].iter().zip(delimiter).filter(|(t, d)| t.tok != **d);
                let digit = match (fits, open.next(), open.next()) {
                    (true, Some((t, d)), None) => self.digit_delimiter(*d, *t),
                    _ => None,
                };
                let narrow = |m: &mut Self, to: Option<crate::engine::value::Num>| match (digit, to) {
                    (Some((sym, ..)), Some(num)) => m.refine_value(
                        sym,
                        crate::engine::value::Value::from_num(crate::engine::value::Quantity::Int, num),
                    ),
                    _ => true,
                };
                let here = fits
                    && !matches!(digit, Some((_, None, _)))
                    && (!vaguely
                        || matches!(digit, Some((_, _, None)))
                        || match fork_end(self, out[at].span) {
                            Some(0) => {
                                if !narrow(self, digit.and_then(|d| d.1)) {
                                    self.refute();
                                    return Vec::new();
                                }
                                true
                            }
                            Some(_) => {
                                self.arm_assumed = true;
                                if !narrow(self, digit.and_then(|d| d.2)) {
                                    self.refute();
                                    return Vec::new();
                                }
                                false
                            }
                            None => {
                                fuzzy = fuzzy.or(Some(out[at].span));
                                unforked.get_or_insert(at);
                                false
                            }
                        });
                if here {
                    if from_file >= delimiter.len() && out[at].cs().is_some() {
                        self.carried.absorbed = Some(out[at].span);
                    }
                    let after = out.split_off(at);
                    self.delimiter_met = true;
                    return self.found_end(out, &after, unforked, fuzzy);
                }
            }
        }
        self.probe_wants(&out, delimiter, crate::analysis::probe::Want::Until);
        // A file that ended the scan has consumed them (tex.web § 396).
        if self.runaway == Runaway::No {
            self.unread_all(&out);
        }
        Vec::new()
    }

    /// A delimiter token `d` of typed digits against the digit `t` of the text: one token
    /// matches one character (tex.web § 392), so it matches where the number is that digit.
    /// The number, what it is where it matches and where it does not (`None`: never so).
    fn digit_delimiter(
        &self,
        d: Tok,
        t: Token,
    ) -> Option<(Sym, Option<crate::engine::value::Num>, Option<crate::engine::value::Num>)> {
        use crate::engine::value::Num;
        let (Tok::Cs(sym), Tok::Chr(c, Catcode::Other)) = (d, t.tok) else { return None };
        let (num, v) =
            (self.typed_digits_of(sym).filter(|_| self.typed_slice(sym).is_none())?, i64::from(c.to_digit(10)?));
        let miss = match v {
            _ if v == num.lo => Num::without_zero(num.lo + 1, num.hi, num.nz),
            _ if v == num.hi => Num::without_zero(num.lo, num.hi - 1, num.nz),
            0 => Num::without_zero(num.lo, num.hi, true),
            _ => Some(num),
        };
        Some((sym, num.meet(&Num::exact(v)), miss))
    }

    /// Where it may have ended sooner, at `unforked` on a fork no path took,
    /// both ends are covered ([`Machine::unforked_end`]); past a fuzzy read
    /// it is unknown text.
    fn found_end(
        &mut self,
        out: Vec<Token>,
        after: &[Token],
        unforked: Option<usize>,
        fuzzy: Option<Span>,
    ) -> Vec<Token> {
        let span = fuzzy.unwrap_or_else(|| self.position_span());
        let out = self.unforked_end(out, unforked, after, span);
        match fuzzy {
            Some(span) => self.unknown_argument(&out, span),
            None => strip_braces(out),
        }
    }

    /// Whether `delimiter` may end `out` straddling the short typed text
    /// at `p`, with at least one token after it: the `j` tokens before it
    /// begin the delimiter, the text holds the next `m` (all of it where
    /// `j > 0`, its end otherwise) and the tokens after it are the rest,
    /// each exactly (tex.web § 392). The tokens before it that belong to
    /// the delimiter and how many the text gives it.
    fn straddles(&self, out: &[Token], p: usize, delimiter: &[Tok]) -> Vec<(usize, usize)> {
        let Some(after) = out.len().checked_sub(p + 1).filter(|&n| n > 0 && n < delimiter.len()) else {
            return Vec::new();
        };
        let len = self.text_len(out[p]).map(|n| n as usize);
        let class = self.token_class(out[p], false);
        if out[p + 1..].iter().zip(&delimiter[delimiter.len() - after..]).any(|(o, d)| o.tok != *d) {
            return Vec::new();
        }
        let inside = delimiter.len() - after;
        (0..=inside.min(p))
            .filter_map(|j| {
                let m = inside - j;
                let fits = len.is_none_or(|n| m <= n) && (m > 0 || j > 0);
                let before = out[p - j..p].iter().zip(delimiter).all(|(o, d)| o.tok == *d);
                let held = delimiter[j..inside].iter().all(|d| class.may_be(*d));
                // Empty text: only where it may hold nothing.
                let empty = m > 0 || class.empty;
                (fits && before && held && empty).then_some((j, m))
            })
            .collect()
    }

    /// What unknown token `t` may be, one token by one: a test per
    /// delimiter token, its most tokens, whether it holds one at least.
    /// `None` for a known token; a class with braces is any text.
    fn hole(&self, t: Token) -> Option<(classes::TokenClass, Option<usize>, bool)> {
        let any = || (classes::TokenClass::any(), None, false);
        let (class, len, one) = match t.tok {
            Tok::Chr(..) if self.may_hold(t, &[]).is_some() => {
                (classes::TokenClass::of_text(TextClass::of(t.tok), true, Vec::new()), Some(1), true)
            }
            Tok::Cs(_) if let Some((_, one, _)) = self.typed_shape(t) => {
                (self.token_class(t, false), self.text_len(t).map(|n| n as usize), one)
            }
            Tok::Cs(_) if self.one_of_members(t).is_some() => {
                let class = self.token_class(t, false);
                let one = !class.empty;
                (class, None, one)
            }
            Tok::Cs(sym) if self.is_unknown_marker(sym) => any(),
            _ => return None,
        };
        // Typed text and one-of texts hold balanced braces only, which a
        // delimiter never matches; one unknown character may be a lone one.
        let lone = matches!(t.tok, Tok::Chr(..)) && class.may_brace();
        Some(if lone { any() } else { (class, len, one) })
    }

    /// Whether `text` may hold all of `delimiter` at level 0 where some
    /// unknown token in it gives part of it or is empty in between
    /// (tex.web § 392): a match of the delimiter over the text, an
    /// unknown token taking any run of tokens its class may be.
    fn hides_delimiter(&self, text: &[Token], delimiter: &[Tok]) -> bool {
        let n = delimiter.len();
        // Delimiter tokens matched so far, and whether an unknown token gave some.
        let mut open: Vec<(usize, bool)> = Vec::new();
        let mut depth = 0usize;
        for &x in text {
            let mut next: Vec<(usize, bool)> = Vec::new();
            let starts = open.iter().copied().chain([(0, false)]);
            match self.hole(x) {
                None => {
                    match x.tok {
                        Tok::Chr(_, Catcode::Begin) => depth += 1,
                        Tok::Chr(_, Catcode::End) => depth = depth.saturating_sub(1),
                        _ => {}
                    }
                    for (j, u) in starts.filter(|&(j, _)| depth == 0 && x.tok == delimiter[j]) {
                        match j + 1 == n {
                            true if u => return true,
                            true => {}
                            false => next.push((j + 1, u)),
                        }
                    }
                }
                Some(_) if depth > 0 => {}
                Some((class, len, one)) => {
                    let passes = self.digits_pass(x, delimiter);
                    for (j, _) in starts.filter(|&(j, _)| !passes || j > 0) {
                        // `q` delimiter tokens from the text of `x`.
                        for q in 0..=n - j {
                            if q > 0 && !class.may_be(delimiter[j + q - 1]) || len.is_some_and(|l| q > l) {
                                break;
                            }
                            match (j, j + q == n) {
                                // It holds it all, or its start ends it.
                                (_, true) if q > 0 => return true,
                                // Its end begins it.
                                (0, false) if q > 0 => next.push((q, true)),
                                // Wholly inside it.
                                (1.., false) if q > 0 || !one => next.push((j + q, true)),
                                _ => {}
                            }
                        }
                    }
                }
            }
            next.sort_unstable();
            next.dedup();
            open = next;
        }
        false
    }

    /// The texts of unknown `t` that may end in `need` (be it, where
    /// `exact`), less those tokens, and `t` narrowed to the texts that may
    /// not (`None`: every text does). `None` where no text may.
    fn tail_split(&mut self, t: Token, need: &[Tok], exact: bool) -> Option<(Vec<Token>, Option<Token>)> {
        let k = need.len();
        let Some(texts) = self.one_of_members(t) else {
            // Typed text: its rest is shorter by `k` and may be empty.
            let (class, _, cs) = self.typed_shape(t)?;
            let len = self.text_len(t);
            let rest = match len.map(|n| n.saturating_sub(k as u32)) {
                _ if exact => Vec::new(),
                Some(0) => Vec::new(),
                rest => vec![self.unknown_text(Unk::Class(class, false, rest, &cs), t.span)],
            };
            return Some((rest, Some(t)));
        };
        let (mut rests, mut others) = (Vec::<Rc<[Token]>>::new(), Vec::<Rc<[Token]>>::new());
        for text in texts {
            let known = text.iter().all(|x| self.hole(*x).is_none());
            let tail = text.len().checked_sub(k).filter(|&at| !exact || at == 0);
            match tail {
                Some(at) if same_toks(&text[at..], need) && text[at..].iter().all(|x| self.hole(*x).is_none()) => {
                    rests.push(Rc::from(&text[..at]));
                }
                _ if known => others.push(text),
                _ => {
                    // Unknown text in it: the rest is text of its class.
                    let mut joined = classes::TokenClass::default();
                    text.iter().for_each(|x| joined.join(self.token_class(*x, false)));
                    if need.iter().all(|d| joined.may_be(*d)) {
                        let rest = match self.cover(&[&text]) {
                            _ if exact => Vec::new(),
                            Some((class, _, _, cs)) => {
                                vec![self.unknown_text(Unk::Class(class, false, None, &cs), t.span)]
                            }
                            None => vec![self.unknown_text(Unk::Any, t.span)],
                        };
                        rests.push(Rc::from(rest));
                    }
                    others.push(text);
                }
            }
        }
        let first = rests.first()?.clone();
        let rest = match rests.iter().all(|r| r.iter().map(|x| x.tok).eq(first.iter().map(|x| x.tok))) {
            true => first.to_vec(),
            false => vec![self.one_of(rests, t.span)],
        };
        let others = match &others[..] {
            [] => None,
            [one] if one.len() == 1 => Some(one[0]),
            _ => Some(self.one_of(others, t.span)),
        };
        Some((rest, others))
    }

    /// `\def\a#1#{…}`: the final argument stops at the begin-group character,
    /// which the replacement text puts back (tex.web § 476).
    fn read_before_group(&mut self) -> Vec<Token> {
        let mut out: Vec<Token> = Vec::new();
        // Where the argument may have ended in unknown text no path took.
        let mut unforked = None;
        while let Some(t) = self.next_token() {
            if self.runaway_argument(t) {
                return self.unknown_argument(&out, t.span);
            }
            // One of several texts, one of which may hold the `{`: a path
            // per text, or the argument ends in it.
            let unknown_text = self.is_unknown_text(t, &[Tok::Chr('{', Catcode::Begin)]);
            if unknown_text {
                let ends = self.unknown_ends_argument(t);
                if ends != Some(true) {
                    if ends.is_none() {
                        unforked.get_or_insert(out.len());
                    }
                    out.push(t);
                    continue;
                }
            }
            if !unknown_text && self.one_of_hides(t, &[Tok::Chr('{', Catcode::Begin)], None) {
                match self.scan_one_of(t, &[Tok::Chr('{', Catcode::Begin)], &out, false) {
                    OneOfScan::Argument(argument) => return argument,
                    OneOfScan::Again => continue,
                    OneOfScan::Refused => {
                        unforked.get_or_insert(out.len());
                        out.push(t);
                        continue;
                    }
                    OneOfScan::Pass | OneOfScan::Unknown => {}
                }
            }
            if unknown_text || self.one_of_hides(t, &[Tok::Chr('{', Catcode::Begin)], None) {
                out.push(t);
                self.unread_rest(t, &[Tok::Chr('{', Catcode::Begin)], t.span);
                self.scan_abandoned = true;
                return strip_braces(out);
            }
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => {
                    // An empty argument leaves no trace in what a probe
                    // reads: it is told that text up to a `{` goes here.
                    if out.is_empty() {
                        self.probe_wants(&[t], &[t.tok], crate::analysis::probe::Want::Until);
                    }
                    return strip_braces(self.unforked_end(out, unforked, &[], t.span));
                }
                Tok::Chr(_, Catcode::End) => {
                    self.extra_right_brace(t);
                    continue;
                }
                _ => out.push(t),
            }
        }
        let open = [Tok::Chr('{', Catcode::Begin)];
        self.probe_wants(&out, &open, crate::analysis::probe::Want::Until);
        // A file that ended the scan has consumed them (tex.web § 396).
        if self.runaway == Runaway::No {
            self.unread_all(&out);
        }
        Vec::new()
    }

    /// One-of `t` met where literal `expected` is required: the rests of
    /// the texts that begin with it, as one, where texts that cannot match
    /// are refuted (library code only) and an empty text is followed by a
    /// token other than `expected`. `None` where that does not hold.
    fn empty_arm_refuted(&mut self, expected: Tok) -> bool {
        if !self.reading.is_some_and(|at| !self.own_file(at.file)) {
            return false;
        }
        let Some(next) = self.next_token() else { return false };
        self.unread(next);
        next.tok != expected
            && !self.is_unknown_text(next, &[expected])
            && self.one_of_members(next).is_none()
            && self.typed_shape(next).is_none()
            && !next.is_cat(Catcode::Space)
    }

    /// The texts `text` may hold after a first token `expected`, and
    /// whether it may be empty: one-of and typed leaders opened, texts
    /// that begin with another token gone. `None` past a few levels.
    fn after_literal(&mut self, text: &[Token], expected: Tok, depth: u8) -> Option<(Vec<Rc<[Token]>>, bool)> {
        let Some(&f) = text.first() else { return Some((Vec::new(), true)) };
        if f.tok == expected {
            return Some((vec![Rc::from(&text[1..])], false));
        }
        if depth > 3 {
            return None;
        }
        if let Some(members) = self.one_of_members(f) {
            if !self.walk(members.len()) {
                return None;
            }
            let (mut rests, mut empty) = (Vec::new(), false);
            for m in members.iter() {
                let joined: Vec<Token> = m.iter().chain(&text[1..]).copied().collect();
                let (r, e) = self.after_literal(&joined, expected, depth + 1)?;
                rests.extend(r);
                empty |= e;
            }
            return Some((rests, empty));
        }
        if let Some((class, one, cs)) = self.typed_shape(f) {
            let mut rests = Vec::new();
            if self.is_unknown_text(f, &[expected]) {
                let len = self.text_len(f).map(|n| n.saturating_sub(1));
                let mut rest = Vec::new();
                if len != Some(0) {
                    rest.push(self.unknown_text(Unk::Class(class, false, len, &cs), f.span));
                }
                rest.extend_from_slice(&text[1..]);
                rests.push(Rc::from(rest));
            }
            if one {
                return Some((rests, false));
            }
            let (r, e) = self.after_literal(&text[1..], expected, depth + 1)?;
            rests.extend(r);
            return Some((rests, e));
        }
        Some((Vec::new(), false))
    }

    /// One-of `t` met where literal `expected` is required and no path
    /// may part: the texts it may hold after the literal, as one. Texts
    /// that cannot begin with it raise "doesn't match" in library code
    /// and are refuted there. `None` elsewhere, or where an empty text
    /// could let the next token be the literal.
    fn literal_rests(&mut self, t: Token, expected: Tok) -> Option<Vec<Token>> {
        self.one_of_members(t)?;
        if !self.reading.is_some_and(|at| !self.own_file(at.file)) {
            return None;
        }
        let (mut fits, empty) = self.after_literal(&[t], expected, 0)?;
        if empty && !self.empty_arm_refuted(expected) {
            return None;
        }
        if fits.is_empty() {
            return None;
        }
        fits.dedup_by(|a, b| a.iter().map(|t| t.tok).eq(b.iter().map(|t| t.tok)));
        let first = fits[0].clone();
        Some(match fits.iter().all(|p| p.iter().map(|t| t.tok).eq(first.iter().map(|t| t.tok))) {
            true => first.to_vec(),
            false => vec![self.one_of(fits, t.span)],
        })
    }

    fn match_parameter_text(&mut self, text: &ParameterText) -> Vec<Vec<Token>> {
        let mut args: Vec<Vec<Token>> = vec![Vec::new(); text.arity as usize];
        let mut i = 0;
        // A call by a name of unknown spelling may reach a macro of more
        // parameters than it was written for: its list ends its arguments.
        let levels = std::mem::take(&mut self.scratch.family_call).then(|| self.live_levels());
        // Set once an undelimited parameter read unknown text, which is one
        // token standing for any number: where the call's later parameters
        // begin is not known from there on (tex.web § 392).
        let mut fuzzy: Option<Span> = None;
        // The unknown text that made the scan fuzzy.
        let mut hole: Option<Token> = None;
        while i < text.items.len() {
            match &text.items[i] {
                ParamItem::Lit(expected) => {
                    let mut t = self.next_token();
                    // Typed digits: TeX meets their first place or `-`, a
                    // path per arm. Where none may part, a `-` begins the
                    // negative ones, their magnitude follows.
                    if let Some(d) = t.filter(|d| d.tok != *expected)
                        && let Some(num) = d.cs().and_then(|sym| self.typed_digits_of(sym))
                    {
                        if num.lo >= 0 || *expected != Tok::Chr('-', Catcode::Other) {
                            self.unread(d);
                            t = self.read_undelimited().first().copied();
                        } else if self.part_sign(d, num) {
                            t = self.next_token();
                        } else {
                            self.diagnose(
                                Severity::Imprecision,
                                "unforked-argument-end",
                                d.span,
                                "a `-` required where no more paths may part: the number is taken to be negative"
                                    .into(),
                            );
                            let rest = self.digits_in(crate::engine::scan::magnitude(num), d.span);
                            self.unread_all(&rest);
                            i += 1;
                            continue;
                        }
                    }
                    // Unknown text may begin with the delimiter (the rest is
                    // read next) or be empty; one of several texts forks.
                    if let Some(t) = t
                        && !self.is_unknown_text(t, &[*expected])
                        && self.one_of_hides(t, &[*expected], None)
                    {
                        match self.needed(true, |m| m.scan_one_of(t, &[*expected], &[], false)) {
                            OneOfScan::Argument(argument) if argument.is_empty() => {
                                i += 1;
                                continue;
                            }
                            // tex.web § 398: text before the delimiter does
                            // not match the definition.
                            OneOfScan::Argument(before) => {
                                self.unread_all(&before);
                                self.probe_wants(&before, &[*expected], crate::analysis::probe::Want::Literal);
                                return args;
                            }
                            OneOfScan::Again => continue,
                            OneOfScan::Unknown | OneOfScan::Pass | OneOfScan::Refused => {}
                        }
                    }
                    // Unknown text: it begins with the delimiter, or it is
                    // empty and the delimiter follows (a path each way).
                    if let Some(t) = t
                        && self.is_unknown_text(t, &[*expected])
                    {
                        let refuted = self.empty_arm_refuted(*expected);
                        match if refuted { Some(true) } else { self.needed(true, |m| m.unknown_ends_argument(t)) } {
                            Some(true) => {}
                            Some(false) => continue,
                            // No path may part: the text begins inside it, and
                            // the rest is unknown text the parameters read on
                            // (D8; an unknown character is never empty).
                            None => {
                                self.diagnose(
                                    Severity::Imprecision,
                                    "unforked-argument-end",
                                    t.span,
                                    "required text may begin inside unknown text or after it, but no more paths may part: it is taken to begin inside, and what follows is read as unknown text".into(),
                                );
                                fuzzy.get_or_insert(t.span);
                            }
                        }
                    }
                    // No path may part on a one-of before a literal: the
                    // texts that cannot begin with it are refuted (library
                    // code compiles), the rest go on as one.
                    if let Some(t) = t
                        && let Some(rest) = self.literal_rests(t, *expected)
                    {
                        self.unread_all(&rest);
                        i += 1;
                        continue;
                    }
                    if let Some(t) = t
                        && (self.is_unknown_text(t, &[*expected]) || self.one_of_hides(t, &[*expected], None))
                    {
                        while let Some(ParamItem::Lit(_)) = text.items.get(i) {
                            i += 1;
                        }
                        self.unread_rest(t, &[*expected], t.span);
                        continue;
                    }
                    // Typed text that may hold the literal (a hull of a list of
                    // names, or text of no known class) begins with it, and
                    // stands for its own rest.
                    if let Some(t) = t
                        && t.tok != *expected
                        && let Some((class, ..)) = self.typed_shape(t)
                        && (class == TextClass::WIDE || self.token_class(t, false).may_be(*expected))
                    {
                        self.unread(t);
                        i += 1;
                        continue;
                    }
                    // Typed text that may be empty but cannot hold the
                    // literal matches only where it is empty (tex.web § 392):
                    // a path where it is, and one where TeX says "doesn't
                    // match". Text of no class is only the empty text.
                    if let Some(t) = t
                        && t.tok != *expected
                        && let Some((class, false, cs)) = self.typed_shape(t)
                    {
                        let only_empty = class == TextClass::EMPTY && cs.is_empty();
                        if only_empty || self.branch_needed(self.unknown, 2, t.span) != Some(1) {
                            continue;
                        }
                        self.arm_assumed = true;
                    }
                    // After unknown text the literal may be inside it: what
                    // was read is given back, and the parameters go on.
                    if let Some(t) = t
                        && t.tok != *expected
                        && fuzzy.is_some()
                    {
                        self.unread(t);
                        while let Some(ParamItem::Lit(_)) = text.items.get(i) {
                            i += 1;
                        }
                        self.scan_abandoned = true;
                        continue;
                    }
                    if let Some(t) = t
                        && t.tok != *expected
                    {
                        // tex.web § 398: "Use of \x doesn't match its
                        // definition". A probe learns what was wanted.
                        let wanted: Vec<Tok> = text.items[i..]
                            .iter()
                            .map_while(|item| match item {
                                ParamItem::Lit(tok) => Some(*tok),
                                ParamItem::Param(..) => None,
                            })
                            .collect();
                        self.probe_wants(&[t], &wanted, crate::analysis::probe::Want::Literal);
                        // The token is gone and the call is dropped.
                        self.runaway = Runaway::Mismatch;
                        return args;
                    }
                    i += 1;
                }
                ParamItem::Param(n, _) => {
                    let mut delimiter = Vec::new();
                    let mut j = i + 1;
                    while let Some(ParamItem::Lit(tok)) = text.items.get(j) {
                        delimiter.push(*tok);
                        j += 1;
                    }
                    let last = j == text.items.len();
                    let arg = if !delimiter.is_empty() {
                        self.scan_fuzzy = fuzzy;
                        self.delimiter_met = false;
                        let arg = self.read_delimited(&delimiter, last);
                        // Text that holds no token of the delimiter ends
                        // before the one met: the parameters after it
                        // stand where they are read (tex.web § 392).
                        if self.delimiter_met
                            && let Some(h) = hole
                            && !delimiter.iter().any(|d| self.token_class(h, false).may_be(*d))
                        {
                            (fuzzy, hole) = (None, None);
                        }
                        arg
                    } else if last && text.brace_end {
                        self.read_before_group()
                    } else if let Some(at) =
                        fuzzy.or_else(|| levels.filter(|&n| self.live_levels() < n).map(|_| self.position_span()))
                    {
                        fuzzy = Some(at);
                        // The token may be anywhere in the unknown text.
                        self.scan_abandoned = true;
                        vec![match hole {
                            Some(h) => self.unknown_text(Unk::Of(&[&[h]]), at),
                            None => self.unknown_text(Unk::Any, at),
                        }]
                    } else {
                        // A bare token of unknown text (not `{…}`, which is
                        // one argument whatever it holds). A name built around
                        // a gap is one control sequence (tex.web § 372) where it
                        // means one thing that does not expand; else it may stand
                        // for an expansion not made (`\expandafter` over it).
                        // Judged before and after the read: a one-of it split
                        // is a known text on each path, no hole.
                        let bare = |m: &Self, t: Option<Token>| {
                            t.and_then(|t| t.cs()).is_some_and(|sym| {
                                sym == m.unknown
                                    || m.is_unknown_name(sym) && (m.unknown_text_name(sym) || !m.one_unexpandable(sym))
                            })
                        };
                        self.skip_spaces();
                        let next = self.peek();
                        let before = bare(self, next);
                        self.scratch.rejoined.1 = self.scratch.rejoined.0 >> n & 1 == 1;
                        let arg = self.read_undelimited();
                        self.scratch.rejoined.1 = false;
                        if let [t] = arg[..]
                            && before
                            && bare(self, Some(t))
                        {
                            fuzzy = Some(t.span);
                            hole = Some(t);
                        }
                        arg
                    };
                    if let Some(slot) = args.get_mut(*n as usize - 1) {
                        *slot = arg;
                    }
                    i = j;
                }
            }
        }
        // `\def\a#{…}`, `\def\a x#{…}`: the `{` ending the parameter text is
        // a delimiter matched like any other, and the replacement text puts
        // it back (tex.web § 476, § 392).
        if text.brace_end
            && !matches!(text.items.last(), Some(ParamItem::Param(..)))
            && let Some(t) = self.next_token()
            && !t.is_cat(Catcode::Begin)
        {
            self.probe_wants(&[t], &[], crate::analysis::probe::Want::Group);
            self.unread(t);
        }
        args
    }

    /// A scanner read `token` looking for `what`: a keyword, or a quantity
    /// (`number`, `dimen`, `glue`, …), which a probe learns a primitive's
    /// grammar from (The TeXbook, chapter 24).
    pub(crate) fn probe_scans(&mut self, token: Token, what: &str) {
        let boxed = std::mem::take(&mut self.scratch.box_number);
        if let Some(ty) = crate::analysis::roles::Ty::scanned(what) {
            let ty = if boxed { crate::analysis::roles::Ty::Box } else { ty };
            crate::analysis::observe::arg_type(self, token.span, ty);
        }
        if let Some(watch) = &mut self.probe
            && token.span.file == watch.file
        {
            let entry = (token.span.col.saturating_sub(1) as usize, what.to_string());
            if !watch.scanned.contains(&entry) {
                watch.scanned.push(entry);
            }
        }
    }

    /// A probe run offered `found` where a parameter text wanted `wanted`
    /// (tex.web §§ 392, 398): the first such place is what the prober
    /// learns the command's input from.  Only the probe's own characters
    /// count. The text the macros hand each other is not the caller's.
    fn probe_wants(&mut self, found: &[Token], wanted: &[Tok], want: crate::analysis::probe::Want) {
        let Some(watch) = &self.probe else { return };
        let file = watch.file;
        if watch.demand.is_some() {
            return;
        }
        let Some(at) = found.iter().find(|t| t.span.file == file).map(|t| t.span.col.saturating_sub(1) as usize) else {
            return;
        };
        let toks: Vec<Token> = wanted.iter().map(|t| Token::new(*t, Span::default())).collect();
        let text = crate::engine::tex::detokenize(&toks, &self.out.interner);
        if let Some(watch) = &mut self.probe {
            watch.demand = Some(crate::analysis::probe::Demand { at, text, want });
        }
    }

    pub fn read_optional(&mut self, open: char, close: char) -> Option<Vec<Token>> {
        self.skip_spaces();
        let t = self.next_token()?;
        // Noted whether or not it is there: a call that looks for `[` accepts
        // one at this place, which is what the shape records.
        self.note_shape(t.span, &format!("{open}{close}"));
        if !t.is_char(open) {
            self.unread(t);
            return None;
        }
        let mut out = Vec::new();
        let mut depth = 0usize;
        while let Some(t) = self.next_token() {
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) => depth = depth.saturating_sub(1),
                Tok::Chr(c, _) if c == close && depth == 0 => return Some(out),
                _ => {}
            }
            out.push(t);
        }
        self.unread_all(&out);
        None
    }

    pub fn read_star(&mut self) -> bool {
        self.skip_spaces();
        match self.next_token() {
            Some(t) if t.is_char('*') => {
                self.note_shape(t.span, "*");
                true
            }
            Some(t) => {
                self.note_shape(t.span, "*");
                self.unread(t);
                false
            }
            None => false,
        }
    }

    /// What ltcmd hands the body for each argument: `\BooleanTrue` or
    /// `\BooleanFalse` for `s` and `t` (usrguide, "Boolean arguments"), and
    /// the marker `-NoValue-` for an optional argument that was left out
    /// and has no default (`\c_novalue_tl`, whose first `-` is a letter).
    fn read_signature(&mut self, spec: &ArgSpec) -> Vec<Vec<Token>> {
        use crate::engine::tex::ArgType;
        let boolean = |m: &mut Self, seen: bool| {
            let sym = m.intern(if seen { "BooleanTrue" } else { "BooleanFalse" });
            vec![Token::new(Tok::Cs(sym), Span::default())]
        };
        let no_value = |m: &mut Self, default: Option<&str>| match default {
            Some(text) => m.tokenize(text),
            None => "-NoValue-"
                .chars()
                .enumerate()
                .map(|(i, c)| {
                    let cat = if i == 0 || c != '-' { Catcode::Letter } else { Catcode::Other };
                    Token::new(Tok::Chr(c, cat), Span::default())
                })
                .collect(),
        };
        let mut out = Vec::with_capacity(spec.items.len());
        for item in &spec.items {
            let arg = match item {
                ArgType::Mandatory => self.read_undelimited(),
                // Only a `\def`'s own parameter text has these, and a macro
                // with a parameter text is matched by it, not by this reader.
                ArgType::Until(_) | ArgType::Literal(_) | ArgType::Keyword { .. } | ArgType::Quantity(_) => Vec::new(),
                ArgType::Star => {
                    let seen = self.read_star();
                    boolean(self, seen)
                }
                ArgType::TokenFlag(c) => {
                    self.skip_spaces();
                    let seen = match self.next_token() {
                        Some(t) if t.is_char(*c) => true,
                        Some(t) => {
                            self.unread(t);
                            false
                        }
                        None => false,
                    };
                    boolean(self, seen)
                }
                ArgType::Optional(default) => match self.read_optional('[', ']') {
                    Some(given) => given,
                    None => no_value(self, default.as_deref()),
                },
                ArgType::Delimited { open, close, default, .. } => match self.read_optional(*open, *close) {
                    Some(given) => given,
                    None => no_value(self, default.as_deref()),
                },
                ArgType::Embellishment(_) => Vec::new(),
            };
            out.push(arg);
        }
        out
    }

    /// Tokenize a string under the current catcodes, attributing every token
    /// to `at` so that synthesized material keeps a real source position.
    pub fn tokenize_at(&mut self, text: &str, at: Span) -> Vec<Token> {
        let mut tokens = self.tokenize(text);
        for token in &mut tokens {
            token.span = at;
        }
        tokens
    }

    /// Text a run wrote, read as a file's text reads (unknown text and numbers
    /// in intervals of their class), its tokens at `at`.
    fn tokenize_written(&mut self, text: &str, at: Span) -> Vec<Token> {
        let mut mouth = Mouth::new(text, 0);
        let mut out = Vec::new();
        while let Some(t) = mouth.next(&self.catcodes, &mut self.out.interner) {
            out.push(self.read_back(
                Token::new(t.tok, at),
                mouth.written.take(),
                (mouth.digit.take(), mouth.number.take()),
            ));
        }
        out
    }

    /// One line as the engine reads it from a file: the current
    /// `\endlinechar` is appended, and the line starts in state N.
    pub fn tokenize_line_at(&mut self, text: &str, at: Span) -> Vec<Token> {
        let text = format!("{text}\n");
        let mut mouth = Mouth::new(&text, 0);
        let mut out = Vec::new();
        while let Some(mut t) = mouth.next_with(&self.catcodes, &mut self.out.interner, self.end_line) {
            t.span = at;
            out.push(self.read_back(t, mouth.written.take(), (mouth.digit.take(), mouth.number.take())));
        }
        out
    }

    /// A token the mouth read from a file, a line or a `\scantokens` pseudo
    /// file: text the run wrote of a known class (`written`) reads back as
    /// that class, an unknown digit (`digit`) as [`Machine::written_digit`].
    fn read_back(
        &mut self,
        t: Token,
        written: Option<(TextClass, bool)>,
        (digit, number): (Option<char>, Option<(i64, i64)>),
    ) -> Token {
        // A number a run wrote in an interval (a join of runs that wrote 40
        // and 41): a number of its own in that interval, one per read.
        match (written, number) {
            (Some(_), Some((lo, hi))) => {
                return self.digits_in(crate::engine::value::Num::range(lo, hi), t.span).pop().unwrap_or(t);
            }
            // Its digits of other categories now (an active `1`): each spelling
            // as it reads now, while they are few, else unknown text.
            (None, Some((lo, hi))) if hi - lo < i64::from(self.cfg.limits.meaning_set) => {
                let texts = (lo..=hi)
                    .map(|n| {
                        self.tokenize(&n.to_string())
                            .into_iter()
                            .map(|x| Token::new(x.tok, t.span))
                            .collect::<Rc<[Token]>>()
                    })
                    .collect();
                return self.one_of(texts, t.span);
            }
            _ => {}
        }
        match (written, digit) {
            // Digits a run wrote of a number it did not know (a page in the `.aux`): a number
            // of its own, one per read. A name built from it (`\csname c@\page\endcsname`)
            // is then that number's name, so a definition under it meets later lookups.
            (Some((TextClass::DIGIT, true)), _) => {
                let num = crate::engine::value::Num::range(0, crate::engine::value::MAX_INT);
                self.digits_in(num, t.span).pop().unwrap_or(t)
            }
            (Some((class, one)), _) => self.unknown_text(Unk::Class(class, one, None, &[]), t.span),
            (_, Some(c)) => self.written_digit(c, t.span),
            _ => t,
        }
    }

    /// category 12: one of the digits of another category now, each as it
    /// reads (tex.web § 343), or the unknown digit for those still 12.
    fn written_digit(&mut self, c: char, span: Span) -> Token {
        let digits = crate::engine::tex::unknown_number_chars(c).unwrap_or_default();
        let mut toks: Vec<Tok> = (digits.chars())
            .map(|d| Tok::Chr(d, self.catcodes.get(d)))
            .filter(|t| !matches!(t, Tok::Chr(_, Catcode::Other)))
            .collect();
        if toks.len() < digits.chars().count() {
            toks.push(Tok::Chr(c, Catcode::Other));
        }
        self.one_of(toks.into_iter().map(|t| Rc::from([Token::new(t, span)])).collect(), span)
    }

    /// Tokenize a string under the current catcodes.
    pub fn tokenize(&mut self, text: &str) -> Vec<Token> {
        let mut mouth = Mouth::new(text, 0);
        let mut out = Vec::new();
        let Self { catcodes, out: analysis, .. } = self;
        while let Some(t) = mouth.next(catcodes, &mut analysis.interner) {
            out.push(t);
        }
        out
    }

    /// The ⟨control sequence⟩ a TeX assignment defines.  `get_r_token`
    /// (tex.web § 1215) skips spaces and takes one token, which has to be a
    /// control sequence. Unlike a LaTeX macro argument it never looks inside
    /// a group, so `\edef~{…}` on an active character defines nothing here
    /// rather than the first name the group happens to contain.
    pub fn read_r_token(&mut self) -> Option<Sym> {
        self.skip_spaces();
        let mut t = self.next_token()?;
        // One of several names: a path per name.
        if let Some(members) = self.one_of_members(t)
            && let Some(names) = members
                .iter()
                .map(|m| match **m {
                    [n @ Token { tok: Tok::Cs(_) | Tok::Chr(_, Catcode::Active), .. }] => Some(n),
                    _ => None,
                })
                .collect::<Option<Vec<Token>>>()
        {
            let mut arm = None;
            let groups: Vec<Vec<usize>> = (0..names.len()).map(|i| vec![i]).collect();
            if self.split_one_of_groups(t, t.span, &groups, |_, i| {
                arm = Some(i);
                i < names.len()
            }) {
                t = Token { span: t.span, ..*arm.and_then(|i| names.get(i))? };
            }
        }
        self.name_token = Some(t);
        match t.tok {
            Tok::Cs(sym) => {
                // A name an expl3 module function defines is a variable of that module. In the
                // project's text, only the first argument of the function it called on it is:
                // `\prop_get:NnN` stores into a `tl`.
                let own = self.own_file(t.span.file);
                let kind = |f: Sym| Some((crate::analysis::roles::VarKind::of_function(self.name(f))?, f));
                let var = match own {
                    true => self.project_call.filter(|(_, at)| *at == t.span).and_then(|(f, _)| kind(f)),
                    false => self.within.iter().find_map(|(f, _)| kind(*f)),
                };
                crate::analysis::observe::arg_type(
                    self,
                    t.span,
                    var.map_or(crate::analysis::roles::Ty::Cs, |(k, _)| crate::analysis::roles::Ty::Var(k)),
                );
                if let Some((kind, by)) = var
                    && own
                    && self.out.facts.vars.len() < self.cfg.limits.facts
                {
                    self.out.facts.vars.push(crate::analysis::facts::VarUse { name: sym, kind, by, span: t.span });
                }
                Some(sym)
            }
            Tok::Chr(c, Catcode::Active) => Some(self.active_sym(c)),
            _ => {
                self.probe_scans(t, "cs");
                self.unread(t);
                None
            }
        }
    }

    /// A control sequence argument: `\foo`, or `{\foo}` as LaTeX writes it.
    pub fn read_cs(&mut self) -> Option<Sym> {
        self.skip_spaces();
        let t = self.next_token()?;
        // A control sequence argument: `\newcommand\foo` and
        // `\newcommand{\foo}` are the same argument, written two ways.
        self.note_shape(t.span, "{}");
        match t.tok {
            Tok::Cs(sym) => Some(sym),
            Tok::Chr(c, Catcode::Active) => Some(self.active_sym(c)),
            Tok::Chr(_, Catcode::Begin) => {
                let body = self.read_group_body();
                body.iter().find_map(Token::cs)
            }
            _ => {
                self.unread(t);
                None
            }
        }
    }

    /// An argument read for its text value: names, options, file names.
    pub fn read_text(&mut self) -> String {
        let raw = self.read_undelimited();
        let expanded = self.expand_for_value(&raw);
        text_of(&expanded, &self.out.interner)
    }

    pub fn text_of(&self, toks: &[Token]) -> String {
        text_of(toks, &self.out.interner)
    }

    /// Expand parameterless macros so that `\usepackage{\mypackages}` and
    /// `\csname\@currname\endcsname` yield their text, and so that `\edef`
    /// stores what it would really store.
    ///
    /// Iterative, with one budget shared by the whole expansion: nesting
    /// multiplies, so a per-level cap would not bound anything.
    pub fn expand_for_value(&self, toks: &[Token]) -> Vec<Token> {
        /// Deep enough for the `\@currname`-style indirections packages use.
        const MAX_VALUE_DEPTH: u16 = 16;
        let budget = self.cfg.limits.expansion_tokens;
        let mut out = Vec::with_capacity(toks.len());
        let mut stack: Vec<(Rc<[Token]>, usize, u16)> = vec![(Rc::from(toks), 0, 0)];
        while let Some((source, position, depth)) = stack.last_mut() {
            let Some(token) = source.get(*position).copied() else {
                stack.pop();
                continue;
            };
            *position += 1;
            if out.len() >= budget {
                break;
            }
            match token.tok {
                Tok::Cs(sym) if *depth < MAX_VALUE_DEPTH => match self.env.meaning(sym) {
                    Meaning::Macro(m) if m.arity() == 0 && !m.replacement_text.is_empty() => {
                        let next = *depth + 1;
                        stack.push((m.replacement_text.clone(), 0, next));
                    }
                    _ => out.push(token),
                },
                _ => out.push(token),
            }
        }
        out
    }

    /// Whether the token being executed was read from a file rather than
    /// produced by an expansion.
    pub fn at_top_level(&self) -> bool {
        self.within.is_empty()
    }

    /// Make `node` depend on every name the expansion of `toks` meets, the
    /// ones [`Machine::expand_for_value`] expands and the ones it leaves in
    /// place: `\message{\thefoo}` reads `\thefoo` and the counter under it.
    pub fn reads_value(&mut self, node: NodeId, toks: &[Token]) {
        const MAX_VALUE_DEPTH: u16 = 16;
        // In meeting order (the edges' order), with a set beside it: a long walk was quadratic.
        let (mut seen, mut met): (Vec<Sym>, crate::fixed::LookupSet<Sym>) = Default::default();
        let mut stack: Vec<(Rc<[Token]>, u16)> = vec![(Rc::from(toks), 0)];
        while let Some((source, depth)) = stack.pop() {
            for (at, token) in source.iter().enumerate() {
                let sym = match token.tok {
                    Tok::Cs(sym) => sym,
                    Tok::Chr(c, Catcode::Active) => self.active_sym(c),
                    _ => continue,
                };
                // A name formed from characters: `\csname c@foo\endcsname`.
                let formed = match self.env.meaning(sym).prim() {
                    Some(Primitive::Csname) => {
                        let rest = &source[at + 1..];
                        let end = rest.iter().position(
                            |t| matches!(t.tok, Tok::Cs(s) if self.env.meaning(s).prim() == Some(Primitive::Endcsname)),
                        );
                        end.map(|end| self.text_of(&rest[..end]))
                    }
                    _ => None,
                };
                if let Some(name) = formed.filter(|n| !n.is_empty()) {
                    let formed = self.intern(&name);
                    if met.insert(formed) {
                        seen.push(formed);
                    }
                }
                if met.contains(&sym) || seen.len() >= self.cfg.limits.expansion_tokens {
                    continue;
                }
                met.insert(sym);
                seen.push(sym);
                if let Meaning::Macro(m) = self.env.meaning(sym)
                    && depth < MAX_VALUE_DEPTH
                {
                    stack.push((m.replacement_text.clone(), depth + 1));
                }
            }
        }
        for sym in seen {
            self.reads_definition_of(node, sym);
            // `\the\mycount` reads the register `\mycount` names.
            let storage = self.storage(sym);
            if storage != sym {
                self.reads_definition_of(node, storage);
            }
        }
    }

    /// tex.web § 405: blanks and an `=` read with expansion.
    pub fn read_equals(&mut self) {
        self.scan_optional_equals();
    }

    /// Skip the text of an arm that is not taken, as `pass_text` does
    /// (tex.web § 494): nested conditionals are counted, nothing is executed.
    /// Stops at `\fi`, and at `\else`/`\or` unless `to_fi`. Returns the
    /// primitive that ended the skip.
    /// `level` is the skipped conditional's frame's index on the stack,
    /// where it stands or, not pushed yet, will stand.
    pub fn pass_text(&mut self, to_fi: bool, at: Span, level: usize) -> Option<(Primitive, Span)> {
        let scanner = std::mem::replace(&mut self.scanner, Scanner::Skipping);
        let id = self.scan_begin();
        let found = self.pass_text_in(to_fi, at, level);
        self.scan_end(id);
        self.scanner = scanner;
        found
    }

    /// Whether satex approximated since the test of the conditional at `at`
    /// on `level` was read: what its skipped text holds may then not be
    /// TeX's. No record: unsure.
    fn skip_unsure(&self, at: Span, level: usize) -> bool {
        let now = (self.gaps_raised, self.scratch.approximations);
        self.scratch.cond_gaps.get(&(level, at)).is_none_or(|&then| then != now)
    }

    /// [`Self::pass_text`] for a conditional whose own test left conditionals
    /// open above it (tex.web § 498).  tex.web § 500: while it skips, a `\fi`
    /// of one of those ends that one and the skip goes on, and an `\or` or
    /// `\else` of one is passed over.  `base` is how deep the condition stack
    /// was before the conditional was read.
    pub(crate) fn pass_outer(&mut self, to_fi: bool, at: Span, base: usize) -> Option<(Primitive, Span)> {
        loop {
            match self.pass_text(to_fi, at, base)? {
                (Primitive::Fi, mark) if self.conds.len() > base => {
                    if let Some(inner) = self.conds.last() {
                        self.note_cond_mark(inner.at, mark, true);
                    }
                    self.pop_conditional();
                }
                (Primitive::Else | Primitive::Or, _) if self.conds.len() > base => {}
                found => return Some(found),
            }
        }
    }

    /// What skipped text sees of `t` (tex.web § 494): only control
    /// sequences, by [`Env::skip_prim`].
    pub(crate) fn cond_prim(&self, t: Token) -> Option<Primitive> {
        let Tok::Cs(sym) = t.tok else { return None };
        self.env.skip_prim(sym)
    }

    /// Skipping holds and expands nothing, so it reads only what the input
    /// stack holds or a file, and no token budget cuts it short.
    fn pass_text_in(&mut self, to_fi: bool, at: Span, level: usize) -> Option<(Primitive, Span)> {
        let mut nesting = CondDepth::default();
        loop {
            let Some(t) = self.next_token() else {
                // tex.web §§ 336, 362: a file that ends inside skipped text is
                // closed and `\fi` inserted. It ends this skip or one nested
                // level; the rest is skipped on in the file below.
                if !std::mem::take(&mut self.scratch.skip_ended) {
                    break;
                }
                let end = self.position_span();
                if nesting.feed(Some(Primitive::Fi)).is_some() {
                    return Some((Primitive::Fi, end));
                }
                // The conditional began in this file, which ends its level
                // ([`Machine::balance_conditionals`]). Past an approximation
                // the levels its skipped text opened may be none, so the
                // skip ends with the file, never reading on through the rest.
                let home = matches!(self.input.last(), Some(Frame::File { conds, .. }) if level >= *conds);
                if home && self.skip_unsure(at, level) {
                    let name = self.out.short_name(at.file).to_string();
                    self.diagnose(
                        Severity::Assumption,
                        "unbalanced-conditional",
                        end,
                        format!(
                            "skipping a conditional begun at {name}:{} after an approximation reached the end of the file it began in; the {} conditional(s) its skipped text opened are assumed to end there too",
                            at.line, nesting.0 + 1
                        ),
                    );
                    return Some((Primitive::Fi, end));
                }
                self.end_input_frame();
                continue;
            };
            if let Some(log) = &mut self.skip_log {
                log.push(t);
            }
            // A skip crossing into another file past an approximation ends here, as if
            // `\fi` were inserted (tex.web § 336); a marker forks the path
            // skipping on. Without one it is a deliberate skip (comment.sty).
            if self.last_file.is_some_and(|f| f != at.file) && self.skip_unsure(at, level) {
                self.unread(t);
                // A library conditional skipping on into the document's text
                // is no run of it (`analysis.assume_compiles`): it ends here.
                let ends = self.may_refute(at) && self.own_file(t.span.file);
                let name = self.out.short_name(at.file).to_string();
                let on = if ends { "it ends there" } else { "both its end there and the skip on are analyzed" };
                self.diagnose(
                    Severity::Imprecision,
                    "conditional-crosses-file",
                    t.span,
                    format!("skipping a conditional begun at {name}:{} reached another file's text; {on}", at.line),
                );
                if ends {
                    return Some((Primitive::Fi, t.span));
                }
                let nested = u8::try_from(nesting.0).unwrap_or(u8::MAX);
                let marker = self.intern(&format!("\u{2}skip crossing:{nested}:{to_fi}"));
                let meaning = Meaning::Primitive(Primitive::SkipCrossing { nested, to_fi });
                self.env.set(marker, crate::engine::env::Binding::builtin(meaning), true);
                self.unread(Token::new(Tok::Cs(marker), t.span));
                return Some((Primitive::Fi, t.span));
            }
            match nesting.feed(self.cond_prim(t)) {
                Some(Primitive::Fi) => return Some((Primitive::Fi, t.span)),
                Some(kind) if !to_fi => return Some((kind, t.span)),
                _ => {}
            }
        }
        self.diagnose(
            Severity::Unsupported,
            "unterminated-conditional",
            at,
            "no matching \\fi before the input ends".into(),
        );
        None
    }

    // A path's state, and the same written over a start saved before
    // (`save_into`): what it still shares with the running state is kept, so
    // a command that makes no choice pays no reference count or free for it.
    path_fields! {
        share input: input;
        share catcodes: catcodes;
        copy end_line: end_line;
        copy prefixes: prefixes;
        copy after_assignment: after_assignment;
        copy long_argument: long_argument;
        copy runaway: runaway;
        stack cds: cds;
        copy parted_by: parted_by;
        stack conds: conds;
        stack within: within;
        share env_stack: env_stack;
        share packages: packages;
        copy align_state: align_state;
        copy cell_base: cell_base;
        share section: section;
        share call_shape: call_shape;
        share summary_of: scratch.summary_of;
        share loop_bounds: scratch.loop_bounds;
        copy edef_depth: edef_depth;
        copy pdf_string: pdf_string;
        copy last_file: last_file;
        copy file_call: file_call;
        copy source_progress: source_progress;
        copy pages: pages;
        copy doc_mark: doc_mark;
        copy lines_read: lines_read;
        copy file_depth: file_depth;
        copy halted: halted;
        share streams: streams;
        share outputs: outputs;
        share pending: pending;
        share loaded: loaded;
        copy mode: mode;
        copy list: list;
        copy material: material;
        copy page_touched: page_touched;
        copy page_grew: page_grew;
        share natural: natural;
        copy main_tail: main_tail;
        copy main_depth: main_depth;
        share wild: wild;
        own quantity: quantity;
        copy noexpanded: noexpanded;
        copy last_named_cs: last_named_cs;
        copy source: source;
        copy identifying: identifying;
        own recent_file_spans: recent_file_spans;
        own file_calls: file_calls;
        copy reader: out.graph.reader;
        own scans: scans;
        copy at_join: at_join;
        copy fi_mark: fi_mark;
        copy mode_split: mode_split;
        copy approximated: approximated;
        copy blind: blind;
        copy arm: arm;
        copy read_outside: read_outside;
        copy cut_taint: cut_taint;
        share call_recs: call_recs;
        copy learn_forks: learn_forks;
        copy guard_seen: guard_seen;
        copy job_ended: job_ended;
        copy ran_off: ran_off;
        copy path_id: path_id;
        own scan_starts: scan_starts;
    }

    /// The state a command starts from, for its reruns ([`Machine::explore`]),
    /// written over the last unused one.
    fn save_start(&mut self) -> Box<PathState> {
        match self.spare_start.0.pop() {
            Some(mut start) => {
                self.save_into(&mut start);
                start
            }
            None => Box::new(self.save_path()),
        }
    }

    fn restore_path(&mut self, state: PathState) {
        self.loop_cut = None;
        // How often a name is being expanded is the number of its levels on
        // the input stack, so it follows the input instead of being copied.
        for (frames, delta) in [(std::mem::take(&mut self.input), -1), (state.input.clone(), 1)] {
            for frame in &frames {
                match frame {
                    Frame::Tokens { expanding: Some(sym), upper: false, .. } => self.bump_expanding(*sym, delta),
                    Frame::Pseudo { .. } => self.bump_expanding(self.pseudo_file, delta),
                    _ => {}
                }
            }
        }
        self.input = state.input;
        self.catcodes = state.catcodes;
        self.end_line = state.end_line;
        self.prefixes = state.prefixes;
        self.after_assignment = state.after_assignment;
        self.long_argument = state.long_argument;
        self.runaway = state.runaway;
        self.cds = state.cds;
        self.parted_by = state.parted_by;
        self.conds = state.conds;
        self.within = state.within;
        // A joined list ([`Machine::widen_input`]) is no call any more.
        let calls =
            self.input.iter().filter(|f| matches!(f, Frame::Tokens { expanding: Some(_), upper: false, .. })).count();
        if self.within.len() > calls {
            Rc::make_mut(&mut self.within).truncate(calls);
        }
        self.env_stack = state.env_stack;
        self.packages = state.packages;
        self.quantity = state.quantity;
        self.noexpanded = state.noexpanded;
        self.last_named_cs = state.last_named_cs;
        self.source = state.source;
        self.identifying = state.identifying;
        self.recent_file_spans = state.recent_file_spans;
        self.file_calls = state.file_calls;
        self.out.graph.set_reader(state.reader);
        self.scans = state.scans;
        self.at_join = state.at_join;
        self.fi_mark = state.fi_mark;
        self.mode_split = state.mode_split;
        self.approximated = state.approximated;
        self.blind = state.blind;
        self.arm = state.arm;
        self.read_outside = state.read_outside;
        (self.dropping, self.dropping_possible, self.dropping_breaks, self.dropping_nested) = state.dropping;
        self.cut_taint = state.cut_taint;
        self.call_recs = state.call_recs;
        let floor = self.call_recs.iter().rev().find_map(|r| r.memo_mark());
        self.set_memo_floor(floor);
        self.learn_forks = state.learn_forks;
        self.guard_seen = state.guard_seen;
        self.job_ended = state.job_ended;
        self.ran_off = state.ran_off;
        self.path_id = state.path_id;
        self.scan_starts = state.scan_starts;
        self.scan_cut = self.scan_starts.iter().any(|s| s.1);
        if self.call_recs.is_empty() {
            self.env.log_reads(false);
        }
        // Joined lists hold what they hold now ([`Machine::widen_input`]).
        self.held_tokens = (self.input.iter())
            .map(|f| match f {
                Frame::Returned(tokens) => tokens.len(),
                Frame::Tokens { held, .. } => *held,
                _ => 0,
            })
            .sum();
        self.align_state = state.align_state;
        self.cell_base = state.cell_base;
        self.section = state.section;
        self.call_shape = state.call_shape;
        self.scratch.summary_of = state.summary_of;
        self.scratch.loop_bounds = state.loop_bounds;
        self.edef_depth = state.edef_depth;
        self.pdf_string = state.pdf_string;
        self.last_file = state.last_file;
        self.file_call = state.file_call;
        (self.source_progress, self.lines_read) = (state.source_progress, state.lines_read);
        (self.doc_mark, self.pages) = (state.doc_mark, state.pages);
        self.file_depth = state.file_depth;
        self.halted = state.halted;
        self.streams = state.streams;
        self.outputs = state.outputs;
        self.pending = state.pending;
        self.loaded = state.loaded;
        self.mode = state.mode;
        self.list = state.list;
        self.material = state.material;
        self.page_touched = state.page_touched;
        self.page_grew = state.page_grew;
        self.natural.adopt(&state.natural);
        self.main_tail = state.main_tail;
        self.main_depth = state.main_depth;
        self.wild = state.wild;
    }

    /// Drop the conditionals above `depth`, with the control dependencies
    /// they pushed.
    pub(crate) fn drop_conditionals(&mut self, depth: usize) {
        while self.conds.len() > depth {
            if Rc::make_mut(&mut self.conds).pop().is_some_and(|frame| frame.dep) {
                Rc::make_mut(&mut self.cds).pop();
            }
        }
    }

    /// An undecided choice of `arms` ways (`usize::MAX` when not known):
    /// each is a path of its own ([`Machine::branch`]). `enter` puts the path
    /// at the start of arm `i`. Returns `false`, having done nothing, when no
    /// arm is entered or no more choices may be made here.
    pub fn split(&mut self, by: Sym, span: Span, arms: usize, enter: impl FnOnce(&mut Self, usize) -> bool) -> bool {
        let arm = match self.scratch.fork_needed {
            true => self.branch_needed(by, arms, span),
            false => self.branch(by, arms, span),
        };
        let Some(arm) = arm else { return false };
        if self.parted_by.is_none() {
            let on = self.force_reference(by, span);
            self.parted_by = Some(ControlDep { on, taken: arm == 0 });
        }
        // A replay that meets fewer arms than its script names: that arm
        // is gone, and its siblings cover the ones left. An arm that cannot
        // be entered is refuted alone.
        if arm >= arms {
            self.no_arm();
        } else if !enter(self, arm) {
            self.refute();
        }
        true
    }

    /// `f` with splits needed where `on` ([`Scratch::fork_needed`]).
    pub(crate) fn needed<R>(&mut self, on: bool, f: impl FnOnce(&mut Self) -> R) -> R {
        let outer = std::mem::replace(&mut self.scratch.fork_needed, on);
        let r = f(self);
        self.scratch.fork_needed = outer;
        r
    }

    /// One of the texts a file the build wrote may hold ([`texts_of`]), a
    /// path for each; where no more paths may part, their join.
    pub(crate) fn pick_text(&mut self, by: Sym, span: Span, file: String) -> String {
        let texts: Vec<String> = texts_of(&file).into_iter().map(str::to_string).collect();
        if texts.len() < 2 {
            return file;
        }
        let mut pick = None;
        if self.split(by, span, texts.len(), |_, arm| {
            pick = Some(arm);
            true
        }) && let Some(i) = pick
        {
            return texts[i].clone();
        }
        either_text(&file, "", 1)
    }

    /// A name that holds one of several meanings (a join left it so), about
    /// to be executed or compared: a path for each meaning, on which the
    /// name has that one.  Each path goes on with the command, so the paths
    /// part where the meanings act differently.
    pub fn split_meaning(&mut self, sym: Sym, span: Span) -> bool {
        self.split_meaning_by(sym, span, |_, _| None)
    }

    /// [`Machine::split_meaning`], a path per class of meanings `class`
    /// puts alike (an `\\ifx` answer): the name holds that class on it.
    /// Unclassed meanings (`None`) each part on their own.
    pub(crate) fn split_meaning_by(
        &mut self,
        sym: Sym,
        span: Span,
        class: impl Fn(&Self, &Meaning) -> Option<bool>,
    ) -> bool {
        // A name with a meaning of its own may only be undefined besides:
        // it is read with that meaning ([`crate::engine::env`]'s one-sided join),
        // unless a test (`\ifx`, `\ifdefined`) answers it apart from the undefined one.
        let Some((own, may)) =
            self.env.slot(sym).and_then(|b| Some((!matches!(b.meaning, Meaning::Unknown), b.may.clone()?)))
        else {
            return false;
        };
        // A one-of token keeps its meanings: refined, `text*` would call
        // itself forever.
        let one_of = self.name(sym).strip_prefix(UNKNOWN_NAME).is_some_and(|n| n.starts_with(explore::ONE_OF));
        let mut classes: Vec<(Option<bool>, Vec<Meaning>)> = Vec::new();
        for m in may.iter() {
            let c = class(self, m);
            match classes.iter_mut().find(|(k, _)| c.is_some() && *k == c) {
                Some((_, ms)) => ms.push(m.clone()),
                None => classes.push((c, vec![m.clone()])),
            }
        }
        let answered = classes.len() > 1 && classes.iter().all(|(c, _)| c.is_some());
        !one_of
            && (!own || answered)
            && self.may_split_meaning()
            && self.split(sym, span, classes.len(), |m, arm| {
                m.joined_arm();
                m.refine_to(sym, &classes[arm].1);
                // A name scan that joins its arms splits per name at its end: each name's
                // path takes this meaning again, so the text read after the name (an
                // `\\xdef` body over the same macro) agrees with the name built.
                m.note_took(sym, Narrowed::Texts(classes[arm].1.clone().into()));
                true
            })
    }

    /// A name built from partly unknown text (`\\csname h⟨digits⟩\\endcsname`),
    /// run: a path per meaning of the names of its family it may spell or
    /// names of unknown text were given, and one where it was never defined
    /// and is `\\relax` (tex.web § 372), which does nothing here. `false`
    /// when it is no such name or the family has any meaning or more than
    /// `limits.meaning_set`; it then runs as unknown text.
    /// The name keeps that meaning on its path, so each later read of the
    /// same token agrees with it; the caller goes on with it in the same
    /// step, as given back its paths would meet at once and join.
    pub(crate) fn split_family(&mut self, sym: Sym, span: Span) -> bool {
        if !matches!(self.env.meaning(sym), Meaning::Unknown) || self.env.slot(sym).is_some_and(|b| b.may.is_some()) {
            return false;
        }
        let Some((prefix, suffix)) = self.name_pattern(sym) else { return false };
        let Some(members) = self.family_meanings(&prefix, &suffix, self.name_gap_class(sym), self.name_number(sym))
        else {
            return false;
        };
        self.split(sym, span, members.len() + 1, |m, arm| {
            let meaning = members.get(arm).map_or(Meaning::Primitive(Primitive::Relax), Meaning::clone);
            m.refine(sym, meaning);
            true
        })
    }

    /// The meanings besides `\relax` of the names `prefix`, a gap of `gap`
    /// and `suffix` spell: those given to names of unknown text and those
    /// of the names bound that fit. `None` when any meaning was given or
    /// past `limits.meaning_set`.
    pub(crate) fn family_meanings(
        &self,
        prefix: &str,
        suffix: &str,
        gap: TextClass,
        num: Option<crate::engine::value::Num>,
    ) -> Option<Vec<Meaning>> {
        let limit = usize::from(self.limits.meaning_set);
        let mut members = self.wild.overlap_meanings(prefix, suffix)?;
        if members.len() > limit {
            return None;
        }
        for s in self.bound_names(prefix, suffix) {
            let name = self.out.interner.name(s);
            if self.is_unknown_name(s) || !gap_fits(&name[prefix.len()..name.len() - suffix.len()], gap, num) {
                continue;
            }
            let meaning = self.env.meaning(s);
            if matches!(meaning, Meaning::Undefined) || members.contains(&meaning) {
                continue;
            }
            if members.len() == limit {
                return None;
            }
            members.push(meaning);
        }
        Some(members)
    }

    /// A token for one of several texts of characters only, met in a
    /// paragraph: each text only adds its characters, so it is typeset as
    /// text of unknown width on one path instead of a path per text
    /// (`\alphalph`'s letters). In a vertical mode a letter starts a
    /// paragraph and an empty text does not, so there it still parts.
    pub(crate) fn characters_in_a_paragraph(&self, t: Token) -> bool {
        self.mode.within(crate::engine::mode::Modes::ANY_HORIZONTAL)
            && self.one_of_members(t).is_some_and(|texts| {
                texts
                    .iter()
                    .flat_map(|text| text.iter())
                    .all(|t| matches!(t.tok, Tok::Chr(_, Catcode::Letter | Catcode::Other | Catcode::Space)))
            })
    }

    /// A token for one of several texts ([`Machine::one_of`]), met where a
    /// read takes one token as it stands: a path per text, with that text
    /// in the token's place, so the read sees what TeX would. Bounded by
    /// `limits.choices` alone: it parts on text, not on a meaning. `false`
    /// when `t` is no such token or this command may part no further; the
    /// caller then reads it as unknown text.
    pub(crate) fn split_one_of(&mut self, t: Token) -> bool {
        self.split_one_of_at(t, t.span)
    }

    /// [`Machine::split_one_of`], the choice made at `site`: the code that
    /// reads the token, not where its texts were joined, so reads of one
    /// value at several places are no passes of one loop.
    pub(crate) fn split_one_of_at(&mut self, t: Token, site: Span) -> bool {
        let Some(texts) = self.one_of_members(t) else { return false };
        let groups: Vec<Vec<usize>> = (0..texts.len()).map(|i| vec![i]).collect();
        self.split_one_of_groups(t, site, &groups, |m, arm| {
            m.joined_arm();
            m.narrow_one_of_copies(t, &texts[arm]);
            m.unread_all(&texts[arm]);
            true
        })
    }

    /// A path per group of the texts `t` stands for ([`Machine::one_of`]),
    /// on which `t` holds that group alone: every later read of it on the
    /// path, wherever its copies went, agrees. One group parts nothing.
    pub(crate) fn split_one_of_groups(
        &mut self,
        t: Token,
        site: Span,
        groups: &[Vec<usize>],
        enter: impl FnOnce(&mut Self, usize) -> bool,
    ) -> bool {
        let (Some(sym), Some(texts)) = (t.cs(), self.one_of_members(t)) else { return false };
        let took = |m: &mut Self, arm: usize| {
            let kept: Vec<Rc<[Token]>> = groups[arm].iter().map(|&i| texts[i].clone()).collect();
            m.narrow_owner(sym, &kept);
        };
        if self.carried.made.get(&sym) != Some(&(self.carried.passes_joined, false)) {
            return self.split(sym, site, groups.len(), |m, arm| {
                took(m, arm);
                enter(m, arm)
            });
        }
        self.split(sym, site, groups.len(), |m, arm| {
            if groups[arm].is_empty() {
                return enter(m, arm);
            }
            took(m, arm);
            let kept: Vec<Meaning> = groups[arm].iter().map(|&i| explore::text_meaning(texts[i].clone())).collect();
            m.refine_may(sym, &kept);
            m.note_took(sym, Narrowed::Texts(kept.into()));
            enter(m, arm)
        })
    }

    /// The name one-of token `sym` was read from, if every make of it read
    /// that name and the name is unchanged since: each copy is its value.
    pub(crate) fn one_of_owner(&self, sym: Sym) -> Option<Sym> {
        let (owner, stamp) = (*self.carried.owners.get(&sym)?)?;
        (self.env.stamp_of(owner) == stamp).then_some(owner)
    }

    /// Whether `texts` differ in the control sequences they run, not only in
    /// data: a list's form (flat or linked), not a number's digits. Only
    /// then does a path keep apart what it took, as loop heads keep apart
    /// paths that differ in code ([`explore`]'s `data_apart`).
    fn code_apart(&self, texts: &[Rc<[Token]>]) -> bool {
        let code = |t: &Rc<[Token]>| -> Vec<Sym> {
            t.iter().filter_map(|x| x.cs()).filter(|&s| !self.is_unknown_marker(s)).collect()
        };
        texts.split_first().is_some_and(|(first, rest)| rest.iter().any(|t| code(t) != code(first)))
    }

    /// A path took `texts` of one-of token `sym`: the name it was read
    /// from holds the meanings with those texts, so a later read of the
    /// name agrees (TeX reads one value twice).
    fn narrow_owner(&mut self, sym: Sym, texts: &[Rc<[Token]>]) {
        let Some(owner) = self.one_of_owner(sym) else { return };
        let Some(may) = self.env.slot(owner).and_then(|b| b.may.clone()) else { return };
        let all: Vec<Rc<[Token]>> = may.iter().filter_map(|m| Some(m.as_macro()?.replacement_text.clone())).collect();
        if !self.code_apart(&all) {
            return;
        }
        let has = |m: &Meaning| {
            m.as_macro().is_some_and(|d| texts.iter().any(|t| explore::same_text(t, &d.replacement_text)))
        };
        let kept: Vec<Meaning> = may.iter().filter(|m| has(m)).cloned().collect();
        if !kept.is_empty() && kept.len() < may.len() {
            self.refine_to(owner, &kept);
        }
    }

    /// The open name scans built on with `sym` narrowed so.
    pub(crate) fn note_took(&mut self, sym: Sym, narrowed: Narrowed) {
        for n in self.scans.iter_mut().filter_map(|a| a.name.as_deref_mut()) {
            for took in &mut n.took {
                took.retain(|(s, _)| *s != sym);
                took.push((sym, narrowed.clone()));
            }
        }
    }

    /// [`Machine::split_one_of`] for a token a parameterless macro's whole
    /// text is, read just now from its expansion: each path also takes the
    /// macro to hold its text alone, as a name a join left several
    /// meanings does ([`Machine::split_meaning`]), so what a use of the
    /// value refines sticks to the macro.
    pub(crate) fn split_one_of_refining(&mut self, t: Token) -> bool {
        let owner = match self.input.last() {
            Some(Frame::Tokens { toks, pos, expanding: Some(sym), .. })
                if *pos == toks.len() && matches!(&toks[..], [only] if only.tok == t.tok) =>
            {
                Some(*sym)
            }
            _ => None,
        };
        let owned = owner.and_then(|sym| match self.env.meaning(sym) {
            Meaning::Macro(m)
                if m.parameter_text.items.is_empty()
                    && matches!(&m.replacement_text[..], [only] if only.tok == t.tok) =>
            {
                Some((sym, m))
            }
            _ => None,
        });
        let Some((owner, def)) = owned else { return self.split_one_of(t) };
        let Some(texts) = self.one_of_members(t) else { return false };
        let groups: Vec<Vec<usize>> = (0..texts.len()).map(|i| vec![i]).collect();
        self.split_one_of_groups(t, t.span, &groups, |m, arm| {
            let text = MacroDef { replacement_text: texts[arm].clone(), ..(*def).clone() };
            m.refine(owner, Meaning::Macro(Rc::new(text)));
            m.unread_all(&texts[arm]);
            true
        })
    }

    /// The texts a one-of token stands for, where each is characters a
    /// `\csname` name takes as they are.
    pub(crate) fn one_of_chars(&self, t: Token) -> Option<Vec<String>> {
        let texts = self.one_of_members(t)?;
        let chars = |text: &[Token]| -> Option<String> {
            text.iter()
                .map(|x| match x.tok {
                    Tok::Chr(c, cat) if !matches!(cat, Catcode::Active | Catcode::Begin | Catcode::End) => Some(c),
                    _ => None,
                })
                .collect()
        };
        texts.iter().map(|x| chars(x)).collect()
    }

    /// The undelimited argument of each text one-of token `t` stands for
    /// and the rest after it, each side one text or a one-of token. `None`
    /// where a text has no argument of its own: empty, spaces only, or
    /// beginning with `}` or an unmatched `{`.
    fn one_of_first(&mut self, t: Token) -> Option<(Vec<Token>, Vec<Token>)> {
        let texts = self.one_of_members(t)?;
        let mut heads: Vec<Rc<[Token]>> = Vec::new();
        let mut rests: Vec<Rc<[Token]>> = Vec::new();
        for text in &texts {
            let start = text.iter().position(|x| !x.is_cat(Catcode::Space))?;
            let end = match text[start] {
                x if x.is_cat(Catcode::End) => return None,
                x if x.is_cat(Catcode::Begin) => {
                    let mut depth = 0i32;
                    start
                        + text[start..].iter().position(|x| {
                            depth += i32::from(x.is_cat(Catcode::Begin)) - i32::from(x.is_cat(Catcode::End));
                            depth == 0
                        })?
                }
                _ => start,
            };
            let braced = text[start].is_cat(Catcode::Begin);
            let head = &text[start + usize::from(braced)..end + usize::from(!braced)];
            for (side, part) in [(&mut heads, head), (&mut rests, &text[end + 1..])] {
                if !side.iter().any(|x| explore::same_text(x, part)) {
                    side.push(part.into());
                }
            }
        }
        let one = |m: &mut Self, side: Vec<Rc<[Token]>>| match &side[..] {
            [only] => only.to_vec(),
            _ => vec![m.one_of(side, t.span)],
        };
        let head = one(self, heads);
        Some((head, one(self, rests)))
    }

    /// One-of `t` where a text holds no token: on it TeX's undelimited
    /// argument is the next one (tex.web § 392), so that argument's text,
    /// braces kept, goes after every text, and no path parts. `None` where
    /// no text is empty, or a `}`, a `\par` or a runaway comes next.
    fn one_of_then_next(&mut self, t: Token) -> Option<Token> {
        let texts = self.one_of_members(t)?;
        if !texts.iter().any(|x| x.iter().all(|y| y.is_cat(Catcode::Space))) {
            return None;
        }
        let (_, next) = self.next_argument()?;
        let texts = texts.iter().map(|x| Rc::from([&x[..], &next[..]].concat())).collect();
        Some(self.one_of(texts, t.span))
    }

    /// The next undelimited argument, and its text with its braces. `None`
    /// before a `}`, a `\par` or a runaway.
    fn next_argument(&mut self) -> Option<(Vec<Token>, Vec<Token>)> {
        self.skip_spaces();
        let open = self.next_token()?;
        self.unread(open);
        let par = !self.long_argument && open.cs() == Some(self.par);
        if open.is_cat(Catcode::End) || par {
            return None;
        }
        let read = self.read_undelimited();
        if self.runaway != Runaway::No || read.is_empty() && !open.is_cat(Catcode::Begin) {
            return None;
        }
        let text = match open.is_cat(Catcode::Begin) {
            true => [&[open][..], &read, &[Token::new(Tok::Chr('}', Catcode::End), open.span)]].concat(),
            false => read.clone(),
        };
        Some((read, text))
    }

    /// Whether a token for one of several texts may not stand for one
    /// undelimited argument: a text that is not one plain token.
    fn one_of_matters(&self, t: Token) -> bool {
        self.one_of_members(t).is_some_and(|texts| {
            texts.iter().any(|x| match &**x {
                [one] => {
                    matches!(one.tok, Tok::Chr(_, Catcode::Begin | Catcode::End | Catcode::Space))
                        || one.cs().is_some_and(|sym| self.is_unknown_marker(sym))
                }
                _ => true,
            })
        })
    }

    /// Whether a name that holds one of several meanings may split the run
    /// here. Past `meaning_splits` choices in one command it is read as a
    /// name of unknown meaning instead.
    pub(crate) fn may_split_meaning(&self) -> bool {
        self.choices.len() < usize::from(self.limits.meaning_splits)
    }

    /// A file the run reads without loading it as TeX source (`\openin`, an
    /// image): it is one of the analysis's files all the same.
    pub(crate) fn note_read_file(&mut self, path: &Path) {
        let path = path.display().to_string();
        self.note_opened(&path);
        self.register_file(path, LoadKind::Input);
    }

    /// The file of this run at `path`, compared by components (`a//b` is `a/b`).
    /// The index is used while it covers every file once.
    pub(crate) fn file_index(&self, path: &str) -> Option<usize> {
        if self.file_ids.len() == self.out.files.len() {
            return self.file_ids.get(Path::new(path)).copied();
        }
        self.out.files.iter().position(|f| Path::new(&f.path) == Path::new(path))
    }

    /// Whether a package's load is being recorded for its cache.
    pub(crate) fn capturing_package(&self) -> bool {
        self.package_capture.is_some()
    }

    pub fn register_file(&mut self, path: String, kind: LoadKind) -> FileId {
        // One spelling per file, however its path was joined (Windows takes `/`,
        // and `dir//file` is `dir/file`): cold and replayed runs name it alike.
        let path = if cfg!(windows) { path.replace('\\', "/") } else { path };
        let path = match path.contains("//") {
            true => std::path::Path::new(&path).components().collect::<PathBuf>().to_string_lossy().into_owned(),
            false => path,
        };
        if self.file_ids.len() != self.out.files.len() {
            self.file_ids.clear();
            for (i, f) in self.out.files.iter().enumerate() {
                self.file_ids.entry(PathBuf::from(&f.path)).or_insert(i);
            }
        }
        if let Some(i) = self.file_index(&path) {
            // A file opened before it is loaded (`\IfFileExists` reads it with `\openin` on older
            // kernels) is the package or class its load makes it.
            let known = &mut self.out.files[i].kind;
            if *known == LoadKind::Input && kind.is_package() {
                *known = kind;
            }
            return i as FileId;
        }
        if self.cfg.verbose >= 1 {
            crate::util::progress::note!("satex: reading {path}");
        }
        // Two files of one run with the same base name are indistinguishable in
        // every diagnostic that names one, so both are named by their
        // directory as well.
        let mut short = base_name(&path).to_string();
        if self.out.files.iter().any(|f| base_name(&f.path) == short) {
            for other in self.out.files.iter_mut().filter(|f| base_name(&f.path) == short) {
                other.short = qualified_name(&other.path);
            }
            short = qualified_name(&path);
        }
        self.file_ids.insert(PathBuf::from(&path), self.out.files.len());
        self.read_stamps.entry(path.clone()).or_insert_with(|| crate::caches::format::stamp(Path::new(&path)));
        self.out.files.push(FileInfo { path, kind, short });
        self.out.entry.push(None);
        (self.out.files.len() - 1) as FileId
    }

    /// `\input` has named a file: read it next. latex.ltx reads packages and
    /// classes this way too, in `\@onefilewithoptions`, with `\@currname` and
    /// `\@currext` naming the file and `\opt@⟨name⟩.⟨ext⟩` holding its options
    /// (ltclass.dtx).
    pub fn load(&mut self, name: &str, kind: LoadKind, span: Span, options: Vec<String>, required: Option<String>) {
        let (name, directory, kind, options) = self.kernel_file(name.trim(), kind, options);
        let name = name.as_str();
        // What the search looks for: the name with the directory the kernel
        // keeps in `\@currpath`, which is the only place a relative path
        // like `../template/` survives.
        let search = format!("{directory}{name}");
        // The load stands at the call from a file whose own text names the
        // file. A file the code of some other call opens stands at the
        // `\input` that opened it.
        let span = match self.file_call {
            Some((sym, call)) if self.call_names_file(sym, call, name) => call,
            _ => self.line_naming_file(name).unwrap_or(span),
        };
        let follow = match kind {
            _ if self.building_kernel => true,
            LoadKind::Package | LoadKind::Inherited => self.cfg.load.packages,
            LoadKind::Class => self.cfg.load.classes,
            _ => self.cfg.load.inputs || self.reading_format(),
        };
        let by = self.package();
        // `\input docstrip` reads the program whose batch-file commands
        // satex models. Its own code reads the `.dtx` and writes the files,
        // which an interpreter that does neither cannot follow.
        let modeled = self.docstrip && matches!(name, "docstrip" | "docstrip.tex");
        let mut status = if !follow || modeled {
            LoadStatus::NotFollowed
        } else if self.cfg.load.skip.iter().any(|p| p == name) {
            LoadStatus::Skipped
        } else if self.file_depth >= self.cfg.limits.file_depth {
            self.limit_reached("file_depth", span);
            LoadStatus::TooDeep
        } else {
            LoadStatus::NotFound
        };
        let resolved = if status == LoadStatus::NotFound {
            let base = self.base.clone();
            self.early_tool_file(name);
            let mut found = self.resolver.resolve(&search, kind, &base);
            // The directory is only where the kernel itself looked, so a
            // name that resolves without it names the same file.
            if found.is_none() && search != name {
                found = self.resolver.resolve(name, kind, &base);
            }
            found
        } else {
            None
        };
        // A file this run wrote is read as written (tex.web § 537).
        // One a program may have written holds text from outside the run: an unknown line, any lines.
        let written = match self.written_text(&search).filter(|_| status == LoadStatus::NotFound) {
            Some(None) if resolved.is_none() && self.engine_int(&format!("written.{name}")) != Some(1) => {
                self.read_outside = true;
                // the program's file, not the document's
                Rc::make_mut(&mut self.outputs).insert(Self::output_name(&search), None);
                Some(format!("{}\n", crate::engine::tex::UNKNOWN_ANY))
            }
            text => text.flatten(),
        };
        let resolved = match (&written, resolved) {
            (Some(_), None) => Some(self.base.join(&search)),
            (_, found) => found,
        };
        // Check if a case mismatch was detected when the resolve failed.
        if resolved.is_none()
            && status == LoadStatus::NotFound
            && let Some((_, found_name)) = self.resolver.case_mismatch(&search, kind)
        {
            let on_disk = self.intern(&found_name);
            status = LoadStatus::CaseMismatch { on_disk };
        }
        // A file this run has opened for writing is there to read, with what
        // satex, which writes nothing, does not have.
        if resolved.is_none()
            && status == LoadStatus::NotFound
            && self.engine_int(&format!("written.{name}")) == Some(1)
        {
            status = LoadStatus::NotFollowed;
        }

        let mut invalid = 0;
        let source =
            resolved.as_ref().filter(|_| written.is_none()).and_then(|path| match crate::project::overlay::read_bytes(
                path,
            ) {
                Ok(bytes) => {
                    let (text, bad) = crate::engine::source::decode_counted(&bytes);
                    invalid = bad;
                    // A `.dtx` read as an input is read the way docstrip reads it.
                    Some(match crate::project::literate::Literate::of(path) {
                        Some(crate::project::literate::Literate::Dtx) => {
                            crate::project::literate::code_view(&text, &self.resolver.guards(name, kind))
                        }
                        _ => text,
                    })
                }
                Err(_) => {
                    status = LoadStatus::Unreadable;
                    None
                }
            });
        let site = by.unwrap_or_else(|| self.intern(name));
        let mut ends_at = None;
        let source = source.or(written).map(|text| {
            // Each text is shorter than the file: no path reads past this mark.
            if texts_of(&text).len() > 1 {
                ends_at = Some(self.source_progress + text.chars().count() as u64 + 1);
            }
            self.pick_text(site, span, text)
        });
        // XeTeX reads a replacement character there, which satex does too;
        // LuaTeX stops with "String contains an invalid utf-8 sequence",
        // which satex cannot follow.
        if invalid > 0 && self.out.plugins.engine == crate::project::config::Engine::LuaTeX {
            self.diagnose(
                Severity::Unsupported,
                "invalid-utf8",
                span,
                format!(
                    "{name} holds {invalid} bytes that are no UTF-8, which luatex stops on; read as XeTeX reads them"
                ),
            );
        }
        if source.is_some() {
            status = LoadStatus::Read;
        }
        self.note_unresolved(name, kind, status, None, span);
        if kind.is_package() {
            Rc::make_mut(&mut self.loaded).push(name.to_string());
            for option in &options {
                let key = option.split('=').next().unwrap_or(option).trim().to_string();
                self.occurrence(OccKind::PassedOption, key, Some(name.to_string()), span);
            }
        }
        let file = resolved.as_ref().map(|path| {
            let display = path.display().to_string();
            self.register_file(display, kind)
        });
        // The file the run is about, loaded by the document made for it: the text it was
        // given, and no package to its own definitions.
        let about = self.alone.as_ref().map(|(text, _)| text.clone()).filter(|_| file == Some(self.out.main_file));
        let source = about.as_ref().map(|text| text.to_string()).or(source);
        let call = self.file_call.map(|(_, at)| at).filter(|at| self.own_file(at.file));
        self.out.facts.loads.push(Load {
            name: name.to_string(),
            kind,
            options: options.clone(),
            span,
            by,
            file,
            path: resolved.as_ref().map(|p| p.display().to_string()),
            status,
            required,
            provided: None,
            depth: self.file_depth,
            certain: self.exact(),
            call,
        });
        let load = self.out.facts.loads.len() - 1;
        let (Some(source), Some(id)) = (source, file) else { return };
        // Where this file's definitions become visible, expressed in the main
        // file: the load site, or whatever made the loading file visible.
        let entry = if span.file == self.out.main_file {
            Some(span)
        } else {
            self.out.entry.get(span.file as usize).copied().flatten()
        };
        if let Some(slot) = self.out.entry.get_mut(id as usize) {
            *slot = entry;
        }
        if kind == LoadKind::Class && self.class_options.is_empty() {
            self.class_options = options.clone();
        }
        let package = (kind.is_package() && about.is_none()).then(|| self.intern(name));
        if let Some(sym) = package {
            if self.packages.is_empty() {
                self.load_start.get_or_insert(self.out.steps);
            }
            Rc::make_mut(&mut self.packages).push((sym, options));
        }
        self.identifying = Some(load);
        // The file the run is about stands where a main file does: what it loads is its own.
        self.file_depth += u16::from(about.is_none());
        self.out.timings.enter_file(id);
        if self.own_file(id) {
            let opened = Span { file: id, line: 0, col: 0 };
            let letters = self.letters();
            self.out.facts.letters.extend(letters.into_iter().map(|c| (opened, c, true)));
        }
        let file = self.cfg.trace.then(|| self.out.file_name(id).to_string());
        self.record_with(Step::OpenFile, package.unwrap_or(Sym(0)), span, || file);
        let depth = self.env.depth();
        let conds = self.conds.len();
        if let Some(path) = resolved.as_ref() {
            self.note_opened(&path.display().to_string());
        }
        self.file_calls.push((id, self.file_call));
        // An `\endinput` still waiting on the line that opened this file
        // belongs to this file now (tex.web § 362), so the file ends after
        // its first line.  The package cache replays a file whole and would
        // record a truncated one, so a pending flag reads the file itself.
        let mut mouth = match self.pending_eof() || about.is_some() {
            true => Mouth::file(&source, id),
            false => self.open_package(&source, id, name, kind, span),
        };
        if self.take_pending_eof() {
            mouth.inherit_eof(false);
        }
        // Its statements stand at the top, as a main file's do, until the file ends.
        if let Some((_, outer)) = self.alone.as_mut().filter(|_| about.is_some()) {
            *outer = std::mem::take(&mut self.within);
        }
        self.input.push(Frame::File { mouth: Rc::new(mouth), package, depth, conds, eof_seen: false, ends_at });
    }

    /// A `\documentclass`, `\usepackage` or `\RequirePackage` whose file the
    /// search did not find.  Everything the file would have defined is
    /// missing, so the run records the gap instead of carrying on as if the
    /// file defined nothing.
    fn note_unresolved(&mut self, name: &str, kind: LoadKind, status: LoadStatus, _on_disk: Option<&str>, span: Span) {
        if !kind.is_package() {
            return;
        }
        let reason = match status {
            LoadStatus::NotFound => "was not found".to_string(),
            LoadStatus::CaseMismatch { on_disk } => {
                let disk_name = self.out.interner.name(on_disk);
                format!("is spelled `{disk_name}` on disk")
            }
            _ => return,
        };
        let Some(file) = crate::plugins::packages::file_of(name, kind) else { return };
        self.note_missing_file(&file, &reason, span);
    }

    /// `\@missingfileerror` (latex.ltx): the kernel raises it when the
    /// `\IfFileExists` of `\@onefilewithoptions` found nothing, and only
    /// then.  An `\IfFileExists` or `\InputIfFileExists` of the document's
    /// own raises nothing, so an optional file that is absent on purpose
    /// leaves no gap.
    pub(crate) fn note_missing_file_error(&mut self, text: &str, at: Span) {
        const MARKER: &str = "LaTeX Error: File `";
        let Some((_, rest)) = text.split_once(MARKER) else { return };
        let Some((file, _)) = rest.split_once("' not found") else { return };
        // Whatever the file, the prompt is answered with Return: the run goes on.
        self.missing_prompt = true;
        if !file.ends_with(".cls") && !file.ends_with(".sty") {
            return;
        }
        let file = file.to_string();
        self.note_missing_file(&file, "was not found", at);
    }

    /// The gap a class or package file that never loaded leaves behind.
    fn note_missing_file(&mut self, file: &str, reason: &str, span: Span) {
        let (code, what) =
            if file.ends_with(".cls") { ("unresolved-class", "class") } else { ("unresolved-package", "package") };
        let sym = self.intern(file);
        let message = format!("{what} file `{file}` {reason}, so nothing it defines is in this analysis");
        self.note_gap_with(code, sym, span, Severity::Unsupported, message);
    }

    /// What latex.ltx is reading through `\input`: the package or class
    /// `\@currname` and `\@currext` name, with the options
    /// `\opt@⟨name⟩.⟨ext⟩` holds, when the file is theirs, else the file
    /// itself. `\@pkgextension`/`\@clsextension` say which extension is which.
    /// The directory comes back beside the name because the kernel keeps it
    /// apart in `\@currpath`: `\documentclass{../template/x}` is the class
    /// `x` read from `../template/`, so the name identifies the class and the
    /// directory only says where to look for it.
    fn kernel_file(&self, name: &str, kind: LoadKind, options: Vec<String>) -> (String, String, LoadKind, Vec<String>) {
        let text = |cs: &str| -> Option<String> {
            let sym = self.out.interner.lookup(cs)?;
            let binding = self.env.slot(sym)?;
            let m = binding.meaning.as_macro()?;
            Some(self.text_of(&m.replacement_text))
        };
        let file = name.trim_matches('"');
        let plain = || (file.to_string(), String::new(), kind, options.clone());
        let (Some(current), Some(ext)) = (text("@currname"), text("@currext")) else {
            return plain();
        };
        let path = std::path::Path::new(file);
        let leaf = path.file_name().map_or(file.to_string(), |f| f.to_string_lossy().into_owned());
        if current.is_empty() || leaf != format!("{current}.{ext}") {
            return plain();
        }
        let kind = if text("@clsextension").as_deref() == Some(ext.as_str()) {
            LoadKind::Class
        } else if text("@pkgextension").as_deref() == Some(ext.as_str()) {
            LoadKind::Package
        } else {
            return plain();
        };
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or(String::new(), |parent| format!("{}/", parent.display()));
        let options = text(&format!("opt@{current}.{ext}"))
            .map(|list| crate::engine::tex::comma_split(&list))
            .unwrap_or_default();
        (current, directory, kind, options)
    }

    /// Whether the source text of the call `sym` at `call`, up to where its
    /// file is read now, names the file `name`, or the body of the macro it
    /// calls does: amsart.cls `\def`s `\@tempa` to `\RequirePackage{amsmath}`
    /// and calls `\@tempa` lines later.
    fn call_names_file(&self, sym: Sym, call: Span, name: &str) -> bool {
        let base = std::path::Path::new(name.trim_matches('"'));
        let Some(stem) = base.file_stem().map(|s| s.to_string_lossy().into_owned()) else { return false };
        let body = self.env.meaning(sym).as_macro().map(|m| self.text_of(&m.replacement_text));
        if body.is_some_and(|body| body.contains(stem.as_str())) {
            return true;
        }
        let text = self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } if mouth.file == call.file => Some(mouth.text_since(call.line, call.col)),
            _ => None,
        });
        text.is_some_and(|text| text.contains(stem.as_str()))
    }

    /// The line the innermost file is reading, when its text so far names
    /// the file `name`: a call whose arguments a lookahead took from the
    /// file before it was read as a call.
    fn line_naming_file(&self, name: &str) -> Option<Span> {
        let stem = std::path::Path::new(name.trim_matches('"')).file_stem()?.to_string_lossy().into_owned();
        let mouth = self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } => Some(mouth),
            _ => None,
        })?;
        let (mut line, _) = mouth.position();
        // A request whose look for `[date]` read the line's end stands at the
        // start of the next line: it is the line before's.
        if line > 1 && mouth.text_since(line, 1).trim().is_empty() {
            line -= 1;
        }
        mouth.text_since(line, 1).contains(stem.as_str()).then_some(Span { file: mouth.file, line, col: 1 })
    }

    /// Whether the file read now holds `name`'s text from the line of `at`
    /// on: a name package code builds by `\csname` carries the span of the
    /// call that made it, not text of the file. Unknown when the file is no
    /// longer read.
    fn written_since(&self, at: Span, name: Sym) -> bool {
        let text = self.out.interner.name(name);
        self.input
            .iter()
            .rev()
            .find_map(|frame| match frame {
                Frame::File { mouth, .. } if mouth.file == at.file => Some(mouth.text_since(at.line, 1).contains(text)),
                _ => None,
            })
            .unwrap_or(true)
    }

    /// A load request for a file the kernel has already loaded: latex.ltx's
    /// `\@onefilewithoptions` asks `\@ifl@aded\@currext\@currname` and, for
    /// a file it has, compares the options instead of reading it. The request
    /// is a load all the same.
    fn note_repeated_load(&mut self, sym: Sym, arguments: &[Vec<Token>]) {
        let is = |args: &[Token], name: &str| matches!(args, [t] if t.cs().is_some_and(|s| self.out.interner.name(s) == name));
        match self.name(sym) {
            "@ifl@aded" if arguments.len() == 2 && is(&arguments[0], "@currext") => {
                let text = |m: &Self, cs: &str| {
                    let sym = m.out.interner.lookup(cs)?;
                    let macro_ = m.env.slot(sym)?.meaning.as_macro()?;
                    Some(m.text_of(&macro_.replacement_text))
                };
                let (Some(current), Some(ext)) = (text(self, "@currname"), text(self, "@currext")) else { return };
                // An older kernel (TeX Live 2019) passes the name itself: `\@ifl@aded\@currext{#1}`.
                if !is(&arguments[1], "@currname") && self.text_of(&arguments[1]) != current {
                    return;
                }
                let loaded = self.out.interner.lookup(&format!("ver@{current}.{ext}")).is_some_and(|v| {
                    let meaning = self.env.meaning(v);
                    meaning != Meaning::Undefined && meaning.prim() != Some(crate::engine::builtins::Primitive::Relax)
                });
                if !loaded {
                    return;
                }
                let kind = if text(self, "@clsextension").as_deref() == Some(ext.as_str()) {
                    LoadKind::Class
                } else if text(self, "@pkgextension").as_deref() == Some(ext.as_str()) {
                    LoadKind::Package
                } else {
                    return;
                };
                // Only a request some file's text makes: one the code of a
                // hook or a package makes has no place in the document.
                let span = match self.file_call {
                    Some((sym, call)) if self.call_names_file(sym, call, &current) => Some(call),
                    _ => self.line_naming_file(&current),
                };
                let Some(span) = span else { return };
                let by = self.package();
                self.out.facts.loads.push(Load {
                    name: current,
                    kind,
                    options: Vec::new(),
                    span,
                    by,
                    file: None,
                    path: None,
                    status: LoadStatus::AlreadyLoaded,
                    required: None,
                    provided: None,
                    depth: self.file_depth,
                    certain: self.exact(),
                    call: None,
                });
            }
            // The request's options, compared with the first load's by
            // `\@expandtwoargs\@if@pti@ns{\@ptionlist{⟨name⟩.\@currext}}{⟨options⟩}`
            // (`\@ifpackagewith` asks with `\@pkgextension`).
            "@expandtwoargs"
                if arguments.len() == 3
                    && is(&arguments[0], "@if@pti@ns")
                    && arguments[1].iter().any(|t| t.cs().is_some_and(|s| self.out.interner.name(s) == "@currext")) =>
            {
                let options = crate::engine::tex::comma_split(&self.text_of(&arguments[2]));
                if let Some(load) = self.out.facts.loads.last_mut()
                    && load.status == LoadStatus::AlreadyLoaded
                {
                    load.options = options;
                }
            }
            _ => {}
        }
    }

    /// Attach a `\Provides…` banner to the load it identifies.
    pub fn record_identification(&mut self, info: &str) {
        let Some(load) = self.identifying.take() else { return };
        let date = info.split_whitespace().next().unwrap_or_default();
        let provided = (!date.is_empty()).then(|| date.to_string());
        self.note_identification(load, provided.clone());
        if let Some(entry) = self.out.facts.loads.get_mut(load) {
            entry.provided = provided;
        }
    }

    /// `\endinput` does not unwind the input stack: tex.web § 362 only sets
    /// `force_eof` for the file being read, so a running token list or
    /// argument scan finishes first, and the file ends when the reader comes
    /// back to it. A pseudo file is read by the same code in eTeX, so
    /// `\scantokens{\endinput}` ends the pseudo file, not the real one
    /// (etex.ch § 362).
    pub fn end_input(&mut self, span: Span) {
        match self.reading_mouth() {
            Some(mouth) => mouth.end_input(),
            // tex.web § 362 asks `force_eof` only where a file is read, so
            // a terminal `\endinput` waits for the next file to open.  satex
            // reads its input as a file, so nothing observable is left over,
            // but the run says the flag went nowhere.
            None => self.diagnose(
                Severity::Unsupported,
                "endinput-without-file",
                span,
                "\\endinput with no file being read; nothing is ended".into(),
            ),
        }
    }

    /// The frame a new line would come from: the innermost file or pseudo
    /// file, whatever token lists are running above it.  A boundary is where
    /// reading stops, so nothing below it can end.
    fn reading_frame(&self) -> Option<usize> {
        let mut at = self.input.len();
        while at > 0 {
            at -= 1;
            match self.input[at] {
                Frame::Boundary => return None,
                Frame::File { .. } | Frame::Pseudo { .. } => return Some(at),
                _ => {}
            }
        }
        None
    }

    fn reading_mouth(&mut self) -> Option<&mut Mouth> {
        let at = self.reading_frame()?;
        match &mut self.input[at] {
            Frame::File { mouth, .. } | Frame::Pseudo { mouth, .. } => Some(Rc::make_mut(mouth)),
            _ => None,
        }
    }

    /// Whether an `\endinput` has set the flag and no file has taken it yet.
    pub(crate) fn pending_eof(&self) -> bool {
        match self.reading_frame().map(|at| &self.input[at]) {
            Some(Frame::File { mouth, .. }) => mouth.pending_eof(),
            Some(Frame::Pseudo { mouth, .. }) => mouth.pending_eof(),
            _ => false,
        }
    }

    /// Take the flag `\endinput` set, if it has not fired yet.  tex.web's
    /// `force_eof` is a single global, so the next file to ask for a line
    /// takes it, even one opened after the `\endinput` on the same line.
    fn take_pending_eof(&mut self) -> bool {
        match self.reading_mouth().filter(|mouth| mouth.pending_eof()) {
            Some(mouth) => {
                mouth.release_eof();
                true
            }
            None => false,
        }
    }

    /// The engine's `\end`: nothing after it is read, whatever file or
    /// token list it stood in (tex.web § 1335).
    pub fn end_job(&mut self) {
        self.job_ended = true;
        // `\end{document}` ends the job inside the environment it names.
        if let Some((_, at)) = self.file_call
            && let Some(name) = crate::analysis::observe::current_environment(self).filter(|n| !n.is_empty())
        {
            self.occurrence(OccKind::EndEnvironment, name, None, at);
        }
        while !self.input.is_empty() {
            self.pop_frame();
        }
    }
}

/// The token that opens a group of this kind, for reporting where an
/// unclosed one began.
fn opened_by(kind: GroupKind) -> &'static str {
    match kind {
        GroupKind::Simple => "{",
        GroupKind::SemiSimple => "\\begingroup",
        GroupKind::Math { .. } => "$",
        GroupKind::MathLeft => "\\left",
    }
}

/// How TeX names a group kind in its complaints (tex.web § 1069).
/// A path's base name.
fn base_name(path: &str) -> &str {
    Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path)
}

/// A path's base name under the directory holding it, for a base name that
/// another file of the run also has.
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

/// TeX removes one level of braces around an argument that is wholly grouped.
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

/// Replace `#n` in a replacement text by the matched arguments.  Returns
/// `None` when the result would exceed `limit`, which is how nested
/// argument-duplicating macros are kept from exhausting memory.
pub fn substitute(m: &MacroDef, args: &[Vec<Token>], limit: usize) -> Option<Rc<[Token]>> {
    let parts = substitute_parts(m, args, limit)?;
    match &parts[..] {
        [(text, _)] => Some(text.clone()),
        _ => Some(parts.iter().flat_map(|(text, _)| text.iter().copied()).collect()),
    }
}

/// Arguments at least this long are shared by the replacement text, not copied.
const SHARED_ARGUMENT: usize = 4096;

/// [`substitute`] as lists read one after another, each with the tokens
/// it newly holds. An argument of [`SHARED_ARGUMENT`] tokens or more is one
/// shared list wherever it stands: each use costs O(1), and it is held once.
/// `limit` bounds what is held, not the copies a shared argument stands for.
pub fn substitute_parts(m: &MacroDef, args: &[Vec<Token>], limit: usize) -> Option<Vec<(Rc<[Token]>, usize)>> {
    if args.is_empty() || !m.replacement_text.iter().any(|t| matches!(t.tok, Tok::Param(_))) {
        return Some(vec![(m.replacement_text.clone(), m.replacement_text.len())]);
    }
    fn text<'t>(t: &'t Token, args: &'t [Vec<Token>]) -> &'t [Token] {
        match t.tok {
            Tok::Param(n) => args.get(n as usize - 1).map_or(std::slice::from_ref(t), Vec::as_slice),
            _ => std::slice::from_ref(t),
        }
    }
    // No argument shared: one list, its length known up front, built in place.
    if args.iter().all(|a| a.len() < SHARED_ARGUMENT) {
        let len: usize = m.replacement_text.iter().map(|t| text(t, args).len()).sum();
        if len > limit {
            return None;
        }
        let mut list: Rc<[Token]> = std::iter::repeat_n(m.replacement_text[0], len).collect();
        let mut rest = &mut Rc::get_mut(&mut list).expect("new")[..];
        for t in m.replacement_text.iter() {
            let (now, after) = std::mem::take(&mut rest).split_at_mut(text(t, args).len());
            now.copy_from_slice(text(t, args));
            rest = after;
        }
        return Some(vec![(list, len)]);
    }
    let mut shared: Vec<Option<Rc<[Token]>>> = vec![None; args.len()];
    let mut parts = Vec::new();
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
    // A copied run holds its own length.
    for (text, n) in &mut parts {
        if !shared.iter().flatten().any(|s| Rc::ptr_eq(s, text)) {
            *n = text.len();
        }
    }
    Some(parts)
}

/// Collapse the runs of white space a token list detokenizes to, which is
/// how a document property reads on one line.
fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The category a character of a configured replacement text is read with.
fn text_catcode(c: char) -> Catcode {
    match c {
        ' ' => Catcode::Space,
        c if c.is_alphabetic() => Catcode::Letter,
        _ => Catcode::Other,
    }
}

/// Step over the number, dimension or glue a typesetting primitive scans
/// (tex.web §§ 440-461), which leaves the PDF string along with it
/// (hyperref.sty, `\HyPsd@AfterDimenRemove`).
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
        // The delimiter is one token, and it sets type rather than text.
        Typeset::Delimiter => {
            *i += usize::from(i < &mut tokens.len());
        }
    }
}

/// One ⟨number⟩ or ⟨dimen⟩: optional signs, digits, and for a dimension the
/// unit that follows.  An internal quantity stands in for the whole of it,
/// as `\kern\p@` does.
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
    // A unit is two letters: `pt`, `em`, `sp`, `fil` and its longer forms.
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

/// A PDF string as `\pdfstringdef` writes it (PDF reference, "String
/// Objects"): `\ddd` octal and `\n`-style escapes, and UTF-16BE after the
/// byte-order mark `\376\377`, PDFDocEncoding (Latin-1 here) otherwise.
fn decode_pdf_string(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buffer = [0u8; 4];
            bytes.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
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
            Some(other) => {
                let mut buffer = [0u8; 4];
                bytes.extend_from_slice(other.encode_utf8(&mut buffer).as_bytes());
            }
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

/// A keyword of a value's syntax, matched without regard to case as TeX
/// matches it (tex.web § 407).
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

/// The names definitions from partly unknown text may have made, each as the
/// known text before and after the unknown part: `\csname MT@inh@\x\endcsname`
/// may be `\MT@inh@…` but never `\@nil`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Wild(#[serde(with = "crate::fixed::shared")] Rc<Vec<Pattern>>);

/// Names of a known prefix and suffix around unknown text, digits alone
/// where `digits`. They may be `\relax`, and where `real` one of
/// `meanings` (`None`: any meaning; a cache keeps none).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Pattern {
    prefix: String,
    suffix: String,
    digits: bool,
    real: bool,
    #[serde(skip)]
    meanings: Option<Rc<[Meaning]>>,
}

impl Pattern {
    /// What a name it fits may mean besides `\relax`; `None`: anything.
    fn may(&self) -> Option<&[Meaning]> {
        if self.real { self.meanings.as_deref() } else { Some(&[]) }
    }

    fn fits(&self, name: &str) -> bool {
        let (p, s) = (self.prefix.as_str(), self.suffix.as_str());
        name.len() >= p.len() + s.len()
            && name.starts_with(p)
            && name.ends_with(s)
            && (!self.digits || name[p.len()..name.len() - s.len()].chars().all(|c| c.is_ascii_digit()))
    }

    /// Every name `other` fits, this fits, with its meanings among these.
    fn covers(&self, other: &Pattern) -> bool {
        other.prefix.starts_with(self.prefix.as_str())
            && other.suffix.ends_with(self.suffix.as_str())
            && (!self.digits || other.digits)
            && match (self.may(), other.may()) {
                (None, _) => true,
                (Some(_), None) => false,
                (Some(a), Some(b)) => b.iter().all(|m| a.contains(m)),
            }
    }
}

/// The meanings of both; any past [`Wild::MEANINGS`].
fn join_may(a: Option<&[Meaning]>, b: Option<&[Meaning]>) -> Option<Rc<[Meaning]>> {
    let mut all = a?.to_vec();
    for m in b? {
        if !all.contains(m) {
            all.push(m.clone());
        }
    }
    (all.len() <= Wild::MEANINGS).then(|| all.into())
}

impl Wild {
    /// Beyond this many patterns they are merged into what they share.
    const MAX: usize = 1024;
    /// Beyond this many meanings a pattern may have any.
    const MEANINGS: usize = 8;

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Names beginning with `prefix` and ending with `suffix` may be defined,
    /// with digits alone between where `digits`. `meaning` is what one may
    /// have besides the `\relax` a `\csname` gives (`Meaning::Unknown`:
    /// any), `None` where only that.
    pub(crate) fn add(&mut self, prefix: String, suffix: String, digits: bool, meaning: Option<Meaning>) {
        // A name of wholly unknown text is assumed fresh
        // (`unknown-name-defines-fresh`): it stands for no known name.
        if prefix.is_empty() && suffix.is_empty() && !digits {
            return;
        }
        let meanings: Option<Rc<[Meaning]>> = match meaning {
            None => Some(Rc::from([])),
            Some(Meaning::Unknown) => None,
            Some(m) => Some(Rc::from([m])),
        };
        self.put(Pattern { prefix, suffix, digits, real: meanings.as_ref().is_none_or(|m| !m.is_empty()), meanings });
    }

    fn put(&mut self, new: Pattern) {
        // The same names: their meanings join.
        if let Some(old) = Rc::make_mut(&mut self.0)
            .iter_mut()
            .find(|p| (&p.prefix, &p.suffix, p.digits) == (&new.prefix, &new.suffix, new.digits))
        {
            old.meanings = join_may(old.may(), new.may());
            old.real = old.meanings.as_ref().is_none_or(|m| !m.is_empty());
            return;
        }
        if self.0.iter().any(|p| p.covers(&new)) {
            return;
        }
        Rc::make_mut(&mut self.0).retain(|p| !new.covers(p));
        Rc::make_mut(&mut self.0).push(new);
        if self.0.len() > Self::MAX {
            // What every pattern shares still covers every one of them.
            let mut all = self.0[0].clone();
            for q in &self.0[1..] {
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
                all.digits &= q.digits;
                all.meanings = join_may(all.may(), q.may());
                all.real |= q.real;
            }
            self.0 = Rc::new(vec![all]);
        }
    }

    /// Whether `other` holds a family of names none of these spells: its
    /// meanings aside, which a join adds to the family's.
    pub(crate) fn lacks(&self, other: &Wild) -> bool {
        other.0.iter().any(|p| {
            !self.0.iter().any(|q| {
                p.prefix.starts_with(q.prefix.as_str())
                    && p.suffix.ends_with(q.suffix.as_str())
                    && (!q.digits || p.digits)
            })
        })
    }

    pub(crate) fn union(&mut self, other: &Wild) {
        for p in other.0.iter() {
            self.put(p.clone());
        }
    }

    /// Each family's meanings, `hull` where it gives one: a widening, so
    /// texts written per record read do not grow the set with the input.
    pub(crate) fn widen(&mut self, hull: impl Fn(&[Meaning]) -> Option<Meaning>) {
        for p in Rc::make_mut(&mut self.0) {
            if let Some(h) = p.meanings.as_deref().and_then(&hull) {
                p.meanings = Some(Rc::from([h]));
            }
        }
    }

    pub(crate) fn matches(&self, name: &str) -> bool {
        self.0.iter().any(|p| p.fits(name))
    }

    /// Whether `name` may have a meaning besides `\relax`.
    pub(crate) fn real(&self, name: &str) -> bool {
        self.0.iter().any(|p| p.real && p.fits(name))
    }

    /// The meanings `name` may have besides `\relax`; `None`: any.
    pub(crate) fn meanings(&self, name: &str) -> Option<Vec<Meaning>> {
        let mut all: Vec<Meaning> = Vec::new();
        for p in self.0.iter().filter(|p| p.fits(name)) {
            all = join_may(Some(&all), p.may())?.to_vec();
        }
        Some(all)
    }

    /// The meanings besides `\relax` some name of `prefix`, any text and
    /// `suffix` may have; `None`: any. The unknown parts may be any length,
    /// so two patterns share a name when their prefixes and their suffixes
    /// agree as far as both go.
    pub(crate) fn overlap_meanings(&self, prefix: &str, suffix: &str) -> Option<Vec<Meaning>> {
        let mut all: Vec<Meaning> = Vec::new();
        for p in self.0.iter().filter(|p| {
            (p.prefix.starts_with(prefix) || prefix.starts_with(p.prefix.as_str()))
                && (p.suffix.ends_with(suffix) || suffix.ends_with(p.suffix.as_str()))
        }) {
            all = join_may(Some(&all), p.may())?.to_vec();
        }
        Some(all)
    }
}

/// The name standing for a `\csname` built from partly unknown text: its
/// known prefix and suffix around a separator no real name has.
/// What a delimited scan makes of one of several texts ([`Machine::scan_one_of`]).
enum OneOfScan {
    /// The argument ends inside the text: the whole argument.
    Argument(Vec<Token>),
    /// Not known: the text is read as unknown text.
    Unknown,
    /// Some texts hold the delimiter and some do not, but no more paths
    /// may part: the scan reads on, the argument may have ended in it.
    Refused,
    /// No text holds the delimiter or straddles it: an ordinary token.
    Pass,
    /// Some texts hold the delimiter and some do not: a path for each
    /// group put back the token for its texts, to be read again.
    Again,
}

/// Whether nothing is left to read in `f`.
/// A file's place before a scan read from it ([`Machine::give_back`]).
struct SourceMark {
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

/// The name of a source read from no file.
pub(crate) const NO_FILE: &str = "<input>";
/// The macros being expanded, outermost first, each with its call's vertex.
type Calls = Rc<Vec<(Sym, NodeId)>>;
/// The document made for a package or class analyzed alone (`load.alone`).
const ALONE: &str = "<load.alone>";
/// A [`Scratch::cond_gaps`] record no state matches: the skip is unsure.
pub(crate) const UNSURE: (u64, u64) = (u64::MAX, u64::MAX);
/// The env's set bounds from the run's limits.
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

/// Names no document spells whose texts are engine inputs: the date the job started at
/// (pdfTeX's `\pdfcreationdate`) and the job name (tex.web § 527).
pub(crate) const CREATION_DATE: &str = "\u{2}creation date";
pub(crate) const JOB_NAME: &str = "\u{2}job name";

/// tex.web § 241: the parameters a job sets from the clock, each with its part of the date and
/// its calendar range. Unknown, each still lies in its range, so a test on it (expl3's
/// `\int_const:Nn`) decides alike for every date. Years from the Unix epoch to four digits.
#[allow(clippy::type_complexity)]
const CLOCK: [(&str, fn(&time::OffsetDateTime) -> i64, i64, i64); 4] = [
    ("year", |at| i64::from(at.year()), 1970, 9999),
    ("month", |at| i64::from(u8::from(at.month())), 1, 12),
    ("day", |at| i64::from(at.day()), 1, 31),
    ("time", |at| i64::from(at.hour()) * 60 + i64::from(at.minute()), 0, 1439),
];

/// A clock parameter's value when the date is not known: a number in its range.
fn clock_unknown(lo: i64, hi: i64) -> crate::engine::value::Value {
    crate::engine::value::Value::Num {
        quantity: crate::engine::value::Quantity::Int,
        num: crate::engine::value::Num::range(lo, hi),
    }
}

pub(crate) const UNKNOWN_NAME: &str = "\u{2}unknown name:";
pub(crate) const UNKNOWN_NAME_GAP: char = '\u{3}';
/// A `\csname` that spelled one of several known names: the names, each
/// after [`NAMES_SEP`].
pub(crate) const ONE_OF_NAMES: &str = "\u{2}one of names:";
const NAMES_SEP: char = '\u{0}';

/// The token standing for one of `names` ([`ONE_OF_NAMES`]).
pub(crate) fn one_of_names_text(names: &[String]) -> String {
    names.iter().fold(ONE_OF_NAMES.to_string(), |mut s, n| {
        s.push(NAMES_SEP);
        s.push_str(n);
        s
    })
}

/// The names a [`ONE_OF_NAMES`] token stands for.
pub(crate) fn spelled_names(name: &str) -> Option<impl Iterator<Item = &str>> {
    Some(name.strip_prefix(ONE_OF_NAMES)?.split(NAMES_SEP).skip(1))
}
/// [`UNKNOWN_NAME_GAP`] where the unknown part is digits.
pub(crate) const UNKNOWN_DIGITS_GAP: char = '\u{7}';

/// A name's unknown part of class `class`: digits or number characters
/// get their own marker, so names of different gaps stay apart.
const NUMBER_GAPS: u32 = 0x10_FD00;

pub(crate) fn gap_marker(class: TextClass) -> char {
    match class {
        c if TextClass::DIGIT.contains(c) => UNKNOWN_DIGITS_GAP,
        c if TextClass::NUMBER.contains(c) => char::from_u32(NUMBER_GAPS + u32::from(c.0)).expect("a private use char"),
        _ => UNKNOWN_NAME_GAP,
    }
}

/// What the gap a marker stands for may hold, `None` for no marker.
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

pub(crate) fn is_gap(c: char) -> bool {
    gap_class(c).is_some()
}

/// Whether an unknown name's rest names unknown text (typed, or one of
/// several texts), whose name lists control sequences after gap markers:
/// no name built around a gap.
fn text_rest(rest: &str) -> bool {
    rest.starts_with(TYPED_TEXT) || rest.starts_with(explore::ONE_OF)
}

/// The class a known character of a name may have come from: a number's
/// characters only from number text, any other from anything.
fn name_char_class(c: char) -> TextClass {
    match c {
        c if c.is_ascii_digit() => TextClass::DIGIT,
        '+' | '-' | '.' | ',' => TextClass::SIGN,
        // An unknown character of a number: one of its characters.
        c => crate::engine::tex::unknown_number_chars(c)
            .map_or(TextClass::ANY, |cs| cs.chars().fold(TextClass::EMPTY, |k, c| k.union(name_char_class(c)))),
    }
}

/// Whether `gap` may fill a name's unknown part of class `class`: digits
/// for a digits gap, and for a number of values `num` one of them as
/// `\the` prints it, with no leading zero (tex.web § 64); for number text
/// only its characters.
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
/// Text with satex's unknown markers as a reader sees them: `?` for the
/// marker, and no serial that tells one number of unknown digits from
/// another (`#steps.n`), which says nothing to a reader and differs
/// between runs that took different routes to the same text.
fn shown_unknowns(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(crate::engine::scan::TYPED_DIGITS) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let name = &from[crate::engine::scan::TYPED_DIGITS.len()..];
        let (range, tail) =
            name.split_at(name.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(name.len()));
        out.push_str("?unknown digits:");
        out.push_str(range);
        let serial = tail
            .strip_prefix('#')
            .map_or(0, |t| 1 + t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len()));
        rest = &tail[serial..];
    }
    out.push_str(rest);
    out.replace('\u{2}', "?")
}

/// After a name built around one number's unknown digits: that number's
/// token by its name, so the names one number spells are one name, alike
/// in a resumed run and in a run from the start.
pub(crate) const NAME_NUMBER: char = '\u{5}';
/// After [`UNKNOWN_NAME`]: the names of typed unknown text, the class as
/// its letters and `+` (at least one token) or `*` (perhaps none).
pub(crate) const TYPED_TEXT: &str = "text of:";
/// The name of unknown digits that may be none, before its serial.
pub(crate) const MORE_DIGITS: &str = "\u{2}unknown more digits:";
/// What parts a rest's serial from its name: a rest is its own text.
pub(crate) const REST_SERIAL: char = '\u{4}';
/// Marks integer digits as `\the` prints them, which have no leading
/// zero (tex.web §§ 103, 104): at least one digit, `0` only where it is
/// alone; after a printed sign or digit, none after a `0`.
pub(crate) const LEAD_MARK: char = '\u{6}';
/// Marks the fraction digits `\the` prints for a dimension: between two
/// of them the dimension's magnitude in sp, then the name of the typed
/// number its integer digits are ([`Machine::fraction_of`]).
pub(crate) const FRACTION_MARK: char = '\u{e}';
/// How many serials rests of one class cycle through.
pub(crate) const REST_SERIALS: usize = 32;
/// Where the bounded names begin in the typed names
/// ([`crate::engine::env::bounded_index`]): after the classes and the rests.
pub(crate) const BOUNDED_BASE: usize = 2 * TextClass::COUNT + (TextClass::COUNT + 1) * REST_SERIALS;

/// What unknown text is known to hold ([`Machine::unknown_text`]).
#[derive(Clone, Copy)]
pub(crate) enum Unk<'a> {
    /// Nothing.
    Any,
    /// Tokens of a class or these control sequences, at least one when
    /// set, at most a bound.
    Class(TextClass, bool, Option<u32>, &'a [Sym]),
    /// Any of these texts; unknown text in them stands for its own text.
    Of(&'a [&'a [Token]]),
}

impl Machine<'_> {
    /// The known prefix and suffix of a name built from partly unknown text.
    /// A token standing for unknown text (typed, or one of several texts),
    /// not a name built around a gap: defining it defines some fresh name,
    /// never the token itself, whose expansion would then name itself.
    pub(crate) fn unknown_text_name(&self, sym: Sym) -> bool {
        let rest = self.out.interner.name(sym).strip_prefix(UNKNOWN_NAME);
        rest.is_some_and(|rest| text_rest(rest) || !rest.contains(is_gap))
    }

    pub(crate) fn name_pattern(&self, sym: Sym) -> Option<(String, String)> {
        let rest = self.out.interner.name(sym).strip_prefix(UNKNOWN_NAME).filter(|rest| !text_rest(rest))?;
        let rest = rest.split_once(NAME_NUMBER).map_or(rest, |(family, _)| family);
        let (prefix, suffix) = rest.split_once(is_gap)?;
        Some((prefix.to_string(), suffix.to_string()))
    }

    /// The values of the number whose digits fill the gap of `sym`'s name.
    fn name_number(&self, sym: Sym) -> Option<crate::engine::value::Num> {
        let rest = self.out.interner.name(sym).strip_prefix(UNKNOWN_NAME)?;
        let (_, id) = rest.split_once(NAME_NUMBER)?;
        self.typed_digits_of(self.out.interner.lookup(&format!("{}{id}", crate::engine::scan::TYPED_DIGITS))?)
    }

    /// Whether a name [`Machine::name_pattern`] reads has digits for its
    /// unknown part.
    pub(crate) fn name_gap_is_digits(&self, sym: Sym) -> bool {
        TextClass::DIGIT.contains(self.name_gap_class(sym))
    }

    /// What the unknown part of a name [`Machine::name_pattern`] reads may hold.
    fn name_gap_class(&self, sym: Sym) -> TextClass {
        let name = self.out.interner.name(sym).strip_prefix(UNKNOWN_NAME).unwrap_or_default();
        name.chars().find_map(gap_class).unwrap_or(TextClass::ANY)
    }

    /// What was assigned after assignment `mark` (and since the recent list
    /// was cleared) may hold anything of its kind; 0 widens all of it.
    pub(crate) fn widen_since(&mut self, mark: u64) {
        let written = self.env.written_after(mark);
        self.widen_names(&written);
    }

    /// What was written since [`crate::engine::env::Env::clear_recent`] may hold anything.
    pub(crate) fn widen_recent(&mut self) {
        let written = self.env.recent_all();
        self.widen_names(&written);
    }

    /// [`Wild::widen`] by the macros' hull ([`crate::engine::env::macros_hull`]).
    pub(crate) fn widen_wild(&mut self) {
        let syms = self.typed_syms();
        let limit = self.env.sets.text_names;
        let typed = crate::engine::env::typed!(self, syms);
        self.wild.widen(|ms| crate::engine::env::macros_hull(ms, &typed, limit));
        self.mint();
    }

    fn widen_names(&mut self, written: &[Sym]) {
        let syms = self.typed_syms();
        self.env.widen(written, None, &crate::engine::env::typed!(self, syms));
        self.mint();
        for &sym in written {
            self.shape_by_kind(sym);
        }
        // After: widening writes, and those are no news.
        self.env.clear_recent();
    }

    /// The names of typed unknown text, all classes and both lower bounds,
    /// each bound to the one character it may be when its class has one
    /// category (an `\ifx` then sees a character, as it does for unknown
    /// digits), else to an unknown meaning.
    pub(crate) fn typed_syms(&mut self) -> Rc<[Sym]> {
        self.mint();
        // A path resumed from before the bindings were made lost them:
        // make them again. Satex's own check, not a read of the run.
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
        // The rests' names, bound here once: a binding made per rest
        // would be a write every pass of a loop.
        for i in 0..=TextClass::COUNT {
            let base = if i < TextClass::COUNT { syms[i * 2] } else { self.unknown_more };
            let meaning = self.env.meaning(base);
            let spelled = self.name(base).to_string();
            for k in 0..REST_SERIALS {
                let sym = self.intern(&format!("{spelled}{REST_SERIAL}{k}"));
                if self.env.meaning(sym) != meaning {
                    self.env.constant(sym, Binding::builtin(meaning.clone()));
                }
                syms.push(sym);
            }
        }
        // Bounded text, per class, lower bound, bound and serial.
        for class in crate::engine::env::BOUNDED {
            for one in [false, true] {
                let base = self.typed_base(class, one, &syms);
                let meaning = self.env.meaning(base);
                let spelled = self.name(base).to_string();
                for len in 1..=crate::engine::env::MAX_LEN {
                    for k in 0..=REST_SERIALS {
                        let sym =
                            self.intern(&format!("{spelled}{REST_SERIAL}{k}{}{len}", crate::engine::env::LEN_MARK));
                        if self.env.meaning(sym) != meaning {
                            self.env.constant(sym, Binding::builtin(meaning.clone()));
                        }
                        debug_assert_eq!(Some(syms.len()), crate::engine::env::bounded_index(class, one, len, k));
                        syms.push(sym);
                    }
                }
            }
        }
        // Printed integers, spelled as `lead_digits` spells them.
        for one in [false, true] {
            for len in 1..=crate::engine::env::MAX_LEN {
                let base = syms[crate::engine::env::bounded_index(TextClass::DIGIT, one, len, 0).expect("bounded")];
                let lead = self.lead_name(base);
                debug_assert_eq!(Some(syms.len()), crate::engine::env::lead_index(one, len));
                syms.push(lead);
            }
        }
        let syms: Rc<[Sym]> = syms.into();
        self.typed_syms = Some(syms.clone());
        syms
    }

    /// The typed text of `name`, of unknown meaning.
    fn typed_named(&mut self, name: &str) -> Sym {
        let sym = self.intern(name);
        if !matches!(self.env.meaning(sym), Meaning::Unknown) {
            self.env.constant(sym, Binding::builtin(Meaning::Unknown));
        }
        sym
    }

    /// Interns the typed names an env call made ([`crate::engine::env::Typed::named`]),
    /// in the order their symbols were given.
    pub(crate) fn mint(&mut self) {
        for name in std::mem::take(self.minted.get_mut()) {
            let at = self.out.interner.len();
            let sym = self.typed_named(&name);
            debug_assert_eq!(sym.0 as usize, at, "minted name interned in order");
        }
    }

    /// The one constructor of unknown text: typed text of the class, lower
    /// bound, length and named control sequences `of` allows; a class with
    /// control sequences is typed too. The untyped marker only stands for
    /// text naming more control sequences than typed text keeps.
    #[track_caller]
    pub(crate) fn unknown_text(&mut self, of: Unk<'_>, span: Span) -> Token {
        let (class, one, len, cs) = match of {
            Unk::Any => {
                self.scratch.approximations += 1;
                self.approximated = true;
                (TextClass::WIDE, false, None, Vec::new())
            }
            Unk::Class(class, one, len, cs) => (class, one, len, cs.to_vec()),
            Unk::Of(texts) => match self.cover(texts) {
                Some(shape) => shape,
                None => return self.untyped(span),
            },
        };
        // Text of no kind is empty: digits, perhaps none, cover it.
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
        // A bounded or rest text is its own text: a test on one teaches
        // nothing about another from the same place
        // ([`Machine::narrow_pending`]).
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
        // Serials cycle, skipping one still waiting to be read.
        self.mints += 1;
        let pending = self.pending_lists();
        let mut rest = pool[0];
        for _ in 0..REST_SERIALS {
            self.carried.rest_serial = (self.carried.rest_serial + 1) % REST_SERIALS as u32;
            rest = pool[self.carried.rest_serial as usize];
            if !pending.iter().any(|t| t.tok == Tok::Cs(rest)) {
                break;
            }
        }
        Token::new(Tok::Cs(rest), span)
    }

    /// Puts back the rest of unknown text `t` a scan took `delimiter` to
    /// end in: text of its class, perhaps none, shorter by the delimiter.
    /// Only the text before the first delimiter is free of it (tex.web
    /// § 392): the rest may hold it again (`macro:#2->#3` of a `\meaning`).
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

    /// What an argument that ends in `t` takes of it (tex.web § 392): of one
    /// of several texts, each up to its first delimiter, never one with it.
    fn split_prefix(&mut self, t: Token, delimiter: &[Tok]) -> Token {
        let Some(texts) = self.one_of_members(t) else { return t };
        let cut =
            |x: &Rc<[Token]>| Self::find_delimiter(x, delimiter).map_or_else(|| x.clone(), |at| Rc::from(&x[..at]));
        self.one_of(texts.iter().map(cut).collect(), t.span)
    }

    /// Unknown text `t` detokenized: its class printed
    /// ([`TextClass::printed`]). The first token only where `first`
    /// (`\string`): the rest stays as it was.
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

    /// The untyped marker: text no typed text covers. Counted per caller.
    /// One argument of unknown text in braces: what any call may pass.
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

    /// The class, lower bound, length and named control sequences of text
    /// covering each of `texts`; any control sequence where they name too
    /// many. Untyped text counts as the widest class. Braces are balanced
    /// ones, as in every argument.
    /// A one-of text may hold its own token (a join of passes): that member
    /// adds what the cover being made already holds, so it counts as text of
    /// unknown length, the least fixpoint. Past `limits.meaning_set` nested
    /// one-of tokens there is no cover ([`Machine::one_of_nested`]).
    fn cover(&self, texts: &[&[Token]]) -> Option<(TextClass, bool, Option<u32>, Vec<Sym>)> {
        let syms = self.typed_syms.clone().unwrap_or_default();
        let typed = crate::engine::env::typed!(self, syms);
        let (mut class, mut cs, mut len, mut one) = (TextClass::EMPTY, Vec::new(), Some(0u32), true);
        for text in texts {
            // Typed text that may be empty leaves the text perhaps empty.
            let (mut n, mut some) = (Some(0u32), false);
            for t in *text {
                let listed = typed.one_of_names(t).zip(typed.one_of_class(t));
                let (c, k, s) = match (t.tok, self.typed_shape(*t)) {
                    (_, Some((c, s, named))) => {
                        cs.extend(named);
                        // Digits that may be negative may spell a `-`.
                        let negative = t.cs().and_then(|sym| self.typed_digits_of(sym)).is_some_and(|n| n.lo < 0);
                        let c = if negative { c.union(TextClass::SIGN) } else { c };
                        (c, self.text_len(*t), s)
                    }
                    // A one-of list of names: its names.
                    _ if let Some((names, (_, s))) = listed => {
                        cs.extend(names.iter().filter_map(|n| self.out.interner.lookup(n)));
                        (TextClass::EMPTY, None, s)
                    }
                    (Tok::Cs(sym), None) if !self.is_unknown_marker(sym) => {
                        cs.push(sym);
                        (TextClass::EMPTY, Some(1), true)
                    }
                    // One of several texts: what covers each of them, so the
                    // control sequences they hold stay in the cover.
                    _ => match self.one_of_nested(*t) {
                        explore::Nested::Again => (TextClass::EMPTY, None, false),
                        explore::Nested::Deep => return None,
                        explore::Nested::Open(inner) => {
                            let members: Vec<&[Token]> = inner.texts.iter().map(|m| &m[..]).collect();
                            let (c, s, _, named) = self.cover(&members)?;
                            cs.extend(named);
                            // Its length is not kept: a join of loop passes would grow it every pass.
                            (c, None, s)
                        }
                        explore::Nested::No if t.cs().is_some() => (TextClass::WIDE, None, false),
                        explore::Nested::No => (TextClass::of(t.tok), Some(1), true),
                    },
                };
                some |= s;
                class = class.union(c);
                n = n.zip(k).map(|(n, k)| n.saturating_add(k));
                cs.sort_unstable();
                cs.dedup();
                // More names than a type spells: any control sequence,
                // still balanced text of the classes read.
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

    /// Unknown integer digits as `\the` prints them, at most `len`, at
    /// least one where `one` ([`LEAD_MARK`]).
    pub(crate) fn lead_digits(&mut self, one: bool, len: u32, span: Span) -> Token {
        let base = self.unknown_text(Unk::Class(TextClass::DIGIT, one, Some(len), &[]), span);
        match base.cs().filter(|&sym| self.name(sym).contains(crate::engine::env::LEN_MARK)) {
            Some(sym) => Token::new(Tok::Cs(self.lead_name(sym)), span),
            None => base,
        }
    }

    /// The printed-integer name of bounded digits `sym` ([`LEAD_MARK`]).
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

    /// `fraction`, the digits `\the` prints after the point, as those of the
    /// dimension whose magnitude lies in `mag` and whose integer digits are
    /// the typed number `whole` ([`FRACTION_MARK`]). The number is made once
    /// per print, so the name is this print's own.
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

    /// The typed number and magnitude a printed fraction `sym` belongs to
    /// ([`Machine::fraction_of`]).
    pub(crate) fn printed_fraction(&self, sym: Sym) -> Option<(Sym, crate::engine::value::Num)> {
        let (_, tail) = self.name(sym).split_once(FRACTION_MARK)?;
        let (mag, whole) = tail.rsplit_once(crate::engine::env::LEN_MARK)?.0.split_once(FRACTION_MARK)?;
        let (lo, hi) = mag.split_once("..")?;
        let whole = self.out.interner.lookup(&format!("{}{whole}", crate::engine::scan::TYPED_DIGITS))?;
        Some((whole, crate::engine::value::Num::range(lo.parse().ok()?, hi.parse().ok()?)))
    }

    /// Whether `t` is integer digits ([`LEAD_MARK`]).
    fn is_lead(&self, t: Token) -> bool {
        t.cs().is_some_and(|sym| self.name(sym).contains(LEAD_MARK))
    }

    /// The name typed text of `class` and lower bound `one` is spelled
    /// from: the digits markers for digits.
    fn typed_base(&self, class: TextClass, one: bool, syms: &[Sym]) -> Sym {
        match (class == TextClass::DIGIT, one) {
            (true, true) => self.unknown_digits,
            (true, false) => self.unknown_more,
            _ => syms[class.0 as usize * 2 + usize::from(one)],
        }
    }

    /// The most tokens unknown text `t` may hold, when that is bounded.
    pub(crate) fn text_len(&self, t: Token) -> Option<u32> {
        crate::engine::env::text_len(&self.out.interner, &t)
    }

    /// Whether `sym` is unknown digits that may be none.
    pub(crate) fn is_more_digits(&self, sym: Sym) -> bool {
        sym == self.unknown_more || self.out.interner.own(sym) && self.name(sym).starts_with(MORE_DIGITS)
    }

    /// The class of unknown text `t` stands for, whether it holds at least
    /// one token, and the control sequences it may hold besides: the digits
    /// markers, typed digits and typed text.
    pub(crate) fn typed_shape(&self, t: Token) -> Option<(TextClass, bool, Vec<Sym>)> {
        let sym = t.cs()?;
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

    /// [`Machine::typed_shape`] for text that may hold no control sequence.
    pub(crate) fn typed_text_of(&self, t: Token) -> Option<(TextClass, bool)> {
        match self.typed_shape(t)? {
            (class, one, cs) if cs.is_empty() => Some((class, one)),
            _ => None,
        }
    }

    /// Digits `t` spell `-?[0-9]*`: a delimiter of two tokens or more, no
    /// digit among them, neither lies in them nor begins in them (`--`).
    /// It may end in them, after its start.
    fn digits_pass(&self, t: Token, delimiter: &[Tok]) -> bool {
        delimiter.len() > 1
            && !delimiter.iter().any(|d| matches!(d, Tok::Chr(c, _) if c.is_ascii_digit()))
            && t.cs().is_some_and(|sym| self.is_unknown_digits(sym))
    }

    /// Whether typed text `t` after `prev` may hold part of `delimiter`:
    /// its start, or the rest of a start `prev` may end. `Some(None)`:
    /// the scan begins at `t`; `None`: what came before is not known.
    fn typed_may_hold(&self, t: Token, prev: Option<Option<Token>>, delimiter: &[Tok]) -> bool {
        if !self.digits_pass(t, delimiter) && self.may_hold(t, &delimiter[..1.min(delimiter.len())]) != Some(false) {
            return true;
        }
        let continues = match prev {
            None => true,
            Some(None) => false,
            Some(Some(p)) => delimiter[..delimiter.len() - 1].contains(&p.tok) || self.may_hold(p, delimiter).is_some(),
        };
        delimiter.len() > 1 && continues && self.may_hold(t, &delimiter[1..]) != Some(false)
    }

    /// Whether unknown text `t` (typed text or one unknown character) may
    /// hold a token of `needle` or a brace; `None` for a known token.
    pub(crate) fn may_hold(&self, t: Token, needle: &[Tok]) -> Option<bool> {
        let class = match t.tok {
            // A printed number's sign or a digit: one of the characters
            // [`crate::engine::tex::unknown_number_chars`] names, so never a `.`.
            Tok::Chr(c, Catcode::Other) if crate::engine::tex::unknown_number_chars(c).is_some() => {
                return Some(needle.iter().any(|d| {
                    matches!(*d, Tok::Chr(e, Catcode::Other) if e == c || crate::engine::tex::may_equal_unknown_char(c as u32, e as u32))
                }));
            }
            // One character: never empty, never a control sequence.
            Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c) => {
                classes::TokenClass::of_text(TextClass::of(t.tok), true, Vec::new())
            }
            Tok::Cs(_) if self.typed_shape(t).is_some() => self.token_class(t, false),
            _ => return None,
        };
        Some(class.may_brace() || needle.iter().any(|d| class.may_be(*d)))
    }

    /// Whether unknown text `t` may begin with `needle`: its class may be
    /// each of its tokens.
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

    /// Whether typed text `t` may hold a control sequence that expands.
    pub(crate) fn typed_text_expands(&self, t: Token) -> bool {
        self.typed_shape(t).is_none_or(|(_, _, cs)| cs.iter().any(|sym| self.expandable(*sym)))
    }

    /// The characters one token taken from text of `class` may be, one per
    /// category the class spans: none where it may be a space, a brace or
    /// a control sequence.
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

    /// `name` was defined as `meaning`: a number's own name of a family it
    /// may be (`shares` its prefix and suffix) may now mean that, too.
    fn numbered_may_be(&mut self, name: Sym, meaning: &Meaning, shares: impl Fn(&str, &str) -> bool) {
        for i in 0..self.scratch.numbered.len() {
            let sym = self.scratch.numbered[i];
            let Some((p, s)) = self.name_pattern(sym).filter(|_| sym != name) else { continue };
            let Some(b) = self.env.slot(sym).filter(|b| !b.defs.is_empty() && shares(&p, &s)).cloned() else {
                continue;
            };
            let global = b.global;
            self.may_also(sym, b, meaning, global);
        }
    }

    /// A definition of a name of unknown text may have reached every bound
    /// name the text can spell: `prefix`, `len` characters of `class`,
    /// `suffix`. Each may now mean `meaning` too. `false`, and none is
    /// touched, past `limits.text_names` such names.
    fn may_reach(
        &mut self,
        prefix: &str,
        suffix: &str,
        class: TextClass,
        len: (usize, Option<usize>),
        meaning: &Meaning,
        global: bool,
    ) -> bool {
        // Any character token but an active one may stand in a name
        // (tex.web § 372): which categories `class` holds decides.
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
            // Like the family's writes ([`Machine::widen_wild`]): a text
            // per record read stays one meaning, its hull.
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

    /// A write that may have reached `sym`, bound as `b`: it may now mean
    /// `meaning` besides what it meant (a weak update).
    fn may_also(&mut self, sym: Sym, mut b: Binding, meaning: &Meaning, global: bool) {
        let mut may: Vec<Meaning> = b.may.as_deref().map_or_else(|| vec![b.meaning.clone()], <[Meaning]>::to_vec);
        if !may.contains(meaning) {
            may.push(meaning.clone());
        }
        b.meaning = Meaning::Unknown;
        b.may = (may.len() <= Wild::MEANINGS && !may.contains(&Meaning::Unknown)).then(|| may.into());
        b.certain = false;
        self.env.set(sym, b, global);
    }

    /// Whether `sym` stands for a name built from partly unknown text.
    /// A number's own name that holds a definition is not one: it is that
    /// definition's ([`Machine::unknown_name_token`]).
    pub(crate) fn is_unknown_name(&self, sym: Sym) -> bool {
        if !self.out.interner.own(sym) {
            return false;
        }
        let name = self.out.interner.name(sym);
        name.starts_with(UNKNOWN_NAME)
            && !(name.contains(NAME_NUMBER) && self.env.slot(sym).is_some_and(|b| !b.defs.is_empty()))
    }

    /// The bound names that begin with `prefix` and end with `suffix`, apart,
    /// in the order of their symbols. The index side whose range ends first
    /// gives the candidates, so the cost is the narrower family, not every name.
    pub(crate) fn bound_shaped(&self, prefix: &str, suffix: &str) -> Vec<Sym> {
        use std::ops::Bound::{Included, Unbounded};
        let names = self.out.interner.names();
        let mut index = self.name_index.borrow_mut();
        let ix = &mut *index;
        if ix.covered > names.len() || ix.last.as_ref().is_some_and(|l| !Rc::ptr_eq(l, &names[ix.covered - 1])) {
            *ix = NameIndex::default();
        }
        for (i, name) in names.iter().enumerate().skip(ix.covered) {
            ix.forward.insert((name.clone(), i as u32));
            ix.backward.insert((name.bytes().rev().collect(), i as u32));
        }
        (ix.covered, ix.last) = (names.len(), names.last().cloned());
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
            let name = &*names[s as usize];
            name.len() >= prefix.len() + suffix.len()
                && name.starts_with(prefix)
                && name.ends_with(suffix)
                && self.env.slot(Sym(s)).is_some()
        });
        found.sort_unstable();
        found.into_iter().map(Sym).collect()
    }

    /// [`Machine::bound_shaped`] one by one, for a reader that stops at a
    /// bound: a family with no known part is every bound name, listed as far
    /// as read and not swept.
    fn bound_names<'s>(&'s self, prefix: &str, suffix: &str) -> Box<dyn Iterator<Item = Sym> + 's> {
        if prefix.is_empty() && suffix.is_empty() {
            return Box::new((0..self.out.interner.len() as u32).map(Sym).filter(|&s| self.env.slot(s).is_some()));
        }
        Box::new(self.bound_shaped(prefix, suffix).into_iter())
    }

    /// The one control sequence `\csname` builds from partly unknown text.
    /// Around one number's digits it is that number's own name: what was
    /// defined under it stays, until a name it may also be is defined.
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
                // The number by name, not index: a resumed run numbers its names after the last run's.
                let id = self.name(n);
                let id = id.strip_prefix(crate::engine::scan::TYPED_DIGITS).unwrap_or(id).to_string();
                let sym = self.intern(&format!("{family}{NAME_NUMBER}{id}"));
                if let Some(b) = self.env.slot(sym).filter(|b| !b.defs.is_empty()) {
                    // Defined on some paths only (a join with an arm that defined nothing):
                    // where it was not, it is a name of its family, which another number of
                    // the same values may have defined. Those meanings join its own.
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
        // Each undefined name it may spell may now be `\relax` (tex.web § 372).
        // A wholly unknown name is a fresh one, as for `\def` (unknown-name-defines-fresh).
        if !(prefix.is_empty() && suffix.is_empty()) {
            self.wild.add(prefix.to_string(), suffix.to_string(), digits, None);
        }
        // tex.web § 372: `\relax` where the name is undefined, else a meaning
        // a name it may spell holds; a family too wide to list is any.
        let num = number.and_then(|n| self.typed_digits_of(n));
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

    /// The meanings besides `\relax` a name of `prefix`, unknown text and
    /// `suffix` may have: those of the defined names of that shape (digits
    /// in the middle where the unknown part is digits) and those a name built
    /// from unknown text may have been given. `None`: any.
    fn spelled_meanings(
        &self,
        prefix: &str,
        suffix: &str,
        class: TextClass,
        num: Option<crate::engine::value::Num>,
    ) -> Option<Vec<Meaning>> {
        let mut all = self.wild.overlap_meanings(prefix, suffix)?;
        for s in self.bound_names(prefix, suffix) {
            // More than a name may hold: any, whatever the rest of the family means.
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

    /// Unknown text that may hold code runs: what that code may do is done,
    /// over-approximated. A name it, or a macro it reaches, may define that
    /// has no meaning yet may now have one: a fresh name, as for a `\\def`
    /// of an unknown name, so names with a meaning keep theirs. A count or
    /// register, parameter, catcode or code it may touch may now hold any
    /// value of its kind; past the depth followed, the run says so.
    /// `texts` is code known in order, `named` names known in no order.
    pub(crate) fn may_run(&mut self, by: Sym, named: &[Sym], texts: &[&[Token]], span: Span) {
        use crate::engine::builtins::TextOf;
        use crate::engine::tex::RegKind;
        let mut seen: HashSet<Sym> = named.iter().copied().collect();
        let mut queue: Vec<(Sym, u8)> = named.iter().map(|&s| (s, 1)).collect();
        let (mut fresh, mut regs) = (Vec::new(), Vec::new());
        // Registers of a kind whose number is not known, parameters, codes.
        let (mut kinds, mut params, mut codes) = (Vec::<RegKind>::new(), Vec::<Sym>::new(), Vec::new());
        let mut deeper = false;
        let reg_kind =
            |k: RegKind| matches!(k, RegKind::Count | RegKind::Dimen | RegKind::Skip | RegKind::MuSkip | RegKind::Toks);
        // Names the code may give another meaning, with that meaning: a
        // `\let` to a known name its meaning, anything else unknown.
        let mut redefined: Vec<(Sym, Meaning)> = Vec::new();
        // The code reached is read up to this many tokens.
        let mut left = self.cfg.limits.expansion_tokens;
        // The text's own names come in no order: with a defining command
        // among them, each may be what it defines.
        let defining = |m: &Self, cs: Sym| {
            matches!(
                m.env.meaning(cs).prim(),
                Some(Primitive::Def { .. } | Primitive::Let { .. } | Primitive::RegisterDef(_))
            )
        };
        let defines = named.iter().any(|&cs| defining(self, cs));
        for &cs in named {
            match self.env.meaning(cs) {
                Meaning::Undefined if defines => fresh.push(cs),
                Meaning::Register(kind, _) if reg_kind(kind) => regs.push((self.storage(cs), kind)),
                _ => {}
            }
        }
        let mut texts: Vec<(Rc<[Token]>, u8)> = texts.iter().map(|t| (Rc::from(*t), 0)).collect();
        loop {
            let (text, level) = match texts.pop() {
                Some(text) => text,
                None => match queue.pop() {
                    Some((sym, level)) => match self.env.meaning(sym) {
                        Meaning::Macro(m) => (m.replacement_text.clone(), level),
                        _ => continue,
                    },
                    None => break,
                },
            };
            let text = self.named_csnames(&text, span);
            // A register numbered in the text, and whether it is written.
            let (mut defines, mut numbered) = (false, None::<(RegKind, Option<i64>, bool)>);
            // A definition inside a group the text opens and closes is gone
            // when it ends; a `\global` one is not.
            let (mut grouped, mut global, mut definer) = (0usize, false, None::<Primitive>);
            // A quantity here is read, not assigned: the value after a target
            // (`\escapechar\m@ne`), the operand of `\the`, a test or an
            // expression, and after a test's relation.
            let (mut operand, mut test) = (false, false);
            // The delimiters a macro called here reads up to: never code.
            let mut delimiters: Vec<(Tok, usize)> = Vec::new();
            for (i, t) in text.iter().enumerate() {
                left = left.saturating_sub(1);
                if let Some((kind, n, write)) = numbered {
                    let mut kept = || write && (grouped == 0 || std::mem::take(&mut global));
                    match (t.tok, n) {
                        (Tok::Chr(c, Catcode::Other), _) if c.is_ascii_digit() => {
                            let n = n.unwrap_or(0).saturating_mul(10) + i64::from(c as u8 - b'0');
                            numbered = Some((kind, Some(n), write));
                            continue;
                        }
                        (Tok::Chr(' ', _), None) => continue,
                        (_, Some(n)) => {
                            if kept() {
                                regs.push((self.register_sym(kind, n), kind));
                            }
                        }
                        // `\count\z@`: a `\chardef` constant names one; else any.
                        (_, None) => {
                            let index = t.cs().map(|cs| self.env.meaning(cs));
                            match (kept(), &index) {
                                (true, Some(Meaning::Register(RegKind::Char, n))) => {
                                    regs.push((self.register_sym(kind, i64::from(*n)), kind))
                                }
                                (true, _) => kinds.push(kind),
                                _ => {}
                            }
                            numbered = None;
                            operand = write;
                            // A register naming the number is read.
                            if matches!(index, Some(Meaning::Register(..))) {
                                continue;
                            }
                        }
                    }
                    numbered = None;
                    operand = write;
                }
                match t.tok {
                    Tok::Chr(_, Catcode::Begin) => grouped += 1,
                    Tok::Chr(_, Catcode::End) => grouped = grouped.saturating_sub(1),
                    _ => {}
                }
                match t.tok {
                    Tok::Chr(' ', _) | Tok::Chr('+' | '-', Catcode::Other) => {}
                    Tok::Chr('=' | '<' | '>', Catcode::Other) => operand |= test,
                    Tok::Chr(c, Catcode::Other) if c.is_ascii_digit() => operand = false,
                    Tok::Chr(..) => (operand, test) = (false, false),
                    _ => {}
                }
                // A definer's target is the next token, spaces aside: a
                // parameter or character there names no known name.
                let Some(cs) = t.cs() else {
                    if !matches!(t.tok, Tok::Chr(' ', _)) {
                        definer = None;
                    }
                    continue;
                };
                if delimiters.last() == Some(&(t.tok, grouped)) {
                    delimiters.pop();
                    definer = None;
                    continue;
                }
                let meaning = self.env.meaning(cs);
                if let Meaning::Macro(m) = &meaning {
                    let lits = m.parameter_text.items.iter().rev().filter_map(|p| match p {
                        crate::engine::tex::ParamItem::Lit(tok @ Tok::Cs(_)) => Some((*tok, grouped)),
                        _ => None,
                    });
                    delimiters.extend(lits);
                }
                match meaning.prim() {
                    Some(Primitive::BeginGroup) => grouped += 1,
                    Some(Primitive::EndGroup) => grouped = grouped.saturating_sub(1),
                    _ => {}
                }
                // `\gdef`, `\xdef`, `\global\let` outlive the group.
                let outlives = |how: Primitive| {
                    matches!(how, Primitive::Def { global: true, .. } | Primitive::Let { global: true, .. })
                };
                if let Some(how) = definer.take()
                    && !matches!(meaning, Meaning::Undefined)
                    && (grouped == 0 || outlives(how) || std::mem::take(&mut global))
                {
                    let source = text[i + 1..].iter().find(|t| !matches!(t.tok, Tok::Chr('=' | ' ', _)));
                    let new = match (how, source.and_then(|s| s.cs())) {
                        (Primitive::Let { .. }, Some(from)) => self.env.meaning(from),
                        _ => Meaning::Unknown,
                    };
                    redefined.push((cs, new));
                }
                if matches!(meaning.prim(), Some(Primitive::Prefix(crate::engine::builtins::Prefix::Global))) {
                    global = true;
                }
                // A parameter or code set in a group the code opens is put back.
                let kept = |global: &mut bool| grouped == 0 || std::mem::take(global);
                let quantity = matches!(
                    meaning,
                    Meaning::Register(..)
                        | Meaning::Primitive(
                            Primitive::Register(_)
                                | Primitive::IntegerParameter
                                | Primitive::DimenParameter
                                | Primitive::GlueParameter { .. }
                                | Primitive::TokensParameter
                        )
                );
                let read = quantity && operand;
                if let (true, Meaning::Primitive(Primitive::Register(kind))) = (read, &meaning) {
                    numbered = Some((*kind, None, false));
                }
                // A target's value follows it; a read operand ends one.
                (operand, test) = match meaning.prim() {
                    _ if quantity => (!read, test),
                    Some(Primitive::If(_)) => (true, true),
                    Some(Primitive::Text(TextOf::The | TextOf::Number | TextOf::Roman) | Primitive::Expr(_)) => {
                        (true, false)
                    }
                    _ => (false, false),
                };
                match meaning {
                    Meaning::Undefined if defines => fresh.push(cs),
                    Meaning::Macro(_) if !seen.contains(&cs) && level >= self.limits.may_run_depth => deeper = true,
                    Meaning::Macro(_) if seen.insert(cs) => queue.push((cs, level + 1)),
                    Meaning::Register(..) | Meaning::Primitive(Primitive::Register(_)) if read => {}
                    Meaning::Register(kind, _) if reg_kind(kind) && kept(&mut global) => {
                        regs.push((self.storage(cs), kind))
                    }
                    Meaning::Primitive(Primitive::Register(kind)) if reg_kind(kind) => {
                        numbered = Some((kind, None, true))
                    }
                    Meaning::Primitive(
                        Primitive::IntegerParameter
                        | Primitive::DimenParameter
                        | Primitive::GlueParameter { .. }
                        | Primitive::TokensParameter,
                    ) if !read && kept(&mut global) => params.push(self.env.identity(cs)),
                    Meaning::Primitive(Primitive::CatcodeAssign) if kept(&mut global) => {
                        codes.push((None, code_target(&text[i + 1..], &self.out.interner)))
                    }
                    Meaning::Primitive(Primitive::CharCode(table)) if kept(&mut global) => {
                        codes.push((Some(table), code_target(&text[i + 1..], &self.out.interner)))
                    }
                    Meaning::Primitive(Primitive::Endinput) => {
                        if let Some(file) = self.innermost_file() {
                            self.may_have_ended.insert(file);
                        }
                    }
                    _ => {}
                }
                defines = defining(self, cs);
                // After `\expandafter` the token past it expands first
                // (`\expandafter\__int_sep:\int_value:w`, a separator that
                // is `\let`): that token is no target.
                let deferred = i > 0
                    && text[i - 1].cs().is_some_and(|e| self.env.meaning(e).prim() == Some(Primitive::ExpandAfter))
                    && text.get(i + 1).and_then(|t| t.cs()).is_some_and(|n| self.expandable(n));
                if defines && !deferred {
                    definer = meaning.prim();
                }
            }
            if left == 0 {
                break;
            }
        }
        fresh.sort_unstable();
        fresh.dedup();
        fresh.retain(|&name| matches!(self.env.meaning(name), Meaning::Undefined));
        regs.sort_unstable_by_key(|&(reg, _)| reg);
        regs.dedup_by_key(|&mut (reg, _)| reg);
        for &name in &fresh {
            self.prefixes.global = true;
            self.define(name, Meaning::Unknown, by, DefMode::Declare, span);
        }
        redefined.retain(|(name, new)| self.env.meaning(*name) != *new);
        for (name, new) in &redefined {
            let old = self.env.get(*name).cloned();
            let joined = crate::engine::env::join_slot(
                old,
                Some(crate::engine::env::Binding::builtin(new.clone())),
                self.env.sets,
            );
            if let Some(joined) = joined {
                self.env.set(*name, joined, true);
            }
        }
        // Any value of its kind: `\advance` leaves no number in the word unreached (tex.web § 1238).
        let top = |kind: RegKind| {
            use crate::engine::value::{Num, Quantity, Value, WORD_MAX, WORD_MIN};
            let num = Num::range(WORD_MIN, WORD_MAX);
            match kind {
                RegKind::Count => Value::Num { quantity: Quantity::Int, num },
                RegKind::Dimen => Value::Num { quantity: Quantity::Dimen, num },
                _ => Value::Unknown,
            }
        };
        for &(reg, kind) in &regs {
            self.env.set_value(reg, top(kind), true);
        }
        kinds.sort_unstable_by_key(|k| *k as u8);
        kinds.dedup();
        for &kind in &kinds {
            self.weaken_registers(kind, None, top(kind), true);
        }
        params.sort_unstable();
        params.dedup();
        for &param in &params {
            self.env.set_value(param, crate::engine::value::Value::Unknown, false);
        }
        for &(table, (ch, value)) in &codes {
            let cats = value.filter(|v| (0..16).contains(v)).map_or(u16::MAX, |v| 1 << v);
            let value = value.map_or(crate::engine::value::Value::Unknown, crate::engine::value::Value::Int);
            match (table, ch) {
                (None, Some(ch)) => self.set_catcode_may(ch, self.catcodes.cats(ch) | cats),
                (None, None) => self.set_catcodes_reach(None, u16::MAX, span),
                (Some(table), Some(ch)) => self.join_code(table, ch, &value, false, span),
                (Some(table), None) => self.weaken_code_table(table, None, &value, false),
            }
        }
        if fresh.is_empty()
            && regs.is_empty()
            && redefined.is_empty()
            && kinds.is_empty()
            && params.is_empty()
            && codes.is_empty()
            && left > 0
            && !deeper
        {
            return;
        }
        let names: Vec<String> = fresh.iter().map(|&n| format!("\\{}", self.name(n))).collect();
        let more = match (left == 0, deeper) {
            (true, _) => "; it reached more code than was read",
            (false, true) => "; it reached macros deeper than limits.may_run_depth, whose writes are not followed",
            _ => "",
        };
        self.diagnose(
            Severity::Imprecision,
            "joined-code-may-define",
            span,
            format!(
                "code a join made unknown may have run: {} may be defined and {} registers, parameters or codes may hold any value{more}",
                if names.is_empty() { "no name".to_string() } else { names.join(", ") },
                regs.len() + kinds.len() + params.len() + codes.len()
            ),
        );
    }

    /// `text` with each `\\csname…\\endcsname` of characters as the name
    /// it builds, for [`Machine::may_run`]. One a definition names that
    /// holds more is a name of unknown text around the characters known.
    fn named_csnames(&mut self, text: &Rc<[Token]>, span: Span) -> Rc<[Token]> {
        let prim = |m: &Self, t: &Token| t.cs().and_then(|cs| m.env.meaning(cs).prim());
        if !text.iter().any(|t| prim(self, t) == Some(Primitive::Csname)) {
            return text.clone();
        }
        let mut out: Vec<Token> = Vec::with_capacity(text.len());
        let mut i = 0;
        while i < text.len() {
            let t = text[i];
            let end = (prim(self, &t) == Some(Primitive::Csname))
                .then(|| text[i + 1..].iter().position(|u| prim(self, u) == Some(Primitive::Endcsname)))
                .flatten();
            let Some(end) = end else {
                out.push(t);
                i += 1;
                continue;
            };
            let inner = &text[i + 1..i + 1 + end];
            let chars: Option<String> = inner
                .iter()
                .map(|u| match u.tok {
                    Tok::Chr(c, _) => Some(c),
                    _ => None,
                })
                .collect();
            let defined = out
                .iter()
                .rev()
                .find(|u| prim(self, u) != Some(Primitive::ExpandAfter))
                .is_some_and(|u| matches!(prim(self, u), Some(Primitive::Def { .. } | Primitive::Let { .. })));
            // `\\expandafter\\def\\csname…`: the name built is the target.
            if defined {
                while out.last().is_some_and(|u| prim(self, u) == Some(Primitive::ExpandAfter)) {
                    out.pop();
                }
                let at = out.len() - 1;
                let mut k = at;
                while k > 0 && prim(self, &out[k - 1]) == Some(Primitive::ExpandAfter) {
                    k -= 1;
                }
                out.drain(k..at);
            }
            match chars {
                Some(name) => out.push(Token::new(Tok::Cs(self.intern(&name)), t.span)),
                None if defined => {
                    let known = |part: &[Token]| -> String {
                        part.iter()
                            .map_while(|u| match u.tok {
                                Tok::Chr(c, _) => Some(c),
                                _ => None,
                            })
                            .collect()
                    };
                    let prefix = known(inner);
                    let rev: Vec<Token> = inner.iter().rev().copied().collect();
                    let suffix: String = known(&rev).chars().rev().collect();
                    out.push(self.unknown_name_token(&prefix, &suffix, TextClass::ANY, None, span));
                }
                None => {
                    out.extend_from_slice(&text[i..=i + 1 + end]);
                }
            }
            i += end + 2;
        }
        Rc::from(out)
    }

    /// Whether an undefined `sym` may have been defined by a name built from
    /// unknown text.
    pub(crate) fn may_be_defined(&self, sym: Sym) -> bool {
        !self.wild.is_empty() && self.wild.matches(self.out.interner.name(sym))
    }

    /// Whether an undefined `sym` may have a meaning besides `\relax`.
    pub(crate) fn may_be_real(&self, sym: Sym) -> bool {
        !self.wild.is_empty() && self.wild.real(self.out.interner.name(sym))
    }
}

/// Whether `text` is the tokens `toks`.
fn same_toks(text: &[Token], toks: &[Tok]) -> bool {
    text.iter().map(|t| t.tok).eq(toks.iter().copied())
}

/// The character and value `\catcode`/`\lccode`… set in `text`, which
/// follows the command: `` `\x `` or `` `x `` or digits, `=`, digits.
fn code_target(text: &[Token], interner: &Interner) -> (Option<char>, Option<i64>) {
    let toks: Vec<Tok> = text.iter().map(|t| t.tok).filter(|t| !matches!(t, Tok::Chr(' ', _))).take(16).collect();
    let digits = |at: &mut usize| {
        let mut n: Option<i64> = None;
        while let Some(Tok::Chr(c, Catcode::Other)) = toks.get(*at)
            && c.is_ascii_digit()
        {
            n = Some(n.unwrap_or(0).saturating_mul(10) + i64::from(*c as u8 - b'0'));
            *at += 1;
        }
        n
    };
    let mut at = 0;
    let ch = match toks.first() {
        Some(Tok::Chr('`', Catcode::Other)) => {
            at = 2;
            match toks.get(1) {
                Some(Tok::Chr(c, _)) => Some(*c),
                Some(Tok::Cs(sym)) => {
                    let mut chars = interner.name(*sym).chars();
                    chars.next().filter(|_| chars.next().is_none())
                }
                _ => None,
            }
        }
        _ => digits(&mut at).and_then(|n| u32::try_from(n).ok()).and_then(char::from_u32),
    };
    if matches!(toks.get(at), Some(Tok::Chr('=', Catcode::Other))) {
        at += 1;
    }
    (ch, ch.and(digits(&mut at)))
}

/// The tokens of `delimiter` but its last: what may begin a match.
fn delimiter_prefix(delimiter: &[Tok]) -> &[Tok] {
    &delimiter[..delimiter.len().saturating_sub(1)]
}

/// Conditional nesting of text passed over unexpanded (tex.web § 494).
/// A name of unknown meaning counts as no conditional: unknown text is
/// assumed balanced, as a cut assumes closed what it opened
/// (`unbalanced-path`). A caller that counts `\or`s at its own level
/// cannot rule one out there, and gives up (`case_arms`).
#[derive(Default)]
pub(crate) struct CondDepth(pub usize);

impl CondDepth {
    /// What skipping sees of `p`: 1 a conditional, 2 `\fi`, 3 `\else`,
    /// 4 `\or`, 0 anything else.
    pub(crate) fn role(p: Option<Primitive>) -> u8 {
        match p {
            Some(Primitive::If(_)) => 1,
            Some(Primitive::Fi) => 2,
            Some(Primitive::Else) => 3,
            Some(Primitive::Or) => 4,
            _ => 0,
        }
    }

    /// Counts `p`; `\fi`, `\else` or `\or` at level 0 is returned.
    pub(crate) fn feed(&mut self, p: Option<Primitive>) -> Option<Primitive> {
        match (Self::role(p), self.0) {
            (1, _) => self.0 += 1,
            (2, d) if d > 0 => self.0 -= 1,
            (2..=4, 0) => return p,
            _ => {}
        }
        None
    }
}

/// A file that may have got a line not known, or nothing: one line of
/// unknown text, which reads back as any text, empty too. The lines
/// known before it stay. Two in a row are one.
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

/// A line [`unknown_line`] wrote: any number of lines, none too.
fn is_unknown_line(line: &str) -> bool {
    line.trim_end() == crate::engine::tex::UNKNOWN_ANY.to_string()
}

/// The one line a stream `\openin` opened on `path` holds until its first `\read`
/// ([`Machine::load_stream`]): no line of a file has a `\n` in it.
pub(crate) fn deferred_line(path: &Path) -> String {
    format!("\n{}", path.display())
}

/// The file of a stream standing before its first line, unread ([`deferred_line`]).
fn deferred_file(at: &At) -> Option<&str> {
    (at.lo == 0 && at.hi == 0 && at.lines.len() == 1).then(|| at.lines[0].strip_prefix('\n')).flatten()
}

/// The texts a written file may hold ([`crate::engine::tex::TEXT_OR`]).
pub(crate) fn texts_of(file: &str) -> Vec<&str> {
    let or = format!("{}\n", crate::engine::tex::TEXT_OR);
    file.split(or.as_str()).collect()
}

/// `f` applied to each text `file` may hold.
fn each_text(file: &mut String, mut f: impl FnMut(&mut String)) {
    let mut texts: Vec<String> = texts_of(file).into_iter().map(str::to_string).collect();
    texts.iter_mut().for_each(&mut f);
    *file = texts.join(&format!("{}\n", crate::engine::tex::TEXT_OR));
}

/// The keys of the lines whose text changed between two texts a build
/// wrote, not those only added or dropped: a line's command with its first
/// braced argument (`\newlabel{x}`), or its text before the first brace
/// (`\gdef\@abspage@last`).
fn line_changes(old: &str, new: &str) -> HashSet<String> {
    let (a, b): (HashSet<&str>, HashSet<&str>) = (old.lines().collect(), new.lines().collect());
    let added: HashSet<&str> = b.difference(&a).map(|l| line_key(l)).collect();
    a.difference(&b).map(|l| line_key(l)).filter(|k| added.contains(k)).map(str::to_string).collect()
}

/// What a written line sets: its command with the first braced argument
/// (`\newlabel{x}`), or its text before the first brace.
fn line_key(l: &str) -> &str {
    let Some(open) = l.find('{') else { return l };
    let head = l[..open].trim();
    if !(head.starts_with('\\') && head.matches('\\').count() == 1 && !head.contains(' ')) {
        return head;
    }
    l[open..].find('}').map_or(l, |close| &l[..open + close + 1])
}

/// `new` widened into the texts `old` holds, each new text into its nearest
/// ([`nearness`]), never kept apart, so the reruns settle. A text kept apart
/// per rerun grew the file each run (a thesis built five times, its readers
/// forking over the copies).
///
/// A build ends on a run whose files lie in the ones it read, so only that
/// last text has to hold what the run wrote: a widened text need not hold
/// the earlier runs' texts. While the lines of `new` set things in an order
/// no run wrote before, the runs still move on: the text is `new`'s own
/// lines, each joined with the old line that says the same but for its
/// numbers ([`follow_written`]). Lines an earlier order held and this one
/// lacks are gone, as the next run would find them. Once an order comes
/// back (`ordered`) or the very text does (`seen`), the runs cycle: the
/// texts join ([`join_written`]), so the file only climbs. A text an
/// earlier run wrote too keeps digits place by place; a new one (the runs
/// grow) widens its digits to any.
fn widen_text(old: &str, new: &str, seen: impl Fn(&str) -> bool, ordered: impl Fn(&str) -> bool) -> String {
    let mut texts: Vec<String> = texts_of(old).into_iter().map(str::to_string).collect();
    // The texts this run's paths already put into each: a second goes in as two
    // paths' texts join, so the text holds both. Followed, it dropped the first,
    // and the runs went round between the two (lars: 6 or 7 `\addvspace` lines).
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
    texts.join(&format!("{}\n", crate::engine::tex::TEXT_OR))
}

/// What the lines of a written text set, in order ([`line_key`]): two texts of one
/// order pair line by line.
fn line_order(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    text.lines().for_each(|l| line_key(l).hash(&mut hasher));
    hasher.finish()
}

/// The lines of `new`, each joined with the first line of `old` not yet taken
/// that it equals, or that sets the same thing ([`line_key`]) and differs in
/// no name (a page, a count: [`wide`]). Any other line of `new` stays as it
/// is, and what only `old` holds is left out ([`widen_text`]).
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

/// How well two texts join: first whether their lines set the same things
/// in the same order (they pair line by line, no unknown line), then how
/// many lines they share.
fn nearness(a: &str, b: &str) -> (bool, usize) {
    let lines: HashSet<&str> = b.lines().collect();
    (a.lines().map(line_key).eq(b.lines().map(line_key)), a.lines().filter(|l| lines.contains(l)).count())
}

/// The texts either file may hold. Texts whose lines pair one by one
/// join line by line ([`join_written`]): each differing line keeps its own
/// values, and the file is not kept once per combination of them. Texts
/// that set different things stay apart, so a reader takes each apart.
/// Past `bound` texts, the nearest two join ([`nearness`]).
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
    texts.join(&format!("{}\n", crate::engine::tex::TEXT_OR))
}

/// What two paths wrote to their files, joined (tex.web § 1370): a file
/// only one wrote joins with an empty one, an unknown one stays unknown.
fn join_outputs(a: &Outputs, b: &Outputs, bound: usize) -> Outputs {
    if a == b {
        return a.clone();
    }
    let text = |m: &Outputs, n| m.get(n).cloned().unwrap_or(Some(String::new()));
    let names: HashSet<&String> = a.keys().chain(b.keys()).collect();
    Rc::new(
        names
            .into_iter()
            .map(|n| (n.clone(), text(a, n).zip(text(b, n)).map(|(x, y)| either_text(&x, &y, bound))))
            .collect(),
    )
}

/// The whatsits either path left: their lists, up to `bound`. Past it, one
/// `Whatsit::Lost` with the files they open and close.
fn join_pending(a: &Pending, b: &Pending, bound: usize) -> Pending {
    if a == b {
        return a.clone();
    }
    let none = [rpds::Vector::new()];
    let alts = |p: &Pending| if p.is_empty() { none.to_vec() } else { p.to_vec() };
    let mut all: Vec<rpds::Vector<Whatsit>> = Vec::new();
    for alt in alts(a).into_iter().chain(alts(b)) {
        if !all.contains(&alt) {
            all.push(alt);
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

/// A file as either of two paths left it: the lines both begin and end
/// with stay, lines between that pair up join one by one ([`join_line`]),
/// any other difference is one line of unknown text. An unknown line
/// absorbs the unknown line before it, so joins settle.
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
    // Aligned on the lines that set the same thing (a longest common
    // subsequence of keys): those join line by line, so one line moved in
    // or out leaves the rest exact. A stretch between of unequal length is
    // one unknown line.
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
        // Lines in place pair where they set the same thing or differ in no name
        // (labels renumbered); others are each there or not.
        let alike =
            |p: &&str, q: &&str| line_key(p) == line_key(q) || wide(p) || wide(q) || !wide(&join_line(p, q, digits));
        if p.len() == q.len() && p.iter().zip(q).all(|(p, q)| alike(p, q)) {
            p.iter().zip(q).for_each(|(p, q)| push(out, pair_lines(p, q, digits)));
        } else if let Some(lines) = optional_lines(p, q) {
            // Lines one text has and the other has not: each this line or none.
            lines.into_iter().for_each(|l| push(out, l));
        } else {
            // Line ends read back as spaces, an empty line as `\par`.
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
    /// Most lines one written line may be ([`crate::engine::tex::LINE_OR`]): each
    /// parts the paths that read it, so past this a choice is an unknown line
    /// (`limits.line_choices`, set per build).
    static LINE_CHOICES: std::cell::Cell<usize> = const { std::cell::Cell::new(4) };
}

/// Whether a written line holds unknown text that may be letters or code (a
/// name, a macro): a place join there loses what a reader looks up, where
/// one of digits, signs or other characters (a page, `[1][7][]7`) keeps it.
fn wide(line: &str) -> bool {
    use crate::engine::tex::TextClass as T;
    let named = T::LETTER.0 | T::CS.0;
    line.chars().any(|c| {
        c == crate::engine::tex::UNKNOWN_ANY
            || crate::engine::tex::written_class(c).is_some_and(|(class, _)| class.0 & named != 0)
    })
}

/// The lines a written line may be, `""` for no line.
fn line_choices(line: &str) -> Vec<&str> {
    line.split(crate::engine::tex::LINE_OR).collect()
}

/// One written line that is one of `alts` (`""`: no line), each line joined
/// into an alternative of the same key where that keeps its control
/// sequences ([`join_line`]). `None` past [`LINE_CHOICES`], or where an
/// alternative is an unknown line or an empty line (which reads as `\par`).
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

/// Whether two lines hold the same control sequences in the same order.
fn same_names(p: &str, q: &str) -> bool {
    let names = |l: &str| {
        l.split('\\')
            .skip(1)
            .map(|c| c.chars().take_while(|ch| ch.is_alphabetic() || *ch == '@').collect::<String>())
            .collect::<Vec<_>>()
    };
    names(p) == names(q)
}

/// Two lines that set the same thing ([`line_key`]), joined: place by place
/// ([`join_line`]) while that keeps their control sequences, else a choice
/// of both lines ([`choice_of`]), else (past the bound) the place join.
fn pair_lines(p: &str, q: &str, digits: bool) -> String {
    let or = crate::engine::tex::LINE_OR;
    // One that holds the other is their join: a rerun that wrote a text the file
    // holds leaves it as it is.
    if covers(p, q) {
        return p.to_string();
    }
    if covers(q, p) {
        return q.to_string();
    }
    let joined = (!p.contains(or) && !q.contains(or)).then(|| join_line(p, q, digits));
    // Two lines that set the same thing join place by place, also where that makes a letter
    // unknown: a reader takes it on one path. Only lines apart in their control sequences
    // become a choice, a path each.
    if let Some(j) = &joined
        && (!wide(j) || wide(p) || wide(q) || same_names(p, q))
    {
        return j.clone();
    }
    let alts: Vec<&str> = line_choices(p).into_iter().chain(line_choices(q)).collect();
    choice_of(&alts, digits).or(joined).unwrap_or_else(|| {
        let class = p.chars().chain(q.chars()).filter(|&c| c != or).fold(0, |c, ch| c | char_class(ch));
        written_char(class, false).to_string()
    })
}

/// The lines of a stretch only one text has, or two stretches of unequal
/// length: each line of both may be there or not, in order. Sound, since
/// either text is all of its lines and none of the other's. `None` past
/// [`LINE_CHOICES`] lines.
fn optional_lines(p: &[&str], q: &[&str]) -> Option<Vec<String>> {
    if p.len() + q.len() > LINE_CHOICES.get() {
        return None;
    }
    // An empty line is a `\par`: no choice of it and none.
    (p.iter().chain(q))
        .map(|l| {
            (!l.is_empty())
                .then(|| choice_of(&line_choices(l).into_iter().chain([""]).collect::<Vec<_>>(), false))
                .flatten()
        })
        .collect()
}

/// The class a line of one unknown character stands for.
fn unknown_line_class(line: &str) -> Option<u8> {
    let mut chars = line.chars();
    let c = chars.next().filter(|_| chars.next().is_none())?;
    (c == crate::engine::tex::UNKNOWN_ANY || crate::engine::tex::written_class(c).is_some()).then(|| char_class(c))
}

/// The written character that reads back as unknown text of `class`.
fn written_char(class: u8, one: bool) -> char {
    match class & crate::engine::tex::TextClass::CS.0 {
        0 => crate::engine::tex::written_unknown(crate::engine::tex::TextClass(class), one),
        _ => crate::engine::tex::UNKNOWN_ANY,
    }
}

/// One line two paths wrote apart in one place: the characters both begin
/// and end with stay, the place is one unknown character of both parts'
/// class. A control word cut into, unknown text next to the place and
/// unbalanced braces become part of it.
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
        // Places on both sides of a brace: with the same braces, each
        // stretch between them joins apart.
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
    // A control word the place ends in runs on into the letters after it.
    if part(head, tail).iter().any(|s| s.contains(&'\\')) {
        tail -= x[x.len() - tail..].iter().take_while(|c| letter(c)).count();
    }
    let parts = part(head, tail);
    let class = parts.iter().flat_map(|s| s.iter()).fold(0, |c, &ch| c | char_class(ch));
    // Surely one character: each part holds one that is not unknown text
    // that may be empty.
    let one = parts
        .iter()
        .all(|s| s.iter().any(|c| !open(c) || crate::engine::tex::written_class(*c).is_some_and(|(_, one)| one)));
    x[..head].iter().copied().chain([written_char(class, one)]).chain(x[x.len() - tail..].iter().copied()).collect()
}

/// A written line in parts: whole numbers (digits, or a number in an
/// interval) and the characters between.
#[derive(PartialEq)]
enum Part {
    Char(char),
    Number(i64, i64),
}

/// The parts of `line`, unknown digits as the interval they span where
/// `spans`. A run of digits is a whole number only where it is
/// one as `\number` prints it: no leading zero, and no digit, point, comma,
/// escape or radix sign next to it (`1.5`, `\1`, `"1F`).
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
            // Unknown digits (`4?`) span an interval. One that may be a leading `0` is no whole number.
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

/// Whether every line written line `q` may be is one `p` may be: each choice
/// of `q` ([`crate::engine::tex::LINE_OR`]) is one of `p`'s, or lies in one
/// part by part. A number lies in an interval that holds it. Unknown text of
/// a class ([`crate::engine::tex::written_class`]) holds any run of text of
/// that class (at least one part where it is surely there), any text
/// ([`crate::engine::tex::UNKNOWN_ANY`]) holds every run.
fn covers(p: &str, q: &str) -> bool {
    use crate::engine::tex::{LINE_OR, TextClass, UNKNOWN_ANY, written_class};
    let line = |p: &str, q: &str| {
        // Unknown digits of `p` hold only what they spell (`?0` holds no 15), those of `q` lie in their span.
        let (Some(x), Some(y)) = (number_parts(p, false), number_parts(q, true)) else { return false };
        // The class of text a part of `p` holds and whether it holds at least one part.
        let holder = |a: &Part| match a {
            Part::Char(UNKNOWN_ANY) => Some((TextClass::ANY.0, false)),
            // A class kept to hex digits holds only what it equals.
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
        // fits[i][j]: parts `i..` of `p` hold parts `j..` of `q`.
        let mut fits = vec![vec![false; y.len() + 1]; x.len() + 1];
        fits[x.len()][y.len()] = true;
        for i in (0..x.len()).rev() {
            for j in (0..=y.len()).rev() {
                fits[i][j] = match holder(&x[i]) {
                    Some((class, one)) => {
                        // Parts of `q` it holds, one of them surely there where `one`.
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

/// Two lines apart only in whole numbers ([`number_parts`]), joined number by
/// number: an exact number or an interval (40 and 41 are 40..41), so a reader
/// takes the numbers they may be, not any digits. An interval that holds the
/// other stays. Else the numbers join to their hull where both are exact, or
/// where `digits` (paths, or runs that cycle) and the hull spans at most
/// [`LINE_CHOICES`] numbers; past that to any number of their sign (a
/// widening, so the joins settle).
fn join_numbers(p: &str, q: &str, digits: bool) -> Option<String> {
    let (x, y) = (number_parts(p, true)?, number_parts(q, true)?);
    if x.len() != y.len() {
        return None;
    }
    let mut out = String::with_capacity(p.len());
    for (a, b) in x.iter().zip(&y) {
        match (a, b) {
            (Part::Char(a), Part::Char(b)) if a == b => out.push(*a),
            (&Part::Number(al, ah), &Part::Number(bl, bh)) => {
                let (lo, hi) = match () {
                    _ if al <= bl && bh <= ah => (al, ah),
                    _ if bl <= al && ah <= bh => (bl, bh),
                    _ if al == ah && bl == bh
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

/// `line` with each number in an interval as one unknown digit run of its
/// class, for a join place by place.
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

/// The class of what a written character reads back as.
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

    /// A line one run wrote and the other did not is that line or none, not a
    /// line of any text: a reader parts on two known texts instead of running
    /// unknown code (the lars `.slnc` notes, an `\addvspace` in one run's `.lof`).
    #[test]
    fn a_line_one_text_lacks_is_that_line_or_none() {
        let joined = join_written("\\a{1}\n\\b{2}\n\\c{3}\n", "\\a{1}\n\\c{3}\n", true);
        assert_eq!(joined, format!("\\a{{1}}\n\\b{{2}}{LINE_OR}\n\\c{{3}}\n"));
        assert!(!joined.contains(UNKNOWN_ANY), "{joined:?}");
    }

    /// Two lines that set the same thing with other control sequences are a
    /// choice of both; digits apart still join place by place.
    #[test]
    fn lines_apart_in_their_control_sequences_are_a_choice_of_both() {
        let joined = join_written("\\note{p}{\\cite{x}}\n", "\\note{p}{\\textsc{y}}\n", true);
        assert_eq!(joined, format!("\\note{{p}}{{\\cite{{x}}}}{LINE_OR}\\note{{p}}{{\\textsc{{y}}}}\n"));
        let digits = join_written("\\note{p}{1}\n", "\\note{p}{2}\n", true);
        assert!(!digits.contains(LINE_OR), "{digits:?}");
    }

    /// Past the bound a choice is one line of unknown text again, so joins settle.
    #[test]
    fn a_choice_past_the_bound_is_an_unknown_line() {
        let mut joined = "\\note{p}{\\a}\n".to_string();
        for cs in ["b", "c", "d", "e"] {
            joined = join_written(&joined, &format!("\\note{{p}}{{\\{cs}}}\n"), true);
        }
        assert!(!joined.contains(LINE_OR) && joined.contains(UNKNOWN_ANY), "{joined:?}");
    }

    /// Pages two paths wrote apart join to the numbers they may be, of any
    /// length: 1 and 2 are 1..2, 9 and 10 are 9..10 (a written interval), so a
    /// reader takes those numbers, its width bounded by them. Unknown digits
    /// (`4?`) are the interval they span.
    #[test]
    fn pages_two_paths_wrote_join_to_their_interval() {
        use crate::engine::tex::{UNKNOWN_DIGIT as D, UNKNOWN_NONZERO as N, written_number};
        let line = |page: &str| format!("\\newlabel{{x}}{{{{}}{{{page}}}{{}}{{}}{{}}}}");
        assert_eq!(join_line(&line("1"), &line("2"), true), line(&written_number(1, 2)));
        assert_eq!(join_line(&line("9"), &line("10"), true), line(&written_number(9, 10)));
        // Unknown digits join as the interval they span: `?0` and 15 are 10..90.
        assert_eq!(join_line(&line(&format!("{N}0")), &line("15"), true), line(&written_number(10, 90)));
        assert_eq!(join_line(&line(&format!("{N}{D}")), &line("30"), true), line(&written_number(10, 99)));
        // A digit that may be a leading `0` is no whole number: it joins as unknown digits.
        assert!(!join_line(&line(&format!("{D}5")), &line("15"), true).contains(crate::engine::tex::WRITTEN_NUMBER));
    }

    /// The user's case: runs that wrote a page 40 and 41 leave 40..41, not `4`
    /// and any digit (40..49), so `\alphalph` of it is one of two letters.
    /// The interval takes a number it holds as it is, and grows to the hull
    /// of a few more numbers where paths or cycling runs wrote them. A number
    /// that keeps moving past it widens it to any number, so the joins settle. Text that is no whole number (a
    /// leading zero, a decimal, an escaped digit) joins as before.
    #[test]
    fn numbers_a_run_wrote_apart_join_to_an_interval_that_settles() {
        use crate::engine::tex::written_number;
        use crate::engine::value::MAX_INT;
        let line = |n: &str| format!("\\gdef\\pg{{{n}}}");
        let both = join_line(&line("40"), &line("41"), false);
        assert_eq!(both, line(&written_number(40, 41)));
        assert_eq!(join_line(&both, &line("41"), false), both);
        assert_eq!(join_line(&line("40"), &both, false), both);
        // Paths and cycles: the hull of up to `limits.line_choices` numbers.
        assert_eq!(join_line(&both, &line("42"), true), line(&written_number(40, 42)));
        // A run past it: any number.
        assert_eq!(join_line(&both, &line("42"), false), line(&written_number(0, MAX_INT)));
        assert_eq!(join_line(&both, &line("90"), true), line(&written_number(0, MAX_INT)));
        // Not whole numbers: no interval.
        for (a, b) in [("05", "06"), ("1.5", "1.7"), ("\\1", "\\2")] {
            let joined = join_line(&line(a), &line(b), true);
            assert!(!joined.contains(crate::engine::tex::WRITTEN_NUMBER), "{joined:?}");
        }
    }

    /// A rerun whose paths wrote two texts (a chapter's 7 or 6 `\\addvspace`
    /// lines), one of them the file's: the widened file holds both, and the next
    /// such run leaves it as it is. It held only the second, so the runs went
    /// round between the two texts until the run limit (lars `.tcc0`).
    #[test]
    fn a_rerun_of_two_texts_keeps_both() {
        use crate::engine::tex::{LINE_OR, TEXT_OR};
        let text = |n: usize| format!("\\a{{1}}\n{}\\end\n", "\\addvspace {10\\p@ }\n".repeat(n));
        let both = format!("{}{TEXT_OR}\n{}", text(7), text(6));
        let widened = widen_text(&text(7), &both, |_| false, |_| false);
        assert!(widened.contains(LINE_OR), "{widened:?}");
        assert_eq!(widen_text(&widened, &both, |_| false, |_| false), widened);
    }

    /// A rerun that wrote a line the joined file holds (the page in the interval,
    /// the anchor's digits in the unknown digits) leaves the file as it is: the
    /// build ends there. Before, the join took both apart again and lost the
    /// interval, so the line changed on every run (lars: the glossary's `.toc` line).
    #[test]
    fn a_line_the_file_holds_leaves_it_as_it_is() {
        use crate::engine::tex::{TextClass, written_number, written_unknown};
        let digits = written_unknown(TextClass::DIGIT, true);
        let held = format!("\\contentsline{{chapter}}{{G}}{{{}}}{{chapter*.{digits}}}%", written_number(9, 10));
        let run = "\\contentsline{chapter}{G}{10}{chapter*.40}%";
        assert_eq!(join_line(&held, run, false), held);
        assert_eq!(join_line(run, &held, false), held);
        // Not held: a page past the interval, a letter where digits are.
        assert!(!super::covers(&held, "\\contentsline{chapter}{G}{11}{chapter*.40}%"));
        assert!(!super::covers(&held, "\\contentsline{chapter}{G}{10}{chapter*.x}%"));
        // Unknown digits are not asked what they hold: `?0` spans 15 but never spells it.
        let n = crate::engine::tex::UNKNOWN_NONZERO;
        assert!(!super::covers(&format!("p{{{n}0}}"), "p{15}"));
        // Unknown text that is surely there holds no empty text.
        assert!(!super::covers(&held, "\\contentsline{chapter}{G}{10}{chapter*.}%"));
    }

    /// Two runs that wrote a page 1 and 2 (they cycle: 1, 2, 1) leave 1..2.
    /// A third run's 3 that no run wrote before widens it (the runs grow):
    /// a counter written back settles.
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

    /// A rerun that wrote its lines in a new order (a page break moved, so a
    /// citation's line now stands before a bookmark's) is read as its own lines,
    /// only the numbers apart from the last run's joined: no line is one of two
    /// and none is optional, so a reader parts no path. A line only the last
    /// run held is gone. Before, each moved line was a choice at both places
    /// (lars: 73 choices in the main `.aux`, each a fork of its reader).
    #[test]
    fn a_rerun_in_a_new_order_keeps_its_own_lines_and_joins_the_numbers() {
        let old = "\\newlabel{x}{{1}{5}}\n\\cite{0}{a}\n\\entry{id=1}\n\\cite{0}{b}\n\\gone{1}\n";
        let new = "\\cite{0}{a}\n\\newlabel{x}{{1}{6}}\n\\cite{0}{c}\n\\entry{id=1}\n";
        let widened = widen_text(old, new, |_| false, |_| false);
        let lines: Vec<&str> = widened.lines().collect();
        assert!(!widened.contains(LINE_OR) && !widened.contains(UNKNOWN_ANY), "{widened:?}");
        assert_eq!((lines.len(), lines[0], lines[2], lines[3]), (4, "\\cite{0}{a}", "\\cite{0}{c}", "\\entry{id=1}"));
        // The page is a number still: 5 or 6, no longer one of them alone.
        let page = crate::engine::tex::written_number(5, 6);
        assert_eq!(lines[1], format!("\\newlabel{{x}}{{{{1}}{{{page}}}}}"), "{widened:?}");
        // What it widened to holds the run's text: the same text again changes nothing.
        assert_eq!(widen_text(&widened, new, |_| false, |_| false), widened);
    }

    /// Once an order comes back the runs cycle, and the texts join as two
    /// paths' do: each text is in the result, which only climbs from there.
    #[test]
    fn a_rerun_in_an_order_seen_before_joins() {
        let (old, new) = ("\\a{1}\n\\b{2}\n", "\\b{2}\n\\a{1}\n");
        let widened = widen_text(old, new, |_| false, |_| true);
        assert_eq!(widened, join_written(old, new, false));
        assert!(widened.contains(LINE_OR), "{widened:?}");
    }

    /// Two lines that differ on both sides of a brace join per braced part:
    /// the page stays a number, not a line of any text.
    #[test]
    fn a_line_two_paths_wrote_apart_in_two_places_keeps_its_braces() {
        let joined = join_line(
            "\\newlabel{n.5}{{2}{\\numexpr +\\z@ \\relax }}",
            "\\newlabel{n.5}{{3}{\\numexpr +\\@ne \\relax }}",
            true,
        );
        // The page a written digit, the value an unknown name: the braces and the rest stay.
        assert!(joined.starts_with("\\newlabel{n.5}{{") && joined.ends_with(" \\relax }}"), "{joined:?}");
        assert!(joined.contains("{\\numexpr +"), "{joined:?}");
    }

    /// Paths that wrote the same lines but for one value (the last page)
    /// leave one text, that line joined: the file is not kept once per
    /// path, which a rerun would read once per text.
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

    /// Past the bound, only the nearest texts join: a text with a line more
    /// stays apart from those of another shape.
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
    use super::{Config, Machine, REST_SERIAL, Rc};
    use crate::engine::tex::{Tok, Token};

    /// A call's shape is a function of the input pending, never of what the
    /// memo of list hashes saw before. The memo kept a list's vague hash only
    /// when the path hashing it was approximated, so an approximated path
    /// read back none for a list an exact path met first. Whether it met the
    /// memo slot again depended on the list's address: cold runs of one
    /// document forked 462, 4.1k or 16.5k times.
    #[test]
    fn a_shape_does_not_depend_on_what_the_memo_saw() {
        let cfg = Config {
            load: crate::project::config::Load { format: false, ..Default::default() },
            texmf: crate::project::config::Texmf { kpsewhich: false, ..Default::default() },
            ..Config::default()
        };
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
}

#[cfg(test)]
mod refresh_tests {
    use super::Refresh;
    use crate::engine::mode::Looked;

    /// Intuition: a command's start state takes the list's size only when someone looked
    /// at it since the state last took it: every read and write counts a look, and a
    /// value put back ([`Looked::adopt`]) counts above both. So equal counts mean the
    /// saved value is the live one. A random walk of writes, reads, saves into two reused
    /// start states, and restores from them and from older copies: after each save the
    /// state holds the live value, and so does the pointer [`Looked::shared`] hands to
    /// the records of where a call began. Pins the count as a version: were a restore to keep
    /// the older count, a later save would skip a value that changed, and a rerun of a
    /// command would start with the list size of its first try.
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
            // The shared pointer holds the live value, and is one pointer while nobody looks.
            let shared = live.shared();
            assert_eq!((*shared, live.shares(&shared)), (*live.peek(), true), "step {step}");
            assert!(std::rc::Rc::ptr_eq(&shared, &live.shared()));
            assert_eq!(*starts[which].shared(), *starts[which].peek());
        }
        assert!(skipped > 0, "the walk saved twice with no look between");
    }
}

/// [`Machine::kp_push`]'s recorded lists (`engine/linebreak.rs`), tested here: the engine layer has no config.
#[cfg(test)]
mod kp_tests {
    use super::Machine;
    use crate::engine::linebreak::Kp;
    use crate::project::config::Config;

    /// Intuition: a list is named by what was pushed, never by the order lists were made:
    /// pushing a text again names every list as before, after another text branched off
    /// the same prefix, and in a copy (a checkpoint) that went on apart. Pins the per-list
    /// `next` hint of [`Machine::kp_push`], which answers a push without the hash-consing
    /// index and must give the index's answer.
    #[test]
    fn a_pushed_list_is_named_by_its_items_alone() {
        let cfg = Config {
            load: crate::project::config::Load { format: false, ..Default::default() },
            texmf: crate::project::config::Texmf { kpsewhich: false, ..Default::default() },
            ..Config::default()
        };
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

/// [`Machine::cover`] of one-of tokens, tested here: the tokens come from joins.
#[cfg(test)]
mod cover_tests {
    use super::{Binding, Config, Machine, Meaning, Rc};
    use crate::engine::tex::{Catcode, Tok, Token};

    /// Intuition: a one-of token's text may hold that token again (a join of
    /// loop passes) or one-of tokens nested past any bound, and its cover
    /// must still end: a cycle adds nothing new, a nesting past
    /// `limits.meaning_set` has no cover. Pins the unbounded recursion into
    /// one-of members that overflowed the stack on a beamer document.
    #[test]
    fn the_cover_of_a_one_of_holding_itself_ends() {
        let cfg = Config {
            load: crate::project::config::Load { format: false, ..Default::default() },
            texmf: crate::project::config::Texmf { kpsewhich: false, ..Default::default() },
            ..Config::default()
        };
        let mut m = Machine::new(&cfg, std::path::PathBuf::new());
        let chr = |c| Token::new(Tok::Chr(c, Catcode::Letter), Default::default());
        let one = m.one_of(vec![Rc::from([chr('a')]), Rc::from([chr('b')])], Default::default());
        let sym = one.cs().expect("a one-of token is a name");
        // Its first text now holds the token itself.
        let mut binding = Binding::builtin(Meaning::Unknown);
        let texts: [Rc<[Token]>; 2] = [Rc::from([one, chr('a')]), Rc::from([chr('b')])];
        binding.may = Some(texts.into_iter().map(super::explore::text_meaning).collect::<Vec<_>>().into());
        m.env.constant(sym, binding);
        let (class, _, len, _) = m.cover(&[&[one]]).expect("a cover");
        assert!(class.meets(crate::engine::tex::TextClass::of(Tok::Chr('a', Catcode::Letter))));
        assert_eq!(len, None, "a text holding itself has no length bound");
        // Nested one level more per pass, past the bound: no cover, no crash.
        let mut nested = one;
        for c in 0..usize::from(m.limits.meaning_set) + 4 {
            let other = char::from(b'c' + (c % 20) as u8);
            nested = m.one_of(vec![Rc::from([nested, chr(other)]), Rc::from([chr(other)])], Default::default());
        }
        assert!(m.cover(&[&[nested]]).is_none());
    }

    /// Intuition: a repetition (`text*`, a join of loop passes) is a one-of
    /// token whose own text holds it again, so whatever walks one-of texts
    /// must end on it. Every primitive is run with one as its operands (and
    /// with one-of tokens nested past `limits.meaning_set`), on a 2 MiB stack: a walk without a cycle guard overflows it, which ends
    /// the test binary. Pins that class for all readers at once.
    #[test]
    fn every_primitive_ends_on_a_text_that_holds_itself() {
        let run = || {
            let cfg = Config {
                load: crate::project::config::Load { format: false, ..Default::default() },
                texmf: crate::project::config::Texmf { kpsewhich: false, ..Default::default() },
                ..Config::default()
            };
            let mut base = Machine::new(&cfg, std::path::PathBuf::new());
            let chr = |c, cat| Token::new(Tok::Chr(c, cat), Default::default());
            let star = base.repeat_token(&[chr('a', Catcode::Letter)], Default::default());
            let either = base.one_of(
                vec![Rc::from([star, chr('1', Catcode::Other)]), Rc::from([chr('2', Catcode::Other), star])],
                Default::default(),
            );
            // Nested a level per loop pass, past `limits.meaning_set`.
            let mut deep = either;
            for c in 0..usize::from(base.limits.meaning_set) * 4 {
                let digit = chr(char::from(b'0' + (c % 10) as u8), Catcode::Other);
                deep = base.one_of(vec![Rc::from([deep, digit]), Rc::from([digit])], Default::default());
            }
            let (open, close, dot) = (chr('{', Catcode::Begin), chr('}', Catcode::End), chr('.', Catcode::Other));
            let name = |m: &mut Machine, n: &str| Token::new(Tok::Cs(m.intern(n)), Default::default());
            // A macro that reads to a delimiter, so the scans meet the operand too.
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
        /// Commands run per layout: each is about ten tokens.
        const STEPS: u32 = 64;
        std::thread::Builder::new().stack_size(2 << 20).spawn(run).expect("a thread").join().expect("no panic");
    }
}

#[cfg(test)]
mod log_bound_tests {
    use super::{Config, Machine};

    /// Intuition: what a run logs per raise of a diagnostic serves only to
    /// retract the raises of paths still in flight, so a long run's log stays
    /// as short as its open paths. Pins `diag_raised`, which kept every raise
    /// of the run: a beamer build's 33M raises of repeated rows made it a
    /// 1 GiB copy at the run's end, and the allocation aborted the process.
    #[test]
    fn the_raise_log_stays_bounded_over_a_long_run() {
        let cfg = Config {
            load: crate::project::config::Load { format: false, ..Default::default() },
            texmf: crate::project::config::Texmf { kpsewhich: false, ..Default::default() },
            ..Config::default()
        };
        const PASSES: usize = 2000;
        // One stray `\endcsname` per line: one row, raised on every line.
        let source = "\\endcsname\n".repeat(PASSES);
        let (mut m, _) = Machine::begin(&source, None, &cfg);
        m.run_guarded();
        let raised = m.raised_mark();
        assert!(raised >= PASSES, "every line raised: {raised}");
        assert!(m.diag_raised.len() < PASSES / 10, "{} raises kept of {raised}", m.diag_raised.len());
    }

    /// Intuition: the log of writes serves the calls and loops in flight,
    /// which ask for names, not for every write, so code that assigns for
    /// long holds a log as short as the names it writes. Pins the write
    /// log, one entry per assignment until the next token read from a
    /// file: thirty TikZ nodes made by one `\foreach` took it to 2 GiB,
    /// and the allocation that doubled it aborted the process.
    #[test]
    fn the_write_log_stays_bounded_over_a_long_call() {
        const WRITES: usize = 3000;
        const LOG: u64 = 64;
        // One call whose text assigns to two registers WRITES times each
        // and reads no source meanwhile.
        let define = format!("\\def\\a{{{}}}", "\\count1=1 \\count2=2 ".repeat(WRITES));
        let ran = |source: &str, write_log: u64, steps: Option<u64>| {
            let mut cfg = Config {
                load: crate::project::config::Load { format: false, ..Default::default() },
                texmf: crate::project::config::Texmf { kpsewhich: false, ..Default::default() },
                ..Config::default()
            };
            cfg.limits.write_log = write_log;
            cfg.limits.steps = steps.unwrap_or(cfg.limits.steps);
            let (mut m, _) = Machine::begin(source, None, &cfg);
            let before = m.env.assignments;
            m.run_guarded();
            (m.env.assignments - before, m.out.steps, m.env.sizes()[2])
        };
        // Stopped halfway through the call: a token read from the file
        // after it starts the log over.
        let call = format!("{define}\\a");
        let inside = Some((ran(&define, u64::MAX, None).1 + ran(&call, u64::MAX, None).1) / 2);
        let (whole, folded) = (ran(&call, u64::MAX, inside), ran(&call, LOG, inside));
        assert!(whole.0 > 4 * LOG && whole.2 as u64 >= whole.0, "every write was logged: {whole:?}");
        assert_eq!((folded.0, folded.1), (whole.0, whole.1), "the same run");
        assert!(folded.2 as u64 <= 2 * LOG, "{} writes kept of {}", folded.2, folded.0);
    }
}

/// [`Shapes`]: the level hashes [`Machine::call_shape_hash`] keeps with the input.
#[cfg(test)]
mod shape_tests {
    use super::{Frame, Machine};
    use crate::engine::tex::{Catcode, Tok, Token};
    use crate::project::config::Config;

    /// Intuition: a call's shape is a function of the input as it stands, however much of
    /// it an earlier call hashed. After each kind of change (a list pushed, a read on top,
    /// a token put back, a list ended, a frame changed below the top) the shape is that of
    /// a copy of the input, which starts without kept hashes. And the hash under the top
    /// level is the shape the call had before that level was pushed: what the nesting
    /// check compares. Pins the kept prefix: a change that [`Shapes::keep`] missed would
    /// give the hash of the input before it, so a loop would look like progress or a
    /// progressing call like a loop.
    #[test]
    fn a_call_shape_is_the_one_of_a_fresh_copy() {
        let cfg = Config {
            load: crate::project::config::Load { format: false, ..Default::default() },
            texmf: crate::project::config::Texmf { kpsewhich: false, ..Default::default() },
            ..Config::default()
        };
        let mut m = Machine::new(&cfg, std::path::PathBuf::new());
        let list = |from: char| -> std::rc::Rc<[Token]> {
            (from..).take(4).map(|c| Token::new(Tok::Chr(c, Catcode::Letter), Default::default())).collect()
        };
        let shape = |m: &mut Machine, below: usize| {
            let kept = m.call_shape_hash(&[], below);
            m.input = m.input.clone();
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
    use super::{Machine, Site, UNDO_ALL, Undo};
    use crate::analysis::facts::MeaningKind;
    use crate::engine::tex::{Span, Sym};
    use crate::project::config::Config;

    /// Intuition: a rerun of a command puts every call site back to what it was when the
    /// command began, and that is the site's first save since then. So a site already
    /// saved since the innermost running command began need not be saved again
    /// ([`Site::save`]). Two machines run the same random walk over the ways the log is
    /// used: a command begins inside another, ends, is run again, the outermost one ends
    /// (the log is dropped), a site is expanded, a call changes the rest of a site, and
    /// the table is rewritten without the log (the end of a package load). One saves every
    /// time, and the whole site, as the log once did. After each step both hold the same
    /// table. Pins the mark of the innermost command, the check of the saved place and
    /// the save of the first fields alone: with a stale place taken
    /// as a save, the mark of an outer command, or a rest written without the log and not
    /// kept first ([`Machine::keep_site_rests`]), a rerun would start from counts of its
    /// own first try and a loop would be cut a round early.
    #[test]
    fn a_site_saved_once_per_command_reruns_as_one_saved_every_time() {
        const SITES: u32 = 5;
        const STEPS: u32 = 20_000;
        let cfg = Config {
            load: crate::project::config::Load { format: false, ..Default::default() },
            texmf: crate::project::config::Texmf { kpsewhich: false, ..Default::default() },
            ..Config::default()
        };
        let mut machines = [
            (Machine::new(&cfg, Default::default()), Vec::new()),
            (Machine::new(&cfg, Default::default()), Vec::new()),
        ];
        let key = |k: u32| (Span { line: k + 1, ..Span::default() }, Sym(k));
        let table = |m: &Machine| -> Vec<Option<Site>> {
            (0..SITES).map(|k| m.expansion_sites.get(&key(k)).map(|s| Site { saved: 0, ..*s })).collect()
        };
        let mut seed = 1u64;
        let mut shorter = false;
        for step in 0..STEPS {
            // Knuth's MMIX generator: the high bits pick the step.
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
                            site.shape = u64::from(step);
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
}
