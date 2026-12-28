use std::io::{BufRead, Write};
use std::path::Path;

pub use crate::caches::background::*;
use crate::cli::ask;
use crate::project::config::{Config, Consent};

/// asks only on terminals, so piped output never waits
pub fn at_start(cfg: &Config, may_ask: bool) {
    if opted_out(|name| std::env::var_os(name)) {
        return;
    }
    let interactive = ask::possible(may_ask);
    let Ok(exe) = std::env::current_exe() else { return };
    let global = crate::project::config::global_config_file();
    offer(cfg, interactive, global.as_deref(), &exe, &mut std::io::stdin().lock(), &mut std::io::stderr());
}

pub fn offer(
    cfg: &Config,
    interactive: bool,
    global: Option<&Path>,
    exe: &Path,
    input: &mut impl BufRead,
    out: &mut impl Write,
) -> Consent {
    let Some(dir) = crate::caches::format::enabled_cache_dir(cfg) else { return Consent::No };
    let mut choice = cfg.cache.background;
    if choice == Consent::Ask {
        choice = recorded(&dir).unwrap_or(Consent::Ask);
    }
    if choice == Consent::Ask && interactive {
        let question = format!("{} [Y/n]", question(cfg, &dir, global));
        let Some(answer) = ask::ask(&question, Some(Consent::Yes), input, out) else { return Consent::Ask };
        choice = answer;
        let kept = global.ok_or_else(|| "no global config directory".to_string()).and_then(|f| record(f, choice));
        if let Err(why) = kept {
            let _ = crate::util::private_dir(&dir)
                .and_then(|()| crate::util::write_atomic(&file(&dir, "answer"), choice.as_str().as_bytes()));
            let _ = writeln!(
                out,
                "satex: {why}. Add `cache: {{background: {}}}` to the global config to keep it there",
                choice.as_str()
            );
        }
    }
    if choice == Consent::Yes {
        match start(cfg, &dir, exe) {
            Ok(Some(_)) => {
                let line = "satex: preparing caches in the background";
                let _ = match crate::util::progress::terminal(std::io::stderr()) {
                    true => writeln!(out, "{}", crate::cli::render::report(line)),
                    false => writeln!(out, "{line}"),
                };
            }
            Ok(None) => {}
            Err(why) => {
                let _ = writeln!(out, "satex: the background build did not start: {why}");
            }
        }
    }
    choice
}

pub(crate) use crate::caches::format::full;

pub(crate) fn should_stop(cfg: &Config, dir: &Path) -> bool {
    file(dir, "stop").exists() || !file(dir, "run").exists() || full(cfg, dir)
}

/// Ends at once when another runs. Run `by_hand`, it clears the stop.
pub fn run(
    cfg: &Config,
    engines: &[crate::project::config::Engine],
    by_hand: bool,
    out: &mut impl Write,
) -> Result<(), String> {
    let shared = match std::env::var_os(STARTED_BY_RUN) {
        Some(_) => std::env::var_os(LOCK_VAR).is_some(),
        None => default_dir(cfg),
    };
    let dir = crate::caches::format::cache_dir(cfg).ok_or(super::NO_DIRECTORY)?;
    let dir = std::path::absolute(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    crate::util::private_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let Some(lock) = try_lock(&file(&dir, "run")).map_err(|e| e.to_string())? else {
        let _ = writeln!(out, "a background build runs already");
        return Ok(());
    };
    let machine = match machine_lock().filter(|_| shared) {
        Some(lock) => try_lock(&lock).map_err(|e| e.to_string())?.map(Some),
        None => Some(None),
    };
    let Some(machine) = machine else {
        let _ = writeln!(out, "a background build for another cache runs already");
        return Ok(());
    };
    if by_hand {
        let _ = std::fs::remove_file(file(&dir, "stop"));
    }
    if file(&dir, "stop").exists() {
        set_state(&dir, "stopped");
        let _ = writeln!(out, "stopped");
        return Ok(());
    }
    set_state(&dir, "started");
    let mut run = cfg.clone();
    run.cache.dir = Some(dir.clone());
    run.cache.index.background = true;
    run.limits.threads = 1;
    let mut progress = |line: &str| {
        let _ = writeln!(out, "{line}");
    };
    let prepared = match super::build::prepare(&run, false, &[], engines, None, &mut progress) {
        Ok(prepared) => prepared,
        Err(why) => {
            set_state(&dir, "failed");
            return Err(why);
        }
    };
    let built = prepared.iter().filter(|p| p.built()).count();
    let end = match prepared.iter().any(|p| p.outcome == "skipped") {
        false => "done",
        true if file(&dir, "stop").exists() => "stopped",
        true => "full",
    };
    set_state(&dir, end);
    // unlocked first: a child forked meanwhile shares the open file until it execs and would keep the lock held
    let _ = (lock.unlock(), machine.map(|m| m.unlock()));
    let _ = writeln!(out, "{end}: {built} built of {}", crate::util::plural(prepared.len(), "item"));
    Ok(())
}

pub fn stop(dir: &Path) -> Result<bool, String> {
    crate::util::private_dir(dir).map_err(|e| e.to_string())?;
    crate::util::write_atomic(&file(dir, "stop"), b"").map_err(|e| e.to_string())?;
    Ok(running(dir))
}

pub fn status(dir: &Path) -> (String, Option<String>) {
    let mut state = match (running(dir), file(dir, "stop").exists(), state(dir).as_deref()) {
        (true, ..) => "running",
        (_, true, _) => "stopped",
        (_, _, Some("started" | "failed")) => "failed",
        (_, _, Some("done")) => "done",
        (_, _, Some("full")) => "full: limits.cache_size reached",
        (_, _, Some("stopped")) => "stopped",
        _ => "not started",
    }
    .to_string();
    let log = std::fs::read_to_string(file(dir, "log")).unwrap_or_default();
    if log.lines().rev().find(|l| l.starts_with("priority: ")).is_some_and(|l| l.contains("normal")) {
        state.push_str(", at normal priority");
    }
    (state, log.lines().rev().find(|l| !l.trim().is_empty()).map(str::to_string))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A scratch directory of the crate's own, never `/tmp`.
    fn scratch(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/scratch/background-unit")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn cfg(dir: &Path) -> Config {
        let mut cfg = Config::default();
        cfg.cache.dir = Some(dir.join("cache"));
        cfg
    }

    fn no_exe(dir: &Path) -> PathBuf {
        dir.join("missing-satex")
    }

    #[test]
    fn the_answer_is_recorded_and_enter_means_yes() {
        let dir = scratch("answer");
        let global = dir.join("config/satex.yaml");
        std::fs::create_dir_all(global.parent().unwrap()).unwrap();
        std::fs::write(&global, "# mine\nlint_off: [x]\n").unwrap();
        let mut out = Vec::new();
        let got = offer(&cfg(&dir), true, Some(&global), &no_exe(&dir), &mut "\n".as_bytes(), &mut out);
        assert_eq!(got, Consent::Yes);
        let text = std::fs::read_to_string(&global).unwrap();
        assert!(text.starts_with("# mine\n") && text.contains("cache:\n  background: yes\n"), "{text}");
        let said = String::from_utf8(out).unwrap();
        assert!(said.contains("[Y/n]") && said.contains("did not start"), "{said}");
        let got = offer(&cfg(&dir), true, Some(&global), &no_exe(&dir), &mut "n\n".as_bytes(), &mut Vec::new());
        assert_eq!(got, Consent::No);
        let text = std::fs::read_to_string(&global).unwrap();
        assert!(text.contains("  background: no\n") && !text.contains("yes"), "{text}");
        let parsed: Config = serde_yaml_ng::from_str(&text).expect("the file still fits the config");
        assert_eq!(parsed.cache.background, Consent::No);
    }

    #[test]
    fn an_unknown_answer_is_asked_again_and_never_recorded() {
        let dir = scratch("typo");
        let global = dir.join("satex.yaml");
        let mut out = Vec::new();
        let got = offer(&cfg(&dir), true, Some(&global), &no_exe(&dir), &mut "yse\nno\n".as_bytes(), &mut out);
        assert_eq!(got, Consent::No, "the second line answers");
        assert_eq!(String::from_utf8(out).unwrap().matches("[Y/n]").count(), 2);
        std::fs::remove_file(&global).unwrap();
        let got = offer(&cfg(&dir), true, Some(&global), &no_exe(&dir), &mut "x\nmaybe\n".as_bytes(), &mut Vec::new());
        assert_eq!(got, Consent::Ask);
        assert!(!global.exists(), "nothing recorded");
    }

    #[test]
    fn an_answer_the_config_cannot_take_is_kept_and_not_asked_again() {
        let dir = scratch("unkept");
        let global = dir.join("satex.yaml");
        let text = "cache: {index: {class: book}}\n";
        std::fs::write(&global, text).unwrap();
        let mut out = Vec::new();
        assert_eq!(offer(&cfg(&dir), true, Some(&global), &no_exe(&dir), &mut "n\n".as_bytes(), &mut out), Consent::No);
        assert!(String::from_utf8(out).unwrap().contains("Add `cache: {background: no}`"));
        assert_eq!(std::fs::read_to_string(&global).unwrap(), text, "the file is left as it was");
        let mut out = Vec::new();
        assert_eq!(offer(&cfg(&dir), true, Some(&global), &no_exe(&dir), &mut "y\n".as_bytes(), &mut out), Consent::No);
        assert!(out.is_empty(), "not asked again");
    }

    #[test]
    fn no_terminal_no_question_and_no_stays_no() {
        let dir = scratch("quiet");
        let global = dir.join("satex.yaml");
        let mut out = Vec::new();
        let got = offer(&cfg(&dir), false, Some(&global), &no_exe(&dir), &mut "y\n".as_bytes(), &mut out);
        assert_eq!(got, Consent::Ask);
        assert!(out.is_empty() && !global.exists());
        let got = offer(&cfg(&dir), true, Some(&global), &no_exe(&dir), &mut "".as_bytes(), &mut Vec::new());
        assert_eq!(got, Consent::Ask, "end of input answers nothing");
        assert!(!global.exists());
        let mut no = cfg(&dir);
        no.cache.background = Consent::No;
        let mut out = Vec::new();
        assert_eq!(offer(&no, true, Some(&global), &no_exe(&dir), &mut "y\n".as_bytes(), &mut out), Consent::No);
        assert!(out.is_empty() && !global.exists(), "no is respected");
    }

    #[test]
    fn the_environment_opts_out() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| std::ffi::OsString::from(v))
        };
        assert!(!opted_out(env(&[])));
        assert!(opted_out(env(&[(NO_SETUP, "1")])));
        assert!(opted_out(env(&[("CI", "true")])));
        assert!(!opted_out(env(&[(NO_SETUP, "")])), "empty is unset");
    }

    #[test]
    fn caches_off_means_no_question() {
        let dir = scratch("off");
        let mut off = cfg(&dir);
        off.cache.enabled = false;
        let mut out = Vec::new();
        assert_eq!(offer(&off, true, None, &no_exe(&dir), &mut "y\n".as_bytes(), &mut out), Consent::No);
        assert!(out.is_empty());
    }

    /// a relative `nice` from `PATH` would run a planted program
    #[test]
    fn nice_is_only_taken_from_an_absolute_path() {
        assert_eq!(nice_of(&["Cargo.toml"]), None);
        assert_eq!(nice_of(&["/no/such/nice"]), None);
        let here = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        assert_eq!(nice_of(&["Cargo.toml", here]), Some(PathBuf::from(here)));
    }

    #[test]
    fn the_windows_flags_detach_and_break_away_once() {
        assert_eq!(creation_flags(false), 0x40 | 0x8 | 0x200);
        assert_eq!(creation_flags(true), creation_flags(false) | 0x0100_0000);
        assert_eq!(creation_flags(true) & 0x0800_0000, 0, "no CREATE_NO_WINDOW");
    }

    #[test]
    fn stop_and_done_keep_the_builder_from_starting() {
        let dir = scratch("stop").join("cache");
        assert!(!running(&dir), "no directory, no builder");
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = cfg(&dir);
        assert_eq!(status(&dir).0, "not started");
        let held = try_lock(&file(&dir, "run")).unwrap().expect("the lock");
        assert!(running(&dir) && status(&dir).0 == "running");
        assert!(stop(&dir).expect("stop"), "it was running");
        drop(held);
        assert!(crate::util::eventually(|| status(&dir).0 == "stopped"), "{}", status(&dir).0);
        assert_eq!(start(&cfg, &dir, &dir.join("missing")), Ok(None), "a stopped builder stays stopped");
        assert!(should_stop(&cfg, &dir));
        std::fs::remove_file(file(&dir, "stop")).unwrap();
        for done in ["done", "full", "failed", "started"] {
            set_state(&dir, done);
            assert_eq!(start(&cfg, &dir, &dir.join("missing")), Ok(None), "{done}: nothing to start for this build");
        }
        assert_eq!(status(&dir).0, "failed", "started, and no builder holds the lock: it crashed");
        crate::caches::format::as_build("other", || {
            assert!(start(&cfg, &dir, &dir.join("missing")).is_err());
        });
    }

    #[test]
    fn two_builds_in_turn_prepare_their_caches_once_each() {
        let dir = scratch("turns");
        let other = "dother";
        let kernel = dir.join(format!("format-pdftex-2026-{other}-1.postcard"));
        std::fs::write(&kernel, "").unwrap();
        let missing = dir.join("missing");
        let as_other = |f: &dyn Fn()| crate::caches::format::as_build(other, f);
        let quiet = || assert_eq!(start(&cfg(&dir), &dir, &missing), Ok(None), "it was done");
        as_other(&|| set_state(&dir, "done"));
        set_state(&dir, "done");
        quiet();
        as_other(&quiet);
        std::fs::remove_file(&kernel).unwrap();
        set_state(&dir, "done");
        as_other(&|| assert_eq!(state(&dir), None));
        quiet();
    }

    /// the log counts towards `limits.cache_size`: an 887 MB one once left no room for any cache
    #[cfg(target_os = "linux")]
    #[test]
    fn a_start_begins_the_log_anew() {
        let dir = scratch("log").join("cache");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(file(&dir, "log"), "earlier\n".repeat(1000)).unwrap();
        start(&cfg(&dir), &dir, &fake(&dir, "true")).expect("a builder");
        let log = std::fs::read_to_string(file(&dir, "log")).unwrap();
        assert!(log.starts_with("priority: ") && !log.contains("earlier"), "{} bytes", log.len());
    }

    #[test]
    fn a_full_cache_directory_stops_the_builder() {
        let dir = scratch("full");
        let mut cfg = Config::default();
        cfg.limits.cache_size = bytesize::ByteSize::b(100);
        assert!(should_stop(&cfg, &dir), "a directory without the builder's lock file was deleted under it");
        std::fs::write(file(&dir, "run"), "").unwrap();
        assert!(!should_stop(&cfg, &dir));
        std::fs::create_dir_all(dir.join("index")).unwrap();
        std::fs::write(dir.join("index/kernel.tex"), vec![0u8; 60]).unwrap();
        assert!(!should_stop(&cfg, &dir));
        std::fs::write(dir.join("package-x-v1-a-b.postcard"), vec![0u8; 40]).unwrap();
        assert!(should_stop(&cfg, &dir));
        cfg.limits.cache_size = bytesize::ByteSize::b(0);
        assert!(!should_stop(&cfg, &dir), "0 is no bound");
    }

    #[test]
    fn pruning_leaves_the_builders_files() {
        let dir = scratch("prune");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        for ext in ["run", "start", "state-other", "stop", "log", "answer"] {
            let f = std::fs::File::create(file(&dir, ext)).unwrap();
            f.set_modified(old).unwrap();
        }
        crate::analysis::machine::prune_caches(&dir, crate::caches::format::Keep { bytes: 1, versions: 4 });
        for ext in ["run", "start", "state-other", "stop", "log", "answer"] {
            assert!(file(&dir, ext).exists(), "{ext} was pruned");
        }
        assert_eq!(crate::caches::format::clear(&dir).unwrap(), 0, "and `cache clear` too");
    }

    #[cfg(target_os = "linux")]
    fn fake(dir: &Path, then: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let exe = dir.join("fake-satex");
        let script = format!("#!/bin/sh\necho \"$SATEX_CACHE\" >> \"$SATEX_CACHE/starts\"\n{then}\n");
        std::fs::write(&exe, script).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        exe
    }

    #[cfg(target_os = "linux")]
    fn starts(dir: &Path) -> Vec<String> {
        std::fs::read_to_string(dir.join("starts")).unwrap_or_default().lines().map(str::to_string).collect()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn two_starts_spawn_one_builder_and_it_is_reaped() {
        let dir = scratch("race");
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let exe = fake(&dir, "exec flock -n \"$SATEX_CACHE/background.run\" sleep 1");
        let cfg = cfg(&dir);
        let pids: Vec<Option<u32>> = std::thread::scope(|s| {
            let a = s.spawn(|| start(&cfg, &cache, &exe).unwrap());
            let b = s.spawn(|| start(&cfg, &cache, &exe).unwrap());
            vec![a.join().unwrap(), b.join().unwrap()]
        });
        assert_eq!(pids.iter().flatten().count(), 1, "{pids:?}");
        assert_eq!(starts(&cache).len(), 1);
        let pid = pids.into_iter().flatten().next().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let stat = format!("/proc/{pid}/stat");
        loop {
            match std::fs::read_to_string(&stat) {
                Err(_) => break,
                Ok(text) => {
                    let zombie = text.rsplit_once(") ").is_some_and(|(_, rest)| rest.starts_with('Z'));
                    assert!(!(zombie && std::time::Instant::now() > deadline), "a zombie: {text}");
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_relative_cache_directory_is_made_absolute() {
        let dir = scratch("relative");
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let exe = fake(&dir, "exit 0");
        let here = std::env::current_dir().unwrap();
        let shared = here.components().zip(cache.components()).take_while(|(a, b)| a == b).count();
        let up = here.components().skip(shared).map(|_| std::path::Component::ParentDir);
        let relative: PathBuf = up.chain(cache.components().skip(shared)).collect();
        assert!(relative.is_relative());
        start(&cfg(&dir), &relative, &exe).unwrap().expect("started");
        let started = starts(&cache);
        assert!(matches!(started.as_slice(), [at] if Path::new(at).is_absolute()), "{started:?}");
        assert_eq!(Path::new(&started[0]).canonicalize().unwrap(), cache.canonicalize().unwrap());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_failing_builder_is_not_started_again() {
        let dir = scratch("failing");
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let exe = fake(&dir, "exit 3");
        start(&cfg(&dir), &cache, &exe).unwrap().expect("started");
        assert_eq!(status(&cache).0, "failed");
        assert_eq!(start(&cfg(&dir), &cache, &exe).unwrap(), None);
        assert_eq!(starts(&cache).len(), 1, "started once");
        crate::caches::format::as_build("other", || {
            start(&cfg(&dir), &cache, &exe).unwrap().expect("a new build tries again");
        });
        assert_eq!(starts(&cache).len(), 2);
    }
}
