//! Which TeX Live releases ship a file, date, control sequence or option. The
//! database is built offline (`satex cache tlver extract`). Each fact is three-valued
//! per release: unsettled by extraction means unknown, never absent.

pub mod extract;
pub mod format;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub use format::{Db, Flags, LinkFact, Runs, Store};

pub type Year = u16;

/// The identity of the extractor: a database written by another one is stale.
pub const EXTRACTOR: &str = "tlver-5";

/// A set of releases: bit `i` is the `i`-th of [`TlDb::versions`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
pub struct VerSet(pub u64);

/// How many releases a [`VerSet`] holds.
pub const MAX_RELEASES: usize = u64::BITS as usize;

impl VerSet {
    /// The set of the releases at `indices`.
    pub fn of(indices: impl IntoIterator<Item = usize>) -> Self {
        indices.into_iter().fold(Self::default(), Self::with)
    }
    /// The set of all of `n` releases, `n` up to [`u64::BITS`] (at least one).
    pub fn all(n: usize) -> Self {
        VerSet(u64::MAX >> (MAX_RELEASES - n.max(1)))
    }
    pub fn has(self, i: usize) -> bool {
        i < MAX_RELEASES && self.0 >> i & 1 == 1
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
        (0..MAX_RELEASES).filter(move |&i| self.has(i))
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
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
    /// Defined by a macro of the file when it runs (`\draw` by `tikzpicture`'s start): seen, never settled absent.
    Inner,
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
    pub flags: Flags,
    pub presence: Presence,
}

/// A `.sty`/`.cls`/... by its file name: the releases shipping it, and its
/// identification line where it changed (`from` year, date, version).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageFact {
    pub presence: Presence,
    pub idents: Vec<(Year, String, String)>,
    /// The releases `\DeclareRelease` names, where they changed (`from` year): what `[=name]` may roll back to.
    pub releases: Vec<(Year, Vec<String>)>,
}

pub trait TlDb {
    fn versions(&self) -> &[VersionInfo];
    /// The releases of the database in `min..=max`, or those of `list` when it is not empty.
    fn select(&self, min: Option<Year>, max: Option<Year>, list: &[Year]) -> VerSet {
        let ok = |y: Year| {
            if list.is_empty() { min.is_none_or(|m| y >= m) && max.is_none_or(|m| y <= m) } else { list.contains(&y) }
        };
        VerSet::of(self.versions().iter().enumerate().filter(|(_, v)| ok(v.year)).map(|(i, _)| i))
    }
    /// The releases whose `file` (by its base name) defines some name here: where a release ships a file and
    /// none is recorded, its run saw nothing, and a name's absence there says nothing. `None` where not told.
    fn defining(&self, _file: &str) -> Option<VerSet> {
        None
    }
    /// Every provider of `cs`, written with or without its backslash.
    fn name(&self, cs: &str) -> &[NameFact];
    /// `foo.sty` / `foo.cls`.
    fn package(&self, file: &str) -> Option<&PackageFact>;
    /// The files that read `cs` without defining it first. Empty where the runs recorded no reads:
    /// an answer from this is unknown unless the reader's presence is settled.
    fn readers(&self, _cs: &str) -> &[LinkFact] {
        &[]
    }
    /// The files `file` (`foo.sty`, or a path) loads.
    fn loads(&self, _file: &str) -> &[LinkFact] {
        &[]
    }
    /// How far each release was extracted, as [`TlDb::versions`].
    fn runs(&self) -> &[Runs] {
        &[]
    }
    /// Whether `file` declares `opt` (`\DeclareOption` makes `\ds@opt`, kept as an option row although
    /// `\ProcessOptions` relaxes it). Never
    /// absent while the file is present: `opt` may be a key or fall to `\DeclareOption*`.
    fn option(&self, file: &str, opt: &str) -> Presence {
        let gone = self.package(file).map_or(VerSet::default(), |p| p.presence.present.not_in(p.presence.known));
        let seen = self
            .name(&format!("ds@{opt}"))
            .iter()
            .filter(|f| f.provider.file.rsplit('/').next() == Some(file))
            .fold(VerSet::default(), |s, f| s.or(f.presence.present));
        Presence { present: seen, known: seen.or(gone) }
    }
    /// Whether `file` takes the release `name` that `\usepackage{p}[=name]` rolls back to: LaTeX stops
    /// on a name a file that declares releases does not know (ltfiles "Rollback"). Never present where the file is not.
    fn release(&self, file: &str, name: &str) -> Presence {
        let Some(p) = self.package(file) else { return Presence::default() };
        let declared = |i: usize| {
            let year = self.versions()[i].year;
            let at = p.releases.iter().filter(|(from, _)| *from <= year).max_by_key(|(from, _)| *from);
            // a file that declares no release takes any request: only a declared list can lack the name
            at.is_none_or(|(_, names)| names.is_empty() || names.iter().any(|n| n == name))
        };
        Presence { present: VerSet::of(p.presence.present.iter().filter(|&i| declared(i))), known: p.presence.known }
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
            DbError::Missing(p) => {
                write!(f, "no TeX Live version database at {}: `satex cache tlver fetch` downloads one", p.display())
            }
            DbError::Corrupt(why) => write!(f, "corrupt TeX Live version database: {why}"),
            DbError::Stale(found) => write!(
                f,
                "TeX Live version database from {found}, need {EXTRACTOR}: `satex cache tlver fetch`, or remove the old layer and extract again"
            ),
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
    // noted as read, also where there is none: findings kept from a run hold only for the database they saw
    let bytes = crate::project::overlay::read_bytes(&path).map_err(|_| DbError::Missing(path))?;
    Ok(Box::new(Db::open(bytes)?))
}

/// An in-memory database for tests, round-tripped through the file format.
pub mod testdb {
    use super::*;

    /// Which section a row goes to: a name with its kind and flags, a read with its parts, a load.
    #[derive(Clone, Copy)]
    enum Row {
        Name(NameKind, Flags),
        Read(u8),
        Load,
    }

    /// Key, file, section, releases holding it, releases that did not settle it.
    type Fact = (String, String, Row, Vec<Year>, Vec<Year>);
    /// A package: its name, the releases holding it, and (release, date, version) per release.
    type PackageRow = (String, Vec<Year>, Vec<(Year, String, String)>);

    #[derive(Default)]
    pub struct Mem {
        versions: Vec<VersionInfo>,
        facts: Vec<Fact>,
        packages: Vec<PackageRow>,
        runs: Vec<(Year, Runs)>,
        releases: Vec<(String, Year, Vec<String>)>,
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
        fn fact(mut self, key: &str, file: &str, row: Row, years: &[Year], unknown: &[Year]) -> Self {
            self.facts.push((key.into(), file.into(), row, years.to_vec(), unknown.to_vec()));
            self
        }
        /// `cs` defined by `file` in `years`, settled in every release.
        pub fn name(self, cs: &str, file: &str, kind: NameKind, years: &[Year]) -> Self {
            self.fact(cs, file, Row::Name(kind, Flags::default()), years, &[])
        }
        /// As [`Mem::name`], with `unknown` releases not settled.
        pub fn name_unknown(self, cs: &str, file: &str, kind: NameKind, years: &[Year], unknown: &[Year]) -> Self {
            self.fact(cs, file, Row::Name(kind, Flags::default()), years, unknown)
        }
        /// As [`Mem::name`], written as `flags` say.
        pub fn flagged(self, cs: &str, file: &str, kind: NameKind, flags: u8, years: &[Year]) -> Self {
            self.fact(cs, file, Row::Name(kind, Flags(flags)), years, &[])
        }
        /// `file` reads `cs` (parts `bits`) in `years`.
        pub fn read(self, cs: &str, file: &str, bits: u8, years: &[Year]) -> Self {
            self.fact(cs, file, Row::Read(bits), years, &[])
        }
        /// `by` (a path) loads `file` in `years`.
        pub fn load(self, by: &str, file: &str, years: &[Year]) -> Self {
            self.fact(by, file, Row::Load, years, &[])
        }
        /// `file` (`foo.sty`) shipped in `years` with these identification changes.
        pub fn package(mut self, file: &str, years: &[Year], idents: &[(Year, &str, &str)]) -> Self {
            let idents = idents.iter().map(|(y, d, v)| (*y, d.to_string(), v.to_string())).collect();
            self.packages.push((file.into(), years.to_vec(), idents));
            self
        }
        /// How far release `year` was extracted; without, a release records no runs.
        pub fn runs(mut self, year: Year, runs: Runs) -> Self {
            self.runs.push((year, runs));
            self
        }
        /// `file` declares the releases `names` from `year` on.
        pub fn releases(mut self, file: &str, year: Year, names: &[&str]) -> Self {
            self.releases.push((file.into(), year, names.iter().map(|n| n.to_string()).collect()));
            self
        }
        pub fn store(mut self) -> Store {
            self.versions.sort_by_key(|v| v.year);
            let all = VerSet::all(self.versions.len());
            let set = |ys: &[Year]| {
                VerSet::of(self.versions.iter().enumerate().filter(|(_, v)| ys.contains(&v.year)).map(|(i, _)| i))
            };
            let mut store = Store::new(self.versions.clone());
            if !self.runs.is_empty() {
                let at = |v: &VersionInfo| self.runs.iter().find(|r| r.0 == v.year).map(|r| r.1.clone());
                store.runs = self.versions.iter().map(|v| at(v).unwrap_or_default()).collect();
            }
            for (key, file, row, years, unknown) in &self.facts {
                let package = file.rsplit('/').nth(1).unwrap_or_default().to_string();
                let present = set(years);
                let presence = Presence { present, known: present.or(set(unknown).not_in(all)) };
                let provider = Provider { file: file.clone(), package };
                match *row {
                    Row::Name(kind, flags) => store.add(key, provider, kind, flags, presence),
                    Row::Read(bits) => store.add_read(key, provider, bits, presence),
                    Row::Load => store.add_load(key, provider, presence),
                }
            }
            for (file, years, idents) in self.packages {
                let releases = self.releases.iter().filter(|(f, ..)| *f == file).map(|(_, y, n)| (*y, n.clone()));
                let presence = Presence { present: set(&years), known: all };
                let fact = PackageFact { presence, idents, releases: releases.collect() };
                store.packages.push((file, fact));
            }
            store
        }
        pub fn build(self) -> Db {
            Db::open(self.store().encode()).expect("a fresh store opens")
        }
    }
}
