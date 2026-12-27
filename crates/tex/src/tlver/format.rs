//! The database file: a zstd header (releases, files, packages, runs, section bounds) and three keyed
//! sections in hash buckets, each bucket its own zstd frame, decoded on first use. A lookup decodes one
//! bucket of a few hundred keys.
//!
//! | Section | Key | Row |
//! |---|---|---|
//! | `names` | control sequence | providing file, kind, [`Flags`], releases |
//! | `reads` | control sequence | reading file, the parts read ([`Link::bits`]), releases |
//! | `loads` | loading file's base name (`x.sty`) | loaded file, releases |

use super::{DbError, EXTRACTOR, NameFact, NameKind, PackageFact, Presence, Provider, TlDb, VersionInfo};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

const MAGIC: &[u8; 8] = b"SATEXTLV";
/// The magic and the header frame's length, before the frame.
const PREFIX: usize = MAGIC.len() + size_of::<u64>();
/// Keys per bucket, about: a lookup decodes only its bucket.
const PER_BUCKET: usize = 256;
/// Small files over write speed: a database is written once and read often.
pub const ZSTD_LEVEL: i32 = 19;

/// How a file wrote a name, one bit each; 0 is "not recorded". The footprint of a run fills them:
/// `BLIND` wrote without reading the name first (`\def`), `TEST` read whether it is defined
/// (`\newcommand`, `\providecommand`), `TEXT` read its meaning (a patch), `CERTAIN` on every path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Flags(pub u8);

impl Flags {
    pub const BLIND: u8 = 1;
    pub const TEST: u8 = 2;
    pub const TEXT: u8 = 4;
    pub const CERTAIN: u8 = 8;
}

/// One name's fact as stored: its provider by index into [`Store::files`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Raw {
    pub file: u32,
    pub kind: NameKind,
    pub flags: Flags,
    pub presence: Presence,
}

/// A row of `reads` or `loads`: the other file by index into [`Store::files`], and `bits`
/// (`reads`: the parts read, as the footprint's read kinds; `loads`: 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub file: u32,
    pub bits: u8,
    pub presence: Presence,
}

/// A [`Link`] with its file resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkFact {
    pub provider: Provider,
    pub bits: u8,
    pub presence: Presence,
}

/// How far one release was extracted: files whose run reached its end, stopped early or failed
/// (with why), `.sty`/`.cls` never run, and other files no run read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runs {
    pub settled: u32,
    pub partial: Vec<(u32, String)>,
    pub failed: Vec<(u32, String)>,
    pub unrun: u32,
    pub unread: u32,
}

/// The whole database, as `build` assembles it and the file holds it.
#[derive(Clone, Debug, Default)]
pub struct Store {
    pub extractor: String,
    pub versions: Vec<VersionInfo>,
    pub files: Vec<Provider>,
    pub packages: Vec<(String, PackageFact)>,
    /// Per release, as [`Store::versions`].
    pub runs: Vec<Runs>,
    pub names: HashMap<String, Vec<Raw>>,
    pub reads: HashMap<String, Vec<Link>>,
    pub loads: HashMap<String, Vec<Link>>,
    /// Each provider's place in `files`.
    ids: HashMap<Provider, u32>,
}

#[derive(Serialize, Deserialize)]
struct Header {
    /// First, so a file of another extractor is told apart before the rest is decoded.
    extractor: String,
    versions: Vec<VersionInfo>,
    files: Vec<Provider>,
    packages: Vec<(String, PackageFact)>,
    runs: Vec<Runs>,
    /// Per section: its start in the body, then each bucket's end.
    names: Vec<u64>,
    reads: Vec<u64>,
    loads: Vec<u64>,
}

/// A name without its backslash; `\\` alone is the name `\\`.
fn bare(cs: &str) -> &str {
    cs.strip_prefix('\\').filter(|r| !r.is_empty()).unwrap_or(cs)
}

fn bucket(name: &str, n: usize) -> usize {
    (crate::util::digest::bytes_hash(name.as_bytes()) % n as u64) as usize
}

fn pack<T: Serialize>(value: &T) -> Vec<u8> {
    let raw = postcard::to_allocvec(value).expect("postcard encodes plain data");
    zstd::bulk::compress(&raw, ZSTD_LEVEL).expect("zstd compresses a buffer")
}

fn unpack<T: for<'a> Deserialize<'a>>(bytes: &[u8]) -> Result<T, DbError> {
    let raw = zstd::stream::decode_all(bytes).map_err(|e| DbError::Corrupt(e.to_string()))?;
    postcard::from_bytes(&raw).map_err(|e| DbError::Corrupt(e.to_string()))
}

/// The extractor a postcard value starting with its name was written by. Bytes of a format
/// before the name came first read as some older one, never as this one.
pub fn extractor_of(raw: &[u8]) -> String {
    match postcard::take_from_bytes::<String>(raw) {
        Ok((e, _)) if e.starts_with("tlver-") => e,
        _ => "an older extractor".into(),
    }
}

/// Appends `map`'s buckets to `body`: the section's bounds.
fn section<R: Serialize>(map: &HashMap<String, Vec<R>>, body: &mut Vec<u8>) -> Vec<u64> {
    let n = (map.len() / PER_BUCKET).max(1);
    let mut buckets: Vec<Vec<(&String, &Vec<R>)>> = (0..n).map(|_| Vec::new()).collect();
    for (key, rows) in map {
        buckets[bucket(key, n)].push((key, rows));
    }
    let mut bounds = vec![body.len() as u64];
    for mut b in buckets {
        b.sort_by(|x, y| x.0.cmp(y.0));
        body.extend(pack(&b));
        bounds.push(body.len() as u64);
    }
    bounds
}

/// Adds `row` under `key`, or joins its presence into the row `same` finds.
fn join<R>(rows: &mut Vec<R>, row: R, same: impl Fn(&R) -> bool, presence: impl Fn(&mut R) -> &mut Presence) {
    let mut row = row;
    let p = *presence(&mut row);
    match rows.iter_mut().find(|r| same(r)) {
        Some(r) => {
            let q = presence(r);
            q.present = q.present.or(p.present);
            q.known = q.known.or(p.known);
        }
        None => rows.push(row),
    }
}

impl Store {
    pub fn new(versions: Vec<VersionInfo>) -> Store {
        Store { extractor: EXTRACTOR.into(), versions, ..Store::default() }
    }

    /// `provider`'s index in [`Store::files`].
    pub fn file(&mut self, provider: Provider) -> u32 {
        let next = self.files.len() as u32;
        let file = *self.ids.entry(provider.clone()).or_insert(next);
        if file == next {
            self.files.push(provider);
        }
        file
    }

    /// Adds `cs` (backslash dropped) as provided by `provider`; facts of one
    /// name, provider, kind and flags join.
    pub fn add(&mut self, cs: &str, provider: Provider, kind: NameKind, flags: Flags, presence: Presence) {
        let file = self.file(provider);
        let rows = self.names.entry(bare(cs).to_string()).or_default();
        let row = Raw { file, kind, flags, presence };
        join(rows, row, |r| r.file == file && r.kind == kind && r.flags == flags, |r| &mut r.presence);
    }

    /// `reader` reads `cs` (the parts in `bits`) before or without writing it.
    pub fn add_read(&mut self, cs: &str, reader: Provider, bits: u8, presence: Presence) {
        let file = self.file(reader);
        let rows = self.reads.entry(bare(cs).to_string()).or_default();
        join(rows, Link { file, bits, presence }, |r| r.file == file && r.bits == bits, |r| &mut r.presence);
    }

    /// The file `by` (a path) loads `loaded`.
    pub fn add_load(&mut self, by: &str, loaded: Provider, presence: Presence) {
        let file = self.file(loaded);
        let rows = self.loads.entry(by.rsplit('/').next().unwrap_or(by).to_string()).or_default();
        join(rows, Link { file, bits: 0, presence }, |r| r.file == file, |r| &mut r.presence);
    }

    /// Keeps what a run over the files `keep` names (base names) asks: their definitions and the
    /// engines' primitives. Reads and loads go. Releases, files and packages stay, so a package
    /// missing from a release is still told. The dropped files count as not run, so an answer about
    /// all of TeX Live (`texlive-name-clash`) says it is partial.
    pub fn restrict(&mut self, keep: &std::collections::HashSet<String>) {
        let kept: Vec<bool> = self
            .files
            .iter()
            .map(|p| {
                p.file.starts_with(super::extract::ENGINES)
                    || keep.contains(p.file.rsplit('/').next().unwrap_or(&p.file))
            })
            .collect();
        self.names.retain(|_, rows| {
            rows.retain(|r| kept.get(r.file as usize) == Some(&true));
            !rows.is_empty()
        });
        self.reads.clear();
        self.loads.clear();
        let dropped = kept.iter().filter(|k| !**k).count() as u32;
        for r in &mut self.runs {
            r.unrun += dropped;
            r.partial.retain(|(f, _)| kept.get(*f as usize) == Some(&true));
            r.failed.retain(|(f, _)| kept.get(*f as usize) == Some(&true));
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::new();
        let names = section(&self.names, &mut body);
        let reads = section(&self.reads, &mut body);
        let loads = section(&self.loads, &mut body);
        let mut packages = self.packages.clone();
        packages.sort_by(|a, b| a.0.cmp(&b.0));
        let header = pack(&Header {
            extractor: self.extractor.clone(),
            versions: self.versions.clone(),
            files: self.files.clone(),
            packages,
            runs: self.runs.clone(),
            names,
            reads,
            loads,
        });
        let mut out = MAGIC.to_vec();
        out.extend((header.len() as u64).to_le_bytes());
        out.extend(header);
        out.extend(body);
        out
    }
}

/// A section opened: its bounds and its buckets, decoded on first use.
struct Section<F> {
    bounds: Vec<u64>,
    buckets: Vec<OnceLock<HashMap<String, Vec<F>>>>,
}

impl<F> Section<F> {
    fn new(bounds: Vec<u64>, body: usize) -> Option<Self> {
        let ok =
            bounds.len() >= 2 && bounds.windows(2).all(|w| w[0] <= w[1]) && bounds[bounds.len() - 1] as usize <= body;
        ok.then(|| Section { buckets: (1..bounds.len()).map(|_| OnceLock::new()).collect(), bounds })
    }

    fn get<R: for<'a> Deserialize<'a>>(&self, body: &[u8], key: &str, fact: impl Fn(R) -> F) -> &[F] {
        let i = bucket(key, self.buckets.len());
        let map = self.buckets[i].get_or_init(|| {
            let raw: Vec<(String, Vec<R>)> =
                unpack(&body[self.bounds[i] as usize..self.bounds[i + 1] as usize]).unwrap_or_default();
            raw.into_iter().map(|(k, rs)| (k, rs.into_iter().map(&fact).collect())).collect()
        });
        map.get(key).map_or(&[][..], Vec::as_slice)
    }
}

/// An opened database: header decoded, sections on demand.
pub struct Db {
    header: Header,
    body: Vec<u8>,
    names: Section<NameFact>,
    reads: Section<LinkFact>,
    loads: Section<LinkFact>,
    defining: OnceLock<HashMap<String, super::VerSet>>,
}

impl Db {
    pub fn open(bytes: Vec<u8>) -> Result<Db, DbError> {
        let corrupt = || DbError::Corrupt("truncated".into());
        if bytes.get(..MAGIC.len()) != Some(MAGIC.as_slice()) {
            return Err(DbError::Corrupt("not a tlver database".into()));
        }
        let len =
            u64::from_le_bytes(bytes.get(MAGIC.len()..PREFIX).ok_or_else(corrupt)?.try_into().map_err(|_| corrupt())?)
                as usize;
        let frame = bytes.get(PREFIX..PREFIX + len).ok_or_else(corrupt)?;
        let raw = zstd::stream::decode_all(frame).map_err(|e| DbError::Corrupt(e.to_string()))?;
        let extractor = extractor_of(&raw);
        if extractor != EXTRACTOR {
            return Err(DbError::Stale(extractor));
        }
        let header: Header = postcard::from_bytes(&raw).map_err(|e| DbError::Corrupt(e.to_string()))?;
        let body = bytes[PREFIX + len..].to_vec();
        let n = body.len();
        if header.loads.last().is_some_and(|&e| e as usize != n) {
            return Err(corrupt());
        }
        let (names, reads, loads) = (
            Section::new(header.names.clone(), n).ok_or_else(corrupt)?,
            Section::new(header.reads.clone(), n).ok_or_else(corrupt)?,
            Section::new(header.loads.clone(), n).ok_or_else(corrupt)?,
        );
        Ok(Db { header, body, names, reads, loads, defining: OnceLock::new() })
    }

    fn provider(&self, file: u32) -> Provider {
        self.header.files.get(file as usize).cloned().unwrap_or_default()
    }

    fn link(&self, l: Link) -> LinkFact {
        LinkFact { provider: self.provider(l.file), bits: l.bits, presence: l.presence }
    }

    pub fn packages(&self) -> &[(String, PackageFact)] {
        &self.header.packages
    }

    pub fn files(&self) -> &[Provider] {
        &self.header.files
    }
}

impl TlDb for Db {
    fn versions(&self) -> &[VersionInfo] {
        &self.header.versions
    }
    fn defining(&self, file: &str) -> Option<super::VerSet> {
        let base = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
        let all = self.defining.get_or_init(|| {
            let mut all: HashMap<String, super::VerSet> = HashMap::new();
            for bounds in self.header.names.windows(2) {
                let raw: Vec<(String, Vec<Raw>)> = self
                    .body
                    .get(bounds[0] as usize..bounds[1] as usize)
                    .and_then(|b| unpack(b).ok())
                    .unwrap_or_default();
                for row in raw.into_iter().flat_map(|(_, rows)| rows) {
                    let Some(provider) = self.header.files.get(row.file as usize) else { continue };
                    let set = all.entry(base(&provider.file)).or_default();
                    *set = set.or(row.presence.present);
                }
            }
            all
        });
        all.get(&base(file)).copied()
    }
    fn name(&self, cs: &str) -> &[NameFact] {
        let fact =
            |r: Raw| NameFact { provider: self.provider(r.file), kind: r.kind, flags: r.flags, presence: r.presence };
        self.names.get(&self.body, bare(cs), fact)
    }
    fn package(&self, file: &str) -> Option<&PackageFact> {
        let p = &self.header.packages;
        p.binary_search_by(|(f, _)| f.as_str().cmp(file)).ok().map(|i| &p[i].1)
    }
    fn readers(&self, cs: &str) -> &[LinkFact] {
        self.reads.get(&self.body, bare(cs), |l| self.link(l))
    }
    fn loads(&self, file: &str) -> &[LinkFact] {
        self.loads.get(&self.body, file.rsplit('/').next().unwrap_or(file), |l| self.link(l))
    }
    fn runs(&self) -> &[Runs] {
        &self.header.runs
    }
}
