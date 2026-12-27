//! The mouth, the gullet and the stomach.
//!
//! `Machine` reads tokens from an input stack, expands macros, executes the
//! primitives `builtins` declares, and maintains the save stack. Where TeX
//! needs runtime information the interpreter abstracts: an undecided
//! conditional is analyzed branch by branch and the environments merged, and
//! a macro re-entering itself past `Config::max_expansions` is widened
//! instead of unfolded.

use crate::analysis::facts::Placed;
use crate::analysis::facts::{
    Definition, Diagnostic, Expansion, Facts, Load, LoadStatus, MeaningKind, Occurrence, Severity, Wrote,
};
use crate::analysis::graph::{CallGraph, ControlDep, DependencyGraph, EdgeKind, VertexTag};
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
use crate::project::config::{Config, stack_here};
pub use crate::project::overlay::NO_FILE;
use crate::util::seen::{self, Seen};
use crate::util::timing::{Phase, Timings};
pub(crate) use calls::{Deed, WriteText};
pub use checkpoint::setup_key;
pub use checkpoint::{BetweenRuns, Checkpoints, Lax, Packing, Preview, RunHooks};
pub(crate) use classes::decide;
use explore::Choice;
pub(crate) use may_run::{LuaKey, LuaSet};
use package_cache::Delta;
pub use package_cache::prune as prune_caches;
pub use package_cache::served as cache_served;
pub use package_cache::{TreeSize, tree_sizes};
pub use satex_tex::analysis::machine::*;
pub use start::Deferred;
use std::path::{Path, PathBuf};
use std::rc::Rc;
pub use stream::{PREFIX, Passed, Stream, passing, streaming};

pub(crate) mod classes;

mod calls;

mod checkpoint;

pub mod directive;

mod gullet;

mod apart;

pub mod explore;

mod inspect;

mod package_cache;

mod provisional;

mod stream;

named_enum! {
    /// One kind of interpreter action, recorded as an [`Event`].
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

/// One entry of the execution trace: what [`Step`] happened, to which name,
/// at which [`Span`]. Held by [`Analysis::trace`], the sequence `satex trace` prints.
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Event {
    /// Its number among all of the run's steps. `None` in a run gone on from a state that counted none
    /// ([`Checkpoints::trace_from`]).
    pub index: Option<u32>,
    /// Its place among the events kept, which `trace_stop` names: the same wherever the run began.
    pub nth: u32,
    pub depth: u16,
    pub kind: Step,
    pub name: Sym,
    pub span: Span,
    pub detail: Option<Box<str>>,
    /// The input still held at this step, nearest first: queued tokens, then file text.
    pub ahead: Option<Box<str>>,
    /// The arms the path took at each undecided choice so far, as `1.0`.
    pub fork: Box<str>,
    /// The queued tokens with their catcodes (16: a control sequence), and the `\meaning` of their names.
    pub queued: Box<[(Box<str>, u8)]>,
    pub meanings: Box<[(Sym, Box<str>)]>,
    /// Dev mode (`trace_state`): the abstract state at this step ([`Machine::snapshot`]).
    pub state: Option<Box<serde_json::Value>>,
    /// The characters set before this step ([`crate::analysis::facts::Text::at`]).
    #[serde(default)]
    pub set: u32,
    /// A macro call's definition and arguments as written: this call's, or a site fact's first call's.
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

/// A loaded file. [`Analysis::files`] is indexed by [`FileId`].
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct FileInfo {
    pub path: String,
    pub kind: LoadKind,
    /// The name a diagnostic gives this file: its path below the main file's folder, else its base
    /// name, prefixed by its directory when another file of the run shares it.
    pub short: String,
    /// Written by the run or by a program it ran before the first read ([`Analysis::build_file`]).
    #[serde(default)]
    pub built: bool,
    /// Numbered where a build's run looked for it ([`Machine::number_sought`]), and not read since.
    #[serde(default)]
    pub sought: bool,
    /// Whether it lies in the folder of the main file named, asked once ([`Analysis::project_file`]).
    #[serde(skip)]
    pub(crate) below: Below,
}

/// A main file's path, and whether [`FileInfo::path`] lies in its folder: both stand, so the answer does. No part of
/// what the file is.
#[derive(Clone, Default)]
pub(crate) struct Below(std::sync::OnceLock<(std::sync::Arc<str>, bool)>);

impl PartialEq for Below {
    fn eq(&self, _: &Below) -> bool {
        true
    }
}

/// Whether the file `name` the run writes, beside the main file in `dir`, is `path`.
pub(crate) fn named(dir: &Path, name: &str, path: &Path) -> bool {
    // most names differ: told without a copy of either path
    if Path::new(name).file_name() != path.file_name() {
        return false;
    }
    let norm = |p: &Path| p.components().filter(|c| *c != std::path::Component::CurDir).collect::<PathBuf>();
    norm(&dir.join(name)) == norm(path)
}

/// A build between two of its runs: the runs done, the build's files as the
/// next run reads them, and what the build knows of their history.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct BuildPending {
    pub run: u32,
    pub files: Vec<(PathBuf, String)>,
    pub widened: Vec<PathBuf>,
    pub written: Vec<(PathBuf, Vec<String>)>,
    /// The runs of the finished build that left `files` ([`Analysis::written_runs`]).
    pub runs: Vec<RunFiles>,
}

/// A build run kept while the next one runs, for the report should a budget stop that one.
/// Held whole, the build held two runs at once (a thesis: run 1's 5 GB under run 2): its tables
/// share no chunks with the next run's.
enum Report {
    /// The build files as they were before the run. A run is a function of its files, so it is
    /// rerun from them should the next stop. Most builds never show it, and encoding it cost
    /// 2.4 to 4.6 s per run on a thesis.
    Files(Vec<(PathBuf, Option<String>)>),
    /// Encoded as the document cache stores it, where a rerun may not fit the time left or its
    /// files are gone (a run an earlier process left).
    Encoded(Box<Encoded>),
}

/// [`Report::Encoded`].
struct Encoded {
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
    /// For tests: the build takes its time as used up after this run (0: the clock decides).
    #[doc(hidden)]
    pub static BUILD_CUT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// For tests: the build's time ends inside this run (0: the clock decides).
    #[doc(hidden)]
    pub static RUN_CUT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// For tests: [`RUN_CUT`]'s run goes on until it took this many steps.
    #[doc(hidden)]
    pub static RUN_CUT_AFTER: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// For tests: so many runs hit a bug of satex once they took [`RUN_CUT_AFTER`] steps.
    #[doc(hidden)]
    pub static BUGS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Whether the run on this thread is the one [`RUN_CUT`] names.
    static CUT_NOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// Whether a build runs on this thread: its runs may make a tool's file themselves
    /// ([`Machine::early_tool_file`]), which the build then checks and clears.
    static IN_BUILD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A build to go on with: its last run's analysis and where it stood. Without an analysis: the
/// files a finished build of an earlier text left.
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

impl LimitHit {
    /// The limit's value as a user writes it: bytes for `memory`, else the number.
    pub fn shown(&self) -> String {
        match self.key == "memory" {
            true => bytesize::ByteSize::b(self.value).display().iec().to_string(),
            false => self.value.to_string(),
        }
    }
}

/// Why a run's facts may lack something TeX would see, in the order a note names them.
#[derive(Clone, Copy, Debug)]
pub enum Gap<'a> {
    /// TeX's fatal stop (tex.web § 93): neither TeX nor the run reads past it.
    Fatal(Span),
    /// A file left unread or not found, a limit that cut a part, or every path dropped before the end.
    Skipped(&'a Diagnostic),
    /// `\includeonly` leaves parts out; their `.aux` stays.
    IncludeOnly,
    /// A budget stopped the run (the limit, when one was named).
    Budget(Option<&'a LimitHit>),
}

impl Gap<'_> {
    /// Whether the run did not get to the document's end.
    fn ends(&self) -> bool {
        match self {
            Gap::Fatal(_) | Gap::Budget(_) => true,
            // TeX stops at an `\input` of no file, LaTeX goes on past an `\include` (then no `rest`)
            Gap::Skipped(d) => d.code == "analysis-ended-early" || d.code == "unresolved-input" && d.rest().is_some(),
            Gap::IncludeOnly => false,
        }
    }
}

/// [`Analysis::coverage`]: no gap = the run read the whole document to its end.
#[derive(Debug)]
pub struct Coverage<'a>(pub Vec<Gap<'a>>);

impl<'a> Coverage<'a> {
    /// Whether an absence in the facts is an absence in the document.
    pub fn complete(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the run's end state is the document's: no stop before the end.
    pub fn ended(&self) -> bool {
        !self.0.iter().any(Gap::ends)
    }

    /// Whether the run left out something the user did not ask to leave out (`\includeonly` is asked).
    pub fn partial(&self) -> bool {
        self.0.iter().any(|g| !matches!(g, Gap::IncludeOnly))
    }

    pub fn first(&self) -> Option<Gap<'a>> {
        self.0.first().copied()
    }
}

/// Where the LaTeX2e kernel came from: the `latex.ltx` path, whether a [`Format`] cache was
/// read, and how far interpretation got.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct FormatInfo {
    pub source: String,
    pub definitions: usize,
    pub cached: bool,
    /// The cache file this format was read from or written to.
    pub cache: Option<String>,
    /// The last format line that produced a definition, and the line count. A large gap means the
    /// kernel was only partly read.
    pub reached: u32,
    pub lines: u32,
    /// Tokens the kernel build took (0 when read from a cache).
    pub steps: u64,
    /// Those of `steps` the fast tier read (`fast: true`).
    pub fast: u64,
    /// Why the kernel was built and not read from its cache, when it was.
    pub rebuilt: Option<String>,
    /// The commands the kernel wrote its definitions with ([`crate::caches::exports::written`]).
    pub definers: Vec<String>,
    /// The codes the kernel run set, against [`CatcodeTable::latex`].
    #[serde(default)]
    pub catcodes: Vec<(char, u8)>,
}

impl FormatInfo {
    /// What a run read of the kernel, however it came by it. How far a build got is its own: one cut short is not kept.
    pub(crate) fn read(&self) -> impl serde::Serialize + '_ {
        (&self.source, self.definitions, &self.definers, &self.catcodes)
    }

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

/// A document property as hyperref writes it into the PDF: `text` is what `\pdfstringdef`
/// makes of the value, `source` the token list it came from.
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

/// Cached per-character font state: the [`crate::engine::commands::NFSS`] names, their bodies
/// when last resolved, and the resolved row. Costs a few pointer comparisons, not five lookups.
#[derive(Clone, Default)]
pub(crate) struct FontWatch {
    pub(crate) names: Option<[Option<Sym>; crate::engine::commands::NFSS.len()]>,
    /// Held, not just pointed at, so a reused address cannot pass for an unchanged body.
    pub(crate) bodies: [Option<crate::engine::tex::Body>; crate::engine::commands::NFSS.len()],
    /// The same bodies as bare addresses, for the per-character comparison.
    pub(crate) at: [Option<*const [Token]>; crate::engine::commands::NFSS.len()],
    pub(crate) state: u16,
    /// The engine's current font at that resolution.
    pub(crate) font: u16,
    /// The period's `\sfcode`, and [`crate::analysis::facts::FontState::french`] at that resolution.
    pub(crate) stop: Option<Sym>,
    pub(crate) french: bool,
    /// `\pickup@font` and `\font@name`.
    pub(crate) pick: Option<(Sym, Sym, Sym)>,
}

/// A font `\font` loaded: its name and size (tex.web § 1257), which locate a TFM's metrics.
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct FontUse {
    pub name: String,
    pub size: crate::engine::value::Scaled,
    /// A native font (XeTeX's, luaotfload's) has no TFM: its name carries its features.
    #[serde(default)]
    pub native: bool,
}

/// Set by `--stats`: the run then counts its work per source line.
pub static HOT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! {
    static COUNTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `f`, whose runs on this thread count their work per source line.
pub fn counting<T>(f: impl FnOnce() -> T) -> T {
    crate::util::slot::within(&COUNTING, true, f).0
}

/// Whether a run started here counts its work per source line.
fn counted() -> bool {
    HOT.load(std::sync::atomic::Ordering::Relaxed) || COUNTING.get()
}

/// Work per source line, keyed by file and line.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Hot {
    pub steps: LookupMap<(FileId, u32), u64>,
    pub forks: LookupMap<(FileId, u32), u64>,
    pub joins: LookupMap<(FileId, u32), u64>,
    pub heads: LookupMap<(FileId, u32), u64>,
    /// The line the last steps stand on, and the run's steps when it was met: in `steps` once another line is met.
    line: Option<((FileId, u32), u64)>,
    /// Steps by the line the run was reading, whatever the commands it called stand on, and the line now read.
    read: LookupMap<(FileId, u32), u64>,
    reading: Option<((FileId, u32), u64)>,
    /// Untyped unknown text made, per place in satex's source that made it.
    #[serde(with = "crate::fixed::leaked_map")]
    pub untyped: HashMap<(&'static str, u32), u64>,
    /// Steps of the run's commands by how many paths were live (the last: more).
    pub by_paths: [u64; 8],
    /// Steps of top-level command runs that replay an earlier run's prefix.
    pub replayed: u64,
}

impl Analysis {
    /// `toks` as every answer shows them: [`detokenize`] with unknown text by what the run knows of it, a set of
    /// texts `{a|b}`, a number `⟨0 to 9⟩`, else `⟨?⟩`. Never one of satex's own names.
    ///
    /// [`detokenize`]: crate::engine::tex::detokenize
    pub fn spelled(&self, toks: &[Token]) -> String {
        self.spelled_in(&self.env, toks, 0)
    }

    /// [`Analysis::spelled`] over the values of `env`, `depth` sets deep.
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
            // a run of holes is one hole
            if text != HOLE || !out.ends_with(HOLE) {
                out.push_str(&text);
            }
        }
        out
    }

    /// Counts one unit of work at `span` in a hotspot table, when `--stats` is on.
    pub(crate) fn heat(&mut self, table: fn(&mut Hot) -> &mut LookupMap<(FileId, u32), u64>, span: Span) {
        if let Some(hot) = &mut self.hot {
            *table(hot).entry((span.file, span.line)).or_default() += 1;
        }
    }

    /// The run stands at `span` and reads line `reading`, when `--stats` is on: the steps from here on count for them
    /// until others are met, also those a read or the fast tier makes many at a time.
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

    /// The steps by the line their command stands on, where the run counted them ([`counting`]).
    pub fn line_steps(&self) -> LookupMap<(FileId, u32), u64> {
        self.hot.as_ref().map(|hot| self.steps_to_here(&hot.steps, hot.line)).unwrap_or_default()
    }

    /// The steps by the line of the file the run was reading, where the run counted them ([`counting`]).
    pub fn read_steps(&self) -> LookupMap<(FileId, u32), u64> {
        self.hot.as_ref().map(|hot| self.steps_to_here(&hot.read, hot.reading)).unwrap_or_default()
    }

    /// `table` with the steps of the line now under way.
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

    /// The `n` hottest lines of each table, one line per table.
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

/// What a run wrote to each file, by name: `None` where not known.
pub type RunFiles = Vec<(String, Option<String>)>;

/// Everything a run produced: the ending [`Env`] and [`CatcodeTable`], the recorded [`Facts`]
/// and [`DependencyGraph`], and the bookkeeping every `satex` command reads instead of the live
/// [`Machine`].
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Analysis {
    pub interner: Interner,
    pub graph: DependencyGraph,
    pub calls: Seen<CallGraph, { seen::CALLS }>,
    /// Which macro's replacement text each expansion was written in, in order met: what recursion
    /// is read from.
    pub observed: Seen<CallGraph, { seen::CALLS }>,
    pub files: Vec<FileInfo>,
    /// The file the user asked about, as opposed to everything it loads.
    pub main_file: FileId,
    /// Whether that file is a literate source, and which kind ([`crate::project::literate`]).
    pub literate: Option<crate::project::literate::Literate>,
    /// The build-system files that surround the document.
    pub project: Project,
    /// The provider, platform and output target this run assumed.
    pub plugins: Plugins,
    /// The TeX installation the run resolved files against.
    pub distribution: crate::caches::distribution::Distribution,
    /// Group depth at `\begin{document}`, the baseline for "local to a group".
    pub document_depth: Option<u16>,
    /// Files read and tokens taken at `\begin{document}`: the preamble's
    /// share of the build.
    pub preamble_cost: Option<(usize, u64)>,
    /// For each file, the position in the main file where its contents
    /// become visible: a definition in it is in scope from there.
    pub entry: Vec<Option<Span>>,
    /// Where the LaTeX2e kernel came from, and whether it was cached.
    pub format: Option<FormatInfo>,
    /// The `satex.yaml` in force, when one was read, and the settings it made.
    pub config: Option<PathBuf>,
    #[serde(with = "crate::fixed::json")]
    pub settings: Config,
    /// `\title`, `\author` and `\date` as PDF document properties, with their source tokens.
    pub metadata: Vec<Metadata>,
    /// Where the kernel defined each name, so a name with no definition site in this run still
    /// points at `latex.ltx`.
    pub kernel_sites: Rc<HashMap<Sym, Span>>,
    /// The fonts the run loaded, by number (what [`crate::analysis::facts::FontState::font`] names).
    pub fonts: std::collections::BTreeMap<u32, FontUse>,
    /// The distinct font states passed through, row 0 the unknown one, as
    /// [`crate::analysis::facts::Spot::font_state`] indexes them.
    pub font_states: Vec<crate::analysis::facts::FontState>,
    /// The meaning of every control sequence at the end of the run.
    pub env: Seen<Env, { seen::ENV }>,
    /// The names it may have defined besides, built of partly unknown text ([`Analysis::may_be_named`]).
    #[serde(default)]
    pub wild: Wild,
    /// The category codes in force at the end of the run.
    pub catcodes: CatcodeTable,
    #[serde(skip)]
    pub timings: Timings,
    pub facts: Facts,
    pub trace: crate::fixed::Chunked<Event>,
    /// The characters typeset from the lines a filtered trace covers.
    pub typeset: String,
    pub steps: u64,
    /// Bumped whenever `steps` is set rather than counted on ([`Machine::rebase_steps`]):
    /// steps from different epochs do not subtract.
    #[serde(default)]
    pub step_epoch: u64,
    /// The part of `steps` spent in outermost class and package loads, read or replayed.
    pub load_steps: u64,
    /// The part of `steps` replayed from package caches, not run.
    pub served_steps: u64,
    /// The limits that cut the run somewhere, in the order first reached.
    pub limits: Vec<LimitHit>,
    /// Source lines read from files, each counted to where it stopped.
    pub lines: u64,
    pub exhausted: bool,
    /// Where TeX's fatal stop left each open file, outermost first: TeX reads nothing past them,
    /// so neither do the findings. Empty when a path ran to its end.
    #[serde(default)]
    pub stopped: Vec<Span>,
    /// When the run's time budget began (`limits.seconds`).
    #[serde(skip)]
    pub started: Option<std::time::Instant>,
    /// Time spent building package caches: one-time work outside `limits.seconds` (a cold start
    /// caches every package).
    #[serde(skip)]
    pub caching: std::time::Duration,
    /// Final sizes of the interpreter's working sets.
    pub journal_size: usize,
    pub held_tokens_left: usize,
    /// The most loop heads one drive kept at once.
    pub loop_heads: usize,
    /// The most paths one drive held at once, the running one included, while the document ran.
    pub peak_paths: usize,
    /// The same while the output routine ran (tex.web § 1025), which LaTeX's page code makes on a
    /// page satex does not know.
    pub peak_output_paths: usize,
    /// Undecided choices made, each replay included: the paths' work, which `steps` counts only in
    /// part. Those the output routine makes on a page satex does not know are `output_forks`.
    pub forks: u64,
    pub output_forks: u64,
    /// Kept call effects: kept, replayed, steps the replays saved, and the names the ended records
    /// and kept effects read (what their keys are made of).
    #[serde(default)]
    pub call_memo: [u64; 4],
    /// Kept call effects of the build run before ([`calls::MemoCarry`]): handed on, replayed, steps saved.
    #[serde(default)]
    pub call_memo_carried: [u64; 3],
    /// Where the run spent itself, counted only under `--stats`.
    #[serde(default)]
    pub hot: Option<Box<Hot>>,
    /// Slots the joins of paths compared: their work, which `steps` leaves out.
    pub joined_slots: u64,
    /// The last 256 MiB step the memory report named.
    pub memory_reported: usize,
    /// Untyped unknown text made: text no typed text covers.
    pub untyped: u64,
    /// The package caches this run met: package, cache file, and whether `cached` (read),
    /// `stored`, or `stale: …` and read again.
    pub package_caches: Vec<(String, String, String)>,
    /// What the run wrote to each file, by name: `None` where not known.
    pub written: RunFiles,
    /// Where each line of `written` came from, by file: the place of the first token written to it. Kept (`Some`) by
    /// the run of a literate source or a batch file, whose written files are programs read back with their
    /// positions ([`crate::project::literate`]).
    pub origins: Option<std::collections::BTreeMap<String, Vec<Span>>>,
    /// `written` of each run of the build, first run first.
    pub written_runs: Seen<Vec<RunFiles>, { seen::BUILD }>,
    /// Runs the build took to reach the fixpoint ([`Machine::analyze_build`]).
    pub build_runs: u32,
    /// Set when `limits.seconds` left no time for the build's next run: where it starts
    /// ([`crate::caches::document`] keeps it).
    #[serde(skip)]
    pub build_pending: Option<Box<BuildPending>>,
    /// The files a finished build left for its runs to read back: the next build starts from them
    /// ([`crate::caches::document`] keeps them).
    #[serde(skip)]
    pub build_files: Vec<(PathBuf, String)>,
    /// The packages among them that were classes.
    pub class_caches: std::collections::BTreeSet<String>,
    /// Files served at least in part from a package cache replay, not read token by token:
    /// `summary --timings` marks them as cached instead of pricing them at zero.
    pub cached_files: crate::fixed::HashSet<FileId>,
    /// The bindings and category codes at `\begin{document}`, for probing what a command takes
    /// in the preamble.
    pub preamble: Option<Box<(Env, CatcodeTable)>>,
    /// The format's bindings the document started with: what a name means before anything
    /// redefines it.
    pub kernel: Option<Box<Env>>,
    /// What [`crate::analysis::probe`] found per name and view, computed on demand.
    #[serde(skip)]
    pub probes: Seen<
        crate::fixed::Mutex<HashMap<(Sym, crate::analysis::probe::State), crate::analysis::probe::Found>>,
        { seen::OPEN },
    >,
    /// The error calling each name on unknown arguments raises ([`crate::analysis::probe::call_faults`]).
    #[serde(skip)]
    pub faults: Seen<crate::fixed::Mutex<HashMap<Sym, crate::analysis::probe::Kept<Option<String>>>>, { seen::OPEN }>,
    /// The machines made from this run's state to answer questions in ([`Machine::sandbox`]).
    #[serde(skip)]
    pub sandboxes: crate::analysis::probe::Sandboxes,
    /// Cache for [`crate::analysis::probe::probe_contexts`]: environments worth probing a name
    /// inside, and what that found.
    #[serde(skip)]
    pub context_probes: Seen<crate::fixed::Mutex<ContextProbes>, { seen::OPEN }>,
    /// The fewest arguments each defined name takes, for completion: built once.
    #[serde(skip)]
    pub takes: crate::project::told::Told<crate::fixed::HashMap<String, u8>>,
    /// What [`crate::analysis::roles`] reads of the sources: read once.
    #[serde(skip)]
    pub role_sources: crate::project::told::Told<crate::analysis::roles::Sources>,
    /// What [`crate::analysis::tagging::of`] reads of the run: read once.
    #[serde(skip)]
    pub tagging: crate::project::told::Told<Option<Box<crate::analysis::tagging::Tagging>>>,
    /// Cache for [`crate::analysis::probe::argument_roles`]: roles a probe found for commands the
    /// run never called, by name.
    #[serde(skip)]
    pub probed_roles:
        Seen<crate::fixed::Mutex<crate::fixed::HashMap<String, Vec<crate::analysis::roles::Role>>>, { seen::OPEN }>,
    /// The entries of the document's bibliography databases, for completion: read once.
    #[serde(skip)]
    pub bib: crate::project::told::Told<Vec<crate::plugins::bib::Entry>>,
    /// The definitions of each name, by place in `facts.defs`, and how many there were ([`Analysis::defs_of`]).
    #[serde(skip)]
    pub defined: std::sync::OnceLock<(usize, crate::fixed::HashMap<Sym, Vec<usize>>)>,
    /// What the `scope` query shows of each name: built once.
    #[serde(skip)]
    pub scope_rows: Seen<std::sync::OnceLock<crate::project::told::Kept>, { seen::OPEN }>,
    /// What the `explain` query reads of the whole run for each definition: built once.
    #[serde(skip)]
    pub explained: Seen<std::sync::OnceLock<crate::project::told::Kept>, { seen::OPEN }>,
    /// What documentation lookups read of the run: built once.
    #[serde(skip)]
    pub said: crate::project::told::Told<crate::project::told::Kept>,
    /// The run's number among this process's runs, from 1: what [`Since::run`] names.
    #[serde(skip)]
    pub run: u64,
    /// How the run differs from the one before it, when it is that run apart from an edit
    /// ([`Checkpoints::analyze`]): what the last run built of its document may be kept.
    #[serde(skip)]
    pub since: Option<Since>,
    /// The digest of the document cache's copy this run is, served or stored: what a kept lint of it is
    /// found by ([`crate::linter::lint`]). `None` for a run no cache holds.
    #[serde(skip)]
    pub stored: Option<u64>,
}

/// A run that took the last run's rest after an edit ([`Machine::splice`]), or its whole end
/// (nothing it read changed). It holds what that run held, apart from what the edited lines
/// recorded and where a place on them stands.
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

/// Steps between two looks at the clock: a language server answers requests in a pause
/// once [`crate::util::progress::pause`] finds the last one long enough ago.
const PAUSE_MASK: u64 = (1 << 10) - 1;

/// Collection sizes change slowly: checking them on every token would cost more than it saves.
const CHECK_INTERVAL: u64 = 256;

/// The finding that names a bug of satex.
const BUG: &str = "internal-error";

/// How many tokens of an input list a call's shape hashes: an identity
/// key, not a limit on what runs.
const SHAPE_TOKENS: usize = 64;

/// What [`Machine::lists_state`] returns: the modes and the page, the list being built, and the
/// main vertical list's tail. A cached load leaves out the last two where it never looked at them.
type ListsState = (ModesState, Option<ListState>, Option<(crate::engine::mode::Last, crate::engine::mode::Dim)>);

type ModesState = (crate::engine::mode::Modes, Option<(Span, u32)>, crate::engine::mode::Modes, bool, bool);

type ListState = (u16, Option<crate::engine::mode::Natural>);

/// Bytes a `\csname`'s name gets up front ([`NameAccum`], the fast tier): most names of expl3 fit.
const NAME_ROOM: usize = 48;

/// Slots of [`Machine::shape_memo`].
const SHAPE_MEMO: usize = 1024;

/// Slots of [`Scratch::unwritten`], a power of two.
const UNWRITTEN: usize = 1024;

/// The most put-back tokens a spare list keeps room for ([`Machine::push_returned`]).
const SPARE_TOKENS: usize = 64;

/// One slot of [`Machine::shape_memo`]: the list, the position in it, and the hashes of what
/// is pending there (exact, and with unknown text's serials dropped where it holds some). The
/// loose hash is filled in at the first approximated read. At position `usize::MAX`: a macro
/// body's hash for [`Machine::call_key`].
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
    /// The run expanded the cycle. Otherwise it is read off replacement texts of unexpanded
    /// macros, which only says the names are there, not that expansion reaches them.
    pub observed: bool,
}

/// The names the kernel keeps counters under: the prefix of its `\value` (ltcounts: `\csname c@#1\endcsname`),
/// read from its text.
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

/// The LaTeX counters by the register each name stands for: two names of one register are one counter, however the
/// second was made (`\let\c@lemma\c@theorem`, aliascnt, the 2026 kernel's `\newcounteralias`).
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

    /// Every counter's name.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.values().flatten().map(String::as_str)
    }

    /// The other names of the counter `name`.
    pub fn others(&self, name: &str) -> Vec<&str> {
        let same = self.names.values().find(|n| n.iter().any(|n| n == name));
        same.into_iter().flatten().map(String::as_str).filter(|n| *n != name).collect()
    }

    /// [`Counters::others`] of the counter whose register is the command `name` (`c@main`).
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
    /// The steps TeX takes: those run, and those kept call effects stood for.
    pub fn tex_steps(&self) -> u64 {
        seen::note(seen::STEPS);
        self.steps + self.call_memo[2]
    }

    fn main_dir(&self) -> PathBuf {
        let main = self.files.get(usize::from(self.main_file)).map(|f| f.path.as_str()).unwrap_or_default();
        crate::project::paths::dir_of(Path::new(main))
    }

    /// The definitions of `name` in the run's order, by place in `facts.defs`: found by name, once the run is over.
    pub fn defs_of(&self, name: Sym) -> std::borrow::Cow<'_, [usize]> {
        let defs = &self.facts.defs;
        let (of, index) = crate::util::progress::built(&self.defined, || {
            let mut index: crate::fixed::HashMap<Sym, Vec<usize>> = Default::default();
            defs.iter().enumerate().for_each(|(i, d)| index.entry(d.name).or_default().push(i));
            (defs.len(), index)
        });
        match *of == defs.len() {
            true => index.get(&name).map(Vec::as_slice).unwrap_or_default().into(),
            // a run that went on from the one asked
            false => defs.iter().enumerate().filter(|(_, d)| d.name == name).map(|(i, _)| i).collect(),
        }
    }

    /// Whether `file` is the main file or lies in its directory tree.
    pub fn project_file(&self, file: FileId) -> bool {
        if file == self.main_file {
            return true;
        }
        self.files.get(usize::from(file)).is_some_and(|f| {
            let main = self.file_name(self.main_file);
            let ask = || crate::project::paths::within(&self.main_dir(), Path::new(&f.path));
            let (of, below) = f.below.0.get_or_init(|| (main.into(), ask()));
            // asked before the run named its main file, or in a run of another document
            let below = if **of == *main { *below } else { ask() };
            below && !f.built && !self.built_path(&self.main_dir(), Path::new(&f.path))
        })
    }

    /// Whether `path` is a build file (`.aux`, `.bbl`) or any the run or a program it ran
    /// writes: its own output read back, derived from the sources.
    pub fn build_file(&self, path: &Path) -> bool {
        let dir = self.main_dir();
        self.built_path(&dir, path) || self.files.iter().any(|f| f.built && Path::new(&f.path) == path)
    }

    /// [`Analysis::build_file`] by name: a name the run wrote is the file beside the main
    /// file `dir`, never one of that name in another folder.
    fn built_path(&self, dir: &Path, path: &Path) -> bool {
        self.settings.load.is_build_file(path) || self.written.iter().any(|(name, _)| named(dir, name, path))
    }

    /// The line of `file` to show for `line`: where the file holds the line now, for one named by what it sets
    /// ([`Mouth::kept_lines`]), as this run wrote it or as it started with it; the first line where neither does.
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

/// Nothing is read from outside: no format, no installation.
fn bare_config() -> Config {
    Config {
        load: crate::project::config::Load { format: false, ..Default::default() },
        texmf: crate::project::config::Texmf { kpsewhich: false, ..Default::default() },
        ..Config::default()
    }
}

impl Analysis {
    /// Macros whose expansion reached themselves, and the cycles named by the replacement texts
    /// of macros never expanded.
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

    /// For commands that read the source without interpreting it.
    pub fn empty() -> Analysis {
        Machine::new(&bare_config(), PathBuf::new()).out
    }

    /// A run that reads nothing: `files` registered, the main one first, beside the build files and
    /// magic comments, for the early lint rules ([`crate::linter::early`]). A package of `loads`
    /// is looked up as a run would, and is `NotFound` when absent.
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

    /// Whether a definition made at `span` is in scope at `line:col` of `file`. Both climb to the
    /// file they share: a subfile position sees what its `\input` call saw, and a definition
    /// sits where its call does.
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
        // The definition's file is no ancestor of the position: it stands where its call does.
        match entry(span.file) {
            Some(call) if span.file != self.main_file => self.visible_in(call, file, line, col),
            _ => false,
        }
    }

    /// A budget that depends on the machine stopped the run: it read part of the document, or
    /// left the build's passes unsettled.
    pub fn stopped(&self) -> bool {
        self.exhausted || self.limits.iter().any(|l| matches!(l.key, "seconds" | "memory"))
    }

    /// Whether a name built of partly unknown text (`\csname\string\x\endcsname` under an unknown `\escapechar`) may
    /// be `name`: then it may have a meaning at the run's end that [`Analysis::env`] does not hold.
    pub fn may_be_named(&self, name: &str) -> bool {
        self.wild.matches(name)
    }

    /// Whether a bug of satex ended the run ([`Machine::run_guarded`]): nothing is kept of it, no later run goes on
    /// from it.
    pub fn crashed(&self) -> bool {
        self.facts.diagnostics.iter().any(|d| d.code == BUG)
    }

    /// Whether `\includeonly` selects parts (`\if@partsw` is not `\iffalse`).
    pub fn includeonly(&self) -> bool {
        self.interner.lookup("if@partsw").is_some_and(|sym| {
            self.env.meaning(sym).prim() != Some(Primitive::If(crate::engine::builtins::Cond::False))
        })
    }

    /// What the run read of the document: the one fact every claim that something is absent,
    /// unused or never closed rests on.
    pub fn coverage(&self) -> Coverage<'_> {
        let mut gaps: Vec<Gap<'_>> = self.stopped.first().map(|&at| Gap::Fatal(at)).into_iter().collect();
        let cut = |code: &str| matches!(code, "analysis-ended-early" | "limit-reached");
        let skipped = |d: &&Diagnostic| cut(d.code) || crate::analysis::facts::LACKS.contains(&d.code);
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

    /// The assumption a file with no document around it is read under ([`crate::analysis::facts::PREAMBLE`]).
    pub fn preamble_unknown(&self) -> Option<&Diagnostic> {
        self.facts.diagnostics.iter().find(|d| d.code == crate::analysis::facts::PREAMBLE)
    }

    /// Whether this run is `prior` apart from what its edited lines typeset: it took `prior`'s
    /// rest ([`Since`]), names and binds every name as `prior` does, and holds `prior`'s calls, graph,
    /// definitions, loads, diagnostics, expansions and occurrences, apart from places on the
    /// edited lines, which moved with the text ([`Since::moved`]). What is built from those
    /// alone, reading places only to compare them, is then alike for both runs, and so is what
    /// it says off the edited lines.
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

    /// Takes over what `prior` built for requests (the probes, the fewest arguments each name
    /// takes, the tagging state, the rows of names in scope) where this run is `prior` apart
    /// from the text typeset ([`Analysis::same_but_text`]): each reads only bindings,
    /// definitions, loads, calls, and places in their order. Whether it did.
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
        self.takes.take(&prior.takes);
        self.tagging.take(&prior.tagging);
        take(&self.scope_rows, &prior.scope_rows);
        take(&self.explained, &prior.explained);
        true
    }

    /// Kernels and package caches this run built: one-time work the next run reuses.
    pub fn caches_built(&self) -> usize {
        let packages =
            self.package_caches.iter().filter(|(name, _, state)| name != "document" && state.ends_with("stored"));
        packages.count() + usize::from(self.format.as_ref().is_some_and(|f| f.rebuilt.is_some()))
    }

    /// One line per limit that cut the run: which, where first, and how to raise it.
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

    /// One line of resource accounting, for benchmarking and for the budgets.
    pub fn stats(&self, elapsed: std::time::Duration) -> String {
        let facts = &self.facts;
        let c = |n: usize| compact_count(n as u64);
        let peak = peak_memory().map_or(String::new(), |kb| format!("  {} MiB peak", kb / 1024));
        let exhausted = if self.exhausted { "  |  budget exhausted" } else { "" };
        // the headline is the whole command; its phases add up to it with what the others leave (output)
        let took = |lint: bool| -> f64 {
            let phases = self.timings.phases().into_iter();
            phases
                .filter(|(p, _)| (*p == crate::util::timing::Phase::Lint) == lint)
                .map(|(_, d)| d.as_secs_f64())
                .sum::<f64>()
                + 0.0
        };
        // an empty sum is -0.0, which prints as `-0.000s`: adding zero makes it positive
        let (lint, run) = (took(true), took(false));
        let write = (elapsed.as_secs_f64() - lint - run).max(0.0);
        [
            format!(
                "{:.3}s (run {run:.3}s, lint {lint:.3}s, write {write:.3}s){peak}{exhausted}",
                elapsed.as_secs_f64()
            ),
            // A replayed cache segment counts the steps its build ran: say how many.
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

    /// One line per cache this run met: kernel, class, hooks and package segments, reused or
    /// rebuilt and why. Reused packages are counted.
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
                // A stale cache read again and stored: the reason is why it was read.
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
    /// The root document's path.
    pub fn main_path(&self) -> &std::path::Path {
        self.file_name(self.main_file).as_ref()
    }
    /// The name the file is read as: for a `.dtx` read as a product of it (`load.product`), the product's.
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

/// Positions of given-back tokens remembered per file: the window within which a re-read
/// lookahead token still counts as the file's.
pub(crate) const RECENT_FILE_SPANS: usize = 64;

/// Records which primitive each second spelling copies, so `\meaning` names the primitive as
/// for a `\let` copy.
fn set_primitive_aliases(env: &mut Env, interner: &mut Interner, engine: crate::project::config::Engine) {
    for (alias, primitive) in crate::engine::builtins::primitive_aliases(engine) {
        env.aliases.insert(interner.intern(alias), interner.intern(primitive));
    }
}

/// A loop head without its content: call site, deciding command, source
/// progress.
pub(crate) type LoopId = (Span, Sym, u64);

/// The one maker of a [`LoopId`]. `source_progress` counts the lines `\read` took too: a loop over a data file gets on
/// with each. Every count kept per loop is asked under the key it was counted under.
pub(crate) fn loop_id(at: Span, by: Sym, source_progress: u64) -> LoopId {
    (at, by, source_progress)
}

/// The loop entry a path descends from (its assignment stamp) and how many passes the path
/// itself made. A sibling that only arrives at the same head made none.
pub(crate) type PassOf = (u64, u32);

/// Per loop, what a path's last pass began with ([`Machine::pass_bound`]) and its lineage.
/// Only loops at the source progress of the last head: past it none of the others is met again
/// ([`LoopId`]), and a join walks the table. Persistent, since each head and fork copies it.
/// Written out sorted, so equal tables serialize alike.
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

    /// The same table, not only equal entries: a copy shares it whole.
    fn same(&self, other: &Self) -> bool {
        self.loops.ptr_eq(&other.loops)
    }

    /// For each loop the larger bound and pass count: the join made as many passes as either.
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
    /// A file being read. `depth` is the group nesting the file started at, so a group it leaves
    /// open can be reported and given up.
    File {
        #[serde(with = "crate::fixed::shared")]
        mouth: Rc<Mouth>,
        package: Option<Sym>,
        depth: usize,
        /// The conditional nesting the file started at, so one it leaves open does not govern the
        /// rest of the run.
        conds: usize,
        /// Whether `\everyeof` was inserted at its end (etex.ch `eof_seen`).
        eof_seen: bool,
        /// The source progress past a file of several texts: the same whichever text a path read,
        /// so the paths join after it.
        ends_at: Option<u64>,
        /// The calls enclosing it when it was opened: its lines are read on behalf of none
        /// below the innermost of them.
        calls: usize,
    },
    /// A token list. One expansion may stand on several: a long argument is shared, not copied,
    /// into its replacement text ([`substitute_parts`]). The lowest list is the expansion's own
    /// and the ones above are `upper`: their tokens are its tokens, but the expansion ends with
    /// the lowest. `held` is what the list counts in `held_tokens`: a shared argument counts at
    /// its first use only.
    Tokens {
        #[serde(with = "crate::fixed::shared")]
        toks: Rc<[Token]>,
        pos: usize,
        expanding: Option<Sym>,
        held: usize,
        upper: bool,
        /// The conditionals, innermost group and assignment count when pushed: what its text
        /// opened and wrote lies above.
        at: (usize, u64, u64),
    },
    /// A `\scantokens` pseudo file. Its characters are tokenized as read, so a catcode change
    /// inside it governs the rest of it (etex.ch `pseudo_input`). `eof` is the `\everyeof` read
    /// at its end.
    Pseudo {
        #[serde(with = "crate::fixed::shared")]
        mouth: Rc<Mouth>,
        at: Span,
        #[serde(with = "crate::fixed::shared")]
        eof: Rc<[Token]>,
        pos: usize,
        /// LuaTeX's `\scantextokens`: its end is no end of a file, and reads no `\everyeof`.
        text: bool,
    },
    /// Tokens a lookahead read and gave back, newest last. It lives on the input stack so a file
    /// opened after the lookahead is still read before them, as TeX inserts it.
    Returned(Vec<Token>),
    /// Nothing is read across this: it ends a token list run to completion on its own, such as
    /// an option body or a conditional arm.
    Boundary,
}

impl Frame {
    /// A top-level file: opened outside any group, conditional or call.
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

/// The input stack (tex.web § 300). Frames are small and kept by value: a token list's text
/// and a file's reader are shared. A command's start is not copied: its [`Trail`] keeps each
/// frame as it was before its first write.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Input(Vec<Frame>, Shapes, #[serde(skip)] Trail);

/// The frames as they were where each open command began ([`Input::begin`]), as an undo log:
/// nearly every command makes no choice and never needs its start, so a copy per command
/// would be waste. Every write goes through [`Input`]'s methods, which log a frame before its
/// first write since the innermost begin. A copy holds no trail: a copied machine has no
/// command open.
#[derive(Debug, Default)]
struct Trail {
    /// (frame index, the frame before its first write in an epoch), oldest first.
    entries: Vec<(usize, Frame)>,
    epochs: Vec<Epoch>,
    /// The innermost epoch's lowest frame written: every frame from there up is logged or new.
    /// 0 with none open, so a write logs nothing.
    low: usize,
    /// Lists of logged put-back frames, for the next one logged.
    spare: Vec<Vec<Token>>,
    /// Tests: each epoch also copies the frames, to hold the trail against.
    check: bool,
}

impl Clone for Trail {
    fn clone(&self) -> Trail {
        Trail::default()
    }
}

/// One open command's start: where its entries begin, the frames then, and its
/// [`Trail::low`] while a command inside it runs.
#[derive(Debug)]
struct Epoch {
    start: usize,
    len: usize,
    low: usize,
    copy: Option<Vec<Frame>>,
}

type ShapeLists<'a> = (std::cell::RefMut<'a, Vec<(u64, usize)>>, std::cell::RefMut<'a, Vec<(u64, bool)>>);

/// The most put-back lists kept for reuse: bounds what the pool holds.
const SPARE_LISTS: usize = 64;

/// A logged frame no epoch needs: its put-back list kept for the next one logged.
fn recycle(spare: &mut Vec<Vec<Token>>, frame: Frame) {
    if let Frame::Returned(mut toks) = frame
        && spare.len() < SPARE_LISTS
    {
        toks.clear();
        spare.push(toks);
    }
}

/// Per frame of an [`Input`], the hash of the levels up to it and their number
/// ([`Machine::call_shape_hash`]), for the lowest frames unchanged since: a call hashes only
/// the frames above them. A copy starts without. The second list is the same chain of loose
/// hashes, filled by approximated calls, each with whether a level up to it holds rests of
/// unknown text. Entries from `valid` on may be stale: a read only lowers the mark, the next
/// call drops them.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct Shapes(std::cell::RefCell<Vec<(u64, usize)>>, std::cell::RefCell<Vec<(u64, bool)>>, std::cell::Cell<usize>);

impl Clone for Shapes {
    fn clone(&self) -> Shapes {
        Shapes::default()
    }
}

impl Shapes {
    /// The frames from `frames` on may have changed.
    fn keep(&mut self, frames: usize) {
        let valid = self.2.get_mut();
        *valid = (*valid).min(frames);
    }
}

/// Notes the lines `mouth` read to their end, of the user's files as [`Machine::own_file`]
/// decided at the open (undecided ones are kept).
fn note_lines(out: &mut Analysis, own_files: &[u8], mouth: &mut Mouth) {
    if mouth.lines.is_empty() {
        return;
    }
    let lines = std::mem::take(&mut mouth.lines);
    if own_files.get(usize::from(mouth.file)) != Some(&1) {
        out.facts.note_reads(mouth.file, lines);
    }
}

/// What makes two diagnostics one row: code, place, message, and for an engine error the place
/// in the user's files it came from, so each cause shows.
pub(crate) fn diag_key(
    code: &'static str,
    span: Span,
    message: &str,
    origin: Option<Span>,
) -> (&'static str, Span, u64) {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    message.hash(&mut hasher);
    if TEX_ERRORS.iter().any(|(c, _)| *c == code) || code == "missing-dollar" {
        origin.hash(&mut hasher);
    }
    (code, span, hasher.finish())
}

impl Input {
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    /// The kept shape lists without stale entries. The caller fills the first up to
    /// [`Input::len`], so both count as valid that far.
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

    /// Whether the next token comes from a token list, not a file's mouth: TeX tokenized it
    /// already, so a catcode change now cannot reach it (tex.web § 325).
    pub(crate) fn ahead_tokenized(&self) -> bool {
        self.tokenized_under(0)
    }

    /// [`Self::ahead_tokenized`], had the `top` frames ended.
    pub(crate) fn tokenized_under(&self, top: usize) -> bool {
        self.0
            .iter()
            .rev()
            .skip(top)
            .find(|f| !read_out(f))
            .is_some_and(|f| matches!(f, Frame::Tokens { .. } | Frame::Returned(_)))
    }

    /// The next token of the list on top, read.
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

    /// The frames from `i` on may change: the open command's trail keeps them first.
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
            // A put-back list is copied into a spare one: they change on nearly every read.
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

    /// The whole stack replaced, as [`Machine::restore_path`] does: logged as every frame written.
    pub(crate) fn replace(&mut self, input: Input) {
        self.write(0);
        (self.0, self.1) = (input.0, input.1);
    }

    /// A command begins: from here its start can be rebuilt ([`Input::at`]). The epoch number.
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

    /// The open epochs.
    pub(crate) fn depth(&self) -> usize {
        self.2.epochs.len()
    }

    /// The input as it was at the begin of epoch `epoch`, the live one left as it is.
    pub(crate) fn at(&self, epoch: usize) -> Input {
        let e = &self.2.epochs[epoch - 1];
        let mut was: Vec<Option<&Frame>> = vec![None; e.len];
        // The first entry of a frame since the begin holds it as it was then.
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

    /// The lowest frame a list was read from since epoch `epoch` began, with the expansion it is part of: all of that
    /// is text the epoch's command reads. The number of frames where none was, or the epoch is over.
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

    /// The commands from epoch `depth` up are over: their entries go to the command around
    /// them where it still needs them, else away.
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
            // A frame the outer command wrote already is logged there.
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

/// The `\global`, `\long`, `\outer` and `\protected` prefixes waiting for the next definition
/// or assignment. [`Machine::define`] consumes and resets them.
#[derive(Debug, Default, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Prefixes {
    pub global: bool,
    /// An unknown `\globaldefs` leaves the assignment local or global ([`Machine::scope`]).
    pub either: bool,
    pub long: bool,
    pub outer: bool,
    pub protected: bool,
    /// `\immediate`: the next `\write`, `\openout` or `\closeout` acts now
    /// (tex.web § 1375).
    pub immediate: bool,
}

/// How a conditional level ends (tex.web § 489: `if_limit`). [`CondFrame::limit`]
/// holds it while the level is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum CondLimit {
    /// The `\else` of this level is still to come.
    Else,
    /// An `\or` or the `\else` of an `\ifcase`.
    Or,
    /// Only `\fi` may still turn up.
    Fi,
}

/// Looks at state a package cache may leave open ([`Machine::state_used`]).
#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct StateUsed {
    outputs: std::cell::Cell<u64>,
    pending: std::cell::Cell<u64>,
    conds: std::cell::Cell<u64>,
}

/// One entry of the condition stack ([`Machine::conds`]): whether `\else` is still to come and
/// whether the branch taken is decided.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct CondFrame {
    pub limit: CondLimit,
    /// Whether this level pushed a control dependency.
    pub dep: bool,
    /// Where the `\if…` stood, so that its `\fi` can close the construct.
    pub at: Span,
    /// e-TeX's `\currentiftype`, `None` where satex cannot tell.
    pub kind: Option<i8>,
    /// It stands for any number of such conditionals, none too (a widened stack).
    pub many: bool,
    pub site: CondSite,
}

/// Where the document stood as a conditional began. It tells no two states apart.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct CondSite(pub Span);

impl PartialEq for CondSite {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// tex.web § 305 `scanner_status`: what a scan that meets the end of a file is in the middle of.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Scanner {
    Normal,
    Skipping,
    Defining,
    /// The macro whose arguments are read: TeX's `warning_index`.
    Matching(Sym),
    Absorbing,
}

/// tex.web § 392 `long_state`: why an argument scan ran away. Only `\par` in a non-`\long`
/// macro prints "Paragraph ended" (§ 396); an `\outer` token or the file's end set
/// `outer_call` and report their own error (§§ 336-338). `Cut` is satex's own: an argument met
/// a `}` in text a cut left after its `\unknown` ([`Machine::after_cut`]), whose `{` the
/// summarized code may have taken. The call is dropped as TeX's recovery would, but no error
/// is TeX's there. `Ended` too: a text run on its own ([`Frame::Boundary`]) ended inside the
/// arguments, which TeX reads on in what follows the text. That is not known there, so the call
/// is dropped and what the text stood for is unknown ([`Machine::list_ended`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Runaway {
    #[default]
    No,
    Par,
    Outer,
    FileEnded,
    Cut,
    Ended,
    /// tex.web § 398: a token that is not the parameter text's.
    Mismatch,
}

/// One run of [`Machine::drive`]: a main-loop command, or one token of the expanding scan on
/// top of [`Machine::scans`].
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) enum Unit {
    /// A main-loop command.
    Command,
    /// One token of a body read while expanding (tex.web § 477), ending at its `}`.
    /// `opened_in` and `gaps` are for `body_lost_its_end`.
    Body { opened_in: Option<FileId>, gaps: u64 },
    /// One token of a list expanded to its end.
    Expand,
    /// One token of the name `\csname` builds (tex.web § 372).
    Name,
    /// A whole ⟨number⟩ scan in one run (`\number`, `\romannumeral`). Arms
    /// that end it in one place join, their values one hull.
    Number,
}

/// Whether the call a file made at `call` wrote the token at `span`: it stands there or behind.
pub(crate) fn written_by(call: Option<(Sym, Span)>, span: Span) -> bool {
    call.is_some_and(|(_, call)| call.file == span.file && (span.line, span.col) >= (call.line, call.col))
}

/// The name a `\csname` has built so far ([`Machine::scan_csname_chars`]).
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct NameAccum {
    /// The names the joined paths built, each the text before its first unknown part (once it has
    /// one) and the text after its last. The name is one of them, split again once complete.
    pub(crate) names: Vec<(Option<String>, String)>,
    /// Per name, what the one-of tokens and typed digits it read were narrowed to on the paths
    /// that built it ([`Machine::note_took`]): the split per name narrows them again.
    pub(crate) took: Vec<Took>,
    pub(crate) at: Option<Span>,
    pub(crate) at_written: bool,
    /// Characters of the name before the first one the calling file wrote: what the code put in
    /// front of the user's text.
    pub(crate) written_from: Option<usize>,
    pub(crate) files: Vec<FileId>,
    pub(crate) closed: bool,
    pub(crate) stopped: Option<Sym>,
    /// What the unknown parts and the differences between names may hold: digits make the name the
    /// text around a number.
    pub(crate) gap: TextClass,
    /// The typed digits that are its one unknown part.
    pub(crate) number: Option<Sym>,
    /// The `\csname` that reads it: where its choices are made.
    pub(crate) site: Span,
    /// Read for `\ifcsname`: names spelled in full that answer alike stay one of them, on one path.
    pub(crate) keep_spelled: bool,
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

    /// A character token of the name, read at `span`. One the calling file wrote in this call
    /// names the place.
    pub(crate) fn take_char(&mut self, c: char, span: Span, file_call: Option<(Sym, Span)>) {
        self.push(crate::engine::tex::named_char(c));
        if !self.files.contains(&span.file) {
            self.files.push(span.file);
        }
        let written = written_by(file_call, span);
        if span.line > 0 && (self.at.is_none() || written && !self.at_written) {
            (self.at, self.at_written) = (Some(span), written);
            if written {
                self.written_from = Some(self.names[0].1.chars().count() - 1);
            }
        }
    }

    /// An unknown part, digits or not: what came before it is the prefix, and the name goes on
    /// after it. Text between two unknown parts joins the gap.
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

    /// The names as one: what they all begin with, an unknown part, and what they all end with.
    pub(crate) fn collapse(&mut self) {
        // One name is its own join: nothing to rebuild.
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
        self.spell_taking(texts.iter().map(|t| (t.clone(), Took::new())).collect());
    }

    /// Each name goes on with each value of the typed digits `sym` that name took.
    pub(crate) fn spell_number(&mut self, sym: Sym, values: std::ops::RangeInclusive<i64>) {
        let num = |v| vec![(sym, Narrowed::Number(crate::engine::value::Num::exact(v)))];
        self.spell_taking(values.map(|v| (v.to_string(), num(v))).collect());
    }

    /// Each name goes on with each text its paths may still take, and has taken what stands with it.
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

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Narrowed {
    Texts(Rc<[Meaning]>),
    Number(crate::engine::value::Num),
}

impl Narrowed {
    /// Whether no run takes both.
    fn excludes(&self, other: &Narrowed) -> bool {
        match (self, other) {
            (Narrowed::Texts(x), Narrowed::Texts(y)) => !x.iter().any(|m| y.contains(m)),
            _ => false,
        }
    }
}

/// What two paths that built one name took: the tokens both narrowed, each to what either left.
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

/// A name built around unknown text: prefix, suffix, whether the gap is digits, and the number
/// they are when one number.
pub(crate) type Gapped = (String, String, TextClass, Option<Sym>);

/// What an expanding scan has made so far. It goes with the path, so the arms of a choice
/// inside the scan join where they meet again. Older tokens are frozen in shared chunks, so
/// saving a path is cheap.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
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
    /// A scan of text ([`Unit::Expand`], [`Unit::Body`]), which may end as a whole in unknown
    /// text ([`Machine::end_text_scan`]).
    pub(crate) text: bool,
    /// That text is a list of its own ([`Unit::Expand`]): what is read there is all of it.
    list: bool,
    /// It ended in unknown text ([`Machine::end_text_scan`]), standing for what every path of it
    /// makes.
    pub(crate) hole: bool,
    /// Where it holds the expansion of a name a join left paired, and the name
    /// ([`Machine::settle_paired`]).
    pub(crate) paired: Vec<(usize, Sym, Tok)>,
    /// The step it began at: its name over reruns of what it encloses ([`Machine::scan_spent`]).
    born: u64,
    /// The epoch of the input its first command opens ([`Input::begin`]).
    epoch: usize,
}

impl Clone for Accum {
    fn clone(&self) -> Accum {
        let mut copy = Accum::default();
        copy.clone_from(self);
        copy
    }

    /// Into the buffers it has: a path's start is saved before every command and scan
    /// ([`Machine::save_start`]), with every scan open around it.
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
        (self.base, self.conds, self.text, self.list, self.hole) = (o.base, o.conds, o.text, o.list, o.hole);
        (self.born, self.epoch) = (o.born, o.epoch);
    }
}

impl Accum {
    /// Tokens the tail holds before it is frozen into a chunk. Small: every path snapshot clones
    /// the tail.
    const CHUNK: usize = 32;

    pub(crate) fn len(&self) -> usize {
        self.chunks.iter().map(|c| c.len()).sum::<usize>() + self.tail.len()
    }

    fn freeze(&mut self) {
        if self.tail.len() >= Self::CHUNK {
            self.chunks.push(Rc::from(std::mem::take(&mut self.tail)));
        }
    }

    /// The tokens in shared chunks.
    fn frozen(&self) -> usize {
        self.chunks.iter().map(|c| c.len()).sum()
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
            list: self.list,
            hole: self.hole,
            born: self.born,
            epoch: self.epoch,
        }
    }

    /// The name a name scan built, or the text around its unknown part and whether that part is
    /// digits.
    pub(crate) fn built(self) -> Result<String, Gapped> {
        let mut n = self.name.unwrap_or_default();
        n.collapse();
        match n.names.remove(0) {
            (None, name) => Ok(name),
            (Some(prefix), name) => Err((prefix, name, n.gap, n.number.filter(|_| TextClass::DIGIT.contains(n.gap)))),
        }
    }

    /// The names of a name scan that is one of several known names.
    pub(crate) fn spelled(&self) -> Option<Vec<String>> {
        let n = self.name.as_deref().filter(|n| n.names.len() > 1)?;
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

/// Prefix for the names under which registers addressed by number are kept.
const REGISTER: char = '\u{2}';

/// What a register's own name starts with: `\u{2}count3`.
pub const REGISTER_PREFIX: char = REGISTER;

/// A text copied through into an `\edef` body ([`Machine::copy_through`]): whose, where in the
/// body, how long, how much longer it could have been within the limits met, and whether it
/// predates the load recorded.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct CopyEvent {
    pub sym: Sym,
    pub at: usize,
    pub len: usize,
    pub room: i64,
    pub fresh: bool,
}

/// Where an `\openin` stream may stand in one text: before line `lo` up to `hi`, [`CLOSED`]
/// past the text. One text and `lo == hi` is exact.
#[derive(Clone, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct At {
    pub(crate) lines: Rc<Vec<String>>,
    pub(crate) lo: usize,
    pub(crate) hi: usize,
    /// The file whose lines these are, where each line taken is logged as read
    /// ([`crate::project::overlay::took_lines`]). `None`: its text is logged as read whole.
    pub(crate) file: Option<Rc<str>>,
}

impl At {
    fn exact(lines: Rc<Vec<String>>, at: usize) -> At {
        At { lines, lo: at, hi: at, file: None }
    }

    fn closed() -> At {
        At::exact(Rc::new(Vec::new()), CLOSED)
    }

    /// The places it may stand at, each exact: lines up to the text's end, then closed.
    fn places(&self) -> impl Iterator<Item = At> + '_ {
        let open = (self.lo..=self.hi.min(self.lines.len())).filter(|_| self.lo != CLOSED);
        let open = open.map(|i| At { file: self.file.clone(), ..At::exact(self.lines.clone(), i) });
        open.chain((self.hi == CLOSED).then(At::closed))
    }
}

/// `\openin` streams by number: the texts each may read and where in them it may stand
/// (tex.web § 480).
type Streams = Rc<HashMap<i64, Rc<Vec<At>>>>;

/// The `\read` and `\write` stream numbers, from 0.
const STREAMS: i64 = 16;

/// A slot per stream, and one for any other number.
const STREAM_SLOTS: usize = STREAMS as usize + 1;

/// The slot of stream `n` in [`Machine::streams_read`].
fn stream_slot(n: i64) -> usize {
    usize::try_from(n).ok().filter(|&n| n < STREAM_SLOTS - 1).unwrap_or(STREAM_SLOTS - 1)
}

/// Names written and what they held then.
type Written = Vec<(Sym, Option<Binding>)>;

/// What the round before a site's last expansion wrote.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct RoundWrites {
    /// [`SiteRest::assigned`] of that expansion, 0 before one is noted.
    at: u64,
    /// How many rounds in a row changed only numbers.
    rounds: u32,
    /// The names written and what they held then.
    names: Written,
    /// [`Env::categories`] then, with the categories themselves once a round assigned some.
    categories: (u64, Option<Box<CatcodeTable>>),
}

/// The files this run opened with `\openout`, by name: the text written so far, or `None` once
/// unknown (a deferred `\write`, an unpinned stream). Ordered: states are compared as printed
/// ([`provisional::comparable_path`]), and a hash table prints by how it grew.
type Outputs = Rc<std::collections::BTreeMap<String, Option<String>>>;

/// Per file written, how often its text began anew, and how often a text was read back. Counts of one run:
/// where two of its states agree, the stretch between them only added to the file.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct OutputUses {
    opened: std::collections::BTreeMap<String, u64>,
    read: std::cell::RefCell<std::collections::BTreeMap<String, u64>>,
}

/// A deferred `\openout`, `\write` or `\closeout` (tex.web §§ 1341, 1350-1356),
/// run at the next shipout (§ 1374): the stream is read now, a write's text
/// expanded then (§ 1370). `Lost`: more alternatives than `limits.meaning_set`,
/// any open file may get any lines, the opens and closes held may happen.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum Whatsit {
    Open(Option<i64>, String),
    Write {
        stream: Option<i64>,
        text: Rc<[Token]>,
        span: Span,
    },
    Close(Option<i64>),
    Lost(Vec<Whatsit>),
    /// A node pdfTeX ends the run at, with its message.
    Fatal(String, Span),
    /// `\latelua`: any shipout from there on may run it, and several.
    Lua {
        code: LateLua,
        by: Sym,
        span: Span,
    },
}

/// What a [`Whatsit::Lua`] runs: a chunk, or the function a number names then.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum LateLua {
    Chunk(Rc<str>),
    Function(Option<i64>),
}

/// What runs a [`Whatsit::Lua`]: the Lua interpreter is a layer above, so the shipout names only what it needs of it.
pub(crate) trait LateRun {
    fn shipped(&self, m: &mut Machine, by: Sym, span: Span);
}

/// The whatsits waiting for the next shipout, one list per alternative the joined paths left
/// (none: nothing waits). A list is persistent: a `\write` appends without copying what saved
/// states share.
type Pending = Rc<Vec<rpds::Vector<Whatsit>>>;

/// `pending` as plain lists, as package caches store and hash them.
pub(crate) fn plain_pending(pending: &Pending) -> Vec<Vec<Whatsit>> {
    pending.iter().map(|alt| alt.iter().cloned().collect()).collect()
}

/// Plain lists as [`Pending`].
pub(crate) fn pending_of(lists: &[Vec<Whatsit>]) -> Pending {
    Rc::new(lists.iter().map(|alt| alt.iter().cloned().collect()).collect())
}

/// The stream a number satex could not pin down names. `i64::MIN` is past what `scan_int` can
/// give (tex.web § 445), so no source reaches it.
const ANY_STREAM: i64 = i64::MIN;

/// Where a stream known to be closed stands: past lines it does not have, which no open stream
/// is. Absence says the same, except after a widening, where it only means nothing is known
/// (tex.web § 1275).
const CLOSED: usize = usize::MAX;

/// Whether two paths know the same of the `\openin` streams (tex.web § 480). The tables are
/// shared, so the pointers usually settle it.
fn same_streams(a: &Streams, b: &Streams) -> bool {
    Rc::ptr_eq(a, b) || a == b
}

/// The join of two stream states (tex.web § 480): a stream keeps the texts either side may
/// read, each with the hull of where it stands (an interval of lines). Widened, a place that
/// moved may be anywhere to the text's end. Past `most` texts, or where one side does not know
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
    for s in 0..STREAMS {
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

/// One struct of per-load fields and its [`Delta`]: what a load changed in each, so a cache
/// stores the change and a replay applies it.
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

// Per-load state a package cache stores as part of a load's effect.
carried! {
    /// The switches the document's own files declare (`\newif` and the like): the ones
    /// `satex query controls` leaves undecided without a name.
    pub(crate) own_switches: HashSet<Sym>,
    /// Names `\csname` built where the document wrote only part of them.
    pub(crate) foreign_names: HashSet<(Sym, Span)>,
    /// The one-of tokens made ([`Machine::one_of`]): `passes_joined` then, and whether a path made
    /// one again. Its copies may then stand for different choices, and a split narrows none
    /// ([`Machine::split_one_of_groups`]).
    pub(crate) made: HashMap<Sym, (u32, bool)>,
    /// The name a one-of token was each time read from, with that name's last write then; `None`
    /// once one make had another source. A path that splits the token keeps the name at the
    /// texts it took ([`Machine::narrow_owner`]).
    pub(crate) owners: HashMap<Sym, Option<(Sym, u64)>>,
    /// How often passes of a loop or recursion were joined.
    pub(crate) passes_joined: u32,
    /// The files the `\read` streams are open on, by stream number.
    pub(crate) stream_paths: HashMap<i64, String>,
    /// The stream a `\read` last took a line from, its line, its length and the step: shown under
    /// the progress bar while it is read.
    pub(crate) stream_read: Option<(i64, usize, usize, u64)>,
    /// The serial of the last rest made ([`Machine::unknown_text`]).
    pub(crate) rest_serial: u32,
    /// The last control sequence a call took from a project file as an argument delimiter
    /// (tex.web § 392): read, never run, so not a `file_call` of its own.
    pub(crate) absorbed: Option<Span>,
}

/// The text each path last gave a definition site, by path id, with each text's key, and the
/// distinct texts last joined with their result. The text held before any path ran it stands
/// under [`BEFORE_PATHS`].
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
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

/// A hash of a text's tokens, so [`Machine::site_text`] compares in full only texts with alike
/// keys.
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

/// An arm [`Machine::page_arm`] assumed: where, the arm to try after it, at which step, after
/// how many real choices.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) struct PageArm {
    pub(crate) span: Span,
    pub(crate) next: Option<usize>,
    pub(crate) step: u64,
    pub(crate) choices: usize,
}

/// Numbers' own names by family (prefix and suffix around the digits), in the order first
/// defined: a definition looks only at the families its name may share, never at every
/// numbered name the run made.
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
    /// tex.web § 447 `cur_order`: the order of infinity of the last dimension read.
    #[serde(skip)]
    pub(crate) fil_order: u8,
    /// The calls a learned cut ended while they read their arguments ([`Machine::may_run_call`]).
    #[serde(skip)]
    pub(crate) cut_calls: Vec<Token>,
    /// The facts of the expansion sites met lately ([`Machine::site_fact`]).
    #[serde(skip)]
    pub(crate) sites_met: Vec<u32>,
    /// A box register's slots while `\setbox` writes them, each written once at the end.
    #[serde(skip)]
    pub(crate) box_stage: Option<Box<crate::engine::mode::BoxStage>>,
    /// The lines the last paragraph broke into, whole (height, depth, natural width, broken at a
    /// discretionary, the item it ends at), for its recorded vertical list ([`Machine::line_record`]).
    #[serde(skip)]
    pub(crate) lines: Vec<(
        crate::engine::value::Scaled,
        crate::engine::value::Scaled,
        Option<crate::engine::value::Scaled>,
        bool,
        usize,
    )>,
    /// `\mathsurround` as the inline formula now closed ends, and whether a penalty in it may make a break pay: read
    /// before its group is undone (tex.web § 1196).
    #[serde(skip)]
    pub(crate) formula_end: Option<(crate::engine::mode::Dim, bool)>,
    /// `\boxmaxdepth` as the box whose list set it ends: read before its group is undone (tex.web § 1086).
    #[serde(skip)]
    pub(crate) max_depth: Option<crate::engine::mode::Dim>,
    /// The `\Uskewed` now run is its list's second fraction ("Ambiguous").
    #[serde(skip)]
    pub(crate) ambiguous: bool,
    /// Each TFM font found this run, by name, with its path: a font is looked up per character
    /// set, and each lookup asks the file system.
    pub(crate) tfm: HashMap<String, Option<FoundFont>>,
    /// The file the last TFM lookup registered: a font's characters look it up again and again.
    pub(crate) tfm_file: Option<FileId>,
    /// The font name text the last lookup read, and its `tfm` entry: a font's characters read the
    /// same name value again and again.
    pub(crate) tfm_last: Option<(Rc<[crate::engine::tex::Token]>, Option<FoundFont>)>,
    /// The shaping of each native font set this run, by name and whether its glyphs' heights count, and of the faces one
    /// of which a `name:` font opens. A run's own: its log takes the files they were read from (`tex-text.map`).
    #[serde(skip)]
    pub(crate) shapings: HashMap<(String, bool), Option<Rc<crate::engine::native::Shaping>>>,
    #[serde(skip)]
    pub(crate) named_faces: HashMap<String, Vec<Rc<crate::engine::native::Shaping>>>,
    /// The last letterspaced metrics made: (file's, amount, spaced).
    pub(crate) tfm_spaced:
        Option<(Rc<crate::engine::tfm::Metrics>, crate::engine::value::Scaled, Rc<crate::engine::tfm::Metrics>)>,
    /// Whether the last `\the` was one of `\inputlineno` itself.
    pub(crate) line_print: bool,
    /// The scan depth of a `\write`'s text being expanded, and where in it such a `\the` printed
    /// the line, and how long ([`calls::WriteText::lines`]).
    #[serde(skip)]
    pub(crate) line_prints: Option<(usize, Vec<(u32, u32)>)>,
    /// Where the document wrote the text a shipout writes now ([`Machine::run_whatsit`]).
    #[serde(skip)]
    pub(crate) shipping: Option<Span>,
    /// A widened conditional's code may leave text past the value being scanned.
    pub(crate) scan_left: bool,
    /// A scan met what it cannot decide ([`Machine::scan_which`]).
    pub(crate) scan_doubt: bool,
    /// Undecided conditionals the outermost value scan in flight read past, both arms skipped.
    pub(crate) scan_skipped: u32,
    /// The call whose arguments are being read, and the typed rests each call site put back after
    /// taking a delimiter to end inside unknown text ([`Machine::unread_rest`]): the same site
    /// meeting its own rest again (a recursion that peels it) forks as one loop head per pair.
    pub(crate) arg_site: Option<Span>,
    /// Splits made now leave the input at different places on their arms, which no one path
    /// covers: a hot site does not refuse them ([`Machine::needed`]).
    pub(crate) fork_needed: bool,
    /// The name the one-of token being made is read from ([`Carried::owners`]).
    pub(crate) owning: Option<(Sym, u64)>,
    /// How many reads met the end of the text run on its own on top ([`Machine::within_boundary`]).
    pub(crate) ran_out: u32,
    /// The macro being called goes by a name of unknown spelling.
    pub(crate) family_call: bool,
    /// How many calls read past the end of a text run on its own ([`Machine::list_ended`]), and
    /// whether one of several texts is expanded now, which is unknown text then.
    pub(crate) lists_ended: u32,
    pub(crate) member: bool,
    /// The undelimited parameters of the macro being read that it puts back together
    /// ([`Machine::rejoined_params`]), and whether the one read now is such.
    pub(crate) rejoined: (u32, bool),
    /// The test just read a box of unknown kind: its arms rest on contents the run cannot see.
    pub(crate) blind_box: bool,
    /// The arm [`Machine::branch`] gave last was assumed (`page-one-arm`), no path parted.
    pub(crate) assumed_arm: bool,
    /// The last arm [`Machine::page_arm`] assumed, and the site whose next assumption takes
    /// another arm: the assumed one repeated a loop.
    pub(crate) page_assumed: Option<PageArm>,
    pub(crate) page_flip: Option<(Span, usize)>,
    /// How often each site assumed an arm with nothing read between: the input's progress then,
    /// and the count.
    pub(crate) page_rounds: HashMap<Span, (u64, usize)>,
    /// Where the file stood as a command asked how full the page is.
    pub(crate) page_asked: Option<Span>,
    /// [`Analysis::steps`] as a box or rule last reached the page.
    pub(crate) page_fed: u64,
    pub(crate) split_rests: HashMap<(Span, Tok), u16>,
    /// The marks of one-of arguments used more than once
    /// ([`Machine::mark_one_choice`]).
    pub(crate) one_choice: HashSet<(Span, Tok)>,
    /// Where a region's effect summary stands for the unknown text it left (a recursion cut: its
    /// widened fixpoint holds every deeper level's writes), so running that text adds nothing.
    /// Elsewhere unknown text runs under a reported assumption.
    pub(crate) summarized: HashSet<Span>,
    /// How often each call site was cut nested to its bound ([`Machine::depth_bound`]): on every path, never undone.
    pub(crate) deep_cuts: HashMap<(Span, Sym), u8>,
    /// Per loop identity, across drives: how often it was summarized and entered afresh (capped
    /// in explore.rs).
    pub(crate) loop_summaries: HashMap<LoopId, (u32, u32)>,
    /// Per loop point: how often a call met in a copy of its caller's text (an enclosing loop's
    /// next pass replays it) counted as another call ([`Machine::loop_head`]).
    pub(crate) loop_copies: HashMap<LoopId, u32>,
    /// Where the source stood as a drive's paths last became one, and the steps by then
    /// ([`Machine::paths_met`]).
    pub(crate) met: (u64, u64),
    /// The known numbers tests compared since then, by test ([`Machine::note_numbers`]).
    pub(crate) numbers: HashSet<(Span, i64, i64)>,
    /// The loops met since then, for telling those that get somewhere from those that go round.
    pub(crate) followed: HashMap<LoopId, explore::Followed>,
    /// The loops whose summary this path continues: never dropped as their re-entry.
    pub(crate) summary_of: Rc<Vec<LoopId>>,
    /// Per loop, what this path's last pass began with ([`Machine::pass_bound`]) and its lineage
    /// ([`PassOf`]).
    pub(crate) loop_bounds: LoopBounds,
    /// Loops cut with no path waiting since source was last read: the source progress, each head
    /// with the text left to read there, and how often one was met again
    /// ([`Machine::end_covered`]).
    pub(crate) recut: Option<Recut>,
    /// The gap met `limits.repeat_failures` times at one place: said at the next step.
    #[serde(with = "crate::fixed::leaked_first")]
    pub(crate) repeat_cut: Option<(&'static str, Span)>,
    /// `gaps_raised` and `approximations` when each open conditional's test was read, by its
    /// frame's level and its `\if…` ([`Machine::skip_unsure`]). Two live frames on one key
    /// (paths, a test nesting itself) that differ: [`UNSURE`].
    pub(crate) cond_gaps: LookupMap<(usize, Span), (u64, u64)>,
    /// Per definition fact run by a path besides the first, the text each
    /// path last gave it, by [`Machine::path_id`].
    pub(crate) site_texts: crate::fixed::LookupMap<usize, SiteRuns>,
    /// Per definition fact made again at its site, when it last was
    /// ([`crate::engine::env::LastUse::now`]): the fact does not show a remake with the same text.
    pub(crate) defs_made: crate::fixed::Chunked<u64>,
    /// The names built from unknown digits whose number's own name was defined
    /// ([`Machine::unknown_name_token`]), by family.
    pub(crate) numbered: Numbered,
    /// The typed numbers a read split into digit arms, with how many ([`Machine::digit_arms`]):
    /// paths apart on one join late.
    pub(crate) split_digits: HashMap<Sym, usize>,
    /// The typed digits `\the` gave per count register, last write and interval
    /// ([`Machine::register_digits`]).
    pub(crate) read_digits: HashMap<(Sym, u64, i64, i64), Sym>,
    /// Those typed digits back to their register and its last write then.
    pub(crate) digits_of_reg: HashMap<Sym, (Sym, u64)>,
    /// The typed digits a join of passes made: they name a number at the loop's head, no other.
    pub(crate) hull_digits: HashSet<Sym>,
    /// What the cut under way dropped from a text TeX only expands ([`Machine::may_run_dropped`]).
    #[serde(skip)]
    pub(crate) dropped_text: Vec<Token>,
    /// How often satex approximated so far: a limitation reported, a widening, unknown text made.
    /// Only monotone.
    pub approximations: u64,
    /// The number being scanned names a box register.
    pub(crate) box_number: bool,
    /// [`Scratch::approximations`] when the main loop took its command.
    pub(crate) approximations_at_command: u64,
    /// A file ended while a conditional's text was skipped (tex.web § 336).
    pub(crate) skip_ended: bool,
    /// TeX's `skip_line` (tex.web § 494) and the `\currentiftype` of the conditional skipped.
    pub(crate) skipping: Option<(u32, Option<i8>)>,
    /// Calls not written in their caller's text ([`Machine::observe_call`]): the caller's
    /// definition, the name called and where it stands. The entry holds the definition, so its
    /// address names no other.
    #[serde(skip)]
    pub(crate) unwritten: Vec<Option<(Rc<crate::engine::tex::MacroDef>, Sym, Span)>>,
}

/// The interned names sorted by their text and by their reversed text: a family of names
/// (`prefix…suffix`) is found without a sweep over all. Names are only appended, so it catches
/// up with the new ones, and lets go of those another run numbered after the last common one.
#[derive(Default)]
pub(crate) struct NameIndex {
    /// The names it holds.
    covered: Names,
    forward: std::collections::BTreeSet<(Rc<str>, u32)>,
    backward: std::collections::BTreeSet<(Box<[u8]>, u32)>,
}

/// Character ranges of set text, as a box register holds them.
pub(crate) type CharRanges = Vec<(u32, u32)>;

fn empty_shape_memo() -> std::cell::RefCell<Vec<ShapeSlot>> {
    std::cell::RefCell::new(vec![None; SHAPE_MEMO])
}

/// The interpreter: reads [`Token`]s from the input stack, expands macros, executes
/// primitives, changes [`Env`] and [`CatcodeTable`], and records what it saw into [`Analysis`].
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Machine<'a> {
    /// The settings in force: the run's, or as a `%\satex@configure` changed them
    /// ([`Machine::settings_scopes`]).
    #[serde(with = "checkpoint::disk::own_cfg")]
    pub cfg: std::borrow::Cow<'a, Config>,
    /// The run's settings, before any `%\satex@configure`.
    #[serde(skip, default = "checkpoint::disk::placeholder")]
    pub(crate) base_cfg: &'a Config,
    /// The settings and limits each group a `%\satex@configure` changed restores at its end, with
    /// that group's depth.
    pub(crate) settings_scopes: Vec<(usize, std::borrow::Cow<'a, Config>, crate::project::config::Limits)>,
    /// What a load changes that its cache carries.
    pub(crate) carried: Carried,
    /// What every cacheable load forgets at its end.
    pub scratch: Scratch,
    /// The precision limits in force: `cfg.limits` until [`Machine::degrade`]
    /// lowers them.
    pub(crate) limits: crate::project::config::Limits,
    /// Where and why the precision limits were first lowered, reported at the end.
    #[serde(with = "crate::fixed::leaked_first")]
    degraded_at: Option<(&'static str, Span)>,
    /// How often the precision limits were halved (`precision-degraded`):
    /// 0 for full precision.
    pub(crate) pressure: u8,
    /// The last language's patterns [`crate::engine::hyph`] parsed, by their text.
    #[serde(skip)]
    pub(crate) hyph_cache: Option<(Rc<str>, Rc<crate::engine::hyph::Patterns>)>,
    /// The one-of tokens a walk into their texts is inside of ([`Machine::one_of_nested`]).
    pub(crate) one_of_open: explore::Open,
    /// The interned names sorted forwards and backwards ([`Machine::bound_shaped`]).
    #[serde(skip)]
    pub(crate) name_index: Rc<std::cell::RefCell<NameIndex>>,
    /// The paragraphs' recorded item lists, for the line breaker.
    pub(crate) kp: crate::engine::linebreak::Arena,
    pub out: Analysis,
    pub env: Env,
    pub catcodes: Kept<CatcodeTable>,
    /// LuaTeX's catcode tables and what the Lua chunks read.
    pub lua: crate::plugins::lua::Lua,
    /// `\endlinechar`, which expl3 changes.
    pub(crate) end_line: EndLineChar,
    input: Input,
    pub prefixes: Prefixes,
    /// tex.web § 1269 (`after_token`): the one token `\afterassignment` holds until the next
    /// assignment is complete. A second `\afterassignment` before then overwrites it.
    pub after_assignment: Option<Token>,
    /// tex.web § 389 (`long_state`): whether the macro whose arguments are being read was
    /// declared `\long`, and so may have `\par` in them. Outside a call nothing is restricted.
    long_argument: bool,
    /// Set when the argument scan ran away (tex.web § 396), which abandons the call.
    runaway: Runaway,
    /// Set when an argument scan was abandoned: the call did not get its argument, so a loop
    /// around it is not converging.
    scan_abandoned: bool,
    /// Where an unknown-text token stood for one character, and which.
    unknown_chars: HashMap<Span, char>,
    pub cds: Kept<Rc<Vec<ControlDep>>>,
    /// The undecided conditional arm that parted this path from the others still apart from it:
    /// text it sets is that arm's.
    pub(crate) parted_by: Option<ControlDep>,
    /// The conditionals being read, innermost last (tex.web § 489).
    pub conds: Kept<Rc<Vec<CondFrame>>>,
    /// For each conditional whose test is still being read, the levels below it: its level's
    /// `if_limit` is `if_code` (tex.web § 489).
    pub testing: Vec<usize>,
    /// The `\currentiftype` of each conditional whose test is being read.
    pub testing_kind: Vec<Option<i8>>,
    /// Environments declared verbatim during the run, beside those the configuration names
    /// (`\newtcblisting` makes one).
    pub verbatim_environments: crate::fixed::HashSet<String>,
    /// The innermost sectioning unit seen so far: the last `\section`-family occurrence, as the
    /// run goes in document order.
    section: Option<Rc<str>>,
    /// `\openin` streams: the lines each one still has to give.
    streams: Streams,
    /// How often the streams were read or written: a package recording that never moved it
    /// leaves its cache's stream key open.
    pub(super) streams_used: std::cell::Cell<u64>,
    /// [`Machine::streams_used`] at each stream's last read, the last slot for a read of any:
    /// what a stretch of the run left alone ([`Machine::rejoin`]).
    pub(super) streams_read: [std::cell::Cell<u64>; STREAM_SLOTS],
    /// How often the calls below the innermost enclosing one were looked at: a package
    /// recording that never did leaves its cache's key on them open.
    pub(super) outer_calls_used: std::cell::Cell<u64>,
    /// How often a call site's repeats from before a package load were read on: a package
    /// recording that never did leaves its cache's key on them open.
    pub(super) recent_sites_used: std::cell::Cell<u64>,
    /// How often the `\write18` access was asked for ([`Machine::shell_escape`]): a package
    /// recording that never did leaves its cache's key on it open.
    pub(super) shell_escape_used: std::cell::Cell<u64>,
    /// How often all files written, the writes held or the conditionals open were looked at: a
    /// package recording that never did leaves its cache's keys on them open.
    pub(super) state_used: StateUsed,
    /// How often a stream was set, and the count at each stream's last setting.
    stream_writes: u64,
    streams_written: Rc<HashMap<i64, u64>>,
    /// What this run has written to its `\openout` files.
    pub(crate) outputs: Outputs,
    /// How often each was opened anew and its text read ([`Machine::written_on`]).
    output_uses: OutputUses,
    pub(crate) pending: Pending,
    /// The main file's text where a document made for it loads it (`load.alone`), and the
    /// calls that load is made within: none of them is the file's own while it is read.
    alone: Option<(Rc<str>, Calls)>,
    /// Names whose modeled meaning stands whatever a file defines: interfaces satex implements
    /// itself because their definition is in a dialect it would have to typeset to follow.
    pinned: crate::fixed::HashSet<Sym>,
    /// The macro whose replacement text is currently being read.
    within: Kept<Calls>,
    /// Environments open on this path, outermost first (`document` excluded: `document_depth`
    /// has it). `explain` reads it to tell a definition made inside `enumerate` from one outside.
    pub(crate) env_stack: Rc<Vec<Sym>>,
    pub(crate) quantity: Kept<crate::analysis::observe::Quantities>,
    /// Whether a non-character was digested since the last one, so the next breaks the word
    /// (tex.web § 1034).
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
    /// Ranges of boxes set into a register, disjoint and ascending: an enclosing box carries them
    /// only if the register is used in it.
    pub(crate) aside: Vec<(u32, u32)>,
    /// A `^` or `_` waiting for its script: whether a superscript.
    pub(crate) script_pending: Option<bool>,
    /// The command (`^`, `_`, `\mathaccent`, …) whose math operand comes next
    /// (tex.web § 1151 `scan_math`), at its place.
    pub(crate) math_operand: Option<Span>,
    /// The group depths of the `{…}` scripts open, innermost last.
    pub(crate) script_groups: Kept<Vec<usize>>,
    /// What a shorthand definition's name meant before § 1224 made it
    /// `\relax` for the number scan, for [`Machine::define`].
    pub(crate) redefines_hint: Option<(Sym, (bool, bool))>,
    /// See [`crate::analysis::facts::Spot::apart`].
    pub(crate) text_apart: bool,
    /// How often the text was broken: as a word, as a number with its unit, by a box
    /// ([`crate::analysis::observe::breaks_since`]).
    pub(crate) text_breaks: [u64; 3],
    /// What was drawn since the last character: the next box placed with characters stands
    /// on it ([`crate::analysis::facts::Text::backgrounds`]).
    pub(crate) text_fill: Option<crate::analysis::observe::Fill>,
    /// The matrix `\pdfsetmatrix` set: the next box placed with characters stands under it
    /// ([`crate::analysis::facts::Text::poses`]).
    pub(crate) text_pose: Option<[i32; 4]>,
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
    /// The choices of the run the command repeats, each with the arm to take now ([`Machine::branch`]).
    script: Vec<Choice>,
    /// The choices the running command met.
    choices: Vec<Choice>,
    /// Runs of the running command so far.
    runs: usize,
    /// Commands run under [`Machine::drive`], which can run them again.
    replayable: bool,
    /// What one run of [`Machine::drive`] is.
    pub(crate) unit: Unit,
    /// The innermost drive runs one path: a scan steps on through its tokens until one makes a
    /// choice.
    pub(crate) lone: bool,
    /// Expanding scans in flight, innermost last.
    pub(crate) scans: Scans,
    /// What the running command found its path to be.
    fate: Fate,
    /// What the running command changed of the counters in [`Undo`].
    undo: Vec<Undo>,
    /// Where in `undo` the innermost running command began ([`Machine::explore`]), or
    /// [`NO_UNDO`] while no running command can be run again.
    undo_mark: usize,
    /// Up to where `undo` holds no save of a site's first fields alone ([`Machine::keep_site_rests`]).
    undo_kept: usize,
    /// Paths waiting in the innermost drive, for progress reports.
    waiting: usize,
    /// The expansion that carries a loop whose body met a state it was in
    /// before: cut at its next call.
    loop_cut: Option<(Sym, bool)>,
    /// When the call sites' loop checks run ([`Machine::watch_loops`]).
    loop_watch: LoopWatch,
    /// The bodies the fast path expanded last with nothing read ([`Machine::expand_concrete`]).
    fast_loop: fast::LoopRing,
    /// The fast tier's own list stack, buffers and lists to reuse ([`fast`]).
    pub(crate) fast: fast::Lists,
    /// Dev mode: the waiting paths it was taken at, and why they stay apart.
    apart: Option<(usize, Rc<str>)>,
    /// A path ended while others went on: what the run does from then on
    /// happens only in some runs.
    parted: bool,
    /// The abstract number a scan just read from a register of unknown value (a
    /// [`crate::engine::value::Value::Num`]): a test compares it by interval and narrows it on
    /// each arm, and an assignment stores it.
    pub(crate) abs: Option<crate::engine::value::Num>,
    /// [`Machine::abs`]'s exact members, while a join left it few (the set lift):
    /// `\advance`/`\multiply`/`\divide`, `\ifnum`/`\ifodd` and `\numexpr` apply the operation
    /// member by member before falling back to the interval. Set and cleared with `abs`.
    pub(crate) abs_exact: Option<crate::engine::value::Exacts>,
    /// Whether the constant the last digit scan read is odd, when its
    /// value is unknown but its last digit is not (`?14` is even).
    pub(crate) abs_odd: Option<bool>,
    /// Whether the run said the dependency graph is full.
    graph_full_noted: bool,
    /// [`Machine::abs`] as the few intervals it is the hull of, when an expression left a set of
    /// them (`\numexpr` past its range is 0, not every number down to 0). Only the number scan
    /// that read it may leave it: [`Machine::scan_int`] clears it first.
    pub(crate) abs_parts: Option<Vec<crate::engine::value::Num>>,
    /// The register that interval was read from, what quantity it is, and
    /// what was added to it (`\numexpr x-10`).
    pub(crate) abs_from: Option<crate::engine::exec::From>,
    /// What that interval is exactly, a linear form over atoms, valid while the interval is the one given.
    pub(crate) abs_lin: Option<(crate::engine::value::Num, crate::engine::value::Lin)>,
    /// The last number scan read exactly one integer quantity, known as an expression over
    /// the leaves of the load being recorded ([`crate::engine::env::Scanned`]). Its
    /// consumer keeps the expression or leaves the exact read the scan logged.
    pub(crate) amb: Option<crate::engine::env::Scanned>,
    /// What the number scan under way prepared for the slot its first token names
    /// ([`crate::engine::env::Env::scanning`]), for the read of that slot to complete.
    pub(crate) amb_base: Option<(Sym, crate::engine::env::Scanned)>,
    pub(crate) abs_whole: bool,
    /// How the constant [`Machine::abs`] was read from is spelled: digits, then typed digits, so
    /// `\number` prints both, not a fresh number of their hull. Tagged with the
    /// [`Machine::scan_int`] that owns it.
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
    /// What an undecided test of two typed numbers teaches their difference ([`Machine::decide_numbers`]).
    pub(crate) relating: Option<crate::engine::exec::Narrowing>,
    /// Where each diagnostic was first raised, by code, place and message hash: a repeat is
    /// counted, not stored again.
    #[serde(with = "crate::fixed::leaked_keys")]
    pub(crate) diag_seen: crate::fixed::LookupMap<(&'static str, Span, u64), usize>,
    /// The row of every raise, in order: a run's raises are a range of it. Raises before
    /// [`Machine::diag_raised_base`] that no range reaches are dropped
    /// ([`Machine::trim_raised`]), so the log is bounded by what runs in flight raised.
    diag_raised: Vec<usize>,
    /// How many raises were dropped from the front of `diag_raised`.
    diag_raised_base: usize,
    /// Where each run in flight began in `diag_raised`, innermost last.
    raise_marks: Vec<usize>,
    /// Per row, where it was last put in `diag_raised`: a row raised again in the innermost run
    /// in flight is not logged again ([`Machine::log_raise`]).
    row_logged_at: Vec<usize>,
    /// The row the last raise counted into.
    last_raised: usize,
    /// Per row, its raises on paths not refuted ([`Machine::retract`]).
    diag_live: Vec<u32>,
    pub halted: bool,
    /// A missing package or class was just reported: its prompt skips it.
    pub(crate) missing_prompt: bool,
    /// The kernel being built asked for a file that was not found: it is not kept.
    kernel_lacks: bool,
    /// The deepest group a punctuation character's letter status may have changed in: only ends
    /// of groups that deep may restore one ([`Machine::letters`]).
    letters_depth: Option<usize>,
    /// `\@currenvir`'s name and its last text as a string: read at every group end.
    #[allow(clippy::type_complexity)]
    pub(crate) currenvir: (Option<Sym>, Option<(Rc<MacroDef>, Rc<str>)>),
    /// Replaces `Config::max_steps` while the format is being read.
    budget: Option<u64>,
    /// Where the run last read further into the source than before, and the step of the last
    /// undecided choice: only a loop that made one since it last read input can be stalled.
    /// Code that decides everything runs as TeX runs it, however long.
    region: Region,
    guard: LineGuard,
    /// Rust-level scans in flight: the live input depth each began at, whether a cut since
    /// dropped the text it began in, and the token read last as it began ([`Machine::read_at`]).
    scan_starts: Kept<Vec<(usize, bool, Span)>>,
    /// A cut dropped the text a scan in flight began in: every reader but the main loop finds
    /// the input ended until it reads the file again.
    scan_cut: bool,
    /// A choice inside the text scan at this index of [`Machine::scans`] was refused: every
    /// reader finds the input ended until that scan's step ends ([`Machine::end_text_scan`]).
    pub(crate) scan_stop: Option<usize>,
    /// What the conditional being widened skipped, to do what its arms
    /// may do ([`Machine::may_run`]).
    pub(crate) skip_log: Option<Vec<Token>>,
    /// Lines the kernel and package caches stood for instead of reading.
    pub(crate) cached_lines: u64,
    /// The step count at which the progress bar is drawn next. Per machine, so a run samples its
    /// lines at the same steps whatever ran before.
    pub(crate) progress_next: u64,
    /// The furthest line the progress bar saw read in each file, and by `\read` in each data
    /// file. Display only: the result does not depend on how often the bar is drawn.
    pub(crate) lines_seen: HashMap<FileId, u32>,
    pub(crate) stream_lines: HashMap<String, u64>,
    /// While the format builds: its file's input frame.
    format_progress: Option<usize>,
    /// While the kernel builds: its graph is dropped and its calls are read off the captured
    /// format once it ends ([`crate::analysis::graph::Calls`]), so none is recorded on the way.
    /// What only a document's run reads is not read meanwhile ([`Machine::kernel_keys`]).
    pub(crate) building_kernel: bool,
    /// Per name asked to be left undecided: how many definitions were read, and the switches it names.
    pub(crate) opened_names: std::cell::RefCell<HashMap<String, (usize, Vec<String>)>>,
    /// What the run records of calls and reads is dropped: the kernel's build, and the sandbox a
    /// written line runs in, of which only the names it defines are asked.
    pub(crate) unrecorded: bool,
    /// Tokens the input stack holds, so deep nesting of large replacement texts cannot grow
    /// without bound.
    held_tokens: usize,
    /// tex.web § 309 `align_state`: the explicit `{` read less the `}`, whatever reads them
    /// (§§ 347, 357) and less what goes back (§ 325). A cell's `&` or `\cr` read where it is as
    /// at the cell's start ends the cell there (§ 342): [`Machine::template_end_read`].
    pub(crate) align_state: i64,
    /// Tokens given back last that are read again without a step ([`Machine::unread_uncounted`]).
    pub(crate) uncounted: Vec<Token>,
    /// Operations the fast tier gave back after it recorded them, in the order the full machine
    /// runs them next: their records are made already ([`Machine::note_cs`]).
    pub(crate) noted: Vec<(Sym, Span)>,
    /// Such a token was read since the driver last charged ([`Machine::charge`]).
    pub(crate) reread: bool,
    /// The `align_state` the cell being read began with, while its `v`
    /// part is still to come: where a read may end the cell.
    pub(crate) cell_base: Option<i64>,
    /// tex.web § 358: the token the last read took from behind a `\noexpand` marker
    /// (`frozen_dont_expand`), which the gullet treats as `\relax` with `no_expand_flag`,
    /// however it is defined.
    pub(crate) noexpanded: Option<Token>,
    /// Where the token read last stands: what a scan beginning now was
    /// opened by ([`Machine::scan_begin`]).
    pub(crate) read_at: Span,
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
    #[serde(skip)]
    pub(crate) font_watch: FontWatch,
    /// The marker `\noexpand` puts in front of the token it guards.
    pub(crate) dont_expand: Sym,
    /// `\par`: every token of an argument that is not `\long` is compared with it.
    pub(crate) par: Sym,
    /// `\endtemplate`, the token a cell's `v` part ends in (tex.web § 780):
    /// it stands in front of the `&` or `\cr` given back behind that part.
    pub(crate) end_template: Sym,
    /// A token standing for text satex cannot know, such as what `\pdfuniformdeviate` expands to:
    /// its meaning is unknown, so a value scanned from it and text built with it are too.
    pub(crate) unknown: Sym,
    /// Where an undelimited parameter read unknown text: the scan's place in the input is unknown
    /// from there on, so the next delimited scan starts fuzzy ([`Machine::read_delimited`]).
    scan_fuzzy: Option<Span>,
    /// The last delimited scan ended at its delimiter, read from the input.
    delimiter_met: bool,
    /// A scan of this call's arguments took the arm where unknown text
    /// holds no delimiter: a runaway after it refutes that arm.
    arm_assumed: bool,
    /// Recorded runs per call ([`calls`]).
    call_runs: crate::fixed::HotMap<calls::CallKey, Rc<calls::CallRuns>>,
    /// Kept effects of calls, by code and arguments ([`calls`]).
    memos: calls::Memos,
    memo_codes: LookupMap<u64, calls::MemoCode>,
    /// Keys of calls met once ([`calls`]).
    memo_seen: crate::fixed::LookupSet<u64>,
    /// The kept effects of the build run before ([`calls::MemoCarry`]).
    memo_carry: Option<Rc<calls::MemoCarry>>,
    /// Lookups, hits, merges and the like of kept effects ([`calls::MemoStat`]).
    pub(crate) memo_stats: [u64; calls::MEMO_STATS.len()],
    /// Occurrences recorded calls made or said again, with their details ([`calls`]).
    memo_said: Vec<calls::Again>,
    /// What recorded calls did to the list being built ([`calls::ListOp`]).
    memo_ops: Vec<calls::ListOp>,
    /// Sites recorded calls met, a site met again right away counted in its run: a replay
    /// needs and counts them again ([`calls::Use`]).
    memo_uses: Vec<(calls::Use, u32)>,
    /// Where the latest recording began in `memo_uses` (counted with `memo_uses_base`):
    /// a run before it is not that recording's to grow.
    memo_uses_open: usize,
    /// How many uses were dropped from the front of `memo_uses`: the ones
    /// before every open recording began ([`Machine::set_memo_floor`]).
    memo_uses_base: usize,
    /// Parts of `memo_uses` a kept run took once each, by start: their end and those uses,
    /// so a recording around it counts the part, not its entries ([`Machine::uses_since`]).
    #[allow(clippy::type_complexity)]
    memo_use_parts: std::collections::BTreeMap<usize, (usize, Rc<[(calls::Use, u32)]>)>,
    /// Per hash of a use, where it was last logged: a use met again past the latest
    /// recording's start adds to that entry ([`Machine::note_use`]).
    #[serde(skip, default = "calls::recent_uses")]
    memo_use_recent: Box<[usize; calls::RECENT]>,
    /// The entries `memo_uses` would hold if only a use met right after itself added to its
    /// entry, and the use met last: what `limits.call_memo_uses` bounds.
    memo_uses_count: (usize, Option<calls::Use>),
    /// Changes outside the slots no kept effect replays: boxes' text,
    /// outputs, streams, reads of the clock, the generator, the input line.
    pub(crate) side_effects: u64,
    /// Unknown values given a name of their own so far ([`Machine::digits_in`], a rest of unknown
    /// text): a kept effect that named one stands for that value alone.
    pub(crate) mints: u64,
    /// Lines written to output files (not the terminal or log): a call that
    /// wrote one is no summary of its name writes.
    pub(crate) file_writes: u64,
    /// Calls being recorded, innermost last.
    call_recs: Kept<Rc<Vec<Rc<calls::CallRec>>>>,
    /// Undecided choices this path made: a call's own are those since its record.
    learn_forks: u64,
    guard_seen: GuardSeen,
    /// This path ran `\end` (tex.web § 1054), not off the end of its input.
    pub(crate) job_ended: bool,
    /// Where a scan library code opened on this path ran on to the end of the main file: the end
    /// there is the analysis', not the document's. Per path: a refuted path takes it along.
    pub(crate) ran_off: Option<Span>,
    /// Which path runs: each run of a command past its first is a new one.
    pub(crate) path_id: u64,
    /// The last path id handed out.
    pub(crate) path_ids: u64,
    /// The step count the budget was last checked at. A distance, not a multiple: a read can step
    /// onto a multiple the charge then passes.
    checked_at: u64,
    /// Map entries walked and not yet charged to a line: path work between steps,
    /// `limits.walk_per_step` of them one step ([`Machine::charge`]).
    walked: u64,
    /// The cacheable package or class being loaded: its end forgets what a
    /// replay of it would not bring ([`Machine::end_cacheable_load`]).
    cacheable_load: Option<FileId>,
    /// The package and class files being read, innermost last, each with what its load read and
    /// wrote so far ([`Machine::watch_load`]).
    watched: Vec<(FileId, crate::engine::env::Touched)>,
    /// A nested load served whole inside a recording, and the recorded load its end hands
    /// back to ([`Machine::open_package`]).
    pub(super) served_inside: Option<(FileId, FileId)>,
    /// The outermost cacheable load and the lock other processes building
    /// its cache wait on, until its file closes ([`crate::caches::format::build_lock`]).
    #[serde(skip)]
    building: Option<(FileId, Rc<crate::caches::format::BuildLock>)>,
    /// A paragraph just ended and no space followed yet: a `\penalty` of 10000 now keeps it with
    /// what comes next ([`crate::analysis::facts::Text::kept`]).
    pub(crate) par_kept: bool,
    /// The spaces outside package code whose glue no material followed yet on its list, the outer lists' first
    /// ([`Machine::spaces_wait`]).
    pub(crate) open_spaces: Vec<Span>,
    /// The open space an `\unskip` took last: glue appended next is it put back,
    /// as LaTeX's `\sw@slant` does around an italic correction.
    pub(crate) taken_space: Option<Span>,
    /// Digits satex does not know, such as `\the\count0` of an unknown count: unknown text to a
    /// scan, but category 12 character tokens to `\ifx`, `\if`, `\ifcat`, `\let` and
    /// `\futurelet` (their meaning is [`UNKNOWN_CHAR`](crate::engine::tex::UNKNOWN_CHAR)).
    pub(crate) unknown_digits: Sym,
    /// Unknown digits that may be none: what is left of unknown digits
    /// once one of them was taken as a token.
    pub(crate) unknown_more: Sym,
    /// The slot that holds what unknown text may be ([`Machine::may_stand_for`]).
    pub(crate) cut_texts: Sym,
    /// The names of typed unknown text ([`Machine::unknown_text`]), one per class and lower bound,
    /// once made: widening at a loop head names them without the interner.
    typed_syms: Option<Rc<[Sym]>>,
    /// The interned names of expl3 constants (`\c_zero_fp`) and how many
    /// names were looked at for them ([`Machine::kind_shape`]).
    kind_constants: (u32, Vec<Sym>),
    /// Typed names an env call made, interned by [`Machine::mint`].
    pub(crate) minted: std::cell::RefCell<crate::engine::env::Minted>,
    /// The `edef_depth` of the expansion that makes a definition's replacement text: what `\the`
    /// and `\unexpanded` give it is stored as it stands (tex.web § 478), so a `#` in it is no
    /// parameter.
    def_body_depth: Option<usize>,
    /// Fact index by source site, package and environments ([`nest_id`]), so re-analyzing a file does
    /// not duplicate what it observed. Packages running one kernel site (`\DeclareOption*`'s
    /// `\edef\default@ds`) each keep their own fact, and so does each nest of environments running one
    /// (`\list`'s `\def\@itemlabel{#1}`): `explain` finds a fact for each, with the text it has there.
    definition_sites: crate::fixed::HotMap<DefSite, usize>,
    /// The one-of tokens of joined definition facts, with their texts: bound only
    /// when the run ends ([`Machine::conclude`]), so no path meets them.
    site_one_ofs: crate::fixed::SharedMap<Sym, Rc<[Rc<MacroDef>]>>,
    /// Persistent, so a checkpoint or a fork shares it instead of copying it.
    expansion_sites: Sites,
    /// What each site's last round wrote ([`Machine::rewrites_last_round`]).
    site_writes: crate::fixed::LookupMap<(Span, Sym), RoundWrites>,
    /// Hashes of input lists' pending heads, by list and position: a deep input below a call is
    /// hashed once, not at every call.
    #[serde(skip, default = "empty_shape_memo")]
    shape_memo: std::cell::RefCell<Vec<ShapeSlot>>,
    /// A put-back list read out, kept to hold the next put-back.
    #[serde(skip)]
    spare_tokens: Vec<Token>,
    /// Unused start states, one per drive nesting level, newest last: the next command's at that
    /// level is written over it ([`Machine::save_start`]).
    #[serde(skip)]
    spare_start: Spare<Box<PathState>>,
    /// Each evaluated conditional's fact, by its `\if…`.
    cond_sites: crate::fixed::LookupMap<Span, usize>,
    /// Tokens taken from a file so far: the progress through the source that tells a loop from a
    /// helper called again further down.
    source_progress: u64,
    /// Output routines fired so far: a loop met again across one is page
    /// construction's.
    pub(crate) pages: u64,
    /// The assignment count when the document's own text was last read: a list entered before it
    /// called that text, and reads on past a cut.
    doc_mark: u64,
    /// Of those, lines read by `\read`: a path's place in the source
    /// leaves them out, as it does the stream position ([`Streams`]).
    lines_read: u64,
    /// The call being described right now: a control sequence taken straight from a file, where
    /// it stood, and the arguments read since from that same file. Arguments a macro's body
    /// reads from itself don't count, so `\section*[short]{title}` comes out of `\@ifstar` and
    /// friends without naming them.
    call_shape: Option<Rc<(Sym, Span, String, usize)>>,
    /// How deep the run is inside an `\edef` body: a conditional there makes text, not
    /// definitions, so it resolves to one arm instead of being analyzed arm by arm past the body.
    pub edef_depth: usize,
    /// The name an `\edef` body being scanned defines, and the depth the
    /// body is scanned at: its own text met there is copied through.
    pub(crate) copy_target: Option<(Sym, usize)>,
    /// Texts copied through into the bodies being scanned.
    pub(crate) copies: Vec<CopyEvent>,
    /// Parts of the `\edef` bodies being scanned that stand for a value the recorded load
    /// only passes on ([`crate::engine::env::Hole`]): kept by the definition or read exactly.
    pub(crate) holes: Vec<crate::engine::env::Hole>,
    /// While a macro's arguments or a `\def` body are read: ambient characters are only moved
    /// along, unless one may meet a delimiter of a category in this mask
    /// ([`Machine::ambient_read`]).
    pub(crate) moving: Option<u32>,
    /// How many value scans (⟨number⟩, ⟨dimen⟩, ⟨glue⟩) are running, and whether one met a
    /// condition it could not decide: its arms are operands, so one is read and the value is
    /// unknown, rather than the others running as commands.
    pub scanning: usize,
    pub scan_undecided: bool,
    /// Gaps already reported, so one unmodeled name is named once.
    #[serde(with = "crate::fixed::leaked_set")]
    pub(crate) gaps: HashSet<(&'static str, Sym)>,
    /// Whether the current expansion is building a PDF string, where even a robust command is
    /// expanded: why hyperref needs `\texorpdfstring` (hyperref manual, "Special characters").
    pdf_string: bool,
    /// The file the token just read came from, or `None` when it came from a
    /// macro body.
    pub(crate) last_file: Option<FileId>,
    /// Tokens the document's run has read: what `--steps` counts, the
    /// first token being step 0.
    read: u64,
    /// Files that code which may have run (a widened conditional's arms) could have ended with
    /// `\endinput`: what they hold after is not certain.
    may_have_ended: HashSet<FileId>,
    /// Where the file tokens given back and not yet read again stood.
    recent_file_spans: Kept<Vec<Span>>,
    /// The last control sequence taken straight from a file, and where it
    /// stood: the call everything its expansion does is part of.
    pub file_call: Option<(Sym, Span)>,
    /// `\XC@definec@lor` calls by color name ([`crate::analysis::observe::ColorSpecs`]).
    pub(crate) color_specs: crate::analysis::observe::ColorSpecs,
    /// The last control sequence run whose token stands in a project file, a macro body of the
    /// project's included: where its own text put what the call `file_call` does.
    project_site: Option<Span>,
    /// The control sequence run last at [`Machine::project_site`]'s kind of
    /// spot: the call the project's own text made, as it wrote it.
    project_call: Option<(Sym, Span)>,
    /// The last character the main loop took straight from a project file: text the
    /// document itself sets, where an error it raises (`Missing \begin{document}`) stands.
    pub(crate) typed_at: Option<Span>,
    /// The innermost command of the file call's own text: the last control
    /// sequence run that stands after the call in its file.
    text_site: Option<(Sym, Span)>,
    /// How many calls were running as it was read ([`Machine::text_command`]).
    text_depth: usize,
    /// The name `\csname` built last, at the text its name came from: no
    /// command the document wrote there.
    pub(crate) built_name: Option<(Sym, Span)>,
    /// The file call each open file was pushed under, and the occurrences made before: when the
    /// file ends, the call that read it is the file call again.
    file_calls: Kept<Vec<FileCall>>,
    /// The lines `\write`s handed files and the names body calls read,
    /// related once the run ends (`observe::relate`).
    pub written_lines: Vec<crate::analysis::observe::WrittenLine>,
    pub name_reads: crate::analysis::observe::NameReads,
    /// A copy of the kernel state at `\begin{document}` that written lines
    /// run in. `Some(None)` once none could be made.
    #[serde(skip)]
    pub line_sandbox: Option<Option<Box<Machine<'a>>>>,
    /// In that copy: the names the running line defined.
    pub line_defined: Option<Vec<Sym>>,
    /// The call whose argument parts [`crate::analysis::observe::defined_name`] last
    /// computed, and those parts.
    pub call_parts: Option<(Span, Span, std::rc::Rc<[crate::analysis::observe::Part]>)>,
    /// Where [`Machine::read_group_body`] collects a body, kept between calls so a long body is
    /// not regrown each time.
    body: Vec<Token>,
    /// Argument lists a call gave back once its body held them: the next arguments are read
    /// into them, not into new ones ([`Machine::argument_of`]).
    #[serde(skip)]
    spare_args: Spare<Vec<Token>>,
    /// Names document calls defined from their arguments: the name, the key,
    /// the calling command and the call.
    pub key_names: Vec<crate::analysis::observe::KeyName>,
    /// The file each open `\openout` stream writes.
    pub stream_files: HashMap<i64, String>,
    /// What each `\expandafter` being carried out holds back, innermost last, with the token it
    /// expands meanwhile (tex.web § 368).
    pub held: Vec<(Token, Option<Token>)>,
    /// Set while the main loop, not a reader, expands the token in hand: only
    /// a conditional met there can run its arms as paths of their own.
    pub command_level: bool,
    /// The cacheable load whose file is being read, and the state it began in.
    #[serde(skip)]
    package_capture: Option<Box<package_cache::Recorder>>,
    /// Loads whose recording waits for a nested load to end.
    #[serde(skip)]
    suspended: Vec<package_cache::Suspended>,
    /// Copies of the run from where a recorded load asked for a nested one it cut off.
    #[serde(skip)]
    rehearsals: package_cache::Rehearsals<'a>,
    /// In such a copy, the load it records over the request; set once that recording ends.
    #[serde(skip)]
    rehearsal: Option<(FileId, bool)>,
    /// Set while a read pops the frame it ran out of: it has counted the token it returns from the
    /// frame below.
    popping_in_read: bool,
    /// Set while the main loop reads the token it will act on: a package
    /// file that ends there ends at rest.
    reading_command: bool,
    /// Set while the main loop expands the macro it read: only such a call keeps or replays its
    /// effect ([`calls`]), not one an `\\expandafter` or a scan expands.
    head_call: bool,
    /// The trace reached `limits.trace` and its truncation was reported.
    trace_full: bool,
    /// The steps the trace kept or `--steps` left out: the next step's `index`. `None` where not known.
    traced: Option<u32>,
    /// The token the last `get_r_token` read: the name a definition makes.
    pub(crate) name_token: Option<Token>,
    /// What [`Machine::definition_site`] saw of a definition: the
    /// place it gave it and the defining command's, which keys its fact.
    pub(crate) def_command: Option<(Span, Span)>,
    /// [`Machine::project_file`] per file: 0 not asked, 1 no, 2 yes.
    own_files: Vec<u8>,
    /// The name [`Machine::certain_head`] saw next in a file, for the read that follows at once.
    #[serde(skip)]
    looked: std::cell::Cell<Option<crate::engine::tex::Looked>>,
    /// Per file, its name as a cache digest writes it and whether it is the project's:
    /// fixed for a run, asked at every segment a replay checks.
    hash_files: std::cell::RefCell<(Vec<Rc<str>>, Vec<bool>)>,
    /// `out.files` by path ([`Machine::file_index`]): a font's metrics are
    /// looked up per space.
    file_ids: HashMap<PathBuf, usize>,
    /// Each file's mark when the run first opened it: a kernel cache whose files
    /// changed while the run read them holds the old text's meanings under the new text's hashes.
    read_marks: HashMap<String, crate::caches::distribution::Mark>,
    /// The step the last typed digits were made at, and how many then: their
    /// names, so a name never depends on how many names the run interned.
    pub(crate) digits_made: DigitsMade,
    /// The line of the user's files the run last read a token from, how many times that line
    /// changed, and TeX's steps then: a time an edit on another line leaves as it was
    /// ([`Machine::digits_in`]).
    pub(crate) line_seq: LineSeq,
    /// How many gaps (`Severity::Unsupported`) the run has raised, and the shallowest
    /// `edef_depth` one was raised at since an expansion gave up over it. An expansion that hit
    /// a gap cannot stand behind the text it assembled, which is only what satex got past the
    /// gap, so unknown text goes back in its place.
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
    /// The conditional the running path closed last, by its `\if…` and the stack depth below it:
    /// paths that closed the same one and stand at one place join there whatever else tells
    /// them apart.
    pub(crate) fi_mark: Option<(Span, usize, bool)>,
    /// The mode split the running path is an arm of: arms at one place in one mode join, whatever
    /// conditionals one of them closed since.
    pub(crate) mode_split: Option<(Span, usize)>,
    /// A certain TeX error the running command raised: under
    /// `analysis.assume_compiles` its path is no run of the document.
    pub(crate) dropping: Option<String>,
    /// `dropping` is an error reached only past an approximation, which
    /// may not be TeX's ([`Machine::certain_error`]).
    pub(crate) dropping_possible: bool,
    /// `dropping` is a possible engine error whose recovery breaks the code's brackets
    /// ([`BREAKING`]): its path is contained, not run on.
    pub(crate) dropping_breaks: bool,
    /// `dropping` came out of a nested drive: the enclosing run drops its path where another is
    /// surely a run, but contains nothing for it.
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
    /// The running path took an arm of a box test whose box it cannot see into: a library fault
    /// on it is no run (`analysis.assume_compiles`).
    pub(crate) blind: bool,
    /// The running path took an arm of a choice among joined texts: an engine error in library code there may stand
    /// on texts no run has together ([`Machine::library_error`]).
    pub(crate) on_joined: bool,
    /// The running path took an arm of a choice since the paths parted: what it does happens in
    /// some runs only ([`Machine::on_paths`]). A rerun of a command starts without it, so what
    /// the command does before its first choice is judged alike in every rerun.
    pub(crate) arm: bool,
    /// What the path reads or holds open from here on need not be TeX's, so no later error on it is certain: it read
    /// a file a shell program may have written, or an argument end no path took left a group or conditional behind.
    pub(crate) read_outside: bool,
    /// The path a nested drive runs on took an arm over unknown text before the drive began
    /// ([`Machine::took_unknown_arm`]).
    pub(crate) enclosing_unknown_arm: bool,
    /// Set by a cut ([`crate::analysis::machine::explore`]): the input depth of the file under the
    /// token lists the cut left after its `\unknown`. They were arguments the dropped code may
    /// have taken, so what TeX does with them is unknown until the file is read again.
    pub(crate) cut_taint: Option<usize>,
    gap_depth: Option<usize>,
    #[serde(skip, default = "std::time::Instant::now")]
    started: std::time::Instant,
    /// The date-time the run compiles at (`clock:` in `satex.yaml`), or `None` if unknown.
    #[serde(with = "crate::fixed::datetime")]
    pub(crate) clock: Option<time::OffsetDateTime>,
    /// Where the clock was first read: said once as an assumption at the run's end
    /// ([`Machine::say_clock`]).
    clock_read_at: Option<Span>,
    stubs: Option<Rc<HashMap<Sym, crate::project::config::Stub>>>,
    stub_said: HashSet<Sym>,
    /// The modes the run may be in, and those of the list the current paragraph belongs to
    /// (tex.web § 211).
    pub(crate) mode: crate::engine::mode::Modes,
    /// The vertical command a `\par` was last put in front of (tex.web § 1094) and how often in a
    /// row, while horizontal mode lasts.
    pub(crate) par_inserted: Option<(Span, u32)>,
    pub(crate) list: crate::engine::mode::Modes,
    /// Whether anything may have been put on a list: until then e-TeX's
    /// `\lastnodetype` of the empty main vertical list is -1.
    pub(crate) material: crate::engine::mode::Looked<u16>,
    /// Whether a box or a rule may have reached the main vertical list, so the page builder has
    /// frozen the page dimensions (tex.web §§ 987, 1000). Until then `\pagegoal` reads
    /// `\maxdimen` and the other seven page dimensions read zero.
    pub(crate) page_touched: bool,
    /// Whether material reached the page since the page builder last looked.
    pub(crate) page_grew: bool,
    /// The natural size of the current list, where known.
    pub(crate) natural: crate::engine::mode::Looked<Option<crate::engine::mode::Natural>>,
    /// The last item put on the main vertical list, where known: what `\lastskip` and `\lastkern`
    /// read there, whether the page builder has taken it or not (tex.web §§ 424, 996:
    /// `last_glue` and `last_kern` are the last item it moved, and an output routine leaves the
    /// items from the break on, the last one among them, after its own).
    pub(crate) main_tail: crate::engine::mode::Looked<crate::engine::mode::Last>,
    /// The depth the page would be packed with (tex.web § 669 `vpack`): the last box's where only
    /// penalties and the like follow it, zero after glue or a kern.
    pub(crate) main_depth: crate::engine::mode::Looked<crate::engine::mode::Dim>,
    /// The names a definition of a name built from unknown text may have made: one that seems
    /// undefined and matches may be defined.
    pub wild: Wild,
    /// How deeply `step` is nested on the Rust stack.
    step_depth: u32,
    /// How deeply argument reads are nested in one another ([`Machine::read_undelimited`]).
    read_depth: u32,
    /// How many quantities are being read inside one another ([`Machine::internal_quantity`]).
    pub(crate) quantity_depth: u32,
    /// Where on the stack the run began ([`Machine::run`]). Outside one it is 0: no backstop.
    stack_base: usize,
    pub(crate) scanner: Scanner,
    /// What a `\scantokens` pseudo file is expanded as, to tell its end ([`Machine::bump_expanding`]).
    pub(crate) pseudo_file: Sym,
    /// `\output`, whose inserted list is the output routine's text.
    pub(crate) output_sym: Sym,
    /// Whether the call whose arguments are being read stands in library code (its token is not
    /// the document's own).
    call_in_library: bool,
    /// Set while the output routine ends ([`Machine::end_output`]): its own list goes then, not
    /// one read to its end.
    ending_output: bool,
    /// Set in a sandbox run by [`crate::analysis::probe`]: what it watches for.
    #[serde(skip)]
    pub(crate) probe: Option<Box<crate::analysis::probe::Watch>>,
    /// Tokens a trial call may read where its question has fewer than `limits.probe_steps` for it.
    pub(crate) probe_cap: u64,
    /// Set in a sandbox run of `satex/commandText`: each character and box it sets.
    #[serde(skip)]
    pub(crate) command_text: Option<Box<crate::plugins::typeset::commands::Recorder>>,
    /// Where this run keeps its checkpoints, if anywhere ([`Checkpoints`]).
    #[serde(skip)]
    checkpoints: checkpoint::Taker<'a>,
}

/// A join point (`analysis.join_paths_at`): a command, or the end of an output routine
/// (tex.web § 1026), which the command that fired it may reach again (a `\clearpage` loop).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum JoinAt {
    Command,
    Output,
}

/// A path field a command's start snapshot skips while unchanged: it holds the save it was
/// last copied into, and every write through it clears that ([`Machine::save_into`]). A copy
/// holds none.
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

    /// Whether a start state last saved as `was` needs this value copied: not when nothing wrote
    /// it since that save. It is saved as `now` after.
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

/// The expanding scans in flight, innermost last. Like a [`Kept`] field, but per scan: a start
/// snapshot copies only the scans from the lowest one written since its last save, since an
/// enclosing scan stands still while the one inside runs. A copy holds no save.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(crate) struct Scans {
    list: Vec<Accum>,
    /// The save the list was last copied into, and the lowest scan written since.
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
    /// The scans from `i` on may change.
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

    /// The whole list replaced: no save holds it.
    pub(crate) fn set(&mut self, list: Vec<Accum>) {
        self.list = list;
        *self.saved.get_mut() = (0, 0);
    }

    /// Into `mine`, last saved as `was`: the scans written since, or all where `mine` holds
    /// another save. Saved as `now` after.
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

    /// Bug: 7 % of a thesis's lint compared the same paths, 196 000 times.
    #[test]
    fn a_file_s_place_is_asked_once() {
        let dir = std::env::temp_dir().join(format!("satex-place-{}", std::process::id()));
        let inside = dir.join("project/part");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::write(inside.join("inner.tex"), "\\relax\n").unwrap();
        std::fs::write(dir.join("out.tex"), "\\relax\n").unwrap();
        let mut cfg = Config::default();
        cfg.load.format = false;
        // INITEX: no character is a brace yet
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
        assert!(is(&run, "inner.tex") && !is(&run, "out.tex"));
        // the answer is of one main file: read as another document's, the same files lie elsewhere
        run.main_file = run.files.iter().position(|f| f.path.ends_with("inner.tex")).unwrap() as FileId;
        assert!(!is(&run, "out.tex") && !is(&run, "main.tex") && is(&run, "inner.tex"));
        let _ = std::fs::remove_dir_all(&dir);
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

    /// A start snapshot copies only the scans written since its last save, so every write must
    /// lower that mark: a scan popped and pushed anew, the top one grown, or the list replaced
    /// must all reach the next save. Pins a stale enclosing scan in a saved start, which a
    /// rerun would read as the scan's text.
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
        // Another start, or a list set whole, holds no save: all is copied.
        let mut other = vec![acc("stale"), acc("old"), acc("x")];
        live.save_into(&mut other, (9, 6));
        assert_eq!(texts(&other), ["abz", "q"]);
        live.set(vec![acc("new")]);
        live.save_into(&mut mine, (5, 7));
        assert_eq!(texts(&mine), ["new"]);
    }
}

/// Which save a [`PathState`] holds: a copy holds none.
#[derive(Debug, Default)]
struct SaveId(u64);

impl Clone for SaveId {
    fn clone(&self) -> SaveId {
        SaveId(0)
    }
}

/// A number no save had before.
fn next_save() -> u64 {
    static SAVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// [`Machine::save_path`] and [`Machine::save_into`] from one field list: `copy` fields are
/// copied, `share` ones kept where the saved state already points at the live value, `own`
/// ones copied into the saved buffers. `stack` ones, shared lists a command pushes and pops,
/// are copied into the saved state's own list, so the live one stays unshared and is changed
/// in place. `own`, `pool`, `stack` and `table` fields are [`Kept`]: one unchanged since it
/// was saved into this very state is not copied again. A `table` is refreshed as a `share` one.
macro_rules! path_fields {
    ($($kind:ident $field:ident: $($live:ident).+;)*) => {
        pub(super) fn save_path(&self) -> PathState {
            // Work the line pays for ([`Machine::charge`]): copying an input that grows by a level per
            // step took time quadratic in the steps.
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

/// Where a definition is made: its command, the name, the package and the environments ([`nest_id`]).
type DefSite = (Span, Sym, Option<Sym>, u32);

/// The environments `nest` as one number, 0 outside all: part of a definition's site
/// ([`Machine::definition_sites`]).
pub(crate) fn nest_id(nest: &[Sym]) -> u32 {
    use std::hash::BuildHasher;
    match nest {
        [] => 0,
        _ => crate::fixed::Hasher::default().hash_one(nest) as u32,
    }
}

thread_local! {
    /// Scans a start state let go, for the next save that needs one ([`own_scans`]).
    static SPARE_SCANS: std::cell::RefCell<Vec<Accum>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The saved scans brought up to `live` in the buffers they have, whose scans below `from`
/// are the same already. A scan opened per command (`\csname`) is saved into one an earlier
/// save let go, not copied anew. The spares keep no tokens, and never outnumber the saves
/// once held.
fn own_scans(mine: &mut Vec<Accum>, live: &[Accum], from: usize) {
    // Mostly as many scans as at the last save: the spare pool is not needed.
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

/// A saved value brought up to the live one. What it still shares costs no reference count:
/// touching the counts of cold boxes is most of a copy.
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
    /// A saved value at the live count was taken from the live one and nothing looked since:
    /// every write counts, and a restore goes above both counts.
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

/// Start states or token lists kept for reuse. A copy of the machine keeps none.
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

/// What one run of a command found its path to be. The worst found counts, until the next run.
/// [`Machine::halted`] is the path's (it reads no more), [`Analysis::exhausted`] the whole run's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
enum Fate {
    #[default]
    Open,
    /// No run of the document takes this arm. The later ones are still run ([`Machine::refute`]).
    Refuted,
    /// The arm does not exist, nor does any later one ([`Machine::no_arm`]).
    Absent,
    /// The path ended as a run of its own ([`Machine::end_path`]).
    Ended,
}

impl Fate {
    /// The path is no run of the document: what it raised was never said.
    fn refuted(self) -> bool {
        matches!(self, Fate::Refuted | Fate::Absent)
    }
}

/// Everything besides the bindings that a path through an undecided conditional changes, so
/// each arm starts where the test was. What the run records (facts, graph, hooks, loaded
/// files) is shared: analysis reports the union of the paths.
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
    parted_by: Option<ControlDep>,
    conds: Rc<Vec<CondFrame>>,
    within: Calls,
    env_stack: Rc<Vec<Sym>>,
    packages: Rc<Vec<(Sym, Vec<String>)>>,
    align_state: i64,
    cell_base: Option<i64>,
    section: Option<Rc<str>>,
    call_shape: Option<Rc<(Sym, Span, String, usize)>>,
    /// The loops whose summary this path continues: never dropped as their re-entry.
    pub(crate) summary_of: Rc<Vec<LoopId>>,
    /// Per loop, what this path's last pass began with ([`Machine::pass_bound`]) and its lineage
    /// ([`PassOf`]).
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
    /// An error a nested drive's path raised: the enclosing command's run drops or contains it
    /// ([`Machine::explore`]).
    dropping: (Option<String>, bool, bool, bool),
    cut_taint: Option<usize>,
    call_recs: Rc<Vec<Rc<calls::CallRec>>>,
    /// Undecided choices this path made: a call's own are those since its record.
    learn_forks: u64,
    guard_seen: GuardSeen,
    job_ended: bool,
    ran_off: Option<Span>,
    path_id: u64,
    /// The path's own scans in flight ([`Machine::scan_begin`]): a cut on one path ends no other
    /// path's scan.
    scan_starts: Vec<(usize, bool, Span)>,
    /// The script and the math operand this path awaits, and its open script groups:
    /// another path at the same `_` awaits nothing yet.
    script_pending: Option<bool>,
    math_operand: Option<Span>,
    script_groups: Vec<usize>,
    #[serde(skip)]
    saved: SaveId,
}

impl PathState {
    /// The braces open in the alignment cell being read (tex.web § 324): where they are none, an
    /// `&` ends it. Outside a cell the count is no state. Wrapping: the base is `i64::MIN` while
    /// a `u` part is read (§ 791), and equal bases give equal counts.
    fn cell_braces(&self) -> Option<i64> {
        self.cell_base.map(|base| self.align_state.wrapping_sub(base))
    }
}

/// [`Machine::line_seq`]: the line a name is made on, and steps since it began.
pub(crate) type LineSeq = ((FileId, u32), u64, u64);

/// [`Machine::digits_made`].
pub(crate) type DigitsMade = (u64, u32);

/// [`Scratch::recut`]: source progress, each cut head with its text left, times met again.
pub(crate) type Recut = (u64, std::collections::VecDeque<(Span, Vec<Place>)>, u32);

/// Where a path stands in the input, for telling when two paths meet: a file or a token list
/// by what is left to read in it (paths may read different texts of a file a run wrote). Two
/// expansions of one macro are separate lists but the same continuation.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum Place {
    /// With whether it ends at this line and how XeTeX reads it.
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
            // The same file with the same text still to read: paths reading different texts of a file a
            // run wrote stay apart, a resumed run whose edit lies before the position does not.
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

/// [`Site`]s by call site.
type Sites = crate::fixed::HotMap<(Span, Sym), Site>;

/// Loop detection on demand. A lone path on known values runs as TeX does: a loop check there
/// only ends a loop TeX never leaves, so it waits until the source has stood still for
/// `limits.loop_watch_after` steps ([`Machine::watch_loops`]).
#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct LoopWatch {
    /// [`Machine::source_progress`] as last seen, and the step it was first seen at.
    progress: u64,
    quiet_from: u64,
    /// The step the checks last began to watch: a site's rest from before then missed rounds.
    since: u64,
    /// The depth of open files from which a file already open below was opened again, or 0:
    /// reading it again is a round of a loop, no progress.
    reread: usize,
    /// Whether the last call went unwatched.
    off: bool,
}

/// What one call site has done so far.
/// The fields every expansion reads and writes come first, in one cache line: a primitive's
/// expansion touches no other.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[repr(C)]
#[cfg_attr(test, derive(PartialEq, Debug))]
struct Site {
    /// Its expansion fact. With `saved` beside it a site and its key fill one cache line.
    fact: u32,
    /// Where in [`Machine::undo`] the site was last saved ([`Site::save`]).
    saved: u32,
    /// Expansions since the last one that read something new from a file.
    repeats: u32,
    unread: u32,
    progress: u64,
    /// The source position of the last expansion here, and how many happened since it moved.
    /// Unlike `repeats` an assignment does not reset this, so a recursion that only assigns
    /// cannot hide from it.
    source: u64,
    /// [`Env::assignments`] when the recursion through this site began:
    /// a cut widens only what was written after it.
    recent: u64,
    /// The fields only a macro call reads and writes, shared until written: a site
    /// met by primitives alone keeps none of its own.
    rest: Rest,
}

// A site with its key fills one cache line of the sites' table.
const _: () = assert!(std::mem::size_of::<((Span, Sym), Site)>() == 64);

/// The fields of a [`Site`] past its head.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(test, derive(PartialEq, Debug))]
struct SiteRest {
    /// How many tokens the last expansion here was handed. A recursion that does not make this
    /// smaller has no measure running out.
    size: usize,
    /// The characters those tokens are written with, and how many expansions in a row, with nothing new read, were each
    /// handed more of them than the last: a walk that makes up its next name (`\x'`, `\x''`, ...).
    written: usize,
    longer: u32,
    /// The arguments and input the last expansion here had, hashed, with the input levels it
    /// stood on and its conditional and group depth.
    shape: u64,
    levels: usize,
    nest: (usize, usize),
    /// The innermost group open at the last expansion here. A round nested deeper in groups runs
    /// inside it; a sibling path's call does not.
    group: u64,
    /// How many scans the last expansion here was nested in: one met by a scan the last one began
    /// (`\def\a{\number\a}`) is a level deeper in TeX's own recursion (tex.web § 366 `expand`),
    /// never the state that one was in.
    scans: u32,
    /// Expansions in a row that had that shape, each nested deeper: in conditionals or groups,
    /// or on the input stack, with that input still below.
    deeper: u32,
    /// Of those, the rounds in a row that stacked with no binding changed: each reads what the
    /// last did in the same state, so TeX repeats them until its stacks overflow (tex.web § 94).
    stacked: u32,
    /// [`Env::effective`] at the last expansion here, and how many in a row met the same shape,
    /// nesting and bindings.
    effective: u64,
    cycled: u32,
    /// The shape as [`Machine::vague_hash`] sees it, where the shape held unknown text, and how
    /// many expansions in a row met it while only fresh rests differed: a loop over unknown text.
    vague: u64,
    vagued: u32,
    /// [`Env::effective`] less its slot writes and [`Env::assignments`]
    /// at the last expansion here.
    other: u64,
    assigned: u64,
    /// The input under the last expansion here once its arguments were read
    /// ([`Machine::input_mark`]): a round that finds it read on belongs to a new recursion.
    under: (u32, u64),
    /// [`Analysis::steps`] at the last expansion here.
    stepped: u64,
    /// The paragraph's TeX errors at the last expansion here, and how many
    /// rounds in a row raised one.
    #[serde(default)]
    erred: (u32, u32),
}

/// A [`SiteRest`], where `None` stands for [`SiteRest::FRESH`]: no allocation until written.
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
    /// The site as a first expansion finds it.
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

    /// Saves the site for a rerun of the running command, unless it holds a save already: going
    /// back to where a command began ends at each site's first save since, so a later one is
    /// never the last word. A loop inside one command keeps one entry per site, not one per
    /// round. Not `whole`: only the first fields change, which is all an expansion that is no
    /// macro call does, so the rest is neither read nor copied. Whoever writes the rest without
    /// the log calls [`Machine::keep_site_rests`] first.
    fn save(&mut self, key: (Span, Sym), undo: &mut Vec<Undo>, mark: usize, whole: bool) {
        if mark == NO_UNDO {
            return;
        }
        let (at, whole) = (self.saved as usize, whole || undo_all());
        // Asked first: a save from before the command is not looked up.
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

    /// Index of its fact in [`crate::analysis::facts::Facts::expansions`].
    fn fact(&self) -> usize {
        self.fact as usize
    }

    fn head(&self) -> SiteHead {
        let Site { fact, repeats, unread, progress, source, recent, saved, .. } = *self;
        SiteHead { fact, repeats, unread, progress, source, recent, saved }
    }

    /// The site with `head` for its first fields.
    fn with_head(&self, head: SiteHead) -> Site {
        let SiteHead { fact, repeats, unread, progress, source, recent, saved } = head;
        Site { fact, repeats, unread, progress, source, recent, saved, rest: self.rest.clone() }
    }
}

/// The first fields of a [`Site`], as [`Site::save`] saves them alone.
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

// Tests switch the check in [`Site::save`] off to compare against saving the whole site every time.
#[cfg(test)]
thread_local! { static UNDO_ALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

fn undo_all() -> bool {
    #[cfg(test)]
    return UNDO_ALL.get();
    #[cfg(not(test))]
    false
}

/// [`Machine::undo_mark`] under certain commands alone: no rerun reads a save, so none is made.
const NO_UNDO: usize = usize::MAX;

/// A counter that decides when the run gives up, as the running command found it: running the
/// command again starts from it ([`Machine::branch`]).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
enum Undo {
    Site((Span, Sym), Site),
    Head((Span, Sym), SiteHead),
    Count(usize, u32),
}

/// The choices made at a site while one source line is read ([`Machine::hot_site`]).
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
struct SiteForks {
    /// All of them: `limits.meaning_set` of them part paths by a name's texts, later ones keep the name whole.
    all: u32,
    /// Those since its loop last came nearer to an end ([`Machine::paths_met`]), out of `limits.site_forks`.
    fresh: u32,
}

/// The most categories the reader splits a path on, one per path; past them the character
/// stands for unknown text.
const SPLIT_CATS: u32 = 4;

/// Gaps the repeated-failure cut leaves alone: the ones it would raise itself, the ones that
/// already end the run, unknown text that ran, and a summary's own assumption that a loop
/// closed its levels. A path always gets past those, and a loop around them is bounded by its
/// summary, so cutting there only drops the callers' code that follows.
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
type HeldCharges = (LookupMap<GuardKey, (u64, u8)>, LookupMap<(GuardKey, Span), SiteForks>);

/// The termination guard: the steps spent while the run reads each source line, and how often
/// that line overran `limits.line_steps`.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct LineGuard {
    /// The line after which the document's body has begun, and the column on it.
    body: Option<(GuardKey, u32)>,
    /// The step the last check charged up to.
    step: u64,
    lines: LookupMap<GuardKey, (u64, u8)>,
    /// How often a line overran its budget: each time halves what later lines may take, as the state a cut
    /// leaves can make every line after it as heavy.
    cuts: u32,
    /// The undecided choices made at each site while the run read each source line, over all
    /// paths ([`Machine::hot_site`]).
    forks: LookupMap<(GuardKey, Span), SiteForks>,
    /// `lines` and `forks` before the cacheable load under way: a replay charges none of its
    /// lines, so a read forgets them too ([`Machine::end_cacheable_load`]).
    held: HeldCharges,
    /// The most one line took, for `-vvvv`.
    peak: u64,
    /// Steps per source line over the run, never reset, for `-vv`.
    tally: LookupMap<(FileId, u32), u64>,
    /// Undecided choices per site over the run, never reset, for `-vv`.
    choices: LookupMap<(FileId, u32), u64>,
    /// The number scan last charged a choice ([`Accum::born`]) and the choices met in it since it
    /// began ([`Machine::scan_spent`]).
    scan: (u64, u32),
}

/// The line a step is charged to: the source line, and the line `\read` last took (stream,
/// line), so a loop over a data file gets a budget per data line; a finite file still gives
/// finitely many keys.
type GuardKey = (FileId, u32, i64, usize);

/// A path's view of the guard: the line it stands on, the overruns of it it has taken (a path
/// parked before a cut takes it when it runs), and whether its cut is still unwinding to the
/// main loop.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct GuardSeen {
    line: GuardKey,
    level: u8,
    cut: bool,
    /// The cut is a line-budget overrun: it gives up the document's whole command.
    budget: bool,
    /// The cut ends a scan: the input frames from this one on are its text. Whether a number: its code may take
    /// arguments from behind that.
    scan: Option<(usize, bool)>,
    /// The cut ends this running call with its learned effect.
    call_cut: Option<usize>,
}

/// The stretch since the run last read source further than before: where a guard cut reads on,
/// and the categories it puts back.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Region {
    progress: u64,
    span: Span,
    /// Characters whose category changed since the last source token, with
    /// the category they had then.
    catcodes: Vec<(char, Catcode, crate::engine::tex::Cats)>,
    /// The group depth at the last source token.
    depth: usize,
}

/// Gaps the repeated-failure cut takes although they are satex's own imprecision, not a fault
/// of the document (`argument-ends-in-unknown`: a scan gave up where unknown text may have
/// opened the group). A path meeting it over and over is as stuck as one meeting a real error.
const CUT_IMPRECISE: [&str; 1] = ["argument-ends-in-unknown"];

/// An open file, the file call it was pushed under, and the occurrences made before it.
type FileCall = (FileId, Option<(Sym, Span)>, usize);

/// The engine's own errors, each with the recovery tex.web defines: the run goes on exactly as
/// TeX does and never widens for them. Each is raised as the error TeX prints (`raised-error`)
/// and counts toward [`MAX_ERRORS`] (tex.web § 82). A `\csname` hitting an unexpandable token
/// is one (tex.web § 372: `\endcsname` is inserted), so the assembled text matches the engine's.
/// A scan that gave up, a file ending inside a group or a widened loop is not: satex does not
/// know what the engine would have read, so unknown text goes back instead.
pub const TEX_ERRORS: [(&str, Option<&str>); 21] = [
    ("missing-endcsname", Some("Missing \\endcsname inserted")),
    ("missing-sharp", Some("Missing # inserted in alignment preamble")),
    ("extra-sharp", Some("Only one # is allowed per tab")),
    ("extra-alignment-tab", Some("Extra alignment tab has been changed to \\cr")),
    ("misplaced-tab", Some("Misplaced alignment tab character &")),
    ("extra-endcsname", Some("Extra \\endcsname")),
    // tex.web § 510: the message names the token
    ("extra-else", None),
    ("extra-fi", Some("Extra \\fi")),
    ("too-many-braces", Some("Too many }'s")),
    ("script-outside-math", Some("Missing $ inserted")),
    // tex.web § 1197
    ("display-half-closed", Some("Display math should end with $$")),
    // tex.web § 1177: the message names the kind of script
    ("double-script", None),
    // tex.web § 1159
    ("misplaced-limits", Some("Limit controls must follow a math operator")),
    ("illegal-unit", None),
    ("missing-number", Some("Missing number, treated as zero")),
    // Named after the macro in the message itself.
    ("extra-right-brace", None),
    ("runaway-argument", None),
    // tex.web § 1045 `report_illegal_case`: the message names the mode
    ("macro-parameter-character", None),
    // tex.web § 479: the message names the macro
    ("illegal-parameter-number", None),
    // tex.web § 1215
    ("missing-cs", None),
    // tex.web § 1371
    ("unbalanced-write", None),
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

/// Errors and stops of the engine that satex reports as warnings, not through [`TEX_ERRORS`].
const ENGINE_WARNINGS: [&str; 10] = [
    "bad-direction",
    "mismatched-group",
    "open-at-end",
    "file-ended",
    "wrong-mode",
    "arithmetic-overflow",
    "number-too-big",
    "dimension-too-large",
    "endless-loop",
    "terminal-read-fatal",
];

/// What TeX says when it would read from the terminal in a nonstop mode (tex.web § 484).
pub const TERMINAL_READ: &str = "*** (cannot \\read from terminal in nonstop modes)";

/// Errors of the engine that keep TeX's recovery but carry satex's wording: raised like
/// [`TEX_ERRORS`] where the path is TeX's, a note otherwise. The arithmetic ones (tex.web
/// §§ 445, 448, 1236, 1240 and e-TeX's expressions) leave the limit, or the register as it was.
const ENGINE_ERRORS: [&str; 21] = [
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
    // tex.web § 408
    "incompatible-glue",
    "mismatched-group",
    "missing-box",
    "missing-left-brace",
    // tex.web § 1161
    "missing-delimiter",
    // tex.web § 94 `overflow`, of a recursion that never returns
    "capacity-exceeded",
    "illegal-in-mode",
    "invalid-code",
    // tex.web §§ 433-437: "Bad register code", "Bad number", "Bad mathchar"
    "bad-register-code",
    // etex.ch: "Missing ) inserted for expression"
    "missing-paren",
    // tex.web § 561
    "font-not-loadable",
    "misnumbered-parameter",
    // tex.web § 428 and e-TeX's `\unless`: "You can't use `...' after \the"
    "misused-command",
    // tex.web §§ 826, 976: "Infinite glue shrinkage found in ..."
    "infinite-shrinkage",
];

/// The key of [`Machine::outputs`] for every file a shell program may have written unnamed.
const ANY_OUTPUT: &str = "\u{2}any";

/// The key of [`Machine::outputs`] for a run whose directory Lua may have changed: a file outside the installation is not
/// the one TeX finds by its name.
const MOVED: &str = "\u{2}moved";

/// Before the name of a file that only some paths wrote: a key of [`Machine::outputs`] beside those surely written.
const MAY_OUTPUT: &str = "\u{2}may:";

/// tex.web § 82: after this many errors in one paragraph TeX gives up
/// ("That makes 100 errors; please try again").
const MAX_ERRORS: u32 = 100;

/// What TeX says at its hundredth error.
// not prose: TeX's own words
const HUNDREDTH: &str = "That makes 100 errors; please try again";

pub const WIDEN_ON: [&str; 6] = [
    "argument-ends-in-unknown",
    "unbalanced-conditional",
    "unbalanced-file",
    "unbalanced-group",
    "unterminated-conditional",
    "repeated-failure",
];

/// The token that opens a group of this kind, to report where an unclosed one began.
fn opened_by(kind: GroupKind) -> &'static str {
    match kind {
        GroupKind::Simple => "{",
        GroupKind::SemiSimple => "\\begingroup",
        GroupKind::Math { .. } => "$",
        GroupKind::MathLeft => "\\left",
    }
}

/// A path's base name.
fn base_name(path: &str) -> &str {
    Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path)
}

/// A path's base name under its directory, for a base name another file of the run shares.
fn qualified_name(path: &str) -> String {
    let base = base_name(path);
    match Path::new(path).parent().and_then(Path::file_name).and_then(|n| n.to_str()) {
        Some(dir) if !dir.is_empty() => format!("{dir}/{base}"),
        _ => base.to_string(),
    }
}

/// How TeX names a group kind in its complaints (tex.web § 1069).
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

/// Replace `#n` in a replacement text by the matched arguments. Returns `None` when the result
/// would exceed `limit`, which keeps nested argument-duplicating macros from exhausting memory.
pub fn substitute(m: &MacroDef, args: &[Vec<Token>], limit: usize) -> Option<Rc<[Token]>> {
    let parts = substitute_parts(m, args, limit)?;
    match &parts[..] {
        [(text, _)] => Some(text.clone()),
        _ => Some(parts.iter().flat_map(|(text, _)| text.iter().copied()).collect()),
    }
}

/// An expansion's lists in reading order, each with the tokens it newly holds: one list
/// mostly, kept inline.
pub type Parts = smallvec::SmallVec<[(Rc<[Token]>, usize); 1]>;

/// Arguments at least this long are shared by the replacement text, not copied.
const SHARED_ARGUMENT: usize = 4096;

/// [`substitute`] as lists read one after another, each with the tokens it newly holds. An
/// argument of [`SHARED_ARGUMENT`] tokens or more is one shared list wherever it stands: each
/// use costs O(1) and it is held once. `limit` bounds what is held, not the copies it stands for.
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
    // No argument shared: one list, its length known up front, built in place.
    if args.iter().all(|a| a.len() < SHARED_ARGUMENT) {
        let len: usize = m.replacement_text.iter().map(|t| text(t, args).len()).sum();
        if len > limit {
            return None;
        }
        // Written once, in place: a filled list first wrote every token twice.
        let mut list = Rc::<[Token]>::new_uninit_slice(len);
        let mut rest = &mut Rc::get_mut(&mut list).expect("new")[..];
        for t in m.replacement_text.iter() {
            let part = text(t, args);
            let (now, after) = std::mem::take(&mut rest).split_at_mut(part.len());
            now.write_copy_of_slice(part);
            rest = after;
        }
        assert!(rest.is_empty(), "len counts every token");
        // SAFETY: the parts are `text` of each token, whose lengths sum to `len`, each written to
        // its own slots in turn; `rest` is empty, so every slot is written.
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
    // A copied run holds its own length.
    for (text, n) in &mut parts {
        if !shared.iter().flatten().any(|s| Rc::ptr_eq(s, text)) {
            *n = text.len();
        }
    }
    Some(parts)
}

/// Collapse the white space a token list detokenizes to, so a document property reads on one line.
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

/// One ⟨number⟩ or ⟨dimen⟩: optional signs, digits, and for a dimension the unit. An internal
/// quantity stands in for the whole of it, as `\kern\p@` does.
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

/// A PDF string as `\pdfstringdef` writes it (PDF reference, "String Objects"): `\ddd` octal
/// and `\n`-style escapes, UTF-16BE after the byte-order mark `\376\377`, else PDFDocEncoding
/// (Latin-1 here).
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

/// A keyword of a value's syntax, matched case-insensitively as TeX does (tex.web § 407).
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

/// The names definitions from partly unknown text may have made, each as the known text
/// before and after the unknown part: `\csname MT@inh@\x\endcsname` may be `\MT@inh@…` but
/// never `\@nil`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Wild(#[serde(with = "crate::fixed::shared")] Rc<Vec<Pattern>>);

/// What stands between the known ends of a [`Pattern`]'s names.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Between {
    /// Nothing: one name.
    None,
    /// A number of this interval, spelled as `\number` prints it.
    Number(i64, i64),
    /// Digits, if any.
    Digits,
    Any,
}

impl From<bool> for Between {
    /// Digits alone or any text.
    fn from(digits: bool) -> Between {
        if digits { Between::Digits } else { Between::Any }
    }
}

/// `name` as its text before and after the last number in it, and that number.
fn around_number(name: &str) -> (String, String, Between) {
    let digit = |b: u8| b.is_ascii_digit();
    let Some(last) = name.bytes().rposition(digit) else { return (name.to_string(), String::new(), Between::None) };
    let end = last + 1;
    // At most what an `i64` holds, and no leading zero.
    let mut start = end - name[..end].bytes().rev().take(18).take_while(|&b| digit(b)).count();
    while start < last && name.as_bytes()[start] == b'0' {
        start += 1;
    }
    let n = name[start..end].parse().expect("at most 18 digits");
    (name[..start].to_string(), name[end..].to_string(), Between::Number(n, n))
}

/// Names of a known prefix and suffix around a [`Between`]. They
/// may be `\relax`, and where `real` one of `meanings` (`None`: any meaning; a cache keeps
/// none, a checkpoint on disk does).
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
    /// What a name it fits may mean besides `\relax`; `None`: anything.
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

    /// Whether this fits every name `other` fits.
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

    /// Every name `other` fits, this fits, with its meanings among these.
    fn covers(&self, other: &Pattern) -> bool {
        self.spells(other)
            && match (self.may(), other.may()) {
                (None, _) => true,
                (Some(_), None) => false,
                (Some(a), Some(b)) => b.iter().all(|m| a.contains(m)),
            }
    }
}

/// The meanings of both; any past `limit` of them.
fn join_may(a: Option<&[Meaning]>, b: Option<&[Meaning]>, limit: usize) -> Option<Rc<[Meaning]>> {
    let mut all = a?.to_vec();
    for m in b? {
        if !all.contains(m) {
            all.push(m.clone());
        }
    }
    (all.len() <= limit).then(|| all.into())
}

/// The meanings any of `patterns` may give; `None`: any.
fn joined_may<'a>(mut patterns: impl Iterator<Item = &'a Pattern>, limit: usize) -> Option<Vec<Meaning>> {
    patterns.try_fold(Vec::new(), |all, p| Some(join_may(Some(&all), p.may(), limit)?.to_vec()))
}

/// `limit` is `limits.meaning_set`: a family with more meanings may have any.
impl Wild {
    /// Beyond this many patterns they are merged into what they share.
    const MAX: usize = 1024;

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Names beginning with `prefix` and ending with `suffix` may be defined, with `gap` between. `meaning` is what one may have besides the `\relax` a `\csname`
    /// gives (`Meaning::Unknown`: any), `None` where only that.
    pub(crate) fn add(
        &mut self,
        prefix: String,
        suffix: String,
        gap: impl Into<Between>,
        meaning: Option<Meaning>,
        limit: usize,
    ) {
        let gap = gap.into();
        // A name of wholly unknown text is assumed fresh (`unknown-name-defines-fresh`).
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

    /// Each of `names` may be `\relax`. Past `most` of them, those that differ in a number are its interval.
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
        // The same names: their meanings join.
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
        // Past `limit` numbers in one place, any digits: a loop that counts by names adds one per pass.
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
            // What every pattern shares still covers every one of them.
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

    /// Whether `other` holds a family of names none of these spells: its
    /// meanings aside, which a join adds to the family's.
    pub(crate) fn lacks(&self, other: &Wild) -> bool {
        other.0.iter().any(|p| !self.0.iter().any(|q| q.spells(p)))
    }

    pub(crate) fn union(&mut self, other: &Wild, limit: usize) {
        for p in other.0.iter() {
            self.put(p.clone(), limit);
        }
    }

    /// Each family's meanings, `hull` where it gives one: a widening, so texts written per record
    /// read do not grow the set with the input.
    pub(crate) fn widen(&mut self, hull: impl Fn(&[Meaning]) -> Option<Meaning>) {
        for p in Rc::make_mut(&mut self.0) {
            if let Some(h) = p.meanings.as_deref().and_then(&hull) {
                p.meanings = Some(Rc::from([h]));
            }
        }
    }

    /// Every name may have any meaning: what a kernel that was not read may have defined.
    pub(crate) fn any() -> Self {
        let all =
            Pattern { prefix: String::new(), suffix: String::new(), gap: Between::Any, real: true, meanings: None };
        Wild(Rc::new(vec![all]))
    }

    pub(crate) fn matches(&self, name: &str) -> bool {
        self.0.iter().any(|p| p.fits(name))
    }

    /// Whether `name` may have a meaning besides `\relax`.
    pub(crate) fn real(&self, name: &str) -> bool {
        self.0.iter().any(|p| p.real && p.fits(name))
    }

    /// The meanings `name` may have besides `\relax`; `None`: any.
    pub(crate) fn meanings(&self, name: &str, limit: usize) -> Option<Vec<Meaning>> {
        joined_may(self.0.iter().filter(|p| p.fits(name)), limit)
    }

    /// The meanings besides `\relax` some name of `prefix`, any text and `suffix` may have;
    /// `None`: any. The unknown parts may be any length, so two patterns share a name when
    /// their prefixes and suffixes agree as far as both go.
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

/// What a delimited scan makes of one of several texts ([`Machine::scan_which`]).
enum OneOfScan {
    /// The argument ends inside the text: the whole argument.
    Argument(Vec<Token>),
    /// Not known: the text is read as unknown text.
    Unknown,
    /// Some texts hold the delimiter and some do not, but no more paths may part: the scan reads
    /// on, the argument may have ended in it.
    Refused,
    /// No text holds the delimiter or straddles it: an ordinary token.
    Pass,
    /// Some texts hold the delimiter and some do not: a path for each group puts back the token
    /// for its texts, to be read again.
    Again,
}

/// A file's place before a scan read from it ([`Machine::give_back`]).
pub(crate) struct SourceMark {
    at: usize,
    level: usize,
    mouth: Rc<Mouth>,
    eof_seen: bool,
    progress: u64,
    lines: u64,
}

/// Whether nothing is left to read in `f`.
fn read_out(f: &Frame) -> bool {
    match f {
        Frame::Tokens { toks, pos, .. } => *pos >= toks.len(),
        Frame::Returned(t) => t.is_empty(),
        _ => false,
    }
}

/// The macros being expanded, outermost first, each with its call's vertex.
type Calls = Rc<Vec<(Sym, NodeId)>>;

/// The document made for a file analyzed alone (`load.alone`).
pub const ALONE: &str = "<load.alone>";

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

/// Names no document spells whose texts are engine inputs: the job's start date (pdfTeX's
/// `\pdfcreationdate`) and the job name (tex.web § 527).
pub(crate) const CREATION_DATE: &str = "\u{2}creation date";

pub(crate) const JOB_NAME: &str = "\u{2}job name";

/// The engine inputs a package cache takes as parameters, by tag source ([`Span::TAG`]).
pub(crate) const AMBIENT: [&str; 2] = [CREATION_DATE, JOB_NAME];

/// Tags per ambient input: a longer text is read exactly.
pub(crate) const AMBIENT_SPAN: usize = 4096;

/// The engine input an ambient character's `tag` comes from.
fn ambient_name(tag: u32) -> &'static str {
    AMBIENT[(tag as usize / AMBIENT_SPAN).min(AMBIENT.len() - 1)]
}

/// tex.web § 241: the parameters a job sets from the clock, each with its part of the date and
/// its calendar range. Unknown, each still lies in its range, so a test on it (expl3's
/// `\int_const:Nn`) decides alike for every date. Years run from the Unix epoch to four digits.
#[allow(clippy::type_complexity)]
const CLOCK: [(&str, fn(&time::OffsetDateTime) -> i64, i64, i64); 4] = [
    ("year", |at| i64::from(at.year()), 1970, 9999),
    ("month", |at| i64::from(u8::from(at.month())), 1, 12),
    ("day", |at| i64::from(at.day()), 1, 31),
    ("time", |at| i64::from(at.hour()) * 60 + i64::from(at.minute()), 0, 24 * 60 - 1),
];

/// A clock parameter's value when the date is not known: a number in its range.
fn clock_unknown(lo: i64, hi: i64) -> crate::engine::value::Value {
    crate::engine::value::Value::interval(crate::engine::value::Quantity::Int, crate::engine::value::Num::range(lo, hi))
}

/// A `\csname` that spelled one of several known names: the names, each after [`NAMES_SEP`].
pub const ONE_OF_NAMES: &str = "\u{2}one of names:";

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

/// Markers for a name's unknown part by class: digits and number characters get their own, so
/// names of different gaps stay apart. They stand in plane 16's private use area, with room for
/// every class byte.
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

pub fn is_gap(c: char) -> bool {
    gap_class(c).is_some()
}

/// Whether an unknown name's rest names unknown text (typed, or one of several texts), whose
/// name lists control sequences after gap markers: no name built around a gap.
fn text_rest(rest: &str) -> bool {
    rest.starts_with(TYPED_TEXT) || rest.starts_with(explore::ONE_OF)
}

/// The class a known character of a name may have come from: a number's characters only from
/// number text, any other from anything.
fn name_char_class(c: char) -> TextClass {
    match c {
        c if c.is_ascii_digit() => TextClass::DIGIT,
        '+' | '-' | '.' | ',' => TextClass::SIGN,
        // An unknown character of a number: one of its characters.
        c => crate::engine::tex::unknown_number_chars(c)
            .map_or(TextClass::ANY, |cs| cs.chars().fold(TextClass::EMPTY, |k, c| k.union(name_char_class(c)))),
    }
}

/// Whether `gap` may fill a name's unknown part of class `class`: digits for a digits gap,
/// and for a number of values `num` one of them as `\the` prints it, with no leading zero
/// (tex.web § 64); for number text only its characters.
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

/// Text with satex's unknown markers as a reader sees them: `?` for the marker, and no serial.
fn shown_unknowns(text: &str) -> String {
    without_serials(text).replace('\u{2}', "?")
}

/// Text without the serials telling one number of unknown digits from another (`#steps.n`): they say nothing to a
/// reader and differ between runs that took different routes to the same text.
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

/// After a name built around one number's unknown digits: that number's token by its name, so
/// the names one number spells are one name, alike in a resumed run and a run from the start.
pub const NAME_NUMBER: char = '\u{5}';

/// Marks the fraction digits `\the` prints for a dimension: between two of them the
/// dimension's magnitude in sp, then the name of the typed number its integer digits are
/// ([`Machine::fraction_of`]).
pub(crate) const FRACTION_MARK: char = '\u{e}';

/// What unknown text is known to hold ([`Machine::unknown_text`]).
#[derive(Clone, Copy)]
pub enum Unk<'a> {
    /// Nothing, but that it holds characters.
    Any,
    /// Nothing: it may hold any control sequence, as what a cut dropped ([`Machine::may_stand_for`]).
    Code,
    /// Tokens of a class or these control sequences, at least one when set, at most a bound.
    Class(TextClass, bool, Option<u32>, &'a [Sym]),
    /// Any of these texts; unknown text in them stands for its own text.
    Of(&'a [&'a [Token]]),
}

impl Machine<'_> {
    /// A token standing for unknown text (typed, or one of several texts), not a name built
    /// around a gap: defining it defines some fresh name, never the token itself, whose
    /// expansion would then name itself.
    pub(crate) fn unknown_text_name(&self, sym: Sym) -> bool {
        // Every name that stands for unknown text is one of satex's own.
        let rest = self.out.interner.own(sym).then(|| self.name(sym)).and_then(|n| n.strip_prefix(UNKNOWN_NAME));
        rest.is_some_and(|rest| text_rest(rest) || !rest.contains(is_gap))
    }

    /// The known prefix and suffix of a name built from partly unknown text.
    pub(crate) fn name_pattern(&self, sym: Sym) -> Option<(String, String)> {
        let rest = self.out.interner.own(sym).then(|| self.name(sym))?.strip_prefix(UNKNOWN_NAME)?;
        let rest = Some(rest).filter(|rest| !text_rest(rest))?;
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

    /// Whether a name [`Machine::name_pattern`] reads has digits for its unknown part.
    pub(crate) fn name_gap_is_digits(&self, sym: Sym) -> bool {
        TextClass::DIGIT.contains(self.name_gap_class(sym))
    }

    /// What the unknown part of a name [`Machine::name_pattern`] reads may hold.
    pub(crate) fn name_gap_class(&self, sym: Sym) -> TextClass {
        let name = self.out.interner.name(sym).strip_prefix(UNKNOWN_NAME).unwrap_or_default();
        name.chars().find_map(gap_class).unwrap_or(TextClass::ANY)
    }

    /// What was assigned after assignment `mark` (and since the recent list was cleared) may hold
    /// anything of its kind; 0 widens all of it.
    pub(crate) fn widen_since(&mut self, mark: u64) {
        let written = self.env.written_after(mark);
        let syms = self.typed_syms();
        self.env.widen(&written, None, mark, &crate::engine::env::typed!(self, syms));
        self.mint();
        for sym in written {
            self.shape_by_kind(sym);
        }
        // After: widening writes, and those are no news.
        self.env.clear_recent();
    }

    /// [`Wild::widen`] by the macros' hull ([`crate::engine::env::macros_hull`]).
    pub(crate) fn widen_wild(&mut self) {
        let syms = self.typed_syms();
        let limit = self.env.sets.text_names;
        let typed = crate::engine::env::typed!(self, syms);
        self.wild.widen(|ms| crate::engine::env::macros_hull(ms, &typed, limit));
        self.mint();
    }

    /// The names of typed unknown text, all classes and both lower bounds, each bound to the one
    /// character it may be when its class has one category (an `\ifx` then sees a character,
    /// as for unknown digits), else to an unknown meaning.
    pub(crate) fn typed_syms(&mut self) -> Rc<[Sym]> {
        self.mint();
        // A path resumed from before the bindings were made lost them: make them again. Satex's own
        // check, not a read of the run.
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
        // The rests' names, bound here once: a binding per rest would be a write every loop pass.
        for i in 0..=TextClass::COUNT {
            let base = if i < TextClass::COUNT { syms[i * 2] } else { self.unknown_more };
            let meaning = self.env.meaning(base);
            let spelled = self.name(base).to_string();
            for k in 0..REST_SERIALS {
                syms.push(self.intern_bound(&format!("{spelled}{REST_SERIAL}{k}"), &meaning));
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
                        let name = format!("{spelled}{REST_SERIAL}{k}{}{len}", crate::engine::env::LEN_MARK);
                        let sym = self.intern_bound(&name, &meaning);
                        crate::invariant!(Some(syms.len()) == crate::engine::env::bounded_index(class, one, len, k));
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
                crate::invariant!(Some(syms.len()) == crate::engine::env::lead_index(one, len));
                syms.push(lead);
            }
        }
        let syms: Rc<[Sym]> = syms.into();
        self.typed_syms = Some(syms.clone());
        syms
    }

    /// `name`, made a builtin constant of `meaning` unless it has that meaning.
    fn intern_bound(&mut self, name: &str, meaning: &Meaning) -> Sym {
        let sym = self.intern(name);
        if self.env.meaning(sym) != *meaning {
            self.env.constant(sym, Binding::builtin(meaning.clone()));
        }
        sym
    }

    /// The typed text of `name`, of unknown meaning.
    fn typed_named(&mut self, name: &str) -> Sym {
        self.intern_bound(name, &Meaning::Unknown)
    }

    /// Interns the typed names an env call made ([`crate::engine::env::Typed::named`]),
    /// in the order their symbols were given, and binds each name this run has not bound.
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

    /// The one constructor of unknown text: typed text of the class, lower bound, length and named
    /// control sequences `of` allows; a class with control sequences is typed too. The untyped
    /// marker only stands for text naming more control sequences than typed text keeps.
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
        // A bounded or rest text is its own text: a test on one teaches nothing about another from
        // the same place ([`Machine::narrow_pending`]).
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

    /// The serials of `pool` held by a token list waiting above the nearest file, as bits. The
    /// lists are read in place, paid like a walk: they may hold many tokens.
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

    /// Puts back the rest of unknown text `t` a scan took `delimiter` to end in: text of its
    /// class, perhaps none, shorter by the delimiter. Only the text before the first delimiter
    /// is free of it (tex.web § 392): the rest may hold it again (`macro:#2->#3` of a `\meaning`).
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

    /// What an argument that ends in `t` takes of it (tex.web § 392): of one of several texts,
    /// each up to its first delimiter, never one with it.
    fn split_prefix(&mut self, t: Token, delimiter: &[Tok]) -> Token {
        let Some(texts) = self.one_of_members(t) else { return t };
        let cut =
            |x: &Rc<[Token]>| Self::find_delimiter(x, delimiter).map_or_else(|| x.clone(), |at| Rc::from(&x[..at]));
        self.one_of(texts.iter().map(cut).collect(), t.span)
    }

    /// Unknown text `t` detokenized: its class printed ([`TextClass::printed`]). The first token
    /// only where `first` (`\string`): the rest stays as it was.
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

    /// One argument of unknown text in braces: what any call may pass.
    pub fn braced_unknown(&mut self) -> [Token; 3] {
        let brace = |c, cat| Token::new(Tok::Chr(c, cat), Span::default());
        [brace('{', Catcode::Begin), self.untyped(Span::default()), brace('}', Catcode::End)]
    }

    /// The untyped marker: text no typed text covers. Counted per caller.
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

    /// The class, lower bound, length and named control sequences of text covering each of
    /// `texts`; any control sequence where they name too many. Untyped text counts as the widest
    /// class. Braces are balanced ones, as in every argument. A one-of text may hold its own
    /// token (a join of passes): that member adds what the cover being made already holds, so
    /// it counts as text of unknown length, the least fixpoint. Past `limits.meaning_set`
    /// nested one-of tokens there is no cover ([`Machine::one_of_nested`]).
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
                    // One of several texts: what covers each of them, so the control sequences they hold
                    // stay in the cover.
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
                        // The untyped marker.
                        explore::Nested::No if t.cs().is_some() => (TextClass::ANY, None, false),
                        explore::Nested::No => (TextClass::of(t.tok), Some(1), true),
                    },
                };
                some |= s;
                class = class.union(c);
                n = n.zip(k).map(|(n, k)| n.saturating_add(k));
                cs.sort_unstable();
                cs.dedup();
                // More names than a type spells: any control sequence, still balanced text of the classes read.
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

    /// Unknown integer digits as `\the` prints them, at most `len`, at least one where `one`
    /// ([`LEAD_MARK`]).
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

    /// `fraction`, the digits `\the` prints after the point, as those of the dimension whose
    /// magnitude lies in `mag` and whose integer digits are the typed number `whole`
    /// ([`FRACTION_MARK`]). The number is made once per print, so the name is this print's own.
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

    /// The typed number and magnitude a printed fraction `sym` belongs to ([`Machine::fraction_of`]).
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

    /// The name typed text of `class` and lower bound `one` is spelled from: the digits markers
    /// for digits.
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

    /// The class of unknown text `t` stands for, whether it holds at least one token, and the
    /// control sequences it may hold besides: the digits markers, typed digits and typed text.
    pub(crate) fn typed_shape(&self, t: Token) -> Option<(TextClass, bool, Vec<Sym>)> {
        // Every name that stands for unknown text is one of satex's own.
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

    /// [`Machine::typed_shape`] for text that may hold no control sequence.
    pub(crate) fn typed_text_of(&self, t: Token) -> Option<(TextClass, bool)> {
        match self.typed_shape(t)? {
            (class, one, cs) if cs.is_empty() => Some((class, one)),
            _ => None,
        }
    }

    /// Digits `t` spell `-?[0-9]*`: a delimiter of two tokens or more, no digit among them,
    /// neither lies in them nor begins in them (`--`). It may end in them, after its start.
    fn digits_pass(&self, t: Token, delimiter: &[Tok]) -> bool {
        delimiter.len() > 1
            && !delimiter.iter().any(|d| matches!(d, Tok::Chr(c, _) if c.is_ascii_digit()))
            && t.cs().is_some_and(|sym| self.is_unknown_digits(sym))
    }

    /// Whether typed text `t` after `prev` may hold part of `delimiter`: its start, or the rest of
    /// a start `prev` may end. `Some(None)`: the scan begins at `t`; `None`: what came before
    /// is unknown.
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

    /// Whether unknown text `t` (typed text or one unknown character) may
    /// hold a token of `needle` or a brace; `None` for a known token.
    pub(crate) fn may_hold(&self, t: Token, needle: &[Tok]) -> Option<bool> {
        let class = match t.tok {
            // A printed number's sign or a digit: one of the characters
            // [`crate::engine::tex::unknown_number_chars`] names, never a `.`.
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

    /// The characters one token taken from text of `class` may be, one per category the class
    /// spans: none where it may be a space, a brace or a control sequence.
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

    /// `name` was defined as `meaning`: a number's own name of a family it may be (`shares` its
    /// prefix and suffix) may now mean that, too.
    fn numbered_may_be(&mut self, name: Sym, meaning: &Meaning, shares: impl Fn(&str, &str) -> bool) {
        let families = &self.scratch.numbered.families;
        let met: Vec<Sym> = (families.iter().filter(|f| shares(&f.0, &f.1)))
            .flat_map(|f| f.2.iter().copied().filter(|&s| s != name))
            .collect();
        // Paid like a walk: a family met is walked whole.
        self.env.walked.add(families.len() + met.len());
        for sym in met {
            let Some(b) = self.env.slot(sym).filter(|b| !b.defs.is_empty()).cloned() else { continue };
            // A name that may mean it already is what the update would leave.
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

    /// A definition of a name of unknown text may have reached every bound name the text can
    /// spell: `prefix`, `len` characters of `class`, `suffix`. Each may now mean `meaning` too.
    /// `false`, and none is touched, past `limits.text_names` such names.
    fn may_reach(
        &mut self,
        prefix: &str,
        suffix: &str,
        class: TextClass,
        len: (usize, Option<usize>),
        meaning: &Meaning,
        global: bool,
    ) -> bool {
        // Any character token but an active one may stand in a name (tex.web § 372): which categories
        // `class` holds decides.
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
            // Like the family's writes ([`Machine::widen_wild`]): a text per record read stays one
            // meaning, its hull.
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

    /// A write that may have reached `sym`, bound as `b`: it may now mean `meaning` besides what
    /// it meant (a weak update).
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

    /// The names `sym` is one of, where a `\csname` spelled several ([`ONE_OF_NAMES`]).
    pub(crate) fn names_of_one(&self, sym: Sym) -> Option<Vec<String>> {
        self.is_one_of_names(sym)
            .then(|| spelled_names(self.name(sym)).into_iter().flatten().map(str::to_string).collect())
    }

    /// Whether `sym` stands for one of several names a `\csname` spelled ([`ONE_OF_NAMES`]).
    pub(crate) fn is_one_of_names(&self, sym: Sym) -> bool {
        self.out.interner.own(sym) && self.out.interner.name(sym).starts_with(ONE_OF_NAMES)
    }

    /// Whether `sym` stands for a name built from partly unknown text. A number's own name that
    /// holds a definition is not one: it is that definition's ([`Machine::unknown_name_token`]).
    pub(crate) fn is_unknown_name(&self, sym: Sym) -> bool {
        if !self.out.interner.own(sym) {
            return false;
        }
        let name = self.out.interner.name(sym);
        name.starts_with(UNKNOWN_NAME)
            && !(name.contains(NAME_NUMBER) && self.env.slot(sym).is_some_and(|b| !b.defs.is_empty()))
    }

    /// The bound names that begin with `prefix` and end with `suffix`, apart, in symbol order.
    /// The index side whose range ends first gives the candidates, so the cost is the narrower
    /// family, not every name.
    pub(crate) fn bound_shaped(&self, prefix: &str, suffix: &str) -> Vec<Sym> {
        use std::ops::Bound::{Included, Unbounded};
        let names = self.out.interner.names();
        let mut index = self.name_index.borrow_mut();
        let ix = &mut *index;
        let known = ix.covered.alike(&names);
        let backward = |name: &str| name.bytes().rev().collect();
        // Another run's own names go: the document's and the ones beside it share the index.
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
        // Paid like a walk, families grow with the run. Not by the names read: an earlier run of the document may have
        // interned names this one does not bind.
        self.env.walked.add(found.len());
        found.sort_unstable();
        found.into_iter().map(Sym).collect()
    }

    /// [`Machine::bound_shaped`] one by one, for a reader that stops at a bound: a family with no
    /// known part is every bound name, listed as far as read and not swept.
    pub(crate) fn bound_names<'s>(&'s self, prefix: &str, suffix: &str) -> Box<dyn Iterator<Item = Sym> + 's> {
        if prefix.is_empty() && suffix.is_empty() {
            // Every bound name is walked as far as read: paid like a walk.
            let names = (0..self.out.interner.len() as u32).map(Sym);
            return Box::new(names.filter(|&s| self.env.slot(s).is_some()).inspect(|_| self.env.walked.add(1)));
        }
        Box::new(self.bound_shaped(prefix, suffix).into_iter())
    }

    /// The one control sequence `\csname` builds from partly unknown text. Around one number's
    /// digits it is that number's own name: what was defined under it stays, until a name it
    /// may also be is defined.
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
                    // Defined on some paths only (a join with an arm that defined nothing): where it was not,
                    // it is a name of its family, which another number of the same values may have
                    // defined. Those meanings join its own.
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
        let num = number.and_then(|n| self.typed_digits_of(n));
        if !(prefix.is_empty() && suffix.is_empty()) {
            let gap = num.map_or(Between::from(digits), |n| Between::Number(n.lo, n.hi));
            self.wild.add(prefix.to_string(), suffix.to_string(), gap, None, self.env.sets.meanings);
        }
        // tex.web § 372: `\relax` where the name is undefined, else a meaning
        // a name it may spell holds; a family too wide to list is any.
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

    /// The meanings besides `\relax` a name of `prefix`, unknown text and `suffix` may have: those
    /// of the defined names of that shape (digits in the middle where the unknown part is
    /// digits) and those a name built from unknown text may have been given. `None`: any.
    fn spelled_meanings(
        &self,
        prefix: &str,
        suffix: &str,
        class: TextClass,
        num: Option<crate::engine::value::Num>,
    ) -> Option<Vec<Meaning>> {
        let mut all = self.wild.overlap_meanings(prefix, suffix, self.env.sets.meanings)?;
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

    /// Whether an undefined `sym` may have been defined by a name built from unknown text.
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

/// The tokens of `delimiter` but its last: what may begin a match.
fn delimiter_prefix(delimiter: &[Tok]) -> &[Tok] {
    &delimiter[..delimiter.len().saturating_sub(1)]
}

/// A file that may have got a line not known, or nothing: one line of unknown text, which
/// reads back as any text, empty too. The lines known before it stay. Two in a row are one.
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
    file.split(&text_or_line()).collect()
}

/// The line between two texts a file may hold.
fn text_or_line() -> String {
    format!("{}\n", crate::engine::tex::TEXT_OR)
}

fn join_texts(texts: &[String]) -> String {
    texts.join(&text_or_line())
}

/// `f` applied to each text `file` may hold.
fn each_text(file: &mut String, mut f: impl FnMut(&mut String)) {
    // One text, as nearly always: a line written to it costs no copy of the file.
    if !file.contains(crate::engine::tex::TEXT_OR) {
        return f(file);
    }
    let mut texts: Vec<String> = texts_of(file).into_iter().map(str::to_string).collect();
    texts.iter_mut().for_each(&mut f);
    *file = join_texts(&texts);
}

/// The keys ([`line_key`]) of the lines whose text changed between two texts a build wrote,
/// not those only added or dropped.
fn line_changes(old: &str, new: &str) -> HashSet<String> {
    let (a, b): (HashSet<&str>, HashSet<&str>) = (old.lines().collect(), new.lines().collect());
    let added: HashSet<&str> = b.difference(&a).map(|l| line_key(l)).collect();
    a.difference(&b).map(|l| line_key(l)).filter(|k| added.contains(k)).map(str::to_string).collect()
}

/// The lines of `new` that `old` lacks and that set nothing by a name ([`line_key`] is the whole line): data a run
/// reads back as it stands, like counttexruns' count of runs. Such a line never pairs with the one it replaces.
fn data_lines<'a>(old: &str, new: &'a str) -> impl Iterator<Item = &'a str> {
    let had: HashSet<&str> = old.lines().collect();
    new.lines().filter(move |l| !l.trim().is_empty() && line_key(l) == *l && !had.contains(l))
}

/// `new` widened into the texts `old` holds, each new text into its nearest ([`nearness`]),
/// never kept apart, so the reruns settle. A text kept apart per rerun grew the file each run
/// (a thesis built five times, its readers forking over the copies).
///
/// A build ends on a run whose files lie in the ones it read, so only that last text has to
/// hold what the run wrote: a widened text need not hold the earlier runs' texts. While the
/// lines of `new` set things in an order no run wrote before, the runs still move on: the text
/// is `new`'s own lines, each joined with the old line that says the same but for its numbers
/// ([`follow_written`]). Lines an earlier order held and this one lacks are gone, as the next
/// run would find them. Once an order comes back (`ordered`) or the very text does (`seen`),
/// the runs cycle: the texts join ([`join_written`]), so the file only climbs. A text an
/// earlier run wrote too keeps digits place by place; a new one (the runs grow) widens its
/// digits to any.
fn widen_text(old: &str, new: &str, seen: impl Fn(&str) -> bool, ordered: impl Fn(&str) -> bool) -> String {
    let mut texts: Vec<String> = texts_of(old).into_iter().map(str::to_string).collect();
    // The texts this run's paths already put into each: a second goes in as two paths' texts
    // join, so the text holds both. Followed, it dropped the first, and the runs went round
    // between the two (a thesis: 6 or 7 `\addvspace` lines).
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

/// What the lines of a written text set, in order ([`line_key`]): two texts of one order pair
/// line by line.
fn line_order(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    text.lines().for_each(|l| line_key(l).hash(&mut hasher));
    hasher.finish()
}

/// The lines of `new`, each joined with the first line of `old` not yet taken that it equals,
/// or that sets the same thing ([`line_key`]) and differs in no name (a page, a count:
/// [`wide`]). Any other line of `new` stays as it is, and what only `old` holds is left out
/// ([`widen_text`]).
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

/// How well two texts join: first whether their lines set the same things in the same order
/// (they pair line by line, no unknown line), then how many lines they share.
fn nearness(a: &str, b: &str) -> (bool, usize) {
    let lines: HashSet<&str> = b.lines().collect();
    (a.lines().map(line_key).eq(b.lines().map(line_key)), a.lines().filter(|l| lines.contains(l)).count())
}

/// The texts either file may hold. Texts whose lines pair one by one join line by line
/// ([`join_written`]): each differing line keeps its own values, and the file is not kept once
/// per combination of them. Texts that set different things stay apart, so a reader takes each
/// apart. Past `bound` texts, the nearest two join ([`nearness`]).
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

/// What two paths wrote to their files, joined (tex.web § 1370): a file
/// only one wrote may not be there ([`MAY_OUTPUT`]), an unknown one stays unknown.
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

/// A file as either of two paths left it: the lines both begin and end with stay, lines
/// between that pair up join one by one ([`join_line`]), any other difference is one line of
/// unknown text. An unknown line absorbs the unknown line before it, so joins settle.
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
    // Aligned on the lines that set the same thing (a longest common subsequence of keys): those
    // join line by line, so one line moved in or out leaves the rest exact. A stretch between of
    // unequal length is one unknown line.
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
    /// Most lines one written line may be ([`crate::engine::tex::LINE_OR`]): each parts the
    /// paths that read it, so past this a choice is an unknown line (`limits.line_choices`,
    /// set per build).
    static LINE_CHOICES: std::cell::Cell<usize> = const { std::cell::Cell::new(4) };
    /// Whether the text joined now is the one the build's last run reads (`limits.build_runs`): no run after it
    /// can find a number moved on, so two numbers apart are any number of their sign, not their hull.
    static LAST_JOIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether a written line holds unknown text that may be letters or code (a name, a macro): a
/// place join there loses what a reader looks up, where one of digits, signs or other
/// characters (a page, `[1][7][]7`) keeps it.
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

/// One written line that is one of `alts` (`""`: no line), each line joined into an
/// alternative of the same key where that keeps its control sequences ([`join_line`]). `None`
/// past [`LINE_CHOICES`], or where an alternative is an unknown line or an empty line (which
/// reads as `\par`).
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

/// Two lines that set the same thing ([`line_key`]), joined: place by place ([`join_line`])
/// while that keeps their control sequences, else a choice of both lines ([`choice_of`]), else
/// (past the bound) the place join.
fn pair_lines(p: &str, q: &str, digits: bool) -> String {
    let or = crate::engine::tex::LINE_OR;
    // One that holds the other is their join: a rerun that wrote a text the file holds leaves it.
    if covers(p, q) {
        return p.to_string();
    }
    if covers(q, p) {
        return q.to_string();
    }
    let joined = (!p.contains(or) && !q.contains(or)).then(|| join_line(p, q, digits));
    // Two lines that set the same thing join place by place, also where that makes a letter
    // unknown: a reader takes it on one path. Only lines apart in their control sequences, or
    // whose place holds a group of one of them (`,srcfile={…}` or none), become a choice, a path
    // each: unknown text over it hides where arguments and lists end, and a reader parts a path
    // at every character that might end one.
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

/// The lines of a stretch only one text has, or two stretches of unequal length: each line of
/// both may be there or not, in order. Sound, since either text is all of its lines and none
/// of the other's. `None` past [`LINE_CHOICES`] lines.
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

/// One line two paths wrote apart in one place: the characters both begin and end with stay,
/// the place is one unknown character of both parts' class. A control word cut into, unknown
/// text next to the place and unbalanced braces become part of it.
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
        // Places on both sides of a brace: with the same braces, each stretch between them joins apart.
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
    // Surely one character: each part holds one that is not unknown text that may be empty.
    let one = parts
        .iter()
        .all(|s| s.iter().any(|c| !open(c) || crate::engine::tex::written_class(*c).is_some_and(|(_, one)| one)));
    x[..head].iter().copied().chain([written_char(class, one)]).chain(x[x.len() - tail..].iter().copied()).collect()
}

/// A written line in parts: whole numbers (digits, or a number in an interval) and the
/// characters between.
#[derive(PartialEq)]
enum Part {
    Char(char),
    Number(i64, i64),
}

/// The parts of `line`, unknown digits as the interval they span where `spans`. A run of
/// digits is a whole number only as `\number` prints it: no leading zero, and no digit, point,
/// comma, escape or radix sign next to it (`1.5`, `\1`, `"1F`).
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

/// Whether every written line `q` may be is one `p` may be: each choice of `q`
/// ([`crate::engine::tex::LINE_OR`]) is one of `p`'s, or lies in one part by part. A number
/// lies in an interval that holds it. Unknown text of a class
/// ([`crate::engine::tex::written_class`]) holds any run of text of that class (at least one
/// part where it is surely there), any text ([`crate::engine::tex::UNKNOWN_ANY`]) every run.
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

/// Two lines apart only in whole numbers ([`number_parts`]), joined number by number: an exact
/// number or an interval (40 and 41 are 40..41), so a reader takes the numbers they may be,
/// not any digits. An interval that holds the other stays. Else the numbers join to their hull
/// where both are exact, or where `digits` (paths, or runs that cycle) and the hull spans at
/// most [`LINE_CHOICES`] numbers; past that to any number of their sign (a widening, so the
/// joins settle). For the build's last run ([`LAST_JOIN`]) two exact numbers widen at once: a
/// counter that grows each run reads as any number, which holds what every later run would write.
fn join_numbers(p: &str, q: &str, digits: bool) -> Option<String> {
    let (x, y) = (number_parts(p, true)?, number_parts(q, true)?);
    if x.len() != y.len() {
        return None;
    }
    let mut out = String::with_capacity(p.len());
    for (a, b) in x.iter().zip(&y) {
        match (a, b) {
            (Part::Char(a), Part::Char(b)) if a == b => out.push(*a),
            // Unknown text that may spell any number of the other's: that text.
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

/// `line` with each number in an interval as one unknown digit run of its class, for a join
/// place by place.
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

    /// A line one run wrote and the other did not is that line or none, not a line of any text:
    /// a reader parts on two known texts instead of running unknown code (a thesis's `.slnc`
    /// notes, an `\addvspace` in one run's `.lof`).
    #[test]
    fn a_line_one_text_lacks_is_that_line_or_none() {
        let joined = join_written("\\a{1}\n\\b{2}\n\\c{3}\n", "\\a{1}\n\\c{3}\n", true);
        assert_eq!(joined, format!("\\a{{1}}\n\\b{{2}}{LINE_OR}\n\\c{{3}}\n"));
        assert!(!joined.contains(UNKNOWN_ANY), "{joined:?}");
    }

    /// Two lines that set the same thing with other control sequences are a choice of both;
    /// digits apart still join place by place.
    #[test]
    fn lines_apart_in_their_control_sequences_are_a_choice_of_both() {
        let joined = join_written("\\note{p}{\\cite{x}}\n", "\\note{p}{\\textsc{y}}\n", true);
        assert_eq!(joined, format!("\\note{{p}}{{\\cite{{x}}}}{LINE_OR}\\note{{p}}{{\\textsc{{y}}}}\n"));
        let digits = join_written("\\note{p}{1}\n", "\\note{p}{2}\n", true);
        assert!(!digits.contains(LINE_OR), "{digits:?}");
    }

    /// Lines apart in a whole group (hyperref's `\BKM@entry` with `,srcfile={…}` or without) are
    /// a choice of both: unknown text over the group hid where its keys end, and kvsetkeys
    /// parted a path at every character that might be a comma (247 forks and false "Undefined
    /// key" errors for one line).
    #[test]
    fn lines_apart_in_a_group_are_a_choice_of_both() {
        let (p, q) = ("\\BKM@entry{id=1,srcline={83}}{5C}\n", "\\BKM@entry{id=1,srcline={83},srcfile={2E2F}}{5C}\n");
        let joined = join_written(p, q, true);
        assert!(joined.contains(LINE_OR) && !joined.contains(UNKNOWN_ANY), "{joined:?}");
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

    /// Pages two paths wrote apart join to the numbers they may be, of any length: 1 and 2 are
    /// 1..2, 9 and 10 are 9..10 (a written interval), so a reader takes those numbers, its width
    /// bounded by them. Unknown digits (`4?`) are the interval they span.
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

    /// The user's case: runs that wrote a page 40 and 41 leave 40..41, not `4` and any digit
    /// (40..49), so `\alphalph` of it is one of two letters. The interval takes a number it
    /// holds as it is, and grows to the hull of a few more numbers where paths or cycling runs
    /// wrote them. A number that keeps moving past it widens it to any number, so the joins
    /// settle. Text that is no whole number (a leading zero, a decimal, an escaped digit) joins
    /// as before.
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

    /// A rerun whose paths wrote two texts (a chapter's 7 or 6 `\\addvspace` lines), one of them
    /// the file's: the widened file holds both, and the next such run leaves it as it is. It
    /// held only the second, so the runs went round between the two texts until the run limit
    /// (a thesis's `.tcc0`).
    #[test]
    fn a_rerun_of_two_texts_keeps_both() {
        use crate::engine::tex::{LINE_OR, TEXT_OR};
        let text = |n: usize| format!("\\a{{1}}\n{}\\end\n", "\\addvspace {10\\p@ }\n".repeat(n));
        let both = format!("{}{TEXT_OR}\n{}", text(7), text(6));
        let widened = widen_text(&text(7), &both, |_| false, |_| false);
        assert!(widened.contains(LINE_OR), "{widened:?}");
        assert_eq!(widen_text(&widened, &both, |_| false, |_| false), widened);
    }

    /// A rerun that wrote a line the joined file holds (the page in the interval, the anchor's
    /// digits in the unknown digits) leaves the file as it is: the build ends there. Before, the
    /// join took both apart again and lost the interval, so the line changed on every run (a
    /// thesis: the glossary's `.toc` line).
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

    /// Two runs that wrote a page 1 and 2 (they cycle: 1, 2, 1) leave 1..2. A third run's 3 that
    /// no run wrote before widens it (the runs grow): a counter written back settles.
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

    /// A rerun that wrote its lines in a new order (a page break moved, so a citation's line now
    /// stands before a bookmark's) is read as its own lines, only the numbers apart from the
    /// last run's joined: no line is one of two and none is optional, so a reader parts no
    /// path. A line only the last run held is gone. Before, each moved line was a choice at both
    /// places (a thesis: 73 choices in the main `.aux`, each a fork of its reader).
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

    /// Once an order comes back the runs cycle, and the texts join as two paths' do: each text is
    /// in the result, which only climbs from there.
    #[test]
    fn a_rerun_in_an_order_seen_before_joins() {
        let (old, new) = ("\\a{1}\n\\b{2}\n", "\\b{2}\n\\a{1}\n");
        let widened = widen_text(old, new, |_| false, |_| true);
        assert_eq!(widened, join_written(old, new, false));
        assert!(widened.contains(LINE_OR), "{widened:?}");
    }

    /// Lines that set a name given as their first argument (`\\global\\@namedef{x}{..}`) pair by
    /// that name: a widened file keeps each name and joins only the values. Before, all such
    /// lines shared one key, so the figure's width line joined the table's into a name with
    /// unknown letters (lsmall: `scr@dte@?e@lastmaxnumwidth`), a definition of an unknown name
    /// in the next run.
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
        // A definition named in its head keeps its head as the key: the value is no name.
        assert_eq!(super::line_key("\\gdef \\@abspage@last{10}"), "\\gdef \\@abspage@last");
    }

    /// A line whose run wrote unknown digits where the file held a number keeps the other numbers
    /// as they are: the page stays its interval. Before, the line was joined place by place, so
    /// every interval in it became any digits (lsmall `.lof`: the page `1..2` read as any number
    /// in the last run).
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

    /// Two lines that differ on both sides of a brace join per braced part: the page stays a
    /// number, not a line of any text.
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

    /// Paths that wrote the same lines but for one value (the last page) leave one text, that line
    /// joined: the file is not kept once per path, which a rerun would read once per text.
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

    /// Past the bound, only the nearest texts join: a text with a line more stays apart from
    /// those of another shape.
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

    /// A call's shape is a function of the input pending, never of what the memo of list hashes
    /// saw before. The memo kept a list's vague hash only when the path hashing it was
    /// approximated, so an approximated path read back none for a list an exact path met first.
    /// Meeting the memo slot again depended on the list's address: cold runs of one document
    /// forked 462, 4.1k or 16.5k times.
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

    /// An earlier run may have interned a typed name this run has not bound. Joined text of that name is
    /// unknown here too, never an undefined command.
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

    /// A command's start state takes the list's size only when someone looked at it since the
    /// state last took it: every read and write counts a look, and a value put back
    /// ([`Looked::adopt`]) counts above both, so equal counts mean the saved value is the live
    /// one. A random walk of writes, reads, saves into two reused start states, and restores
    /// from them and from older copies: after each save the state holds the live value, and so
    /// does the pointer [`Looked::shared`] hands to the records of where a call began. Pins the
    /// count as a version: were a restore to keep the older count, a later save would skip a
    /// changed value, and a rerun would start with the list size of its first try.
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

#[cfg(test)]
mod kept_tests {
    use super::{Frame, Input, Kept, bare_config, next_save};
    use crate::engine::tex::{Catcode, Span, Tok, Token};
    use std::rc::Rc;

    /// One step of a random walk: the next seed.
    fn walk(seed: u64) -> u64 {
        seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407)
    }

    /// A command's start state skips a field nothing wrote since this very state took it. A
    /// random walk of writes, reads, saves into two reused start states, restores by move and
    /// copies of the live field: after each save the state holds the live value. Pins that a
    /// write through the field, a copy and a restore all forget the save: were one to keep it,
    /// a rerun would start from a list an earlier command left.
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

    /// A command's start input is rebuilt from an undo trail ([`Input::begin`]), not copied: each
    /// frame is logged before its first write since the innermost open command began, and a
    /// command that ends hands its log to the one around it. A random walk of pushes, pops,
    /// writes to the top and to lower frames (`last_mut`, `get_mut`, indexing, `iter_mut`),
    /// whole replacements, nested begins and ends: after each step the input rebuilt for every
    /// open command prints as the copy taken at its begin. Pins that every kind of write logs:
    /// were one to skip it, a command's start would hold tokens it already read.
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

    /// On a document whose conditionals on the clock and the terminal are undecided, so commands
    /// make real choices and run again, every command's trail rebuilds the input it began with:
    /// the check mode copies the frames at each begin and compares them with the rebuilt ones
    /// when the command ends. Pins the trail against the copy it replaced, through nested
    /// commands, scans, reruns and restores of other paths.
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
    /// Two runs' states are compared as written out ([`provisional::comparable_path`],
    /// [`super::Machine::rejoin`]), so a table in them prints by its entries, never by how it
    /// grew. Pins the written files, once a hash map: a state read back from disk fills a table
    /// of another size and printed equal files in another order, so a rerun in a new process
    /// was refused as "path state" at every line start past the first `\include`.
    #[test]
    fn written_files_print_alike_however_the_table_grew() {
        let file = |i: u32| (format!("p{i}.aux"), Some(format!("\\relax {i}\n")));
        // As a run fills it: one file after the other.
        let mut live = super::Outputs::default();
        for i in 0..40 {
            let (name, text) = file(i);
            std::rc::Rc::make_mut(&mut live).insert(name, text);
        }
        let bytes = postcard::to_allocvec(&*live).unwrap();
        let read: super::Outputs = std::rc::Rc::new(postcard::from_bytes(&bytes).unwrap());
        assert_eq!(live, read);
        assert_eq!(format!("{live:?}"), format!("{read:?}"));
        // One order for every table that holds these files: the names'.
        let names: Vec<&String> = live.keys().collect();
        assert!(names.is_sorted(), "{names:?}");
    }
}

/// [`Machine::kp_push`]'s recorded lists (`engine/linebreak.rs`), tested here: the engine layer has no config.
#[cfg(test)]
mod kp_tests {
    use super::{Machine, bare_config};
    use crate::engine::linebreak::Kp;

    /// A list is named by what was pushed, never by the order lists were made: pushing a text
    /// again names every list as before, after another text branched off the same prefix, and in
    /// a copy (a checkpoint) that went on apart. Pins the per-list `next` hint of
    /// [`Machine::kp_push`], which answers a push without the hash-consing index and must give
    /// the index's answer.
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

/// [`Machine::cover`] of one-of tokens, tested here: the tokens come from joins.
#[cfg(test)]
mod cover_tests {
    use super::{Binding, Machine, Meaning, Rc, bare_config};
    use crate::engine::tex::{Catcode, Tok, Token};

    /// A one-of token's text may hold that token again (a join of loop passes) or one-of tokens
    /// nested past any bound, and its cover must still end: a cycle adds nothing new, a nesting
    /// past `limits.meaning_set` has no cover. Pins the unbounded recursion into one-of members
    /// that overflowed the stack on a beamer document.
    #[test]
    fn the_cover_of_a_one_of_holding_itself_ends() {
        let cfg = bare_config();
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

    /// Where paths joined, `\a` is one of several texts, and one may call `\a` by way of a macro
    /// `\r`. An `\edef` that expands each text must end there too: what the inner call yields is
    /// unknown text. Pins the browser's "Maximum call stack size exceeded" on forest read before
    /// the packages it loads (2026-12-19).
    #[test]
    fn a_joined_macro_that_calls_itself_expands_to_an_end() {
        let run = || {
            let mut cfg = bare_config();
            // no path may part: the texts are expanded on this one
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
            // each level tried every text again, to limits.nesting: 102000 steps, and 450 KB of a browser's 500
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

    /// A repetition (`text*`, a join of loop passes) is a one-of token whose own text holds it
    /// again, so whatever walks one-of texts must end on it. Every primitive is run with one as
    /// its operands (and with one-of tokens nested past `limits.meaning_set`) on a 2 MiB stack:
    /// a walk without a cycle guard overflows it and ends the test binary. Pins that class for
    /// all readers at once.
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
    use super::{Machine, bare_config};

    /// What a run logs per raise of a diagnostic serves only to retract the raises of paths still
    /// in flight, so a long run's log stays as short as its open paths. Pins `diag_raised`,
    /// which kept every raise: a beamer build's 33M raises of repeated rows made a 1 GiB copy at
    /// the run's end, and the allocation aborted the process.
    #[test]
    fn the_raise_log_stays_bounded_over_a_long_run() {
        let cfg = bare_config();
        const PASSES: usize = 2000;
        // One stray `\endcsname` per paragraph: one row, raised every time, and the paragraph's end
        // resets TeX's error count, so the run never reaches its hundredth error.
        let source = "\\endcsname\n\n".repeat(PASSES);
        let (mut m, _) = Machine::begin(&source, None, &cfg);
        m.run_guarded();
        let raised = m.raised_mark();
        assert!(raised >= PASSES, "every line raised: {raised}");
        assert!(m.diag_raised.len() < PASSES / 10, "{} raises kept of {raised}", m.diag_raised.len());
    }

    /// The log of writes serves the calls and loops in flight, which ask for names, not for every
    /// write, so code that assigns for long holds a log as short as the names it writes. Pins
    /// the write log, once one entry per assignment until the next token read from a file:
    /// thirty TikZ nodes made by one `\foreach` took it to 2 GiB, and the allocation that
    /// doubled it aborted the process.
    #[test]
    fn the_write_log_stays_bounded_over_a_long_call() {
        const WRITES: usize = 3000;
        const LOG: u64 = 64;
        // One call whose text assigns to two registers WRITES times each
        // and reads no source meanwhile.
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
    use super::{Frame, Machine, bare_config};
    use crate::engine::tex::{Catcode, Tok, Token};

    /// A call's shape is a function of the input as it stands, however much of it an earlier call
    /// hashed. After each kind of change (a list pushed, a read on top, a token put back, a list
    /// ended, a frame changed below the top) the shape is that of a copy of the input, which
    /// starts without kept hashes. And the hash under the top level is the shape the call had
    /// before that level was pushed, which the nesting check compares. Pins the kept prefix: a
    /// change [`Shapes::keep`] missed would give the hash of the input before it, so a loop
    /// would look like progress or a progressing call like a loop.
    #[test]
    fn a_call_shape_is_the_one_of_a_fresh_copy() {
        let cfg = bare_config();
        let mut m = Machine::new(&cfg, std::path::PathBuf::new());
        let list = |from: char| -> std::rc::Rc<[Token]> {
            (from..).take(4).map(|c| Token::new(Tok::Chr(c, Catcode::Letter), Default::default())).collect()
        };
        // An approximated path reads the loose hash too, kept the same way.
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

    /// A rerun of a command puts every call site back to what it was when the command began,
    /// which is the site's first save since then, so a site already saved since the innermost
    /// running command began need not be saved again ([`Site::save`]). Two machines run the same
    /// random walk over the ways the log is used: a command begins inside another, ends, is run
    /// again, the outermost one ends (the log is dropped), a site is expanded, a call changes
    /// the rest of a site, and the table is rewritten without the log (the end of a package
    /// load). One saves the whole site every time, as the log once did. After each step both
    /// hold the same table. Pins the mark of the innermost command, the check of the saved place
    /// and the save of the first fields alone: with a stale place taken as a save, the mark of an
    /// outer command, or a rest written without the log and not kept first
    /// ([`Machine::keep_site_rests`]), a rerun would start from counts of its own first try and
    /// a loop would be cut a round early.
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

    /// A site only primitives meet uses the head fields alone, so it holds no rest of its own: a
    /// text of a million commands keeps a million small sites. A rest is shared until written,
    /// so a save of the whole site keeps the rest it had. Pins a rest made for every new site,
    /// and a write through a shared rest that changes the saved copy too.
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

// The methods of `Machine`, by what they do.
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

    /// A pattern read back among run states allows the meanings it allowed, and one read from a
    /// cache allows any: sound, and what the caches are compared by. Pins the checkpoints on
    /// disk, which dropped the meanings: a resumed run took every name of the family for
    /// anything, and its state no longer equalled the last run's.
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

    /// A family's meanings end at `limits.meaning_set`, as a name's do: one past it, any.
    /// Fault pinned: a limit of its own, 8, whatever the setting said.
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

    /// No family added is lost, whichever came first: `a⟨digits⟩` spells no `ab1`. Past the bound on families, one
    /// covers them all.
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
        // The rest is a number: covered.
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

    /// Every head writes its loop's entry and every fork copies the table, and code read from one
    /// place holds many loops, so a copy must share the table (no O(n) per head) and a join of two
    /// copies that wrote nothing must see that at once. Pins the join (per loop the larger bound
    /// and pass count, entries of either side kept) and that the written form does not depend on
    /// the order entries came in, since states are compared written out.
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

    /// A loop is named by the source read when it was met, so once a path read on, none before is
    /// met again. Pins a table that kept them all: every join of a long document walked every
    /// conditional before it, n joins n entries each.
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

    /// A name read for `\ifcsname` that is one of several spellings goes on with each of them,
    /// and a number of few values with each value, remembering which value that name took (the
    /// path that built it narrows the number to it). Pins a name over a page of few values that
    /// parted a path per value at the test: the names now stay in one accumulator and the test
    /// asks them all, each knowing its own value.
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
