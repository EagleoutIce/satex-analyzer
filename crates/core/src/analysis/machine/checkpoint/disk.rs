//! Checkpoints on disk: a CLI run resumes from the last run's states, as an editor's does.
//!
//! One file per document and settings, in the cache directory, rewritten after each build.
//! It holds the last run's checkpoints, its end and what they depend on (the read log, the
//! texts). The next process reads it and resumes as [`Checkpoints::analyze`] would in the
//! same process: from the last checkpoint whose reads still hold. Values the checkpoints
//! share are written once ([`crate::fixed::shared`]). All such files together stay within
//! `limits.checkpoint_disk`: the least recently used go first.

use super::{Checkpoint, Checkpoints, Machine};
use crate::analysis::machine::ClockUse;
use crate::caches::format::{self, Digest};
use crate::project::config::Config;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The encoding, apart from the interpreter's [`format::cache_key`] in the file name.
const VERSION: u32 = 6;

/// The reach of zstd's matches, as a power of two: a whole [`BLOCK`].
const WINDOW_LOG: u32 = BLOCK.trailing_zeros();

/// Bytes one thread packs: a state's lists repeat within a few of these.
const BLOCK: usize = 32 << 20;

/// How hard zstd packs a file of states.
#[derive(Clone, Copy)]
pub enum Packing {
    /// zstd's fastest regular level: a run waits while its checkpoints are written.
    Fast = 1,
    /// Half the size for many times the time: packed once, downloaded by many (`satex/keep`). Read as fast.
    Small = 19,
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

/// What is written to it in blocks of [`BLOCK`], each packed on a thread of its own, behind
/// their sizes ([`Packer::finish`]). A few blocks wait unpacked at a time, never the whole
/// encoding: for a large document that is gigabytes, as much again while the buffer grows.
struct Packer {
    raw: Vec<Vec<u8>>,
    sizes: Vec<(u64, u64)>,
    packed: Vec<Vec<u8>>,
    /// Bytes of a block, and blocks packed together.
    block: usize,
    batch: usize,
    packing: Packing,
}

impl Packer {
    /// `batch` blocks at a time, a thread each.
    fn new(block: usize, batch: usize, packing: Packing) -> Self {
        Packer { raw: vec![Vec::with_capacity(block)], sizes: Vec::new(), packed: Vec::new(), block, batch, packing }
    }

    /// Packs the waiting blocks.
    fn flush_blocks(&mut self) -> Result<(), Failure> {
        let level = self.packing as i32;
        let one = |block: Vec<u8>| -> Result<(u64, Vec<u8>), Failure> {
            let mut packed = zstd::Encoder::new(Vec::new(), level)?;
            packed.long_distance_matching(true)?;
            packed.window_log(WINDOW_LOG)?;
            std::io::Write::write_all(&mut packed, &block)?;
            Ok((block.len() as u64, packed.finish()?))
        };
        let blocks: Vec<Vec<u8>> = std::mem::take(&mut self.raw).into_iter().filter(|b| !b.is_empty()).collect();
        for done in crate::util::spread(blocks, one) {
            let (size, packed) = done?;
            self.sizes.push((size, packed.len() as u64));
            self.packed.push(packed);
        }
        Ok(())
    }

    /// The sizes, then the packed blocks, to `out`.
    fn finish(mut self, out: &mut impl std::io::Write) -> Result<(), Failure> {
        self.flush_blocks()?;
        postcard::to_io(&self.sizes, &mut *out)?;
        self.packed.iter().try_for_each(|block| out.write_all(block))?;
        Ok(())
    }
}

impl std::io::Write for Packer {
    fn write(&mut self, mut bytes: &[u8]) -> std::io::Result<usize> {
        let all = bytes.len();
        while !bytes.is_empty() {
            let last = self.raw.last_mut().expect("a block to fill");
            let (now, rest) = bytes.split_at((self.block - last.len()).min(bytes.len()));
            last.extend_from_slice(now);
            bytes = rest;
            if last.len() == self.block {
                if self.raw.len() >= self.batch {
                    self.flush_blocks().map_err(std::io::Error::other)?;
                }
                self.raw.push(Vec::with_capacity(self.block));
            }
        }
        Ok(all)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What [`Packer`] wrote as `bytes`.
fn unpack(bytes: &[u8]) -> Result<Vec<u8>, Failure> {
    let (sizes, mut rest): (Vec<(u64, u64)>, _) = postcard::take_from_bytes(bytes)?;
    // no more memory than its blocks can hold is taken on a file's word
    let size = |s: &(u64, u64)| usize::try_from(s.0).ok().filter(|&size| size <= BLOCK);
    let total = sizes.iter().try_fold(0usize, |sum, s| sum.checked_add(size(s)?));
    let mut raw = vec![0; total.ok_or("sizes")?];
    let mut left = &mut raw[..];
    let mut blocks = Vec::new();
    for &(size, packed) in &sizes {
        let (block, after) = left.split_at_mut(usize::try_from(size)?);
        let (from, behind) = rest.split_at_checked(usize::try_from(packed)?).ok_or("a block cut short")?;
        (left, rest) = (after, behind);
        blocks.push((from, block));
    }
    let one = |(from, block): (&[u8], &mut [u8])| -> Result<(), Failure> {
        let mut decoder = zstd::Decoder::new(from)?;
        decoder.window_log_max(WINDOW_LOG)?;
        std::io::Read::read_exact(&mut decoder, block)?;
        Ok(())
    };
    crate::util::spread(blocks, one).into_iter().collect::<Result<(), _>>()?;
    Ok(raw)
}

/// The settings a read machine holds until the run's own are put back ([`settle`]).
pub(crate) fn placeholder<'a>() -> &'a Config {
    thread_local! {
        static NONE: &'static Config = Box::leak(Box::default());
    }
    NONE.with(|c| *c)
}

pub(crate) fn placeholder_cow<'a>() -> std::borrow::Cow<'a, Config> {
    std::borrow::Cow::Borrowed(placeholder())
}

/// Serde for [`Machine::cfg`]: settings a `%\satex@configure` changed are written (as JSON:
/// they hold untagged values), the run's own are not and come back as [`placeholder`].
pub(crate) mod own_cfg {
    use super::Config;
    use std::borrow::Cow;

    #[allow(clippy::ptr_arg)]
    pub(crate) fn serialize<S: serde::Serializer>(cfg: &Cow<Config>, s: S) -> Result<S::Ok, S::Error> {
        let own = match cfg {
            Cow::Owned(cfg) => Some(serde_json::to_string(cfg).map_err(serde::ser::Error::custom)?),
            Cow::Borrowed(_) => None,
        };
        serde::Serialize::serialize(&own, s)
    }

    pub(crate) fn deserialize<'de, 'a, D: serde::Deserializer<'de>>(d: D) -> Result<Cow<'a, Config>, D::Error> {
        let own: Option<String> = serde::Deserialize::deserialize(d)?;
        match own {
            Some(text) => Ok(Cow::Owned(serde_json::from_str(&text).map_err(serde::de::Error::custom)?)),
            None => Ok(super::placeholder_cow()),
        }
    }
}

/// `m` reporting the caches the writing process built as read: this process built none of them.
fn carried(m: &mut Machine<'_>) {
    for (_, _, state) in &mut m.out.package_caches {
        if state.ends_with("stored") {
            *state = "cached".into();
        }
    }
    if let Some(format) = &mut m.out.format
        && format.rebuilt.take().is_some()
    {
        (format.cached, format.steps) = (true, 0);
    }
}

/// `m` with the run's settings where it was written with its own.
fn settle<'a>(m: &mut Machine<'a>, cfg: &'a Config) {
    // no encoding carries where the settings came from: without the user's own word, what a project's `satex.yaml`
    // switches off reads as the user's
    (m.out.settings.source, m.out.settings.user) = (cfg.source.clone(), cfg.user.clone());
    if std::ptr::eq(m.base_cfg, placeholder()) {
        m.base_cfg = cfg;
    }
    if let std::borrow::Cow::Borrowed(c) = m.cfg
        && std::ptr::eq(c, placeholder())
    {
        m.cfg = std::borrow::Cow::Borrowed(cfg);
    }
}

/// Whether `SATEX_CHECKPOINT_ROUNDTRIP` is set: states are checked against their encoding.
fn roundtrips() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("SATEX_CHECKPOINT_ROUNDTRIP").is_some())
}

/// `m` as the next process reads it back, where `SATEX_CHECKPOINT_ROUNDTRIP` is set: every
/// checkpoint is then one, so the tests of resumed runs test the encoding too.
pub(super) fn roundtrip(m: Machine<'_>) -> Machine<'_> {
    if !roundtrips() {
        return m;
    }
    let bytes = crate::fixed::shared::with_states(|| postcard::to_allocvec(&m)).expect("a checkpoint written");
    let mut back: Machine =
        crate::fixed::shared::with_states(|| postcard::from_bytes(&bytes)).expect("a checkpoint read back");
    settle(&mut back, m.base_cfg);
    if let std::borrow::Cow::Borrowed(cfg) = m.cfg {
        back.cfg = std::borrow::Cow::Borrowed(cfg);
    }
    // A state names only vertices of its own graph, else a rerun cannot compare with it.
    assert!(own_vertices(&back, &()), "a checkpoint names a vertex beyond its graph");
    back
}

/// `m` with every vertex numbered as `map` gives ([`crate::engine::env::renumbered`]). `None`
/// where one has no number there.
/// Its graph is left empty: a graph's places are its vertices' numbers ([`crate::analysis::graph::DependencyGraph::rejoined`]).
pub(super) fn renumbered<'a>(m: &Machine<'a>, map: Vec<u32>) -> Option<Machine<'a>> {
    let mut m = m.clone();
    m.out.graph = Default::default();
    unread(&mut m);
    let mut back: Machine = renumbered_value(&m, map)?;
    settle(&mut back, m.base_cfg);
    if let std::borrow::Cow::Borrowed(cfg) = m.cfg {
        back.cfg = std::borrow::Cow::Borrowed(cfg);
    }
    Some(back)
}

/// Whether `m` and `v` name only vertices of `m`'s graph: none [`NodeId::FOREIGN`] marked. Kept
/// effects of calls are left out: a rejoined end holds the rerun's own, and the ones carried from
/// the run before name that run's vertices until a replay moves them ([`Machine::moved_memo`]).
///
/// [`NodeId::FOREIGN`]: crate::engine::env::NodeId::FOREIGN
pub(super) fn own_vertices<T: serde::Serialize + serde::de::DeserializeOwned>(m: &Machine, v: &T) -> bool {
    let all: Vec<u32> = (0..m.out.graph.len() as u32).collect();
    let mut m = m.clone();
    m.out.graph = Default::default();
    (m.memos, m.memo_codes, m.memo_seen, m.memo_carry) = Default::default();
    let fine = |b: Option<Result<Vec<u8>, postcard::Error>>| b.is_some_and(|b| b.is_ok());
    let write = |w: &dyn Fn() -> Result<Vec<u8>, postcard::Error>| {
        fine(crate::engine::env::renumbered(all.clone(), || crate::fixed::shared::with_states(w)))
    };
    write(&|| postcard::to_allocvec(&m)) && write(&|| postcard::to_allocvec(v))
}

/// `a`, a seeded rerun's ([`crate::analysis::graph::DependencyGraph::seed`]), with only the
/// vertices it made, numbered in the order it made them: what every reader of an analysis
/// takes a vertex's number for. One that names a vertex the run never made keeps every
/// seeded one after the made ones: such a vertex is a site of the last run's, never lost.
///
/// `kept`: what the run before was numbered as. With the same numbers, only what differs from that run is written.
/// The number of places and rows written. `check`: whether the whole numbered anew is the same.
pub(super) fn compacted(a: &mut crate::analysis::machine::Analysis, kept: &mut Option<Numbered>, check: bool) -> u64 {
    let check = check || roundtrips();
    let Some(mut map) = a.graph.compaction() else { return 0 };
    // A word typed in a paragraph makes no vertex and moves none.
    if map.iter().enumerate().all(|(i, &at)| at as usize == i) {
        a.graph.unseeded();
        return 0;
    }
    let mut last = kept.take().filter(|l| l.map == map).unwrap_or_default();
    let graph = std::mem::take(&mut a.graph);
    // no vertex number, and no encoding carries where they came from (`settings.user`)
    let settings = std::mem::take(&mut a.settings);
    // Checked: the whole analysis renumbered as one, its untaken tables left out.
    let encode =
        |a: &crate::analysis::machine::Analysis| crate::fixed::shared::with_states(|| postcard::to_allocvec(a)).ok();
    let mut whole = check.then(|| renumbered_value(&*a, map.clone())).flatten().map(|mut w| {
        (w.interner, w.calls, w.observed, w.files, w.kernel_sites) = Default::default();
        encode(&w)
    });
    // Tables whose types hold no vertex number stay out of the copy: the names (the biggest), the
    // call graphs (by name), the files and the kernel's sites.
    let names = std::mem::take(&mut a.interner);
    let calls = (std::mem::take(&mut a.calls), std::mem::take(&mut a.observed));
    let (files, sites) = (std::mem::take(&mut a.files), std::mem::take(&mut a.kernel_sites));
    let before = crate::fixed::shared::places();
    let since = |rows: usize| crate::fixed::shared::places() - before + rows as u64;
    let mut lost = false;
    let after =
        crate::engine::env::renumbered(map.clone(), || crate::fixed::shared::rewritten_after(&*a, &mut last.done));
    let back = after.flatten().or_else(|| {
        (whole, last) = Default::default();
        lost = true;
        let mut next = graph.made() as u32;
        map.iter_mut().filter(|a| **a == u32::MAX).for_each(|a| (*a, next) = (next, next + 1));
        renumbered_value(&*a, map.clone())
    });
    match back {
        Some(mut back) => {
            if let Some(whole) = whole {
                assert!(encode(&back) == whole, "a compacted analysis differs from the whole one renumbered");
            }
            // What is not stored names no vertex: kept as it is.
            (back.interner, (back.calls, back.observed)) = (names, calls);
            (back.files, back.kernel_sites, back.settings) = (files, sites, settings);
            back.timings = std::mem::take(&mut a.timings);
            (back.started, back.caching, back.run, back.since) = (a.started, a.caching, a.run, a.since.take());
            (back.build_pending, back.build_files) = (a.build_pending.take(), std::mem::take(&mut a.build_files));
            *a = back;
            let done = last.graph.as_ref().and_then(|(was, done)| graph.compacted_after(&map, was, done));
            let whole = done.is_none();
            let (compact, rows) = done.unwrap_or_else(|| (graph.compacted(&map), graph.len()));
            if check {
                assert!(
                    compact == graph.compacted(&map),
                    "a graph compacted after another differs from one compacted whole"
                );
            }
            a.graph = compact.clone();
            if !lost {
                last.map = map;
                last.graph = (!whole || compact.own_sites()).then_some((graph, compact));
                *kept = Some(last);
            }
            since(rows)
        }
        None => {
            a.graph = graph;
            (a.interner, (a.calls, a.observed)) = (names, calls);
            (a.files, a.kernel_sites, a.settings) = (files, sites, settings);
            since(0)
        }
    }
}

/// An analysis as [`compacted`] numbered it, for the next run's, which is mostly the same.
#[derive(Default)]
pub(super) struct Numbered {
    map: Vec<u32>,
    done: crate::fixed::shared::Done,
    /// The graph before and after.
    graph: Option<(crate::analysis::graph::DependencyGraph, crate::analysis::graph::DependencyGraph)>,
}

/// [`renumbered`] for any value. What names no moved vertex stays shared with `v`.
pub(super) fn renumbered_value<T: serde::Serialize + serde::de::DeserializeOwned>(v: &T, map: Vec<u32>) -> Option<T> {
    crate::engine::env::renumbered(map, || crate::fixed::shared::rewritten(v))?
}

/// What a listing reads first.
#[derive(serde::Serialize, serde::Deserialize)]
struct Label {
    version: u32,
    document: PathBuf,
}

/// The part of [`Checkpoints`] the next process goes on from.
type Stored<'a> = (
    Option<(PathBuf, u64)>,
    String,
    u64,
    u64,
    Vec<u64>,
    crate::fixed::HashMap<PathBuf, Rc<str>>,
    Vec<crate::project::overlay::Read>,
    Vec<Checkpoint<'a>>,
    Option<Rc<Machine<'a>>>,
    ClockUse,
);

/// `checkpoints-⟨file name⟩-⟨hash⟩.postcard`: by the document's whole path, the settings and the interpreter.
fn file_for(dir: &Path, path: &Path, cfg: &Config) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let name = absolute.file_name().map_or("text".into(), |n| n.to_string_lossy());
    let plain: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '_' }).collect();
    let mut hash = Digest::new();
    hash.put(&absolute);
    // Not how a run reports, nor the budgets of the machine: a cut run's checkpoints are exact states.
    let mut key = cfg.clone();
    (key.verbose, key.timings) = (0, false);
    (key.limits.seconds, key.limits.memory, key.limits.checkpoint_disk, key.limits.checkpoint_disk_steps) =
        Default::default();
    hash.put(&serde_json::to_string(&key).unwrap_or_default());
    // Another `TEXINPUTS` finds other files, which no read of the last run looked at.
    hash.put(&(format::cache_key(), crate::caches::ambient()));
    dir.join(format!("checkpoints-{plain}-{:016x}.postcard", hash.0))
}

fn own_name(name: &str) -> bool {
    name.starts_with("checkpoints-") && name.ends_with(".postcard")
}

/// Where `cfg` keeps checkpoints on disk, if it does.
fn dir(cfg: &Config) -> Option<PathBuf> {
    (cfg.cache.document && cfg.limits.checkpoint_disk.as_u64() > 0).then(|| format::enabled_cache_dir(cfg)).flatten()
}

impl<'a> Checkpoints<'a> {
    /// The checkpoints the last process left for `path`, or none.
    pub fn from_disk(cfg: &'a Config, path: &Path) -> Self {
        let mut checkpoints = Checkpoints::new(cfg);
        let Some(file) = dir(cfg).map(|d| file_for(&d, path, cfg)) else { return checkpoints };
        crate::util::progress::phase("restoring the last run");
        let clock = std::time::Instant::now();
        let Ok(bytes) = std::fs::read(&file) else { return checkpoints };
        let read = (|| -> Result<Stored<'a>, Failure> {
            let bytes = crate::caches::unsealed(&file, &bytes)?;
            let (label, rest): (Label, _) = postcard::take_from_bytes(bytes)?;
            if label.version != VERSION {
                return Err("another encoding".into());
            }
            let unpacked = unpack(rest)?;
            let unpacking = clock.elapsed().as_secs_f64();
            let stored = crate::fixed::shared::with_states(|| postcard::from_bytes(&unpacked))?;
            if cfg.verbose >= 3 {
                let all = clock.elapsed().as_secs_f64();
                crate::util::progress::note!(
                    "satex: {} MB unpacked in {unpacking:.2}s, read in {:.2}s",
                    unpacked.len() >> 20,
                    all - unpacking
                );
            }
            Ok(stored)
        })();
        let stored = match read {
            Ok(stored) => stored,
            Err(e) => {
                crate::util::progress::note!("satex: the checkpoints in {} were not read: {e}", file.display());
                return checkpoints;
            }
        };
        let (setup, source, every, steps, used, texts, log, mut list, mut end, dated) = stored;
        let counted = |m: &Machine| m.out.hot.is_some();
        if super::super::counted() && !list.iter().map(|c| &*c.machine).chain(end.as_deref()).all(counted) {
            return checkpoints;
        }
        format::touch(&file);
        for m in list.iter_mut().map(|c| &mut c.machine).chain(&mut end).map(Rc::make_mut) {
            settle(m, cfg);
            carried(m);
        }
        if cfg.verbose >= 2 {
            crate::util::progress::note!(
                "satex: read {} checkpoints ({} MB) in {:.2}s",
                list.len(),
                bytes.len() >> 20,
                clock.elapsed().as_secs_f64()
            );
        }
        (checkpoints.setup, checkpoints.source, checkpoints.every, checkpoints.steps) = (setup, source, every, steps);
        (checkpoints.used, checkpoints.texts, checkpoints.log) = (used, texts, log);
        checkpoints.labels_tested = end.as_ref().is_some_and(|m| m.out.labels_tested);
        (checkpoints.list, checkpoints.end, checkpoints.clock) = (list, end, dated);
        if !checkpoints.installation_stands() {
            checkpoints.outside_changed();
        }
        checkpoints
    }

    /// Writes these checkpoints for the next process, then keeps all such files within
    /// `limits.checkpoint_disk`. Left out are states holding what no file can (a Lua state its
    /// runs do not give, a package being recorded) and an end the run did not reach, which no run goes on from.
    pub fn to_disk(&self, path: &Path, packing: Packing) {
        let Some(dir) = dir(self.cfg) else { return };
        crate::util::progress::phase("storing checkpoints");
        const HELD: &str = "a Lua state cut short or a load being recorded";
        let unwritable = |m: &Machine| !m.lua.writable() || m.package_capture.is_some() || !m.suspended.is_empty();
        let list: Vec<&Checkpoint> = self.list.iter().filter(|c| !unwritable(&c.machine)).collect();
        let end = self.end.as_deref().filter(|m| !m.out.exhausted && !unwritable(m));
        if self.cfg.verbose >= 2 {
            let left = self.list.len() - list.len();
            if left > 0 {
                let left = crate::util::plural(left, "checkpoint");
                crate::util::progress::note!("satex: {left} not written, holding {HELD}");
            }
            if let Some(m) = self.end.as_deref().filter(|_| end.is_none()) {
                let why = if m.out.exhausted { "the run was cut" } else { HELD };
                crate::util::progress::note!("satex: the run's end not written: {why}");
            }
        }
        let file = file_for(&dir, path, self.cfg);
        let clock = std::time::Instant::now();
        let stored = (
            &self.setup,
            &self.source,
            self.every,
            self.steps,
            &self.used,
            &self.texts,
            &self.log,
            &list,
            &end,
            &self.clock,
        );
        let label = Label { version: VERSION, document: std::path::absolute(path).unwrap_or_default() };
        let written = crate::caches::store(&file, |out| {
            postcard::to_io(&label, &mut *out)?;
            let mut packer =
                std::io::BufWriter::with_capacity(1 << 20, Packer::new(BLOCK, self.cfg.limits.workers(8), packing));
            crate::fixed::shared::with_states(|| postcard::to_io(&stored, &mut packer))?;
            packer.into_inner().map_err(|e| e.into_error())?.finish(out)
        });
        if let Err(e) = written {
            crate::util::progress::note!("satex: the checkpoints were not written: {e}");
            return;
        }
        if self.cfg.verbose >= 2 {
            let size = std::fs::metadata(&file).map_or(0, |m| m.len());
            crate::util::progress::note!(
                "satex: wrote {} checkpoints ({} MB) in {:.2}s",
                list.len(),
                size >> 20,
                clock.elapsed().as_secs_f64()
            );
        }
        prune(&dir, self.cfg.limits.checkpoint_disk.as_u64());
        // The directory's own bound, as after every store: these are in use and stay.
        format::touch(&file);
        format::prune_caches(&dir, self.cfg.eviction());
    }
}

/// Keeps the checkpoint files in `dir` within `bound` bytes: the least recently used go first.
fn prune(dir: &Path, bound: u64) {
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> =
        (std::fs::read_dir(dir).into_iter().flatten().flatten())
            .filter(|e| own_name(&e.file_name().to_string_lossy()))
            .filter_map(|e| {
                let meta = e.metadata().ok()?;
                Some((meta.modified().ok()?, meta.len(), e.path()))
            })
            .collect();
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut total = 0;
    for (_, size, path) in files {
        total += size;
        if total > bound {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// `m` less what a rejoin never reads of the last run's state: the kept effects of calls (the end
/// takes the rerun's; carried ones number the vertices of the run before),
/// and the definitions of the bindings a site noted for its next round, which only
/// [`crate::engine::env::same_binding`] reads. Renumbering would copy them whole, and a vertex
/// they name that the map lacks would refuse the rejoin.
fn unread(m: &mut Machine) {
    (m.memos, m.memo_codes, m.memo_seen, m.memo_carry) = Default::default();
    for round in m.site_writes.values_mut() {
        for b in round.names.iter_mut().flat_map(|(_, b)| b) {
            b.defs = Default::default();
        }
    }
}

#[cfg(test)]
mod tests {
    /// Two builds of satex keep the checkpoints of one document apart.
    #[test]
    fn two_builds_keep_their_checkpoints_apart() {
        let cfg = super::Config::default();
        let name = || super::file_for("c".as_ref(), "/p/main.tex".as_ref(), &cfg);
        assert_eq!(name(), name());
        assert_ne!(name(), crate::caches::format::as_build("other", name));
    }

    /// The packer streams: blocks are packed a batch at a time while the state is still being
    /// encoded, never the whole encoding at once: its buffer would double while it grows.
    /// Writes of any size across block and batch borders must read back as written,
    /// in full blocks but the last, as the reader takes them.
    #[test]
    fn a_streamed_encoding_reads_back_whole() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut packer = super::Packer::new(64, 3, super::Packing::Fast);
        packer.batch = 3;
        for piece in data.chunks(37).chain([&[][..]]) {
            std::io::Write::write_all(&mut packer, piece).unwrap();
        }
        let mut out = Vec::new();
        packer.finish(&mut out).unwrap();
        let (sizes, _): (Vec<(u64, u64)>, _) = postcard::take_from_bytes(&out).unwrap();
        let blocks: Vec<u64> = data.chunks(64).map(|c| c.len() as u64).collect();
        assert_eq!(sizes.iter().map(|s| s.0).collect::<Vec<_>>(), blocks);
        assert_eq!(super::unpack(&out).unwrap(), data);
    }
}
