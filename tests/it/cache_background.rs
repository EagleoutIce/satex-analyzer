//! The background builder (`cache.background`, `satex cache build --background`, `satex cache stop`) against a tree of
//! its own.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use satex::cli::cache::background;
use satex::project::config::Config;

/// A scratch directory under the crate's target, never `/tmp`.
fn scratch(name: &str) -> PathBuf {
    crate::support::scratch_dir(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/scratch/cache-background")
            .join(format!("{name}-{}", std::process::id())),
    )
}

pub(crate) fn tree(dir: &Path) -> PathBuf {
    let tree = crate::support::mini_texmf(dir);
    let kernel = tree.join("tex/latex/base/latex.ltx");
    let text = std::fs::read_to_string(&kernel).unwrap();
    std::fs::write(&kernel, text + "\\def\\documentclass#1{}\\def\\begin#1{}\\def\\end#1{}\n").unwrap();
    tree
}

fn setup(name: &str) -> (PathBuf, Config) {
    let dir = scratch(name);
    let tree = tree(&dir);
    let mut cfg = crate::support::mini_config(&tree, &dir.join("cache"));
    cfg.cache.index.common = vec!["demo".into()];
    (dir, cfg)
}

fn files(dir: &Path, part: &str) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(dir)
        .map(|e| e.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    found.retain(|n| n.contains(part));
    found
}

#[test]
fn an_engine_without_a_kernel_tries_no_package() {
    let (dir, cfg) = setup("no-kernel");
    for kernel in walk(&dir).into_iter().filter(|p| p.ends_with("latex.ltx")) {
        std::fs::remove_file(kernel).unwrap();
    }
    let mut out = Vec::new();
    background::run(&cfg, &[], true, &mut out).expect("the builder");
    let log = String::from_utf8(out).unwrap();
    assert!(log.contains("no latex.ltx was found"), "{log}");
    assert!(log.contains("failed: this engine has no kernel to load it in"), "{log}");
    assert!(!dir.join("cache/index/cache-index-demo.tex").exists(), "demo was run: {log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_builder_prepares_kernel_and_packages_resumes_and_takes_no_build_lock() {
    let (dir, cfg) = setup("build");
    let cache = dir.join("cache");
    let mut out = Vec::new();
    background::run(&cfg, &[], true, &mut out).expect("the builder");
    let log = String::from_utf8(out).unwrap();
    assert!(log.contains("kernel (pdftex) … built"), "{log}");
    assert!(log.contains("demo (pdftex) … built"), "{log}");
    assert!(log.contains("done:"), "{log}");
    assert!(!files(&cache, "format-pdftex").is_empty() && !files(&cache, "package-demo").is_empty());
    assert_eq!(background::status(&cache).0, "done");
    assert!(files(&cache, "building.lock").is_empty(), "the builder took a build lock: {:?}", files(&cache, ""));

    let mut again = Vec::new();
    background::run(&cfg, &[], true, &mut again).expect("the builder again");
    let again = String::from_utf8(again).unwrap();
    assert!(again.contains("kernel (pdftex) … fresh") && again.contains("demo (pdftex) … fresh"), "{again}");

    let doc = dir.join("doc.tex");
    let source = "\\usepackage{demo}\n\\demomacro\n";
    std::fs::write(&doc, source).unwrap();
    let mut foreground = cfg.clone();
    foreground.cache.dir = Some(dir.join("foreground"));
    satex::analysis::machine::Machine::analyze(source, Some(&doc), &foreground);
    assert!(!files(&dir.join("foreground"), "building.lock").is_empty(), "the contrast: a foreground run locks");
}

#[test]
fn a_second_builder_ends_at_once_and_stop_holds_until_resumed() {
    let (dir, cfg) = setup("single");
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let held = std::fs::File::create(cache.join("background.run")).unwrap();
    held.lock().expect("the lock");
    let mut out = Vec::new();
    background::run(&cfg, &[], true, &mut out).expect("the second builder");
    assert!(String::from_utf8(out).unwrap().contains("runs already"));
    assert!(files(&cache, "format-").is_empty(), "nothing was built");
    assert!(background::stop(&cache).expect("stop"), "a builder runs");
    drop(held);
    assert_eq!(background::status(&cache).0, "stopped");
    let mut out = Vec::new();
    background::run(&cfg, &[], true, &mut out).expect("resumed");
    let log = String::from_utf8(out).unwrap();
    assert!(log.contains("done:"), "run by hand it resumes: {log}");
    assert_eq!(background::status(&cache).0, "done");
}

#[test]
fn builders_of_other_default_directories_wait_for_the_one_that_runs() {
    let dir = scratch("machine");
    tree(&dir);
    std::fs::write(dir.join("doc.tex"), "\\usepackage{demo}\n\\demomacro\n").unwrap();
    let machine = dir.join("machine.lock");
    let held = std::fs::File::create(&machine).unwrap();
    held.lock().expect("the lock");
    let mut run = command(&dir, &global(&dir, "yes"));
    run.env_remove("SATEX_CACHE").env("XDG_CACHE_HOME", dir.join("xdg")).env("SATEX_BACKGROUND_LOCK", &machine);
    let out = run.args(["-f", "doc.tex", "lint"]).output().expect("satex");
    assert!(!String::from_utf8_lossy(&out.stderr).contains("in the background"), "{out:?}");
    let logs = walk(&dir.join("xdg")).into_iter().filter(|p| p.ends_with("background.log")).count();
    assert_eq!(logs, 0, "a builder started beside the running one");
    drop(held);
    let mut run = command(&dir, &global(&dir, "yes"));
    run.env_remove("SATEX_CACHE").env("XDG_CACHE_HOME", dir.join("xdg")).env("SATEX_BACKGROUND_LOCK", &machine);
    let out = run.args(["-f", "doc.tex", "lint"]).output().expect("satex");
    assert!(String::from_utf8_lossy(&out.stderr).contains("in the background"), "released, it starts: {out:?}");
    let log = walk(&dir.join("xdg")).into_iter().find(|p| p.ends_with("background.log")).expect("its log");
    assert_eq!(settle(log.parent().unwrap()), "done");
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

fn command(dir: &Path, global: &str) -> std::process::Command {
    let config = dir.join("config");
    std::fs::create_dir_all(config.join("satex")).unwrap();
    std::fs::write(config.join("satex/satex.yaml"), global).unwrap();
    std::fs::write(dir.join("satex.yaml"), global).unwrap();
    let mut command = crate::support::satex();
    command
        .current_dir(dir)
        .env_remove("SATEX_NO_SETUP")
        .env_remove("CI")
        .env("HOME", dir)
        .env("XDG_CONFIG_HOME", &config)
        .env("APPDATA", &config)
        .env("SATEX_CACHE", dir.join("cache"));
    command
}

pub(crate) fn global(dir: &Path, background: &str) -> String {
    format!(
        "texmf: {{roots: [{}], kpsewhich: false, fallback: false}}\ncache:\n  document: false\n  background: {background}\n  index: {{common: [demo]}}\nproject: {{ignore_other_configs: false}}\n",
        crate::support::tex_path(&dir.join("texmf-dist"))
    )
}

pub(crate) fn settle(cache: &Path) -> String {
    let deadline = Instant::now() + crate::support::under_load(Duration::from_secs(120));
    while background::running(cache) {
        if Instant::now() > deadline {
            let _ = background::stop(cache);
            while background::running(cache) {
                std::thread::sleep(Duration::from_millis(100));
            }
            return "timed out".into();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    background::status(cache).0
}

#[test]
fn a_run_starts_the_builder_without_waiting_and_never_asks_off_a_terminal() {
    let dir = scratch("spawn");
    tree(&dir);
    std::fs::write(dir.join("doc.tex"), "\\usepackage{demo}\n\\demomacro\n").unwrap();
    let cache = dir.join("cache");

    let asked = command(&dir, &global(&dir, "ask")).args(["-f", "doc.tex", "lint"]).output().expect("satex");
    let config = std::fs::read_to_string(dir.join("config/satex/satex.yaml")).unwrap();
    assert!(config.contains("background: ask"), "untouched: {config}");
    assert!(!String::from_utf8_lossy(&asked.stderr).contains("[Y/n]"));
    assert!(!cache.join("background.log").exists(), "nothing started");

    let run = command(&dir, &global(&dir, "yes")).args(["-f", "doc.tex", "lint"]).output().expect("satex");
    assert!(String::from_utf8_lossy(&run.stderr).contains("in the background"), "{run:?}");
    assert_eq!(settle(&cache), "done", "{}", std::fs::read_to_string(cache.join("background.log")).unwrap_or_default());
    let log = std::fs::read_to_string(cache.join("background.log")).unwrap();
    assert!(log.contains("demo (pdftex) …"), "{log}");

    let again = command(&dir, &global(&dir, "yes")).args(["-f", "doc.tex", "lint"]).output().expect("satex");
    assert!(!String::from_utf8_lossy(&again.stderr).contains("in the background"), "done: nothing to start");
    assert!(!background::running(&cache));

    let status = command(&dir, &global(&dir, "yes")).arg("cache").output().expect("satex cache");
    let text = String::from_utf8_lossy(&status.stdout);
    assert!(text.contains("background") && text.contains("done · cache.background: yes"), "{text}");
}

#[test]
fn a_full_directory_ends_the_builder_full_and_evicts_nothing() {
    let (dir, mut cfg) = setup("bound");
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let theirs = cache.join("package-theirs-v1-aaaa-bbbb.postcard");
    std::fs::write(&theirs, vec![0u8; 4096]).unwrap();
    cfg.limits.cache_size = bytesize::ByteSize::b(4096);
    let mut out = Vec::new();
    background::run(&cfg, &[], true, &mut out).expect("the builder");
    let log = String::from_utf8(out).unwrap();
    assert!(log.contains("full:"), "{log}");
    assert!(background::status(&cache).0.starts_with("full"), "{:?}", background::status(&cache));
    assert!(theirs.exists(), "a document's cache was evicted");
    assert!(files(&cache, "package-demo").is_empty(), "stored past the bound");
}

#[test]
fn a_stop_during_start_holds() {
    let (dir, cfg) = setup("stop-start");
    let cache = dir.join("cache");
    background::stop(&cache).expect("stop");
    let mut out = Vec::new();
    background::run(&cfg, &[], false, &mut out).expect("started by a run");
    assert!(String::from_utf8(out).unwrap().contains("stopped"));
    assert!(files(&cache, "format-").is_empty(), "nothing was built");
    assert_eq!(background::status(&cache).0, "stopped");
    let mut out = Vec::new();
    background::run(&cfg, &[], true, &mut out).expect("by hand");
    assert!(String::from_utf8(out).unwrap().contains("done:"));
}

#[test]
fn a_relative_cache_directory_reaches_the_builder_absolute() {
    let dir = scratch("relative");
    tree(&dir);
    std::fs::write(dir.join("doc.tex"), "\\usepackage{demo}\n\\demomacro\n").unwrap();
    let run = command(&dir, &global(&dir, "yes"))
        .env("SATEX_CACHE", "cache")
        .args(["-f", "doc.tex", "lint"])
        .output()
        .expect("satex");
    let cache = dir.join("cache");
    assert_eq!(settle(&cache), "done", "{run:?}");
    assert!(!files(&cache, "package-demo").is_empty());
}
