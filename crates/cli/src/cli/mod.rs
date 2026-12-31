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
pub mod package_list;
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

pub enum Output {
    Records(Vec<Record>),
    Detail(Vec<Record>),
    Lint(Vec<Record>),
    Fixed { remaining: Vec<Record>, summary: String, changed: bool },
    Partial(Vec<Record>, String),
    DetailPartial(Vec<Record>, String),
    Done,
}

impl Output {
    /// The rows that the names and the filter of `satex query tokens`, `updates` or `scope` ask for.
    pub fn about(self, command: &Command) -> Result<Output, String> {
        let (query, names, filter) = match command {
            Command::Tokens { names, filter } => ("tokens", names, filter.as_deref()),
            Command::Updates { names, filter } => ("updates", names, filter.as_deref()),
            Command::Scope { names, .. } => ("scope", names, None),
            _ => return Ok(self),
        };
        let filter = parse_filter(filter)?;
        let kept = |mut rows: Vec<Record>| {
            known_fields(&filter, &rows, "record")?;
            rows.retain(|r| filter.accepts(r));
            query::of_names(query, rows, names)
        };
        Ok(match self {
            Output::Records(rows) => Output::Records(kept(rows)?),
            Output::Partial(rows, why) => Output::Partial(kept(rows)?, why),
            other => other,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub analysis: &'a Analysis,
    pub source: &'a str,
    pub format: Format,
    pub links: Links,
}

/// The answer to a build nobody clicked for in a folder that never was built.
pub const UNTRUSTED: &str =
    "not built yet: a build may run programs this folder's files name. Click Compile to build it";

/// One `satex` subcommand and its arguments.
#[derive(Clone, Subcommand)]
pub enum Command {
    /// Run a query. `satex query --list` names them all, `satex query explain '\section'` looks up a command.
    Query {
        /// The query to run, see `satex query --list`.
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
        /// sequence, switch or option names, or the package folders `clones` compares. Other queries keep the
        /// rows about these commands, packages or files: `satex query exports tikz`.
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
        /// Answer all queries of a JSON request from one analysis, in the request's order. `-` reads stdin.
        /// See `doc/wiki/queries.md`.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["name", "filter", "text", "prefix", "for_", "list"])]
        request: Option<String>,
    },
    /// Report mistakes and bad practice in the document. `--all` includes the packages.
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
        /// Lint again whenever a file the run read changes, until Ctrl+C. The exit code is the last round's. With `--format text` on a terminal, the findings replace the previous ones and say what is new and what is gone. Every other format prints one complete document per round. JSON, SARIF and LSP take one line each. The other formats end each round with a line holding only a form feed (U+000C).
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
        /// `incomplete` (an error finding or a run that did not finish), `never`. Default: `lints.fail-on`
        /// in satex.yaml, else `error`. A finding switched off by a comment or satex.yaml does not count.
        #[arg(long, value_name = "LEVEL", value_parser = fail_on, help_heading = "Output",
            conflicts_with_all = ["rules", "explain", "chktex", "style"])]
        fail_on: Option<crate::project::config::FailOn>,
    },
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
        /// Also list package and kernel internals, registers and character meanings.
        #[arg(long)]
        all: bool,
        #[arg(skip)]
        names: Vec<String>,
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
    /// Cut the document down to what matters for a name or position. By default the result is a
    /// main file that compiles.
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
        /// Write the slice into DIR as a new project. With `slice.standalone: false` it also copies every
        /// local package, class, graphics and bibliography file the slice needs.
        #[arg(long, value_name = "DIR")]
        out: Option<std::path::PathBuf>,
    },
    /// What a switch, option or conditional governs. Without a name, lists the switches and options in effect.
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
        /// Keep packages apart instead of summing each into one node.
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
        /// Show with each step the state it ran in: paths and why they stay apart, stacks, mode and
        /// bindings. Best with `--format json` or `csv`. Same as `--set trace_state=true`.
        #[arg(long)]
        state: bool,
    },
    /// The interpreted LaTeX2e kernel and the package caches. Without a
    /// further command, prints their status.
    Cache {
        #[command(subcommand)]
        action: Option<CacheAction>,
    },
    /// Build the document and explain each error and warning of the log. The build uses arara, Tectonic, latexmk or the engine. A latexmkrc, arara directives and xindy styles are programs, so they run only with --trust.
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
        /// Build with `--system satex`, which keeps the preamble in a format and reruns only while build files change.
        #[arg(short, long)]
        incremental: bool,
        /// Open the PDF in `compile.viewer` (the system's opener when that is
        /// `auto` or `none`) after the build.
        #[arg(long)]
        view: bool,
        /// Open the log with the system's opener after the build.
        #[arg(long)]
        view_log: bool,
        /// Build again whenever a file the build reads changes its contents,
        /// until Ctrl+C, and say which findings came and went.
        #[arg(short, long)]
        watch: bool,
        /// Show passes, log, diagnostics and files full screen. This is the default on a capable terminal.
        /// It stays open after the build until `q`. `?` lists the keys.
        #[arg(long, conflicts_with = "no_tui")]
        tui: bool,
        /// Labeled lines instead of the full screen.
        #[arg(long)]
        no_tui: bool,
    },
    /// Install the packages the document loads that are missing here. Asks first and never elevates.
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
    /// Whether each loaded package is its newest release (`updates.index`). With `updates.changes`, also
    /// what the newest release defines differently.
    Updates {
        #[arg(skip)]
        names: Vec<String>,
        #[arg(skip)]
        filter: Option<String>,
    },
    /// The TeX Live version database: which releases ship a file, a date, a command.
    Tlver {
        #[command(subcommand)]
        action: tlver::Action,
    },
    /// Find code that packages share: copied files, blocks and definitions, also with changed names,
    /// values or comments. `satex query clones DIR --installed` shows what DIR copies from the installed
    /// packages.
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
    Tokens {
        #[arg(skip)]
        names: Vec<String>,
        #[arg(skip)]
        filter: Option<String>,
    },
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
    /// A Language Server Protocol server for editors. Uses stdio, or TCP with `--port`.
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
        /// Read one message per line and answer each with its status lines and one JSON array of replies,
        /// as `satex gui` does.
        #[arg(long, hide = true)]
        lines: bool,
    },
    /// Open the browser playground on the project in DIR, using the TeX installed here. Edits are saved
    /// to the files.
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
    /// Create a project in DIR from a template (`--list` names them) or from another project
    /// (`--from`). The template's class comes from the TeX installation or is downloaded over HTTPS.
    /// satex then reads the new main file and reports the class and its version.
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
        /// Cache the result of this preamble on top of the kernel, as `mylatexformat` dumps a format,
        /// instead of building packages.
        #[arg(long, value_name = "PATH")]
        preamble: Option<std::path::PathBuf>,
        /// Run as the background builder (`cache.background`): builds the kernels and the installed
        /// packages one at a time.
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
    /// Unpack archives into the cache directory, in order. Caches this satex cannot use are skipped
    /// with the reason. For a directory, its `satex-cache.bin` is read.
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
    /// Delete caches no build can use, then the least recently used ones above the size limit.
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
    /// Show what each package cache holds (its variants, segments and bytes) and which documents
    /// have a stored analysis.
    Show {
        /// Packages or classes (`scrbook.cls`) to show, or `document`. Without one, every cache is listed.
        packages: Vec<String>,
    },
}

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

pub const AUTO_SHELLS: [&str; 3] = ["bash", "zsh", "fish"];

fn fail_on(name: &str) -> Result<crate::project::config::FailOn, String> {
    use crate::project::config::FailOn;
    let all = FailOn::ALL.iter().map(|f| f.as_str()).collect::<Vec<_>>().join(", ");
    FailOn::parse(name).ok_or_else(|| format!("unknown level `{name}`, expected one of {all}"))
}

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
    #[cfg(not(feature = "lsp"))]
    pub fn lacking(&self) -> Option<String> {
        let name = match self {
            Command::Lsp { .. } => "lsp",
            Command::Gui { .. } => "gui",
            Command::New { .. } => "new",
            Command::Updates { .. } => "updates",
            _ => return None,
        };
        Some(format!("`satex {name}` is not in this build, which leaves out the language server (feature `lsp`)"))
    }

    /// The hint of a hidden command that is kept one release for `satex query NAME`.
    pub fn alias_note(&self) -> Option<String> {
        let old = match self {
            Command::Summary { .. } => "summary",
            Command::Scope { .. } => "scope",
            Command::Explain { .. } => "explain",
            Command::Controls { .. } => "controls",
            Command::Tokens { .. } => "tokens",
            Command::Updates { .. } => "updates",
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
            "scope" => Command::Scope { at: at.clone(), filter: filter.clone(), all, names },
            "explain" => Command::Explain { names, all, at: at.clone() },
            "controls" => Command::Controls { names, all },
            "tokens" => Command::Tokens { names, filter: filter.clone() },
            "dependency-graph" if format == Format::Dot => Command::Dependencies { names, at: at.clone(), all },
            "updates" => Command::Updates { names, filter: filter.clone() },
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
            && self.query_without_document().is_none()
    }

    /// The query of a `satex query` that asks no document, as [`query::Query::reads_document`] says.
    pub fn query_without_document(&self) -> Option<crate::queries::query::Query> {
        let Command::Query { name: Some(name), .. } = self else { return None };
        crate::queries::query::Query::parse(name).filter(|query| !query.reads_document())
    }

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
        self.needs_source() && !matches!(self, Command::Tokens { .. })
    }

    pub fn wants_trace(&self) -> bool {
        matches!(self, Command::Trace { .. })
    }

    /// Such a command's limits end the whole process too ([`crate::analysis::budget::hold`]).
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

    pub fn idles(&self) -> bool {
        matches!(self, Command::Lsp { .. } | Command::Gui { .. })
    }

    pub fn wants_arguments(&self) -> bool {
        matches!(self, Command::Query { name: Some(n), request: None, .. } if query::reads_arguments(n))
            || matches!(self, Command::Trace { interactive: true, .. })
    }

    /// Such a command must not get the setup question, which would eat its input.
    pub fn reads_terminal(&self) -> bool {
        matches!(
            self,
            Command::Install { .. }
                | Command::Query { .. }
                | Command::Trace { interactive: true, .. }
                | Command::Gui { .. }
        )
    }

    /// Whether the command runs nothing the project names and writes only fixes to the document. Unknown commands count as
    /// writing.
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
            | Command::Tokens { .. } => true,
            _ => false,
        }
    }

    pub fn fixes(&self) -> bool {
        matches!(self, Command::Lint { fix: true, .. } | Command::Lint { diff: true, .. })
    }

    /// a note after DOT or LaTeX on stdout would break it
    pub fn writes_document(&self) -> bool {
        matches!(self, Command::Dependencies { .. } | Command::Slice { list: false, out: None, .. })
            || matches!(self, Command::Query { name: Some(n), .. } if n == "feature-model")
    }

    pub fn reports_gaps(&self) -> bool {
        matches!(self, Command::Query { name: Some(n), request: None, .. } if n == "gaps")
    }

    /// the order of the checks follows `run` (`--rules` before `--explain`)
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
    /// The names the command was asked about: finding nothing of them is its failure. A package handed over to be
    /// judged is no such name: it may have no options and no clones, and one that is not there is an error of its own.
    pub fn asked(&self) -> &[String] {
        match self {
            Command::Query { name: Some(name), .. } if name == "feature-model" || name == "clones" => &[],
            Command::Query { args: names, .. }
            | Command::Explain { names, .. }
            | Command::Scope { names, .. }
            | Command::Slice { names, .. }
            | Command::Controls { names, .. }
            | Command::Tokens { names, .. }
            | Command::Updates { names, .. } => names,
            _ => &[],
        }
    }

    pub fn empty_name(&self) -> Option<&'static str> {
        match self {
            Command::Trace { .. } => Some("trace"),
            Command::Updates { .. } => Some("updates"),
            Command::Scope { .. } => Some("scope"),
            Command::Tokens { .. } => Some("tokens"),
            Command::Dependencies { .. } => Some("dependencies"),
            Command::Lint { style: true, .. } => Some("lint --style"),
            _ => None,
        }
    }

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
            Command::Scope { at, filter, all, .. } => {
                inspect::scope(context, at.as_deref(), filter.as_deref(), *all)?.about(self)
            }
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
            Command::Cache { .. } => Ok(Output::Done),
            Command::Lsp { .. } | Command::Gui { .. } | Command::Completions { .. } => Ok(Output::Done),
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
            Command::Tokens { .. } => tokens::run(context)?.about(self),
            Command::Updates { .. } | Command::Clones { .. } | Command::Tlver { .. } => Ok(Output::Done),
        }
    }
}

/// Whether `sub` only repeats `satex query NAME`: named like a query and without an option of its own.
pub fn repeats_query(query: &clap::Command, sub: &clap::Command) -> bool {
    crate::queries::query::Query::parse(sub.get_name()).is_some()
        && sub
            .get_arguments()
            .filter_map(clap::Arg::get_long)
            .all(|l| query.get_arguments().any(|a| a.get_long() == Some(l)))
}

/// Renames rather than `hide`s, as clap still suggests hidden commands. Old scripts parse with the unrenamed tree.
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

/// `satex install doc.tex` would install nothing and read every root of the folder to find one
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

pub fn json_text(value: &impl serde::Serialize) -> Result<String, String> {
    serde_json::to_string_pretty(value).map(|text| text + "\n").map_err(|e| e.to_string())
}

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
    #[test]
    fn a_bare_line_is_its_first_column() {
        assert_eq!(super::parse_position("40", 1), Ok((40, 1)));
        assert_eq!(super::parse_position("40:7", 1), Ok((40, 7)));
        for bad in ["x", "4:x", "0", "0:3"] {
            assert!(super::parse_position(bad, 1).is_err(), "{bad}");
        }
    }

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
