use crate::code::Code;
use crate::engine::engines;
pub use crate::engine::engines::Engine;
use crate::util::ends::{BATCH, Ends as _, TEX};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// `opaque_conditionals` entry standing for every switch the document's
/// own files declare with `\newif` and the like.
pub const EVERY_SWITCH: &str = "*";

trait Num {
    fn num(&self) -> u64;
}
macro_rules! nums {
    ($($t:ty),*) => {$(impl Num for $t { fn num(&self) -> u64 { *self as u64 } })*};
}
nums!(u8, u16, u32, u64, usize);
impl Num for bytesize::ByteSize {
    fn num(&self) -> u64 {
        self.as_u64()
    }
}

/// Declares `Limits` once: the struct, its defaults, [`Limits::value`] and [`Limits::is_precision`]. `=> precision`
/// marks a limit that trades precision for a bounded search. `//` notes go before the `///` docs, as `satex-doc`
/// reads the docs from this source.
macro_rules! limits {
    ($(#[$sm:meta])* pub struct $S:ident { $($(#[$m:meta])* pub $f:ident : $t:ty = $d:expr $(=> $p:ident)?,)* }) => {
        $(#[$sm])*
        pub struct $S { $($(#[$m])* pub $f: $t,)* }
        impl Default for $S {
            fn default() -> $S {
                $S { $($f: $d,)* }
            }
        }
        impl $S {
            /// Whether `key` trades precision for a bounded search.
            pub fn is_precision(key: &str) -> bool {
                match key {
                    $(stringify!($f) => limits!(@flag $($p)?),)*
                    _ => false,
                }
            }
            pub fn value(&self, key: &str) -> Option<u64> {
                match key {
                    $(stringify!($f) => Some(self.$f.num()),)*
                    _ => None,
                }
            }
        }
    };
    (@flag) => { false };
    (@flag precision) => { true };
}

/// Declares a config struct whose fields all have defaults: the struct, serde's `default` and
/// `Default`. `satex-doc` reads the field docs from these invocations.
macro_rules! area {
    ($(#[$m:meta])* pub struct $name:ident { $($(#[$fm:meta])* pub $field:ident: $ty:ty = $default:expr),+ $(,)? }) => {
        #[derive(Clone, Debug, Deserialize, Serialize)]
        $(#[$m])*
        #[serde(default, deny_unknown_fields)]
        pub struct $name { $($(#[$fm])* pub $field: $ty),+ }
        impl Default for $name {
            fn default() -> $name {
                $name { $($field: $default),+ }
            }
        }
    };
}

limits! {
/// What bounds the analysis. Reaching a limit records an
/// [`Imprecision`](crate::analysis::facts::Severity::Imprecision), so no input can make satex loop or run out of
/// memory.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
        /// Steps the run may take in the document. Building the kernel adds `format_steps`. Raise it when a large
        /// document stops early.
    pub steps: u64 = 4_000_000_000,
        /// Steps one trial run of a command may take when a hover works out its arguments. One question runs at
        /// most eight trials.
    pub probe_steps: u64 = 2_000_000,
        /// Steps the trial calls of one lint rule may take together, split evenly over the commands it calls. A
        /// command whose part was too small is reported as unchecked.
    pub rule_steps: u64 = 4_000_000,
        /// Steps the `feature-model` query may take to try the features of its packages. Raise it when a `note`
        /// says that something was not tried.
    pub feature_steps: u64 = 20_000_000,
        /// Packages a quick fix may try, most loaded first, to find one that defines a missing command. 0 suggests
        /// the most loaded one without trying it.
    pub provider_probes: u32 = 4,
        /// Steps one such trial may take besides loading the document's class. A package that needs more counts as
        /// not defining the command.
    pub provider_steps: u64 = 30_000_000,
    /// Steps reading the kernel may take.
    pub format_steps: u64 = 9_000_000_000,
        /// `line_steps` while the kernel is read. A line past it ends the kernel. 0 turns it off.
    #[serde(serialize_with = "bound_or_none")]
    pub format_line_steps: u64 = 128_000_000,
        /// How deep `\input` may nest.
    pub file_depth: u16 = 64,
        /// How deep a macro may call itself while no new source is read. TeX loops are tail recursive.
    pub expansion_depth: u16 = 512,
    /// How often one call site may expand while no new source is read.
    pub site_expansions: u32 = 16_384,
        /// Steps one source line may take. Past them the running expansion is cut, what it writes is unknown and
        /// the line reads on. A second overrun skips the rest of the line. 0 turns the limit off.
    #[serde(serialize_with = "bound_or_none")]
    pub line_steps: u64 = 500_000_000,
        /// `line_steps` in the document body. 0 uses `line_steps` there too.
    #[serde(serialize_with = "bound_or_none")]
    pub text_line_steps: u64 = 128_000_000,
        /// Multiplies `site_forks` inside a value scan, whose arms join again where the scan ends.
    pub scan_site_factor: u32 = 16,
        /// What a step counts for `line_steps` once `site_forks` widened a choice of the line: past it the line
        /// works on unknown values.
    pub widened_step_cost: u64 = 16,
        /// How many nested calls are recorded for learning and summaries.
    pub call_rec_depth: u16 = 64,
        /// Undecided choices in output routines a run follows both ways before `analysis.assume_page_one_arm`
        /// applies.
    pub output_forks: u64 = 0,
        /// Overruns of `line_steps` by one line before the run stops.
    pub line_overruns: u32 = 16,
        /// Map entries or tokens that joining paths may visit for one step charged to the line.
    pub walk_per_step: u64 = 1,
        /// Macro bodies and alternatives that one step may look into. Past them they count as unknown.
    pub walk_texts: u64 = 100_000,
        /// Steps SaTeX may take to read one written line again for its labels and keys. Past them the line names
        /// nothing.
    pub replay_steps: u64 = 50_000,
        /// How often one construct SaTeX cannot follow may fail at one place before the expansion around it is
        /// abandoned.
    #[serde(serialize_with = "bound_or_none")]
    pub repeat_failures: u32 = 8,
        /// Wall-clock seconds a run may take before it stops and says so. 0 for no limit.
    #[serde(serialize_with = "bound_or_none")]
    pub seconds: u64 = 600,
        /// Files and folders searched below the `//` entries of a search path that does not come from the
        /// environment, of which one folder in 25 at most, as each lookup tries every folder. Past them the rest is
        /// not searched. 0 for no limit.
    #[serde(serialize_with = "bound_or_none")]
    pub search_entries: u64 = crate::project::paths::SEARCH_ENTRIES,
        /// Seconds to wait for another process that builds the same cache before building it here.
    pub lock_seconds: u64 = 60,
        /// Seconds the trials of packages of one lint run may take together. None is begun after them, and one in case
        /// `provider_steps` does not stop it runs no longer. 0 for no limit.
    #[serde(serialize_with = "bound_or_none")]
    pub probe_seconds: u64 = 20,
        /// Undecided `\if`s one command may split into separate paths. Past them its result is unknown text,
        /// reported as an `assumption`. Raise it if a command with many conditionals gives unknown text. Runs get
        /// slower.
    pub choices: u16 = 8 => precision,
        /// Paths one place in a source line may start. Past them an `\if` there is not followed both ways, and
        /// SaTeX assumes the effects of either arm (`site-forks-widened`). Lower it if a `\foreach` with unknown
        /// bounds takes too long. 0 turns the limit off.
    #[serde(serialize_with = "bound_or_none")]
    pub site_forks: u32 = 64 => precision,
        /// A number of unknown size read digit by digit, as by `\the`, is split by its number of digits, one path
        /// each, up to this many. With 3, a count from 0 to 214 gives a path each for one, two and three digits.
        /// Raise it if code that compares such a number is reported as imprecise. Wide ranges then cost more paths.
    pub digit_lengths: u8 = 3 => precision,
        /// Lines of a `\parshape` whose indent and length are kept. Later lines are unknown. Raise it for a longer
        /// shape.
    pub parshape_lines: u32 = 64 => precision,
        /// Paths kept apart at the same time. Past them two paths at one place are merged. Raise it for more
        /// precise results at the cost of time and memory.
    pub paths: u16 = 16 => precision,
        /// Waiting paths allowed before those at the same source position, inside the same conditionals and groups,
        /// are joined.
    pub alike: u16 = 8,
        /// Passes through one loop start kept apart because they still have different code to run. Halved when time
        /// runs short.
    pub heads_apart: u16 = 32,
        /// How often one command may split the run by the meanings of a name, such as `\x` defined differently in
        /// two branches. Past it, or at 0, the name reads as unknown.
    pub meaning_splits: u16 = 4 => precision,
        /// Passes of a loop followed exactly before values that still change become ranges. With 3, a counter in a
        /// `\loop` with an unknown end is a range after the third pass. Raise it if short loops come out imprecise.
    pub widen_after: u16 = 3 => precision,
        /// Calls at one place that may each start a loop afresh before they count as passes of one loop and are
        /// summarized.
    pub loop_entries: u16 = 256,
        /// Passes in a row a loop on known values may change nothing but numbers before they become ranges.
    pub count_rounds: u32 = 500_000,
        /// How often a call in a repeated copy of the same text counts as a new call before the copies count as
        /// loop passes.
    pub loop_copies: u16 = 2,
        /// Steps a loop whose undecided choices join again within each pass is followed pass by pass before it is
        /// summarized.
    pub loop_steps: u64 = 4_000_000,
        /// Runs of the build (latexmk's rounds) used to settle the `.aux` and similar files. Lines that still
        /// change are read as typed unknown values in the last run. 1 runs once, without files of an earlier run.
    pub build_runs: u16 = 4,
        /// From this run on, a file whose lines changed in two runs in a row is read as either the old or the new
        /// text. With `build_runs` of 5 or more, 3 lets a number that depends on a page settle exactly in the
        /// fourth run.
    pub build_widen_after: u16 = 2,
        /// Rounds of a recursion under an undecided `\if` that are followed before the deeper ones are
        /// approximated. Raise it if a deep recursion comes out imprecise.
    pub recursion_depth: u16 = 100 => precision,
        /// Loops whose merged state is remembered. Past them the oldest is forgotten. Raise it for documents with
        /// very many loops.
    pub loop_heads: u16 = 512 => precision,
        /// Runs of one call at one place after which a call with unknown arguments reuses their merged result, so a
        /// repeated `\pgfmathparse{\x}` costs one step. 0 always runs the call.
    #[serde(serialize_with = "bound_or_none")]
    pub call_summary_after: u16 = 2 => precision,
        /// How often a macro that takes unknown text apart may split the same remainder at a delimiter before it
        /// counts as holding no more. Raise it if long lists of unknown text come out short.
    pub rest_splits: u16 = 8 => precision,
        /// Undecided choices one number scan may meet before the expansion around it is cut. 0 for no limit.
    #[serde(serialize_with = "bound_or_none")]
    pub scan_forks: u32 = 64 => precision,
        /// Runs of a definition on different arguments after which `analysis.assume_call_learned_effect` may reuse
        /// what they left behind. 0 never does.
    pub call_learn_after: u16 = 2 => precision,
        /// Undecided choices a call of such a definition may meet before it takes over the learned effect. Raise it
        /// to run more of each call.
    pub call_learn_forks: u32 = 2 => precision,
        /// A call that took at least this many steps keeps its effect, and a later call with the same arguments and
        /// state reuses it. 0 never.
    pub call_memo_steps: u32 = 100,
        /// A call longer than this many steps keeps no effect.
    pub call_memo_longest: u64 = 200_000,
        /// Places a recorded call may read before the recording is dropped.
    pub call_memo_uses: u32 = 65_536,
        /// Logged writes before the log is reduced to one entry per name and group level.
    pub write_log: u64 = 1 << 20,
        /// Runs of one definition that may be too short or unusable before its calls are no longer recorded.
    pub call_memo_probes: u16 = 8,
        /// Lookups in a row without a match after which a definition's calls are no longer recorded for a while. 0
        /// never.
    #[serde(serialize_with = "bound_or_none")]
    pub call_memo_dry: u32 = 16,
        /// Kept effects per code and arguments. Past them the least used one is dropped.
    pub call_memo_variants: u16 = 128,
        /// Values one read of a merged kept effect may hold.
    pub call_memo_values: u16 = 16,
        /// Calls seen once that are remembered, so that a second one is recorded.
    pub call_memo_entries: u32 = 100_000,
        /// Memory of all kept effects. Past it the least recently used are dropped.
    #[serde(serialize_with = "exact_size")]
    pub call_memo_bytes: bytesize::ByteSize = bytesize::ByteSize::gib(1),
        /// Experimental. 1: later runs of a build reuse the first run's kept effects. 2: the first run also keeps
        /// calls met once. 0 off.
    pub call_memo_carry: u8 = 0,
        /// Alternatives one line of an `.aux` or similar file may have before it is unknown. Also the largest span
        /// of a number in such a line before it is any number.
    pub line_choices: u8 = 4,
        /// How deep SaTeX looks into the macros called by code of unknown content to find what it may assign. Past
        /// it a gap is reported.
    pub may_run_depth: u8 = 3,
        /// How often a call may meet exactly the state it met before until SaTeX treats it as an endless loop. 0
        /// never.
    #[serde(serialize_with = "bound_or_none")]
    pub cycle_after: u16 = 2,
        /// Steps a single path on known values may run without reading source before SaTeX checks it for an endless
        /// loop. 0 always checks.
    pub loop_watch_after: u64 = 1_000,
        /// Names a `\csname` containing unknown digits is looked up as one by one. Two digits give 100. Past them
        /// it may be any name with the same surrounding text.
    pub name_spellings: u16 = 100 => precision,
        /// Meanings a name keeps after branches join. Past them its meaning is unknown.
    pub meaning_set: u16 = 8 => precision,
        /// Arms a join keeps paired, so that SaTeX still knows which value of one name goes with which value of
        /// another.
    pub join_arms: u16 = 32,
        /// Names one join pairs. The others are joined on their own.
    pub join_names: u16 = 64,
        /// Names of control sequences kept for a list built from unknown text. Past them it may contain any.
    pub text_names: u16 = 64,
        /// Exact values a count or length keeps after branches join. With 8, a ninth value turns the set into the
        /// range from the smallest to the largest. Raise it if a finding needs the exact values.
    pub value_set: u16 = 8 => precision,
        /// Separate intervals a number keeps, as in `{[0,10], [100,120]}`, before only the range around them is
        /// kept.
    pub interval_set: u16 = 4,
        /// Past this share of `steps` SaTeX halves the limits that only save time (paths, value sets, loop passes
        /// and the like), so a too large run finishes with less precision (`precision-degraded`). Set it to 70, for
        /// example, if you prefer rough results over a run that stops. 100 turns this off.
        #[serde(deserialize_with = "percent")]
    pub degrade_at_percent: u8 = 100,
        /// Tokens one expansion may add.
    pub expansion_tokens: usize = 1_048_576,
    /// Tokens an undecided conditional may copy into its arms.
    pub conditional_tokens: usize = 1_048_576,
        /// Tokens waiting to be read at once.
    pub held_tokens: usize = 4_000_000,
        /// Macros, arguments and files that may be open at once.
    pub expansion_stack: usize = 4_000,
        /// Most nodes of the dependency graph a run records.
    pub vertices: usize = 1_000_000,
    /// Most facts for the lint rules a run records.
    pub facts: usize = 2_000_000,
        /// Words whose hyphenation points are remembered.
    pub hyph_words: usize = 50_000,
        /// Items of all the lists recorded to break lines and set boxes. Past it a list is not recorded.
    pub list_items: usize = 1 << 23,
        /// Items of one paragraph, box or page list. A longer one is not recorded and its size stays unknown.
    pub paragraph_items: usize = 4_000,
        /// How deep scans and quantities may nest before SaTeX stops following them exactly (`nesting-widened`).
    pub nesting: u32 = 300,
        /// Size of the program stack of a run. A run that uses a quarter of it is cut (`limit-reached`), which
        /// `nesting` normally does first.
    #[serde(serialize_with = "exact_size")]
    pub stack: bytesize::ByteSize = bytesize::ByteSize::mib(if cfg!(target_os = "emscripten") { 4 } else { 256 }),
        /// Environments the editor tries a command in when it fails on its own, as `\caption` does.
    pub probe_contexts: usize = 4,
        /// Macros the table editor follows to find where an environment splits its body at `&`.
    pub table_reach: usize = 4_000,
    /// Steps a trace records.
    pub trace: usize = 200_000,
        /// Entries each list of a trace step's state shows.
    pub trace_state: usize = 32,
        /// Assignments that open groups may have to undo (tex.web § 268).
    pub save_stack: usize = 2_000_000,
        /// Memory one run may use, such as `512M` or `4GiB`. Only the `satex` program enforces it. 0 for no limit.
    #[serde(serialize_with = "size_or_none")]
    pub memory: bytesize::ByteSize = bytesize::ByteSize::gib(8),
        /// Longest file that is read. A longer one is named and left out. 0 for no limit.
    #[serde(serialize_with = "size_or_none")]
    pub file: bytesize::ByteSize = bytesize::ByteSize::mib(256),
        /// Memory for checkpoints, the saved states a rerun resumes from. Past it some are dropped. Results stay
        /// the same, but a rerun repeats more. 0 limits only their number.
    #[serde(serialize_with = "size_or_none")]
    pub checkpoint_memory: bytesize::ByteSize = bytesize::ByteSize::gib(1),
        /// Disk space for checkpoints, so that a command line run after an edit can resume. 0 keeps none.
    #[serde(serialize_with = "user_size")]
    pub checkpoint_disk: bytesize::ByteSize = bytesize::ByteSize::gib(4),
        /// Checkpoints are written to disk only for runs of at least this many steps.
    pub checkpoint_disk_steps: u64 = 1 << 21,
        /// Steps between two checkpoints at first. The distance doubles when `checkpoints` are in use.
    pub checkpoint_steps: u64 = 1 << 21,
    /// Checkpoints kept per run.
    pub checkpoints: usize = 64,
        /// In the document body a checkpoint is also taken between lines after `checkpoint_steps` divided by this.
    pub checkpoint_body_share: u64 = 8,
        /// After an edit, one checkpoint is kept past each of this many pages, where the next run may meet this one.
    pub checkpoints_after_edit: u32 = 2,
        /// Steps past an edit that the old text is run again to place checkpoints there. 0 never does.
    pub checkpoint_meet_steps: u64 = 1 << 22,
        /// Threads for reading files, building caches and comparing packages. 0 picks them per task. TeX itself
        /// runs on one.
    #[serde(serialize_with = "user_only")]
    pub threads: usize = 0,
        /// Size of the cache folder. The least recently used entries are deleted first. 0 for no limit.
    #[serde(serialize_with = "user_size")]
    pub cache_size: bytesize::ByteSize = bytesize::ByteSize::gib(2),
}
}

/// A percentage: at most 100.
fn percent<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    let n = u8::deserialize(d)?;
    if n > 100 {
        return Err(serde::de::Error::custom(format!("{n} is not a percentage (at most 100)")));
    }
    Ok(n)
}

impl Limits {
    /// Threads a pool may start for work that gains from at most `enough`. Past the cores (four on a smaller
    /// machine) a set number buys nothing, and thousands of idle walkers never finish.
    pub fn workers(&self, enough: usize) -> usize {
        match self.threads {
            0 => crate::util::cores().min(enough),
            n => n.min(crate::util::cores().max(4)),
        }
        .max(1)
    }

    /// [`Limits::workers`] for a walk of files: the file system bounds it, not the processor, so more than
    /// four threads buy nothing.
    pub fn walkers(&self) -> usize {
        self.workers(4)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct PluginSwitches {
    pub magic: bool,
    pub tools: bool,
    pub preload: bool,
    pub discovery: bool,
    /// Asking `tlmgr` which package ships a missing file. Off by default, as `tlmgr` reads the repository over the
    /// network. `satex install` asks regardless.
    #[serde(serialize_with = "user_only")]
    pub packages: bool,
    pub docs: bool,
    pub augment: Vec<String>,
    pub typeset: TypesetSwitches,
}

area! {
    pub struct TypesetSwitches {
        pub hyphenate: bool = true,
        pub linebreak: bool = true,
        pub mathwidths: bool = true,
        pub commands: bool = true,
        pub fonts: bool = true,
    }
}

impl Default for PluginSwitches {
    fn default() -> PluginSwitches {
        let augment = crate::plugins::AUGMENTED.iter().map(|p| p.to_string()).collect();
        Self {
            magic: true,
            tools: true,
            preload: true,
            discovery: true,
            packages: false,
            docs: true,
            augment,
            typeset: Default::default(),
        }
    }
}

area! {
    /// `lints.style-prompt:` in `satex.yaml`: when an editor asks whether a rule
    /// that fires often in the project is its style, to turn that rule off.
    pub struct StylePrompt {
        pub enabled: bool = true,
        pub min_findings: usize = 10,
        pub categories: Vec<String> = vec!["style".into()],
        pub keep: Vec<String> = Vec::new(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleChoice {
    Off,
    Keep,
}

/// `dir`'s `satex.yaml` to record a choice in, made if missing, and its text. A project may bring any file under that
/// name: one that is a link out of the project, or no settings, is the user's to edit, not satex's.
pub fn recordable(dir: &Path) -> Result<(PathBuf, String), String> {
    let path = dir.join(FILE_NAME);
    let no = |why: &str| format!("{}: {why}, so nothing was written to it", path.display());
    if path.symlink_metadata().is_err() {
        return Ok((path, String::new()));
    }
    let real = path.canonicalize().map_err(|e| no(&e.to_string()))?;
    if !dir.canonicalize().is_ok_and(|d| real.starts_with(d)) {
        return Err(no("a link out of the project"));
    }
    // a pipe or device is refused here, before it is taken for one the user named
    let text = crate::util::read_to_string(&real).map_err(|e| no(&e.to_string()))?;
    read_config_value(&real)?;
    Ok((real, text))
}

/// Records `choice` for `code` in `dir`'s `satex.yaml`, made if missing.
/// The text is edited in place, so the file's comments stay.
pub fn record_style_choice(dir: &Path, code: &str, choice: StyleChoice) -> Result<PathBuf, String> {
    let (path, text) = recordable(dir)?;
    let text = match choice {
        StyleChoice::Off => with_listed(&text, &[], "lint_off", code),
        StyleChoice::Keep => with_listed(&text, &["lints", "style-prompt"], "keep", code),
    }
    .ok_or_else(|| format!("{}: no flow list to add `{code}` to", path.display()))?;
    crate::util::write_atomic(&path, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Records `value` for the scalar `key` under the nested mappings `path` in the config file at
/// `file`, made if missing, comments kept. The file is replaced whole (a temporary renamed over
/// it), so a killed run never leaves half of it. Writers take turns on a lock beside it. A
/// symlinked file stays a link (its target is replaced), and its permissions and line endings
/// stay.
pub fn record_scalar(file: &Path, path: &[&str], key: &str, value: &str) -> Result<(), String> {
    let file = &std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    fn at(p: &Path) -> impl Fn(std::io::Error) -> String + '_ {
        move |e| format!("{}: {e}", p.display())
    }
    let (Some(dir), Some(name)) = (file.parent(), file.file_name().map(|n| n.to_string_lossy().into_owned())) else {
        return Err(format!("{}: no file", file.display()));
    };
    std::fs::create_dir_all(dir).map_err(at(dir))?;
    let lock = dir.join(format!(".{name}.lock"));
    let held = crate::util::open_rw(&lock, true).map_err(at(&lock))?;
    held.lock().map_err(at(&lock))?;
    let text = match crate::util::read_to_string(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        read => read.map_err(at(file))?,
    };
    let text =
        with_scalar(&text, path, key, value).ok_or_else(|| format!("{}: cannot set `{key}` there", file.display()))?;
    crate::util::write_atomic(file, text.as_bytes()).map_err(at(file))
}

/// `name: {k: v, …}` at `indent` as a block: the header and a line per
/// key. `None` unless it is a one-line flow mapping of scalars.
fn unfold(line: &str, name: &str, indent: &str) -> Option<Vec<String>> {
    use serde_yaml_ng::Value;
    let value = line.strip_prefix(indent)?.strip_prefix(name)?.strip_prefix(':')?.trim();
    let close = value.rfind('}')?;
    let comment = value[close + 1..].trim();
    let map: serde_yaml_ng::Mapping = serde_yaml_ng::from_str(&value[..=close]).ok()?;
    let scalar = |v: &Value| -> Option<String> {
        matches!(v, Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_))
            .then(|| serde_yaml_ng::to_string(v).ok().map(|t| t.trim_end().to_string()))?
            .filter(|t| !t.contains('\n'))
    };
    let header = if comment.is_empty() { format!("{indent}{name}:") } else { format!("{indent}{name}:  {comment}") };
    let mut lines = vec![header];
    for (k, v) in &map {
        lines.push(format!("{indent}  {}: {}", scalar(k)?, scalar(v)?));
    }
    Some(lines)
}

/// The lines of `text` and the block of the nested mappings `path` in them: first line, end and
/// indent. A missing mapping is added, an inline one unfolded ([`unfold`]). `None` when neither
/// works.
fn block(text: &str, path: &[&str]) -> Option<(Vec<String>, usize, usize, String)> {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let (mut from, mut end, mut indent) = (0, lines.len(), String::new());
    let header = |l: &str, name: &str, indent: &str| {
        l.strip_prefix(indent).and_then(|r| r.strip_prefix(name)).and_then(|r| r.strip_prefix(':')).map(|r| {
            let r = r.trim();
            r.is_empty() || r.starts_with('#')
        })
    };
    let deeper = |l: &str, indent: &str| l.trim().is_empty() || l.starts_with(&format!("{indent} "));
    for name in path {
        let found = key_line(&lines, from..end, &indent, &[name]);
        if let Some(at) = found
            && header(&lines[at], name, &indent) != Some(true)
        {
            let block = unfold(&lines[at], name, &indent)?;
            end += block.len() - 1;
            lines.splice(at..=at, block);
        }
        match found {
            Some(at) => {
                let sub_end = (at + 1..end).find(|&i| !deeper(&lines[i], &indent)).unwrap_or(end);
                let child =
                    lines[at + 1..sub_end].iter().find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'));
                let child = child.map_or(format!("{indent}  "), |l| l[..l.len() - l.trim_start().len()].to_string());
                (from, end, indent) = (at + 1, sub_end, child);
            }
            None => {
                lines.insert(end, format!("{indent}{name}:"));
                (from, end, indent) = (end + 1, end + 1, format!("{indent}  "));
            }
        }
    }
    while end > from && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    Some((lines, from, end, indent))
}

fn joined(lines: &[String], like: &str) -> String {
    let end = if like.contains("\r\n") { "\r\n" } else { "\n" };
    lines.iter().flat_map(|line| [line.as_str(), end]).collect()
}

fn key_line(lines: &[String], mut within: std::ops::Range<usize>, indent: &str, keys: &[&str]) -> Option<usize> {
    let sets = |rest: &str| keys.iter().any(|k| rest.strip_prefix(k).is_some_and(|r| r.starts_with(':')));
    within.find(|&i| lines[i].strip_prefix(indent).is_some_and(sets))
}

/// `text` with `key: value` under the nested mappings `path`, replacing
/// the key's line if there is one.
fn with_scalar(text: &str, path: &[&str], key: &str, value: &str) -> Option<String> {
    if value.contains('\n') {
        return None;
    }
    let (mut lines, from, end, indent) = block(text, path)?;
    let line = format!("{indent}{key}: {value}");
    match key_line(&lines, from..end, &indent, &[key]) {
        Some(i) => lines[i] = line,
        None => lines.insert(end, line),
    }
    Some(joined(&lines, text))
}

/// `text` with `item` in the flow list of `key` (or `key+`) under the mappings `path`. A missing
/// mapping or list is added, the list as `key+` so it extends what other layers set. `None` when
/// the key is not a one-line `[…]` list, or a mapping on the path is inline.
fn with_listed(text: &str, path: &[&str], key: &str, item: &str) -> Option<String> {
    let (mut lines, from, end, indent) = block(text, path)?;
    let found = key_line(&lines, from..end, &indent, &[key, &format!("{key}+")]);
    match found {
        Some(i) => {
            let line = &lines[i];
            // not one in the comment beside a block list
            let open = line.find('[').filter(|open| line[..*open].trim_end().ends_with(':'))?;
            let close = open + line[open..].find(']')?;
            let listed = line[open + 1..close].split(',').map(str::trim).any(|c| c == item);
            if !listed {
                let sep = if line[open + 1..close].trim().is_empty() { "" } else { ", " };
                lines[i] = format!("{}{sep}{item}{}", line[..close].trim_end(), &line[close..]);
            }
        }
        None => lines.insert(end, format!("{indent}{key}+: [{item}]")),
    }
    Some(joined(&lines, text))
}

area! {
    pub struct WatchConfig {
        pub poll_ms: u64 = 100,
        /// Quiet time after a change, so that a save in several writes counts once.
        pub settle_ms: u64 = 120,
    }
}

named_enum! {
    /// `compile.snapshots`. A closed set, as it goes into the command that latexmk runs.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
    #[serde(rename_all = "lowercase")]
    pub enum Snapshots {
        #[default]
        Day => "day",
        Minute => "minute",
        Off => "off",
    }
}

area! {
    pub struct CompileConfig {
        /// `auto`, `latexmk`, `arara`, `tectonic`, `make`, `l3build`, `engine` or `satex`. `auto` takes arara
        /// directives, then `Tectonic.toml`, then `latexmkrc`, then satex's own build for LaTeX and the engine for
        /// plain TeX.
        #[serde(serialize_with = "user_only")]
        pub system: String = "auto".into(),
        /// Runs what project files ask for (latexmkrc, arara lines, xindy styles) in every folder, as `--trust`
        /// does for one.
        #[serde(serialize_with = "user_only")]
        pub trust: bool = false,
        pub explain: bool = true,
        pub lint: bool = true,
        /// Off, `satex compile` returns with the PDF and a detached process analyzes for the next call.
        pub wait: bool = false,
        /// Most engine passes of the `satex` build.
        #[serde(serialize_with = "bound")]
        pub passes: u32 = 4,
        /// Keeps a pdfTeX with the format loaded, waiting on a named pipe under `.satex-build` for the next build.
        /// It serves only builds in the clock minute it started in.
        pub warm: bool = true,
        /// Saved engine states a later build resumes from (Linux on x86-64, `crates/cli/src/cli/snap.rs`). `day`: a
        /// resumed pass may show an older `\time` within the same day. `minute` or `off`.
        pub snapshots: Snapshots = Snapshots::Day,
        #[serde(serialize_with = "user_only")]
        pub snapshot_hours: u32 = 8,
        /// 0 takes snapshots only at `.aux` files and `\input`s.
        pub snapshot_lines: usize = 500,
        /// CPU milliseconds after which the next line takes a snapshot, whatever `snapshot_lines` says. 0 for lines alone.
        pub snapshot_ms: u64 = 1000,
        /// Past it the snapshot that saves the least CPU time ends.
        #[serde(serialize_with = "user_only")]
        pub snapshot_holders: usize = 64,
        /// Share of the RAM all snapshots may take together.
        #[serde(serialize_with = "user_only")]
        pub snapshot_memory: f64 = 0.25,
        /// `minute` or `day`: how long an unchanged build counts as up to date. `day` assumes only `\today` reads
        /// the clock.
        pub clock: String = "minute".into(),
        /// Extracts memoize's externs between passes, without shell escape, Perl or Python.
        pub memoize: bool = true,
        /// TikZ pictures from which a pdfLaTeX build loads memoize on its own. 0 never.
        pub memoize_pictures: usize = 5,
        /// Preamble formats in the cache: past it those one build alone made go first, then the longest unused.
        #[serde(serialize_with = "user_size")]
        pub format_size: bytesize::ByteSize = bytesize::ByteSize::gib(1),
        /// Days a preamble format stays unused. 0 for no limit.
        #[serde(serialize_with = "user_only")]
        pub format_days: u32 = 30,
        /// A watch skips the rebuild after an edit pdfTeX cannot see, such as inside a comment.
        pub skip: bool = true,
        /// Seconds a build asked for by a page may run. 0 for no limit.
        #[serde(serialize_with = "user_only")]
        pub timeout: u32 = 600,
        /// Seconds a preview's TeX run may take. 0 for no limit.
        #[serde(serialize_with = "user_only")]
        pub preview_timeout: u32 = 120,
        /// Seconds one dump of a preamble format may take. 0 for no limit.
        #[serde(serialize_with = "user_only")]
        pub format_timeout: u32 = 120,
        #[serde(serialize_with = "user_size")]
        pub max_request: bytesize::ByteSize = bytesize::ByteSize::mib(256),
        /// `none`, `auto` (the system's opener) or a program.
        #[serde(serialize_with = "user_only")]
        pub viewer: String = "none".into(),
    }
}

area! {
    /// `stream:` in `satex.yaml`, see [`crate::analysis::machine::streaming`].
    pub struct StreamConfig {
        pub enabled: bool = true,
        pub after_ms: u64 = 1000,
        pub every_ms: u64 = 2000,
        /// After a hand-on that took `t`, the next waits `t * (100 - share) / share`.
        pub share_percent: u8 = 5,
        /// Also shows uncertain early findings, and shows them when piped.
        pub command_line: bool = false,
    }
}

area! {
    pub struct LspConfig {
        #[serde(serialize_with = "user_only")]
        pub port: Option<u16> = None,
        #[serde(serialize_with = "user_only")]
        pub host: String = "127.0.0.1".into(),
        pub debounce_ms: u64 = 100,
        /// Longest run slice before the editor's requests are answered from the last finished run.
        pub pause_ms: u64 = 10,
        /// Longest a waiting request (completion, hover, rename and the like) waits for the engine. 0 waits
        /// forever.
        pub answer_ms: u64 = 600,
        /// Publishes findings marked provisional while the build's fixpoint is still open.
        pub provisional: bool = true,
        /// Only for runs that took at least this long.
        pub provisional_after_ms: u64 = 2000,
        /// Rows per `satex/typesetRows` message. 0 sends all in one.
        pub rows_per_message: usize = 256,
        /// How often the server checks that its editor still runs, so it does not outlive it. 0 never.
        pub client_check_ms: u64 = 2000,
        /// How often an idle server looks for changed files. 0 relies on the client.
        pub files_check_ms: u64 = 2000,
        /// Time an idle server computes hovers ahead. 0 none.
        pub ahead_ms: u64 = 2_000,
        /// Commands tried per opened file to learn their arguments. 0 none.
        pub probe_names: usize = 32,
        pub probe_ms: u64 = 3_000,
    }
}

/// `type_plugins:` in `satex.yaml`, see [`crate::lsp::plugins`].
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct TypePlugins {
    pub keys: KeysPlugin,
    pub units: UnitsPlugin,
    pub color: ColorPlugin,
    pub language: LanguagePlugin,
    pub listing: Switch,
    pub environment: Switch,
    pub table: Switch,
    pub image: Switch,
    pub float: Switch,
    pub tikz: TikzPlugin,
    pub forest: Switch,
    pub glossary: Switch,
    pub bibliography: Switch,
    pub index: Switch,
    pub theorem: Switch,
    pub labels: Switch,
    pub savebox: Switch,
    pub history: HistoryPlugin,
    pub pretty: PrettyPlugin,
    pub overlay: Switch,
    pub frame: Switch,
    pub page: Switch,
    pub font: FontPlugin,
    pub tagging: Switch,
    pub information: Switch,
    pub class: Switch,
    pub comment_edit: Switch,
    pub whitespace_edit: Switch,
    pub typing: TypingPlugin,
}

area! {
    pub struct TypingPlugin {
        pub enabled: bool = true,
        pub pause_ms: u64 = 400,
    }
}

area! {
    /// `l3build:` in `satex.yaml`, see [`crate::plugins::l3build`]. Empty values keep what the bundle's files say.
    pub struct L3buildConfig {
        pub enabled: bool = true,
        /// Build files looked for, in this order, here and in the folders above.
        pub files: Vec<String> = vec!["build.lua".into()],
        /// Lua files read after the build file, as with `l3build --config`.
        pub config: Vec<String> = Vec::new(),
        pub module: Option<String> = None,
        pub tests: Vec<String> = vec!["*.lvt".into(), "*.pvt".into()],
        pub engines: Vec<String> = Vec::new(),
        /// Also analyzes the regression tests.
        pub checks: bool = false,
        /// Past it only the build file's plain assignments are read. 0 for no limit.
        #[serde(serialize_with = "user_only")]
        pub seconds: u32 = 10,
    }
}

area! {
    pub struct HistoryPlugin {
        pub enabled: bool = true,
        pub entries: usize = 50,
    }
}

area! {
    pub struct PrettyPlugin {
        pub enabled: bool = false,
        pub width: usize = 60,
        pub lines: usize = 4,
    }
}

area! {
    pub struct Switch {
        pub enabled: bool = true,
    }
}

area! {
    pub struct KeysPlugin {
        pub enabled: bool = true,
        pub family_continue: bool = true,
    }
}

area! {
    pub struct UnitsPlugin {
        pub enabled: bool = true,
        pub units: Vec<String> = ["pt", "mm", "cm", "in", "bp"].map(String::from).to_vec(),
        pub decimals: u8 = 2,
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct FontPlugin {
    pub enabled: bool,
    pub sizes: Vec<String>,
    /// A name, then the pdfLaTeX package, the fontspec font name and optionally `sans`. An empty entry hides the
    /// font for that engine.
    pub fonts: BTreeMap<String, Vec<String>>,
}

impl Default for FontPlugin {
    fn default() -> Self {
        let fonts = [
            ("EB Garamond", &["ebgaramond", "EB Garamond"][..]),
            ("Fira Sans", &["FiraSans", "Fira Sans", "sans"]),
            ("Kp Fonts", &["kpfonts", ""]),
            ("Latin Modern", &["lmodern", "Latin Modern Roman"]),
            ("Libertinus", &["libertinus", "Libertinus Serif"]),
            ("Noto Serif", &["noto-serif", "Noto Serif"]),
            ("Source Serif", &["sourceserifpro", "Source Serif Pro"]),
            ("STIX Two", &["stix2", "STIX Two Text"]),
            ("TeX Gyre Heros", &["tgheros", "TeX Gyre Heros", "sans"]),
            ("TeX Gyre Pagella", &["tgpagella", "TeX Gyre Pagella"]),
            ("TeX Gyre Termes", &["tgtermes", "TeX Gyre Termes"]),
            ("XCharter", &["XCharter", "XCharter"]),
        ];
        Self {
            enabled: true,
            sizes: strs(&["10pt", "11pt", "12pt"]),
            fonts: fonts.iter().map(|(k, v)| (k.to_string(), strs(v))).collect(),
        }
    }
}

area! {
    pub struct ColorPlugin {
        pub enabled: bool = true,
        pub swatches: bool = true,
        pub name: String = "mycolor".into(),
    }
}

area! {
    pub struct LanguagePlugin {
        pub enabled: bool = true,
        /// Program that lists minted's languages with `-L lexers`. Empty uses a built-in list.
        #[serde(serialize_with = "user_only")]
        pub pygmentize: String = "pygmentize".into(),
    }
}

area! {
    pub struct TikzPlugin {
        pub enabled: bool = true,
        pub grid: f64 = 0.5,
        pub spacing: f64 = 2.0,
        pub relative: bool = false,
    }
}

area! {
    pub struct SliceConfig {
        /// Keeps only what the target depends on, not what `\begin{document}` and the `.aux` file alone read.
        pub trim: bool = true,
        /// Puts local files into the slice as `filecontents*` and replaces graphics by `example-image`, so it
        /// compiles in an empty folder.
        pub standalone: bool = true,
    }
}

area! {
    pub struct TemplatesConfig {
        #[serde(serialize_with = "user_only")]
        pub fetch: bool = true,
        pub refresh_days: u32 = 7,
        #[serde(serialize_with = "bound_or_none")]
        pub timeout: u32 = 20,
        /// Most an archive may unpack to.
        #[serde(serialize_with = "size_or_none")]
        pub max_bytes: bytesize::ByteSize = bytesize::ByteSize::mib(50),
        #[serde(serialize_with = "bound")]
        pub max_files: usize = 2000,
    }
}

area! {
    pub struct UpdatesConfig {
        /// Off, only the cache and `file://` sources are read.
        #[serde(serialize_with = "user_only")]
        pub fetch: bool = false,
        /// `{name}` is the package.
        #[serde(serialize_with = "user_only")]
        pub index: String = "https://ctan.org/json/2.0/pkg/{name}".into(),
        /// Tried in order. `{install}` and `{path}` are the record's `install` and `ctan.path`.
        #[serde(serialize_with = "user_only")]
        pub archives: Vec<String> = vec![
                    "https://mirrors.ctan.org/install{install}".into(),
                    "https://mirrors.ctan.org{path}.zip".into(),
                ],
        pub changes: bool = false,
        /// Past this age a package is never reported as current.
        pub refresh_days: u32 = 1,
        #[serde(serialize_with = "bound_or_none")]
        pub timeout: u32 = 20,
        #[serde(serialize_with = "size_or_none")]
        pub max_bytes: bytesize::ByteSize = bytesize::ByteSize::mib(50),
        #[serde(serialize_with = "bound")]
        pub max_files: usize = 5000,
    }
}

area! {
    /// `package_clones:` in `satex.yaml`, read by `satex query clones` (the rule's settings are `lints.clones`). A
    /// command, a brace and a run of text are one token each.
    pub struct PackageClones {
        pub files: Vec<String> = ["sty", "cls", "def", "tex", "ldf", "cfg", "clo", "tikz", "bbx", "cbx", "lbx", "dtx"]
                    .map(|e| format!("*.{e}"))
                    .to_vec(),
        pub folders: Vec<String> = vec!["tex".into()],
        pub ignore: Vec<String> = vec!["**/latex-dev/**".into()],
        pub min_tokens: usize = 60,
        pub similarity: f64 = 0.8,
        pub max_changed: f64 = 0.3,
        /// Below this share of 256-token windows that differ in more than values, a stretch counts as a table of
        /// data (font shapes, character lists) and is skipped.
        pub min_variety: f64 = 0.3,
        /// Tokens hashed to find candidates.
        pub seed: usize = 12,
        /// One hash per this many windows is kept. Runs of `seed + window - 1` equal tokens are always found.
        pub window: usize = 13,
        pub partners: usize = 32,
        /// Commands that define the name after them, which a copy may rename.
        pub definers: String = r"\\(\w*@)?(\w*def|g?let|futurelet|(re)?new\w*|provide\w*|(New|Renew|Provide|Declare)\w*|\w+_(g?set|new)\w*:\w*)".into(),
        pub within: bool = false,
        /// Packages sharing this part of the larger one count as one family.
        pub family_share: f64 = 0.5,
        pub rows: usize = 20,
        /// 0 uses `limits.threads`, or half the cores.
        #[serde(serialize_with = "user_only")]
        pub jobs: usize = 0,
    }
}

area! {
    /// `playground:` in `satex.yaml`. The analysis ignores it, so changing it starts no new run.
    pub struct PlaygroundConfig {
        pub lenses: bool = false,
        pub widget_marks: bool = true,
        pub theme: String = "site".into(),
        pub font: String = String::new(),
        pub font_size: u8 = 14,
        pub wrap: bool = false,
        pub line_numbers: bool = true,
        pub check_delay: u32 = 400,
        pub compile_after: u32 = 1000,
        /// For `satex gui`, which does not wait for the analysis before a build. 0 waits.
        pub compile_rest: u32 = 0,
        pub type_mode: bool = true,
        pub tint_macro: String = String::new(),
        pub tint_argument: String = String::new(),
        pub tint_moved: String = String::new(),
        pub complete_while_typing: bool = true,
        /// Editor edits build at once while builds stay fast, instead of after `compile_after`.
        pub live_editor: bool = true,
        /// Actions: a command to toggle around the selection, `math`, `env:NAME`, a template with `#1`, `rename`,
        /// `menu`, `compile`, `references`, `files` or `search`.
        pub shortcuts: BTreeMap<String, String> = [
                    ("Mod-b", "textbf"),
                    ("Mod-i", "textit"),
                    ("Mod-u", "underline"),
                    ("Mod-e", "emph"),
                    ("Mod-m", "math"),
                    ("Mod-s", "compile"),
                    ("Mod-p", "files"),
                    ("Mod-Shift-f", "search"),
                    ("F2", "rename"),
                    ("Shift-F10", "menu"),
                ]
                .into_iter()
                .map(|(k, c)| (k.into(), c.into()))
                .collect(),
        pub typeset_layers: Vec<String> = vec!["maybe".into()],
        /// `width`, `page` or `actual`.
        pub pdf_zoom: String = "actual".into(),
        pub tips: bool = true,
        /// `\(`, `$` or `auto`, the one the document uses most.
        pub math_inline: String = "\\(".into(),
        pub smart_scripts: bool = true,
        /// Breaks echoed text as TeX does (`satex/break`).
        pub tex_breaks: bool = false,
        /// Breaks a line typed past `conventions.lines.length`, never inside math, options or comments.
        pub smart_wrap: bool = true,
    }
}

/// `docs:` in `satex.yaml`, see [`crate::plugins::docs`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DocsConfig {
    pub source_root: String,
    pub doc_root: String,
    pub extensions: Vec<String>,
    /// The commands (with their backslash) with which a manual reads another file.
    pub reads: Vec<String>,
    pub depth: usize,
    /// How many lines after an `ltxdoc` anchor its usage line may stand.
    pub usage_lines: usize,
    /// More environments of a manual whose body is an example of use, besides those that what the manual loads
    /// defines to show their body as it is.
    pub example_environments: Vec<String>,
    /// The most lines an example of use may have. A longer one is left out.
    pub example_lines: usize,
    /// The commands (without their backslash) that announce the documentation of a command or environment, as `\DescribeMacro{\x}` does.
    pub describe: Vec<String>,
    /// The `ltxdoc` environments that document a command's code, `macro` in `\begin{macro}{\x}`.
    pub ltxdoc_environments: Vec<String>,
    /// The environments whose argument is a command or environment and its usage, `\begin{command}{\x\marg{a}}` (beamer's manual).
    pub usage_environments: Vec<String>,
    /// The `l3doc` environments that document a function or variable.
    pub l3doc_environments: Vec<String>,
    /// The environments that declare a command by its name without the backslash, its arguments inside, `\begin{declcs}{x} \M{a}\end{declcs}`.
    pub declare_environments: Vec<String>,
    /// The environments that document one name and its usage in two groups, `\begin{docCommand}{x}{\marg{a}}` (tcolorbox's documentation library), with what they document: `command`, `environment` or `key`.
    pub named_environments: BTreeMap<String, String>,
    /// The environments whose body is a verbatim usage line, `|\titleformat{<command>}|` or `|label=<commands>|` (enumitem, titlesec), the prose after them.
    pub usage_blocks: Vec<String>,
    /// The headings, outermost first, and list items (without their backslash) whose label is one command they document, `\subsection{\cs{x}}`.
    pub labels: Vec<String>,
    /// The commands (without their backslash) that document a key, with the group that names it: `\showkeyexplain{hat}` 1,
    /// `\subkeyexplain{hat}{hat ribbon}` 2. An optional argument before the groups is the key's path.
    pub key_commands: BTreeMap<String, usize>,
    /// The environments that declare what the prose after them documents, KOMA-Script's `\begin{Declaration}`.
    pub declaration_environments: Vec<String>,
    /// The commands in such a declaration that name what it documents, with its kind: `option`, `command` or `environment`.
    pub declaration_commands: BTreeMap<String, String>,
    /// The first header cells of tables that document one option or key per row, its prose in the last cell (fancyqr).
    pub option_tables: Vec<String>,
    /// The commands (without their backslash) that declare an option in a documented source's code: the comment
    /// paragraph above its code block documents it (`\DeclareOption{a4paper}` in classes.dtx).
    pub option_declarers: Vec<String>,
    /// Comment lines starting with one of these (after `%`) are no documentation: editors' fold markers.
    pub comment_markers: Vec<String>,
    /// The manuals of the engine's primitives, first: folders of the TeX installation's root.
    pub engine_manuals: Vec<String>,
    /// Also read the package's own `.sty` comments. Not supported yet: it changes nothing.
    pub inline: bool,
}

impl Default for DocsConfig {
    fn default() -> DocsConfig {
        DocsConfig {
            source_root: "source".into(),
            doc_root: "doc".into(),
            extensions: strs(&["dtx", "tex", "satex-docs"]),
            reads: strs(&["\\DocInput", "\\DocInclude", "\\input", "\\include"]),
            depth: 3,
            usage_lines: 12,
            example_environments: Vec::new(),
            example_lines: 20,
            describe: strs(&["DescribeMacro", "DescribeEnv", "DescribeOption", "cmditem"]),
            usage_environments: strs(&["command", "environment", "key", "stylekey"]),
            ltxdoc_environments: strs(&["macro"]),
            l3doc_environments: strs(&["function", "variable"]),
            declare_environments: strs(&["declcs"]),
            named_environments: texts(&[
                ("docCommand", "command"),
                ("docEnvironment", "environment"),
                ("docKey", "key"),
            ]),
            usage_blocks: strs(&["desc"]),
            labels: strs(&["item", "section", "subsection", "subsubsection"]),
            key_commands: [("showkeyexplain", 1), ("subkeyexplain", 2), ("keyexplain", 1)]
                .map(|(a, b)| (a.to_string(), b))
                .into(),
            declaration_environments: strs(&["Declaration"]),
            declaration_commands: texts(&[
                ("Option", "option"),
                ("OptionVName", "option"),
                ("OptionValue", "option"),
                ("Macro", "command"),
                ("Environment", "environment"),
            ]),
            option_tables: strs(&["Option", "Key"]),
            option_declarers: strs(&["DeclareOption", "DeclareBoolOption", "DeclareStringOption"]),
            comment_markers: strs(&["#region", "#endregion", "region", "endregion", "{{{", "}}}"]),
            engine_manuals: strs(&["doc/pdftex/manual", "doc/etex/base", "doc/plain/texbytopic"]),
            inline: false,
        }
    }
}

/// `clock:` in `satex.yaml`: what `\year`, `\month`, `\day`, `\time` and
/// `\pdfcreationdate` hold (tex.web § 241). `now` is the analysis time,
/// `unknown` leaves the date unknown, and an ISO date-time
/// (`2026-09-29`, `2026-09-29T14:30`, `2026-09-29T14:30:00+02:00`) pins it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Clock {
    #[default]
    Now,
    Unknown,
    At(time::OffsetDateTime),
}

thread_local! {
    /// What `now` is on this thread: set for the length of a build, and by tests.
    pub static NOW: std::cell::Cell<Option<time::OffsetDateTime>> = const { std::cell::Cell::new(None) };
}

impl Clock {
    pub fn resolve(self) -> Option<time::OffsetDateTime> {
        let now = || time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
        match self {
            Clock::Now => Some(NOW.get().unwrap_or_else(now)),
            Clock::Unknown => None,
            Clock::At(at) => Some(at),
        }
    }

    /// `YYYY-MM-DD`, then an optional `THH:MM[:SS]`, then an optional `Z`
    /// or `±HH:MM`. The run's own zone otherwise.
    fn parse(text: &str) -> Option<time::OffsetDateTime> {
        fn digits<T: std::str::FromStr>(text: &str, width: usize) -> Option<T> {
            (text.len() == width && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok()).flatten()
        }
        let (date, rest) = text.split_at_checked(10)?;
        let mut fields = date.split('-');
        let mut int = |width: usize| -> Option<i32> { digits(fields.next()?, width) };
        let (year, month, day) = (int(4)?, int(2)?, int(2)?);
        if fields.next().is_some() {
            return None;
        }
        let month = time::Month::try_from(u8::try_from(month).ok()?).ok()?;
        let date = time::Date::from_calendar_date(year, month, u8::try_from(day).ok()?).ok()?;
        let (mut hour, mut minute, mut second) = (0u8, 0u8, 0u8);
        let mut rest = rest;
        if let Some(clock) = rest.strip_prefix('T').or_else(|| rest.strip_prefix(' ')) {
            let end = clock.find(['Z', '+', '-']).unwrap_or(clock.len());
            let mut parts = clock[..end].split(':');
            let mut part = || parts.next().and_then(|p| digits(p, 2));
            hour = part()?;
            minute = part()?;
            second = part().unwrap_or(0);
            rest = &clock[end..];
        }
        let time = time::Time::from_hms(hour, minute, second).ok()?;
        let offset = match rest {
            "" => time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC),
            "Z" => time::UtcOffset::UTC,
            zone => {
                let behind = zone.strip_prefix('-');
                let (h, m) = behind.or_else(|| zone.strip_prefix('+'))?.split_once(':')?;
                let sign = if behind.is_some() { -1 } else { 1 };
                time::UtcOffset::from_hms(sign * digits::<i8>(h, 2)?, sign * digits::<i8>(m, 2)?, 0).ok()?
            }
        };
        Some(date.with_time(time).assume_offset(offset))
    }
}

impl std::fmt::Display for Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Clock::Now => f.write_str("now"),
            Clock::Unknown => f.write_str("unknown"),
            Clock::At(at) => {
                let (h, m, _) = at.offset().as_hms();
                write!(
                    f,
                    "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{:02}:{:02}",
                    at.year(),
                    u8::from(at.month()),
                    at.day(),
                    at.hour(),
                    at.minute(),
                    at.second(),
                    if at.offset().is_negative() { '-' } else { '+' },
                    h.abs(),
                    m.abs()
                )
            }
        }
    }
}

impl Serialize for Clock {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl std::str::FromStr for Clock {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        match text.trim() {
            "now" => Ok(Clock::Now),
            "unknown" => Ok(Clock::Unknown),
            at => Clock::parse(at)
                .map(Clock::At)
                .ok_or_else(|| format!("clock: `{at}` is not `now`, `unknown` or an ISO date-time")),
        }
    }
}

impl<'de> Deserialize<'de> for Clock {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

named_enum! {
    /// How the engine was started with respect to `\write18` (TeX Live manual).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
    #[serde(rename_all = "lowercase")]
    pub enum ShellEscape {
        /// `--no-shell-escape`: nothing runs.
        None => "none",
        /// `--shell-restricted`: only the programs the installation's
        /// `shell_escape_commands` names (`kpsewhich -var-value`).
        #[default]
        Restricted => "restricted",
        /// `--shell-escape`: anything runs.
        Full => "full",
    }
}

impl ShellEscape {
    pub fn level(self) -> i64 {
        match self {
            ShellEscape::None => 0,
            ShellEscape::Full => 1,
            ShellEscape::Restricted => 2,
        }
    }
}

named_enum! {
    /// The engine's `-interaction` option (tex.web § 73).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
    #[serde(rename_all = "lowercase")]
    pub enum Interaction {
        Batchmode => "batchmode",
        #[default]
        Nonstopmode => "nonstopmode",
        Scrollmode => "scrollmode",
        Errorstopmode => "errorstopmode",
    }
}

area! {
    /// `cache.index:` in `satex.yaml`. A package cache holds the state a
    /// package leaves when it is loaded right after `\documentclass{class}`.
    /// A document that loads it in the same state starts from the cache.
    pub struct CacheIndex {
        /// Packages `satex cache build` prepares. Empty takes those that runs found costly, else the most loaded
        /// ones.
        pub packages: Vec<String> = Vec::new(),
        /// Prepared first while `packages` is empty.
        pub common: Vec<String> = Vec::new(),
        /// Empty means the engine in use.
        pub engines: Vec<Engine> = Vec::new(),
        pub class: String = "article".into(),
        pub auto: bool = true,
        /// `satex cache build --refresh`.
        #[serde(skip)]
        pub refresh: bool = false,
        /// Set during `satex cache build`, which stores even when `auto` is off.
        #[serde(skip)]
        pub building: bool = false,
        /// The background builder takes no build lock, so a foreground run never waits on it.
        #[serde(skip)]
        pub background: bool = false,
        pub most_loaded: usize = 200,
    }
}

impl Config {
    /// What pruning keeps of the cache directory after a store: `limits.cache_size`
    /// (none for the background builder, which must never evict a cache documents
    /// use to fit one of its own) and `cache.keep_versions`.
    pub fn eviction(&self) -> crate::caches::format::Keep {
        let bytes = if self.cache.index.background { 0 } else { self.limits.cache_size.as_u64() };
        crate::caches::format::Keep { bytes, versions: self.cache.keep_versions }
    }
}

/// `conventions:` in `satex.yaml`: what SaTeX takes for granted about how
/// TeX is written, each a choice a project can change.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Conventions {
    /// What makes a name internal, a package's own and not its interface:
    /// regexes on the name without its backslash. Internal names are left
    /// out of listings, completion and the public-name lints.
    pub internal: Vec<String>,
    /// Commands besides those satex finds in the kernel whose next control
    /// sequence (or braced word) is the name they define, as the package files on disk are
    /// read for what they define. `X end`: `X` also defines `end` + that name.
    pub definers: Vec<String>,
    /// What each letter after the `:` of an expl3 name says of its argument (interface3,
    /// "Function and variable names"): offered when such a name is typed.
    pub signatures: std::collections::BTreeMap<String, String>,
    /// The character the typeset view shows for a math font slot, keyed `family * 256 + slot`
    /// (0 OT1, 1 OML, 2 OMS, 3 OMX, 14 msam, 15 msbm: the AMS fonts take whatever family is free, the
    /// run renames theirs): what `fontmath.ltx`'s and the AMS packages' `\DeclareMathSymbol`s draw there.
    pub math_symbols: std::collections::BTreeMap<u32, char>,
    pub ties: Ties,
    pub quotes: Quotes,
    pub units: Units,
    pub lengths: Lengths,
    pub lines: Lines,
    pub tables: Tables,
    pub math: MathConventions,
    pub csname: Csname,
    pub fonts: Fonts,
    pub writing: Writing,
    /// Primitives LaTeX has a command for (chktex's `Primitives`), with it.
    pub alternatives: BTreeMap<String, String>,
    pub completion: Completion,
}

type BTreeMap<K, V> = std::collections::BTreeMap<K, V>;

fn strs(all: &[&str]) -> Vec<String> {
    all.iter().map(|s| s.to_string()).collect()
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(String::from).collect()
}

fn texts(all: &[(&str, &str)]) -> BTreeMap<String, String> {
    all.iter().map(|&(k, v)| (k.to_string(), v.to_string())).collect()
}

fn pairs<V: Clone>(all: &[(&str, V)]) -> BTreeMap<String, V> {
    all.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

area! {
    /// Where a tie belongs (chktex's `Linker` and the warnings beside it).
    #[derive(PartialEq)]
    pub struct Ties {
        /// Commands a tie belongs in front of.
        pub before: Vec<String> = strs(&[r"\ref", r"\pageref", r"\eqref", r"\cite", r"\citep"]),
        /// References that set the name before the number themselves, and
        /// citations that print words of the sentence: an author, a title, a year.
        pub naming: Vec<String> = strs(&[
            r"\cref", r"\Cref", r"\crefrange", r"\Crefrange", r"\cpageref", r"\Cpageref", r"\autoref",
            r"\vref", r"\Vref", r"\vrefrange", r"\nameref", r"\Nameref",
            r"\citeauthor", r"\Citeauthor", r"\textcite", r"\Textcite", r"\citetitle", r"\Citetitle",
            r"\citeyear", r"\citedate", r"\citet", r"\Citet", r"\citealt", r"\Citealt", r"\citealp", r"\Citealp",
        ]),
        /// Commands no space goes in front of, beside `\label`.
        pub unspaced: Vec<String> = strs(&[r"\index"]),
        /// Footnote commands, which no space goes in front of either.
        pub footnote: Vec<String> = strs(&[r"\footnote", r"\footnotemark"]),
        /// What sets a hard space.
        pub hard: Vec<String> = strs(&["~", r"\nobreakspace"]),
        /// Abbreviations whose period ends no sentence, whatever follows.
        pub abbreviations: Vec<String> = strs(&["Dr.", "Prof.", "Mr.", "Mrs.", "Ms."]),
        /// References that set the number alone, where the run kept no text to tell.
        pub bare: Vec<String> = strs(&[r"\ref"]),
        /// References a word must stand before, one of them tied, to name their kind in this document
        /// (convention `tied-word-names-reference`).
        pub learned: usize = 2,
    }
}

area! {
    #[derive(PartialEq)]
    pub struct Quotes {
        /// babel's names of the languages that quote with `` and ''.
        pub english: Vec<String> = strs(&["english", "american", "USenglish", "canadian", "british", "UKenglish", "australian", "newzealand"]),
        /// babel's names of the languages that open a quotation with `„` and close it with what English opens with.
        pub low: Vec<String> = strs(&["german", "ngerman", "austrian", "naustrian", "czech", "slovak", "bulgarian", "icelandic", "slovene"]),
        /// Packages that set the language in force.
        pub languages: Vec<String> = strs(&["babel", "polyglossia"]),
        /// Quote characters in a row that make a ligature worth a thin space.
        pub ligature: usize = 3,
    }
}

area! {
    #[derive(PartialEq)]
    pub struct Lengths {
        /// The unit a written length takes where the text shows no convention of its own
        /// (a TikZ coordinate, a column width, a margin): cm, mm, pt, in or bp.
        pub unit: String = "cm".into(),
        /// The decimals such a length is written with.
        pub decimals: u8 = 1,
    }
}

area! {
    #[derive(PartialEq)]
    pub struct Lines {
        /// The longest line in characters; 0 takes the document's own habit (its wrapped lines),
        /// else 80.
        pub length: usize = 0,
    }
}

area! {
    #[derive(PartialEq)]
    pub struct Units {
        /// The siunitx command a quantity is written with.
        pub quantity: String = "qty".into(),
        /// Its name before siunitx 3, used where only that is defined.
        pub legacy: String = "SI".into(),
        /// SI prefixes with siunitx's macro (SI brochure, table 7).
        pub prefixes: BTreeMap<String, String> = texts(&[
            ("da", r"\deca"), ("q", r"\quecto"), ("r", r"\ronto"), ("y", r"\yocto"), ("z", r"\zepto"),
            ("a", r"\atto"), ("f", r"\femto"), ("p", r"\pico"), ("n", r"\nano"), ("u", r"\micro"),
            ("\u{b5}", r"\micro"), ("\u{3bc}", r"\micro"), ("m", r"\milli"), ("c", r"\centi"), ("d", r"\deci"),
            ("h", r"\hecto"), ("k", r"\kilo"), ("M", r"\mega"), ("G", r"\giga"), ("T", r"\tera"), ("P", r"\peta"),
            ("E", r"\exa"), ("Z", r"\zetta"), ("Y", r"\yotta"), ("R", r"\ronna"), ("Q", r"\quetta"),
        ]),
        /// Unit symbols with siunitx's macro (SI brochure, tables 1-4, § 4.1), or as written where it has none. Every
        /// rule on units reads this list.
        pub symbols: BTreeMap<String, String> = texts(&[
            ("m", r"\metre"), ("g", r"\gram"), ("s", r"\second"), ("A", r"\ampere"), ("K", r"\kelvin"),
            ("mol", r"\mole"), ("cd", r"\candela"), ("Hz", r"\hertz"), ("N", r"\newton"), ("Pa", r"\pascal"),
            ("J", r"\joule"), ("W", r"\watt"), ("C", r"\coulomb"), ("V", r"\volt"), ("F", r"\farad"),
            ("S", r"\siemens"), ("Wb", r"\weber"), ("T", r"\tesla"), ("H", r"\henry"), ("lm", r"\lumen"),
            ("lx", r"\lux"), ("Bq", r"\becquerel"), ("Gy", r"\gray"), ("Sv", r"\sievert"), ("kat", r"\katal"),
            ("rad", r"\radian"), ("sr", r"\steradian"), ("min", r"\minute"), ("h", r"\hour"), ("d", r"\day"),
            ("t", r"\tonne"), ("L", r"\litre"), ("l", r"\litre"), ("eV", r"\electronvolt"), ("Da", r"\dalton"),
            ("Np", r"\neper"), ("B", r"\bel"), ("ha", r"\hectare"), ("bar", r"\bar"), ("\u{2126}", r"\ohm"),
            ("\u{3a9}", r"\ohm"), ("%", r"\percent"), ("\u{b0}", r"\degree"), ("\u{b0}C", r"\degreeCelsius"),
            ("\u{2103}", r"\degreeCelsius"), ("\u{b0}F", r"\degree F"), ("\u{2109}", r"\degree F"), ("\u{b0}K", r"\degree K"),
            ("\u{2032}", r"\arcminute"), ("\u{2033}", r"\arcsecond"), ("\u{2030}", r"\text{\textperthousand}"),
            ("\u{c5}", r"\text{\AA}"), ("\u{212b}", r"\text{\AA}"), ("bit", r"\bit"), ("Bit", "Bit"),
            ("KiB", r"\kibi\byte"), ("MiB", r"\mebi\byte"), ("GiB", r"\gibi\byte"), ("TiB", r"\tebi\byte"),
            ("Wh", "Wh"), ("dBm", "dBm"), ("ppm", "ppm"), ("fps", "fps"), ("px", "px"),
        ]),
        /// Symbols no prefix goes in front of.
        pub unprefixed: Vec<String> = strs(&[
            "min", "h", "d", "ha", "%", "\u{b0}", "\u{b0}C", "\u{2103}", "\u{b0}F", "\u{2109}", "\u{b0}K", "\u{2032}", "\u{2033}",
            "\u{2030}", "\u{c5}", "\u{212b}", "KiB", "MiB", "GiB", "TiB", "dBm", "ppm", "fps", "px",
        ]),
        /// Digits from which a number before `s` is a plural (`1980s`), not seconds.
        pub plural: usize = 3,
    }
}

area! {
    #[derive(PartialEq)]
    pub struct Tables {
        /// Environments read as tables, with the arguments before the column specification.
        pub environments: BTreeMap<String, usize> =
            pairs(&[("tabular", 0), ("tabular*", 1), ("tabularx", 1), ("longtable", 0), ("array", 0)]),
        /// Longest unit after a number in a cell.
        pub unit_length: usize = 6,
        /// Numbers a column needs to count as one of numbers.
        pub numbers: usize = 2,
        /// Commands whose rule across a table booktabs replaces. One that comes down to them counts too.
        pub plain_rules: Vec<String> = strs(&[r"\hline"]),
    }
}

area! {
    #[derive(PartialEq)]
    pub struct MathConventions {
        /// Commands that say whether a display line is numbered.
        pub tags: Vec<String> = strs(&["notag", "nonumber", "tag"]),
        /// Commands that set a math accent.
        pub accents: Vec<String> = strs(&["mathaccent", "Umathaccent"]),
        /// Source tokens one file is lexed for.
        pub lexemes: usize = 400_000,
        /// How far from a formula its delimiter is looked for.
        pub near: usize = 400,
        /// How far past a display the sentence's punctuation is looked for.
        pub after: usize = 24,
        /// The inline delimiters satex writes around math: `\\(`, `$`, or `auto`: `$` without a
        /// LaTeX kernel (no `\\(` defined) or in a file that uses `$` and no `\\(`, else `\\(`.
        pub inline: String = "auto".into(),
    }
}

area! {
    /// What replaces a `\csname` doing each job, the first one defined.
    #[derive(PartialEq)]
    pub struct Csname {
        pub r#use: Vec<String> = strs(&["csuse", "@nameuse"]),
        pub def: Vec<String> = strs(&["csdef", "@namedef"]),
        pub gdef: Vec<String> = strs(&["csgdef"]),
        pub edef: Vec<String> = strs(&["csedef"]),
        pub xdef: Vec<String> = strs(&["csxdef"]),
        pub r#let: Vec<String> = strs(&["cslet"]),
        pub let_to: Vec<String> = strs(&["letcs"]),
        pub test: Vec<String> = strs(&["ifcsundef", "@ifundefined"]),
    }
}

area! {
    #[derive(PartialEq)]
    pub struct Fonts {
        /// The kernel's roman family, which a font package replaces.
        pub roman: String = "cmr".into(),
        /// Macros naming the shapes LaTeX gives a slanted face.
        pub slanted: Vec<String> = strs(&["itdefault", "sldefault"]),
    }
}

area! {
    /// How the LaTeX a widget writes reads the document's own.
    #[derive(PartialEq)]
    pub struct Writing {
        /// Text that is the whole body of a document's command without arguments is written as that command.
        pub macros: bool = false,
        /// Characters a written call must have for a note when it then stands twice, to extract it.
        pub repeat_min: usize = 16,
    }
}

area! {
    #[derive(PartialEq)]
    pub struct Completion {
        /// Items one answer lists: commands, and the packages, files, labels or citations found.
        pub shown: usize = 300,
        /// Items, best first, whose signature the probe reads where the listing gives none.
        pub signatures: usize = 4,
        /// Levels below a directory key that are listed.
        pub key_depth: usize = 3,
        /// Installed files whose identification is read.
        pub identified: usize = 400,
        /// Calls of a command its hover shows.
        pub calls: usize = 4,
        /// Names of packages not loaded yet one completion offers, below those in scope, loading the package when taken.
        pub unloaded: usize = 20,
        /// Names of yours whose package the installation's index does not tell, with the package to load: commands
        /// with their `\`, environments without. Used only where that package is installed.
        pub unloaded_seed: BTreeMap<String, String> = BTreeMap::new(),
        /// Letters typed before names of packages not loaded are offered.
        pub unloaded_min: usize = 3,
        /// A math-only command completed in text is set in math (`conventions.math.inline`), the caret inside.
        pub wrap_math: bool = true,
        /// Environments whose body is math, where completion ranks math commands first.
        pub math_environments: Vec<String> = strs(&["equation", "align", "gather", "multline", "flalign", "alignat", "eqnarray", "math", "displaymath", "dmath"]),
        /// Characters of an undocumented body its hover shows as what it expands to.
        pub body: usize = 80,
        /// Commands authors type most, most first: among names equally close to what is typed and used equally
        /// often in the document, these lead (`\textb` takes `\textbf` before `\textbackslash`). A seed: the
        /// document's own uses rank before it.
        pub common: Vec<String> = strs(&["textbf", "emph", "textit", "section", "subsection", "label", "ref", "cite", "begin", "end", "item", "includegraphics", "caption", "centering", "usepackage", "footnote", "url", "href", "frac", "sqrt", "sum", "int", "alpha", "beta", "mathbf", "mathrm", "texttt", "textsc", "newcommand", "hline", "vspace", "hspace", "noindent", "paragraph", "chapter", "subsubsection", "eqref", "cref", "left", "right", "textcolor", "figure", "table", "tabular", "itemize", "enumerate", "equation", "align", "tikzpicture", "minipage", "center", "description", "setlength", "setcounter", "geometry"]),
        /// Commands whose argument is a name to pick from a list.
        pub pick: Vec<String> = strs(&["begin", "end", "usepackage", "documentclass", "ref", "cref", "cite"]),
        /// Environments whose arguments no run shows (`tabularx` reads them with its body), with how many.
        pub environment_arguments: BTreeMap<String, u8> = pairs(&[
            ("tabularx", 2),
        ]),
        /// Rank of each kind of command, lowest first.
        pub tiers: Tiers = Tiers::default(),
    }
}

area! {
    #[derive(PartialEq)]
    pub struct Tiers {
        pub document: u8 = 0,
        pub package: u8 = 1,
        pub primitive: u8 = 2,
        pub internal: u8 = 3,
    }
}

impl Conventions {
    pub fn is_internal(&self, name: &str) -> bool {
        static COMPILED: std::sync::Mutex<Vec<(String, Option<regex::Regex>)>> = std::sync::Mutex::new(Vec::new());
        let mut compiled = crate::util::lock(&COMPILED);
        self.internal.iter().any(|pattern| {
            let at = match compiled.iter().position(|(p, _)| p == pattern) {
                Some(at) => at,
                None => {
                    let read = regex::Regex::new(pattern);
                    if let Err(e) = &read {
                        warn(format!("satex: conventions.internal `{pattern}` ignored: {e}"));
                    }
                    compiled.push((pattern.clone(), read.ok()));
                    compiled.len() - 1
                }
            };
            compiled[at].1.as_ref().is_some_and(|r| r.is_match(name))
        })
    }
}

/// [`Conventions::math_symbols`]'s default: every slot of cmr, cmmi, cmsy, cmex, msam and msbm
/// (`scripts/gen-math-symbols.py` writes the file from the kernel's `\DeclareMathSymbol`s and
/// unicode-math's table).
pub fn default_math_symbols() -> std::collections::BTreeMap<u32, char> {
    include_str!("math_symbols.txt")
        .lines()
        .filter_map(|l| {
            let (key, c) = l.split_once(' ')?;
            Some((u32::from_str_radix(key, 16).ok()?, char::from_u32(u32::from_str_radix(c, 16).ok()?)?))
        })
        .collect()
}

impl Default for Conventions {
    fn default() -> Conventions {
        let signatures = [
            ("N", "one token, usually a control sequence"),
            ("n", "a braced token list, taken as it is"),
            ("V", "the value of a variable, given by its name"),
            ("v", "the value of a variable whose name is built as with \\csname"),
            ("o", "a token list expanded once"),
            ("e", "a token list expanded fully, # kept"),
            ("x", "a token list expanded fully, as \\edef does"),
            ("f", "a token list expanded until the first unexpandable token"),
            ("c", "a control sequence name, built as with \\csname"),
            ("p", "a parameter text, such as #1#2"),
            ("T", "code run when the test is true"),
            ("F", "code run when the test is false"),
            ("w", "an argument read to a delimiter of its own"),
            ("D", "do not use: a primitive's wrapper"),
        ];
        Conventions {
            internal: vec!["@".into(), "^__".into(), "_.*:".into()],
            // ltcmd's definers (usrguide, "Creating document commands and environments"): the kernel never calls
            // them itself, so no run of a document without them shows them, and `\lipsum` or `\tblr` were not known
            definers: [
                "NewDocumentEnvironment",
                "RenewDocumentEnvironment",
                "ProvideDocumentEnvironment",
                "DeclareDocumentEnvironment",
            ]
            .into_iter()
            .flat_map(|d| [d.to_string(), format!("{d} end")])
            .chain(
                ["New", "Renew", "Provide", "Declare"]
                    .into_iter()
                    .flat_map(|d| [format!("{d}DocumentCommand"), format!("{d}ExpandableDocumentCommand")]),
            )
            .collect(),
            math_symbols: default_math_symbols(),
            signatures: signatures.into_iter().map(|(k, v)| (k.into(), v.into())).collect(),
            ties: Ties::default(),
            quotes: Quotes::default(),
            units: Units::default(),
            lengths: Lengths::default(),
            lines: Lines::default(),
            tables: Tables::default(),
            math: MathConventions::default(),
            csname: Csname::default(),
            fonts: Fonts::default(),
            writing: Writing::default(),
            alternatives: texts(&[
                ("above", r"`\frac`"),
                ("advance", r"`\addtocounter` or `\addtolength`"),
                ("chardef", r"`\newcommand`"),
                ("copy", r"`\usebox`"),
                ("count", r"`\newcounter` and `\value`"),
                ("countdef", r"`\newcounter`"),
                ("cr", r"`\\`"),
                ("crcr", r"`\\`"),
                ("csname", r"`\@nameuse`"),
                ("dimen", r"`\newlength`"),
                ("dimendef", r"`\newlength`"),
                ("divide", r"`\setlength` with calc"),
                ("font", r"`\newfont` or `\selectfont`"),
                ("hskip", r"`\hspace`"),
                ("vskip", r"`\vspace`"),
                ("openout", r"`\newwrite`"),
                ("over", r"`\frac`"),
            ]),
            completion: Completion::default(),
        }
    }
}

area! {
    pub struct Load {
        pub packages: bool = true,
        pub classes: bool = true,
        pub inputs: bool = true,
        pub format: bool = true,
        pub skip: Vec<String> = Vec::new(),
        /// Classes and packages loaded before the file, as a beamer theme expects beamer.
        pub expect: Vec<String> = Vec::new(),
        /// Derives `expect` from the file's own code, and the engine of a document that names none from its runs.
        pub expect_detect: bool = true,
        /// Class a file without a document around it is read under. Empty reads it by itself.
        pub alone: String = "article".into(),
        /// Build tool of a package whose code is not read.
        pub tools: std::collections::BTreeMap<String, crate::plugins::tool::Tool> = crate::plugins::tool::Tool::assumed(),
        /// Only a prefilter for folder scans: a file that is named or loaded is read whatever its ending.
        pub tex_extensions: Vec<String> = [TEX, "ltx", "latex", "tikz", "pgf", "rnw"].map(String::from).to_vec(),
        /// The file docstrip makes of a `.dtx` that is read. Empty reads the `.dtx` as written.
        pub product: String = String::new(),
        /// `.ins` files whose products may be read.
        pub unpack: Vec<PathBuf> = Vec::new(),
        /// Reads files of an earlier build from disk. Off, they count as absent.
        pub build_files: bool = false,
        pub build_extensions: Vec<String> = [
                    "aux",
                    "toc",
                    "lof",
                    "lot",
                    "loa",
                    "lol",
                    "out",
                    "bbl",
                    "bcf",
                    "run.xml",
                    "blg",
                    "glo",
                    "gls",
                    "glg",
                    "acn",
                    "acr",
                    "alg",
                    "ist",
                    "idx",
                    "ind",
                    "ilg",
                    "nlo",
                    "nls",
                    "slnc",
                    "brf",
                    "nav",
                    "snm",
                    "vrb",
                    "fls",
                    "fdb_latexmk",
                    "xdy",
                    "log",
                ]
                .map(String::from)
                .to_vec(),
    }
}

impl Load {
    /// Whether `path` is a file a build writes: one of `build_extensions`
    /// named after a `.tex` file the build ran or `\include`d
    /// (`\jobname.aux`, `chapter.aux`). A `.gls` without one is a source.
    pub fn is_build_file(&self, path: &std::path::Path) -> bool {
        let name = path.to_string_lossy();
        self.build_extensions.iter().any(|e| {
            name.strip_suffix(e.as_str()).and_then(|stem| stem.strip_suffix('.')).is_some_and(|stem| {
                let tex = std::path::PathBuf::from(format!("{stem}.tex"));
                tex.is_file() || crate::project::overlay::holds(&tex)
            })
        })
    }

    /// Whether `path` is named after a `.tex` file the build ran or `\include`d, whatever comes after that
    /// name: a file a package writes for the next run (pdfcomment's `\jobname.upa`).
    pub fn named_after_source(&self, path: &std::path::Path) -> bool {
        let name = path.to_string_lossy();
        let file = name.rfind(['/', '\\']).map_or(0, |i| i + 1);
        name[file..].match_indices('.').any(|(dot, _)| {
            let tex = std::path::PathBuf::from(format!("{}.tex", &name[..file + dot]));
            dot > 0 && &name[file + dot..] != ".tex" && (tex.is_file() || crate::project::overlay::holds(&tex))
        })
    }
}

/// `texlive:` in `satex.yaml`: the installation to use instead of detecting
/// one, and the TeX Live releases `texlive-compat` checks the document against.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Texlive {
    /// The folder that holds one folder per release, such as `/usr/local/texlive`. Set it if SaTeX does not find
    /// your TeX Live.
    #[serde(serialize_with = "user_only")]
    pub root: Option<PathBuf>,
    /// The release to run your document against, if several are installed.
    pub year: Option<u32>,
    /// The oldest release your document has to work with, as `--texlive 2020..`. Without `min`, `max` and `years`
    /// the check is off.
    pub min: Option<u16>,
    /// The newest such release. Unset or `latest` means the newest one in the version database.
    #[serde(deserialize_with = "year_or_latest")]
    pub max: Option<u16>,
    /// Exactly these releases, instead of `min` and `max`.
    pub years: Vec<u16>,
    /// Also checks internal names (`\@...`, `\__...`), for package authors.
    pub private: bool,
    /// Other files a `texlive-name-clash` finding names.
    pub clash_files: usize,
}

impl Default for Texlive {
    fn default() -> Self {
        Self { root: None, year: None, min: None, max: None, years: Vec::new(), private: false, clash_files: 3 }
    }
}

pub type Wanted<'a> = (Option<u16>, Option<u16>, &'a [u16]);

impl Texlive {
    pub fn wanted(&self) -> Result<Option<Wanted<'_>>, String> {
        match (self.min.is_some() || self.max.is_some(), self.years.is_empty()) {
            (true, false) => Err("texlive: give `years` or `min`/`max`, not both".into()),
            (false, true) => Ok(None),
            _ => Ok(Some((self.min, self.max, &self.years))),
        }
    }

    /// Takes `--texlive`: `2019..2026`, `2020..`, `..2022`, `2019,2022` or `2025`.
    pub fn restrict(&mut self, range: &str) -> Result<(), String> {
        let year = |s: &str| match s.trim() {
            "" | "latest" => Ok(None),
            y => y.parse().map(Some).map_err(|_| format!("--texlive {range}: `{y}` is no year")),
        };
        (self.min, self.max, self.years) = match range.split_once("..") {
            Some((lo, hi)) => (year(lo)?, year(hi)?, Vec::new()),
            None => (
                None,
                None,
                range
                    .split(',')
                    .map(|y| year(y)?.ok_or_else(|| format!("--texlive {range}: empty year")))
                    .collect::<Result<_, _>>()?,
            ),
        };
        Ok(())
    }
}

/// `max: latest` or a year.
fn year_or_latest<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u16>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Bound {
        Year(u16),
        Word(String),
    }
    match Option::<Bound>::deserialize(d)? {
        None => Ok(None),
        Some(Bound::Year(y)) => Ok(Some(y)),
        Some(Bound::Word(w)) if w == "latest" => Ok(None),
        Some(Bound::Word(w)) => Err(serde::de::Error::custom(format!("`{w}` is no year: give one or `latest`"))),
    }
}

area! {
    pub struct Texmf {
        #[serde(serialize_with = "user_only")]
        pub roots: Vec<PathBuf> = Vec::new(),
        /// A tree laid out like `texmf-dist`, searched after `roots`. Without `roots` it is the whole installation.
        #[serde(serialize_with = "user_only")]
        pub bundle: Option<PathBuf> = None,
        pub kpsewhich: bool = true,
        /// Searching well-known system paths. Off, with `kpsewhich: false`, behaves as on a machine without TeX.
        pub fallback: bool = true,
        /// Download of missing packages into satex's cache, each checked by SHA-512.
        #[serde(serialize_with = "user_only")]
        pub missing: Consent = Consent::Ask,
        #[serde(serialize_with = "user_only")]
        pub packages: PackageSource = PackageSource::Installed,
        /// An `https://` address or a `file://` folder laid out like `tlnet`.
        #[serde(serialize_with = "user_only")]
        pub repository: String = "https://mirrors.ctan.org/systems/texlive/tlnet".into(),
    }
}

named_enum! {
    /// `texmf.packages`: which TeX files a run reads.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
    #[serde(rename_all = "lowercase")]
    pub enum PackageSource {
        #[default]
        Installed => "installed",
        Downloaded => "downloaded",
    }
}

area! {
    pub struct Archive {
        #[serde(serialize_with = "exact_size")]
        pub max_size: bytesize::ByteSize = bytesize::ByteSize::mib(512),
        pub max_files: usize = 20_000,
        #[serde(serialize_with = "exact_size")]
        pub max_file: bytesize::ByteSize = bytesize::ByteSize::mib(128),
    }
}

area! {
    pub struct Cache {
        pub enabled: bool = true,
        #[serde(serialize_with = "user_only")]
        pub dir: Option<PathBuf> = None,
        #[serde(default)]
        pub rebuild: bool = false,
        /// Other satex versions whose caches pruning keeps. CI sets 0.
        #[serde(serialize_with = "user_only")]
        pub keep_versions: usize = 4,
        /// Off, a run without a cached kernel goes on without it and ends incomplete. Off in the browser, where a
        /// build takes minutes.
        pub kernel_build: bool = !cfg!(target_os = "emscripten"),
        #[serde(default)]
        pub index: CacheIndex = CacheIndex::default(),
        /// A line start this close to a package's end is a checkpoint, as the last command may read past the end
        /// (`\color` ends in `\ignorespaces`).
        pub tail: usize = 256,
        /// Keeps each document's analysis. A rerun with unchanged files and settings executes nothing.
        pub document: bool = true,
        /// Keeps what trial calls found for later runs that bind the same names alike.
        pub answers: bool = false,
        /// A rerun takes over the last run's rest once its state matches it.
        pub rejoin: bool = true,
        /// Most vertices a rerun's state may have to rejoin a run that numbered them otherwise. 0 never.
        pub rejoin_apart: u32 = 50_000,
        /// Fewest steps left to skip for which a run looks for a rejoin, as comparing states costs too. The
        /// language server and `--watch` always look.
        pub rejoin_steps: u64 = 1 << 19,
        /// Experimental: caches `\input` files like packages. Their text is not set, so `query typeset` and
        /// typographic lints miss it.
        pub files: bool = false,
        /// Preparing caches in a low-priority background process.
        #[serde(serialize_with = "user_only")]
        pub background: Consent = Consent::Ask,
    }
}

named_enum! {
    /// Whether satex may do what costs time or the network: `cache.background`, `texmf.missing`.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
    #[serde(rename_all = "lowercase")]
    pub enum Consent {
        #[default]
        Ask => "ask",
        Yes => "yes",
        No => "no",
    }
}

area! {
    pub struct AnalysisConfig {
        /// Places where all paths are joined into one. A `command` is matched by its meaning, so `\document` is
        /// `\begin{document}`. A `hook` is the name of a LaTeX hook. Add one if paths stay apart and the run is
        /// slow. Each join is reported as `paths-joined-at`.
        pub join_paths_at: Vec<JoinPoint> = vec![JoinPoint { command: Some("\\document".into()), hook: None }],
        /// Assumes your document compiles, so a path on which a package or the kernel raises an error is dropped,
        /// but never the last one. Errors caused by your own text are still reported. `false` keeps every path.
        pub assume_compiles: bool = true,
        /// Assumes a package closes the groups it opens. `false` keeps paths apart that differ only in open groups.
        pub assume_packages_close_groups: bool = true,
        /// Assumes the build sees the same environment variables as this machine. `false` makes them unknown, for a
        /// document built elsewhere.
        pub assume_environment: bool = true,
        /// Assumes pages break only where a command forces it, such as `\newpage`. `false` also follows a break
        /// wherever a page may be full, which is slower.
        pub assume_forced_page_breaks: bool = true,
        /// While a page is put together, follows only one arm of a conditional SaTeX cannot decide. `false` follows
        /// both.
        pub assume_page_one_arm: bool = true,
        /// Assumes that every position saved with `\pdfsavepos` is the middle of the page, so a test of positions
        /// takes one arm (`position-assumed`). `false` reads a position as any number.
        pub assume_positions: bool = true,
        /// Assumes a random number a package draws while loading is the middle of its range, as such numbers are
        /// only used as ids (`random-assumed`). `false` reads it as any number.
        pub assume_package_random: bool = true,
        /// Assumes that wrapping a message for the log (expl3's `\iow_wrap:nnnN`) has no other effect. `false`
        /// follows the wrapping, one path per way to break the text.
        pub assume_messages_output_only: bool = true,
        /// Assumes that `\catcode` of a character SaTeX does not know changes letters or other characters only,
        /// never `\ { } % $ & # ^ _` or the space (`unknown-char-catcode`). `false` considers every character.
        pub assume_unknown_char_catcode: bool = true,
        /// Assumes that a call which keeps splitting on unknown values does what earlier calls of the same macro
        /// did, and raises no error (`call-learned-effect`). `false` runs every call.
        pub assume_call_learned_effect: bool = true,
        /// Assumes an expl3 variable of unknown value still holds its kind of value, such as a floating point
        /// number for `\l_x_fp` (`variable-kind-shape`). `false` allows any text.
        pub assume_variable_kind_shape: bool = true,
        /// Knows how many digits the size of a project file has, so that `\file_if_exist:nTF` takes one arm.
        /// `false` only knows that the file is not empty.
        pub file_size_digits: bool = true,
    }
}

/// One entry of `analysis.join_paths_at`: a command, matched by the meaning
/// it has when the run starts it, or an lthooks hook, when it is used.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct JoinPoint {
    pub command: Option<String>,
    pub hook: Option<String>,
}

area! {
    pub struct Gaps {
        pub log: bool = true,
        pub report: bool = true,
        /// Default: `gaps.ndjson` in the cache folder.
        #[serde(serialize_with = "user_only")]
        pub file: Option<PathBuf> = None,
    }
}

/// What a stubbed macro leaves behind (`stubs.<name>.result`, and the
/// values of `sets`). Each names the narrowest element of the lattice of
/// unknown text that is sound for the macro.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum StubResult {
    /// `nothing`, `box`, `number`, `dimen` or `text`.
    Plain(StubKind),
    /// `{ number: [lo, hi] }`: typed digits in that range.
    Number { number: [i64; 2] },
    /// `{ text: <class> }`: unknown text of a `TextClass`, one of `digits`,
    /// `number`, `dimension`, `cs-free`, `any`.
    Text { text: String },
    /// `{ box: { width: [lo, hi], height: [lo, hi], depth: [lo, hi] } }`:
    /// a box of unknown size within bounds. A bound is a number of `pt`, a
    /// dimension such as `2cm`, or a length register such as `\linewidth`.
    Box {
        #[serde(rename = "box")]
        bounds: BoxBounds,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StubKind {
    Nothing,
    Box,
    /// Typed digits over the whole range of a TeX integer.
    Number,
    /// A dimension as text: a number and unit letters.
    Dimen,
    Text,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BoxBounds {
    #[serde(default)]
    pub width: Option<[String; 2]>,
    #[serde(default)]
    pub height: Option<[String; 2]>,
    #[serde(default)]
    pub depth: Option<[String; 2]>,
}

/// `sets` of a stub: names that become unknown, or, with a type, names that
/// become a macro holding that unknown text.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum StubSets {
    Names(Vec<String>),
    /// `null` makes the name unknown.
    Typed(std::collections::BTreeMap<String, Option<StubResult>>),
}

impl Default for StubSets {
    fn default() -> Self {
        StubSets::Names(Vec::new())
    }
}

/// `stubs.<name>` in `satex.yaml`: an effect summary standing in for a macro
/// whose internals satex does not follow. Reads its arguments, then leaves
/// `result` and makes the names in `sets` unknown. Said once per name as an
/// `assumption`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Stub {
    /// The arguments, one letter each: `s` a star, `o` an optional `[..]`,
    /// `m` a mandatory argument.
    #[serde(default)]
    pub args: Option<String>,
    /// Instead of `args`: read up to this delimiter, which is consumed.
    #[serde(default)]
    pub until: Option<String>,
    pub result: StubResult,
    /// Names the macro assigns.
    #[serde(default)]
    pub sets: StubSets,
}

area! {
    pub struct Config {
        #[serde(skip)]
        pub source: Option<PathBuf> = None,
        #[serde(skip)]
        pub given: std::sync::Arc<crate::project::origins::Given> = Default::default(),
        /// These settings without any project's `satex.yaml`, where one is in effect.
        #[serde(skip)]
        pub user: Option<std::sync::Arc<Config>> = None,
        /// The untrusted folder whose `satex.yaml` last gave a `profiles` block. It may not raise a limit.
        #[serde(skip)]
        pub foreign: Option<PathBuf> = None,
        pub load: Load = Load::default(),
        pub search_paths: Vec<PathBuf> = Vec::new(),
        /// Search path fallbacks, after the environment and the project's build files.
        pub paths: PathsConfig = PathsConfig::default(),
        pub texlive: Texlive = Texlive::default(),
        pub texmf: Texmf = Texmf::default(),
        pub cache: Cache = Cache::default(),
        #[serde(serialize_with = "bound")]
        pub archive: Archive = Archive::default(),
        /// A preamble read as the project's format, as `mylatexformat` dumps one.
        #[serde(default)]
        pub preload: Option<PathBuf> = None,
        #[serde(default)]
        pub pretex: String = String::new(),
        #[serde(serialize_with = "bound")]
        pub limits: Limits = Limits::default(),
        pub stubs: std::collections::BTreeMap<String, Stub> = std::collections::BTreeMap::new(),
        pub plugins: PluginSwitches = PluginSwitches::default(),
        /// Macros, such as `today`, expanded when a value is reported.
        pub expand_in_reports: Vec<String> = Vec::new(),
        /// Adds to or overrides the primitives `primitive-tex-command` reports and what it suggests.
        pub latex_alternatives: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new(),
        /// Arguments for `$VISUAL` or `$EDITOR` by program name, with `{file}` and `{line}`.
        #[serde(serialize_with = "user_only")]
        pub editors: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new(),
        pub gaps: Gaps = Gaps::default(),
        pub analysis: AnalysisConfig = AnalysisConfig::default(),
        /// Unset: what the build files ask for, else `restricted`.
        pub shell_escape: Option<ShellEscape> = None,
        #[serde(default)]
        pub interaction: Interaction = Interaction::Nonstopmode,
        /// The line typed at each prompt in `scrollmode` and `errorstopmode`. Empty: unknown.
        #[serde(default)]
        pub answer: String = String::new(),
        #[serde(default)]
        pub clock: Clock = Clock::Now,
        pub engine: Option<Engine> = None,
        /// Detected from the source when unset.
        pub kernel: Option<crate::plugins::Kernel> = None,
        pub provider: Option<crate::plugins::Provider> = None,
        pub platform: Option<crate::plugins::Platform> = None,
        pub output: Option<crate::plugins::Output> = None,
        pub at_letter: bool = false,
        #[serde(default)]
        pub lint_off: Vec<String> = [Code::AnalysisImprecision, Code::AssertionProved].map(|c| c.to_string()).into(),
        #[serde(default)]
        pub project: Project = Project::default(),
        #[serde(default)]
        pub lints: Lints = Lints::default(),
        #[serde(default)]
        pub conventions: Conventions = Conventions::default(),
        /// Always `Some` once analysis starts ([`Config::apply_profile`]).
        #[serde(default)]
        pub profile: Option<Profile> = None,
        #[serde(default)]
        pub profiles: Profiles = Profiles::default(),
        /// 1 files, 2 token counts, 3 expansions.
        #[serde(default)]
        pub verbose: u8 = 0,
        pub trace: bool = false,
        /// Each trace event carries the abstract state of its step.
        #[serde(default)]
        pub trace_state: bool = false,
        /// Record no events while a package or kernel file is read.
        #[serde(default)]
        pub trace_document_only: bool = false,
        /// Lines of the main file whose steps are recorded.
        pub trace_lines: Option<(u32, u32)> = None,
        /// On the first traced line, skip what stands left of this column.
        pub trace_col: u32 = 0,
        /// Trailing part of the path of the file the trace range refers to.
        pub trace_file: Option<String> = None,
        /// On the last traced line, skip what stands right of this column.
        pub trace_end_col: u32 = u32::MAX,
        pub trace_steps: Option<(u64, u64)> = None,
        /// Stops the run at this trace event, so queries see the state there.
        #[serde(default)]
        pub trace_stop: Option<u32> = None,
        pub timings: bool = false,
        pub opaque_conditionals: Vec<String> = Vec::new(),
        /// Arms of a choice inside `\edef` or `\csname` run as paths and join within it (SEMANTICS.md § 14). Off
        /// reruns the command per sequence of arms.
        pub arm_joins: bool = true,
        /// Speed only: a call met again in the same state adds its graph edges in one step
        /// ([`crate::analysis::graph::DependencyGraph::call`]).
        pub call_rows: bool = true,
        /// Speed only: expands concrete calls without the full machine's records and checks, in the kernel build.
        pub fast: bool = true,
        /// Speed only: freed memory stays with the process. Always off in the editor server and playground.
        pub keep_freed: bool = true,
        pub record_arguments: bool = false,
        /// For the dependency file depp writes.
        pub depp: crate::plugins::depp::DeppConfig = Default::default(),
        pub magic: crate::plugins::magic::MagicConfig = Default::default(),
        pub bib: crate::plugins::bib::BibConfig = Default::default(),
        pub lua: crate::plugins::lua::run::LuaConfig = Default::default(),
        #[serde(default)]
        pub lsp: LspConfig = LspConfig::default(),
        #[serde(default)]
        pub stream: StreamConfig = StreamConfig::default(),
        #[serde(default)]
        pub compile: CompileConfig = CompileConfig::default(),
        #[serde(default)]
        pub watch: WatchConfig = WatchConfig::default(),
        #[serde(default)]
        pub docs: DocsConfig = DocsConfig::default(),
        #[serde(default)]
        pub slice: SliceConfig = SliceConfig::default(),
        #[serde(default)]
        pub templates: TemplatesConfig = TemplatesConfig::default(),
        #[serde(default)]
        pub updates: UpdatesConfig = UpdatesConfig::default(),
        #[serde(default)]
        pub package_clones: PackageClones = PackageClones::default(),
        #[serde(default)]
        pub playground: PlaygroundConfig = PlaygroundConfig::default(),
        #[serde(default)]
        pub type_plugins: TypePlugins = TypePlugins::default(),
        pub l3build: L3buildConfig = L3buildConfig::default(),
    }
}

/// Settings that shape a run's report or say where and how long its caches are kept, never its
/// facts: [`Config::analysis_key`] leaves them out. A setting not listed is keyed, so a new one
/// never serves a stale run.
pub const OUTPUT_ONLY: [&str; 6] =
    ["verbose", "timings", "cache.dir", "cache.keep_versions", "cache.background", "limits.cache_size"];

impl Config {
    pub fn analysis_key(&self) -> String {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        for name in OUTPUT_ONLY {
            let (area, field) = name.split_once('.').map_or((None, name), |(area, field)| (Some(area), field));
            let within = match area {
                Some(area) => value.get_mut(area),
                None => Some(&mut value),
            };
            within.and_then(|v| v.as_object_mut()).and_then(|map| map.remove(field));
        }
        value.to_string()
    }
}

impl Serialize for Engine {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        Self::serialize(self, to)
    }
}

/// A setting names an engine by any of its programs ([`Engine::PROGRAMS`]), a cache holds the variant.
impl<'de> Deserialize<'de> for Engine {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if !from.is_human_readable() {
            return Self::deserialize(from);
        }
        let name = String::deserialize(from)?;
        let known = Self::named(&name).map(|(_, engine)| engine);
        known.ok_or_else(|| serde::de::Error::unknown_variant(&name, Self::NAMES))
    }
}

/// A program as a command names it: editors write `XeLaTeX` too, and
/// Windows paths end in `.exe`.
pub fn program_name(program: &str) -> String {
    // options and latexmk's `%O %S` follow the program; a path may hold spaces
    let command: Vec<&str> = program.split_whitespace().take_while(|w| !w.starts_with(['-', '%'])).collect();
    let command = command.join(" ");
    let name = command.trim_matches(['"', '\'']).rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    name.strip_suffix(".exe").map(str::to_string).unwrap_or(name)
}

impl Engine {
    /// The engine a program name drives, such as LuaTeX for `lualatex`.
    pub fn from_program(program: &str) -> Option<Engine> {
        Self::named(program).map(|(_, engine)| engine)
    }

    pub fn named(program: &str) -> Option<(&'static str, Engine)> {
        let name = program_name(program);
        Self::PROGRAMS.iter().find(|(p, _)| *p == name).copied()
    }

    /// The programs a magic comment or a build may name, with the engine each drives. `latex`
    /// and `etex` run pdfTeX writing DVI (TeX Live's `fmtutil.cnf`). `tex` is Knuth's TeX, which
    /// has no format for LaTeX. ConTeXt MkIV runs on LuaTeX and MkXL on LuaMetaTeX, a LuaTeX
    /// derivative (ConTeXt "LMTX" documentation). satex models the LuaTeX primitives for both,
    /// so ConTeXt is experimental. The ConTeXt kernel itself is not interpreted. See
    /// [`crate::plugins::Kernel`].
    pub const PROGRAMS: [(&'static str, Engine); engines::PROGRAMS.len()] = engines::PROGRAMS;

    pub const NAMES: &'static [&'static str] = &{
        let mut names = [""; Self::PROGRAMS.len()];
        let mut i = 0;
        while i < names.len() {
            names[i] = Self::PROGRAMS[i].0;
            i += 1;
        }
        names
    };

    /// The engine whose primitives and rules this one has: every build of LuaTeX is LuaTeX.
    pub fn family(self) -> Engine {
        self.def().build_of.unwrap_or(self)
    }

    /// Whether HarfBuzz is built in, as Lua's `luaharfbuzz`.
    pub fn has_harfbuzz(self) -> bool {
        self.props().lua.as_ref().is_some_and(|lua| lua.harfbuzz)
    }

    /// One of the pTeX family: kanji tokens, JFM fonts, writing directions (ptex-manual.pdf).
    pub fn has_ptex(self) -> bool {
        self.props().japanese
    }

    /// upTeX's internal Unicode, where pTeX keeps kanji in EUC-JP (ptex-guide-en.pdf § 8.1).
    pub fn has_uptex(self) -> bool {
        self.includes(&engines::UPTEX)
    }

    /// The program that starts this engine with the LaTeX format (latexmk manual, "$pdflatex").
    pub fn program(self) -> &'static str {
        self.props().format.program
    }

    /// Whether a program writes DVI rather than PDF: `latex`, `etex`, `amstex` and
    /// `dvilualatex` run pdfTeX or LuaTeX with `\pdfoutput` (`\outputmode`)
    /// zero, and Knuth's `tex` and the pTeX family know no other output.
    pub fn writes_dvi(program: &str) -> bool {
        let name = program_name(program);
        let dvi = |name: &str| Engine::program_named(name).map(|program| program.dvi);
        dvi(&name).or_else(|| dvi(name.strip_suffix("-dev")?)).unwrap_or(false)
    }

    /// ε-TeX's extensions: in every engine but Knuth's TeX, which is
    /// `tex`, and pTeX and upTeX started without them (doc/primitive-facts.md).
    pub fn has_etex(self) -> bool {
        self.includes(&engines::ETEX)
    }

    /// pdfTeX's own `\pdf…` primitives. LuaTeX dropped them for
    /// `\pdfextension` and friends (LuaTeX manual, "Changes from pdfTeX"),
    /// and XeTeX only ever took the position and page-size ones.
    pub fn has_pdftex(self) -> bool {
        self.includes(&engines::PDFTEX)
    }

    /// The Unicode-math `\U…` primitives and the random-number and
    /// `\primitive` extensions XeTeX and LuaTeX share.
    pub fn has_unicode_math(self) -> bool {
        self.props().math_codes != engines::MathCodes::Tex
    }

    pub fn has_luatex(self) -> bool {
        self.includes(&engines::LUATEX)
    }

    pub fn has_xetex(self) -> bool {
        self.includes(&engines::XETEX)
    }

    /// How this engine reads an input file. `tex` and `pdftex` are 8-bit:
    /// they read bytes (tex.web § 232), so a two-byte UTF-8 character is two
    /// character tokens. XeTeX and LuaTeX read UTF-8 characters.
    pub fn encoding(self) -> Encoding {
        self.props().encoding
    }
}

pub use crate::text::Encoding;

named_enum! {
    /// The kind of input a run analyzes. It selects the `profiles.*` block of `satex.yaml` ([`Profile::detect`]).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
    #[serde(rename_all = "lowercase")]
    pub enum Profile {
        Document => "document",
        Package => "package",
        Class => "class",
        Literate => "literate",
        Test => "test",
        Plain => "plain",
    }
}

impl Load {
    pub fn may_be_source(&self, path: &Path) -> bool {
        let known = |e: &std::ffi::OsStr| self.tex_extensions.iter().any(|k| e.eq_ignore_ascii_case(k.as_str()));
        path.extension().is_some_and(known)
    }
}

impl Profile {
    /// What `path`'s extension makes a file, `None` where it says nothing. A `.dtx` says
    /// nothing: it is what each file docstrip makes of it is, or the documentation as written.
    /// [`crate::analysis::machine::Machine::analyze`] reads a main file by this too.
    pub fn of_name(path: Option<&Path>) -> Option<Profile> {
        let path = path?;
        if path.is_package_file() {
            return Some(Profile::Package);
        }
        if path.is_class_file() {
            return Some(Profile::Class);
        }
        match path.extension()?.to_str()? {
            BATCH => Some(Profile::Literate),
            "lvt" | "pvt" => Some(Profile::Test),
            _ => None,
        }
    }

    /// The profile by [`Self::of_name`], else by the code: what its first substantial line declares, else
    /// `document` if `\documentclass` or `\begin{document}` appears outside comments, else `plain`. `\begin`
    /// counts, as a file with environments is LaTeX even if an `\input` file holds its `\documentclass`.
    pub fn detect(path: Option<&Path>, source: &str) -> Profile {
        Self::of_name(path).unwrap_or_else(|| Self::of_code(source))
    }

    pub fn of_code(source: &str) -> Profile {
        // a `filecontents` body is another file: a document may carry its own package above `\documentclass`
        let lines = || {
            let mut carried = false;
            source.lines().map(uncommented).filter(move |line| {
                let within = std::mem::replace(&mut carried, line.contains("\\begin{filecontents"));
                carried |= within && !line.contains("\\end{filecontents");
                !within
            })
        };
        // `\documentstyle{amsppt}` after `\input amstex` (or run by `amstex`) is AMS-TeX, not LaTeX 2.09
        let named = crate::plugins::magic::scan(source)
            .iter()
            .any(|m| m.key.eq_ignore_ascii_case("TeX program") && program_name(&m.value) == "amstex");
        if named || crate::plugins::Kernel::detect(source) == Some(crate::plugins::Kernel::Amstex) {
            return Profile::Plain;
        }
        for line in lines().take(200).map(str::trim).filter(|l| !l.is_empty()) {
            if line.contains("\\ProvidesClass") {
                return Profile::Class;
            }
            if line.contains("\\ProvidesPackage") {
                return Profile::Package;
            }
            if line.contains("\\documentclass") || line.contains("\\documentstyle") {
                return Profile::Document;
            }
        }
        if lines().any(|l| l.contains("\\documentclass") || l.contains("\\begin{document}")) {
            Profile::Document
        } else {
            Profile::Plain
        }
    }
}

fn uncommented(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'%' if !escaped => return &line[..i],
            b'\\' => escaped = !escaped,
            _ => escaped = false,
        }
    }
    line
}

/// `profiles:` in `satex.yaml`: merged over the general settings like any layer.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profiles {
    pub document: serde_yaml_ng::Value,
    pub package: serde_yaml_ng::Value,
    pub class: serde_yaml_ng::Value,
    pub literate: serde_yaml_ng::Value,
    pub test: serde_yaml_ng::Value,
    pub plain: serde_yaml_ng::Value,
}

impl Profiles {
    pub fn get(&self, profile: Profile) -> &serde_yaml_ng::Value {
        match profile {
            Profile::Document => &self.document,
            Profile::Package => &self.package,
            Profile::Class => &self.class,
            Profile::Literate => &self.literate,
            Profile::Test => &self.test,
            Profile::Plain => &self.plain,
        }
    }
}

impl Default for Profiles {
    /// The built-in profile defaults. A package or class is read as its author sees it (`@` is a letter, lints that fit
    /// only a document are off), and no profile changes what the run loads.
    fn default() -> Profiles {
        fn parse(yaml: &str) -> serde_yaml_ng::Value {
            serde_yaml_ng::from_str(yaml).expect("built-in profile default is valid YAML")
        }
        let package = parse(
            "at_letter: true\n\
             lints: {unused-definition: {report_public: false}, clones: {enabled: false}}\n\
             lint_off: [analysis-imprecision, template-setting, unused-label, microtype-available, preamble-cost, \
               comment-marker, primitive-tex-command, unused-package, redundant-package-load, unused-color, \
               unintended-escape, \
               user-pattern, unreferenced-numbered-display, build-shell-escape-missing, \
             build-shell-escape-unneeded, build-engine-mismatch, build-bibliography-disabled, \
             build-bibliography-unneeded, build-missing-custom-dependency, \
             build-unused-custom-dependency, build-command-placeholders, build-engine-options]\n",
        );
        // A batch file is run at a terminal, where docstrip's "Overwrite it? [y/n]" is answered.
        let mut literate = package.clone();
        if let serde_yaml_ng::Value::Mapping(literate) = &mut literate {
            literate.insert("interaction".into(), "errorstopmode".into());
            literate.insert("answer".into(), "y".into());
        }
        Profiles {
            document: serde_yaml_ng::Value::Null,
            package: package.clone(),
            class: package,
            literate,
            test: parse(
                "lints: {clones: {enabled: false}}\n\
                 lint_off: [analysis-imprecision, template-setting, preamble-cost, primitive-tex-command, dead-definition, \
                   build-engine-mismatch, build-engine-options, build-bibliography-unneeded]\n",
            ),
            plain: parse(
                "lint_off: [analysis-imprecision, template-setting, unused-label, microtype-available, hand-set-quantity, math-shift-dollars]\n",
            ),
        }
    }
}

named_enum! {
    /// What makes `satex lint` exit 1 (`lints.fail-on`, `--fail-on`).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
    #[serde(rename_all = "lowercase")]
    pub enum FailOn {
        #[default]
        Error => "error",
        Warning => "warning",
        Incomplete => "incomplete",
        Never => "never",
    }
}

/// `lints:` in `satex.yaml`. Options are spelled with `_` ([`spell_options`] still reads `-`).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct Lints {
    /// What makes `satex lint` exit 1: `error` (an error finding, the default), `warning` (a warning
    /// too), `incomplete` (an error finding or a run that did not read the whole document) or `never`.
    /// A finding that a comment or a `satex.yaml` switched off does not count.
    pub fail_on: FailOn,
    pub unused_definition: UnusedDefinition,
    pub wrong_dash: WrongDash,
    pub user_pattern: UserPattern,
    pub comment_marker: CommentMarker,
    pub build_cost: BuildCost,
    pub microtype_available: MicrotypeAvailable,
    pub ellipsis_dots: EllipsisDots,
    pub abbreviation_space: AbbreviationSpace,
    pub sentence_capital: SentenceCapital,
    pub table_rules: TableRules,
    pub template_setting: TemplateSetting,
    pub low_contrast_color: LowContrastColor,
    pub indistinct_colors: IndistinctColors,
    pub itemize_numbered: ItemizeNumbered,
    pub itemize_described: ItemizeDescribed,
    pub count_mismatch: CountMismatch,
    pub hand_set_ordinal: HandSetOrdinal,
    pub footnote_before_punctuation: FootnoteBeforePunctuation,
    pub package_successor: PackageSuccessor,
    pub clones: Clones,
    pub spelled_out_macro: SpelledOutMacro,
    pub quiet_arguments: QuietArguments,
    pub ignored_request: IgnoredRequest,
    pub foreign_read: ForeignRead,
    pub runnable_write: RunnableWrite,
    /// The rules on the links a document and its bibliography give.
    pub links: LinkRules,
    /// When an editor asks whether a frequent finding is the project's style.
    pub style_prompt: StylePrompt,
    pub early: Early,
}

/// `lints.early:` in `satex.yaml`: the names the early rules take with their standard meaning (assumption
/// `early-standard-names`).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Early {
    /// Shows the findings of rules that need no run before the run ends.
    pub enabled: bool,
    /// Commands, without backslash, that read the file named in their argument. Add your own `\input` wrappers to
    /// this and the lists below.
    pub inputs: Vec<String>,
    /// Environments whose body is verbatim.
    pub verbatim: Vec<String>,
    /// Commands that read verbatim text up to a delimiter, as `\verb` does.
    pub inline_verbatim: Vec<String>,
    /// Commands that define a label.
    pub labels: Vec<String>,
    /// Commands that refer to labels.
    pub references: Vec<String>,
    /// Commands that cite bibliography keys.
    pub citations: Vec<String>,
    /// Commands that name a bibliography file.
    pub bibliographies: Vec<String>,
    /// Commands that load packages.
    pub packages: Vec<String>,
    /// Commands that include a graphics file.
    pub graphics: Vec<String>,
    /// Extensions tried for a graphics file named without one.
    pub graphic_extensions: Vec<String>,
}

impl Default for Early {
    fn default() -> Early {
        Early {
            enabled: true,
            inputs: strs(&["input", "include", "subfile"]),
            verbatim: strs(&["verbatim", "verbatim*", "Verbatim", "lstlisting", "minted", "comment"]),
            inline_verbatim: strs(&["verb", "lstinline", "mintinline"]),
            labels: strs(&["label"]),
            references: strs(&["ref", "eqref", "pageref", "autoref", "nameref", "cref", "Cref", "vref"]),
            citations: strs(&["cite", "citep", "citet", "parencite", "textcite", "autocite", "footcite", "nocite"]),
            bibliographies: strs(&["bibliography", "addbibresource"]),
            packages: strs(&["usepackage", "RequirePackage"]),
            graphics: strs(&["includegraphics", "adjincludegraphics"]),
            graphic_extensions: strs(&["pdf", "png", "jpg", "jpeg", "mps", "eps"]),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct LinkRules {
    /// Whether `dead-link` and `moved-link` ask the hosts. Only the user's own config sets it.
    #[serde(serialize_with = "user_only")]
    pub network: bool,
    /// Whether loopback, private and link-local hosts are asked too. Only the user's own config sets it.
    #[serde(serialize_with = "user_only")]
    pub private_hosts: bool,
    // what the hosts and the lint are put through: only the user's own config sets these
    /// Seconds `satex lint` waits for the answers in all. An editor waits none and shows them
    /// at its next lint.
    #[serde(serialize_with = "user_only")]
    pub wait: u32,
    /// Seconds one request may take.
    #[serde(serialize_with = "user_only")]
    pub timeout: u32,
    /// Requests at once.
    #[serde(serialize_with = "user_only")]
    pub concurrency: usize,
    /// Milliseconds between two requests to one host.
    #[serde(serialize_with = "user_only")]
    pub host_interval_ms: u64,
    /// Days an answer is kept on disk before the link is asked again.
    #[serde(serialize_with = "user_only")]
    pub cache_days: u32,
    /// Redirects followed before a link counts as unreachable.
    #[serde(serialize_with = "user_only")]
    pub redirects: u32,
    /// Where a DOI is resolved: the DOI is appended.
    #[serde(serialize_with = "user_only")]
    pub doi_resolver: String,
    /// Commands, without the backslash, whose first braced argument is a URL.
    pub commands: Vec<String>,
    /// Commands, without the backslash, whose first braced argument is a DOI.
    pub doi_commands: Vec<String>,
    /// Per `eprinttype` (or `archiveprefix`), the URL of an `eprint`: `{id}` is the identifier.
    #[serde(serialize_with = "user_only")]
    pub eprint: std::collections::BTreeMap<String, String>,
}

impl Default for LinkRules {
    fn default() -> LinkRules {
        LinkRules {
            network: false,
            private_hosts: false,
            wait: 30,
            timeout: 10,
            concurrency: 8,
            host_interval_ms: 500,
            cache_days: 7,
            redirects: 5,
            doi_resolver: "https://doi.org/".into(),
            commands: strs(&["url", "href"]),
            doi_commands: strs(&["doi"]),
            eprint: [("arxiv".to_string(), "https://arxiv.org/abs/{id}".to_string())].into(),
        }
    }
}

/// `lints.quiet-arguments:` in `satex.yaml`: commands of yours whose arguments the
/// typographic rules skip, as they do verbatim text, such as a note to yourself. None by
/// default: what the run reads verbatim is skipped without being named.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct QuietArguments {
    /// Command names without the backslash.
    pub commands: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ForeignRead {
    /// Endings of files that projects share: TeX files, bibliographies, images and data tables. Only your own
    /// config sets it, so a document cannot turn the finding off.
    #[serde(serialize_with = "user_only")]
    pub kinds: Vec<String>,
}

impl Default for ForeignRead {
    fn default() -> ForeignRead {
        let kinds = "tex ltx sty cls clo def cfg ldf fd code lua bib bbx cbx lbx bst ist tikz pgf pdf png jpg jpeg eps ps svg \
                     mps csv tsv dat tfm vf pfb otf ttf enc map fmt";
        ForeignRead { kinds: words(kinds) }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct RunnableWrite {
    /// Whole file names. Only your own config sets it.
    #[serde(serialize_with = "user_only")]
    pub names: Vec<String>,
    /// File endings without the dot. Only your own config sets it.
    #[serde(serialize_with = "user_only")]
    pub endings: Vec<String>,
}

impl Default for RunnableWrite {
    fn default() -> RunnableWrite {
        RunnableWrite {
            names: words(
                "latexmkrc .latexmkrc arararc.yaml .arararc.yaml build.lua Makefile makefile GNUmakefile .bashrc \
                 .bash_profile .profile .zshrc .zshenv .vimrc .exrc .envrc",
            ),
            endings: words("sh bash zsh fish bat cmd ps1 vbs exe desktop"),
        }
    }
}

area! {
    pub struct Clones {
        /// Whether the rule looks for repeated blocks at all.
        pub enabled: bool = true,
        /// Tokens two blocks must share, not counting the values that differ. Raise it to see only long
        /// repetitions.
        pub min_tokens: usize = 40,
        /// Source lines a repeated block must have.
        pub min_lines: usize = 1,
        /// Share of tokens that must match. 1 finds only blocks that differ in nothing but values.
        pub similarity: f64 = 0.85,
        /// Most arguments of a suggested macro. TeX allows 9.
        pub max_parameters: usize = 9,
        /// Largest share of a block that may differ, so that two paragraphs or lists with different text do not
        /// count.
        pub max_value_share: f64 = 0.5,
        /// Regexes on names of environments that are not searched.
        pub ignore: Vec<String> = Vec::new(),
        /// Where to search: `body`, `preamble` or `both`.
        pub scope: CloneScope = CloneScope::Both,
        /// How often a block must appear.
        pub min_occurrences: usize = 2,
        /// Tokens that must match exactly to compare two places. Lower it to find shorter blocks.
        pub seed: usize = 8,
        /// Later places each place is compared with.
        pub partners: usize = 32,
        /// Characters a macro must save to be suggested. The repeated text counts as saved, each argument costs
        /// `parameter_cost` per call.
        pub min_saved: usize = 20,
        /// Characters one argument costs at each call.
        pub parameter_cost: usize = 12,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CloneScope {
    Body,
    Preamble,
    Both,
}

area! {
    pub struct TableRules {
        /// Rows with text, header included, a table needs for its rules to matter.
        pub rows: usize = 3,
    }
}

named_enum! {
    /// What a document changes in its template, for `lints.template-setting`.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
    #[serde(rename_all = "lowercase")]
    pub enum TemplateChange {
        /// A name LaTeX and its packages keep for themselves: with an `@`, or two underscores in expl3 code.
        Internal => "internal",
        /// A length that is fixed, such as `\parindent`.
        Length => "length",
        /// A length that can stretch or shrink, such as `\itemsep`.
        Glue => "glue",
        /// A macro that holds a number, such as `\baselinestretch`.
        Number => "number",
    }
}

area! {
    pub struct TemplateSetting {
        /// The kinds of changes to report: `internal`, `length`, `glue`, `number`.
        pub report: Vec<TemplateChange> = vec![TemplateChange::Internal],
        /// What may be changed, for each document class (`*`: any): kinds, and names where `*` stands for any text.
        pub allow: BTreeMap<String, Vec<String>> = BTreeMap::new(),
    }
}

area! {
    /// WCAG 2's contrast minimum (success criterion 1.4.3).
    pub struct LowContrastColor {
        /// The contrast ratio text needs against its background.
        pub ratio: f64 = 4.5,
        /// The ratio large text needs.
        pub large_ratio: f64 = 3.0,
        /// The font size in points from which text is large.
        pub large: f64 = 18.0,
        /// The font size in points from which bold text is large.
        pub large_bold: f64 = 14.0,
    }
}

area! {
    /// CIELAB distances (CIE76, Delta E).
    pub struct IndistinctColors {
        /// Two colors closer than this under a simulated color vision deficiency look alike.
        pub below: f64 = 15.0,
        /// Two colors at least this far apart for normal vision are meant to differ.
        pub apart: f64 = 30.0,
    }
}

area! {
    pub struct SpelledOutMacro {
        /// When a typed word is the command's word ([`crate::util::equiv::Level`]).
        pub equivalence: crate::util::equiv::Level = crate::util::equiv::Level::Glyphs,
        /// Words shorter than this are left alone.
        pub min_length: usize = 3,
    }
}

area! {
    pub struct IgnoredRequest {
        /// Regular expressions on the text of a warning, its lines joined: LaTeX, a class or a package says
        /// there that it does not do what was asked.
        pub messages: Vec<String> = strs(&[
            "Unused global option",
            "but the (package|class|document class) provides",
            "has already been used",
            "no longer supported",
            "has no effect",
            "(is|are|was|were) ignored",
            "Returning node center",
        ]),
    }
}

area! {
    pub struct ItemizeNumbered {
        /// Items a list needs for its hand-written numbers to matter.
        pub items: usize = 2,
    }
}

area! {
    pub struct ItemizeDescribed {
        /// Items a list needs to read as a description.
        pub items: usize = 2,
        /// Letters every label shows for it to count as words, not a symbol.
        pub letters: usize = 4,
    }
}

area! {
    pub struct CountMismatch {
        /// The number words from two up, per language.
        pub numbers: BTreeMap<String, Vec<String>> = BTreeMap::from([
            ("english".into(), words("two three four five six seven eight nine ten eleven twelve")),
            ("german".into(), words("zwei drei vier fünf sechs sieben acht neun zehn elf zwölf")),
        ]),
        /// Words between the number and the colon at most: `four main reasons:`.
        pub words: usize = 2,
        /// Words that, beside the number, leave the count open or count something else.
        pub loose: Vec<String> = words(
            "of or and to least most than about the these those both our with for after within every \
             step phase part stage round day week chapter section level case version type \
             von oder und bis mindestens höchstens als etwa die der den diese dieser diesen beide mit für nach alle \
             schritt teil tag woche kapitel abschnitt stufe fall",
        ),
    }
}

area! {
    pub struct HandSetOrdinal {
        /// The `\languagename`s whose ordinals end in `st`, `nd`, `rd` and `th`.
        pub languages: Vec<String> = words(ENGLISH),
    }
}

area! {
    pub struct FootnoteBeforePunctuation {
        /// The `\languagename`s that set a footnote's mark after the punctuation.
        pub languages: Vec<String> = words(ENGLISH),
    }
}

const ENGLISH: &str = "english american british USenglish UKenglish canadian australian newzealand";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct PackageSuccessor {
    pub successors: Vec<Successor>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Successor {
    pub package: String,
    pub successor: String,
    pub changes: String,
    /// Options the successor needs to read what the old package read.
    #[serde(default)]
    pub options: String,
    /// Commands and environments the successor lacks: a document that uses one gets no fix.
    #[serde(default)]
    pub lost: Vec<String>,
    /// The successor sets another page, so the finding only tells.
    #[serde(default)]
    pub by_hand: bool,
}

impl Default for PackageSuccessor {
    fn default() -> PackageSuccessor {
        // wrapfig2's manual, § 2 and § 4 (v7.0.2, 2025-03-01).
        let pair = |package: &str, successor: &str, changes: &str| Successor {
            package: package.into(),
            successor: successor.into(),
            changes: changes.into(),
            options: String::new(),
            lost: Vec::new(),
            by_hand: false,
        };
        let wrapfig = pair(
            "wrapfig",
            "wrapfig2",
            "`wrapfigure` and `wraptable` keep their arguments. A final `*` makes the line count a correction, and `wraptext` wraps framed text. wrapfig2 needs a LaTeX kernel from 2019 on, loads xparse, xfp, etoolbox, float, xcolor, pict2e and xkeyval, and redefines `\\setfontsize`",
        );
        // l2tabu (v2.4), § 1.1.
        let a4wide = Successor {
            by_hand: true,
            ..pair(
                "a4wide",
                "geometry",
                "a4wide sets fixed margins of 1994 for A4 paper alone. geometry takes the margins that are wanted, as in `\\usepackage[a4paper,margin=2.5cm]{geometry}`",
            )
        };
        // here.sty (Karl Berry, 2009): `[H]` lives in float.sty, which here.sty only reads.
        let here = pair(
            "here",
            "float",
            "`[H]` keeps its meaning, as here.sty only loads float. float also adds `\\newfloat` and the `plain`, `plaintop` and `boxed` styles",
        );
        // fancyheadings.sty v4.1 (2022-11-09) and the fancyhdr manual, note 3.
        let fancyheadings = pair(
            "fancyheadings",
            "fancyhdr",
            "fancyheadings only calls fancyhdr with the same options, so the document runs on it already. The one difference: `\\headrulewidth`, `\\footrulewidth` and their `\\plain...` versions are macros, not lengths, so `\\setlength` on them has to become `\\renewcommand`",
        );
        // caption manual, § C.2 (v3.6o, 2023-08-05), and the caption2 manual (v2.2, 2023-07-10).
        let caption2 = pair(
            "caption2",
            "caption",
            "replacing the name is usually enough, as caption emulates most options and commands of caption2. The option `ignoreLTcapwidth` is not emulated, and caption warns about the other obsolete ones. See § C.2 of the caption manual",
        );
        // KOMA-Script guide, ch. 17 intro and § 17.5 (v3.49, 2025-12-01).
        let scrpage2 = pair(
            "scrpage2",
            "scrlayer-scrpage",
            "a drop-in replacement as long as no internal command of scrpage2 is called. scrlayer-scrpage enters horizontal mode only when it outputs horizontal material, unless the option `hmode` is set, which can change the white space and vertical alignment of headers and footers. See § 17.5 of the KOMA-Script guide",
        );
        let lost = |names: &str| names.split(' ').map(String::from).collect();
        // LaTeX News 42 (November 2025), "Updating the status of some components": the LaTeX team's own advice.
        let enumerate = Successor {
            options: "shortlabels".into(),
            ..pair(
                "enumerate",
                "enumitem",
                "the LaTeX team recommends enumitem and only keeps enumerate for old documents. With the option `shortlabels`, `\\begin{enumerate}[(a)]` works as before. enumitem also sets spacing, indents and labels for every list",
            )
        };
        let theorem = Successor {
            lost: lost("theorembodyfont theoremheaderfont th@break th@marginbreak th@changebreak th@change th@margin"),
            ..pair(
                "theorem",
                "amsthm",
                "the LaTeX team recommends amsthm and only keeps theorem for old documents. `\\newtheorem` and `\\theoremstyle{plain}` stay. `\\newtheoremstyle` replaces `\\theorembodyfont`, `\\theoremheaderfont` and the styles `break`, `change` and `margin`. amsthm also adds `proof`",
            )
        };
        let verbatim = Successor {
            lost: lost("verbatiminput comment"),
            ..pair(
                "verbatim",
                "fancyvrb",
                "the LaTeX team recommends fancyvrb and only keeps verbatim for old documents. The `verbatim` environment stays. `\\VerbatimInput` replaces `\\verbatiminput`, and the package comment has the `comment` environment. fancyvrb also adds `Verbatim` with frames, line numbers and font sizes",
            )
        };
        let color = pair(
            "color",
            "xcolor",
            "xcolor has every command of color, and also mixes (`red!50`), more color models, named color sets and table rows",
        );
        // l2tabu (v2.4), §§ 2.2.2, 2.2.3, 2.2.7 and 2.3.2.
        let epsfig = Successor {
            lost: lost("epsfig psfig"),
            ..pair(
                "epsfig",
                "graphicx",
                "epsfig only wraps graphicx for old documents. `\\includegraphics` replaces `\\epsfig` and `\\psfig`",
            )
        };
        let doublespace =
            pair("doublespace", "setspace", "setspace replaced it, and also spaces footnotes and lists well");
        let t1enc = Successor {
            options: "T1".into(),
            ..pair(
                "t1enc",
                "fontenc",
                "t1enc only selects the T1 font encoding, which fontenc does with its option `T1`",
            )
        };
        let mathptm =
            pair("mathptm", "mathptmx", "mathptm calls itself obsolete. mathptmx sets Times with its math fonts");
        // l2tabu (v2.4, German edition), §§ 1.2, 2.2.2, 2.2.4, 2.2.6, 2.2.9 to 2.2.12 and 2.3.
        // TeX Live 2026 no longer ships glossary,
        // csvtools, scrpage, psfig, isolatin and umlaut: old documents bring them along.
        let read = |package: &str, successor: &str, gone: &str, changes: &str| Successor {
            lost: if gone.is_empty() { Vec::new() } else { lost(gone) },
            ..pair(package, successor, changes)
        };
        let latin = |package: &str| Successor {
            options: "latin1".into(),
            ..pair(
                package,
                "inputenc",
                "it only reads Latin-1 files, which inputenc does with its option `latin1`. A file saved as UTF-8 needs neither since 2018",
            )
        };
        // subfigure's README (v2.1.5) and the subfig manual, § 4.7.
        let subfigure = Successor {
            options: "config=altsf".into(),
            lost: lost(
                "subcapsize subcaplabelfont subcapfont subfigtopskip subfigbottomskip subfigcapskip subfigcapmargin subfiglabelskip subfigcaptopadj",
            ),
            ..pair(
                "subfigure",
                "subfig",
                "subfigure's README names subfig its successor. subfig itself has `\\subfloat`, and its option `config=altsf` adds `\\subfigure` and `\\subtable`. The spacing differs a little, and `\\captionsetup` replaces lengths and fonts such as `\\subfigcapskip` and `\\subcapsize`. l2tabu recommends subcaption: its `\\subcaptionbox{caption}{content}` does the same, but its `subfigure` environment takes a width",
            )
        };
        // psnfss2e (v9.3), § 9, on times, palatino, mathpple and utopia.
        let fonts = [
            read(
                "times",
                "mathptmx",
                "",
                "times has no matching math fonts, mathptmx has. mathptmx only sets the text and math fonts: `\\usepackage[scaled=.92]{helvet}` and `\\usepackage{courier}` keep Helvetica and Courier, which times also sets",
            ),
            read(
                "palatino",
                "mathpazo",
                "",
                "palatino has no matching math fonts, mathpazo has. mathpazo only sets the text and math fonts: `\\usepackage[scaled=.95]{helvet}` and `\\usepackage{courier}` keep Helvetica and Courier, which palatino also sets",
            ),
            read(
                "pslatex",
                "mathptmx",
                "",
                "pslatex sets a Courier that is too narrow. mathptmx only sets the text and math fonts: `\\usepackage[scaled=.92]{helvet}` and `\\usepackage{courier}` add the other two",
            ),
            read(
                "mathpple",
                "mathpazo",
                "",
                "mathpple calls itself obsolete. mathpazo takes Greek letters from the Pazo fonts, not from Euler, and also has `\\mathbb`",
            ),
            read(
                "utopia",
                "fourier",
                "",
                "utopia calls itself obsolete. fourier also sets matching math fonts, and loads fontenc with `T1` and textcomp",
            ),
            read(
                "euler",
                "eulervm",
                "mathfrak frak mathscr scr",
                "eulervm fixes `\\hbar` and has bold math. It lacks `\\mathfrak` and `\\mathscr` of euler: `\\mathcal` sets the script letters, and eufrak has the Fraktur ones",
            ),
        ];
        let units = "it is no longer developed, and siunitx continues it.";
        let tools = [
            read(
                "SIunits",
                "siunitx",
                "unit unita power addunit addprefix metre meter second kilogram gram ampere kelvin mole candela hertz newton pascal joule watt volt ohm celsius degreecelsius",
                &format!(
                    "{units} `\\SI{{1}}{{\\metre}}` replaces `\\unit{{1}}{{\\metre}}`, as siunitx's `\\unit` takes only the unit. A unit such as `\\metre` works only inside these commands, unless the option `free-standing-units` is set"
                ),
            ),
            read(
                "sistyle",
                "siunitx",
                "SIdecimalsign SIthousandsep SIproductsign SIunitsep SIunitspace SIunitdot SIobeyboldtrue SIgroupfourtrue SIupmath SIunit SIstyle AddToSIstyle SIstyleToLang",
                &format!(
                    "{units} `\\SI`, `\\num` and `\\ang` stay. `\\sisetup` replaces the commands that set separators"
                ),
            ),
            // glossary2glossaries (2026-03-06).
            read(
                "glossary",
                "glossaries",
                "glossary makeglossary newglossarytype storeglosentry useglosentry useGlosentry acrln acrsh resetacronym unsetacronym ifacronymfirstuse",
                "glossary is obsolete. glossaries declares each term with `\\newglossaryentry` and uses it with `\\gls`, and `\\makeglossaries` replaces `\\makeglossary`. Several options have another name. See `texdoc glossary2glossaries`",
            ),
            // datatool's README.
            read(
                "csvtools",
                "datatool",
                "applyCSVfile CSVtotabular CSVtolongtable",
                "csvtools is obsolete. datatool reads the file with `\\DTLread` first, and `\\DTLforeach` replaces `\\applyCSVfile`",
            ),
            read(
                "anysize",
                "geometry",
                "marginsize papersize",
                "anysize is obsolete. geometry's options `left`, `right`, `top` and `bottom` replace `\\marginsize`. The margins differ where none are set: anysize takes 3 cm on the left and 2 cm on the other sides",
            ),
            read(
                "scrpage",
                "scrlayer-scrpage",
                "",
                "scrlayer-scrpage continues scrpage2, which replaced scrpage. See § 17.5 of the KOMA-Script guide",
            ),
            read(
                "psfig",
                "graphicx",
                "psfig epsfig",
                "`\\includegraphics` replaces `\\psfig`, with the keys `width`, `height` and `angle`",
            ),
            read(
                "epsf",
                "graphicx",
                "epsffile epsfbox epsfxsize epsfysize",
                "`\\includegraphics` replaces `\\epsffile` and `\\epsfbox`, and its keys `width` and `height` replace `\\epsfxsize` and `\\epsfysize`",
            ),
        ];
        let old = fonts.into_iter().chain(tools).chain(["isolatin", "isolatin1", "umlaut"].map(latin));
        PackageSuccessor {
            successors: [
                wrapfig,
                here,
                fancyheadings,
                caption2,
                a4wide,
                scrpage2,
                enumerate,
                theorem,
                verbatim,
                color,
                epsfig,
                doublespace,
                t1enc,
                mathptm,
                subfigure,
            ]
            .into_iter()
            .chain(old)
            .collect(),
        }
    }
}

area! {
    pub struct BuildCost {
        /// Tokens below which a part reads in well under a second.
        pub tokens: u64 = 2_000_000,
        /// The share of the run's tokens the part must take.
        pub share: f64 = 0.5,
        /// Paragraph text the body must set for `\includeonly` to be worth a
        /// draft build's bother: a book, not a thesis that builds in seconds.
        pub characters: u64 = 500_000,
        /// Pixels from which a PNG the engine has to recode is worth changing (`transparent-image`).
        pub pixels: u64 = 4_000_000,
    }
}

impl BuildCost {
    pub fn costly(&self, part: u64, total: u64) -> bool {
        part >= self.tokens && part as f64 >= self.share * total as f64
    }
}

area! {
    pub struct MicrotypeAvailable {
        /// Characters of justified paragraph text the body must set: about a page.
        pub characters: u64 = 2500,
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct SentenceCapital {
    /// The `\languagename`s whose sentences start with a capital letter.
    pub languages: Vec<String>,
    /// Words a sentence may start with in lowercase (`iPhone`), and, ending
    /// in a period, abbreviations whose period ends no sentence (`approx.`).
    pub exceptions: Vec<String>,
}

impl Default for SentenceCapital {
    fn default() -> SentenceCapital {
        let languages = "english american british USenglish UKenglish canadian australian newzealand \
                         german ngerman austrian naustrian swissgerman nswissgerman french spanish italian dutch portuguese";
        let exceptions = "approx. resp. incl. evtl. bspw. inkl. zzgl. iPhone iPad iOS macOS pH eBay arXiv";
        SentenceCapital { languages: words(languages), exceptions: words(exceptions) }
    }
}

area! {
    pub struct AbbreviationSpace {
        /// The `\languagename`s that put a thin space inside `z. B.`
        pub languages: Vec<String> = words("german ngerman austrian naustrian swissgerman nswissgerman"),
    }
}

area! {
    pub struct EllipsisDots {
        /// chktex's `CenterDots`: what an ellipsis stands between when `\cdots` belongs.
        pub center: String = "=+-<>".into(),
    }
}

/// chktex's `UserWarn` (warning 20) and `UserWarnRegex` (warning 44).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UserPattern {
    /// Texts to report wherever your document has them, such as words you want to avoid.
    pub patterns: Vec<String>,
    /// Regular expressions to report in the same way.
    pub regexes: Vec<String>,
}

area! {
    pub struct CommentMarker {
        /// Words in a comment that are reported. Add your own, such as `CHECK`.
        pub markers: Vec<String> = ["TODO", "FIXME", "XXX", "HACK"].iter().map(|m| (*m).to_string()).collect(),
    }
}

area! {
    /// chktex's `HyphDash`, `NumDash`, `WordDash` and `DashExcpt`.
    pub struct WrongDash {
        /// Allowed hyphens in a row between letters. A fix writes the first one.
        pub letters: Vec<usize> = vec![1, 3],
        /// Allowed between two capitalized words, as in `Baden-Baden` or `Berlin--Hamburg`.
        pub names: Vec<usize> = vec![1, 2, 3],
        /// Allowed between numbers. ISBNs, dates and other identifiers are left alone.
        pub digits: Vec<usize> = vec![2],
        /// Allowed between spaces.
        pub words: Vec<usize> = vec![3, 2],
        /// Spellings that are never reported. Add names that need an unusual dash.
        pub except: Vec<String> = vec!["Birch--Swinnerton-Dyer".to_string()],
    }
}

area! {
    pub struct UnusedDefinition {
        /// Also reports unused names that are not `private`. The package and class profiles turn it off, as such
        /// names are for the users of the package.
        pub report_public: bool = true,
        /// Regexes, on the name without backslash, for names only your own code uses: those with `@`, or with
        /// expl3's `__`.
        pub private: Vec<String> = vec!["@".into(), "__".into()],
        /// Regexes on the name as written, such as `\\my@hook`, for definitions that are never reported.
        pub ignore: Vec<String> = Vec::new(),
        /// Also reports unused pgf keys. Off, since keys are usually there for the user of a package to set.
        pub pgf_keys: bool = false,
    }
}

/// `paths:` in `satex.yaml`: used when neither the environment nor `latexmkrc` or the Makefile sets the variable.
/// Lists in kpathsea syntax, a trailing `//` recurses.
#[derive(Clone, Debug, Deserialize, Serialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct PathsConfig {
    pub texinputs: Vec<String>,
    pub bibinputs: Vec<String>,
    pub bstinputs: Vec<String>,
    pub tfmfonts: Vec<String>,
    pub encfonts: Vec<String>,
    /// Where the build writes its output (`-output-directory`): TeX opens a
    /// relative name there before searching. Read from the build files first.
    pub output_directory: String,
}

impl PathsConfig {
    pub fn get(&self, variable: &str) -> &[String] {
        match variable {
            "TEXINPUTS" => &self.texinputs,
            "BIBINPUTS" => &self.bibinputs,
            "BSTINPUTS" => &self.bstinputs,
            "TFMFONTS" => &self.tfmfonts,
            "ENCFONTS" => &self.encfonts,
            _ => &[],
        }
    }
}

pub const FILE_NAME: &str = "satex.yaml";

area! {
    pub struct Project {
        /// Files you cannot or do not want to change, as globs such as `["_config/**", "*.cls"]`. Their macros and
        /// labels still count, but only errors that stop the build are reported there, without fixes. A glob is
        /// relative to the `satex.yaml` that sets it and `*` also matches `/`.
        pub frozen: Vec<String> = Vec::new(),
        /// Treats files of other git repositories, such as submodules, like `frozen` ones. Turn it off if you want
        /// findings there.
        pub freeze_other_repositories: bool = true,
        /// Ignores the global `satex.yaml` and those in folders above this one, like `root = true` in
        /// `.editorconfig`. `--config` and `--set` still apply.
        pub ignore_other_configs: bool = false,
        /// The main document, relative to the project folder, used when you name none. Set it when SaTeX picks the
        /// wrong one. It wins over `% !TeX root`.
        pub root: Option<PathBuf> = None,
        /// Folder levels searched for documents, inputs and bibliographies. Raise it for deeply nested projects.
        /// `satex query project` lists what was left out.
        pub depth: usize = 8,
    }
}

/// Flat keys from before the settings were grouped, with where each lives now. Still read, with a warning.
const LEGACY_KEYS: &[(&str, &[&str])] = &[
    ("load_packages", &["load", "packages"]),
    ("load_classes", &["load", "classes"]),
    ("load_inputs", &["load", "inputs"]),
    ("load_format", &["load", "format"]),
    ("skip_packages", &["load", "skip"]),
    ("texmf_roots", &["texmf", "roots"]),
    ("use_kpsewhich", &["texmf", "kpsewhich"]),
    ("use_fallback_roots", &["texmf", "fallback"]),
    ("texlive_root", &["texlive", "root"]),
    ("texlive_year", &["texlive", "year"]),
    ("cache_dir", &["cache", "dir"]),
    ("cache_index", &["cache", "index"]),
    ("rebuild_format", &["cache", "rebuild"]),
    ("log_gaps", &["gaps", "log"]),
    ("report_gaps", &["gaps", "report"]),
    ("gaps_log", &["gaps", "file"]),
    ("style_prompt", &["lints", "style-prompt"]),
    // one name for one thing: `lints.clones` is the rule's
    ("clones", &["package_clones"]),
];

/// Moves legacy keys, and the old `cache: <bool>` switch, to their new place. `context` names the file or `--set`.
fn migrate_legacy(value: &mut serde_yaml_ng::Value, context: &str) {
    use serde_yaml_ng::Value;
    let Value::Mapping(map) = value else { return };
    let cache_key = Value::String("cache".to_string());
    if matches!(map.get(&cache_key), Some(v) if !matches!(v, Value::Mapping(_))) {
        let old = map.remove(&cache_key).expect("just matched");
        warn(format!("{FILE_NAME}: {context}: cache is now cache.enabled"));
        set_nested(map, &["cache", "enabled"], old);
    }
    // Both the plain key and its list-appending spelling (`skip_packages+:
    // […]`, `merge_value`'s module docs) move the same way, the `+` kept.
    for (old_key, new_path) in LEGACY_KEYS {
        for suffix in ["", "+"] {
            let key_name = format!("{old_key}{suffix}");
            let Some(old) = map.remove(Value::String(key_name.clone())) else { continue };
            let mut path: Vec<String> = new_path.iter().map(|s| (*s).to_string()).collect();
            *path.last_mut().expect("non-empty path") += suffix;
            warn(format!("{FILE_NAME}: {context}: {key_name} is now {}", path.join(".")));
            let borrowed: Vec<&str> = path.iter().map(String::as_str).collect();
            set_nested(map, &borrowed, old);
        }
    }
    spell_options(map, context);
}

/// Turns `-` into `_` in rule options under `lints`, with a warning. Rule codes keep theirs.
fn spell_options(map: &mut serde_yaml_ng::Mapping, context: &str) {
    use serde_yaml_ng::Value;
    let Some(Value::Mapping(rules)) = map.get_mut("lints") else { return };
    for (rule, options) in rules.iter_mut() {
        let (Some(rule), Value::Mapping(options)) = (rule.as_str(), options) else { continue };
        for (key, value) in std::mem::take(options) {
            let spelled = key.as_str().map(|k| k.replace('-', "_")).filter(|k| key.as_str() != Some(k));
            if let Some(now) = &spelled {
                let old = key.as_str().unwrap_or_default();
                warn(format!("{FILE_NAME}: {context}: lints.{rule}.{old} is now lints.{rule}.{now}"));
            }
            options.insert(spelled.map_or(key, Value::String), value);
        }
    }
}

/// Inserts `value` at `path` inside `map`, creating mappings on the way. Two mappings
/// (`cache_index:` onto an existing `cache.index:`) merge key by key.
fn set_nested(map: &mut serde_yaml_ng::Mapping, path: &[&str], value: serde_yaml_ng::Value) {
    use serde_yaml_ng::Value;
    let (last, init) = path.split_last().expect("non-empty path");
    let mut slot = map;
    for key in init {
        let key = Value::String((*key).to_string());
        if !matches!(slot.get(&key), Some(Value::Mapping(_))) {
            slot.insert(key.clone(), Value::Mapping(Default::default()));
        }
        slot = slot.get_mut(&key).and_then(Value::as_mapping_mut).expect("just inserted a mapping");
    }
    let key = Value::String((*last).to_string());
    match (slot.get_mut(&key), &value) {
        (Some(existing @ Value::Mapping(_)), Value::Mapping(_)) => merge_value(existing, &value),
        _ => {
            slot.insert(key, value);
        }
    }
}

/// The dotted path `--set` should use for `path`: a leading legacy key ([`LEGACY_KEYS`], bare
/// `cache` for `cache.enabled`) is translated, any other path stays.
fn migrate_set_path(path: &str) -> String {
    let (head, rest) = path.split_once('.').map_or((path, None), |(h, r)| (h, Some(r)));
    if head == "cache" && rest.is_none() {
        return "cache.enabled".to_string();
    }
    let path = match LEGACY_KEYS.iter().find(|(old, _)| *old == head) {
        Some((_, new_path)) => new_path.iter().copied().chain(rest).collect::<Vec<_>>().join("."),
        None => path.to_string(),
    };
    // a rule's option, as [`spell_options`] spells it: `lints.RULE.OPTION`, in a profile too
    let mut keys: Vec<String> = path.split('.').map(String::from).collect();
    let rule = if keys[0] == "profiles" { 2 } else { 0 };
    if keys.get(rule).is_some_and(|k| k == "lints")
        && let Some(option) = keys.get_mut(rule + 2)
    {
        *option = option.replace('-', "_");
    }
    keys.join(".")
}

/// One spelling for each key of `value`: no YAML tags, which serde passes over but a lookup does
/// not, and at most one trailing `+`.
fn plain(value: &mut serde_yaml_ng::Value) {
    use serde_yaml_ng::Value;
    while let Value::Tagged(tagged) = value {
        *value = std::mem::take(&mut tagged.value);
    }
    match value {
        Value::Sequence(items) => items.iter_mut().for_each(plain),
        Value::Mapping(map) => {
            for (mut key, mut value) in std::mem::take(map) {
                plain(&mut key);
                plain(&mut value);
                if let Value::String(key) = &mut key
                    && key.ends_with("++")
                {
                    key.truncate(key.trim_end_matches('+').len() + 1);
                }
                map.insert(key, value);
            }
        }
        _ => {}
    }
}

/// The YAML reader takes time quadratic in how deep `[` and `{` nest (40 000 deep: 20 s), and its own depth limit
/// comes after that. Counting them all bounds the depth whatever is quoted.
const MOST_BRACKETS: usize = 4096;

/// Reads `path` as YAML, gives its keys one spelling ([`plain`]), resolves `<<:` merge keys and
/// rewrites legacy keys ([`migrate_legacy`]). The first step of [`Config::read`],
/// [`Config::merge`] and [`merge_file`].
fn read_config_value(path: &Path) -> Result<serde_yaml_ng::Value, String> {
    // A pipe is the user's own word (`--config <(…)`).
    let read = match path.is_file() {
        true => crate::util::read_to_string(path),
        false => crate::util::open_given(path).and_then(std::io::read_to_string),
    };
    let text = read.map_err(|e| format!("{}: {e}", path.display()))?;
    if text.bytes().filter(|&b| matches!(b, b'[' | b'{')).nth(MOST_BRACKETS).is_some() {
        return Err(format!("{}: more than {MOST_BRACKETS} brackets, not read", path.display()));
    }
    let mut value: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    plain(&mut value);
    // an empty file sets nothing, and only a mapping names what it sets
    match value {
        serde_yaml_ng::Value::Null => value = serde_yaml_ng::Value::Mapping(Default::default()),
        serde_yaml_ng::Value::Mapping(_) => {}
        _ => return Err(format!("{}: no mapping of settings", path.display())),
    }
    value.apply_merge().map_err(|e| format!("{}: {e}", path.display()))?;
    migrate_legacy(&mut value, &path.display().to_string());
    Ok(value)
}

/// `run` with at least half of `stack` (`limits.stack`) free: on a fresh stack of that size where
/// the thread's has less, in place otherwise. The thread stays the caller's, with its thread-locals.
/// `run` gets where its use of the stack counts from.
pub fn on_stack<R>(stack: bytesize::ByteSize, run: impl FnOnce(usize) -> R) -> R {
    let bytes = stack.as_u64() as usize;
    #[cfg(not(target_os = "emscripten"))]
    return stacker::maybe_grow(bytes / 2, bytes, || run(stack_here()));
    #[cfg(target_os = "emscripten")]
    {
        let _ = bytes;
        on_one_stack(run)
    }
}

/// [`on_stack`] where no stack can be added, the playground: a run inside another (a question answered at a
/// pause) counts from where the outermost began. A browser's worker has 500 KB for its calls whatever the linker
/// gave the program, and one run takes up to 300 before it is cut.
#[cfg(any(test, target_os = "emscripten"))]
fn on_one_stack<R>(run: impl FnOnce(usize) -> R) -> R {
    thread_local!(static OUTERMOST: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) });
    struct Restore(Option<usize>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OUTERMOST.set(self.0);
        }
    }
    let outer = Restore(OUTERMOST.get());
    let base = outer.0.unwrap_or_else(stack_here);
    OUTERMOST.set(Some(base));
    run(base)
}

#[inline(always)]
pub fn stack_here() -> usize {
    let marker = 0u8;
    std::hint::black_box(std::ptr::addr_of!(marker)) as usize
}

impl Limits {
    /// The kernel is read under the machine's bounds (time, memory, steps, nesting) as set, since a kernel they cut
    /// is never kept. The rest stays at the default, as reading the kernel less exactly gains nothing.
    fn of_kernel(self) -> Limits {
        Limits {
            steps: self.steps,
            format_steps: self.format_steps,
            format_line_steps: self.format_line_steps,
            nesting: self.nesting,
            seconds: self.seconds,
            lock_seconds: self.lock_seconds,
            stack: self.stack,
            memory: self.memory,
            degrade_at_percent: self.degrade_at_percent,
            threads: self.threads,
            cache_size: self.cache_size,
            facts: self.facts,
            vertices: self.vertices,
            trace: self.trace,
            ..Limits::default()
        }
    }
}

impl Config {
    /// What of the configuration changes the interpretation, the rest at its
    /// default: the key every cache of interpreted code (the kernel, a
    /// package) is stored under. `local` writes a path as the cache's trees
    /// do, and `shell_escape` is the `\write18` access in effect.
    pub fn interpretation(&self, local: &dyn Fn(&PathBuf) -> PathBuf, shell_escape: ShellEscape) -> Config {
        let mut settings = self.clone();
        (settings.source, settings.user) = (None, None);
        // One value on every target, whose defaults differ (`kernel_build`): the browser reads the caches a
        // native build shipped.
        settings.cache = crate::project::config::Cache { kernel_build: true, ..Default::default() };
        // Only what changes the interpretation keys a cache: not reports, lints, traces, resource
        // limits, or the configured engine (the engine in effect is keyed above).
        let defaults = crate::project::config::Config::default();
        settings.verbose = 0;
        settings.timings = false;
        settings.gaps = defaults.gaps.clone();
        settings.lint_off = Vec::new();
        settings.lints = defaults.lints.clone();
        settings.latex_alternatives = Default::default();
        // conventions past these steer only reports and completion
        let c = settings.conventions;
        settings.conventions = crate::project::config::Conventions {
            internal: c.internal,
            definers: c.definers,
            signatures: c.signatures,
            ..defaults.conventions.clone()
        };
        settings.profile = None;
        settings.profiles = defaults.profiles.clone();
        settings.depp = defaults.depp.clone();
        settings.lsp = defaults.lsp.clone();
        settings.stream = defaults.stream.clone();
        // Frozen files steer reports and fixes only (`linter::Frozen`) and their globs are
        // absolute, so they would key a cache by the folder. Build, shown docs and slices run
        // after the run.
        settings.project = defaults.project.clone();
        (settings.compile, settings.docs, settings.slice) =
            (defaults.compile.clone(), defaults.docs.clone(), defaults.slice.clone());
        // The update check and the editor's plugins are tools around the run: neither is read
        // while it interprets.
        (settings.updates, settings.type_plugins) = (defaults.updates.clone(), defaults.type_plugins.clone());
        // The project's own files, the manuals and typed text typeset again are asked beside the run. A trial document
        // walks no project ([`crate::caches::document::probing`]): it reads the caches the document made.
        let p = defaults.plugins.clone();
        settings.plugins =
            PluginSwitches { discovery: p.discovery, docs: p.docs, typeset: p.typeset, ..settings.plugins };
        // the fast path does what the full machine does on concrete input
        settings.fast = defaults.fast;
        // where freed memory goes changes the speed only
        settings.keep_freed = defaults.keep_freed;
        // kept call arguments are a report (completion reads them), not interpretation
        settings.record_arguments = false;
        settings.engine = None;
        // the `\write18` access in effect, which build files may set (`\shellescape`)
        settings.shell_escape = Some(shell_escape);
        // a segment keys on what it makes of the clock, not on the setting: one tree
        // serves every date
        settings.clock = Default::default();
        // Where the trees are is no part of what a package does: each
        // segment checks its lookups and file contents itself.
        settings.texlive.root = None;
        settings.texmf =
            Texmf { kpsewhich: settings.texmf.kpsewhich, fallback: settings.texmf.fallback, ..Default::default() };
        settings.search_paths = settings.search_paths.iter().map(local).collect();
        settings.preload = settings.preload.as_ref().map(local);
        (settings.trace, settings.trace_lines, settings.trace_col, settings.trace_file) = (false, None, 0, None);
        (settings.trace_end_col, settings.trace_steps) = (0, None);
        // `*` opens only the document's own switches, never the kernel's or a package's
        settings.opaque_conditionals.retain(|n| n != EVERY_SWITCH);
        // tracing watches the run, it changes nothing it does
        (settings.trace_document_only, settings.trace_state, settings.trace_stop) = (false, false, None);
        let l = &mut settings.limits;
        (l.seconds, l.memory, l.threads, l.cache_size) = (0, Default::default(), 0, Default::default());
        l.stack = Default::default();
        (l.degrade_at_percent, l.facts, l.vertices, l.trace, l.steps) = (0, 0, 0, 0, 0);
        // the editor's probes only: no part of what a package does
        (l.probe_contexts, l.probe_seconds, l.provider_steps) = (0, 0, 0);
        // what a cache was made of is looked up again
        l.search_entries = 0;
        // Snapshots for the next edit: a rerun from any of them equals a full run.
        (l.checkpoints, l.checkpoint_steps, l.checkpoints_after_edit) = (0, 0, 0);
        (l.checkpoint_memory, l.checkpoint_disk) = Default::default();
        (l.checkpoint_body_share, l.checkpoint_meet_steps, l.checkpoint_disk_steps) = (0, 0, 0);
        // How many calls keep their effect, and for how long: a replayed call does what its run did.
        (l.call_memo_steps, l.call_memo_longest, l.call_memo_uses, l.call_memo_probes) = Default::default();
        (l.call_memo_dry, l.call_memo_variants, l.call_memo_values, l.call_memo_entries) = Default::default();
        (l.call_memo_bytes, l.call_memo_carry) = Default::default();
        // Run count and widening belong to the build's driver: a load in any run sees the files
        // the run before left, which its segments check by lookup and stamp.
        (l.build_runs, l.build_widen_after) = (0, 0);
        settings
    }

    /// The configuration the kernel is built under and its cache key: what only a document reads is left at the
    /// default. `lookups` leaves out the search paths too (`Format::lookups`).
    pub fn kernel(self, lookups: bool) -> Config {
        let d = Config::default();
        let mut load = Load { format: self.load.format, skip: self.load.skip, ..d.load };
        if !lookups {
            (load.build_files, load.build_extensions) = (self.load.build_files, self.load.build_extensions);
        }
        let mut kernel = Config {
            load,
            pretex: d.pretex,
            stubs: d.stubs,
            opaque_conditionals: d.opaque_conditionals,
            at_letter: d.at_letter,
            call_rows: d.call_rows,
            // no document wrote what the kernel's own calls are given
            record_arguments: d.record_arguments,
            plugins: PluginSwitches { augment: d.plugins.augment, ..self.plugins },
            bib: crate::plugins::bib::BibConfig { early: d.bib.early, ..self.bib },
            limits: self.limits.of_kernel(),
            analysis: d.analysis,
            shell_escape: None,
            // the run's own mode is set over the format's (tex.web § 1337), and no format build prompts
            interaction: d.interaction,
            answer: d.answer,
            // before every release: `latex.ltx` complains where it is years older than the clock
            clock: Clock::At(time::OffsetDateTime::UNIX_EPOCH),
            ..self
        };
        if lookups {
            (kernel.search_paths, kernel.paths) = (d.search_paths, d.paths);
        }
        kernel
    }

    pub fn distribution_request(&self) -> crate::caches::distribution::Request {
        crate::caches::distribution::Request {
            roots: self.texmf.roots.clone(),
            bundle: self.texmf.bundle.clone(),
            install_root: self.texlive.root.clone(),
            year: self.texlive.year,
            use_kpsewhich: self.texmf.kpsewhich,
            probe_fallback: self.texmf.fallback,
            provider: self.provider.or_else(|| self.texmf.kpsewhich.then(crate::plugins::Provider::detect).flatten()),
            platform: self.platform.unwrap_or_else(crate::plugins::Platform::current),
            cache: self.cache.enabled,
            cache_dir: self.cache.dir.clone(),
            downloads: crate::caches::distribution::downloads(self.cache.dir.as_deref()),
            downloads_only: self.texmf.packages == PackageSource::Downloaded,
            // Filled in by the caller, which also has the `Project` this
            // needs to resolve `latexmkrc`/Makefile paths against.
            kpse_env: Vec::new(),
        }
    }
}

impl Config {
    pub fn read(path: &Path) -> Option<Config> {
        let mut cfg: Config = serde_yaml_ng::from_value(read_config_value(path).ok()?).ok()?;
        cfg.source = Some(path.to_path_buf());
        Some(cfg)
    }

    /// Overrides the option at `path`, the dotted key it has in `satex.yaml`
    /// (`limits.memory`, `cache.index.auto`), with `value` read as YAML.
    /// `path` may still be spelled the old, flat way (`cache_index.auto`),
    /// which is translated first, with a warning on stderr.
    pub fn set(&mut self, path: &str, value: &str) -> Result<(), String> {
        use serde_yaml_ng::Value;
        self.both(|cfg| cfg.set(path, value))?;
        let migrated = migrate_set_path(path);
        if migrated != path {
            warn(format!("{FILE_NAME}: --set {path}: this is now --set {migrated}"));
        }
        let mut tree = serde_yaml_ng::to_value(&*self).map_err(|e| e.to_string())?;
        Self::place(&mut tree, &migrated, value)?;
        if let Value::Mapping(map) = &mut tree {
            spell_options(map, &format!("--set {path}"));
        }
        self.replace(read_checked(tree).map_err(|e| format!("{migrated}: {e}"))?);
        Ok(())
    }

    /// Several [`Config::set`], read once. False, and nothing is set, where they must go one by one: one of them fails,
    /// is a whole block or is spelled the old way, or two name the same setting or one a part of the other's.
    pub fn set_all(&mut self, sets: &[(String, String)]) -> bool {
        let keys: Vec<Vec<&str>> = sets.iter().map(|(p, _)| p.trim_end_matches('+').split('.').collect()).collect();
        let meets = |(i, a): (usize, &Vec<&str>)| keys[..i].iter().any(|b| a.iter().zip(b).all(|(x, y)| x == y));
        let block = |v: &str| serde_yaml_ng::from_str::<serde_yaml_ng::Value>(v).map_or(true, |v| v.is_mapping());
        if sets.iter().any(|(p, v)| migrate_set_path(p) != *p || block(v)) || keys.iter().enumerate().any(meets) {
            return false;
        }
        let read = |cfg: &Config| {
            let mut tree = serde_yaml_ng::to_value(cfg).ok()?;
            sets.iter().try_for_each(|(path, value)| Self::place(&mut tree, path, value)).ok()?;
            read_checked(tree).ok()
        };
        let Some(new) = read(self) else { return false };
        let Some(user) = self.user.as_deref().map(read).map_or(Some(None), |new| new.map(Some)) else { return false };
        if let (Some(held), Some(new)) = (self.user.as_mut(), user) {
            std::sync::Arc::make_mut(held).replace(new);
        }
        self.replace(new);
        true
    }

    fn place(tree: &mut serde_yaml_ng::Value, migrated: &str, value: &str) -> Result<(), String> {
        use serde_yaml_ng::Value;
        let parsed: Value = serde_yaml_ng::from_str(value).map_err(|e| format!("{migrated}: {e}"))?;
        let mut slot = tree;
        // `key+` appends to a list, as in a satex.yaml (`merge_value`)
        let (keys, append) = migrated.strip_suffix('+').map_or((migrated, false), |k| (k, true));
        for key in keys.split('.') {
            // the options where the path stops
            let known: Vec<String> = slot
                .as_mapping()
                .map(|map| map.keys().filter_map(|k| k.as_str().map(String::from)).collect())
                .unwrap_or_default();
            slot = slot.as_mapping_mut().and_then(|map| map.get_mut(key)).ok_or_else(|| {
                // the whole path that was meant, so that it can be typed as it is
                let next = match crate::util::nearest::closest(keys, &paths()) {
                    Some(near) => format!(". Did you mean `{near}`?"),
                    None if known.is_empty() => String::new(),
                    // a block with an option per rule is a page long: the reference holds the rest
                    None => {
                        const SHOWN: usize = 12;
                        let more = known.len().saturating_sub(SHOWN);
                        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
                        format!(". Options there: {}{more}", known[..known.len().min(SHOWN)].join(", "))
                    }
                };
                format!("no option `{migrated}` in {FILE_NAME}{next}")
            })?;
        }
        match (append, slot, parsed) {
            (true, Value::Sequence(list), Value::Sequence(more)) => list.extend(more),
            // one more entry, written without its brackets
            (true, Value::Sequence(list), one) => list.push(one),
            (true, ..) => return Err(format!("{migrated}: only a list takes `+`")),
            (false, slot, parsed) => *slot = parsed,
        }
        Ok(())
    }

    pub fn users(&self) -> &Config {
        self.user.as_deref().unwrap_or(self)
    }

    pub fn raised(&self, most: &Config) -> Vec<&'static str> {
        let tree = |cfg: &Config| serde_yaml_ng::to_value(cfg).unwrap_or_default();
        past(&tree(self), &tree(most)).into_iter().map(|(key, _)| key).collect()
    }

    pub fn text(&self, key: &str) -> String {
        let tree = serde_yaml_ng::to_value(self).unwrap_or_default();
        key.split('.').try_fold(&tree, |v, k| v.get(k)).map(spelled).unwrap_or_default()
    }

    /// Undoes what a layer on top of `before` raised past the user's own settings ([`Config::users`]), unless the user
    /// trusts `folder`, where the layer comes from. In the browser the page's project holds the
    /// user's settings.
    fn hold(&mut self, before: &serde_yaml_ng::Value, folder: &Path) {
        let Some(user) = self.user.clone().filter(|_| !cfg!(target_os = "emscripten")) else { return };
        let mut tree = serde_yaml_ng::to_value(&*self).unwrap_or_default();
        let past_user = self.raised(&user);
        // what a trusted folder further out raised is no doing of this layer
        let mut raised = past(&tree, before);
        raised.retain(|(key, _)| past_user.contains(key));
        if raised.is_empty() || crate::project::trust::known(folder) {
            return;
        }
        let said: Vec<String> =
            raised.iter().map(|(key, most)| format!("{key} ignored, {} used", spelled(most))).collect();
        warn(format!(
            "satex: {}. Trust {} (`satex compile --trust`) or set it in your own config",
            said.join(", "),
            shown(folder)
        ));
        for (key, most) in raised {
            if let Some(map) = tree.as_mapping_mut() {
                set_nested(map, &key.split('.').collect::<Vec<_>>(), most);
            }
        }
        let held = serde_yaml_ng::from_value(tree).unwrap_or_else(|_| (*user).clone());
        self.replace(held);
    }

    fn replace(&mut self, new: Config) {
        let given = std::mem::take(&mut self.given);
        *self =
            Config { source: self.source.take(), given, user: self.user.take(), foreign: self.foreign.take(), ..new };
    }

    /// A change the user makes, on [`Config::users`]: who changes the settings themselves makes it there too.
    pub fn both(&mut self, change: impl Fn(&mut Config) -> Result<(), String>) -> Result<(), String> {
        self.user.as_mut().map_or(Ok(()), |user| change(std::sync::Arc::make_mut(user)))
    }

    /// Every file [`Config::discover_layers`] may take settings from for `dir`, there or not.
    pub fn places(dir: &Path) -> Vec<PathBuf> {
        ancestor_configs(dir).into_iter().chain(global_config_file()).collect()
    }

    pub fn discover(dir: &Path) -> Config {
        Self::discover_layers(dir).0
    }

    pub fn own() -> Config {
        let mut value = serde_yaml_ng::to_value(Config::default()).unwrap_or(serde_yaml_ng::Value::Null);
        if let Some(global) = global_config_file().filter(|p| p.is_file()) {
            merge_file(&mut value, &global, &mut Vec::new(), Layer::User);
        }
        serde_yaml_ng::from_value(value).unwrap_or_default()
    }

    /// The defaults, the user's config and each `satex.yaml` from the root to `dir`, merged in order (a key ending in
    /// `+` appends to a list), and the files used. A file that does not fit is left out.
    pub fn discover_layers(dir: &Path) -> (Config, Vec<PathBuf>) {
        Self::discover_trusting(dir, None)
    }

    /// [`Config::discover_layers`], where a layer of a folder the user does not trust raises no limit ([`bounds`]).
    /// `trust`: `compile.trust` as `--config` and `--set` leave it, `None` where they do not say.
    pub fn discover_trusting(dir: &Path, trust: Option<bool>) -> (Config, Vec<PathBuf>) {
        let mut value = serde_yaml_ng::to_value(Config::default()).unwrap_or(serde_yaml_ng::Value::Null);
        let mut files = Vec::new();
        // Innermost first, up to the first file that ends the cascade
        // (`project.ignore_other_configs: true`); the global file only when none does.
        let mut layers: Vec<PathBuf> = Vec::new();
        let mut rooted = false;
        for candidate in ancestor_configs(dir).into_iter().filter(|p| p.is_file()) {
            let stops = read_config_value(&candidate)
                .ok()
                .and_then(|v| v.get("project")?.get("ignore_other_configs")?.as_bool())
                == Some(true);
            layers.push(candidate);
            if stops {
                rooted = true;
                break;
            }
        }
        // Such a project still has no say in what only the user sets.
        if let Some(global) = global_config_file().filter(|p| p.is_file()) {
            merge_file(&mut value, &global, &mut files, if rooted { Layer::UserOnly } else { Layer::User });
        }
        let mut cfg: Config = serde_yaml_ng::from_value(value.clone()).unwrap_or_default();
        cfg.user = (!layers.is_empty()).then(|| std::sync::Arc::new(cfg.clone()));
        let trust = trust.unwrap_or(cfg.compile.trust);
        for candidate in layers.into_iter().rev() {
            let before = value.clone();
            merge_file(&mut value, &candidate, &mut files, Layer::Project);
            let profiles = value.get("profiles") != before.get("profiles");
            cfg.replace(serde_yaml_ng::from_value(value).unwrap_or_default());
            if !trust {
                let folder = crate::project::paths::dir_of(&candidate);
                cfg.hold(&before, &folder);
                cfg.foreign = if profiles { Some(folder) } else { cfg.foreign };
            }
            value = serde_yaml_ng::to_value(&cfg).unwrap_or_default();
        }
        cfg.source = files.last().cloned();
        (cfg, files)
    }

    /// Merges `profiles.<profile>` from this config onto itself, as `merge_value` merges a
    /// layer, and records `profile` as the one in force. A profile with no block (`document`'s,
    /// by default) changes nothing else. Runs after the discovered `satex.yaml` layers and before
    /// `--config`/`--set` ([`crate::project::config`] module docs), so those still win.
    pub fn apply_profile(&mut self, profile: Profile) -> Result<(), String> {
        self.both(|cfg| cfg.apply_profile(profile))?;
        let mut overlay = self.profiles.get(profile).clone();
        if !matches!(overlay, serde_yaml_ng::Value::Mapping(_)) {
            self.profile = Some(profile);
            return Ok(());
        }
        migrate_legacy(&mut overlay, &format!("profiles.{}", profile.as_str()));
        let before = serde_yaml_ng::to_value(&*self).map_err(|e| e.to_string())?;
        let mut value = before.clone();
        merge_value(&mut value, &overlay);
        self.replace(read_checked(value).map_err(|e| format!("profiles.{}: {e}", profile.as_str()))?);
        if let Some(folder) = self.foreign.clone() {
            self.hold(&before, &folder);
        }
        self.profile = Some(profile);
        Ok(())
    }

    /// Whether rule `code` (number `number`) is off for the lines of `path`, a file the run reached: its
    /// own kind ([`Profile::of_name`]) differs from the run's profile and that kind's `profiles.*` block
    /// lists the rule in `lint_off` or sets `lints.<code>.enabled: false`. The linter asks it for style
    /// rules, which judge how a file's own text is written: a `.sty` a document loads is styled as a
    /// package, the document as a document. What a file uses stays the run's to judge, which knows the
    /// users a lone package lacks. A file's kind only turns rules off: a rule the run leaves off never runs.
    pub fn off_in_file(&self, path: &Path, code: &str, number: &str) -> bool {
        let Some(kind) = Profile::of_name(Some(path)).filter(|kind| Some(*kind) != self.profile) else {
            return false;
        };
        let block = self.profiles.get(kind);
        let listed = block
            .get("lint_off")
            .and_then(|v| v.as_sequence())
            .is_some_and(|off| off.iter().filter_map(|v| v.as_str()).any(|c| c == code || c == number));
        listed || block.get("lints").and_then(|l| l.get(code)).and_then(|r| r.get("enabled")) == Some(&false.into())
    }

    /// Merges `path` on top of this config, the same rule
    /// [`Config::discover_layers`] merges each layer with. Unlike a layer
    /// `discover_layers` finds on its own, a file named this way is meant
    /// to exist: `Err` when it cannot be read or does not fit `Config`.
    pub fn merge(&mut self, path: &Path) -> Result<(), String> {
        std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if path.is_dir() {
            return Err(format!("{}: a folder, not a config file", path.display()));
        }
        let mut value = serde_yaml_ng::to_value(&*self).map_err(|e| e.to_string())?;
        merge_file(&mut value, path, &mut Vec::new(), Layer::User);
        self.both(|cfg| cfg.merge(path))?;
        self.replace(read_checked(value).map_err(|e| format!("{}: {e}", path.display()))?);
        self.source.get_or_insert_with(|| path.to_path_buf());
        Ok(())
    }
}

fn ancestor_configs(dir: &Path) -> Vec<PathBuf> {
    // `.` has no ancestors: a bare file name's directory walks up from where it is.
    let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    dir.ancestors().map(|a| a.join(FILE_NAME)).collect()
}

/// The user's own config file in this process, instead of the platform's: no test reads the
/// developer's.
pub static USER_CONFIG: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Read after the built-in defaults and before any project `satex.yaml`.
pub fn global_config_file() -> Option<PathBuf> {
    if cfg!(test) || USER_CONFIG.get().is_some() {
        return USER_CONFIG.get().cloned();
    }
    crate::project::paths::config_dir().map(|dir| dir.join("satex").join(FILE_NAME))
}

/// Makes the `project.frozen` globs of the file at `path`, also those of its `profiles`, absolute
/// against its directory.
fn anchor_frozen(value: &mut serde_yaml_ng::Value, path: &Path) {
    use serde_yaml_ng::Value;
    if let Some(Value::Mapping(profiles)) = value.get_mut("profiles") {
        profiles.iter_mut().for_each(|(_, block)| anchor_frozen(block, path));
    }
    let dir = crate::project::paths::dir_of(path);
    let dir = dir.canonicalize().unwrap_or(dir);
    // the folder's own name is no pattern
    let dir = PathBuf::from(globset::escape(&dir.to_string_lossy()));
    let Some(Value::Mapping(map)) = value.get_mut("project") else { return };
    for key in ["frozen", "frozen+"] {
        if let Some(Value::Sequence(globs)) = map.get_mut(Value::String(key.to_string())) {
            for glob in globs {
                if let Value::String(text) = glob {
                    *text = dir.join(text.trim_start_matches("./")).to_string_lossy().into_owned();
                }
            }
        }
    }
}

pub fn warn(notice: String) {
    WARNED.with_borrow_mut(|w| w.iter_mut().for_each(|w| w.push(notice.clone())));
    static SAID: std::sync::Mutex<Option<std::collections::HashSet<String>>> = std::sync::Mutex::new(None);
    if QUIET.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let mut said = crate::util::lock(&SAID);
    if said.get_or_insert_default().insert(notice.clone()) {
        crate::util::progress::message(format_args!("{notice}"));
    }
}

static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// No notice is printed from here on: for a command that runs no document.
pub fn quiet() {
    QUIET.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// What `f` gives and every notice [`warn`] got meanwhile, also one said before.
pub fn warned<T>(f: impl FnOnce() -> T) -> (T, Vec<String>) {
    let (out, said) = crate::util::slot::within(&WARNED, Some(Vec::new()), f);
    (out, said.unwrap_or_default())
}

thread_local! {
    static WARNED: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
    static MARKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
const USER_ONLY: &str = "\0user only";
const BOUND: &str = "\0bound";
const BOUND_OR_NONE: &str = "\0bound, 0 lifts it";

/// `#[serde(serialize_with = "user_only")]` on a setting: a project's `satex.yaml`, maybe
/// someone else's, cannot set it, only the user's own config, `--config` and `--set` can. It
/// marks every setting that names a program, a file satex writes, a cache folder, a network
/// address or a port, every switch that reaches the network or starts a background process,
/// the number of threads, and every bound past which caches shared with other projects are deleted.
/// The other bounds are marked [`bound`].
pub fn user_only<T: Serialize, S: serde::Serializer>(value: &T, serializer: S) -> Result<S::Ok, S::Error> {
    if MARKING.get() { serializer.serialize_str(USER_ONLY) } else { value.serialize(serializer) }
}

/// Writes a size as `45.4 MiB` only if that reads back as the same bytes, so a bound survives a round trip.
pub fn exact_size<S: serde::Serializer>(size: &bytesize::ByteSize, serializer: S) -> Result<S::Ok, S::Error> {
    if !serializer.is_human_readable() {
        return size.serialize(serializer);
    }
    let shown = size.to_string();
    match shown.parse::<bytesize::ByteSize>() {
        Ok(back) if back == *size => serializer.serialize_str(&shown),
        _ => serializer.serialize_str(&format!("{}B", size.as_u64())),
    }
}

pub fn user_size<S: serde::Serializer>(size: &bytesize::ByteSize, serializer: S) -> Result<S::Ok, S::Error> {
    if MARKING.get() { serializer.serialize_str(USER_ONLY) } else { exact_size(size, serializer) }
}

/// `#[serde(serialize_with = "bound")]` on a bound of what a run may take, or on a section of them: a project's
/// `satex.yaml` and a document's `%\satex@configure` only lower it ([`Config::raised`]), but where the user trusts the
/// folder ([`crate::project::trust`]).
pub fn bound<T: Serialize, S: serde::Serializer>(value: &T, serializer: S) -> Result<S::Ok, S::Error> {
    fn mark(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => map.values_mut().for_each(mark),
            serde_json::Value::String(s) if [USER_ONLY, BOUND_OR_NONE].contains(&s.as_str()) => {}
            leaf => *leaf = BOUND.into(),
        }
    }
    if !MARKING.get() {
        return value.serialize(serializer);
    }
    let mut tree = serde_json::to_value(value).map_err(serde::ser::Error::custom)?;
    mark(&mut tree);
    tree.serialize(serializer)
}

pub fn bound_or_none<T: Serialize, S: serde::Serializer>(value: &T, serializer: S) -> Result<S::Ok, S::Error> {
    if MARKING.get() { serializer.serialize_str(BOUND_OR_NONE) } else { value.serialize(serializer) }
}

pub fn size_or_none<S: serde::Serializer>(size: &bytesize::ByteSize, serializer: S) -> Result<S::Ok, S::Error> {
    if MARKING.get() { serializer.serialize_str(BOUND_OR_NONE) } else { exact_size(size, serializer) }
}

fn marked<T>(takes: impl Fn(String, &str) -> Option<T>) -> Vec<T> {
    let (keys, _) = crate::util::slot::within(&MARKING, true, keys);
    keys.into_iter().filter_map(|(key, v)| takes(key, v.as_str()?)).collect()
}

pub fn user_keys() -> &'static [String] {
    static KEYS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    KEYS.get_or_init(|| marked(|key, mark| (mark == USER_ONLY).then_some(key)))
}

pub fn bounds() -> &'static [(String, bool)] {
    static KEYS: std::sync::OnceLock<Vec<(String, bool)>> = std::sync::OnceLock::new();
    KEYS.get_or_init(|| marked(|key, mark| [BOUND, BOUND_OR_NONE].contains(&mark).then(|| (key, mark != BOUND))))
}

fn spelled(value: &serde_yaml_ng::Value) -> String {
    serde_yaml_ng::to_string(value).unwrap_or_default().trim().to_string()
}

/// The [`bounds`] that `tree` sets past `most`, each with its value there. Both are whole configurations.
fn past(tree: &serde_yaml_ng::Value, most: &serde_yaml_ng::Value) -> Vec<(&'static str, serde_yaml_ng::Value)> {
    use serde_yaml_ng::Value;
    let at = |tree: &Value, key: &str| key.split('.').try_fold(tree, |v, k| v.get(k)).cloned();
    let amount = |value: &Value, or_none: bool| {
        let size = || Some(value.as_str()?.parse::<bytesize::ByteSize>().ok()?.as_u64());
        let n = value.as_u64().or_else(size)?;
        Some(if or_none && n == 0 { u64::MAX } else { n })
    };
    let raised = |(key, or_none): &'static (String, bool)| {
        let (now, most) = (at(tree, key)?, at(most, key)?);
        // what is no amount is no lower one
        let lower = amount(&now, *or_none).zip(amount(&most, *or_none)).is_some_and(|(now, most)| now <= most);
        (now != most && !lower).then_some((key.as_str(), most))
    };
    bounds().iter().filter_map(raised).collect()
}

/// Whether setting the dotted `path`, in any spelling, sets a [`user_only`] one:
/// a document's `%\satex@configure` does not either.
pub fn user_key(path: &str) -> bool {
    let path = migrate_set_path(path.trim_end_matches('+'));
    user_keys().iter().any(|key| within(&path, key) || within(key, &path))
}

fn within(outer: &str, inner: &str) -> bool {
    inner.strip_prefix(outer).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Whose settings a `satex.yaml` holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    User,
    /// The user's, of which only the [`user_only`] ones count: a project ended the cascade.
    UserOnly,
    Project,
}

/// Whether the setting at `path` already is what `value` says, however written (`4GiB`, `4.0 GiB`).
fn changes_nothing(base: &serde_yaml_ng::Value, path: &str, value: &serde_yaml_ng::Value) -> bool {
    let with = |value: Option<&serde_yaml_ng::Value>| {
        let mut tree = base.clone();
        if let (Some(value), Some(map)) = (value, tree.as_mapping_mut()) {
            set_nested(map, &path.split('.').collect::<Vec<_>>(), value.clone());
        }
        serde_yaml_ng::from_value::<Config>(tree).ok().and_then(|cfg| serde_yaml_ng::to_value(cfg).ok())
    };
    with(Some(value)).is_some_and(|new| Some(new) == with(None))
}

/// Parts the [`user_only`] settings of `tree` ([`read_config_value`]) from the rest, at the top
/// and in each `profiles` block. [`Layer::UserOnly`] keeps them alone. [`Layer::Project`] takes
/// them out and returns the paths refused. One set to the value in effect in `base` changes
/// nothing and is not named. A section holding such a setting must be a mapping, as serde also
/// reads a struct from a list, by position.
fn part_user_keys(tree: &mut serde_yaml_ng::Value, base: &serde_yaml_ng::Value, layer: Layer) -> Vec<String> {
    use serde_yaml_ng::Value;
    fn walk(
        tree: &mut Value,
        (shown, at): (&str, &str),
        base: Option<&Value>,
        refused: &mut Vec<String>,
        (top, keep): (&Value, bool),
    ) {
        let Value::Mapping(map) = tree else { return };
        map.retain(|key, value| {
            let Some(name) = key.as_str().map(|k| k.trim_end_matches('+')) else { return !keep };
            let join = |to: &str| if to.is_empty() { name.to_string() } else { format!("{to}.{name}") };
            let (path, shown) = (join(at), join(shown));
            let current = base.and_then(|b| b.get(name));
            let profiles = path == "profiles";
            // the user's own bounds hold where a project ended the cascade
            let own = || user_keys().iter().chain(bounds().iter().map(|(key, _)| key).filter(move |_| keep));
            if own().any(|key| *key == path) {
                if keep {
                    return true;
                }
                if current != Some(&*value) && !changes_nothing(top, &path, value) {
                    refused.push(shown);
                }
                return false;
            }
            let section = profiles || own().any(|key| within(&path, key));
            if !section || value.is_null() {
                return !keep;
            }
            let Value::Mapping(blocks) = value else {
                refused.push(shown);
                return false;
            };
            if profiles {
                for (profile, block) in blocks.iter_mut() {
                    let shown = format!("{shown}.{}", profile.as_str().unwrap_or_default().trim_end_matches('+'));
                    migrate_legacy(block, &shown);
                    walk(block, (&shown, ""), Some(top), refused, (top, keep));
                }
            } else {
                walk(value, (&shown, &path), current, refused, (top, keep));
            }
            true
        });
    }
    let mut refused = Vec::new();
    walk(tree, ("", ""), Some(base), &mut refused, (base, layer == Layer::UserOnly));
    refused
}

/// `path` in one spelling, so a file reached as `satex.yaml` and `./satex.yaml` warns once.
fn shown(path: &Path) -> String {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()).display().to_string()
}

/// Merges `path` onto `base` with `merge_value` and records it in `files`, but only when the
/// result still fits `Config`. A file that does not (unknown key, wrong type, unreadable, absent)
/// is left out and `base` stays, so it never blanks out an outer layer.
fn merge_file(base: &mut serde_yaml_ng::Value, path: &Path, files: &mut Vec<PathBuf>, layer: Layer) {
    let shown = shown(path);
    // A layer that does not read is left out, but never silently.
    let mut incoming = match read_config_value(path) {
        Ok(incoming) => incoming,
        Err(e) => {
            let e = e.strip_prefix(&format!("{}: ", path.display())).unwrap_or(&e).to_string();
            let tabbed = |t: String| t.lines().any(|l| l.trim_start_matches(' ').starts_with('\t'));
            let hint = match path.is_file() && crate::util::read_to_string(path).is_ok_and(tabbed) {
                true => " (YAML takes no tab for indentation: use spaces)",
                false => "",
            };
            return warn(format!("satex: {shown}: ignored: {e}{hint}"));
        }
    };
    // in the browser the page's project is the only place for the user's settings, and nothing there starts a program
    if layer == Layer::UserOnly || (layer != Layer::User && !cfg!(target_os = "emscripten")) {
        for key in part_user_keys(&mut incoming, base, layer) {
            let own = global_config_file().map(|f| format!(" ({})", f.display())).unwrap_or_default();
            warn(format!("satex: {shown}: {key} ignored: only the user's own config{own}, --config or --set sets it"));
        }
    }
    anchor_frozen(&mut incoming, path);
    let fits = |incoming: &serde_yaml_ng::Value| {
        let mut candidate = base.clone();
        merge_value(&mut candidate, incoming);
        read_checked(candidate.clone()).map(|_| candidate)
    };
    let ignored = |key: &str, e: &str| match e.strip_prefix("unknown field `").and_then(|r| r.split('`').next()) {
        Some(name) if key.rsplit('.').next() == Some(name) => {
            let paths = paths();
            let near = crate::util::nearest::closest(key, &paths).filter(|near| *near != key);
            let near = near.map_or(String::new(), |near| format!(". Did you mean `{near}`?"));
            warn(format!("satex: {shown}: warning: unknown key `{key}` ignored, the rest of the file applies{near}"));
        }
        _ => warn(format!("satex: {shown}: warning: `{key}` ignored: {e}, the rest of the file applies")),
    };
    // An unknown (or removed) key or a wrong value is dropped with a warning naming it; the rest of the file
    // applies.
    let mut swept = false;
    loop {
        let e = match fits(&incoming) {
            Ok(candidate) => {
                *base = candidate;
                return files.push(path.to_path_buf());
            }
            Err(e) => e,
        };
        // All that are wrong by themselves go in one pass: a pass each would take cubic time.
        if !std::mem::replace(&mut swept, true) {
            for at in leaf_paths(&incoming) {
                let Some(value) = at.iter().try_fold(&incoming, |v, key| v.get(key.as_str())) else { continue };
                let alone = at.iter().rfold(value.clone(), |v, key| {
                    serde_yaml_ng::Value::Mapping([(key.as_str().into(), v)].into_iter().collect())
                });
                let Err(e) = fits(&alone) else { continue };
                // an unknown section is named, not each setting under it
                let name = e.strip_prefix("unknown field `").and_then(|r| r.split('`').next());
                let end = name.and_then(|name| at.iter().position(|k| k == name)).map_or(at.len(), |i| i + 1);
                let Some((name, parent)) = at[..end].split_last() else { continue };
                remove_key(&mut incoming, parent, name);
                ignored(&at[..end].join("."), &e);
            }
            continue;
        }
        // `incoming` without `name` under `parent`, if that changes the error
        let without = |parent: &[String], name: &str| {
            let mut without = incoming.clone();
            remove_key(&mut without, parent, name);
            (fits(&without).err().as_ref() != Some(&e))
                .then(|| (without, [parent, &[name.to_string()]].concat().join(".")))
        };
        let unknown = e.strip_prefix("unknown field `").and_then(|r| r.split('`').next());
        if let Some((without, key)) =
            unknown.and_then(|name| key_paths(&incoming, name).into_iter().find_map(|at| without(&at, name)))
        {
            ignored(&key, &e);
            incoming = without;
            continue;
        }
        // what is wrong only together with another setting: the one whose removal changes the error
        let leaves = leaf_paths(&incoming);
        let culprit = leaves.iter().find_map(|at| without(at.split_last()?.1, at.last()?));
        let Some((without, key)) = culprit else { return warn(format!("satex: {shown}: ignored: {e}")) };
        ignored(&key, &e);
        incoming = without;
    }
}

/// Calls `visit` on `value`, which stands at `at`, and on every value below it, outermost first.
fn walk(value: &serde_yaml_ng::Value, at: &mut Vec<String>, visit: &mut impl FnMut(&serde_yaml_ng::Value, &[String])) {
    visit(value, at);
    let serde_yaml_ng::Value::Mapping(map) = value else { return };
    for (k, v) in map {
        let Some(k) = k.as_str() else { continue };
        at.push(k.to_string());
        walk(v, at, visit);
        at.pop();
    }
}

fn key_paths(value: &serde_yaml_ng::Value, name: &str) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    walk(value, &mut Vec::new(), &mut |_, at| {
        if let Some((_, above)) = at.split_last().filter(|(key, _)| *key == name) {
            found.push(above.to_vec());
        }
    });
    found
}

fn leaf_paths(value: &serde_yaml_ng::Value) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    walk(value, &mut Vec::new(), &mut |v, at| {
        if !v.is_mapping() {
            found.push(at.to_vec());
        }
    });
    found
}

fn remove_key(value: &mut serde_yaml_ng::Value, at: &[String], name: &str) {
    let mut v = value;
    for k in at {
        let Some(next) = v.get_mut(k.as_str()) else { return };
        v = next;
    }
    if let serde_yaml_ng::Value::Mapping(map) = v {
        map.remove(name);
    }
}

/// Merges `incoming` onto `base`: a mapping merges key by key, recursively, anything else replaces
/// `base`, but null (a section whose entries are all commented out) leaves a mapping as it is.
/// A mapping key with a trailing `+` appends its sequence to the same-named sequence in `base`.
/// On anything but two sequences the `+` means nothing.
fn merge_value(base: &mut serde_yaml_ng::Value, incoming: &serde_yaml_ng::Value) {
    use serde_yaml_ng::Value;
    let (Value::Mapping(base_map), Value::Mapping(incoming_map)) = (&mut *base, incoming) else {
        if !(base.is_mapping() && incoming.is_null()) {
            *base = incoming.clone();
        }
        return;
    };
    for (key, value) in incoming_map {
        if let Value::String(name) = key
            && let Some(stripped) = name.strip_suffix('+')
        {
            let target = Value::String(stripped.to_string());
            match (base_map.get_mut(&target), value) {
                (Some(Value::Sequence(existing)), Value::Sequence(added)) => existing.extend(added.clone()),
                (Some(existing), _) => merge_value(existing, value),
                (None, _) => drop(base_map.insert(target, value.clone())),
            }
            continue;
        }
        match base_map.get_mut(key) {
            Some(existing) => merge_value(existing, value),
            None => {
                base_map.insert(key.clone(), value.clone());
            }
        }
    }
}

/// Whether `path` is the file `name` names: a trailing part of the path,
/// with or without the `.tex` extension.
pub fn names_file(path: &str, name: &str) -> bool {
    let path = std::path::Path::new(path);
    path.ends_with(name) || path.ends_with(format!("{name}.tex"))
}

pub fn keys() -> serde_json::Map<String, serde_json::Value> {
    fn walk(prefix: &str, v: &serde_json::Value, out: &mut serde_json::Map<String, serde_json::Value>) {
        match v {
            serde_json::Value::Object(m) if !m.is_empty() => {
                for (k, v) in m {
                    walk(&if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") }, v, out);
                }
            }
            _ => drop(out.insert(prefix.to_string(), v.clone())),
        }
    }
    let mut out = serde_json::Map::new();
    walk("", &serde_json::to_value(Config::default()).unwrap_or_default(), &mut out);
    out
}

fn paths() -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for key in keys().keys() {
        all.extend(key.match_indices('.').map(|(at, _)| key[..at].to_string()));
        all.push(key.clone());
    }
    all
}

/// What `documented`, the repository's own `satex.yaml`, says about each
/// dotted key: its description (`key: value  # text`, a comment alone on a
/// line goes on) and the `#! affects:`, `#! example:` and `#! range:` lines
/// under it, and `#! plugin:`, the plugin whose work the key steers.
#[derive(Default)]
struct Documented {
    description: String,
    affects: Vec<String>,
    example: Vec<String>,
    range: Option<(f64, f64)>,
    plugin: Option<String>,
    /// `#! category:`, the group a type plugin's settings belong to.
    category: Option<String>,
    /// `#! option: value: text` lines: the values a setting takes and what each means.
    options: Vec<(String, String)>,
}

/// Each setting with a description in the reference `satex.yaml`, sorted: its dotted key, its default and the
/// description with the values it takes. A section's own entry has no default.
pub fn described() -> Vec<(String, Option<serde_json::Value>, String)> {
    let defaults = keys();
    let mut all: Vec<_> = documented_keys(include_str!(env!("SATEX_REFERENCE")))
        .into_iter()
        .map(|(key, d)| {
            let options = d.options.iter().map(|(value, text)| format!(". `{value}`: {text}"));
            let text = d.description + &options.collect::<String>();
            (key.clone(), defaults.get(&key).cloned(), text)
        })
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

/// What serde `said` of a wrong type, with the type as someone writing YAML names it, not Rust.
fn in_yaml_words(said: &str) -> String {
    let Some((found, expected)) = said.rsplit_once(", expected ") else { return said.to_string() };
    let name = match expected {
        "a sequence" => "a list, like `[a, b]`",
        "a boolean" => "`true` or `false`",
        "a string" => "a text",
        "parsable string" => "a size, like `8GiB`",
        "f32" | "f64" => "a number",
        "usize" | "u8" | "u16" | "u32" | "u64" => "a whole number, 0 or more",
        "isize" | "i8" | "i16" | "i32" | "i64" => "a whole number",
        _ => return said.to_string(),
    };
    format!("{found}, expected {name}")
}

/// What `value` must be instead, where the reference lists the values of `doc`'s key and it is none of them.
fn none_of(value: &str, doc: &Documented) -> Option<String> {
    let names: Vec<&str> = doc.options.iter().map(|(o, _)| o.as_str()).collect();
    (!names.is_empty() && !names.contains(&value)).then(|| format!("`{value}` is none of {}", names.join(", ")))
}

/// The config `tree` holds, each value within the `#! range:` and among the `#! option:`s the reference `satex.yaml`
/// gives its key: what the reference promises is what loads. `Err` says what the first other value must be.
fn read_checked(tree: serde_yaml_ng::Value) -> Result<Config, String> {
    use serde_yaml_ng::Value;
    static BOUNDS: std::sync::LazyLock<Vec<(String, Documented)>> = std::sync::LazyLock::new(|| {
        let about = documented_keys(include_str!(env!("SATEX_REFERENCE")));
        let mut bounds: Vec<_> =
            about.into_iter().filter(|(_, d)| d.range.is_some() || !d.options.is_empty()).collect();
        bounds.sort_by(|a, b| a.0.cmp(&b.0));
        bounds
    });
    // a number or `false` where the reference lists names: serde names its own type, not the names
    let unnamed = BOUNDS.iter().filter(|(_, doc)| !doc.options.is_empty()).find_map(|(path, doc)| {
        let value = match path.split('.').try_fold(&tree, |v, key| v.get(key))? {
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            _ => return None,
        };
        none_of(&value, doc)
    });
    let config: Config =
        serde_yaml_ng::from_value(tree).map_err(|e| unnamed.unwrap_or_else(|| in_yaml_words(&e.to_string())))?;
    // a value's own spelling, whichever of them was read
    let read = serde_yaml_ng::to_value(&config).map_err(|e| e.to_string())?;
    let mut below = None;
    walk(&read, &mut Vec::new(), &mut |v, at| {
        let ranged = || BOUNDS.iter().any(|(path, doc)| doc.range.is_some() && *path == at.join("."));
        if let Some(n) = v.as_f64().filter(|n| *n < 0.0 && at.first().is_some_and(|k| k != "profiles") && !ranged()) {
            below.get_or_insert_with(|| format!("{n} is below 0"));
        }
    });
    if let Some(said) = below {
        return Err(said);
    }
    check_profiles(&config.profiles, &read)?;
    for (path, doc) in BOUNDS.iter() {
        let Some(value) = path.split('.').try_fold(&read, |v, key| v.get(key)) else { continue };
        if let (Some((lo, hi)), Some(n)) = (doc.range, value.as_f64())
            && !(lo..=hi).contains(&n)
        {
            return Err(format!("{n} is outside {lo} to {hi}"));
        }
        let items = value.as_sequence().map_or(std::slice::from_ref(value), Vec::as_slice);
        if let Some(said) = items.iter().filter_map(Value::as_str).find_map(|v| none_of(v, doc)) {
            return Err(said);
        }
    }
    Ok(config)
}

/// Refuses in a `profiles.*` block what the settings themselves refuse, so that a block no run applied yet is not
/// accepted in silence.
fn check_profiles(profiles: &Profiles, tree: &serde_yaml_ng::Value) -> Result<(), String> {
    let built = Profiles::default();
    for &profile in Profile::ALL {
        let block = profiles.get(profile);
        if !block.is_mapping() || block == built.get(profile) {
            continue;
        }
        let mut block = block.clone();
        migrate_legacy(&mut block, &format!("profiles.{}", profile.as_str()));
        let mut merged = tree.clone();
        if let Some(map) = merged.as_mapping_mut() {
            map.remove("profiles");
        }
        merge_value(&mut merged, &block);
        read_checked(merged)?;
    }
    Ok(())
}

fn documented_keys(documented: &str) -> std::collections::HashMap<String, Documented> {
    let mut about: std::collections::HashMap<String, Documented> = Default::default();
    let (mut path, mut last): (Vec<(usize, String)>, Option<String>) = (Vec::new(), None);
    for line in documented.lines() {
        let indent = line.len() - line.trim_start().len();
        let text = line.trim_start();
        if let Some(meta) = text.strip_prefix("#!") {
            let Some(entry) = last.as_ref().and_then(|key| about.get_mut(key)) else { continue };
            match meta.trim().split_once(':').map(|(k, v)| (k.trim(), v.trim())) {
                Some(("affects", v)) => entry.affects.extend(v.split(',').map(|a| a.trim().to_string())),
                Some(("example", v)) => entry.example.push(v.to_string()),
                Some(("plugin", v)) => entry.plugin = Some(v.to_string()),
                Some(("category", v)) => entry.category = Some(v.to_string()),
                Some(("option", v)) => {
                    if let Some((value, text)) = v.split_once(':') {
                        entry.options.push((value.trim().to_string(), text.trim().to_string()));
                    }
                }
                Some(("range", v)) => {
                    entry.range = v.split_once("..").and_then(|(lo, hi)| Some((lo.parse().ok()?, hi.parse().ok()?)))
                }
                _ => {}
            }
            continue;
        }
        // A commented-out setting (`# engine: pdftex  # …`) documents that key.
        let commented = text.strip_prefix('#').map(str::trim_start).filter(|c| setting_line(c));
        let text = commented.unwrap_or(text);
        if let Some(more) = text.strip_prefix('#').filter(|_| indent > 0) {
            if let Some(entry) =
                last.as_ref().and_then(|key| about.get_mut(key)).filter(|_| !more.trim_start().starts_with('-'))
            {
                entry.description = format!("{} {}", entry.description, more.trim());
            }
            continue;
        }
        let Some((key, rest)) = text.split_once(':').filter(|(k, _)| !k.is_empty() && !k.starts_with(['#', '-']))
        else {
            continue;
        };
        path.retain(|(i, _)| *i < indent);
        path.push((indent, key.trim().to_string()));
        let dotted = path.iter().map(|(_, k)| k.as_str()).collect::<Vec<_>>().join(".");
        let description = rest.split_once(" # ").map(|(_, c)| c.trim().to_string()).unwrap_or_default();
        about.insert(dotted.clone(), Documented { description, ..Documented::default() });
        last = Some(dotted);
    }
    about
}

/// Whether a comment's text is a setting, `key: value` with a plain key.
fn setting_line(text: &str) -> bool {
    text.split_once(':').is_some_and(|(key, value)| {
        !key.is_empty()
            && key.chars().all(|c| c.is_ascii_alphanumeric() || "_.".contains(c))
            && !value.trim().is_empty()
    })
}

/// The values a setting whose default is unset may take, from its type's
/// own list of spellings.
fn choices(path: &str) -> Option<Vec<&'static str>> {
    fn spell<T: Copy>(all: &[T], as_str: fn(T) -> &'static str) -> Option<Vec<&'static str>> {
        Some(all.iter().map(|&value| as_str(value)).collect())
    }
    match path {
        "engine" => Some(Engine::NAMES.to_vec()),
        "kernel" => spell(crate::plugins::Kernel::ALL, crate::plugins::Kernel::as_str),
        "provider" => spell(crate::plugins::Provider::ALL, crate::plugins::Provider::as_str),
        "platform" => spell(crate::plugins::Platform::ALL, crate::plugins::Platform::as_str),
        "output" => spell(crate::plugins::Output::ALL, crate::plugins::Output::as_str),
        "profile" => spell(Profile::ALL, Profile::as_str),
        "shell_escape" => spell(ShellEscape::ALL, ShellEscape::as_str),
        "bib.backend" => spell(crate::plugins::bib::Backend::ALL, crate::plugins::bib::Backend::as_str),
        "interaction" => spell(Interaction::ALL, Interaction::as_str),
        "lints.fail-on" => spell(FailOn::ALL, FailOn::as_str),
        "cache.background" | "texmf.missing" => spell(Consent::ALL, Consent::as_str),
        "texmf.packages" => spell(PackageSource::ALL, PackageSource::as_str),
        "compile.snapshots" => spell(Snapshots::ALL, Snapshots::as_str),
        _ => None,
    }
}

/// The JSON schema of `satex.yaml` (`satex.schema.json`): each key with the
/// type and value [`Config::default`] gives it, described by
/// [`documented_keys`]. Enumerated settings list their values, lists their
/// items' type, and counts their bounds: never below 0 unless a range says so.
pub fn schema(documented: &str) -> serde_json::Value {
    use serde_json::{Value, json};
    let about = documented_keys(documented);
    fn item(v: Option<&Value>) -> Value {
        match v {
            Some(Value::Object(m)) => json!({
                "type": "object",
                "properties": m.keys().map(|k| (k.clone(), json!({ "type": "string" }))).collect::<serde_json::Map<_, _>>(),
                "minProperties": 1,
                "maxProperties": 1,
            }),
            Some(Value::Number(n)) if n.is_f64() => json!({ "type": "number" }),
            Some(Value::Number(_)) => json!({ "type": "integer", "minimum": 0 }),
            Some(Value::Bool(_)) => json!({ "type": "boolean" }),
            _ => json!({ "type": "string" }),
        }
    }
    fn walk(path: &str, v: &Value, about: &std::collections::HashMap<String, Documented>) -> Value {
        let mut out = match v {
            Value::Object(m) => json!({
                "type": "object",
                "properties": m.iter().map(|(k, v)| {
                    let p = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                    (k.clone(), walk(&p, v, about))
                }).collect::<serde_json::Map<_, _>>(),
            }),
            Value::Bool(_) => json!({ "type": "boolean" }),
            Value::Number(n) if n.is_f64() => json!({ "type": "number", "minimum": 0 }),
            Value::Number(_) => json!({ "type": "integer", "minimum": 0 }),
            Value::String(_) => json!({ "type": "string" }),
            Value::Array(a) => json!({ "type": "array", "items": item(a.first()) }),
            Value::Null => json!({}),
        };
        if let Some(values) = choices(path) {
            out["type"] = json!("string");
            out["enum"] = json!(values);
        }
        // `#! option:` lines name the values and say what each means (VS Code's `enumDescriptions`). A list takes them as its items.
        if let Some(doc) = about.get(path).filter(|d| !d.options.is_empty()) {
            let names: Vec<String> = doc.options.iter().map(|(o, _)| o.clone()).collect();
            let values: Vec<String> = match out["enum"].as_array().or_else(|| out["items"]["enum"].as_array()) {
                Some(values) => values.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
                None => names.clone(),
            };
            let descriptions: Vec<String> = values
                .iter()
                .map(|v| doc.options.iter().find(|(o, _)| o == v).map(|(_, t)| t.clone()).unwrap_or_default())
                .collect();
            if out["type"] == "array" {
                if out["items"]["enum"].is_null() {
                    out["items"] = json!({ "type": "string", "enum": names });
                }
                out["items"]["enumDescriptions"] = json!(descriptions);
            } else {
                if out["enum"].is_null() {
                    out["enum"] = json!(names);
                }
                out["enumDescriptions"] = json!(descriptions);
            }
        }
        if path == "clock" {
            out = json!({ "oneOf": [
                { "type": "string", "enum": ["now", "unknown"] },
                { "type": "string", "pattern": r"^\d{4}-\d{2}-\d{2}(T\d{2}:\d{2}(:\d{2})?(Z|[+-]\d{2}:\d{2})?)?$" },
            ] });
        }
        if !matches!(v, Value::Object(_) | Value::Null) {
            out["default"] = v.clone();
        }
        if let Some(doc) = about.get(path) {
            if !doc.description.is_empty() {
                out["description"] = json!(doc.description.trim());
            }
            if !doc.affects.is_empty() {
                out["x-affects"] = json!(doc.affects);
            }
            if !doc.example.is_empty() {
                out["x-example"] = json!(doc.example.join("\n"));
            }
            if let Some(plugin) = &doc.plugin {
                out["x-plugin"] = json!(plugin);
            }
            if let Some(category) = &doc.category {
                out["x-category"] = json!(category);
            }
            if let Some((lo, hi)) = doc.range {
                let bound = |x: f64| if x.fract() == 0.0 { json!(x as i64) } else { json!(x) };
                out["minimum"] = bound(lo);
                out["maximum"] = bound(hi);
            }
        }
        out
    }
    let mut out = walk("", &serde_json::to_value(Config::default()).unwrap_or_default(), &about);
    out["$schema"] = json!("http://json-schema.org/draft-07/schema#");
    out["title"] = json!("satex.yaml");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `--set engine=lualatex` must work, and a cache holds the engine's place in the list, whatever name was used.
    #[test]
    fn every_program_is_an_engine_setting() {
        assert!(Engine::ALL.iter().all(|e| Engine::NAMES.contains(&e.as_str())));
        for name in Engine::NAMES {
            let magic =
                crate::plugins::Plugins::sniff_engine(&Config::default(), &format!("% !TEX program = {name}\n"));
            let mut set = Config::default();
            set.set("engine", name).unwrap();
            let file: Config =
                serde_yaml_ng::from_str(&format!("engine: {name}\ncache: {{index: {{engines: [{name}]}}}}")).unwrap();
            let engine = Engine::named(name).unwrap().1;
            assert_eq!((set.engine, file.engine), (Some(engine), Some(engine)), "{name}");
            assert_eq!(file.cache.index.engines, [engine], "{name}");
            assert_eq!(magic, engine, "{name}");
        }
        assert!(Config::default().set("engine", "luatexx").is_err());
        for (at, engine) in Engine::ALL.iter().enumerate() {
            let stored = postcard::to_allocvec(engine).unwrap();
            assert_eq!((&stored[..], postcard::from_bytes(&stored)), (&[at as u8][..], Ok(*engine)));
        }
    }

    /// A size must read back to the same bytes, and report settings must not change the kernel cache.
    #[test]
    fn a_report_s_settings_make_no_other_kernel() {
        let editor = Config { record_arguments: true, call_rows: false, ..Config::default() };
        let of = |cfg: Config| serde_json::to_value(cfg.kernel(true)).unwrap();
        assert_eq!(of(editor), of(Config::default()));
    }

    #[test]
    fn a_size_survives_a_copy_through_text() {
        for bytes in [47_629_207u64, 57_101_996, 1, 2 << 30, 0] {
            let mut cfg = Config::default();
            cfg.limits.cache_size = bytesize::ByteSize::b(bytes);
            let text = serde_json::to_string(&cfg).unwrap();
            let back: Config = serde_json::from_str(&text).unwrap();
            assert_eq!(back.limits.cache_size.as_u64(), bytes, "{text}");
        }
    }

    #[test]
    fn no_cache_setting_keys_the_interpretation() {
        let key = |c: &Config| serde_json::to_string(&c.interpretation(&|p| p.clone(), Default::default())).unwrap();
        let mut off = Config::default();
        (off.cache.kernel_build, off.cache.document) = (false, false);
        (off.texmf.missing, off.texmf.packages) = (Consent::Yes, PackageSource::Downloaded);
        off.texmf.repository = "https://mirror.example/tlnet".into();
        assert_eq!(key(&Config::default()), key(&off));
    }

    #[test]
    fn the_thread_limit_is_the_number_of_workers() {
        let limits = |threads| Limits { threads, ..Limits::default() };
        assert_eq!((limits(1).workers(8), limits(3).workers(2)), (1, 3), "a set limit is the number");
        assert!((1..=4).contains(&limits(0).workers(4)), "unset, a pool takes what its work gains from");
    }

    #[test]
    fn the_analysis_key_holds_every_setting_but_the_output_only_ones() {
        let value = serde_json::to_value(Config::default()).expect("settings");
        let base = Config::default().analysis_key();
        for name in OUTPUT_ONLY {
            let pointer = format!("/{}", name.replace('.', "/"));
            assert!(value.pointer(&pointer).is_some(), "{name} names a setting");
        }
        for name in value.as_object().expect("a map").keys().filter(|name| !OUTPUT_ONLY.contains(&name.as_str())) {
            assert!(base.contains(&format!("\"{name}\":")), "{name} is in the key");
        }
        let mut loud = Config { verbose: 4, timings: true, ..Config::default() };
        (loud.cache.dir, loud.cache.keep_versions) = (Some("elsewhere".into()), 0);
        (loud.cache.background, loud.limits.cache_size) = (Consent::No, bytesize::ByteSize::b(1));
        assert_eq!(loud.analysis_key(), base, "output-only settings leave the key alone");
        let mut other = Config { fast: !Config::default().fast, ..Config::default() };
        assert_ne!(other.analysis_key(), base, "a setting of the analysis changes the key");
        (other.fast, other.cache.tail) = (Config::default().fast, 1);
        assert_ne!(other.analysis_key(), base, "so does one beside an output-only setting");
    }

    #[test]
    fn runs_nested_on_one_stack_share_the_allowance() {
        let (outer, inner) = on_one_stack(|outer| (outer, std::hint::black_box(on_one_stack(|inner| inner))));
        assert_eq!(inner, outer);
        let deeper = std::hint::black_box([0u8; 4096]);
        let next = on_one_stack(|base| base);
        assert!(next.abs_diff(stack_here()) < 4096 * 4, "{next} {}", deeper.len());
        assert!(std::panic::catch_unwind(|| on_one_stack(|_| -> usize { panic!("an abandoned run") })).is_err());
        let fresh = std::thread::spawn(|| on_one_stack(|base| base.abs_diff(stack_here()))).join().unwrap();
        assert!(fresh < 4096 * 4, "{fresh}");
    }

    #[test]
    fn a_scalar_is_set_in_place() {
        assert_eq!(with_scalar("", &["cache"], "background", "yes").unwrap(), "cache:\n  background: yes\n");
        let text = "# mine\ncache:\n    dir: /c  # here\nlint_off: [x]\n";
        let set = with_scalar(text, &["cache"], "background", "no").unwrap();
        assert_eq!(set, "# mine\ncache:\n    dir: /c  # here\n    background: no\nlint_off: [x]\n");
        let again = with_scalar(&set, &["cache"], "background", "yes").unwrap();
        assert_eq!(again.matches("background").count(), 1, "{again}");
        assert!(again.contains("    background: yes\n"));
        // An inline mapping of scalars is unfolded, its comment kept; one
        // with nested values cannot be, and is left alone.
        let unfolded =
            with_scalar("cache: {dir: /c, document: false}  # mine\nx: 1\n", &["cache"], "background", "yes");
        assert_eq!(
            unfolded.as_deref(),
            Some("cache:  # mine\n  dir: /c\n  document: false\n  background: yes\nx: 1\n")
        );
        assert_eq!(with_scalar("cache: {index: {class: book}}\n", &["cache"], "background", "yes"), None);
    }

    /// A kill mid-write must leave no half config.
    #[test]
    fn a_recorded_scalar_keeps_line_endings_permissions_and_links() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join(format!("target/scratch/config-record-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real.yaml");
        std::fs::write(&real, "# mine\r\nlint_off: [x]\r\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
            std::os::unix::fs::symlink(&real, dir.join(FILE_NAME)).unwrap();
        }
        #[cfg(not(unix))]
        std::fs::copy(&real, dir.join(FILE_NAME)).unwrap();
        let link = dir.join(FILE_NAME);
        record_scalar(&link, &["cache"], "background", "yes").unwrap();
        let text = std::fs::read_to_string(&link).unwrap();
        assert_eq!(text, "# mine\r\nlint_off: [x]\r\ncache:\r\n  background: yes\r\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "still a link");
            assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(!dir.join(format!(".{}.tmp", "real.yaml")).exists(), "no temporary left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A project (maybe someone else's) must not start a background process.
    #[test]
    fn only_the_user_config_sets_cache_background() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join(format!("target/scratch/config-user-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(FILE_NAME);
        std::fs::write(&file, "cache:\n  background: yes\n").unwrap();
        let mut value = serde_yaml_ng::to_value(Config::default()).unwrap();
        let ((), said) = warned(|| merge_file(&mut value, &file, &mut Vec::new(), Layer::Project));
        assert!(said.iter().any(|w| w.contains("cache.background ignored")), "{said:?}");
        let project: Config = serde_yaml_ng::from_value(value).unwrap();
        assert_eq!(project.cache.background, Consent::Ask);
        let mut value = serde_yaml_ng::to_value(Config::default()).unwrap();
        merge_file(&mut value, &file, &mut Vec::new(), Layer::User);
        let ((), said) = warned(|| merge_file(&mut value, &file, &mut Vec::new(), Layer::Project));
        assert!(said.is_empty(), "{said:?}");
        let user: Config = serde_yaml_ng::from_value(value).unwrap();
        assert_eq!(user.cache.background, Consent::Yes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_repo_satex_yaml_lists_the_same_limits_as_limits_default() {
        let path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).join(FILE_NAME);
        let cfg = Config::read(&path).expect("repo satex.yaml reads as a Config");
        assert_eq!(cfg.limits, Limits::default());
        assert_eq!(cfg.conventions, Conventions::default());
    }

    #[test]
    fn every_convention_is_documented() {
        let documented =
            std::fs::read_to_string(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).join(FILE_NAME)).unwrap();
        let about = documented_keys(&documented);
        let schema = schema(&documented);
        let missing: Vec<String> = keys()
            .keys()
            .filter(|k| k.starts_with("conventions.") && !k.starts_with("conventions.signatures."))
            .filter(|k| {
                // a map's entries are documented by the map
                let parts: Vec<&str> = k.split('.').collect();
                !(2..=parts.len()).any(|n| about.get(&parts[..n].join(".")).is_some_and(|d| !d.description.is_empty()))
            })
            .cloned()
            .collect();
        assert!(missing.is_empty(), "undocumented: {missing:?}");
        assert!(schema["properties"]["magic"]["properties"]["arara"]["x-plugin"] == "magic");
    }

    #[test]
    fn an_option_is_set_by_its_path_in_the_file() {
        let mut cfg = Config::default();
        cfg.set("limits.trace", "10").unwrap();
        cfg.set("load.inputs", "false").unwrap();
        assert_eq!(cfg.limits.trace, 10);
        assert!(!cfg.load.inputs);
        assert!(cfg.set("limits.bogus", "1").is_err());
        let before = cfg.lint_off.len();
        cfg.set("lint_off+", "[unused-label]").unwrap();
        assert_eq!((cfg.lint_off.len(), cfg.lint_off.last().map(String::as_str)), (before + 1, Some("unused-label")));
        assert!(cfg.set("limits.trace+", "[1]").is_err());
        assert!(cfg.set("limits.trace", "many").is_err());
    }

    #[test]
    fn degrade_at_percent_is_a_percentage() {
        let mut cfg = Config::default();
        assert_eq!(cfg.limits.degrade_at_percent, 100);
        cfg.set("limits.degrade_at_percent", "70").unwrap();
        assert_eq!(cfg.limits.degrade_at_percent, 70);
        assert!(cfg.set("limits.degrade_at_percent", "120").is_err());
        assert_eq!(cfg.limits.degrade_at_percent, 70);
    }

    #[test]
    fn set_still_accepts_the_old_flat_path() {
        let mut cfg = Config::default();
        cfg.set("load_packages", "false").unwrap();
        cfg.set("cache_index.auto", "false").unwrap();
        cfg.set("cache", "false").unwrap();
        assert!(!cfg.load.packages);
        assert!(!cfg.cache.index.auto);
        assert!(!cfg.cache.enabled);
    }

    #[test]
    fn set_names_the_options_where_an_unknown_path_stops() {
        let e = Config::default().set("limits.memry", "1G").unwrap_err();
        assert!(e.ends_with("Did you mean `limits.memory`?"), "{e}");
        let e = Config::default().set("limits.xyzzy", "1").unwrap_err();
        assert!(e.contains("Options there:") && e.ends_with(" more"), "{e}");
    }

    #[test]
    fn a_value_outside_its_documented_range_is_refused() {
        let checked = |c: &Config| read_checked(serde_yaml_ng::to_value(c).unwrap());
        assert!(checked(&Config::default()).is_ok(), "{:?}", checked(&Config::default()).err());
        for (key, bad, good) in [
            ("conventions.quotes.ligature", "11", "4"),
            ("conventions.lengths.unit", "furlong", "mm"),
            ("playground.math_inline", "bogus", "$"),
            ("playground.typeset_layers", "[boxes, nope]", "[boxes]"),
        ] {
            let e = Config::default().set(key, bad).unwrap_err();
            assert!(e.starts_with(key) && (e.contains("outside") || e.contains("none of")), "{e}");
            Config::default().set(key, good).unwrap();
        }
        let mut cfg = Config::default();
        // a block no run applied yet is checked too
        let e = cfg.set("profiles.package", "{conventions: {quotes: {ligature: 11}}}").unwrap_err();
        assert!(e.starts_with("profiles.package") && e.contains("outside"), "{e}");
        // in a file the one setting is left out, the rest applies
        let dir = crate::util::TestDir::new("config-range-test");
        write(&dir, "satex.yaml", "conventions:\n  quotes:\n    ligature: 11\n  lengths:\n    unit: mm\n");
        let (cfg, _) = Config::discover_layers(&dir);
        assert_eq!((cfg.conventions.quotes.ligature, cfg.conventions.lengths.unit.as_str()), (3, "mm"));
    }

    fn fresh(name: &str) -> crate::util::TestDir {
        let dir = crate::util::TestDir::new(name);
        std::fs::create_dir_all(dir.join("project")).unwrap();
        dir
    }

    fn write(dir: &Path, name: &str, text: &str) {
        std::fs::write(dir.join(name), text).unwrap();
    }

    #[test]
    fn ancestor_layers_merge_outer_first_and_a_list_replaces() {
        let dir = fresh("config-merge");
        let inner = dir.join("project");
        write(&dir, "satex.yaml", "load_packages: false\nskip_packages: [a]\n");
        write(&inner, "satex.yaml", "load_classes: false\nskip_packages: [b]\n");
        let (cfg, files) = Config::discover_layers(&inner);
        assert!(!cfg.load.packages);
        assert!(!cfg.load.classes);
        assert_eq!(cfg.load.skip, vec!["b".to_string()]);
        assert!(files.ends_with(&[dir.join("satex.yaml"), inner.join("satex.yaml")]));
    }

    #[test]
    fn a_project_does_not_choose_the_cache_or_reach_the_network() {
        let dir = fresh("config-user-keys");
        write(
            &dir,
            "satex.yaml",
            "project: {ignore_other_configs: true}\ncache: {dir: ./c, enabled: false}\nplugins: {packages: true}\n",
        );
        let (cfg, _) = Config::discover_layers(&dir);
        assert_eq!(cfg.cache.dir, None);
        assert!(!cfg.plugins.packages);
        assert!(!cfg.cache.enabled);
    }

    #[test]
    fn an_unknown_key_is_dropped_and_the_rest_applies() {
        let dir = fresh("config-unknown-key");
        write(
            &dir,
            "satex.yaml",
            "limits: {stall_tokens: 5, widen_after: 2, region_share: 3}\nload: {classes: false}\n",
        );
        let (cfg, files) = Config::discover_layers(&dir);
        assert_eq!(cfg.limits.widen_after, 2);
        assert!(!cfg.load.classes);
        assert_eq!(files.last(), Some(&dir.join("satex.yaml")));
    }

    #[test]
    fn texlive_range_reads_every_form() {
        let read = |yaml: &str| serde_yaml_ng::from_str::<Texlive>(yaml).unwrap();
        assert!(Texlive::default().wanted().unwrap().is_none());
        let t = read("{min: 2020, max: latest}");
        assert_eq!(t.wanted().unwrap(), Some((Some(2020), None, &[][..])));
        assert_eq!(read("{years: [2019, 2025]}").wanted().unwrap(), Some((None, None, &[2019, 2025][..])));
        assert!(read("{years: [2019], min: 2020}").wanted().is_err());
        assert!(serde_yaml_ng::from_str::<Texlive>("{max: newest}").is_err());
        let mut t = Texlive::default();
        t.restrict("2019..2026").unwrap();
        assert_eq!((t.min, t.max), (Some(2019), Some(2026)));
        t.restrict("..latest").unwrap();
        assert_eq!((t.min, t.max), (None, None));
        t.restrict("2019,2022").unwrap();
        assert_eq!((t.min, t.years.as_slice()), (None, &[2019, 2022][..]));
        assert!(t.restrict("20x9..").is_err());
    }

    #[test]
    fn new_style_nested_keys_load_the_same_way() {
        let dir = fresh("config-merge-new-style");
        let inner = dir.join("project");
        write(&dir, "satex.yaml", "load: {packages: false}\ntexlive: {year: 2026}\n");
        write(&inner, "satex.yaml", "load: {classes: false}\n");
        let (cfg, _) = Config::discover_layers(&inner);
        assert!(!cfg.load.packages);
        assert!(!cfg.load.classes);
        assert_eq!(cfg.texlive.year, Some(2026));
    }

    #[test]
    fn a_trailing_plus_appends_to_the_outer_list() {
        let dir = fresh("config-merge-append");
        let inner = dir.join("project");
        write(&dir, "satex.yaml", "skip_packages: [a]\n");
        write(&inner, "satex.yaml", "skip_packages+: [b]\n");
        let (cfg, _) = Config::discover_layers(&inner);
        assert_eq!(cfg.load.skip, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn a_profile_can_extend_another_with_merge_keys() {
        let dir = fresh("config-profile-extends");
        write(
            &dir,
            "satex.yaml",
            "profiles:\n  document: &library\n    at_letter: true\n    lint_off: [unused-label]\n  package:\n    <<: *library\n  class:\n    <<: *library\n    lint_off: [unused-label, microtype-available]\n",
        );
        let (mut cfg, _) = Config::discover_layers(&dir);
        cfg.apply_profile(Profile::Package).unwrap();
        assert!(cfg.at_letter);
        assert_eq!(cfg.lint_off, vec!["unused-label".to_string()]);
        let (mut cfg, _) = Config::discover_layers(&dir);
        cfg.apply_profile(Profile::Class).unwrap();
        assert!(cfg.at_letter);
        assert_eq!(cfg.lint_off, vec!["unused-label".to_string(), "microtype-available".to_string()]);
    }

    #[test]
    fn a_setting_that_does_not_fit_is_dropped_and_the_rest_applies() {
        let dir = fresh("config-merge-invalid");
        let inner = dir.join("project");
        write(&dir, "satex.yaml", "load_packages: false\n");
        write(&inner, "satex.yaml", "load: {classes: [1]}\nat_letter: true\n");
        let (cfg, files) = Config::discover_layers(&inner);
        assert!(!cfg.load.packages && cfg.at_letter);
        assert_eq!(cfg.load.classes, Load::default().classes);
        assert!(files.ends_with(&[dir.join("satex.yaml"), inner.join("satex.yaml")]), "{files:?}");
    }
    #[test]
    fn ignore_other_configs_makes_a_file_the_root() {
        let dir = crate::util::TestDir::new("cascade");
        let inner = dir.join("inner");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(dir.join(FILE_NAME), "load: {packages: false}\n").unwrap();
        std::fs::write(inner.join(FILE_NAME), "project: {ignore_other_configs: true}\nload: {classes: false}\n")
            .unwrap();
        let (cfg, files) = Config::discover_layers(&inner);
        assert_eq!(files, vec![inner.join(FILE_NAME)]);
        assert!(cfg.load.packages, "the file above the root is not read");
        assert!(!cfg.load.classes);
    }

    #[test]
    fn an_internal_pattern_that_is_none_is_said() {
        let conventions = Conventions { internal: vec!["[unclosed".into()], ..Default::default() };
        let (internal, said) = warned(|| conventions.is_internal("x"));
        assert!(!internal);
        assert!(said.iter().any(|w| w.contains("conventions.internal `[unclosed` ignored")), "{said:?}");
    }

    #[test]
    fn a_clock_is_an_iso_date_time_or_an_error() {
        for text in ["2026-09-2é", "2026-09-29é", "2026-09-29T10:00€", "2026-09-29x05:00", "2026-09-2905:00", "2026"]
        {
            assert!(text.parse::<Clock>().is_err(), "{text}: {:?}", text.parse::<Clock>());
        }
        for text in ["2026-09-29T12:00:00-00:30", "2026-09-29T12:00:00+05:45", "2026-09-29T12:00:00-11:00"] {
            assert_eq!(text.parse::<Clock>().unwrap().to_string(), text);
        }
    }

    #[test]
    fn frozen_globs_are_anchored() {
        let globs = |text: &str, path: &Path| -> Config {
            let mut value = serde_yaml_ng::from_str(text).unwrap();
            anchor_frozen(&mut value, path);
            let mut cfg = serde_yaml_ng::to_value(Config::default()).unwrap();
            merge_value(&mut cfg, &value);
            serde_yaml_ng::from_value(cfg).unwrap()
        };
        let bare = globs("project: {frozen: ['v/**']}", Path::new("ci.yaml"));
        assert!(Path::new(&bare.project.frozen[0]).is_absolute(), "{:?}", bare.project.frozen);

        let dir = fresh("config-frozen [final]");
        write(&dir.join("project"), "a.tex", "");
        let file = dir.join("project/a.tex").canonicalize().unwrap();
        let matches = |glob: &String| globset::Glob::new(glob).unwrap().compile_matcher().is_match(&file);
        let held = |cfg: &Config| cfg.project.frozen.iter().any(matches);
        let top = globs("project: {frozen: ['project/**']}", &dir.join(FILE_NAME));
        let mut block = globs("profiles: {package: {project: {frozen: ['project/**']}}}", &dir.join(FILE_NAME));
        let before = held(&block);
        block.apply_profile(Profile::Package).unwrap();
        assert_eq!((held(&top), before, held(&block)), (true, false, true), "{:?}", top.project.frozen);
    }

    /// The same mistake twice costs both settings, and a section of only comments costs none.
    #[test]
    fn a_mistake_costs_its_own_setting() {
        let dir = fresh("config-twice");
        let read = |text: &str| {
            write(&dir, FILE_NAME, text);
            let ((cfg, _), said) = warned(|| Config::discover_layers(&dir));
            (cfg.at_letter, cfg.load.packages, said.len())
        };
        let packages = Config::default().load.packages;
        assert_eq!(read("load: {packages: yes, classes: yes}\nat_letter: true\n"), (true, packages, 2));
        assert_eq!(read("load:\n  # packages: false\nat_letter: true\n"), (true, packages, 0));
    }

    #[test]
    fn a_style_choice_edits_the_list() {
        let off = |text: &str| with_listed(text, &[], "lint_off", "b");
        assert_eq!(off("# mine\r\nfast: true\r\n").unwrap(), "# mine\r\nfast: true\r\nlint_off+: [b]\r\n");
        assert_eq!(off("lint_off: [a]  # see [docs]\n").unwrap(), "lint_off: [a, b]  # see [docs]\n");
        assert_eq!(off("lint_off:  # see [docs]\n  - a\n"), None);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn several_sets_read_as_one_by_one() {
        let of = |sets: &[(&str, &str)]| sets.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        let tree =
            |cfg: &Config| (serde_yaml_ng::to_value(cfg).unwrap(), serde_yaml_ng::to_value(cfg.users()).unwrap());
        let start = || Config { user: Some(Default::default()), ..Config::default() };
        for sets in [
            &[("limits.seconds", "0"), ("clock", "2026-01-01T12:00:00Z"), ("cache.document", "false")][..],
            &[("lint_off+", "missing-nonbreaking-space"), ("limits.threads", "2")],
        ] {
            let (mut whole, mut single) = (start(), start());
            assert!(whole.set_all(&of(sets)), "{sets:?}");
            sets.iter().for_each(|(k, v)| single.set(k, v).unwrap());
            assert!(tree(&whole) == tree(&single) && tree(&whole) != tree(&start()), "{sets:?}");
        }
        for sets in [
            &[("limits.seconds", "x"), ("limits.seconds", "0")][..],
            &[("limits.seconds", "0"), ("limits.nothing", "0")],
            &[("limits.seconds", "0"), ("limits.threads", "many")],
            &[("cache", "{document: false}"), ("limits.seconds", "0")],
            &[("lint_off", "[]"), ("lint_off+", "a")],
        ] {
            let mut cfg = start();
            assert!(!cfg.set_all(&of(sets)) && tree(&cfg) == tree(&start()), "{sets:?}");
        }
    }

    #[test]
    fn no_setting_is_too_broken() {
        const OWN: [&str; 31] = [
            "limits",
            "precision",
            "lint",
            "rules",
            ":",
            ": ",
            "\n",
            "\n  ",
            "  ",
            "- ",
            "<<",
            "*a",
            "&a",
            "#",
            "'",
            "\"",
            ".",
            "+",
            "..",
            ",",
            "2025",
            "T",
            "Z",
            "-",
            ":00",
            "GiB",
            "4",
            "null",
            "true",
            "|",
            "?",
        ];
        let dir = crate::util::TestDir::new("broken-config");
        let file = dir.join("satex.yaml");
        let mut cfg = Config::default();
        for (i, text) in crate::util::broken(&OWN, 12, 1500).enumerate() {
            let _ = text.parse::<Clock>();
            let _ = format!("2025-01-01{text}").parse::<Clock>();
            let mut versions = cfg.texlive.clone();
            let _ = versions.restrict(&text);
            user_key(&text);
            migrate_set_path(&text);
            uncommented(&text);
            with_scalar(&text, &["lint", "a"], "b", &text);
            with_listed(&text, &["lint"], "a", &text);
            with_listed(&format!("a: {text}"), &[], "a", "é");
            if i % 10 == 0 {
                let _ = cfg.set(&text, &text);
                let _ = cfg.set("limits.memory", &text);
                std::fs::write(&file, &text).unwrap();
                Config::read(&file);
            }
        }
    }
}
