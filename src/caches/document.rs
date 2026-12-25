//! Document caches: a run's whole [`Analysis`], one file per document and settings (a run of an
//! edited text replaces it). It is served again while the document's text,
//! the settings, the installation's trees and every file the run read or looked for are
//! unchanged. A served run executes nothing. A build cut by `limits.seconds` between runs is
//! kept with the files its next run reads, and the next process goes on from there.
//!
//! A finished build is kept with the files it left (`.aux`, `.toc`, `.bbl`): once the
//! document is edited (or `--stats` measures it), its next build starts from them, as latexmk
//! starts from files on disk. It ends when a run writes what it read, the same test as for a
//! build from nothing, mostly after one run.

use crate::analysis::machine::{Analysis, BuildPending, Machine, Unfinished};
use crate::caches::distribution::Installation;
use crate::caches::format::{self, Digest};
use crate::project::config::{Clock, Config};
use crate::project::overlay::Read;
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// The encoding of the files, apart from the interpreter's [`format::cache_key`].
const VERSION: u32 = 10;

/// Most bytes of the project's texts a stored run keeps ([`Head::texts`]).
const TEXTS_MAX: usize = 8 << 20;

/// Bytes read first of a stored file: its label and head, which [`TEXTS_MAX`] bounds.
const HEAD_READ: u64 = TEXTS_MAX as u64 + (4 << 20);

/// Digits of the path's hash in a file's name.
const HASH_DIGITS: usize = 16;

/// What a listing shows of a file: it comes first, so a listing reads only the file's start.
#[derive(serde::Serialize, serde::Deserialize)]
struct Label {
    version: u32,
    /// The document's path, `None` for a text without a file.
    document: Option<PathBuf>,
}

/// A stored document: its path, its cache file, the file's bytes and when it was stored.
pub type Stored = (Option<PathBuf>, PathBuf, u64, Option<std::time::SystemTime>);

/// The documents `dir` holds an analysis of, the latest first.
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

/// Whether the file at `path` decodes as a stored run of this version: head and analysis.
pub fn decodes(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else { return false };
    let Ok((label, _, at)) = split_head(path, &bytes) else { return false };
    label.version == VERSION
        && whole_body(&bytes[at..])
            .is_ok_and(|(body, _)| crate::fixed::shared::with(|| postcard::from_bytes::<Analysis>(body)).is_ok())
}

/// The bytes of a digest.
const SEAL: usize = size_of::<u64>();

/// The label and head of the run stored at `file`, and where the analysis starts behind their seal
/// ([`super::seal`]): they are read alone where the run is not served, and their texts go into the next build.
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

/// `label` and `head` as they are stored in `file`, sealed.
fn encode_head(file: &Path, label: &Label, head: &Head) -> Result<Vec<u8>, postcard::Error> {
    let mut bytes = postcard::to_allocvec(label)?;
    bytes.extend_from_slice(&postcard::to_allocvec(head)?);
    bytes.extend(super::seal(file, &bytes).to_le_bytes());
    Ok(bytes)
}

/// The encoded analysis in `bytes` and its digest, which stands behind it.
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

/// `document-⟨file name⟩-⟨hash of the whole path, the settings and the satex build⟩.postcard`: one per document and
/// settings, so a query and a lint keep their runs beside each other, and so do a shell and an editor that name the
/// document otherwise or are two builds of satex. Named so a listing can say which. Each file docstrip makes of a `.dtx` (`load.product`) is a
/// document of its own.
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
    /// The main text's hash, which `key` leaves out.
    text: u64,
    /// The project files the run read, as it read them: where an edit that only touches comments
    /// is told from any other ([`comment_edits`]).
    texts: Vec<(String, String)>,
    installation: Installation,
    /// What the run read or looked for outside its own output.
    reads: Vec<Read>,
    /// Set for a build to go on with, not to serve.
    pending: Option<BuildPending>,
    /// The files a finished build left: where a build of the document starts once this one
    /// is no longer served (an edit), so it settles in one run where a build from nothing takes three.
    files: Vec<(PathBuf, String)>,
    /// The finished build's runs ([`Analysis::written_runs`]), handed on with `files`.
    runs: Vec<Vec<(String, Option<String>)>>,
    /// How long each phase of the storing run took: what `--stats` shows of a served run.
    phases: Vec<(crate::util::timing::Phase, std::time::Duration)>,
}

/// A run that stores its analysis once it ends.
pub(crate) struct Recording {
    /// What pruning keeps once the run is stored.
    keep: format::Keep,
    file: PathBuf,
    key: u64,
    text: u64,
    document: Option<PathBuf>,
}

/// Why a stored run is not served, with what its build left for the next one.
type Refused = Box<(String, BuildPending)>;

/// The files a stored build left for the next build of the document, with the finished build's runs.
fn left(head: Head) -> BuildPending {
    match head.pending {
        Some(p) => BuildPending { files: p.files, ..Default::default() },
        None => BuildPending { files: head.files, runs: head.runs, ..Default::default() },
    }
}

/// Where the language server keeps the files a build of `root` under `cfg` left (`.aux`, `.toc`, ...), for the next
/// session's first build. `None`: nothing is kept.
fn left_file(cfg: &Config, root: &Path) -> Option<PathBuf> {
    if !cfg.cache.enabled || !cfg.cache.document || cfg.cache.rebuild {
        return None;
    }
    let mut key = Digest::new();
    key.put(&(VERSION, format::cache_key(), std::path::absolute(root).ok()?, cfg.analysis_key()));
    Some(format::cache_dir(cfg)?.join(format!("build-{:0HASH_DIGITS$x}.postcard", key.0)))
}

/// The files of the last session's build of `root`, as latexmk finds them beside a document. A build only starts from
/// them and runs until its files stand, so those of another text cost a run and change no finding.
pub(crate) fn left_build(cfg: &Config, root: &Path) -> Option<BuildPending> {
    let (files, runs) = super::kept(&left_file(cfg, root)?)?;
    Some(BuildPending { files, runs, ..Default::default() })
}

/// Keeps what the finished build `build` of `root` left, unless it is kept already.
pub(crate) fn leave_build(cfg: &Config, root: &Path, build: &BuildPending) {
    let Some(file) = left_file(cfg, root) else { return };
    let now = (&build.files, &build.runs);
    let kept = left_build(cfg, root);
    if kept.is_none_or(|k| (&k.files, &k.runs) != now) {
        super::keep(&file, &now);
    }
}

pub(crate) enum Lookup {
    Served(Box<Analysis>),
    /// A run to make and store, on from a build cut between two runs if one is kept.
    Record(Recording, Option<Unfinished>),
    Off,
}

pub type Judge = fn(&Analysis, &Path, &str, &str) -> bool;

/// Whether a run stands for a file's second text as for the first, which it read (the language
/// server's rule, `lsp::output_fresh`). Not set, every edit makes a run.
pub static JUDGE: std::sync::OnceLock<Judge> = std::sync::OnceLock::new();

/// Where a run is stored.
struct Slot {
    /// The cache directory.
    dir: PathBuf,
    /// The document's path.
    document: Option<PathBuf>,
    /// The key of the settings, and of the folder a relative name is given from.
    settings: u64,
    /// The files of the project now: a served run gets them, its key holds only what a run takes of them.
    found: crate::plugins::Discovery,
    /// The whole key, which leaves the text out.
    key: Digest,
}

/// The slot of a run of `source` at `path`. `None`: nothing is served or stored. `anywhere`: a run that
/// is the same from any folder ([`folder_free`]).
fn slot(source: &str, path: Option<&Path>, cfg: &Config, anywhere: bool) -> Option<Slot> {
    // `satex cache build` prepares packages. `--stats` reports a run's phases, which the stored run keeps.
    if !cfg.cache.enabled || !cfg.cache.document || cfg.cache.index.building || cfg.trace {
        return None;
    }
    let dir = crate::caches::format::cache_dir(cfg)?;
    let absolute = path.map(|p| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()));
    let settings = cfg.analysis_key();
    // Only a text without a file, or one named from here, is run from here.
    let here = (!anywhere && path.is_none_or(Path::is_relative)).then(|| std::env::current_dir().ok());
    let mut key = Digest::new();
    key.put(&(VERSION, format::cache_key(), &absolute, &here, crate::caches::ambient(), &settings));
    // The project around it: build files, magic comments, what the run takes from the files found.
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

/// What a caller keeps of a run of a text without a file, in place of the run: a verdict of
/// some bytes where the [`Analysis`] is megabytes, one file per text. It is served on the
/// document cache's terms: the same key, and the trees and every file the run read or looked
/// for as they were. An editor's unsaved texts are files like any other: each read is asked again
/// where it stands now.
pub(crate) struct Kept {
    file: PathBuf,
    recorder: crate::project::overlay::Recorder,
    keep: format::Keep,
    /// The folder the files below it are named from, for a value kept for every folder.
    here: Option<PathBuf>,
}

/// The folder satex runs in, if a run of a text without a file under `cfg` and `roots` finds only its own files
/// there: no tree, setting or variable names it or a folder below it. Such a run is the same from any folder whose
/// files answer alike.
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
    /// The value kept for `source` under `cfg` and the reads it stands on, else where a run of it keeps one
    /// (`None`: nowhere). With `here` ([`folder_free`]) one value serves every folder: the files looked for in
    /// `here` are looked for in the folder it is asked from.
    pub(crate) fn find<T: serde::de::DeserializeOwned>(
        source: &str,
        cfg: &Config,
        here: Option<PathBuf>,
    ) -> Result<(T, Vec<Read>), Option<Box<Kept>>> {
        let Some(Slot { dir, mut key, .. }) = slot(source, None, cfg, here.is_some()) else { return Err(None) };
        // The caller's own code gives the value (a rule, a trial's judge), which `cache_key` leaves out.
        key.put(&(env!("SATEX_SOURCE_ID"), source));
        let file = dir.join(format!("kept-{:016x}.postcard", key.0));
        let served = || {
            let (installation, mut reads, value): (Installation, Vec<Read>, T) = super::kept(&file)?;
            if let Some(here) = &here {
                reads = reads.into_iter().map(|r| r.asked_from(here)).collect();
            }
            let holds = installation.stands() && reads.iter().all(Read::holds);
            // a log around it holds on what the value stands on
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

    /// Keeps `value`, which `run` gave: the run [`Kept::find`] left to make. The reads it stands on.
    pub(crate) fn keep<T: serde::Serialize>(self, run: &Analysis, value: &T) -> Vec<Read> {
        let reads = reads_of(run, self.recorder.reads());
        crate::project::overlay::served(&reads);
        let from_here = |here: &PathBuf| reads.iter().cloned().map(|r| r.relative_to(here)).collect::<Vec<_>>();
        let kept = self.here.as_ref().map(from_here);
        // It grows the directory after the run's own store pruned it, so the size bound applies here too.
        if super::keep(&self.file, &(&run.distribution.installation, kept.as_ref().unwrap_or(&reads), value))
            && let Some(dir) = self.file.parent()
        {
            format::prune_caches(dir, self.keep);
        }
        reads
    }
}

/// `cfg` for a probe: a small document run beside the user's.
pub(crate) fn probing(cfg: &Config) -> Config {
    let mut settings = cfg.clone();
    // its own budget, never the run's: a probe of 100 paths ran past any limit (limits.seconds was 0 here).
    // Steps decide; the clock only stops a stuck one.
    settings.limits.steps = cfg.limits.provider_steps;
    settings.limits.seconds = cfg.limits.probe_seconds;
    // A probe stores no package cache: its verdict is kept whole, and a cache built under its root
    // took the place of the document's own (one per package), at twice the cost of a plain load.
    settings.cache.index.auto = false;
    // Its text is satex's own, no file of the project: the project's file list in its key made a new
    // file in the folder run every kept probe again.
    settings.plugins.discovery = false;
    // Nor do the project's reports, which a run of its own text never asks: one verdict serves every project.
    let defaults = Config::default();
    (settings.source, settings.user, settings.project) = (None, None, defaults.project);
    let early = std::mem::take(&mut settings.lints.early);
    settings.lints = crate::project::config::Lints { early, ..defaults.lints };
    (settings.lint_off, settings.lsp) = (Vec::new(), defaults.lsp);
    settings
}

/// What tells one answer of [`once`] from another in this process: the settings and trees, and the text.
type Asked = (u64, Vec<PathBuf>, String);

/// The answers of [`once`] in this process, each with what it read.
type Answers = crate::fixed::HashMap<Asked, (Box<dyn std::any::Any + Send>, Vec<Read>)>;

static ANSWERS: std::sync::Mutex<Option<Answers>> = std::sync::Mutex::new(None);

fn answer<T: Clone + Send + 'static>(asked: Asked, value: &T, reads: Vec<Read>) {
    crate::util::lock(&ANSWERS).get_or_insert_with(Default::default).insert(asked, (Box::new(value.clone()), reads));
}

/// The answer [`once`] has for `source` without a run, where all it read stands.
pub(crate) fn known<T>(source: &str, roots: &[PathBuf], cfg: &Config) -> Option<T>
where
    T: Clone + Send + serde::de::DeserializeOwned + 'static,
{
    held(source, roots, cfg).ok()
}

/// What a run kept nowhere was asked, and where its value is to be kept.
type Unheld = (Asked, Option<Box<Kept>>);

/// [`known`], else what a run's answer goes under, and where it is kept (`None`: nowhere).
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
    // a log around it (a kept lint) holds on what the value read, however it was had
    if let Some((value, reads)) = held.filter(|(_, reads)| reads.iter().all(Read::holds)) {
        crate::project::overlay::served(&reads);
        return Ok(value);
    }
    match Kept::find::<T>(source, cfg, folder_free(cfg, roots)) {
        Ok((value, reads)) => {
            answer(asked, &value, reads);
            Ok(value)
        }
        Err(kept) => Err(Box::new((asked, kept))),
    }
}

/// What `make` says of a run of the text `source` under `cfg` and the trees `roots`: once per process, and
/// once per installation where `make` lets it be kept ([`Kept`]). `run` makes the run, `make` gives the value and
/// whether to keep it.
pub(crate) fn once<T>(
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
    // kept nowhere, the answer still knows what it read
    let log = kept.is_none().then(crate::project::overlay::Recorder::with_open);
    // Under its own encoding, put back after: a XeTeX run left the columns of the pdfTeX run around it in bytes.
    let (run, (value, keep)) = crate::engine::source::with(crate::engine::source::encoding(), || {
        let run = run();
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

/// `value` as [`once`]'s answer for `source` in this process alone: never stored, so another process asks again.
pub(crate) fn remember<T>(source: &str, roots: &[PathBuf], cfg: &Config, value: &T)
where
    T: Clone + Send + serde::de::DeserializeOwned + 'static,
{
    if let Err(open) = held::<T>(source, roots, cfg) {
        answer(open.0, value, Vec::new());
    }
}

/// The served analysis, or the recording a run makes, for `source` at `path`.
pub(crate) fn lookup(source: &str, path: Option<&Path>, cfg: &Config) -> Lookup {
    // A run inside a recorded one: served, the recorder's log would lack what it read.
    // Another run's files in the overlay (`lint --fix`, the language server) are no input its key holds.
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
                format::touch(&file);
                return Lookup::Served(Box::new(analysis));
            }
            Ok((mut analysis, Some(build))) => {
                analysis.plugins.discovery = found;
                if cfg.verbose >= 1 {
                    crate::util::progress::note!("satex: the build goes on after its run {}", build.run);
                }
                // The cut is the last process's: this one has its own time.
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

/// The stored analysis, or why it is not served and the build files it was stored with.
fn serve(
    file: &Path,
    (key, text): (u64, u64),
    cfg: &Config,
    named: bool,
) -> Result<(Analysis, Option<BuildPending>), Refused> {
    use std::io::Read as _;
    let none = |why: String| Box::new((why, BuildPending::default()));
    // The head first: a text that changed is refused without reading the analysis behind it.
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
    let stale: Vec<&Read> = head.reads.iter().filter(|r| !r.holds()).collect();
    let changed = head.text != text || !stale.is_empty();
    let why = match () {
        _ if head.version != VERSION || head.key != key => Some("the settings changed".to_string()),
        _ if !installed => Some("the installation changed".into()),
        _ if changed => Some(match stale.first() {
            Some(read) => format!("{} changed", read.path.display()),
            None => "the text changed".to_string(),
        }),
        _ => None,
    };
    // An edit of comments alone leaves the run as it was ([`comment_edits`]).
    let same = head.version == VERSION && head.key == key && installed;
    let by_comments = same && changed && named && head.pending.is_none();
    let edited = by_comments.then(|| comment_edits(&head, &stale)).flatten();
    if let Some(why) = why.filter(|_| edited.is_none()) {
        return Err(Box::new((why, left(head))));
    }
    stored.read_to_end(&mut bytes).map_err(|e| none(e.to_string()))?;
    let (body, digest) = whole_body(&bytes[at..]).map_err(none)?;
    let pending = head.pending.clone();
    let phases = head.phases.clone();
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
    analysis.stored = Some(digest);
    analysis.served_steps = analysis.steps;
    analysis.cached_files = (0..analysis.files.len()).filter_map(|i| i.try_into().ok()).collect();
    (analysis.settings.source, analysis.settings.user) = (cfg.source.clone(), cfg.user.clone());
    // the run that stored it may have built the kernel: this one built nothing
    if let Some(format) = &mut analysis.format {
        format.rebuilt = None;
    }
    analysis.package_caches = vec![("document".into(), file.display().to_string(), "cached".into())];
    // As a package cache that read the clock does under `clock: now`.
    if cfg.clock == Clock::Now
        && let Some(d) = analysis.facts.diagnostics.iter_mut().find(|d| d.code == "clock-assumed")
    {
        d.message.push_str(". the document cache keeps the date of the run that cached it");
    }
    Ok((analysis, pending))
}

/// The files whose text changed since the run stored it (path, then, now), when each change lies
/// inside one comment and every read of the run that no longer holds is of such a file.
fn comment_edits(head: &Head, stale: &[&Read]) -> Option<Vec<(String, String, String, u64)>> {
    let mut edits = Vec::new();
    for (path, old) in &head.texts {
        // One read gives the text judged and its print: a save after it leaves the stored print stale.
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

/// Whether `new` differs from `old` in one stretch of one line, behind a comment character of
/// that line: all [`JUDGE`] is asked to judge.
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

/// The stored file again, with the texts as they are now and the reads that held for them: the
/// next edit is judged against this one, not the first.
fn renew(
    file: &Path,
    label: &Label,
    mut head: Head,
    text: u64,
    edits: Vec<(String, String, String, u64)>,
    rest: &[u8],
) {
    for (path, _, new, print) in edits {
        // The main text's hash stays where the caller's text is not the one judged.
        let mut hash = Digest::new();
        hash.put(new.as_str());
        if hash.0 == text {
            head.text = text;
        }
        if let Some(slot) = head.texts.iter_mut().find(|(p, _)| *p == path) {
            slot.1 = new;
        }
        // The print of the judged bytes: a file saved since no longer holds for them.
        for read in head.reads.iter_mut().filter(|r| r.text() && r.path == Path::new(&path)) {
            read.print = print;
        }
    }
    let _ = super::place(file, |out| {
        out.write_all(&encode_head(file, label, &head)?)?;
        Ok(out.write_all(rest)?)
    });
}

/// The project's files the run read, with their texts: what a later edit is told from. A file
/// is kept only as the run's reads saw it (one print, which these bytes have): else it was
/// written during or after the run.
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

/// The text of `path` when it is what every read of the run saw (one print), else `None`.
fn kept_text(path: &Path, reads: &[Read]) -> Option<String> {
    let print = reads
        .iter()
        .filter(|r| r.text() && r.path == path)
        .map(|r| r.print)
        .reduce(|a, b| if a == b { a } else { 0 })?;
    let bytes = crate::project::overlay::peek_bytes(path).ok()?;
    (crate::project::overlay::print_of(&bytes) == print).then(|| String::from_utf8(bytes).ok()).flatten()
}

/// What `analysis` stands on outside the overlay: the reads [`crate::project::overlay::record`]
/// logged, found and absent files alike, and every file a cache served it. Of one no log names, the text now
/// is the text served unless the file changed since the run began: then the read is one that never holds.
pub(crate) fn reads_of(analysis: &Analysis, mut reads: Vec<Read>) -> Vec<Read> {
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

/// Each read once.
pub(crate) fn distinct(reads: &mut Vec<Read>) {
    reads.sort_by(|a, b| (&a.path, a.asked, a.print).cmp(&(&b.path, b.asked, b.print)));
    reads.dedup();
}

impl Drop for Recording {
    fn drop(&mut self) {
        crate::project::overlay::recorded();
    }
}

impl Recording {
    /// Stores `analysis` as the copy a later run is served. Maps iterate in insertion order,
    /// so both runs see the same order. A run a budget stopped is stored too, unless it built
    /// caches: then the next run gets further in the same time.
    pub(crate) fn store(self, analysis: &mut Analysis) {
        // a run built on from a served one is not that copy: only a stored copy names one
        analysis.stored = None;
        let reads = reads_of(analysis, crate::project::overlay::recorded());
        let pending = analysis.build_pending.take().map(|p| *p);
        // A run `limits.memory` stopped is not encoded: that holds it twice, past the limit.
        if analysis.stopped() && pending.is_none() && analysis.caches_built() > 0
            // What a run reads past a stack cut depends on the build's frames, not on its key.
            || analysis.limits.iter().any(|l| l.key == "memory" || l.key == "stack")
            // What a bug ended is no answer to serve again: the cause may be gone, and a report needs the run.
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
            files: std::mem::take(&mut analysis.build_files),
            runs: (*analysis.written_runs).clone(),
            phases: analysis.timings.phases(),
        };
        let label = Label { version: VERSION, document: self.document.clone() };
        crate::util::progress::phase("storing the run");
        let encoded = (|| -> Result<(Vec<u8>, Analysis), postcard::Error> {
            let bytes = encode_head(&self.file, &label, &head)?;
            // The body is encoded in place: one encoded copy beside the analysis, not two.
            let start = bytes.len();
            let mut bytes = crate::fixed::shared::with(|| postcard::to_extend(&*analysis, bytes))?;
            // The report reads the copy, as a served run does: tables by hash keep one order.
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
            // Files named by the settings too (before one file per document) are never read again.
            let legacy = |name: &str| own_name(name) && name.len() == "document-.postcard".len() + HASH_DIGITS;
            for (.., old, _) in format::cache_entries(dir).filter(|(name, ..)| legacy(name)) {
                let _ = std::fs::remove_file(old);
            }
            // What the encoding leaves out is this run's own.
            copy.timings = std::mem::take(&mut analysis.timings);
            copy.settings = std::mem::take(&mut analysis.settings);
            (copy.started, copy.hot) = (analysis.started, analysis.hot.take());
            copy.package_caches.push(("document".into(), self.file.display().to_string(), "stored".into()));
            *analysis = copy;
            // A run that stored no package still grew the directory: in use, this file stays.
            format::touch(&self.file);
            format::prune_caches(dir, self.keep);
        }
        analysis.build_pending = pending.map(Box::new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("satex-docrace-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("dir");
        d
    }

    fn read_of(path: &Path, text: &str) -> Read {
        Read {
            path: path.to_path_buf(),
            asked: crate::project::overlay::Asked::Text,
            print: crate::project::overlay::print_of(text.as_bytes()),
        }
    }

    /// Intuition: a shell and an editor may run two builds of satex on one document. Each keeps its run. Bug
    /// pinned: both had one file, so each threw out the other's run and ran the document anew after it.
    #[test]
    fn two_builds_keep_their_runs_of_a_document_apart() {
        let name = || file_for(Path::new("c"), Some(Path::new("/p/main.tex")), "", 1);
        assert_eq!(name(), name());
        assert_ne!(name(), format::as_build("other", name));
    }

    /// Intuition: columns count bytes under pdfTeX and characters under XeTeX, one setting per thread. A run inside
    /// a run leaves it as it was.
    /// Bug pinned: a message asked XeTeX's kernel what a slot shows, and every column the pdfTeX document's lint
    /// printed after it was in bytes. The editor's fix then cut into `\ref`.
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

    /// Intuition: what a probe says of the kernel's files is the same with a document open in an editor. Its verdict is
    /// kept there too, and holds while each file it read stands as the editor has it. Bug pinned: an unsaved text
    /// anywhere kept every verdict from the disk, so each session of the page made the table of the text symbols anew.
    #[test]
    fn a_verdict_is_kept_beside_open_documents() {
        use crate::project::overlay;
        let d = dir("beside");
        let part = d.join("part.tex");
        // no format is loaded, so a brace would be part of the name
        // TeX reads `/` in a name on every platform, and `\` begins a command
        let source = format!("\\input {} \\bye\n", part.display().to_string().replace('\\', "/"));
        let mut cfg = Config::default();
        (cfg.load.format, cfg.cache.dir) = (false, Some(d.join("cache")));
        let runs = std::cell::Cell::new(0);
        // as another process asks: nothing is remembered in this one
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
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Intuition: the stored print must belong to the text that was judged, not to the file as it is
    /// when stored. Bug pinned: a save between judgement and rewrite paired the newest text's print
    /// with the older text, so the next lint served a run for a text nobody judged.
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
        };
        std::fs::write(&part, judged).expect("part");
        let stale: Vec<&Read> = head.reads.iter().filter(|r| !r.holds()).collect();
        let edits = comment_edits(&head, &stale).expect("a comment edit");
        // the save after the judgement
        std::fs::write(&part, saved).expect("part");
        let stored = d.join("stored.postcard");
        renew(&stored, &Label { version: VERSION, document: None }, head, 7, edits, b"rest");
        let bytes = std::fs::read(&stored).expect("stored");
        let (_, head, at) = split_head(&stored, &bytes).expect("a sealed head");
        assert_eq!(&bytes[at..], b"rest");
        assert_eq!(head.texts[0].1, judged);
        assert!(!head.reads[0].holds(), "the stored run holds for a text nobody judged");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Intuition: a text may be kept as the run saw it only where it still is that text. Bug pinned:
    /// the texts were read after the run, so a file written meanwhile was kept as if the run had
    /// read it, and an edit back to it looked like a comment edit.
    #[test]
    fn a_file_changed_since_the_run_read_it_keeps_no_text() {
        let d = dir("kept");
        let part = d.join("part.tex");
        std::fs::write(&part, "as read\n").expect("part");
        let read = read_of(&part, "as read\n");
        assert_eq!(kept_text(&part, std::slice::from_ref(&read)).as_deref(), Some("as read\n"));
        std::fs::write(&part, "as written later\n").expect("part");
        assert_eq!(kept_text(&part, std::slice::from_ref(&read)), None);
        // two prints for one file: it changed during the run
        let other = Read { print: read.print ^ 1, ..read.clone() };
        std::fs::write(&part, "as read\n").expect("part");
        assert_eq!(kept_text(&part, &[read, other]), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
