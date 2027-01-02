//! Building the database: one shard per release (its files, digests and identification lines), blobs of the
//! names each file defines (keyed by the file's bytes and the kernel it ran under), and `build`, which joins
//! them into the interval-encoded [`Store`].

use super::format::{ZSTD_LEVEL, extractor_of};
use super::{
    DbError, EXTRACTOR, Flags, MAX_RELEASES, NameKind, PackageFact, Presence, Provider, Runs, Store, VerSet,
    VersionInfo,
};
use crate::plugins::provider::packages::PackageList;
use crate::util::ends::{CLS, Ends as _, package_file};
use crate::util::room::Room;
pub use satex_tex::tlver::extract::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A file of one release's tree.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRow {
    /// Below `texmf-dist`: `tex/latex/x/x.sty`.
    pub path: String,
    /// The TeX Live package listing it, empty if none does.
    pub package: String,
    pub digest: u64,
    /// The identification line's date and version, as written.
    pub ident: Option<(String, String)>,
    /// The releases it declares for a rollback ([`releases`]).
    pub releases: Vec<String>,
    /// TeX can read it as input ([`source`]).
    pub source: bool,
}

/// One release: every TeX input file of its tree.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Shard {
    pub extractor: String,
    pub version: VersionInfo,
    pub files: Vec<FileRow>,
}

impl Shard {
    /// Whether both hold the same tree, whatever its snapshot is called.
    fn same_facts(&self, other: &Shard) -> bool {
        let id = other.version.id.clone();
        self.files == other.files && VersionInfo { id, ..self.version.clone() } == other.version
    }
}

/// Only a run that reached its end settles what the file does not define.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Ok,
    Partial(String),
    Failed(String),
}

/// What one file did, run under one kernel: the names it defined (its options as `ds@opt` of kind
/// [`NameKind::Option`]), the names it read without defining them first with the parts read, and the
/// files it loaded (paths below `texmf-dist`). Each list sorted and without repeats.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    pub status: Status,
    pub names: Vec<(String, NameKind, Flags)>,
    pub reads: Vec<(String, u8)>,
    pub loads: Vec<String>,
}

impl Default for Status {
    fn default() -> Self {
        Status::Failed("not run".into())
    }
}

impl Blob {
    fn new(status: Status) -> Blob {
        Blob { status, ..Blob::default() }
    }
    /// `file`'s blob in `out`, a fresh one of `status` if none.
    fn at<'a>(out: &'a mut BTreeMap<String, Blob>, file: String, status: &Status) -> &'a mut Blob {
        out.entry(file).or_insert_with(|| Blob::new(status.clone()))
    }
    fn tidy(&mut self) {
        self.names.sort();
        self.names.dedup();
        self.reads.sort();
        self.reads.dedup();
        self.loads.sort();
        self.loads.dedup();
    }
}

/// Blobs by (file digest, kernel date): the same bytes under another kernel
/// may define other names (`\IfFormatAtLeast`), so they are run again.
pub type Blobs = HashMap<(u64, String), Blob>;

fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), DbError> {
    let raw = postcard::to_allocvec(value).map_err(|e| DbError::Corrupt(e.to_string()))?;
    Ok(crate::util::write_atomic(path, &zstd::bulk::compress(&raw, ZSTD_LEVEL)?)?)
}

fn layers(dir: &Path) -> [Layer; 2] {
    ["base", "local"].map(|l| Layer(dir.join(l)))
}

/// The shards of the `base` then the `local` layer of `dir`.
fn load_shards(dir: &Path) -> Result<Vec<Shard>, DbError> {
    let found: Result<Vec<_>, _> = layers(dir).iter().map(Layer::shards_current).collect();
    Ok(found?.concat())
}

/// What both layers of `dir` know of the runs under `kernel`.
fn load_blobs(dir: &Path, kernel: &str) -> Result<Blobs, DbError> {
    let [base, local] = layers(dir);
    let mut all = base.blobs_current(kernel)?;
    join_all(&mut all, local.blobs_current(kernel)?);
    Ok(all)
}

fn join_all(all: &mut Blobs, more: impl IntoIterator<Item = ((u64, String), Blob)>) {
    for (key, blob) in more {
        match all.get_mut(&key) {
            Some(old) => join(old, blob),
            None => drop(all.insert(key, blob)),
        }
    }
}

fn raw(path: &Path) -> Result<Vec<u8>, DbError> {
    zstd::stream::decode_all(std::fs::File::open(path)?).map_err(|e| DbError::Corrupt(e.to_string()))
}

fn decode<T: for<'a> Deserialize<'a>>(path: &Path, raw: &[u8]) -> Result<T, DbError> {
    postcard::from_bytes(raw).map_err(|e| unread(path, raw, e))
}

/// Why `raw` did not decode: another extractor wrote another layout, named first in a shard and in a
/// pack's first shard (after the shard count), else damage.
fn unread(path: &Path, raw: &[u8], e: postcard::Error) -> DbError {
    let named = |b: &[u8]| Some(extractor_of(b)).filter(|n| n.starts_with("tlver-") && n != EXTRACTOR);
    let found = named(raw).or_else(|| named(postcard::take_from_bytes::<usize>(raw).ok()?.1));
    found.map_or_else(|| DbError::Corrupt(format!("{}: {e}", path.display())), DbError::Stale)
}

/// Refuses shards of another extractor that still decode; one of another layout is refused by
/// [`unread`]. Blobs name their extractor first.
fn current(shards: &[Shard]) -> Result<(), DbError> {
    match shards.iter().find(|s| s.extractor != EXTRACTOR) {
        Some(s) => Err(DbError::Stale(s.extractor.clone())),
        None => Ok(()),
    }
}

/// A database to download (`*.tlp`): the extractor, then the shards as part [`RELEASES`] and the blobs of each kernel as
/// the part of its date. Each part is compressed on its own, so a reader unpacks the kernels it asks for.
type Pack<'a> = (&'a str, Vec<Part<'a>>);

/// Its name, the SHA-256 of its bytes, and those.
type Part<'a> = (&'a str, String, &'a [u8]);

const RELEASES: &str = "releases";

/// The bytes of the part `name`, if the pack has it. A part that is not the one that was packed is refused.
fn part(path: &Path, parts: &[Part], name: &str) -> Result<Option<Vec<u8>>, DbError> {
    let Some((_, sum, bytes)) = parts.iter().find(|(of, ..)| *of == name) else { return Ok(None) };
    if crate::util::digest::sha256(bytes) != *sum {
        let hint = "`satex cache tlver fetch` downloads it again";
        return Err(DbError::Corrupt(format!("{}: {name} is damaged, {hint}", path.display())));
    }
    unpacked(bytes).map(Some)
}

fn packed_shards(path: &Path, parts: &[Part]) -> Result<Vec<Shard>, DbError> {
    let raw = part(path, parts, RELEASES)?;
    let raw = raw.ok_or_else(|| DbError::Corrupt(format!("{}: names no releases", path.display())))?;
    decode(path, &raw)
}

/// Whether the downloaded pack `bytes` is whole: each part is the one that was packed and can be read, and each release
/// has its runs. Its first fault otherwise.
pub fn check(path: &Path, bytes: &[u8]) -> Result<(), DbError> {
    let Some(pack) = parts(path, bytes)? else {
        let raw = unpacked(bytes)?;
        return read_blobs(path, whole(path, &raw)?.1, "").map(drop);
    };
    let shards = packed_shards(path, &pack)?;
    current(&shards)?;
    for kernel in shards.iter().map(|s| s.version.kernel_date.as_str()).collect::<BTreeSet<_>>() {
        let raw = part(path, &pack, kernel)?;
        let raw = raw.ok_or_else(|| DbError::Corrupt(format!("{}: lacks the runs of {kernel}", path.display())))?;
        read_blobs(path, &raw, "")?;
    }
    Ok(())
}

fn packed<T: Serialize>(value: &T) -> Result<Vec<u8>, DbError> {
    let raw = postcard::to_allocvec(value).map_err(|e| DbError::Corrupt(e.to_string()))?;
    Ok(zstd::bulk::compress(&raw, ZSTD_LEVEL)?)
}

fn unpacked(bytes: &[u8]) -> Result<Vec<u8>, DbError> {
    zstd::stream::decode_all(bytes).map_err(|e| DbError::Corrupt(e.to_string()))
}

/// The parts of a pack. None for one of before the parts, which is compressed as a whole.
fn parts<'a>(path: &Path, bytes: &'a [u8]) -> Result<Option<Vec<Part<'a>>>, DbError> {
    const ZSTD: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];
    if bytes.starts_with(&ZSTD) {
        return Ok(None);
    }
    let named = postcard::take_from_bytes::<&str>(bytes).map_err(|e| unread(path, bytes, e))?.0;
    if named != EXTRACTOR {
        return Err(DbError::Stale(named.into()));
    }
    postcard::from_bytes::<Pack>(bytes).map(|pack| Some(pack.1)).map_err(|e| unread(path, bytes, e))
}

/// A layer of the database: `base` (fetched) or `local` (extracted here). It holds one `*.shard` for each release, the
/// blobs of each kernel's runs in `NAME.KERNEL.tlb`, and packs.
pub struct Layer(pub PathBuf);

impl Layer {
    fn files(&self, ending: &str) -> Vec<PathBuf> {
        let dir = std::fs::read_dir(&self.0).into_iter().flatten().flatten().map(|e| e.path());
        let mut paths: Vec<PathBuf> = dir.filter(|p| p.extension().is_some_and(|e| e == ending)).collect();
        paths.sort();
        paths
    }
    pub fn shards(&self) -> Result<Vec<Shard>, DbError> {
        let mut shards: Vec<Shard> = Vec::new();
        for path in self.files("shard") {
            shards.push(decode(&path, &raw(&path)?)?);
        }
        for path in self.files("tlp") {
            let bytes = std::fs::read(&path)?;
            match parts(&path, &bytes)? {
                Some(pack) => shards.extend(packed_shards(&path, &pack)?),
                None => shards.extend(whole(&path, &unpacked(&bytes)?)?.0),
            }
        }
        current(&shards)?;
        Ok(shards)
    }
    /// What it knows of the runs under `kernel`. The other kernels' blobs are not unpacked: those of all releases are
    /// gigabytes.
    pub fn blobs(&self, kernel: &str) -> Result<Blobs, DbError> {
        let mut all = Blobs::new();
        for path in self.files("tlp") {
            let bytes = std::fs::read(&path)?;
            match parts(&path, &bytes)? {
                Some(pack) => {
                    if let Some(raw) = part(&path, &pack, kernel)? {
                        join_all(&mut all, read_blobs(&path, &raw, kernel)?);
                    }
                }
                None => join_all(&mut all, read_blobs(&path, whole(&path, &unpacked(&bytes)?)?.1, kernel)?),
            }
        }
        for path in self.files("tlb") {
            let of = path.file_stem().and_then(|s| s.to_str()?.split_once('.'));
            if of.is_none_or(|(_, of)| of == kernel) {
                join_all(&mut all, read_blobs(&path, &raw(&path)?, kernel)?);
            }
        }
        Ok(all)
    }
    /// `found`, or nothing where another extractor wrote this layer. It is dropped then: its runs are made again, never
    /// misread.
    fn or_fresh<T: Default>(&self, found: Result<T, DbError>) -> Result<T, DbError> {
        match found {
            Err(DbError::Stale(by)) => {
                eprintln!("satex: {} was written by {by}: removed, its runs are made again", self.0.display());
                std::fs::remove_dir_all(&self.0)?;
                Ok(T::default())
            }
            other => other,
        }
    }
    pub fn shards_current(&self) -> Result<Vec<Shard>, DbError> {
        self.or_fresh(self.shards())
    }
    pub fn blobs_current(&self, kernel: &str) -> Result<Blobs, DbError> {
        self.or_fresh(self.blobs(kernel))
    }
    pub fn save_shard(&self, shard: &Shard) -> Result<PathBuf, DbError> {
        std::fs::create_dir_all(&self.0)?;
        let path = self.0.join(format!(
            "{}-{:016x}.shard",
            shard.version.year,
            crate::util::digest::bytes_hash(shard.version.id.as_bytes())
        ));
        save(&path, shard)?;
        Ok(path)
    }
    /// The probes that gave an answer, by installation ([`VersionInfo::id`]) and what they ran: one that settled
    /// nothing gives the same again.
    fn answered(&self) -> BTreeSet<(String, String)> {
        let path = self.0.join("answered.list");
        let kept = raw(&path).ok().filter(|raw| extractor_of(raw) == EXTRACTOR);
        kept.and_then(|raw| decode::<(String, _)>(&path, &raw).ok()).map(|(_, list)| list).unwrap_or_default()
    }
    fn save_answered(&self, answered: &BTreeSet<(String, String)>) -> Result<(), DbError> {
        save(&self.0.join("answered.list"), &(EXTRACTOR, answered))
    }
    fn blob_file(&self, kernel: &str) -> PathBuf {
        self.0.join(format!("blobs.{kernel}.tlb"))
    }
    pub fn save_blobs(&self, blobs: &Blobs) -> Result<(), DbError> {
        std::fs::create_dir_all(&self.0)?;
        let kernels: BTreeSet<&str> = blobs.keys().map(|(_, kernel)| kernel.as_str()).collect();
        for kernel in kernels {
            save(&self.blob_file(kernel), &(EXTRACTOR, sorted(blobs, kernel)))?;
        }
        Ok(())
    }
    /// Adds `blobs`, all of runs under `kernel`, and `answered` to what is there: other processes write the same files
    /// while this one runs, so what was read at its start is stale by now.
    pub fn merge(&self, kernel: &str, blobs: &Blobs, answered: &BTreeSet<(String, String)>) -> Result<(), DbError> {
        let _lock = lock(self.0.parent().unwrap_or(&self.0))?;
        let path = self.blob_file(kernel);
        let mut all = Blobs::new();
        if path.exists() {
            all.extend(raw(&path).and_then(|raw| read_blobs(&path, &raw, kernel)).unwrap_or_default());
        }
        join_all(&mut all, blobs.iter().map(|(key, blob)| (key.clone(), blob.clone())));
        self.save_blobs(&all)?;
        let mut list = self.answered();
        let known = list.len();
        list.extend(answered.iter().cloned());
        if list.len() > known {
            self.save_answered(&list)?;
        }
        Ok(())
    }
}

/// The blobs of `kernel` in a list with its extractor's name. Each is decoded on its own and the others are dropped at
/// once: a list of all releases takes gigabytes.
fn read_blobs(path: &Path, raw: &[u8], kernel: &str) -> Result<Blobs, DbError> {
    let extractor = extractor_of(raw);
    if extractor != EXTRACTOR {
        return Err(DbError::Stale(format!("{extractor} ({})", path.display())));
    }
    let damaged = |e: postcard::Error| unread(path, raw, e);
    let ((_, count), mut rest) = postcard::take_from_bytes::<(&str, usize)>(raw).map_err(damaged)?;
    let mut found = Blobs::new();
    for _ in 0..count {
        let (row, next): (((u64, &str), Blob), _) = postcard::take_from_bytes(rest).map_err(damaged)?;
        rest = next;
        let ((digest, of), blob) = row;
        if of == kernel {
            found.insert((digest, of.into()), blob);
        }
    }
    Ok(found)
}

/// A pack of before the parts: its shards, then the list of all blobs.
fn whole<'a>(path: &Path, raw: &'a [u8]) -> Result<(Vec<Shard>, &'a [u8]), DbError> {
    let (shards, blobs): (Vec<Shard>, _) = postcard::take_from_bytes(raw).map_err(|e| unread(path, raw, e))?;
    current(&shards)?;
    Ok((shards, blobs))
}

/// The write lock of the database directory `dir`, held until the file is dropped.
fn lock(dir: &Path) -> std::io::Result<std::fs::File> {
    std::fs::create_dir_all(dir)?;
    let file = crate::util::open_rw(&dir.join("lock"), true)?;
    file.lock()?;
    Ok(file)
}

/// Writes base and local layers of `dir` as one pack to `out`: one shard a year, and only the runs these ask for.
/// A year whose files did not change keeps the earlier shard, so unchanged facts are the same bytes.
pub fn pack(dir: &Path, out: &Path) -> Result<(), DbError> {
    let shards = load_shards(dir)?;
    let mut years: BTreeMap<super::Year, Shard> = BTreeMap::new();
    for s in shards {
        if years.get(&s.version.year).is_none_or(|old| !old.same_facts(&s)) {
            years.insert(s.version.year, s);
        }
    }
    let shards: Vec<Shard> = years.into_values().collect();
    let mut asked: BTreeMap<&str, std::collections::HashSet<u64>> = BTreeMap::new();
    for s in &shards {
        asked.entry(&s.version.kernel_date).or_default().extend(s.files.iter().map(|f| f.digest));
    }
    let mut found = vec![(RELEASES, packed(&shards)?)];
    for (kernel, files) in asked {
        let mut blobs = load_blobs(dir, kernel)?;
        blobs.retain(|(digest, _), _| files.contains(digest));
        found.push((kernel, packed(&(EXTRACTOR, sorted(&blobs, kernel)))?));
    }
    let listed = found.iter().map(|(name, bytes)| (*name, crate::util::digest::sha256(bytes), bytes.as_slice()));
    let pack: Pack = (EXTRACTOR, listed.collect());
    let bytes = postcard::to_allocvec(&pack).map_err(|e| DbError::Corrupt(e.to_string()))?;
    Ok(crate::util::write_atomic(out, &bytes)?)
}

/// The blobs of `kernel`, in key order.
fn sorted<'b>(blobs: &'b Blobs, kernel: &str) -> Vec<(&'b (u64, String), &'b Blob)> {
    let mut list: Vec<_> = blobs.iter().filter(|((_, of), _)| of == kernel).collect();
    list.sort_by(|a, b| a.0.cmp(b.0));
    list
}

/// The database directory of a cache: `<cache>/tlver`.
pub fn dir(cache: &Path) -> PathBuf {
    cache.join("tlver")
}

/// Joins the shards and blobs of `base` then `local` (a later shard of the
/// same release wins) into `<dir>/db.tlv`. `force` skips the sanity gate.
pub fn build_dir(dir: &Path, force: bool) -> Result<(Store, PathBuf), DbError> {
    // a slower build of older layers must not be written over a newer one
    let _lock = lock(dir)?;
    let store = build_layers(dir, force)?;
    let out = dir.join("db.tlv");
    crate::util::write_atomic(&out, &store.encode())?;
    Ok((store, out))
}

/// The database of the layers under `dir`, not written.
pub fn build_layers(dir: &Path, force: bool) -> Result<Store, DbError> {
    build(load_shards(dir)?, |kernel| load_blobs(dir, kernel), force)
}

/// The interval-encoded database of `shards`. Per release index `i`, a present file sets bit `i` of its package,
/// and a file run to its end under the release's kernel settles its names, reads and loads at `i`. A file the
/// release lacks settles them as absent. `blobs` gives those of one kernel, asked for when its release is joined: never
/// two releases' at once.
pub fn build(
    mut shards: Vec<Shard>,
    mut blobs: impl FnMut(&str) -> Result<Blobs, DbError>,
    force: bool,
) -> Result<Store, DbError> {
    // one shard a year, the last given
    shards.reverse();
    shards.sort_by_key(|s| s.version.year);
    shards.dedup_by_key(|s| s.version.year);
    if shards.len() > MAX_RELEASES {
        return Err(DbError::Corrupt(format!("{} releases, at most {MAX_RELEASES}", shards.len())));
    }
    if !force {
        shards = gate(shards);
    }
    let all = VerSet::all(shards.len());
    let mut store = Store::new(Vec::new());
    let mut packages: BTreeMap<String, PackageFact> = BTreeMap::new();
    // per path: releases shipping it, releases whose run settled it, its newest package
    let mut paths: HashMap<&str, (VerSet, VerSet, &str)> = HashMap::new();
    // what each file did, with the releases it did it in; ordered, so a database is the same bytes every build
    let mut words: std::collections::HashSet<Arc<str>> = Default::default();
    let mut word = |said: &str| match words.get(said) {
        Some(known) => known.clone(),
        None => {
            let new: Arc<str> = said.into();
            words.insert(new.clone());
            new
        }
    };
    let mut names: BTreeMap<(Arc<str>, &str, NameKind, Flags), VerSet> = BTreeMap::new();
    let mut reads: BTreeMap<(Arc<str>, &str, u8), VerSet> = BTreeMap::new();
    let mut loads: BTreeMap<(&str, Arc<str>), VerSet> = BTreeMap::new();
    let mut runs = Vec::new();
    for (i, shard) in shards.iter().enumerate() {
        store.versions.push(shard.version.clone());
        let mut r = Runs::default();
        let blobs = blobs(&shard.version.kernel_date)?;
        for f in &shard.files {
            let base = f.path.rsplit('/').next().unwrap_or(&f.path);
            let p = packages.entry(base.to_string()).or_default();
            p.presence.present = p.presence.present.with(i);
            let (date, ver) = f.ident.clone().unwrap_or_default();
            if p.idents.last().is_none_or(|(_, d, v)| (d, v) != (&date, &ver)) {
                p.idents.push((shard.version.year, date, ver));
            }
            if p.releases.last().map_or(!f.releases.is_empty(), |(_, r)| *r != f.releases) {
                p.releases.push((shard.version.year, f.releases.clone()));
            }
            let at = paths.entry(f.path.as_str()).or_default();
            at.0 = at.0.with(i);
            at.2 = &f.package;
            let Some(blob) = blobs.get(&(f.digest, shard.version.kernel_date.clone())) else {
                match runnable(&f.path) {
                    true => r.unrun += 1,
                    false => r.unread += 1,
                }
                continue;
            };
            let mut id = || store.file(Provider { file: f.path.clone(), package: f.package.clone() });
            match &blob.status {
                Status::Ok => {
                    at.1 = at.1.with(i);
                    r.settled += 1;
                }
                Status::Partial(why) => r.partial.push((id(), why.clone())),
                Status::Failed(why) => r.failed.push((id(), why.clone())),
            }
            let path = f.path.as_str();
            for (name, kind, flags) in &blob.names {
                let set = names.entry((word(name), path, *kind, *flags)).or_default();
                *set = set.with(i);
            }
            for (name, bits) in &blob.reads {
                let set = reads.entry((word(name), path, *bits)).or_default();
                *set = set.with(i);
            }
            for loaded in &blob.loads {
                let set = loads.entry((path, word(loaded))).or_default();
                *set = set.with(i);
            }
        }
        runs.push(r);
    }
    // TeX finds a file by its name, wherever a release keeps it (`oberdiek/aliascnt.sty`, later
    // `aliascnt/`): the releases shipping a file of this name whose run did not settle it
    let mut open: HashMap<&str, VerSet> = HashMap::new();
    for (path, (shipped, settled, _)) in &paths {
        let at = open.entry(file_name(path)).or_default();
        *at = at.or(shipped.and(settled.not_in(all)));
    }
    // a file's row is known where its run settled, where no file of its name is left unsettled, and where seen; an engine is in
    // the trees that copied it out, so a tree without it says nothing; a name a macro defines on a later call
    // (`NameKind::Inner`) is seen where it is, never settled absent
    let presence = |path: &str, present: VerSet, inner: bool| {
        let (shipped, settled, _) = paths.get(path).copied().unwrap_or_default();
        let gone = if path.starts_with(ENGINES) {
            VerSet::default()
        } else {
            shipped.not_in(all).and(open.get(file_name(path)).copied().unwrap_or_default().not_in(all))
        };
        let settled = if inner { VerSet::default() } else { settled };
        Presence { present, known: settled.or(gone).or(present) }
    };
    let provider = |path: &str| {
        let package = paths.get(path).map_or("", |p| p.2);
        Provider { file: path.into(), package: package.into() }
    };
    for ((name, path, kind, flags), present) in names {
        store.add(&name, provider(path), kind, flags, presence(path, present, kind == NameKind::Inner));
    }
    for ((name, path, bits), present) in reads {
        store.add_read(&name, provider(path), bits, presence(path, present, false));
    }
    for ((by, loaded), present) in loads {
        store.add_load(by, provider(&loaded), presence(by, present, false));
    }
    for p in packages.values_mut() {
        p.presence.known = all;
    }
    store.packages = packages.into_iter().collect();
    store.runs = runs;
    Ok(store)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// What `extract` runs alone: packages and classes.
fn runnable(path: &str) -> bool {
    path.is_load_file()
}

/// Joins a package and a file of its own the package reads on request, as one probe (`tcolorbox.sty>tcbtheorems.code.tex`).
pub const COMPANION: char = '>';

/// The files of a TeX Live package that its runs did not read, each with the package's own `.sty` (named
/// like the TeX Live package) to read it after: libraries (`tcbtheorems.code.tex`), the files of options
/// (`blx-mcite.def`), languages (`english.lbx`) and modules (`phy-ab.braket.sty`). A name they define is seen in the releases that have
/// them, not unknown.
pub fn companions(
    files: &[FileRow],
    wanted: &dyn Fn(&str) -> bool,
    read: &dyn Fn(&str) -> bool,
) -> Vec<(Option<String>, String)> {
    let base = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
    let owners: HashMap<&str, String> = files
        .iter()
        .filter(|f| f.path.is_package_file() && !f.package.is_empty() && base(&f.path) == package_file(&f.package))
        .filter(|f| wanted(&base(&f.path)))
        .map(|f| (f.package.as_str(), base(&f.path)))
        .collect();
    let mut out: Vec<(Option<String>, String)> = files
        .iter()
        .filter(|f| f.path.starts_with("tex/latex/") || f.path.starts_with("tex/generic/"))
        .filter(|f| f.source && !read(&f.path))
        .filter_map(|f| {
            let owner = owners.get(f.package.as_str()).filter(|o| **o != base(&f.path))?;
            Some((Some(format!("{owner}{COMPANION}{}", base(&f.path))), f.path.clone()))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// A release with under half the files of its predecessor came from a broken or partial tree: it would claim
/// every missing file removed. It is left out (unknown) and named. Few settled runs need no gate: an unsettled run claims no absence.
fn gate(shards: Vec<Shard>) -> Vec<Shard> {
    let mut kept: Vec<Shard> = Vec::new();
    for s in shards {
        match kept.last() {
            Some(last) if 2 * s.files.len() < last.files.len() => eprintln!(
                "satex: TeX Live {} left out: {} files, {} has {} (a partial tree? --force takes it)",
                s.version.year,
                s.files.len(),
                last.version.year,
                last.files.len()
            ),
            _ => kept.push(s),
        }
    }
    kept
}

/// The format's file: the provider of every name the kernel run defines without a site of its own.
pub const KERNEL: &str = "tex/latex/base/latex.ltx";

/// Plain TeX's, run as its own probe: a plain document reads no LaTeX file.
pub const PLAIN: &str = "tex/plain/base/plain.tex";

/// Bytes at a file's start searched for its `\Provides…` line.
const IDENT_WINDOW: usize = 16 * 1024;

/// Below `texmf-dist`, where TeX, BibTeX and MakeIndex find files by name. Every file counts, whatever its ending.
const FOLDERS: [&str; 3] = ["tex", "bibtex", "makeindex"];

/// Whether `bytes` are TeX input by their content: text that opens with a comment or a command. Endings do not say
/// (`.ldf`, `.lbx`, `.dict`, `.fontspec`). PostScript and PDF open with `%` too.
fn source(bytes: &[u8]) -> bool {
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes).trim_ascii_start();
    matches!(text.first(), Some(b'%' | b'\\'))
        && !["%!", "%PDF"].iter().any(|m| text.starts_with(m.as_bytes()))
        && !bytes.contains(&0)
}

/// The release an installation is (`/usr/local/texlive/2025`, holding
/// `texmf-dist` and `tlpkg`): year, kernel date and every input file.
pub fn walk(root: &Path, id: &str) -> Result<Shard, DbError> {
    let dist = root.join("texmf-dist");
    // Without TFM files every font is missing, and the 2022 to 2024 kernels end early: expl3 keeps
    // its integer arrays in `\fontdimen`s of cmr10 (l3intarray).
    if !dist.join("fonts/tfm").is_dir() {
        return Err(DbError::Corrupt(format!(
            "{}: no texmf-dist/fonts/tfm, a run needs the fonts' metrics",
            root.display()
        )));
    }
    let year = crate::caches::distribution::released(&dist)
        .or_else(|| root.components().rev().find_map(|c| crate::caches::distribution::year(c.as_os_str().to_str()?)))
        .ok_or_else(|| DbError::Corrupt(format!("{}: no TeX Live year", root.display())))?;
    // The kernel's date keys the shard: an unreadable `latex.ltx` or a missing date would key every such tree alike.
    let ltx = dist.join(KERNEL);
    let latex = std::fs::read_to_string(&ltx).map_err(|e| DbError::Corrupt(format!("{}: {e}", ltx.display())))?;
    let (version, patch) = crate::caches::distribution::kernel_version(&latex)
        .ok_or_else(|| DbError::Corrupt(format!("{}: no \\fmtversion", ltx.display())))?;
    let kernel_date = version.replace('/', "-");
    let release = format!("{kernel_date} patch level {patch}");
    let owners: HashMap<String, String> = PackageList::of(root)
        .map(|list| list.read())
        .unwrap_or_default()
        .into_iter()
        .flat_map(|p| p.files.into_iter().filter_map(move |f| Some((f.path.in_tree()?.to_string(), p.name.clone()))))
        .collect();
    let mut files = Vec::new();
    for entry in FOLDERS.iter().flat_map(|f| walkdir::WalkDir::new(dist.join(f))).flatten() {
        let path = entry.path();
        if !entry.file_type().is_file() {
            continue;
        }
        let bytes = std::fs::read(path)?;
        let rel = path.strip_prefix(&dist).unwrap_or(path).to_string_lossy().replace('\\', "/");
        let package = owners.get(&rel).cloned().unwrap_or_default();
        let source = path.extension().is_some_and(|e| e == "tex") || source(&bytes);
        let text = String::from_utf8_lossy(if source { &bytes } else { &[] });
        let code = code(&text);
        let ident = ident(&code[..code.floor_char_boundary(IDENT_WINDOW)]);
        let releases = releases(&code);
        files.push(FileRow {
            path: rel,
            package,
            digest: crate::util::digest::bytes_hash(&bytes),
            ident,
            releases,
            source,
        });
    }
    for (engine, binary) in engines(root) {
        let digest = crate::util::digest::bytes_hash(&std::fs::read(&binary)?);
        let path = format!("{ENGINES}{}", engine.as_str());
        files.push(FileRow { path, digest, ..FileRow::default() });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let version = VersionInfo { year: year as u16, id: id.to_string(), kernel_date, release };
    Ok(Shard { extractor: EXTRACTOR.into(), version, files })
}

/// `text` without its comments, which show commands and run none.
fn code(text: &str) -> String {
    text.lines().map(crate::engine::tex::uncommented).collect::<Vec<_>>().join("\n")
}

/// The date and version of a file's identification, as written:
/// `\ProvidesPackage{x}[2020/01/01 v1.2 text]` or `\ProvidesExplPackage{x}{date}{version}{text}`,
/// either possibly across `%`-ended lines. A date given by a macro is none.
pub fn ident(text: &str) -> Option<(String, String)> {
    let text = code(text);
    text.match_indices("\\Provides").find_map(|(at, word)| identification(&text[at + word.len()..]))
}

/// [`ident`] of one `\Provides`, `rest` following that word.
fn identification(rest: &str) -> Option<(String, String)> {
    // lines an identification may span
    const HEADER_LINES: usize = 6;
    let (word, rest) = rest.split_at(rest.find(|c: char| !c.is_ascii_alphabetic())?);
    let flat: String = rest.lines().take(HEADER_LINES).map(str::trim).collect::<Vec<_>>().join(" ");
    let (names, after) = groups(&flat, '{', '}');
    let date = |w: &str| w.len() >= 8 && w.get(..4).is_some_and(|y| y.chars().all(|c| c.is_ascii_digit()));
    if word.starts_with("Expl") {
        return names.get(1).filter(|d| date(d)).map(|d| (d.clone(), names.get(2).cloned().unwrap_or_default()));
    }
    let (opt, _) = groups(after, '[', ']');
    let mut words = opt.first()?.split_whitespace();
    let d = words.next().filter(|w| date(w))?;
    Some((d.to_string(), words.next().unwrap_or_default().to_string()))
}

/// The release names of a file's `\DeclareRelease{name}{date}{file}` and `\DeclareCurrentRelease{name}{date}`
/// lines, which `\usepackage{p}[=name]` may ask for. An empty name only marks a date, but says the file declares releases.
pub fn releases(text: &str) -> Vec<String> {
    let mut out: Vec<String> = ["\\DeclareRelease", "\\DeclareCurrentRelease"]
        .iter()
        .flat_map(|cs| text.match_indices(cs).map(move |(at, _)| &text[at + cs.len()..]))
        .filter(|rest| rest.starts_with(['{', ' ']))
        .filter_map(|rest| groups(rest.lines().next()?, '{', '}').0.into_iter().next())
        .filter(|name| !name.contains('#'))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The engine binaries of an installation (`bin/<platform>/pdftex`), as the probes run them.
fn engines(root: &Path) -> Vec<(crate::project::config::Engine, PathBuf)> {
    let platforms: Vec<PathBuf> =
        std::fs::read_dir(root.join("bin")).into_iter().flatten().flatten().map(|e| e.path()).collect();
    crate::project::config::Engine::latex_choices()
        .filter_map(|e| Some((e, platforms.iter().map(|p| p.join(e.as_str())).find(|b| b.is_file())?)))
        .collect()
}

/// The `open`…`close` groups at the start of `s`, and what follows them.
fn groups(mut s: &str, open: char, close: char) -> (Vec<String>, &str) {
    let mut out = Vec::new();
    while let Some(r) = s.trim_start().strip_prefix(open) {
        let Some(end) = r.find(close) else { break };
        out.push(r[..end].trim().to_string());
        s = &r[end + 1..];
    }
    (out, s)
}

/// The kind of a meaning, none for an undefined name or one `\csname` left `\relax`.
fn kind(name: &str, m: &crate::engine::tex::Meaning) -> Option<NameKind> {
    use crate::engine::builtins::Primitive;
    use crate::engine::tex::{Meaning, RegKind};
    Some(match m {
        Meaning::Undefined => return None,
        Meaning::Primitive(Primitive::Relax) if name != "relax" => return None,
        Meaning::Primitive(_) => NameKind::Primitive,
        Meaning::Macro(_) if name.contains(':') => NameKind::L3,
        Meaning::Macro(_) => NameKind::Macro,
        Meaning::Register(RegKind::Count, _) => NameKind::Count,
        Meaning::Register(RegKind::Dimen, _) => NameKind::Dimen,
        Meaning::Register(RegKind::Box, _) => NameKind::Box,
        _ => NameKind::Other,
    })
}

/// The line that runs `file` (a `.sty` or `.cls` base name, or `plain.tex`; none: the kernel and article).
fn document(file: Option<&str>) -> String {
    // a file of a package that the package reads at the document's request (`\\tcbuselibrary`, an option):
    // read after the package as such a request reads it
    if let Some((package, input)) = file.and_then(|f| f.split_once(COMPANION)) {
        let p = package.package_stem().unwrap_or(package);
        return format!(
            "\\documentclass{{article}}\\usepackage{{{p}}}\\makeatletter\\input{{{input}}}\\makeatother\\begin{{document}}\\gdef\\satextlvend{{}}\\end{{document}}\n"
        );
    }
    let (class, package) = match file.and_then(|f| f.rsplit_once('.')) {
        Some((_, "tex")) => return "\\gdef\\satextlvend{}\\bye\n".into(),
        Some((c, CLS)) => (c, String::new()),
        Some((p, _)) => ("article", format!("\\usepackage{{{p}}}")),
        None => ("article", String::new()),
    };
    format!("\\documentclass{{{class}}}{package}\\begin{{document}}\\gdef\\satextlvend{{}}\\end{{document}}\n")
}

/// The names a macro's text defines with `\def` or `\let` when it runs: `\draw` by `tikzpicture`'s start.
fn inner(a: &crate::Analysis, body: &[crate::engine::tex::Token]) -> Vec<String> {
    use crate::engine::builtins::Primitive as P;
    use crate::engine::tex::{Meaning, Tok};
    let defines = |t: &Tok| match t {
        Tok::Cs(s) => {
            matches!(a.env.peek(s.0).map(|b| &b.meaning), Some(Meaning::Primitive(P::Def { .. } | P::Let { .. })))
        }
        _ => false,
    };
    body.windows(2)
        .filter(|w| defines(&w[0].tok))
        .filter_map(|w| match w[1].tok {
            Tok::Cs(s) => Some(a.interner.name(s).to_string()),
            _ => None,
        })
        .collect()
}

/// Adds `name` to `file`'s blob in `out`.
fn note(out: &mut BTreeMap<String, Blob>, file: String, status: &Status, name: &str, kind: NameKind) {
    Blob::at(out, file, status).names.push((name.to_string(), kind, Flags::default()));
}

/// Runs `file` (none: the kernel) on the installation `root`: what each file read did, by path below `texmf-dist`.
/// The probed file also provides every name the files it loaded define, as they are split up in that release
/// (`babel.sty` loads `babel.def`). A run that stopped early, or read no complete kernel, settles nothing.
pub fn probe(root: &Path, file: Option<&str>) -> Vec<(String, Blob)> {
    probe_in(&[root.join("texmf-dist")], file)
}

/// [`probe`] over the trees `dists`, searched in order; paths are below the tree holding the file.
pub fn probe_in(dists: &[PathBuf], file: Option<&str>) -> Vec<(String, Blob)> {
    let mut cfg = crate::Config::default();
    cfg.texmf.roots = dists.to_vec();
    (cfg.texmf.kpsewhich, cfg.texmf.fallback) = (false, false);
    // a kernel read from these trees alone is not the one documents use
    cfg.cache.dir =
        crate::caches::format::enabled_cache_dir(&cfg).map(|cache| cache.join(crate::caches::format::PROBED));
    let plain = file.is_some_and(|f| f.ends_with(".tex") && !f.contains(COMPANION));
    if plain {
        cfg.kernel = Some(crate::plugins::Kernel::Plain);
    }
    let a = crate::Machine::analyze(&document(file), None, &cfg);
    let ended = a.env.peek(a.interner.lookup("satextlvend").map_or(u32::MAX, |s| s.0)).is_some();
    // the end alone does not say the file was read: a budget or a fault may have left code out on the way there
    let skipped = a.facts.diagnostics.iter().find(|d| d.code.meaning().left_out);
    let status = match (ended, a.format.as_ref().is_none_or(|f| f.complete()), skipped) {
        (true, true, None) => Status::Ok,
        (false, ..) => Status::Partial("the run stopped before the document's end".into()),
        (_, false, _) => Status::Partial("the kernel was read in part".into()),
        (.., Some(d)) => Status::Partial(format!("code left out: {}", d.code)),
    };
    let rel = |id: usize| {
        let p = Path::new(&a.files.get(id)?.path);
        let p = dists.iter().find_map(|d| p.strip_prefix(d).ok())?.to_string_lossy().replace('\\', "/");
        Some(p)
    };
    let mut out: BTreeMap<String, Blob> = BTreeMap::new();
    for id in 0..a.files.len() {
        if let Some(p) = rel(id) {
            out.insert(p, Blob::new(status.clone()));
        }
    }
    // `\ProcessOptions` relaxes every `\ds@opt` it ran, so options come from their definitions, not the end state
    let mut options = std::collections::HashSet::new();
    for d in a.facts.defs.iter().filter(|d| d.tag == "option") {
        let Some(f) = rel(d.span.file as usize) else { continue };
        note(&mut out, f.clone(), &status, a.interner.name(d.name), NameKind::Option);
        options.insert((d.name, f));
    }
    for l in &a.facts.loads {
        if let (Some(by), Some(loaded)) = (rel(l.span.file as usize), l.file.and_then(|f| rel(f as usize))) {
            Blob::at(&mut out, by, &status).loads.push(loaded);
        }
    }
    // the format's own names have no site: the kernel's (or plain's) run provides them
    let format = match file {
        None => Some(KERNEL),
        Some(_) if plain => Some(PLAIN),
        Some(_) => None,
    };
    // the probed file and what it loaded: the files opened since (the class before it is none of its)
    let probed = file.filter(|_| !plain).map(|f| f.split_once(COMPANION).map_or(f, |(_, input)| input)).and_then(|f| {
        (0..a.files.len()).find_map(|id| rel(id).filter(|p| p.rsplit('/').next() == Some(f)).map(|p| (id, p)))
    });
    let engine = crate::engine::builtins::primitive_names(a.plugins.engine);
    for slot in 0..a.env.slots.len() as u32 {
        let Some(b) = a.env.peek(slot) else { continue };
        let sym = crate::engine::tex::Sym(slot);
        let name = a.interner.name(sym);
        // satex's own names (a register addressed by number, markers): no file defines them
        if name.starts_with(crate::analysis::machine::REGISTER_PREFIX) {
            continue;
        }
        let Some(kind) = kind(name, &b.meaning) else { continue };
        // a primitive under its own name is the engine's ([`ENGINES`]), whatever format holds it
        if let crate::engine::tex::Meaning::Primitive(p) = &b.meaning
            && engine.get(name) == Some(p)
        {
            continue;
        }
        let ids: Vec<usize> = b.defs.iter().filter_map(|d| Some(a.graph.vertex(d.site)?.span.file as usize)).collect();
        let loaded = probed.as_ref().is_some_and(|(at, _)| !ids.is_empty() && ids.iter().all(|id| id >= at));
        let files: Vec<String> = ids.into_iter().filter_map(rel).collect();
        let mut files = match (files.is_empty(), format) {
            (true, Some(f)) => vec![f.to_string()],
            _ => files,
        };
        if let crate::engine::tex::Meaning::Macro(d) = &b.meaning {
            for inner in inner(&a, &d.replacement_text) {
                for f in &files {
                    note(&mut out, f.clone(), &status, &inner, NameKind::Inner);
                }
            }
        }
        files.extend(probed.as_ref().filter(|_| loaded && !files.is_empty()).map(|(_, p)| p.clone()));
        for f in files {
            if !options.contains(&(sym, f.clone())) {
                note(&mut out, f, &status, name, kind);
            }
        }
    }
    // what the load defined and then undid (`\let\x\relax` after use): seen, by its site
    for d in a.facts.defs.iter().filter(|d| d.mac.is_some() && d.tag != "option") {
        let name = a.interner.name(d.name);
        if a.env.peek(d.name.0).is_some_and(|b| kind(name, &b.meaning).is_some()) {
            continue;
        }
        let loaded = probed.as_ref().is_some_and(|(at, _)| d.span.file as usize >= *at);
        let files =
            rel(d.span.file as usize).into_iter().chain(probed.as_ref().filter(|_| loaded).map(|(_, p)| p.clone()));
        for f in files {
            note(&mut out, f, &status, name, NameKind::Macro);
        }
    }
    out.values_mut().for_each(Blob::tidy);
    out.into_iter().collect()
}

/// What each engine binary of `root` has of satex's primitive catalog, as blobs of its [`ENGINES`] row.
pub fn probe_engines(root: &Path) -> Vec<(String, Blob)> {
    engines(root)
        .into_iter()
        .map(|(engine, binary)| {
            let blob = match crate::engine::builtins::engine_primitives(engine, &binary) {
                Some(names) => Blob {
                    names: names.into_iter().map(|n| (n, NameKind::Primitive, Flags::default())).collect(),
                    ..Blob::new(Status::Ok)
                },
                None => Blob::new(Status::Failed("the engine gave no answer".into())),
            };
            (format!("{ENGINES}{}", engine.as_str()), blob)
        })
        .collect()
}

/// The part of `parts` that runs the file with the base name `base`: that of its stem, so a class and the companions
/// read after a package fall to the machine that ran the package.
pub fn part_of(base: &str, parts: usize) -> usize {
    let stem = base.split('.').next().unwrap_or(base);
    crate::util::digest::bytes_hash(stem.as_bytes()) as usize % parts.max(1)
}

/// What `extract` is asked: the installation, the database directory
/// (`<cache>/tlver`), parallel runs and each run's time limit; `only` the base
/// names to run (empty: every `.sty`/`.cls`), `files_only` no runs at all.
pub struct Extract {
    pub root: PathBuf,
    pub out: PathBuf,
    pub id: String,
    pub jobs: usize,
    pub timeout: std::time::Duration,
    pub only: Vec<String>,
    pub files_only: bool,
    /// Run again what gave an answer that settled nothing (asked for by hand; on demand it is run once).
    pub again: bool,
    /// Only files no layer has an answer for, though it be a partial one: an update pays for what is new.
    pub unseen: bool,
    /// Which of how many parts of the release's packages to run, so that machines share one.
    pub part: (usize, usize),
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub year: u16,
    pub files: usize,
    pub ran: usize,
    pub reused: usize,
    pub failed: Vec<(String, String)>,
    /// Whether the local layer was written: something ran, or the release was walked.
    pub wrote: bool,
    pub seconds: f64,
}

/// An installation's snapshot name: its path and its package database's time, which
/// `tlmgr update` changes.
pub fn tree_id(root: &Path) -> String {
    let stamp = PackageList::of(root).and_then(|list| std::fs::metadata(list.file).and_then(|m| m.modified()).ok());
    let stamp = stamp.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    format!("{}@{stamp}", root.display())
}

/// Probes run at once on demand.
const ON_DEMAND_JOBS: usize = 4;

/// A probe running longer is stopped and its file recorded as failed.
const RUN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// On demand: runs those of `packages` (`tikz`, `beamer.cls`) of the installation
/// `root` that no layer has run yet, then rebuilds `<cache>/tlver/db.tlv`. What was
/// never run stays unknown, so a lint may ask before or after.
pub fn on_demand(cache: &Path, root: &Path, packages: &[String]) -> Result<Report, DbError> {
    let out = dir(cache);
    let e = Extract {
        root: root.to_path_buf(),
        out: out.clone(),
        id: tree_id(root),
        jobs: ON_DEMAND_JOBS,
        timeout: RUN_TIMEOUT,
        only: packages.to_vec(),
        files_only: false,
        again: false,
        unseen: false,
        part: (0, 1),
    };
    let report = extract(&e)?;
    if report.wrote || !built(&out) {
        build_dir(&out, false)?;
    }
    Ok(report)
}

/// Whether `<dir>/db.tlv` opens and is newer than each layer and its files.
fn built(dir: &Path) -> bool {
    let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let db = dir.join("db.tlv");
    let Some(made) = time(&db) else { return false };
    let layers = ["base", "local"].map(|l| dir.join(l));
    let files = layers.iter().filter_map(|l| std::fs::read_dir(l).ok()).flatten().flatten().map(|e| e.path());
    files.chain(layers.iter().cloned()).filter_map(|p| time(&p)).all(|t| t < made)
        && std::fs::read(&db).is_ok_and(|bytes| super::Db::open(bytes).is_ok())
}

/// Bytes that are free when one more probe starts beside others.
const SPARE_MEMORY: u64 = 4 << 30;

/// Runs one probe as a child process (`satex cache tlver probe`): a run that
/// crashes or overruns costs only its own file. One that `room` ends is made again.
fn child(
    root: &Path,
    file: Option<&str>,
    timeout: std::time::Duration,
    room: &Room,
) -> Result<Vec<(String, Blob)>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["cache", "tlver", "probe", "--root"])
        .arg(root)
        .args(file.map(|f| ["--package", f]).into_iter().flatten());
    let out = loop {
        let turn = room.start();
        let end = std::time::Instant::now() + timeout;
        let crowded = std::cell::Cell::new(false);
        let stop = || {
            crowded.set(turn.gives_way());
            let late = crowded.get() || std::time::Instant::now() > end;
            late.then(|| format!("over {} s", timeout.as_secs()))
        };
        let out = crate::util::process::output_unless(&mut cmd, stop);
        if !crowded.get() {
            break out.map_err(|e| e.to_string())?;
        }
    };
    if !out.status.success() {
        return Err(format!("exit {:?}", out.status.code()));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}

/// A file's blob joined with another run's: rows seen in either; settled if
/// either run reached its end.
fn join(old: &mut Blob, new: Blob) {
    old.names.extend(new.names);
    old.reads.extend(new.reads);
    old.loads.extend(new.loads);
    old.tidy();
    if new.status == Status::Ok || matches!(old.status, Status::Failed(_)) {
        old.status = new.status;
    }
}

/// Extracts one release into the `local` layer and rebuilds the database.
/// Files whose bytes already ran under this kernel are not run again.
pub fn extract(e: &Extract) -> Result<Report, DbError> {
    let start = std::time::Instant::now();
    let local = Layer(e.out.join("local"));
    let lock_held = lock(&e.out)?;
    let shards = local.shards_current()?;
    drop(lock_held);
    // a release already walked under this id is not walked again: on demand runs only the files asked
    let (shard, walked) = match shards.into_iter().find(|s| s.version.id == e.id) {
        Some(s) => (s, false),
        None => (walk(&e.root, &e.id)?, true),
    };
    // First, so a stopped extraction's runs belong to a release: what did not run is unknown.
    if walked && !e.files_only {
        local.save_shard(&shard)?;
    }
    let mut answered = local.answered();
    let asked = |file: Option<&str>| (e.id.clone(), file.unwrap_or_default().to_string());
    let kernel = shard.version.kernel_date.clone();
    let digest: HashMap<&str, u64> = shard.files.iter().map(|f| (f.path.as_str(), f.digest)).collect();
    let lock_held = lock(&e.out)?;
    let earlier: HashMap<u64, Status> =
        load_blobs(&e.out, &kernel)?.into_iter().map(|((digest, _), blob)| (digest, blob.status)).collect();
    drop(lock_held);
    // only what the runs of this extraction find: each save adds it to the layer
    let mut blobs = Blobs::new();
    let status = |path: &str, blobs: &Blobs| {
        let key = (*digest.get(path)?, kernel.clone());
        let before = earlier.get(&key.0);
        before.filter(|s| **s == Status::Ok).or(blobs.get(&key).map(|b| &b.status)).or(before).cloned()
    };
    let settled = |path: &str, blobs: &Blobs| status(path, blobs) == Some(Status::Ok);
    let in_part = |base: &str| part_of(base, e.part.1) == e.part.0;
    let mut todo: Vec<(Option<String>, String)> = vec![(None, KERNEL.into())];
    if digest.contains_key(PLAIN) {
        todo.push((Some("plain.tex".into()), PLAIN.into()));
    }
    if !e.files_only {
        for f in &shard.files {
            let base = f.path.rsplit('/').next().unwrap_or(&f.path);
            if runnable(&f.path)
                && in_part(base)
                && (e.only.is_empty()
                    || e.only.iter().any(|o| o == base || o.split('.').next() == base.split('.').next()))
            {
                todo.push((Some(base.to_string()), f.path.clone()));
            }
        }
        // one run per base name: kpathsea finds one of them
        todo.sort_by(|a, b| a.0.cmp(&b.0));
        todo.dedup_by(|a, b| a.0 == b.0);
    }
    let mut report = Report { year: shard.version.year, files: shard.files.len(), ..Report::default() };
    let before = todo.len();
    let seen = |path: &str, blobs: &Blobs| status(path, blobs).is_some_and(|s| !matches!(s, Status::Failed(_)));
    let open = |file: Option<&str>, path: &str, blobs: &Blobs, answered: &BTreeSet<_>| match e.unseen {
        true => !seen(path, blobs),
        false => !settled(path, blobs) && (e.again || !answered.contains(&asked(file))),
    };
    todo.retain(|(file, path)| open(file.as_deref(), path, &blobs, &answered));
    report.reused = before - todo.len();
    let add = |blobs: &mut Blobs, (path, blob): (String, Blob)| {
        if let Some(d) = digest.get(path.as_str()) {
            join_all(blobs, [((*d, kernel.clone()), blob)]);
        }
    };
    let room = Room::new(SPARE_MEMORY);
    let run = |(file, path): (Option<String>, String)| {
        let found = child(&e.root, file.as_deref(), e.timeout, &room);
        (file, path, found)
    };
    let run_all =
        |todo: Vec<(Option<String>, String)>, blobs: &mut Blobs, answered: &mut BTreeSet<_>, report: &mut Report| {
            let total = todo.len();
            let (tx, rx) = std::sync::mpsc::channel();
            // the kernel first, alone: it builds the format cache every later run reads
            let mut queue: std::collections::VecDeque<_> = todo.into_iter().collect();
            if queue.front().is_some_and(|(file, _)| file.is_none()) {
                tx.send(run(queue.pop_front().expect("a front"))).ok();
            }
            let queue = std::sync::Mutex::new(queue);
            std::thread::scope(|s| {
                for _ in 0..e.jobs.max(1) {
                    let tx = tx.clone();
                    let queue = &queue;
                    s.spawn(move || {
                        for job in std::iter::from_fn(|| crate::util::lock(queue).pop_front()) {
                            if tx.send(run(job)).is_err() {
                                break;
                            }
                        }
                    });
                }
                // runs between saves, so a stopped extraction keeps most of its work
                const CHECKPOINT_EVERY: usize = 100;
                drop(tx);
                for (n, (file, path, result)) in rx.iter().enumerate() {
                    report.ran += 1;
                    match result {
                        // Not one the clock or a crash ended: that says nothing of the next.
                        Ok(found) => {
                            answered.insert(asked(file.as_deref()));
                            found.into_iter().for_each(|f| add(blobs, f));
                        }
                        Err(why) => {
                            add(blobs, (path.clone(), Blob::new(Status::Failed(why.clone()))));
                            report.failed.push((path, why));
                        }
                    }
                    if (n + 1).is_multiple_of(CHECKPOINT_EVERY) {
                        local.merge(&kernel, blobs, answered).ok();
                        eprintln!("tlver {}: {} of {total} run", shard.version.year, n + 1);
                    }
                }
            });
        };
    run_all(todo, &mut blobs, &mut answered, &mut report);
    if !e.files_only {
        let wanted = |base: &str| in_part(base) && (e.only.is_empty() || e.only.iter().any(|o| o == base));
        let mut more = companions(&shard.files, &wanted, &|p| settled(p, &blobs));
        more.retain(|(file, path)| open(file.as_deref(), path, &blobs, &answered));
        run_all(more, &mut blobs, &mut answered, &mut report);
    }
    let engine = |f: &FileRow| f.path.starts_with(ENGINES) && open(Some(ENGINES), &f.path, &blobs, &answered);
    let engines = shard.files.iter().any(engine);
    if engines {
        probe_engines(&e.root).into_iter().for_each(|f| add(&mut blobs, f));
        answered.insert(asked(Some(ENGINES)));
    }
    report.wrote = walked || engines || report.ran > 0;
    if report.wrote {
        local.merge(&kernel, &blobs, &answered)?;
        local.save_shard(&shard)?;
    }
    report.seconds = start.elapsed().as_secs_f64();
    Ok(report)
}
