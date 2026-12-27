//! The command line: one module per group of commands.

pub mod ask;
pub mod board;
pub mod cache;
pub mod clones;
pub mod compile;
pub mod exit;
pub mod format;
mod graph;
#[cfg(not(target_os = "emscripten"))]
pub mod group;
#[cfg(not(target_os = "emscripten"))]
#[cfg(feature = "lsp")]
pub mod gui;
mod inspect;
pub mod install;
pub mod lint;
#[cfg(feature = "lsp")]
pub mod lsp;
#[cfg(feature = "lsp")]
pub mod missing;
#[cfg(feature = "lsp")]
pub mod new;
pub mod out;
pub mod query;
pub mod render;
#[cfg(not(target_os = "emscripten"))]
pub mod screen;
#[cfg(target_os = "linux")]
pub mod snap;
#[cfg(not(target_os = "emscripten"))]
pub mod stepper;
mod summary;
pub mod tlver;
mod tokens;
#[cfg(feature = "lsp")]
pub mod updates;
#[cfg(target_os = "linux")]
pub mod warm;
pub mod watch;

use std::io::Write;

use clap::Subcommand;

use crate::analysis::machine::Analysis;
pub use crate::cli::format::Format;
use crate::cli::render::Links;
use crate::queries::query::Record;

/// What a [`Command`] returns to the CLI driver: records, records with a note on what was left out, or nothing.
pub enum Output {
    Records(Vec<Record>),
    /// One block per record, for detail views whose fields are too wide for a row.
    Detail(Vec<Record>),
    /// `lint` findings, grouped by severity and apart from performance and precision notes.
    Lint(Vec<Record>),
    /// [`Output::Lint`] after `lint --fix`: what remains, what was done, and whether a file changed.
    Fixed {
        remaining: Vec<Record>,
        summary: String,
        changed: bool,
    },
    /// Records plus a line naming what was left out, and the flag that shows it.
    Partial(Vec<Record>, String),
    /// [`Output::Detail`] plus a footer line, as [`Output::Partial`] adds to [`Output::Records`]: `explain` when a name has more definitions than shown.
    DetailPartial(Vec<Record>, String),
    Done,
}

/// Everything a [`Command`] needs to run: the finished [`Analysis`], the
/// source text, and the output [`Format`].
pub struct Context<'a> {
    pub analysis: &'a Analysis,
    pub source: &'a str,
    pub format: Format,
    pub links: Links,
}

/// The answer to a build nobody clicked for in a folder that never was built.
pub const UNTRUSTED: &str =
    "not built yet: a build may run programs this folder's files name. Click Compile to build it";

/// One `satex` subcommand and its arguments, parsed by clap.
/// [`Command::run`] dispatches it against a [`Context`].
#[derive(Clone, Subcommand)]
pub enum Command {
    /// Run a query. `satex query --list` names them all.
    Query {
        /// The query to run. See `satex query --list`.
        #[arg(value_name = "NAME")]
        #[cfg_attr(not(target_os = "emscripten"), arg(add = clap_complete::ArgValueCandidates::new(|| {
            crate::queries::query::Query::listed().map(|(n, _)| clap_complete::CompletionCandidate::new(n)).collect::<Vec<_>>()
        })))]
        name: Option<String>,
        /// Filter expression, for example `tag=switch and package~^my`.
        #[arg(long, value_name = "EXPR")]
        filter: Option<String>,
        /// The text the `produces` query looks for, as a literal substring.
        #[arg(long, value_name = "TEXT")]
        text: Option<String>,
        /// The key path the `keys` query lists keys under, as `/tikz/pingu`.
        #[arg(long, value_name = "PATH")]
        prefix: Option<String>,
        /// The environment or command the `options` query asks about, with
        /// or without the leading backslash.
        #[arg(long = "for", value_name = "NAME")]
        for_: Option<String>,
        /// List the query names instead of running one.
        #[arg(long)]
        list: bool,
        /// What the `summary`, `scope`, `explain`, `controls` and `clones` queries ask about: control
        /// sequence, switch or option names, or the package folders `clones` compares.
        #[arg(value_name = "ARG")]
        args: Vec<String>,
        /// The place `scope` and `explain` ask at (`[FILE:]LINE:COL`, `preamble`, `document`, `after:PACKAGE`).
        #[arg(long, value_name = "WHERE")]
        at: Option<String>,
        /// Everything instead of the usual selection: `summary`, `scope`, `explain`, `controls`, `clones`.
        #[arg(long)]
        all: bool,
        /// How deep the `summary`'s load tree goes.
        #[arg(long, value_name = "N")]
        depth: Option<usize>,
        /// `clones`: compare with the installed TEXMF trees.
        #[arg(long)]
        installed: bool,
        /// `clones`: compare with this package folder, file or TEXMF tree (repeatable).
        #[arg(long, value_name = "PATH")]
        against: Vec<std::path::PathBuf>,
        /// `clones`: only what this package shares with others (repeatable).
        #[arg(long, value_name = "NAME")]
        package: Vec<String>,
        /// `clones`: tokens a copy must hold, instead of `package_clones.min_tokens`.
        #[arg(long, value_name = "N")]
        min_tokens: Option<usize>,
        /// `clones`: copies within one package too.
        #[arg(long)]
        within: bool,
        /// The TeX Live releases the `compat` query answers for: `2019..2026`, `2020..`, `2019,2022`.
        /// Replaces `texlive.min`, `max` and `years` of satex.yaml.
        #[arg(long, value_name = "RANGE")]
        texlive: Option<String>,
        /// Run every query a JSON request names, against one analysis, and
        /// print one answer per query in the same order. `-` reads stdin.
        /// See `doc/wiki/queries.md`.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["name", "filter", "text", "prefix", "for_", "list"])]
        request: Option<String>,
    },
    /// Context-sensitive lints for the input file. `--all` includes libraries.
    // One listing instead of the findings, or one way to fix: a flag another one overrides is refused.
    #[command(group(clap::ArgGroup::new("listing")), group(clap::ArgGroup::new("fixing")))]
    Lint {
        /// The document or package to lint, as `-f` names it: also a folder or an archive of a package.
        #[arg(value_name = "DOCUMENT")]
        document: Option<std::path::PathBuf>,
        /// Filter expression, for example `severity=warning and code~^unused`.
        #[arg(long, value_name = "EXPR", help_heading = "Selection")]
        filter: Option<String>,
        /// Include the packages and the kernel, not just the input file.
        #[arg(long, help_heading = "Selection")]
        all: bool,
        /// List the rules instead of running them.
        #[arg(long, help_heading = "Rules", group = "listing")]
        rules: bool,
        /// Explain one rule and how to fix what it reports.
        #[arg(long, value_name = "CODE", help_heading = "Rules", group = "listing")]
        explain: Option<String>,
        /// List chktex's warnings and the rule that covers each.
        #[arg(long, help_heading = "Rules", group = "listing")]
        chktex: bool,
        /// Print every finding, instead of a count for a rule that repeats.
        #[arg(long, help_heading = "Selection")]
        no_group: bool,
        /// List the rules the project breaks so often they may be its style
        /// (`lints.style-prompt` in satex.yaml), instead of the findings.
        #[arg(long, help_heading = "Rules", group = "listing")]
        style: bool,
        /// Apply the safe fixes to the project's files, lint again until
        /// nothing fixable is left, and report what remains.
        #[arg(long, help_heading = "Fixes", group = "fixing", conflicts_with = "listing")]
        fix: bool,
        /// Apply the fixes that need a review too, with `--fix` or `--diff`.
        #[arg(long, help_heading = "Fixes", requires = "fixing")]
        unsafe_fixes: bool,
        /// Print the fixes as a unified diff instead of writing them.
        #[arg(long, help_heading = "Fixes", group = "fixing", conflicts_with = "listing")]
        diff: bool,
        /// Lint, then wait for a change to a file the run read (the document, its inputs, bibliography, local packages, `satex.yaml`) and lint again, until Ctrl+C. Each round resumes from the last run, as the language server does. The exit code is the last round's. `--format text` on a terminal replaces the previous findings and lists what is new and what is gone. Any other format prints one complete document per round on standard output: JSON, SARIF and LSP as one line each, the others ended by a line holding only a form feed (U+000C).
        #[arg(short, long, help_heading = "Output",
            conflicts_with_all = ["fix", "diff", "rules", "explain", "chktex", "style"])]
        watch: bool,
        /// Also write the findings in another format to a file on each `--watch` round: `--output sarif=lint.sarif --output json=lint.json`. Repeatable. `--format` stays the format on standard output. A file is replaced atomically, and only when its content changed.
        #[arg(long, value_name = "FORMAT=FILE", value_parser = output_spec, help_heading = "Output",
            conflicts_with_all = ["fix", "diff", "rules", "explain", "chktex", "style"])]
        output: Vec<(Format, std::path::PathBuf)>,
        /// Check against these TeX Live releases (`texlive-compat`): `2019..2026`, `2020..`,
        /// `2019,2022`. Replaces `texlive.min`, `max` and `years` of satex.yaml.
        #[arg(long, value_name = "RANGE", help_heading = "Rules")]
        texlive: Option<String>,
        /// What makes the exit status 1: `error` (an error finding), `warning` (a warning too),
        /// `incomplete` (an error finding or an incomplete run), `never`. Default: `lints.fail-on`
        /// in satex.yaml, else `error`. A finding that a comment or a satex.yaml switched off does
        /// not count.
        #[arg(long, value_name = "LEVEL", value_parser = fail_on, help_heading = "Output",
            conflicts_with_all = ["rules", "explain", "chktex", "style"])]
        fail_on: Option<crate::project::config::FailOn>,
    },
    /// What the document and every file it loads contribute.
    Summary {
        /// Every file, and the names each one defines.
        #[arg(long)]
        all: bool,
        /// How deep the load tree goes.
        #[arg(long, value_name = "N")]
        depth: Option<usize>,
    },
    /// Control sequences visible at a position, for completion.
    Scope {
        /// Position as `[FILE:]LINE:COL`, the main file without FILE. Omit it
        /// for the end of the document.
        #[arg(long, value_name = "[FILE:]LINE[:COL]")]
        at: Option<String>,
        /// Filter expression, for example `tag=switch and package~^my`.
        #[arg(long, value_name = "EXPR")]
        filter: Option<String>,
        /// Include package and kernel internals, and every register and character meaning. They are hidden by default, so completion offers the hundred names worth offering, not the kernel's bookkeeping.
        #[arg(long)]
        all: bool,
    },
    /// What a control sequence means and where it comes from.
    Explain {
        /// Control sequence names to explain, with or without the leading
        /// backslash.
        #[arg(value_name = "NAME", required = true)]
        names: Vec<String>,
        /// List every recorded definition instead of the preamble and
        /// document ones.
        #[arg(long)]
        all: bool,
        /// Ask at one place instead: `preamble`, `document`, `LINE`,
        /// `FILE:LINE` or `after:PACKAGE`.
        #[arg(long, value_name = "WHERE")]
        at: Option<String>,
    },
    /// Slice the document around a control sequence, environment or position:
    /// a compilable reconstruction of the main file by default.
    #[command(override_usage = "satex slice [OPTIONS] <NAME...|--at <[FILE:]LINE[:COL]>|--where <EXPR>>")]
    Slice {
        /// Control sequences, environment names or label keys to slice on.
        #[arg(value_name = "NAME")]
        names: Vec<String>,
        /// Slice on whatever is at this position instead. The main file
        /// unless a file the run read is named.
        #[arg(long, value_name = "[FILE:]LINE[:COL]")]
        at: Option<String>,
        /// Slice on every occurrence or definition a query accepts instead
        /// of a name or a position, e.g. `kind=begin-environment and
        /// key=figure` to slice to every figure.
        #[arg(long = "where", value_name = "EXPR")]
        where_: Option<String>,
        /// Follow dependencies forwards: what the criterion affects.
        #[arg(long)]
        forward: bool,
        /// Print the matching records instead of the reconstructed document.
        /// Implied by `--format json/csv/markdown`.
        #[arg(long)]
        list: bool,
        /// Write a new project into DIR: the sliced main file. With
        /// `slice.standalone: false` also every local package, class,
        /// graphics or bibliography file it needs, with paths preserved.
        #[arg(long, value_name = "DIR")]
        out: Option<std::path::PathBuf>,
    },
    /// Everything a switch, option or conditional governs. Without a name, the switches and options in effect. Several names answer in one table, with a `for` column per row.
    #[command(alias = "options")]
    Controls {
        /// A switch (`\ifdraft`), a package option, or any conditional.
        /// Repeatable.
        #[arg(value_name = "NAME")]
        names: Vec<String>,
        /// Include what stands in the kernel and the packages: their switches and options, or their code NAME governs.
        #[arg(long)]
        all: bool,
    },
    /// The program dependence graph (data dependencies plus control
    /// dependencies) as DOT or JSON.
    #[command(alias = "deps")]
    Dependencies {
        /// Names of nodes or files to slice the graph to.
        #[arg(value_name = "NAME")]
        names: Vec<String>,
        /// Slice the graph to the nodes of these lines.
        #[arg(long, value_name = "[FILE:]LINE[:COL]")]
        at: Option<String>,
        /// Sum nothing into packages.
        #[arg(long)]
        all: bool,
    },
    /// The execution trace, step by step.
    Trace {
        /// Filter expression, for example `step=expand and name~^\\my`.
        #[arg(long, value_name = "EXPR")]
        filter: Option<String>,
        /// Only these lines of the main file (or of `FILE:`), with everything
        /// their calls do.
        #[arg(long, value_name = "[FILE:]FROM:TO")]
        lines: Option<String>,
        /// Only these steps, numbered as in the whole trace.
        #[arg(long, value_name = "FROM:TO")]
        steps: Option<String>,
        /// Start at this position. The main file without FILE.
        #[arg(long, value_name = "[FILE:]LINE[:COL]")]
        from: Option<String>,
        /// End at this position. The main file without FILE.
        #[arg(long, value_name = "[FILE:]LINE[:COL]")]
        to: Option<String>,
        /// Step through the trace one event at a time, showing each macro's
        /// definition, arguments and the tokens it inserts. Enter steps,
        /// `e` steps into a call, `o` steps over it, `l` goes to the next line of the main file, `s N` to line N, `c` runs on, `q` quits.
        #[arg(short, long)]
        interactive: bool,
        /// Also trace what happens in packages, classes and the kernel. By
        /// default only the files of the document itself are shown.
        #[arg(long)]
        include_internal: bool,
        /// Dev mode: give each step the abstract state it ran in (paths and
        /// why they stay apart, stacks, mode, bindings). Best with
        /// `--format json` or `csv`. Same as `--set trace_state=true`.
        #[arg(long)]
        state: bool,
    },
    /// The interpreted LaTeX2e kernel and the package caches. Without a
    /// further command, prints their status.
    Cache {
        #[command(subcommand)]
        action: Option<CacheAction>,
    },
    /// Build with the document's build system (arara directives, a Tectonic.toml, latexmk or the engine) and explain each log error and warning by what the analysis found there. A latexmkrc, arara directives and xindy styles are programs: they run only with --trust, else satex builds without them.
    Compile {
        /// The document to build, as `-f` names it.
        #[arg(value_name = "DOCUMENT")]
        document: Option<std::path::PathBuf>,
        /// The build system instead of `compile.system`: latexmk, arara,
        /// tectonic, make, l3build, engine or satex.
        #[arg(long, conflicts_with = "incremental")]
        system: Option<String>,
        /// Run what this folder's build files say (latexmkrc, arara directives, xindy styles), now and in later builds, and let its settings raise a limit.
        #[arg(long)]
        trust: bool,
        /// Build incrementally: `--system satex` (a preamble format, reruns
        /// only while the build files move).
        #[arg(short, long)]
        incremental: bool,
        /// Open the PDF in `compile.viewer` (the system's opener when that is
        /// `auto` or `none`) after the build.
        #[arg(long)]
        view: bool,
        /// Build again whenever a file the build reads changes its contents,
        /// until Ctrl+C, and say which findings came and went.
        #[arg(short, long)]
        watch: bool,
        /// The full-screen view of the build (alternate screen): passes, log, diagnostics, files.
        /// The default on a capable terminal. With it a one-shot build stays up until q. ? lists the keys.
        #[arg(long, conflicts_with = "no_tui")]
        tui: bool,
        /// Labeled lines instead of the full screen.
        #[arg(long)]
        no_tui: bool,
    },
    /// Install the packages the document loads that this machine does not
    /// have. Asks first, never elevates, and is never run by `lint --fix`.
    Install {
        /// Install these packages instead of the ones the document needs.
        #[arg(value_name = "PACKAGE", value_parser = package_name)]
        packages: Vec<String>,
        /// Install without asking.
        #[arg(long)]
        yes: bool,
        /// Print the commands and run nothing.
        #[arg(long)]
        dry_run: bool,
        /// Install into your own TEXMF tree, which needs no elevation
        /// (TeX Live manual, `--usermode`).
        #[arg(long)]
        usermode: bool,
    },
    /// Whether each package the document loads is its newest release (`updates.index`), and
    /// with `updates.changes` what the newest defines differently, from running both.
    Updates,
    /// The TeX Live version database: which releases ship a file, a date, a command.
    Tlver {
        #[command(subcommand)]
        action: tlver::Action,
    },
    /// Code that stands in more than one package: whole files, blocks and definitions copied, also
    /// with names, values or comments changed, and how much each two packages share. Reads files
    /// as TeX's mouth does and runs none. `satex query clones --installed` compares the installed
    /// packages, `satex query clones DIR --installed` asks what DIR copies from them.
    Clones {
        /// Package folders, files or TEXMF trees. Compared with each other, or with `--against`
        /// and `--installed` only with those.
        #[arg(value_name = "PATH")]
        paths: Vec<std::path::PathBuf>,
        /// Compare with the installed TEXMF trees kpathsea names.
        #[arg(long)]
        installed: bool,
        /// Compare with this package folder, file or TEXMF tree (repeatable).
        #[arg(long, value_name = "PATH")]
        against: Vec<std::path::PathBuf>,
        /// Only what this package shares with others (repeatable).
        #[arg(long, value_name = "NAME")]
        package: Vec<String>,
        /// Tokens a copy must hold, instead of `package_clones.min_tokens`.
        #[arg(long, value_name = "N")]
        min_tokens: Option<usize>,
        /// Copies within one package too.
        #[arg(long)]
        within: bool,
        /// Every row, instead of the largest `package_clones.rows` of each part.
        #[arg(long)]
        all: bool,
    },
    /// The token stream the mouth produces.
    Tokens,
    /// Print the shell completion script: bash, zsh, fish, elvish or
    /// powershell. Values complete from the running binary. `install
    /// [bash|zsh|fish]` registers it in that shell's startup file. Without a
    /// shell, it does so in every shell installed or in use.
    Completions {
        #[arg(value_name = "SHELL", value_parser = clap::builder::PossibleValuesParser::new(
            ["bash", "zsh", "fish", "elvish", "powershell", "install"].map(clap::builder::PossibleValue::new)
                .into_iter().chain([clap::builder::PossibleValue::new("json").hide(true)])))]
        shell: String,
        /// The shell `install` sets up. Without it, every shell installed
        /// or in use.
        #[arg(value_name = "TARGET", value_parser = ["bash", "zsh", "fish", "elvish", "powershell"])]
        target: Option<String>,
    },
    /// A Language Server Protocol server: a thin facade over the queries and
    /// lints above, driven by `initialize`/`didOpen`/`didChange` instead of
    /// one-shot arguments. Stdio by default, `--port` switches to TCP.
    Lsp {
        /// Listen on this TCP port instead of stdio.
        #[arg(long, value_name = "N")]
        port: Option<u16>,
        /// Interface to bind when `--port` is given.
        #[arg(long, value_name = "HOST")]
        host: Option<String>,
        /// Stdio, the default: accepted because language clients pass it.
        #[arg(long, hide = true)]
        stdio: bool,
        /// One message per line in, per message its status lines and then
        /// the replies as one JSON array out: what `satex gui` speaks.
        #[arg(long, hide = true)]
        lines: bool,
    },
    /// The browser playground on this machine: opens it on the project in
    /// DIR, with the TeX packages installed here, the native language
    /// server and the local TeX for the PDF. Edits are saved to the files.
    Gui {
        /// The project directory, or its root document. Default: the
        /// current directory.
        #[arg(value_name = "DIR")]
        dir: Option<std::path::PathBuf>,
        /// The port on 127.0.0.1, or the next free one above it. 0 lets the
        /// system pick.
        #[arg(long, value_name = "N", default_value_t = 8800)]
        port: u16,
        /// A built site (`cargo playground`, `doc/site/build.py`) to serve the
        /// pages from. Default: `share/satex/site` beside the binary, else the pages a release has built in.
        #[arg(long, value_name = "DIR")]
        site: Option<std::path::PathBuf>,
        /// Print the address only, do not open a browser.
        #[arg(long)]
        no_open: bool,
        /// Serve the page's sources from `doc/site`: run from the checkout.
        #[arg(long, hide = true)]
        dev: bool,
    },
    /// A new project in DIR: a provider template (`--list` names them) or another project's
    /// files (`--from`). The template's class comes from the TeX installation, or from its
    /// provider over HTTPS into the cache (`templates:` in satex.yaml). Then a run reads the new
    /// main file and reports the class or style and its version. Nothing in an archive runs.
    New {
        /// The folder of the new project.
        #[arg(value_name = "DIR")]
        dir: Option<std::path::PathBuf>,
        /// The provider template, as `acm-sigconf` or `ieee-conference`.
        #[arg(long, short = 't', value_name = "ID")]
        #[cfg_attr(all(feature = "lsp", not(target_os = "emscripten")), arg(add = clap_complete::ArgValueCandidates::new(|| {
            crate::lsp::templates::catalog().iter().map(|t| clap_complete::CompletionCandidate::new(&t.id)).collect::<Vec<_>>()
        })))]
        template: Option<String>,
        /// Another project: a GitHub repository URL (a `/tree/BRANCH/FOLDER` too), the HTTPS URL
        /// of a zip, a local zip or a folder.
        #[arg(long, value_name = "URL|PATH")]
        from: Option<String>,
        /// The class options (or the style's) instead of the template's, as `-o sigconf,review`.
        #[arg(long = "option", short = 'o', value_name = "OPTION", value_delimiter = ',')]
        options: Vec<String>,
        /// List the templates instead.
        #[arg(long)]
        list: bool,
        /// Write over files that exist.
        #[arg(long)]
        force: bool,
        /// Only write the files, without the run that reads them.
        #[arg(long)]
        no_check: bool,
    },
}

/// `satex cache`'s further commands.
#[derive(Clone, Subcommand)]
pub enum CacheAction {
    /// Interpret the kernel, replacing its cache, and the given packages,
    /// or `cache.index`'s configured ones when none are given. Builds only
    /// what is missing or stale. `--refresh` rebuilds everything.
    Build {
        /// Packages to prepare instead of the configured ones: names, or the folder or archive of one no installation has (`./pkg`, `pkg.tar.gz`).
        #[arg(value_name = "PACKAGE")]
        packages: Vec<String>,
        /// Rebuild every package cache too, not just what is missing or stale.
        #[arg(long)]
        refresh: bool,
        /// Prepare for this engine instead of the configured ones (repeatable).
        #[arg(long = "engine", value_name = "ENGINE")]
        engines: Vec<String>,
        /// Interpret this preamble on top of the kernel and cache the
        /// result, the way `mylatexformat` dumps a format from one, instead
        /// of building any packages.
        #[arg(long, value_name = "PATH")]
        preamble: Option<std::path::PathBuf>,
        /// Be the background builder (`cache.background`): the kernels and
        /// the installed packages, one at a time, holding no build lock.
        #[arg(long, conflicts_with_all = ["packages", "refresh", "preamble"])]
        background: bool,
    },
    /// Write the valid caches of the cache directory into one archive.
    Export {
        /// The archive to write.
        #[arg(value_name = "ARCHIVE")]
        archive: std::path::PathBuf,
        /// Only the caches holding this package or class (repeatable).
        #[arg(long, value_name = "NAME")]
        only: Vec<String>,
        /// Not the caches holding this package or class (repeatable).
        #[arg(long, value_name = "NAME")]
        without: Vec<String>,
    },
    /// Unpack archives into the cache directory, in order. A cache one holds
    /// that this build cannot use is skipped with a line saying why. A
    /// directory names its `satex-cache.bin`.
    Import {
        /// An archive, or a bundle directory holding one.
        #[arg(value_name = "ARCHIVE", required = true)]
        archives: Vec<std::path::PathBuf>,
    },
    /// Download the kernels this satex's release ships for the installed TeX Live, check their
    /// SHA-256 and import them. Only where this command is run, never on its own.
    Fetch {
        /// The installation the kernels were built on.
        #[arg(long, value_enum, default_value = "full")]
        scheme: cache::Scheme,
        /// An archive's URL or path instead of the release's.
        #[arg(long)]
        url: Option<String>,
        /// The archive's SHA-256. A local file may have it beside it in `.sha256`.
        #[arg(long, requires = "url")]
        sha256: Option<String>,
    },
    /// Delete every cache: the interpreted kernel and the package caches.
    Clear,
    /// Apply the size and staleness pruning now: caches no build can use, then the
    /// least recently used past the size.
    Prune {
        /// Trim to this size instead of `limits.cache_size`, as `500MiB`.
        #[arg(long, value_name = "SIZE")]
        size: Option<bytesize::ByteSize>,
    },
    /// Read every cache of this build as a run would and remove those that do not
    /// decode (a cut download, a full disk). A run rebuilds what is missing.
    Verify,
    /// Stop the background builder after its current package, and keep it
    /// from starting again until `satex cache build --background`.
    Stop,
    /// The kernel and package caches: what is there and what is in use (as `satex cache`).
    Status,
    /// The TeX Live version database `satex query compat` and `satex query tlver` read: `extract`,
    /// `build`, `pack`, `fetch` and `report` keep it.
    Tlver {
        #[command(subcommand)]
        action: tlver::Action,
    },
    /// What the cache files of the named packages hold: one line per
    /// variant (what keys it), its segments, and the bytes they take.
    /// Then the documents an analysis is stored of, with size and age.
    Show {
        /// Packages or classes (`scrbook.cls`) to show, or `document`. Without one, every cache is listed.
        packages: Vec<String>,
    },
}

/// The formats `lint` and `compile` print their findings in.
const FINDINGS: [Format; 9] = [
    Format::Text,
    Format::Compact,
    Format::Json,
    Format::Csv,
    Format::Markdown,
    Format::Github,
    Format::Sarif,
    Format::Lsp,
    Format::Texlog,
];
const FINDINGS_HINT: &str = "text, compact, json, csv, markdown, github, sarif, lsp or texlog";

/// The shells whose completion `install` sets up.
pub const AUTO_SHELLS: [&str; 3] = ["bash", "zsh", "fish"];

/// `--fail-on LEVEL`.
fn fail_on(name: &str) -> Result<crate::project::config::FailOn, String> {
    use crate::project::config::FailOn;
    let all = FailOn::ALL.iter().map(|f| f.as_str()).collect::<Vec<_>>().join(", ");
    FailOn::parse(name).ok_or_else(|| format!("unknown level `{name}`, expected one of {all}"))
}

/// `--output FORMAT=FILE`: a format `lint` prints, and where.
fn output_spec(spec: &str) -> Result<(Format, std::path::PathBuf), String> {
    use clap::ValueEnum;
    let (name, file) = spec.split_once('=').ok_or("expected FORMAT=FILE, for example sarif=lint.sarif")?;
    let format = Format::from_str(name, true).map_err(|_| format!("unknown format `{name}`"))?;
    if !FINDINGS.contains(&format) {
        return Err(format!("`{name}` does not apply to findings. Try {FINDINGS_HINT}"));
    }
    match file {
        "" => Err("expected a file after `=`".into()),
        file => Ok((format, file.into())),
    }
}

impl Command {
    /// Why this build cannot run the command: it was built without the language server.
    #[cfg(not(feature = "lsp"))]
    pub fn lacking(&self) -> Option<String> {
        let name = match self {
            Command::Lsp { .. } => "lsp",
            Command::Gui { .. } => "gui",
            Command::New { .. } => "new",
            Command::Updates => "updates",
            _ => return None,
        };
        Some(format!("`satex {name}` is not in this build, which leaves out the language server (feature `lsp`)"))
    }

    /// What a hidden command, kept one release for `satex query NAME`, says to type instead.
    pub fn alias_note(&self) -> Option<String> {
        let old = match self {
            Command::Summary { .. } => "summary",
            Command::Scope { .. } => "scope",
            Command::Explain { .. } => "explain",
            Command::Controls { .. } => "controls",
            Command::Tokens => "tokens",
            Command::Updates => "updates",
            Command::Clones { .. } => "clones",
            Command::Tlver { action: tlver::Action::Query { readers: false, loads: false, .. } } => {
                return Some("satex tlver query is now `satex query tlver`".into());
            }
            Command::Tlver { .. } => return Some("satex tlver is now `satex cache tlver`".into()),
            Command::Dependencies { .. } => {
                return Some("satex dependencies is now `satex query dependency-graph --format dot`".into());
            }
            _ => return None,
        };
        Some(format!("satex {old} is now `satex query {old}`"))
    }

    /// `satex query NAME` for a folded name, as the command that runs it.
    pub fn folded(self, format: Format) -> Command {
        let Command::Query {
            name: Some(name),
            args,
            at,
            all,
            depth,
            filter,
            installed,
            against,
            package,
            min_tokens,
            within,
            ..
        } = &self
        else {
            return self;
        };
        let (names, all) = (args.clone(), *all);
        match name.as_str() {
            "summary" => Command::Summary { all, depth: *depth },
            "scope" => Command::Scope { at: at.clone(), filter: filter.clone(), all },
            "explain" => Command::Explain { names, all, at: at.clone() },
            "controls" => Command::Controls { names, all },
            "tokens" => Command::Tokens,
            "dependency-graph" if format == Format::Dot => Command::Dependencies { names, at: at.clone(), all },
            "updates" => Command::Updates,
            "clones" => Command::Clones {
                paths: names.into_iter().map(Into::into).collect(),
                installed: *installed,
                against: against.clone(),
                package: package.clone(),
                min_tokens: *min_tokens,
                within: *within,
                all,
            },
            _ => self,
        }
    }

    pub fn needs_source(&self) -> bool {
        !matches!(
            self,
            Command::Query { list: true, .. }
                | Command::Query { request: Some(_), .. }
                | Command::Lint { rules: true, .. }
                | Command::Lint { explain: Some(_), .. }
                | Command::Lint { chktex: true, .. }
                | Command::Lsp { .. }
                | Command::Gui { .. }
                | Command::Clones { .. }
                | Command::Tlver { .. }
                | Command::Completions { .. }
                | Command::New { list: true, .. }
        ) && !matches!(self, Command::Cache { .. })
            && !self.asks_tlver()
    }

    /// `satex query tlver`: answered from the version database, no document read.
    pub fn asks_tlver(&self) -> bool {
        matches!(self, Command::Query { name: Some(n), .. } if n == "tlver")
    }

    /// A plain `lint` of the document: its early findings ([`crate::linter::early`]) print first.
    pub fn lints_early(&self) -> bool {
        matches!(
            self,
            Command::Lint {
                filter: None,
                all: false,
                rules: false,
                explain: None,
                chktex: false,
                style: false,
                fix: false,
                diff: false,
                ..
            }
        )
    }

    pub fn needs_analysis(&self) -> bool {
        self.needs_source() && !matches!(self, Command::Tokens)
    }

    pub fn wants_trace(&self) -> bool {
        matches!(self, Command::Trace { .. })
    }

    /// Whether the command reads one document, says what it found and ends: its limits end the whole process, too
    /// ([`crate::analysis::budget::hold`]). Not where it waits for a person, a request or a TeX run.
    pub fn ends_at_limits(&self) -> bool {
        match self {
            Command::Lint { watch, .. } => !watch,
            Command::Query { request, .. } => request.is_none(),
            Command::Slice { .. }
            | Command::Compile { .. }
            | Command::Install { .. }
            | Command::New { .. }
            | Command::Trace { .. } => false,
            _ => self.needs_source(),
        }
    }

    /// Whether the command idles between requests (editor server, playground), so it hands freed memory back.
    pub fn idles(&self) -> bool {
        matches!(self, Command::Lsp { .. } | Command::Gui { .. })
    }

    /// Whether to keep each argument a call read, as [`query::reads_arguments`] says (`record_arguments` in
    /// `satex.yaml`, off by default: keeping every argument costs memory on large documents).
    pub fn wants_arguments(&self) -> bool {
        matches!(self, Command::Query { name: Some(n), request: None, .. } if query::reads_arguments(n))
            || matches!(self, Command::Trace { interactive: true, .. })
    }

    /// Whether the command reads the terminal itself (`install`'s confirmation, the interactive trace, stdin requests, the playground), so the setup question must not take that input.
    pub fn reads_terminal(&self) -> bool {
        matches!(
            self,
            Command::Install { .. }
                | Command::Query { .. }
                | Command::Trace { interactive: true, .. }
                | Command::Gui { .. }
        )
    }

    /// Whether the command runs nothing the project names and writes no file but the document's own fixes. A command
    /// not known to is one that may.
    pub fn reads_only(&self) -> bool {
        match self {
            Command::Lint { output, .. } => output.is_empty(),
            Command::Slice { out, .. } => out.is_none(),
            Command::Query { .. }
            | Command::Summary { .. }
            | Command::Scope { .. }
            | Command::Explain { .. }
            | Command::Controls { .. }
            | Command::Dependencies { .. }
            | Command::Trace { .. }
            | Command::Clones { .. }
            | Command::Tokens => true,
            _ => false,
        }
    }

    /// `lint --fix` or `--diff`: the output is a diff or the findings left
    /// after fixing, which say themselves what the analysis could not follow.
    pub fn fixes(&self) -> bool {
        matches!(self, Command::Lint { fix: true, .. } | Command::Lint { diff: true, .. })
    }

    /// Whether standard output is one document in a language of its own (DOT, LaTeX), which a note
    /// after it would break: notes go to stderr.
    pub fn writes_document(&self) -> bool {
        matches!(self, Command::Dependencies { .. } | Command::Slice { list: false, out: None, .. })
            || matches!(self, Command::Query { name: Some(n), .. } if n == "feature-model")
    }

    /// Whether the command's own output already lists the gaps. `query gaps` prints the records the footer would summarize, so the footer would repeat them and point at the command already running.
    pub fn reports_gaps(&self) -> bool {
        matches!(self, Command::Query { name: Some(n), request: None, .. } if n == "gaps")
    }

    /// Whether `format` is printable by this command, matching the precedence of its own `run` (`--rules` before `--explain` before the findings). When not, a hint names what to try instead. `github` and `sarif` are for diagnostics (`lint`), `dot` for the dependency graph, everything else prints rows as text, json, csv or markdown.
    pub fn check_format(&self, format: Format) -> Result<(), String> {
        let generic = matches!(format, Format::Text | Format::Json | Format::Csv | Format::Markdown);
        let (ok, hint): (bool, &str) = match self {
            Command::Lint { rules: true, .. }
            | Command::Lint { chktex: true, .. }
            | Command::Lint { style: true, .. } => (generic, "text, json, csv or markdown"),
            Command::Lint { explain: Some(_), .. } => (matches!(format, Format::Text | Format::Json), "text or json"),
            Command::Lint { .. } | Command::Compile { .. } => (FINDINGS.contains(&format), FINDINGS_HINT),
            Command::Summary { .. } | Command::Cache { .. } | Command::Install { .. } => {
                (matches!(format, Format::Text | Format::Json), "text or json")
            }
            // a script, a protocol, a server: no records to format
            Command::Completions { .. } | Command::Lsp { .. } | Command::Gui { .. } | Command::Tlver { .. } => {
                (format == Format::Text, "text")
            }
            Command::Dependencies { .. } => {
                (matches!(format, Format::Text | Format::Json | Format::Dot), "text, json or dot")
            }
            Command::Query { name: Some(n), .. } if n == "feature-model" => {
                (generic || matches!(format, Format::Uvl | Format::Dot), "text, json, csv, markdown, uvl or dot")
            }
            Command::Trace { .. } => (generic || format == Format::Compact, "text, json, csv, markdown or compact"),
            _ => (generic, "text, json, csv or markdown"),
        };
        // `--help` lists every format: said which command takes one of a single command
        let elsewhere = match format {
            Format::Dot => " (dot is what `satex query dependency-graph` and `satex query feature-model` write)",
            Format::Uvl => " (uvl is what `satex query feature-model` writes)",
            _ => "",
        };
        if ok {
            Ok(())
        } else {
            Err(format!("`--format {}` does not apply here{elsewhere}. Try {hint}", format.as_str()))
        }
    }

    /// The name an empty answer of this command is reported under (`query` names its own).
    pub fn empty_name(&self) -> Option<&'static str> {
        match self {
            Command::Trace { .. } => Some("trace"),
            Command::Updates => Some("updates"),
            Command::Scope { .. } => Some("scope"),
            Command::Tokens => Some("tokens"),
            Command::Dependencies { .. } => Some("dependencies"),
            _ => None,
        }
    }

    /// `--texlive` of `lint` or `query`.
    pub fn texlive(&self) -> Option<&str> {
        match self {
            Command::Lint { texlive, .. } | Command::Query { texlive, .. } => texlive.as_deref(),
            _ => None,
        }
    }

    pub fn opaque_conditionals(&self) -> Vec<String> {
        match self {
            // Without a name the document's own switches are analyzed as
            // undecidable, so the summary can say what each one governs.
            Command::Controls { names, .. } if names.is_empty() => {
                vec![crate::project::config::EVERY_SWITCH.to_string()]
            }
            Command::Controls { names, .. } => {
                names.iter().map(|n| crate::engine::tex::bare_name(n).to_string()).collect()
            }
            _ => Vec::new(),
        }
    }

    pub fn run(&self, context: &Context, out: &mut impl Write) -> Result<Output, String> {
        match self {
            Command::Query { name, filter, text, prefix, for_, args, all, at, list, .. } => query::run(
                context,
                name.as_deref(),
                filter.as_deref(),
                text.as_deref(),
                prefix.as_deref(),
                for_.as_deref(),
                args,
                *all,
                at.as_deref(),
                *list,
                out,
            ),
            Command::Trace { filter, interactive, from, to, lines, include_internal, .. } => {
                let file = trace_file(&[from.as_deref(), to.as_deref(), lines.as_deref()])?;
                if context.format == crate::cli::format::Format::Compact {
                    return query::trace_compact(context, filter.as_deref(), *include_internal, file.as_deref(), out);
                }
                query::trace(context, filter.as_deref(), *interactive, *include_internal, file.as_deref(), out)
            }
            Command::Lint { filter, all, rules, explain, chktex, style, fix, unsafe_fixes, diff, .. } => {
                let fixing = lint::Fixing { fix: *fix, unsafe_fixes: *unsafe_fixes, diff: *diff };
                let selection = lint::Selection {
                    filter: filter.as_deref(),
                    all: *all,
                    rules: *rules,
                    explain: explain.as_deref(),
                    chktex: *chktex,
                    style: *style,
                };
                lint::run(context, selection, fixing, out)
            }
            Command::Summary { all, depth } => summary::run(context, *all, *depth, out),
            Command::Scope { at, filter, all } => inspect::scope(context, at.as_deref(), filter.as_deref(), *all),
            Command::Explain { names, all, at } => inspect::explain(context, names, *all, at.as_deref()),
            Command::Slice { names, at, where_, forward, list, out: out_dir } => {
                let query = inspect::SliceQuery {
                    at: at.as_deref(),
                    where_: where_.as_deref(),
                    forward: *forward,
                    list: *list,
                };
                inspect::slice(context, names, query, out_dir.as_deref(), out)
            }
            Command::Controls { names, all } => inspect::controls(context, names, *all),
            Command::Dependencies { names, at, all } => {
                let asked = crate::queries::graph_view::Asked { names, at: at.as_deref(), all: *all };
                graph::run(context, &asked, out)
            }
            // `main.rs` special-cases every `Cache { .. }` and
            // `Lsp` before a `Context` exists, the same way it does
            // `Query { request: Some(_) }`.
            Command::Cache { .. } => Ok(Output::Done),
            Command::Lsp { .. } | Command::Gui { .. } | Command::Completions { .. } => Ok(Output::Done),
            // `main.rs` writes the project and lists the templates: the run read the new main file
            #[cfg(feature = "lsp")]
            Command::New { list: true, .. } => Ok(Output::Records(new::list())),
            #[cfg(feature = "lsp")]
            Command::New { .. } => new::report(context),
            #[cfg(not(feature = "lsp"))]
            Command::New { .. } => Err(self.lacking().unwrap_or_default()),
            Command::Compile { system, incremental, view, .. } => {
                compile::run(context, if *incremental { Some("satex") } else { system.as_deref() }, *view)
            }
            Command::Install { packages, yes, dry_run, usermode } => {
                let options = install::Options { yes: *yes, dry_run: *dry_run, usermode: *usermode };
                install::run(context, packages, options, out)
            }
            Command::Tokens => tokens::run(context),
            // `main.rs` runs them with the config
            Command::Updates | Command::Clones { .. } | Command::Tlver { .. } => Ok(Output::Done),
        }
    }
}

/// Whether the subcommand `sub` only repeats `satex query NAME`: named like a query, with no option `query`
/// lacks (`trace` has its own).
pub fn repeats_query(query: &clap::Command, sub: &clap::Command) -> bool {
    crate::queries::query::Query::parse(sub.get_name()).is_some()
        && sub
            .get_arguments()
            .filter_map(clap::Arg::get_long)
            .all(|l| query.get_arguments().any(|a| a.get_long() == Some(l)))
}

/// `root` as help, completion and suggestions know it: each command that [`repeats_query`] is gone, under a
/// name nothing typed comes near. Hidden alone would not do: clap completes and suggests hidden commands where
/// no other fits. Old scripts are parsed by the whole tree.
pub fn without_repeats(mut root: clap::Command) -> clap::Command {
    let Some(query) = root.find_subcommand("query").cloned() else { return root };
    let repeats: Vec<String> =
        root.get_subcommands().filter(|c| repeats_query(&query, c)).map(|c| c.get_name().to_string()).collect();
    for (i, name) in repeats.into_iter().enumerate() {
        // clap keeps a name for the life of the program: a handful, once per process
        let gone: &'static str = String::leak("\u{1}".repeat(i + 1));
        root = root.mut_subcommand(name, |c| c.name(gone).alias(clap::builder::Resettable::Reset).hide(true));
    }
    root
}

/// A package name, not a document: `satex install doc.tex` would install nothing and read every
/// root of the folder to find one.
fn package_name(name: &str) -> Result<String, String> {
    let file = name.ends_with(".tex") || name.contains('/') || std::path::Path::new(name).is_file();
    if file {
        Err(format!("`{name}` is a file, not a package: give the document with `-f {name}`"))
    } else {
        Ok(name.to_string())
    }
}

pub use crate::queries::query::{line_in, parse_position, split_file};
pub use crate::queries::request::{inject_text, known_fields, parse_filter, parse_place};

/// `value` as every command prints JSON: indented, with the line end after it.
pub fn json_text(value: &impl serde::Serialize) -> Result<String, String> {
    serde_json::to_string_pretty(value).map(|text| text + "\n").map_err(|e| e.to_string())
}

/// The one file `--from`, `--to` and `--lines` agree on, if they name any.
pub fn trace_file(specs: &[Option<&str>]) -> Result<Option<String>, String> {
    let mut found: Option<String> = None;
    for spec in specs.iter().flatten() {
        if let (Some(file), _) = split_file(spec) {
            match &found {
                Some(other) if other != file => {
                    return Err(format!("trace ranges name two files: {other} and {file}"));
                }
                _ => found = Some(file.to_string()),
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod position_tests {
    /// `slice --at 40` names line 40 from its first column; it said "expected LINE:COL".
    /// Lines count from 1: `scope --at 0` listed the end of the document as if no place was given.
    #[test]
    fn a_bare_line_is_its_first_column() {
        assert_eq!(super::parse_position("40", 1), Ok((40, 1)));
        assert_eq!(super::parse_position("40:7", 1), Ok((40, 7)));
        for bad in ["x", "4:x", "0", "0:3"] {
            assert!(super::parse_position(bad, 1).is_err(), "{bad}");
        }
    }

    /// Pins three readers of the file part (one took `FILE:LINE` only with a range, two cut a Windows path at its
    /// drive's colon) and three answers to a line past the end (everything, an empty slice, "nothing at").
    #[test]
    fn a_place_reads_one_way() {
        use crate::queries::query::At;
        let at = |file: Option<&str>, line, col| At { file: file.map(str::to_string), line, col, end: None };
        assert_eq!(super::parse_place("part.tex:3"), Ok(at(Some("part.tex"), 3, 1)));
        assert_eq!(super::parse_place("C:\\tex\\part.tex:3:7"), Ok(at(Some("C:\\tex\\part.tex"), 3, 7)));
        assert_eq!(At::parse("x:7", u32::MAX), Ok(at(Some("x"), 7, u32::MAX)), "a file of one letter is no drive");
        assert_eq!(super::split_file("C:\\tex\\part.tex"), (None, "C:\\tex\\part.tex"));
        assert_eq!(super::split_file("40:"), (None, "40:"));
        assert!(super::parse_place("part.tex:x:7").is_err() && super::parse_place("part.tex").is_err());
        // the line after the last line end is where text is added
        assert!(super::line_in("a\nb\n", 3, None).is_ok() && super::inject_text("a\nb\n", 3, 0, "c").is_ok());
        assert_eq!(super::line_in("a\nb\n", 4, None), Err("the file has no line 4".into()));
        assert_eq!(super::inject_text("a\nb", 3, 0, "c").map(|_| ()), super::line_in("a\nb", 3, None));
        assert_eq!(super::line_in("a", 2, Some("part.tex")), Err("part.tex has no line 2".into()));
    }
}
