#![cfg_attr(not(test), deny(clippy::disallowed_methods))]

use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use clap::{Parser, ValueEnum};

use satex::analysis::machine::{Analysis, Machine};
use satex::cli::render::{self, Links};
use satex::cli::{CacheAction, Command, Context, Format, Output};
use satex::project::config::{Config, Engine};
use satex::queries::query;
use satex::util::ends::{Ends as _, class_file, package_file};

#[derive(Clone, Parser)]
#[command(name = "satex", about = "Static analyzer for TeX and LaTeX")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// The version, the plugins this build offers, and the configuration in
    /// effect here.
    #[arg(short = 'V', long, global = true)]
    version: bool,

    /// The document to read, `-` for stdin. Without it, each root document in
    /// the current directory, or what is piped in where there is none.
    #[arg(short, long, global = true, value_name = "FILE", help_heading = "Input")]
    file: Option<PathBuf>,

    /// An extra config file, merged on top of every discovered satex.yaml
    /// (built-in defaults, the global config, the ones from the filesystem
    /// root down to the document's directory).
    #[arg(long, global = true, value_name = "FILE", help_heading = "Input")]
    config: Option<PathBuf>,

    /// Ignore every satex.yaml, discovered or named with --config. Only
    /// built-in defaults and `--set` apply.
    #[arg(long, global = true, help_heading = "Input")]
    no_config: bool,

    /// Which defaults to apply (usually auto-detected): document, package, class,
    /// literate, test or plain.
    #[arg(long, global = true, value_name = "NAME", help_heading = "Input")]
    profile: Option<String>,

    /// Overrides a `satex.yaml` option by its dotted path, the value written as
    /// there: `--set limits.memory=8GiB`. `PATH+` appends to a list:
    /// `--set lint_off+=[unused-label]`. Repeatable. The flags below win over it.
    #[arg(long = "set", global = true, value_name = "PATH=VALUE", help_heading = "Input")]
    #[cfg_attr(not(target_os = "emscripten"), arg(add = clap_complete::ArgValueCandidates::new(|| {
        satex::project::config::keys().into_iter().map(|(k, _)| k).map(|k| clap_complete::CompletionCandidate::new(format!("{k}="))).collect::<Vec<_>>()
    })))]
    set: Vec<String>,

    /// Do not load packages. Analyze the document and the kernel only.
    #[arg(long, global = true, help_heading = "Input")]
    no_packages: bool,

    /// Do not load the document class.
    #[arg(long, global = true, help_heading = "Input")]
    no_classes: bool,

    /// Text read at `--at` as if it stood in the file, such as `\mymacro{x}`:
    /// every command sees what it does in the state the document has there.
    /// The file on disk is not changed.
    #[arg(long, global = true, value_name = "TEXT", requires = "at", help_heading = "Input")]
    inject: Option<String>,

    /// Where `--inject` puts its text. The main file without FILE, the
    /// start of the line without COL.
    #[arg(long, global = true, value_name = "[FILE:]LINE[:COL]", requires = "inject", help_heading = "Input")]
    at: Option<String>,

    /// Stop the interpreter after this many expansion steps.
    #[arg(long, global = true, value_name = "N", help_heading = "Limits")]
    max_steps: Option<u64>,

    /// What this run may hold at once, as written by `ulimit`: 512M, 4GiB, 0
    /// for no limit.
    #[arg(long, global = true, value_name = "SIZE", help_heading = "Limits")]
    max_memory: Option<bytesize::ByteSize>,

    /// Threads any parallel work may use, 0 lets satex choose.
    #[arg(long, global = true, value_name = "N", help_heading = "Limits")]
    threads: Option<usize>,

    /// Report progress: files read (-v), every 100k tokens (-vv), every
    /// expansion (-vvv), the costliest lines (-vvvv).
    #[arg(short, long, global = true, action = clap::ArgAction::Count, help_heading = "Output")]
    verbose: u8,

    /// Output format. A command given one it cannot print names the ones it can.
    #[arg(long, global = true, value_enum, default_value = "text", help_heading = "Output")]
    format: Format,

    /// When to color the output.
    #[arg(long, global = true, value_enum, default_value = "auto", help_heading = "Output")]
    color: Color,

    /// Turn on terminal hyperlinks from names to their source position, even
    /// when auto-detection would leave them off.
    #[arg(long, global = true, overrides_with = "no_links", help_heading = "Output")]
    links: bool,
    /// Turn off terminal hyperlinks, even when auto-detection would turn
    /// them on.
    #[arg(long, global = true, help_heading = "Output")]
    no_links: bool,

    /// Print one line of resource accounting (files, tokens, memory, time) to
    /// stderr after the run.
    #[arg(long, global = true, help_heading = "Output")]
    stats: bool,

    /// Print a per-phase timing breakdown to stderr after the run.
    #[arg(long, global = true, help_heading = "Output")]
    timings: bool,

    /// Print the accounting of `--stats` and `--timings` as one JSON object to
    /// stderr after the run.
    #[arg(long, global = true, help_heading = "Output")]
    stats_json: bool,

    /// Refuse a command that builds, installs or writes outside the document: `satex gui` runs the page's
    /// commands so until the user built the folder.
    #[arg(long, hide = true)]
    read_only: bool,
}

impl Cli {
    /// Whether `--no-group` was given to `lint`.
    fn no_group(&self) -> bool {
        matches!(self.command, Some(Command::Lint { no_group: true, .. }))
    }

    /// The subcommand, once `--version` has taken the command-less form.
    fn command(&self) -> &Command {
        self.command.as_ref().expect("a subcommand, which clap has already checked for")
    }

    fn link_policy(&self, terminal: bool) -> Links {
        if self.no_links {
            return Links(false);
        }
        Links(self.links || (self.color != Color::Never && terminal))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Color {
    /// Color when stdout is a terminal, off otherwise.
    Auto,
    /// Color even when stdout is not a terminal, for example when piped.
    Always,
    /// Never color the output.
    Never,
}

impl From<Color> for anstream::ColorChoice {
    fn from(choice: Color) -> Self {
        match choice {
            Color::Auto => anstream::ColorChoice::Auto,
            Color::Always => anstream::ColorChoice::Always,
            Color::Never => anstream::ColorChoice::Never,
        }
    }
}

/// satex counts what it allocates so `limits.memory` can stop a run before
/// the machine has to.
#[global_allocator]
static ALLOCATOR: satex::analysis::budget::Counted = satex::analysis::budget::Counted;

/// What `satex query explain` analyzes when it has no document of its own: the
/// smallest one that still loads the kernel and a class, so a name from
/// either has something to be explained in.
const EMPTY_DOCUMENT: &str = "\\documentclass{article}\n\\begin{document}\n\\end{document}\n";

fn main() {
    satex::util::set_program_id(env!("SATEX_SOURCE_ID"));
    satex::install();
    satex::project::paths::fix_path();
    // a warm engine's reaper (crates/cli/src/cli/warm.rs): not a command of the user's
    #[cfg(target_os = "linux")]
    if let (Some(flag), Some(keep)) = (std::env::args_os().nth(1), std::env::args_os().nth(2))
        && flag == satex::cli::warm::REAP
    {
        return satex::cli::warm::reap(Path::new(&keep));
    }
    // an engine pass latexmk starts through snapshots (crates/cli/src/cli/snap.rs)
    #[cfg(target_os = "linux")]
    if std::env::args_os().nth(1).is_some_and(|f| f == satex::cli::snap::WRAP) {
        let args: Vec<String> = std::env::args_os().skip(2).map(|a| a.to_string_lossy().into_owned()).collect();
        std::process::exit(satex::cli::snap::wrap(&args));
    }
    // a reader that went away (`satex compile | head`) ends the run as SIGPIPE would, not as a panic:
    // set after the guard's hook, which would keep a panic inside a guard from this one
    satex::util::guard::install();
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let text = info.payload().downcast_ref::<String>().map_or("", String::as_str);
        if text.contains("Broken pipe") {
            satex::cli::exit::Exit::Pipe.exit();
        }
        report(info)
    }));
    // a format dumped aside of a build (crates/cli/src/cli/compile.rs): not a command of the user's
    // seven: the flag, its five values and `shell`
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).take(7).collect();
    // a latexmk pass asking for the format (crates/cli/src/cli/compile.rs): the option on stdout, or nothing
    if let [flag, dir, file, job, root, keep, rest @ ..] = &args[..]
        && flag == satex::cli::compile::FORMAT
    {
        let text = |s: &std::ffi::OsString| s.to_string_lossy().into_owned();
        let shell = rest.first().is_some_and(|s| s == "shell");
        let (dir, root, keep) = (Path::new(dir), Path::new(root), Path::new(keep));
        if let Some(option) = satex::cli::compile::Dump::ask(dir, &text(file), &text(job), root, keep, shell) {
            println!("{option}");
        }
        return;
    }
    if let [flag, dir, file, job, keep, rest @ ..] = &args[..]
        && flag == satex::cli::compile::DUMP
    {
        let text = |s: &std::ffi::OsString| s.to_string_lossy().into_owned();
        let shell = rest.first().is_some_and(|s| s == "shell");
        return satex::cli::compile::Dump::aside(Path::new(dir), &text(file), &text(job), Path::new(keep), shell);
    }
    // On a thread with `limits.stack` at its default, whatever stack the shell gives.
    #[cfg(not(target_os = "emscripten"))]
    let run = || {
        let stack = Config::default().limits.stack.as_u64() as usize;
        let run = std::thread::Builder::new().stack_size(stack).spawn(|| satex::util::guard::caught(run));
        match run.map_err(|e| e.to_string())?.join() {
            Ok(Ok(done)) => done,
            // a bug outside the run and the rules, which report theirs as findings: said once, the exit code a panic's
            Ok(Err(bug)) => {
                satex::util::progress::finish();
                eprintln!("satex: {}", bug.message("in this command"));
                std::process::exit(101);
            }
            Err(panic) => std::panic::resume_unwind(panic),
        }
    };
    if let Err(message) = run().and_then(|()| satex::cli::out::written()) {
        // no message glued to a live row, and none inside what stdout still holds
        satex::util::progress::finish();
        let _ = satex::cli::out::stdout().flush();
        let message = satex::util::message_text(&without_os_code(&message));
        match satex::util::progress::terminal(io::stderr()) {
            true => {
                let red = satex::util::style::ERROR;
                anstream::eprintln!("  {red}error{red:#} {message}");
            }
            false => eprintln!("satex: {message}"),
        }
        satex::cli::exit::Exit::Failed.exit();
    }
}

/// `No such file or directory (os error 2)` as real tools say it: the code is noise.
fn without_os_code(message: &str) -> String {
    let mut out = message.to_string();
    while let Some(at) = out.find(" (os error ") {
        match out[at..].find(')') {
            Some(end) => out.replace_range(at..at + end + 1, ""),
            None => break,
        }
    }
    out
}

fn completions(shell: &str, target: Option<&str>) -> Result<(), String> {
    let mut cmd = public();
    cmd.build();
    let mut out = satex::cli::out::stdout();
    if shell == "install" {
        return install_completions(target);
    }
    if let Some(target) = target {
        return Err(format!("`{target}` applies to `satex completions install` only"));
    }
    if shell == "json" {
        let json = command_json(&cmd);
        // The type lattice, for type hovers: each type, the one above it, and what it is.
        let types: Vec<serde_json::Value> = {
            use satex::analysis::roles::Ty;
            let name = |t: Ty| if t == Ty::Top { "any".to_string() } else { t.to_string() };
            Ty::all()
                .into_iter()
                .map(|t| {
                    let about = satex::queries::knowledge::topic(&name(t))
                        .map(|(_, body)| body.split("\n\n").next().unwrap_or(body));
                    serde_json::json!({ "name": name(t), "parent": name(t.parent()), "family": t.family(), "about": about })
                })
                .collect()
        };
        let text = satex::cli::json_text(&serde_json::json!({
            "command": json,
            "queries": query::Query::listed().map(|(n, _)| n).collect::<Vec<_>>(),
            "config_keys": satex::project::config::keys(),
            "rules": satex::linter::rules().iter().filter_map(|r| r.get("code").cloned()).collect::<Vec<_>>(),
            "types": types,
        }));
        return write!(out, "{}", text?).map_err(|e| e.to_string());
    }
    #[cfg(target_os = "emscripten")]
    return Err(format!("no shell completion in this build: `{shell}`"));
    #[cfg(not(target_os = "emscripten"))]
    let shells = clap_complete::env::Shells::builtins();
    #[cfg(not(target_os = "emscripten"))]
    let sh = shells.completer(shell).ok_or_else(|| format!("unknown shell `{shell}`"))?;
    // A person at a terminal wants the setup, a shell reading the output wants the script.
    #[cfg(not(target_os = "emscripten"))]
    if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        return write!(out, "{}", completion_setup(shell)).map_err(|e| e.to_string());
    }
    #[cfg(not(target_os = "emscripten"))]
    sh.write_registration("COMPLETE", "satex", "satex", "satex", &mut out).map_err(|e| e.to_string())
}

/// What to do with `satex completions <shell>`: the line that loads the script, and where it belongs.
fn completion_setup(shell: &str) -> String {
    let home = satex::project::paths::home_dir();
    let found = completion_file(home.as_deref().unwrap_or(Path::new("~")), shell);
    // as a person writes it
    let shown = |file: &Path| match home.as_deref().and_then(|h| file.strip_prefix(h).ok()) {
        // the shells read `/` on Windows too, and `\` there only as an escape
        Some(rest) => {
            let parts = rest.components().map(|c| c.as_os_str().to_string_lossy());
            std::iter::once("~".into()).chain(parts).collect::<Vec<_>>().join("/")
        }
        None => file.display().to_string(),
    };
    let line = match shell {
        "fish" => format!("satex completions fish > {}", found.as_ref().map(|f| shown(&f.0)).unwrap_or_default()),
        "elvish" => "eval (satex completions elvish | slurp)".into(),
        "powershell" => "satex completions powershell | Out-String | Invoke-Expression".into(),
        _ => format!("source <(satex completions {shell})"),
    };
    match found {
        Some(_) if shell == "fish" => format!("run once:\n  {line}\nor: satex completions install fish\n"),
        Some((file, _)) => format!("add to {}:\n  {line}\nor: satex completions install {shell}\n", shown(&file)),
        None => format!("add to the startup file of {shell}:\n  {line}\n"),
    }
}

/// The project of the input file's folder.
fn project_of(cli: &Cli, cfg: &Config) -> satex::project::build_files::Project {
    satex::project::build_files::Project::discover_with(&base_dir(cli.file.as_deref()), &cfg.l3build)
}

/// The startup file of `shell` under `home` and the completion hook line.
fn completion_file(home: &Path, shell: &str) -> Option<(PathBuf, &'static str)> {
    // each shell's own override of where it reads its configuration
    let moved = |var: &str| std::env::var_os(var).map(PathBuf::from).filter(|d| !d.as_os_str().is_empty());
    match shell {
        "bash" => Some((bash_file(home, cfg!(target_os = "macos")), "source <(COMPLETE=bash satex)")),
        "zsh" => Some((moved("ZDOTDIR").unwrap_or_else(|| home.into()).join(".zshrc"), "source <(COMPLETE=zsh satex)")),
        // XDG: a relative path is not a configuration folder
        "fish" => {
            let config = moved("XDG_CONFIG_HOME").filter(|d| d.is_absolute()).unwrap_or_else(|| home.join(".config"));
            Some((config.join("fish/completions/satex.fish"), "COMPLETE=fish satex | source"))
        }
        _ => None,
    }
}

/// The file an interactive bash reads under `home`. Where terminals start a login shell (macOS), that is the
/// first of the login files, unless it sources `.bashrc` (bash manual, "Bash Startup Files").
fn bash_file(home: &Path, login: bool) -> PathBuf {
    let rc = home.join(".bashrc");
    if !login {
        return rc;
    }
    let files = [".bash_profile", ".bash_login", ".profile"].map(|f| home.join(f));
    let Some(file) = files.iter().find(|f| f.exists()) else { return files[0].clone() };
    let sources = satex::util::read_to_string(file)
        .is_ok_and(|t| t.lines().any(|l| l.split('#').next().is_some_and(|code| code.contains(".bashrc"))));
    if sources { rc } else { file.clone() }
}

/// The shell that started satex, by its parent's process name.
fn parent_shell() -> Option<String> {
    #[cfg(unix)]
    {
        let comm = std::fs::read_to_string(format!("/proc/{}/comm", std::os::unix::process::parent_id())).ok()?;
        let name = comm.trim().trim_start_matches('-');
        return satex::cli::AUTO_SHELLS.contains(&name).then(|| name.to_string());
    }
    #[allow(unreachable_code)]
    None
}

/// The `$SHELL` name.
fn env_shell() -> String {
    std::env::var("SHELL").unwrap_or_default().rsplit('/').next().unwrap_or("").to_string()
}

/// Whether `shell`'s startup file under `home` loads the completion.
fn completion_set_up(home: &std::path::Path, shell: &str) -> bool {
    match completion_file(home, shell) {
        Some((file, _)) if shell == "fish" => file.exists(),
        Some((file, _)) => {
            satex::util::read_to_string(file).is_ok_and(|t| t.contains(&format!("COMPLETE={shell} satex")))
        }
        None => true,
    }
}

/// The shells installed on this machine or in use.
fn known_shells(home: &std::path::Path) -> Vec<&'static str> {
    let used = [env_shell(), parent_shell().unwrap_or_default()];
    satex::cli::AUTO_SHELLS
        .into_iter()
        .filter(|shell| used.iter().any(|u| u == shell) || satex::project::paths::which(shell).is_ok())
        .filter(|shell| completion_file(home, shell).is_some())
        .collect()
}

/// After `--version`: one hint on stderr naming the shells without the completion.
fn completion_hints() {
    let Some(home) = satex::project::paths::home_dir() else { return };
    let missing: Vec<&str> = known_shells(&home).into_iter().filter(|shell| !completion_set_up(&home, shell)).collect();
    if !missing.is_empty() {
        eprintln!("no shell completion for {}: run `satex completions install`", missing.join(", "));
    }
}

/// Adds the completion hook to a shell's startup file, once: `target`, else
/// every shell [`known_shells`] finds.
fn install_completions(target: Option<&str>) -> Result<(), String> {
    let manual = |shell: &str| format!("no automatic setup for the shell `{shell}`: {}", completion_setup(shell));
    // before a home is needed: PowerShell on Windows is told its line
    if let Some(shell) = target.filter(|s| !satex::cli::AUTO_SHELLS.contains(s)) {
        return Err(manual(shell).trim_end().to_string());
    }
    let home = satex::project::paths::home_dir().ok_or("no home folder is set")?;
    let shells: Vec<&str> = match target {
        Some(shell) => vec![shell],
        None => known_shells(&home),
    };
    if shells.is_empty() {
        return Err("found no bash, zsh or fish to set up. Name one: `satex completions install zsh`, \
                    or `satex completions powershell` for its line"
            .into());
    }
    for shell in shells {
        let (file, line) = completion_file(&home, shell).ok_or_else(|| manual(shell))?;
        // bytes, appended: a startup file in any encoding keeps every line, and one that cannot be read stays
        let text = match satex::util::read(&file) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("{}: {e}", file.display())),
        };
        if text.split(|&b| b == b'\n').any(|l| l.trim_ascii() == line.as_bytes()) {
            let _ = writeln!(satex::cli::out::stdout(), "{shell}: already set up in {}", file.display());
            continue;
        }
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let sep = if text.is_empty() || text.ends_with(b"\n") { "" } else { "\n" };
        let added = format!("{sep}# satex shell completion\n{line}\n");
        #[allow(clippy::disallowed_methods)] // the user's own startup file, often a link to where they keep it
        let opened = std::fs::OpenOptions::new().append(true).create(true).open(&file);
        opened.and_then(|mut f| f.write_all(added.as_bytes())).map_err(|e| format!("{}: {e}", file.display()))?;
        let at = file.display();
        let _ =
            writeln!(satex::cli::out::stdout(), "{shell}: added to {at}. Run `source {at}` to use it in this shell");
    }
    Ok(())
}

fn command_json(cmd: &clap::Command) -> serde_json::Value {
    use serde_json::json;
    let args: Vec<_> = cmd
        .get_arguments()
        .filter(|a| !a.is_hide_set())
        .map(|a| {
            json!({
                "id": a.get_id().as_str(),
                "long": a.get_long(),
                "short": a.get_short().map(String::from),
                "positional": a.is_positional(),
                "takes_value": a.get_action().takes_values(),
                "value_names": a.get_value_names().map(|v| v.iter().map(|s| s.as_str()).collect::<Vec<_>>()),
                "possible_values": a.get_possible_values().iter().filter(|p| !p.is_hide_set()).map(|p| p.get_name()).collect::<Vec<_>>(),
                "help": a.get_help().map(|h| h.to_string()),
                "defaults": a.get_default_values().iter().map(|v| v.to_string_lossy()).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "name": cmd.get_name(),
        "about": cmd.get_about().map(|h| h.to_string()),
        "args": args,
        "subcommands": cmd.get_subcommands().filter(|c| !c.is_hide_set()).map(command_json).collect::<Vec<_>>(),
    })
}

/// Every `--set` in the order given: clap keeps only the last level's values of a global
/// argument, so `satex --set a=1 lint --set b=2` lost `a=1`. `parsed` when the words hold no more.
fn every_set(args: impl Iterator<Item = String>, parsed: Vec<String>) -> Vec<String> {
    let mut sets = Vec::new();
    let mut args = args.take_while(|a| a != "--");
    while let Some(arg) = args.next() {
        if arg == "--set" {
            sets.extend(args.next());
        } else if let Some(value) = arg.strip_prefix("--set=") {
            sets.push(value.to_string());
        }
    }
    if sets.len() > parsed.len() { sets } else { parsed }
}

/// `error` with the option a misspelled one means, where clap's own likeness finds none: it misses short
/// names (`--fx`, `--fmt`) and offers to pass them as a value.
fn suggested(mut error: clap::Error, words: impl Iterator<Item = String>) -> clap::Error {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    if error.kind() != ErrorKind::UnknownArgument || error.get(ContextKind::SuggestedArg).is_some() {
        return error;
    }
    let Some(ContextValue::String(given)) = error.get(ContextKind::InvalidArg) else { return error };
    let Some(given) = given.strip_prefix("--").map(str::to_string) else { return error };
    let mut root = <Cli as clap::CommandFactory>::command();
    // the global options reach the subcommands
    root.build();
    let command = words.fold(&root, |at, word| at.find_subcommand(&word).unwrap_or(at));
    let longs: Vec<String> =
        command.get_arguments().filter(|a| !a.is_hide_set()).filter_map(|a| a.get_long()).map(str::to_string).collect();
    // a typo, else an abbreviation
    let abbreviates = |long: &&String| {
        let mut letters = long.chars();
        long.chars().next() == given.chars().next() && given.chars().all(|c| letters.any(|l| l == c))
    };
    let Some(near) = satex::util::nearest::closest(&given, &longs)
        .map(str::to_string)
        .or_else(|| longs.iter().filter(abbreviates).min_by_key(|l| l.len()).cloned())
    else {
        return error;
    };
    error.insert(ContextKind::SuggestedArg, ContextValue::String(format!("--{near}")));
    error.insert(ContextKind::Suggested, ContextValue::None);
    error
}

/// The command line as help and completion show it ([`satex::cli::without_repeats`]).
fn public() -> clap::Command {
    satex::cli::without_repeats(<Cli as clap::CommandFactory>::command())
}

/// clap's hooks for bash and zsh, with what they lack.
#[cfg(not(target_os = "emscripten"))]
#[derive(Debug)]
enum Hooked {
    Bash,
    Zsh,
}

#[cfg(not(target_os = "emscripten"))]
impl Hooked {
    fn clap(&self) -> &'static dyn clap_complete::env::EnvCompleter {
        match self {
            Hooked::Bash => &clap_complete::env::Bash,
            Hooked::Zsh => &clap_complete::env::Zsh,
        }
    }
}

#[cfg(not(target_os = "emscripten"))]
impl clap_complete::env::EnvCompleter for Hooked {
    fn name(&self) -> &'static str {
        self.clap().name()
    }

    fn is(&self, name: &str) -> bool {
        self.clap().is(name)
    }

    fn write_registration(
        &self,
        var: &str,
        name: &str,
        bin: &str,
        completer: &str,
        buf: &mut dyn io::Write,
    ) -> io::Result<()> {
        let mut script = Vec::new();
        self.clap().write_registration(var, name, bin, completer, &mut script)?;
        let script = String::from_utf8_lossy(&script);
        let script = match self {
            // a path is quoted as readline quotes file names: a space in one split the word
            Hooked::Bash => script.replacen(
                "\n}\nif [[",
                // not prose
                "\n    if [[ -n \"${COMPREPLY-}\" && -e \"${COMPREPLY[0]}\" ]]; then\n        \
                 compopt -o filenames 2> /dev/null\n    fi\n}\nif [[",
                1,
            ),
            // `compdef` is there once `compinit` ran, which a plain `.zshrc` does not do; `#compdef` stays first
            Hooked::Zsh => {
                script.replacen('\n', "\n(( $+functions[compdef] )) || { autoload -Uz compinit && compinit }\n", 1)
            }
        };
        buf.write_all(script.as_bytes())
    }

    fn write_complete(
        &self,
        cmd: &mut clap::Command,
        args: Vec<std::ffi::OsString>,
        current_dir: Option<&Path>,
        buf: &mut dyn io::Write,
    ) -> io::Result<()> {
        self.clap().write_complete(cmd, args, current_dir, buf)
    }
}

/// `args` read by the tree help shows, or by the whole one where they name a command it no longer has.
fn parse(args: Vec<std::ffi::OsString>) -> Result<Cli, clap::Error> {
    let mut shown = public();
    let parsed = shown.try_get_matches_from_mut(&args).and_then(|mut matches| {
        <Cli as clap::FromArgMatches>::from_arg_matches_mut(&mut matches).map_err(|e| e.format(&mut shown))
    });
    let Err(error) = parsed else { return parsed };
    let whole = <Cli as clap::CommandFactory>::command();
    let Some(query) = whole.find_subcommand("query") else { return Err(error) };
    let mut named = args.iter().skip(1).filter_map(|a| whole.find_subcommand(a.to_str()?));
    match named.any(|c| satex::cli::repeats_query(query, c)) {
        true => <Cli as Parser>::try_parse_from(args),
        false => Err(error),
    }
}

fn run() -> Result<(), String> {
    #[cfg(not(target_os = "emscripten"))]
    {
        use clap_complete::env::{Elvish, Fish, Powershell, Shells};
        let shells = Shells(&[&Hooked::Bash, &Elvish, &Fish, &Powershell, &Hooked::Zsh]);
        clap_complete::CompleteEnv::with_factory(public).shells(shells).complete();
    }
    let mut cli = match parse(std::env::args_os().collect()) {
        Ok(cli) => cli,
        Err(error) if error.use_stderr() => suggested(error, std::env::args().skip(1)).exit(),
        // `--help`: clap's own exit drops an error of the output
        Err(help) => {
            let _ = help.print().inspect_err(satex::cli::out::failed);
            return Ok(());
        }
    };
    // a query's words are names: a file among them would be passed over (`clones` compares folders)
    if let Some(Command::Query { name, args, .. }) = &cli.command
        && !matches!(name.as_deref(), Some("clones" | "dependency-graph"))
        && let Some(file) = args.iter().find(|a| names_an_input(Path::new(a)))
    {
        return Err(format!("`{file}` is a file or folder: name it with -f {file}"));
    }
    if let Some(Command::Slice { names, at, .. }) = &cli.command {
        if let Some(file) = names.iter().find(|a| names_an_input(Path::new(a))) {
            return Err(format!("`{file}` is a file or folder: name it with -f {file}"));
        }
        if at.is_some() && !names.is_empty() {
            let why = "the argument '[NAME]...' cannot be used with '--at <[FILE:]LINE[:COL]>'";
            public().error(clap::error::ErrorKind::ArgumentConflict, why).exit();
        }
    }
    // before a query that is a command of its own is folded into it, which drops what it does not take
    if let Some(Command::Query { name: Some(name), list: false, request: None, text, prefix, for_, args, .. }) =
        &cli.command
    {
        satex::cli::query::known(name, text.is_some(), prefix.is_some(), for_.as_deref(), args)?;
    }
    // the queries that were commands: the command runs, and a hidden old name says what replaces it
    if let Some(note) = cli.command.as_ref().and_then(Command::alias_note) {
        anstream::eprintln!("{}", render::report(&format!("satex: {note}")));
    }
    cli.command = cli.command.take().map(|c| c.folded(cli.format));
    // notices about the settings are for a run of the document
    if cli.version || cli.command.as_ref().is_none_or(|c| !c.needs_source() && !c.idles()) {
        satex::project::config::quiet();
    }
    let words = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned());
    cli.set = every_set(words, std::mem::take(&mut cli.set));
    // `satex lint DOCUMENT` and `satex compile DOCUMENT`: the document as `-f` names it
    if let Some(Command::Compile { document: Some(doc), .. } | Command::Lint { document: Some(doc), .. }) = &cli.command
    {
        if let Some(f) = cli.file.as_ref().filter(|f| *f != doc) {
            return Err(format!("two documents: -f {} and {}", f.display(), doc.display()));
        }
        cli.file = Some(doc.clone());
    }
    if matches!(cli.command, Some(Command::Lint { .. })) {
        installed_by_name(&mut cli)?;
    }
    if let Some(command) = &cli.command
        && !cli.version
    {
        command.check_format(cli.format)?;
    }
    // accounting flags on a command that analyzes nothing would print nothing: told, not ignored
    if cli.command.as_ref().is_some_and(|c| !c.needs_analysis() && !matches!(c, Command::Cache { .. })) {
        for (given, flag) in [(cli.stats, "--stats"), (cli.timings, "--timings"), (cli.stats_json, "--stats-json")] {
            if given {
                eprintln!("satex: {flag} has no effect here: the command runs no analysis");
            }
        }
    }
    #[cfg(not(target_os = "emscripten"))]
    if cli.read_only && !cli.command.as_ref().is_none_or(Command::reads_only) {
        return Err(satex::cli::UNTRUSTED.into());
    }
    #[cfg(not(feature = "lsp"))]
    if let Some(lacking) = cli.command.as_ref().and_then(Command::lacking) {
        return Err(lacking);
    }
    if let Some(Command::Completions { shell, target }) = &cli.command {
        return completions(shell, target.as_deref());
    }
    #[cfg(all(feature = "lsp", not(target_os = "emscripten")))]
    if let Some(Command::Gui { dir, port, site, no_open, dev }) = &cli.command {
        let dir = dir.clone().unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let options = satex::cli::gui::Options {
            open: !no_open,
            dev: *dev,
            verbose: cli.verbose > 0,
            flags: config_flags(&cli),
            max_request: configure(&cli, None)?.0.compile.max_request.as_u64(),
        };
        return satex::cli::gui::run(&dir, *port, site.as_deref(), options);
    }
    // `satex new`: the project written first, then the run below reads its main file
    #[cfg(feature = "lsp")]
    if let Some(Command::New { dir, template, from, options, list: false, force, no_check }) = &cli.command {
        let (cfg, _) = configure(&cli, None)?;
        let o = satex::cli::new::Options {
            dir: dir.as_deref(),
            template: template.as_deref(),
            from: from.as_deref(),
            options,
            force: *force,
        };
        let (main, _) = satex::cli::new::write(&o, &cfg.templates)?;
        if *no_check {
            return Ok(());
        }
        cli.file = Some(main);
    }
    anstream::ColorChoice::from(cli.color).write_global();
    // Progress is for a person reading text, not for a program reading output.
    if !matches!(cli.format, Format::Text) {
        satex::util::progress::disable();
    }

    // `satex -f main.tex` in a script must not pass for a checked document
    if let (None, false, Some(file)) = (&cli.command, cli.version, &cli.file) {
        let why = format!("no command: to check the document, run `satex lint -f {}`", file.display());
        public().error(clap::error::ErrorKind::MissingSubcommand, why).exit();
    }
    if cli.version || cli.command.is_none() {
        if !matches!(cli.format, Format::Text | Format::Json) {
            return Err(format!("`--format {}` does not apply to `--version`. Try text or json", cli.format.as_str()));
        }
        let (cfg, layers) = configure(&cli, None)?;
        let mut out = satex::cli::out::stdout();
        let text = match cli.format {
            Format::Json => satex::cli::json_text(&overview_json(&cfg, &project_of(&cli, &cfg), &layers))?,
            _ => overview_text(&cfg, &layers),
        };
        let _ = write!(out, "{text}");
        if cli.version {
            completion_hints();
        }
        return Ok(());
    }
    // before anything of the document is in memory
    let _turn = std::env::var_os(satex::cli::compile::ASIDE).and_then(|_| satex::cli::cache::background::aside_turn());
    // the pipe satex 0.2.5 left in the main file's place is no text piped in
    #[cfg(target_os = "linux")]
    cli.file.iter().for_each(|file| satex::cli::warm::reclaim(file));
    // `-f -`, `/dev/stdin`, `<(…)`, a named pipe: a text piped in, read once, its folder the current one
    let stream = cli.file.clone().filter(|f| is_stream(f) && cli.command.as_ref().is_some_and(Command::needs_source));
    if stream.is_some() {
        cli.file = None;
    }
    // A package given as a folder or an archive is analyzed as itself: `lint` checks each of its sources,
    // documented sources and documents, any other command the one that stands for it. Its files stand
    // on the search path ahead of the distribution. A pipe is neither: opening one waits for its writer, and
    // reading it takes the text from the run.
    if let Some(file) = cli.file.clone().filter(|f| f.is_dir() || f.is_file())
        && cli.command.as_ref().is_some_and(Command::needs_source)
    {
        let (cfg, _) = configure_at(&cli, Some(file.as_path()), None)?;
        if let Some(package) = satex::project::archive::open(&file, &cfg)? {
            if !file.is_dir() && matches!(cli.command, Some(Command::Lint { fix: true, .. })) {
                return Err(format!("{}: --fix does not write into an archive. Unpack it first", file.display()));
            }
            cli.set.extend(satex::project::archive::settings(&package));
            let every = matches!(cli.command, Some(Command::Lint { .. }));
            let roots = package.roots.into_iter().take(if every { usize::MAX } else { 1 }).collect();
            cli.file = None;
            return run_roots(&mut cli, roots, false);
        }
    }
    // `cache build ./pkg` and `cache build pkg.tar.gz`: a package no installation has, by the names a document loads it under
    if let Some(Command::Cache { action: Some(CacheAction::Build { packages, .. }) }) = &mut cli.command {
        let given = std::mem::take(packages);
        let (mut names, mut set) = (Vec::new(), Vec::new());
        for name in given {
            let path = Path::new(&name);
            if !name.contains(['/', '\\']) && !path.is_file() {
                names.push(name);
                continue;
            }
            let path = std::path::absolute(path).map_err(|e| format!("{name}: {e}"))?;
            let (cfg, _) = configure_at(&cli, Some(path.as_path()), None)?;
            let package = satex::project::archive::open(&path, &cfg)?
                .ok_or_else(|| format!("{name}: no folder and no archive of a package"))?;
            set.extend(satex::project::archive::settings(&package));
            names.extend(package.loadable());
        }
        cli.set.extend(set);
        if let Some(Command::Cache { action: Some(CacheAction::Build { packages, .. }) }) = &mut cli.command {
            *packages = names;
        }
    }
    // `explain` and `scope` without a document run the smallest LaTeX
    // document, so the kernel and class still define `\section` and the like.
    let explaining = matches!(cli.command, Some(Command::Explain { .. } | Command::Scope { .. }));
    // `satex cache` reports the kernel and caches, never a project's documents or stdin
    let caching = matches!(cli.command, Some(Command::Cache { .. }));
    let named_stdin = stream.is_some();
    let reads_input = cli.file.is_none() && !caching && cli.command().needs_source();
    let here = std::env::current_dir().unwrap_or_default();
    // A document piped in, read once. Empty stdin (`</dev/null`) is nothing piped. Unnamed, stdin is
    // read only where no root document is: an editor's or CI's open pipe never holds a project's run.
    let found = (reads_input && !named_stdin).then(|| scan(&cli, &here, false));
    let unnamed = !satex::util::progress::terminal(io::stdin()) && found.as_ref().is_some_and(|f| f.roots().is_empty());
    let piped = match reads_input && (named_stdin || unnamed) {
        true => Some(match &stream {
            Some(path) if path != Path::new("-") => satex::util::open_given(path)
                .map_err(|e| e.to_string())
                .and_then(|file| all_of(file, cfg_file_limit(&cli)?))
                .map(satex::engine::source::read_piped)
                .map_err(|e| format!("{}: {e}", path.display()))?,
            _ => read_stdin(cfg_file_limit(&cli)?)?,
        })
        .filter(|text| named_stdin || !text.trim().is_empty()),
        false => None,
    };
    if reads_input && piped.is_none() {
        let roots = input_for(found.unwrap_or_else(|| scan(&cli, &here, false)), &here, explaining)?;
        return run_roots(&mut cli, roots, explaining);
    }
    // `satex cache` without a document: the smallest LaTeX document, for the kernel
    let smallest = explaining || (caching && cli.file.is_none());
    run_on(&mut cli, None, smallest, piped, false)
}

/// `satex lint geometry`: where no file is so named, the installation's package or class of that name is read.
fn installed_by_name(cli: &mut Cli) -> Result<(), String> {
    let Some(path) = cli.file.clone().filter(|p| !p.exists() && p.components().count() == 1 && !is_stream(p)) else {
        return Ok(());
    };
    let name = path.to_string_lossy().into_owned();
    let names = match path.extension() {
        Some(_) => vec![name.clone()],
        None => vec![package_file(&name), class_file(&name)],
    };
    let trees = satex::caches::distribution::discover(&configure(cli, None)?.0.distribution_request());
    let Some(found) = names.iter().find_map(|n| trees.get(n)) else {
        // any other ending names a file of this folder, which is reported as missing
        if path.extension().is_some() && !path.is_load_file() {
            return Ok(());
        }
        return Err(format!(
            "{name}: no file here, and no package or class of the installation. `lint` takes a .tex file, a folder \
             or archive of a package, or the name of an installed package or class"
        ));
    };
    if matches!(cli.command, Some(Command::Lint { fix: true, .. })) {
        return Err(format!("{}: --fix does not write into the installation", found.display()));
    }
    satex::util::progress::message(format_args!("satex: {name} is {}", name_of(&found)));
    cli.file = Some(found);
    Ok(())
}

/// Whether `-f path` names a stream, not a document with a folder of its own: `-`, a standard input
/// or descriptor path (a redirect makes it look like a file), a pipe or device.
fn is_stream(path: &Path) -> bool {
    path == Path::new("-")
        || path == Path::new("/dev/stdin")
        || path.starts_with("/dev/fd")
        || path.starts_with("/proc/self/fd")
        || std::fs::metadata(path).is_ok_and(|m| !m.is_file() && !m.is_dir())
}

/// Whether a word of the command line is a file or folder meant as the input: one spelled as a path, or a
/// file with an extension (a name a query takes has none that is also a file here). A switch or command name that happens to name a folder is not: on Windows `\a` is one too.
fn names_an_input(path: &Path) -> bool {
    if path.to_string_lossy().starts_with('\\') && !path.to_string_lossy().starts_with("\\\\") {
        return false;
    }
    (path.components().count() > 1 && path.exists()) || (path.extension().is_some() && path.is_file())
}

/// `path` as satex names it in a line of its own.
fn name_of(path: &Path) -> String {
    satex::util::one_line(&path.display().to_string())
}

/// The command on each of `roots`: one root runs as `-f` would name it.
fn run_roots(cli: &mut Cli, roots: Vec<PathBuf>, explaining: bool) -> Result<(), String> {
    if roots.len() < 2 {
        return run_on(cli, roots.into_iter().next(), explaining, None, false);
    }
    // One document (JSON, SARIF, a table with its header) per run: several roots would concatenate them.
    if !cli.format.concatenates() {
        let names: Vec<String> = roots.iter().map(|p| name_of(p)).collect();
        return Err(format!("{} are each a root: name one with -f", names.join(", ")));
    }
    // Several roots: each its own run, in turn; one that fails stops none of the others.
    let mut failed = Vec::new();
    for root in roots {
        anstream::eprintln!("{}", render::report(&format!("satex: root {}", name_of(&root))));
        if let Err(why) = run_on(cli, Some(root.clone()), explaining, None, false) {
            satex::util::progress::message(format_args!("satex: {}: {why}", name_of(&root)));
            failed.push(name_of(&root));
        }
    }
    match failed.is_empty() {
        true => Ok(()),
        false => Err(format!("the run failed on {}", failed.join(", "))),
    }
}

/// The document an input file `path` is read through: none for a document, a literate source
/// (`.dtx`, `.ins`), or a file no project document names.
fn root_of_input(cli: &Cli, path: &std::path::Path, text: &str) -> Option<PathBuf> {
    use satex::plugins::discovery;
    let own = satex::project::literate::Literate::of(path).is_some() || path.is_load_file();
    if own || discovery::is_document(text) {
        return None;
    }
    let dir = satex::project::paths::dir_of(path);
    // a chapter in `chapters/` is named by the document above it: its folder, then up to two
    // folders up, never past a repository's top
    let folders =
        dir.ancestors().take(3).scan(false, |top, d| (!std::mem::replace(top, d.join(".git").exists())).then_some(d));
    // a document above names the chapter by its path from there (`chapters/intro`), not by its name alone
    let spelled = |root: &PathBuf| {
        let full = |p: &std::path::Path| {
            std::fs::canonicalize(if p.as_os_str().is_empty() { std::path::Path::new(".") } else { p }).ok()
        };
        let (from, at) = (full(&satex::project::paths::dir_of(root)), full(path));
        let rel = from.zip(at).and_then(|(from, at)| {
            at.strip_prefix(from).ok().map(|r| r.with_extension("").to_string_lossy().replace('\\', "/"))
        });
        rel.is_some_and(|r| satex::util::read_to_string(root).is_ok_and(|t| t.contains(&r)))
    };
    let roots = |(k, d): (usize, &std::path::Path)| match k {
        // of several naming it, one that spells its path comes first: a copy of the project in a folder below reads its own
        0 => {
            let mut roots = scan(cli, d, false).naming_roots(path);
            roots.sort_by_key(|root| !spelled(root));
            roots
        }
        _ => scan(cli, d, true).naming_roots(path).into_iter().filter(spelled).collect(),
    };
    let named = || folders.enumerate().map(roots).find(|r| !r.is_empty())?.into_iter().next();
    discovery::declared_root(path, text).or_else(named).filter(|root| !satex::project::paths::same_file(root, path))
}

/// Whether the run read the file at `path`.
fn reads(analysis: &Analysis, path: &Path) -> bool {
    analysis.files.iter().any(|f| satex::project::paths::same_file(Path::new(&f.path), path))
}

/// `root`'s `text` with `part` added to its `\\includeonly` list, spelled from `root`'s folder as
/// `\\include` names it. `None` when no such list is there, or it names the part already.
fn with_part(text: &str, root: &Path, part: &Path) -> Option<String> {
    let dir = std::fs::canonicalize(satex::project::paths::dir_of(root)).ok()?;
    let name = std::fs::canonicalize(part).ok()?.strip_prefix(&dir).ok()?.with_extension("");
    let name = name.to_string_lossy().replace('\\', "/");
    let open = "\\includeonly{";
    let at = (text.match_indices(open).map(|(i, _)| i))
        .find(|&i| !text[..i].rsplit('\n').next().unwrap_or_default().contains('%'))?
        + open.len();
    let list = &text[at..at + text[at..].find('}')?];
    (!list.split(',').any(|p| p.trim() == name)).then(|| format!("{}{name},{}", &text[..at], &text[at..]))
}

/// One run of the command on `file`, on what `cli` names, or on the `piped` text.
/// `alone`: `file` is analyzed as it is, never through a root that names it.
fn run_on(
    cli: &mut Cli,
    file: Option<PathBuf>,
    explaining: bool,
    piped: Option<String>,
    alone: bool,
) -> Result<(), String> {
    cli.file = file.or(cli.file.take());
    let again = piped.clone();
    let mut source = match (piped, cli.file.as_deref()) {
        (Some(text), _) => text,
        _ if !cli.command().needs_source() => String::new(),
        (None, Some(path)) => {
            #[cfg(target_os = "linux")]
            satex::cli::warm::reclaim(path);
            let bytes = satex::project::overlay::read_bytes(path).map_err(|e| format!("{}: {e}", path.display()))?;
            if satex::engine::source::binary(&bytes) {
                return Err(format!("{}: not a text file", path.display()));
            }
            satex::engine::source::read_text(bytes)
        }
        (None, None) => EMPTY_DOCUMENT.to_string(),
    };
    // An input file (no `\\documentclass`) is read through the document that reads it, as the editor
    // reads it: its `% !TeX root` line, else the first root a scan finds naming it. Alone, a chapter
    // reads `\\section` as undefined.
    let mut through = None;
    if let Some(path) = cli.file.clone().filter(|_| cli.command().needs_source() && !alone)
        && let Some(root) = root_of_input(cli, &path, &source)
    {
        satex::util::progress::message(format_args!(
            "satex: {} is read through its root {}",
            name_of(&path),
            name_of(&root)
        ));
        source = satex::project::overlay::read_to_string(&root).map_err(|e| format!("{}: {e}", root.display()))?;
        cli.file = Some(root);
        through = Some(path);
    }
    if let Some(path) = cli.file.as_deref().filter(|_| cli.command().needs_source())
        && let Some(program) = satex::engine::loader::other_program(path)
    {
        return Err(format!("{}: read by {program}, not by TeX: satex does not analyze it", name_of(path)));
    }
    if cli.file.is_none() && explaining && cli.command().needs_source() && source.trim().is_empty() {
        note_minimal_document("nothing was piped in");
        source = EMPTY_DOCUMENT.to_string();
    }
    let injected = match (&cli.inject, &cli.at) {
        (Some(text), Some(at)) => Some(inject(cli, &mut source, text, at)?),
        _ => None,
    };
    if cli.file.is_none() && cli.command().needs_source() {
        satex::project::overlay::set(Path::new(satex::project::overlay::NO_FILE), source.clone());
    }
    // before the settings are read: a trusted folder's may raise a limit
    if let Some(Command::Compile { trust: trust @ true, .. }) = &mut cli.command {
        *trust = false;
        use satex::project::{overlay::NO_FILE, trust};
        let dir = trust::folder(cli.file.as_deref().unwrap_or(Path::new(NO_FILE)));
        trust::remember(&dir).map_err(|e| format!("cannot record the trust: {e}"))?;
    }
    let (mut cfg, _layers) = configure(cli, Some(&source))?;
    if let Some((file, from, to)) = injected {
        cfg.trace_file = file;
        cfg.trace_lines = Some((from.0, to.0));
        (cfg.trace_col, cfg.trace_end_col) = (from.1, to.1);
    }
    // Decoding follows the engine. `Machine::analyze` settles it again once the
    // magic comments are read; `tokens` keeps this one.
    satex::engine::source::set_encoding(satex::plugins::Plugins::sniff_engine(&cfg, &source).encoding());
    #[cfg(feature = "lsp")]
    if let Some(Command::Lsp { port, host, lines, .. }) = &cli.command {
        let again = cli.clone();
        let configure = Box::new(move |at: Option<(&Path, &str)>| match at {
            Some((file, text)) => configure_at(&again, Some(file), Some(text)),
            None => configure(&again, None),
        });
        return satex::cli::lsp::run(&cfg, configure, cli.file.as_deref(), *port, host.as_deref(), *lines);
    }
    if let Some(Command::Tlver { action }) = &cli.command {
        let _ =
            write!(satex::cli::out::stdout(), "{}", satex::cli::tlver::run(action, &cfg).map_err(|e| e.to_string())?);
        return Ok(());
    }
    if cli.command().asks_tlver() {
        let Some(Command::Query { args, filter, .. }) = &cli.command else { unreachable!() };
        let filter = satex::cli::parse_filter(filter.as_deref())?;
        let records: Vec<_> =
            satex::cli::tlver::lookup(&cfg, args)?.into_iter().filter(|r| filter.accepts(r)).collect();
        let text = match cli.format.is_text() {
            true => satex::queries::compat::text(&records),
            false => rendered(&records, cli, cli.link_policy(false)),
        };
        let _ = write!(satex::cli::out::stdout(), "{text}");
        return Ok(());
    }
    if let Some(Command::Clones { paths, installed, against, package, min_tokens, within, all }) = &cli.command {
        cfg.package_clones.min_tokens = min_tokens.unwrap_or(cfg.package_clones.min_tokens);
        cfg.package_clones.within |= within;
        let asked = satex::cli::clones::Asked { paths, installed: *installed, against, packages: package, all: *all };
        let records = satex::cli::clones::run(&asked, &cfg)?;
        let text = match cli.format.is_text() {
            true => render::terminal_safe(&satex::cli::clones::text(&records, &asked, &cfg.package_clones)),
            false => rendered(&records, cli, cli.link_policy(false)),
        };
        let _ = write!(satex::cli::out::stdout(), "{text}");
        return Ok(());
    }
    // First start: may satex prepare caches in the background? Never for
    // `satex cache …`, which does or reports that itself.
    if !matches!(cli.command, Some(Command::Cache { .. })) {
        satex::cli::cache::background::at_start(&cfg, !cli.command().reads_terminal());
    }
    if let Some(Command::Lint { watch: true, output, .. }) = &cli.command {
        let Some(root) = cli.file.clone() else { return Err("`--watch` names a document: use -f FILE".into()) };
        let links = cli.link_policy(satex::util::progress::terminal(io::stdout()));
        let args = satex::cli::watch::Lint {
            command: cli.command(),
            format: cli.format,
            links,
            group: !cli.no_group(),
            outputs: output,
        };
        let code = satex::cli::watch::lint(&root, &args, || configure(cli, Some(&source)));
        satex::cli::out::written()?;
        return match code {
            0 => Ok(()),
            code => std::process::exit(code),
        };
    }
    if let Some(Command::Cache { action }) = &cli.command {
        let mut out = satex::cli::out::stdout();
        let json = cli.format == Format::Json;
        return match action.as_ref().unwrap_or(&CacheAction::Status) {
            CacheAction::Build { packages, refresh, engines, preamble, background } => {
                let engines = engines
                    .iter()
                    .map(|name| {
                        satex::project::config::Engine::from_program(name)
                            .ok_or_else(|| format!("unknown engine `{name}`"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if *background {
                    return satex::cli::cache::background::run(
                        &cfg,
                        &engines,
                        std::env::var_os(satex::cli::cache::background::STARTED_BY_RUN).is_none(),
                        &mut out,
                    );
                }
                satex::cli::cache::build::run(&cfg, *refresh, packages, &engines, preamble.as_deref(), json, &mut out)
            }
            CacheAction::Export { archive, only, without } => {
                satex::cli::cache::export(&cfg, archive, (only, without), json, &mut out)
            }
            CacheAction::Import { archives } => {
                archives.iter().try_for_each(|archive| satex::cli::cache::import(&cfg, archive, json, &mut out))
            }
            CacheAction::Fetch { scheme, url, sha256 } => {
                satex::cli::cache::fetch(&cfg, (url.as_deref(), sha256.as_deref()), *scheme, json, &mut out)
            }
            CacheAction::Clear => satex::cli::cache::clear(&cfg, json, &mut out),
            CacheAction::Prune { size } => satex::cli::cache::prune(&cfg, *size, json, &mut out),
            CacheAction::Verify => satex::cli::cache::verify(&cfg, json, &mut out),
            CacheAction::Stop => satex::cli::cache::stop(&cfg, json, &mut out),
            CacheAction::Show { packages } => satex::cli::cache::show(&cfg, packages, json, &mut out),
            CacheAction::Status => satex::cli::cache::status(&cfg, json, &mut out),
            CacheAction::Tlver { action } => {
                let _ = write!(out, "{}", satex::cli::tlver::run(action, &cfg).map_err(|e| e.to_string())?);
                Ok(())
            }
        };
    }
    if let Some(Command::Query { request: Some(request), .. }) = &cli.command {
        let mut out = satex::cli::out::stdout();
        return satex::cli::query::run_request(request, &cfg, cli.file.as_deref(), &mut out).map(drop);
    }

    satex::analysis::machine::HOT.store(cli.stats, std::sync::atomic::Ordering::Relaxed);
    let started = std::time::Instant::now();
    if cli.command().needs_analysis() {
        if let Some(file) = cli.file.as_deref() {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            satex::util::progress::title(&name, satex::caches::format::times_file(&cfg, file));
            if let Some(why) = satex::caches::format::cold(&cfg) {
                satex::util::progress::cold(why);
            }
        }
        satex::util::progress::phase("reading the project");
    }
    let early = match (cli.command().lints_early() && cli.format.is_text(), cli.file.as_deref()) {
        // what `lint` without `--all` shows: the document's own findings
        (true, Some(file)) => {
            satex::util::progress::phase("checking the text");
            let (_, mut records) = satex::linter::early::lint(&source, file, &cfg);
            records.retain(|r| r["origin"] == "document");
            records
        }
        _ => Vec::new(),
    };
    let links = cli.link_policy(satex::util::progress::terminal(io::stderr()));
    // as the run's findings look, under one line saying they are early
    let listing = move |shown: &[satex::queries::query::Record], early: bool| {
        let which = if early { "early findings" } else { "findings of the lines read so far" };
        let head = render::status(&format!("satex: {which}, to be confirmed by the analysis"));
        render::terminal_safe(&format!("{head}\n{}", render::lint(shown, links, true)))
    };
    // What shows while the run goes on: the early findings, then those it hands on (`stream:`).
    let shown = std::sync::Arc::new(std::sync::Mutex::new(early.clone()));
    // On a terminal the certain findings of the lines read so far join the list. `stream.command_line` hands on all of
    // them, also where nobody watches: there the rules otherwise run once, when the last run of the build has ended.
    let asked = cfg.stream.command_line;
    let watched = satex::util::progress::terminal(io::stderr()) && satex::util::progress::terminal(io::stdout());
    let streams = cli.command().lints_early() && cli.format.is_text() && cfg.stream.enabled && (asked || watched);
    // on a terminal one line counts them and `l` lists them
    let keys = match early.is_empty() && !streams {
        true => None,
        false => satex::util::progress::findings((!early.is_empty()).then(|| render::early_head(&early, &[], 1))),
    };
    if !early.is_empty() && keys.is_none() {
        anstream::eprint!("{}", listing(&early, true));
    }
    // What the last pass found that another one may still change, and the pass that will say.
    let waiting = std::sync::Arc::new(std::sync::Mutex::new((Vec::new(), 1u32)));
    // Takes the findings of a prefix or of a whole pass (`ended`).
    let take = {
        let (shown, waiting, keyed) = (shown.clone(), waiting.clone(), keys.is_some());
        move |analysis: &Analysis, ended: bool| {
            // without the key to open the list, only where asked for
            if !streams || !(keyed || asked) || (ended && !keyed) {
                return;
            }
            let sure = |r: &satex::queries::query::Record| {
                let code = r.get("code").and_then(|c| c.as_str()).unwrap_or_default();
                asked || code.parse().is_ok_and(satex::linter::certain)
            };
            let (found, rest): (Vec<_>, Vec<_>) = satex::linter::lint_prefix(analysis)
                .into_iter()
                .filter(|r| satex::linter::decided(r) && (asked || r["origin"] == "document"))
                .partition(sure);
            let mut shown = satex::util::lock(&shown);
            let mut waiting = satex::util::lock(&waiting);
            let before = shown.len();
            let new = satex::linter::early::add(&mut shown, found);
            if ended {
                let mut all = shown.clone();
                let fresh = satex::linter::early::add(&mut all, rest);
                *waiting = (all.split_off(all.len() - fresh), satex::util::progress::run() + 1);
            } else if new == 0 {
                return;
            }
            match keyed {
                true => {
                    let head = render::early_head(&shown, &waiting.0, waiting.1);
                    satex::util::progress::headline(Some(head));
                }
                false => anstream::eprint!("{}", listing(&shown[before..], false)),
            }
        }
    };
    let take = std::rc::Rc::new(take);
    let stream: satex::analysis::machine::Stream = {
        let take = take.clone();
        Box::new(move |prefix| take(&prefix, false))
    };
    let passed: satex::analysis::machine::Passed = Box::new(move |pass| take(pass, true));
    // A build runs on a sketch, the analysis after it: only where a logged message needs a
    // finding, and no stored explanation of that log has inputs as they are now.
    let mut compiled = None;
    // a `--output` file that could not be written fails the run after the findings are shown
    let mut written: Result<(), String> = Ok(());
    // The checkpoints the run leaves are written after the findings are said.
    let mut deferred = None;
    let analysis = if let Some(Command::Compile { system, incremental, view, watch, tui, no_tui, .. }) = &cli.command {
        let system = if *incremental { Some("satex") } else { system.as_deref() };
        let sketch = Analysis::sketch(&source, &cli.file.iter().cloned().collect::<Vec<_>>(), &cfg, Vec::new());
        let context = Context { analysis: &sketch, source: &source, format: cli.format, links };
        let held = satex::util::progress::hold(satex::cli::board::aside);
        // the full screen: asked for, a watch's, or the default on a capable terminal. A one-shot
        // build closes it with the build; `--tui` and `--watch` keep it until q.
        let screen = !*no_tui && cli.format.is_text() && std::env::var_os(satex::cli::compile::ASIDE).is_none();
        let linger = *tui || *watch;
        if let Some(_screen) = (screen && linger).then(|| satex::cli::board::Screen::open(true)).flatten() {
            let mut out = satex::cli::out::stdout();
            let mut show = |records: &[satex::queries::query::Record]| {
                let _ = write!(out, "{}", render::terminal_safe(&render::lint(records, links, !cli.no_group())));
                let _ = out.flush();
            };
            return satex::cli::compile::watch(&context, system, &mut show, true, *watch);
        }
        // a satex started aside explains the build its starter ran
        let build = match satex::cli::compile::Built::resumed(&context, system) {
            Some(None) => return Ok(()),
            Some(Some(build)) => build,
            None => {
                let (drawn, built) = {
                    let transient = (screen && !linger).then(|| satex::cli::board::Screen::open(false)).flatten();
                    (transient.is_some(), satex::cli::compile::build_only(&context, system, *view))
                };
                if drawn {
                    satex::cli::board::replay();
                }
                built?
            }
        };
        let needed = cfg.compile.explain && build.needs_analysis(cfg.compile.lint);
        // the PDF is there: the analysis is waited for only where asked, else it runs aside
        let analyzed = needed && (cfg.compile.wait || build.is_aside());
        if needed && !analyzed && build.aside() {
            let note = "satex: the analysis explains the messages aside, `satex compile` shows it when done \
                        (compile.wait: true waits for it)";
            anstream::eprintln!("{}", render::report(note));
        }
        compiled = Some((build, analyzed));
        drop(held);
        match analyzed {
            true => Machine::analyze(&source, cli.file.as_deref(), &cfg),
            false => sketch,
        }
    } else if cli.command().needs_analysis() && streams {
        let run = || Machine::analyze_later(&source, cli.file.as_deref(), &cfg);
        let (analysis, later) =
            satex::analysis::machine::passing(passed, || satex::analysis::machine::streaming(stream, run));
        deferred = later;
        analysis
    } else if cli.command().needs_analysis() {
        let (analysis, later) = Machine::analyze_later(&source, cli.file.as_deref(), &cfg);
        deferred = later;
        analysis
    } else {
        Analysis::empty()
    };
    // The key reader and the progress rows end here: what follows may ask on this terminal or run again.
    if let Some(keys) = keys {
        keys.end();
    }
    satex::util::progress::finish();
    // A root counts only for what its run read: one whose text merely spells the file (a comment,
    // another folder's file of that name) would report its own findings for the file's.
    if let Some(path) = through.filter(|p| {
        cli.command().needs_analysis() && !matches!(cli.command, Some(Command::Compile { .. })) && !reads(&analysis, p)
    }) {
        let root = cli.file.clone().unwrap_or_else(|| path.clone());
        // a part `\includeonly` leaves out is read as the root reads it once listed there
        if let Some(text) = with_part(&source, &root, &path) {
            satex::util::progress::message(format_args!(
                "satex: {} leaves out {}: read as if its \\includeonly listed it",
                name_of(&root),
                name_of(&path)
            ));
            satex::project::overlay::set(&root, text);
            return run_on(cli, Some(path), explaining, None, false);
        }
        satex::util::progress::message(format_args!(
            "satex: {} does not read {}: it is analyzed alone",
            name_of(&root),
            name_of(&path)
        ));
        return run_on(cli, Some(path), explaining, None, true);
    }
    // Packages the run lacked and may now have: the answer is the next run's.
    #[cfg(feature = "lsp")]
    if cli.command().needs_analysis() && satex::cli::missing::after(&analysis, &cfg, !cli.command().reads_terminal()) {
        return run_on(cli, None, explaining, again, alone);
    }
    // The process ends with it: its memory goes back as a whole, not name by name.
    let analysis = std::mem::ManuallyDrop::new(analysis);
    if cli.stats || cfg.verbose >= 1 {
        for line in analysis.cache_report() {
            anstream::eprintln!("{}", render::report(&format!("satex: {line}")));
        }
    }
    log_gaps(&analysis, &cfg);
    // one line on the package caches, not one per package (`-v` lists them)
    // the document's own cache is no package cache
    let packages = || analysis.package_caches.iter().filter(|(name, ..)| name != "document");
    let built = packages().filter(|(.., state)| state.ends_with("stored")).count();
    let reused = packages().filter(|(.., state)| satex::analysis::machine::cache_served(state)).count();
    // every command that analyzes a document says it, `satex cache` lists the caches itself
    let analyzed = cli.command().needs_analysis() && !matches!(cli.command, Some(Command::Cache { .. }));
    if built + reused > 0 && cli.format.is_text() && analyzed {
        let fresh =
            if built > 0 { format!(", {built} built (one-time, the next run reuses them)") } else { String::new() };
        anstream::eprintln!("{}", render::report(&format!("satex: package caches: {reused} reused{fresh}")));
    } else if analyzed
        && cli.format.is_text()
        && analysis
            .package_caches
            .iter()
            .any(|(name, .., state)| name == "document" && satex::analysis::machine::cache_served(state))
    {
        anstream::eprintln!(
            "{}",
            render::report("satex: package caches: none needed, the document is unchanged since its stored run")
        );
    }
    for note in analysis.limit_notes() {
        anstream::eprintln!("{}", render::report(&format!("satex: {note}")));
    }
    // What the run could not follow reads as a note on the answer, so it goes
    // after it.
    let unfollowed = match cfg.gaps.report && cli.format.is_text() {
        true => render::gaps(&analysis),
        false => String::new(),
    };
    let links = cli.link_policy(satex::util::progress::terminal(io::stdout()));
    let context = Context { analysis: &analysis, source: &source, format: cli.format, links };
    let mut out = satex::cli::out::stdout();
    if analyzed {
        satex::util::progress::phase("checking the rules");
    }
    let mut output = match compiled {
        Some((built, analyzed)) => {
            // the build's verdict is the run's: a failed build exits non-zero and says so
            if let Some(why) = built.failed() {
                written = Err(format!("the build failed ({why})"));
            }
            satex::cli::compile::explained(built, &analysis, analyzed)
        }
        #[cfg(feature = "lsp")]
        None if matches!(cli.command, Some(Command::Updates)) => satex::cli::updates::run(&analysis, &cfg)?,
        // the text form ends with the environment: the JSON object gets it as a key
        None if matches!(cli.command, Some(Command::Summary { .. })) && cli.format == Format::Json => {
            let mut buf = Vec::new();
            let output = cli.command().run(&context, &mut buf)?;
            let mut summary: serde_json::Value = serde_json::from_slice(&buf).map_err(|e| e.to_string())?;
            let project = project_of(cli, &cfg);
            summary["environment"] = environment_json(&cfg, &project);
            let _ = write!(out, "{}", satex::cli::json_text(&summary)?);
            output
        }
        None => cli.command().run(&context, &mut out)?,
    };
    satex::util::progress::finish();
    let mut fixed = None;
    // what `--fix` left is judged by the run of the fixed text
    let mut after = None;
    if let Output::Fixed { remaining, summary, changed } = output {
        if changed && let Some(path) = cli.file.as_deref() {
            let text = satex::project::overlay::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            after = Some(std::mem::ManuallyDrop::new(Machine::analyze(&text, Some(path), &cfg)));
        }
        fixed = Some(summary);
        output = Output::Lint(remaining);
    }
    let judged: &Analysis = after.as_deref().unwrap_or(&analysis);
    if matches!(cli.command, Some(Command::Summary { .. })) && cli.format.is_text() {
        let project = project_of(cli, &cfg);
        let _ = write!(out, "{}", environment_text(&cfg, &project));
    }
    // `lint` already says what the analysis could not follow, in its own shape;
    // the generic footer would repeat it.
    let owns_gaps = (cli.format.is_text() && matches!(output, Output::Lint(_)))
        || cli.command().fixes()
        || cli.command().reports_gaps();
    let text = cli.format.is_text() && !cli.command().writes_document();
    // the early findings' fate is detail: their line and `l` cover them
    let verdict = match &output {
        Output::Lint(records) if cfg.verbose >= 1 => satex::linter::early::verdict(&early, records, &analysis),
        _ => None,
    };
    // never contradicted silently: what showed while the run went on and its end does not make
    let unchecked = if let Output::Lint(records) = &output { render::unchecked(records) } else { 0 };
    if let Output::Lint(records) = &output {
        let streamed = satex::util::lock(&shown)[early.len()..].to_vec();
        let back = satex::linter::early::taken_back(&streamed, records, &analysis);
        if !back.is_empty() {
            let places: Vec<String> =
                back.iter().map(|r| satex::linter::early::line(r).replacen("early ", "", 1)).collect();
            let note = format!(
                "satex: of {} findings shown while the run went on, its end took back {}: {}",
                streamed.len(),
                back.len(),
                places.join(", ")
            );
            anstream::eprintln!("{}", render::report(&note));
        }
    }
    // an early finding the run could not check stays in the full list
    if let Output::Lint(records) = &mut output {
        let open: Vec<_> = satex::linter::early::unchecked(&early, records, &analysis).into_iter().cloned().collect();
        records.extend(open);
    }
    if let (Output::Lint(records), Some(Command::Lint { output: files, .. })) = (&output, &cli.command) {
        written = satex::cli::watch::write_outputs(files, records, judged, !cli.no_group());
    }
    let end = match &output {
        Output::Lint(records) if text && written.is_ok() => render::lint_end(judged, records),
        _ => String::new(),
    };
    // `lint` is a check: what `lints.fail-on` names fails the run after the findings are shown
    if let (Output::Lint(records), Some(Command::Lint { fail_on, .. })) = (&output, &cli.command)
        && written.is_ok()
        && let Some(why) = satex::cli::lint::failure(records, judged, fail_on.unwrap_or(cfg.lints.fail_on))
    {
        written = Err(why);
    }
    // on a terminal the findings' summary and the verdict are one line
    let tidy = |body: String| match end.is_empty() || !satex::util::progress::terminal(io::stdout()) {
        true => body,
        false => body.trim_end_matches('\n').to_string(),
    };
    // an empty table prints nothing: said beside it, so a pipe still reads no line
    let empty = match (&output, &cli.command) {
        (Output::Records(r), Some(Command::Query { name: Some(name), .. })) if r.is_empty() => Some(name.as_str()),
        (Output::Records(r), Some(command)) if r.is_empty() => command.empty_name(),
        _ => None,
    };
    if let Some(name) = empty {
        let why = match &cli.command {
            Some(Command::Trace { filter, .. }) => {
                format!(": {}", satex::cli::query::no_steps(&analysis, &cfg, &source, filter.is_some()))
            }
            _ => format!(": {}", satex::queries::query::Query::parse(name).map_or("none found", |q| q.none())),
        };
        anstream::eprintln!("{}", render::report(&format!("satex: `{name}` has no results{why}")));
    }
    // a terminal shows the first screens of a long answer, a pipe all of it
    let long = text
        && satex::util::progress::terminal(io::stdout())
        && matches!(&cli.command, Some(Command::Query { all: false, .. } | Command::Scope { all: false, .. }));
    let output = match output {
        Output::Records(records) if long => render::first_screens(records, None),
        Output::Partial(records, hint) if long => render::first_screens(records, Some(hint)),
        other => other,
    };
    let (body, hint) = match output {
        Output::Done | Output::Fixed { .. } => (String::new(), None),
        // `compat`'s columns are the releases: no column list of the generic table knows them
        Output::Records(records)
            if text
                && matches!(&cli.command, Some(Command::Query { name: Some(n), .. }) if n == "compat" || n == "tlver") =>
        {
            (satex::queries::compat::text(&records), None)
        }
        Output::Records(records) => (rendered_owned(records, cli, links), None),
        Output::Partial(records, hint) => (rendered_owned(records, cli, links), Some(hint)),
        Output::Detail(records) if text => (render::fields(&records, links), None),
        Output::DetailPartial(records, hint) if text => (render::fields(&records, links), Some(hint)),
        // after `--fix`, the summary says what was done: no `no findings` above it
        Output::Lint(records) if text => {
            let listed = match &fixed {
                Some(_) if records.is_empty() => String::new(),
                _ => render::lint(&records, links, !cli.no_group()),
            };
            let done = fixed.as_deref().map(|s| format!("{}\n", render::label(s))).unwrap_or_default();
            (tidy(listed + &done), None)
        }
        Output::Detail(records) | Output::Lint(records) => (rendered_owned(records, cli, links), None),
        Output::DetailPartial(records, hint) => (rendered_owned(records, cli, links), Some(hint)),
    };
    // JSON escapes what text would print raw.
    // on a terminal the summary line (the last of body and end) breaks at words under its margin
    let (body, end) = match !end.is_empty() && satex::util::progress::terminal(io::stdout()) {
        true => {
            let all = format!("{body}{end}");
            let (head, last) = all.trim_end_matches('\n').rsplit_once('\n').unwrap_or(("", all.trim_end_matches('\n')));
            let wrapped = satex::util::progress::wrap(last, satex::util::progress::columns().saturating_sub(1), "    ");
            (format!("{head}{}{wrapped}\n", if head.is_empty() { "" } else { "\n" }), String::new())
        }
        false => (body, end),
    };
    let _ = write!(out, "{}{}", safe_for(text, &body), safe_for(text, &end));
    // a JSON document ends its line, and stands whole before anything goes to stderr
    if !text && !body.is_empty() && !body.ends_with('\n') {
        let _ = writeln!(out);
    }
    let _ = out.flush();
    if let Some(summary) = fixed.filter(|_| !text) {
        anstream::eprintln!("{summary}");
    }
    if let Some(verdict) = verdict {
        let _ = out.flush();
        anstream::eprintln!("{}", render::report(&format!("satex: {verdict}")));
    }
    // stdout stays what a program reads: outside text the hint goes to stderr
    if let Some(hint) = hint {
        match text {
            true => drop(writeln!(out, "{}", safe_for(text, &render::footer(&hint)))),
            false => anstream::eprintln!("{}", render::report(&format!("satex: {hint}"))),
        }
    }
    match cli.command().writes_document() {
        _ if owns_gaps => {}
        true => anstream::eprint!("{unfollowed}"),
        false => drop(write!(out, "{}", safe_for(text, &unfollowed))),
    }
    if let Some(later) = deferred.take() {
        let _ = out.flush();
        later.store();
    }
    // After the command, so that the phases it ran are in the table.
    if cfg.timings {
        let _ = out.flush();
        anstream::eprint!(
            "{}",
            render::terminal_safe(&render::timings(
                &analysis,
                cli.link_policy(satex::util::progress::terminal(io::stderr()))
            ))
        );
    }
    if cli.stats {
        let _ = out.flush();
        anstream::eprintln!("{}", render::report(&analysis.stats(started.elapsed())));
        // `-vvvv` shows every line, for grouping by file.
        let hot = analysis.hotspots(if cli.verbose >= 4 { usize::MAX } else { 10 });
        if hot.is_empty() {
            let why = "satex: no hot steps or paths: this run was served from the stored run, which counted none (`--set cache.document=false` counts)";
            anstream::eprintln!("{}", render::report(why));
        }
        for line in hot {
            anstream::eprintln!("{}", render::report(&line));
        }
    }
    if cli.stats_json {
        let _ = out.flush();
        anstream::eprintln!("{}", render::stats_json(&analysis, started.elapsed(), unchecked));
    }
    // a satex started aside has its starter's arguments, and the starter watches
    if let Some(Command::Compile { system, incremental, watch: true, .. }) = &cli.command
        && std::env::var_os(satex::cli::compile::ASIDE).is_none()
    {
        let system = if *incremental { Some("satex") } else { system.as_deref() };
        let group = !cli.no_group();
        let mut show = |records: &[satex::queries::query::Record]| {
            let body = match text {
                true => render::lint(records, links, group),
                false => rendered(records, cli, links),
            };
            let _ = write!(out, "{}", safe_for(text, &body));
            let _ = out.flush();
        };
        let _held = satex::util::progress::hold(satex::cli::board::aside);
        satex::cli::compile::watch(&context, system, &mut show, false, true)?;
    }
    written
}

/// The profile in force: `--profile`, else `profile:` from the discovered
/// `satex.yaml` layers, else [`satex::project::config::Profile::detect`] on
/// `source`. Before a source is read (`--version`), it sniffs `cli.file`.
fn resolve_profile(
    cli: &Cli,
    file: Option<&Path>,
    cfg: &Config,
    source: Option<&str>,
) -> Result<satex::project::config::Profile, String> {
    use satex::project::config::Profile;
    if let Some(name) = &cli.profile {
        return Profile::parse(name)
            .ok_or_else(|| format!("unknown profile `{name}`. Try document, package, class, literate, test or plain"));
    }
    if let Some(profile) = cfg.profile {
        return Ok(profile);
    }
    // `cache build` analyzes the documents it writes itself: a class and
    // its packages, never plain TeX. `lsp` serves LaTeX documents and reads
    // no source up front.
    if file.is_none() && matches!(cli.command, Some(Command::Cache { .. } | Command::Lsp { .. })) {
        return Ok(Profile::Document);
    }
    let owned;
    let text = match source.filter(|s| !s.is_empty()) {
        Some(text) => text,
        None => {
            owned = file.and_then(|p| satex::project::overlay::read_to_string(p).ok()).unwrap_or_default();
            &owned
        }
    };
    Ok(Profile::detect(file, text))
}

/// `cfg`, and the files merged into it in order: built-in defaults, the global
/// config, every `satex.yaml` from the filesystem root down to the document's
/// directory, the profile's block, then `--config`. `--no-config` skips the
/// files. `--set` is applied by the caller, so it is never listed.
fn configure(cli: &Cli, source: Option<&str>) -> Result<(Config, Vec<PathBuf>), String> {
    let asked = requested(cli)?;
    configure_at(cli, asked.as_deref().or(cli.file.as_deref()), source)
}

/// `compile.trust` where `--config` or `--set` may say it: it holds from the first project file on. What is wrong with
/// either is told when they are merged. A `--trust` not recorded yet counts too: the document is still looked for.
fn trust(cli: &Cli) -> Option<bool> {
    if matches!(cli.command, Some(Command::Compile { trust: true, .. })) {
        return Some(true);
    }
    let sets = || cli.set.iter().filter_map(|s| s.split_once('=')).filter(|(key, _)| key.trim().starts_with("compile"));
    if cli.config.is_none() && sets().next().is_none() {
        return None;
    }
    let mut own = Config::own();
    let _ = cli.config.as_deref().map(|path| own.merge(path));
    sets().for_each(|(key, value)| _ = own.set(key.trim(), value));
    Some(own.compile.trust)
}

/// The settings of the files and flags for the folder `dir`, and the files: `--no-config` or its
/// discovered layers, the block of the profile `profile` picks, `--config`, `--set`.
fn layered(
    cli: &Cli,
    dir: &Path,
    profile: impl FnOnce(&Config) -> Result<Option<satex::project::config::Profile>, String>,
) -> Result<(Config, Vec<PathBuf>), String> {
    if cli.no_config && cli.config.is_some() {
        return Err("`--no-config` and `--config` contradict each other".into());
    }
    let (mut cfg, mut layers) =
        if cli.no_config { (Config::default(), Vec::new()) } else { Config::discover_trusting(dir, trust(cli)) };
    if let Some(profile) = profile(&cfg)? {
        cfg.apply_profile(profile)?;
    }
    if let Some(path) = &cli.config {
        cfg.merge(path)?;
        layers.push(path.clone());
    }
    for assignment in &cli.set {
        let (path, value) =
            assignment.split_once('=').ok_or_else(|| format!("--set {assignment}: expected PATH=VALUE"))?;
        cfg.set(path.trim(), value)?;
    }
    Ok((cfg, layers))
}

/// The documents in and below `dir` (`top`: in it alone), found under the settings the command
/// line gives that folder, as a run on one of them reads them. Settings it cannot read are told by that run.
fn scan(cli: &Cli, dir: &Path, top: bool) -> satex::plugins::discovery::Discovery {
    #[cfg(target_os = "linux")]
    satex::cli::warm::reclaim_all(dir);
    let cfg = layered(cli, dir, |_| Ok(None)).map_or_else(|_| Config::default(), |(cfg, _)| cfg);
    let found = satex::plugins::discovery::scan_in(dir, &cfg, top);
    if let [first, rest @ ..] = found.not_searched.as_slice() {
        let more = rest.len();
        eprintln!("satex: not searched below `project.depth`: {} and {more} more folders", first.display());
    }
    found
}

/// [`configure`] for another document than the command line's: the language server's roots.
fn configure_at(cli: &Cli, file: Option<&Path>, source: Option<&str>) -> Result<(Config, Vec<PathBuf>), String> {
    let profile = |cfg: &Config| resolve_profile(cli, file, cfg, source).map(Some);
    let (mut cfg, layers) = layered(cli, &base_dir(file), profile)?;
    if let Some(range) = cli.command.as_ref().and_then(Command::texlive) {
        cfg.texlive.restrict(range)?;
    }
    let asked = |cfg: &mut Config| {
        cfg.load.packages &= !cli.no_packages;
        cfg.load.classes &= !cli.no_classes;
        cfg.limits.memory = cli.max_memory.unwrap_or(cfg.limits.memory);
        cfg.limits.threads = cli.threads.unwrap_or(cfg.limits.threads);
        cfg.limits.steps = cli.max_steps.unwrap_or(cfg.limits.steps);
        Ok(())
    };
    cfg.both(asked)?;
    asked(&mut cfg)?;
    cfg.verbose = cli.verbose;
    cfg.trace |= cli.command.as_ref().is_some_and(Command::wants_trace);
    if let Some(Command::Trace { lines, steps, from, to, include_internal, interactive, state, .. }) = &cli.command {
        // the stepper's screen shows the state, its line mode counts the steps it hides
        #[cfg(not(target_os = "emscripten"))]
        let screen = *interactive && satex::cli::stepper::wanted();
        #[cfg(target_os = "emscripten")]
        let screen = false;
        cfg.trace_document_only = !include_internal && (!interactive || screen);
        cfg.trace_state |= *state || screen;
        cfg.trace_file = satex::cli::trace_file(&[from.as_deref(), to.as_deref(), lines.as_deref()])?;
        if let Some(from) = from {
            let line;
            (line, cfg.trace_col) = satex::cli::parse_position(satex::cli::split_file(from).1, 0)?;
            cfg.trace_lines = Some((line, u32::MAX));
        }
        if let Some(to) = to {
            let line;
            (line, cfg.trace_end_col) = satex::cli::parse_position(satex::cli::split_file(to).1, cfg.trace_end_col)?;
            cfg.trace_lines = Some((cfg.trace_lines.map_or(0, |(a, _)| a), line));
        }
        if lines.is_some() {
            cfg.trace_lines = lines
                .as_deref()
                .map(|l| range(satex::cli::split_file(l).1))
                .transpose()?
                .map(|(a, b)| (a.min(u32::MAX.into()) as u32, b.min(u32::MAX.into()) as u32));
        }
        cfg.trace_steps = steps.as_deref().map(range).transpose()?;
    }
    cfg.record_arguments |= cli.command.as_ref().is_some_and(Command::wants_arguments);
    cfg.timings |= cli.timings;
    if let Some(command) = &cli.command {
        cfg.opaque_conditionals.extend(command.opaque_conditionals());
    }
    // below what the kernel needs, an allocation fails and Rust aborts: ask for more instead
    let least = bytesize::ByteSize::mib(48);
    if cfg.limits.memory.as_u64() > 0 && cfg.limits.memory < least {
        return Err(format!(
            "limits.memory = {} is too small to run: at least {}, or 0 for no limit",
            cfg.limits.memory.display().iec(),
            least.display().iec()
        ));
    }
    satex::analysis::budget::set_limit(cfg.limits.memory.as_u64());
    satex::analysis::budget::keep_freed(cfg.keep_freed && !cli.command.as_ref().is_some_and(Command::idles));
    satex::analysis::budget::whole_process(true);
    satex::util::set_longest(cfg.limits.file.as_u64());
    satex::project::paths::set_search_entries(cfg.limits.search_entries);
    if cli.command.as_ref().is_some_and(Command::ends_at_limits) {
        satex::analysis::budget::hold(cfg.limits.seconds);
    }
    Ok((cfg, layers))
}

/// Every plugin kind this build offers and what it can detect, shared by the
/// text and json forms of `satex --version`.
fn plugin_rows() -> Vec<(satex::plugins::Kind, Vec<String>)> {
    use satex::cli::format::Format as OutputFormat;
    use satex::plugins::{Kind, Output, Platform, Provider, tool::Tool};
    vec![
        (Kind::Provider, Provider::ALL.iter().map(|p| p.as_str().to_string()).collect()),
        (Kind::Platform, Platform::ALL.iter().map(|p| p.as_str().to_string()).collect()),
        (Kind::Engine, satex::project::config::Engine::ALL.iter().map(|e| e.as_str().to_string()).collect()),
        (Kind::Kernel, satex::plugins::Kernel::ALL.iter().map(|k| k.as_str().to_string()).collect()),
        (Kind::Output, Output::ALL.iter().map(|o| o.as_str().to_string()).collect()),
        (
            Kind::BuildSystem,
            satex::plugins::build::BuildSystem::ALL
                .iter()
                .map(|b| b.as_str())
                .chain(["l3build"])
                .map(String::from)
                .collect(),
        ),
        (Kind::Tool, Tool::all().map(|t| t.as_str().to_string()).collect()),
        (Kind::Magic, ["% !TeX", "% !BIB", "% arara:"].iter().map(|m| m.to_string()).collect()),
        (Kind::Format, OutputFormat::ALL.iter().map(|f| f.as_str().to_string()).collect()),
        (Kind::Preload, ["%& line", "-fmt=", "configured"].iter().map(|m| m.to_string()).collect()),
        (Kind::Depp, vec!["depp".to_string(), "DEPENDS.txt".to_string()]),
    ]
}

fn discovery_list(cfg: &Config) -> Vec<String> {
    if cfg.plugins.discovery {
        satex::plugins::Discovery::honors().iter().map(|s| s.to_string()).collect()
    } else {
        Vec::new()
    }
}

/// TEXINPUTS and the other kpathsea search-path variables, resolved for
/// `cfg`/`project` against the current directory.
fn effective_paths(
    cfg: &Config,
    project: &satex::project::build_files::Project,
) -> Vec<satex::project::paths::Effective> {
    satex::project::paths::effective_all(project, &cfg.paths, &project.root)
}

/// What TeX installation `cfg` resolves to here, without indexing its files:
/// "no installation" when nothing was found (`texmf.kpsewhich: false` and
/// `texmf.fallback: false` simulate that on a machine that has one), or
/// how many trees and by what means otherwise.
fn installation_summary(cfg: &Config, project: &satex::project::build_files::Project) -> String {
    let mut request = cfg.distribution_request();
    request.kpse_env = satex::project::paths::env_vars(&effective_paths(cfg, project));
    if satex::caches::distribution::locate(&request).0.is_empty() {
        return "no installation".to_string();
    }
    // as `satex query project` and `lint -v` say it
    satex::caches::distribution::discover(&request).distribution.describe()
}

/// What `satex --version` prints: the build, the plugins it can use, and the
/// profile, TeX installation and search paths this directory gives it.
fn environment_text(cfg: &Config, project: &satex::project::build_files::Project) -> String {
    let mut out = String::new();
    let row = |out: &mut String, name: &str, value: &str| {
        let _ = writeln!(out, "  {}  {}", render::label(&format!("{name:12}")), value);
    };
    let _ = writeln!(out, "\n{}", render::heading("environment"));
    row(&mut out, "profile", cfg.profile.map(satex::project::config::Profile::as_str).unwrap_or("document"));
    row(&mut out, "installation", &installation_summary(cfg, project));
    let mut unset = Vec::new();
    for effective in effective_paths(cfg, project) {
        if effective.raw.is_empty() {
            unset.push(effective.variable);
            continue;
        }
        let dirs = effective.dirs.len();
        let value = format!(
            "{} ({}, {dirs} {})",
            effective.raw,
            effective.source.as_str(),
            if dirs == 1 { "dir" } else { "dirs" }
        );
        row(&mut out, effective.variable, &value);
    }
    if let Some(output) = satex::project::paths::output_dir(project, &cfg.paths.output_directory, &project.root) {
        row(&mut out, "output dir", &format!("{} ({})", output.raw, output.source.as_str()));
    }
    if !unset.is_empty() {
        row(&mut out, "not set", &unset.join(", "));
    }
    out
}

fn overview_text(cfg: &Config, layers: &[PathBuf]) -> String {
    let names = |items: &[String]| items.join(", ");
    let commit = match env!("SATEX_COMMIT") {
        "" => String::new(),
        commit => format!(" ({commit})"),
    };
    let rows = plugin_rows();
    let total: usize = rows.iter().map(|(_, items)| items.len()).sum();
    let mut out = format!(
        "satex {}{commit}, built {}\n{}\n\n{}\n",
        env!("CARGO_PKG_VERSION"),
        env!("SATEX_BUILD_TIME"),
        env!("CARGO_PKG_REPOSITORY"),
        render::heading(&format!("plugins: {total} in {} kinds", rows.len()))
    );
    let width = rows.iter().map(|(kind, _)| kind.as_str().len()).max().unwrap_or(0);
    for (kind, items) in rows {
        let padded = format!("{:width$}", kind.as_str());
        let _ = writeln!(out, "  {}  {:>2}  {}", render::label(&padded), items.len(), names(&items));
    }
    let discovery = discovery_list(cfg);
    let _ = writeln!(
        out,
        "  {}  {}",
        render::label(&format!("{:width$}", "discovery")),
        if discovery.is_empty() { "off".to_string() } else { discovery.join(", ") }
    );
    let _ = writeln!(out, "\n{}", render::heading("primitives"));
    for (engine, [all, exact, approximated, unsupported]) in primitive_counts() {
        let padded = format!("{:width$}", engine.as_str());
        let _ = writeln!(
            out,
            "  {}  {all:>4}  {exact} exact, {approximated} approximated, {unsupported} unsupported",
            render::label(&padded)
        );
    }
    let _ = writeln!(out, "\n{}", render::heading(&format!("stubs in effect: {}", cfg.stubs.len())));
    match cfg.stubs.is_empty() {
        true => {
            let _ = writeln!(out, "  none");
        }
        false => {
            let _ = writeln!(out, "  {}", cfg.stubs.keys().cloned().collect::<Vec<_>>().join(", "));
        }
    }
    let _ = writeln!(out, "\n{}", render::heading("configuration"));
    if layers.is_empty() {
        let _ = writeln!(out, "  built-in defaults. Write satex.yaml to change them");
    } else {
        for path in layers {
            let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
            let _ = writeln!(out, "  {}", full.display());
        }
    }
    out
}

/// Per engine: its primitives, and how many satex runs exactly,
/// approximates soundly or leaves unmodeled ([`satex::engine::builtins::verdict`]).
fn primitive_counts() -> Vec<(Engine, [usize; 4])> {
    use satex::engine::builtins::Verdict;
    let mut it = satex::engine::tex::Interner::default();
    Engine::ALL
        .iter()
        .map(|&engine| {
            let mut counts = [0; 4];
            for meaning in satex::engine::builtins::initial_meanings(&mut it, engine).values() {
                let Some(p) = meaning.prim() else { continue };
                counts[0] += 1;
                counts[match satex::engine::builtins::verdict(p).0 {
                    Verdict::Exact => 1,
                    Verdict::Approximated => 2,
                    Verdict::Unsupported => 3,
                }] += 1;
            }
            (engine, counts)
        })
        .collect()
}

/// The same as [`overview_text`], structured for `--format json`.
fn overview_json(
    cfg: &Config,
    project: &satex::project::build_files::Project,
    layers: &[PathBuf],
) -> serde_json::Value {
    let commit = env!("SATEX_COMMIT");
    let plugins: serde_json::Map<String, serde_json::Value> =
        plugin_rows().into_iter().map(|(kind, items)| (kind.as_str().to_string(), serde_json::json!(items))).collect();
    let mut overview = serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "commit": if commit.is_empty() { None } else { Some(commit) },
        "built": env!("SATEX_BUILD_TIME"),
        "source": env!("SATEX_SOURCE_ID"),
        // what each cache file name carries (`satex cache`), without reading the kernel
        "cache_key": satex::caches::format::cache_key(),
        "repository": env!("CARGO_PKG_REPOSITORY"),
        "plugin_count": plugins.values().filter_map(|items| items.as_array()).map(Vec::len).sum::<usize>(),
        "plugins": plugins,
        "discovery": discovery_list(cfg),
        "primitives": primitive_counts().into_iter().map(|(engine, [all, exact, approximated, unsupported])| {
            (engine.as_str().to_string(), serde_json::json!({
                "all": all, "exact": exact, "approximated": approximated, "unsupported": unsupported,
            }))
        }).collect::<serde_json::Map<_, _>>(),
        "stubs": cfg.stubs.keys().collect::<Vec<_>>(),
        "configuration": layers.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        "profile": cfg.profile.map(|p| p.as_str()),
    });
    if let (Some(all), serde_json::Value::Object(environment)) =
        (overview.as_object_mut(), environment_json(cfg, project))
    {
        all.extend(environment);
    }
    overview
}

/// Where the run looked, as `environment_text` shows it: the installation, the search paths and
/// the output folder.
fn environment_json(cfg: &Config, project: &satex::project::build_files::Project) -> serde_json::Value {
    serde_json::json!({
        "installation": installation_summary(cfg, project),
        "paths": effective_paths(cfg, project).into_iter().map(|e| serde_json::json!({
            "variable": e.variable,
            "value": e.raw,
            "source": e.source.as_str(),
            "dirs": e.dirs.iter().map(|d| d.display().to_string()).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "output_directory": satex::project::paths::output_dir(project, &cfg.paths.output_directory, &project.root).map(|o| serde_json::json!({
            "value": o.raw,
            "source": o.source.as_str(),
            "dir": o.dir.display().to_string(),
        })),
    })
}

/// Append what this run could not follow to the gap log: one JSON object per
/// cause, with its document, so limits met across documents accumulate.
/// `gaps.log: false` turns it off.
fn log_gaps(analysis: &Analysis, cfg: &Config) {
    if !cfg.gaps.log {
        return;
    }
    let records = query::run(analysis, query::Query::Gaps, &query::Filter::Always);
    if records.is_empty() {
        return;
    }
    let Some(path) =
        cfg.gaps.file.clone().or_else(|| satex::caches::format::cache_dir(cfg).map(|dir| dir.join("gaps.ndjson")))
    else {
        return;
    };
    let document = analysis.file_name(analysis.main_file).to_string();
    let mut text = String::new();
    for mut record in records {
        record.insert("document".into(), serde_json::json!(document));
        if let Ok(line) = serde_json::to_string(&record) {
            text.push_str(&line);
            text.push('\n');
        }
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = satex::util::append(&path) {
        let _ = file.write_all(text.as_bytes());
    }
}

fn rendered(records: &[query::Record], cli: &Cli, links: Links) -> String {
    cli.format.render(records, links, env!("CARGO_PKG_VERSION"))
}

/// `t` as the output shows it: a terminal sees no control codes, a pipe the text itself, uncopied.
fn safe_for(text: bool, t: &str) -> std::borrow::Cow<'_, str> {
    if text { render::terminal_safe(t).into() } else { t.into() }
}

fn rendered_owned(records: Vec<query::Record>, cli: &Cli, links: Links) -> String {
    let query = match &cli.command {
        Some(Command::Query { name: Some(name), .. }) => query::Query::parse(name),
        _ => None,
    };
    cli.format.render_owned(records, links, env!("CARGO_PKG_VERSION"), query.map_or(&[], query::Query::columns))
}

/// The documents to read when none is named: the roots in `dir`, each
/// analyzed on its own; for `explain` and `scope`, none (the smallest
/// document) when there is not exactly one. Files no root reads are named
/// on stderr.
fn input_for(
    found: satex::plugins::discovery::Discovery,
    dir: &Path,
    explaining: bool,
) -> Result<Vec<PathBuf>, String> {
    let unreachable = found.unreachable();
    if !unreachable.is_empty() {
        let names: Vec<String> = unreachable.iter().map(|p| p.display().to_string()).collect();
        anstream::eprintln!("{}", render::report(&format!("satex: no root reads {}", names.join(", "))));
    }
    let roots = found.roots();
    let why = match roots.len() {
        0 => format!("no root document in {}: name one with -f", dir.display()),
        n => format!("{n} documents could each be the root: name one with -f"),
    };
    match (roots.len(), explaining) {
        (1, _) | (2.., false) => Ok(roots),
        (0, false) => Err(why),
        _ => {
            note_minimal_document(&why);
            Ok(Vec::new())
        }
    }
}

/// `explain`/`scope` fell back to [`EMPTY_DOCUMENT`]: said once, on stderr,
/// so a name that means nothing there is not a silent surprise.
fn note_minimal_document(why: &str) {
    anstream::eprintln!("satex: no document named ({why}). Analyzing the smallest LaTeX document instead");
}

/// `--inject`: the text put at `--at` in the main file's `source`, or
/// in another file through the overlay the run reads files from. The file,
/// and the positions where the text begins and ends, bound the trace.
type Injected = (Option<String>, (u32, u32), (u32, u32));

fn inject(cli: &Cli, source: &mut String, text: &str, at: &str) -> Result<Injected, String> {
    let (file, pos) = satex::cli::split_file(at);
    let file = file.map(str::to_string);
    // The main file named by its path is the main file: its text is `source`.
    let main = cli.file.as_deref().and_then(|p| p.canonicalize().ok());
    let file = file.filter(|name| base_dir(cli.file.as_deref()).join(name).canonicalize().ok() != main);
    let (line, col) = satex::cli::parse_position(pos, 0)?;
    let from = (line, col.max(1));
    match &file {
        None => {
            let (with, to) = satex::cli::inject_text(source, line, col, text)?;
            // What reads the main file again (the trace's source lines)
            // reads it with the text in it too.
            if let Some(path) = cli.file.as_deref().and_then(|p| p.canonicalize().ok()) {
                satex::project::overlay::set(&path, with.clone());
            }
            *source = with;
            Ok((None, from, to))
        }
        Some(name) => {
            let path = base_dir(cli.file.as_deref()).join(name);
            let path = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
            let original =
                satex::project::overlay::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let (with, to) = satex::cli::inject_text(&original, line, col, text)?;
            satex::project::overlay::set(&path, with);
            Ok((file, from, to))
        }
    }
}

/// How long stdin may stay silent before satex says it is waiting for it.
const STDIN_NOTE_AFTER: std::time::Duration = std::time::Duration::from_secs(2);

/// All of stdin. A stdin that stays open and silent gets one note, so a run
/// started from a pipe that never closes does not wait unexplained.
fn read_stdin(longest: u64) -> Result<String, String> {
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let waiting = done.clone();
    std::thread::spawn(move || {
        std::thread::sleep(STDIN_NOTE_AFTER);
        if !waiting.load(std::sync::atomic::Ordering::Relaxed) {
            eprintln!(
                "satex: reading the document from stdin, as no root document is here. Name a file with -f, or close stdin"
            );
        }
    });
    let read = all_of(io::stdin(), longest).map_err(|e| format!("stdin: {e}"));
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    read.map(satex::engine::source::read_piped)
}

/// `limits.file` as set for this run.
fn cfg_file_limit(cli: &Cli) -> Result<u64, String> {
    Ok(configure(cli, None)?.0.limits.file.as_u64())
}

/// All a pipe gives, an error past `longest` bytes (0: no limit).
fn all_of(from: impl io::Read, longest: u64) -> Result<Vec<u8>, String> {
    let most = if longest == 0 { u64::MAX } else { longest };
    let mut buf = Vec::new();
    from.take(most.saturating_add(1)).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    match buf.len() as u64 > most {
        true => Err(format!("longer than limits.file ({longest} bytes)")),
        false => Ok(buf),
    }
}

/// The config and limit flags as given, for the runs `satex gui` starts.
#[cfg(not(target_os = "emscripten"))]
fn config_flags(cli: &Cli) -> Vec<String> {
    let mut flags = Vec::new();
    let mut add = |flag: &str, value: Option<String>| flags.extend([flag.to_string()].into_iter().chain(value));
    if let Some(path) = &cli.config {
        add("--config", Some(std::path::absolute(path).unwrap_or_else(|_| path.clone()).display().to_string()));
    }
    for (on, flag) in
        [(cli.no_config, "--no-config"), (cli.no_packages, "--no-packages"), (cli.no_classes, "--no-classes")]
    {
        if on {
            add(flag, None);
        }
    }
    cli.profile.iter().for_each(|p| add("--profile", Some(p.clone())));
    cli.set.iter().for_each(|s| add("--set", Some(s.clone())));
    cli.max_steps.iter().for_each(|n| add("--max-steps", Some(n.to_string())));
    cli.max_memory.iter().for_each(|m| add("--max-memory", Some(m.as_u64().to_string())));
    cli.threads.iter().for_each(|n| add("--threads", Some(n.to_string())));
    flags
}

/// The document a `query --request` names: its settings are those of that document's folder.
fn requested(cli: &Cli) -> Result<Option<PathBuf>, String> {
    let Some(Command::Query { request: Some(request), .. }) = &cli.command else { return Ok(None) };
    satex::cli::query::request_file(request)
}

fn base_dir(path: Option<&Path>) -> PathBuf {
    match path {
        Some(path) => satex::project::paths::dir_of(path),
        None => std::env::current_dir().unwrap_or_default(),
    }
}

/// `FROM:TO`, either end left out for open: `10:`, `:20`, `15`.
fn range(text: &str) -> Result<(u64, u64), String> {
    let bad = || format!("`{text}` is no range: use FROM:TO");
    let number = |t: &str, open: u64| if t.trim().is_empty() { Ok(open) } else { t.trim().parse().map_err(|_| bad()) };
    let (from, to) = match text.split_once(':') {
        Some((from, to)) => (number(from, 0)?, number(to, u64::MAX)?),
        None => number(text, 0).map(|n| (n, n))?,
    };
    match from <= to {
        true => Ok((from, to)),
        false => Err(format!("`{text}` is an empty range: FROM is past TO")),
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    /// Someone who types `satex completions bash` wants the one line to add, not the script for the shell.
    #[cfg(not(target_os = "emscripten"))]
    #[test]
    fn a_terminal_gets_the_setup_line() {
        let said = super::completion_setup("bash");
        assert_eq!(said, "add to ~/.bashrc:\n  source <(satex completions bash)\nor: satex completions install bash\n");
        assert!(super::completion_setup("powershell").contains("Invoke-Expression"));
    }

    /// A missing file is reported as "No such file or directory", the way real tools say it.
    /// Bug pinned: every I/O error ended in the noise `(os error 2)`.
    #[test]
    fn io_errors_drop_the_os_code() {
        assert_eq!(
            super::without_os_code("a.tex: No such file or directory (os error 2)"),
            "a.tex: No such file or directory"
        );
        assert_eq!(super::without_os_code("plain"), "plain");
    }

    /// `satex gui` hands its config flags to every satex it starts, so
    /// `--set` and `--config` apply there as on any other command. Bug
    /// pinned: the page's language servers ignored them.
    #[test]
    fn gui_forwards_config_flags() {
        let cli = super::Cli::parse_from(["satex", "--set", "a.b=1", "--no-packages", "--max-steps", "9", "gui"]);
        assert_eq!(super::config_flags(&cli), ["--no-packages", "--set", "a.b=1", "--max-steps", "9"]);
        let plain = super::Cli::parse_from(["satex", "gui"]);
        assert!(super::config_flags(&plain).is_empty());
    }

    /// `limits.threads` treats 0 as "satex chooses", so the flag must pass 0 on.
    /// Bug pinned: `--threads 0` was raised to 1.
    #[test]
    fn threads_zero_stays_zero() {
        let cli = super::Cli::parse_from(["satex", "--no-config", "--threads", "0", "tokens"]);
        assert_eq!(super::configure(&cli, Some("")).unwrap().0.limits.threads, 0);
    }

    /// A `--set` before the subcommand stays when another follows it. Bug pinned:
    /// clap kept only the subcommand's, so `--set limits.steps=500 lint --set x=y` ran unbounded.
    #[test]
    fn every_set_keeps_both_levels() {
        let words = ["--set", "a=1", "lint", "--set=b=2", "--", "--set", "c"].map(String::from);
        assert_eq!(super::every_set(words.into_iter(), vec!["b=2".into()]), ["a=1", "b=2"]);
    }

    /// A message that names a command (`satex query --list`) names one that exists: a renamed
    /// command or option would leave such a hint behind.
    #[test]
    fn commands_named_in_messages_exist() {
        use clap::{Parser, error::ErrorKind};
        let mut files =
            ["src", "crates"].map(|dir| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(dir)).to_vec();
        let (mut named, mut faults) = (0, Vec::new());
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(path).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
                for command in
                    line.split('`').skip(1).step_by(2).filter(|c| c.starts_with("satex ") && !c.contains('{'))
                {
                    named += 1;
                    let parsed = super::Cli::try_parse_from(command.split(' ')).map(|_| ());
                    if let Err(e) = parsed
                        && matches!(e.kind(), ErrorKind::UnknownArgument | ErrorKind::InvalidSubcommand)
                    {
                        faults.push(format!("{}: `{command}`", path.display()));
                    }
                }
            }
        }
        assert!(named > 10, "found only {named} commands: the search is broken");
        assert!(faults.is_empty(), "no such command:\n{}", faults.join("\n"));
    }

    /// Bug: `lint --fx` and `--fmt` got the tip to pass them as a value, which would name a second document.
    #[test]
    fn a_misspelled_option_names_the_one_meant() {
        use clap::Parser;
        for (line, meant) in
            [("lint --fx x", "--fix"), ("lint --fmt x", "--format"), ("slice --at 1 --forwrd", "--forward")]
        {
            let words = || line.split(' ').map(String::from);
            let error = super::Cli::try_parse_from(std::iter::once("satex".into()).chain(words())).err().unwrap();
            let said = super::suggested(error, words()).to_string();
            assert!(said.contains(&format!("'{meant}'")) && !said.contains("as a value"), "{said}");
        }
    }

    /// `--help` is short sentences: no `;` or `—` joins two clauses.
    #[test]
    fn help_joins_no_clauses() {
        fn walk(cmd: &mut clap::Command, faults: &mut Vec<String>) {
            let help = cmd.render_long_help().to_string();
            let prose: String = help.split('`').step_by(2).collect();
            for line in prose.lines() {
                let semicolon =
                    line.match_indices(';').any(|(at, _)| line[at + 1..].starts_with(' ') || at + 1 == line.len());
                if semicolon || line.contains('—') {
                    faults.push(format!("{}: {}", cmd.get_name(), line.trim()));
                }
            }
            for sub in cmd.get_subcommands_mut() {
                walk(sub, faults);
            }
        }
        let mut faults = Vec::new();
        walk(&mut <super::Cli as clap::CommandFactory>::command(), &mut faults);
        assert!(faults.is_empty(), "rephrase into short sentences:\n{}", faults.join("\n"));
    }

    /// A login shell reads its first login file, not `.bashrc`, unless that file sources it.
    #[test]
    fn bash_completion_goes_where_the_shell_reads() {
        let home = std::env::temp_dir().join(format!("satex-bash-file-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let file = |login| super::bash_file(&home, login).file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(file(false), ".bashrc");
        assert_eq!(file(true), ".bash_profile");
        std::fs::write(home.join(".profile"), "# . ~/.bashrc\n").unwrap();
        assert_eq!(file(true), ".profile");
        std::fs::write(home.join(".profile"), "[ -f ~/.bashrc ] && . ~/.bashrc\n").unwrap();
        assert_eq!(file(true), ".bashrc");
        let _ = std::fs::remove_dir_all(&home);
    }
}
