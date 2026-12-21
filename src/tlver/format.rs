//! The database file: a zstd header (releases, files, packages, bucket offsets)
//! and the names in hash buckets, each its own zstd frame, decoded on first use.
//! A lookup decodes one bucket of a few hundred names.

use super::{DbError, EXTRACTOR, NameFact, NameKind, PackageFact, Presence, Provider, TlDb, VersionInfo};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

const MAGIC: &[u8; 8] = b"SATEXTLV";
/// Names per bucket, about: a bucket decodes in well under a millisecond.
const PER_BUCKET: usize = 256;

/// One name's fact as stored: its provider by index into [`Store::files`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Raw {
    pub file: u32,
    pub kind: NameKind,
    pub presence: Presence,
}

/// The whole database, as `build` assembles it and the file holds it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Store {
    pub extractor: String,
    pub versions: Vec<VersionInfo>,
    pub files: Vec<Provider>,
    pub packages: Vec<(String, PackageFact)>,
    pub names: HashMap<String, Vec<Raw>>,
    /// Each provider's place in `files`.
    #[serde(skip)]
    ids: HashMap<Provider, u32>,
}

#[derive(Serialize, Deserialize)]
struct Header {
    extractor: String,
    versions: Vec<VersionInfo>,
    files: Vec<Provider>,
    packages: Vec<(String, PackageFact)>,
    /// Each bucket's end in the body.
    ends: Vec<u64>,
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
    zstd::bulk::compress(&raw, 19).expect("zstd compresses a buffer")
}

fn unpack<T: for<'a> Deserialize<'a>>(bytes: &[u8]) -> Result<T, DbError> {
    let raw = zstd::stream::decode_all(bytes).map_err(|e| DbError::Corrupt(e.to_string()))?;
    postcard::from_bytes(&raw).map_err(|e| DbError::Corrupt(e.to_string()))
}

impl Store {
    pub fn new(versions: Vec<VersionInfo>) -> Store {
        Store { extractor: EXTRACTOR.into(), versions, ..Store::default() }
    }

    /// Adds `cs` (backslash dropped) as provided by `provider`; facts of one
    /// name, provider and kind join.
    pub fn add(&mut self, cs: &str, provider: Provider, kind: NameKind, presence: Presence) {
        let next = self.files.len() as u32;
        let file = *self.ids.entry(provider.clone()).or_insert(next);
        if file == next {
            self.files.push(provider);
        }
        let facts = self.names.entry(bare(cs).to_string()).or_default();
        match facts.iter_mut().find(|r| r.file == file && r.kind == kind) {
            Some(r) => {
                r.presence.present = r.presence.present.or(presence.present);
                r.presence.known = r.presence.known.or(presence.known);
            }
            None => facts.push(Raw { file, kind, presence }),
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let n = (self.names.len() / PER_BUCKET).max(1);
        let mut buckets: Vec<Vec<(&String, &Vec<Raw>)>> = vec![Vec::new(); n];
        for (name, facts) in &self.names {
            buckets[bucket(name, n)].push((name, facts));
        }
        let (mut body, mut ends) = (Vec::new(), Vec::new());
        for mut b in buckets {
            b.sort_by(|x, y| x.0.cmp(y.0));
            body.extend(pack(&b));
            ends.push(body.len() as u64);
        }
        let mut packages = self.packages.clone();
        packages.sort_by(|a, b| a.0.cmp(&b.0));
        let header = pack(&Header {
            extractor: self.extractor.clone(),
            versions: self.versions.clone(),
            files: self.files.clone(),
            packages,
            ends,
        });
        let mut out = MAGIC.to_vec();
        out.extend((header.len() as u64).to_le_bytes());
        out.extend(header);
        out.extend(body);
        out
    }
}

type Bucket = HashMap<String, Vec<NameFact>>;

/// An opened database: header decoded, name buckets on demand.
pub struct Db {
    header: Header,
    body: Vec<u8>,
    buckets: Vec<OnceLock<Bucket>>,
}

impl Db {
    pub fn open(bytes: Vec<u8>) -> Result<Db, DbError> {
        let corrupt = || DbError::Corrupt("truncated".into());
        if bytes.get(..8) != Some(MAGIC.as_slice()) {
            return Err(DbError::Corrupt("not a tlver database".into()));
        }
        let len = u64::from_le_bytes(bytes.get(8..16).ok_or_else(corrupt)?.try_into().map_err(|_| corrupt())?) as usize;
        let header: Header = unpack(bytes.get(16..16 + len).ok_or_else(corrupt)?)?;
        if header.extractor != EXTRACTOR {
            return Err(DbError::Stale(header.extractor));
        }
        let body = bytes[16 + len..].to_vec();
        if header.ends.last().is_some_and(|&e| e as usize != body.len()) || header.ends.is_empty() {
            return Err(corrupt());
        }
        let buckets = header.ends.iter().map(|_| OnceLock::new()).collect();
        Ok(Db { header, body, buckets })
    }

    fn bucket(&self, i: usize) -> &Bucket {
        self.buckets[i].get_or_init(|| {
            let start = if i == 0 { 0 } else { self.header.ends[i - 1] as usize };
            let raw: Vec<(String, Vec<Raw>)> =
                unpack(&self.body[start..self.header.ends[i] as usize]).unwrap_or_default();
            let fact = |r: Raw| NameFact {
                provider: self.header.files.get(r.file as usize).cloned().unwrap_or_default(),
                kind: r.kind,
                presence: r.presence,
            };
            raw.into_iter().map(|(n, rs)| (n, rs.into_iter().map(fact).collect())).collect()
        })
    }

    /// Every name and its facts: for reports, decodes all buckets.
    pub fn all_names(&self) -> impl Iterator<Item = (&String, &Vec<NameFact>)> {
        (0..self.buckets.len()).flat_map(|i| self.bucket(i).iter())
    }

    pub fn packages(&self) -> &[(String, PackageFact)] {
        &self.header.packages
    }
}

impl TlDb for Db {
    fn versions(&self) -> &[VersionInfo] {
        &self.header.versions
    }
    fn name(&self, cs: &str) -> &[NameFact] {
        let cs = bare(cs);
        self.bucket(bucket(cs, self.buckets.len())).get(cs).map_or(&[][..], Vec::as_slice)
    }
    fn package(&self, file: &str) -> Option<&PackageFact> {
        let p = &self.header.packages;
        p.binary_search_by(|(f, _)| f.as_str().cmp(file)).ok().map(|i| &p[i].1)
    }
}
