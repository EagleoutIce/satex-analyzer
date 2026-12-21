//! Which TeX installation to analyze against.

use crate::fixed::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::caches::format::{default_cache_dir, digest, stamp};
use crate::plugins::{Platform, Provider};

const TEXMF_VARIABLES: [&str; 8] =
    ["TEXMFHOME", "TEXMFCONFIG", "TEXMFVAR", "TEXMFLOCAL", "TEXMFSYSCONFIG", "TEXMFSYSVAR", "TEXMFDIST", "TEXMFMAIN"];

named_enum! {
    /// How the TeX installation's roots were found: configured in `satex.yaml`,
    /// reported by `kpsewhich`, guessed at a well-known path, or not found at
    /// all. Part of [`Distribution`].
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

/// The TeX installation a run resolved files against: its roots, the year
/// and LaTeX2e format version it reports, and how many files [`discover`]
/// indexed. [`crate::engine::loader::Resolver`] uses it to find packages and classes.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Distribution {
    pub roots: Vec<PathBuf>,
    pub discovery: Discovery,
    pub year: Option<u32>,
    pub format_version: Option<String>,
    pub indexed: usize,
    pub index_cached: bool,
    /// The file the index was read from or written to.
    pub index_cache: Option<PathBuf>,
    /// The bundle root among `roots`, if one was configured.
    pub bundle: Option<PathBuf>,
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

/// What to look for when resolving a TeX installation: configured roots, a
/// `texlive_root`/year pair, and whether to ask `kpsewhich`. Passed to
/// [`discover`], which returns a [`Trees`].
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Request {
    pub roots: Vec<PathBuf>,
    /// A directory laid out like `texmf-dist`: searched after `roots`, and
    /// on its own it replaces `kpsewhich` and the fallback paths.
    pub bundle: Option<PathBuf>,
    pub install_root: Option<PathBuf>,
    pub year: Option<u32>,
    pub use_kpsewhich: bool,
    /// Whether an unresolved installation may fall back to well-known system
    /// paths (`Platform::roots`, `$HOME/texmf`). Off simulates a machine
    /// with no TeX installation at all, for testing that path without
    /// uninstalling one.
    pub probe_fallback: bool,
    pub provider: Option<Provider>,
    pub platform: Platform,
    pub cache: bool,
    pub cache_dir: Option<PathBuf>,
    /// TEXINPUTS and the other kpathsea search-path variables satex
    /// resolved ([`crate::project::paths::effective`]), passed to `kpsewhich` as its
    /// own environment so a lookup it makes honors the same search.
    pub kpse_env: Vec<(String, String)>,
}

/// A resolved TeX installation: its [`Distribution`] description plus the
/// file-name index [`crate::engine::loader::Resolver`] searches.
#[derive(Clone)]
pub struct Trees {
    pub distribution: Distribution,
    index: Index,
}

impl Trees {
    /// Where `file` is: the first tree, in search order, that has it. A
    /// tree's `ls-R` may name a file since deleted; kpathsea passes over
    /// it to the next tree, and so does this.
    pub fn get(&self, file: &str) -> Option<PathBuf> {
        self.index.tex.get(file).find(|path| path.is_file())
    }

    /// Where a name with folders in it is (`thumbnails/x.jpeg`): the first
    /// file of that name whose path ends in those folders, as kpathsea
    /// matches such a name against the directories of its `ls-R`. A name
    /// that leaves its folder (`../x`, `/x`) is no tree's. Of the one file
    /// per name and tree the index keeps: a namesake elsewhere in the tree
    /// can hide it, and the name is then not found (as before).
    pub fn get_under(&self, name: &str) -> Option<PathBuf> {
        use std::path::Component::Normal;
        let rel = Path::new(name);
        if !rel.components().all(|c| matches!(c, Normal(_))) {
            return None;
        }
        self.index.tex.get(rel.file_name()?.to_str()?).find(|path| path.ends_with(rel) && path.is_file())
    }
}

/// The installation's file names ending in `ext` (`.cls`) under `dir` of
/// each root, sorted: for `tex` the index a run searched, read from memory
/// once it has been built; another tree (`bibtex/bst`) walked.
pub fn names_with(roots: &[PathBuf], dir: &str, ext: &str) -> Vec<String> {
    let names: Vec<String> = match dir {
        "tex" => index_for(roots, None).0.tex.iter().map(|(name, _)| name.to_string()).collect(),
        _ => {
            let mut tree = HashMap::default();
            roots.iter().for_each(|root| walk(&root.join(dir), &mut tree, None));
            tree.into_keys().collect()
        }
    };
    let mut names: Vec<String> = names.iter().filter_map(|n| n.strip_suffix(ext)).map(str::to_string).collect();
    names.sort();
    names
}

/// Where the installation's `tex` tree has the file `name`.
pub fn tex_file(roots: &[PathBuf], name: &str) -> Option<PathBuf> {
    index_for(roots, None).0.tex.get(name).find(|path| path.is_file())
}

/// Where the first of `roots` has the file `name` under `dir`.
pub fn file_under(roots: &[PathBuf], dir: &str, name: &str) -> Option<PathBuf> {
    roots.iter().find_map(|root| {
        let mut tree = HashMap::default();
        walk(&root.join(dir), &mut tree, None);
        tree.remove(name).map(|(_, path)| path)
    })
}

/// The installation's files ending in `ext` with where the first tree has
/// each, sorted by name.
pub fn files_with(roots: &[PathBuf], ext: &str) -> Vec<(String, PathBuf)> {
    let (index, _) = index_for(roots, None);
    first_with(&index.tex, ext).collect()
}

fn first_with<'a>(table: &'a Table, ext: &'a str) -> impl Iterator<Item = (String, PathBuf)> + 'a {
    let named = table.iter().filter(move |(name, _)| name.ends_with(ext));
    named.filter_map(|(name, mut paths)| Some((name.to_string(), paths.next()?)))
}

/// The font files `name` of the trees with an `ls-R`, in search order.
pub fn listed_fonts(roots: &[PathBuf], name: &str) -> Vec<PathBuf> {
    index_for(roots, None).0.fonts.get(name).collect()
}

/// The trees' font files ending in `ext`, as their `ls-R` files list them, with where the first tree has each.
pub fn fonts_with(roots: &[PathBuf], ext: &str) -> Vec<(String, PathBuf)> {
    first_with(&index_for(roots, None).0.fonts, ext).collect()
}

/// Whether the index of `roots` (their ls-R files, the playground's bundle) names a file `name`.
pub fn has_file(roots: &[PathBuf], name: &str) -> bool {
    index_for(roots, None).0.tex.get(name).next().is_some()
}

/// Which index `roots` have now: changes when they are indexed again, so a
/// table built from [`files_with`] knows when to build again.
pub fn index_id(roots: &[PathBuf]) -> usize {
    Arc::as_ptr(&index_for(roots, None).0) as usize
}

/// Where an installation would resolve from, without indexing its files:
/// the roots [`discover`] would pick, cheap enough for `satex --version` to
/// call on every run.
pub fn locate(request: &Request) -> (Vec<PathBuf>, Discovery) {
    let cache = request.cache.then(|| request.cache_dir.clone().or_else(default_cache_dir)).flatten();
    roots_for(request, cache.as_deref())
}

/// Find the trees for `request`, reusing the index when the roots repeat.
pub fn discover(request: &Request) -> Trees {
    let cache = request.cache.then(|| request.cache_dir.clone().or_else(default_cache_dir)).flatten();
    let (roots, discovery) = roots_for(request, cache.as_deref());
    // A process outlives its trees' files: what it kept is checked once per run, here.
    if let Ok(mut entries) = cache_entries().lock() {
        entries.retain(|(known, index)| known != &roots || index.stamps.iter().all(TreeStamp::stands));
    }
    let (index, index_cached) = index_for(&roots, cache.as_deref());
    let index_cache = cache.as_deref().map(|dir| index_cache_file(dir, &roots));
    let distribution = Distribution {
        year: request.year.or_else(|| roots.iter().find_map(|r| year_in(r).or_else(|| released(r)))),
        format_version: format_version(&index.tex),
        indexed: index.tex.count,
        index_cached,
        index_cache,
        bundle: request.bundle.clone().filter(|b| roots.contains(b)),
        roots,
        discovery,
    };
    Trees { distribution, index }
}

type Roots = (Vec<PathBuf>, Discovery);

fn roots_for(request: &Request, cache: Option<&Path>) -> Roots {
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
    let on_path = on_path.filter(|_| year.is_none());
    roots.extend(on_path.clone());
    for pattern in platform.roots().iter().filter(|p| on_path.is_none() || !p.contains('*')) {
        // A pattern matches one directory per installed version: the wanted
        // year wins, otherwise the newest.
        let mut found: Vec<PathBuf> =
            crate::project::paths::glob(pattern).into_iter().filter(|path| path.is_dir()).collect();
        found.sort();
        let chosen = match year {
            Some(year) => found.into_iter().find(|path| year_in(path) == Some(year)),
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
pub(crate) fn released(root: &Path) -> Option<u32> {
    let text = root.ancestors().take(2).find_map(|d| std::fs::read_to_string(d.join("release-texlive.txt")).ok())?;
    let line = text.lines().next()?;
    line.rsplit(' ').next()?.parse().ok().filter(|y| (1990..=2100).contains(y))
}

fn year_in(path: &Path) -> Option<u32> {
    path.components().find_map(|component| {
        let text = component.as_os_str().to_str()?;
        let year: u32 = text.parse().ok()?;
        (1990..=2100).contains(&year).then_some(year)
    })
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
    /// The fonts of the trees with an `ls-R`. One without is walked when a font is asked for:
    /// its stamp does not show that one came.
    fonts: Table,
    /// What each tree was indexed from.
    stamps: Vec<TreeStamp>,
}

type Index = Arc<Files>;

/// What a tree was indexed from, so that an index is discarded once the installation changes:
/// its `ls-R`, which kpathsea trusts, or without one every directory that was listed. A file
/// that comes or goes changes its own directory's time alone, so each has its stamp; checking
/// them lists none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct TreeStamp {
    root: String,
    ls_r: (u64, u64),
    directories: Vec<(String, (u64, u64))>,
}

/// [`stamp`], and zeros for what is not there.
fn stamp_or_none(path: &Path) -> (u64, u64) {
    stamp(path).unwrap_or_default()
}

impl TreeStamp {
    /// Whether the tree is as it was indexed.
    pub(crate) fn stands(&self) -> bool {
        stamp_or_none(&Path::new(&self.root).join("ls-R")) == self.ls_r
            && self.directories.iter().all(|(directory, then)| stamp_or_none(Path::new(directory)) == *then)
    }
}

#[derive(Serialize, Deserialize)]
struct CachedIndex {
    version: u32,
    files: Files,
}

/// Part of the cache file name, so an index written by an older encoding is
/// simply a different file.
const INDEX_VERSION: u32 = 4;

fn index_cache_file(dir: &Path, roots: &[PathBuf]) -> PathBuf {
    let joined: Vec<u8> = roots.iter().flat_map(|r| r.as_os_str().as_encoded_bytes().to_vec()).collect();
    let tree = roots.first().map_or_else(|| "tree".to_string(), |r| crate::caches::format::tree_name(r));
    dir.join(format!("index-{tree}-v{INDEX_VERSION}-{:08x}.postcard", digest(&joined)))
}

/// What the index of `roots` was made from.
pub(crate) fn stamps_for(roots: &[PathBuf], cache: Option<&Path>) -> Vec<TreeStamp> {
    index_for(roots, cache).0.stamps.clone()
}

fn read_cached_index(dir: &Path, roots: &[PathBuf]) -> Option<Files> {
    let bytes = std::fs::read(index_cache_file(dir, roots)).ok()?;
    let cached: CachedIndex = postcard::from_bytes(&bytes).ok()?;
    let stamps = &cached.files.stamps;
    let same = stamps.iter().map(|s| Path::new(&s.root)).eq(roots.iter().map(PathBuf::as_path));
    (cached.version == INDEX_VERSION && same && stamps.iter().all(TreeStamp::stands)).then_some(cached.files)
}

fn write_cached_index(dir: &Path, roots: &[PathBuf], files: Files) -> Files {
    let cached = CachedIndex { version: INDEX_VERSION, files };
    if let Ok(bytes) = postcard::to_allocvec(&cached)
        && std::fs::create_dir_all(dir).is_ok()
    {
        let path = index_cache_file(dir, roots);
        let temporary = path.with_extension("tmp");
        if std::fs::write(&temporary, &bytes).is_ok() {
            let _ = std::fs::rename(&temporary, &path);
        }
    }
    cached.files
}

/// One process usually analyzes against one installation, so the last index
/// is kept rather than rebuilt per run, and a cache file keeps it between
/// runs: indexing a full TeX Live is far more work than reading it back.
fn index_for(roots: &[PathBuf], cache: Option<&Path>) -> (Index, bool) {
    if let Ok(entries) = cache_entries().lock()
        && let Some((_, index)) = entries.iter().find(|(known, _)| known == roots)
    {
        return (index.clone(), true);
    }
    if let Some(dir) = cache
        && let Some(index) = read_cached_index(dir, roots)
    {
        let index: Index = Arc::new(index);
        remember(cache_entries(), roots, &index);
        return (index, true);
    }
    let (mut tex, mut fonts) = <(HashMap<_, Vec<PathBuf>>, HashMap<_, Vec<PathBuf>>)>::default();
    // Later roots must not shadow earlier ones, so they are read in order and
    // each adds its path after the earlier ones'.
    let mut stamps = Vec::new();
    for root in roots {
        let mut tree: HashMap<String, (u8, PathBuf)> = HashMap::default();
        // Stamped before it is read: what changes meanwhile shows at the next check.
        let mut stamp = TreeStamp {
            root: root.display().to_string(),
            ls_r: stamp_or_none(&root.join("ls-R")),
            directories: Vec::new(),
        };
        match std::fs::read_to_string(root.join("ls-R")) {
            Ok(text) => {
                let mut listed: HashMap<String, PathBuf> = HashMap::default();
                read_ls_r(root, &text, &mut tree, &mut listed);
                listed.into_iter().for_each(|(name, path)| fonts.entry(name).or_default().push(path));
            }
            Err(_) => walk(&root.join("tex"), &mut tree, Some(&mut stamp.directories)),
        }
        stamps.push(stamp);
        for (name, (_, path)) in tree {
            tex.entry(name).or_default().push(path);
        }
    }
    let files = Files { tex: Table::new(tex), fonts: Table::new(fonts), stamps };
    let files = match cache {
        Some(dir) => write_cached_index(dir, roots, files),
        None => files,
    };
    let index: Index = Arc::new(files);
    remember(cache_entries(), roots, &index);
    (index, false)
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
    if let Ok(mut entries) = cache.lock() {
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

/// Deep enough for `tex/latex/<bundle>/<package>/<file>` and then some.
const MAX_WALK_DEPTH: usize = 8;

/// Index a tree that ships no `ls-R`. `stamps` gets each directory listed, and `directory`
/// itself where there is none.
fn walk(
    directory: &Path,
    index: &mut HashMap<String, (u8, PathBuf)>,
    mut stamps: Option<&mut Vec<(String, (u64, u64))>>,
) {
    let mut listed = |path: &Path| {
        if let Some(stamps) = &mut stamps {
            stamps.push((path.display().to_string(), stamp_or_none(path)));
        }
    };
    if !directory.is_dir() {
        listed(directory);
    }
    // `offer` keeps the first path of a rank, so an unsorted walk would let
    // the directory order decide which `foo.sty` of two the run reads.
    for entry in walkdir::WalkDir::new(directory)
        .max_depth(MAX_WALK_DEPTH)
        .sort_by_file_name()
        .into_iter()
        .filter_map(Result::ok)
    {
        if entry.file_type().is_dir() {
            listed(entry.path());
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str() else { continue };
        // The directory directly under `tex` names the format whose files it
        // holds, and so gives the whole subtree its rank.
        let rank = entry
            .path()
            .strip_prefix(directory)
            .ok()
            .and_then(|relative| relative.components().next())
            .and_then(|component| component.as_os_str().to_str())
            .map_or(2, format_rank);
        offer(index, name, rank, entry.path().to_path_buf());
    }
}

/// `latex.ltx` carries the format date, written as `\edef\fmtversion` with
/// the value on the following line, plus a patch level.
fn format_version(index: &Table) -> Option<String> {
    let latex = index.get("latex.ltx").find(|path| path.is_file())?;
    let text = std::fs::read_to_string(latex).ok()?;
    let version = braced_after(&text, "\\fmtversion")?;
    Some(match braced_after(&text, "\\def\\patch@level") {
        Some(patch) if patch != "0" => format!("{version} patch level {patch}"),
        _ => version,
    })
}

/// The contents of the first `{…}` after `marker`.
pub(crate) fn braced_after(text: &str, marker: &str) -> Option<String> {
    let at = text.find(marker)? + marker.len();
    let rest = &text[at..];
    let open = rest.find('{')?;
    if rest[..open].contains('\n') && rest[..open].trim_start().starts_with(char::is_alphabetic) {
        return None;
    }
    let close = rest[open + 1..].find('}')?;
    Some(rest[open + 1..open + 1 + close].trim().to_string())
}

/// A separator kpathsea does not give a meaning of its own, so that every
/// tree can be expanded in one call: starting the engine costs far more than
/// the expansion itself.
const KPSE_SEPARATOR: char = '|';

/// What a locator program answered, kept so that a warm run does not start a
/// subprocess: `kpsewhich` costs more than reading the whole index back.  The
/// answer is tied to the program's own path and stamp, so an installation
/// that is upgraded is asked again.
#[derive(Serialize, Deserialize)]
struct CachedProbe {
    version: u32,
    program: String,
    size: u64,
    modified: u64,
    answer: Vec<String>,
}

const PROBE_VERSION: u32 = 2;

fn probe_cache_file(dir: &Path, program: &Path, topic: &str) -> PathBuf {
    let hash = digest(program.as_os_str().as_encoded_bytes());
    dir.join(format!("probe-{topic}-v{PROBE_VERSION}-{hash:08x}.postcard"))
}

/// Run `ask` unless the answer for this program is already cached, in which
/// case the cached lines come back.  A program that cannot be found on
/// `PATH`, or a run without a cache directory, simply asks every time.
pub(crate) fn probed(
    program: &str,
    topic: &str,
    cache: Option<&Path>,
    ask: impl FnOnce() -> Vec<String>,
) -> Vec<String> {
    let path = crate::project::paths::which(program).ok();
    let stamped = path.as_deref().and_then(|path| stamp(path).map(|s| (path, s)));
    let file = match (cache, &stamped) {
        (Some(dir), Some((path, _))) => Some(probe_cache_file(dir, path, topic)),
        _ => None,
    };
    if let (Some(file), Some((path, (size, modified)))) = (&file, &stamped)
        && let Ok(bytes) = std::fs::read(file)
        && let Ok(probe) = postcard::from_bytes::<CachedProbe>(&bytes)
        && probe.version == PROBE_VERSION
        && probe.program == path.display().to_string()
        && probe.size == *size
        && probe.modified == *modified
    {
        return probe.answer;
    }
    let answer = ask();
    if let (Some(file), Some((path, (size, modified))), false) = (&file, &stamped, answer.is_empty()) {
        let probe = CachedProbe {
            version: PROBE_VERSION,
            program: path.display().to_string(),
            size: *size,
            modified: *modified,
            answer: answer.clone(),
        };
        if let Ok(bytes) = postcard::to_allocvec(&probe) {
            let _ = std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")));
            let temporary = file.with_extension("tmp");
            if std::fs::write(&temporary, &bytes).is_ok() {
                let _ = std::fs::rename(&temporary, file);
            }
        }
    }
    answer
}

fn kpse_roots(locator: &str, cache: Option<&Path>, env: &[(String, String)]) -> Vec<PathBuf> {
    let fields = probed(locator, "roots", cache, || {
        let request: Vec<String> = TEXMF_VARIABLES.iter().map(|name| format!("${name}")).collect();
        let Ok(output) = std::process::Command::new(locator)
            .arg(format!("--expand-var={}", request.join(&KPSE_SEPARATOR.to_string())))
            .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .output()
        else {
            return Vec::new();
        };
        let Ok(text) = String::from_utf8(output.stdout) else { return Vec::new() };
        let mut fields: Vec<String> = text.trim().split(KPSE_SEPARATOR).map(|field| field.trim().to_string()).collect();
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
    });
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

/// The first line `program --version` prints, asked once per process: the
/// release of the engine a document is run with, which decides the facts
/// that change between releases (`\pdftexrevision`, `\XeTeXrevision`,
/// LuaTeX's math modes). `None` without that engine on `PATH`.
pub fn engine_banner(program: &'static str) -> Option<String> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static BANNERS: OnceLock<Mutex<HashMap<&'static str, Option<String>>>> = OnceLock::new();
    let banners = BANNERS.get_or_init(Default::default);
    let mut banners = banners.lock().unwrap_or_else(|e| e.into_inner());
    banners
        .entry(program)
        .or_insert_with(|| {
            let output = std::process::Command::new(program)
                .arg("--version")
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()?;
            String::from_utf8_lossy(&output.stdout).lines().next().map(str::to_string)
        })
        .clone()
}

/// The last `-`-separated field of a banner's version, as `pdftex
/// --version` prints `pdfTeX 3.141592653-2.6-1.40.28 (TeX Live 2025)`:
/// `1.40.28`.
pub fn engine_release(program: &'static str) -> Option<String> {
    let banner = engine_banner(program)?;
    let version = banner.split_whitespace().nth(1)?;
    Some(version.rsplit('-').next()?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree's `ls-R` that names a file since deleted does not hide the
    /// file of a later tree: kpathsea passes over it, and so does the index.
    #[test]
    fn a_file_an_ls_r_names_but_that_is_gone_falls_through_to_the_next_tree() {
        let dir = std::env::temp_dir().join(format!("satex-trees-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (stale, real) = (dir.join("local"), dir.join("dist"));
        std::fs::create_dir_all(stale.join("tex/latex/gone")).unwrap();
        std::fs::write(stale.join("ls-R"), "./tex/latex/gone:\nx.sty\n").unwrap();
        std::fs::create_dir_all(real.join("tex/latex/x")).unwrap();
        std::fs::write(real.join("tex/latex/x/x.sty"), "").unwrap();
        std::fs::write(real.join("ls-R"), "./tex/latex/x:\nx.sty\n").unwrap();
        let trees = discover(&Request { roots: vec![stale, real.clone()], ..Request::default() });
        assert_eq!(trees.get("x.sty"), Some(real.join("tex/latex/x/x.sty")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: kpathsea finds `thumbnails/x.jpeg` in a tree by the
    /// folders the name spells, wherever they hang. Pins a false
    /// missing-graphic on Elsevier's CAS class, which loads its e-mail icon
    /// that way; a name that climbs out (`../x`) stays no tree's.
    #[test]
    fn a_name_with_folders_is_found_under_them() {
        let dir = std::env::temp_dir().join(format!("satex-under-{}", std::process::id()));
        let at = dir.join("tex/latex/pack/thumbnails");
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join("x.jpeg"), "").unwrap();
        let trees = discover(&Request { roots: vec![dir.clone()], ..Request::default() });
        assert_eq!(trees.get_under("thumbnails/x.jpeg"), Some(at.join("x.jpeg")));
        assert_eq!(trees.get_under("pack/thumbnails/x.jpeg"), Some(at.join("x.jpeg")));
        assert_eq!(trees.get_under("nails/x.jpeg"), None);
        assert_eq!(trees.get_under("../thumbnails/x.jpeg"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: a process that stays (the language server, `--watch`) sees a file that came to
    /// or went from a tree without an `ls-R` at its next run. Pins the index it kept in memory
    /// and never checked again; a tree that did not change keeps it.
    #[test]
    fn a_kept_index_is_checked_at_the_next_run() {
        let dir = std::env::temp_dir().join(format!("satex-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (deep, other) = (dir.join("tex/latex/a/b/x.sty"), dir.join("tex/generic/c/x.sty"));
        [&deep, &other].iter().for_each(|f| std::fs::create_dir_all(f.parent().unwrap()).unwrap());
        // a folder's time moves with the system's clock, whose ticks are up to 16 ms apart
        let tick = || std::thread::sleep(std::time::Duration::from_millis(50));
        let look = || discover(&Request { roots: vec![dir.clone()], ..Request::default() });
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
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: the index is searched as it stands in its file. Pins that the first, the last and
    /// every name between is found with its directories in search order, that a name only beginning
    /// like another or sorting past either end is not, and that iterating gives what asking gives.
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

    /// Intuition: the font index comes from the trees' `ls-R` files, kept with the index of `tex`.
    /// A tree without one is walked on asking. Pins that a font added to such a tree is found
    /// though the kept index is as old as before, and that the first tree still wins.
    #[test]
    fn fonts_come_from_the_kept_index_and_from_trees_without_a_list() {
        let dir = std::env::temp_dir().join(format!("satex-fonts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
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
        let locate = |name| crate::engine::tfm::locate(&dir, &roots, name, "tfm");
        assert_eq!(locate("cmr10"), Some(listed.join("fonts/tfm/x/cmr10.tfm")));
        assert_eq!(locate("mine"), Some(own.join("fonts/tfm/x/mine.tfm")));
        assert_eq!(locate("new"), Some(own.join("fonts/tfm/x/new.tfm")));
        assert_eq!(locate("no"), None);
        let all = crate::engine::tfm::font_files(&roots, ".tfm");
        assert_eq!(all.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["cmr10.tfm", "mine.tfm", "new.tfm"]);
        assert_eq!(all[1].1, own.join("fonts/tfm/x/mine.tfm"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: with no year asked for, the fallback takes the tree of the TeX Live whose
    /// `tex` runs, not the newest under `/usr/local/texlive`. Bug: an older release first on
    /// the path was analysed against the newest's files (fonts it lacks found).
    #[test]
    fn the_fallback_takes_the_installation_on_the_path() {
        let dir = std::env::temp_dir().join(format!("satex-onpath-{}", std::process::id()));
        let bin = dir.join("2019/bin/x86_64-linux");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(dir.join("2019/texmf-dist")).unwrap();
        std::fs::write(bin.join("tex"), "").unwrap();
        let tree = installation_of(&bin.join("tex"));
        assert_eq!(tree, Some(dir.join("2019/texmf-dist")));
        let roots = fallback_roots(None, Platform::Linux, tree.clone());
        assert!(roots.contains(&dir.join("2019/texmf-dist")), "{roots:?}");
        assert!(!roots.iter().any(|r| r.starts_with("/usr/local/texlive/") && r.ends_with("texmf-dist")), "{roots:?}");
        // a year asked for still wins
        assert!(!fallback_roots(Some(2019), Platform::Linux, tree).contains(&dir.join("2019/texmf-dist")));
        assert_eq!(installation_of(Path::new("/usr/bin/tex")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A tree whose path names no year takes it from TeX Live's release file.
    #[test]
    fn the_release_file_names_the_year() {
        let dir = std::env::temp_dir().join(format!("satex-release-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tex")).unwrap();
        std::fs::write(dir.join("release-texlive.txt"), "TeX Live (https://tug.org/texlive) version 2026\n").unwrap();
        let trees = discover(&Request { roots: vec![dir.clone()], ..Request::default() });
        assert_eq!(trees.distribution.year, Some(2026));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
