//! kpathsea search-path variables (`TEXINPUTS`, `BIBINPUTS`, `BSTINPUTS`,
//! `TFMFONTS`, `ENCFONTS`), resolved as a real build sees them: the environment,
//! then the `latexmkrc` or Makefile, then `satex.yaml`'s `paths.*` (kpathsea
//! manual, "Path sources"; latexmk manual, "ensure_path"). [`effective`] expands
//! the syntax against the build's working directory.
//!
//! [`crate::engine::loader::Resolver`] searches the expanded directories;
//! [`env_vars`] hands the raw value to a `kpsewhich` child, which resolves it itself.

use crate::fixed::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::project::build_files::Project;
use crate::util::url::{NATIVE, Syntax};
pub use crate::util::url::{file_url, from_file_url};

/// The kpathsea variables satex tracks.
pub const VARIABLES: [&str; 5] = ["TEXINPUTS", "BIBINPUTS", "BSTINPUTS", "TFMFONTS", "ENCFONTS"];

/// The kpathsea list separator (manual, "Path searching"): `:`, except on Windows,
/// where it would clash with drive letters.
pub const SEPARATOR: char = NATIVE.list;

named_enum! {
    /// Where an [`Effective`] value was read from, in the order satex tries them.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Source {
        Env => "environment",
        Latexmkrc => "latexmkrc",
        Make => "makefile",
        Config => "satex.yaml",
        Unset => "unset",
    }
}

/// One kpathsea path variable: the raw value (for `kpsewhich`'s environment, which
/// expands `//` and `!!` itself) and the directories satex's resolver searches.
#[derive(Clone, Debug)]
pub struct Effective {
    pub variable: &'static str,
    pub raw: String,
    pub source: Source,
    pub dirs: Vec<PathBuf>,
    /// `limits.search_entries` ended the search for its directories.
    pub cut: bool,
}

/// `limits.search_entries` unless set.
pub const SEARCH_ENTRIES: u64 = 100_000;

/// `limits.search_entries`, 0 for none.
static ENTRIES: AtomicU64 = AtomicU64::new(SEARCH_ENTRIES);

/// Sets `limits.search_entries`.
pub fn set_search_entries(most: u64) {
    ENTRIES.store(most, Ordering::Relaxed);
}

/// One component of a kpathsea path value.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Component {
    /// An empty component, the compile-time default path. It adds no directory:
    /// the resolver already searches the distribution trees.
    Default,
    Dir {
        path: PathBuf,
        recursive: bool,
    },
}

/// Splits a kpathsea path value on [`SEPARATOR`], reading a leading `!!` and a
/// trailing `//` off each component. `!!` has no effect: lookup always stats the
/// candidate directly, never trusting a directory listing.
fn parse(value: &str) -> Vec<Component> {
    parse_in(value, NATIVE)
}

fn parse_in(value: &str, syntax: Syntax) -> Vec<Component> {
    value
        .split(syntax.list)
        .map(|raw| {
            let raw = raw.trim();
            if raw.is_empty() {
                return Component::Default;
            }
            let raw = raw.strip_prefix("!!").unwrap_or(raw);
            // The recursive marker is a doubled separator, and Windows writes it with either slash.
            let mut tail = raw.chars().rev();
            let recursive = tail.next().is_some_and(|c| syntax.is_separator(c))
                && tail.next().is_some_and(|c| syntax.is_separator(c));
            // Collecting keeps a drive prefix and root that trimming the string would break.
            let path: PathBuf = Path::new(raw).components().collect();
            Component::Dir { path, recursive }
        })
        .collect()
}

/// The files kpathsea's `//` finds below `directory`, sorted: links are followed, folders whose name starts with
/// a dot are not entered (kpathsea manual, "Subdirectory expansion"). `listed` is told each folder looked in,
/// `directory` itself also where it is none. A folder reached by links is read once below each folder of the
/// first level: links between folders would else spell more paths than any walk ends on.
pub fn below(directory: &Path, listed: impl FnMut(&Path)) -> Vec<PathBuf> {
    let mut all = u64::MAX;
    below_within(directory, &mut all, listed)
}

/// [`below`], ended once `left` entries were looked at.
fn below_within(directory: &Path, left: &mut u64, mut listed: impl FnMut(&Path)) -> Vec<PathBuf> {
    if !directory.is_dir() {
        listed(directory);
        return Vec::new();
    }
    let mut linked = HashSet::default();
    let left = std::cell::Cell::from_mut(left);
    let mut enters = |e: &walkdir::DirEntry| {
        left.set(left.get().saturating_sub(1));
        if e.depth() == 0 || !e.file_type().is_dir() {
            return true;
        }
        let top = || e.path().strip_prefix(directory).ok()?.components().next().map(|c| c.as_os_str().to_os_string());
        !e.file_name().as_encoded_bytes().starts_with(b".")
            && (!e.path_is_symlink() || linked.insert((top(), std::fs::canonicalize(e.path()).ok())))
    };
    let mut files = Vec::new();
    let walk = walkdir::WalkDir::new(directory).follow_links(true).sort_by_file_name().into_iter();
    for entry in walk.filter_entry(|e| enters(e)).take_while(|_| left.get() > 0).flatten() {
        match entry.file_type() {
            t if t.is_dir() => listed(entry.path()),
            t if t.is_file() => files.push(entry.into_path()),
            _ => {}
        }
    }
    files
}

/// A component's directories, relative ones against `cwd`, the build's working
/// directory (not necessarily the document's).
fn expand(component: &Component, cwd: &Path, left: &mut u64) -> Vec<PathBuf> {
    match component {
        Component::Default => Vec::new(),
        Component::Dir { path, recursive } => {
            let root = if path.as_os_str().is_empty() {
                cwd.to_path_buf()
            } else if path.is_absolute() {
                path.clone()
            } else {
                cwd.join(path)
            };
            if !*recursive {
                return vec![root];
            }
            let mut dirs = Vec::new();
            below_within(&root, left, |dir| {
                // A folder that comes is searched too.
                crate::project::overlay::folders(dir);
                dirs.push(dir.to_path_buf());
            });
            dirs
        }
    }
}

fn build(raw: String, source: Source, variable: &'static str, cwd: &Path) -> Effective {
    let mut seen = HashSet::default();
    // The user's environment names what trees it wants, a project's files might name the whole disk.
    let mut left = match (source, ENTRIES.load(Ordering::Relaxed)) {
        (Source::Env, _) | (_, 0) => u64::MAX,
        (_, most) => most,
    };
    let dirs: Vec<PathBuf> =
        parse(&raw).iter().flat_map(|c| expand(c, cwd, &mut left)).filter(|d| seen.insert(d.clone())).collect();
    Effective { variable, raw, source, dirs, cut: left == 0 }
}

/// `variable`'s effective value: the environment, the project's `latexmkrc`, its
/// Makefile, then `config_value` (`paths.<variable>` in `satex.yaml`, settable with
/// `--set`). Relative directories resolve against `cwd`.
pub fn effective(variable: &'static str, project: &Project, config_value: &[String], cwd: &Path) -> Effective {
    if let Some(value) = crate::project::overlay::variable(variable)
        && !value.is_empty()
    {
        return build(value, Source::Env, variable, cwd);
    }
    if let Some((parts, source)) = project.kpse_paths(variable) {
        return build(parts.join(&SEPARATOR.to_string()), source, variable, cwd);
    }
    if !config_value.is_empty() {
        return build(config_value.join(&SEPARATOR.to_string()), Source::Config, variable, cwd);
    }
    Effective { variable, raw: String::new(), source: Source::Unset, dirs: Vec::new(), cut: false }
}

/// The directory the build writes to, which TeX searches first for a
/// relative name it opens (web2c `open_input`, `-output-directory`).
#[derive(Clone, Debug)]
pub struct OutputDir {
    pub raw: String,
    pub source: Source,
    pub dir: PathBuf,
}

/// The output directory: the project's build files (`$aux_dir`, `$out_dir`, an
/// `-output-directory=` flag), then `config_value` (`paths.output_directory`).
/// `TEXMFOUTPUT` is not read: web2c uses it only to allow writes, not to search.
pub fn output_dir(project: &Project, config_value: &str, cwd: &Path) -> Option<OutputDir> {
    let (raw, source) = project.output_dir().or_else(|| {
        let value = config_value.trim();
        (!value.is_empty()).then(|| (value.to_string(), Source::Config))
    })?;
    let dir = cwd.join(&raw);
    Some(OutputDir { raw, source, dir })
}

/// Every tracked variable, resolved for `project`/`config`/`cwd`, in
/// [`VARIABLES`] order.
pub fn effective_all(project: &Project, config: &crate::project::config::PathsConfig, cwd: &Path) -> Vec<Effective> {
    VARIABLES.iter().map(|&variable| effective(variable, project, config.get(variable), cwd)).collect()
}

/// The resolved variables as `kpsewhich`'s environment, so its lookups use satex's
/// search and not the shell's.
pub fn env_vars(effective: &[Effective]) -> Vec<(String, String)> {
    effective.iter().filter(|e| e.source != Source::Unset).map(|e| (e.variable.to_string(), e.raw.clone())).collect()
}

// How often this thread asked [`within`].
#[cfg(any(test, feature = "counts"))]
thread_local! { pub static WITHIN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// Whether `file` lies in `dir` or below it, however written. Both are made absolute
/// first, without resolving symlinks, so `-f main.tex` and a client's link name agree.
pub fn within(dir: &Path, file: &Path) -> bool {
    #[cfg(any(test, feature = "counts"))]
    WITHIN.set(WITHIN.get() + 1);
    // Absolute and without `..`, a path is already its absolute form. This is asked
    // per document command, so it takes no cwd or copy.
    let plain = |p: &Path| p.is_absolute() && !p.components().any(|c| c == std::path::Component::ParentDir);
    if plain(dir) && plain(file) {
        return file.starts_with(dir);
    }
    // `..` resolved by name: `doc/../lib/x.sty` is not in `doc`.
    let absolute = |p: &Path| {
        // satex never changes its working directory, so it is read once: `getcwd` per
        // command occurrence is too costly.
        static CWD: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        let p = match (p.is_absolute(), CWD.get_or_init(|| std::env::current_dir().ok())) {
            (false, Some(cwd)) => cwd.join(p),
            _ => p.to_path_buf(),
        };
        let mut out = std::path::PathBuf::new();
        for c in p.components() {
            match c {
                std::path::Component::ParentDir => {
                    out.pop();
                }
                std::path::Component::CurDir => {}
                c => out.push(c),
            }
        }
        out
    };
    absolute(file).starts_with(absolute(dir))
}

/// Whether `a` and `b` name one file, symlinks resolved.
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || std::fs::canonicalize(a).ok().zip(std::fs::canonicalize(b).ok()).is_some_and(|(a, b)| a == b)
}

/// Whether `file` lies in `dir` or below it on the disk, symlinks resolved: [`within`] goes by the names alone.
pub fn holds(dir: &Path, file: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(if p.as_os_str().is_empty() { Path::new(".") } else { p }).ok();
    real(dir).zip(real(file)).is_some_and(|(dir, file)| file.starts_with(dir))
}

/// The folder of the project that `dir` is in: the repository around it, else `dir` itself, symlinks resolved. A home
/// folder kept as a repository is no project.
fn project_around(dir: &Path) -> Option<PathBuf> {
    let dir = std::fs::canonicalize(dir).ok()?;
    let repository = dir.ancestors().find(|d| d.join(".git").exists());
    let repository = repository.filter(|d| home_dir().is_none_or(|home| !home.starts_with(d)));
    Some(repository.map(Path::to_path_buf).unwrap_or(dir))
}

/// Whether `file` is of the project `main` is the root of, symlinks resolved. An unsaved document or file goes by its name.
pub fn of_project(main: &Path, file: &Path) -> bool {
    let (Ok(main), true) = (std::fs::canonicalize(main), file.exists()) else { return within(&dir_of(main), file) };
    project_around(&dir_of(&main)).is_some_and(|home| holds(&home, file))
}

/// The file to write for `path`: a link's target, so the link stays. An error for a link out of the project, which may
/// name any file of the user.
pub fn behind_link(path: &Path) -> std::io::Result<PathBuf> {
    if !path.is_symlink() {
        return Ok(path.to_path_buf());
    }
    let real = std::fs::canonicalize(path)?;
    match project_around(&dir_of(path)).is_some_and(|home| real.starts_with(home)) {
        true => Ok(real),
        false => Err(std::io::Error::other(format!("a link out of the project, to {}", real.display()))),
    }
}

/// The directory `path` lives in, for a lookup against the working directory. A bare
/// name gives `Some("")` from `Path::parent()`, which would silently act as the empty
/// path. That case and a path with no parent (as `/` has) map to `.`.
pub fn dir_of(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::url::{UNIX, WINDOWS};

    fn dirs_of(value: &str, syntax: Syntax, cwd: &Path) -> Vec<PathBuf> {
        parse_in(value, syntax).iter().flat_map(|c| expand(c, cwd, &mut { u64::MAX })).collect()
    }

    fn recursive(value: &str, syntax: Syntax) -> Vec<bool> {
        parse_in(value, syntax).iter().map(|c| matches!(c, Component::Dir { recursive: true, .. })).collect()
    }

    /// `within` answers alike for every spelling of a path: the short way for absolute
    /// paths without `..` (3% of a thesis run went into making both absolute) and the long way agree.
    #[test]
    fn within_is_one_answer_for_every_spelling() {
        let cwd = std::env::current_dir().unwrap();
        let (dir, sub) = (cwd.join("doc"), cwd.join("doc/./seg//a.tex"));
        assert!(within(&dir, &sub) && within(Path::new("doc"), &sub) && within(&dir, Path::new("doc/seg/a.tex")));
        assert!(!within(&dir, &cwd.join("docs/a.tex")) && !within(&dir, &cwd.join("lib/a.sty")));
        // `..` goes the long way and leaves the folder by name.
        assert!(!within(&dir, &cwd.join("doc/../lib/a.sty")) && within(&dir, &cwd.join("doc/x/../a.tex")));
        assert!(within(&cwd.join("doc/x/.."), &sub));
    }

    #[test]
    fn empty_component_is_the_default_path_and_contributes_nothing() {
        let cwd = Path::new("/project");
        for syntax in [UNIX, WINDOWS] {
            let value = format!("./tex{}", syntax.list);
            assert_eq!(dirs_of(&value, syntax, cwd), vec![PathBuf::from("/project/tex")], "{syntax:?}");
        }
    }

    #[test]
    fn bang_bang_is_stripped_and_relative_paths_join_cwd() {
        let cwd = Path::new("/project");
        for syntax in [UNIX, WINDOWS] {
            assert_eq!(dirs_of("!!./tex", syntax, cwd), vec![PathBuf::from("/project/tex")], "{syntax:?}");
        }
    }

    #[test]
    fn a_doubled_backslash_recurses_where_windows_writes_one() {
        assert_eq!(recursive(r"C:\texmf\tex\\", WINDOWS), vec![true]);
        assert_eq!(recursive(r"C:\texmf\tex", WINDOWS), vec![false]);
        // On a Unix path a backslash is an ordinary character, so it marks nothing.
        assert_eq!(recursive(r"/texmf/tex\\", UNIX), vec![false]);
        assert_eq!(recursive("/texmf/tex//", UNIX), vec![true]);
    }

    #[test]
    fn a_list_splits_only_on_its_own_separator() {
        assert_eq!(parse_in("a;b", UNIX).len(), 1);
        assert_eq!(parse_in("a:b", UNIX).len(), 2);
        assert_eq!(parse_in("C:/a;C:/b", WINDOWS).len(), 2);
    }

    #[test]
    fn a_trailing_separator_keeps_the_root() {
        // Trimming the string would leave `C:`, which is relative to the drive's own cwd.
        assert_eq!(parse_in("/", UNIX), vec![Component::Dir { path: PathBuf::from("/"), recursive: false }]);
        let root = expand(&parse_in("/", UNIX)[0], Path::new("/project"), &mut { u64::MAX });
        assert_eq!(root, vec![PathBuf::from("/")]);
    }

    #[test]
    fn dir_of_falls_back_to_the_working_directory_on_a_bare_name() {
        assert_eq!(dir_of(Path::new("thesis.tex")), PathBuf::from("."));
        assert_eq!(dir_of(Path::new("sub/thesis.tex")), PathBuf::from("sub"));
        assert_eq!(dir_of(Path::new("/proj/thesis.tex")), PathBuf::from("/proj"));
        assert_eq!(dir_of(Path::new("/proj/")), PathBuf::from("/"));
    }

    #[test]
    fn trailing_slash_slash_recurses_into_subdirectories() {
        let dir = std::env::temp_dir().join("satex-paths-recurse-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tex/sub")).unwrap();
        let dirs: Vec<PathBuf> = parse("tex//").iter().flat_map(|c| expand(c, &dir, &mut { u64::MAX })).collect();
        assert!(dirs.contains(&dir.join("tex")));
        assert!(dirs.contains(&dir.join("tex/sub")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// No program of that name is on `PATH`.
#[derive(Debug)]
pub struct NotOnPath(pub String);

impl std::fmt::Display for NotOnPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is not on PATH", self.0)
    }
}

impl std::error::Error for NotOnPath {}

/// The program `name` as the shell finds it: the first `PATH` entry that
/// holds it as an executable file, on Windows with a `PATHEXT` extension.
pub fn which(name: impl AsRef<std::ffi::OsStr>) -> Result<PathBuf, NotOnPath> {
    let name = Path::new(name.as_ref());
    let missing = || NotOnPath(name.display().to_string());
    let extensions: Vec<String> = if cfg!(windows) {
        let ext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        std::iter::once(String::new()).chain(ext.split(';').map(str::to_lowercase)).collect()
    } else {
        vec![String::new()]
    };
    let runnable = |path: &Path| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        }
        #[cfg(not(unix))]
        {
            path.is_file()
        }
    };
    let candidates = |dir: &Path| -> Vec<PathBuf> {
        let file = dir.join(name);
        extensions
            .iter()
            .map(|ext| {
                let mut file = file.clone().into_os_string();
                file.push(ext);
                PathBuf::from(file)
            })
            .collect()
    };
    if name.components().count() > 1 {
        return candidates(Path::new("")).into_iter().find(|p| runnable(p)).ok_or_else(missing);
    }
    let path = std::env::var_os("PATH").ok_or_else(missing)?;
    std::env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .flat_map(|dir| candidates(&dir))
        .find(|p| runnable(p))
        .ok_or_else(missing)
}

/// Drops the `PATH` entries that name no fixed folder (an empty one, `.`): in a project's folder they find the
/// project's own `kpsewhich`. For this process and all it starts, so a program is never named by satex's caller.
/// Called first in `main`, before any thread.
pub fn fix_path() {
    let Some(path) = std::env::var_os("PATH") else { return };
    let all: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let mut fixed: Vec<&Path> = all.iter().map(PathBuf::as_path).filter(|d| d.is_absolute()).collect();
    if fixed.is_empty() {
        // an empty PATH is the working folder again
        fixed.push(Path::new("/"));
    }
    if fixed != all
        && let Ok(fixed) = std::env::join_paths(fixed)
    {
        // SAFETY: no other thread runs yet that could read the environment meanwhile
        unsafe { std::env::set_var("PATH", fixed) };
    }
}

/// The user's own latexmk settings, as latexmk looks for them.
pub fn latexmkrc() -> Option<PathBuf> {
    // latexmk.pl: an empty `XDG_CONFIG_HOME` names no file, an unset one `~/.config`
    let xdg = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(set) => (!set.is_empty()).then(|| PathBuf::from(set)),
        None => home_dir().map(|h| h.join(".config")),
    };
    let places = [xdg.map(|d| d.join("latexmk/latexmkrc")), home_dir().map(|h| h.join(".latexmkrc"))];
    places.into_iter().flatten().find(|f| f.is_file())
}

/// The user's home directory: `HOME`, on Windows `USERPROFILE`.
pub fn home_dir() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Where the platform keeps a user's caches: `XDG_CACHE_HOME` or
/// `~/.cache`, `~/Library/Caches` on macOS, `LOCALAPPDATA` on Windows.
pub fn cache_dir() -> Option<PathBuf> {
    platform_dir("XDG_CACHE_HOME", ".cache", "Library/Caches", "LOCALAPPDATA")
}

/// Where the platform keeps a user's configuration: `XDG_CONFIG_HOME` or
/// `~/.config`, `~/Library/Application Support` on macOS, `APPDATA` on Windows.
pub fn config_dir() -> Option<PathBuf> {
    platform_dir("XDG_CONFIG_HOME", ".config", "Library/Application Support", "APPDATA")
}

fn platform_dir(xdg: &str, unix: &str, macos: &str, windows: &str) -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        var(windows)
    } else if cfg!(target_os = "macos") {
        home_dir().map(|h| h.join(macos))
    } else {
        var(xdg).filter(|p| p.is_absolute()).or_else(|| home_dir().map(|h| h.join(unix)))
    }
}

/// The existing paths `pattern` names, `*`, `?` and `[…]` matched one
/// component at a time, sorted.
pub fn glob(pattern: &str) -> Vec<PathBuf> {
    let wild = |c: &str| c.contains(['*', '?', '[']);
    let mut found = vec![PathBuf::new()];
    for component in Path::new(pattern).components() {
        let part = component.as_os_str().to_string_lossy();
        if !wild(&part) {
            found.iter_mut().for_each(|p| p.push(component));
            found.retain(|p| p.exists());
            continue;
        }
        let Ok(matcher) = globset::Glob::new(&part).map(|g| g.compile_matcher()) else { return Vec::new() };
        found = found
            .iter()
            .flat_map(|dir| {
                let read = if dir.as_os_str().is_empty() { Path::new(".") } else { dir.as_path() };
                std::fs::read_dir(read)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.file_name())
                    .filter(|n| matcher.is_match(n))
                    .map(|n| dir.join(n))
                    .collect::<Vec<_>>()
            })
            .collect();
    }
    found.sort();
    found
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A path or a project file line of any spelling is read.
    #[test]
    fn no_project_text_is_too_broken() {
        for text in crate::util::broken(
            &["/", "\\", ":", ";", "{", "}", ",", "!!", "//", "~", "$", "*", "?", "[", "]", "..", "\\input{", "%"],
            10,
            10_000,
        ) {
            parse(&text);
            parse_in(&text, crate::util::url::WINDOWS);
            glob(&text);
        }
    }
}
