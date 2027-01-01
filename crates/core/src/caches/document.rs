//! Caches a run's [`Analysis`], one file per document and settings, served while the text (comment edits aside),
//! settings, trees and every file read are unchanged. A finished build also keeps its files (`.aux`, `.toc`), so an
//! edited document's build starts from them.

use crate::analysis::facts::Code;
use crate::analysis::machine::{Analysis, BuildPending, ClockUse, Machine, Unfinished};
use crate::caches::distribution::Installation;
use crate::caches::format::{self, Digest};
use crate::project::config::{Clock, Config};
use crate::project::overlay::Read;
pub use satex_tex::caches::document::*;
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// The encoding of the files, apart from [`format::cache_key`].
const VERSION: u32 = 12;

const TEXTS_MAX: usize = 8 << 20;

const HEAD_READ: u64 = TEXTS_MAX as u64 + (4 << 20);

const HASH_DIGITS: usize = 16;

#[derive(serde::Serialize, serde::Deserialize)]
struct Label {
    version: u32,
    document: Option<PathBuf>,
}

pub type Stored = (Option<PathBuf>, PathBuf, u64, Option<std::time::SystemTime>);

pub fn stored(dir: &Path) -> Vec<Stored> {
    use std::io::Read as _;
    let mut found: Vec<Stored> = format::cache_entries(dir)
        .filter(|(name, ..)| own_name(name))
        .filter_map(|(_, path, meta)| {
            let mut start = Vec::new();
            std::fs::File::open(&path).ok()?.take(1 << 16).read_to_end(&mut start).ok()?;
            let (label, _): (Label, _) = postcard::take_from_bytes(&start).ok()?;
            (label.version == VERSION).then(|| (label.document, path, meta.len(), meta.modified().ok()))
        })
        .collect();
    found.sort_by(|a, b| (b.3, &a.1).cmp(&(a.3, &b.1)));
    found
}

pub fn decodes(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else { return false };
    let Ok((label, _, at)) = split_head(path, &bytes) else { return false };
    label.version == VERSION
        && whole_body(&bytes[at..])
            .is_ok_and(|(body, _)| crate::fixed::shared::with(|| postcard::from_bytes::<Analysis>(body)).is_ok())
}

const SEAL: usize = size_of::<u64>();

fn split_head(file: &Path, bytes: &[u8]) -> Result<(Label, Head, usize), String> {
    let said = |e: postcard::Error| e.to_string();
    let (label, rest) = postcard::take_from_bytes(bytes).map_err(said)?;
    let (head, rest) = postcard::take_from_bytes(rest).map_err(said)?;
    let end = bytes.len() - rest.len();
    match rest.first_chunk::<SEAL>() {
        Some(seal) if super::seal(file, &bytes[..end]) == u64::from_le_bytes(*seal) => Ok((label, head, end + SEAL)),
        _ => Err("the cache is damaged".into()),
    }
}

fn encode_head(file: &Path, label: &Label, head: &Head) -> Result<Vec<u8>, postcard::Error> {
    let mut bytes = postcard::to_allocvec(label)?;
    bytes.extend_from_slice(&postcard::to_allocvec(head)?);
    bytes.extend(super::seal(file, &bytes).to_le_bytes());
    Ok(bytes)
}

fn whole_body(bytes: &[u8]) -> Result<(&[u8], u64), String> {
    let (body, seal) = bytes.split_last_chunk::<SEAL>().ok_or("the cache is cut short")?;
    let digest = format::digest(body);
    match digest == u64::from_le_bytes(*seal) {
        true => Ok((body, digest)),
        false => Err("the cache is damaged".into()),
    }
}

fn own_name(name: &str) -> bool {
    name.starts_with("document-") && name.ends_with(".postcard")
}

fn file_for(dir: &Path, absolute: Option<&Path>, product: &str, settings: u64) -> PathBuf {
    let name = absolute.and_then(Path::file_name).map_or("text".into(), |n| n.to_string_lossy());
    let name = if product.is_empty() { name.into_owned() } else { format!("{name}-{product}") };
    let plain: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '_' }).collect();
    let mut hash = Digest::new();
    hash.put(&(&absolute, settings, format::cache_key()));
    if !product.is_empty() {
        hash.put(&product);
    }
    dir.join(format!("document-{plain}-{:0HASH_DIGITS$x}.postcard", hash.0))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Head {
    version: u32,
    key: u64,
    text: u64,
    texts: Vec<(String, String)>,
    installation: Installation,
    reads: Vec<Read>,
    pending: Option<BuildPending>,
    files: Vec<(PathBuf, String)>,
    runs: Vec<Vec<(String, Option<String>)>>,
    phases: Vec<(crate::util::timing::Phase, std::time::Duration)>,
    clock: ClockUse,
    /// [`Analysis::starts_anew`].
    anew: bool,
}

pub(crate) struct Recording {
    keep: format::Keep,
    file: PathBuf,
    key: u64,
    text: u64,
    document: Option<PathBuf>,
}

type Refused = Box<(String, BuildPending)>;

fn left(head: Head) -> BuildPending {
    match head.pending {
        Some(p) => BuildPending { files: p.files, ..Default::default() },
        None if head.anew => BuildPending { runs: head.runs, ..Default::default() },
        None => BuildPending { files: head.files, runs: head.runs, ..Default::default() },
    }
}

fn left_file(cfg: &Config, root: &Path) -> Option<PathBuf> {
    if !cfg.cache.enabled || !cfg.cache.document || cfg.cache.rebuild {
        return None;
    }
    let mut key = Digest::new();
    key.put(&(VERSION, format::cache_key(), std::path::absolute(root).ok()?, cfg.analysis_key()));
    Some(format::cache_dir(cfg)?.join(format!("build-{:0HASH_DIGITS$x}.postcard", key.0)))
}

pub fn left_build(cfg: &Config, root: &Path) -> Option<BuildPending> {
    let (files, runs) = super::kept(&left_file(cfg, root)?)?;
    Some(BuildPending { files, runs, ..Default::default() })
}

pub fn leave_build(cfg: &Config, root: &Path, build: &BuildPending) {
    let Some(file) = left_file(cfg, root) else { return };
    let now = (&build.files, &build.runs);
    let kept = left_build(cfg, root);
    if kept.is_none_or(|k| (&k.files, &k.runs) != now) {
        super::keep(&file, &now);
    }
}

pub(crate) enum Lookup {
    Served(Box<Analysis>),
    Record(Recording, Option<Unfinished>),
    Off,
}

pub type Judge = fn(&Analysis, &Path, &str, &str) -> bool;

pub static JUDGE: std::sync::OnceLock<Judge> = std::sync::OnceLock::new();

struct Slot {
    dir: PathBuf,
    document: Option<PathBuf>,
    settings: u64,
    found: crate::plugins::Discovery,
    key: Digest,
}

fn slot(source: &str, path: Option<&Path>, cfg: &Config, anywhere: bool) -> Option<Slot> {
    if !cfg.cache.enabled || !cfg.cache.document || cfg.cache.index.building || cfg.trace {
        return None;
    }
    let dir = crate::caches::format::cache_dir(cfg)?;
    let absolute = path.map(|p| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()));
    let settings = cfg.analysis_key();
    let here = (!anywhere && path.is_none_or(Path::is_relative)).then(|| std::env::current_dir().ok());
    let mut key = Digest::new();
    key.put(&(VERSION, format::cache_key(), &absolute, &here, crate::caches::ambient(), &settings));
    let found = Machine::discovered(cfg, &Machine::base_of(path));
    key.put(&crate::analysis::machine::setup_key(cfg, source, path.unwrap_or(Path::new("")), &found));
    Some(Slot {
        dir,
        document: absolute,
        settings: format::digest(format!("{here:?} {settings}").as_bytes()),
        found,
        key,
    })
}

pub struct Kept {
    file: PathBuf,
    recorder: crate::project::overlay::Recorder,
    keep: format::Keep,
    here: Option<PathBuf>,
}

fn folder_free(cfg: &Config, roots: &[PathBuf]) -> Option<PathBuf> {
    let here = std::env::current_dir().ok()?;
    let name = serde_json::to_string(&here).ok()?;
    let name = name.trim_matches('"');
    let absolute = roots.iter().chain(&cfg.search_paths).chain(&cfg.preload).all(|p| p.is_absolute());
    let named = roots.iter().any(|r| r.starts_with(&here))
        || cfg.analysis_key().contains(name)
        || crate::caches::ambient().iter().any(|(_, v)| v.contains(name));
    (absolute && !named).then_some(here)
}

impl Kept {
    pub fn find<T: serde::de::DeserializeOwned>(
        source: &str,
        cfg: &Config,
        here: Option<PathBuf>,
    ) -> Result<(T, Vec<Read>), Option<Box<Kept>>> {
        let Some(Slot { dir, mut key, .. }) = slot(source, None, cfg, here.is_some()) else { return Err(None) };
        key.put(&(crate::util::program_id(), source));
        let file = dir.join(format!("kept-{:016x}.postcard", key.0));
        let served = || {
            let (installation, mut reads, clock, value): (Installation, Vec<Read>, ClockUse, T) = super::kept(&file)?;
            if let Some(here) = &here {
                reads = reads.into_iter().map(|r| r.asked_from(here)).collect();
            }
            let holds = installation.stands() && clock.holds(cfg) && reads.iter().all(Read::holds);
            holds.then(|| crate::project::overlay::served(&reads)).map(|()| (value, reads))
        };
        if !cfg.cache.rebuild
            && !cfg.cache.index.refresh
            && let Some(found) = served()
        {
            format::touch(&file);
            return Ok(found);
        }
        let recorder = crate::project::overlay::Recorder::with_open();
        Err(Some(Box::new(Kept { file, recorder, keep: cfg.eviction(), here })))
    }

    pub fn keep<T: serde::Serialize>(self, run: &Analysis, value: &T) -> Vec<Read> {
        let reads = reads_of(run, self.recorder.reads());
        crate::project::overlay::served(&reads);
        let from_here = |here: &PathBuf| reads.iter().cloned().map(|r| r.relative_to(here)).collect::<Vec<_>>();
        let kept = self.here.as_ref().map(from_here);
        if super::keep(
            &self.file,
            &(&run.distribution.installation, kept.as_ref().unwrap_or(&reads), &run.clock, value),
        ) && let Some(dir) = self.file.parent()
        {
            format::prune_caches(dir, self.keep);
        }
        reads
    }
}

pub fn probing(cfg: &Config) -> Config {
    let mut settings = cfg.clone();
    // A probe gets its own step budget: the clock only stops a stuck one.
    settings.limits.steps = cfg.limits.provider_steps;
    settings.limits.seconds = cfg.limits.probe_seconds;
    // A probe stores no package cache, since one built under its root took the place of the document's.
    settings.cache.index.auto = false;
    settings.plugins.discovery = false;
    let defaults = Config::default();
    (settings.source, settings.user, settings.project) = (None, None, defaults.project);
    let early = std::mem::take(&mut settings.lints.early);
    settings.lints = crate::project::config::Lints { early, ..defaults.lints };
    (settings.lint_off, settings.lsp) = (Vec::new(), defaults.lsp);
    settings
}

/// A package defines the same names at any minute, so its trials run at noon: an answer that owes something to the
/// time (pgf's seed) stands for longer than that minute.
pub fn at_noon<T>(f: impl FnOnce() -> T) -> T {
    use crate::project::config::{Clock, NOW};
    let noon = time::Time::from_hms(12, 0, 0).expect("a time of day");
    crate::util::slot::within(&NOW, Clock::Now.resolve().map(|now| now.replace_time(noon)), f).0
}

type Asked = (u64, Vec<PathBuf>, String);

type Answers = crate::fixed::HashMap<Asked, (Box<dyn std::any::Any + Send>, Vec<Read>)>;

static ANSWERS: std::sync::Mutex<Option<Answers>> = std::sync::Mutex::new(None);

fn answer<T: Clone + Send + 'static>(asked: Asked, value: &T, reads: Vec<Read>) {
    crate::util::lock(&ANSWERS).get_or_insert_with(Default::default).insert(asked, (Box::new(value.clone()), reads));
}

pub fn known<T>(source: &str, roots: &[PathBuf], cfg: &Config) -> Option<T>
where
    T: Clone + Send + serde::de::DeserializeOwned + 'static,
{
    held(source, roots, cfg).ok()
}

type Unheld = (Asked, Option<Box<Kept>>);

fn held<T>(source: &str, roots: &[PathBuf], cfg: &Config) -> Result<T, Box<Unheld>>
where
    T: Clone + Send + serde::de::DeserializeOwned + 'static,
{
    let mut settings = Digest::new();
    settings.put(&(serde_json::to_string(cfg).unwrap_or_default(), crate::caches::distribution::index_id(roots)));
    let asked = (settings.0, roots.to_vec(), source.to_string());
    let held = crate::util::lock(&ANSWERS)
        .as_ref()
        .and_then(|a| a.get(&asked))
        .and_then(|(value, reads)| Some((value.downcast_ref::<T>()?.clone(), reads.clone())));
    if let Some((value, reads)) = held.filter(|(_, reads)| reads.iter().all(Read::holds)) {
        crate::project::overlay::served(&reads);
        return Ok(value);
    }
    match at_noon(|| Kept::find::<T>(source, cfg, folder_free(cfg, roots))) {
        Ok((value, reads)) => {
            answer(asked, &value, reads);
            Ok(value)
        }
        Err(kept) => Err(Box::new((asked, kept))),
    }
}

pub fn once<T>(
    source: &str,
    roots: &[PathBuf],
    cfg: &Config,
    run: impl FnOnce() -> Analysis,
    make: impl FnOnce(&Analysis) -> (T, bool),
) -> T
where
    T: Clone + Send + serde::Serialize + serde::de::DeserializeOwned + 'static,
{
    let (asked, kept) = match held(source, roots, cfg) {
        Ok(value) => return value,
        Err(open) => *open,
    };
    let log = kept.is_none().then(crate::project::overlay::Recorder::with_open);
    // Restores the encoding afterwards, since a XeTeX run left the columns of the surrounding pdfTeX run in bytes.
    let (run, (value, keep)) = crate::engine::source::with(crate::engine::source::encoding(), || {
        let run = at_noon(run);
        let made = make(&run);
        (run, made)
    });
    if keep {
        let reads = match kept {
            Some(kept) => kept.keep(&run, &value),
            None => {
                let reads = reads_of(&run, log.map(|log| log.reads()).unwrap_or_default());
                crate::project::overlay::served(&reads);
                reads
            }
        };
        answer(asked, &value, reads);
    }
    value
}

pub fn remember<T>(source: &str, roots: &[PathBuf], cfg: &Config, value: &T)
where
    T: Clone + Send + serde::de::DeserializeOwned + 'static,
{
    if let Err(open) = held::<T>(source, roots, cfg) {
        answer(open.0, value, Vec::new());
    }
}

pub(crate) fn lookup(source: &str, path: Option<&Path>, cfg: &Config) -> Lookup {
    // Inside a recorded run, a served one would leave the recorder's log incomplete, and another run's overlay files
    // are not in its key.
    if crate::project::overlay::recording() || !crate::project::overlay::is_empty() {
        return Lookup::Off;
    }
    let Some(Slot { dir, document: absolute, settings: run, found, key }) = slot(source, path, cfg, false) else {
        return Lookup::Off;
    };
    crate::util::progress::phase("looking up the stored run");
    let mut text = Digest::new();
    text.put(source);
    let file = file_for(&dir, absolute.as_deref(), &cfg.load.product, run);
    let mut pending = None;
    if !cfg.cache.rebuild && !cfg.cache.index.refresh {
        match serve(&file, (key.0, text.0), cfg, path.is_some()) {
            Ok((mut analysis, None)) => {
                analysis.plugins.discovery = found;
                crate::engine::source::set_encoding(analysis.plugins.engine.encoding());
                format::touch(&file);
                return Lookup::Served(Box::new(analysis));
            }
            Ok((mut analysis, Some(build))) => {
                analysis.plugins.discovery = found;
                if cfg.verbose >= 1 {
                    crate::util::progress::note!("satex: the build goes on after its run {}", build.run);
                }
                analysis.limits.retain(|hit| hit.key != "seconds" || hit.at.line != 0);
                pending = Some((Some(Box::new(analysis)), build));
            }
            Err(refused) => {
                let (why, left) = *refused;
                if cfg.verbose >= 1 {
                    let from = if left.files.is_empty() { "" } else { ", the build starts from the last one's files" };
                    crate::util::progress::note!("satex: document cache not used: {why}{from}");
                }
                if !left.files.is_empty() {
                    pending = Some((None, left));
                }
            }
        }
    }
    if !crate::project::overlay::record() {
        return Lookup::Off;
    }
    Lookup::Record(Recording { keep: cfg.eviction(), file, key: key.0, text: text.0, document: absolute }, pending)
}

fn serve(
    file: &Path,
    (key, text): (u64, u64),
    cfg: &Config,
    named: bool,
) -> Result<(Analysis, Option<BuildPending>), Refused> {
    use std::io::Read as _;
    let none = |why: String| Box::new((why, BuildPending::default()));
    let mut stored = std::fs::File::open(file).map_err(|_| none("none stored".into()))?;
    let mut bytes = Vec::new();
    (&mut stored).take(HEAD_READ).read_to_end(&mut bytes).map_err(|e| none(e.to_string()))?;
    let version = postcard::take_from_bytes::<Label>(&bytes).map(|(label, _)| label.version);
    if version.map_err(|e| none(e.to_string()))? != VERSION {
        return Err(none("stored by another version".into()));
    }
    let (label, head, at) = match split_head(file, &bytes) {
        Err(_) if bytes.len() as u64 == HEAD_READ => {
            stored.read_to_end(&mut bytes).map_err(|e| none(e.to_string()))?;
            split_head(file, &bytes).map_err(none)?
        }
        read => read.map_err(none)?,
    };
    let installed = head.installation.stands();
    let dated = head.clock.holds(cfg);
    let stale: Vec<&Read> = head.reads.iter().filter(|r| !r.holds()).collect();
    let changed = head.text != text || !stale.is_empty();
    let why = match () {
        _ if head.version != VERSION || head.key != key => Some("the settings changed".to_string()),
        _ if !installed => Some("the installation changed".into()),
        _ if !dated => Some("the date changed".into()),
        _ if changed => Some(match stale.first() {
            Some(read) => format!("{} changed", read.path.display()),
            None => "the text changed".to_string(),
        }),
        _ => None,
    };
    let same = head.version == VERSION && head.key == key && installed && dated;
    let by_comments = same && changed && named && head.pending.is_none();
    let edited = by_comments.then(|| comment_edits(&head, &stale)).flatten();
    if let Some(why) = why.filter(|_| edited.is_none()) {
        return Err(Box::new((why, left(head))));
    }
    stored.read_to_end(&mut bytes).map_err(|e| none(e.to_string()))?;
    let (body, digest) = whole_body(&bytes[at..]).map_err(none)?;
    let pending = head.pending.clone();
    let (phases, files) = (head.phases.clone(), head.files.clone());
    let mut analysis: Analysis =
        crate::fixed::shared::with(|| postcard::from_bytes(body)).map_err(|e| none(e.to_string()))?;
    if let Some(edits) = edited {
        let fresh = |(path, old, new, _): &(String, String, String, u64)| {
            JUDGE.get().is_some_and(|judge| judge(&analysis, Path::new(path), old, new))
        };
        if !edits.iter().all(fresh) {
            return Err(Box::new(("a change outside comments".into(), left(head))));
        }
        if cfg.verbose >= 1 {
            let names: Vec<&str> = edits.iter().map(|(p, ..)| p.as_str()).collect();
            crate::util::progress::note!("satex: only comments changed ({}): the stored run stands", names.join(", "));
        }
        renew(file, &label, head, text, edits, &bytes[at..]);
    }
    if cfg.timings {
        analysis.timings.restore(phases);
        crate::util::progress::note!("satex: the phases are those of the stored run, `cache.document: false` measures");
    }
    if let Some(dir) = file.parent() {
        crate::caches::distribution::stored(&analysis.distribution.roots, dir);
    }
    analysis.build_files = files;
    analysis.stored = Some(digest);
    analysis.served_steps = analysis.steps;
    analysis.cached_files = (0..analysis.files.len()).filter_map(|i| i.try_into().ok()).collect();
    (analysis.settings.source, analysis.settings.user) = (cfg.source.clone(), cfg.user.clone());
    if let Some(format) = &mut analysis.format {
        format.rebuilt = None;
    }
    analysis.package_caches = vec![("document".into(), file.display().to_string(), "cached".into())];
    if cfg.clock == Clock::Now
        && let Some(d) = analysis.facts.diagnostics.iter_mut().find(|d| d.code == Code::ClockAssumed)
        && let Some(said) = crate::analysis::machine::clock_said(cfg.clock.resolve())
    {
        d.message = said;
    }
    Ok((analysis, pending))
}

fn comment_edits(head: &Head, stale: &[&Read]) -> Option<Vec<(String, String, String, u64)>> {
    let mut edits = Vec::new();
    for (path, old) in &head.texts {
        let bytes = crate::project::overlay::peek_bytes(Path::new(path)).ok()?;
        let print = crate::project::overlay::print_of(&bytes);
        let new = String::from_utf8(bytes).ok()?;
        if new != *old {
            if !inside_comment(old, &new) {
                return None;
            }
            edits.push((path.clone(), old.clone(), new, print));
        }
    }
    let known = |r: &Read| r.text() && edits.iter().any(|(p, ..)| Path::new(p) == r.path);
    (!edits.is_empty() && stale.iter().all(|r| known(r))).then_some(edits)
}

fn inside_comment(old: &str, new: &str) -> bool {
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (Some(was), Some(now)) = (old.get(start..a.len() - end), new.get(start..b.len() - end)) else { return false };
    let line = old[..start].rfind('\n').map_or(0, |i| i + 1);
    !was.contains(['\n', '\r'])
        && !now.contains(['\n', '\r'])
        && crate::engine::tex::comment_start(&old[line..start]).is_some()
}

fn renew(
    file: &Path,
    label: &Label,
    mut head: Head,
    text: u64,
    edits: Vec<(String, String, String, u64)>,
    rest: &[u8],
) {
    for (path, _, new, print) in edits {
        let mut hash = Digest::new();
        hash.put(new.as_str());
        if hash.0 == text {
            head.text = text;
        }
        if let Some(slot) = head.texts.iter_mut().find(|(p, _)| *p == path) {
            slot.1 = new;
        }
        for read in head.reads.iter_mut().filter(|r| r.text() && r.path == Path::new(&path)) {
            read.print = print;
        }
    }
    let _ = super::place(file, |out| {
        out.write_all(&encode_head(file, label, &head)?)?;
        Ok(out.write_all(rest)?)
    });
}

fn texts_of(analysis: &Analysis, reads: &[Read]) -> Vec<(String, String)> {
    let mut left = TEXTS_MAX;
    let mut texts: Vec<(String, String)> = Vec::new();
    for file in &analysis.files {
        let path = Path::new(&file.path);
        if texts.iter().any(|(p, _)| *p == file.path)
            || !path.is_file()
            || analysis.distribution.roots.iter().any(|r| path.starts_with(r))
        {
            continue;
        }
        let Some(text) = kept_text(path, reads) else { continue };
        if text.len() <= left {
            left -= text.len();
            texts.push((file.path.clone(), text));
        }
    }
    texts
}

fn kept_text(path: &Path, reads: &[Read]) -> Option<String> {
    let print = reads
        .iter()
        .filter(|r| r.text() && r.path == path)
        .map(|r| r.print)
        .reduce(|a, b| if a == b { a } else { 0 })?;
    let bytes = crate::project::overlay::peek_bytes(path).ok()?;
    (crate::project::overlay::print_of(&bytes) == print).then(|| String::from_utf8(bytes).ok()).flatten()
}

pub fn reads_of(analysis: &Analysis, mut reads: Vec<Read>) -> Vec<Read> {
    let logged: crate::fixed::HashSet<&Path> = reads.iter().filter(|r| r.text()).map(|r| r.path.as_path()).collect();
    let files = analysis.files.iter().map(|f| Path::new(&f.path)).filter(|p| !logged.contains(p));
    let served: Vec<Read> = files
        .filter(|path| path.is_file() && !crate::project::overlay::holds(path))
        .map(|path| {
            let mut read = Read::of(path);
            if analysis.started.is_some_and(|start| crate::util::stamp::changed_since(path, start)) {
                read.print = !read.print;
            }
            read
        })
        .collect();
    reads.extend(served);
    distinct(&mut reads);
    reads
}

impl Drop for Recording {
    fn drop(&mut self) {
        crate::project::overlay::recorded();
    }
}

impl Recording {
    pub(crate) fn store(self, analysis: &mut Analysis) {
        analysis.stored = None;
        let reads = reads_of(analysis, crate::project::overlay::recorded());
        let pending = analysis.build_pending.take().map(|p| *p);
        if analysis.stopped() && pending.is_none() && analysis.caches_built() > 0
            || analysis.limits.iter().any(|l| l.key == "memory" || l.key == "stack")
            || analysis.crashed()
        {
            return;
        }
        let texts = texts_of(analysis, &reads);
        let head = Head {
            version: VERSION,
            key: self.key,
            text: self.text,
            texts,
            installation: analysis.distribution.installation.clone(),
            reads,
            pending: pending.clone(),
            anew: analysis.starts_anew(),
            files: std::mem::take(&mut analysis.build_files),
            runs: (*analysis.written_runs).clone(),
            phases: analysis.timings.phases(),
            clock: analysis.clock.clone(),
        };
        let label = Label { version: VERSION, document: self.document.clone() };
        crate::util::progress::phase("storing the run");
        let encoded = (|| -> Result<(Vec<u8>, Analysis), postcard::Error> {
            let bytes = encode_head(&self.file, &label, &head)?;
            let start = bytes.len();
            let mut bytes = crate::fixed::shared::with(|| postcard::to_extend(&*analysis, bytes))?;
            let mut copy = crate::fixed::shared::with(|| postcard::from_bytes::<Analysis>(&bytes[start..]))?;
            let digest = format::digest(&bytes[start..]);
            bytes.reserve_exact(SEAL);
            bytes.extend(digest.to_le_bytes());
            copy.stored = Some(digest);
            Ok((bytes, copy))
        })();
        let (bytes, mut copy) = match encoded {
            Ok(encoded) => encoded,
            Err(e) => {
                crate::util::progress::note!("satex: the document cache was not stored: {e}");
                (analysis.build_files, analysis.build_pending) = (head.files, pending.map(Box::new));
                return;
            }
        };
        if let Some(dir) = self.file.parent()
            && super::place(&self.file, |out| Ok(out.write_all(&bytes)?)).is_ok()
        {
            let legacy = |name: &str| own_name(name) && name.len() == "document-.postcard".len() + HASH_DIGITS;
            for (.., old, _) in format::cache_entries(dir).filter(|(name, ..)| legacy(name)) {
                let _ = std::fs::remove_file(old);
            }
            copy.timings = std::mem::take(&mut analysis.timings);
            copy.settings = std::mem::take(&mut analysis.settings);
            copy.build_files = head.files;
            (copy.started, copy.hot) = (analysis.started, analysis.hot.take());
            copy.package_caches.push(("document".into(), self.file.display().to_string(), "stored".into()));
            *analysis = copy;
            format::touch(&self.file);
            format::prune_caches(dir, self.keep);
        }
        analysis.build_pending = pending.map(Box::new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> crate::util::TestDir {
        crate::util::TestDir::new(&format!("docrace-{name}"))
    }

    fn read_of(path: &Path, text: &str) -> Read {
        Read {
            path: path.to_path_buf(),
            asked: crate::project::overlay::Asked::Text,
            print: crate::project::overlay::print_of(text.as_bytes()),
        }
    }

    #[test]
    fn two_builds_keep_their_runs_of_a_document_apart() {
        let name = || file_for(Path::new("c"), Some(Path::new("/p/main.tex")), "", 1);
        assert_eq!(name(), name());
        assert_ne!(name(), format::as_build("other", name));
    }

    #[test]
    fn a_run_inside_a_run_leaves_the_encoding_alone() {
        use crate::project::config::{Encoding, Engine};
        let mut cfg = Config { engine: Some(Engine::XeTeX), ..Default::default() };
        cfg.cache.enabled = false;
        crate::engine::source::with(Encoding::Bytes, || {
            let run = || crate::analyze("a\\bye\n", None, &cfg);
            let inside =
                once("a\\bye\n", &[], &cfg, run, |_| (crate::engine::source::encoding() == Encoding::Utf8, false));
            assert_eq!((inside, crate::engine::source::encoding()), (true, Encoding::Bytes));
        });
    }

    #[test]
    fn a_verdict_is_kept_beside_open_documents() {
        use crate::project::overlay;
        let d = dir("beside");
        let part = d.join("part.tex");
        let source = format!("\\input {} \\bye\n", part.display().to_string().replace('\\', "/"));
        let mut cfg = Config::default();
        (cfg.load.format, cfg.cache.dir) = (false, Some(d.join("cache")));
        let runs = std::cell::Cell::new(0);
        let ask = || {
            *crate::util::lock(&ANSWERS) = None;
            let run = || {
                runs.set(runs.get() + 1);
                crate::analyze(&source, None, &cfg)
            };
            once(&source, &[], &cfg, run, |run| (run.file_names().len(), true));
            runs.get()
        };
        overlay::set(&d.join("open.tex"), "open\n".into());
        overlay::set(&part, "\\relax\n".into());
        assert_eq!((ask(), ask()), (1, 1), "kept beside an open document");
        overlay::set(&d.join("open.tex"), "typed\n".into());
        assert_eq!(ask(), 1, "a text it did not read");
        overlay::set(&part, "\\relax\\relax\n".into());
        assert_eq!((ask(), ask()), (2, 2), "a text it read, unsaved");
        [d.join("open.tex"), part].iter().for_each(|p| overlay::remove(p));
    }

    #[test]
    fn a_trial_that_reads_the_time_is_kept_past_the_minute() {
        use crate::project::config::{Clock, NOW};
        let mut cfg = Config::default();
        (cfg.load.format, cfg.cache.dir) = (false, Some(dir("minute").join("cache")));
        let source = "a\\par b\\par\\count1=\\time \\ifnum\\count1=0 \\count1=1 \\fi\\edef\\seed{\\the\\count1}\\bye\n";
        let runs = std::cell::Cell::new(0);
        let ask = |at: &str| {
            *crate::util::lock(&ANSWERS) = None;
            let run = || {
                runs.set(runs.get() + 1);
                crate::analyze(source, None, &cfg)
            };
            let now = at.parse::<Clock>().expect("a date").resolve();
            crate::util::slot::within(&NOW, now, || once(source, &[], &cfg, run, |run| (run.steps, true)));
            runs.get()
        };
        assert_eq!([ask("2026-09-29T09:58:00"), ask("2026-09-29T09:59:00"), ask("2026-09-30T23:01:00")], [1, 1, 1]);
    }

    #[test]
    fn a_save_between_judging_and_storing_leaves_the_file_stale() {
        let d = dir("renew");
        let part = d.join("part.tex");
        let (old, judged, saved) = ("a % one\n", "a % two\n", "a % two, and b changed\n");
        std::fs::write(&part, old).expect("part");
        let head = Head {
            version: VERSION,
            key: 1,
            text: 7,
            texts: vec![(part.display().to_string(), old.to_string())],
            installation: Installation::default(),
            reads: vec![read_of(&part, old)],
            pending: None,
            files: Vec::new(),
            runs: Vec::new(),
            phases: Vec::new(),
            clock: ClockUse::default(),
            anew: false,
        };
        std::fs::write(&part, judged).expect("part");
        let stale: Vec<&Read> = head.reads.iter().filter(|r| !r.holds()).collect();
        let edits = comment_edits(&head, &stale).expect("a comment edit");
        std::fs::write(&part, saved).expect("part");
        let stored = d.join("stored.postcard");
        renew(&stored, &Label { version: VERSION, document: None }, head, 7, edits, b"rest");
        let bytes = std::fs::read(&stored).expect("stored");
        let (_, head, at) = split_head(&stored, &bytes).expect("a sealed head");
        assert_eq!(&bytes[at..], b"rest");
        assert_eq!(head.texts[0].1, judged);
        assert!(!head.reads[0].holds(), "the stored run holds for a text nobody judged");
    }

    #[test]
    fn a_file_changed_since_the_run_read_it_keeps_no_text() {
        let d = dir("kept");
        let part = d.join("part.tex");
        std::fs::write(&part, "as read\n").expect("part");
        let read = read_of(&part, "as read\n");
        assert_eq!(kept_text(&part, std::slice::from_ref(&read)).as_deref(), Some("as read\n"));
        std::fs::write(&part, "as written later\n").expect("part");
        assert_eq!(kept_text(&part, std::slice::from_ref(&read)), None);
        let other = Read { print: read.print ^ 1, ..read.clone() };
        std::fs::write(&part, "as read\n").expect("part");
        assert_eq!(kept_text(&part, &[read, other]), None);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn no_damaged_stored_run_is_taken() {
        let file = std::path::Path::new("x");
        for bytes in crate::util::damaged(&[1, 2, b'a', 3, 4, 5, 200, 200, 1, 9, 9, 9, 9, 9, 9, 9]) {
            let _ = split_head(file, &bytes);
        }
    }
}
