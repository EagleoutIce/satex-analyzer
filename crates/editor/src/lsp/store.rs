//! Packages the installation lacks, downloaded into satex's own TeX tree ([`downloads`]) once the user allows it
//! (`texmf.missing`). A TeX Live repository says which package ships a file, what it needs and the SHA-512 of its
//! archive (`tlpkg/texlive.tlpdb`, TeX Live guide § 6). Nothing here runs a program of a package or writes outside
//! that tree, and no installation is touched.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::caches::distribution::downloads;
use crate::project::archive;
use crate::project::config::{Archive, Config, Consent, TemplatesConfig, record_scalar};

/// What the repository says of one package.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Package {
    pub name: String,
    /// Bytes of its archive.
    pub size: u64,
    sha512: String,
    needs: Vec<String>,
}

/// The repository's package list, as far as a download asks it.
#[derive(Debug, Default)]
pub struct Catalog {
    packages: BTreeMap<String, Package>,
    /// Each file a run may read, by its name without folders: the package that ships it.
    files: BTreeMap<String, String>,
    /// The TeX Live release it is of.
    release: Option<u32>,
}

/// How near a file is to what `\usepackage` finds: LaTeX's tree, the shared one, any other below `tex/`, the rest.
fn rank(path: &str) -> usize {
    ["tex/latex/", "tex/generic/", "tex/"].iter().position(|tree| path.starts_with(tree)).unwrap_or(3)
}

impl Catalog {
    /// Reads `texlive.tlpdb`: paragraphs of `key value` lines, a list's files on lines that start with a blank.
    pub fn parse(text: &str) -> Catalog {
        let mut out = Catalog::default();
        let mut best: BTreeMap<&str, (usize, &str)> = BTreeMap::new();
        for block in text.split("\n\n") {
            let (mut package, mut list) = (Package::default(), "");
            for line in block.lines() {
                if let Some(file) = line.strip_prefix(' ') {
                    let path = file.split(' ').next().unwrap_or_default();
                    let path = ["RELOC/", "texmf-dist/"].iter().find_map(|top| path.strip_prefix(top));
                    if let Some(path) = path.filter(|_| list == "runfiles") {
                        let said = (rank(path), block.lines().next().unwrap_or_default());
                        let held = best.entry(path.rsplit('/').next().unwrap_or(path)).or_insert(said);
                        *held = said.min(*held);
                    }
                    continue;
                }
                let (key, value) = line.split_once(' ').unwrap_or((line, ""));
                list = key;
                match key {
                    "name" => package.name = value.to_string(),
                    "containersize" => package.size = value.parse().unwrap_or_default(),
                    "containerchecksum" => package.sha512 = value.to_string(),
                    "depend" => match value.strip_prefix("release/") {
                        Some(year) => out.release = year.parse().ok(),
                        None => package.needs.push(value.to_string()),
                    },
                    _ => {}
                }
            }
            // `00texlive…` configures the installer, `x.ARCH` and `x.x86_64-linux` are programs
            if !package.sha512.is_empty() && plain(&package.name) {
                out.packages.insert(package.name.clone(), package);
            }
        }
        let owner = |line: &str| line.strip_prefix("name ").map(str::to_string);
        let files = best.into_iter().filter_map(|(file, (_, line))| Some((file.to_string(), owner(line)?)));
        out.files = files.filter(|(_, package)| out.packages.contains_key(package)).collect();
        out
    }

    /// The package that ships `file`.
    pub fn provides(&self, file: &str) -> Option<&Package> {
        self.packages.get(self.files.get(file)?)
    }

    /// The packages of `files` and all they need that `have` does not say is there, by name. A collection a package
    /// needs is not followed: it is a choice of packages, no part of one.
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

/// Whether `name` is a package's: it goes into an address and a file name.
fn plain(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !name.starts_with("00texlive")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_+".contains(c))
}

/// How long a package list is taken as the repository's: what it lacks is asked for again after that.
const FRESH: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

fn write(at: &Path, data: &[u8]) -> std::io::Result<()> {
    at.parent().map_or(Ok(()), crate::util::private_dir)?;
    crate::util::write_atomic(at, data)
}

/// Keeps the answer to [`Store::question`] in the user's config `global`. Else why not, and what to write there.
pub fn answered(choice: Consent, global: Option<&Path>) -> Result<(), String> {
    global
        .ok_or_else(|| "no global config directory".to_string())
        .and_then(|file| record_scalar(file, &["texmf"], "missing", choice.as_str()))
        .map_err(|why| format!("{why}. Set `texmf.missing: {}` in your global config to keep it", choice.as_str()))
}

/// What [`Store::bring`] did.
#[derive(Debug, Default)]
pub struct Brought {
    /// Whether a package was fetched. Only then does another run read more, so runs that follow one another end.
    pub arrived: bool,
    /// The files whose package did not.
    pub lacking: Vec<String>,
}

/// Why an archive is no package here.
enum Refused {
    /// It is not the one the package list names: the list may be older than the archive.
    Digest(String),
    Other(String),
}

/// Where satex keeps the packages it downloads, and what it may fetch.
pub struct Store<'c> {
    tree: PathBuf,
    repository: &'c str,
    limits: &'c Archive,
}

impl<'c> Store<'c> {
    /// `None` without a cache folder.
    pub fn new(cfg: &'c Config) -> Option<Store<'c>> {
        let tree = downloads(cfg.cache.dir.as_deref())?;
        Some(Store { tree, repository: cfg.texmf.repository.trim_end_matches('/'), limits: &cfg.archive })
    }

    /// The server the packages come from, for a question; a folder is named whole.
    fn host(&self) -> &str {
        let rest = self.repository.strip_prefix("https://");
        rest.map_or(self.repository, |rest| rest.split('/').next().unwrap_or(rest))
    }

    /// The question whether satex may download what holds `files`, without the answers' names.
    pub fn question(&self, files: &[String]) -> String {
        let (some, rest) = files.split_at(files.len().min(4));
        let more = if rest.is_empty() { String::new() } else { format!(" and {} more", rest.len()) };
        format!(
            "not installed: {}{more}. May satex download missing packages from {} into its own folder, now and later?",
            some.join(", "),
            self.host()
        )
    }

    /// Downloads the packages `files` lie in and those they need, and `say`s what failed and what arrived.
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

    /// Downloads `packages` and `say`s how it went: how many came, and whether one is not as the `kept` list says, which
    /// a newer one may.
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

    /// Whether `package` was downloaded whole.
    fn has(&self, package: &str) -> bool {
        plain(package) && self.record(package).is_file()
    }

    /// `path` of the repository: over HTTPS, or from its `file://` folder.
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

    /// The repository's package list and whether it is the one kept beside the tree for [`FRESH`]. `renew`: a new one.
    fn catalog(&self, renew: bool) -> Result<(Catalog, bool), String> {
        let kept =
            self.tree.with_file_name(format!("{}.tlpdb.xz", crate::util::digest::sha256(self.repository.as_bytes())));
        let age = std::fs::metadata(&kept).and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok());
        let held = age.filter(|age| !renew && *age < FRESH).and_then(|_| crate::util::read_whole(&kept).ok());
        if let Some(Ok(catalog)) = held.map(|packed| self.read_catalog(&packed)) {
            return Ok((catalog, true));
        }
        let packed = self.bytes("tlpkg/texlive.tlpdb.xz")?;
        let catalog = self.read_catalog(&packed)?;
        // not kept: asked again next time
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

    /// Downloads `package` into the tree. An archive that is not the one `catalog` names is refused before it is read.
    fn fetch(&self, catalog: &Catalog, package: &Package) -> Result<(), Refused> {
        let bytes = self.bytes(&format!("archive/{}.tar.xz", package.name)).map_err(Refused::Other)?;
        if !crate::util::digest::sha512(&bytes).eq_ignore_ascii_case(&package.sha512) {
            let why = format!("{}: the archive's SHA-512 is not the one the package list names", package.name);
            return Err(Refused::Digest(why));
        }
        self.unpack(catalog, package, &bytes).map_err(|why| Refused::Other(format!("{}: {why}", package.name)))
    }

    /// Writes the files of `package`, packed in `bytes`, into the tree.
    fn unpack(&self, catalog: &Catalog, package: &Package, bytes: &[u8]) -> Result<(), String> {
        let files = archive::files(bytes, self.limits).map_err(|e| e.to_string())?;
        // a relocatable package's files lie at the top, beside the installer's own `tlpkg`
        let kept = files.iter().filter(|(path, _)| !path.starts_with("tlpkg"));
        let mut written = Vec::new();
        for (path, data) in kept {
            let path = path.strip_prefix("texmf-dist").unwrap_or(path);
            write(&self.tree.join(path), data).map_err(|e| format!("{}: {e}", path.display()))?;
            written.push(path.to_string_lossy().replace('\\', "/"));
        }
        // the release the tree stands for, as an installation says it
        if let Some(year) = catalog.release {
            let line = format!("TeX Live (packages downloaded by satex) version {year}\n");
            write(&self.tree.with_file_name("release-texlive.txt"), line.as_bytes()).map_err(|e| e.to_string())?;
        }
        // last, so that a broken download is no package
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
        name tint\ndepend hue\ncontainersize 4\ncontainerchecksum bb\nrunfiles size=1\n RELOC/tex/latex/tint/tint.sty\n\n\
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
        // `hue` and `tint` need each other, a collection and a program are no part of them
        assert_eq!(names(&[], &["hue.sty"]), ["hue", "tint"]);
        assert_eq!(names(&["tint"], &["hue.sty", "nosuch.sty"]), ["hue"]);
        // a missing file is no wish for the package of that name
        assert!(names(&[], &["hue", "hue.png"]).is_empty());
        // LaTeX's tree before a script's, and documentation is no file a run reads
        assert_eq!(list.provides("shared.tex").unwrap().name, "hue");
        assert!(list.provides("readme.tex").is_none());
        assert_eq!(list.release, Some(2026));
    }
}
