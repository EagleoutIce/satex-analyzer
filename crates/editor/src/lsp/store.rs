//! Packages the installation lacks, downloaded into satex's own TeX tree ([`downloads`]) once the user allows it
//! (`texmf.missing`). A TeX Live repository says which package ships a file, what it needs and the SHA-512 of its
//! archive (`tlpkg/texlive.tlpdb`, TeX Live guide § 6). Nothing here runs a program of a package or writes outside
//! that tree, and no installation is touched.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::caches::distribution::downloads;
use crate::plugins::provider::{packages::FileKind, texlive};
use crate::project::archive;
use crate::project::config::{Archive, Config, Consent, TemplatesConfig, record_scalar};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Package {
    pub name: String,
    pub size: u64,
    sha512: String,
    needs: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Catalog {
    packages: BTreeMap<String, Package>,
    files: BTreeMap<String, String>,
    release: Option<u32>,
}

fn rank(path: &str) -> usize {
    ["tex/latex/", "tex/generic/", "tex/"].iter().position(|tree| path.starts_with(tree)).unwrap_or(3)
}

impl Catalog {
    pub fn parse(text: &str) -> Catalog {
        let mut out = Catalog::default();
        let mut best: BTreeMap<String, (usize, String)> = BTreeMap::new();
        for package in texlive::parse(text) {
            for path in package.files.iter().filter(|f| f.kind == FileKind::Run).filter_map(|f| f.path.in_tree()) {
                let (file, said) = (path.rsplit('/').next().unwrap_or(path), (rank(path), &package.name));
                if best.get(file).is_none_or(|(rank, name)| said < (*rank, name)) {
                    best.insert(file.to_string(), (said.0, said.1.clone()));
                }
            }
            let year = package.needs.iter().find_map(|need| need.strip_prefix("release/"));
            out.release = year.and_then(|year| year.parse().ok()).or(out.release);
            // `00texlive…` configures the installer, `x.x86_64-linux` is programs
            let Some(sha512) = package.sha512.filter(|sum| !sum.is_empty() && plain(&package.name)) else { continue };
            let (name, size, needs) = (package.name, package.size.unwrap_or_default(), package.needs);
            out.packages.insert(name.clone(), Package { name, size, sha512, needs });
        }
        let files = best.into_iter().map(|(file, (_, package))| (file, package));
        out.files = files.filter(|(_, package)| out.packages.contains_key(package)).collect();
        out
    }

    pub fn provides(&self, file: &str) -> Option<&Package> {
        self.packages.get(self.files.get(file)?)
    }

    /// a collection a package needs is not followed: it is a choice of packages, no part of one
    pub fn plan(&self, files: &[String], have: impl Fn(&str) -> bool) -> Vec<&Package> {
        let mut todo: Vec<&Package> = files.iter().filter_map(|file| self.provides(file)).collect();
        let (mut seen, mut out) = (BTreeSet::new(), BTreeMap::new());
        while let Some(package) = todo.pop() {
            if !seen.insert(&package.name) || have(&package.name) {
                continue;
            }
            let part = |name: &&String| !name.starts_with("collection-") && !name.starts_with("scheme-");
            todo.extend(package.needs.iter().filter(part).filter_map(|name| self.packages.get(name)));
            out.insert(&package.name, package);
        }
        out.into_values().collect()
    }
}

/// it goes into an address and a file name
fn plain(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !name.starts_with("00texlive")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_+".contains(c))
}

const FRESH: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

fn write(at: &Path, data: &[u8]) -> std::io::Result<()> {
    at.parent().map_or(Ok(()), crate::util::private_dir)?;
    crate::util::write_atomic(at, data)
}

pub fn answered(choice: Consent, global: Option<&Path>) -> Result<(), String> {
    global
        .ok_or_else(|| "no global config directory".to_string())
        .and_then(|file| record_scalar(file, &["texmf"], "missing", choice.as_str()))
        .map_err(|why| format!("{why}. Set `texmf.missing: {}` in your global config to keep it", choice.as_str()))
}

#[derive(Debug, Default)]
pub struct Brought {
    /// Another run is made only when a package arrived, which is what ends the chain of runs.
    pub arrived: bool,
    pub lacking: Vec<String>,
}

enum Refused {
    Digest(String),
    Other(String),
}

pub struct Store<'c> {
    tree: PathBuf,
    repository: &'c str,
    limits: &'c Archive,
}

impl<'c> Store<'c> {
    pub fn new(cfg: &'c Config) -> Option<Store<'c>> {
        let tree = downloads(cfg.cache.dir.as_deref())?;
        Some(Store { tree, repository: cfg.texmf.repository.trim_end_matches('/'), limits: &cfg.archive })
    }

    fn host(&self) -> &str {
        let rest = self.repository.strip_prefix("https://");
        rest.map_or(self.repository, |rest| rest.split('/').next().unwrap_or(rest))
    }

    pub fn question(&self, files: &[String]) -> String {
        let (some, rest) = files.split_at(files.len().min(4));
        let more = if rest.is_empty() { String::new() } else { format!(" and {} more", rest.len()) };
        format!(
            "not installed: {}{more}. May satex download missing packages from {} into its own folder, now and later?",
            some.join(", "),
            self.host()
        )
    }

    pub fn bring(&self, files: &[String], say: &mut dyn FnMut(&str)) -> Brought {
        let mut brought = Brought::default();
        // an archive newer than the kept list is refused once, then read by the list of today
        for renew in [false, true] {
            let (catalog, kept) = match self.catalog(renew) {
                Ok(found) => found,
                Err(why) => {
                    say(&format!("no package downloaded: {why}"));
                    break;
                }
            };
            let lacks = |file: &&String| catalog.provides(file).is_none_or(|package| !self.has(&package.name));
            let (got, outdated) = self.fetch_all(&catalog, &catalog.plan(files, |name| self.has(name)), kept, say);
            brought.arrived |= got > 0;
            brought.lacking = files.iter().filter(lacks).cloned().collect();
            if !outdated {
                let unknown: Vec<&str> =
                    files.iter().filter(|file| catalog.provides(file).is_none()).map(String::as_str).collect();
                if !unknown.is_empty() {
                    say(&format!("no package at {} holds {}", self.host(), unknown.join(", ")));
                }
                break;
            }
        }
        brought
    }

    fn fetch_all(
        &self,
        catalog: &Catalog,
        packages: &[&Package],
        kept: bool,
        say: &mut dyn FnMut(&str),
    ) -> (usize, bool) {
        let (mut got, mut bytes, mut outdated) = (0, 0, false);
        for (i, package) in packages.iter().enumerate() {
            crate::util::progress::phase(&format!("downloading {} ({}/{})", package.name, i + 1, packages.len()));
            match self.fetch(catalog, package) {
                Ok(()) => (got, bytes) = (got + 1, bytes + package.size),
                Err(Refused::Digest(_)) if kept => outdated = true,
                Err(Refused::Digest(why) | Refused::Other(why)) => say(&why),
            }
        }
        crate::util::progress::finish();
        if got > 0 {
            let s = if got == 1 { "" } else { "s" };
            say(&format!("downloaded {got} package{s}, {:.1} MB, into {}", bytes as f64 / 1e6, self.tree.display()));
        }
        (got, outdated)
    }

    fn record(&self, package: &str) -> PathBuf {
        self.tree.with_file_name("installed").join(format!("{package}.json"))
    }

    fn has(&self, package: &str) -> bool {
        plain(package) && self.record(package).is_file()
    }

    fn bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        let url = format!("{}/{path}", self.repository);
        let got = match crate::util::url::from_file_url(&url) {
            Some(file) => crate::util::read_whole(file).map_err(|e| e.to_string()),
            None => {
                let limits = TemplatesConfig { timeout: 300, max_bytes: self.limits.max_size, ..Default::default() };
                super::templates::download(&url, &limits)
            }
        };
        got.map_err(|e| format!("{url}: {e}"))
    }

    fn catalog(&self, renew: bool) -> Result<(Catalog, bool), String> {
        let kept =
            self.tree.with_file_name(format!("{}.tlpdb.xz", crate::util::digest::sha256(self.repository.as_bytes())));
        let age = std::fs::metadata(&kept).and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok());
        let held = age.filter(|age| !renew && *age < FRESH).and_then(|_| crate::util::read_whole(&kept).ok());
        if let Some(Ok(catalog)) = held.map(|packed| self.read_catalog(&packed)) {
            return Ok((catalog, true));
        }
        let packed = self.bytes(&format!("{}.xz", texlive::LIST))?;
        let catalog = self.read_catalog(&packed)?;
        let _ = write(&kept, &packed);
        Ok((catalog, false))
    }

    fn read_catalog(&self, packed: &[u8]) -> Result<Catalog, String> {
        let text = archive::unpacked(packed, self.limits).map_err(|e| format!("{}: {e}", self.repository))?;
        let catalog = Catalog::parse(&String::from_utf8_lossy(&text));
        match catalog.packages.is_empty() {
            true => Err(format!("{}: its package list names no package", self.repository)),
            false => Ok(catalog),
        }
    }

    /// Security: an archive whose hash differs from the catalog's is refused before it is unpacked.
    fn fetch(&self, catalog: &Catalog, package: &Package) -> Result<(), Refused> {
        let bytes = self.bytes(&format!("archive/{}.tar.xz", package.name)).map_err(Refused::Other)?;
        if !crate::util::digest::sha512(&bytes).eq_ignore_ascii_case(&package.sha512) {
            let why = format!("{}: the archive's SHA-512 is not the one the package list names", package.name);
            return Err(Refused::Digest(why));
        }
        self.unpack(catalog, package, &bytes).map_err(|why| Refused::Other(format!("{}: {why}", package.name)))
    }

    fn unpack(&self, catalog: &Catalog, package: &Package, bytes: &[u8]) -> Result<(), String> {
        let files = archive::files(bytes, self.limits).map_err(|e| e.to_string())?;
        let kept = files.iter().filter(|(path, _)| !path.starts_with("tlpkg"));
        let mut written = Vec::new();
        for (path, data) in kept {
            let path = path.strip_prefix("texmf-dist").unwrap_or(path);
            write(&self.tree.join(path), data).map_err(|e| format!("{}: {e}", path.display()))?;
            written.push(path.to_string_lossy().replace('\\', "/"));
        }
        if let Some(year) = catalog.release {
            let line = format!("TeX Live (packages downloaded by satex) version {year}\n");
            write(&self.tree.with_file_name("release-texlive.txt"), line.as_bytes()).map_err(|e| e.to_string())?;
        }
        // written last, so that a broken download does not count as a package
        let record = serde_json::json!({ "sha512": package.sha512, "repository": self.repository, "files": written });
        write(&self.record(&package.name), record.to_string().as_bytes()).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "name 00texlive.config\ndepend release/2026\n\n\
        name hue\ndepend tint\ndepend collection-basic\ndepend hue.ARCH\ncontainersize 3\ncontainerchecksum aa\n\
        runfiles size=1\n texmf-dist/tex/latex/hue/hue.sty\n texmf-dist/tex/latex/hue/shared.tex\n\
        docfiles size=1\n texmf-dist/doc/latex/hue/readme.tex\n\n\
        name tint\nrelocated 1\ndepend hue\ncontainersize 4\ncontainerchecksum bb\n\
        runfiles size=1\n RELOC/tex/latex/tint/tint.sty\n\n\
        name other\ncontainersize 5\ncontainerchecksum cc\nrunfiles size=1\n texmf-dist/scripts/other/shared.tex\n\n\
        name hue.x86_64-linux\ncontainersize 5\ncontainerchecksum cc\n\n\
        name collection-basic\ncontainersize 5\ncontainerchecksum cc\ndepend other\n";

    #[test]
    fn a_plan_holds_what_the_files_need() {
        let list = Catalog::parse(LIST);
        let names = |have: &[&str], files: &[&str]| {
            let files: Vec<String> = files.iter().map(|f| f.to_string()).collect();
            list.plan(&files, |p| have.contains(&p)).iter().map(|p| p.name.clone()).collect::<Vec<_>>()
        };
        assert_eq!(names(&[], &["hue.sty"]), ["hue", "tint"]);
        assert_eq!(names(&["tint"], &["hue.sty", "nosuch.sty"]), ["hue"]);
        assert!(names(&[], &["hue", "hue.png"]).is_empty());
        assert_eq!(list.provides("shared.tex").unwrap().name, "hue");
        assert!(list.provides("readme.tex").is_none());
        assert_eq!(list.release, Some(2026));
    }
}
