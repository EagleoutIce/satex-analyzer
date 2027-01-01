//! What a package's own documentation says about a command, for hover.
//! Each established doc convention is a [`DocPlugin`]: it reads the package's documented sources
//! (`texmf-dist/source/…`, `…/doc/…`) and adds entries or links. Mining is best effort and runs off
//! the analysis thread: a missing or broken file yields nothing, and a lookup never waits. A
//! package's entries are mined once per process.

pub mod examples;
pub mod kept;
mod l3doc;
mod labels;
mod ltxdoc;
pub mod markup;
pub mod mined;
pub mod texdoc;
mod verbatim;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use crate::plugins::provider::packages::PackageList;
use crate::project::config::DocsConfig;

/// Whether an entry documents a command for users or its implementation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Audience {
    User,
    Code,
}

/// One documented command.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    /// Without the backslash.
    pub name: String,
    /// The usage line, `\name{⟨arg⟩}…`, when the documentation gives one.
    pub usage: Option<String>,
    /// The first sentence of its description, Markdown.
    pub text: Option<String>,
    pub audience: Audience,
    /// The stem of the file it was documented in.
    pub from: String,
    /// The manual that shows it: label and URL.
    pub link: Option<(String, String)>,
    /// Where it is documented.
    pub at: Option<Place>,
    /// Where the manual shows it in use, best first.
    #[serde(default)]
    pub examples: Vec<examples::Example>,
}

/// A place in a documented source: its file, 1-based line and the heading it stands under.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Place {
    pub path: String,
    pub line: usize,
    pub section: Option<String>,
}

/// A package's documented sources: its `source/…` and `doc/…` directories.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Dirs {
    pub source: Option<PathBuf>,
    pub doc: Option<PathBuf>,
}

/// One doc convention.
pub trait DocPlugin: Sync {
    /// Adds the entries this convention documents in `text` of `file`.
    fn mine(&self, _config: &DocsConfig, _file: &Path, _text: &str, _out: &mut Vec<Entry>) {}
    /// Links the entries mined from `dirs` to their manual.
    fn link(&self, _config: &DocsConfig, _dirs: &Dirs, _entries: &mut [Entry]) {}
}

/// The doc conventions, in order: a new one is one more line.
pub const PLUGINS: &[&dyn DocPlugin] =
    &[&ltxdoc::Ltxdoc, &l3doc::L3doc, &labels::Labels, &texdoc::Texdoc, &mined::Mined];

impl Dirs {
    /// The tree both stand under.
    fn root(&self) -> Option<PathBuf> {
        let dir = self.source.as_ref().or(self.doc.as_ref())?;
        let top = |p: &&Path| p.file_name().is_some_and(|n| n == "source" || n == "doc");
        dir.ancestors().find(top)?.parent().map(Path::to_path_buf)
    }

    /// The documented sources of the package `file` belongs to: the deepest `⟨root⟩/source/⟨path…⟩`
    /// and `⟨root⟩/doc/⟨path…⟩` for `⟨root⟩/tex/⟨path⟩/f.sty` that exist (TDS). The format folder may
    /// differ: pgf runs from `tex/latex/pgf`, its manual is in `doc/generic/pgf`. Another format's
    /// folder counts only when no third has one by that name: `doc/latex/base` and `doc/etex/base` are
    /// no plain TeX's.
    pub fn of(config: &DocsConfig, file: &Path) -> Option<Dirs> {
        let parts: Vec<_> = file.parent()?.components().collect();
        let at = parts.iter().rposition(|c| c.as_os_str() == "tex")?;
        let root: PathBuf = parts[..at].iter().collect();
        let rest = &parts[at + 1..];
        let (format, package) = rest.split_first()?;
        let find = |top: &str| {
            let top = root.join(top);
            let under = |f: &Path, n: usize| package[..n].iter().fold(f.to_path_buf(), |p, c| p.join(c));
            let own = (1..=package.len()).rev().map(|n| under(&top.join(format), n)).find(|d| d.is_dir());
            own.or_else(|| {
                let formats: Vec<PathBuf> = entries_of(&top).collect();
                (1..=package.len()).rev().find_map(|n| {
                    let mut found = formats.iter().map(|f| under(f, n)).filter(|d| d.is_dir());
                    found.next().filter(|_| found.next().is_none())
                })
            })
        };
        let dirs = Dirs { source: find(&config.source_root), doc: find(&config.doc_root) };
        (dirs.source.is_some() || dirs.doc.is_some()).then_some(dirs)
    }

    fn files(&self, config: &DocsConfig) -> Vec<PathBuf> {
        // and one folder down: KOMA-Script keeps its guide's sources in `source/latex/koma-script/doc`
        let mut out: Vec<PathBuf> = [&self.source, &self.doc]
            .into_iter()
            .flatten()
            .flat_map(|d| entries_of(d))
            .flat_map(|p| if p.is_dir() { entries_of(&p).collect() } else { vec![p] })
            .filter(|p| p.extension().is_some_and(|e| config.extensions.iter().any(|m| e == m.as_str())) && p.is_file())
            .collect();
        // a translation (`common-fontsize-de.tex`) after the English text, whose entry the first found makes
        let translated = |p: &PathBuf| {
            stem(p)
                .rsplit_once('-')
                .is_some_and(|(_, l)| l.len() == 2 && l != "en" && l.chars().all(|c| c.is_ascii_lowercase()))
        };
        out.sort_by_key(|p| (translated(p), p.clone()));
        out
    }
}

/// The paths in `dir`, none if it cannot be read.
fn entries_of(dir: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    kept::note(dir);
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
}

fn read(file: &Path) -> std::io::Result<Vec<u8>> {
    kept::note(file);
    crate::util::read(file)
}

/// The file name of `p` without its extension, empty if it has none.
fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Every entry `plugins` find in `dirs`, by name: a user entry before an
/// implementation one, then the first found.
pub fn mine(plugins: &[&dyn DocPlugin], config: &DocsConfig, dirs: &Dirs) -> HashMap<String, Entry> {
    let (mut entries, mut texts) = (Vec::new(), Vec::new());
    for file in dirs.files(config) {
        let Ok(bytes) = read(&file) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        for plugin in plugins {
            // A plugin that fails on one file loses only that file.
            let mut found = Vec::new();
            match crate::util::guard::caught(|| plugin.mine(config, &file, &text, &mut found)) {
                Ok(()) => entries.append(&mut found),
                Err(bug) => {
                    crate::util::progress::note!("satex: {}", bug.message(&format!("reading {}", file.display())))
                }
            }
        }
        if file.extension().is_none_or(|e| e != mined::EXTENSION) {
            texts.push((file, text.into_owned()));
        }
    }
    for plugin in plugins {
        if let Err(bug) = crate::util::guard::caught(|| plugin.link(config, dirs, &mut entries)) {
            eprintln!("satex: {}", bug.message("linking the documentation"));
        }
    }
    // A file implements a name where its code documents it (`\begin{macro}`):
    // its own manual speaks for it, not another that only mentions it. An option's
    // manual is often a file of its own (amsldoc for amsmath): any of the package counts.
    let implements: std::collections::HashSet<(String, String)> = entries
        .iter()
        .filter(|e| e.audience == Audience::Code && !e.name.starts_with("option:"))
        .map(|e| (e.name.clone(), e.from.clone()))
        .collect();
    let rank = |e: &Entry| {
        let own = implements.contains(&(e.name.clone(), e.from.clone()));
        (own || !implements.iter().any(|(n, _)| *n == e.name), e.audience == Audience::User)
    };
    let mut out: HashMap<String, Entry> = HashMap::new();
    for e in entries {
        match out.get_mut(&e.name) {
            Some(old) => {
                // Implementation prose never stands in for a user's description.
                let better = rank(&e) > rank(old)
                    || (rank(&e) == rank(old) && old.text.is_none() && e.text.is_some() && e.audience == old.audience);
                if better {
                    let usage = old.usage.take();
                    *old = e;
                    old.usage = old.usage.take().or(usage);
                } else if old.usage.is_none() {
                    old.usage = e.usage;
                }
            }
            None => {
                out.insert(e.name.clone(), e);
            }
        }
    }
    if let Err(bug) = crate::util::guard::caught(|| examples::link(config, dirs.root().as_deref(), &texts, &mut out)) {
        eprintln!("satex: {}", bug.message("finding the examples"));
    }
    out
}

/// What the package `file` is, in a line, best source first: the
/// installation's package list, the first sentence of its README, the text
/// of its `\ProvidesPackage`.
pub fn about(config: &DocsConfig, file: &Path) -> Option<String> {
    catalogue_of(file)
        .and_then(|c| c.line(file).map(str::to_string))
        .or_else(|| readme(Dirs::of(config, file)?.doc.as_deref()?))
        .or_else(|| provided(&crate::util::read_to_string(file).ok()?))
}

/// What the package list of the installation `base` says of each file's
/// package, by the file's path below `base`.
pub struct Catalogue {
    base: PathBuf,
    lines: HashMap<String, String>,
}

impl Catalogue {
    /// The description of the package `file` belongs to: the one that lists that very
    /// file, so a development pre-release listing the same name does not answer.
    pub fn line(&self, file: &Path) -> Option<&str> {
        let rel = file.strip_prefix(&self.base).ok()?;
        let rel = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
        self.lines.get(&rel).map(String::as_str)
    }
}

/// The catalogue of the installation `path` belongs to.
pub fn catalogue_of(path: &Path) -> Option<Arc<Catalogue>> {
    path.ancestors().find_map(catalogue)
}

/// The catalogue of the installation `base`, read once per state of its package list.
fn catalogue(base: &Path) -> Option<Arc<Catalogue>> {
    /// The file's fingerprint, and what it held.
    type Known = (u64, Arc<Catalogue>);
    static READ: Mutex<Option<HashMap<PathBuf, Known>>> = Mutex::new(None);
    let list = PackageList::of(base)?;
    let print = crate::project::overlay::fingerprint(&list.file);
    let mut read = crate::util::lock(&READ);
    let read = read.get_or_insert_with(HashMap::new);
    if let Some((_, known)) = read.get(base).filter(|(then, _)| *then == print) {
        return Some(known.clone());
    }
    let mut lines = HashMap::new();
    for p in list.read().into_iter().filter(|p| !p.shortdesc.is_empty()) {
        for file in p.files {
            lines.entry(file.path.as_str().to_string()).or_insert_with(|| p.shortdesc.clone());
        }
    }
    let made = Arc::new(Catalogue { base: base.to_path_buf(), lines });
    read.insert(base.to_path_buf(), (print, made.clone()));
    Some(made)
}

/// The first sentence of a README's first paragraph of prose.
fn readme(doc: &Path) -> Option<String> {
    let path = entries_of(doc).find(|p| stem(p).eq_ignore_ascii_case("readme") && p.is_file())?;
    let text = crate::util::read_to_string(path).ok()?;
    let para = text
        .split("\n\n")
        .map(|p| p.lines().map(str::trim).collect::<Vec<_>>().join(" "))
        .find(|p| p.split_whitespace().count() > 5 && p.starts_with(char::is_alphabetic))?;
    markup::sentence(&para)
}

/// The text after date and version in `\ProvidesPackage{x}[date version text]`.
fn provided(code: &str) -> Option<String> {
    let at = code.find("\\Provides")?;
    let (rest, _) = markup::group(code[at..].split_once('}')?.1, '[', ']')?;
    let version = |w: &str| w.contains('/') || w.trim_start_matches('v').starts_with(|c: char| c.is_ascii_digit());
    let words: Vec<&str> = rest.split_whitespace().skip_while(|w| version(w)).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

type Entries = Arc<HashMap<String, Entry>>;
/// When the folder of the sources and that of the manual last changed.
type Stamp = [Option<SystemTime>; 2];
/// How long a package counts as having no manual.
const AGAIN: Duration = Duration::from_secs(1);

fn stamp(dirs: &Dirs) -> Stamp {
    [&dirs.source, &dirs.doc].map(|d| std::fs::metadata(d.as_ref()?).ok()?.modified().ok())
}

impl State {
    /// The slot of `dirs`, unless it is from an older state of the folders.
    fn slot(&self, dirs: &Dirs) -> Option<Option<Entries>> {
        match self.slots.get(dirs)? {
            None => Some(None),
            Some((then, entries)) => (*then == stamp(dirs)).then(|| Some(entries.clone())),
        }
    }
}

type Subscriber = Box<dyn Fn(&[String]) + Send + Sync>;

#[derive(Default)]
struct State {
    /// Each directory's package. One without a manual is looked for again after [`AGAIN`]: the browser gets
    /// the manuals after the first run.
    dirs: HashMap<PathBuf, (Option<Dirs>, Instant)>,
    /// Each package: `None` while queued or mined, else its entries and the state of its folders they are from.
    slots: HashMap<Dirs, Option<(Stamp, Entries)>>,
    queue: std::collections::VecDeque<Dirs>,
    working: bool,
}

/// The mined entries of each package, filled by one background thread.
pub struct Index {
    plugins: &'static [&'static dyn DocPlugin],
    config: DocsConfig,
    state: Mutex<State>,
    subscribers: Mutex<Vec<Subscriber>>,
}

impl Index {
    pub fn new(plugins: &'static [&'static dyn DocPlugin], config: DocsConfig) -> Arc<Index> {
        Arc::new(Index { plugins, config, state: Mutex::default(), subscribers: Mutex::default() })
    }

    /// Calls `f` with the names of each package once it is mined.
    pub fn subscribe(&self, f: Subscriber) {
        crate::util::lock(&self.subscribers).push(f);
    }

    pub fn request(self: &Arc<Self>, file: &Path) {
        if let Some(dirs) = self.dirs(file) {
            self.start(dirs, false);
        }
    }

    /// What the package of `file` documents about `name`, if mined by now;
    /// else nothing, and mining starts.
    pub fn lookup(self: &Arc<Self>, file: &Path, name: &str) -> Option<Entry> {
        self.lookup_in(self.dirs(file)?, name, false)
    }

    /// [`Index::lookup`], mining the package here when no one has yet.
    pub fn lookup_now(self: &Arc<Self>, file: &Path, name: &str) -> Option<Entry> {
        self.lookup_in(self.dirs(file)?, name, true)
    }

    /// What the manuals in `dirs` document about `name`; `wait` mines them here when no one has yet.
    pub fn lookup_in(self: &Arc<Self>, dirs: Dirs, name: &str, wait: bool) -> Option<Entry> {
        if !wait {
            return self.start(dirs, true)?.get(name).cloned();
        }
        {
            let mut state = crate::util::lock(&self.state);
            match state.slot(&dirs) {
                Some(slot) => return slot?.get(name).cloned(),
                None => state.slots.insert(dirs.clone(), None),
            };
        }
        self.fill(dirs).get(name).cloned()
    }

    /// Whether someone asks again once a package is mined: a lookup then need not wait.
    pub fn listened(&self) -> bool {
        !crate::util::lock(&self.subscribers).is_empty()
    }

    /// The documented sources of `file`'s package.
    pub fn dirs(&self, file: &Path) -> Option<Dirs> {
        let mut state = crate::util::lock(&self.state);
        let folder = file.parent()?;
        if let Some((dirs, then)) = state.dirs.get(folder)
            && (dirs.as_ref().is_some_and(|d| d.doc.is_some()) || then.elapsed() < AGAIN)
        {
            return dirs.clone();
        }
        let dirs = Dirs::of(&self.config, file);
        state.dirs.insert(folder.to_path_buf(), (dirs.clone(), Instant::now()));
        dirs
    }

    pub fn knows(&self, name: &str) -> bool {
        let state = crate::util::lock(&self.state);
        state.slots.values().flatten().any(|(_, e)| e.contains_key(name))
    }

    /// The entries of `dirs` when mined; else queues them. Where no
    /// thread starts (the browser) a lookup (`inline`) mines them at once.
    fn start(self: &Arc<Self>, dirs: Dirs, inline: bool) -> Option<Entries> {
        {
            let mut state = crate::util::lock(&self.state);
            if let Some(slot) = state.slot(&dirs) {
                return slot;
            }
            state.slots.insert(dirs.clone(), None);
            state.queue.push_back(dirs.clone());
            if state.working {
                return None;
            }
            state.working = true;
        }
        let me = self.clone();
        if std::thread::Builder::new().name("satex-docs".into()).spawn(move || me.work()).is_ok() {
            return None;
        }
        let mut state = crate::util::lock(&self.state);
        state.working = false;
        state.queue.retain(|d| *d != dirs);
        state.slots.remove(&dirs);
        drop(state);
        inline.then(|| self.fill(dirs))
    }

    fn work(&self) {
        loop {
            let next = {
                let mut state = crate::util::lock(&self.state);
                let next = state.queue.pop_front();
                state.working = next.is_some();
                next
            };
            let Some(dirs) = next else { return };
            self.fill(dirs);
        }
    }

    fn fill(&self, dirs: Dirs) -> Entries {
        // before the reading: a file that comes meanwhile is read next time
        let then = stamp(&dirs);
        let entries = Arc::new(mine(self.plugins, &self.config, &dirs));
        crate::util::lock(&self.state).slots.insert(dirs, Some((then, entries.clone())));
        let names: Vec<String> = entries.keys().cloned().collect();
        {
            let subscribers = crate::util::lock(&self.subscribers);
            for f in subscribers.iter() {
                f(&names);
            }
        }
        entries
    }
}

/// The index of this process, over [`PLUGINS`]. The first use fixes its settings.
pub fn index(config: &DocsConfig) -> &'static Arc<Index> {
    static INDEX: OnceLock<Arc<Index>> = OnceLock::new();
    INDEX.get_or_init(|| Index::new(PLUGINS, config.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn tree(tag: &str) -> PathBuf {
        let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join(format!("target/scratch/docs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in ["tex/latex/pkg", "source/latex/pkg", "doc/latex/pkg"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("tex/latex/pkg/pkg.sty"), "").unwrap();
        root
    }

    fn wait(index: &Arc<Index>, file: &Path, name: &str) -> Option<Entry> {
        (0..500).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            index.lookup(file, name)
        })
    }

    static RELEASED: AtomicBool = AtomicBool::new(false);
    struct Slow;
    impl DocPlugin for Slow {
        fn mine(&self, _: &DocsConfig, file: &Path, _: &str, out: &mut Vec<Entry>) {
            while !RELEASED.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            out.push(Entry {
                name: "foo".into(),
                usage: None,
                text: Some("Slow.".into()),
                audience: Audience::User,
                examples: Vec::new(),
                from: file.to_string_lossy().into(),
                link: None,
                at: None,
            });
        }
    }

    /// The playground fetches the manuals after its first run, which had asked for them already.
    #[test]
    fn a_manual_that_comes_later_is_read() {
        let root = tree("later");
        let doc = root.join("doc/latex/pkg");
        std::fs::remove_dir(&doc).unwrap();
        let index = Index::new(PLUGINS, DocsConfig::default());
        let sty = root.join("tex/latex/pkg/pkg.sty");
        assert!(index.lookup_now(&sty, "foo").is_none());
        let row = |name: &str| format!(r#"[{{"name": "{name}", "text": "Draws {name}."}}]"#);
        std::fs::create_dir_all(&doc).unwrap();
        std::fs::write(doc.join("pkg.satex-docs"), row("foo")).unwrap();
        std::thread::sleep(AGAIN);
        assert_eq!(index.lookup_now(&sty, "foo").unwrap().text.as_deref(), Some("Draws foo."));
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(doc.join("more.satex-docs"), row("bar")).unwrap();
        assert_eq!(index.lookup_now(&sty, "bar").unwrap().text.as_deref(), Some("Draws bar."));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_lookup_never_waits_for_mining() {
        let root = tree("slow");
        std::fs::write(root.join("source/latex/pkg/pkg.dtx"), "").unwrap();
        const SLOW: &[&dyn DocPlugin] = &[&Slow];
        let index = Index::new(SLOW, DocsConfig::default());
        let sty = root.join("tex/latex/pkg/pkg.sty");
        assert_eq!(index.lookup(&sty, "foo"), None);
        RELEASED.store(true, Ordering::SeqCst);
        assert_eq!(wait(&index, &sty, "foo").and_then(|e| e.text), Some("Slow.".into()));
        let _ = std::fs::remove_dir_all(&root);
    }

    struct Panics;
    impl DocPlugin for Panics {
        fn mine(&self, _: &DocsConfig, _: &Path, text: &str, _: &mut Vec<Entry>) {
            assert!(!text.contains("boom"));
        }
    }
    const BROKEN: &[&dyn DocPlugin] = &[&Panics, &ltxdoc::Ltxdoc, &l3doc::L3doc, &texdoc::Texdoc];

    #[test]
    fn broken_sources_yield_what_they_can() {
        let root = tree("broken");
        let src = root.join("source/latex/pkg");
        std::fs::write(src.join("a.dtx"), b"% \\begin{function}{\\x:n\n% \\begin{syntax}\xff\xfe boom {{{").unwrap();
        std::fs::create_dir_all(src.join("dir.dtx")).unwrap();
        std::fs::write(src.join("b.dtx"), "% \\DescribeMacro{\\bar}\n% Draws a bar.\n").unwrap();
        let index = Index::new(BROKEN, DocsConfig::default());
        let sty = root.join("tex/latex/pkg/pkg.sty");
        index.lookup(&sty, "bar");
        assert_eq!(wait(&index, &sty, "bar").and_then(|e| e.text), Some("Draws a bar.".into()));
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A package's sources hold whatever its author wrote: no miner ends the run at one.
    #[test]
    fn no_documented_source_is_too_broken() {
        const OWN: [&str; 24] = [
            "\\begin{macro}",
            "\\end{macro}",
            "\\DescribeMacro",
            "\\begin{function}",
            "\\begin{syntax}",
            "\\cs",
            "\\marg",
            "\\oarg{",
            "|",
            "`",
            "'",
            "<",
            ">",
            "\\meta{",
            "\\section{",
            "\\item[",
            "\\def\\a",
            "\\newcommand{\\a}[",
            "#",
            "=",
            ",",
            "\\begin{variable}",
            "%% ",
            "@",
        ];
        let config = DocsConfig::default();
        for text in crate::util::broken(&OWN, 14, 4000) {
            for file in ["a.dtx", "a.sty", "a.tex"] {
                for plugin in PLUGINS {
                    plugin.mine(&config, Path::new(file), &text, &mut Vec::new());
                }
            }
        }
    }
}
