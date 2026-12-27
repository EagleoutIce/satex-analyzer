//! Shared infrastructure for modules below, not a module of tests itself.
#![allow(dead_code)]

use satex::analysis::machine::Analysis;
use satex::linter::apply::{self, Outcome};
use satex::project::config::{Cache, Config, Load, Texmf};
use satex::queries::query::Record;
use std::path::{Path, PathBuf};

/// `apply::fixpoint` as every fix test runs it. The safe fixes among those `keep` picks go first, alone: SaTeX's own
/// page text must stay for each, else one is not safe. Works without TeX.
pub fn fixpoint(analysis: &Analysis, cfg: &Config, keep: &dyn Fn(&Record) -> bool, unsafe_fixes: bool) -> Outcome {
    let main = analysis.file_name(analysis.main_file);
    let read = apply::read(analysis);
    let judged = |outcome: Outcome| {
        let changing: Vec<_> = outcome.skipped.iter().filter(|s| s.why.contains(apply::CHANGED)).collect();
        let told: Vec<String> = changing.iter().map(|s| format!("{} at {}", s.code, s.place)).collect();
        assert!(told.is_empty(), "safe fixes that change what the page reads: {told:?}");
        outcome
    };
    if unsafe_fixes && read.found.iter().any(|r| keep(r) && apply::applicable(r, false)) {
        judged(apply::fixpoint(main, cfg, read.clone(), keep, false));
    }
    judged(apply::fixpoint(main, cfg, read, keep, unsafe_fixes))
}

/// `Config::default()` without its clocks: tests are bounded only by step limits,
/// so machine load cannot change them. Use it for any config that drives an analysis.
pub fn config() -> Config {
    bounded(Config::default())
}

/// `Config::discover(dir)`, bounded the same way.
pub fn discover(dir: &Path) -> Config {
    bounded(settings(dir))
}

/// `Config::discover(dir)` as it is, with no user's config: the one way a test reads settings.
pub fn settings(dir: &Path) -> Config {
    user_config();
    Config::discover(dir)
}

/// The config folder of a user who set nothing, set for this process and its children
/// (`XDG_CONFIG_HOME`, `APPDATA`), so the developer's settings never reach a test. macOS
/// has no variable for the folder but `HOME`.
pub fn user_config() -> PathBuf {
    // as the program does at its start: a test alone has no other test before it that did
    satex::install();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/test-user");
    satex::project::config::USER_CONFIG.get_or_init(|| dir.join("satex/satex.yaml"));
    dir
}

/// No wall-clock limit, so a loaded machine cannot fail a test. The step and memory budgets
/// are far above any test document, so a runaway run fails alone.
fn bounded(mut cfg: Config) -> Config {
    user_config();
    (cfg.limits.seconds, cfg.limits.probe_seconds) = (0, 0);
    // The checkout's own `satex.yaml` stubs macros while their internals do
    // not run; a test judges the interpreter, not that stand-in.
    cfg.stubs.clear();
    // The suite's own caches, never the user's: what one run records is what the next reads.
    if cfg.cache.dir.is_none() {
        cfg.cache.dir = Some(test_cache());
    }
    // A whole run's analysis is kept only where a test asks for it.
    cfg.cache.document = false;
    // The states of a small test document are compared too.
    cfg.cache.rejoin_steps = 0;
    // One fixed clock: runs a second apart, cached or not, agree.
    cfg.clock =
        satex::project::config::Clock::At(time::OffsetDateTime::from_unix_timestamp(1_767_268_800).expect("a date"));
    cfg.limits.steps = 300_000_000;
    // Counted for the whole test process (tests/it/main.rs): the run stops itself at 4 GiB at
    // its next token, so the cgroup never has to kill it. Past that, one step is bounded
    // (one block, then half the limit: `Counter::admit`).
    cfg.limits.memory = bytesize::ByteSize::gib(4);
    satex::analysis::budget::set_limit(cfg.limits.memory.as_u64());
    // No size bound: at 2 GiB, pruning evicted package caches the next test needs, costing minutes.
    cfg.limits.cache_size = bytesize::ByteSize::b(0);
    cfg.limits.facts = 1_000_000;
    cfg.limits.vertices = 400_000;
    cfg
}

/// Whether a real TeX installation (`kpsewhich`) is on `PATH`. Tests that need
/// `texmf.kpsewhich` or package loading skip themselves when this is `false`.
pub fn installed() -> bool {
    satex::project::paths::which("kpsewhich").is_ok()
}

/// Whether the installation's `file` (found by `kpsewhich`) contains `text`, or exists for an
/// empty `text`. A test of a feature newer than some installations skips itself where it is
/// missing (`\NeedsDocumentMetadata` in `latex.ltx`).
pub fn installed_file_has(file: &str, text: &str) -> bool {
    let Ok(out) = std::process::Command::new("kpsewhich").arg(file).output() else { return false };
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    !path.is_empty()
        && std::fs::read(path).is_ok_and(|b| text.is_empty() || b.windows(text.len()).any(|w| w == text.as_bytes()))
}

/// Whether the installed kernel's `latex.ltx` names `cs`: TeX Live 2019's has no
/// hooks (`\AddToHook`), no `\NewDocumentCommand` and loads no expl3 (`\ExplSyntaxOn`).
pub fn kernel_has(cs: &str) -> bool {
    installed_file_has("latex.ltx", cs)
}

/// Whether `\DocumentMetadata` has the key `tagging=on`: TeX Live 2022's
/// latex-lab tags only with `testphase=tagpdf`.
pub fn tagging_installed() -> bool {
    installed() && installed_file_has("documentmetadata-support.ltx", "tagging / on")
}

/// The lines pdflatex names for errors in `source`'s own text, sorted, once each; `None`
/// without pdflatex. For an expectation that is whatever the installed kernel does.
pub fn pdflatex_error_lines(source: &str) -> Option<Vec<u32>> {
    let pdflatex = satex::project::paths::which("pdflatex").ok()?;
    let hash = source.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    let dir = scratch_dir(tmp_root().join(format!("pdflatex-{hash:x}")));
    std::fs::write(dir.join("main.tex"), source).ok()?;
    std::process::Command::new(pdflatex)
        .args(["-interaction=nonstopmode", "-file-line-error", "main.tex"])
        .current_dir(&dir)
        .output()
        .ok()?;
    let log = std::fs::read_to_string(dir.join("main.log")).ok()?;
    let mut lines: Vec<u32> =
        log.lines().filter_map(|l| l.strip_prefix("./main.tex:")?.split(':').next()?.parse().ok()).collect();
    lines.sort_unstable();
    lines.dedup();
    Some(lines)
}

/// Whether `tool` with `args` exits successfully in `dir`: an installed tool its
/// runtime no longer runs (TeX Live 2022's arara on Java 21) counts as absent.
pub fn tool_runs(tool: &str, args: &[&str], dir: &Path) -> bool {
    std::process::Command::new(tool).args(args).current_dir(dir).output().is_ok_and(|o| o.status.success())
}

/// The line pdflatex prints after `\typeout{<tag> …}` in `source`, `<tag> ` cut off, or
/// `fallback` without pdflatex. An expectation the kernel decides (what `\newcommand`
/// makes, which page a hook sees) is read off the installed engine, not one release.
pub fn engine_typeout(source: &str, tag: &str, fallback: &str) -> String {
    engine_typeout_with(source, tag, fallback, &[])
}

/// Whether the installed pdflatex runs `source` without an error (`true` without pdflatex).
/// What an older class rejects (TeX Live 2022's KOMA) checks nothing there.
pub fn engine_accepts(source: &str) -> bool {
    engine_said(source).is_none_or(|said| !said.lines().any(|l| l.starts_with("! ")))
}

/// Whether the installed pdflatex prints `text` on `source` (`true` without pdflatex): an
/// error only some kernels raise is expected where the engine raises it.
pub fn engine_says(source: &str, text: &str) -> bool {
    engine_said(source).is_none_or(|said| said.contains(text))
}

/// What plain `engine` (`xetex`) makes `\out` after running `source`, its meaning's body
/// as `\meaning` prints it; `None` without the engine. Font data differ between TeX
/// Live releases, so a font query is checked against the installed engine.
pub fn engine_out(engine: &str, source: &str) -> Option<String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static RUN: AtomicUsize = AtomicUsize::new(0);
    let binary = satex::project::paths::which(engine).ok()?;
    let dir = scratch_dir(tmp_root().join(format!("engine-out-{}", RUN.fetch_add(1, Ordering::Relaxed))));
    let text = format!("{source}\n\\immediate\\write-1{{OUT=\\expandafter\\strip@\\meaning\\out}}\\end\n");
    let text = format!("\\catcode`\\@=11 \\def\\strip@#1->{{}}{text}");
    std::fs::write(dir.join("t.tex"), text).ok()?;
    std::process::Command::new(binary)
        .args(["-interaction=batchmode", "t.tex"])
        .env("max_print_line", "100000")
        .current_dir(&dir)
        .output()
        .ok()?;
    let log = std::fs::read_to_string(dir.join("t.log")).ok()?;
    log.lines().find_map(|l| l.strip_prefix("OUT=").map(str::to_string))
}

/// What pdflatex prints on `source`, run in a scratch directory; `None` without pdflatex.
fn engine_said(source: &str) -> Option<String> {
    engine_said_with(source, &[])
}

/// [`engine_typeout`] with pdflatex given `flags` too (`-no-shell-escape`).
pub fn engine_typeout_with(source: &str, tag: &str, fallback: &str, flags: &[&str]) -> String {
    engine_typeouts(source, &[(tag, fallback)], flags).remove(0)
}

/// [`engine_typeout_with`] for several `(tag, fallback)` pairs, from one pdflatex run.
pub fn engine_typeouts(source: &str, tags: &[(&str, &str)], flags: &[&str]) -> Vec<String> {
    let said = engine_said_with(source, flags);
    let line = |said: &str, tag: &str| {
        let line = said.lines().find_map(|l| l.strip_prefix(tag)?.strip_prefix(' ').map(str::to_string));
        line.unwrap_or_else(|| panic!("pdflatex printed no `{tag}` line:\n{said}"))
    };
    tags.iter().map(|(tag, fallback)| said.as_deref().map_or_else(|| fallback.to_string(), |s| line(s, tag))).collect()
}

fn engine_said_with(source: &str, flags: &[&str]) -> Option<String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static RUN: AtomicUsize = AtomicUsize::new(0);
    satex::project::paths::which("pdflatex").ok()?;
    let dir = scratch_dir(tmp_root().join(format!("engine-typeout-{}", RUN.fetch_add(1, Ordering::Relaxed))));
    std::fs::write(dir.join("t.tex"), source).expect("the engine's input");
    let out = std::process::Command::new("pdflatex")
        .args(flags)
        .args(["-interaction=nonstopmode", "t.tex"])
        .env("max_print_line", "100000")
        .current_dir(&dir)
        .output()
        .expect("pdflatex runs");
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Whether the installed LaTeX defines the expl3 function `name` (`tl_set:Ne`) after
/// `\documentclass{article}`: TeX Live 2022's expl3 has no `e` variants of most setters.
/// Without pdflatex it is taken as defined, so the test runs.
pub fn engine_defines(name: &str) -> bool {
    let source = format!(
        "\\documentclass{{article}}\\typeout{{HAS \\ifcsname {name}\\endcsname yes\\else no\\fi}}\\begin{{document}}\\end{{document}}"
    );
    engine_typeout(&source, "HAS", "yes") == "yes"
}

/// Whether `kpsewhich`, run in `dir`, finds every class and package `source` loads
/// by `\documentclass`, `\usepackage` or `\RequirePackage`: a fixture written for a
/// package an older TeX Live does not ship yet (memoize before 2023) has nothing to check.
/// Nor has one calling `\NewDocumentEnvironment` or the like without xparse where
/// the kernel lacks it (TeX Live 2019).
pub fn ships_what_it_loads(dir: &Path, source: &str) -> bool {
    let mut files = Vec::new();
    for (call, ext) in [("\\documentclass", "cls"), ("\\usepackage", "sty"), ("\\RequirePackage", "sty")] {
        for rest in source.split(call).skip(1) {
            let rest = rest.trim_start();
            let rest = match rest.strip_prefix('[') {
                Some(r) => r.split_once(']').map_or("", |(_, r)| r).trim_start(),
                None => rest,
            };
            let Some(names) = rest.strip_prefix('{').and_then(|r| r.split_once('}')).map(|(n, _)| n) else { continue };
            let plain = |n: &&str| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
            files.extend(names.split(',').map(str::trim).filter(plain).map(|n| format!("{n}.{ext}")));
        }
    }
    let xparse = ["New", "Renew", "Provide", "Declare"].iter().any(|c| source.contains(&format!("\\{c}Document")));
    if xparse && !files.iter().any(|f| f == "xparse.sty") && !kernel_has("\\NewDocumentCommand") {
        return false;
    }
    files.iter().all(|f| {
        std::process::Command::new("kpsewhich").arg(f).current_dir(dir).output().is_ok_and(|o| o.status.success())
    })
}

/// `config()` with package, class, input and format loading all off, and
/// `kpsewhich` off too: nothing but the modeled primitives, so no TeX
/// installation is needed to run the analysis.
pub fn bare() -> Config {
    Config {
        load: Load { packages: false, classes: false, inputs: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        ..config()
    }
}

/// Where tests put their files: `satex-tests/<pid>` in the system's
/// temporary directory. A test process removes what processes no longer
/// running left there, so runs never pile up (where `/proc` tells which
/// are running). On Windows the directory's long name: a short one
/// (`RUNNER~1`) has a `~`, active in LaTeX. Its `satex.yaml` ends the config
/// cascade: a `TMPDIR` inside a project (`target/tmp`) never applies to a test.
pub fn tmp_root() -> PathBuf {
    user_config();
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let mut temp = std::env::temp_dir();
        if cfg!(windows) {
            let long = std::fs::canonicalize(&temp).expect("the temporary directory");
            temp = PathBuf::from(long.to_string_lossy().trim_start_matches(r"\\?\"));
        }
        let base = temp.join("satex-tests");
        if Path::new("/proc/self").exists() {
            for entry in std::fs::read_dir(&base).into_iter().flatten().flatten() {
                let pid = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok());
                if pid.is_none_or(|pid| !Path::new(&format!("/proc/{pid}")).exists()) {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
        std::fs::create_dir_all(&base).expect("a scratch base");
        let _ = std::fs::write(base.join("satex.yaml"), "project: {ignore_other_configs: true}\n");
        let root = base.join(std::process::id().to_string());
        std::fs::create_dir_all(&root).expect("a scratch root");
        root
    })
    .clone()
}

/// `path` as TeX source names it: `/` between components, as TeX on
/// Windows reads them too (a `\` would start a control sequence).
pub fn tex_path(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

/// The suite's one cache: every test that does not measure caching shares it,
/// so a changed interpreter builds the format and each package once.
pub fn test_cache() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/test-cache")
}

/// The `satex` binary, on the suite's cache.
pub fn satex() -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_satex"));
    // Never the first-start question: a test's stdin may be a terminal.
    command.env("SATEX_CACHE", test_cache()).env("SATEX_NO_SETUP", "1");
    command.env("XDG_CONFIG_HOME", user_config()).env("APPDATA", user_config());
    // The same run on a desk as on a CI runner: no cache builder aside, no colors or width of the caller's.
    command.env("CI", "1");
    for of_caller in ["NO_COLOR", "CLICOLOR", "CLICOLOR_FORCE", "COLUMNS", "LINES"] {
        command.env_remove(of_caller);
    }
    command
}

/// Whether the installed `luatex` has the primitive `name`, asked with `\ifcsname` in an
/// INITEX run with LuaTeX's extra primitives enabled; `true` without the binary. TeX Live
/// 2019's LuaTeX has no `\mathdefaultsmode`.
pub fn luatex_has(name: &str) -> bool {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static RUN: AtomicUsize = AtomicUsize::new(0);
    if satex::project::paths::which("luatex").is_err() {
        return true;
    }
    let dir = scratch_dir(tmp_root().join(format!("luatex-has-{}", RUN.fetch_add(1, Ordering::Relaxed))));
    let probe = format!(
        "\\catcode`\\{{=1 \\catcode`\\}}=2 \\directlua{{tex.enableprimitives('',tex.extraprimitives())}}\
         \\immediate\\write16{{HAS \\ifcsname {name}\\endcsname yes\\else no\\fi}}\\end\n"
    );
    std::fs::write(dir.join("probe.tex"), probe).expect("the probe");
    let out = std::process::Command::new("luatex")
        .args(["-ini", "-interaction=batchmode", "probe.tex"])
        .current_dir(&dir)
        .output()
        .expect("luatex runs");
    let log = std::fs::read_to_string(dir.join("probe.log")).unwrap_or_default();
    let said = format!("{}{log}", String::from_utf8_lossy(&out.stdout));
    !said.contains("HAS no")
}

/// Builds the pdfLaTeX kernel and article caches of [`test_cache`] once per process, with no time
/// limit. A child run under a short `limits.seconds` (shorter than an older TeX Live's kernel
/// build) is cut before it stores the kernel, so every child would build it again and be cut.
pub fn warm_suite_kernel() {
    static DONE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    DONE.get_or_init(|| warm_kernel("\\documentclass{article}\n\\begin{document}x\\end{document}\n", &[]));
}

/// Builds the kernel `text` runs on under `sets`, with no time limit ([`warm_suite_kernel`]).
pub fn warm_kernel(text: &str, sets: &[&str]) {
    let dir = scratch_dir(tmp_root().join("warm-suite-kernel"));
    std::fs::write(dir.join("main.tex"), text).expect("the warming document");
    let sets = ["limits.seconds=0"].iter().chain(sets).flat_map(|s| ["--set", s]);
    let _ = satex().args(["lint", "-f", "main.tex"]).args(sets).current_dir(&dir).output();
}

/// How much slower than alone this machine runs a test: the one-minute load per core, at least once.
fn load() -> f64 {
    let load = std::fs::read_to_string("/proc/loadavg").ok().and_then(|l| l.split(' ').next()?.parse::<f64>().ok());
    let cores = std::thread::available_parallelism().map_or(1, usize::from) as f64;
    // no load to read (macOS, Windows): a busy machine is assumed
    load.map_or(3.0, |l| (l / cores).max(1.0))
}

/// How long to wait for something that comes within `bound` on an idle machine: five times that, and
/// more under load. Only a test that fails waits it out. What a test's own work may cost is
/// [`worked`], never the clock: the clock counts the other jobs of the machine too.
pub fn under_load(bound: std::time::Duration) -> std::time::Duration {
    bound.mul_f64(5.0 * load())
}

/// The time this thread has worked so far: its own time on a core, not the clock's, so other tests
/// and programs do not count. Where the system does not tell (macOS, Windows), a fifth of the clock's.
pub fn worked() -> std::time::Duration {
    static BEGAN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let began = *BEGAN.get_or_init(std::time::Instant::now);
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|s| s.split(' ').next()?.parse().ok())
        .map_or_else(|| began.elapsed() / 5, std::time::Duration::from_nanos)
}

/// A pause of `least`, longer on a busy machine: for a server that says nothing when it is done.
pub fn pause(least: std::time::Duration) {
    std::thread::sleep(least.mul_f64(load()));
}

/// Waits until process `pid` has nothing left to do: `least` is over, and for a while it took no time
/// on any core. For work that says nothing when it ends; a fixed sleep is too short on a busy machine.
/// Not for `satex lsp`: idle, it computes hovers ahead for minutes ([`pause`]).
pub fn settled(pid: u32, least: std::time::Duration) {
    // fields 14 and 15 of proc(5) `stat`, in ticks, after the name in parentheses
    let ticks = || {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let fields: Vec<u64> = stat.rsplit(')').next()?.split(' ').skip(12).take(2).flat_map(str::parse).collect();
        Some(fields.iter().sum::<u64>())
    };
    std::thread::sleep(least);
    let mut was = ticks();
    if was.is_none() {
        return std::thread::sleep(least * 4);
    }
    poll(std::time::Duration::from_secs(60), || {
        std::thread::sleep(std::time::Duration::from_millis(200).mul_f64(load()));
        let now = ticks();
        std::mem::replace(&mut was, now) == now
    });
}

/// Asks `done` every tenth of a second until it says yes (true) or [`under_load`]`(bound)` passed
/// (false): a wait for another process or thread, never a count of tries a loaded machine outruns.
pub fn poll(bound: std::time::Duration, mut done: impl FnMut() -> bool) -> bool {
    let end = std::time::Instant::now() + under_load(bound);
    loop {
        if done() {
            return true;
        }
        if std::time::Instant::now() > end {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Runs `command` with no input, killed after `bound` on an idle machine: its code (`None` for a signal or the kill)
/// and all it says, kept in the file `said`.
pub fn said_within(
    command: &mut std::process::Command,
    said: &Path,
    bound: std::time::Duration,
) -> (Option<i32>, String) {
    let out = std::fs::File::create(said).unwrap();
    command.stdin(std::process::Stdio::null()).stdout(out.try_clone().unwrap()).stderr(out);
    let mut child = command.spawn().unwrap();
    let mut code = None;
    if !poll(bound, || child.try_wait().unwrap().inspect(|status| code = status.code()).is_some()) {
        let _ = (child.kill(), child.wait());
    }
    (code, String::from_utf8_lossy(&std::fs::read(said).unwrap()).into_owned())
}

/// Recreate `dir` empty. Used to give each test its own scratch directory.
pub fn scratch_dir(dir: PathBuf) -> PathBuf {
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

/// Puts the kernel cache `cfg` reads into `cfg.cache.dir`: the file of its configuration,
/// built at most once per test process and kept across runs in [`test_cache`] (keyed by the
/// interpreter's digest), then linked, not copied (a kernel is 20 MB, and a cache file is only
/// ever replaced by a rename). Package caches are not seeded: a test that measures them starts
/// with none. Kernels of different configurations are built side by side.
pub fn seed_kernel(cfg: &Config) {
    seed_kernel_in(cfg, &test_cache())
}

/// [`seed_kernel`] for a configuration that names folders of the project `project`
/// (`search_paths`): a cache keys them as the project's own, so the seed is built as a
/// document there.
pub fn seed_kernel_in(cfg: &Config, project: &Path) {
    type Built = std::sync::Arc<std::sync::OnceLock<Option<PathBuf>>>;
    static BUILT: std::sync::Mutex<Vec<(String, Built)>> = std::sync::Mutex::new(Vec::new());
    let dir = cfg.cache.dir.clone().expect("a cache directory to seed");
    let shared = test_cache();
    // the kernel cache is keyed by all that changes the interpretation, so each such config builds its own
    let interpreted =
        serde_json::to_string(&cfg.interpretation(&|p| p.clone(), Default::default())).unwrap_or_default();
    let key = format!("{:?}{interpreted}", (cfg.engine, &cfg.kernel, &cfg.texmf, project));
    let slot = {
        let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
        match built.iter().find(|(k, _)| *k == key) {
            Some((_, slot)) => slot.clone(),
            None => {
                built.push((key, Built::default()));
                built.last().expect("just pushed").1.clone()
            }
        }
    };
    // The file the run names as its kernel cache: no other configuration's is ever seeded.
    let file = slot.get_or_init(|| {
        std::fs::create_dir_all(&shared).expect("the shared cache directory");
        let mut warm = cfg.clone();
        warm.cache.dir = Some(shared.clone());
        (warm.cache.rebuild, warm.cache.document) = (false, false);
        let run = satex::analysis::machine::Machine::analyze("\\relax\n", Some(&project.join("kernel.tex")), &warm);
        run.format.and_then(|f| f.cache).map(PathBuf::from).filter(|f| f.exists())
    });
    std::fs::create_dir_all(&dir).expect("a cache directory");
    if dir == shared {
        return;
    }
    // With it every kernel this interpreter built so far: a test that changes its configuration
    // after seeding (a limit, a folder of its project) finds that kernel too.
    let interpreter = |p: &Path| p.file_name().and_then(|n| n.to_str()?.split('-').nth(3).map(String::from));
    let own = file.as_deref().and_then(interpreter);
    let others = std::fs::read_dir(&shared).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with("format-") && name.ends_with(".postcard") && own.is_some() && interpreter(p) == own
    });
    link_kernels(file.iter().cloned().chain(others), &dir);
}

/// `cfg` with a cache of its own that holds the kernels alone: for a run whose steps are compared
/// with another's. A package cache counts the steps of the document that stored it, so in the
/// shared [`test_cache`] the count depends on which test stored it, and when.
pub fn alone(mut cfg: Config) -> Config {
    static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    cfg.cache.dir = Some(scratch_dir(tmp_root().join(format!("alone-{n}"))));
    seed_kernel(&cfg);
    cfg
}

/// The directory `dir` as a cache of a test's own for the `satex` binary: the suite's kernels
/// ([`warm_suite_kernel`]) and nothing else, so packages and documents start cold. A test whose
/// point is the kernel's build starts on an empty directory instead.
pub fn own_cache(dir: PathBuf) -> PathBuf {
    warm_suite_kernel();
    std::fs::create_dir_all(&dir).expect("a cache directory");
    let kernel = |p: &PathBuf| {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with("format-") && name.ends_with(".postcard")
    };
    let shared = std::fs::read_dir(test_cache()).into_iter().flatten().flatten().map(|e| e.path()).filter(kernel);
    link_kernels(shared, &dir);
    dir
}

/// Links the cache files `files` into `dir`, those it lacks.
fn link_kernels(files: impl Iterator<Item = PathBuf>, dir: &Path) {
    for from in files {
        let to = dir.join(from.file_name().expect("a cache file's name"));
        #[cfg(unix)]
        let linked = |from: &Path, to: &Path| std::os::unix::fs::symlink(from, to).is_ok();
        #[cfg(not(unix))]
        let linked = |_: &Path, _: &Path| false;
        if !to.exists() && std::fs::hard_link(&from, &to).is_err() && !linked(&from, &to) {
            let _ = std::fs::copy(&from, &to);
        }
    }
}

/// A folder under `target/scratch` that is the same in every run, emptied. For files a
/// configuration names by path (`search_paths`): the path is part of the kernel cache's key, so
/// under [`tmp_root`], which has the process id, every run built a kernel of its own.
pub fn stable_dir(name: &str) -> PathBuf {
    scratch_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/stable").join(name))
}

/// The first definition of `name` in analysis order.
pub fn definition<'a>(analysis: &'a Analysis, name: &str) -> Option<&'a satex::analysis::facts::Definition> {
    analysis.facts.defs.iter().find(|d| analysis.interner.name(d.name) == name)
}

/// The replacement text of the first definition of `name`, detokenized.
pub fn body(analysis: &Analysis, name: &str) -> String {
    definition(analysis, name)
        .and_then(|d| d.mac.as_ref())
        .map(|m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
        .unwrap_or_default()
}

/// The texts a definition fact's body stands for: each path's text where
/// several paths ran its site (one one-of token), else the body itself.
pub fn site_bodies(analysis: &Analysis, d: &satex::analysis::facts::Definition) -> Vec<String> {
    let Some(m) = d.mac.as_ref() else { return Vec::new() };
    let spell = |t: &[satex::engine::tex::Token]| satex::engine::tex::detokenize(t, &analysis.interner);
    let members = match &m.replacement_text[..] {
        [t] => t
            .cs()
            .filter(|&s| analysis.interner.name(s).contains("one of:"))
            .and_then(|s| analysis.env.slot(s)?.may.clone()),
        _ => None,
    };
    match members {
        Some(may) => may.iter().filter_map(|m| m.as_macro()).map(|m| spell(&m.replacement_text)).collect(),
        None => vec![spell(&m.replacement_text)],
    }
}

/// The last definition of `name` in analysis order.
pub fn last_definition<'a>(analysis: &'a Analysis, name: &str) -> Option<&'a satex::analysis::facts::Definition> {
    analysis.facts.defs.iter().rev().find(|d| analysis.interner.name(d.name) == name)
}

/// The replacement text of the last definition of `name`, detokenized.
pub fn last_body(analysis: &Analysis, name: &str) -> String {
    last_definition(analysis, name)
        .and_then(|d| d.mac.as_ref())
        .map(|m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
        .unwrap_or_default()
}

/// Whether `name` has a meaning on every path `analysis` ended with.
pub fn defined(analysis: &Analysis, name: &str) -> bool {
    analysis.interner.lookup(name).is_some_and(|sym| analysis.env.defined(sym) == Some(true))
}

/// `1` where `name` is defined on every path, `?` on some, `0` on none.
pub fn presence(analysis: &Analysis, name: &str) -> &'static str {
    match (defined(analysis, name), maybe_defined(analysis, name)) {
        (true, _) => "1",
        (false, true) => "?",
        _ => "0",
    }
}

/// Whether `name` has a meaning on some path `analysis` ended with.
pub fn maybe_defined(analysis: &Analysis, name: &str) -> bool {
    !undefined(analysis, name)
}

/// Whether `name` has no meaning on any path `analysis` ended with.
pub fn undefined(analysis: &Analysis, name: &str) -> bool {
    !analysis.interner.lookup(name).is_some_and(|sym| analysis.env.is_defined(sym))
}

// Without a format the catcodes are INITEX's (tex.web § 232).
pub const PRELUDE: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\^=7 ";

/// `source` after [`PRELUDE`], run on [`bare`].
/// `cfg` with saved positions unknown (`analysis.assume_positions` off): a source of any number.
pub fn unknown_positions(mut cfg: Config) -> Config {
    cfg.analysis.assume_positions = false;
    cfg
}

pub fn analyze_plain(source: &str) -> Analysis {
    satex::analysis::machine::Machine::analyze(&format!("{PRELUDE}{source}"), None, &bare())
}

/// The LaTeX kernel read for real (and cached): expl3 is `expl3-code.tex`
/// itself, which only a format run has.
pub fn analyze_kernel(source: &str) -> Analysis {
    let cfg = Config { load: Load { packages: false, classes: false, ..Default::default() }, ..config() };
    satex::analysis::machine::Machine::analyze(source, None, &cfg)
}

/// `source` analysed on the default [`config`], with no file name.
pub fn analyze_latex(source: &str) -> Analysis {
    satex::analysis::machine::Machine::analyze(source, None, &config())
}

/// Fails when the run of `source` has broken gaps, listing them.
pub fn assert_clean(source: &str) {
    let gaps = broken_gaps(&analyze_latex(source));
    assert!(gaps.is_empty(), "broken gaps: {gaps:?}");
}

/// Fails unless the last body of `\name` after `source` is `expected`.
pub fn assert_body(source: &str, name: &str, expected: &str) {
    assert_eq!(last_body(&analyze_latex(source), name), expected, "\\{name}");
}

/// Fails unless `source` yields exactly `count` lint records with `code`.
pub fn assert_lint(source: &str, code: &str, count: usize) {
    let found: Vec<String> = satex::linter::lint(&analyze_latex(source))
        .iter()
        .filter(|f| f.get("code").and_then(|c| c.as_str()) == Some(code))
        .map(|f| f.get("message").and_then(|m| m.as_str()).unwrap_or_default().to_string())
        .collect();
    assert_eq!(found.len(), count, "{code}: {found:?}");
}

/// Every name the run defined, on any path.
pub fn names(analysis: &Analysis) -> Vec<String> {
    analysis.facts.defs.iter().map(|d| analysis.interner.name(d.name).to_string()).collect()
}

/// The group depth of the first definition of `name`.
pub fn depth_of(analysis: &Analysis, name: &str) -> Option<u16> {
    definition(analysis, name).map(|d| d.depth)
}

/// The messages of the diagnostics with `code`.
pub fn diagnosed(analysis: &Analysis, code: &str) -> Vec<String> {
    analysis.facts.diagnostics.iter().filter(|d| code == d.code).map(|d| d.message.clone()).collect()
}

/// Every broken gap of a run.
pub fn broken_gaps(analysis: &Analysis) -> Vec<String> {
    analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| d.severity == satex::analysis::facts::Severity::Unsupported)
        .map(|d| format!("{}: {}", d.code, d.message))
        .collect()
}

/// The lint codes found in the document itself.
pub fn codes(analysis: &Analysis) -> Vec<String> {
    satex::linter::lint(analysis)
        .iter()
        .filter(|f| f.get("origin").and_then(|o| o.as_str()) == Some("document"))
        .filter_map(|f| f.get("code").and_then(|c| c.as_str()).map(str::to_string))
        .collect()
}

/// The `mark …` messages a run recorded.
pub fn marks(analysis: &Analysis) -> Vec<String> {
    analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == satex::engine::builtins::OccKind::Message && o.key.starts_with("mark "))
        .map(|o| o.key.clone())
        .collect()
}

/// A table row: the case's name, then its data.
pub type BodyRow = (&'static str, &'static str, &'static [(&'static str, &'static str)]);
pub type PairRow = (&'static str, &'static [(&'static str, &'static str)]);

/// `items`, of which there must be some: a loop over missing data passes.
pub fn some<C: IntoIterator>(items: C, what: &str) -> Vec<C::Item> {
    let items: Vec<_> = items.into_iter().collect();
    assert!(!items.is_empty(), "no {what}: a check of none proves nothing");
    items
}

/// Checks every row, then fails once, naming each row that failed and why.
/// A row that panics counts as failed; the rows after it still run.
pub fn table<R>(rows: &[R], name: impl Fn(&R) -> &str, check: impl Fn(&R) -> Option<String>) {
    let failures: Vec<String> = rows
        .iter()
        .filter_map(|row| {
            let why = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(row))) {
                Ok(why) => why,
                Err(p) => Some(format!(
                    "panicked: {}",
                    p.downcast_ref::<String>().map(String::as_str).or(p.downcast_ref::<&str>().copied()).unwrap_or("?")
                )),
            };
            why.map(|why| format!("{}: {why}", name(row)))
        })
        .collect();
    assert!(failures.is_empty(), "{} of {} rows failed:\n{}", failures.len(), rows.len(), failures.join("\n"));
}

/// Each row's source through `analyze`, then each named macro's body
/// against the expected text.
pub fn body_rows(rows: &[BodyRow], analyze: fn(&str) -> Analysis) {
    table(
        rows,
        |r| r.0,
        |&(_, source, expected)| {
            let analysis = analyze(source);
            let wrong: Vec<String> = expected
                .iter()
                .filter_map(|&(name, want)| {
                    let got = body(&analysis, name);
                    (got != want).then(|| format!("\\{name} is {got:?}, expected {want:?}"))
                })
                .collect();
            (!wrong.is_empty()).then(|| wrong.join("; "))
        },
    );
}

/// Each row's (input, expected) pairs through `check`, which says what is
/// wrong with a pair or `None`.
pub fn pair_rows(rows: &[PairRow], check: impl Fn(&str, &str) -> Option<String>) {
    table(
        rows,
        |r| r.0,
        |&(_, pairs)| {
            let wrong: Vec<String> = pairs.iter().filter_map(|&(input, expected)| check(input, expected)).collect();
            (!wrong.is_empty()).then(|| wrong.join("; "))
        },
    );
}

/// A TeX tree of its own under `root`: a small kernel as `latex.ltx` and a
/// package, enough for a kernel cache and a package cache, and no file of
/// the installation. Returns the tree's `texmf-dist`.
pub fn mini_texmf(root: &Path) -> PathBuf {
    let tree = root.join("texmf-dist");
    let base = tree.join("tex/latex/base");
    let demo = tree.join("tex/latex/demo");
    std::fs::create_dir_all(&base).expect("a kernel directory");
    std::fs::create_dir_all(&demo).expect("a package directory");
    std::fs::write(base.join("latex.ltx"), MINI_KERNEL).expect("latex.ltx");
    std::fs::write(base.join("minipart.ltx"), "\\def\\fromkernelpart#1{\\kernelmacro{#1}}\n").expect("minipart.ltx");
    std::fs::write(demo.join("demo.sty"), MINI_PACKAGE).expect("demo.sty");
    tree
}

const MINI_KERNEL: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\^=7\n\
\\catcode`\\@=11\n\
\\def\\@pkgextension{sty}\n\
\\def\\@clsextension{cls}\n\
\\count10=22\n\
\\def\\newcount#1{\\global\\advance\\count10 by 1 \\global\\countdef#1=\\count10 }\n\
\\def\\ProvidesPackage#1{\\expandafter\\gdef\\csname ver@#1.sty\\endcsname{}}\n\
\\def\\usepackage#1{\\def\\@currname{#1}\\def\\@currext{sty}\\input #1.sty \\relax}\n\
\\newcount\\kernelcount \\kernelcount=3\n\
\\def\\kernelmacro#1{\\ifnum#1>0 [#1]\\else\\relax\\fi}\n\
\\edef\\kernelcopy{\\noexpand\\kernelmacro{\\the\\kernelcount}}\n\
\\input minipart.ltx\n\
\\def\\kernelend{}\n";

const MINI_PACKAGE: &str = "\\ProvidesPackage{demo}\n\
\\newcount\\democount \\democount=7\n\
\\def\\demomacro{\\kernelmacro{\\the\\democount}}\n\
\\expandafter\\def\\csname demo@x\\endcsname{\\fromkernelpart{x}}\n\
\\def\\demoend{}\n";

/// A run against [`mini_texmf`] `tree` alone: no `kpsewhich`, no
/// installation, caches in `cache`.
pub fn mini_config(tree: &Path, cache: &Path) -> Config {
    Config {
        texmf: Texmf {
            roots: vec![tree.to_path_buf()],
            bundle: None,
            kpsewhich: false,
            fallback: false,
            ..Default::default()
        },
        cache: satex::project::config::Cache { dir: Some(cache.to_path_buf()), document: false, ..Default::default() },
        ..config()
    }
}

/// Fails unless the run of `source` (INITEX catcodes, no format) ends with
/// a certain `\R` whose text is `expected`, compared without white space.
pub fn assert_r(source: &str, expected: &str) {
    let analysis = analyze_plain(source);
    let def = last_definition(&analysis, "R").expect("\\R is defined");
    let got: String = last_body(&analysis, "R").split_whitespace().collect();
    assert_eq!(got, expected.split_whitespace().collect::<String>(), "\\R");
    assert!(def.certain, "\\R is not certain");
}

/// A warm-run measurement's own config: package caches in a directory of its own
/// (target/scratch/warm/<name>), fresh per run, the kernel seeded. Other tests' leftover caches
/// must not change what a budget measures, and a stored whole run would serve the work it measures.
pub fn warm_config(name: &str) -> Config {
    let dir = scratch_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/warm").join(name));
    let cfg = Config {
        cache: Cache { dir: Some(dir), document: false, ..Default::default() },
        load: Load { packages: true, classes: true, ..Default::default() },
        ..config()
    };
    seed_kernel(&cfg);
    cfg
}
