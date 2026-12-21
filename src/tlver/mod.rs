//! Which TeX Live releases ship a file, a package date, a control sequence or an
//! option: one database built offline from real trees (`satex tlver extract`)
//! and asked at lint time, with no TeX run per release. Every fact is
//! three-valued per release: a release whose extraction did not settle it is
//! unknown, never absent.

pub mod extract;
pub mod format;
pub mod tlpdb;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub use format::{Db, Store};

pub type Year = u16;

/// The identity of the extractor: a database written by another one is stale.
pub const EXTRACTOR: &str = "tlver-1";

/// A set of releases: bit `i` is the `i`-th of [`TlDb::versions`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
pub struct VerSet(pub u64);

impl VerSet {
    pub fn has(self, i: usize) -> bool {
        i < 64 && self.0 >> i & 1 == 1
    }
    pub fn and(self, o: Self) -> Self {
        Self(self.0 & o.0)
    }
    pub fn or(self, o: Self) -> Self {
        Self(self.0 | o.0)
    }
    pub fn with(self, i: usize) -> Self {
        Self(self.0 | 1 << i)
    }
    /// The releases of `known` outside this set: where it is definitely missing.
    pub fn not_in(self, known: Self) -> Self {
        Self(known.0 & !self.0)
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn iter(self) -> impl Iterator<Item = usize> {
        (0..64).filter(move |&i| self.has(i))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Avail {
    Yes,
    No,
    Unknown,
}

/// `present`: the releases a fact was seen in; `known`: those whose extraction
/// settled it. Present implies known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    pub present: VerSet,
    pub known: VerSet,
}

impl Presence {
    pub fn at(&self, i: usize) -> Avail {
        match (self.present.has(i), self.known.has(i)) {
            (true, _) => Avail::Yes,
            (false, true) => Avail::No,
            _ => Avail::Unknown,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionInfo {
    pub year: Year,
    /// The snapshot: an image digest or a tree's path.
    pub id: String,
    /// `\fmtversion` as `YYYY-MM-DD`.
    pub kernel_date: String,
    /// The LaTeX2e release line, with its patch level.
    pub release: String,
}

/// What a control sequence is. `Other` covers char constants and the
/// registers without their own kind (`\skip`, `\toks`, ...).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NameKind {
    Macro,
    Primitive,
    Count,
    Dimen,
    Box,
    Env,
    L3,
    Option,
    Other,
}

/// A file of the tree (`tex/latex/x/x.sty`) and its TeX Live package.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Provider {
    pub file: String,
    pub package: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameFact {
    pub provider: Provider,
    pub kind: NameKind,
    pub presence: Presence,
}

/// A `.sty`/`.cls`/... by its file name: the releases shipping it, and its
/// identification line where it changed (`from` year, date, version).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageFact {
    pub presence: Presence,
    pub idents: Vec<(Year, String, String)>,
}

pub trait TlDb {
    fn versions(&self) -> &[VersionInfo];
    /// The releases of the database in `min..=max`, or those of `list` when it is not empty.
    fn select(&self, min: Option<Year>, max: Option<Year>, list: &[Year]) -> VerSet {
        let ok = |y: Year| {
            if list.is_empty() { min.is_none_or(|m| y >= m) && max.is_none_or(|m| y <= m) } else { list.contains(&y) }
        };
        self.versions().iter().enumerate().filter(|(_, v)| ok(v.year)).fold(VerSet::default(), |s, (i, _)| s.with(i))
    }
    /// Every provider of `cs`, written with or without its backslash.
    fn name(&self, cs: &str) -> &[NameFact];
    /// `foo.sty` / `foo.cls`.
    fn package(&self, file: &str) -> Option<&PackageFact>;
    /// Whether `file` declares option `opt` (`\DeclareOption` makes `\ds@opt`). Never
    /// definitely absent while the file is present: an option may also be a key or
    /// fall to `\DeclareOption*`.
    fn option(&self, file: &str, opt: &str) -> Presence {
        let gone = self.package(file).map_or(VerSet::default(), |p| p.presence.present.not_in(p.presence.known));
        let seen = self
            .name(&format!("ds@{opt}"))
            .iter()
            .filter(|f| f.provider.file.rsplit('/').next() == Some(file))
            .fold(VerSet::default(), |s, f| s.or(f.presence.present));
        Presence { present: seen, known: seen.or(gone) }
    }
    /// The oldest release shipping `file` dated `date` or later (any of `/`, `-`, `.`).
    fn first_with_date(&self, file: &str, date: &str) -> Option<Year> {
        let want = digits(date);
        let p = self.package(file)?;
        let mut years: Vec<Year> =
            p.presence.present.iter().filter_map(|i| self.versions().get(i)).map(|v| v.year).collect();
        years.sort_unstable();
        years.into_iter().find(|&y| {
            let at = p.idents.iter().filter(|(from, ..)| *from <= y).max_by_key(|(from, ..)| *from);
            at.is_some_and(|(_, d, _)| !d.is_empty() && digits(d) >= want)
        })
    }
}

/// A date's digits: `2022/01/01` and `2022-01-01` compare alike.
fn digits(date: &str) -> String {
    date.chars().filter(char::is_ascii_digit).collect()
}

#[derive(Debug)]
pub enum DbError {
    Missing(PathBuf),
    Corrupt(String),
    /// Written by extractor `found`, this build reads [`EXTRACTOR`].
    Stale(String),
    Io(std::io::Error),
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbError::Missing(p) => write!(f, "no TeX Live version database at {}", p.display()),
            DbError::Corrupt(why) => write!(f, "corrupt TeX Live version database: {why}"),
            DbError::Stale(found) => write!(f, "TeX Live version database from {found}, need {EXTRACTOR}"),
            DbError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for DbError {}

impl From<std::io::Error> for DbError {
    fn from(e: std::io::Error) -> Self {
        DbError::Io(e)
    }
}

/// The database of a cache directory: `<cache>/tlver/db.tlv`.
pub fn load(cache: &Path) -> Result<Box<dyn TlDb>, DbError> {
    let path = cache.join("tlver/db.tlv");
    let bytes = std::fs::read(&path).map_err(|_| DbError::Missing(path))?;
    Ok(Box::new(Db::open(bytes)?))
}

/// An in-memory database for tests, round-tripped through the file format.
pub mod testdb {
    use super::*;

    /// A name: its text, its provider, its kind, the releases holding it and those that settled it.
    type NameRow = (String, String, NameKind, Vec<Year>, Vec<Year>);
    /// A package: its name, the releases holding it, and (release, date, version) per release.
    type PackageRow = (String, Vec<Year>, Vec<(Year, String, String)>);

    #[derive(Default)]
    pub struct Mem {
        versions: Vec<VersionInfo>,
        names: Vec<NameRow>,
        packages: Vec<PackageRow>,
    }

    impl Mem {
        pub fn new() -> Self {
            Self::default()
        }
        pub fn version(mut self, year: Year, kernel_date: &str) -> Self {
            let id = format!("mem-{year}");
            self.versions.push(VersionInfo { year, id, kernel_date: kernel_date.into(), release: kernel_date.into() });
            self
        }
        /// `cs` defined by `file` in `years`, settled in every release.
        pub fn name(self, cs: &str, file: &str, kind: NameKind, years: &[Year]) -> Self {
            self.name_unknown(cs, file, kind, years, &[])
        }
        /// As [`Mem::name`], with `unknown` releases not settled.
        pub fn name_unknown(mut self, cs: &str, file: &str, kind: NameKind, years: &[Year], unknown: &[Year]) -> Self {
            self.names.push((cs.into(), file.into(), kind, years.to_vec(), unknown.to_vec()));
            self
        }
        /// `file` (`foo.sty`) shipped in `years` with these identification changes.
        pub fn package(mut self, file: &str, years: &[Year], idents: &[(Year, &str, &str)]) -> Self {
            let idents = idents.iter().map(|(y, d, v)| (*y, d.to_string(), v.to_string())).collect();
            self.packages.push((file.into(), years.to_vec(), idents));
            self
        }
        pub fn store(mut self) -> Store {
            self.versions.sort_by_key(|v| v.year);
            let all = VerSet(u64::MAX >> (64 - self.versions.len().max(1)));
            let set = |ys: &[Year]| {
                self.versions
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| ys.contains(&v.year))
                    .fold(VerSet::default(), |s, (i, _)| s.with(i))
            };
            let mut store = Store::new(self.versions.clone());
            for (cs, file, kind, years, unknown) in &self.names {
                let package = file.rsplit('/').nth(1).unwrap_or_default().to_string();
                let present = set(years);
                let known = present.or(set(unknown).not_in(all));
                store.add(cs, Provider { file: file.clone(), package }, *kind, Presence { present, known });
            }
            for (file, years, idents) in self.packages {
                let fact = PackageFact { presence: Presence { present: set(&years), known: all }, idents };
                store.packages.push((file, fact));
            }
            store
        }
        pub fn build(self) -> Db {
            Db::open(self.store().encode()).expect("a fresh store opens")
        }
    }
}

#[cfg(test)]
mod tests;
