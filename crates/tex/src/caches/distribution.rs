//! Which TeX installation to analyze against.

use crate::fixed::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::caches::format::{content_hash, default_cache_dir, digest};
use crate::plugins::{Platform, Provider};
use crate::util::kpathsea::Format;
use crate::util::stamp::Stamp;

const TEXMF_VARIABLES: [&str; 8] =
    ["TEXMFHOME", "TEXMFCONFIG", "TEXMFVAR", "TEXMFLOCAL", "TEXMFSYSCONFIG", "TEXMFSYSVAR", "TEXMFDIST", "TEXMFMAIN"];

named_enum! {
    /// How the installation's roots were found: `satex.yaml`, `kpsewhich`, a well-known path, or not found. Part of [`Distribution`].
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
    pub enum Discovery {
        /// Roots named in `satex.yaml`.
        Configured => "configured",
        /// Reported by `kpsewhich`.
        Kpsewhich => "kpsewhich",
        /// Found at a well-known installation path.
        Fallback => "fallback",
        /// Nothing found.
        None => "none",
    }
}

/// The installation a run resolved files against: roots, the year and LaTeX2e format version it reports, and how many
/// files [`discover`] indexed. [`crate::engine::loader::Resolver`] uses it to find packages and classes.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Distribution {
    pub roots: Vec<PathBuf>,
    pub discovery: Discovery,
    /// Where this installation's programs are; `None` where `PATH` has them ([`Distribution::program`]).
    pub bin: Option<PathBuf>,
    pub year: Option<u32>,
    pub format_version: Option<String>,
    pub indexed: usize,
    pub index_cached: bool,
    /// The file the index was read from or written to.
    pub index_cache: Option<PathBuf>,
    /// The bundle root among `roots`, if one was configured.
    pub bundle: Option<PathBuf>,
    /// The installation as the run found it.
    pub installation: Installation,
    /// [`Distribution::max_in_open`], once asked.
    #[serde(skip)]
    pub input_levels: OnceLock<usize>,
}

/// web2c's `max_in_open` (tex.ch `setup_bound_var`, `const_chk`): TeX's default, and its bounds.
const MAX_IN_OPEN: usize = 15;
use crate::engine::source::INF_MAX_IN_OPEN;
const SUP_MAX_IN_OPEN: usize = 127;

impl Distribution {
    /// The input files `program` may have open at a time: what `texmf.cnf` or the environment says, else TeX's
    /// default. Asked once, and only when a run nests deeply enough for it to matter.
    pub fn max_in_open(&self, program: &str) -> usize {
        *self.input_levels.get_or_init(|| {
            let request = &self.installation.request;
            let said = request.provider.filter(|_| request.use_kpsewhich).map(|provider| {
                let arguments = [format!("-progname={program}"), "-var-value=max_in_open".into()];
                request.asked(provider.locator(), &arguments, Vec::new())
            });
            let set = said.and_then(|said| said.parse::<usize>().ok());
            set.map_or(MAX_IN_OPEN, |n| n.clamp(INF_MAX_IN_OPEN, SUP_MAX_IN_OPEN))
        })
    }

    /// Where the installation's `tex` tree has the file `name`.
    pub fn tex_file(&self, name: &str) -> Option<PathBuf> {
        tex_file(&self.roots, name)
    }
}

/// The installation print: how the trees were asked for, and what each was indexed from. A name the trees do
/// not have is answered by their index, so no file's read shows that a package came. Whatever outlives its run
/// (a stored run, a kept verdict, a checkpoint) holds the print its run began with and stands while that does.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Installation {
    request: Request,
    trees: Arc<Vec<TreeStamp>>,
}

impl Installation {
    /// Whether a run now would find the same trees holding the same files. Costs the look at each tree's `ls-R`,
    /// or without one at each of its folders, and reads no index.
    pub fn stands(&self) -> bool {
        let (roots, _) = roots_for(&self.request, self.request.cache_dir().as_deref());
        roots.iter().map(PathBuf::as_path).eq(self.trees.iter().map(|t| Path::new(&t.root)))
            && self.trees.iter().all(TreeStamp::stands)
    }
}

impl Distribution {
    /// The installation, as a finding names it: the same whether its index was cached or not.
    pub fn describe(&self) -> String {
        let year = self.year.map_or_else(|| "unknown".into(), |y| y.to_string());
        let format = self.format_version.as_deref().unwrap_or("unknown");
        format!(
            "TeX Live {year}, LaTeX2e {format}, {} trees via {}, {} files indexed",
            self.roots.len(),
            self.discovery.as_str(),
            self.indexed,
        )
    }

    /// [`Distribution::describe`], and whether the index was cached: for a status line.
    pub fn status(&self) -> String {
        format!("{}{}", self.describe(), if self.index_cached { " (cached)" } else { "" })
    }
}

/// What to resolve a TeX installation from: configured roots, a `texlive_root`/year pair, and whether to ask
/// `kpsewhich`. [`discover`] returns the [`Trees`].
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Request {
    pub roots: Vec<PathBuf>,
    /// A directory laid out like `texmf-dist`: searched after `roots`. Alone, it replaces `kpsewhich` and the fallback paths.
    pub bundle: Option<PathBuf>,
    pub install_root: Option<PathBuf>,
    pub year: Option<u32>,
    pub use_kpsewhich: bool,
    /// Whether an unresolved installation may fall back to well-known system paths (`Platform::roots`, `$HOME/texmf`).
    /// Off simulates a machine with no TeX installation, for testing that path.
    pub probe_fallback: bool,
    pub provider: Option<Provider>,
    pub platform: Platform,
    pub cache: bool,
    pub cache_dir: Option<PathBuf>,
    /// The tree of the packages satex downloaded itself ([`downloads`]), searched after every other.
    pub downloads: Option<PathBuf>,
    /// Whether that tree is the whole installation (`texmf.packages: downloaded`).
    pub downloads_only: bool,
    /// The kpathsea search-path variables satex resolved ([`crate::project::paths::effective`]), passed to `kpsewhich`
    /// as its own environment so its lookups honor the same search.
    pub kpse_env: Vec<(String, String)>,
}

impl Request {
    /// Where its answers are kept.
    fn cache_dir(&self) -> Option<PathBuf> {
        self.cache.then(|| self.cache_dir.clone().or_else(default_cache_dir)).flatten()
    }

    /// What `locator` prints for `arguments`, empty for no answer. Kept, the empty one too, while the `texmf.cnf`
    /// files and the files of `read` stand.
    fn asked(&self, locator: &str, arguments: &[String], read: Vec<PathBuf>) -> String {
        let env = &self.kpse_env;
        let topic = format!("asked-{:08x}", digest(format!("{arguments:?} {env:?}").as_bytes()));
        let ask = || {
            let output = std::process::Command::new(locator)
                .args(arguments)
                .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                .output();
            output.map(|o| vec![String::from_utf8_lossy(&o.stdout).trim().to_string()]).unwrap_or_default()
        };
        let settings = || cnf_files(locator).into_iter().chain(read).collect();
        probed_under(locator, &topic, self.cache_dir().as_deref(), settings, ask).concat()
    }
}

/// A resolved TeX installation: its [`Distribution`] and the file-name index [`crate::engine::loader::Resolver`] searches.
#[derive(Clone)]
pub struct Trees {
    pub distribution: Distribution,
    index: Index,
}

impl Trees {
    /// Where `file` is: the first tree in search order that has it. A tree's `ls-R` may name a file since deleted;
    /// kpathsea passes over it, and so does this.
    pub fn get(&self, file: &str) -> Option<PathBuf> {
        self.index.tex.get(file).find(|path| path.is_file())
    }

    /// Where the font file `file` is ([`crate::engine::tfm::FONT_DIRECTORIES`]).
    pub fn font(&self, file: &str) -> Option<PathBuf> {
        self.index.fonts.get(file).find(|path| path.is_file())
    }

    /// Where a name with folders (`thumbnails/x.jpeg`) is: the first file of that name whose path ends in those folders,
    /// matched against each `ls-R`'s directories as kpathsea does. A name leaving its folder (`../x`, `/x`) is no tree's.
    /// The index keeps one file per name and tree, so a namesake elsewhere can hide it, and the name is then not found.
    pub fn get_under(&self, name: &str) -> Option<PathBuf> {
        use std::path::Component::Normal;
        let rel = Path::new(name);
        if !rel.components().all(|c| matches!(c, Normal(_))) {
            return None;
        }
        self.index.tex.get(rel.file_name()?.to_str()?).find(|path| path.ends_with(rel) && path.is_file())
    }
}

/// The installation's file names ending in `ext` under `dir` of each root, sorted: for `tex` the index a run searched,
/// read from memory once built; another tree (`bibtex/bst`) is walked.
pub fn names_with(roots: &[PathBuf], dir: &str, ext: &str) -> Vec<String> {
    let names: Vec<String> = match dir {
        "tex" => index_for(roots, None).0.tex.iter().map(|(name, _)| name.to_string()).collect(),
        _ => {
            let mut tree = HashMap::default();
            roots.iter().for_each(|root| walk(&root.join(dir), &mut tree, |_| ()));
            tree.into_keys().collect()
        }
    };
    let mut names: Vec<String> = names.iter().filter_map(|n| n.strip_suffix(ext)).map(str::to_string).collect();
    names.sort();
    names
}

/// kpathsea's database of a tree's files.
const LS_R: &str = "ls-R";

impl Distribution {
    /// The file `name` of `format` in the trees: as kpathsea says where it named them, else from the format's folder.
    pub fn find(&self, format: Format, name: &str) -> Option<PathBuf> {
        let request = &self.installation.request;
        let provider = request.provider.filter(|_| self.discovery == Discovery::Kpsewhich);
        let said = provider.and_then(Provider::kpsewhich).zip(format.asked()).map(|(locator, kind)| {
            let databases = self.roots.iter().map(|root| root.join(LS_R)).collect();
            PathBuf::from(request.asked(locator, &[format!("--format={kind}"), name.to_string()], databases))
        });
        // kpathsea looks in the working directory first, and knows no tree that satex adds
        let ours = said.filter(|path| self.roots.iter().any(|root| path.starts_with(root)) && path.is_file());
        ours.or_else(|| file_under(&self.roots, format, name))
    }
}

/// Where the installation's `tex` tree has the file `name`.
pub fn tex_file(roots: &[PathBuf], name: &str) -> Option<PathBuf> {
    let whole = match roots {
        [root] => index_around(root),
        _ => None,
    };
    let there = |path: &PathBuf| path.is_file() && (whole.is_none() || path.starts_with(&roots[0]));
    let index = whole.clone().unwrap_or_else(|| index_for(roots, None).0);
    index.tex.get(name).find(there)
}

/// Where the first of `roots` has the file `name` in the folder of `format`.
fn file_under(roots: &[PathBuf], format: Format, name: &str) -> Option<PathBuf> {
    roots.iter().find_map(|root| {
        let mut tree = HashMap::default();
        walk(&root.join(format.folder()), &mut tree, |_| ());
        tree.remove(name).map(|(_, path)| path)
    })
}

/// The installation's files ending in `ext`, with where the first tree has each, sorted by name.
pub fn files_with(roots: &[PathBuf], ext: &str) -> Vec<(String, PathBuf)> {
    let (index, _) = index_for(roots, None);
    first_with(&index.tex, ext).collect()
}

fn first_with<'a>(table: &'a Table, ext: &'a str) -> impl Iterator<Item = (String, PathBuf)> + 'a {
    let named = table.iter().filter(move |(name, _)| name.ends_with(ext));
    named.filter_map(|(name, mut paths)| Some((name.to_string(), paths.next()?)))
}

/// Where the first tree has the font file `name`.
pub fn font_file(roots: &[PathBuf], name: &str) -> Option<PathBuf> {
    index_for(roots, None).0.fonts.get(name).find(|path| path.is_file())
}

/// The trees' font files ending in `ext`, with where the first tree has each, sorted by name.
pub fn fonts_with(roots: &[PathBuf], ext: &str) -> Vec<(String, PathBuf)> {
    first_with(&index_for(roots, None).0.fonts, ext).collect()
}

/// Whether the index of `roots` (their ls-R files, the playground's bundle) names a file `name`.
pub fn has_file(roots: &[PathBuf], name: &str) -> bool {
    index_for(roots, None).0.tex.get(name).next().is_some()
}

/// What `roots` hold now, as a number: another once they are indexed anew, so what is made of the index knows when to rebuild.
pub fn index_id(roots: &[PathBuf]) -> u64 {
    index_for(roots, None).0.id
}

/// Where an installation would resolve from, without indexing its files: the roots [`discover`] would pick.
/// Cheap enough for `satex --version` to call on every run.
pub fn locate(request: &Request) -> (Vec<PathBuf>, Discovery) {
    roots_for(request, request.cache_dir().as_deref())
}

/// Find the trees for `request`, reusing the index when the roots repeat.
pub fn discover(request: &Request) -> Trees {
    let cache = request.cache_dir();
    let (roots, discovery) = roots_for(request, cache.as_deref());
    // A process outlives its trees' files: what it kept is checked once per run, here.
    crate::util::lock(cache_entries())
        .retain(|(known, index)| known != &roots || index.stamps.iter().all(TreeStamp::stands));
    let (index, index_cached) = index_for(&roots, cache.as_deref());
    let index_cache = cache.as_deref().map(|dir| index_cache_file(dir, &roots));
    let distribution = Distribution {
        year: request.year.or_else(|| roots.iter().find_map(|r| year_in(r).or_else(|| released(r)))),
        format_version: format_version(&index.tex),
        indexed: index.tex.count,
        index_cached,
        index_cache,
        bundle: request.bundle.clone().filter(|b| roots.contains(b)),
        installation: Installation { request: request.clone(), trees: index.stamps.clone() },
        bin: crate::caches::programs::bin(&roots, discovery),
        roots,
        discovery,
        input_levels: OnceLock::new(),
    };
    Trees { distribution, index }
}

type Roots = (Vec<PathBuf>, Discovery);

/// The TeX tree of the packages satex downloaded itself, under its cache folder `cache`, else the default one.
pub fn downloads(cache: Option<&Path>) -> Option<PathBuf> {
    Some(cache.map(Path::to_path_buf).or_else(default_cache_dir)?.join("packages").join("texmf-dist"))
}

fn roots_for(request: &Request, cache: Option<&Path>) -> Roots {
    let own = request.downloads.as_ref().filter(|tree| tree.is_dir());
    if request.downloads_only {
        return match own {
            Some(tree) => (vec![tree.clone()], Discovery::Configured),
            None => (Vec::new(), Discovery::None),
        };
    }
    let (mut roots, discovery) = installed_roots(request, cache);
    if let Some(tree) = own.filter(|tree| !roots.contains(tree)) {
        roots.push(tree.clone());
    }
    let discovery = if discovery == Discovery::None && !roots.is_empty() { Discovery::Configured } else { discovery };
    (roots, discovery)
}

fn installed_roots(request: &Request, cache: Option<&Path>) -> Roots {
    let Some(bundle) = request.bundle.as_ref().filter(|b| b.is_dir()) else {
        return roots_without_bundle(request, cache);
    };
    let (mut roots, discovery) = match request.roots.is_empty() {
        true => (Vec::new(), Discovery::None),
        false => roots_without_bundle(request, cache),
    };
    if !roots.contains(bundle) {
        roots.push(bundle.clone());
    }
    let discovery = if discovery == Discovery::None { Discovery::Configured } else { discovery };
    (roots, discovery)
}

fn roots_without_bundle(request: &Request, cache: Option<&Path>) -> Roots {
    if !request.roots.is_empty() {
        let roots: Vec<PathBuf> = request.roots.iter().filter(|r| r.is_dir()).cloned().collect();
        if !roots.is_empty() {
            return (roots, Discovery::Configured);
        }
    }
    if let (Some(install), Some(year)) = (&request.install_root, request.year) {
        let roots: Vec<PathBuf> = ["texmf-dist", "texmf-local", "../texmf-local"]
            .iter()
            .map(|tree| install.join(year.to_string()).join(tree))
            .filter(|p| p.is_dir())
            .collect();
        if !roots.is_empty() {
            return (roots, Discovery::Configured);
        }
    }
    if request.use_kpsewhich
        && let Some(provider) = request.provider
    {
        let roots = kpse_roots(provider.locator(), cache, &request.kpse_env);
        if !roots.is_empty() {
            return (roots, Discovery::Kpsewhich);
        }
    }
    if !request.probe_fallback {
        return (Vec::new(), Discovery::None);
    }
    let tex = crate::project::paths::which("tex").ok().and_then(|t| t.canonicalize().ok());
    let roots = fallback_roots(request.year, request.platform, tex.as_deref().and_then(installation_of));
    let discovery = if roots.is_empty() { Discovery::None } else { Discovery::Fallback };
    (roots, discovery)
}

/// The TeX Live tree of the installation whose `bin/<arch>/` holds `tex`.
fn installation_of(tex: &Path) -> Option<PathBuf> {
    let tree = tex.ancestors().nth(3)?.join("texmf-dist");
    tree.is_dir().then_some(tree)
}

/// The well-known trees. Without a year asked for, the installation whose
/// `tex` is on the path (`on_path`) stands for every versioned one: the
/// engine that runs is that one, whatever newer release is installed.
fn fallback_roots(year: Option<u32>, platform: Platform, on_path: Option<PathBuf>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    // More than one personal tree can exist per platform; probe each.
    roots.extend(platform.home_trees().into_iter().filter(|tree| tree.is_dir()));
    // Year-less trees (a distribution package's) are of whatever year they are asked as.
    let release = |path: &Path| year_in(path).or_else(|| released(path));
    let on_path = on_path.filter(|tree| year.is_none_or(|year| release(tree) == Some(year)));
    roots.extend(on_path.clone());
    for pattern in platform.roots().iter().filter(|p| on_path.is_none() || !p.contains('*')) {
        // A pattern matches one directory per installed version: the wanted
        // year wins, otherwise the newest.
        let mut found: Vec<PathBuf> =
            crate::project::paths::glob(pattern).into_iter().filter(|path| path.is_dir()).collect();
        found.sort();
        let chosen = match year {
            Some(year) => {
                let versioned = pattern.contains('*');
                found.into_iter().find(|path| release(path).map_or(!versioned, |of| of == year))
            }
            None => found.pop(),
        };
        if let Some(path) = chosen {
            roots.push(path);
        }
    }
    roots
}

/// The year TeX Live's `release-texlive.txt` beside or above a tree names
/// ("… version 2026").
pub fn released(root: &Path) -> Option<u32> {
    let text = root.ancestors().take(2).find_map(|d| std::fs::read_to_string(d.join("release-texlive.txt")).ok())?;
    let line = text.lines().next()?;
    year(line.rsplit(' ').next()?)
}

/// `text` as the year of a release.
pub fn year(text: &str) -> Option<u32> {
    text.parse().ok().filter(|y| (1990..=2100).contains(y))
}

fn year_in(path: &Path) -> Option<u32> {
    path.components().find_map(|component| year(component.as_os_str().to_str()?))
}

/// File names, each with the directories holding it in search order. A line a name, sorted, and
/// looked up as it stands: a run reads the index of a whole installation and asks for a few names.
#[derive(Default, Serialize, Deserialize)]
struct Table {
    /// `name`, then per directory a tab and where its line begins in `directories`.
    names: String,
    directories: String,
    count: usize,
}

impl Table {
    /// A name or directory with a tab or line break in it is no file TeX can be asked for.
    fn new(found: HashMap<String, Vec<PathBuf>>) -> Table {
        let plain = |text: &&str| !text.contains(['\t', '\n']);
        let mut found: Vec<(String, Vec<PathBuf>)> = found.into_iter().filter(|(n, _)| plain(&n.as_str())).collect();
        // A map's order is the process's: two runs would write different files.
        found.sort();
        let (mut table, mut begins) = (Table::default(), HashMap::default());
        for (name, paths) in found {
            let directories = paths.iter().filter_map(|p| p.parent()?.to_str().filter(plain));
            let mut line = name;
            for directory in directories {
                let at = *begins.entry(directory.to_string()).or_insert_with(|| {
                    let at = table.directories.len();
                    table.directories.push_str(directory);
                    table.directories.push('\n');
                    at
                });
                line.push_str(&format!("\t{at}"));
            }
            line.push('\n');
            table.names.push_str(&line);
            table.count += 1;
        }
        table
    }

    fn paths<'a>(&'a self, name: &'a str, rest: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
        rest.split('\t').filter_map(move |at| {
            let directory = self.directories.get(at.parse().ok()?..)?.split('\n').next()?;
            Some(Path::new(directory).join(name))
        })
    }

    fn iter(&self) -> impl Iterator<Item = (&str, impl Iterator<Item = PathBuf>)> {
        self.names.lines().filter_map(|line| line.split_once('\t')).map(|(name, rest)| (name, self.paths(name, rest)))
    }

    fn get<'a>(&'a self, name: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
        let bytes = self.names.as_bytes();
        // Line starts: the name's line begins at or after `lo` and before `hi`.
        let (mut lo, mut hi, mut found) = (0, bytes.len(), None);
        while lo < hi {
            let middle = lo + (hi - lo) / 2;
            let begin = bytes[lo..middle].iter().rposition(|&b| b == b'\n').map_or(lo, |i| lo + i + 1);
            let end = begin + bytes[begin..].iter().position(|&b| b == b'\n').unwrap_or(bytes.len() - begin);
            let (known, rest) = self.names[begin..end].split_once('\t').unwrap_or_default();
            match known.cmp(name) {
                std::cmp::Ordering::Less => lo = end + 1,
                std::cmp::Ordering::Greater => hi = begin,
                std::cmp::Ordering::Equal => {
                    found = Some(rest);
                    break;
                }
            }
        }
        found.into_iter().flat_map(move |rest| self.paths(name, rest))
    }
}

/// What the trees of an installation hold.
#[derive(Default, Serialize, Deserialize)]
struct Files {
    /// Everything under `tex`.
    tex: Table,
    /// The files of the font directories.
    fonts: Table,
    /// What each tree was indexed from.
    stamps: Arc<Vec<TreeStamp>>,
    /// The digest of `stamps`.
    id: u64,
}

type Index = Arc<Files>;

/// What a tree was indexed from, so that an index is discarded once the installation changes:
/// its `ls-R`, which kpathsea trusts, or without one every directory that was listed. A file
/// that comes or goes changes its own directory's time alone, so each has its mark; checking
/// them lists none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TreeStamp {
    root: String,
    ls_r: Mark,
    directories: Vec<(String, Mark)>,
}

/// A file's or directory's [`Stamp`] and the digest of what it held. The stamp answers without
/// reading. A tree unpacked again (a restored archive, a container layer) has new stamps and the
/// same digests.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Mark {
    /// `None`: nothing is there.
    stamp: Option<Stamp>,
    print: u64,
}

/// Two marks of the same content are equal, whenever each was taken.
impl PartialEq for Mark {
    fn eq(&self, other: &Mark) -> bool {
        self.print == other.print && self.stamp.is_some() == other.stamp.is_some()
    }
}

impl Mark {
    /// Of `path` now: a file by its bytes, a directory by the names it lists.
    pub fn of(path: &Path) -> Mark {
        let stamp = Stamp::of(path);
        Mark { stamp, print: stamp.map_or(0, |_| Self::print(path)) }
    }

    fn print(path: &Path) -> u64 {
        match path.is_dir() {
            true => crate::project::overlay::names_print(path, false),
            false => content_hash(path).unwrap_or(0),
        }
    }

    /// Whether `path` is as it was marked.
    pub fn stands(&self, path: &Path) -> bool {
        match (self.stamp, Stamp::of(path)) {
            (None, None) => true,
            (Some(then), Some(now)) => then.same(&now) || Self::print(path) == self.print,
            _ => false,
        }
    }
}

impl TreeStamp {
    /// Whether the tree is as it was indexed.
    pub fn stands(&self) -> bool {
        self.ls_r.stands(&Path::new(&self.root).join(LS_R))
            && self.directories.iter().all(|(directory, then)| then.stands(Path::new(directory)))
    }
}

#[derive(Serialize, Deserialize)]
struct CachedIndex {
    version: u32,
    files: Files,
}

/// Part of the cache file name: an index written by an older encoding is a different file.
const INDEX_VERSION: u32 = 6;

fn index_cache_file(dir: &Path, roots: &[PathBuf]) -> PathBuf {
    let joined: Vec<u8> = roots.iter().flat_map(|r| r.as_os_str().as_encoded_bytes().to_vec()).collect();
    let tree = roots.first().map_or_else(|| "tree".to_string(), |r| crate::caches::format::tree_name(r));
    dir.join(format!("index-{tree}-v{INDEX_VERSION}-{:08x}.postcard", digest(&joined)))
}

/// What the index of `roots` was made from.
pub fn stamps_for(roots: &[PathBuf], cache: Option<&Path>) -> Arc<Vec<TreeStamp>> {
    index_for(roots, cache).0.stamps.clone()
}

/// The value stored at `file`, if it decodes and `ok` accepts it. A value in use is the last to be pruned.
fn read_versioned<T: serde::de::DeserializeOwned>(file: &Path, ok: impl FnOnce(&T) -> bool) -> Option<T> {
    let value = super::kept(file).filter(ok)?;
    crate::caches::format::touch(file);
    Some(value)
}

fn read_cached_index(dir: &Path, roots: &[PathBuf]) -> Option<Files> {
    let cached = read_versioned(&index_cache_file(dir, roots), |c: &CachedIndex| {
        let stamps = &c.files.stamps;
        let same = stamps.iter().map(|s| Path::new(&s.root)).eq(roots.iter().map(PathBuf::as_path));
        c.version == INDEX_VERSION && same && stamps.iter().all(TreeStamp::stands)
    });
    cached.map(|c| c.files)
}

fn write_cached_index(dir: &Path, roots: &[PathBuf], files: Files) -> Files {
    let cached = CachedIndex { version: INDEX_VERSION, files };
    super::keep(&index_cache_file(dir, roots), &cached);
    cached.files
}

/// One process usually analyzes against one installation, so the last index is kept rather than rebuilt per run.
/// A cache file keeps it between runs: indexing a full TeX Live costs far more than reading it back.
fn index_for(roots: &[PathBuf], cache: Option<&Path>) -> (Index, bool) {
    let held = crate::util::lock(cache_entries()).iter().find(|(known, _)| known == roots).map(|(_, i)| i.clone());
    if let Some(index) = held {
        return (index, true);
    }
    let stored = || crate::util::lock(&STORED).iter().find(|(known, _)| known == roots).map(|(_, dir)| dir.clone());
    if let Some(dir) = cache.map(Path::to_path_buf).or_else(stored)
        && let Some(index) = read_cached_index(&dir, roots)
    {
        let index: Index = Arc::new(index);
        remember(cache_entries(), roots, &index);
        return (index, true);
    }
    let (mut tex, mut fonts) = <(HashMap<_, Vec<PathBuf>>, HashMap<_, Vec<PathBuf>>)>::default();
    // Later roots must not shadow earlier ones, so each adds its path after the earlier ones'.
    let mut stamps = Vec::new();
    for root in roots {
        let mut tree: HashMap<String, (u8, PathBuf)> = HashMap::default();
        let mut listed: HashMap<String, PathBuf> = HashMap::default();
        // Stamped before it is read: what changes meanwhile shows at the next check.
        let mut stamp =
            TreeStamp { root: root.display().to_string(), ls_r: Mark::of(&root.join(LS_R)), directories: Vec::new() };
        match crate::util::open(root.join(LS_R)).and_then(std::io::read_to_string) {
            Ok(text) => {
                read_ls_r(root, &text, &mut tree, &mut listed);
            }
            Err(_) => {
                let mut mark = |path: &Path| stamp.directories.push((path.display().to_string(), Mark::of(path)));
                walk(&root.join("tex"), &mut tree, &mut mark);
                for directory in crate::engine::tfm::FONT_DIRECTORIES {
                    let named = |path: PathBuf| Some((path.file_name()?.to_str()?.to_string(), path));
                    listed.extend(
                        crate::project::paths::below(&root.join(directory), &mut mark).into_iter().filter_map(named),
                    );
                }
            }
        }
        listed.into_iter().for_each(|(name, path)| fonts.entry(name).or_default().push(path));
        stamps.push(stamp);
        for (name, (_, path)) in tree {
            tex.entry(name).or_default().push(path);
        }
    }
    let mut id = crate::util::digest::Digest::new();
    let mark = |m: &Mark| (m.stamp.is_some(), m.print);
    stamps.iter().for_each(|s| {
        id.put(&(&s.root, mark(&s.ls_r), s.directories.iter().map(|(d, m)| (d, mark(m))).collect::<Vec<_>>()))
    });
    let files = Files { tex: Table::new(tex), fonts: Table::new(fonts), stamps: Arc::new(stamps), id: id.0 };
    let files = match cache {
        Some(dir) => write_cached_index(dir, roots, files),
        None => files,
    };
    let index: Index = Arc::new(files);
    remember(cache_entries(), roots, &index);
    (index, false)
}

/// Roots, and the cache folder that holds their index.
static STORED: Mutex<Vec<(Vec<PathBuf>, PathBuf)>> = Mutex::new(Vec::new());

/// The index of `roots` lies in `dir`: a process served a kept run indexed nothing itself, and would index the whole
/// installation for the first file it looks up. It is checked against the trees when read.
pub fn stored(roots: &[PathBuf], dir: &Path) {
    let mut all = crate::util::lock(&STORED);
    all.retain(|(known, _)| known != roots);
    all.push((roots.to_vec(), dir.to_path_buf()));
    if all.len() > REMEMBERED {
        all.remove(0);
    }
}

/// The index at hand of several trees one of which is `root`, none of them in another.
fn index_around(root: &Path) -> Option<Index> {
    let apart = |known: &[PathBuf]| {
        let near = known.iter().filter(|r| r.starts_with(root) || root.starts_with(r)).count();
        near == 1 && known.iter().any(|r| r == root)
    };
    let held = crate::util::lock(cache_entries()).iter().find(|(known, _)| apart(known)).map(|(_, i)| i.clone());
    held.or_else(|| {
        let known =
            crate::util::lock(&STORED).iter().find(|(known, _)| apart(known)).map(|(known, _)| known.clone())?;
        Some(index_for(&known, None).0)
    })
}

type Cached = Vec<(Vec<PathBuf>, Index)>;

/// The indexes this process has already built.
fn cache_entries() -> &'static Mutex<Cached> {
    static CACHE: OnceLock<Mutex<Cached>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

/// How many installations one process keeps in memory at once.
const REMEMBERED: usize = 4;

fn remember(cache: &Mutex<Cached>, roots: &[PathBuf], index: &Index) {
    {
        let mut entries = crate::util::lock(cache);
        entries.push((roots.to_vec(), index.clone()));
        if entries.len() > REMEMBERED {
            entries.remove(0);
        }
    }
}

/// TeX searches TEXINPUTS; `latex` outranks `generic` (kpathsea manual, "Supported file formats").
fn rank(relative: &str) -> Option<u8> {
    let rest = relative.strip_prefix("tex")?;
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    Some(format_rank(rest.split('/').next().unwrap_or_default()))
}

fn format_rank(directory: &str) -> u8 {
    match directory {
        "latex" => 0,
        "generic" => 1,
        _ => 2,
    }
}

fn offer(index: &mut HashMap<String, (u8, PathBuf)>, name: &str, rank: u8, path: PathBuf) {
    match index.get(name) {
        Some((known, _)) if *known <= rank => {}
        _ => {
            index.insert(name.to_string(), (rank, path));
        }
    }
}

/// `ls-R` lists a directory as `./path:` followed by its entries.
fn read_ls_r(
    root: &Path,
    text: &str,
    index: &mut HashMap<String, (u8, PathBuf)>,
    fonts: &mut HashMap<String, PathBuf>,
) {
    let mut current: Option<(PathBuf, Option<u8>)> = None;
    for line in text.lines() {
        if line.is_empty() || line.starts_with('%') {
            continue;
        }
        match line.strip_suffix(':') {
            Some(relative) => {
                let relative = relative.trim_start_matches("./");
                let rank = rank(relative);
                let font = crate::engine::tfm::FONT_DIRECTORIES.iter().any(|d| relative.starts_with(d));
                current = (rank.is_some() || font).then(|| (root.join(relative), rank));
            }
            None => match &current {
                Some((directory, Some(rank))) => offer(index, line, *rank, directory.join(line)),
                Some((directory, None)) if line.contains('.') => {
                    fonts.insert(line.to_string(), directory.join(line));
                }
                _ => {}
            },
        }
    }
}

/// Index a tree that ships no `ls-R`. `listed` is told each directory ([`crate::project::paths::below`]).
fn walk(directory: &Path, index: &mut HashMap<String, (u8, PathBuf)>, listed: impl FnMut(&Path)) {
    for path in crate::project::paths::below(directory, listed) {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        // The directory directly under `tex` names the format whose files it
        // holds, and so gives the whole subtree its rank.
        let top = path.strip_prefix(directory).ok().and_then(|relative| relative.components().next());
        let rank = top.and_then(|c| c.as_os_str().to_str()).map_or(2, format_rank);
        let name = name.to_string();
        offer(index, &name, rank, path);
    }
}

/// `latex.ltx` carries the format date, written as `\edef\fmtversion` with
/// the value on the following line, plus a patch level.
fn format_version(index: &Table) -> Option<String> {
    let latex = index.get("latex.ltx").find(|path| path.is_file())?;
    let text = std::fs::read_to_string(latex).ok()?;
    let (version, patch) = kernel_version(&text)?;
    Some(if patch == "0" { version } else { format!("{version} patch level {patch}") })
}

/// `latex.ltx`'s `\fmtversion` and patch level, 0 where it names none. Comments say neither. The group may stand
/// on the line after the name. A use of the name before other text defines nothing.
pub fn kernel_version(latex: &str) -> Option<(String, String)> {
    let first = |marker: &str| {
        latex.match_indices(marker).find_map(|(at, _)| {
            let line = latex[..at].rfind('\n').map_or(0, |n| n + 1);
            if crate::engine::tex::uncommented(&latex[line..at]).len() < at - line {
                return None;
            }
            let (value, _) = latex[at + marker.len()..].trim_start().strip_prefix('{')?.split_once('}')?;
            Some(value.trim().to_string())
        })
    };
    Some((first("\\fmtversion")?, first("\\def\\patch@level").unwrap_or_else(|| "0".into())))
}

/// A separator kpathsea does not give a meaning of its own, so that every
/// tree can be expanded in one call: starting the engine costs far more than
/// the expansion itself.
const KPSE_SEPARATOR: char = '|';

/// What a locator program answered, kept so a warm run starts no subprocess: `kpsewhich` costs more than reading
/// the whole index back. The answer is tied to the program's path and mark, so an upgraded installation is asked again,
/// to the settings files it was read from, and to the environment it was asked in ([`crate::caches::ambient`]).
#[derive(Serialize, Deserialize)]
struct CachedProbe {
    version: u32,
    program: String,
    mark: Mark,
    settings: Vec<(String, Mark)>,
    answer: Vec<String>,
}

const PROBE_VERSION: u32 = 4;

fn probe_cache_file(dir: &Path, program: &Path, topic: &str) -> PathBuf {
    // kpathsea answers by its environment (`HOME` places `TEXMFHOME`), so each has its own answer.
    let mut key = crate::util::digest::Digest::new();
    key.put(&(program, crate::caches::ambient()));
    dir.join(format!("probe-{topic}-v{PROBE_VERSION}-{:08x}.postcard", key.0))
}

/// Runs `ask` unless the answer for this program is cached, in which case the cached lines come back. A program not
/// on `PATH`, or a run without a cache directory, asks every time.
pub fn probed(program: &str, topic: &str, cache: Option<&Path>, ask: impl FnOnce() -> Vec<String>) -> Vec<String> {
    probed_under(program, topic, cache, Vec::new, ask)
}

/// [`probed`] of an answer that also hangs on the files `settings` names, there or not.
pub fn probed_under(
    program: &str,
    topic: &str,
    cache: Option<&Path>,
    settings: impl FnOnce() -> Vec<PathBuf>,
    ask: impl FnOnce() -> Vec<String>,
) -> Vec<String> {
    let path = crate::project::paths::which(program).ok();
    let file = cache.zip(path.as_deref()).map(|(dir, path)| (probe_cache_file(dir, path, topic), path));
    if let Some((file, path)) = &file
        && let Some(probe) = read_versioned(file, |p: &CachedProbe| {
            p.version == PROBE_VERSION
                && p.program == path.display().to_string()
                && p.mark.stands(path)
                && p.settings.iter().all(|(file, mark)| mark.stands(Path::new(file)))
        })
    {
        return probe.answer;
    }
    // Marked before it is asked: an upgrade meanwhile shows at the next check.
    let mark = path.as_deref().map(Mark::of);
    let settings = if file.is_some() { settings() } else { Vec::new() };
    let settings = settings.into_iter().map(|f| (f.display().to_string(), Mark::of(&f))).collect();
    let answer = ask();
    if let (Some((file, path)), Some(mark), false) = (&file, mark, answer.is_empty()) {
        let probe = CachedProbe {
            version: PROBE_VERSION,
            program: path.display().to_string(),
            mark,
            settings,
            answer: answer.clone(),
        };
        super::keep(file, &probe);
    }
    answer
}

/// Each place a `texmf.cnf` is read from.
fn cnf_files(locator: &str) -> Vec<PathBuf> {
    let asked = std::process::Command::new(locator).arg("--expand-braces=$TEXMFCNF").output();
    let said = asked.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    std::env::split_paths(&said).map(|dir| dir.join("texmf.cnf")).collect()
}

fn kpse_roots(locator: &str, cache: Option<&Path>, env: &[(String, String)]) -> Vec<PathBuf> {
    // The variables the project's paths add are part of the question.
    let topic = match env.is_empty() {
        true => "roots".to_string(),
        false => format!("roots-{:08x}", digest(format!("{env:?}").as_bytes())),
    };
    // one written in a `texmf.cnf` may move any tree (`TEXMFHOME`)
    let fields = probed_under(
        locator,
        &topic,
        cache,
        || cnf_files(locator),
        || {
            let request: Vec<String> = TEXMF_VARIABLES.iter().map(|name| format!("${name}")).collect();
            let Ok(output) = std::process::Command::new(locator)
                .arg(format!("--expand-var={}", request.join(&KPSE_SEPARATOR.to_string())))
                .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                .output()
            else {
                return Vec::new();
            };
            let Ok(text) = String::from_utf8(output.stdout) else { return Vec::new() };
            let mut fields: Vec<String> =
                text.trim().split(KPSE_SEPARATOR).map(|field| field.trim().to_string()).collect();
            // A distribution may add trees no variable above names (Debian's
            // `/usr/share/texmf`), but its `$TEXMF` search list holds them all.
            if let Ok(output) = std::process::Command::new(locator)
                .arg("--expand-path=$TEXMF")
                .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                .output()
            {
                let list = String::from_utf8_lossy(&output.stdout).trim().to_string();
                fields.extend(std::env::split_paths(&list).map(|tree| tree.display().to_string()));
            }
            fields
        },
    );
    let mut roots: Vec<PathBuf> = Vec::new();
    for field in fields {
        // `!!` tells kpathsea to trust `ls-R` alone; it is not part of the path.
        let path = PathBuf::from(field.trim().trim_start_matches("!!"));
        if path.is_dir() && !roots.contains(&path) {
            roots.push(path);
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file kpathsea finds outside the trees is not the installation's, and a downloaded one is.
    #[test]
    fn a_file_is_found_in_the_trees_only() {
        let Some(provider) = Provider::detect().filter(|provider| provider.kpsewhich().is_some()) else { return };
        let dir = crate::util::TestDir::new("find");
        let (downloads, elsewhere) = (dir.join("downloads"), dir.join("elsewhere"));
        for (folder, name) in [(downloads.join("bibtex/bst"), "own.bst"), (elsewhere.clone(), "plain.bst")] {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(name), "").unwrap();
        }
        let request = Request {
            use_kpsewhich: true,
            provider: Some(provider),
            downloads: Some(downloads.clone()),
            // searched before the trees, as the working directory is
            kpse_env: vec![("BSTINPUTS".to_string(), format!("{}:", elsewhere.display()))],
            ..Request::default()
        };
        let distribution = discover(&request).distribution;
        assert_eq!(distribution.find(Format::Bst, "own.bst"), Some(downloads.join("bibtex/bst/own.bst")));
        let plain = distribution.find(Format::Bst, "plain.bst").expect("an installed style");
        assert!(distribution.roots.iter().any(|root| plain.starts_with(root)), "{plain:?}");
    }

    /// `max_in_open` is the installation's setting, within tex.ch's bounds, and 15 where none is asked for.
    #[test]
    fn max_in_open_is_read_from_the_installation() {
        let Some(provider) = Provider::detect() else { return };
        let asked = |value: Option<&str>| {
            let kpse_env = value.map(|v| ("max_in_open".to_string(), v.to_string())).into_iter().collect();
            let request = Request { use_kpsewhich: true, provider: Some(provider), kpse_env, ..Request::default() };
            discover(&request).distribution.max_in_open("pdflatex")
        };
        assert_eq!((asked(Some("23")), asked(Some("500")), asked(Some("1"))), (23, 127, 6));
        assert_eq!(discover(&Request::default()).distribution.max_in_open("pdflatex"), 15);
    }

    /// Bug: stamps alone decided, so a restored TeX Live voided the index and every stored run.
    #[test]
    fn a_tree_stands_by_content_when_its_times_changed() {
        let dir = crate::util::TestDir::new("marks");
        let (listed, walked) = (dir.join("listed"), dir.join("walked"));
        std::fs::create_dir_all(listed.join("tex/latex/x")).unwrap();
        std::fs::create_dir_all(walked.join("tex/latex/y")).unwrap();
        std::fs::write(listed.join("ls-R"), "./tex/latex/x:\nx.sty\n").unwrap();
        std::fs::write(walked.join("tex/latex/y/y.sty"), "").unwrap();
        let roots = vec![listed.clone(), walked.clone()];
        let stamps = index_for(&roots, None).0.stamps.clone();
        assert!(stamps.iter().all(TreeStamp::stands));
        // Written anew with the same bytes, and a file that came and went: new times, same content.
        std::fs::remove_file(listed.join("ls-R")).unwrap();
        std::fs::write(listed.join("ls-R"), "./tex/latex/x:\nx.sty\n").unwrap();
        // A coarse clock (Windows) may give the new file the old one's time.
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options().write(true).open(listed.join("ls-R")).unwrap().set_modified(later).unwrap();
        std::fs::write(walked.join("tex/latex/y/z.sty"), "").unwrap();
        std::fs::remove_file(walked.join("tex/latex/y/z.sty")).unwrap();
        let now = Stamp::of(&listed.join("ls-R")).unwrap();
        assert!(!now.same(&stamps[0].ls_r.stamp.unwrap()), "the stamp did change");
        assert!(stamps.iter().all(TreeStamp::stands), "the same content stands");
        std::fs::write(listed.join("ls-R"), "./tex/latex/x:\nx.sty\nz.sty\n").unwrap();
        assert!(!stamps[0].stands(), "another listing does not");
        std::fs::write(walked.join("tex/latex/y/z.sty"), "").unwrap();
        assert!(!stamps[1].stands(), "a file that came does not");
        let gone = TreeStamp { root: dir.join("never").display().to_string(), ..stamps[0].clone() };
        assert!(!gone.stands(), "a tree that is gone does not");
    }

    /// A tree's `ls-R` naming a deleted file does not hide a later tree's file: kpathsea passes over it, and so does the index.
    #[test]
    fn a_file_an_ls_r_names_but_that_is_gone_falls_through_to_the_next_tree() {
        let dir = crate::util::TestDir::new("trees");
        let (stale, real) = (dir.join("local"), dir.join("dist"));
        std::fs::create_dir_all(stale.join("tex/latex/gone")).unwrap();
        std::fs::write(stale.join("ls-R"), "./tex/latex/gone:\nx.sty\n").unwrap();
        std::fs::create_dir_all(real.join("tex/latex/x")).unwrap();
        std::fs::write(real.join("tex/latex/x/x.sty"), "").unwrap();
        std::fs::write(real.join("ls-R"), "./tex/latex/x:\nx.sty\n").unwrap();
        let trees = discover(&Request { roots: vec![stale, real.clone()], ..Request::default() });
        assert_eq!(trees.get("x.sty"), Some(real.join("tex/latex/x/x.sty")));
    }

    /// Pins a false missing-graphic on Elsevier's CAS class, which loads its e-mail icon that way; a name that climbs
    /// out (`../x`) stays no tree's.
    #[test]
    fn a_name_with_folders_is_found_under_them() {
        let dir = crate::util::TestDir::new("under");
        let at = dir.join("tex/latex/pack/thumbnails");
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join("x.jpeg"), "").unwrap();
        let trees = discover(&Request { roots: vec![dir.to_path_buf()], ..Request::default() });
        assert_eq!(trees.get_under("thumbnails/x.jpeg"), Some(at.join("x.jpeg")));
        assert_eq!(trees.get_under("pack/thumbnails/x.jpeg"), Some(at.join("x.jpeg")));
        assert_eq!(trees.get_under("nails/x.jpeg"), None);
        assert_eq!(trees.get_under("../thumbnails/x.jpeg"), None);
    }

    /// Held by tests that count on the few indexes kept: another's would put theirs out.
    static KEEPS: Mutex<()> = Mutex::new(());

    /// Pins that the kept index is not checked again; an unchanged tree keeps it.
    #[test]
    fn a_kept_index_is_checked_at_the_next_run() {
        let _held = crate::util::lock(&KEEPS);
        let dir = crate::util::TestDir::new("kept");
        let (deep, other) = (dir.join("tex/latex/a/b/x.sty"), dir.join("tex/generic/c/x.sty"));
        [&deep, &other].iter().for_each(|f| std::fs::create_dir_all(f.parent().unwrap()).unwrap());
        // a folder's time moves with the system's clock, whose ticks are up to 16 ms apart
        let tick = || std::thread::sleep(std::time::Duration::from_millis(50));
        let look = || discover(&Request { roots: vec![dir.to_path_buf()], ..Request::default() });
        let first = look();
        assert!(first.get("x.sty").is_none() && Arc::ptr_eq(&first.index, &look().index));
        tick();
        std::fs::write(&other, "").unwrap();
        assert_eq!(look().get("x.sty").as_ref(), Some(&other));
        tick();
        std::fs::write(&deep, "").unwrap();
        assert_eq!(look().get("x.sty").as_ref(), Some(&deep));
        tick();
        std::fs::remove_file(&deep).unwrap();
        assert_eq!(look().get("x.sty").as_ref(), Some(&other));
    }

    /// Pins that every name, first, last and between, is found with its directories in search order, that a name merely
    /// prefixed or sorting past an end is not, and that iterating matches asking.
    #[test]
    fn every_name_of_a_table_is_found_where_it_is() {
        let names = ["a.sty", "ab.sty", "b-c.tex", "b.sty", "é.sty", "z"];
        let at = |name: &str| vec![Path::new("/one").join(name), Path::new("/two/x").join(name)];
        let table = Table::new(names.iter().map(|n| (n.to_string(), at(n))).collect());
        assert_eq!(table.count, names.len());
        for name in names {
            assert_eq!(table.get(name).collect::<Vec<_>>(), at(name), "{name}");
        }
        for name in ["", "a", "a.st", "a.sty2", "b", "zz", "\u{1}", "/one"] {
            assert_eq!(table.get(name).count(), 0, "{name}");
        }
        assert!(table.iter().all(|(name, paths)| paths.eq(at(name))));
        assert_eq!(Table::default().get("a").count(), 0);
    }

    /// Pins that a font added to a tree without `ls-R` is found, and that the first tree wins.
    #[test]
    fn fonts_come_from_the_kept_index_and_from_trees_without_a_list() {
        let dir = crate::util::TestDir::new("fonts");
        let (own, listed) = (dir.join("own"), dir.join("dist"));
        for (tree, name) in [(&own, "mine.tfm"), (&listed, "cmr10.tfm"), (&listed, "mine.tfm")] {
            std::fs::create_dir_all(tree.join("fonts/tfm/x")).unwrap();
            std::fs::create_dir_all(tree.join("tex")).unwrap();
            std::fs::write(tree.join("fonts/tfm/x").join(name), "").unwrap();
        }
        std::fs::write(listed.join("ls-R"), "./fonts/tfm/x:\ncmr10.tfm\nmine.tfm\n\n./doc:\nno.tfm\n").unwrap();
        let roots = [own.clone(), listed.clone()];
        let ask =
            || Request { roots: roots.to_vec(), cache: true, cache_dir: Some(dir.join("cache")), ..Request::default() };
        assert!(!discover(&ask()).distribution.index_cached);
        cache_entries().lock().unwrap().retain(|(known, _)| known != &roots);
        assert!(discover(&ask()).distribution.index_cached);
        std::fs::write(own.join("fonts/tfm/x/new.tfm"), "").unwrap();
        assert!(!discover(&ask()).distribution.index_cached, "a font came");
        let locate = |name| crate::engine::tfm::locate(&dir, &roots, name, "tfm");
        assert_eq!(locate("cmr10"), Some(listed.join("fonts/tfm/x/cmr10.tfm")));
        assert_eq!(locate("mine"), Some(own.join("fonts/tfm/x/mine.tfm")));
        assert_eq!(locate("new"), Some(own.join("fonts/tfm/x/new.tfm")));
        assert_eq!(locate("no"), None);
        let all = fonts_with(&roots, ".tfm");
        assert_eq!(all.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["cmr10.tfm", "mine.tfm", "new.tfm"]);
        assert_eq!(all[1].1, own.join("fonts/tfm/x/mine.tfm"));
    }

    /// Bug: a process served a kept run indexed all of TeX Live anew for the first file it looked up, and once more for a
    /// file of one tree.
    #[test]
    fn a_stored_index_serves_a_process_that_made_none() {
        let _held = crate::util::lock(&KEEPS);
        let dir = crate::util::TestDir::new("stored");
        let roots = [dir.join("own"), dir.join("dist")];
        for tree in &roots {
            std::fs::create_dir_all(tree.join("tex")).unwrap();
            std::fs::write(tree.join("tex/a.sty"), "").unwrap();
        }
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let forget = || cache_entries().lock().unwrap().retain(|(known, _)| !known.iter().any(|k| k.starts_with(&dir)));
        assert!(!index_for(&roots, Some(&cache)).1);
        forget();
        assert!(!index_for(&roots, None).1, "nobody said where it lies");
        forget();
        stored(&roots, &cache);
        // one tree's file is found in the index of all, and is that tree's
        let one = |root: &PathBuf| tex_file(std::slice::from_ref(root), "a.sty");
        assert_eq!([one(&roots[0]), one(&roots[1])], [0, 1].map(|i| Some(roots[i].join("tex/a.sty"))));
        let held = cache_entries()
            .lock()
            .unwrap()
            .iter()
            .filter(|(known, _)| known.iter().any(|k| k.starts_with(&dir)))
            .count();
        assert_eq!(held, 1, "an index of its own");
        forget();
        std::fs::write(roots[0].join("tex/b.sty"), "").unwrap();
        assert!(!index_for(&roots, None).1, "the tree changed");
        assert!(tex_file(&roots, "b.sty").is_some());
    }

    /// Bug: an older release first on the path was analysed against the newest's files.
    #[test]
    fn the_fallback_takes_the_installation_on_the_path() {
        let dir = crate::util::TestDir::new("onpath");
        let bin = dir.join("2019/bin/x86_64-linux");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(dir.join("2019/texmf-dist")).unwrap();
        std::fs::write(bin.join("tex"), "").unwrap();
        let tree = installation_of(&bin.join("tex"));
        assert_eq!(tree, Some(dir.join("2019/texmf-dist")));
        let roots = fallback_roots(None, Platform::Linux, tree.clone());
        assert!(roots.contains(&dir.join("2019/texmf-dist")), "{roots:?}");
        assert!(!roots.iter().any(|r| r.starts_with("/usr/local/texlive/") && r.ends_with("texmf-dist")), "{roots:?}");
        // a year asked for wins, and the tree on the path is taken if it is of that year
        assert!(!fallback_roots(Some(2022), Platform::Linux, tree.clone()).contains(&dir.join("2019/texmf-dist")));
        assert!(fallback_roots(Some(2019), Platform::Linux, tree).contains(&dir.join("2019/texmf-dist")));
        assert_eq!(installation_of(Path::new("/usr/bin/tex")), None);
    }

    /// A tree whose path names no year takes it from TeX Live's release file.
    #[test]
    fn the_release_file_names_the_year() {
        let dir = crate::util::TestDir::new("release");
        std::fs::create_dir_all(dir.join("tex")).unwrap();
        std::fs::write(dir.join("release-texlive.txt"), "TeX Live (https://tug.org/texlive) version 2026\n").unwrap();
        let trees = discover(&Request { roots: vec![dir.to_path_buf()], ..Request::default() });
        assert_eq!(trees.distribution.year, Some(2026));
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// The kernel writes `\edef\fmtversion` and the date below it, and names `\fmtversion` again further down.
    #[test]
    fn the_kernels_date_and_patch_level() {
        let of = |text| kernel_version(text).map(|(date, patch)| format!("{date} {patch}"));
        let kernel = "% \\def\\fmtversion{1999-01-01}\n\\edef\\fmtversion\n   {2025-11-01}\n\\def\\patch@level{2}\n\\def\\x{\\fmtversion}\\def\\y#1{#1}\n";
        assert_eq!(of(kernel).as_deref(), Some("2025-11-01 2"));
        assert_eq!(of("\\def\\fmtversion{2024/06/01}").as_deref(), Some("2024/06/01 0"));
        assert_eq!(of("\\show\\fmtversion \\def\\y#1{#1}"), None);
    }

    /// An `ls-R`, a `latex.ltx` or a `texmf.cnf` answer in any state is read without ending the run.
    #[test]
    fn no_installation_file_is_too_broken() {
        const OWN: [&str; 16] = [
            "./",
            ":",
            "\n",
            "\n\n",
            "/",
            "..",
            "tex",
            "latex",
            "fonts",
            ".sty",
            ".tfm",
            "\\fmtversion",
            "\\def\\patch@level",
            "20",
            "-",
            "=",
        ];
        for text in crate::util::broken(&OWN, 14, 8000) {
            let (mut tree, mut listed) = <(HashMap<_, _>, HashMap<_, _>)>::default();
            read_ls_r(Path::new("/r"), &text, &mut tree, &mut listed);
            kernel_version(&text);
            year(&text);
            rank(&text);
        }
    }
}
