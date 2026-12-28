//! What a project may make satex do on this machine. A project's files may be a stranger's, so what
//! runs code of theirs (a latexmkrc, a Makefile, arara lines, an xindy style) runs only once the user
//! said so: `satex compile --trust` or a Compile click in `satex gui` (both recorded here, per
//! folder), or `compile.trust` in the user's own config. No project file grants it. Only
//! in such a folder do the project's comments and `satex.yaml` switch security findings off unsaid, or raise a limit.
//!
//! Beside it, what keeps a build inside its project: [`inside`] for paths a project's files name,
//! [`claim`] for the state satex keeps in the project.
use std::path::{Component, Path, PathBuf};

/// The trusted folders, a JSON string per line. `None` where the user has no cache folder: never a
/// shared temporary one, which another user could fill.
fn record() -> Option<PathBuf> {
    crate::project::paths::cache_dir().map(|d| d.join("satex-gui.trusted"))
}

/// Whether the user trusted `dir` itself: trusting one above or below does not count.
pub fn known(dir: &Path) -> bool {
    let said = record().and_then(|f| crate::util::read_to_string(f).ok()).unwrap_or_default();
    let real = dir.canonicalize().ok();
    said.lines().any(|l| serde_json::from_str::<PathBuf>(l).is_ok_and(|d| Some(d) == real))
}

/// The folder whose trust decides for the document `main`: a link's is its target's.
pub fn folder(main: &Path) -> PathBuf {
    crate::project::paths::dir_of(&main.canonicalize().unwrap_or_else(|_| main.to_path_buf()))
}

pub fn trusted(settings: &crate::project::config::Config, main: &Path) -> bool {
    settings.compile.trust || known(&folder(main))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brought {
    pub tool: String,
    pub path: PathBuf,
}

impl Brought {
    pub fn name(&self) -> String {
        let file = self.path.file_name().unwrap_or_default().to_string_lossy();
        if self.tool == "arara" && !file.ends_with(".yaml") { "arara lines".into() } else { file.into_owned() }
    }
}

pub fn brought(
    project: &crate::project::build_files::Project,
    magic: &[crate::plugins::magic::Magic],
    main: &Path,
) -> Vec<Brought> {
    use crate::project::overlay;
    let mut out = Vec::new();
    let mut add = |tool: &str, path: PathBuf| out.push(Brought { tool: tool.to_string(), path });
    if magic.iter().any(|m| m.key == "arara") {
        add("arara", main.to_path_buf());
    }
    let names = [".araraconfig.yaml", "araraconfig.yaml", ".arararc.yaml", "arararc.yaml"];
    names.iter().map(|n| project.root.join(n)).filter(|p| overlay::is_file(p)).for_each(|p| add("arara", p));
    // the user's own rc is no code of the project's
    let own = crate::project::paths::latexmkrc();
    for file in project.files.iter().filter(|f| Some(&f.path) != own.as_ref()) {
        add(file.tool, file.path.clone());
    }
    let job = main.file_stem().unwrap_or_default();
    let mut styles: Vec<PathBuf> = overlay::names(&project.root)
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "xdy") && p.file_stem() != Some(job))
        .collect();
    styles.sort();
    styles.into_iter().for_each(|p| add("xindy", p));
    let memos = project.root.join(format!("{}.mmz", job.to_string_lossy()));
    if overlay::is_file(&memos) {
        add("memoize", memos);
    }
    out
}

pub fn remember(dir: &Path) -> std::io::Result<()> {
    if known(dir) {
        return Ok(());
    }
    let file = record().ok_or_else(|| std::io::Error::other("no cache folder to record it in"))?;
    let line = serde_json::to_string(&dir.canonicalize()?)? + "\n";
    std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
    let mut to = crate::util::append(&file)?;
    std::io::Write::write_all(&mut to, line.as_bytes())
}

/// `path` resolved, when it lies in the folder `root`: symbolic links followed, `..` refused, a file
/// not there yet allowed.
pub fn inside(root: &Path, path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    let mut rest = Vec::new();
    let mut at = path;
    let real = loop {
        if let Ok(real) = at.canonicalize() {
            break real;
        }
        if at.symlink_metadata().is_ok() {
            return None;
        }
        rest.push(at.file_name()?);
        at = at.parent()?;
    };
    let real = rest.iter().rev().fold(real, |p, n| p.join(n));
    real.starts_with(root.canonicalize().ok()?).then_some(real)
}

const OWNER: &str = "owner";

pub fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let half = || {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(crate::util::unix_now().as_nanos());
        h.finish()
    };
    format!("{:016x}{:016x}", half(), half())
}

/// This user's mark on the folders satex made: a secret of the user's cache folder, which no project
/// can know. Where it cannot be kept, a new one per call: no folder is recognized, each is made anew.
fn mark() -> String {
    let made = token();
    let Some(file) = crate::project::paths::cache_dir().map(|d| d.join("satex-build.mark")) else { return made };
    let read = || crate::util::read_to_string(&file).ok().filter(|m| m.len() == made.len());
    if let Some(mark) = read() {
        return mark;
    }
    let _ = file.parent().map(std::fs::create_dir_all);
    let next = crate::util::temporary_for(&file);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let wrote = options.open(&next).and_then(|mut f| std::io::Write::write_all(&mut f, made.as_bytes()));
    if wrote.is_ok() && std::fs::hard_link(&next, &file).is_err() && !file.exists() {
        let _ = std::fs::rename(&next, &file);
    }
    let _ = std::fs::remove_file(&next);
    read().unwrap_or(made)
}

pub fn sealed(text: &str) -> String {
    let (mark, sha) = (mark(), |t: String| crate::util::digest::sha256(t.as_bytes()));
    sha(format!("{mark}{}", sha(format!("{mark}{text}"))))
}

pub const STATE: &str = ".satex-build";

fn linked(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| m.is_symlink())
}

fn plain_file(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| m.is_file())
}

pub fn claim(project: &Path, at: &Path) -> std::io::Result<Option<PathBuf>> {
    let dir = &at.join(STATE);
    if dir.symlink_metadata().is_ok_and(|m| !m.is_dir() && !m.is_symlink()) {
        std::fs::create_dir(dir)?;
    }
    let (mark, owner) = (mark(), dir.join(OWNER));
    let ours = || !linked(dir) && !linked(&owner) && crate::util::read_to_string(&owner).is_ok_and(|m| m == mark);
    let mut kept = None;
    if !ours() {
        if dir.symlink_metadata().is_ok() && !ours() {
            match irreplaceable(project, dir) {
                true => kept = Some(set_aside(at, dir)?),
                false => std::fs::remove_dir_all(dir)?,
            }
        }
        std::fs::create_dir_all(at)?;
        let next = crate::util::fresh_dir(dir)?;
        let made = [(OWNER, mark.as_str()), (".gitignore", "*\n")];
        let mut wrote = made.iter().map(|(name, text)| crate::util::write_atomic(&next.join(name), text.as_bytes()));
        let placed = wrote.try_for_each(|w| w).and_then(|()| std::fs::rename(&next, dir));
        if let Err(e) = placed {
            let _ = std::fs::remove_dir_all(&next);
            if !ours() {
                return Err(e);
            }
        }
    }
    let links = walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.path_is_symlink());
    for link in links.filter(|e| e.path().extension().is_none_or(|x| x != "fmt")) {
        std::fs::remove_file(link.path())?;
    }
    Ok(kept)
}

/// satex 0.2.5 kept the main file's text in `warm/source` while a pipe stood in the file's place,
/// so it is safe only where a project file holds the same bytes.
fn irreplaceable(project: &Path, dir: &Path) -> bool {
    let entries = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path());
    if linked(dir) || entries(dir).any(|p| p.extension().is_some_and(|e| e == "building")) {
        return true;
    }
    let (warm, source) = (dir.join("warm"), dir.join("warm/source"));
    if linked(&warm) || source.symlink_metadata().is_err() {
        return linked(&warm);
    }
    let bytes = crate::util::read_whole(&source).ok().filter(|_| plain_file(&source));
    let same = |p: PathBuf| plain_file(&p) && crate::util::read_whole(p).ok() == bytes;
    bytes.is_none() || !entries(project).any(same)
}

fn set_aside(at: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    let free = |n: &u32| at.join(format!("{STATE}.old-{n}"));
    let old = (1..).map(|n| free(&n)).find(|p| p.symlink_metadata().is_err()).expect("a free number");
    std::fs::rename(dir, &old)?;
    if linked(&old) {
        return Ok(old);
    }
    let written = |p: &Path| p.symlink_metadata().and_then(|m| m.modified()).ok();
    for mark in std::fs::read_dir(&old)?.flatten().map(|e| e.path()) {
        let (Some(job), Some(since)) = (mark.file_stem(), written(&mark)) else { continue };
        if mark.extension().is_none_or(|e| e != "building") {
            continue;
        }
        for ext in ["aux", "toc", "lof", "lot", "out", "nav", "snm", "vrb", "loa", "lol", "thm"] {
            let mut name = job.to_os_string();
            name.push(format!(".{ext}"));
            let file = at.join(&name);
            if plain_file(&file) && written(&file).is_some_and(|t| t >= since) {
                let _ = std::fs::rename(&file, old.join(&name));
            }
        }
    }
    Ok(old)
}
