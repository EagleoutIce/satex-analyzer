//! Format cache: interpret `latex.ltx` once, cache for reuse.

pub(crate) use crate::util::digest::{Digest, bytes_hash};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::analysis::facts::{Diagnostic, Severity};
use crate::analysis::graph::Calls;
use crate::analysis::machine::Machine;
use crate::engine::builtins::LoadKind;
use crate::engine::env::{Binding, Env};
use crate::engine::tex::Stored as StoredTexts;
use crate::engine::tex::codec::{self, Packed, Packer, Unpacker};
use crate::engine::tex::{ArgSpec, Body, Interner, MacroDef, Meaning, NameTable, ParameterText, Span, Sym};
use crate::engine::value::Value;
use crate::util::stamp::Stamp;

/// The key every cache file name carries: the digest of the interpreter's source (build.rs).
/// Editing what a cache holds or how it is encoded changes it, so no version is bumped by hand.
pub fn cache_key() -> &'static str {
    #[cfg(test)]
    if let Some(key) = OTHER_BUILD.get() {
        return key;
    }
    env!("SATEX_CACHE_GUARD")
}

#[cfg(test)]
thread_local! {
    static OTHER_BUILD: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// What `f` gives in another satex build, one whose [`cache_key`] is `key`.
#[cfg(test)]
pub(crate) fn as_build<R>(key: &'static str, f: impl FnOnce() -> R) -> R {
    let before = OTHER_BUILD.replace(Some(key));
    let result = f();
    OTHER_BUILD.set(before);
    result
}

/// [`Severity`] by index, so a cache stores a byte and not a name.
pub(crate) const SEVERITIES: [Severity; 5] =
    [Severity::Info, Severity::Warning, Severity::Imprecision, Severity::Unsupported, Severity::Assumption];

/// A diagnostic the kernel build raised: severity index, code, message, span, count.
type CachedDiagnostic = (u8, String, String, Span, u32);

/// Consecutive names' numbers, all dimensions or all integers.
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

/// A format's macros, ascending by name. Texts are stored apart and decoded where read ([`Body`]); parameters are shared.
mod macros {
    use super::*;
    use serde::{Deserializer, Serializer};

    type Parameters = (ParameterText, Option<ArgSpec>);

    /// Name step from the last, parameters and prefix bits, text length.
    struct Row([u64; 3]);

    /// A row's second number: the parameters' index above these prefix bits.
    const LONG: u64 = 1;
    const OUTER: u64 = 2;
    const PROTECTED: u64 = 4;
    const PREFIX_BITS: u32 = 3;

    impl Packed for Row {
        fn pack(&self, to: &mut Packer) {
            self.0.iter().for_each(|&n| to.num(n));
        }
        #[inline]
        fn unpack(from: &mut Unpacker) -> Option<Row> {
            Some(Row([from.num()?, from.num()?, from.num()?]))
        }
    }

    /// Checked on load, so a broken file fails then, not when a text is read.
    #[derive(Serialize, Deserialize)]
    struct Stored<'a> {
        parameters: Vec<Parameters>,
        #[serde(borrow)]
        rows: &'a [u8],
        #[serde(borrow)]
        texts: &'a [u8],
        digest: u64,
    }

    pub fn serialize<S: Serializer>(macros: &[(u32, Rc<MacroDef>)], s: S) -> Result<S::Ok, S::Error> {
        let (mut parameters, mut known) = (Vec::new(), crate::fixed::HashMap::default());
        let (mut texts, mut rows, mut last) = (Vec::new(), Vec::new(), 0);
        for (name, mac) in macros {
            let own: Parameters = (mac.parameter_text.clone(), mac.arg_spec.clone());
            let key = postcard::to_allocvec(&own).map_err(serde::ser::Error::custom)?;
            let at = *known.entry(key).or_insert_with(|| {
                parameters.push(own);
                parameters.len() as u64 - 1
            });
            let prefixes =
                (u64::from(mac.long) * LONG) | (u64::from(mac.outer) * OUTER) | (u64::from(mac.protected) * PROTECTED);
            let text = codec::pack(&mac.replacement_text[..]);
            texts.extend(mac.replacement_text.digest().unwrap_or(0).to_le_bytes());
            rows.push(Row([
                u64::from(name - std::mem::replace(&mut last, *name)),
                at << PREFIX_BITS | prefixes,
                text.len() as u64,
            ]));
            texts.extend(text);
        }
        let digest = bytes_hash(&texts);
        Stored { parameters, rows: &codec::pack(&rows), texts: &texts, digest }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(u32, Rc<MacroDef>)>, D::Error> {
        let broken = || serde::de::Error::custom("the macros' texts are broken");
        let stored = Stored::deserialize(d)?;
        let rows = codec::unpack::<Row>(stored.rows).ok_or_else(broken)?;
        if bytes_hash(stored.texts) != stored.digest {
            return Err(broken());
        }
        let texts = Rc::new(StoredTexts { bytes: stored.texts.to_vec(), named: Default::default() });
        let (mut name, mut at) = (0, 0);
        let mut macros = Vec::with_capacity(rows.len());
        for Row([step, kind, len]) in rows {
            name += step as u32;
            let (parameter_text, arg_spec) =
                stored.parameters.get((kind >> PREFIX_BITS) as usize).ok_or_else(broken)?;
            let mac = MacroDef {
                parameter_text: parameter_text.clone(),
                arg_spec: arg_spec.clone(),
                replacement_text: Body::stored(&texts, at, Sym(name)),
                long: kind & LONG != 0,
                outer: kind & OUTER != 0,
                protected: kind & PROTECTED != 0,
            };
            macros.push((name, Rc::new(mac)));
            // the digest, then the text
            at += size_of::<u64>() as u32 + len as u32;
        }
        Ok(macros)
    }
}

/// A name bound to more than a number or a macro: its meaning and value, the meanings it may have, and whether it is
/// certain ([`Binding`]).
type Bound = (u32, Meaning, Value, Option<Vec<Meaning>>, bool);

/// A cached LaTeX2e kernel: the meanings and catcodes `latex.ltx` leaves behind, so later runs skip interpreting it.
#[derive(Serialize, Deserialize)]
pub struct Format {
    /// The kernel file, as [`Roots::encode`] writes it.
    source: String,
    #[serde(with = "crate::engine::tex::indexed")]
    names: NameTable,
    /// Names that only hold numbers, most of them: expl3 keeps its integer arrays in fonts' parameters.
    #[serde(with = "codec::packed")]
    numbers: Vec<Numbers>,
    /// Names that are a macro and nothing else.
    #[serde(with = "macros")]
    macros: Vec<(u32, Rc<MacroDef>)>,
    /// The names of typed unknown text, which every run needs ([`Machine::typed_syms`]).
    typed: Vec<u32>,
    /// How the digests kept with the macros' texts name the files ([`Format::with_digests`]).
    paths: Option<u64>,
    /// What the macros call, for the run's call graph.
    #[serde(with = "crate::fixed::shared")]
    calls: Rc<Calls>,
    /// Everything else.
    bindings: Vec<Bound>,
    catcodes: Vec<(char, u8)>,
    /// Files the kernel was read from, in read order. Spans in the macro bodies carry their numbers,
    /// so an installing run must hand out the same numbers, or definitions point at the wrong file.
    files: Vec<(String, LoadKind)>,
    /// [`content_hash`] of each of `files`; all must still match.
    hashes: Vec<Option<u64>>,
    /// Total lines of `files`, for the progress a served kernel counts.
    lines: u64,
    /// Where the kernel defined each name, so `explain` can cite `latex.ltx:1234` for it.
    sites: Vec<(u32, u16, u32, u32)>,
    /// [`Env::aliases`]: which primitive each copy the kernel made is.
    aliases: Vec<(u32, u32)>,
    /// Patterns of names the kernel may have defined from unknown text.
    wild: crate::analysis::machine::Wild,
    /// Diagnosed while the kernel was interpreted. Installing runs raise them again, so the answer does not depend on the cache.
    diagnostics: Vec<CachedDiagnostic>,
    /// Gaps the kernel build recorded, so a document reaching one deduplicates against it.
    gaps: Vec<(String, u32)>,
    /// Commands the kernel defined names with; the name follows each ([`crate::caches::exports::written`]).
    definers: Vec<String>,
    /// LuaTeX's `lua.bytecode` registers at `\dump` ([`crate::plugins::lua::fresh`]).
    lua: Vec<(i64, Vec<u8>)>,
    /// File names the kernel build looked up, and what each found. A run installs the cache only where each still finds the same.
    lookups: Vec<(String, LoadKind, Option<String>)>,
    /// Settings the build asked for.
    asked: Vec<String>,
}

/// Diagnostic codes, fact tags and metadata are `&'static str`; cached ones are interned once per process.
pub(crate) fn leak(text: &str) -> &'static str {
    static SEEN: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut seen = crate::util::lock(&SEEN);
    if let Some(found) = seen.iter().find(|s| **s == text) {
        return found;
    }
    let leaked: &'static str = Box::leak(text.to_string().into_boxed_str());
    seen.push(leaked);
    leaked
}

/// Digest of a file's bytes, the validity test of every cache: a copied tree with the same content stays valid.
/// Memoized per [`Stamp`], in-process and in the cache directory ([`load_hashes`]), so an unchanged file is read once.
pub(crate) fn content_hash(path: &Path) -> Option<u64> {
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
struct Hashes {
    known: crate::fixed::HashMap<PathBuf, (Stamp, u64)>,
    loaded: crate::fixed::HashSet<PathBuf>,
    dirty: bool,
}

static HASHES: std::sync::LazyLock<std::sync::Mutex<Hashes>> = std::sync::LazyLock::new(Default::default);

pub(crate) const HASHES_FILE: &str = "content-hashes-v2.postcard";

type StoredHashes = Vec<(String, Stamp, u64)>;

/// Take in the hashes an earlier run left in `dir`, once per process.
pub(crate) fn load_hashes(dir: &Path) {
    let mut memo = crate::util::lock(&HASHES);
    if !memo.loaded.insert(dir.to_path_buf()) {
        return;
    }
    let Some(stored) = super::kept::<StoredHashes>(&dir.join(HASHES_FILE)) else { return };
    // In use by every run, so never the least recently used.
    touch(&dir.join(HASHES_FILE));
    for (path, stamp, hash) in stored {
        memo.known.entry(PathBuf::from(path)).or_insert((stamp, hash));
    }
}

/// Leave this process's hashes in `dir` for the next run, if it made any.
pub(crate) fn save_hashes(dir: &Path) {
    let stored: StoredHashes = {
        let mut memo = crate::util::lock(&HASHES);
        if !std::mem::take(&mut memo.dirty) {
            return;
        }
        // Hashes of files whose folder is gone are never asked again, but would pile up in every saved cache folder.
        let mut live: crate::fixed::HashMap<&Path, bool> = Default::default();
        let mut all: StoredHashes = memo
            .known
            .iter()
            .filter(|(p, _)| p.parent().is_none_or(|d| *live.entry(d).or_insert_with(|| d.is_dir())))
            .map(|(p, (stamp, hash))| (p.display().to_string(), *stamp, *hash))
            .collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    };
    super::keep(&dir.join(HASHES_FILE), &stored);
}

/// The folders this process stored package caches in since [`tidy`] last saw them.
static STORED: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// A package cache was stored in `dir`.
pub(crate) fn stored(dir: &Path) {
    crate::util::lock(&STORED).insert(dir.into());
}

/// A run ended: in `dir`, where it stored package caches, save the hashes and prune to `bound`, once for all.
pub(crate) fn tidy(dir: &Path, keep: Keep) {
    if crate::util::lock(&STORED).remove(dir) {
        save_hashes(dir);
        prune_caches(dir, keep);
    }
}

/// Trees a cached path is written against: each TeX root under a tag (`TEXMF-DIST`, ...) and the project as `PROJECT`.
/// A path is stored as `$TAG/relative`, so a cache moves with a copied tree.
/// A bundle ([`crate::project::config::Texmf::bundle`]) takes `TEXMF-DIST` when no root has it, else `SATEX-BUNDLE`.
pub(crate) struct Roots(Vec<(String, PathBuf)>, Vec<PathBuf>);

impl Roots {
    pub(crate) fn new(texmf: &[PathBuf], bundle: Option<&Path>, project: Option<&Path>) -> Roots {
        let mut roots: Vec<(String, PathBuf)> = Vec::new();
        let search: Vec<PathBuf> = texmf.iter().cloned().chain(bundle.map(Path::to_path_buf)).collect();
        for root in texmf.iter().filter(|r| Some(r.as_path()) != bundle) {
            // Tags come from the path, never the list position: an extra search path shifted positions and changed the kernel cache.
            let own = || format!("{:08x}", bytes_hash(root.as_os_str().as_encoded_bytes()) as u32);
            let leaf = root.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_uppercase();
            let mut tag = match leaf.as_str() {
                "TEXMF-DIST" | "TEXMF-LOCAL" | "TEXMF-VAR" | "TEXMF-CONFIG" | "TEXMF-SYSVAR" | "TEXMF-SYSCONFIG" => {
                    leaf
                }
                "TEXMF" => "TEXMF-HOME".into(),
                _ => format!("TEXMF-{}", own()),
            };
            if roots.iter().any(|(t, _)| *t == tag) {
                tag = format!("{tag}-{}", own());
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

    /// A path as digests take it: relative to its TeX root, independent of which roots exist. Project paths keep their tag.
    pub(crate) fn canonical(&self, path: &str) -> String {
        let stored = self.encode(path);
        match stored.strip_prefix('$').and_then(|s| s.split_once('/')) {
            Some((tag, rest)) if tag != "PROJECT" => rest.to_string(),
            _ => stored,
        }
    }

    /// The local path of a stored one. A tag's own root answers first. Where it has no such file, or no root here has
    /// the tag, it resolves as a lookup would, to the first TeX root holding the file: which root claims a plain tag
    /// depends on what other trees a machine has (a user's `texmf-var` beside the system's). None leaves it as the tag
    /// names it, or as written. What a cache read there is compared by content, whichever root served it.
    pub(crate) fn decode(&self, stored: &str) -> String {
        let Some((tag, rest)) = stored.strip_prefix('$').and_then(|s| s.split_once('/')) else {
            return stored.to_string();
        };
        let tagged = self.0.iter().find(|(t, _)| t == tag).map(|(_, root)| root.join(rest));
        if let Some(at) = tagged.as_ref().filter(|at| tag == "PROJECT" || at.exists()) {
            return at.display().to_string();
        }
        let found =
            (tag != "PROJECT").then(|| self.1.iter().map(|root| root.join(rest)).find(|p| p.exists())).flatten();
        found.or(tagged).map_or_else(|| stored.to_string(), |p| p.display().to_string())
    }
}

/// Held while this process builds the kernel for `target`. One lock per kernel, so different kernels build side by side.
pub(crate) fn building(target: &Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    type Locks = std::collections::BTreeMap<PathBuf, std::sync::Arc<std::sync::Mutex<()>>>;
    static BUILDING: std::sync::Mutex<Locks> = std::sync::Mutex::new(Locks::new());
    crate::util::lock(&BUILDING).entry(target.to_path_buf()).or_default().clone()
}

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

/// The file in the cache directory that keeps what the stages of a run on `file` took.
pub fn times_file(cfg: &crate::project::config::Config, file: &Path) -> Option<PathBuf> {
    let at = std::path::absolute(file).unwrap_or_else(|_| file.into());
    Some(enabled_cache_dir(cfg)?.join(format!("times-{:016x}.txt", digest(at.to_string_lossy().as_bytes()))))
}

pub(crate) fn digest(bytes: &[u8]) -> u64 {
    let mut hash = Digest::new();
    hash.write(bytes);
    hash.0
}

/// Cache file per installation, engine, interpreter and preload. The kernel is keyed as its root writes it ([`Roots::encode`]),
/// so a copied tree finds the same cache. Outside all roots the path is canonicalized.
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

/// Why a wanted kernel cache is missing: another satex build wrote the others of its family (kernel file and engine),
/// or this build wrote one under another key. A rebuild takes minutes, so say which. Another family's is no candidate.
fn miss_reason(dir: &Path, wanted: &Path) -> String {
    let none = || "none built yet for this satex build and engine".to_string();
    let Some((family, _, hash)) = wanted.file_name().and_then(|n| n.to_str()).and_then(split_cache_name) else {
        return none();
    };
    let (mut others, mut mine) = (0usize, 0usize);
    for (found, ..) in cache_entries(dir).filter(|(f, ..)| f.starts_with("format-")) {
        match split_cache_name(&found) {
            Some((f, key, h)) if f == family && key == cache_key() => mine += usize::from(h != hash),
            Some((f, ..)) if f == family => others += 1,
            _ => {}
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

/// Splits `⟨family⟩-⟨key⟩-⟨hash⟩.postcard` into (family, key, hash). The key is a whole segment: `d01` is not the key of `d0123…`.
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
    ["format-", "package-", "answers-"].iter().any(|family| name.starts_with(family))
        && split_cache_name(name).is_some_and(|(_, key, _)| key == cache_key())
}

/// The part of a cache name every interpreter version shares.
fn family(source: &Path, engine: &str) -> String {
    format!("format-{engine}-{}", release_name(source))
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

/// Delete `path` and its lock, which would otherwise pile up one per key.
fn remove_with_lock(path: &Path) -> bool {
    // Take the lock first: unlinking a cache another process holds would let two writers both believe they hold it.
    let Some(lock) = StoreLock::try_take(path) else { return false };
    // Nor one a run still reads, which would rebuild it later.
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

/// What [`prune_caches`] removed.
#[derive(Default, Debug, Clone, Copy)]
pub struct Pruned {
    pub files: usize,
    pub bytes: u64,
}

/// Delete caches no build can use: those of other builds beyond the `keep.versions` used last, packages of
/// builds without a kernel, locks nothing holds, then least recently used caches beyond `keep.bytes`.
/// This build's kernel is never dropped for size.
pub fn prune_caches(dir: &Path, keep: Keep) -> Pruned {
    let bound = keep.bytes;
    let mut pruned = Pruned::default();
    let mut kernels = Vec::new();
    let mut packages = Vec::new();
    let mut locks = Vec::new();
    let mut others = Vec::new();
    for (name, path, meta) in cache_entries(dir) {
        let stamp = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        if name.ends_with(".lock") {
            locks.push((stamp, path));
            continue;
        }
        // A run killed between write and rename leaves its temporary behind.
        if name.ends_with(".tmp") && stamp.elapsed().is_ok_and(|age| age.as_secs() > 3600) {
            let _ = std::fs::remove_file(path);
            continue;
        }
        let Some((family, interpreter, _)) = split_cache_name(&name) else {
            if name.ends_with(".postcard") {
                others.push((stamp, meta.len(), path));
            }
            continue;
        };
        let item = (stamp, meta.len(), path, interpreter.to_string());
        if family.starts_with("format-") {
            kernels.push(item);
        } else if family.starts_with("package-") {
            packages.push(item);
        } else {
            others.push((stamp, item.1, item.2));
        }
    }
    let mut remove = |path: &Path, bytes: u64| {
        let removed = remove_with_lock(path);
        if removed {
            pruned.files += 1;
            pruned.bytes += bytes;
        }
        removed
    };
    let mut live: crate::fixed::HashSet<String> = [cache_key().to_string()].into_iter().collect();
    kernels.sort_by_key(|(stamp, ..)| std::cmp::Reverse(*stamp));
    // (stamp, bytes, path, may be dropped for size)
    let mut kept: Vec<(std::time::SystemTime, u64, PathBuf, bool)> = Vec::new();
    for (stamp, bytes, path, interpreter) in kernels {
        if interpreter == cache_key() {
            kept.push((stamp, bytes, path, false));
        } else if live.contains(&interpreter) || live.len() <= keep.versions {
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
        // Caches that stay regardless of age count first.
        let fixed: u64 = kept.iter().filter(|k| !k.3).map(|k| k.1).sum();
        let (mut total, mut stayed) = (fixed, Vec::new());
        for (_, bytes, path, _) in kept.into_iter().filter(|k| k.3) {
            total += bytes;
            if total <= bound || !remove(&path, bytes) {
                stayed.push((bytes, path));
            }
        }
        // A cache another process holds cannot go now, and the older ones went for it: the directory is over its bound
        // unless newer ones go too, least recently used first. The ones this process uses are held and refuse.
        let mut left = fixed + stayed.iter().map(|(bytes, _)| bytes).sum::<u64>();
        for (bytes, path) in stayed.iter().rev() {
            if left <= bound {
                break;
            }
            if remove(path, *bytes) {
                left -= bytes;
            }
        }
    }
    // A writer makes the lock before its cache, so only locks older than a minute with no cache and no holder go.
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

/// Held while this process writes `target`; another writer finds it taken and skips. Released on drop or process death.
pub(crate) struct StoreLock(#[allow(dead_code)] std::fs::File);

impl StoreLock {
    pub(crate) fn try_take(target: &Path) -> Option<StoreLock> {
        Self::take(target, std::time::Duration::ZERO)
    }

    /// Takes the lock, waiting up to `wait`. A package store must add its variant, so it cannot skip a busy file.
    pub(crate) fn take(target: &Path, wait: std::time::Duration) -> Option<StoreLock> {
        let file = crate::util::open_rw(&lock_for(target), true).ok()?;
        match wait_lock(&file, wait, std::time::Duration::from_millis(20)) {
            Ok(()) => {}
            // The browser's file system has no locks and no other writer.
            Err(std::fs::TryLockError::Error(e))
                if cfg!(target_os = "emscripten") && e.kind() == std::io::ErrorKind::Unsupported => {}
            Err(_) => return None,
        }
        Some(StoreLock(file))
    }
}

/// A held [`build_lock`]: released on drop or process death.
pub(crate) struct BuildLock(#[allow(dead_code)] std::fs::File, PathBuf);

impl Drop for BuildLock {
    fn drop(&mut self) {
        crate::util::lock(&crate::util::building::HELD).remove(&self.1);
    }
}

/// Held while this process builds `target`; others missing it wait, then read what this one stored.
/// `None` where the file system has no locks, or this process already holds it: a second open would wait on itself forever.
///
/// The wait ends `wait` after the last sign of life of the build ([`crate::util::building::still_building`]), and the run builds itself. No step
/// budget sees a wait, so one for a hung build could last forever.
pub(crate) fn build_lock(target: &Path, wait: std::time::Duration) -> Option<BuildLock> {
    let path = target.with_extension("building.lock");
    if !crate::util::lock(&crate::util::building::HELD).insert(path.clone()) {
        return None;
    }
    let Ok(file) = crate::util::open_rw(&path, true) else {
        crate::util::lock(&crate::util::building::HELD).remove(&path);
        return None;
    };
    let lock = BuildLock(file, path);
    let began = std::time::Instant::now();
    loop {
        let quiet = lock.0.metadata().and_then(|m| m.modified()).map(|at| at.elapsed().unwrap_or_default());
        match lock.0.try_lock() {
            Err(std::fs::TryLockError::WouldBlock) if quiet.unwrap_or(wait).min(began.elapsed()) < wait => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            done => return done.ok().map(|()| lock),
        }
    }
}

/// Locks `file`, trying every `poll` while another holds it, for at most `wait`.
fn wait_lock(
    file: &std::fs::File,
    wait: std::time::Duration,
    poll: std::time::Duration,
) -> Result<(), std::fs::TryLockError> {
    let until = std::time::Instant::now() + wait;
    loop {
        match file.try_lock() {
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < until => std::thread::sleep(poll),
            done => return done,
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

/// Caches this process uses, last used last, each open under a shared lock, so [`prune_caches`] leaves them alone.
static IN_USE: std::sync::Mutex<std::collections::VecDeque<(PathBuf, std::fs::File)>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());

/// The caches [`IN_USE`] holds at most: a session of a day uses thousands, a process may open 256 files on macOS.
/// One it lets go may be pruned, and is built again.
const MARKED: usize = 100;

/// Mark a cache as just used (for the LRU order) and as in use ([`IN_USE`]). A cache stored anew is another file under the same name, so the mark moves to it.
pub(crate) fn touch(path: &Path) {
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

/// Whether some process runs on the cache at `path` ([`touch`]): its file is locked.
fn in_use(path: &Path) -> bool {
    let Ok(cache) = std::fs::File::options().append(true).open(path) else { return false };
    in_use_mark(path, false, cache)
        .is_some_and(|mark| matches!(mark.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

/// The file whose lock marks `cache` in use: the cache itself, or on Windows a file beside it, since a locked file cannot be written.
/// `None` if it cannot be opened, or `create` is false and it does not exist.
fn in_use_mark(path: &Path, create: bool, cache: std::fs::File) -> Option<std::fs::File> {
    if !cfg!(windows) {
        return Some(cache);
    }
    crate::util::open_rw(&path.with_extension("used.lock"), create).ok()
}

/// The release a kernel belongs to: the year of its `\fmtversion`, so a tree at any path (a bundle) is named as its distribution names it.
/// Else [`tree_name`].
pub fn release_name(source: &Path) -> String {
    static MEMO: std::sync::LazyLock<std::sync::Mutex<crate::fixed::HashMap<PathBuf, String>>> =
        std::sync::LazyLock::new(Default::default);
    if let Some(known) = crate::util::lock(&MEMO).get(source) {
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
    crate::util::lock(&MEMO).insert(source.to_path_buf(), name.clone());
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

/// How many `entries` there are, and their total size.
pub(crate) fn tally(entries: impl Iterator<Item = (String, PathBuf, std::fs::Metadata)>) -> (usize, u64) {
    entries.fold((0, 0), |(n, bytes), (.., meta)| (n + 1, bytes + meta.len()))
}

/// The entries of `dir` as (UTF-8 name, path, metadata); none if it cannot be read.
pub(crate) fn cache_entries(dir: &Path) -> impl Iterator<Item = (String, PathBuf, std::fs::Metadata)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path(), e.metadata().ok()?)))
}

/// This build's kernel caches in `directory` as (engine and release, bytes), from file names alone.
pub fn kernel_caches(directory: &Path) -> Vec<(String, u64)> {
    let mut found: Vec<(String, String, u64)> = cache_entries(directory)
        .filter_map(|(name, _, meta)| {
            let (family, key, hash) = split_cache_name(&name)?;
            let family = family.strip_prefix("format-").filter(|_| key == cache_key())?;
            Some((family.to_string(), hash.to_string(), meta.len()))
        })
        .collect();
    found.sort();
    // kernels of one engine and year (other trees, other settings) are told apart by their file's hash
    let shared = |family: &str| found.iter().filter(|(f, ..)| f == family).count() > 1;
    let named = |(family, hash, bytes): &(String, String, u64)| match shared(family) {
        true => (format!("{family} [{}]", hash.get(..8).unwrap_or(hash)), *bytes),
        false => (family.clone(), *bytes),
    };
    found.iter().map(named).collect()
}

/// How many package caches the directory holds, and their total size.
pub fn package_caches(directory: &Path) -> (usize, u64) {
    tally(cache_entries(directory).filter(|(n, ..)| n.starts_with("package-") && n.ends_with(".postcard")))
}

/// Whether `bytes`, read from `file`, decode as a kernel cache, the texts' digest included.
pub fn decodes(file: &Path, bytes: &[u8]) -> bool {
    super::unsealed(file, bytes).is_ok_and(|b| postcard::from_bytes::<Format>(b).is_ok())
}

/// Clear satex caches to re-index on next run.
pub fn clear(directory: &Path) -> std::io::Result<usize> {
    let mut removed = 0;
    for (.., path, _) in cache_entries(directory).filter(|(n, ..)| n.ends_with(".postcard")) {
        std::fs::remove_file(&path)?;
        removed += 1;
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
        let lines = files.iter().filter_map(|(path, _)| crate::util::read(path).ok());
        let lines = lines.map(|text| text.iter().filter(|&&c| c == b'\n').count() as u64).sum();
        let files = files.into_iter().map(|(path, kind)| (roots.encode(&path), kind)).collect();
        let (mut numbers, mut macros, mut bindings): (Vec<Numbers>, Vec<_>, Vec<_>) = Default::default();
        for i in 0..interner.len() as u32 {
            let Some(binding) = env.get(Sym(i)) else { continue };
            let may = binding.may.as_ref().map(|may| may.to_vec());
            let plain = may.is_none() && binding.certain;
            let number = match binding.value {
                Value::Int(n) => Some((false, n)),
                Value::Dimen(n) => Some((true, n)),
                _ => None,
            };
            match (&binding.meaning, number) {
                (Meaning::Undefined, _) if plain => {}
                (Meaning::Unknown, Some((dimen, n))) if plain => match numbers.last_mut() {
                    Some(l) if l.dimen == dimen && l.first as usize + l.values.len() == i as usize => l.values.push(n),
                    _ => numbers.push(Numbers { first: i, dimen, values: vec![n] }),
                },
                (Meaning::Macro(mac), _) if plain && matches!(binding.value, Value::Unknown) => {
                    macros.push((i, mac.clone()));
                }
                _ => bindings.push((i, binding.meaning.clone(), binding.value.clone(), may, binding.certain)),
            }
        }
        Some(Format {
            source: roots.encode(&source.display().to_string()),
            names: interner.names().iter().collect(),
            numbers,
            macros,
            typed: Vec::new(),
            paths: None,
            calls: Calls::of(env.macros()).into(),
            bindings,
            catcodes: Vec::new(),
            files,
            hashes,
            lines,
            sites,
            // Sorted: map order varies per process, and equal builds must write equal bytes.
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

    /// Keep the kernel build's diagnostics and gaps, so an installing run reports them again.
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
        // Sorted: the file must not depend on hash order.
        self.gaps = gaps.iter().map(|(code, sym)| ((*code).to_string(), sym.0)).collect();
        self.gaps.sort();
        self
    }

    /// The kernel cache for `source`, with paths resolved against `roots`, if every file it read still has its content.
    pub(crate) fn load(dir: &Path, source: &Path, engine: &str, preload: u64, roots: &Roots) -> Result<Format, String> {
        load_hashes(dir);
        let path = cache_file(dir, source, engine, preload, roots);
        let bytes = std::fs::read(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => miss_reason(dir, &path),
            _ => format!("{}: {e}", path.display()),
        })?;
        let mut format: Format = postcard::from_bytes(super::unsealed(&path, &bytes)?)
            .map_err(|e| format!("cannot decode the cache: {e}"))?;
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
        keep: Keep,
        roots: &Roots,
    ) -> std::io::Result<()> {
        // A file changed since capture (`language.dat` regenerated meanwhile) makes the cache stale: stored after a newer run's, it would force a rebuild.
        let changed = |((file, _), hash): (&(String, LoadKind), &Option<u64>)| {
            content_hash(Path::new(&roots.decode(file))) != *hash
        };
        if self.files.iter().zip(&self.hashes).any(changed) {
            return Ok(());
        }
        crate::util::private_dir(dir)?;
        save_hashes(dir);
        let target = cache_file(dir, source, engine, preload, roots);
        let Some(_lock) = StoreLock::try_take(&target) else { return Ok(()) };
        super::store(&target, |out| Ok(postcard::to_io(self, out).map(drop)?)).map_err(std::io::Error::other)?;
        prune_caches(dir, keep);
        Ok(())
    }

    /// Reinstate the cached meanings. The cache has its own interner.
    pub fn install(self, interner: &mut Interner, env: &mut Env) -> Vec<(char, u8)> {
        *interner = Interner::from_table(self.names);
        interner.typed = Some(self.typed.iter().map(|&i| Sym(i)).collect());
        let numbers =
            self.numbers.iter().map(|run| (run.first, run.values.len(), run.values.iter().map(|&n| run.value(n))));
        let macros = self.macros.into_iter().map(|(i, mac)| (i, Binding::builtin(Meaning::Macro(mac))));
        let bindings = self.bindings.into_iter().map(|(i, meaning, value, may, certain)| {
            (i, Binding { value, certain, may: may.map(Into::into), ..Binding::builtin(meaning) })
        });
        *env = Env::holding(interner.len(), numbers, macros.chain(bindings));
        env.aliases = self.aliases.iter().map(|&(a, b)| (Sym(a), Sym(b))).collect();
        self.catcodes
    }

    /// The format keeping only the names it uses, plus the first `kept` names the run had before the kernel.
    /// A build names every text it looked up (expl3's Unicode tables are a third of them), which each run would carry.
    /// Others move up in order. `None` if the contents cannot be renumbered.
    pub(crate) fn compacted(&self, kept: usize) -> Option<Format> {
        use crate::engine::tex::codec::{Mode, with};
        let files: crate::fixed::HashMap<_, _> = (0..=self.files.len()).map(|f| (f as _, f as u32)).collect();
        let macros: Vec<(u32, &MacroDef)> = self.macros.iter().map(|(i, mac)| (*i, &**mac)).collect();
        let write = |syms| {
            let mode = Mode::Encode { syms, sym_order: Vec::new(), files: files.clone(), file_order: Vec::new() };
            with(mode, || postcard::to_allocvec(&(&macros, &self.bindings)))
        };
        let (_, Mode::Encode { sym_order, .. }) = write(Default::default()) else { return None };
        let mut used = vec![false; self.names.len()];
        used.iter_mut().take(kept).for_each(|u| *u = true);
        let sites = self.sites.iter().map(|s| s.0);
        let own = macros
            .iter()
            .map(|m| m.0)
            .chain(self.bindings.iter().map(|b| b.0))
            .chain(sites)
            .chain(self.gaps.iter().map(|g| g.1));
        let aliases = self.aliases.iter().flat_map(|&(a, b)| [a, b]);
        let numbers = self.numbers.iter().flat_map(|run| run.first..run.first + run.values.len() as u32);
        own.chain(aliases)
            .chain(sym_order)
            .chain(numbers)
            .chain(self.typed.iter().copied())
            .for_each(|i| used[i as usize] = true);
        let mut next = 0;
        let map: Vec<u32> = used.iter().map(|&u| (next, next += u32::from(u)).0).collect();
        let to = |i: u32| map[i as usize];
        let all = used.iter().enumerate().filter(|u| *u.1).map(|(i, _)| (i as u32, map[i])).collect();
        let (macros, mut bindings): (Vec<(u32, MacroDef)>, Vec<Bound>) =
            postcard::from_bytes(&write(all).0.ok()?).ok()?;
        bindings.iter_mut().for_each(|b| b.0 = to(b.0));
        Some(Format {
            names: self.names.iter().zip(&used).filter(|n| *n.1).map(|n| n.0).collect(),
            // All of them are used, so those of a run stay one after the other.
            numbers: self.numbers.iter().map(|run| Numbers { first: to(run.first), ..run.clone() }).collect(),
            macros: (macros.into_iter().zip(&self.macros))
                .map(|((i, mac), (_, was))| {
                    mac.replacement_text.set_digest(was.replacement_text.digest().unwrap_or(0));
                    (to(i), Rc::new(mac))
                })
                .collect(),
            paths: self.paths,
            typed: self.typed.iter().map(|&i| to(i)).collect(),
            calls: self.calls.renamed(to).into(),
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
        self.macros.len() + self.bindings.len() + self.numbers.iter().map(|run| run.values.len()).sum::<usize>()
    }

    pub(crate) fn with_typed(mut self, typed: &[Sym]) -> Format {
        self.typed = typed.iter().map(|s| s.0).collect();
        self
    }

    /// Keeps each text's digest: packages compare kernel macros with the ones they were read under.
    /// `files` name the run's files (the document first); `paths` is [`Format::names_files`]'s.
    pub(crate) fn with_digests(
        mut self,
        paths: Option<u64>,
        names: &crate::engine::tex::Names,
        files: &[Rc<str>],
    ) -> Format {
        self.paths = paths;
        for (_, mac) in self.macros.iter().filter(|_| paths.is_some()) {
            let mut moved = Vec::new();
            let digest = codec::text_digest(&mac.replacement_text, names, files, &[true], &mut moved);
            mac.replacement_text.set_digest(if moved.is_empty() { digest } else { 0 });
        }
        self
    }

    /// Names the kernel's files as the digests did, or the kept digests are not its.
    pub(crate) fn names_files(&self, paths: Option<u64>) {
        if let Some((_, mac)) = self.macros.first().filter(|_| paths.is_some() && paths == self.paths) {
            mac.replacement_text.trust_digests();
        }
    }

    /// What its macros call.
    pub(crate) fn calls(&self) -> Rc<Calls> {
        self.calls.clone()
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
        // Sorted: the file must not depend on hash order.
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
    /// A file without a hash was written by the kernel itself (`texsys.aux`).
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
    /// Raise again the diagnostics the kernel build raised.
    pub(crate) fn restore_format_diagnostics(&mut self, format: &Format) {
        for (severity, code, message, span, count) in &format.diagnostics {
            let code = leak(code);
            let severity = SEVERITIES[usize::from(*severity).min(SEVERITIES.len() - 1)];
            let before = self.out.facts.diagnostics.len();
            self.diagnose(severity, code, *span, message.clone());
            // The row it landed on, new or merged. It now counts once, where the build counted `count` times.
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
    use super::*;
    use crate::engine::tex::{Catcode, Tok, Token};
    use crate::engine::value::Value;

    fn default_versions() -> usize {
        crate::project::config::Cache::default().keep_versions
    }

    /// An empty directory of this process for one test.
    fn scratch(tag: &str) -> PathBuf {
        let name = format!("target/scratch/{tag}-{}", std::process::id());
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn keep(bytes: u64) -> Keep {
        Keep { bytes, versions: default_versions() }
    }

    /// A store waits for another writer of the same file, then adds its variant: skipped, a site build shipped no pgfcore for slides.tex and the browser built it.
    #[test]
    fn a_store_lock_held_elsewhere_is_waited_for() {
        let dir = scratch("store-lock");
        let target = dir.join("package-x.postcard");
        let held = StoreLock::try_take(&target).expect("free");
        assert!(StoreLock::try_take(&target).is_none(), "held");
        std::thread::scope(|s| {
            let waiter = s.spawn(|| StoreLock::take(&target, std::time::Duration::from_secs(30)).is_some());
            std::thread::sleep(std::time::Duration::from_millis(60));
            drop(held);
            assert!(waiter.join().unwrap(), "taken once its holder is done");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A build lock another holder keeps is waited on only up to the bound, then the run builds alone.
    /// Bug pinned: an unbounded wait hung every later run behind a stopped builder.
    #[test]
    fn a_build_lock_held_elsewhere_is_waited_on_for_the_bound_only() {
        let dir = scratch("build-lock-held");
        let target = dir.join("k.cache");
        // another open file description stands for another process
        let other = crate::util::open_rw(&target.with_extension("building.lock"), true).unwrap();
        other.lock().unwrap();
        let wait = std::time::Duration::from_millis(300);
        let start = std::time::Instant::now();
        assert!(build_lock(&target, wait).is_none(), "the lock stays with its holder");
        assert!(start.elapsed() >= wait && start.elapsed() < wait * 10, "{:?}", start.elapsed());
        drop(other);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A build lock this process holds is never waited on: the second take returns at once.
    /// Bug pinned: chemfig's manual probe hung when a second build run took the lock its first still held.
    /// Intuition: a kernel takes longer than `limits.lock_seconds`, so a run waits as long as the build it
    /// waits for shows that it goes on, and is served its result. Bug: the wait ended after that time whatever
    /// the build did, so each of several LuaTeX runs started at once built the kernel (over a minute) again.
    #[test]
    fn a_build_that_goes_on_is_waited_for_past_the_bound() {
        let dir = scratch("build-lock-alive");
        let target = dir.join("k.cache");
        let wait = std::time::Duration::from_secs(1);
        let held = crate::util::open_rw(&target.with_extension("building.lock"), true).unwrap();
        held.lock().unwrap();
        let build = std::thread::spawn(move || {
            let began = std::time::Instant::now();
            while began.elapsed() < 3 * wait {
                held.set_modified(std::time::SystemTime::now()).unwrap();
                std::thread::sleep(wait / 20);
            }
        });
        assert!(build_lock(&target, wait).is_some(), "the build ended, and its lock with it");
        build.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_build_lock_this_process_holds_is_not_waited_on() {
        let dir = scratch("build-lock");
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
            replacement_text: body.into(),
            long: true,
            outer: false,
            protected: true,
        };
        let mut env = Env::with_capacity(interner.len());
        env.set(name, Binding::builtin(Meaning::Macro(Rc::new(mac))), true);
        env.set_value(name, Value::Dimen(65536), true);
        Format {
            numbers: Vec::new(),
            macros: Vec::new(),
            typed: vec![0],
            paths: None,
            calls: Default::default(),
            source: "latex.ltx".into(),
            names: interner.names().iter().collect(),
            bindings: (0..interner.len() as u32)
                .filter_map(|i| {
                    let binding = env.get(Sym(i))?;
                    Some((i, binding.meaning.clone(), binding.value.clone(), None, true))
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
                wild.add("MT@inh@".into(), String::new(), false, Some(crate::engine::tex::Meaning::Unknown), 1);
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

    /// Intuition: a run needs only the names its meanings mention, and the names it had first keep their numbers.
    /// Pins that kernel caches do not carry the third of names nothing used, in every run and cache.
    #[test]
    fn a_stored_kernel_keeps_only_the_names_it_uses() {
        let mut format = sample();
        let (first, body) = (format.names.clone(), format.bindings[0].clone());
        format.names = ["had", "looked up", "mymacro", "looked up too", "other"].into_iter().collect();
        let Meaning::Macro(mac) = &body.1 else { panic!("a macro") };
        let call = |sym| Token::new(Tok::Cs(Sym(sym)), Span::new(1, 2, 3));
        let text =
            |sym| Meaning::Macro(Rc::new(MacroDef { replacement_text: vec![call(sym)].into(), ..(**mac).clone() }));
        format.bindings = vec![(2, text(4), body.2.clone(), Some(vec![text(4), text(0)]), false)];
        (format.sites, format.aliases, format.gaps) = (vec![(2, 1, 7, 1)], vec![(4, 2)], vec![("gap".into(), 2)]);
        format.typed = vec![4, 0];
        let small = format.compacted(1).expect("renumbered");
        assert_eq!(small.typed, [2, 0]);
        assert!(small.names.iter().eq(["had", "mymacro", "other"]));
        assert_eq!(
            (small.sites, small.aliases, small.gaps),
            (vec![(1, 1, 7, 1)], vec![(2, 1)], vec![("gap".into(), 1)])
        );
        let [(1, meaning, _, Some(may), false)] = &small.bindings[..] else { panic!("one binding of `mymacro`") };
        let called = |m: &Meaning| m.as_macro().map(|m| (m.replacement_text[0].tok, m.replacement_text[0].span));
        let expected = |sym| Some((Tok::Cs(Sym(sym)), Span::new(1, 2, 3)));
        assert_eq!(called(meaning), expected(2));
        assert_eq!([called(&may[0]), called(&may[1])], [expected(2), expected(0)]);
        assert!(sample().compacted(1).expect("nothing unused").names == first);
    }

    /// Intuition: a kernel is mostly numbers (expl3's integer arrays), so they are kept as runs.
    /// Pins that a read-back run binds what each name had: negative numbers, a name between runs and a change of kind included, also after renumbering.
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

    /// Intuition: a run calls a few hundred of the kernel's thousands of macros, so texts are decoded where first read.
    /// Pins that each macro keeps its parameters, prefixes, text and calls in any read order and after renumbering.
    /// An unread text cannot reveal corruption, so loading must fail as a whole and the kernel is rebuilt.
    #[test]
    fn texts_read_late_are_the_texts_captured() {
        let (mut interner, mut env) = (Interner::default(), Env::default());
        let mut wrote = Vec::new();
        for i in 0..40u32 {
            interner.intern(&format!("only looked up {i}"));
            let name = interner.intern(&format!("macro{i}"));
            let callee = interner.intern(&format!("macro{}", (i * 7) % 40));
            let text = (0..i % 5).map(|k| Token::new(Tok::Cs(callee), Span::new(1, i + 1, k + 1)));
            let text = text.chain([Token::new(Tok::Chr('\u{e9}', Catcode::Other), Span::new(1, i + 1, 9))]);
            let mac = MacroDef {
                parameter_text: ParameterText { arity: (i % 3) as u8, ..Default::default() },
                arg_spec: None,
                replacement_text: text.collect(),
                long: i % 2 == 0,
                outer: i % 11 == 0,
                protected: i % 3 == 0,
            };
            env.set(name, Binding::builtin(Meaning::Macro(Rc::new(mac))), true);
            wrote.push((name, i));
        }
        let source = std::env::current_exe().expect("a file");
        let roots = Roots::new(&[], None, None);
        let format = Format::capture(&source, &interner, &env, Vec::new(), Vec::new(), &Default::default(), &roots);
        let files: [Rc<str>; 2] = ["the document".into(), "the kernel".into()];
        let format = format.expect("captured").with_digests(Some(7), &interner.names(), &files);
        let format = format.compacted(0).expect("renumbered");
        let mut bytes = postcard::to_allocvec(&format).expect("encodes");
        let back: Format = postcard::from_bytes(&bytes).expect("decodes");
        assert_eq!(back.definitions(), wrote.len());
        let calls = back.calls();
        let digests = || -> Vec<(u32, Option<u64>)> {
            back.macros.iter().map(|(name, mac)| (*name, mac.replacement_text.digest())).collect()
        };
        back.names_files(Some(8));
        assert!(digests().iter().all(|d| d.1.is_none()), "a run that names the files otherwise digests them itself");
        back.names_files(Some(7));
        let kept = digests();
        let (mut names, mut installed) = (Interner::default(), Env::default());
        back.install(&mut names, &mut installed);
        // As text: the names are numbered anew.
        let said = |names: &Interner, m: &MacroDef| {
            let text: Vec<_> =
                m.replacement_text.iter().map(|t| (t.cs().map(|s| names.name(s).to_string()), t.span)).collect();
            format!("{:?} {:?} {:?} {text:?}", m.parameter_text, m.arg_spec, (m.long, m.outer, m.protected))
        };
        for &(name, i) in wrote.iter().rev() {
            let now = names.lookup(interner.name(name)).expect("kept");
            assert!(installed.meaning(now).as_macro().expect("a macro").replacement_text.unread(), "macro {i}");
            let (was, is) = (env.meaning(name).clone(), installed.meaning(now).clone());
            let (was, is) = (was.as_macro().expect("a macro"), is.as_macro().expect("a macro"));
            assert_eq!(said(&names, is), said(&interner, was), "macro {i}");
            let digest = codec::text_digest(&is.replacement_text, &names.names(), &files, &[true], &mut Vec::new());
            assert!(kept.contains(&(now.0, Some(digest))), "macro {i}");
            let mut called: Vec<Sym> = is.replacement_text.iter().filter_map(|t| t.cs()).collect();
            called.dedup();
            let kept = calls.called_by(now).expect("noted").iter().map(|&c| calls.names()[c as usize]);
            assert_eq!(kept.collect::<Vec<_>>(), called, "macro {i}");
        }
        // No count or length is wrong, only what a text says.
        let text = codec::pack(&format.macros[7].1.replacement_text[..]);
        let at = bytes.windows(text.len()).position(|w| w == text).expect("the text, packed");
        bytes[at + text.len() - 1] ^= 1;
        assert!(postcard::from_bytes::<Format>(&bytes).is_err(), "a broken text is told at once");
    }

    /// Intuition: patterns are one long text of plain characters, not tokens. Pins that the cache returns them intact,
    /// including characters past ASCII and gap digits, so words break where they did before.
    #[test]
    fn a_languages_patterns_survive_the_cache() {
        use crate::engine::hyph::{hyf, parse_exceptions, parse_patterns};
        let text: Rc<str> = " .ab1c a1b b2c3d 4cd \u{e9}1d 1d.".into();
        let (mut interner, mut env) = (Interner::default(), Env::default());
        interner.intern("only looked up");
        let name = interner.intern("patterns");
        env.set(name, Binding { value: Value::Chars(text.clone()), ..Binding::builtin(Meaning::Unknown) }, true);
        let source = std::env::current_exe().expect("a file");
        let roots = Roots::new(&[], None, None);
        let format = Format::capture(&source, &interner, &env, Vec::new(), Vec::new(), &Default::default(), &roots);
        let format = format.expect("captured").compacted(0).expect("renumbered");
        let back: Format = postcard::from_bytes(&postcard::to_allocvec(&format).expect("encodes")).expect("decodes");
        let (mut names, mut installed) = (Interner::default(), Env::default());
        back.install(&mut names, &mut installed);
        let Value::Chars(kept) = installed.value(names.lookup("patterns").expect("kept")) else { panic!("a text") };
        let breaks = |text: &str, word: &str| {
            let word: Vec<u32> = word.chars().map(|c| c as u32).collect();
            hyf(&(Rc::new(parse_patterns(text, 0)), parse_exceptions("")), &word)
        };
        for word in ["abcd", "ab\u{e9}d", "dcba"] {
            assert_eq!(breaks(&kept, word), breaks(&text, word), "{word}");
        }
        assert!(breaks(&kept, "ab\u{e9}d").contains(&1), "a pattern past ASCII still matches");
    }

    /// A maybe-undefined name stays so: without its meaning set it would come back defined.
    #[test]
    fn a_meaning_set_survives_the_cache() {
        use crate::engine::builtins::Primitive;
        let mut format = sample();
        let relax = Meaning::Primitive(Primitive::Relax);
        let set = vec![relax.clone(), Meaning::Undefined];
        format.names.push("maybe");
        let index = format.names.len() as u32 - 1;
        format.bindings.push((index, relax, Value::Unknown, Some(set.clone()), false));
        let bytes = postcard::to_allocvec(&format).expect("encodes");
        let back: Format = postcard::from_bytes(&bytes).expect("decodes");
        let (mut interner, mut env) = (Interner::default(), Env::default());
        back.install(&mut interner, &mut env);
        let binding = env.slot(Sym(index)).expect("bound");
        assert_eq!(binding.may.as_deref(), Some(&set[..]));
        assert!(!binding.certain);
    }

    /// Intuition: a join of many meanings, or of a number and no number, leaves a name uncertain without a set of what
    /// it may be. Bug pinned: the cache kept the set alone, so such a name came back certain, and one that may have no
    /// meaning came back undefined for sure.
    #[test]
    fn an_uncertain_name_stays_uncertain_in_the_cache() {
        let cases = [
            ("macro", sample().bindings[0].1.clone(), Value::Unknown),
            ("number", Meaning::Unknown, Value::Int(3)),
            ("undefined", Meaning::Undefined, Value::Unknown),
        ];
        let (mut interner, mut env) = (Interner::default(), Env::default());
        for (name, meaning, value) in cases.clone() {
            let binding = Binding { value, certain: false, ..Binding::builtin(meaning) };
            env.set(interner.intern(name), binding, true);
        }
        let source = std::env::current_exe().expect("a file");
        let roots = Roots::new(&[], None, None);
        let format = Format::capture(&source, &interner, &env, Vec::new(), Vec::new(), &Default::default(), &roots);
        let format = format.expect("captured").compacted(0).expect("renumbered");
        let back: Format = postcard::from_bytes(&postcard::to_allocvec(&format).expect("encodes")).expect("decodes");
        let (mut names, mut installed) = (Interner::default(), Env::default());
        back.install(&mut names, &mut installed);
        for (name, ..) in cases {
            let bound = names.lookup(name).and_then(|s| installed.get(s));
            assert!(bound.is_some_and(|b| !b.certain), "{name}");
        }
    }

    #[test]
    fn a_pruned_kernel_leaves_no_lock_behind() {
        let dir = scratch("locks");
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
        make(cache_key(), "1", 10);
        for i in 0..6 {
            make(&format!("other{i}"), "1", 100);
        }
        // Four other builds stay, the last two go.
        prune_caches(&dir, keep(0));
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
        let dir = scratch("held");
        let family = "format-pdftex-2026";
        let path = |interpreter: &str| dir.join(format!("{family}-{interpreter}-1.postcard"));
        // Six other builds, newest first. The four newest stay, so `held` and `also` are the two to go.
        let others = ["one", "two", "three", "four", "held", "also"];
        for (age, interpreter) in others.iter().enumerate() {
            let file = std::fs::File::create(path(interpreter)).unwrap();
            file.set_len(1000).unwrap();
            file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age as u64 + 1)).unwrap();
        }
        std::fs::File::create(path(cache_key())).unwrap().set_len(1000).unwrap();
        // `held` is being written: its age says drop it, the lock says keep it. Unlinking would let the next writer lock an inode its holder cannot see.
        let lock = StoreLock::try_take(&path("held")).expect("the lock is free to take here");
        prune_caches(&dir, keep(0));
        assert!(path("held").exists(), "a locked cache was evicted");
        assert!(path(cache_key()).exists(), "this build's own cache was evicted");
        assert!(!path("also").exists(), "a free cache of a fifth build was kept");
        drop(lock);
        // Once it is free, the same rule removes it.
        crate::util::eventually(|| {
            prune_caches(&dir, keep(0));
            !path("held").exists()
        });
        assert!(!path("held").exists(), "a cache kept only by its lock was kept after the lock went");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: a satex in the shell and another in the editor share a cache folder. One build has a kernel for
    /// each engine it ran, and `cache.keep_versions` counts builds. Bug pinned: it counted kernels, so a build with
    /// four of them left no room, and the third build's kernel and packages went at every store and were built again.
    #[test]
    fn a_build_with_many_kernels_leaves_room_for_the_next() {
        let dir = scratch("builds");
        let files = |build: &str, engines: &[&str]| -> Vec<PathBuf> {
            let kernels = engines.iter().map(|e| format!("format-{e}-2026-{build}-1.postcard"));
            kernels.chain([format!("package-a-{build}-1.postcard")]).map(|name| dir.join(name)).collect()
        };
        let engines = ["tex", "pdftex", "xetex", "luatex"];
        let [editor, shell, old] = [("editor", &engines[..]), ("shell", &engines[1..2]), ("old", &engines[..])]
            .map(|(build, engines)| files(build, engines));
        for (age, path) in editor.iter().chain(&shell).chain(&old).enumerate() {
            let file = std::fs::File::create(path).unwrap();
            file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age as u64)).unwrap();
        }
        prune_caches(&dir, Keep { bytes: 0, versions: 2 });
        let there = |files: &[PathBuf]| files.iter().filter(|f| f.exists()).count();
        assert_eq!([&editor, &shell, &old].map(|f| there(f)), [editor.len(), shell.len(), 0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: a cache made on one machine names a file by its tree, and which tree has the plain name depends on
    /// the others there: a user's `texmf-var` takes `TEXMF-VAR` from the system's. Bug pinned: a kernel built without
    /// one was not used beside one, nor the other way round, though it read the same files.
    #[test]
    fn a_stored_path_finds_its_file_under_other_trees() {
        let dir = scratch("tags");
        let [user, system] = ["user/texmf-var", "system/texmf-var"].map(|t| dir.join(t));
        std::fs::create_dir_all(&user).unwrap();
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(system.join("language.dat"), "x").unwrap();
        let file = system.join("language.dat").display().to_string();
        let alone = Roots::new(std::slice::from_ref(&system), None, None);
        let beside = Roots::new(&[user.clone(), system.clone()], None, None);
        assert_ne!(alone.encode(&file), beside.encode(&file));
        for (from, to) in [(&alone, &beside), (&beside, &alone)] {
            assert_eq!(Path::new(&to.decode(&from.encode(&file))), Path::new(&file));
        }
        // the user's own file of that name comes first, as a lookup has it
        std::fs::write(user.join("language.dat"), "y").unwrap();
        assert_eq!(Path::new(&beside.decode(&alone.encode(&file))), user.join("language.dat"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two builds name one kernel apart, so neither writes over the other's.
    #[test]
    fn two_builds_name_their_kernels_apart() {
        let name = || cache_file(Path::new("c"), Path::new("latex.ltx"), "pdftex", 0, &Roots::new(&[], None, None));
        assert_eq!(name(), name());
        assert_ne!(name(), as_build("other", name));
    }

    #[test]
    fn a_cache_key_is_a_whole_name_segment() {
        let key = cache_key();
        let name = |key: &str| format!("format-pdftex-2026-{key}-0123.postcard");
        assert!(is_current_cache(&name(key)));
        assert!(!is_current_cache(&name(&format!("{key}d0123456789abcdef"))));
        assert!(!is_current_cache(&name(&key[..key.len() - 1])));
        assert!(is_current_cache(&format!("package-a-{key}-0123.postcard")));
        assert!(is_current_cache(&format!("answers-pdftex-{key}-0123.postcard")));
        assert_eq!(cache_holds(&format!("package-koma-script-{key}-0123.postcard")), Some("koma-script"));
        // A name from before keys replaced encoding versions is another build's.
        assert!(!is_current_cache(&format!("format-pdftex-2026-v9-s2{key}-0123.postcard")));
        // A build whose key extends this one's is another build to `miss_reason`.
        let dir = scratch("miss");
        // Another engine's kernel is no candidate: it says nothing of this one (the playground's pdfTeX kernel
        // was reported as another build's when a XeTeX run missed its own).
        std::fs::write(dir.join(format!("format-xetex-2026-{key}-0123.postcard")), b"").unwrap();
        let reason = miss_reason(&dir, &dir.join(name(key)));
        assert!(reason.contains("none built yet"), "{reason}");
        std::fs::write(dir.join(name(&format!("{key}x"))), b"").unwrap();
        let reason = miss_reason(&dir, &dir.join(name(key)));
        assert!(reason.contains("another satex build"), "{reason}");
        std::fs::write(dir.join(name(key).replace("0123", "4567")), b"").unwrap();
        let reason = miss_reason(&dir, &dir.join(name(key)));
        assert!(reason.contains("under another key"), "{reason}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: a session of a day uses thousands of caches, and each mark is an open file. Bug pinned: every cache
    /// ever used stayed open, so after a thousand no file could be opened and every run failed.
    #[test]
    fn a_long_session_holds_a_bounded_number_of_files_open() {
        let dir = std::env::temp_dir().join(format!("satex-marks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files: Vec<PathBuf> = (0..MARKED + 20).map(|i| dir.join(format!("kept-{i}.postcard"))).collect();
        for file in &files {
            std::fs::write(file, "x").unwrap();
            touch(file);
        }
        assert!(crate::util::lock(&IN_USE).len() <= MARKED);
        assert!(in_use(files.last().unwrap()), "the last one used is held");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: the bound is on the directory, not on the caches that happen to be free. Bug pinned: the oldest cache was one a
    /// process runs on, so the cache crossing the bound stayed and nothing newer was tried: a run's store left the directory over
    /// its bound (CI). The newer caches go, least recently used first, until it holds.
    #[test]
    fn a_cache_in_use_that_crosses_the_bound_does_not_leave_the_directory_over_it() {
        let key = cache_key();
        let dir = scratch("prune-over");
        let bytes = 100;
        let ago = |s: u64| std::time::SystemTime::now() - std::time::Duration::from_secs(s);
        // oldest first: the one in use, then two idle ones
        let names = ["used", "older", "newer"].map(|n| dir.join(format!("package-{n}-{key}-1.postcard")));
        std::fs::File::create(dir.join(format!("format-pdftex-2026-{key}-1.postcard"))).unwrap();
        for (path, age) in names.iter().zip([300, 200, 100]) {
            let file = std::fs::File::create(path).unwrap();
            file.set_len(bytes).unwrap();
            file.set_modified(ago(age)).unwrap();
        }
        touch(&names[0]);
        std::fs::File::options().append(true).open(&names[0]).unwrap().set_modified(ago(300)).unwrap();
        prune_caches(&dir, keep(250));
        let left: Vec<bool> = names.iter().map(|n| n.exists()).collect();
        crate::util::lock(&IN_USE).retain(|(p, _)| *p != names[0]);
        assert_eq!(left, [true, false, true], "what is in use stays and the least recently used of the rest goes");
        assert!(dir_size(&dir) <= 250, "{}", dir_size(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: the size bound drops the caches used longest ago. Bug pinned: a cache a running process used was dropped under it,
    /// so the next build run rebuilt it, run after run.
    #[test]
    fn pruning_leaves_a_cache_a_process_runs_on() {
        let key = cache_key();
        let dir = scratch("prune-used");
        let bytes = 100;
        let names = ["used", "idle"].map(|n| dir.join(format!("package-{n}-{key}-1.postcard")));
        for path in &names {
            std::fs::File::create(path).unwrap().set_len(bytes).unwrap();
        }
        std::fs::File::create(dir.join(format!("format-pdftex-2026-{key}-1.postcard"))).unwrap();
        touch(&names[0]);
        // A bound below either file: only what is in use stays.
        let pruned = prune_caches(&dir, keep(bytes / 2));
        assert_eq!((pruned.files, names[0].exists(), names[1].exists()), (1, true, false));
        // The process is done with it: the bound holds again.
        crate::util::lock(&IN_USE).retain(|(p, _)| *p != names[0]);
        let mut files = 0;
        crate::util::eventually(|| {
            files += prune_caches(&dir, keep(bytes / 2)).files;
            !names[0].exists()
        });
        assert_eq!((files, names[0].exists()), (1, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: `satex cache status` lists this build's kernels from file names alone, sorted. Other builds' kernels, packages and
    /// stray files are skipped, and a missing directory is no cache. Bug pinned: status loaded or built the kernel to show it.
    #[test]
    fn kernel_caches_lists_this_builds_kernels_from_file_names() {
        let (key, other) = (cache_key(), format!("{}x", cache_key()));
        let dir = scratch("kernel-caches");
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
        let dir = scratch("prune");
        let file = |name: &str, bytes: u64, age: u64| {
            let path = dir.join(name);
            let f = std::fs::File::create(&path).unwrap();
            f.set_len(bytes).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age)).unwrap();
        };
        file(&format!("format-pdftex-2026-{key}-1.postcard"), 10, 0);
        // Other builds' kernels: the newest `keep_versions` stay, older ones go.
        let versions = default_versions();
        let others: Vec<String> = (0..=versions).map(|i| format!("d{i:016x}")).collect();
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
        let pruned = prune_caches(&dir, keep(250 + 10 * versions as u64));
        let mut left: Vec<String> =
            std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(pruned.files, 4, "{left:?}");
        let mut kept: Vec<String> = others[..versions]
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
