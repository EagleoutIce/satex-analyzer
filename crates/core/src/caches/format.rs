//! Format cache: interpret `latex.ltx` once, cache for reuse.

use crate::analysis::facts::Code;
use crate::analysis::facts::{Diagnostic, Severity};
use crate::analysis::graph::Calls;
use crate::analysis::machine::Machine;
use crate::engine::builtins::LoadKind;
use crate::engine::env::{Binding, Env};
use crate::engine::tex::Stored as StoredTexts;
use crate::engine::tex::codec::{self, Packed, Packer, Unpacker};
use crate::engine::tex::{ArgSpec, Body, Interner, MacroDef, Meaning, NameTable, ParameterText, Span, Sym};
use crate::engine::value::Value;
pub use crate::util::digest::{Digest, bytes_hash};
pub(crate) use crate::util::leak;
use crate::util::stamp::Stamp;
pub use satex_tex::caches::format::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The digest of the interpreter's source (build.rs), so no version is bumped by hand.
pub fn cache_key() -> &'static str {
    if let Some(key) = OTHER_BUILD.get() {
        return key;
    }
    env!("SATEX_CACHE_GUARD")
}

thread_local! {
    static OTHER_BUILD: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

pub fn as_build<R>(key: &'static str, f: impl FnOnce() -> R) -> R {
    let before = OTHER_BUILD.replace(Some(key));
    let result = f();
    OTHER_BUILD.set(before);
    result
}

pub(crate) const SEVERITIES: [Severity; 5] =
    [Severity::Info, Severity::Warning, Severity::Imprecision, Severity::Unsupported, Severity::Assumption];

type CachedDiagnostic = (u8, Code, String, Span, u32);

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

mod macros {
    use super::*;
    use serde::{Deserializer, Serializer};

    type Parameters = (ParameterText, Option<ArgSpec>);

    struct Row([u64; 3]);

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
            at += size_of::<u64>() as u32 + len as u32;
        }
        Ok(macros)
    }
}

type Bound = (u32, Meaning, Value, Option<Vec<Meaning>>, bool);

#[derive(Serialize, Deserialize)]
pub struct Format {
    source: String,
    #[serde(with = "crate::engine::tex::indexed")]
    names: NameTable,
    #[serde(with = "codec::packed")]
    numbers: Vec<Numbers>,
    #[serde(with = "macros")]
    macros: Vec<(u32, Rc<MacroDef>)>,
    typed: Vec<u32>,
    paths: Option<u64>,
    #[serde(with = "crate::fixed::shared")]
    calls: Rc<Calls>,
    bindings: Vec<Bound>,
    catcodes: Vec<(char, u8)>,
    /// Spans in the macro bodies carry the files' numbers, so an installing run must hand out the same ones, or
    /// definitions point at the wrong file.
    files: Vec<(String, LoadKind)>,
    hashes: Vec<Option<u64>>,
    lines: u64,
    sites: Vec<(u32, u16, u32, u32)>,
    aliases: Vec<(u32, u32)>,
    wild: crate::analysis::machine::Wild,
    diagnostics: Vec<CachedDiagnostic>,
    gaps: Vec<(Code, u32)>,
    definers: Vec<String>,
    lua: Vec<(i64, Vec<u8>)>,
    lookups: Vec<(String, LoadKind, Option<String>)>,
    asked: Vec<String>,
}

pub const HASHES_FILE: &str = "content-hashes-v2.postcard";

type StoredHashes = Vec<(String, Stamp, u64)>;

pub(crate) fn load_hashes(dir: &Path) {
    let mut memo = crate::util::lock(&HASHES);
    if !memo.loaded.insert(dir.to_path_buf()) {
        return;
    }
    let Some(stored) = super::kept::<StoredHashes>(&dir.join(HASHES_FILE)) else { return };
    touch(&dir.join(HASHES_FILE));
    for (path, stamp, hash) in stored {
        memo.known.entry(PathBuf::from(path)).or_insert((stamp, hash));
    }
}

pub(crate) fn save_hashes(dir: &Path) {
    let stored: StoredHashes = {
        let mut memo = crate::util::lock(&HASHES);
        if !std::mem::take(&mut memo.dirty) {
            return;
        }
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

static STORED: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

pub(crate) fn stored(dir: &Path) {
    crate::util::lock(&STORED).insert(dir.into());
}

pub(crate) fn tidy(dir: &Path, keep: Keep) {
    if crate::util::lock(&STORED).remove(dir) {
        save_hashes(dir);
        prune_caches(dir, keep);
    }
}

/// A path is stored as `$TAG/relative` to a tree or the project, so a cache moves with a copied tree.
pub(crate) struct Roots(Vec<(String, PathBuf)>, Vec<PathBuf>);

impl Roots {
    pub(crate) fn new(texmf: &[PathBuf], bundle: Option<&Path>, project: Option<&Path>) -> Roots {
        let mut roots: Vec<(String, PathBuf)> = Vec::new();
        let search: Vec<PathBuf> = texmf.iter().cloned().chain(bundle.map(Path::to_path_buf)).collect();
        for root in texmf.iter().filter(|r| Some(r.as_path()) != bundle) {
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
        let project = project.filter(|p| !roots.iter().any(|(_, root)| p.starts_with(root)));
        roots.extend(project.map(|p| ("PROJECT".to_string(), p.to_path_buf())));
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

    pub(crate) fn canonical(&self, path: &str) -> String {
        let stored = self.encode(path);
        match stored.strip_prefix('$').and_then(|s| s.split_once('/')) {
            Some((tag, rest)) if tag != "PROJECT" => rest.to_string(),
            _ => stored,
        }
    }

    /// Without the tag's own root or file it resolves as a lookup would, since which root claims a plain tag depends on
    /// the machine.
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

pub(crate) fn building(target: &Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    type Locks = std::collections::BTreeMap<PathBuf, std::sync::Arc<std::sync::Mutex<()>>>;
    static BUILDING: std::sync::Mutex<Locks> = std::sync::Mutex::new(Locks::new());
    crate::util::lock(&BUILDING).entry(target.to_path_buf()).or_default().clone()
}

pub fn times_file(cfg: &crate::project::config::Config, file: &Path) -> Option<PathBuf> {
    let at = std::path::absolute(file).unwrap_or_else(|_| file.into());
    Some(enabled_cache_dir(cfg)?.join(format!("times-{:016x}.txt", digest(at.to_string_lossy().as_bytes()))))
}

pub fn cold(cfg: &crate::project::config::Config) -> Option<&'static str> {
    cold_in(&enabled_cache_dir(cfg)?)
}

fn cold_in(dir: &Path) -> Option<&'static str> {
    let mut others = false;
    for (name, ..) in cache_entries(dir).filter(|(n, ..)| n.starts_with("format-") || n.starts_with("package-")) {
        if is_current_cache(&name) {
            return None;
        }
        others |= split_cache_name(&name).is_some();
    }
    Some(if others { "first run of this satex build" } else { "nothing cached yet" })
}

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

fn split_cache_name(name: &str) -> Option<(&str, &str, &str)> {
    let (rest, hash) = name.strip_suffix(".postcard")?.rsplit_once('-')?;
    let (family, key) = rest.rsplit_once('-')?;
    Some((family, key, hash))
}

const KINDS: [&str; 13] = [
    "format",
    "package",
    "answers",
    "document",
    "build",
    "kept",
    "checkpoints",
    "index",
    "probe",
    "exports",
    "manuals",
    "hovers",
    "content",
];

/// Only files with these names are deleted, as the cache folder may hold the user's own.
pub fn made(name: &str) -> bool {
    let name = name.strip_prefix(PROBED).and_then(|name| name.strip_prefix('/')).unwrap_or(name);
    let (name, temporary) = crate::util::temporary_of(name).map_or((name, false), |name| (name, true));
    let kind = name.split_once('-').is_some_and(|(kind, _)| KINDS.contains(&kind));
    kind && (temporary || name.ends_with(".postcard") || name.ends_with(".lock"))
}

pub fn cache_holds(name: &str) -> Option<&str> {
    let (family, ..) = split_cache_name(name)?;
    family.strip_prefix("package-")
}

pub fn is_current_cache(name: &str) -> bool {
    ["format-", "package-", "answers-"].iter().any(|family| name.starts_with(family))
        && split_cache_name(name).is_some_and(|(_, key, _)| key == cache_key())
}

fn family(source: &Path, engine: &str) -> String {
    format!("format-{engine}-{}", release_name(source))
}

fn remove_with_lock(path: &Path) -> bool {
    // Lock first: unlinking a cache another process holds would let two writers both believe they hold it.
    let Some(lock) = StoreLock::try_take(path) else { return false };
    if in_use(path) {
        return false;
    }
    let removed = std::fs::remove_file(path).is_ok();
    drop(lock);
    let _ = std::fs::remove_file(lock_for(path));
    let _ = std::fs::remove_file(path.with_extension("building.lock"));
    removed
}

#[derive(Default, Debug, Clone, Copy)]
pub struct Pruned {
    pub files: usize,
    pub bytes: u64,
}

pub fn prune_caches(dir: &Path, keep: Keep) -> Pruned {
    let bound = keep.bytes;
    let mut pruned = Pruned::default();
    let mut kernels = Vec::new();
    let mut packages = Vec::new();
    let mut locks = Vec::new();
    let mut others = Vec::new();
    for (name, path, meta) in cache_entries(dir).filter(|(name, ..)| made(name)) {
        let stamp = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        if name.ends_with(".lock") {
            locks.push((stamp, path));
            continue;
        }
        if name.ends_with(".tmp") && stamp.elapsed().is_ok_and(|age| age.as_secs() > 3600) {
            let _ = std::fs::remove_file(path);
            continue;
        }
        let Some((family, interpreter, _)) = split_cache_name(&name) else {
            others.extend(name.ends_with(".postcard").then_some((stamp, meta.len(), path)));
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
    live.insert(satex_tex::GUARD.to_string());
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
        let fixed: u64 = kept.iter().filter(|k| !k.3).map(|k| k.1).sum();
        let (mut total, mut stayed) = (fixed, Vec::new());
        for (_, bytes, path, _) in kept.into_iter().filter(|k| k.3) {
            total += bytes;
            if total <= bound || !remove(&path, bytes) {
                stayed.push((bytes, path));
            }
        }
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

pub(crate) struct StoreLock(#[allow(dead_code)] crate::util::Locked);

impl StoreLock {
    pub(crate) fn try_take(target: &Path) -> Option<StoreLock> {
        Self::take(target, std::time::Duration::ZERO)
    }

    pub(crate) fn take(target: &Path, wait: std::time::Duration) -> Option<StoreLock> {
        let file = crate::util::open_rw(&lock_for(target), true).ok()?;
        match wait_lock(&file, wait, std::time::Duration::from_millis(20)) {
            Ok(()) => {}
            Err(std::fs::TryLockError::Error(e))
                if cfg!(target_os = "emscripten") && e.kind() == std::io::ErrorKind::Unsupported => {}
            Err(_) => return None,
        }
        Some(StoreLock(crate::util::Locked::held(file)))
    }
}

pub(crate) struct BuildLock(#[allow(dead_code)] crate::util::Locked, PathBuf);

impl Drop for BuildLock {
    fn drop(&mut self) {
        crate::util::lock(&crate::util::building::HELD).remove(&self.1);
    }
}

/// `None` without file locks, or if this process holds it already (a second open would wait on itself). The wait ends
/// `wait` after the build's last sign of life, so a hung build cannot block forever.
pub(crate) fn build_lock(target: &Path, wait: std::time::Duration) -> Option<BuildLock> {
    let path = target.with_extension("building.lock");
    if !crate::util::lock(&crate::util::building::HELD).insert(path.clone()) {
        return None;
    }
    let Ok(file) = crate::util::open_rw(&path, true) else {
        crate::util::lock(&crate::util::building::HELD).remove(&path);
        return None;
    };
    let lock = BuildLock(crate::util::Locked::held(file), path);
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

pub fn full(cfg: &crate::project::config::Config, dir: &Path) -> bool {
    let bound = cfg.limits.cache_size.as_u64();
    bound > 0 && dir_size(dir) >= bound
}

pub(crate) fn dir_size(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

fn in_use(path: &Path) -> bool {
    let Ok(cache) = std::fs::File::options().append(true).open(path) else { return false };
    in_use_mark(path, false, cache)
        .is_some_and(|mark| matches!(mark.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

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
        let (version, _) = crate::caches::distribution::kernel_version(&String::from_utf8_lossy(&head))?;
        let year = version.get(..4)?;
        (year.chars().all(|c| c.is_ascii_digit()) && version.get(4..5) == Some("-")).then(|| year.to_string())
    });
    let name = year.unwrap_or_else(|| tree_name(source));
    crate::util::lock(&MEMO).insert(source.to_path_buf(), name.clone());
    name
}

pub fn tally(entries: impl Iterator<Item = (String, PathBuf, std::fs::Metadata)>) -> (usize, u64) {
    entries.fold((0, 0), |(n, bytes), (.., meta)| (n + 1, bytes + meta.len()))
}

/// The caches of the runs over another release's files, which no document's run reads.
pub const PROBED: &str = "tlver/runs";

/// The files of the cache folder `dir` by name, those of [`PROBED`] with that folder before it.
pub fn cache_entries(dir: &Path) -> impl Iterator<Item = (String, PathBuf, std::fs::Metadata)> {
    let files = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten();
    let named = |folder: &str, e: std::fs::DirEntry| {
        let name = e.file_name().into_string().ok()?;
        Some((format!("{folder}{name}"), e.path(), e.metadata().ok()?))
    };
    let probed = files(&dir.join(PROBED)).filter_map(move |e| named(&format!("{PROBED}/"), e));
    files(dir).filter_map(move |e| named("", e)).chain(probed)
}

pub fn kernel_caches(directory: &Path) -> Vec<(String, u64)> {
    let mut found: Vec<(String, String, u64)> = cache_entries(directory)
        .filter_map(|(name, _, meta)| {
            let (family, key, hash) = split_cache_name(&name)?;
            let family = family.strip_prefix("format-").filter(|_| key == cache_key())?;
            Some((family.to_string(), hash.to_string(), meta.len()))
        })
        .collect();
    found.sort();
    let shared = |family: &str| found.iter().filter(|(f, ..)| f == family).count() > 1;
    let named = |(family, hash, bytes): &(String, String, u64)| match shared(family) {
        true => (format!("{family} [{}]", hash.get(..8).unwrap_or(hash)), *bytes),
        false => (family.clone(), *bytes),
    };
    found.iter().map(named).collect()
}

pub fn package_caches(directory: &Path) -> (usize, u64) {
    tally(cache_entries(directory).filter(|(n, ..)| n.starts_with("package-") && n.ends_with(".postcard")))
}

pub fn decodes(file: &Path, bytes: &[u8]) -> bool {
    super::unsealed(file, bytes).is_ok_and(|b| postcard::from_bytes::<Format>(b).is_ok())
}

pub fn clear(directory: &Path) -> std::io::Result<usize> {
    let mut removed = 0;
    for (.., path, _) in cache_entries(directory).filter(|(n, ..)| made(n) && n.ends_with(".postcard")) {
        std::fs::remove_file(&path)?;
        removed += 1;
    }
    Ok(removed)
}

impl Format {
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

    pub(crate) fn diagnosed(mut self, diagnostics: &[Diagnostic], gaps: &crate::fixed::HashSet<(Code, Sym)>) -> Format {
        self.diagnostics = diagnostics
            .iter()
            .map(|d| {
                let severity = SEVERITIES.iter().position(|s| *s == d.severity).unwrap_or(0) as u8;
                (severity, d.code, d.message.clone(), d.span, d.count)
            })
            .collect();
        self.gaps = gaps.iter().map(|&(code, sym)| (code, sym.0)).collect();
        self.gaps.sort();
        self
    }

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

    /// Keeps only the names used (and the first `kept`), since a build names every text it looked up. `None` if it
    /// cannot be renumbered.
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
            gaps: self.gaps.iter().map(|(code, sym)| (*code, to(*sym))).collect(),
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

    pub(crate) fn names_files(&self, paths: Option<u64>) {
        if let Some((_, mac)) = self.macros.first().filter(|_| paths.is_some() && paths == self.paths) {
            mac.replacement_text.trust_digests();
        }
    }

    pub(crate) fn calls(&self) -> Rc<Calls> {
        self.calls.clone()
    }

    pub(crate) fn lines(&self) -> u64 {
        self.lines
    }

    pub fn files(&self) -> &[(String, LoadKind)] {
        &self.files
    }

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

    pub(crate) fn with_lookups<'l>(
        mut self,
        lookups: impl Iterator<Item = (&'l (String, LoadKind), &'l Option<PathBuf>)>,
        roots: &Roots,
    ) -> Format {
        let found = |p: &PathBuf| roots.encode(&p.display().to_string());
        self.lookups = lookups.map(|((name, kind), hit)| (name.clone(), *kind, hit.as_ref().map(found))).collect();
        self.lookups.sort_by(|a, b| (&a.0, a.1 as u8).cmp(&(&b.0, b.1 as u8)));
        self
    }

    pub(crate) fn lookups<'f>(
        &'f self,
        roots: &'f Roots,
    ) -> impl Iterator<Item = (&'f str, LoadKind, Option<PathBuf>)> {
        self.lookups
            .iter()
            .map(|(name, kind, hit)| (name.as_str(), *kind, hit.as_ref().map(|p| roots.decode(p).into())))
    }

    pub(crate) fn foreign(&self) -> Option<&str> {
        let tree = |p: &&String| p.starts_with('$') && !p.starts_with("$PROJECT/");
        let read = self.files.iter().zip(&self.hashes).filter(|(_, hash)| hash.is_some()).map(|(file, _)| &file.0);
        read.chain(self.lookups.iter().filter_map(|l| l.2.as_ref())).find(|p| !tree(p)).map(String::as_str)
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
    pub(crate) fn restore_format_diagnostics(&mut self, format: &Format) {
        for (severity, code, message, span, count) in &format.diagnostics {
            let code = *code;
            let severity = SEVERITIES[usize::from(*severity).min(SEVERITIES.len() - 1)];
            let before = self.out.facts.diagnostics.len();
            self.diagnose_as(severity, code, *span, message.clone());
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
            self.gaps.insert((*code, Sym(*sym)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tex::{Catcode, Tok, Token};
    use crate::engine::value::Value;

    /// A file that stays: the running test binary goes when another build replaces it.
    const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");

    fn default_versions() -> usize {
        crate::project::config::Cache::default().keep_versions
    }

    fn scratch(tag: &str) -> PathBuf {
        let name = format!("target/scratch/{tag}-{}", std::process::id());
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn keep(bytes: u64) -> Keep {
        Keep { bytes, versions: default_versions() }
    }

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

    #[test]
    fn a_build_lock_held_elsewhere_is_waited_on_for_the_bound_only() {
        let dir = scratch("build-lock-held");
        let target = dir.join("k.cache");
        let other = crate::util::open_rw(&target.with_extension("building.lock"), true).unwrap();
        other.lock().unwrap();
        let wait = std::time::Duration::from_millis(300);
        let start = std::time::Instant::now();
        assert!(build_lock(&target, wait).is_none(), "the lock stays with its holder");
        assert!(start.elapsed() >= wait && start.elapsed() < wait * 10, "{:?}", start.elapsed());
        drop(other);
        let _ = std::fs::remove_dir_all(&dir);
    }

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
                    crate::engine::tex::ArgType::Optional(crate::engine::tex::Optional {
                        left_out: crate::engine::tex::LeftOut::Default("d".into()),
                        ..Default::default()
                    }),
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
            diagnostics: vec![(1, Code::InvalidCode, "invalid code (8217)".into(), Span::new(3, 2, 1), 2)],
            gaps: vec![(Code::UnknownTextRun, 0)],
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
        assert_eq!(back.wild, sample().wild);
        assert!(!back.wild.is_empty());
    }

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
        (format.sites, format.aliases, format.gaps) = (vec![(2, 1, 7, 1)], vec![(4, 2)], vec![(Code::MissingBox, 2)]);
        format.typed = vec![4, 0];
        let small = format.compacted(1).expect("renumbered");
        assert_eq!(small.typed, [2, 0]);
        assert!(small.names.iter().eq(["had", "mymacro", "other"]));
        assert_eq!(
            (small.sites, small.aliases, small.gaps),
            (vec![(1, 1, 7, 1)], vec![(2, 1)], vec![(Code::MissingBox, 1)])
        );
        let [(1, meaning, _, Some(may), false)] = &small.bindings[..] else { panic!("one binding of `mymacro`") };
        let called = |m: &Meaning| m.as_macro().map(|m| (m.replacement_text[0].tok, m.replacement_text[0].span));
        let expected = |sym| Some((Tok::Cs(Sym(sym)), Span::new(1, 2, 3)));
        assert_eq!(called(meaning), expected(2));
        assert_eq!([called(&may[0]), called(&may[1])], [expected(2), expected(0)]);
        assert!(sample().compacted(1).expect("nothing unused").names == first);
    }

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
        let source = PathBuf::from(FILE);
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
            assert_eq!(format!("{is:?}"), format!("{was:?}"));
        }
    }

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
        let source = PathBuf::from(FILE);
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
        let text = codec::pack(&format.macros[7].1.replacement_text[..]);
        let at = bytes.windows(text.len()).position(|w| w == text).expect("the text, packed");
        bytes[at + text.len() - 1] ^= 1;
        assert!(postcard::from_bytes::<Format>(&bytes).is_err(), "a broken text is told at once");
    }

    #[test]
    fn a_languages_patterns_survive_the_cache() {
        use crate::engine::hyph::{hyf, parse_exceptions, parse_patterns};
        let text: Rc<str> = " .ab1c a1b b2c3d 4cd \u{e9}1d 1d.".into();
        let (mut interner, mut env) = (Interner::default(), Env::default());
        interner.intern("only looked up");
        let name = interner.intern("patterns");
        env.set(name, Binding { value: Value::Chars(text.clone()), ..Binding::builtin(Meaning::Unknown) }, true);
        let source = PathBuf::from(FILE);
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
        let source = PathBuf::from(FILE);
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
    fn the_caches_of_probed_releases_are_counted_pruned_and_cleared() {
        let dir = scratch("probed");
        let name = format!("format-pdftex-2026-{}-1.postcard", cache_key());
        let (own, probed) = (dir.join(&name), dir.join(PROBED).join(&name));
        std::fs::create_dir_all(dir.join(PROBED)).unwrap();
        let make = || {
            for path in [&own, &probed] {
                std::fs::File::create(path).unwrap().set_len(100).unwrap();
            }
        };
        make();
        assert_eq!(tally(cache_entries(&dir).filter(|(name, ..)| made(name))), (2, 200));
        assert_eq!(kernel_caches(&dir).len(), 1, "a document runs on its own kernel alone");
        let pruned = prune_caches(&dir, keep(150));
        assert_eq!((pruned.files, own.exists(), probed.exists()), (1, true, false));
        make();
        assert_eq!(clear(&dir).unwrap(), 2);
        assert!(!own.exists() && !probed.exists());
        let _ = std::fs::remove_dir_all(&dir);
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
        let others = ["one", "two", "three", "four", "held", "also"];
        for (age, interpreter) in others.iter().enumerate() {
            let file = std::fs::File::create(path(interpreter)).unwrap();
            file.set_len(1000).unwrap();
            file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age as u64 + 1)).unwrap();
        }
        std::fs::File::create(path(cache_key())).unwrap().set_len(1000).unwrap();
        let lock = StoreLock::try_take(&path("held")).expect("the lock is free to take here");
        prune_caches(&dir, keep(0));
        assert!(path("held").exists(), "a locked cache was evicted");
        assert!(path(cache_key()).exists(), "this build's own cache was evicted");
        assert!(!path("also").exists(), "a free cache of a fifth build was kept");
        drop(lock);
        crate::util::eventually(|| {
            prune_caches(&dir, keep(0));
            !path("held").exists()
        });
        assert!(!path("held").exists(), "a cache kept only by its lock was kept after the lock went");
        let _ = std::fs::remove_dir_all(&dir);
    }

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
        std::fs::write(user.join("language.dat"), "y").unwrap();
        assert_eq!(Path::new(&beside.decode(&alone.encode(&file))), user.join("language.dat"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_builds_name_their_kernels_apart() {
        let name = || cache_file(Path::new("c"), Path::new("latex.ltx"), "pdftex", 0, &Roots::new(&[], None, None));
        assert_eq!(name(), name());
        assert_ne!(name(), as_build("other", name));
    }

    #[test]
    fn a_cache_folder_of_another_build_is_cold() {
        let dir = scratch("cold");
        assert_eq!(super::cold_in(&dir), Some("nothing cached yet"));
        std::fs::write(dir.join(format!("package-tikz-{}x-1.postcard", cache_key())), "").unwrap();
        assert_eq!(super::cold_in(&dir), Some("first run of this satex build"));
        std::fs::write(dir.join(format!("package-tikz-{}-1.postcard", cache_key())), "").unwrap();
        assert_eq!(super::cold_in(&dir), None);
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
        assert!(is_current_cache(&format!("answers-pdftex-{key}-0123.postcard")));
        assert_eq!(cache_holds(&format!("package-koma-script-{key}-0123.postcard")), Some("koma-script"));
        assert!(!is_current_cache(&format!("format-pdftex-2026-v9-s2{key}-0123.postcard")));
        let dir = scratch("miss");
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

    #[test]
    fn a_long_session_holds_a_bounded_number_of_files_open() {
        let dir = crate::util::TestDir::new("marks");
        let files: Vec<PathBuf> = (0..MARKED + 20).map(|i| dir.join(format!("kept-{i}.postcard"))).collect();
        for file in &files {
            std::fs::write(file, "x").unwrap();
            touch(file);
        }
        assert!(crate::util::lock(&IN_USE).len() <= MARKED);
        assert!(in_use(files.last().unwrap()), "the last one used is held");
    }

    #[test]
    fn a_cache_in_use_that_crosses_the_bound_does_not_leave_the_directory_over_it() {
        let key = cache_key();
        let dir = scratch("prune-over");
        let bytes = 100;
        let ago = |s: u64| std::time::SystemTime::now() - std::time::Duration::from_secs(s);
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
        let pruned = prune_caches(&dir, keep(bytes / 2));
        assert_eq!((pruned.files, names[0].exists(), names[1].exists()), (1, true, false));
        crate::util::lock(&IN_USE).retain(|(p, _)| *p != names[0]);
        let mut files = 0;
        crate::util::eventually(|| {
            files += prune_caches(&dir, keep(bytes / 2)).files;
            !names[0].exists()
        });
        assert_eq!((files, names[0].exists()), (1, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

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
    fn only_files_satex_makes_are_deleted() {
        let dir = scratch("theirs");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
        let theirs = ["Cargo.lock", "yarn.lock", "notes.tmp", ".notes.tmp", "mine.postcard", "keep.txt"];
        let temporary = temporary_name(&dir.join("package-a-d0-1.postcard"));
        let ours = ["package-a-d0-1.postcard", "package-b-d0-1.lock", "kept-0123.building.lock", &temporary];
        for name in theirs.iter().chain(&ours) {
            let file = std::fs::File::create(dir.join(name)).unwrap();
            file.set_len(10).unwrap();
            file.set_modified(old).unwrap();
        }
        crate::util::eventually(|| {
            prune_caches(&dir, keep(1));
            ours.iter().all(|n| !dir.join(n).exists())
        });
        clear(&dir).unwrap();
        let left = |names: &[&str]| names.iter().filter(|n| dir.join(n).exists()).count();
        assert_eq!((left(&theirs), left(&ours)), (theirs.len(), 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temporary_name(target: &Path) -> String {
        crate::util::temporary_for(target).file_name().unwrap().to_string_lossy().into_owned()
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
        let versions = default_versions();
        let others: Vec<String> = (0..=versions).map(|i| format!("d{i:016x}")).collect();
        for (age, other) in others.iter().enumerate() {
            file(&format!("format-pdftex-2026-{other}-1.postcard"), 10, age as u64 + 1);
        }
        let dropped = others.last().unwrap();
        file(&format!("package-a-{key}-1.postcard"), 100, 0);
        file(&format!("package-b-{key}-1.postcard"), 100, 50);
        file(&format!("package-c-{key}-1.postcard"), 100, 100);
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
