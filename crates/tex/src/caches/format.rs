//! Format cache: interpret `latex.ltx` once, cache for reuse.

pub use crate::util::digest::{Digest, bytes_hash};
use crate::util::stamp::Stamp;
use std::path::{Path, PathBuf};

/// Digest of a file's bytes, the validity test of every cache: a copied tree with the same content stays valid.
/// Memoized per [`Stamp`], in-process and in the cache directory ([`load_hashes`]), so an unchanged file is read once.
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

/// The cache directory: `cache.dir`, or the default one.
pub fn cache_dir(cfg: &crate::project::config::Config) -> Option<PathBuf> {
    cfg.cache.dir.clone().or_else(default_cache_dir)
}

/// [`cache_dir`], when `cache.enabled`.
pub fn enabled_cache_dir(cfg: &crate::project::config::Config) -> Option<PathBuf> {
    cfg.cache.enabled.then(|| cache_dir(cfg)).flatten()
}

pub fn digest(bytes: &[u8]) -> u64 {
    let mut hash = Digest::new();
    hash.write(bytes);
    hash.0
}

/// What pruning keeps of a cache directory.
#[derive(Clone, Copy, Debug)]
pub struct Keep {
    /// `limits.cache_size`: the bytes all caches may take together (0: no bound).
    pub bytes: u64,
    /// `cache.keep_versions`: the other satex builds whose caches stay, as far as the size allows. All kernels of
    /// one build count as one: a shell's satex and an editor's would otherwise evict each other's on every run.
    pub versions: usize,
}

/// Caches this process uses, last used last, each open under a shared lock, so [`prune_caches`] leaves them alone.
pub static IN_USE: std::sync::Mutex<std::collections::VecDeque<(PathBuf, std::fs::File)>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());

/// The caches [`IN_USE`] holds at most: a session of a day uses thousands, a process may open 256 files on macOS.
/// One it lets go may be pruned, and is built again.
pub const MARKED: usize = 100;

/// Mark a cache as just used (for the LRU order) and as in use ([`IN_USE`]). A cache stored anew is another file under the same name, so the mark moves to it.
pub fn touch(path: &Path) {
    let Ok(cache) = std::fs::File::options().append(true).open(path) else { return };
    let _ = cache.set_modified(std::time::SystemTime::now());
    let Some(file) = in_use_mark(path, true, cache) else { return };
    // Without file locks (the browser's) no other process prunes.
    let _ = file.try_lock_shared();
    let mut used = crate::util::lock(&IN_USE);
    used.retain(|(p, _)| p != path);
    used.push_back((path.to_path_buf(), file));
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

/// Installation name from TeX Live version directory or file stem.
pub fn tree_name(source: &Path) -> String {
    source
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .find(|part| part.len() == 4 && part.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_string)
        .unwrap_or_else(|| source.file_stem().and_then(|s| s.to_str()).unwrap_or("format").to_string())
}
