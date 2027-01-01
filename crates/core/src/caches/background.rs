//! The background builder (`cache.background`), a detached low-priority `satex cache build`, one per cache directory
//! and per user for the default ones. It holds no build lock, so no foreground run waits on it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::project::config::{Config, Consent};

/// Closes inherited descriptors as the command starts (Linux): a helper that outlives its starter must not hold its
/// caller's lock files or pipes.
pub fn alone(command: &mut Command) {
    #[cfg(target_os = "linux")]
    // SAFETY: runs between fork and exec, where only async-signal-safe calls are allowed:
    // `close_range` is a plain system call. It only marks the descriptors close-on-exec, so the
    // pipe that reports a failed exec to the parent still works. It is called raw: glibc before
    // 2.34 (the aarch64 cross image) has no wrapper, and a kernel before 5.11 just says ENOSYS.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(command, || {
            libc::syscall(libc::SYS_close_range, 3, libc::c_uint::MAX, libc::CLOSE_RANGE_CLOEXEC);
            Ok(())
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = command;
}

pub const NO_SETUP: &str = "SATEX_NO_SETUP";

pub const STARTED_BY_RUN: &str = "SATEX_BACKGROUND_STARTED";

pub const LOCK_VAR: &str = "SATEX_BACKGROUND_LOCK";

/// Absolute paths only: a `PATH` entry may be relative and run a planted `./nice`.
pub const NICE: [&str; 2] = ["/usr/bin/nice", "/bin/nice"];

pub const START_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

pub fn question(cfg: &Config, dir: &Path, global: Option<&Path>) -> String {
    format!(
        "Analyze the TeX kernels and installed packages in the background so later runs start fast? \
         It runs at the lowest priority, writes up to {} (limits.cache_size) into {}, and stops with \
         `satex cache stop`. The answer is kept as cache.background in {}.",
        bytesize::ByteSize(cfg.limits.cache_size.as_u64()),
        dir.display(),
        global.map_or("the global config".into(), |p| p.display().to_string()),
    )
}

pub fn opted_out(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    let set = |name: &str| var(name).is_some_and(|v| !v.is_empty());
    cfg!(target_os = "emscripten") || set(NO_SETUP) || set("CI")
}

pub fn recorded(dir: &Path) -> Option<Consent> {
    Consent::parse(std::fs::read_to_string(file(dir, "answer")).ok()?.trim())
}

pub fn record(file: &Path, choice: Consent) -> Result<(), String> {
    crate::project::config::record_scalar(file, &["cache"], "background", choice.as_str())
}

pub fn file(dir: &Path, ext: &str) -> PathBuf {
    dir.join("background").with_extension(ext)
}

pub fn try_lock(path: &Path) -> std::io::Result<Option<crate::util::Locked>> {
    let file = crate::util::open_rw(path, true)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(crate::util::Locked::held(file))),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

/// One lock per user, whatever the cache directory. Not in a folder shared with others, where the name is another
/// user's to take.
pub fn machine_lock() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(LOCK_VAR).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(path));
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|d| d.is_dir())
        .or_else(crate::project::paths::cache_dir)?;
    crate::util::private_dir(&dir).ok()?;
    Some(dir.join("satex-background.run"))
}

pub fn aside_turn() -> Option<crate::util::Locked> {
    let path = machine_lock()?.with_extension("aside");
    let file = crate::util::open_rw(&path, true).ok()?;
    file.lock().ok().map(|()| crate::util::Locked::held(file))
}

pub fn default_dir(cfg: &Config) -> bool {
    cfg.cache.dir.is_none() && std::env::var_os("SATEX_CACHE").is_none_or(|d| d.is_empty())
}

pub fn machine_busy() -> bool {
    machine_lock().is_some_and(|lock| matches!(try_lock(&lock), Ok(None)))
}

pub fn running(dir: &Path) -> bool {
    file(dir, "run").exists() && matches!(try_lock(&file(dir, "run")), Ok(None))
}

pub fn state_file(dir: &Path) -> PathBuf {
    file(dir, &format!("{STATE}{}", crate::caches::format::cache_key()))
}

pub const STATE: &str = "state-";

pub fn state(dir: &Path) -> Option<String> {
    Some(std::fs::read_to_string(state_file(dir)).ok()?.trim().to_string())
}

pub fn set_state(dir: &Path, state: &str) {
    let _ = crate::util::write_atomic(&state_file(dir), format!("{state}\n").as_bytes());
    let names: Vec<_> = crate::caches::format::cache_entries(dir).map(|(name, path, _)| (name, path)).collect();
    for (name, path) in &names {
        let key = name.strip_prefix("background.").and_then(|n| n.strip_prefix(STATE));
        let gone = |key: &str| !names.iter().any(|(n, _)| n.ends_with(".postcard") && n.split('-').any(|p| p == key));
        let failed = || std::fs::read_to_string(path).is_ok_and(|state| state.trim() == "failed");
        if key.is_some_and(|key| key != crate::caches::format::cache_key() && gone(key)) && !failed() {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub fn start(cfg: &Config, dir: &Path, exe: &Path) -> Result<Option<u32>, String> {
    let dir = &std::path::absolute(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let shared = default_dir(cfg);
    if file(dir, "stop").exists()
        || state(dir).is_some_and(|s| s != "stopped")
        || running(dir)
        || (shared && machine_busy())
    {
        return Ok(None);
    }
    if !exe.is_file() {
        return Err(format!("{}: no such program", exe.display()));
    }
    crate::util::private_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let Some(_deciding) = try_lock(&file(dir, "start")).map_err(|e| e.to_string())? else { return Ok(None) };
    if running(dir) {
        return Ok(None);
    }
    let mut log = crate::util::fresh_log(&file(dir, "log")).map_err(|e| e.to_string())?;
    let nice = nice_of(&NICE);
    let _ = writeln!(
        log,
        "priority: {}",
        if nice.is_some() || cfg!(windows) { "lowest" } else { "normal (no nice in /usr/bin or /bin)" }
    );
    let command = |breakaway: bool| {
        let mut command = detached(exe, nice.as_deref(), breakaway);
        command
            .args(["cache", "build", "--background"])
            .args(cfg.cache.index.engines.iter().flat_map(|e| ["--engine", e.as_str()]))
            .current_dir(home(dir))
            .env("SATEX_CACHE", dir)
            .env(NO_SETUP, "1")
            .env(STARTED_BY_RUN, "1")
            .envs(shared.then(machine_lock).flatten().map(|lock| (LOCK_VAR, lock)))
            .stdin(std::process::Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log.try_clone()?);
        command.spawn()
    };
    let mut child = command(true).or_else(|_| command(false)).map_err(|e| format!("{}: {e}", exe.display()))?;
    let pid = child.id();
    let deadline = std::time::Instant::now() + START_WAIT;
    while !running(dir) && std::time::Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            if !status.success() {
                set_state(dir, "failed");
            }
            return Ok(Some(pid));
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    std::thread::spawn(move || child.wait());
    Ok(Some(pid))
}

pub fn home(dir: &Path) -> &Path {
    dir.ancestors().last().unwrap_or(dir)
}

pub fn nice() -> Option<PathBuf> {
    nice_of(&NICE)
}

pub fn nice_of(candidates: &[&str]) -> Option<PathBuf> {
    candidates.iter().map(PathBuf::from).find(|p| p.is_absolute() && p.is_file())
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn creation_flags(breakaway: bool) -> u32 {
    const IDLE_PRIORITY_CLASS: u32 = 0x40;
    const DETACHED_PROCESS: u32 = 0x8;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let flags = IDLE_PRIORITY_CLASS | DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    if breakaway { flags | CREATE_BREAKAWAY_FROM_JOB } else { flags }
}

#[allow(unused_variables)]
pub fn detached(exe: &Path, nice: Option<&Path>, breakaway: bool) -> std::process::Command {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let mut command = match nice {
            Some(nice) => {
                let mut c = std::process::Command::new(nice);
                c.args(["-n", "19"]).arg(exe);
                c
            }
            None => std::process::Command::new(exe),
        };
        command.process_group(0);
        #[cfg(not(target_os = "emscripten"))]
        alone(&mut command);
        command
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = std::process::Command::new(exe);
        command.creation_flags(creation_flags(breakaway));
        command
    }
    #[cfg(not(any(unix, windows)))]
    std::process::Command::new(exe)
}
