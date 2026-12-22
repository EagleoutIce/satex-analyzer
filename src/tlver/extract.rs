//! Building the database: one shard per release (its files, digests and identification lines), blobs of the
//! names each file defines (keyed by the file's bytes and the kernel it ran under), and `build`, which joins
//! them into the interval-encoded [`Store`].

use super::format::extractor_of;
use super::{DbError, EXTRACTOR, Flags, NameKind, PackageFact, Presence, Provider, Runs, Store, VerSet, VersionInfo};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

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
}

/// One release: every TeX input file of its tree.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Shard {
    pub extractor: String,
    pub version: VersionInfo,
    pub files: Vec<FileRow>,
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

/// Blobs as a file holds them: after the extractor's name, so another extractor's are refused unread.
type BlobFile = (String, BlobList);
/// Blobs in key order.
type BlobList = Vec<((u64, String), Blob)>;

fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), DbError> {
    let raw = postcard::to_allocvec(value).map_err(|e| DbError::Corrupt(e.to_string()))?;
    write_atomic(path, &zstd::bulk::compress(&raw, 19)?)
}

/// Writes `bytes` beside `path` and renames them into place, so a reader never sees half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), DbError> {
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, bytes)?;
    Ok(std::fs::rename(tmp, path)?)
}

/// The shards and blobs of the `base` then the `local` layer of `dir`.
fn load_layers(dir: &Path) -> Result<(Vec<Shard>, Blobs), DbError> {
    let (mut shards, mut blobs) = (Vec::new(), Blobs::new());
    for layer in ["base", "local"].map(|l| Layer(dir.join(l))) {
        let (s, b) = layer.load()?;
        shards.extend(s);
        blobs.extend(b);
    }
    Ok((shards, blobs))
}

fn raw(path: &Path) -> Result<Vec<u8>, DbError> {
    zstd::stream::decode_all(std::fs::File::open(path)?).map_err(|e| DbError::Corrupt(e.to_string()))
}

fn decode<T: for<'a> Deserialize<'a>>(path: &Path, raw: &[u8]) -> Result<T, DbError> {
    postcard::from_bytes(raw).map_err(|e| DbError::Corrupt(format!("{}: {e}", path.display())))
}

/// Refuses shards of another extractor. A shard's layout is the same in every extractor, so it
/// decodes and names its own; blobs need not.
fn current(shards: &[Shard]) -> Result<(), DbError> {
    match shards.iter().find(|s| s.extractor != EXTRACTOR) {
        Some(s) => Err(DbError::Stale(s.extractor.clone())),
        None => Ok(()),
    }
}

/// A layer of the database: `base` (fetched) or `local` (extracted here).
pub struct Layer(pub PathBuf);

impl Layer {
    /// Its shards (`*.shard`, and those of packs `*.tlp`) and blobs (`*.tlb`, packs').
    pub fn load(&self) -> Result<(Vec<Shard>, Blobs), DbError> {
        let (mut shards, mut blobs) = (Vec::new(), Blobs::new());
        let Ok(dir) = std::fs::read_dir(&self.0) else { return Ok((shards, blobs)) };
        let mut paths: Vec<PathBuf> = dir.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            match path.extension().and_then(|e| e.to_str()) {
                Some("shard") => {
                    shards.push(decode(&path, &raw(&path)?)?);
                    current(&shards)?;
                }
                // a pack: its shards, then the blob file
                Some("tlp") => {
                    let raw = raw(&path)?;
                    let (s, rest): (Vec<Shard>, _) = postcard::take_from_bytes(&raw)
                        .map_err(|e| DbError::Corrupt(format!("{}: {e}", path.display())))?;
                    current(&s)?;
                    shards.extend(s);
                    blobs.extend(Self::blobs(&path, rest)?);
                }
                Some("tlb") => blobs.extend(Self::blobs(&path, &raw(&path)?)?),
                _ => {}
            }
        }
        Ok((shards, blobs))
    }
    fn blobs(path: &Path, raw: &[u8]) -> Result<BlobList, DbError> {
        let extractor = extractor_of(raw);
        if extractor != EXTRACTOR {
            return Err(DbError::Stale(format!("{extractor} ({})", path.display())));
        }
        Ok(decode::<BlobFile>(path, raw)?.1)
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
    pub fn save_blobs(&self, blobs: &Blobs) -> Result<(), DbError> {
        std::fs::create_dir_all(&self.0)?;
        save(&self.0.join("blobs.tlb"), &(EXTRACTOR, sorted(blobs)))
    }
}

/// Writes base and local layers of `dir` as one pack to `out`.
pub fn pack(dir: &Path, out: &Path) -> Result<(), DbError> {
    let (shards, blobs) = load_layers(dir)?;
    save(out, &(shards, EXTRACTOR, sorted(&blobs)))
}

fn sorted(blobs: &Blobs) -> Vec<(&(u64, String), &Blob)> {
    let mut list: Vec<_> = blobs.iter().collect();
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
    let (shards, blobs) = load_layers(dir)?;
    let store = build(shards, &blobs, force)?;
    let out = dir.join("db.tlv");
    write_atomic(&out, &store.encode())?;
    Ok((store, out))
}

/// The interval-encoded database of `shards`. Per release index `i`, a present file sets bit `i` of its package,
/// and a file run to its end under the release's kernel settles its names, reads and loads at `i`. A file the
/// release lacks settles them as absent.
pub fn build(mut shards: Vec<Shard>, blobs: &Blobs, force: bool) -> Result<Store, DbError> {
    // one shard a year, the last given
    shards.reverse();
    shards.sort_by_key(|s| s.version.year);
    shards.dedup_by_key(|s| s.version.year);
    if shards.len() > 64 {
        return Err(DbError::Corrupt(format!("{} releases, at most 64", shards.len())));
    }
    if !force {
        shards = gate(shards);
    }
    let all = VerSet(u64::MAX >> (64 - shards.len().max(1)));
    let mut store = Store::new(Vec::new());
    let mut packages: BTreeMap<String, PackageFact> = BTreeMap::new();
    // per path: releases shipping it, releases whose run settled it, its newest package
    let mut paths: HashMap<&str, (VerSet, VerSet, &str)> = HashMap::new();
    // what each file did, with the releases it did it in; ordered, so a database is the same bytes every build
    let mut names: BTreeMap<(&str, &str, NameKind, Flags), VerSet> = BTreeMap::new();
    let mut reads: BTreeMap<(&str, &str, u8), VerSet> = BTreeMap::new();
    let mut loads: BTreeMap<(&str, &str), VerSet> = BTreeMap::new();
    let mut runs = Vec::new();
    for (i, shard) in shards.iter().enumerate() {
        store.versions.push(shard.version.clone());
        let mut r = Runs::default();
        for f in &shard.files {
            let base = f.path.rsplit('/').next().unwrap_or(&f.path);
            let p = packages.entry(base.to_string()).or_default();
            p.presence.present = p.presence.present.with(i);
            let (date, ver) = f.ident.clone().unwrap_or_default();
            if p.idents.last().is_none_or(|(_, d, v)| (d, v) != (&date, &ver)) {
                p.idents.push((shard.version.year, date, ver));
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
                let set = names.entry((name.as_str(), path, *kind, *flags)).or_default();
                *set = set.with(i);
            }
            for (name, bits) in &blob.reads {
                let set = reads.entry((name.as_str(), path, *bits)).or_default();
                *set = set.with(i);
            }
            for loaded in &blob.loads {
                let set = loads.entry((path, loaded.as_str())).or_default();
                *set = set.with(i);
            }
        }
        runs.push(r);
    }
    // a file's row is known where its run settled, where the file is missing, and where seen
    let presence = |path: &str, present: VerSet| {
        let (shipped, settled, _) = paths.get(path).copied().unwrap_or_default();
        Presence { present, known: settled.or(shipped.not_in(all)).or(present) }
    };
    let provider = |path: &str| {
        let package = paths.get(path).map_or("", |p| p.2);
        Provider { file: path.into(), package: package.into() }
    };
    for ((name, path, kind, flags), present) in names {
        store.add(name, provider(path), kind, flags, presence(path, present));
    }
    for ((name, path, bits), present) in reads {
        store.add_read(name, provider(path), bits, presence(path, present));
    }
    for ((by, loaded), present) in loads {
        store.add_load(by, provider(loaded), presence(by, present));
    }
    for p in packages.values_mut() {
        p.presence.known = all;
    }
    store.packages = packages.into_iter().collect();
    store.runs = runs;
    Ok(store)
}

/// What `extract` runs alone: packages and classes.
fn runnable(path: &str) -> bool {
    path.ends_with(".sty") || path.ends_with(".cls")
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

/// The TeX input files of a tree: what `\input`, `\usepackage` and fonts read.
const INPUTS: [&str; 8] = ["sty", "cls", "def", "clo", "cfg", "tex", "ltx", "fd"];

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
        .or_else(|| root.components().rev().find_map(|c| c.as_os_str().to_str()?.parse().ok()))
        .ok_or_else(|| DbError::Corrupt(format!("{}: no TeX Live year", root.display())))?;
    let latex = std::fs::read_to_string(dist.join("tex/latex/base/latex.ltx")).unwrap_or_default();
    let braced = |m| crate::caches::distribution::braced_after(&latex, m).unwrap_or_default();
    let kernel_date = braced("\\fmtversion").replace('/', "-");
    let release = format!("{kernel_date} patch level {}", braced("\\def\\patch@level"));
    let owners: HashMap<String, String> = super::tlpdb::read(root)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|p| p.files.into_iter().map(move |(_, f)| (f, p.name.clone())))
        .filter_map(|(f, p)| Some((f.strip_prefix("texmf-dist/")?.to_string(), p)))
        .collect();
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(dist.join("tex")).into_iter().flatten() {
        let path = entry.path();
        if !entry.file_type().is_file() || !path.extension().is_some_and(|e| INPUTS.iter().any(|i| e == *i)) {
            continue;
        }
        let bytes = std::fs::read(path)?;
        let rel = path.strip_prefix(&dist).unwrap_or(path).to_string_lossy().replace('\\', "/");
        let package = owners.get(&rel).cloned().unwrap_or_default();
        let ident = ident(&String::from_utf8_lossy(&bytes[..bytes.len().min(16384)]));
        files.push(FileRow { path: rel, package, digest: crate::util::digest::bytes_hash(&bytes), ident });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let version = VersionInfo { year: year as u16, id: id.to_string(), kernel_date, release };
    Ok(Shard { extractor: EXTRACTOR.into(), version, files })
}

/// The date and version of a file's identification, as written:
/// `\ProvidesPackage{x}[2020/01/01 v1.2 text]` or `\ProvidesExplPackage{x}{date}{version}{text}`,
/// either possibly across `%`-ended lines. A date given by a macro is none.
pub fn ident(text: &str) -> Option<(String, String)> {
    let at = text.find("\\Provides")?;
    let rest = &text[at + 9..];
    let (word, rest) = rest.split_at(rest.find(|c: char| !c.is_ascii_alphabetic())?);
    let flat: String =
        rest.lines().take(6).map(|l| l.split('%').next().unwrap_or(l).trim()).collect::<Vec<_>>().join(" ");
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

/// The line that runs `file` (a `.sty` or `.cls` base name; none: the kernel and article).
fn document(file: Option<&str>) -> String {
    let (class, package) = match file.and_then(|f| f.rsplit_once('.')) {
        Some((c, "cls")) => (c, String::new()),
        Some((p, _)) => ("article", format!("\\usepackage{{{p}}}")),
        None => ("article", String::new()),
    };
    format!("\\documentclass{{{class}}}{package}\\begin{{document}}\\gdef\\satextlvend{{}}\\end{{document}}\n")
}

/// Runs `file` (none: the kernel) on the installation `root`: what each file read did, by path below `texmf-dist`.
/// A run that stopped early, or read no complete kernel, settles nothing.
pub fn probe(root: &Path, file: Option<&str>) -> Vec<(String, Blob)> {
    probe_in(&[root.join("texmf-dist")], file)
}

/// [`probe`] over the trees `dists`, searched in order; paths are below the tree holding the file.
pub fn probe_in(dists: &[PathBuf], file: Option<&str>) -> Vec<(String, Blob)> {
    let mut cfg = crate::Config::default();
    cfg.texmf.roots = dists.to_vec();
    (cfg.texmf.kpsewhich, cfg.texmf.fallback) = (false, false);
    let a = crate::Machine::analyze(&document(file), None, &cfg);
    let ended = a.env.peek(a.interner.lookup("satextlvend").map_or(u32::MAX, |s| s.0)).is_some();
    let status = match (ended, a.format.as_ref().is_none_or(|f| f.complete())) {
        (true, true) => Status::Ok,
        (false, _) => Status::Partial("the run stopped before the document's end".into()),
        (_, false) => Status::Partial("the kernel was read in part".into()),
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
        Blob::at(&mut out, f.clone(), &status).names.push((
            a.interner.name(d.name).to_string(),
            NameKind::Option,
            Flags::default(),
        ));
        options.insert((d.name, f));
    }
    for l in &a.facts.loads {
        if let (Some(by), Some(loaded)) = (rel(l.span.file as usize), l.file.and_then(|f| rel(f as usize))) {
            Blob::at(&mut out, by, &status).loads.push(loaded);
        }
    }
    for slot in 0..a.env.slots.len() as u32 {
        let Some(b) = a.env.peek(slot) else { continue };
        let sym = crate::engine::tex::Sym(slot);
        let name = a.interner.name(sym);
        // satex's own names (a register addressed by number, markers): no file defines them
        if name.starts_with(crate::analysis::machine::REGISTER_PREFIX) {
            continue;
        }
        let Some(kind) = kind(name, &b.meaning) else { continue };
        let files: Vec<String> = b.defs.iter().filter_map(|n| rel(a.graph.vertex(*n)?.span.file as usize)).collect();
        // the kernel's cache keeps no definition sites: in the kernel's own run, what has none is the format's
        let files = match files.is_empty() && file.is_none() {
            true => vec![KERNEL.to_string()],
            false => files,
        };
        for f in files {
            if !options.contains(&(sym, f.clone())) {
                Blob::at(&mut out, f, &status).names.push((name.to_string(), kind, Flags::default()));
            }
        }
    }
    out.values_mut().for_each(Blob::tidy);
    out.into_iter().collect()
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
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub year: u16,
    pub files: usize,
    pub ran: usize,
    pub reused: usize,
    pub failed: Vec<(String, String)>,
    pub seconds: f64,
}

/// An installation's snapshot name: its path and its package database's time, which
/// `tlmgr update` changes.
pub fn tree_id(root: &Path) -> String {
    let stamp = std::fs::metadata(root.join("tlpkg/texlive.tlpdb")).and_then(|m| m.modified()).ok();
    let stamp = stamp.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    format!("{}@{stamp}", root.display())
}

/// On demand: runs those of `packages` (`tikz`, `beamer.cls`) of the installation
/// `root` that no layer has run yet, then rebuilds `<cache>/tlver/db.tlv`. What was
/// never run stays unknown, so a lint may ask before or after.
pub fn on_demand(cache: &Path, root: &Path, packages: &[String]) -> Result<Report, DbError> {
    let out = dir(cache);
    let e = Extract {
        root: root.to_path_buf(),
        out: out.clone(),
        id: tree_id(root),
        jobs: 4,
        timeout: std::time::Duration::from_secs(120),
        only: packages.to_vec(),
        files_only: false,
    };
    let report = extract(&e)?;
    build_dir(&out, false)?;
    Ok(report)
}

/// Runs one probe as a child process (`satex cache tlver probe`): a run that
/// crashes or overruns costs only its own file.
fn child(root: &Path, file: Option<&str>, timeout: std::time::Duration) -> Result<Vec<(String, Blob)>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["cache", "tlver", "probe", "--root"])
        .arg(root)
        .args(file.map(|f| ["--package", f]).into_iter().flatten());
    let end = std::time::Instant::now() + timeout;
    let late = || (std::time::Instant::now() > end).then(|| format!("over {} s", timeout.as_secs()));
    let out = crate::util::process::output_unless(&mut cmd, late).map_err(|e| e.to_string())?;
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
    let (shards, mut blobs) = local.load()?;
    blobs.extend(Layer(e.out.join("base")).load()?.1);
    // a release already walked under this id is not walked again: on demand runs only the files asked
    let shard = match shards.into_iter().find(|s| s.version.id == e.id) {
        Some(s) => s,
        None => walk(&e.root, &e.id)?,
    };
    let kernel = shard.version.kernel_date.clone();
    let digest: HashMap<&str, u64> = shard.files.iter().map(|f| (f.path.as_str(), f.digest)).collect();
    let settled = |path: &str, blobs: &Blobs| {
        digest.get(path).and_then(|d| blobs.get(&(*d, kernel.clone()))).is_some_and(|b| b.status == Status::Ok)
    };
    let mut todo: Vec<(Option<String>, String)> = vec![(None, KERNEL.into())];
    if !e.files_only {
        for f in &shard.files {
            let base = f.path.rsplit('/').next().unwrap_or(&f.path);
            if runnable(&f.path)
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
    todo.retain(|(_, path)| !settled(path, &blobs));
    report.reused = before - todo.len();
    let add = |blobs: &mut Blobs, (path, blob): (String, Blob)| {
        if let Some(d) = digest.get(path.as_str()) {
            match blobs.entry((*d, kernel.clone())) {
                std::collections::hash_map::Entry::Occupied(mut o) => join(o.get_mut(), blob),
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert(blob);
                }
            }
        }
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let run = |(file, path): (Option<String>, String)| (path, child(&e.root, file.as_deref(), e.timeout));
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
                while let Some(job) = queue.lock().ok().and_then(|mut q| q.pop_front()) {
                    if tx.send(run(job)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        for (n, (path, result)) in rx.iter().enumerate() {
            report.ran += 1;
            match result {
                Ok(found) => found.into_iter().for_each(|f| add(&mut blobs, f)),
                Err(why) => {
                    add(&mut blobs, (path.clone(), Blob::new(Status::Failed(why.clone()))));
                    report.failed.push((path, why));
                }
            }
            if n % 100 == 99 {
                local.save_blobs(&blobs).ok();
                eprintln!("tlver {}: {} of {} run", shard.version.year, n + 1, before - report.reused);
            }
        }
    });
    local.save_blobs(&blobs)?;
    local.save_shard(&shard)?;
    report.seconds = start.elapsed().as_secs_f64();
    Ok(report)
}
