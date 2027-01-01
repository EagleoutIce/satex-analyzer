//! Helpers shared by the test modules.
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

pub fn discover(dir: &Path) -> Config {
    bounded(settings(dir))
}

pub fn settings(dir: &Path) -> Config {
    user_config();
    Config::discover(dir)
}

/// Keeps the developer's settings out of a test (macOS has no variable for the folder but `HOME`).
pub fn user_config() -> PathBuf {
    satex::install();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/test-user");
    satex::project::config::USER_CONFIG.get_or_init(|| dir.join("satex/satex.yaml"));
    dir
}

fn bounded(mut cfg: Config) -> Config {
    user_config();
    (cfg.limits.seconds, cfg.limits.probe_seconds) = (0, 0);
    cfg.stubs.clear();
    if cfg.cache.dir.is_none() {
        cfg.cache.dir = Some(test_cache());
    }
    cfg.cache.document = false;
    cfg.cache.rejoin_steps = 0;
    // One fixed clock: runs a second apart, cached or not, agree.
    cfg.clock =
        satex::project::config::Clock::At(time::OffsetDateTime::from_unix_timestamp(1_767_268_800).expect("a date"));
    cfg.limits.steps = 300_000_000;
    // The run stops itself at 4 GiB, counted for the whole test process, so the cgroup never has to kill it.
    cfg.limits.memory = bytesize::ByteSize::gib(4);
    satex::analysis::budget::set_limit(cfg.limits.memory.as_u64());
    // No size bound: at 2 GiB, pruning evicted package caches the next test needs.
    cfg.limits.cache_size = bytesize::ByteSize::b(0);
    cfg.limits.facts = 1_000_000;
    cfg.limits.vertices = 400_000;
    cfg
}

pub fn installed() -> bool {
    satex::project::paths::which("kpsewhich").is_ok()
}

/// Reads the installation's own trees. TeX running beside a test writes to the user's, and satex then rightly drops
/// what it kept, which a test of what an edit keeps must not see.
pub fn unchanging(mut cfg: Config) -> Config {
    let tree = |name: &str| {
        let said = std::process::Command::new("kpsewhich").arg(format!("-var-value={name}")).output();
        PathBuf::from(String::from_utf8(said.expect("kpsewhich runs").stdout).expect("a path").trim())
    };
    let trees = ["TEXMFLOCAL", "TEXMFSYSCONFIG", "TEXMFSYSVAR", "TEXMFDIST"].map(tree);
    assert!(trees[3].is_dir(), "TEXMFDIST is `{}`", trees[3].display());
    cfg.texmf.roots = trees.into();
    cfg
}

pub fn installed_file_has(file: &str, text: &str) -> bool {
    let Ok(out) = std::process::Command::new("kpsewhich").arg(file).output() else { return false };
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    !path.is_empty()
        && std::fs::read(path).is_ok_and(|b| text.is_empty() || b.windows(text.len()).any(|w| w == text.as_bytes()))
}

pub fn kernel_has(cs: &str) -> bool {
    installed_file_has("latex.ltx", cs)
}

pub fn tagging_installed() -> bool {
    installed() && installed_file_has("documentmetadata-support.ltx", "tagging / on")
}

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

pub fn tool_runs(tool: &str, args: &[&str], dir: &Path) -> bool {
    std::process::Command::new(tool).args(args).current_dir(dir).output().is_ok_and(|o| o.status.success())
}

pub fn engine_typeout(source: &str, tag: &str, fallback: &str) -> String {
    engine_typeout_with(source, tag, fallback, &[])
}

pub fn engine_accepts(source: &str) -> bool {
    engine_said(source).is_none_or(|said| !said.lines().any(|l| l.starts_with("! ")))
}

pub fn engine_says(source: &str, text: &str) -> bool {
    engine_said(source).is_none_or(|said| said.contains(text))
}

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

fn engine_said(source: &str) -> Option<String> {
    engine_said_with(source, &[])
}

pub fn engine_typeout_with(source: &str, tag: &str, fallback: &str, flags: &[&str]) -> String {
    engine_typeouts(source, &[(tag, fallback)], flags).remove(0)
}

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

pub fn engine_defines(name: &str) -> bool {
    let source = format!(
        "\\documentclass{{article}}\\typeout{{HAS \\ifcsname {name}\\endcsname yes\\else no\\fi}}\\begin{{document}}\\end{{document}}"
    );
    engine_typeout(&source, "HAS", "yes") == "yes"
}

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

pub fn tex_path(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

/// Whether TeX Live or one of the programs is not on this machine.
pub fn missing(tools: &[&str]) -> bool {
    !installed() || tools.iter().any(|t| satex::project::paths::which(t).is_err())
}

pub fn test_cache() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/test-cache")
}

pub fn satex() -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_satex"));
    // Never the first-start question: a test's stdin may be a terminal.
    command.env("SATEX_CACHE", test_cache()).env("SATEX_NO_SETUP", "1");
    command.env("XDG_CONFIG_HOME", user_config()).env("APPDATA", user_config());
    command.env("CI", "1");
    for of_caller in ["NO_COLOR", "CLICOLOR", "CLICOLOR_FORCE", "COLUMNS", "LINES"] {
        command.env_remove(of_caller);
    }
    command
}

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

/// A child run under a short `limits.seconds` is cut before it stores the kernel, so the cache is built here with no
/// time limit.
pub fn warm_suite_kernel() {
    static DONE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    DONE.get_or_init(|| warm_kernel("\\documentclass{article}\n\\begin{document}x\\end{document}\n", &[]));
}

pub fn warm_kernel(text: &str, sets: &[&str]) {
    let dir = scratch_dir(tmp_root().join("warm-suite-kernel"));
    std::fs::write(dir.join("main.tex"), text).expect("the warming document");
    let sets = ["limits.seconds=0"].iter().chain(sets).flat_map(|s| ["--set", s]);
    let _ = satex().args(["lint", "-f", "main.tex"]).args(sets).current_dir(&dir).output();
}

/// What [`spin`] takes on the machine the limits of the tests were found on.
const SPIN: std::time::Duration = std::time::Duration::from_micros(2200);

fn spin() -> std::time::Duration {
    let began = std::time::Instant::now();
    let mut x = 1_u32;
    for i in 0..3_000_000 {
        x = std::hint::black_box((x ^ i).wrapping_mul(16_777_619));
    }
    began.elapsed()
}

/// How much longer than there anything takes now, at least 1: an idle machine can be slow too.
fn load() -> f64 {
    let mut spins = [spin(), spin(), spin()];
    spins.sort_unstable();
    let speed = (spins[1].as_secs_f64() / SPIN.as_secs_f64()).max(1.0);
    let load = std::fs::read_to_string("/proc/loadavg").ok().and_then(|l| l.split(' ').next()?.parse::<f64>().ok());
    let cores = std::thread::available_parallelism().map_or(1, usize::from) as f64;
    // no load to read (macOS, Windows): a busy machine is assumed
    speed * load.map_or(3.0, |l| (l / cores).max(1.0))
}

/// How long to wait for something that comes within `bound` on an idle machine: five times that, and
/// more under load. Only a test that fails waits it out. What a test's own work may cost is
/// [`worked`], never the clock: the clock counts the other jobs of the machine too.
pub fn under_load(bound: std::time::Duration) -> std::time::Duration {
    bound.mul_f64(5.0 * load())
}

/// A limit measured on an idle machine (three times the median), stretched by the machine's load.
pub fn limit(idle: std::time::Duration) -> std::time::Duration {
    idle.mul_f64(load())
}

pub fn worked() -> std::time::Duration {
    static BEGAN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let began = *BEGAN.get_or_init(std::time::Instant::now);
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|s| s.split(' ').next()?.parse().ok())
        .map_or_else(|| began.elapsed() / 5, std::time::Duration::from_nanos)
}

pub fn pause(least: std::time::Duration) {
    std::thread::sleep(least.mul_f64(load()));
}

pub fn settled(pid: u32, least: std::time::Duration) {
    // Fields 14 and 15 of proc(5) `stat`, in ticks, after the name in parentheses.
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

/// `PATH` with a `name` that only fails, before the real one.
#[cfg(unix)]
pub fn broken_tool(dir: &std::path::Path, name: &str) -> std::ffi::OsString {
    use std::os::unix::fs::PermissionsExt;
    let tool = dir.join(name);
    std::fs::write(&tool, "#!/bin/sh\necho broken tool >&2\nexit 1\n").expect("a tool");
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).expect("an executable tool");
    let rest = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::iter::once(dir.to_path_buf()).chain(std::env::split_paths(&rest))).expect("a path")
}

pub fn scratch_dir(dir: PathBuf) -> PathBuf {
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

pub fn seed_kernel(cfg: &Config) {
    seed_kernel_in(cfg, &test_cache())
}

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
    let interpreter = |p: &Path| p.file_name().and_then(|n| n.to_str()?.split('-').nth(3).map(String::from));
    let own = file.as_deref().and_then(interpreter);
    let others = std::fs::read_dir(&shared).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with("format-") && name.ends_with(".postcard") && own.is_some() && interpreter(p) == own
    });
    link_kernels(file.iter().cloned().chain(others), &dir);
}

pub fn alone(mut cfg: Config) -> Config {
    static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    cfg.cache.dir = Some(scratch_dir(tmp_root().join(format!("alone-{n}"))));
    seed_kernel(&cfg);
    cfg
}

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

/// The path is part of the kernel cache's key, so it must be the same in every run, unlike [`tmp_root`].
pub fn stable_dir(name: &str) -> PathBuf {
    scratch_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/stable").join(name))
}

pub fn definition<'a>(analysis: &'a Analysis, name: &str) -> Option<&'a satex::analysis::facts::Definition> {
    analysis.facts.defs.iter().find(|d| analysis.interner.name(d.name) == name)
}

pub fn body(analysis: &Analysis, name: &str) -> String {
    definition(analysis, name)
        .and_then(|d| d.mac.as_ref())
        .map(|m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
        .unwrap_or_default()
}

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

pub fn last_definition<'a>(analysis: &'a Analysis, name: &str) -> Option<&'a satex::analysis::facts::Definition> {
    analysis.facts.defs.iter().rev().find(|d| analysis.interner.name(d.name) == name)
}

pub fn last_body(analysis: &Analysis, name: &str) -> String {
    last_definition(analysis, name)
        .and_then(|d| d.mac.as_ref())
        .map(|m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
        .unwrap_or_default()
}

pub fn defined(analysis: &Analysis, name: &str) -> bool {
    analysis.interner.lookup(name).is_some_and(|sym| analysis.env.defined(sym) == Some(true))
}

pub fn presence(analysis: &Analysis, name: &str) -> &'static str {
    match (defined(analysis, name), maybe_defined(analysis, name)) {
        (true, _) => "1",
        (false, true) => "?",
        _ => "0",
    }
}

pub fn maybe_defined(analysis: &Analysis, name: &str) -> bool {
    !undefined(analysis, name)
}

pub fn undefined(analysis: &Analysis, name: &str) -> bool {
    !analysis.interner.lookup(name).is_some_and(|sym| analysis.env.is_defined(sym))
}

// Without a format the catcodes are INITEX's (tex.web § 232).
pub const PRELUDE: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\^=7 ";

pub fn unknown_positions(mut cfg: Config) -> Config {
    cfg.analysis.assume_positions = false;
    cfg
}

pub fn analyze_plain(source: &str) -> Analysis {
    satex::analysis::machine::Machine::analyze(&format!("{PRELUDE}{source}"), None, &bare())
}

pub fn analyze_kernel(source: &str) -> Analysis {
    let cfg = Config { load: Load { packages: false, classes: false, ..Default::default() }, ..config() };
    satex::analysis::machine::Machine::analyze(source, None, &cfg)
}

/// `cfg` on this installation, except that pdfTeX's font map names no EC font, as without cm-super.
pub fn without_cm_super(mut cfg: Config) -> Config {
    static TREE: std::sync::OnceLock<(PathBuf, Vec<PathBuf>)> = std::sync::OnceLock::new();
    let (tree, roots) = TREE.get_or_init(|| {
        let tree = scratch_dir(tmp_root().join("no-cm-super"));
        let map = tree.join("fonts/map/pdftex/updmap");
        std::fs::create_dir_all(&map).expect("the map's folder");
        std::fs::write(map.join("pdftex.map"), "cmr10 CMR10 <cmr10.pfb\n").expect("the map");
        (tree, analyze_latex("").distribution.roots.clone())
    });
    cfg.texmf.roots = std::iter::once(tree).chain(roots).cloned().collect();
    cfg
}

pub fn analyze_latex(source: &str) -> Analysis {
    satex::analysis::machine::Machine::analyze(source, None, &config())
}

pub fn assert_clean(source: &str) {
    let gaps = broken_gaps(&analyze_latex(source));
    assert!(gaps.is_empty(), "broken gaps: {gaps:?}");
}

pub fn assert_body(source: &str, name: &str, expected: &str) {
    assert_eq!(last_body(&analyze_latex(source), name), expected, "\\{name}");
}

pub fn assert_lint(source: &str, code: &str, count: usize) {
    let found: Vec<String> = satex::linter::lint(&analyze_latex(source))
        .iter()
        .filter(|f| f.get("code").and_then(|c| c.as_str()) == Some(code))
        .map(|f| f.get("message").and_then(|m| m.as_str()).unwrap_or_default().to_string())
        .collect();
    assert_eq!(found.len(), count, "{code}: {found:?}");
}

pub fn names(analysis: &Analysis) -> Vec<String> {
    analysis.facts.defs.iter().map(|d| analysis.interner.name(d.name).to_string()).collect()
}

pub fn depth_of(analysis: &Analysis, name: &str) -> Option<u16> {
    definition(analysis, name).map(|d| d.depth)
}

pub fn diagnosed(analysis: &Analysis, code: &str) -> Vec<String> {
    analysis.facts.diagnostics.iter().filter(|d| code == d.code).map(|d| d.message.clone()).collect()
}

pub fn broken_gaps(analysis: &Analysis) -> Vec<String> {
    analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| d.severity == satex::analysis::facts::Severity::Unsupported)
        .map(|d| format!("{}: {}", d.code, d.message))
        .collect()
}

pub fn codes(analysis: &Analysis) -> Vec<String> {
    satex::linter::lint(analysis)
        .iter()
        .filter(|f| f.get("origin").and_then(|o| o.as_str()) == Some("document"))
        .filter_map(|f| f.get("code").and_then(|c| c.as_str()).map(str::to_string))
        .collect()
}

pub fn marks(analysis: &Analysis) -> Vec<String> {
    analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == satex::engine::builtins::OccKind::Message && o.key.starts_with("mark "))
        .map(|o| o.key.clone())
        .collect()
}

pub type BodyRow = (&'static str, &'static str, &'static [(&'static str, &'static str)]);
pub type PairRow = (&'static str, &'static [(&'static str, &'static str)]);

/// `items`, of which there must be some: a loop over missing data passes.
pub fn some<C: IntoIterator>(items: C, what: &str) -> Vec<C::Item> {
    let items: Vec<_> = items.into_iter().collect();
    assert!(!items.is_empty(), "no {what}: a check of none proves nothing");
    items
}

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

pub fn assert_r(source: &str, expected: &str) {
    let analysis = analyze_plain(source);
    let def = last_definition(&analysis, "R").expect("\\R is defined");
    let got: String = last_body(&analysis, "R").split_whitespace().collect();
    assert_eq!(got, expected.split_whitespace().collect::<String>(), "\\R");
    assert!(def.certain, "\\R is not certain");
}

/// A cache of its own, since other tests' caches must not change what a budget measures.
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
