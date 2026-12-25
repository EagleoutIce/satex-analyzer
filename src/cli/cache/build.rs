//! `satex cache build` interprets the kernel and the configured or named packages once, so later runs start from their caches.
//! `--preamble` builds a format cache from a preamble file instead.

use std::io::Write;
use std::path::Path;
use std::time::Instant;

use crate::analysis::machine::Machine;
use crate::cli::render;
use crate::project::config::{Config, Engine};

/// What one item came to: the kernel or a package, for one engine.
pub struct Prepared {
    pub engine: &'static str,
    pub package: String,
    /// `fresh`, `built`, `rebuilt` or `failed`.
    pub outcome: &'static str,
    /// Why a cache was rejected or could not be stored.
    pub reason: Option<String>,
    /// The package cache's state as the run reported it.
    pub state: String,
    pub seconds: f64,
    pub bytes: u64,
}

impl Prepared {
    /// Whether a cache was written, anew or in place of one.
    pub fn built(&self) -> bool {
        matches!(self.outcome, "built" | "rebuilt")
    }
}

/// The preamble a package cache is prepared in: the configured class, nothing else.
fn preamble_of(class: &str, package: &str) -> String {
    format!("\\documentclass{{{class}}}\n\\usepackage{{{package}}}\n\\begin{{document}}\n\\end{{document}}\n")
}

/// The package caches a directory holds for `package`, and their size.
fn stored(directory: &Path, package: &str) -> (usize, u64) {
    use crate::caches::format::{cache_entries, cache_holds, is_current_cache, tally};
    tally(cache_entries(directory).filter(|(n, ..)| cache_holds(n) == Some(package) && is_current_cache(n)))
}

/// What a run's reports for `package` say happened to its cache.
fn outcome_of(states: &[&str], exhausted: bool) -> (&'static str, Option<String>) {
    let stale = states
        .iter()
        .find_map(|s| {
            let partial = s.strip_suffix("), rest stored").and_then(|s| s.split_once(" (")).map(|(_, why)| why);
            s.strip_prefix("stale: ").or(partial)
        })
        .map(str::to_string);
    let failed = states.iter().find_map(|s| s.strip_prefix("not stored: ")).map(str::to_string);
    if states.contains(&"cached") {
        ("fresh", None)
    } else if states.iter().any(|s| s.ends_with("rest stored")) {
        ("rebuilt", Some(stale.unwrap_or_else(|| "part of it no longer fits".into())))
    } else if let Some(reason) = failed {
        ("failed", Some(reason))
    } else if states.contains(&"stored") {
        match stale {
            Some(reason) => ("rebuilt", Some(reason)),
            None => ("built", None),
        }
    } else if exhausted {
        ("failed", Some("the analysis ran out of budget".into()))
    } else {
        ("failed", Some("it is not loaded where a cache can serve it".into()))
    }
}

/// Packages prepared at once: `limits.threads` (every processor at 0), capped so `limits.memory`
/// holds [`MEMORY_PER_WORKER`] each, since the budget counts the whole process.
fn workers(cfg: &Config) -> usize {
    let threads = cfg.limits.workers(usize::MAX);
    let memory = cfg.limits.memory.as_u64();
    let fit = if memory == 0 { threads } else { (memory / MEMORY_PER_WORKER).max(1) as usize };
    threads.min(fit).max(1)
}

/// What one package's analysis may hold, when several share `limits.memory`.
const MEMORY_PER_WORKER: u64 = 1 << 30;

/// A package is worth pre-warming once ordinary runs left at least this much cache behind it.
/// Cache size tracks what a package costs to hold and replay. On this project's cache directory the cut
/// falls between routine packages (graphicx, article: under half a megabyte) and those whose first load
/// stalls an interactive run (amsmath, hyperref, xcolor: several megabytes). Below it, `cache.index.auto`
/// catching a package on first use is good enough; `cache build` is for packages where that use is the problem.
pub(crate) const EXPENSIVE_BYTES: u64 = 1_000_000;

/// How many of the packages installed packages load most `cache build`
/// prepares when nothing is configured and nothing measured yet.
const COMMON: usize = 24;

/// Why no package of an engine is prepared.
const NO_KERNEL: &str = "this engine has no kernel to load it in";

/// What `cache build` prepares when nothing is configured or named: the packages whose cache files in `dir`
/// total at least `threshold` bytes, most expensive first. Ordinary runs (`cache.index.auto`) measure these,
/// not a list of names.
pub(crate) fn discover_expensive(dir: &Path, threshold: u64) -> Vec<(String, u64)> {
    let mut totals: crate::fixed::HashMap<String, u64> = crate::fixed::HashMap::default();
    for (name, _, meta) in crate::caches::format::cache_entries(dir) {
        if let Some(package) = crate::caches::format::cache_holds(&name) {
            *totals.entry(package.to_string()).or_default() += meta.len();
        }
    }
    let mut found: Vec<(String, u64)> = totals.into_iter().filter(|(_, bytes)| *bytes >= threshold).collect();
    found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    found
}

/// The engines whose kernel caches `dir` holds (`format-<engine>-…`).
fn engines_used(dir: &Path) -> Vec<Engine> {
    let mut used: Vec<Engine> = crate::caches::format::cache_entries(dir)
        .filter_map(|(name, ..)| Engine::from_program(name.strip_prefix("format-")?.split('-').next()?))
        .collect();
    used.sort_by_key(|e| e.as_str());
    used.dedup();
    used
}

/// Analyze one package in its canonical preamble, on the calling thread.
fn prepare_one(run: &Config, base: &Path, directory: &Path, package: &str) -> Prepared {
    let started = Instant::now();
    let source = preamble_of(&run.cache.index.class, package);
    let safe: String = package.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let path = base.join(format!("cache-index-{safe}.tex"));
    if let Err(e) = crate::util::write_atomic(&path, source.as_bytes()) {
        return Prepared {
            engine: "",
            package: package.to_string(),
            outcome: "failed",
            reason: Some(format!("{}: {e}", path.display())),
            state: String::new(),
            seconds: 0.0,
            bytes: 0,
        };
    }
    let analysis = Machine::analyze(&source, Some(&path), run);
    let states: Vec<&str> =
        analysis.package_caches.iter().filter(|(name, ..)| name == package).map(|(.., state)| state.as_str()).collect();
    let (outcome, reason) = outcome_of(&states, analysis.exhausted);
    let (_, bytes) = stored(directory, package);
    Prepared {
        engine: analysis.plugins.engine.as_str(),
        package: package.to_string(),
        outcome,
        reason,
        state: states.join(", then "),
        seconds: started.elapsed().as_secs_f64(),
        bytes,
    }
}

/// What building one engine's kernel came to.
fn kernel_outcome(kernel: &crate::analysis::machine::Analysis, seconds: f64) -> Prepared {
    let (outcome, reason) = match &kernel.format {
        Some(f) if f.cached => ("fresh", None),
        Some(f) if f.complete() && !kernel.facts.diagnostics.iter().any(|d| d.code == "format-truncated") => {
            ("built", None)
        }
        Some(_) => ("failed", Some("latex.ltx was not read to the end".to_string())),
        None => ("failed", Some("no latex.ltx was found".to_string())),
    };
    Prepared {
        engine: kernel.plugins.engine.as_str(),
        package: "kernel".into(),
        outcome,
        reason,
        state: String::new(),
        seconds,
        bytes: 0,
    }
}

/// Interprets the kernel, replacing its cache, and the given packages (or `cache.index`'s configured ones
/// when `packages` is empty), for every given or configured engine.
/// A package cache is rebuilt only when missing or stale, unless `refresh` rebuilds all.
/// `preamble` builds a format cache from that file on top of the kernel, as `mylatexformat` dumps one.
/// `progress` hears the plan and each item as it is done.
pub fn prepare(
    cfg: &Config,
    refresh: bool,
    packages: &[String],
    engines: &[Engine],
    preamble: Option<&Path>,
    progress: &mut dyn FnMut(&str),
) -> Result<Vec<Prepared>, String> {
    let directory = crate::caches::format::cache_dir(cfg).ok_or(super::NO_DIRECTORY)?;
    let base = directory.join("index");
    crate::util::private_dir(&base).map_err(|e| format!("{}: {e}", base.display()))?;
    // Nothing configured or named: prepare what ordinary runs (`cache.index.auto`) found expensive,
    // read from their caches. A fresh cache directory has none yet: then the packages installed packages load most.
    let discovered: Vec<String>;
    let background = cfg.cache.index.background;
    let packages: &[String] = match preamble {
        Some(_) => &[],
        None if packages.is_empty() && cfg.cache.index.packages.is_empty() => {
            let trees = crate::caches::distribution::discover(&cfg.distribution_request());
            // The background builder takes every package runs here loaded;
            // `cache build` only the expensive ones.
            let threshold = if background { 1 } else { EXPENSIVE_BYTES };
            let found: Vec<_> =
                discover_expensive(&directory, threshold).into_iter().filter(|(n, _)| !n.contains('.')).collect();
            let most = if background { cfg.cache.index.most_loaded } else { COMMON };
            let installed = || {
                crate::caches::exports::Exports::of(
                    &trees.distribution.roots,
                    Some(&directory),
                    &cfg.conventions.definers,
                )
                .most_loaded(most)
            };
            let measured: Vec<String> = if found.is_empty() || background {
                // Nothing measured yet, or the background builder, which
                // goes on to what the packages on disk load most.
                let common = installed();
                progress(&format!("the {} packages installed packages load most: {}", common.len(), common.join(", ")));
                found.iter().map(|(name, _)| name.clone()).chain(common).collect()
            } else {
                progress(&format!(
                    "discovered from what ran here already, at least {} each: {}",
                    bytesize::ByteSize(threshold),
                    found
                        .iter()
                        .map(|(name, bytes)| format!("{name} ({})", bytesize::ByteSize(*bytes)))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                found.into_iter().map(|(name, _)| name).collect()
            };
            // `cache.index.common`, as far as it is installed, comes first.
            let common: Vec<String> =
                cfg.cache.index.common.iter().filter(|n| trees.get(&format!("{n}.sty")).is_some()).cloned().collect();
            if !common.is_empty() {
                progress(&format!("cache.index.common, installed: {}", common.join(", ")));
            }
            let mut seen: crate::fixed::HashSet<String> = Default::default();
            discovered = common.into_iter().chain(measured).filter(|n| seen.insert(n.clone())).collect();
            &discovered[..]
        }
        None if packages.is_empty() => &cfg.cache.index.packages[..],
        None => packages,
    };
    let engines: Vec<Option<Engine>> = match (engines, &cfg.cache.index.engines[..]) {
        // The background builder: every engine whose kernel is cached here.
        ([], []) if background => {
            let mut used: Vec<Option<Engine>> = engines_used(&directory).into_iter().map(Some).collect();
            if used.is_empty() {
                used.push(cfg.engine);
            }
            used
        }
        ([], []) => vec![cfg.engine],
        ([], configured) => configured.iter().copied().map(Some).collect(),
        (given, _) => given.iter().copied().map(Some).collect(),
    };
    let total = engines.len() * (packages.len() + 1);
    let name_of = |engine: Option<Engine>| engine.map_or("the engine in effect", |e| e.as_str());
    progress(&format!(
        "plan: the kernel{} and {} for {}, {}, into {}",
        preamble.map(|p| format!(" with preamble {}", p.display())).unwrap_or_default(),
        crate::util::plural(packages.len(), "package"),
        crate::util::plural(engines.len(), "engine"),
        crate::util::plural(total, "item"),
        directory.display()
    ));
    for engine in &engines {
        for package in packages {
            let (count, _) = stored(&directory, package);
            let state = match (refresh, count) {
                (true, _) => "rebuild",
                (false, 0) => "missing",
                (false, _) => "cached, checked when reached",
            };
            progress(&format!("  {package} ({}): {state}", name_of(*engine)));
        }
    }
    let runs: Vec<Config> = engines
        .iter()
        .map(|engine| {
            let mut run = cfg.clone();
            run.engine = engine.or(cfg.engine);
            run.cache.dir = Some(directory.clone());
            run.cache.index.building = true;
            run.cache.index.refresh = refresh;
            if let Some(preamble) = preamble {
                run.preload = Some(preamble.to_path_buf());
            }
            run
        })
        .collect();
    let mut prepared = Vec::new();
    let mut done = 0;
    // What the background builder did not reach: stopped or full.
    let skipped = |run: &Config, package: &str| Prepared {
        engine: run.engine.map_or("", |e| e.as_str()),
        package: package.to_string(),
        outcome: "skipped",
        reason: None,
        state: String::new(),
        seconds: 0.0,
        bytes: 0,
    };
    if background && super::background::should_stop(cfg, &directory) {
        return Ok(runs
            .iter()
            .flat_map(|run| std::iter::once("kernel").chain(packages.iter().map(String::as_str)).map(move |p| (run, p)))
            .map(|(run, p)| skipped(run, p))
            .collect());
    }
    // The kernels first, one thread per engine (they share nothing). Each replaces its cache: a run that
    // interprets `latex.ltx` leaves a state that differs from an installed one, so packages read in it
    // would be keyed for no later run. Then the class every package is prepared after, so workers find it cached.
    let class = format!("\\documentclass{{{}}}\n\\begin{{document}}\n\\end{{document}}\n", cfg.cache.index.class);
    // The engines without a kernel: no run of a package in one could store a cache, and each would build the kernel anew.
    let mut without: Vec<usize> = Vec::new();
    let (send, receive) = std::sync::mpsc::channel::<(usize, Prepared)>();
    std::thread::scope(|scope| {
        for (at, run) in runs.iter().enumerate() {
            let (base, class, send) = (&base, &class, send.clone());
            std::thread::Builder::new()
                .stack_size(cfg.limits.stack.as_u64() as usize)
                .spawn_scoped(scope, move || {
                    // The background builder builds a kernel only when missing or stale.
                    let mut rebuild = run.clone();
                    rebuild.cache.rebuild = !background;
                    let started = Instant::now();
                    let kernel = Machine::analyze("", Some(&base.join("kernel.tex")), &rebuild);
                    let outcome = kernel_outcome(&kernel, started.elapsed().as_secs_f64());
                    if !packages.is_empty() && outcome.outcome != "failed" {
                        let _ = Machine::analyze(class, Some(&base.join("class.tex")), run);
                    }
                    let _ = send.send((at, outcome));
                })
                .expect("a kernel thread");
        }
        drop(send);
        // Each kernel is reported as it finishes.
        for (at, entry) in receive {
            done += 1;
            if entry.outcome == "failed" {
                without.push(at);
            }
            progress(&format!(
                "[{done}/{total}] kernel ({}) … {}{} in {:.1} s",
                entry.engine,
                entry.outcome,
                entry.reason.as_ref().map(|r| format!(": {r}")).unwrap_or_default(),
                entry.seconds
            ));
            prepared.push(entry);
        }
    });
    if packages.is_empty() {
        return Ok(prepared);
    }
    for &at in &without {
        done += packages.len();
        progress(&format!(
            "[{done}/{total}] {} ({}) … failed: {NO_KERNEL}",
            crate::util::plural(packages.len(), "package"),
            name_of(engines[at])
        ));
        let failed =
            |package| Prepared { outcome: "failed", reason: Some(NO_KERNEL.into()), ..skipped(&runs[at], package) };
        prepared.extend(packages.iter().map(|package| failed(package)));
    }
    // Every package of every other engine from one pool of workers.
    let runs = runs.iter().enumerate().filter(|(at, _)| !without.contains(at)).map(|(_, run)| run);
    let items: Vec<(&Config, &String)> = runs.flat_map(|run| packages.iter().map(move |p| (run, p))).collect();
    // One background worker: it should cost the machine little.
    let workers = if background { 1 } else { workers(cfg).min(items.len()).max(1) };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let (send, receive) = std::sync::mpsc::channel::<Prepared>();
    let (base, directory, items) = (&base, &directory, &items);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let send = send.clone();
            let next = &next;
            std::thread::Builder::new()
                .stack_size(cfg.limits.stack.as_u64() as usize)
                .spawn_scoped(scope, move || {
                    while !(background && super::background::should_stop(cfg, directory))
                        && let Some((run, package)) = items.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                    {
                        let _ = send.send(prepare_one(run, base, directory, package));
                    }
                })
                .expect("a package thread");
        }
        drop(send);
        for entry in receive {
            done += 1;
            let seconds = entry.seconds;
            let detail = match (entry.outcome, &entry.reason) {
                ("fresh", _) => "fresh, skipped".to_string(),
                ("built", _) => format!("built in {seconds:.1} s, {}", bytesize::ByteSize(entry.bytes)),
                ("rebuilt", Some(r)) => {
                    format!("rejected: {r}, rebuilt in {seconds:.1} s, {}", bytesize::ByteSize(entry.bytes))
                }
                (_, Some(r)) => format!("failed: {r}"),
                (outcome, None) => outcome.to_string(),
            };
            progress(&format!("[{done}/{total}] {} ({}) … {detail}", entry.package, entry.engine));
            prepared.push(entry);
        }
    });
    let reached = next.load(std::sync::atomic::Ordering::Relaxed).min(items.len());
    prepared.extend(items[reached..].iter().map(|(run, package)| skipped(run, package)));
    Ok(prepared)
}

pub fn run(
    cfg: &Config,
    refresh: bool,
    packages: &[String],
    engines: &[Engine],
    preamble: Option<&Path>,
    json: bool,
    out: &mut impl Write,
) -> Result<(), String> {
    let started = Instant::now();
    let mut progress = |line: &str| {
        if !json {
            crate::util::progress::note!("{line}");
        }
    };
    let prepared = prepare(cfg, refresh, packages, engines, preamble, &mut progress)?;
    let count = |outcome: &str| prepared.iter().filter(|p| p.outcome == outcome).count();
    let built = prepared.iter().filter(|p| p.built()).count();
    let bytes: u64 = prepared.iter().map(|p| p.bytes).sum();
    if json {
        let items: Vec<serde_json::Value> = prepared
            .iter()
            .map(|p| {
                serde_json::json!({
                    "engine": p.engine,
                    "item": p.package,
                    "outcome": p.outcome,
                    "reason": p.reason,
                    "seconds": p.seconds,
                    "bytes": p.bytes,
                })
            })
            .collect();
        let summary = serde_json::json!({
            "items": items,
            "built": built,
            "fresh": count("fresh"),
            "failed": count("failed"),
            "bytes": bytes,
            "seconds": started.elapsed().as_secs_f64(),
        });
        let _ = write!(out, "{}", crate::cli::json_text(&summary)?);
        return Ok(());
    }
    let _ = writeln!(
        out,
        "{} {} built, {} fresh, {} failed, {} of package caches, {:.1} s",
        render::label("cache build"),
        built,
        count("fresh"),
        count("failed"),
        bytesize::ByteSize(bytes),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_name_is_read_back_out_of_its_cache_file_name() {
        let holds = crate::caches::format::cache_holds;
        assert_eq!(holds("package-xcolor-da1b2c3d4e5f6a7b8-0123456789abcdef.postcard"), Some("xcolor"));
        assert_eq!(holds("package-koma-script-dabcd1234-1234abcd.postcard"), Some("koma-script"));
        assert_eq!(holds("format-pdftex-2026-dabcd-0123.postcard"), None, "not a package cache");
        assert_eq!(holds("package-xcolor-dabcd-0123.lock"), None, "a lock file, not a cache");
    }

    /// `cache build` reports a package as cached by the files `stored` counts: `koma` must not count
    /// `koma-script`'s caches (a shared name prefix), nor locks or caches of another satex build.
    #[test]
    fn stored_counts_only_this_builds_caches_of_exactly_that_package() {
        let dir = std::env::temp_dir().join(format!("satex-cache-stored-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let key = crate::caches::format::cache_key();
        std::fs::write(dir.join(format!("package-koma-script-{key}-1.postcard")), [0u8; 100]).unwrap();
        std::fs::write(dir.join(format!("package-koma-{key}-1.lock")), []).unwrap();
        std::fs::write(dir.join("package-koma-d00-1.postcard"), [0u8; 50]).unwrap();
        assert_eq!(stored(&dir, "koma"), (0, 0), "nothing of koma's own");
        std::fs::write(dir.join(format!("package-koma-{key}-2.postcard")), [0u8; 7]).unwrap();
        assert_eq!(stored(&dir, "koma"), (1, 7));
        assert_eq!(stored(&dir, "koma-script"), (1, 100));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discovery_finds_only_what_exceeds_the_threshold_and_sums_a_packages_files() {
        let dir = std::env::temp_dir().join(format!("satex-cache-discover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        // Two cache files for the same package (different resolved paths or
        // engines) add up.
        std::fs::write(dir.join("package-big-aaaa-1111.postcard"), vec![0u8; 600]).unwrap();
        std::fs::write(dir.join("package-big-aaaa-2222.postcard"), vec![0u8; 600]).unwrap();
        std::fs::write(dir.join("package-small-bbbb-3333.postcard"), vec![0u8; 100]).unwrap();
        std::fs::write(dir.join("package-small-bbbb-3333.lock"), vec![]).unwrap();

        let found = discover_expensive(&dir, 1000);
        assert_eq!(found, vec![("big".to_string(), 1200)], "only the package over the threshold, summed: {found:?}");

        let none = discover_expensive(&dir, 10_000);
        assert!(none.is_empty(), "nothing on a fresh or light machine: {none:?}");
    }
}
