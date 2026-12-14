//! Format cache: interpret `latex.ltx` once, cache for reuse.

pub(crate) use crate::util::digest::{Digest, bytes_hash};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::analysis::facts::{Diagnostic, Severity};
use crate::analysis::machine::Machine;
use crate::engine::builtins::LoadKind;
use crate::engine::env::{Binding, Env};
use crate::engine::tex::codec::{self, Packed, Packer, Unpacker};
use crate::engine::tex::{Interner, Meaning, NameTable, Span, Sym};
use crate::engine::value::Value;

/// The key every cache file name carries: the digest build.rs takes of the
/// interpreter's source. An edit to what a cache holds or how it is encoded
/// changes it, so no version is bumped by hand. Builds of one source share
/// their caches across machines.
pub fn cache_key() -> &'static str {
    env!("SATEX_CACHE_GUARD")
}

/// [`Severity`] by index, so a cache stores a byte and not a name.
pub(crate) const SEVERITIES: [Severity; 5] =
    [Severity::Info, Severity::Warning, Severity::Imprecision, Severity::Unsupported, Severity::Assumption];

/// One diagnostic the kernel build raised: severity index, code, message,
/// span and how often it was raised.
type CachedDiagnostic = (u8, String, String, Span, u32);

/// The numbers of names one after the other, all dimensions or all integers.
#[derive(Clone)]
struct Numbers {
    first: u32,
    dimen: bool,
    values: Vec<i64>,
}

impl Numbers {
    fn value(&self, n: i64) -> Value {
        if self.dimen { Value::Dimen(n) } else { Value::Int(n) }
    }
}

impl Packed for Numbers {
    fn pack(&self, to: &mut Packer) {
        to.num(u64::from(self.first) << 1 | u64::from(self.dimen));
        to.num(self.values.len() as u64);
        self.values.iter().for_each(|&n| to.signed(n));
    }
    fn unpack(from: &mut Unpacker) -> Option<Numbers> {
        let (first, n) = (from.num()?, from.num()?);
        let values = (0..n).map(|_| from.signed()).collect::<Option<_>>()?;
        Some(Numbers { first: (first >> 1) as u32, dimen: first & 1 != 0, values })
    }
}

/// A cached LaTeX2e kernel: the [`Meaning`]s and catcodes `latex.ltx` leaves
/// behind, captured once so later runs skip interpreting it again. The
/// interpreter reads and writes it while it starts a run.
#[derive(Serialize, Deserialize)]
pub struct Format {
    /// The kernel file, as [`Roots::encode`] writes it.
    source: String,
    names: NameTable,
    /// Those of names that only hold a number, most of them: expl3 keeps its integer arrays in
    /// fonts' parameters.
    #[serde(with = "codec::packed")]
    numbers: Vec<Numbers>,
    /// All others.
    bindings: Vec<(u32, Meaning, Value, Option<Vec<Meaning>>)>,
    catcodes: Vec<(char, u8)>,
    /// The files the kernel was read from, in the order they were read.  The
    /// spans inside the cached macro bodies carry those file numbers, so a
    /// run that installs this cache has to hand out the same numbers again or
    /// every kernel definition would point at whatever file took the number.
    files: Vec<(String, LoadKind)>,
    /// [`content_hash`] of each of `files`, which must all still hold.
    hashes: Vec<Option<u64>>,
    /// How many lines they hold together, for the progress a served kernel counts.
    lines: u64,
    /// Where the kernel defined each name, so that `explain` can point at
    /// `latex.ltx:1234` for a name the cache brought in.
    sites: Vec<(u32, u16, u32, u32)>,
    /// [`Env::aliases`]: which primitive each copy the kernel made is.
    aliases: Vec<(u32, u32)>,
    /// The patterns of names the kernel may have defined from unknown text.
    wild: crate::analysis::machine::Wild,
    /// What was diagnosed while the kernel was interpreted.  A run that
    /// installs the cache raises them again, so the answer does not depend
    /// on whether the cache was there.
    diagnostics: Vec<CachedDiagnostic>,
    /// The gaps the kernel build recorded, so a document that reaches the
    /// same gap is deduplicated against them on both paths.
    gaps: Vec<(String, u32)>,
    /// The commands the kernel wrote its definitions with, the name right
    /// after them ([`crate::caches::exports::written`]).
    definers: Vec<String>,
    /// LuaTeX's `lua.bytecode` registers at `\dump` ([`crate::plugins::lua::fresh`]).
    lua: Vec<(i64, Vec<u8>)>,
    /// Every file name the kernel's build looked up and what it found, as `files` are written:
    /// a run installs the cache only where each still finds the same.
    lookups: Vec<(String, LoadKind, Option<String>)>,
    /// The settings its build asked for, beside what its key holds.
    asked: Vec<String>,
}

/// The run's diagnostic codes, fact tags and metadata fields are
/// `&'static str`; a cached one is interned once per process.
pub(crate) fn leak(text: &str) -> &'static str {
    static SEEN: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = seen.iter().find(|s| **s == text) {
        return found;
    }
    let leaked: &'static str = Box::leak(text.to_string().into_boxed_str());
    seen.push(leaked);
    leaked
}

/// A file's size and when it last changed, to the nanosecond: an edit that
/// keeps the size within the second a cache was built still shows. On Unix
/// the inode change time joins in, which no tool can set back (`cp -p`,
/// `touch -r` restore only the modification time).
pub(crate) fn stamp(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as u64;
    #[cfg(unix)]
    let modified = {
        use std::os::unix::fs::MetadataExt;
        let changed = (meta.ctime() as u64).wrapping_mul(1_000_000_000).wrapping_add(meta.ctime_nsec() as u64);
        modified.rotate_left(32) ^ changed
    };
    Some((meta.len(), modified))
}

/// A fast digest of a file's bytes, the validity criterion of every cache:
/// a copied or unpacked tree with the same content stays valid, any edit
/// does not. Memoized per [`stamp`], in this process and in the cache
/// directory ([`load_hashes`]), so an unchanged file is read once.
pub(crate) fn content_hash(path: &Path) -> Option<u64> {
    // What the run reads where the overlay holds the file (a build's own `.aux`, an unsaved buffer),
    // not a copy on disk: a segment that read the build's file is stamped by the text it read.
    if let Some(text) = crate::project::overlay::text(path) {
        return Some(bytes_hash(text.as_bytes()));
    }
    let stamp = stamp(path)?;
    let memo = HASHES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((known, hash)) = memo.known.get(path)
        && *known == stamp
    {
        return Some(*hash);
    }
    drop(memo);
    let hash = bytes_hash(&std::fs::read(path).ok()?);
    let mut memo = HASHES.lock().unwrap_or_else(|e| e.into_inner());
    memo.known.insert(path.to_path_buf(), (stamp, hash));
    memo.dirty = true;
    Some(hash)
}

#[derive(Default)]
struct Hashes {
    known: crate::fixed::HashMap<PathBuf, ((u64, u64), u64)>,
    loaded: crate::fixed::HashSet<PathBuf>,
    dirty: bool,
}

static HASHES: std::sync::LazyLock<std::sync::Mutex<Hashes>> = std::sync::LazyLock::new(Default::default);

pub(crate) const HASHES_FILE: &str = "content-hashes-v1.postcard";

type StoredHashes = Vec<(String, (u64, u64), u64)>;

/// Take in the hashes an earlier run left in `dir`, once per process.
pub(crate) fn load_hashes(dir: &Path) {
    let mut memo = HASHES.lock().unwrap_or_else(|e| e.into_inner());
    if !memo.loaded.insert(dir.to_path_buf()) {
        return;
    }
    let Ok(bytes) = std::fs::read(dir.join(HASHES_FILE)) else { return };
    let Ok(stored) = postcard::from_bytes::<StoredHashes>(&bytes) else { return };
    for (path, stamp, hash) in stored {
        memo.known.entry(PathBuf::from(path)).or_insert((stamp, hash));
    }
}

/// Leave this process's hashes in `dir` for the next run, if it made any.
pub(crate) fn save_hashes(dir: &Path) {
    let stored: StoredHashes = {
        let mut memo = HASHES.lock().unwrap_or_else(|e| e.into_inner());
        if !std::mem::take(&mut memo.dirty) {
            return;
        }
        // Hashes of files whose folder is gone (a deleted project, a test's) are never asked again:
        // the memo is per process, so they would pile up in every cache folder it saves to.
        let mut live: crate::fixed::HashMap<&Path, bool> = Default::default();
        let mut all: StoredHashes = memo
            .known
            .iter()
            .filter(|(p, _)| p.parent().is_none_or(|d| *live.entry(d).or_insert_with(|| d.is_dir())))
            .map(|(p, (stamp, hash))| (p.display().to_string(), *stamp, *hash))
            .collect();
        all.sort();
        all
    };
    let Ok(bytes) = postcard::to_allocvec(&stored) else { return };
    let target = dir.join(HASHES_FILE);
    let temporary = temporary_for(&target);
    if std::fs::write(&temporary, bytes).is_ok() && std::fs::rename(&temporary, &target).is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
}

/// The folders this process stored package caches in since [`tidy`] last saw them.
static STORED: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// A package cache was stored in `dir`.
pub(crate) fn stored(dir: &Path) {
    STORED.lock().unwrap_or_else(|e| e.into_inner()).insert(dir.into());
}

/// A run ended: where it stored package caches in `dir`, leave the hashes it took and keep the
/// folder within `bound`. Once for all of them, as it looks at every file there.
pub(crate) fn tidy(dir: &Path, bound: u64) {
    if STORED.lock().unwrap_or_else(|e| e.into_inner()).remove(dir) {
        save_hashes(dir);
        prune_caches(dir, bound);
    }
}

/// The trees a cached path is written against: each TeX root under a tag
/// (`TEXMF-DIST`, `TEXMF-LOCAL`, ...) and the project as `PROJECT`. A path
/// is stored as `$TAG/relative`, and a load resolves it against this run's
/// roots, so a cache moves with an unpacked or copied tree.
/// A bundle root ([`crate::project::config::Texmf::bundle`]) is laid out like
/// `texmf-dist` and stands in for it: it takes that tag when no other root
/// has it, so caches built against an installation serve the bundle, and
/// `SATEX-BUNDLE` otherwise.
pub(crate) struct Roots(Vec<(String, PathBuf)>, Vec<PathBuf>);

impl Roots {
    pub(crate) fn new(texmf: &[PathBuf], bundle: Option<&Path>, project: Option<&Path>) -> Roots {
        let mut roots: Vec<(String, PathBuf)> = Vec::new();
        let search: Vec<PathBuf> = texmf.iter().cloned().chain(bundle.map(Path::to_path_buf)).collect();
        for (i, root) in texmf.iter().enumerate().filter(|(_, r)| Some(r.as_path()) != bundle) {
            let leaf = root.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_uppercase();
            let mut tag = match leaf.as_str() {
                "TEXMF-DIST" | "TEXMF-LOCAL" | "TEXMF-VAR" | "TEXMF-CONFIG" | "TEXMF-SYSVAR" | "TEXMF-SYSCONFIG" => {
                    leaf
                }
                "TEXMF" => "TEXMF-HOME".into(),
                _ => format!("TEXMF{i}"),
            };
            if roots.iter().any(|(t, _)| *t == tag) {
                tag = format!("{tag}{i}");
            }
            roots.push((tag, root.clone()));
        }
        if let Some(bundle) = bundle {
            let dist = roots.iter().all(|(t, _)| t != "TEXMF-DIST");
            roots.push((if dist { "TEXMF-DIST" } else { "SATEX-BUNDLE" }.into(), bundle.to_path_buf()));
        }
        roots.extend(project.map(|p| ("PROJECT".to_string(), p.to_path_buf())));
        // The deepest root claims a path first.
        roots.sort_by_key(|(_, root)| std::cmp::Reverse(root.components().count()));
        Roots(roots, search)
    }

    pub(crate) fn encode(&self, path: &str) -> String {
        let at = Path::new(path);
        for (tag, root) in &self.0 {
            if let Ok(rest) = at.strip_prefix(root) {
                let rest: Vec<_> = rest.components().map(|c| c.as_os_str().to_string_lossy()).collect();
                return format!("${tag}/{}", rest.join("/"));
            }
        }
        path.to_string()
    }

    /// A path as a digest takes it: relative to its TeX root, so that which
    /// roots exist and how they are tagged is no part of it. Project paths
    /// keep their tag.
    pub(crate) fn canonical(&self, path: &str) -> String {
        let stored = self.encode(path);
        match stored.strip_prefix('$').and_then(|s| s.split_once('/')) {
            Some((tag, rest)) if tag != "PROJECT" => rest.to_string(),
            _ => stored,
        }
    }

    /// The local path of a stored one. A tag this run has no root for names
    /// the file as the first TeX root holding it does, as a lookup would;
    /// none holding it leaves the path as written, which names no file.
    pub(crate) fn decode(&self, stored: &str) -> String {
        let Some((tag, rest)) = stored.strip_prefix('$').and_then(|s| s.split_once('/')) else {
            return stored.to_string();
        };
        match self.0.iter().find(|(t, _)| t == tag) {
            Some((_, root)) => root.join(rest).display().to_string(),
            None => match self.1.iter().map(|root| root.join(rest)).find(|p| p.exists()) {
                Some(found) if tag != "PROJECT" => found.display().to_string(),
                _ => stored.to_string(),
            },
        }
    }
}

/// Held while a run of this process interprets the kernel to cache it in `target`: one lock per
/// kernel, so two different ones are built side by side.
pub(crate) fn building(target: &Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    type Locks = std::collections::BTreeMap<PathBuf, std::sync::Arc<std::sync::Mutex<()>>>;
    static BUILDING: std::sync::Mutex<Locks> = std::sync::Mutex::new(Locks::new());
    BUILDING.lock().unwrap_or_else(|e| e.into_inner()).entry(target.to_path_buf()).or_default().clone()
}

pub fn default_cache_dir() -> Option<PathBuf> {
    match std::env::var_os("SATEX_CACHE").filter(|value| !value.is_empty()) {
        Some(value) => Some(PathBuf::from(value)),
        None => crate::project::paths::cache_dir().map(|base| base.join("satex")),
    }
}

/// The cache directory to use, when `cfg.cache.enabled`: `cfg.cache.dir` or
/// the platform default.
pub fn enabled_cache_dir(cfg: &crate::project::config::Config) -> Option<PathBuf> {
    cfg.cache.enabled.then(|| cfg.cache.dir.clone().or_else(default_cache_dir)).flatten()
}

pub(crate) fn digest(bytes: &[u8]) -> u64 {
    let mut hash = Digest::new();
    hash.write(bytes);
    hash.0
}

/// Cache file per installation, engine, interpreter and preload. The
/// kernel source is keyed as its root writes it ([`Roots::encode`]), so a
/// copied tree finds the same cache; outside every root it is canonicalized
/// first, so one `latex.ltx` reached by two paths is one cache.
pub(crate) fn cache_file(dir: &Path, source: &Path, engine: &str, preload: u64, roots: &Roots) -> PathBuf {
    let shown = source.display().to_string();
    let encoded = roots.encode(&shown);
    let named = match encoded != shown {
        true => encoded,
        false => std::fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf()).display().to_string(),
    };
    let mut hash = digest(named.as_bytes());
    hash ^= digest(engine.as_bytes());
    hash ^= preload;
    dir.join(format!("{}-{}-{hash:08x}.postcard", family(source, engine), cache_key()))
}

/// What a kernel cache the run wanted and did not find can be told from the
/// ones that are there: whether another satex build wrote them, or this
/// build wrote one under another key.  A rebuild takes minutes, so it says
/// which.
fn miss_reason(dir: &Path, wanted: &Path) -> String {
    let none = || "none built yet for this satex build and engine".to_string();
    let Some((family, _, hash)) = wanted.file_name().and_then(|n| n.to_str()).and_then(split_cache_name) else {
        return none();
    };
    let (mut others, mut mine) = (0usize, 0usize);
    let Ok(entries) = std::fs::read_dir(dir) else { return none() };
    for entry in entries.flatten() {
        let found = entry.file_name();
        let Some(found) = found.to_str().filter(|f| f.starts_with("format-")) else { continue };
        match split_cache_name(found) {
            Some((f, key, h)) if f == family && key == cache_key() => mine += usize::from(h != hash),
            Some(_) => others += 1,
            None => {}
        }
    }
    match (mine, others) {
        (0, 0) => none(),
        (0, n) => format!("the {n} kernel cache(s) found were built by another satex build"),
        (n, _) => format!(
            "this satex build has {n} kernel cache(s) under another key: the kernel file, the \
engine or the preloaded format differs"
        ),
    }
}

/// A cache file name as `(family, key, hash)`: `⟨family⟩-⟨key⟩-⟨hash⟩.postcard`.
/// The key is the whole segment, so `d01` is not the key of `d0123…`.
fn split_cache_name(name: &str) -> Option<(&str, &str, &str)> {
    let (rest, hash) = name.strip_suffix(".postcard")?.rsplit_once('-')?;
    let (family, key) = rest.rsplit_once('-')?;
    Some((family, key, hash))
}

/// The package or class a cache file holds, `None` for a kernel or an index.
pub(crate) fn cache_holds(name: &str) -> Option<&str> {
    let (family, ..) = split_cache_name(name)?;
    family.strip_prefix("package-")
}

/// Whether a cache file name is one this build can use: its key.
pub(crate) fn is_current_cache(name: &str) -> bool {
    (name.starts_with("format-") || name.starts_with("package-"))
        && split_cache_name(name).is_some_and(|(_, key, _)| key == cache_key())
}

/// The part of a cache name every interpreter version shares.
fn family(source: &Path, engine: &str) -> String {
    format!("format-{engine}-{}", release_name(source))
}

/// How many caches of other interpreter versions a family keeps whatever
/// the size bound says.  Two builds of satex used side by side — a release
/// and a test binary, or two checkouts — would otherwise delete each
/// other's cache on every run.
pub(crate) const KEEP_OTHER_VERSIONS: usize = 4;

/// Remove the caches other interpreter versions left for this family, once
/// they no longer fit within `bound` bytes.  A kernel cache costs minutes to
/// build, so the rule is the configured size and not a count: a count evicts
/// caches a run would have reused while the cache directory is nearly empty.
fn prune(dir: &Path, source: &Path, engine: &str, bound: u64) {
    prune_family(dir, &family(source, engine), cache_key(), bound);
}

/// Delete `path` and the lock beside it: a lock left behind outlives every
/// cache it ever guarded, and they pile up one per key.
fn remove_with_lock(path: &Path) -> bool {
    // The lock comes first.  A cache another process holds is left alone:
    // unlinking it under that process would let the next one take a lock on
    // an inode nothing else can reach, and two writers would then both
    // believe they hold it.
    let Some(lock) = StoreLock::try_take(path) else { return false };
    // Nor one a run still reads: its later build runs would find the cache gone and build it again.
    if in_use(path) {
        return false;
    }
    let removed = std::fs::remove_file(path).is_ok();
    // The handle goes first: Windows refuses to unlink a file still open without it.
    drop(lock);
    let _ = std::fs::remove_file(lock_for(path));
    let _ = std::fs::remove_file(path.with_extension("building.lock"));
    removed
}

/// Keep the caches of `family` written by this interpreter, the
/// [`KEEP_OTHER_VERSIONS`] most recent other ones, and any further ones that
/// still fit within `bound` bytes (0: no bound).
pub(crate) fn prune_family(dir: &Path, family: &str, interpreter: &str, bound: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut others: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            split_cache_name(&name.to_string_lossy()).is_some_and(|(f, key, _)| f == family && key != interpreter)
        })
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), entry.path()))
        })
        .collect();
    others.sort_by_key(|(modified, ..)| std::cmp::Reverse(*modified));
    let mut total = 0u64;
    for (i, (_, bytes, path)) in others.into_iter().enumerate() {
        total += bytes;
        if i >= KEEP_OTHER_VERSIONS && (bound == 0 || total > bound) {
            let _ = remove_with_lock(&path);
        }
    }
}

/// What [`prune_caches`] removed.
#[derive(Default, Debug, Clone, Copy)]
pub struct Pruned {
    pub files: usize,
    pub bytes: u64,
}

/// Delete the caches no build can use any more: kernel caches beyond the
/// [`KEEP_OTHER_VERSIONS`] newest of other interpreters, package caches of
/// an interpreter that has no kernel cache left, lock files no cache and no
/// process holds, and then the least recently used caches beyond `bound`
/// bytes over the whole directory (0: no bound).  This build's own kernel
/// cache is never dropped for size.
pub fn prune_caches(dir: &Path, bound: u64) -> Pruned {
    let mut pruned = Pruned::default();
    let Ok(entries) = std::fs::read_dir(dir) else { return pruned };
    let mut kernels = Vec::new();
    let mut packages = Vec::new();
    let mut locks = Vec::new();
    let mut others = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(meta) = entry.metadata().ok() else { continue };
        let stamp = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        if name.ends_with(".lock") {
            locks.push((stamp, entry.path()));
            continue;
        }
        // A run killed between write and rename leaves its temporary behind.
        if name.ends_with(".tmp") && stamp.elapsed().is_ok_and(|age| age.as_secs() > 3600) {
            let _ = std::fs::remove_file(entry.path());
            continue;
        }
        let Some((family, interpreter, _)) = split_cache_name(&name) else {
            if name.ends_with(".postcard") {
                others.push((stamp, meta.len(), entry.path()));
            }
            continue;
        };
        let item = (stamp, meta.len(), entry.path(), interpreter.to_string());
        if family.starts_with("format-") {
            kernels.push(item);
        } else if family.starts_with("package-") {
            packages.push(item);
        } else {
            others.push((stamp, meta.len(), entry.path()));
        }
    }
    let mut remove = |path: &Path, bytes: u64| {
        if remove_with_lock(path) {
            pruned.files += 1;
            pruned.bytes += bytes;
        }
    };
    let mut live: crate::fixed::HashSet<String> = [cache_key().to_string()].into_iter().collect();
    kernels.sort_by_key(|(stamp, ..)| std::cmp::Reverse(*stamp));
    let mut foreign = 0;
    // (stamp, bytes, path, may be dropped for size)
    let mut kept: Vec<(std::time::SystemTime, u64, PathBuf, bool)> = Vec::new();
    for (stamp, bytes, path, interpreter) in kernels {
        if interpreter == cache_key() {
            kept.push((stamp, bytes, path, false));
        } else if foreign < KEEP_OTHER_VERSIONS {
            foreign += 1;
            live.insert(interpreter);
            kept.push((stamp, bytes, path, true));
        } else {
            remove(&path, bytes);
        }
    }
    for (stamp, bytes, path, interpreter) in packages {
        if live.contains(&interpreter) {
            kept.push((stamp, bytes, path, true));
        } else {
            remove(&path, bytes);
        }
    }
    kept.extend(others.into_iter().map(|(s, b, p)| (s, b, p, true)));
    if bound > 0 {
        kept.sort_by_key(|(stamp, ..)| std::cmp::Reverse(*stamp));
        // What stays whatever its age counts first.
        let mut total: u64 = kept.iter().filter(|k| !k.3).map(|k| k.1).sum();
        for (_, bytes, path, _) in kept.into_iter().filter(|k| k.3) {
            total += bytes;
            if total > bound {
                remove(&path, bytes);
            }
        }
    }
    // A lock whose cache is gone: a writer creates the lock before its cache,
    // so only locks older than a minute that nothing holds go.
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    for (stamp, path) in locks {
        let cache = path.with_extension("postcard");
        if stamp < old
            && !cache.exists()
            && let Some(lock) = StoreLock::try_take(&cache)
        {
            drop(lock);
            let _ = std::fs::remove_file(&path);
        }
    }
    pruned
}

/// Held while this process writes `target`: another instance doing the same
/// finds it taken and can skip. Released on drop or process death.
pub(crate) struct StoreLock(#[allow(dead_code)] std::fs::File);

impl StoreLock {
    pub(crate) fn try_take(target: &Path) -> Option<StoreLock> {
        // Read and write, not append: Windows locks only a handle opened so.
        let file =
            std::fs::File::options().read(true).write(true).create(true).truncate(false).open(lock_for(target)).ok()?;
        match file.try_lock() {
            Ok(()) => {}
            // The browser's file system has no locks, and no other instance writes to it.
            Err(std::fs::TryLockError::Error(e))
                if cfg!(target_os = "emscripten") && e.kind() == std::io::ErrorKind::Unsupported => {}
            Err(_) => return None,
        }
        Some(StoreLock(file))
    }
}

/// The build locks this process holds.
static HELD: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// A held [`build_lock`]: released on drop or process death.
pub(crate) struct BuildLock(#[allow(dead_code)] std::fs::File, PathBuf);

impl Drop for BuildLock {
    fn drop(&mut self) {
        HELD.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.1);
    }
}

/// Held while this process builds `target`: another instance missing it too
/// waits here, then reads what this one stored. `None` where the file
/// system has no locks, and where this process holds it already: a lock is
/// per open file, so a second open (a later build run while the state of an
/// earlier one still holds it) would wait on itself forever.
///
/// The wait is bounded by `wait`: a run whose builder hangs or is stopped builds the cache
/// itself then, as without locks. No step budget sees a wait, so an unbounded one could hang.
pub(crate) fn build_lock(target: &Path, wait: std::time::Duration) -> Option<BuildLock> {
    let path = target.with_extension("building.lock");
    if !HELD.lock().unwrap_or_else(|e| e.into_inner()).insert(path.clone()) {
        return None;
    }
    let opened = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(&path);
    let Ok(file) = opened else {
        HELD.lock().unwrap_or_else(|e| e.into_inner()).remove(&path);
        return None;
    };
    let lock = BuildLock(file, path);
    let until = std::time::Instant::now() + wait;
    loop {
        match lock.0.try_lock() {
            Ok(()) => return Some(lock),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < until => {
                std::thread::sleep(std::time::Duration::from_millis(100))
            }
            Err(_) => return None,
        }
    }
}

fn lock_for(target: &Path) -> PathBuf {
    target.with_extension("lock")
}

/// Whether `dir` holds `limits.cache_size` already (0: no bound).
pub(crate) fn full(cfg: &crate::project::config::Config, dir: &Path) -> bool {
    let bound = cfg.limits.cache_size.as_u64();
    bound > 0 && dir_size(dir) >= bound
}

/// What the files in `dir` and below it weigh.
pub(crate) fn dir_size(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// The caches this process used, each open under a shared lock until it ends:
/// [`prune_caches`] of any process leaves a cache alone that one still runs on.
static IN_USE: std::sync::Mutex<std::collections::BTreeMap<PathBuf, std::fs::File>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Mark a cache as just used, for [`prune_caches`]' least-recently-used order,
/// and as in use by this process ([`IN_USE`]). A cache stored anew is another
/// file under the same name: the mark moves to it.
pub(crate) fn touch(path: &Path) {
    let Ok(file) = std::fs::File::options().append(true).open(path) else { return };
    let _ = file.set_modified(std::time::SystemTime::now());
    // Where the file system has no locks (the browser's) no other process prunes.
    let _ = file.try_lock_shared();
    IN_USE.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_path_buf(), file);
}

/// Whether some process runs on the cache at `path` ([`touch`]): its file is locked.
fn in_use(path: &Path) -> bool {
    let Ok(file) = std::fs::File::options().append(true).open(path) else { return false };
    matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock))
}

/// The release a kernel file belongs to: the year of its own `\fmtversion`,
/// so a tree at any path, such as a bundle, is named as the distribution
/// names it. Without one, [`tree_name`].
pub fn release_name(source: &Path) -> String {
    static MEMO: std::sync::LazyLock<std::sync::Mutex<crate::fixed::HashMap<PathBuf, String>>> =
        std::sync::LazyLock::new(Default::default);
    if let Some(known) = MEMO.lock().unwrap_or_else(|e| e.into_inner()).get(source) {
        return known.clone();
    }
    let year = std::fs::File::open(source).ok().and_then(|file| {
        use std::io::Read;
        let mut head = Vec::new();
        file.take(1 << 16).read_to_end(&mut head).ok()?;
        let version = crate::caches::distribution::braced_after(&String::from_utf8_lossy(&head), "\\fmtversion")?;
        let year = version.get(..4)?;
        (year.chars().all(|c| c.is_ascii_digit()) && version.get(4..5) == Some("-")).then(|| year.to_string())
    });
    let name = year.unwrap_or_else(|| tree_name(source));
    MEMO.lock().unwrap_or_else(|e| e.into_inner()).insert(source.to_path_buf(), name.clone());
    name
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

/// A temporary file beside `target`, unique to this process and thread, to
/// write a cache into and then rename: concurrent writers and readers never
/// see half a file.
pub(crate) fn temporary_for(target: &Path) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    target.with_extension(format!("{}-{n}.tmp", std::process::id()))
}

/// This build's kernel caches in `directory` as (engine and release, bytes), read from the
/// file names alone: nothing is loaded or built.
pub fn kernel_caches(directory: &Path) -> Vec<(String, u64)> {
    let Ok(entries) = std::fs::read_dir(directory) else { return Vec::new() };
    let mut found: Vec<(String, u64)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let (family, key, _) = split_cache_name(&name)?;
            let family = family.strip_prefix("format-").filter(|_| key == cache_key())?;
            Some((family.to_string(), e.metadata().ok()?.len()))
        })
        .collect();
    found.sort();
    found
}

/// How many package caches the directory holds, and their total size.
pub fn package_caches(directory: &Path) -> (usize, u64) {
    let Ok(entries) = std::fs::read_dir(directory) else { return (0, 0) };
    entries
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("package-") && n.ends_with(".postcard")))
        .filter_map(|e| e.metadata().ok())
        .fold((0, 0), |(n, bytes), meta| (n + 1, bytes + meta.len()))
}

/// Clear satex caches to re-index on next run.
pub fn clear(directory: &Path) -> std::io::Result<usize> {
    let Ok(entries) = std::fs::read_dir(directory) else { return Ok(0) };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "postcard") {
            std::fs::remove_file(&path)?;
            removed += 1;
        }
    }
    Ok(removed)
}

impl Format {
    /// Capture environment state after `latex.ltx` interpretation.
    pub(crate) fn capture(
        source: &Path,
        interner: &Interner,
        env: &Env,
        files: Vec<(String, LoadKind)>,
        sites: Vec<(u32, u16, u32, u32)>,
        wild: &crate::analysis::machine::Wild,
        roots: &Roots,
    ) -> Option<Format> {
        content_hash(source)?;
        let hashes = files.iter().map(|(path, _)| content_hash(Path::new(path))).collect();
        let lines = files.iter().filter_map(|(path, _)| std::fs::read(path).ok());
        let lines = lines.map(|text| text.iter().filter(|&&c| c == b'\n').count() as u64).sum();
        let files = files.into_iter().map(|(path, kind)| (roots.encode(&path), kind)).collect();
        let (mut numbers, mut bindings): (Vec<Numbers>, Vec<_>) = Default::default();
        for i in 0..interner.len() as u32 {
            let Some(binding) = env.get(Sym(i)) else { continue };
            let may = binding.may.as_ref().map(|may| may.to_vec());
            let number = match binding.value {
                Value::Int(n) => Some((false, n)),
                Value::Dimen(n) => Some((true, n)),
                _ => None,
            };
            match (&binding.meaning, number) {
                (Meaning::Undefined, _) if may.is_none() => {}
                (Meaning::Unknown, Some((dimen, n))) if may.is_none() => match numbers.last_mut() {
                    Some(l) if l.dimen == dimen && l.first as usize + l.values.len() == i as usize => l.values.push(n),
                    _ => numbers.push(Numbers { first: i, dimen, values: vec![n] }),
                },
                _ => bindings.push((i, binding.meaning.clone(), binding.value.clone(), may)),
            }
        }
        Some(Format {
            source: roots.encode(&source.display().to_string()),
            names: interner.names().iter().collect(),
            numbers,
            bindings,
            catcodes: Vec::new(),
            files,
            hashes,
            lines,
            sites,
            // Sorted, because a map's order is the process's: two runs that
            // built the same format would otherwise write different bytes.
            aliases: {
                let mut aliases: Vec<(u32, u32)> = env.aliases.iter().map(|(a, b)| (a.0, b.0)).collect();
                aliases.sort_unstable();
                aliases
            },
            wild: wild.clone(),
            diagnostics: Vec::new(),
            gaps: Vec::new(),
            definers: Vec::new(),
            lua: Vec::new(),
            lookups: Vec::new(),
            asked: Vec::new(),
        })
    }

    /// Keep what the kernel build diagnosed, and the gaps it recorded, so a
    /// run that installs this cache reports them again.
    pub(crate) fn diagnosed(
        mut self,
        diagnostics: &[Diagnostic],
        gaps: &crate::fixed::HashSet<(&'static str, Sym)>,
    ) -> Format {
        self.diagnostics = diagnostics
            .iter()
            .map(|d| {
                let severity = SEVERITIES.iter().position(|s| *s == d.severity).unwrap_or(0) as u8;
                (severity, d.code.to_string(), d.message.clone(), d.span, d.count)
            })
            .collect();
        // Sorted: a cache file must not depend on hash order.
        self.gaps = gaps.iter().map(|(code, sym)| ((*code).to_string(), sym.0)).collect();
        self.gaps.sort();
        self
    }

    /// The kernel cache for `source`, its paths resolved against `roots`,
    /// if every file it was read from still has the content it had.
    pub(crate) fn load(dir: &Path, source: &Path, engine: &str, preload: u64, roots: &Roots) -> Result<Format, String> {
        load_hashes(dir);
        let path = cache_file(dir, source, engine, preload, roots);
        let bytes = std::fs::read(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => miss_reason(dir, &path),
            _ => format!("{}: {e}", path.display()),
        })?;
        let mut format: Format = postcard::from_bytes(&bytes).map_err(|e| format!("cannot decode the cache: {e}"))?;
        for ((file, _), hash) in format.files.iter_mut().zip(&format.hashes) {
            *file = roots.decode(file);
            if content_hash(Path::new(file)) != *hash {
                return Err(format!("content changed: {file}"));
            }
        }
        save_hashes(dir);
        touch(&path);
        Ok(format)
    }

    pub(crate) fn store(
        &self,
        dir: &Path,
        source: &Path,
        engine: &str,
        preload: u64,
        bound: u64,
        roots: &Roots,
    ) -> std::io::Result<()> {
        // a file changed since the capture (`language.dat` regenerated meanwhile): stale before it is
        // written, and stored after a newer run's cache it would make the next run rebuild
        let changed = |((file, _), hash): (&(String, LoadKind), &Option<u64>)| {
            content_hash(Path::new(&roots.decode(file))) != *hash
        };
        if self.files.iter().zip(&self.hashes).any(changed) {
            return Ok(());
        }
        std::fs::create_dir_all(dir)?;
        let bytes = postcard::to_allocvec(self).map_err(|e| std::io::Error::other(e.to_string()))?;
        save_hashes(dir);
        let target = cache_file(dir, source, engine, preload, roots);
        let Some(_lock) = StoreLock::try_take(&target) else { return Ok(()) };
        let temporary = temporary_for(&target);
        if let Err(e) = std::fs::write(&temporary, bytes).and_then(|()| std::fs::rename(&temporary, target)) {
            let _ = std::fs::remove_file(&temporary);
            return Err(e);
        }
        prune(dir, source, engine, bound);
        Ok(())
    }

    /// Reinstate cached meanings (cache has own interner; catalog applied on top).
    pub fn install(self, interner: &mut Interner, env: &mut Env) -> Vec<(char, u8)> {
        *interner = Interner::from_table(self.names);
        let numbers = self.numbers.iter().flat_map(|run| {
            let at = |(i, &n): (usize, &i64)| {
                (run.first + i as u32, Binding { value: run.value(n), ..Binding::builtin(Meaning::Unknown) })
            };
            run.values.iter().enumerate().map(at)
        });
        let bindings = self.bindings.into_iter().map(|(i, meaning, value, may)| {
            let (certain, may) = (may.is_none(), may.map(Into::into));
            (i, Binding { value, certain, may, ..Binding::builtin(meaning) })
        });
        *env = Env::holding(interner.len(), numbers.chain(bindings));
        env.aliases = self.aliases.iter().map(|&(a, b)| (Sym(a), Sym(b))).collect();
        self.catcodes
    }

    /// The format with only the names something in it uses, and the `kept` first ones, which the
    /// run had before the kernel: a build names every text it ever looked up (expl3's Unicode
    /// tables, a third of them), which each run and each state kept of one would carry. The rest
    /// move up in order. `None` where what it holds cannot be renumbered.
    pub(crate) fn compacted(&self, kept: usize) -> Option<Format> {
        use crate::engine::tex::codec::{Mode, with};
        let files: crate::fixed::HashMap<_, _> = (0..=self.files.len()).map(|f| (f as _, f as u32)).collect();
        let write = |syms| {
            let mode = Mode::Encode { syms, sym_order: Vec::new(), files: files.clone(), file_order: Vec::new() };
            with(mode, || postcard::to_allocvec(&self.bindings))
        };
        let (_, Mode::Encode { sym_order, .. }) = write(Default::default()) else { return None };
        let mut used = vec![false; self.names.len()];
        used.iter_mut().take(kept).for_each(|u| *u = true);
        let sites = self.sites.iter().map(|s| s.0);
        let own = self.bindings.iter().map(|b| b.0).chain(sites).chain(self.gaps.iter().map(|g| g.1));
        let aliases = self.aliases.iter().flat_map(|&(a, b)| [a, b]);
        let numbers = self.numbers.iter().flat_map(|run| run.first..run.first + run.values.len() as u32);
        own.chain(aliases).chain(sym_order).chain(numbers).for_each(|i| used[i as usize] = true);
        let mut next = 0;
        let map: Vec<u32> = used.iter().map(|&u| (next, next += u32::from(u)).0).collect();
        let to = |i: u32| map[i as usize];
        let all = used.iter().enumerate().filter(|u| *u.1).map(|(i, _)| (i as u32, map[i])).collect();
        let mut bindings: Vec<(u32, Meaning, Value, Option<Vec<Meaning>>)> =
            postcard::from_bytes(&write(all).0.ok()?).ok()?;
        bindings.iter_mut().for_each(|b| b.0 = to(b.0));
        Some(Format {
            names: self.names.iter().zip(&used).filter(|n| *n.1).map(|n| n.0).collect(),
            // All of them are used, so those of a run stay one after the other.
            numbers: self.numbers.iter().map(|run| Numbers { first: to(run.first), ..run.clone() }).collect(),
            bindings,
            sites: self.sites.iter().map(|&(sym, file, line, col)| (to(sym), file, line, col)).collect(),
            gaps: self.gaps.iter().map(|(code, sym)| (code.clone(), to(*sym))).collect(),
            aliases: self.aliases.iter().map(|&(a, b)| (to(a), to(b))).collect(),
            source: self.source.clone(),
            catcodes: self.catcodes.clone(),
            files: self.files.clone(),
            hashes: self.hashes.clone(),
            lines: self.lines,
            wild: self.wild.clone(),
            diagnostics: self.diagnostics.clone(),
            definers: self.definers.clone(),
            lua: self.lua.clone(),
            lookups: self.lookups.clone(),
            asked: self.asked.clone(),
        })
    }

    pub fn definitions(&self) -> usize {
        self.bindings.len() + self.numbers.iter().map(|run| run.values.len()).sum::<usize>()
    }

    pub(crate) fn lines(&self) -> u64 {
        self.lines
    }

    /// The files the kernel was read from, for a run that installs it.
    pub fn files(&self) -> &[(String, LoadKind)] {
        &self.files
    }

    /// Where the kernel defined each name: symbol, file and line.
    pub fn definers(&self) -> &[String] {
        &self.definers
    }

    pub(crate) fn with_definers(mut self, definers: Vec<String>) -> Format {
        self.definers = definers;
        self
    }

    pub fn lua(&self) -> &[(i64, Vec<u8>)] {
        &self.lua
    }

    pub(crate) fn with_lua(mut self, lua: Vec<(i64, Vec<u8>)>) -> Format {
        self.lua = lua;
        self
    }

    pub(crate) fn asked(&self) -> &[String] {
        &self.asked
    }

    pub(crate) fn with_asked(mut self, asked: Vec<String>) -> Format {
        self.asked = asked;
        self
    }

    /// The codes the kernel run set, against [`crate::engine::tex::CatcodeTable::latex`].
    pub(crate) fn with_lookups<'l>(
        mut self,
        lookups: impl Iterator<Item = (&'l (String, LoadKind), &'l Option<PathBuf>)>,
        roots: &Roots,
    ) -> Format {
        let found = |p: &PathBuf| roots.encode(&p.display().to_string());
        self.lookups = lookups.map(|((name, kind), hit)| (name.clone(), *kind, hit.as_ref().map(found))).collect();
        // Sorted: a cache file must not depend on hash order.
        self.lookups.sort_by(|a, b| (&a.0, a.1 as u8).cmp(&(&b.0, b.1 as u8)));
        self
    }

    /// [`Format::lookups`] as this run's `roots` name the files.
    pub(crate) fn lookups<'f>(
        &'f self,
        roots: &'f Roots,
    ) -> impl Iterator<Item = (&'f str, LoadKind, Option<PathBuf>)> {
        self.lookups
            .iter()
            .map(|(name, kind, hit)| (name.as_str(), *kind, hit.as_ref().map(|p| roots.decode(p).into())))
    }

    /// Whether every project may install the capture: all it read and found lies in a TeX tree.
    /// A file without a hash is none on disk: the kernel wrote it itself (`texsys.aux`).
    pub(crate) fn shared(&self) -> bool {
        let tree = |p: &String| p.starts_with('$') && !p.starts_with("$PROJECT/");
        let read = self.files.iter().zip(&self.hashes).filter(|(_, hash)| hash.is_some()).map(|(file, _)| &file.0);
        read.chain(self.lookups.iter().filter_map(|l| l.2.as_ref())).all(tree)
    }

    pub(crate) fn with_catcodes(mut self, catcodes: Vec<(char, u8)>) -> Format {
        self.catcodes = catcodes;
        self
    }

    pub fn sites(&self) -> &[(u32, u16, u32, u32)] {
        &self.sites
    }

    pub(crate) fn wild(&self) -> &crate::analysis::machine::Wild {
        &self.wild
    }
}

impl Machine<'_> {
    /// Raise again what the kernel build diagnosed, so a run that installs
    /// the cache reports what the run that built it reported.
    pub(crate) fn restore_format_diagnostics(&mut self, format: &Format) {
        for (severity, code, message, span, count) in &format.diagnostics {
            let code = leak(code);
            let severity = SEVERITIES[usize::from(*severity).min(SEVERITIES.len() - 1)];
            let before = self.out.facts.diagnostics.len();
            self.diagnose(severity, code, *span, message.clone());
            // The row it landed on: a new one, or the one it was merged
            // into.  Either way it now counts once, and the build counted
            // it `count` times.
            let at = match self.out.facts.diagnostics.len() > before {
                true => Some(before),
                false => self
                    .out
                    .facts
                    .diagnostics
                    .iter()
                    .position(|d| d.code == code && d.span == *span && d.message == *message),
            };
            if let Some(row) = at.and_then(|at| self.out.facts.diagnostics.get_mut(at)) {
                row.count = row.count.saturating_sub(1).saturating_add(*count);
            }
        }
        for (code, sym) in &format.gaps {
            self.gaps.insert((leak(code), Sym(*sym)));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::engine::tex::{ArgSpec, Catcode, MacroDef, ParameterText, Span, Tok, Token};
    use crate::engine::value::Value;

    /// A build lock another holder keeps is waited on only for the bound, then the run builds
    /// alone. A blocking wait counted toward no budget: a stopped builder hung every later run.
    #[test]
    fn a_build_lock_held_elsewhere_is_waited_on_for_the_bound_only() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/scratch/build-lock-held-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("k.cache");
        // another open file description stands for another process
        let other = std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(target.with_extension("building.lock"))
            .unwrap();
        other.lock().unwrap();
        let wait = std::time::Duration::from_millis(300);
        let start = std::time::Instant::now();
        assert!(build_lock(&target, wait).is_none(), "the lock stays with its holder");
        assert!(start.elapsed() >= wait && start.elapsed() < wait * 10, "{:?}", start.elapsed());
        drop(other);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A build lock this process holds is never waited on: the second take
    /// returns at once. chemfig's manual probe hung forever when its second
    /// build run took the lock its first run's state still held.
    #[test]
    fn a_build_lock_this_process_holds_is_not_waited_on() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/scratch/build-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("package-x.postcard");
        let held = build_lock(&target, std::time::Duration::ZERO).expect("the first take");
        assert!(build_lock(&target, std::time::Duration::ZERO).is_none(), "the second take waits on nothing");
        drop(held);
        assert!(build_lock(&target, std::time::Duration::ZERO).is_some(), "a released lock is taken again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn sample() -> Format {
        let mut interner = Interner::default();
        let name = interner.intern("mymacro");
        let body: Vec<Token> = vec![
            Token::new(Tok::Cs(name), Span::new(1, 2, 3)),
            Token::new(Tok::Chr('x', Catcode::Letter), Span::new(1, 2, 4)),
            Token::new(Tok::Param(1), Span::new(1, 2, 5)),
        ];
        let mac = MacroDef {
            parameter_text: ParameterText::from_tokens(&body, |_| false),
            arg_spec: Some(ArgSpec {
                items: vec![
                    crate::engine::tex::ArgType::Optional(Some("d".into())),
                    crate::engine::tex::ArgType::Mandatory,
                ],
                raw: "O{d}m".into(),
            }),
            replacement_text: Rc::from(body),
            long: true,
            outer: false,
            protected: true,
        };
        let mut env = Env::with_capacity(interner.len());
        env.set(name, Binding::builtin(Meaning::Macro(Rc::new(mac))), true);
        env.set_value(name, Value::Dimen(65536), true);
        Format {
            numbers: Vec::new(),
            source: "latex.ltx".into(),
            names: interner.names().iter().collect(),
            bindings: (0..interner.len() as u32)
                .filter_map(|i| {
                    let binding = env.get(Sym(i))?;
                    Some((i, binding.meaning.clone(), binding.value.clone(), None))
                })
                .collect(),
            catcodes: vec![('@', 11)],
            files: vec![("latex.ltx".to_string(), LoadKind::Input)],
            hashes: vec![Some(1)],
            lines: 1,
            sites: Vec::new(),
            aliases: Vec::new(),
            diagnostics: vec![(1, "invalid-code".into(), "invalid code (8217)".into(), Span::new(3, 2, 1), 2)],
            gaps: vec![("unsupported-primitive".into(), 0)],
            definers: vec!["def".into()],
            lua: vec![(1, b"return {}".to_vec())],
            lookups: vec![("texsys.cfg".into(), LoadKind::Input, None)],
            asked: vec!["assume_positions".into()],
            wild: {
                let mut wild = crate::analysis::machine::Wild::default();
                wild.add("MT@inh@".into(), String::new(), false, Some(crate::engine::tex::Meaning::Unknown));
                wild
            },
        }
    }

    #[test]
    fn a_format_survives_the_round_trip() {
        let bytes = postcard::to_allocvec(&sample()).expect("encodes");
        let back: Format = postcard::from_bytes(&bytes).expect("decodes");
        assert!(back.names == sample().names);
        assert_eq!(back.bindings.len(), sample().bindings.len());
        assert_eq!(back.catcodes, sample().catcodes);
        assert_eq!(back.diagnostics, sample().diagnostics);
        assert_eq!(back.gaps, sample().gaps);
        // The names the kernel may have defined from unknown text.
        assert_eq!(back.wild, sample().wild);
        assert!(!back.wild.is_empty());
    }

    /// Intuition: a build names every text it looks up, and a run needs only those its meanings
    /// mention. The names the run had first keep their numbers, the others move up together with
    /// all that points at them. Pins kernel caches a third of whose names nothing used, which
    /// every run, checkpoint and document cache then carried.
    #[test]
    fn a_stored_kernel_keeps_only_the_names_it_uses() {
        let mut format = sample();
        let (first, body) = (format.names.clone(), format.bindings[0].clone());
        format.names = ["had", "looked up", "mymacro", "looked up too", "other"].into_iter().collect();
        let Meaning::Macro(mac) = &body.1 else { panic!("a macro") };
        let call = |sym| Token::new(Tok::Cs(Sym(sym)), Span::new(1, 2, 3));
        let text =
            |sym| Meaning::Macro(Rc::new(MacroDef { replacement_text: Rc::from([call(sym)]), ..(**mac).clone() }));
        format.bindings = vec![(2, text(4), body.2.clone(), Some(vec![text(4), text(0)]))];
        (format.sites, format.aliases, format.gaps) = (vec![(2, 1, 7, 1)], vec![(4, 2)], vec![("gap".into(), 2)]);
        let small = format.compacted(1).expect("renumbered");
        assert!(small.names.iter().eq(["had", "mymacro", "other"]));
        assert_eq!(
            (small.sites, small.aliases, small.gaps),
            (vec![(1, 1, 7, 1)], vec![(2, 1)], vec![("gap".into(), 1)])
        );
        let [(1, meaning, _, Some(may))] = &small.bindings[..] else { panic!("one binding of `mymacro`") };
        let called = |m: &Meaning| m.as_macro().map(|m| (m.replacement_text[0].tok, m.replacement_text[0].span));
        let expected = |sym| Some((Tok::Cs(Sym(sym)), Span::new(1, 2, 3)));
        assert_eq!(called(meaning), expected(2));
        assert_eq!([called(&may[0]), called(&may[1])], [expected(2), expected(0)]);
        assert!(sample().compacted(1).expect("nothing unused").names == first);
    }

    /// Intuition: a kernel is mostly numbers, the cells of expl3's integer arrays, so those are
    /// kept apart as runs. Pins that a run read back binds what each name had: a captured
    /// environment and the one its cache installs hold the same, negative numbers, a name
    /// between two runs and a change of kind within one included, also after renumbering.
    #[test]
    fn names_that_only_hold_numbers_survive_the_cache() {
        let (mut interner, mut env) = (Interner::default(), Env::default());
        let values =
            [Value::Dimen(5), Value::Dimen(-7), Value::Int(3), Value::Unknown, Value::Dimen(1 << 40), Value::Int(-1)];
        for (i, value) in values.iter().enumerate() {
            interner.intern(&format!("only looked up {i}"));
            let sym = interner.intern(&format!("cell{i}"));
            env.set(sym, Binding { value: value.clone(), ..Binding::builtin(Meaning::Unknown) }, true);
        }
        for i in 0..5000 {
            let sym = interner.intern(&format!("run{i}"));
            env.set(sym, Binding { value: Value::Dimen(i * i - 9), ..Binding::builtin(Meaning::Unknown) }, true);
        }
        let source = std::env::current_exe().expect("a file");
        let roots = Roots::new(&[], None, None);
        let format = Format::capture(&source, &interner, &env, Vec::new(), Vec::new(), &Default::default(), &roots);
        let format = format.expect("captured").compacted(0).expect("renumbered");
        assert_eq!(format.definitions(), values.len() + 5000);
        let bytes = postcard::to_allocvec(&format).expect("encodes");
        let back: Format = postcard::from_bytes(&bytes).expect("decodes");
        let (mut names, mut installed) = (Interner::default(), Env::default());
        back.install(&mut names, &mut installed);
        assert_eq!(names.len(), values.len() + 5000, "a name only looked up is not kept");
        for i in 0..names.len() as u32 {
            let was = env.slot(interner.lookup(names.name(Sym(i))).expect("named")).expect("bound");
            let is = installed.slot(Sym(i)).expect("bound");
            // By its text: an unknown value equals none.
            assert_eq!(format!("{is:?}"), format!("{was:?}"));
        }
    }

    /// A name a join left maybe undefined stays so: without its set it
    /// would come back certainly defined.
    #[test]
    fn a_meaning_set_survives_the_cache() {
        use crate::engine::builtins::Primitive;
        let mut format = sample();
        let relax = Meaning::Primitive(Primitive::Relax);
        let set = vec![relax.clone(), Meaning::Undefined];
        format.names.push("maybe");
        let index = format.names.len() as u32 - 1;
        format.bindings.push((index, relax, Value::Unknown, Some(set.clone())));
        let bytes = postcard::to_allocvec(&format).expect("encodes");
        let back: Format = postcard::from_bytes(&bytes).expect("decodes");
        let (mut interner, mut env) = (Interner::default(), Env::default());
        back.install(&mut interner, &mut env);
        let binding = env.slot(Sym(index)).expect("bound");
        assert_eq!(binding.may.as_deref(), Some(&set[..]));
        assert!(!binding.certain);
    }

    #[test]
    fn a_pruned_family_leaves_no_lock_behind() {
        let dir = std::env::temp_dir().join(format!("satex-locks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let family = "format-pdftex-2026";
        let make = |interpreter: &str, key: &str, bytes: u64| {
            for extension in ["postcard", "lock"] {
                let path = dir.join(format!("{family}-{interpreter}-{key}.{extension}"));
                let file = std::fs::File::create(&path).unwrap();
                if extension == "postcard" {
                    file.set_len(bytes).unwrap();
                }
            }
        };
        make("mine", "1", 10);
        for i in 0..6 {
            make(&format!("other{i}"), "1", 100);
        }
        // Four other builds are kept whatever the bound says, and the rest
        // only while they fit: 250 bytes leaves none of the last two.
        prune_family(&dir, family, "mine", 250);
        let mut left: Vec<String> =
            std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        let caches = left.iter().filter(|n| n.ends_with(".postcard")).count();
        let locks = left.iter().filter(|n| n.ends_with(".lock")).count();
        assert_eq!(caches, 5, "{left:?}");
        assert_eq!(locks, caches, "every cache that went took its lock: {left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cache_another_process_holds_is_not_evicted() {
        let dir = std::env::temp_dir().join(format!("satex-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let family = "format-pdftex-2026";
        let path = |interpreter: &str| dir.join(format!("{family}-{interpreter}-1.postcard"));
        // Six other builds, newest first: the four most recent are kept
        // whatever the bound says, so `held` and `also` are the two the
        // bound would evict.
        let others = ["one", "two", "three", "four", "held", "also"];
        for (age, interpreter) in others.iter().enumerate() {
            let file = std::fs::File::create(path(interpreter)).unwrap();
            file.set_len(1000).unwrap();
            file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age as u64 + 1)).unwrap();
        }
        std::fs::File::create(path("mine")).unwrap().set_len(1000).unwrap();
        // `held` is being written by someone: the bound says it must go,
        // the lock says it must not.  Unlinking it would let the next
        // writer lock an inode its holder cannot see.
        let lock = StoreLock::try_take(&path("held")).expect("the lock is free to take here");
        prune_family(&dir, family, "mine", 1);
        assert!(path("held").exists(), "a locked cache was evicted");
        assert!(path("mine").exists(), "this build's own cache was evicted");
        assert!(!path("also").exists(), "a free cache beyond the bound was kept");
        drop(lock);
        // Once it is free, the same rule removes it.
        crate::util::eventually(|| {
            prune_family(&dir, family, "mine", 1);
            !path("held").exists()
        });
        assert!(!path("held").exists(), "a cache kept only by its lock was kept after the lock went");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cache_key_is_a_whole_name_segment() {
        let key = cache_key();
        let name = |key: &str| format!("format-pdftex-2026-{key}-0123.postcard");
        assert!(is_current_cache(&name(key)));
        assert!(!is_current_cache(&name(&format!("{key}d0123456789abcdef"))));
        assert!(!is_current_cache(&name(&key[..key.len() - 1])));
        assert!(is_current_cache(&format!("package-a-{key}-0123.postcard")));
        assert_eq!(cache_holds(&format!("package-koma-script-{key}-0123.postcard")), Some("koma-script"));
        // A name from before keys replaced encoding versions is another build's.
        assert!(!is_current_cache(&format!("format-pdftex-2026-v9-s2{key}-0123.postcard")));
        // A build whose key extends this one's is another build to `miss_reason`.
        let dir = std::env::temp_dir().join(format!("satex-miss-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name(&format!("{key}x"))), b"").unwrap();
        let reason = miss_reason(&dir, &dir.join(name(key)));
        assert!(reason.contains("another satex build"), "{reason}");
        std::fs::write(dir.join(name(key).replace("0123", "4567")), b"").unwrap();
        let reason = miss_reason(&dir, &dir.join(name(key)));
        assert!(reason.contains("under another key"), "{reason}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: the size bound drops the caches used longest ago, and a build of several
    /// runs uses each of its caches again in every run. Bug pinned: a cache a running
    /// process had used was dropped under it (by its own next store, or by another
    /// process), so the next build run found it missing and built it again, run after run.
    #[test]
    fn pruning_leaves_a_cache_a_process_runs_on() {
        let key = cache_key();
        let dir = std::env::temp_dir().join(format!("satex-prune-used-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = 100;
        let names = ["used", "idle"].map(|n| dir.join(format!("package-{n}-{key}-1.postcard")));
        for path in &names {
            std::fs::File::create(path).unwrap().set_len(bytes).unwrap();
        }
        std::fs::File::create(dir.join(format!("format-pdftex-2026-{key}-1.postcard"))).unwrap();
        touch(&names[0]);
        // A bound below either file: only what is in use stays.
        let pruned = prune_caches(&dir, bytes / 2);
        assert_eq!((pruned.files, names[0].exists(), names[1].exists()), (1, true, false));
        // The process is done with it: the bound holds again.
        IN_USE.lock().unwrap().remove(&names[0]);
        let mut files = 0;
        crate::util::eventually(|| {
            files += prune_caches(&dir, bytes / 2).files;
            !names[0].exists()
        });
        assert_eq!((files, names[0].exists()), (1, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: `satex cache status` names the kernel caches from file names alone: those
    /// of this build's key, as (engine and release, bytes), sorted. Other builds' kernels,
    /// package caches and stray files are not this build's kernel, and a missing directory
    /// is no cache. Bug pinned: status loaded (or built) the kernel to show it.
    #[test]
    fn kernel_caches_lists_this_builds_kernels_from_file_names() {
        let (key, other) = (cache_key(), format!("{}x", cache_key()));
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/scratch/kernel-caches-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: String, bytes: u64| std::fs::File::create(dir.join(name)).unwrap().set_len(bytes).unwrap();
        file(format!("format-pdftex-2026-{key}-1.postcard"), 30);
        file(format!("format-luatex-2025-{key}-2.postcard"), 20);
        file(format!("format-pdftex-2026-{other}-3.postcard"), 10);
        file(format!("package-hyperref-{key}-4.postcard"), 40);
        file("notes.txt".to_string(), 5);
        let kernels = kernel_caches(&dir);
        assert_eq!(kernels, [("luatex-2025".to_string(), 20), ("pdftex-2026".to_string(), 30)]);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(kernel_caches(&dir).is_empty(), "no directory, no kernels");
    }

    #[test]
    fn pruning_keeps_what_a_build_can_read_within_the_bound() {
        let key = cache_key();
        let dir = std::env::temp_dir().join(format!("satex-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, bytes: u64, age: u64| {
            let path = dir.join(name);
            let f = std::fs::File::create(&path).unwrap();
            f.set_len(bytes).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age)).unwrap();
        };
        file(&format!("format-pdftex-2026-{key}-1.postcard"), 10, 0);
        // Other builds' kernels: the newest KEEP_OTHER_VERSIONS stay, older ones go.
        let others: Vec<String> = (0..=KEEP_OTHER_VERSIONS).map(|i| format!("d{i:016x}")).collect();
        for (age, other) in others.iter().enumerate() {
            file(&format!("format-pdftex-2026-{other}-1.postcard"), 10, age as u64 + 1);
        }
        let dropped = others.last().unwrap();
        // This build's packages: kept while the bound allows.
        file(&format!("package-a-{key}-1.postcard"), 100, 0);
        file(&format!("package-b-{key}-1.postcard"), 100, 50);
        file(&format!("package-c-{key}-1.postcard"), 100, 100);
        // An interpreter without a kernel cache, or a name no build writes: dead or bounded.
        file(&format!("package-a-{dropped}-1.postcard"), 100, 0);
        file("package-a-v16-s2d0-1.postcard", 100, 200);
        let pruned = prune_caches(&dir, 250 + 10 * KEEP_OTHER_VERSIONS as u64);
        let mut left: Vec<String> =
            std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(pruned.files, 4, "{left:?}");
        let mut kept: Vec<String> = others[..KEEP_OTHER_VERSIONS]
            .iter()
            .map(|o| format!("format-pdftex-2026-{o}-1.postcard"))
            .chain([
                format!("format-pdftex-2026-{key}-1.postcard"),
                format!("package-a-{key}-1.postcard"),
                format!("package-b-{key}-1.postcard"),
            ])
            .collect();
        kept.sort();
        assert_eq!(left, kept);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
