//! //! Format cache: `latex.ltx` is interpreted once and reused.

pub use crate::util::digest::{Digest, bytes_hash};
use crate::util::stamp::Stamp;
use std::path::{Path, PathBuf};

pub fn content_hash(path: &Path) -> Option<u64> {
    // Overlay files (a build's own `.aux`, an unsaved buffer) are hashed by their text, not a disk copy.
    if let Some(text) = crate::project::overlay::text(path) {
        return Some(bytes_hash(text.as_bytes()));
    }
    let stamp = Stamp::of(path)?;
    let memo = crate::util::lock(&HASHES);
    if let Some((known, hash)) = memo.known.get(path)
        && known.same(&stamp)
    {
        return Some(*hash);
    }
    drop(memo);
    let hash = bytes_hash(&crate::util::read(path).ok()?);
    let mut memo = crate::util::lock(&HASHES);
    memo.known.insert(path.to_path_buf(), (stamp, hash));
    memo.dirty = true;
    Some(hash)
}

#[derive(Default)]
pub struct Hashes {
    pub known: crate::fixed::HashMap<PathBuf, (Stamp, u64)>,
    pub loaded: crate::fixed::HashSet<PathBuf>,
    pub dirty: bool,
}

pub static HASHES: std::sync::LazyLock<std::sync::Mutex<Hashes>> = std::sync::LazyLock::new(Default::default);

pub fn default_cache_dir() -> Option<PathBuf> {
    match std::env::var_os("SATEX_CACHE").filter(|value| !value.is_empty()) {
        Some(value) => Some(PathBuf::from(value)),
        None => crate::project::paths::cache_dir().map(|base| base.join("satex")),
    }
}

pub fn cache_dir(cfg: &crate::project::config::Config) -> Option<PathBuf> {
    cfg.cache.dir.clone().or_else(default_cache_dir)
}

pub fn enabled_cache_dir(cfg: &crate::project::config::Config) -> Option<PathBuf> {
    cfg.cache.enabled.then(|| cache_dir(cfg)).flatten()
}

pub fn digest(bytes: &[u8]) -> u64 {
    let mut hash = Digest::new();
    hash.write(bytes);
    hash.0
}

#[derive(Clone, Copy, Debug)]
pub struct Keep {
    pub bytes: u64,
    /// All kernels of one build count as one: a shell's satex and an editor's would otherwise evict
    /// each other's on every run.
    pub versions: usize,
}

pub static IN_USE: std::sync::Mutex<std::collections::VecDeque<(PathBuf, crate::util::Locked)>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());

/// The caches [`IN_USE`] holds at most: a session of a day uses thousands, a process may open 256 files on macOS.
/// One it lets go may be pruned, and is built again.
pub const MARKED: usize = 100;

pub fn touch(path: &Path) {
    let Ok(cache) = std::fs::File::options().append(true).open(path) else { return };
    let _ = cache.set_modified(std::time::SystemTime::now());
    let Some(file) = in_use_mark(path, true, cache) else { return };
    let _ = file.try_lock_shared();
    let mut used = crate::util::lock(&IN_USE);
    used.retain(|(p, _)| p != path);
    used.push_back((path.to_path_buf(), crate::util::Locked::held(file)));
    let over = used.len().saturating_sub(MARKED);
    used.drain(..over);
}

/// The file whose lock marks `cache` in use: the cache itself, or on Windows a file beside it, since a locked file cannot be written.
/// `None` if it cannot be opened, or `create` is false and it does not exist.
pub fn in_use_mark(path: &Path, create: bool, cache: std::fs::File) -> Option<std::fs::File> {
    if !cfg!(windows) {
        return Some(cache);
    }
    crate::util::open_rw(&path.with_extension("used.lock"), create).ok()
}

pub fn tree_name(source: &Path) -> String {
    source
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .find(|part| part.len() == 4 && part.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_string)
        .unwrap_or_else(|| source.file_stem().and_then(|s| s.to_str()).unwrap_or("format").to_string())
}
