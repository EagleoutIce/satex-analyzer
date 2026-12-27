use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// `opaque_conditionals` entry standing for every switch the document's
/// own files declare with `\newif` and the like.
pub const EVERY_SWITCH: &str = "*";

/// A limit's value as a number, for reports.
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

/// Declares `Limits` once: struct, `Default`, [`Limits::value`] and [`Limits::is_precision`].
/// `=> precision` marks a limit that trades precision for a bounded search. `//` notes go
/// before the `///` docs because `satex-doc` reads the docs from this source.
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
            /// The value of the limit `limits.<key>` names, as a number.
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
/// What bounds the analysis. Reaching a limit stops that part of the run and records an
/// [`Imprecision`](crate::analysis::facts::Severity::Imprecision), so no input can make satex
/// loop or run out of memory.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
        /// Tokens the document may digest, and the kernel on top of that.
    pub steps: u64 = 4_000_000_000,
        /// Tokens one trial run of a command may read when a hover learns what it does. A sectioning
        /// command takes a few thousand, hyperref's `\GetTitleString` a million. Eight runs answer
        /// one question at most.
    pub probe_steps: u64 = 2_000_000,
        /// Tokens the trial calls of one lint rule may read together, an even part for each command it calls. What a
        /// part did not suffice for is said to be unchecked, so a lint's cost has a bound however many commands a
        /// package defines.
    pub rule_steps: u64 = 4_000_000,
        /// Tokens the `feature-model` query may run through to set the features of its packages, alone, through
        /// the rest of the load and two at a time. Past them a feature says what was left out. Reading the
        /// packages comes on top.
    pub feature_steps: u64 = 20_000_000,
        /// Packages a write may try for a name the run lacks, most loaded first, each as a small run
        /// of the call ([`crate::linter::shared::provider_for`]). 0 takes the most loaded untried.
    pub provider_probes: u32 = 4,
    // Measured: tikz with a `\node` reads 8M tokens on a cold cache.
        /// Tokens one such run may read. Past them the package counts as not taking the call. The
        /// same on every machine; `probe_seconds` only stops a stuck run.
    pub provider_steps: u64 = 100_000_000,
    // The real expl3 reads the Unicode data files while the kernel is built, once, then cached.
    pub format_steps: u64 = 9_000_000_000,
    // Measured on TeX Live 2026: the heaviest line takes 30M steps with pdfTeX, 32M with XeTeX
    // and 3M with LuaTeX. The default is 4 times the most.
        /// [`Limits::line_steps`] while the kernel is read. A line past it ends the kernel, as its
        /// rest would be read without what the line defines. 0 turns it off.
    #[serde(serialize_with = "bound_or_none")]
    pub format_line_steps: u64 = 128_000_000,
        /// How deep `\input` may nest.
    pub file_depth: u16 = 64,
        /// How often a macro may re-enter itself, and one call site expand without the source
        /// moving on. TeX loops are tail recursive.
    pub expansion_depth: u16 = 512,
    // Measured: kernel helpers (`\hexnumber@`, expl3 mappings) and pgfkeys over a long `\tikzset`
    // list re-expand one site this often without looping.
    pub site_expansions: u32 = 16_384,
    // Measured: the heaviest line of a long thesis takes 34-67M steps (about 30 s). The default
    // leaves over 7 times that.
        /// Steps the run may spend on one source line (the innermost file's line, a cache replay
        /// counts none) before the expansion above it is cut. What it wrote is widened, an unknown
        /// token stands for the rest, and the line reads on. Every later overrun skips the rest of
        /// the line. The run stops only with no line left to skip to. The termination guard. 0
        /// turns it off.
    #[serde(serialize_with = "bound_or_none")]
    pub line_steps: u64 = 500_000_000,
        /// [`Limits::line_steps`] once the document body has begun, where a line typesets rather
        /// than loads. 0 keeps `line_steps`.
    #[serde(serialize_with = "bound_or_none")]
    pub text_line_steps: u64 = 128_000_000,
        /// `site_forks` inside a value scan, as a factor: its arms join where the scan ends.
    pub scan_site_factor: u32 = 16,
        /// How many nested calls are recorded to be learned from or summarized.
    pub call_rec_depth: u16 = 64,
        /// Choices in output routines a run parts paths for before
        /// `analysis.assume_page_one_arm` applies.
    pub output_forks: u64 = 0,
        /// Overruns of one line's budget before the run stops: the hard bound of the guard.
    pub line_overruns: u32 = 16,
    // Measured on a thesis stalled at 60 waiting paths: an entry walked takes ~300 ns, a step
    // ~150 ns, so one entry costs at least a step.
        /// Map entries a join, compare or resume of paths walks, and tokens a loop of groups hulls,
        /// per step charged to the line. Work between steps counts against `line_steps` too.
    pub walk_per_step: u64 = 1,
    // Real walks open a few dozen texts in a step; past this many they take ~0.1 s.
        /// Texts the walks inside one step may open (macro bodies, one-of members). Past them a
        /// walk reads the rest as unknown. A walk is not a step, so it is bounded here.
    pub walk_texts: u64 = 100_000,
    // Measured: a `\newlabel` or `\@writefile` line takes a few thousand steps; one of unknown
    // text may take any number.
        /// Steps a written line may take when satex replays it to see what it names (labels,
        /// keys). Past them the line names nothing.
    pub replay_steps: u64 = 50_000,
    // Measured: the kernel's own `\if` chains report a handful of the same gap while still
    // progressing, and no document needed more than a few before the path repeated.
        /// How often one construct satex cannot follow may be met at one place before the
        /// expansion it is in is given up. A path that fails at a site once fails there on every
        /// round, so counting into the millions says nothing the first failure did not.
    #[serde(serialize_with = "bound_or_none")]
    pub repeat_failures: u32 = 8,
        /// Wall-clock seconds a run may take before it stops and says so; 0 for no limit. Like
        /// `memory`, it never changes where a path is cut before that stop.
    #[serde(serialize_with = "bound_or_none")]
    pub seconds: u64 = 600,
        /// Files and folders looked at below the `//` entries of one search path that is not from the environment
        /// ([`crate::project::paths::effective`]), links followed. Past them the rest of it is not searched. 0 for no
        /// limit.
    #[serde(serialize_with = "bound_or_none")]
    pub search_entries: u64 = crate::project::paths::SEARCH_ENTRIES,
        /// Seconds a run waits after the last sign of life of another process building the same
        /// cache before it builds the cache itself. The wait counts toward no step budget, so it is bounded here.
    pub lock_seconds: u64 = 60,
        /// Wall-clock seconds one probe document may take (a package tried for a command the run
        /// lacks), a backstop past `provider_steps`. A stopped probe counts as untried and is
        /// tried again by a later ask. 0 for no limit.
    #[serde(serialize_with = "bound_or_none")]
    pub probe_seconds: u64 = 20,
        /// How many undecided `\if` one command may split into paths. Past them the result is
        /// unknown text, reported as an `assumption`. Higher keeps more combinations apart and
        /// costs time.
    pub choices: u16 = 8 => precision,
        /// How many paths one place in a source line may start, over all paths. Past them an `\if`
        /// there is no longer followed both ways: the run takes the effects either branch may have
        /// (`site-forks-widened`). Lower finishes a `\foreach` with unknown bounds sooner but
        /// knows less. 0 turns it off.
    #[serde(serialize_with = "bound_or_none")]
    pub site_forks: u32 = 64 => precision,
    // Measured: `\the` of a count below 1000 reads apart into one, two and three digits
    // (pgfmath's octal path, a false error when merged); a 24-bit random number into eight would
    // fork past `site_forks`.
        /// How many digit counts a number of unknown digits is read apart into, one path each,
        /// when TeX reads it digit by digit (`\the\count` of 0..214: one, two, three digits). Past
        /// them the longer counts are one path whose count stays open. Higher is more precise
        /// where code compares or prints the count, and forks more for wide ranges
        /// (`\int_rand:n {16777215}`).
    pub digit_lengths: u8 = 3 => precision,
    // `\list` sets one line per nesting level, wrapfig a few dozen.
        /// How many lines of a `\parshape` satex keeps, each its indent and length. TeX reads
        /// every line the count names (tex.web § 1248). Lines past these are read but unknown. A
        /// count no budget reads to its end leaves the shape unknown. Higher keeps long shapes.
    pub parshape_lines: u32 = 64 => precision,
        /// How many alternative paths satex keeps at once. Past them the two oldest at one place
        /// merge. Higher is more precise, slower and takes more memory.
    pub paths: u16 = 16 => precision,
        /// Paths one drive keeps waiting before it joins those that stand alike (one source
        /// position, the same conditionals, groups and scans). What their token lists differ in
        /// becomes one token standing for either text.
    pub alike: u16 = 8,
        /// Loop heads at one place kept apart because the paths differ in code they will still
        /// run (an operation stacked or not) before they are joined. Halved under time pressure.
    pub heads_apart: u16 = 32,
        /// How often one command may split the run per meaning of a name with several, such as
        /// `\x` defined differently in two branches. Past them, and with 0, the name reads as
        /// unknown.
    pub meaning_splits: u16 = 4 => precision,
        /// How many rounds a loop is followed exactly before values that still change become
        /// ranges (SEMANTICS § 14). A `\loop` counting to an unknown bound has a range counter
        /// after these rounds.
    pub widen_after: u16 = 3 => precision,
        /// How often calls at one place may enter a loop afresh before further entries count as
        /// passes of it and the loop is summarized. Sibling calls on one line (`\int_to_Hex:n`
        /// seven times in an `\edef`) stay exact up to this.
    pub loop_entries: u16 = 256,
        /// How many rounds in a row a loop on known values may change only numbers before they
        /// become ranges. A counting loop is exact up to this. Past it, one that never tests its
        /// count meets its state again and is said to be endless.
    pub count_rounds: u32 = 500_000,
        /// How often a call met in a copy of its caller's text (beamer's slides of one frame, an
        /// enclosing loop's next pass) counts as another call before such copies are loop passes,
        /// so a body replayed per pass (`\foreach`) is summarized.
    pub loop_copies: u16 = 2,
    // Measured: a pass of a `\foreach` around `\draw` takes 31,000 steps, its summary 3 million.
        /// How many steps a loop whose undecided choices all join within a pass (`\foreach` around
        /// an `\if`) is followed pass by pass, with no source read, before it is summarized. Its
        /// end does not hang on the choice, and a summary costs as much as many such passes.
    pub loop_steps: u64 = 4_000_000,
        /// How many runs of the build (latexmk's rounds) the analysis takes to reach the files'
        /// fixpoint. The last one reads what the runs before moved as typed values (a number of
        /// its sign, a text of its kind), so it ends the build soundly where its files lie in
        /// those. 1 runs once, with no file of an earlier run. Where the run before the last moved
        /// no line a second time, the last one reads the files as they stand and one run more is
        /// allowed for what it still moves.
    pub build_runs: u16 = 4,
        /// The build run after which a file whose lines two runs in a row changed is read as the
        /// join of both texts (the first run's lines count as changed). 1 widens what the second
        /// run changed. A build settled by its third run read no join, as one after an edit reads none. With `build_runs` at 5 or more, 3 lets a number that hangs on a page (a
        /// figure counted per page, a `varioref` page) settle exactly in the fourth run, as
        /// pdflatex does.
    pub build_widen_after: u16 = 2,
        /// How deep a macro that calls itself under an undecided `\if` is followed before the
        /// deeper rounds are approximated.
    pub recursion_depth: u16 = 100 => precision,
        /// How many loops one run remembers with their merged states. Past them the oldest is
        /// forgotten and summarized when it returns.
    pub loop_heads: u16 = 512 => precision,
        /// After this many runs of one call at one place, a call with unknown arguments reuses
        /// their merged result instead of running again, so `\pgfmathparse{\x}` with an unknown
        /// `\x` is one step. 0 never does.
    #[serde(serialize_with = "bound_or_none")]
    pub call_summary_after: u16 = 2 => precision,
        /// How often a macro that peels unknown text may split one rest it put
        /// back at a delimiter before the rest counts as holding no more.
    pub rest_splits: u16 = 8 => precision,
        /// How many undecided choices one number scan may meet, replays and inner scans counted,
        /// before the expansion around it is cut (`\romannumeral` around a computation on unknown
        /// digits). 0 never.
    #[serde(serialize_with = "bound_or_none")]
    pub scan_forks: u32 = 64 => precision,
        /// How many runs on different arguments teach what a definition's
        /// calls leave, with `analysis.assume_call_learned_effect`. 0 never.
    pub call_learn_after: u16 = 2 => precision,
        /// How many undecided choices a run of a definition that was taught
        /// may meet before it ends with the learned effect.
    pub call_learn_forks: u32 = 2 => precision,
        /// A main-loop call that ran this many steps cleanly keeps its effect. A later call of the
        /// same code on the same arguments applies it while every name the run read holds what it
        /// held. 0 never.
    pub call_memo_steps: u32 = 100,
        /// A run longer than this keeps no effect, and stops being recorded.
    pub call_memo_longest: u64 = 200_000,
        /// Sites a recorded run may meet (a site met again right away counts once) before it keeps
        /// nothing and stops being recorded.
    pub call_memo_uses: u32 = 65_536,
        /// Writes logged since the last token read from a file before the log is folded to one
        /// entry per name and group depth.
    pub write_log: u64 = 1 << 20,
        /// Runs of one definition that may stay below `call_memo_steps` or unclean before its
        /// calls are no longer recorded, until probed again after `probes << n` such calls (`n`:
        /// times it ran out).
    pub call_memo_probes: u16 = 8,
        /// Lookups of one definition's kept effects, or of its kept effects on the same arguments,
        /// that may find none in a row before those calls are no longer recorded or looked up,
        /// probed again as `call_memo_probes` says. 0 never.
    #[serde(serialize_with = "bound_or_none")]
    pub call_memo_dry: u32 = 16,
        /// Kept effects per code and arguments: past it the coldest gives way.
    pub call_memo_variants: u16 = 128,
        /// Values one read of a merged kept effect may hold.
    pub call_memo_values: u16 = 16,
        /// Calls met once that are remembered, to record a call only when met again.
    pub call_memo_entries: u32 = 100_000,
        /// What the kept effects may hold in all: past it the least recently used give way.
    #[serde(serialize_with = "exact_size")]
    pub call_memo_bytes: bytesize::ByteSize = bytesize::ByteSize::gib(1),
        /// Experimental: a build's reruns take its first run's kept effects and calls met once; 2: the first
        /// run also keeps calls met once. 0 off.
    pub call_memo_carry: u8 = 0,
        /// Most lines one written line of a joined build file may be one of. Past it an unknown line.
        /// Also the most numbers a joined written number spans before it is any number.
    pub line_choices: u8 = 4,
        /// How deep code a join made unknown is followed into the macros it
        /// calls to find what it may assign. Past it the run reports a gap.
    pub may_run_depth: u8 = 3,
        /// How many times in a row one call may meet the state it met before,
        /// with the same arguments, input, nesting and bindings, before its
        /// path is ended (the only path is summarized instead): TeX repeats
        /// that state forever; 0 never ends one.
    #[serde(serialize_with = "bound_or_none")]
    pub cycle_after: u16 = 2,
        /// How many steps a lone path on known values may run while no source is read before the
        /// call sites' loop checks watch it, then in windows of a share of the stretch. The checks
        /// only end a loop TeX never leaves, later. 0 watches always.
    pub loop_watch_after: u64 = 1_000,
        /// How many names a `\csname` over unknown digits is looked up as, one by one (two digits spell
        /// 100). Past them it is one of the names around the digits, whatever stands between.
    pub name_spellings: u16 = 100 => precision,
        /// How many possible meanings a name keeps after branches merge. Past
        /// them its meaning is unknown.
    pub meaning_set: u16 = 8 => precision,
        /// How many arms a join of paths keeps paired ([`crate::engine::env::Corr`]):
        /// which binding of one name goes with which of another.
    pub join_arms: u16 = 32,
        /// How many names a join pairs at most: past them the rest are joined
        /// apart, as unpaired names are.
    pub join_names: u16 = 64,
        /// How many control sequences typed unknown text names: a widened list of names
        /// (`\@elt\bx@A…`) keeps which it may hold. Past them it may hold any control sequence.
        /// Also how many names with a meaning a definition of a name of unknown text may reach
        /// (each may then mean it too). Past them the name is assumed new.
    pub text_names: u16 = 64,
        /// How many exact values a count or length keeps after branches merge. Past them only its
        /// range is kept, so `{1, 5}` becomes `1..5`. Also the places an `\openin` stream keeps
        /// apart (texts and their lines) before it is unknown.
    pub value_set: u16 = 8 => precision,
        /// How many members a join leaves a number with as a set once intervals are among them
        /// (`{[0,10], [100,120]}`) before only their hull is kept.
    pub interval_set: u16 = 4,
        /// A fallback, off by default. Past this percentage of `steps`, and again at each further
        /// third of what is left, the limits that only cost time (paths, sets, choices, loop and
        /// recursion widening, call summaries, `site_forks`, `line_steps`) are halved, so the run
        /// loses precision and finishes (`precision-degraded`). 100 never degrades. Steps count
        /// the same on every machine, so the result does not depend on speed. Seconds and memory
        /// never steer the run, they only stop it.
        #[serde(deserialize_with = "percent")]
    pub degrade_at_percent: u8 = 100,
    // A `Token` is 16 bytes, so a million of them is 16 MiB: enough for any argument an
    // expansion really writes, and far below `memory`.
        /// Tokens one expansion may add, and tokens one undecided conditional may copy into its
        /// arms. TeX has no such limit: these only keep one pathological read from taking all of
        /// `memory`. `steps`, `held_tokens` and the recursion widening make a run terminate. Only
        /// tokens an expansion produces count: an argument scan or a skipped arm expands nothing,
        /// and a long argument is shared, not copied, into a replacement text.
    pub expansion_tokens: usize = 1_048_576,
    pub conditional_tokens: usize = 1_048_576,
        /// Tokens the input stack may hold at once.
    pub held_tokens: usize = 4_000_000,
        /// How many token lists may be open at once: one per macro being
        /// expanded, argument being read or file being input.
    pub expansion_stack: usize = 4_000,
        /// Ceilings on what the run records.
    pub vertices: usize = 1_000_000,
    pub facts: usize = 2_000_000,
        /// Words whose hyphenation points a language's patterns keep once found: a paragraph's
        /// words are hyphenated for its marks and its line breaks, and words recur. Memory only.
    pub hyph_words: usize = 50_000,
        /// Items of the lists the run records to break lines and set boxes
        /// (`crate::engine::linebreak::Arena`, where equal lists share theirs). Past it a list is
        /// not recorded. Past half of it a run after an edit keeps its own numbering
        /// (`Arena::grown`), cannot take the last run's rest and runs to the document's end.
    pub list_items: usize = 1 << 23,
        /// Items of one recorded list (a paragraph, a box, the page's marks). Past it that list is
        /// not recorded: its lines and size stay unknown.
    pub paragraph_items: usize = 4_000,
        /// How deeply steps nest inside scans, and quantities inside quantities, before the
        /// nesting is widened (`nesting-widened`). It decides how deep a run goes, never the stack.
    pub nesting: u32 = 300,
    // The playground has one stack of 64 MiB and no way to another. Its 4 MiB cut a run at 1 MiB,
    // before the browser's own call stack overflows ([`on_one_stack`]).
        /// The Rust stack of a run: the threads satex starts have it, and a run on a thread with
        /// less than half of it free moves to a fresh one ([`on_stack`]). A run that used a
        /// quarter is cut there (`limit-reached`): `nesting` is meant to cut first, at any stack.
    #[serde(serialize_with = "exact_size")]
    pub stack: bytesize::ByteSize = bytesize::ByteSize::mib(if cfg!(target_os = "emscripten") { 4 } else { 256 }),
        /// Environments a completion's probe tries a command in when alone it raises an error
        /// before reading its arguments (`\caption` outside a float). Editor only.
    pub probe_contexts: usize = 4,
        /// Macros the table plugin follows through the run's calls from an environment to find the code
        /// that splits its body at `&` (tabularray's): an editor feature, no effect on the analysis.
    pub table_reach: usize = 4_000,
    pub trace: usize = 200_000,
        /// Dev mode: the most entries each list of a step's state holds.
    pub trace_state: usize = 32,
        /// Entries on the save stack: one per assignment a group may have to undo
        /// (tex.web § 268).
    pub save_stack: usize = 2_000_000,
    // Enough for the kernel and a large document several times over, small enough that a
    // runaway run dies before the machine swaps.
        /// What this run may hold at once, written as `ulimit` takes it (`512M`, `4GiB`). Zero
        /// lifts the limit. Only the `satex` binary counts allocations, so a library user gets no
        /// limit.
    #[serde(serialize_with = "size_or_none")]
    pub memory: bytesize::ByteSize = bytesize::ByteSize::gib(8),
        /// The longest file read: a source, a database, a font, a picture. A longer one is named and
        /// left out before any of it is in memory. Zero lifts the limit.
    #[serde(serialize_with = "size_or_none")]
    pub file: bytesize::ByteSize = bytesize::ByteSize::mib(256),
        /// What the checkpoints a run keeps for its reruns may hold together: what was copied to make
        /// them, and since then because they still hold the old. Past it every other one goes, as
        /// past their number. Zero leaves only their number as the bound. The ones where the document
        /// begins stay outside it. Results never depend on it, only how far back a rerun resumes.
    #[serde(serialize_with = "size_or_none")]
    pub checkpoint_memory: bytesize::ByteSize = bytesize::ByteSize::gib(1),
        /// What the checkpoints kept on disk for the next process may take together, in the cache
        /// directory, so a command-line run resumes after an edit as the editor does. The least
        /// recently used document's go first. Zero keeps none on disk.
    #[serde(serialize_with = "user_size")]
    pub checkpoint_disk: bytesize::ByteSize = bytesize::ByteSize::gib(4),
        /// The steps of a run, those served from caches among them, from which on its checkpoints
        /// are kept on disk: writing and reading them back takes longer than a shorter run.
    pub checkpoint_disk_steps: u64 = 1 << 21,
        /// Steps between two checkpoints at first, and how many a run keeps: past
        /// that number every other one goes and the spacing doubles.
    pub checkpoint_steps: u64 = 1 << 21,
    pub checkpoints: usize = 64,
        /// In the body a checkpoint is also due between top-level lines after
        /// the spacing divided by this.
    pub checkpoint_body_share: u64 = 8,
        /// After an edit's line: one kept checkpoint past each of this many pages
        /// shipped, where the next edit's run may meet this one.
    pub checkpoints_after_edit: u32 = 2,
        /// After an edit where the last run kept no checkpoint nearby, the text before the edit is
        /// run again from the checkpoint before it to place some, at the edit and past it, where
        /// the run of the new text may meet the last one. At most this many steps past the edit's
        /// line.
    pub checkpoint_meet_steps: u64 = 1 << 22,
        /// Threads any parallel work may use; 0 lets satex choose per kind of work ([`Limits::workers`]).
        /// The interpreter runs on one thread because TeX's state is one machine, so this bounds the work
        /// around it: file walks, cache builds, reading caches and checkpoints, comparing packages.
    #[serde(serialize_with = "user_only")]
    pub threads: usize = 0,
        /// How much the caches in the cache directory may take together.
        /// The least recently used go first. Zero lifts the bound.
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
    /// How many threads a pool of this run may start ([`crate::util::parallel`]) for work that gains from at
    /// most `enough`: `threads`, or at zero as many as there are cores. Every pool asks here.
    pub fn workers(&self, enough: usize) -> usize {
        match self.threads {
            0 => crate::util::cores().min(enough),
            n => n,
        }
        .max(1)
    }

    /// [`Limits::workers`] for a walk of files: the file system bounds it, not the processor, so more than
    /// four threads buy nothing.
    pub fn walkers(&self) -> usize {
        self.workers(4)
    }
}

/// Which plugin kinds a run consults. The provider, platform, engine and
/// output that make up [`crate::plugins::Plugins`] are always resolved. These
/// two read the document itself.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct PluginSwitches {
    /// `% !TeX program`, `% !TeX root`, `% arara:` and the rest.
    pub magic: bool,
    /// biber, makeindex and the other tools the packages imply.
    pub tools: bool,
    /// `%&format` lines and `-fmt=`: the format file a build starts from.
    pub preload: bool,
    /// Walking the project directory for its documents and build files,
    /// skipping what `.gitignore` excludes.
    pub discovery: bool,
    /// Asking the distribution's package manager which package ships a file
    /// the search could not find, and whether it could be installed. Off:
    /// `tlmgr info` and `tlmgr search --global` read the repository's
    /// database, so a lint run would reach the network (TeX Live manual,
    /// `tlmgr`). `satex install` asks regardless, being the request itself.
    #[serde(serialize_with = "user_only")]
    pub packages: bool,
    /// Reading the packages' own manuals for what their commands do, in the
    /// background, for hovers.
    pub docs: bool,
    /// The packages whose knowledge the lint rules consult
    /// ([`crate::plugins::augment`]): all by default.
    pub augment: Vec<String>,
    /// TeX's typesetting run again on typed text ([`crate::plugins::typeset`]).
    pub typeset: TypesetSwitches,
}

area! {
    /// `plugins.typeset` in `satex.yaml`: the typesetting plugins, each on by default.
    pub struct TypesetSwitches {
        /// `satex/hyphenate`: a word's hyphenation points from the run's patterns.
        pub hyphenate: bool = true,
        /// `satex/break`: a paragraph's lines from the run's fonts and parameters.
        pub linebreak: bool = true,
        /// `satex/mathwidths`: math symbols' widths from the run's math fonts.
        pub mathwidths: bool = true,
        /// `satex/commandText`: what a control word typesets alone, from a sandbox of the run.
        pub commands: bool = true,
        /// `satex/fontAt`: the font the run set the character before a place in.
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
        /// Findings of one rule in the project's own files before it is asked about.
        pub min_findings: usize = 10,
        /// The rule categories a project may call its style.
        pub categories: Vec<String> = vec!["style".into()],
        /// Rules the project keeps and is never asked about again.
        pub keep: Vec<String> = Vec::new(),
    }
}

/// What a project answered when asked whether a rule is its style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleChoice {
    /// The rule goes into `lint_off`.
    Off,
    /// The rule goes into `lints.style-prompt.keep`.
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
    // `name:` at `indent`, its value empty or a comment.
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

/// `lines` as one text, with the line endings of `like`.
fn joined(lines: &[String], like: &str) -> String {
    let end = if like.contains("\r\n") { "\r\n" } else { "\n" };
    lines.iter().flat_map(|line| [line.as_str(), end]).collect()
}

/// The first line of `within` that sets one of `keys` at `indent`.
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
    /// `watch:` in `satex.yaml`: how `satex lint --watch` and `satex compile --watch` wait for an edit.
    pub struct WatchConfig {
        /// How often the files the last run read are looked at for a change.
        pub poll_ms: u64 = 100,
        /// How long the files must hold still after a change before a run starts: a save in parts,
        /// or an editor that deletes a file and writes it again, is one change.
        pub settle_ms: u64 = 120,
    }
}

area! {
    /// `compile:` in `satex.yaml`: what `satex compile` runs and shows.
    pub struct CompileConfig {
        /// The build system: `auto` (arara directives, then Tectonic.toml, then a
        /// latexmkrc's latexmk, then satex's own incremental build for LaTeX, the
        /// engine for plain TeX), or one of `latexmk`, `arara`, `tectonic`, `make`,
        /// `l3build`, `engine`, `satex`.
        #[serde(serialize_with = "user_only")]
        pub system: String = "auto".into(),
        /// Whether a build runs what each project's files say (latexmkrc, arara lines, xindy styles),
        /// as `--trust` allows it for one folder ([`crate::project::trust`]).
        #[serde(serialize_with = "user_only")]
        pub trust: bool = false,
        /// Whether the build's messages are explained by a full analysis. Off,
        /// the build waits for none and explains by the message's rule only.
        pub explain: bool = true,
        /// Whether `satex compile` lists the analysis's own findings (style, spelling, typography,
        /// every rule `satex lint` runs) beside the build's messages.
        pub lint: bool = true,
        /// Whether `satex compile` waits for the analysis that explains the build's messages. Off, it
        /// returns with the PDF, explains by rules and by what the last analysis said of the same
        /// messages, and a detached satex analyzes for the next call.
        pub wait: bool = false,
        /// Engine passes at most of the `satex` build, until the build files rest.
        pub passes: u32 = 4,
        /// The `satex` build keeps a warm engine for the next build: pdfTeX on its format, waiting to
        /// open a named pipe under `.satex-build` that it reads in the main file's stead
        /// (`crates/cli/src/cli/warm.rs`). No file of the project is touched. The engine is of use to a build in
        /// the clock minute it started in and ends with that minute.
        pub warm: bool = true,
        /// Engine snapshots at each `.aux` the engine opens to write (`\begin{document}`, each
        /// `\include`), each project `.tex` it opens (`\input`) and every `snapshot_lines` lines of
        /// those (Linux on x86-64 only): a build after an edit resumes the engine at the last one whose
        /// past reads the same (`crates/cli/src/cli/snap.rs`), also under latexmk.
        /// `day`: a resumed pass keeps the snapshot's clock within the day (`\today` exact, `\time` and
        /// PDF dates the snapshot's). `minute`: within the minute. `off`.
        pub snapshots: String = "day".into(),
        /// Hours a snapshot waits for a build before it ends.
        #[serde(serialize_with = "user_only")]
        pub snapshot_hours: u32 = 8,
        /// Lines of the project's `.tex` files the engine reads between two snapshots. 0: snapshots
        /// at `.aux` files and `\input`s only.
        pub snapshot_lines: usize = 500,
        /// Snapshots kept at most: past it, the one that saves the least CPU time ends.
        #[serde(serialize_with = "user_only")]
        pub snapshot_holders: usize = 64,
        /// The share of the RAM the snapshots may take together (their proportional set size and the
        /// copies of written files on disk): past it, the one that saves the least CPU time ends.
        #[serde(serialize_with = "user_only")]
        pub snapshot_memory: f64 = 0.25,
        /// The clock a document may read, for the `satex` build's skip: a build whose read files, the
        /// directories it looked in and this clock are as its last one left them is not run again.
        /// `minute` (TeX's `\time`, sound), `day` (assumes only `\today` reads it). A fixed clock
        /// (`SOURCE_DATE_EPOCH` with `FORCE_SOURCE_DATE=1`) never parts builds.
        pub clock: String = "minute".into(),
        /// The `satex` build extracts memoize's externs itself between passes, with memoize's own
        /// TeX method, and tells memoize not to (`crates/core/src/plugins/memoize`): no shell escape, no Perl or
        /// Python module. Off, memoize extracts as the document says.
        pub memoize: bool = true,
        /// With `memoize` on, the `satex` build loads memoize itself for a pdfLaTeX document with at
        /// least this many TikZ pictures and none that memoize would set otherwise
        /// (`plugins::memoize::auto`). 0: never.
        pub memoize_pictures: usize = 5,
        /// Preamble formats the `satex` build keeps in the cache (`cache.dir`, else `.satex-build`),
        /// the last used ones. A project keeps its last two (a preamble switched back to).
        #[serde(serialize_with = "user_only")]
        pub formats: usize = 10,
        /// A watch skips a rebuild where the analysis proves pdfTeX reads no changed byte: an edit
        /// inside a comment or a run of skipped spaces of the main file (the incremental plugins).
        /// Without an analysis of the built text, the watch makes one after its first build.
        pub skip: bool = true,
        /// Seconds a build asked for by a page (`satex gui`, the playground's server) may run before
        /// the server stops it with every process it started. 0: no limit.
        #[serde(serialize_with = "user_only")]
        pub timeout: u32 = 600,
        /// Seconds a TeX run that draws previews (arrow tips, shapes, fonts) may take before it is
        /// stopped. 0: no limit.
        #[serde(serialize_with = "user_only")]
        pub preview_timeout: u32 = 120,
        /// Seconds one run of a preamble format's dump may take: a dump past four times this is
        /// stopped and started again, three tries per preamble. 0: no limit.
        #[serde(serialize_with = "user_only")]
        pub format_timeout: u32 = 120,
        /// The largest request the local page servers (`satex gui`, the playground's) take.
        #[serde(serialize_with = "user_size")]
        pub max_request: bytesize::ByteSize = bytesize::ByteSize::mib(256),
        /// A PDF viewer to open after a build: `none`, `auto` (the system's
        /// default opener), or a program. Only the user's own config sets it.
        #[serde(serialize_with = "user_only")]
        pub viewer: String = "none".into(),
    }
}

area! {
    /// `stream:` in `satex.yaml`: a run's findings while it goes on
    /// ([`crate::analysis::machine::streaming`]).
    pub struct StreamConfig {
        /// Whether a run hands on what it found so far.
        pub enabled: bool = true,
        /// How long a run goes on before its first findings are handed on.
        pub after_ms: u64 = 1000,
        /// How long it goes on between two hand-ons at least.
        pub every_ms: u64 = 2000,
        /// The share of the run's time the hand-ons may take at most: after one that took
        /// `t`, the next waits `t * (100 - share) / share`.
        pub share_percent: u8 = 5,
        /// Whether `satex lint` shows all of them, also piped: off, a terminal lists the certain ones alone.
        pub command_line: bool = false,
    }
}

area! {
    /// `lsp:` in `satex.yaml`: how `satex lsp` listens and re-analyzes.
    pub struct LspConfig {
        /// TCP port to listen on instead of stdio. Unset (the default) keeps stdio.
        #[serde(serialize_with = "user_only")]
        pub port: Option<u16> = None,
        /// Interface `port` binds to.
        #[serde(serialize_with = "user_only")]
        pub host: String = "127.0.0.1".into(),
        /// How long an edit waits with no further edits before it is
        /// re-analyzed, so fast typing coalesces into one run.
        pub debounce_ms: u64 = 100,
        /// How long a run goes on at most before it pauses to answer the editor's requests
        /// from the last finished run.
        pub pause_ms: u64 = 10,
        /// How long a question someone waits on (completion, hover, signature, definition, code action, start of a
        /// rename) waits for the engine at most. Then what is known without it answers: a completion lists the lists
        /// given before, the last run's names and the text's own words. 0 waits for the engine, however long.
        pub answer_ms: u64 = 600,
        /// A build's run that another run follows publishes all its findings, each one a later run
        /// may change marked provisional: the editor shows them before the build's fixpoint.
        pub provisional: bool = true,
        /// Only a run that took at least this long does ([`LspConfig::provisional`]): a short run's
        /// final findings come soon, the extra rules' time would delay them.
        pub provisional_after_ms: u64 = 2000,
        /// The Typeset view's rows go out in messages of at most this many (`satex/typesetRows`),
        /// each built, sent and dropped before the next, so the server never holds a whole
        /// document's rows. 0 sends them in one message.
        pub rows_per_message: usize = 256,
        /// How often the server checks that the editor that started it still runs (the
        /// `processId` it gave, else the parent process): a server whose editor is gone exits
        /// instead of holding its memory. 0 never checks.
        pub client_check_ms: u64 = 2000,
        /// How often an idle server looks whether a file its results stand on changed, came or went.
        /// A client that tells of changed files is heard at once. 0 only listens to the client.
        pub files_check_ms: u64 = 2000,
        /// How long an idle server computes hovers ahead after a run, of the commands near the last edit
        /// or question. The others are computed when asked for. 0 computes none ahead.
        pub ahead_ms: u64 = 2_000,
        /// How many commands an idle server tries out at most per opened file, to know what they take: those the
        /// text calls, nearest the cursor first. Kept answers count as none. 0 tries none.
        pub probe_names: usize = 32,
        /// How long those trials take at most per opened file.
        pub probe_ms: u64 = 3_000,
    }
}

/// `type_plugins:` in `satex.yaml`: the editor features each type plugin
/// ([`crate::lsp::plugins`]) adds where text of its type stands.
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
    /// `type_plugins.typing:` letters typed into a control word the run had undefined.
    pub struct TypingPlugin {
        pub enabled: bool = true,
        /// How long typing pauses before the run follows the provisional results.
        pub pause_ms: u64 = 400,
    }
}

area! {
    /// `l3build:` in `satex.yaml`: how an l3build bundle's configuration is read
    /// ([`crate::plugins::l3build`]). Empty values keep what the bundle's own files say.
    pub struct L3buildConfig {
        pub enabled: bool = true,
        /// The build files looked for, in this order, in the directory and those above.
        pub files: Vec<String> = vec!["build.lua".into()],
        /// Lua files read after the build file, as `l3build --config` names them.
        pub config: Vec<String> = Vec::new(),
        /// The module's name, instead of the build file's `module`.
        pub module: Option<String> = None,
        /// The test files in `testfiledir`, as patterns.
        pub tests: Vec<String> = vec!["*.lvt".into(), "*.pvt".into()],
        /// The engines that check, instead of the build file's `checkengines`.
        pub engines: Vec<String> = Vec::new(),
        /// Analyze the regression tests as documents of the bundle too.
        pub checks: bool = false,
        /// Seconds a build file may run before it is stopped and only its plain
        /// assignments are read. 0: no limit.
        #[serde(serialize_with = "user_only")]
        pub seconds: u32 = 10,
    }
}

area! {
    /// `type_plugins.history:` a command's definition history.
    pub struct HistoryPlugin {
        pub enabled: bool = true,
        /// The events a history lists, newest first, and the calls of its final body it opens.
        pub entries: usize = 50,
    }
}

area! {
    /// `type_plugins.pretty:` macro bodies on hover, one statement per line.
    pub struct PrettyPlugin {
        pub enabled: bool = false,
        /// The characters a line holds before a statement or group breaks over lines.
        pub width: usize = 60,
        /// The lines a hover shows of a body before it stops.
        pub lines: usize = 4,
    }
}

area! {
    /// A plugin with nothing to tune: `enabled` only.
    pub struct Switch {
        pub enabled: bool = true,
    }
}

area! {
    /// `type_plugins.keys:` key lists (pgfkeys, l3keys, kvoptions, package options).
    pub struct KeysPlugin {
        pub enabled: bool = true,
        /// After a family's name, the completion goes on with its keys.
        pub family_continue: bool = true,
    }
}

area! {
    /// `type_plugins.units:` dimensions (`12pt`, `\textwidth`).
    pub struct UnitsPlugin {
        pub enabled: bool = true,
        /// The units a hover shows a length in, and the conversions offered.
        pub units: Vec<String> = ["pt", "mm", "cm", "in", "bp"].map(String::from).to_vec(),
        /// Decimals a converted length is written with.
        pub decimals: u8 = 2,
    }
}

/// `type_plugins.font:` the document's font and base size.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct FontPlugin {
    pub enabled: bool,
    /// The base sizes offered, as class options.
    pub sizes: Vec<String>,
    /// The fonts offered: a name, then the package pdfLaTeX loads, the font fontspec names, and
    /// `sans` for a sans serif face that becomes the default family. pdfLaTeX offers those whose
    /// package is installed, fontspec those with a font name. An empty entry offers it on neither.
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
    /// `type_plugins.color:` color names and color expressions.
    pub struct ColorPlugin {
        pub enabled: bool = true,
        /// A swatch next to each color a color command uses.
        pub swatches: bool = true,
        /// The name a color the picker defines starts with.
        pub name: String = "mycolor".into(),
    }
}

area! {
    /// `type_plugins.language:` code languages (listings' `language=`, minted's lexers).
    pub struct LanguagePlugin {
        pub enabled: bool = true,
        /// The program whose `-L lexers` lists minted's languages, read once. Empty: the seed list.
        #[serde(serialize_with = "user_only")]
        pub pygmentize: String = "pygmentize".into(),
    }
}

area! {
    /// `type_plugins.tikz:` the drawing dialog of a `tikzpicture`.
    pub struct TikzPlugin {
        pub enabled: bool = true,
        /// The grid a dragged or added node snaps to, in cm.
        pub grid: f64 = 0.5,
        /// The distance between the ranks of an imported Mermaid flowchart, in cm.
        pub spacing: f64 = 2.0,
        /// Whether a moved or new node is written relative to a neighbour (`right=1cm of a`) rather
        /// than `at (x,y)`. Each viewer can change it on the canvas.
        pub relative: bool = false,
    }
}

area! {
    /// `slice:` in `satex.yaml`: what a reconstructed slice leaves out.
    pub struct SliceConfig {
        /// Keeps only what the criterion depends on: what the document's frame
        /// (`\begin{document}`, its hooks, the `.aux` file) alone reads stays
        /// out, so unused packages, libraries and numbering go.
        pub trim: bool = true,
        /// Makes the slice one file that compiles in an empty directory: local
        /// files it reads go in as `filecontents*`, graphics as `example-image`.
        pub standalone: bool = true,
    }
}

area! {
    /// `templates:` in `satex.yaml`: where `satex new` and the New document dialog get the provider
    /// files the TeX installation lacks, and what an imported archive may hold.
    pub struct TemplatesConfig {
        /// Fetches a template's files from its provider and an archive from its URL (HTTPS). Off,
        /// only the cache and the TeX installation serve.
        #[serde(serialize_with = "user_only")]
        pub fetch: bool = true,
        /// Days a fetched template is used before it is fetched again. Offline the cache serves.
        pub refresh_days: u32 = 7,
        /// Seconds a download may take before it is given up.
        #[serde(serialize_with = "bound_or_none")]
        pub timeout: u32 = 20,
        /// The most an archive may unpack to.
        #[serde(serialize_with = "size_or_none")]
        pub max_bytes: bytesize::ByteSize = bytesize::ByteSize::mib(50),
        /// The most files an archive may hold.
        #[serde(serialize_with = "bound")]
        pub max_files: usize = 2000,
    }
}

area! {
    /// `updates:` in `satex.yaml`: how `satex query updates` learns the newest release of each package the
    /// document loads, and whether it runs that release to tell what changed.
    pub struct UpdatesConfig {
        /// Asks `index` and `archives` over HTTPS. Off, only the cache and `file://` sources serve.
        #[serde(serialize_with = "user_only")]
        pub fetch: bool = false,
        /// The release record of package `{name}`: CTAN's JSON API, or a `file://` path.
        #[serde(serialize_with = "user_only")]
        pub index: String = "https://ctan.org/json/2.0/pkg/{name}".into(),
        /// Where a release's files come from, tried in order: `{install}` and `{path}` are the
        /// record's `install` and `ctan.path`. A zip, or a `file://` folder.
        #[serde(serialize_with = "user_only")]
        pub archives: Vec<String> = vec![
                    "https://mirrors.ctan.org/install{install}".into(),
                    "https://mirrors.ctan.org{path}.zip".into(),
                ],
        /// Runs the newest release of each outdated package and lists what it defines differently.
        pub changes: bool = false,
        /// Days a fetched record counts as current. Past that a package is never reported current.
        pub refresh_days: u32 = 1,
        /// Seconds a download may take.
        #[serde(serialize_with = "bound_or_none")]
        pub timeout: u32 = 20,
        /// The most a release archive may unpack to.
        #[serde(serialize_with = "size_or_none")]
        pub max_bytes: bytesize::ByteSize = bytesize::ByteSize::mib(50),
        /// The most files a release archive may hold.
        #[serde(serialize_with = "bound")]
        pub max_files: usize = 5000,
    }
}

area! {
    /// `package_clones:` in `satex.yaml` (not the rule's `lints.clones`): what `satex query clones` reads and reports of the code packages share.
    /// A command, a brace and a run of text are one token each.
    pub struct PackageClones {
        /// Globs on the names of the files read.
        pub files: Vec<String> = ["sty", "cls", "def", "tex", "ldf", "cfg", "clo", "tikz", "bbx", "cbx", "lbx", "dtx"]
                    .map(|e| format!("*.{e}"))
                    .to_vec(),
        /// The folders of an installed tree that are read.
        pub folders: Vec<String> = vec!["tex".into()],
        /// Globs on paths that are not read, such as the pre-releases TeX Live installs beside the releases.
        pub ignore: Vec<String> = vec!["**/latex-dev/**".into()],
        /// Tokens a copied block or file must hold.
        pub min_tokens: usize = 60,
        /// The share of matching tokens two copies need: inserted and deleted ones count against it.
        pub similarity: f64 = 0.8,
        /// The share of a copy's commands and values that may be changed.
        pub max_changed: f64 = 0.3,
        /// A stretch of 256 tokens (or a shorter file) is a table of data when fewer than this share of its
        /// windows differ in more than their values, or fewer than half of it in more than names and
        /// values: font shapes, character lists. Tables are no blocks, and a file that is mostly tables is
        /// left out.
        pub min_variety: f64 = 0.3,
        /// Tokens of a window whose hash finds candidates.
        pub seed: usize = 12,
        /// One window of this many is kept. Equal runs of `seed + window - 1` tokens are always found.
        pub window: usize = 13,
        /// How many files with the same window one file is compared with. The report counts the windows more files share.
        pub partners: usize = 32,
        /// A regex on the commands that define the name after them: a copy may rename such a name.
        pub definers: String = r"\\(\w*@)?(\w*def|g?let|futurelet|(re)?new\w*|provide\w*|(New|Renew|Provide|Declare)\w*|\w+_(g?set|new)\w*:\w*)".into(),
        /// Report copies within one package too.
        pub within: bool = false,
        /// Packages that share at least this part of the larger one are one family.
        pub family_share: f64 = 0.5,
        /// The most rows each part of the text report shows. `--format json` lists all.
        pub rows: usize = 20,
        /// Threads that read and compare. 0 takes `limits.threads`, and half the cores if that is 0 too.
        #[serde(serialize_with = "user_only")]
        pub jobs: usize = 0,
    }
}

area! {
    /// `playground:` in `satex.yaml`: what only the web playground reads. The
    /// analysis ignores it, and changing it starts no new run.
    pub struct PlaygroundConfig {
        /// A button line above each widget's target besides its gutter mark.
        pub lenses: bool = false,
        /// A mark in the editor's gutter on each line a widget edits.
        pub widget_marks: bool = true,
        /// The editor's colors: `site`, `light` or `dark`.
        pub theme: String = "site".into(),
        /// The editor's font family. Empty takes the site's monospace font.
        pub font: String = String::new(),
        /// The editor's font size in px.
        pub font_size: u8 = 14,
        /// Long lines wrap instead of scrolling sideways.
        pub wrap: bool = false,
        /// Line numbers in the editor's gutter.
        pub line_numbers: bool = true,
        /// The least time between two analyses while typing, in ms.
        pub check_delay: u32 = 400,
        /// How long the edits rest before a PDF build, in ms. 0 builds only on request.
        pub compile_after: u32 = 1000,
        /// How long the edits rest before a PDF build on this machine's TeX (`satex gui`), in ms: the
        /// build does not wait for the analysis there, nor for `compile_after`. 0 waits for the analysis.
        pub compile_rest: u32 = 0,
        /// Type mode on in the Typeset view from the start.
        pub type_mode: bool = true,
        /// Type mode's tint of text a macro wrote, a CSS color. Empty takes the theme's.
        pub tint_macro: String = String::new(),
        /// Type mode's tint of text from an argument, a CSS color.
        pub tint_argument: String = String::new(),
        /// Type mode's tint of text written elsewhere, a CSS color.
        pub tint_moved: String = String::new(),
        /// The completion list opens while typing. Off, only Ctrl+Space opens it.
        pub complete_while_typing: bool = true,
        /// Editor edits build the PDF at once, as typing in the PDF does, while a build takes no
        /// longer than the live bound. Off, the editor builds as `compile_after` says.
        pub live_editor: bool = true,
        /// Keys and their actions, in the editor and in the PDF (`Mod` is Ctrl, Cmd on a Mac): a
        /// command toggled around the selection (`Mod-b: textbf`), `math`, `env:NAME`, a template
        /// whose `#1` the selection takes, or `rename`, `menu`, `compile`, `references`, `files`
        /// (quick open), `search` (the project's texts).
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
        /// The Typeset view's layers on at the start.
        pub typeset_layers: Vec<String> = vec!["maybe".into()],
        /// The PDF's zoom at the start: `width`, `page` or `actual`.
        pub pdf_zoom: String = "actual".into(),
        /// Tips in the loading banners and the console bar.
        pub tips: bool = true,
        /// The inline math delimiters typing into the output writes: `\(`, `$`, or `auto`, the one
        /// the document uses most.
        pub math_inline: String = "\\(".into(),
        /// Typing `_` or `^` into math in the output opens a group, `x_{42}`, which a space, an
        /// operator or the math's end closes.
        pub smart_scripts: bool = true,
        /// The echo of typed text breaks its lines and sizes its words as TeX does (`satex/break`: the
        /// run's fonts, parameters and patterns) once the first run has ended. Off, the echo fits the
        /// page's widths itself.
        pub tex_breaks: bool = false,
        /// A line typed past `conventions.lines.length` (in the editor, the PDF or the Typeset view)
        /// breaks at its best space: a sentence's end, after an argument's closing brace, after a
        /// clause's punctuation, else the last space. Never in math, an option list or a comment.
        pub smart_wrap: bool = true,
    }
}

/// `docs:` in `satex.yaml`: where the documentation of a package is looked for,
/// and which conventions of it are read ([`crate::plugins::docs`]).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DocsConfig {
    /// The folder of a TDS tree that holds the documented sources.
    pub source_root: String,
    /// The folder of a TDS tree that holds the manuals.
    pub doc_root: String,
    /// The extensions of the files mined.
    pub extensions: Vec<String>,
    /// The commands (with their backslash) with which a manual reads another file.
    pub reads: Vec<String>,
    /// How deep a manual's reads are followed.
    pub depth: usize,
    /// How many lines after an `ltxdoc` anchor its usage line may stand.
    pub usage_lines: usize,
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
    /// The headings and list items (without their backslash) whose label is one command they document, `\subsection{\cs{x}}`.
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
            describe: strs(&["DescribeMacro", "DescribeEnv", "cmditem"]),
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

impl Clock {
    /// The date-time the run compiles at, `None` when unknown.
    pub fn resolve(self) -> Option<time::OffsetDateTime> {
        match self {
            Clock::Now => Some(time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc())),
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
    /// pdfTeX's `\shellescape` and LuaTeX's `status.shell_escape`.
    pub fn level(self) -> i64 {
        match self {
            ShellEscape::None => 0,
            ShellEscape::Full => 1,
            ShellEscape::Restricted => 2,
        }
    }
}

named_enum! {
    /// The engine's `-interaction` option (tex.web § 73): `\batchmode` = 0 …
    /// `\errorstopmode` = 3.  Builds run unattended, so nothing is typed at the
    /// terminal. The default is `nonstopmode`.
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
        /// The packages `satex cache build` prepares. Empty means it discovers
        /// them instead, from what ordinary runs already found expensive to
        /// interpret in the cache directory, or with nothing measured yet, the
        /// packages installed packages load most.
        pub packages: Vec<String> = Vec::new(),
        /// Packages of yours it prepares first while `packages` is empty, as far
        /// as they are installed. None by default: what is prepared is measured.
        pub common: Vec<String> = Vec::new(),
        /// The engines it prepares them for. Empty means the one in effect.
        pub engines: Vec<Engine> = Vec::new(),
        /// The class the prepared packages are loaded after.
        pub class: String = "article".into(),
        /// Whether every run stores the packages it reads, so the next run
        /// with the same preamble reuses them.
        pub auto: bool = true,
        /// Set by `satex cache build --refresh`: rebuild instead of reading.
        #[serde(skip)]
        pub refresh: bool = false,
        /// Set while `satex cache build` runs, which stores even when `auto`
        /// is off.
        #[serde(skip)]
        pub building: bool = false,
        /// Set in the background builder: it takes no build lock, so a
        /// foreground run never waits on it.
        #[serde(skip)]
        pub background: bool = false,
        /// How many of the packages installed packages load most the
        /// background builder prepares after the ones runs here already loaded.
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

/// The words of `text`, split at whitespace.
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
    /// How long a source line is: where the playground's smart wrap breaks a line typed past it.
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
        /// Environments whose `\begin` reads arguments through an inner macro, with how many.
        pub environment_arguments: BTreeMap<String, u8> = pairs(&[
            ("array", 1), ("minipage", 1), ("multicols", 1), ("tabular", 1), ("tabular*", 2), ("tabularx", 2),
            ("thebibliography", 1), ("wrapfigure", 2),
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
    /// Whether `name` (without its backslash) is internal by `internal`.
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
    /// `load:` in `satex.yaml`: what a run follows from the document.
    pub struct Load {
        pub packages: bool = true,
        pub classes: bool = true,
        pub inputs: bool = true,
        /// Interpret the installation's `latex.ltx`.
        pub format: bool = true,
        /// Packages to leave unread.
        pub skip: Vec<String> = Vec::new(),
        /// Classes and packages the file expects loaded before it, as a beamer
        /// theme expects beamer: read first, as a document would load them.
        pub expect: Vec<String> = Vec::new(),
        /// Find what a package or class file expects from its own code: a class
        /// it tests or names in an error, and the classes, packages and engine
        /// whose commands it uses.
        pub expect_detect: bool = true,
        /// The class a file analyzed alone is read under. Such a file is
        /// read as a document loads it: a package by `\usepackage` under this
        /// class, a class by `\documentclass`, then an empty document body.
        /// A file with no `\documentclass` that no document reads (a chapter)
        /// is read in the body, or in the preamble where it uses a command
        /// LaTeX allows only there (`preamble-unknown`).
        /// Empty reads the file by itself, with no document around it.
        pub alone: String = "article".into(),
        /// Extensions (any case) of the files that hold text a document reads, so that one read
        /// alone gets `alone` around it. A name without an extension counts too.
        pub tex_extensions: Vec<String> = ["tex", "ltx", "latex", "tikz", "pgf"].map(String::from).to_vec(),
        /// Which file docstrip makes of a `.dtx` the run reads: one a batch file beside it
        /// generates, or the `.dtx` itself when it unpacks itself. Empty reads the `.dtx` as
        /// written, as `latex` typesets its documentation.
        /// `satex lint` checks every product and the documentation.
        pub product: String = String::new(),
        /// Batch files (docstrip `.ins`) whose products the run may read, as the ones a build file
        /// names. A package given as an archive or a folder sets them to the ones it ships.
        pub unpack: Vec<PathBuf> = Vec::new(),
        /// Read the files an earlier build wrote (`build_extensions`) as they
        /// are on disk. Off, they count as absent: the run over-approximates
        /// them by what it writes itself.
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
    /// The folder that holds one folder per release (`/usr/local/texlive`). With `year`, its
    /// `texmf-dist` and `texmf-local` are the trees, unless `texmf.roots` names some.
    #[serde(serialize_with = "user_only")]
    pub root: Option<PathBuf>,
    /// The release to run against. Without `root` it picks among the installed ones, else the
    /// one whose `tex` is on the path is used.
    pub year: Option<u32>,
    /// The oldest release to support, as `--texlive 2020..` on `lint` and `query`. Without it or `years` the rule is off.
    pub min: Option<u16>,
    /// The newest. Without it, or with `latest`, the newest the version database has.
    #[serde(deserialize_with = "year_or_latest")]
    pub max: Option<u16>,
    /// Exactly these releases instead of `min`..`max`.
    pub years: Vec<u16>,
    /// Check internal names too (`\@…`, `\__…`).
    pub private: bool,
    /// How many other definers a `texlive-name-clash` finding names, most loaded first.
    pub clash_files: usize,
}

impl Default for Texlive {
    fn default() -> Self {
        Self { root: None, year: None, min: None, max: None, years: Vec::new(), private: false, clash_files: 3 }
    }
}

/// The releases asked for: (min, max, list).
pub type Wanted<'a> = (Option<u16>, Option<u16>, &'a [u16]);

impl Texlive {
    /// The releases asked for, `None` when none are: the rule is off.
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
    /// `texmf:` in `satex.yaml`: where a run looks for the installation besides
    /// `texlive:`.
    pub struct Texmf {
        #[serde(serialize_with = "user_only")]
        pub roots: Vec<PathBuf> = Vec::new(),
        /// A directory of TeX sources laid out like `texmf-dist`, searched after
        /// `roots`. Without `roots` it is the whole installation: no
        /// `kpsewhich`, no fallback paths. Its cache archive is
        /// `satex-cache.bin` (`satex cache import <bundle>`).
        #[serde(serialize_with = "user_only")]
        pub bundle: Option<PathBuf> = None,
        /// May run `kpsewhich` to find them.
        pub kpsewhich: bool = true,
        /// Whether an unresolved installation may fall back to well-known
        /// system paths (`/usr/local/texlive/...`, `$HOME/texmf`, ...). Off,
        /// together with `kpsewhich: false`, makes a run behave as if this
        /// machine had no TeX installation at all, engine primitives only —
        /// for testing that path without uninstalling one.
        pub fallback: bool = true,
    }
}

area! {
    /// `archive:` in `satex.yaml`: what a package given as an archive may unpack to.
    pub struct Archive {
        /// Most bytes all files of an archive may have together once unpacked. A compressed
        /// archive that unpacks to more is refused.
        #[serde(serialize_with = "exact_size")]
        pub max_size: bytesize::ByteSize = bytesize::ByteSize::mib(512),
        /// Most files and folders an archive may hold.
        pub max_files: usize = 20_000,
        /// Most bytes one file of an archive may have.
        #[serde(serialize_with = "exact_size")]
        pub max_file: bytesize::ByteSize = bytesize::ByteSize::mib(128),
    }
}

area! {
    /// `cache:` in `satex.yaml`: the interpreted kernel and packages kept
    /// between runs.
    pub struct Cache {
        /// Keep the interpreted kernel and packages between runs.
        pub enabled: bool = true,
        #[serde(serialize_with = "user_only")]
        pub dir: Option<PathBuf> = None,
        #[serde(default)]
        pub rebuild: bool = false,
        /// Other satex builds whose kernels and packages pruning keeps, the latest used first. A machine that runs one build at a time (CI) sets 0.
        #[serde(serialize_with = "user_only")]
        pub keep_versions: usize = 4,
        /// Build a kernel cache the cache directory lacks. Off: such a run goes on without its kernel,
        /// which may have defined any name, and ends incomplete. Off in the browser, whose kernels
        /// come only with its bundles: a build there takes minutes.
        pub kernel_build: bool = !cfg!(target_os = "emscripten"),
        /// What `satex cache build` prepares, and whether ordinary runs store
        /// the packages they read.
        #[serde(default)]
        pub index: CacheIndex = CacheIndex::default(),
        /// Characters before a package's end within which every line start is
        /// a checkpoint: its last command may read past the end (`\color` ends
        /// in `\ignorespaces`), and the line it began on is then the end a
        /// replay can resume from.
        pub tail: usize = 256,
        /// Keep each document's whole analysis: a rerun of a document whose
        /// text, settings and every file it read are unchanged executes nothing.
        pub document: bool = true,
        /// Keep what calls on trial found (the arguments a command takes, whether it needs math) with a digest of every
        /// name they read, for any later run that binds these alike ([`crate::analysis::answers`]).
        pub answers: bool = false,
        /// A build's rerun goes on from a later state of the last run once its own state equals the
        /// last run's, apart from names and streams the stretch between neither read nor wrote. That
        /// is past a build file the preamble read (a note column's `.slnc`), or in the body up to the
        /// next read of a label the `.aux` changed (`analysis::machine::Checkpoints`).
        pub rejoin: bool = true,
        /// The most vertices a rerun's state may hold to rejoin a last run that numbered its vertices
        /// otherwise (a build file read before gave more or fewer). Such a rejoin writes both states
        /// anew under this run's numbers, which costs time and memory by their size. 0: never.
        pub rejoin_apart: u32 = 50_000,
        /// The fewest steps of the last run that may be left to skip for a run to look for a way into
        /// it. Comparing two states, numbering a rerun's vertices as the last run's and running the
        /// old text again around an edit each cost by the state's size, which the steps saved must
        /// pay for. 0 always looks. The language server and `--watch` always do, as states placed
        /// around an edit serve the next ones there.
        pub rejoin_steps: u64 = 1 << 19,
        /// Experimental: a file an `\\input` or `\\include` reads between paragraphs is kept as a package is
        /// (its reads and its effect, in segments) and served where the state agrees with what it read.
        /// Served, it sets no text yet: what reads the typeset text (`query typeset`, the typographic lints) misses it.
        pub files: bool = false,
        /// Whether satex prepares the kernels and installed packages in a
        /// low-priority background process (`satex cache build --background`).
        /// `ask` asks once, at the first interactive start or in the editor, and
        /// records the answer in the global config. `SATEX_NO_SETUP` never asks.
        #[serde(serialize_with = "user_only")]
        pub background: Background = Background::Ask,
    }
}

named_enum! {
    /// `cache.background`: prepare caches in the background.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
    #[serde(rename_all = "lowercase")]
    pub enum Background {
        #[default]
        Ask => "ask",
        Yes => "yes",
        No => "no",
    }
}

area! {
    /// `analysis:` in `satex.yaml`: where paths join, and what the run assumes.
    pub struct AnalysisConfig {
        /// Places where all paths still apart are merged into one. A `command`
        /// matches by meaning, so `\document` merges at `\begin{document}`
        /// however the run gets there. A `hook` is an lthooks name. Values the
        /// paths disagree on are merged, no path is dropped, and each merge is
        /// reported once as `paths-joined-at`.
        pub join_paths_at: Vec<JoinPoint> = vec![JoinPoint { command: Some("\\document".into()), hook: None }],
        /// Assumes the document compiles. A path where a package or the kernel
        /// raises a certain TeX error cannot be a real run, so it is dropped.
        /// Errors in your own text are always kept and reported. Each drop is
        /// reported once as an `assumption`, the last path is never dropped,
        /// and `false` keeps every path.
        pub assume_compiles: bool = true,
        /// Assumes a package closes every group it opens, so paths that differ
        /// only in open groups merge. `false` keeps them apart.
        pub assume_packages_close_groups: bool = true,
        /// Assumes the build sees this machine's environment variables, as
        /// Lua's `os.getenv` reads them. `false` makes every variable unknown.
        pub assume_environment: bool = true,
        /// Assumes pages break only where something forces it (`\clearpage`, `\newpage`, `\end`).
        /// `false` also follows a page break wherever the page may have filled, one path each way. A
        /// page past `\vsize` stands for several of TeX's: a `\vsplit` in its output routine leaves
        /// nothing over. The glue on a page stretches and shrinks by no less than nothing and no
        /// more than `\vsize`.
        pub assume_forced_page_breaks: bool = true,
        /// A choice undecided while a page is made takes one arm ([`crate::analysis::machine::Machine`]'s `page_arm`).
        pub assume_page_one_arm: bool = true,
        /// Assumes every position `\pdfsavepos` saves is the page's middle: marks
        /// compare as one point, so a test of two positions (same line?) takes one
        /// arm, and room computed against the page's size is on the page. Reported
        /// as `position-assumed`. `false` reads each position as any number.
        pub assume_positions: bool = true,
        /// Assumes a random number a package draws while it loads
        /// (`\pdfuniformdeviate`, expl3's `\int_rand:n`) is the middle of its
        /// range: such a number is an id, as tagpdf's namespace. Reported as
        /// `random-assumed`. `false` reads it as any number of the range, as one
        /// the document draws always is.
        pub assume_package_random: bool = true,
        /// Assumes formatting a message for the terminal or log (expl3's
        /// `\iow_wrap:nnnN`) changes nothing but the text it writes. A message over
        /// unknown text then writes unknown text, on one path, reported as an
        /// `assumption`. `false` wraps it for real, a path per way it may wrap.
        pub assume_messages_output_only: bool = true,
        /// Assumes a `\catcode` through a character satex could not pin down (a summarized loop's
        /// counter) never names a structural character, one of category neither letter nor other
        /// (`\ { } % $ & # ^ _`, space, end of line, active). Reported as `unknown-char-catcode`.
        /// `false` lets it reach them: the reader splits a path per category.
        pub assume_unknown_char_catcode: bool = true,
        /// Assumes a call whose run keeps forking on unknown values leaves what
        /// runs of its definition on other values left, each value widened to
        /// its type, and raises nothing. Reported as `call-learned-effect`.
        /// `false` walks every such call.
        pub assume_call_learned_effect: bool = true,
        /// Assumes a widened expl3 variable (`\l_x_fp`) holds a value of its
        /// kind: the ends its kind's constants share stay around typed text.
        /// Reported as `variable-kind-shape`. `false` widens it to any text.
        pub assume_variable_kind_shape: bool = true,
        /// `\pdffilesize` of a file of the project knows how many digits the size has
        /// (`\file_if_exist:nTF` then takes one path). `false`: only that it is not empty.
        /// An edit that changes the number of digits is read again from where the file was looked for.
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
    /// `gaps:` in `satex.yaml`: what SaTeX could not follow.
    pub struct Gaps {
        /// Append what a run could not follow to `file`.
        pub log: bool = true,
        /// Also print it.
        pub report: bool = true,
        /// Where the log goes. The cache directory's `gaps.ndjson` by default.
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
    /// A box of unknown size.
    Box,
    /// Typed digits over the whole range of a TeX integer.
    Number,
    /// A dimension as text: a number and unit letters.
    Dimen,
    /// Unknown text of any class.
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
    /// Settings read from `satex.yaml` ([`Config::discover`]), or the defaults
    /// when none exists: what to load, where to look, and the [`Limits`] that
    /// bound the run.
    pub struct Config {
        /// The `satex.yaml` this came from, when one was read.
        #[serde(skip)]
        pub source: Option<PathBuf> = None,
        /// These settings as they are without any project's `satex.yaml` ([`Config::users`]), where one is in effect.
        #[serde(skip)]
        pub user: Option<std::sync::Arc<Config>> = None,
        /// The folder whose `satex.yaml` last gave a `profiles` block, where the user does not trust every folder: only
        /// a trusted one's raises a limit.
        #[serde(skip)]
        pub foreign: Option<PathBuf> = None,
        /// What a run follows from the document.
        pub load: Load = Load::default(),
        pub search_paths: Vec<PathBuf> = Vec::new(),
        /// Fallback kpathsea search-path variables ([`PathsConfig`]). The
        /// environment and the project's build files are tried first.
        pub paths: PathsConfig = PathsConfig::default(),
        /// The installation to use instead of detecting one.
        pub texlive: Texlive = Texlive::default(),
        /// Where a run looks for the installation besides `texlive`.
        pub texmf: Texmf = Texmf::default(),
        /// The interpreted kernel and packages kept between runs.
        pub cache: Cache = Cache::default(),
        /// The limits on a package given as an archive.
        #[serde(serialize_with = "bound")]
        pub archive: Archive = Archive::default(),
        /// A preamble to interpret as this project's format, the way
        /// `mylatexformat` dumps one. Without it, a `%&` line or the build
        /// configuration names it.
        #[serde(default)]
        pub preload: Option<PathBuf> = None,
        /// TeX code read before the document's first line, as latexmk's
        /// `-usepretex` hands the engine: `\def\draft{}` and the like.
        #[serde(default)]
        pub pretex: String = String::new(),
        #[serde(serialize_with = "bound")]
        pub limits: Limits = Limits::default(),
        /// Effect summaries for macros satex should not follow ([`Stub`]), by name.
        pub stubs: std::collections::BTreeMap<String, Stub> = std::collections::BTreeMap::new(),
        pub plugins: PluginSwitches = PluginSwitches::default(),
        /// Macros to expand when reporting a value, such as `today` or `jobname`.
        /// Empty means report what the document wrote.
        pub expand_in_reports: Vec<String> = Vec::new(),
        /// Primitives the `primitive-tex-command` rule reports, each with the
        /// LaTeX command to suggest instead. An empty value suggests nothing.
        /// Entries add to what the rule already knows, or override one.
        pub latex_alternatives: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new(),
        /// How `$VISUAL` / `$EDITOR` is told the line of a finding, by the program's name without its extension:
        /// its arguments, with `{file}` and `{line}`. Entries add to the editors satex knows, or override one.
        #[serde(serialize_with = "user_only")]
        pub editors: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new(),
        /// What SaTeX could not follow.
        pub gaps: Gaps = Gaps::default(),
        /// Where paths join, and what the run assumes.
        pub analysis: AnalysisConfig = AnalysisConfig::default(),
        /// What `\write18` may do in this build. Unset, what the build files
        /// ask for (a latexmk engine command, an arara `shell: yes`), else
        /// TeX Live's `restricted`.
        pub shell_escape: Option<ShellEscape> = None,
        #[serde(default)]
        pub interaction: Interaction = Interaction::Nonstopmode,
        /// The line typed at each prompt (`\read` from the terminal, `\typein`) in `scrollmode`
        /// and `errorstopmode`. Empty: what is typed is unknown.
        #[serde(default)]
        pub answer: String = String::new(),
        /// What the clock reads when the run starts ([`Clock`]).
        #[serde(default)]
        pub clock: Clock = Clock::Now,
        pub engine: Option<Engine> = None,
        /// Which format the run starts from. Detected from the source when unset.
        pub kernel: Option<crate::plugins::Kernel> = None,
        pub provider: Option<crate::plugins::Provider> = None,
        pub platform: Option<crate::plugins::Platform> = None,
        pub output: Option<crate::plugins::Output> = None,
        pub at_letter: bool = false,
        /// Lint rule codes that never fire here, regardless of category. A
        /// profile sets this to the rules that do not apply to its kind of
        /// input (`unused-label` for a package, the `build-*` rules for
        /// anything with no build of its own to check).
        #[serde(default)]
        pub lint_off: Vec<String> = vec!["analysis-imprecision".to_string(), "assertion-proved".to_string()],
        /// `project:` in `satex.yaml`: which files are this project's own.
        #[serde(default)]
        pub project: Project = Project::default(),
        /// `lints:` in `satex.yaml`: what a single rule reads, under its code.
        #[serde(default)]
        pub lints: Lints = Lints::default(),
        /// `conventions:` in `satex.yaml`: how TeX is usually written, where
        /// the text alone does not say.
        #[serde(default)]
        pub conventions: Conventions = Conventions::default(),
        /// The profile in force: `--profile`, `profile:` here, or
        /// [`Profile::detect`], in that order. [`Config::apply_profile`] sets it
        /// for every run, so it is `Some` once analysis starts. `satex --version`
        /// and `satex query summary` show it.
        #[serde(default)]
        pub profile: Option<Profile> = None,
        /// `profiles.document`/`.package`/`.class`/`.literate`/`.plain` in
        /// `satex.yaml`: the partial config each profile merges over the
        /// general settings, the way [`Config::apply_profile`] applies one.
        #[serde(default)]
        pub profiles: Profiles = Profiles::default(),
        /// Progress reporting on stderr: 1 files, 2 token counts, 3 expansions.
        #[serde(default)]
        pub verbose: u8 = 0,
        pub trace: bool = false,
        /// Dev mode: each trace event carries the abstract state of its step.
        #[serde(default)]
        pub trace_state: bool = false,
        /// Record no events while a package or kernel file is read.
        #[serde(default)]
        pub trace_document_only: bool = false,
        /// Record only these lines of the main file, and what their calls do.
        pub trace_lines: Option<(u32, u32)> = None,
        /// Within the first traced line, skip what stands left of this column.
        pub trace_col: u32 = 0,
        /// The file `trace_lines` and `trace_col` refer to, by a trailing part of
        /// its path (`sub/a` or `a.tex`). The main file when unset.
        pub trace_file: Option<String> = None,
        /// Within the last traced line, skip what stands right of this column.
        pub trace_end_col: u32 = u32::MAX,
        /// Record only these steps of the run.
        pub trace_steps: Option<(u64, u64)> = None,
        /// Stop the run at this one of the trace's events (its `event`), so queries see the state there.
        #[serde(default)]
        pub trace_stop: Option<u32> = None,
        pub timings: bool = false,
        pub opaque_conditionals: Vec<String> = Vec::new(),
        /// Arms of a choice inside an expanding scan (`\edef`, `\csname`) run
        /// as paths and join where they meet in the scan (SEMANTICS.md § 14).
        /// Off, the command is re-run once per sequence of arms. On by default.
        pub arm_joins: bool = true,
        /// A macro call met again at a site in the state of its last time finds its vertex and
        /// edges in one row ([`crate::analysis::graph::DependencyGraph::call`]). Off, every call
        /// looks each of them up.
        pub call_rows: bool = true,
        /// Expand a macro whose arguments lie whole and concrete in a token list by TeX's own
        /// rules alone, without the full machine's records and termination checks (the kernel's
        /// build only, for now). Off, every call goes through the full machine.
        pub fast: bool = true,
        /// Freed memory stays with the process for its next allocations
        /// ([`crate::analysis::budget::keep_freed`]). Off, and always in the editor server and the playground, it goes back to the system after a delay.
        pub keep_freed: bool = true,
        pub record_arguments: bool = false,
        /// How the files a run reads map to TeX Live packages, for the
        /// dependency file depp writes.
        pub depp: crate::plugins::depp::DeppConfig = Default::default(),
        /// Which comments are magic: `% !TeX`, `% arara:` and the rest.
        pub magic: crate::plugins::magic::MagicConfig = Default::default(),
        /// The bibliography backend assumed where the document names none.
        pub bib: crate::plugins::bib::BibConfig = Default::default(),
        /// Whether and how far `\directlua` code runs.
        pub lua: crate::plugins::lua::run::LuaConfig = Default::default(),
        /// How `satex lsp` listens and re-analyzes.
        #[serde(default)]
        pub lsp: LspConfig = LspConfig::default(),
        /// A run's findings while it goes on.
        #[serde(default)]
        pub stream: StreamConfig = StreamConfig::default(),
        /// What `satex compile` runs and shows.
        #[serde(default)]
        pub compile: CompileConfig = CompileConfig::default(),
        /// How `--watch` waits for an edit.
        #[serde(default)]
        pub watch: WatchConfig = WatchConfig::default(),
        /// Where package documentation is looked for and which conventions are read.
        #[serde(default)]
        pub docs: DocsConfig = DocsConfig::default(),
        /// What `satex slice` leaves out.
        #[serde(default)]
        pub slice: SliceConfig = SliceConfig::default(),
        /// Where `satex new` gets provider files, and what an imported archive may hold.
        #[serde(default)]
        pub templates: TemplatesConfig = TemplatesConfig::default(),
        /// Where `satex query updates` learns of new releases and gets them.
        #[serde(default)]
        pub updates: UpdatesConfig = UpdatesConfig::default(),
        /// What `satex query clones` reads and reports of the code packages share.
        #[serde(default)]
        pub package_clones: PackageClones = PackageClones::default(),
        #[serde(default)]
        pub playground: PlaygroundConfig = PlaygroundConfig::default(),
        /// The editor features each type plugin adds.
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
    /// What the analysis of a document depends on: the settings without [`OUTPUT_ONLY`].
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

named_enum! {
    /// Which TeX engine runs. Its [`Engine::family`] is whose primitives the run assumes
    /// ([`crate::plugins::Plugins::engine`]), and the engine itself is the program that answers for its release
    /// ([`crate::plugins::Plugins::binary`]). LuaTeX is built with HarfBuzz or LuaJIT too. pTeX typesets Japanese,
    /// upTeX all of Unicode, both also with ε-TeX's extensions (ptex-guide-en.pdf § 3).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
    #[serde(rename_all = "lowercase", remote = "Self")]
    pub enum Engine {
        Tex => "tex",
        PdfTeX => "pdftex",
        LuaTeX => "luatex",
        XeTeX => "xetex",
        LuaHBTeX => "luahbtex",
        LuaJitTeX => "luajittex",
        LuaJitHBTeX => "luajithbtex",
        PTeX => "ptex",
        EPTeX => "eptex",
        UpTeX => "uptex",
        EUpTeX => "euptex",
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
    /// The program that starts this engine with the LaTeX format, which is
    /// also latexmk's setting for it (latexmk manual, "$pdflatex").
    /// The engine a program name drives: `lualatex` is LuaTeX with the LaTeX
    /// format, and a magic comment names the program.
    pub fn from_program(program: &str) -> Option<Engine> {
        Self::named(program).map(|(_, engine)| engine)
    }

    /// The program of [`Self::PROGRAMS`] that `program` names, whatever folder it is given with.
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
    pub const PROGRAMS: [(&'static str, Engine); 32] = [
        ("pdflatex", Engine::PdfTeX),
        ("lualatex", Engine::LuaTeX),
        ("xelatex", Engine::XeTeX),
        ("latex", Engine::PdfTeX),
        ("pdftex", Engine::PdfTeX),
        ("luatex", Engine::LuaTeX),
        ("xetex", Engine::XeTeX),
        ("tex", Engine::Tex),
        ("etex", Engine::PdfTeX),
        // pdfTeX with the AMS-TeX format (`fmtutil.cnf`: `amstex pdftex`)
        ("amstex", Engine::PdfTeX),
        ("lualatex-dev", Engine::LuaTeX),
        ("dvilualatex", Engine::LuaTeX),
        ("dviluatex", Engine::LuaTeX),
        // TeX Live's development formats (`fmtutil.cnf`: `latex-dev`, ...)
        ("latex-dev", Engine::PdfTeX),
        ("pdflatex-dev", Engine::PdfTeX),
        ("xelatex-dev", Engine::XeTeX),
        ("dvilualatex-dev", Engine::LuaTeX),
        ("context", Engine::LuaTeX),
        ("contextjit", Engine::LuaTeX),
        ("luametatex", Engine::LuaTeX),
        ("mtxrun", Engine::LuaTeX),
        ("luahbtex", Engine::LuaHBTeX),
        ("luajittex", Engine::LuaJitTeX),
        ("luajithbtex", Engine::LuaJitHBTeX),
        // pLaTeX needs ε-TeX's extensions, so its programs run the engines that have them
        ("platex", Engine::EPTeX),
        ("uplatex", Engine::EUpTeX),
        ("platex-dev", Engine::EPTeX),
        ("uplatex-dev", Engine::EUpTeX),
        ("ptex", Engine::PTeX),
        ("eptex", Engine::EPTeX),
        ("uptex", Engine::UpTeX),
        ("euptex", Engine::EUpTeX),
    ];

    /// The names of [`Self::PROGRAMS`].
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
        match self {
            Engine::LuaHBTeX | Engine::LuaJitTeX | Engine::LuaJitHBTeX => Engine::LuaTeX,
            _ => self,
        }
    }

    /// Whether HarfBuzz is built in, as Lua's `luaharfbuzz`.
    pub fn has_harfbuzz(self) -> bool {
        matches!(self, Engine::LuaHBTeX | Engine::LuaJitHBTeX)
    }

    /// One of the pTeX family: kanji tokens, JFM fonts, writing directions (ptex-manual.pdf).
    pub fn has_ptex(self) -> bool {
        matches!(self, Engine::PTeX | Engine::EPTeX | Engine::UpTeX | Engine::EUpTeX)
    }

    /// upTeX's internal Unicode, where pTeX keeps kanji in EUC-JP (ptex-guide-en.pdf § 8.1).
    pub fn has_uptex(self) -> bool {
        matches!(self, Engine::UpTeX | Engine::EUpTeX)
    }

    pub fn program(self) -> &'static str {
        match self {
            Engine::Tex => "tex",
            Engine::PdfTeX => "pdflatex",
            Engine::LuaTeX | Engine::LuaHBTeX | Engine::LuaJitTeX | Engine::LuaJitHBTeX => "lualatex",
            Engine::XeTeX => "xelatex",
            Engine::PTeX | Engine::EPTeX => "platex",
            Engine::UpTeX | Engine::EUpTeX => "uplatex",
        }
    }
    /// Whether a program writes DVI rather than PDF: `latex`, `etex`, `amstex` and
    /// `dvilualatex` run pdfTeX or LuaTeX with `\pdfoutput` (`\outputmode`)
    /// zero, and Knuth's `tex` and the pTeX family know no other output.
    pub fn writes_dvi(program: &str) -> bool {
        let name = program_name(program);
        if Engine::from_program(&name).is_some_and(Engine::has_ptex) {
            return true;
        }
        matches!(
            name.strip_suffix("-dev").unwrap_or(&name),
            "tex" | "latex" | "etex" | "amstex" | "dvilualatex" | "dviluatex"
        )
    }
    /// ε-TeX's extensions: in every engine but Knuth's TeX, which is
    /// `tex`, and pTeX and upTeX started without them (doc/primitive-facts.md).
    pub fn has_etex(self) -> bool {
        !matches!(self, Engine::Tex | Engine::PTeX | Engine::UpTeX)
    }
    /// pdfTeX's own `\pdf…` primitives. LuaTeX dropped them for
    /// `\pdfextension` and friends (LuaTeX manual, "Changes from pdfTeX"),
    /// and XeTeX only ever took the position and page-size ones.
    pub fn has_pdftex(self) -> bool {
        self == Engine::PdfTeX
    }
    /// The unprefixed extensions pdfTeX added that XeTeX and LuaTeX kept:
    /// `\expanded`, `\ifincsname`, `\partokenname`, the protrusion codes.
    pub fn has_pdftex_extensions(self) -> bool {
        matches!(self, Engine::PdfTeX | Engine::XeTeX | Engine::LuaTeX)
    }
    /// The Unicode-math `\U…` primitives and the random-number and
    /// `\primitive` extensions XeTeX and LuaTeX share.
    pub fn has_unicode_math(self) -> bool {
        matches!(self, Engine::XeTeX | Engine::LuaTeX)
    }
    pub fn has_luatex(self) -> bool {
        self.family() == Engine::LuaTeX
    }
    pub fn has_xetex(self) -> bool {
        self == Engine::XeTeX
    }
    /// How this engine reads an input file. `tex` and `pdftex` are 8-bit:
    /// they read bytes (tex.web § 232), so a two-byte UTF-8 character is two
    /// character tokens. XeTeX and LuaTeX read UTF-8 characters.
    pub fn encoding(self) -> Encoding {
        match self {
            Engine::Tex | Engine::PdfTeX => Encoding::Bytes,
            Engine::XeTeX => Encoding::Utf8,
            Engine::LuaTeX | Engine::LuaHBTeX | Engine::LuaJitTeX | Engine::LuaJitHBTeX => Encoding::Lua,
            Engine::PTeX | Engine::EPTeX => Encoding::Euc,
            Engine::UpTeX | Engine::EUpTeX => Encoding::Uptex,
        }
    }
}

pub use crate::text::Encoding;

named_enum! {
    /// Which kind of input a run analyzes, and so which `profiles.*` block in `satex.yaml` its
    /// defaults come from: `document` (the default), `package` (`.sty`, and a `.dtx`/`.fdd` without
    /// `\ProvidesClass`), `class` (`.cls`, or a `.dtx`/`.fdd` with it), `literate` (`.ins`), `test` (an
    /// l3build test, `.lvt`/`.pvt`) or `plain` (plain TeX, no LaTeX). Chosen from the input's extension and,
    /// where that says nothing, what its code starts with ([`Profile::detect`]). `--profile NAME` and
    /// `profile:` in `satex.yaml` override the choice. A file the run reaches gets the rules of its own
    /// kind too ([`Config::off_in_file`]).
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

impl Profile {
    /// What `path`'s extension makes a file, `None` where it says nothing. A `.dtx` says
    /// nothing: it is what each file docstrip makes of it is, or the documentation as written.
    /// [`crate::analysis::machine::Machine::analyze`] reads a main file by this too.
    pub fn of_name(path: Option<&Path>) -> Option<Profile> {
        match path?.extension()?.to_str()? {
            "sty" => Some(Profile::Package),
            "cls" => Some(Profile::Class),
            "ins" => Some(Profile::Literate),
            "lvt" | "pvt" => Some(Profile::Test),
            _ => None,
        }
    }

    /// The profile `path`/`source` implies: by [`Self::of_name`], else by what the code starts with
    /// (`\ProvidesClass`/`\ProvidesPackage` or `\documentclass`/`\documentstyle` at the first
    /// substantial line), else `document` if `\documentclass` or `\begin{document}` appears anywhere
    /// in the code, else `plain`. Comments are no code: a note naming `\documentclass` makes nothing a
    /// document. `\begin` counts because plain TeX has no environments, so a file that opens one is
    /// LaTeX even when an `\input` file holds its `\documentclass`.
    pub fn detect(path: Option<&Path>, source: &str) -> Profile {
        if let Some(profile) = Self::of_name(path) {
            return profile;
        }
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

/// `line` up to its first `%` that is not escaped as `\%`.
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

/// `profiles:` in `satex.yaml`: the partial config each [`Profile`] merges
/// over the general settings, the same way `merge_value` merges a layer.
/// An empty (or absent) block changes nothing.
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
    /// The built-in profile defaults, in force even with no `satex.yaml`. A package or class is
    /// read as its author sees it: `@` is a letter, its own definitions are not flagged as unused
    /// outside what it defines, and the lints that only fit a document with its own build are
    /// off. So are those that read a library as a document: it programs in TeX's primitives,
    /// states each package it needs itself, loads them for the macros its users call, defines
    /// colors for them, and repeats code where a macro would change when it expands. A
    /// `.dtx`/`.ins` unpacks to one of those and gets the same defaults. An l3build test is a
    /// document that programs in primitives, sets sentinels it overwrites before reading, repeats
    /// test code on purpose and is built by l3build, not by its own preamble. Plain TeX has none of
    /// LaTeX's labels or microtype to suggest. No profile stops what the run loads: the guess that
    /// a file is plain TeX is wrong when it `\input`s a LaTeX document, and the classes and packages
    /// that document loads must still run.
    fn default() -> Profiles {
        fn parse(yaml: &str) -> serde_yaml_ng::Value {
            serde_yaml_ng::from_str(yaml).expect("built-in profile default is valid YAML")
        }
        let package = parse(
            "at_letter: true\n\
             lints: {unused-definition: {report_public: false}, clones: {enabled: false}}\n\
             lint_off: [analysis-imprecision, unused-label, microtype-available, preamble-cost, \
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
                 lint_off: [analysis-imprecision, preamble-cost, primitive-tex-command, dead-definition, \
                   build-engine-mismatch, build-engine-options, build-bibliography-unneeded]\n",
            ),
            plain: parse(
                "lint_off: [analysis-imprecision, unused-label, microtype-available, hand-set-quantity, math-shift-dollars]\n",
            ),
        }
    }
}

named_enum! {
    /// What makes `satex lint` exit 1 (`lints.fail-on`, `--fail-on`).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
    #[serde(rename_all = "lowercase")]
    pub enum FailOn {
        /// An error finding.
        #[default]
        Error => "error",
        /// A warning or an error finding.
        Warning => "warning",
        /// An error finding, or a run that did not read the whole document.
        Incomplete => "incomplete",
        /// Nothing: exit 0 whatever the run found.
        Never => "never",
    }
}

/// `lints:` in `satex.yaml`: what one rule reads, under its own code. A rule's options are spelled as every
/// other setting, with `_` ([`spell_options`] reads the `-` some had).
/// `lint_off`, which every rule obeys, stays a general setting.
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

/// `lints.early:` in `satex.yaml`: the rules that need no run report first, on a sketch of the
/// document, and the run then confirms or retracts each finding. The sketch reads the names below
/// with their standard meaning (assumption `early-standard-names`).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Early {
    /// Whether `satex lint` and the editor show these findings before the run ends.
    pub enabled: bool,
    /// Commands, without the backslash, assumed to read the file their braced argument names.
    pub inputs: Vec<String>,
    /// Environments assumed to read their bodies verbatim.
    pub verbatim: Vec<String>,
    /// Commands assumed to read verbatim up to their delimiter, as `\verb` does.
    pub inline_verbatim: Vec<String>,
    /// Commands assumed to define the label their argument names.
    pub labels: Vec<String>,
    /// Commands assumed to refer to the labels their argument lists.
    pub references: Vec<String>,
    /// Commands assumed to cite the bibliography keys their argument lists.
    pub citations: Vec<String>,
    /// Commands assumed to name the bibliography databases their argument lists.
    pub bibliographies: Vec<String>,
    /// Commands assumed to load the packages their argument lists, options in brackets before it.
    pub packages: Vec<String>,
    /// Commands assumed to include the graphic file their argument names, as graphicx's.
    pub graphics: Vec<String>,
    /// The extensions graphics tries for a name given without one, as `\Gin@extensions` lists them.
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

/// `lints.links:` in `satex.yaml`: how the link rules read and check URLs and DOIs.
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

/// `lints.foreign-read:` in `satex.yaml`: what a document may read outside its project unreported.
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

/// `lints.runnable-write:` in `satex.yaml`: the files some program runs as code.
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
    /// `lints.clones:` in `satex.yaml`: which repeated blocks of the source are worth a macro.
    pub struct Clones {
        /// Whether the rule looks for clones at all.
        pub enabled: bool = true,
        /// Tokens a clone must share, its differing values not counted.
        pub min_tokens: usize = 40,
        /// Source lines a clone must span.
        pub min_lines: usize = 1,
        /// The share of matching tokens two near-identical blocks need. 1 finds
        /// only blocks that differ in their values.
        pub similarity: f64 = 0.85,
        /// The most holes a macro the fix writes may take. TeX allows 9.
        pub max_parameters: usize = 9,
        /// The share of a clone its differing values may take, so paragraphs and
        /// lists of items are no clones.
        pub max_value_share: f64 = 0.5,
        /// Regexes on environment names whose bodies are never read for clones.
        pub ignore: Vec<String> = Vec::new(),
        /// Where to look: `body`, `preamble` or `both`.
        pub scope: CloneScope = CloneScope::Both,
        /// How many places a block must stand at.
        pub min_occurrences: usize = 2,
        /// Tokens of a window whose hash finds candidates: smaller finds shorter clones.
        pub seed: usize = 8,
        /// How many later places with the same window one place is compared with.
        pub partners: usize = 32,
        /// Characters a macro must save to be worth it: the shared text each
        /// further place drops, less `parameter-cost` per argument at every call.
        pub min_saved: usize = 20,
        /// Characters one argument costs at a call: its braces, its value's
        /// reading, the reader's lookup of what it means.
        pub parameter_cost: usize = 12,
    }
}

/// Which part of the document [`Clones`] reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CloneScope {
    Body,
    Preamble,
    Both,
}

area! {
    /// `lints.table-rules:` in `satex.yaml`.
    pub struct TableRules {
        /// Rows with text, header included, a table needs for its rules to matter.
        pub rows: usize = 3,
    }
}

area! {
    /// `lints.low-contrast-color:` in `satex.yaml`: WCAG 2's contrast minimum (success criterion 1.4.3).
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
    /// `lints.indistinct-colors:` in `satex.yaml`: CIELAB distances (CIE76, Delta E).
    pub struct IndistinctColors {
        /// Two colors closer than this under a simulated color vision deficiency look alike.
        pub below: f64 = 15.0,
        /// Two colors at least this far apart for normal vision are meant to differ.
        pub apart: f64 = 30.0,
    }
}

area! {
    /// `lints.spelled-out-macro:` in `satex.yaml`.
    pub struct SpelledOutMacro {
        /// When a typed word is the command's word ([`crate::util::equiv::Level`]).
        pub equivalence: crate::util::equiv::Level = crate::util::equiv::Level::Glyphs,
        /// Words shorter than this are left alone.
        pub min_length: usize = 3,
    }
}

area! {
    /// `lints.ignored-request:` in `satex.yaml`.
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
    /// `lints.itemize-numbered:` in `satex.yaml`.
    pub struct ItemizeNumbered {
        /// Items a list needs for its hand-written numbers to matter.
        pub items: usize = 2,
    }
}

area! {
    /// `lints.itemize-described:` in `satex.yaml`.
    pub struct ItemizeDescribed {
        /// Items a list needs to read as a description.
        pub items: usize = 2,
        /// Letters every label shows for it to count as words, not a symbol.
        pub letters: usize = 4,
    }
}

area! {
    /// `lints.count-mismatch:` in `satex.yaml`.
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
    /// `lints.hand-set-ordinal:` in `satex.yaml`.
    pub struct HandSetOrdinal {
        /// The `\languagename`s whose ordinals end in `st`, `nd`, `rd` and `th`.
        pub languages: Vec<String> = words(ENGLISH),
    }
}

area! {
    /// `lints.footnote-before-punctuation:` in `satex.yaml`.
    pub struct FootnoteBeforePunctuation {
        /// The `\languagename`s that set a footnote's mark after the punctuation.
        pub languages: Vec<String> = words(ENGLISH),
    }
}

/// babel's names of English.
const ENGLISH: &str = "english american british USenglish UKenglish canadian australian newzealand";

/// `lints.package-successor:` in `satex.yaml`: packages a successor continues.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct PackageSuccessor {
    pub successors: Vec<Successor>,
}

/// One package, the package that continues it, and what moving changes.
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
    /// `lints.build-cost:` in `satex.yaml`: when a part of the build is worth
    /// a format (`preamble-cost`), `\includeonly` (`includeonly-available`) or another image
    /// (`transparent-image`).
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
    /// Whether `part` of `total` tokens is worth saving.
    pub fn costly(&self, part: u64, total: u64) -> bool {
        part >= self.tokens && part as f64 >= self.share * total as f64
    }
}

area! {
    /// `lints.microtype-available:` in `satex.yaml`.
    pub struct MicrotypeAvailable {
        /// Characters of justified paragraph text the body must set: about a page.
        pub characters: u64 = 2500,
    }
}

/// `lints.sentence-capital:` in `satex.yaml`.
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
    /// `lints.abbreviation-space:` in `satex.yaml`.
    pub struct AbbreviationSpace {
        /// The `\languagename`s that put a thin space inside `z. B.`
        pub languages: Vec<String> = words("german ngerman austrian naustrian swissgerman nswissgerman"),
    }
}

area! {
    /// `lints.ellipsis-dots:` in `satex.yaml`.
    pub struct EllipsisDots {
        /// chktex's `CenterDots`: what an ellipsis stands between when `\cdots` belongs.
        pub center: String = "=+-<>".into(),
    }
}

/// `lints.user-pattern:` in `satex.yaml`: chktex's `UserWarn` (warning 20)
/// and `UserWarnRegex` (warning 44). Both empty, so the rule is silent
/// until the project fills one in.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct UserPattern {
    /// Literal strings reported wherever the document's own text has them, as chktex's `UserWarn`.
    pub patterns: Vec<String>,
    /// Regular expressions reported the same way, as chktex's `UserWarnRegex`.
    pub regexes: Vec<String>,
}

area! {
    /// `lints.comment-marker:` in `satex.yaml`: the markers in a comment worth
    /// a finding.
    pub struct CommentMarker {
        /// The markers in a comment worth a finding. This is satex's
        /// reading of chktex's warning 22, which prints every comment.
        pub markers: Vec<String> = ["TODO", "FIXME", "XXX", "HACK"].iter().map(|m| (*m).to_string()).collect(),
    }
}

area! {
    /// `lints.wrong-dash:` in `satex.yaml`: how many hyphens in a row are
    /// right in each context, as chktex's `HyphDash`, `NumDash` and `WordDash`
    /// set them, and the spellings to leave alone (`DashExcpt`).
    pub struct WrongDash {
        /// How many hyphens in a row belong between letters, as chktex's
        /// `HyphDash`. The first entry is what a fix writes.
        pub letters: Vec<usize> = vec![1, 3],
        /// How many belong between two words that each start with a capital: a compound (`Baden-Baden`), or an en-dash
        /// for a route or a pair of names (`Berlin--Hamburg`).
        pub names: Vec<usize> = vec![1, 2, 3],
        /// How many belong between numbers, as chktex's `NumDash`. Hyphens
        /// inside an identifier such as an ISBN or a date (another hyphen,
        /// a letter or a `/` in the same word) are left alone.
        pub digits: Vec<usize> = vec![2],
        /// How many belong between spaces, as chktex's `WordDash`. Two is
        /// Bringhurst's spaced en-dash.
        pub words: Vec<usize> = vec![3, 2],
        /// Whole spellings to leave alone, as chktex's `DashExcpt`.
        pub except: Vec<String> = vec!["Birch--Swinnerton-Dyer".to_string()],
    }
}

area! {
    /// `lints.unused-definition:` in `satex.yaml`.
    pub struct UnusedDefinition {
        /// Whether the rule also reports a name that is not `private`. The
        /// package and class profiles turn it off, since such a name is the
        /// package's public interface, and the caller, not this run, is the one
        /// to use it.
        pub report_public: bool = true,
        /// Regexes on the name (no backslash) of what is private: an `@`
        /// (source2e `classes.dtx`), expl3's `__` (interface3, "The naming
        /// scheme": `\__module_function:n`, `\l__module_name_tl`). A public
        /// expl3 function (`\module_function:n`) is other packages' interface.
        pub private: Vec<String> = vec!["@".into(), "__".into()],
        /// Regexes on the name as written (`\\my@hook`). A match is never reported.
        pub ignore: Vec<String> = Vec::new(),
        /// Whether the rule also reports a pgf key nothing uses. Off by
        /// default, since the user sets keys.
        pub pgf_keys: bool = false,
    }
}

/// `paths:` in `satex.yaml`: the fallback value of each kpathsea search-path
/// variable ([`crate::project::paths::VARIABLES`]), used when neither the process
/// environment nor the project's `latexmkrc`/Makefile sets it. Each is a
/// list of directories in kpathsea path syntax (a trailing `//` recurses),
/// overridable with `--set paths.texinputs=[…]`.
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
    /// This config's fallback list for the kpathsea variable named
    /// `variable` (`"TEXINPUTS"`, …), or an empty slice when it is not one
    /// satex tracks.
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
    /// `project:` in `satex.yaml`: where the project ends, and which of the
    /// files it reads are someone else's.
    pub struct Project {
        /// Globs of files satex still reads and analyzes, so their macros,
        /// counters and labels count, but reports only the errors that stop
        /// the build in and offers no fixes for, such as
        /// `["_config/**", "*.cls"]`. Each glob is
        /// relative to the `satex.yaml` that sets it, and `*` crosses
        /// directories.
        pub frozen: Vec<String> = Vec::new(),
        /// Whether the files of every git repository other than the main
        /// file's, such as a submodule or a nested clone, are frozen too. A
        /// file belongs to the repository of its nearest directory with a
        /// `.git` in it. Such code is someone else's, and the document only
        /// uses it.
        pub freeze_other_repositories: bool = true,
        /// Whether the `satex.yaml` files above this one and the global one
        /// are ignored, like `root = true` in `.editorconfig`. `--config` and
        /// `--set` still apply.
        pub ignore_other_configs: bool = false,
        /// The root document, relative to the project directory: what a run starts
        /// from when none is named, over a `% !TeX root` line and every guess.
        pub root: Option<PathBuf> = None,
        /// How many folder levels below the project directory are searched for documents,
        /// inputs and bibliographies. `satex query project` lists the folders left out.
        pub depth: usize = 8,
    }
}

/// Flat keys `satex.yaml` used before they were grouped into a block, and
/// where each now lives. Read for one release still, with a warning on
/// stderr; `--set` accepts the old dotted name the same way
/// ([`migrate_set_path`]).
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

/// Rewrites every legacy key [`LEGACY_KEYS`] names, and the old `cache: <bool>` switch (now
/// `cache.enabled`), into its new nested place in a raw YAML mapping from `context` (a file
/// path, or `--set`), before it becomes a [`Config`]. A key already spelled the new way stays.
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

/// One spelling for the options of each rule under `lints`: `_`, as in every other setting. Nine were
/// written with `-` (`lints.links.cache-days`), which still reads, with a warning. Rule codes keep theirs.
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

/// Where the stack is now: the address of a local.
#[inline(always)]
pub fn stack_here() -> usize {
    let marker = 0u8;
    std::hint::black_box(std::ptr::addr_of!(marker)) as usize
}

impl Limits {
    /// The limits the kernel is read under: the machine's bounds (time, memory, steps, nesting)
    /// as set, since a kernel one of them cuts is never kept, the rest at the default. A kernel
    /// read less exactly gains the document nothing.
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
        settings.texmf.bundle = None;
        settings.texmf.roots.clear();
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

    /// The configuration the kernel's build runs under, and an [`Config::interpretation`] of it
    /// the key of its cache. What is left at the default here is so in the build too, and one
    /// kernel serves every value of it. That is what only the document's run reads (`pretex`,
    /// `stubs`, `opaque_conditionals`, `at_letter`, `interaction`, `answer`, the load switches, `bib.early`, and
    /// `call_rows`, which a kernel's graph of vertices alone never has), every limit that trades
    /// precision for work ([`Limits::of_kernel`]), and the clock, which is fixed: the run's own
    /// is installed over it. `analysis` and the `\write18` access are asked for by name
    /// ([`crate::analysis::machine::Machine::assumes`], [`crate::plugins::Plugins::shell_escape`]).
    /// A kernel that asked for one set otherwise than the default is stored as the project's own,
    /// under the whole configuration. With `lookups`, where files are searched is left out too:
    /// only the resolver reads it, and a kernel cache is installed where every lookup finds what
    /// it found (`Format::lookups`).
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
        let parsed: Value = serde_yaml_ng::from_str(value).map_err(|e| format!("{migrated}: {e}"))?;
        let mut tree = serde_yaml_ng::to_value(&*self).map_err(|e| e.to_string())?;
        let mut slot = &mut tree;
        // `key+` appends to a list, as in a satex.yaml (`merge_value`)
        let (keys, append) = migrated.strip_suffix('+').map_or((migrated.as_str(), false), |k| (k, true));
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
        if let Value::Mapping(map) = &mut tree {
            spell_options(map, &format!("--set {path}"));
        }
        self.replace(read_checked(tree).map_err(|e| format!("{migrated}: {e}"))?);
        Ok(())
    }

    /// The settings by the user's word alone: the built-in ones, the user's own config, `--config` and `--set`.
    pub fn users(&self) -> &Config {
        self.user.as_deref().unwrap_or(self)
    }

    /// The settings that let a run take more than `most` does, by their [`bounds`].
    pub fn raised(&self, most: &Config) -> Vec<&'static str> {
        let tree = |cfg: &Config| serde_yaml_ng::to_value(cfg).unwrap_or_default();
        past(&tree(self), &tree(most)).into_iter().map(|(key, _)| key).collect()
    }

    /// The setting at the dotted `key`, as `satex.yaml` spells it.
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

    /// Takes the settings of `new` and keeps where they came from.
    fn replace(&mut self, new: Config) {
        *self = Config { source: self.source.take(), user: self.user.take(), foreign: self.foreign.take(), ..new };
    }

    /// A change the user makes, on [`Config::users`]: who changes the settings themselves makes it there too.
    pub fn both(&mut self, change: impl Fn(&mut Config) -> Result<(), String>) -> Result<(), String> {
        self.user.as_mut().map_or(Ok(()), |user| change(std::sync::Arc::make_mut(user)))
    }

    /// Every file [`Config::discover_layers`] may take settings from for `dir`, there or not.
    pub fn places(dir: &Path) -> Vec<PathBuf> {
        ancestor_configs(dir).into_iter().chain(global_config_file()).collect()
    }

    /// [`Config::discover_layers`]'s config alone.
    pub fn discover(dir: &Path) -> Config {
        Self::discover_layers(dir).0
    }

    /// The built-in defaults and the user's own config alone.
    pub fn own() -> Config {
        let mut value = serde_yaml_ng::to_value(Config::default()).unwrap_or(serde_yaml_ng::Value::Null);
        if let Some(global) = global_config_file().filter(|p| p.is_file()) {
            merge_file(&mut value, &global, &mut Vec::new(), Layer::User);
        }
        serde_yaml_ng::from_value(value).unwrap_or_default()
    }

    /// Every `satex.yaml` in effect for `dir`, merged in this order: the built-in defaults, the
    /// user's global config (`$XDG_CONFIG_HOME/satex/satex.yaml`, else `~/.config/satex/satex.yaml`,
    /// `%APPDATA%\satex\satex.yaml` on Windows), then every `satex.yaml` from the filesystem root
    /// down to `dir`, so a directory's own file wins over an ancestor's. `--config` and `--set`
    /// (`main.rs`) merge on top.
    ///
    /// A map merges key by key, recursively. A list replaces the outer value, unless the inner
    /// file spells the key with a trailing `+` (`skip_packages+: […]`), which appends. A file
    /// whose merged result does not fit `Config` (an unknown key, a wrong type) is left out, so
    /// one bad layer does not blank out the ones under it.
    ///
    /// Returns the merged config and the contributing files in merge order (`satex --version`
    /// lists them).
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
        // only a file that cannot be read fails: its contents are read as a discovered layer's are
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

/// The config file of `dir` and of each directory above it, innermost first.
fn ancestor_configs(dir: &Path) -> Vec<PathBuf> {
    // `.` has no ancestors: a bare file name's directory walks up from where it is.
    let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    dir.ancestors().map(|a| a.join(FILE_NAME)).collect()
}

/// The user's own config file in this process, instead of the platform's: no test reads the
/// developer's.
pub static USER_CONFIG: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The user's own config, read after the built-in defaults and before any
/// project `satex.yaml` (`dirs::config_dir`: `$XDG_CONFIG_HOME` or
/// `~/.config` on Linux, `~/Library/Application Support` on macOS,
/// `%APPDATA%` on Windows).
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

/// A notice about a config or build file, said once per process: each run reads the files again.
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

/// A size as the user reads it ("45.4 MiB") where that reads back as the same bytes, else as exact bytes. The shortened form
/// alone rounded a bound by up to 52 kB each time a configuration went through text, so a copy pruned to another bound.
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

/// [`user_only`] for a size ([`exact_size`]).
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

/// [`bound`] for one that 0 lifts.
pub fn bound_or_none<T: Serialize, S: serde::Serializer>(value: &T, serializer: S) -> Result<S::Ok, S::Error> {
    if MARKING.get() { serializer.serialize_str(BOUND_OR_NONE) } else { value.serialize(serializer) }
}

/// [`bound_or_none`] for a size ([`exact_size`]).
pub fn size_or_none<S: serde::Serializer>(size: &bytesize::ByteSize, serializer: S) -> Result<S::Ok, S::Error> {
    if MARKING.get() { serializer.serialize_str(BOUND_OR_NONE) } else { exact_size(size, serializer) }
}

/// The dotted path of every setting whose mark `takes` takes.
fn marked<T>(takes: impl Fn(String, &str) -> Option<T>) -> Vec<T> {
    let (keys, _) = crate::util::slot::within(&MARKING, true, keys);
    keys.into_iter().filter_map(|(key, v)| takes(key, v.as_str()?)).collect()
}

/// The dotted path of every setting marked [`user_only`].
pub fn user_keys() -> &'static [String] {
    static KEYS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    KEYS.get_or_init(|| marked(|key, mark| (mark == USER_ONLY).then_some(key)))
}

/// The dotted path of every setting marked [`bound`], and whether 0 lifts it.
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

/// Whether the dotted path `inner` is `outer` or below it.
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
    // An unknown (or removed) key is dropped with a warning naming it; the
    // rest of the file applies.
    loop {
        let e = match fits(&incoming) {
            Ok(candidate) => {
                *base = candidate;
                return files.push(path.to_path_buf());
            }
            Err(e) => e,
        };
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
            let paths = paths();
            let near = crate::util::nearest::closest(&key, &paths).filter(|near| *near != key);
            let near = near.map_or(String::new(), |near| format!(". Did you mean `{near}`?"));
            warn(format!("satex: {shown}: warning: unknown key `{key}` ignored, the rest of the file applies{near}"));
            incoming = without;
            continue;
        }
        // a value of the wrong type: the setting whose removal changes the error is the one, or, where several
        // are wrong in the same way, one that is wrong alone
        let leaves = leaf_paths(&incoming);
        let culprit = leaves.iter().find_map(|at| without(at.split_last()?.1, at.last()?)).or_else(|| {
            leaves.iter().find_map(|at| {
                let value = at.iter().try_fold(&incoming, |v, key| v.get(key.as_str()))?;
                let alone = at.iter().rfold(value.clone(), |v, key| {
                    serde_yaml_ng::Value::Mapping([(key.as_str().into(), v)].into_iter().collect())
                });
                fits(&alone).err()?;
                let mut rest = incoming.clone();
                let (name, parent) = at.split_last()?;
                remove_key(&mut rest, parent, name);
                Some((rest, at.join(".")))
            })
        });
        let Some((without, key)) = culprit else { return warn(format!("satex: {shown}: ignored: {e}")) };
        warn(format!("satex: {shown}: warning: `{key}` ignored: {e}, the rest of the file applies"));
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

/// The paths of the mappings in `value` that hold the key `name`.
fn key_paths(value: &serde_yaml_ng::Value, name: &str) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    walk(value, &mut Vec::new(), &mut |_, at| {
        if let Some((_, above)) = at.split_last().filter(|(key, _)| *key == name) {
            found.push(above.to_vec());
        }
    });
    found
}

/// The paths of the settings in `value`: every value that is not itself a mapping.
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

/// Every dotted key path `satex.yaml` takes, with its default, read off the defaults.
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

/// Every option and section by its dotted path.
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

    /// A user names the engine by the program they run. Pins that `--set engine=lualatex` was refused, and
    /// that a cache holds the engine's place in the list, whatever it was called.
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

    /// Bug: sizes were written as "45.4 MiB", so a probe run's copy of `limits.cache_size` was off by up to 52 kB and
    /// left the directory over the bound (CI). The editor and the command line build and read one kernel: what a report
    /// keeps of the calls is no part of it.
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
        (loud.cache.background, loud.limits.cache_size) = (Background::No, bytesize::ByteSize::b(1));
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

    /// The setup answer goes into a hand-kept file: comments and other keys stay, an existing
    /// `cache:` block gets the key (replacing its line, so never two), a missing one is added.
    /// An inline `cache:` is left alone (`None`), as rewriting a flow mapping could lose content.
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

    /// The answer replaces the file whole, so a kill mid-write leaves no half config. CRLF and
    /// permissions stay, and a symlinked config stays a link.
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

    /// Starting a background process is the user's choice, never a project's (maybe someone
    /// else's): a project `cache.background` is ignored with a warning, the user's own is not. A
    /// project value the user's own config set already changes nothing and is not named. Pins a UX
    /// report that took that silence for a project setting the key.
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
        assert_eq!(project.cache.background, Background::Ask);
        let mut value = serde_yaml_ng::to_value(Config::default()).unwrap();
        merge_file(&mut value, &file, &mut Vec::new(), Layer::User);
        let ((), said) = warned(|| merge_file(&mut value, &file, &mut Vec::new(), Layer::Project));
        assert!(said.is_empty(), "{said:?}");
        let user: Config = serde_yaml_ng::from_value(value).unwrap();
        assert_eq!(user.cache.background, Background::Yes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The repo's `satex.yaml` lists every `limits:` value as documentation, but a run gets
    /// [`Limits::default`]. Checks the two never drift apart.
    #[test]
    fn the_repo_satex_yaml_lists_the_same_limits_as_limits_default() {
        let path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).join(FILE_NAME);
        let cfg = Config::read(&path).expect("repo satex.yaml reads as a Config");
        assert_eq!(cfg.limits, Limits::default());
        assert_eq!(cfg.conventions, Conventions::default());
    }

    /// Every `conventions:` key the defaults have is described in the repo's `satex.yaml`.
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

    /// Bug: `limits.memry` was answered with no option to try instead, then with `memory`, which cannot be typed as it
    /// is.
    #[test]
    fn set_names_the_options_where_an_unknown_path_stops() {
        let e = Config::default().set("limits.memry", "1G").unwrap_err();
        assert!(e.ends_with("Did you mean `limits.memory`?"), "{e}");
        let e = Config::default().set("limits.xyzzy", "1").unwrap_err();
        assert!(e.contains("Options there:") && e.ends_with(" more"), "{e}");
    }

    /// Pins `ligature: 11`, `unit: furlong` and `math_inline: bogus`, all read without a word.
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
        // what a profile sets, once it is in force
        let mut cfg = Config::default();
        cfg.set("profiles.package", "{conventions: {quotes: {ligature: 11}}}").unwrap();
        assert!(cfg.apply_profile(Profile::Package).is_err());
        // in a file the one setting is left out, the rest applies
        let dir = std::env::temp_dir().join("satex-config-range-test");
        std::fs::create_dir_all(&dir).unwrap();
        write(&dir, "satex.yaml", "conventions:\n  quotes:\n    ligature: 11\n  lengths:\n    unit: mm\n");
        let (cfg, _) = Config::discover_layers(&dir);
        assert_eq!((cfg.conventions.quotes.ligature, cfg.conventions.lengths.unit.as_str()), (3, "mm"));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// An empty temporary directory, with an empty `project` inside.
    fn fresh(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("project")).unwrap();
        dir
    }

    fn write(dir: &Path, name: &str, text: &str) {
        std::fs::write(dir.join(name), text).unwrap();
    }

    #[test]
    fn ancestor_layers_merge_outer_first_and_a_list_replaces() {
        let dir = fresh("satex-config-merge-test");
        let inner = dir.join("project");
        // Old-style flat keys, to check they still load with the same effect.
        write(&dir, "satex.yaml", "load_packages: false\nskip_packages: [a]\n");
        write(&inner, "satex.yaml", "load_classes: false\nskip_packages: [b]\n");
        let (cfg, files) = Config::discover_layers(&inner);
        // The inner file wins where both set a key, and inherits what only
        // the outer one set; a plain list replaces rather than merging.
        assert!(!cfg.load.packages);
        assert!(!cfg.load.classes);
        assert_eq!(cfg.load.skip, vec!["b".to_string()]);
        assert!(files.ends_with(&[dir.join("satex.yaml"), inner.join("satex.yaml")]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_project_does_not_choose_the_cache_or_reach_the_network() {
        let dir = fresh(&format!("satex-config-user-keys-{}", std::process::id()));
        write(
            &dir,
            "satex.yaml",
            "project: {ignore_other_configs: true}\ncache: {dir: ./c, enabled: false}\nplugins: {packages: true}\n",
        );
        let (cfg, _) = Config::discover_layers(&dir);
        assert_eq!(cfg.cache.dir, None);
        assert!(!cfg.plugins.packages);
        // The rest of the file applies.
        assert!(!cfg.cache.enabled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unknown_key_is_dropped_and_the_rest_applies() {
        let dir = fresh("satex-config-unknown-key-test");
        write(
            &dir,
            "satex.yaml",
            "limits: {stall_tokens: 5, widen_after: 2, region_share: 3}\nload: {classes: false}\n",
        );
        let (cfg, files) = Config::discover_layers(&dir);
        assert_eq!(cfg.limits.widen_after, 2);
        assert!(!cfg.load.classes);
        assert_eq!(files.last(), Some(&dir.join("satex.yaml")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The `texlive-compat` range: off by default, `max: latest` is the open end, `years` and
    /// `min`/`max` contradict, `--texlive` spells each form. A misread range checks the wrong
    /// releases.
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
        let dir = fresh("satex-config-merge-new-style-test");
        let inner = dir.join("project");
        write(&dir, "satex.yaml", "load: {packages: false}\ntexlive: {year: 2026}\n");
        write(&inner, "satex.yaml", "load: {classes: false}\n");
        let (cfg, _) = Config::discover_layers(&inner);
        assert!(!cfg.load.packages);
        assert!(!cfg.load.classes);
        assert_eq!(cfg.texlive.year, Some(2026));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_trailing_plus_appends_to_the_outer_list() {
        let dir = fresh("satex-config-merge-append-test");
        let inner = dir.join("project");
        write(&dir, "satex.yaml", "skip_packages: [a]\n");
        write(&inner, "satex.yaml", "skip_packages+: [b]\n");
        let (cfg, _) = Config::discover_layers(&inner);
        assert_eq!(cfg.load.skip, vec!["a".to_string(), "b".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_profile_can_extend_another_with_merge_keys() {
        let dir = fresh("satex-config-profile-extends-test");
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
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A value of the wrong type drops that setting alone: the rest of its file and the outer file apply.
    #[test]
    fn a_setting_that_does_not_fit_is_dropped_and_the_rest_applies() {
        let dir = fresh("satex-config-merge-invalid-test");
        let inner = dir.join("project");
        write(&dir, "satex.yaml", "load_packages: false\n");
        write(&inner, "satex.yaml", "load: {classes: [1]}\nat_letter: true\n");
        let (cfg, files) = Config::discover_layers(&inner);
        assert!(!cfg.load.packages && cfg.at_letter);
        assert_eq!(cfg.load.classes, Load::default().classes);
        assert!(files.ends_with(&[dir.join("satex.yaml"), inner.join("satex.yaml")]), "{files:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn ignore_other_configs_makes_a_file_the_root() {
        let dir = std::env::temp_dir().join(format!("satex-cascade-{}", std::process::id()));
        let inner = dir.join("inner");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(dir.join(FILE_NAME), "load: {packages: false}\n").unwrap();
        std::fs::write(inner.join(FILE_NAME), "project: {ignore_other_configs: true}\nload: {classes: false}\n")
            .unwrap();
        let (cfg, files) = Config::discover_layers(&inner);
        assert_eq!(files, vec![inner.join(FILE_NAME)]);
        assert!(cfg.load.packages, "the file above the root is not read");
        assert!(!cfg.load.classes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_internal_pattern_that_is_none_is_said() {
        let conventions = Conventions { internal: vec!["[unclosed".into()], ..Default::default() };
        let (internal, said) = warned(|| conventions.is_internal("x"));
        assert!(!internal);
        assert!(said.iter().any(|w| w.contains("conventions.internal `[unclosed` ignored")), "{said:?}");
    }

    /// Pins a crash on a `clock` cut inside a character, `x05:00` read as a zone, and `-00:30` written as `+00:30`.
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

    /// `project.frozen` names files below the config file's folder: one given without a folder, one whose name
    /// reads as a pattern, and in a profile block.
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

        let dir = fresh(&format!("satex-config-frozen [final]-{}", std::process::id()));
        write(&dir.join("project"), "a.tex", "");
        let file = dir.join("project/a.tex").canonicalize().unwrap();
        let matches = |glob: &String| globset::Glob::new(glob).unwrap().compile_matcher().is_match(&file);
        let held = |cfg: &Config| cfg.project.frozen.iter().any(matches);
        let top = globs("project: {frozen: ['project/**']}", &dir.join(FILE_NAME));
        let mut block = globs("profiles: {package: {project: {frozen: ['project/**']}}}", &dir.join(FILE_NAME));
        let before = held(&block);
        block.apply_profile(Profile::Package).unwrap();
        assert_eq!((held(&top), before, held(&block)), (true, false, true), "{:?}", top.project.frozen);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same mistake twice costs those two settings, and a section whose entries are all commented out nothing.
    /// Pins the whole file ignored for either.
    #[test]
    fn a_mistake_costs_its_own_setting() {
        let dir = fresh(&format!("satex-config-twice-{}", std::process::id()));
        let read = |text: &str| {
            write(&dir, FILE_NAME, text);
            let ((cfg, _), said) = warned(|| Config::discover_layers(&dir));
            (cfg.at_letter, cfg.load.packages, said.len())
        };
        let packages = Config::default().load.packages;
        assert_eq!(read("load: {packages: yes, classes: yes}\nat_letter: true\n"), (true, packages, 2));
        assert_eq!(read("load:\n  # packages: false\nat_letter: true\n"), (true, packages, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A style answer goes into the list or is refused, and the file keeps its line endings.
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

    /// A `satex.yaml`, a `--set`, a clock or a year range a user typed is read or refused with a message.
    #[test]
    fn no_setting_is_too_broken() {
        const OWN: [&str; 36] = [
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
            "[",
            "]",
            "{",
            "}",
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
            "%",
        ];
        let dir = std::env::temp_dir().join(format!("satex-broken-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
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
        let _ = std::fs::remove_dir_all(&dir);
    }
}
