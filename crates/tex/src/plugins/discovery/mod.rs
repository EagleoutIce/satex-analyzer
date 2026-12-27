//! What a project directory holds, walked with git's rules: `.gitignore`,
//! `.ignore`, the global excludes and hidden files are skipped.

use std::path::{Path, PathBuf};

/// The files a project offers a run: documents that could be the root, the
/// classes and packages it writes itself, its build configurations and its
/// bibliographies.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Discovery {
    pub root: PathBuf,
    pub documents: Vec<PathBuf>,
    pub inputs: Vec<PathBuf>,
    pub classes: Vec<PathBuf>,
    pub packages: Vec<PathBuf>,
    pub build: Vec<PathBuf>,
    pub bibliographies: Vec<PathBuf>,
    /// The literate sources it is written as: `.dtx` files and the `.ins`
    /// batch files that extract them.
    pub literate: Vec<PathBuf>,
    /// The file a `% !TeX root` line in the project points at.
    pub declared_root: Option<PathBuf>,
    /// What the build configuration typesets: l3build's `typesetfiles`.
    pub typeset: Vec<PathBuf>,
    /// Whether ignore files were honored, which is what the walk reports.
    pub respects_ignores: bool,
    /// The folders `project.depth` kept the walk out of: what they hold is unknown.
    pub not_searched: Vec<PathBuf>,
}

/// Build configurations beside those whose settings are read ([`crate::project::build_files::BUILD_FILES`]):
/// they only hint at the root.
const HINT_FILES: [&str; 3] = ["justfile", "arara.yaml", super::l3build::FILE];

static WORKSPACE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// The folders an editor opened: its workspace, searched for roots as `satex lint` searches the current directory.
pub fn set_workspace(folders: Vec<PathBuf>) {
    *crate::util::lock(&WORKSPACE) = folders;
}

/// The folders whose documents are the workspace's roots: the editor's, else the current directory.
pub fn workspace() -> Vec<PathBuf> {
    let set = crate::util::lock(&WORKSPACE).clone();
    if set.is_empty() { std::env::current_dir().into_iter().collect() } else { set }
}

pub fn scan(root: &Path) -> Discovery {
    scan_in(root, &crate::project::config::Config::discover(root), false)
}

/// [`scan`] under the settings `cfg`. `top`: only the files in `root` itself, as a folder above a
/// chapter may hold any tree.
pub fn scan_in(root: &Path, cfg: &crate::project::config::Config, top: bool) -> Discovery {
    if !top {
        return walk(root, 1, cfg, cfg.project.depth);
    }
    // the folders beside are not asked for, so none counts as left out
    Discovery { not_searched: Vec::new(), ..walk(root, 1, cfg, 1) }
}

/// Bytes read to tell a document from an input: `\documentclass` and the
/// `% !TeX` lines stand at the top. Who names what is asked of whole texts.
const HEAD: usize = 64 * 1024;

/// What one file of a project is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Document,
    Input,
    Class,
    Package,
    Build,
    Bibliography,
    Literate,
}

/// One file the walk classified, with the root its `% !TeX root` line names.
struct Found {
    kind: Kind,
    path: PathBuf,
    declares_root: Option<PathBuf>,
}

fn head_of(path: &Path) -> String {
    String::from_utf8_lossy(&crate::util::head(path, HEAD as u64).unwrap_or_default()).into_owned()
}

fn text_of(path: &Path) -> String {
    crate::util::read_to_string(path).unwrap_or_default()
}

/// Whether `text` is a document's own: it names its class or opens it,
/// names the program that runs it (`% !TeX program = tex`), is plain TeX
/// ([`crate::plugins::Kernel::detect`]), or is a ConTeXt text or product.
pub fn is_document(text: &str) -> bool {
    opens_document(text) || crate::plugins::magic::scan(text).iter().any(|m| m.key.eq_ignore_ascii_case("TeX program"))
}

/// Whether `text` is a document's own by its code: a line that only names a program may stand in a part of one.
pub fn opens_document(text: &str) -> bool {
    crate::plugins::code_words(text).iter().any(|(name, after)| match *name {
        "documentclass" | "document" => true,
        "begin" => after.trim_start().starts_with("{document}"),
        _ => false,
    }) || crate::plugins::Kernel::detect(text).is_some_and(crate::plugins::Kernel::is_plain_family)
        || crate::plugins::Kernel::is_context_document(text)
}

/// The root that a `% !TeX root` line in `text` names, relative to `path`.
pub fn declared_root(path: &Path, text: &str) -> Option<PathBuf> {
    super::magic::scan(text)
        .into_iter()
        .find(|magic| magic.key.eq_ignore_ascii_case("TeX root"))
        .map(|magic| path.with_file_name(magic.value.trim()))
        .filter(|root| root.is_file())
}

/// The documents and inputs of a [`Discovery`], each read whole and resolved once, for questions about many files
/// ([`Discovery::read_by_other`]).
pub struct Texts(Vec<(PathBuf, String, PathBuf)>);

impl Texts {
    pub fn of(found: &Discovery) -> Texts {
        let read = |p: &PathBuf| (p.clone(), text_of(p), canonical(p));
        Texts(found.documents.iter().chain(&found.inputs).map(read).collect())
    }
}

/// The path two names of one file share.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Whether `text` names the file `stem` the way a load does: as a path
/// argument, `{stem}`, `{dir/stem.tex}` or `\input stem`, which TeX ends at
/// a blank, a comment or the next command.
fn names(text: &str, file: &Path) -> bool {
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let name = file.file_name().and_then(|s| s.to_str()).unwrap_or_default();
    !stem.is_empty()
        && (text.match_indices(stem).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            let after = text[at + stem.len()..].chars().next();
            let head = text[..at].trim_end();
            (matches!(before, Some('{' | '/' | ',')) || (head.len() < at && head.ends_with("\\input")))
                && after.is_none_or(|c| c.is_whitespace() || matches!(c, '}' | '.' | ',' | '%' | '\\'))
        }) || names_by_pattern(text, stem, name))
}

/// Whether a name with a parameter in braces (`{fancyqr-style-#1.code}`,
/// as a package inputs its parts) spells `stem` or `name`.
fn names_by_pattern(text: &str, stem: &str, name: &str) -> bool {
    static ARG: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let arg = ARG.get_or_init(|| regex::Regex::new(r"\{([^{}\s]*#[1-9][^{}\s]*)\}").expect("valid regex"));
    arg.captures_iter(text).any(|c| {
        // A bare `{#1}` is a macro's argument and would name every file.
        if !c[1].chars().any(|ch| ch.is_alphanumeric() && !c[1].contains(&format!("#{ch}"))) {
            return false;
        }
        let pattern = regex::escape(&c[1]).replace(r"\#", "#");
        let pattern = regex::Regex::new(r"#[1-9]").expect("valid regex").replace_all(&pattern, "[^/{}]+");
        regex::Regex::new(&format!("^{pattern}$")).is_ok_and(|re| re.is_match(name) || re.is_match(stem))
    })
}

fn classify(path: &Path) -> Option<Found> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let found = |kind| Some(Found { kind, path: path.to_path_buf(), declares_root: None });
    if HINT_FILES.contains(&name) || crate::project::build_files::BUILD_FILES.iter().any(|(file, _)| *file == name) {
        return found(Kind::Build);
    }
    match path.extension().and_then(|e| e.to_str()) {
        // A `.dtx` holds its docs and code, and the `.ins` beside it says which
        // files docstrip makes. The `\documentclass` in a `.dtx` belongs to the
        // driver typesetting the docs, so neither file is a document.
        Some("dtx" | "fdd" | "ins") => found(Kind::Literate),
        Some("tex" | "ltx" | "Rnw") => {
            let head = head_of(path);
            let kind = if is_document(&head) { Kind::Document } else { Kind::Input };
            Some(Found { kind, path: path.to_path_buf(), declares_root: declared_root(path, &head) })
        }
        Some("cls") => found(Kind::Class),
        Some("sty") => found(Kind::Package),
        Some("bib") => found(Kind::Bibliography),
        _ => None,
    }
}

/// The same walk on `threads` threads: more than one runs the parallel walker,
/// which makes a large tree cheap to look at. Under the run's settings `cfg`,
/// `project.root` names the root over every guess.
pub fn scan_with(root: &Path, threads: usize, cfg: &crate::project::config::Config) -> Discovery {
    walk(root, threads, cfg, cfg.project.depth)
}

/// The empty path (`Path::parent` of a bare file name) walks nothing; it means the current directory.
fn here(root: &Path) -> &Path {
    if root.as_os_str().is_empty() { Path::new(".") } else { root }
}

/// satex's own cache folder under `cfg`: what lies in it is no part of a project around it.
fn own_cache(cfg: &crate::project::config::Config) -> Option<PathBuf> {
    crate::caches::format::enabled_cache_dir(cfg).and_then(|d| std::path::absolute(d).ok())
}

/// A walk of `root` down to `depth`, past [`own_cache`]. A project outside a repository (a playground) keeps
/// its `.gitignore`.
fn walker(root: &Path, depth: usize, cfg: &crate::project::config::Config) -> ignore::WalkBuilder {
    let mut builder = ignore::WalkBuilder::new(root);
    builder.max_depth(Some(depth)).require_git(false);
    if let Some(cache) = own_cache(cfg) {
        builder.filter_entry(move |entry| {
            let folder = entry.depth() > 0 && entry.file_type().is_some_and(|kind| kind.is_dir());
            !folder || std::path::absolute(entry.path()).ok().as_ref() != Some(&cache)
        });
    }
    builder
}

fn walk(root: &Path, threads: usize, cfg: &crate::project::config::Config, depth: usize) -> Discovery {
    let root = here(root);
    let mut builder = walker(root, depth, cfg);
    builder.threads(threads.max(1));
    // A folder at the last level is listed but not entered. A `top` walk asks for no folder.
    let cut = std::sync::Mutex::new(Vec::new());
    let visit = |entry: ignore::DirEntry| {
        let kind = entry.file_type()?;
        if kind.is_dir() && entry.depth() == depth {
            crate::util::lock(&cut).push(entry.path().to_path_buf());
        }
        kind.is_file().then(|| classify(entry.path())).flatten()
    };
    let mut files: Vec<Found> = match threads > 1 {
        true => {
            let collected = std::sync::Mutex::new(Vec::new());
            builder.build_parallel().run(|| {
                Box::new(|entry| {
                    if let Some(found) = entry.ok().and_then(&visit) {
                        crate::util::lock(&collected).push(found);
                    }
                    ignore::WalkState::Continue
                })
            });
            std::mem::take(&mut *crate::util::lock(&collected))
        }
        false => builder.build().flatten().filter_map(&visit).collect(),
    };
    let mut not_searched = std::mem::take(&mut *crate::util::lock(&cut));
    not_searched.sort();

    // The parallel walker returns files in thread finish order, and `read_dir`
    // is unsorted. `declared_root` takes the first `% !TeX root` it meets, so
    // the walk order would pick the root of a project with several.
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let mut found =
        Discovery { root: root.to_path_buf(), respects_ignores: true, not_searched, ..Discovery::default() };
    for file in files {
        found.declared_root = found.declared_root.take().or(file.declares_root);
        let list = match file.kind {
            Kind::Document => &mut found.documents,
            Kind::Input => &mut found.inputs,
            Kind::Class => &mut found.classes,
            Kind::Package => &mut found.packages,
            Kind::Build => &mut found.build,
            Kind::Bibliography => &mut found.bibliographies,
            Kind::Literate => &mut found.literate,
        };
        list.push(file.path);
    }
    if let Some(named) = &cfg.project.root {
        found.declared_root = Some(root.join(named));
    }
    if found.build.iter().any(|path| path.ends_with(super::l3build::FILE))
        && let Some(config) = super::l3build::L3build::read(root, &cfg.l3build)
    {
        let base = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let tests = if config.checks { config.tests() } else { Vec::new() };
        found.typeset = (config.documents().into_iter().chain(tests))
            .map(|path| path.strip_prefix(&base).map(|p| root.join(p)).unwrap_or(path))
            .collect();
    }
    found
}

/// What [`scan_with`] and the folder-listing rules depend on under `root`: the
/// folders and files that may change it, there or not, and the project's file
/// names, minus those a build or SaTeX writes (its cache may lie in the project).
pub fn surroundings(root: &Path, cfg: &crate::project::config::Config) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let root = here(root);
    let mut watched = crate::project::build_files::Project::places(root, &cfg.l3build);
    watched.extend(crate::project::config::Config::places(root));
    let mut names = Vec::new();
    // The folder itself may be the cache.
    let cache = own_cache(cfg);
    let cached = |path: &Path| {
        cache.is_some() && std::path::absolute(path).ok().as_deref().and_then(Path::parent) == cache.as_deref()
    };
    for entry in walker(root, cfg.project.depth, cfg).build().flatten() {
        let path = entry.path();
        if entry.file_type().is_some_and(|kind| kind.is_dir()) {
            watched.extend([path.to_path_buf(), path.join(".gitignore"), path.join(".ignore")]);
            continue;
        }
        let source = path.extension().is_some_and(|e| e == "tex" || e == "ltx" || e == "Rnw");
        if source {
            watched.push(path.to_path_buf());
        }
        if !cfg.load.is_build_file(path) && (source || !cached(path)) {
            names.push(path.to_path_buf());
        }
    }
    names.sort();
    (watched, names)
}

/// The project files under `root` (the walk's depth and ignores) that `hit`
/// accepts. Read only when asked, so files a build writes never change what discovery found. The folders
/// walked are noted as listed.
pub fn files_where(root: &Path, cfg: &crate::project::config::Config, hit: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    walker(here(root), cfg.project.depth, cfg)
        .build()
        .flatten()
        .inspect(|e| {
            if e.file_type().is_some_and(|k| k.is_dir()) {
                crate::project::overlay::walked(e.path());
            }
        })
        .filter(|e| e.file_type().is_some_and(|k| k.is_file()) && hit(e.path()))
        .map(|e| e.into_path())
        .collect()
}

impl Discovery {
    /// The document a run starts from when the command line names none: the
    /// file a `% !TeX root` line points at, else the document closest to the
    /// directory, preferring `main.tex` and the directory's own name.
    pub fn root_document(&self) -> Option<PathBuf> {
        if let Some(root) = &self.declared_root {
            return Some(root.clone());
        }
        if let Some(first) = self.typeset.first() {
            return Some(first.clone());
        }
        let rank = |path: &&PathBuf| self.rank(path);
        self.documents
            .iter()
            .min_by_key(|path| rank(path))
            .or_else(|| self.inputs.iter().min_by_key(|path| rank(path)))
            // A `.dtx` bundle has no document. Its code is what the `.ins` beside it extracts.
            .or_else(|| {
                self.literate
                    .iter()
                    .filter(|path| path.extension().is_some_and(|e| e != "ins"))
                    .min_by_key(|path| rank(path))
            })
            .or_else(|| self.literate.iter().min_by_key(|path| rank(path)))
            .cloned()
    }

    /// How likely `path` is the root, least first: a build file or `% arara:`
    /// line naming it, then the document closest to the directory, then the
    /// one naming most other project files (a thesis over the standalone
    /// figure beside it), preferring `main.tex` and the directory's own name.
    fn rank(&self, path: &Path) -> (bool, usize, std::cmp::Reverse<usize>, bool, bool, PathBuf) {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or_default();
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let folder = self.root.file_name().and_then(|s| s.to_str()).unwrap_or_default();
        // Only the project's own build files name its root: a vendored
        // bundle's `build.lua` names that bundle's examples.
        let top = |b: &&PathBuf| b.parent().is_some_and(|d| d == self.root || d.as_os_str().is_empty());
        let text = text_of(path);
        let hinted = self.build.iter().filter(top).any(|b| text_of(b).contains(name)) || text.contains("% arara:");
        let reads = self.inputs.iter().filter(|input| names(&text, input)).count();
        (
            !hinted,
            path.components().count(),
            std::cmp::Reverse(reads),
            stem != "main",
            stem != folder,
            path.to_path_buf(),
        )
    }

    /// The documents that may read `file`, likeliest first: those naming
    /// it, directly or through inputs that do, then the one a run starts
    /// from. Only a run tells which one reads it.
    pub fn candidate_roots(&self, file: &Path) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> =
            self.reach(vec![file.to_path_buf()], false).into_iter().filter(|p| self.documents.contains(p)).collect();
        roots.sort_by_cached_key(|p| self.rank(p));
        roots.extend(self.root_document().filter(|r| !roots.contains(r) && !crate::project::paths::same_file(r, file)));
        roots
    }

    /// The documents that name `file` in their text, directly or through
    /// inputs, nearest first. For one question about one file (the CLI given
    /// an input).
    pub fn naming_roots(&self, file: &Path) -> Vec<PathBuf> {
        self.named_by(file, &Texts::of(self))
    }

    fn named_by(&self, file: &Path, texts: &Texts) -> Vec<PathBuf> {
        let mut set = vec![file.to_path_buf()];
        let mut seen = crate::fixed::HashSet::from_iter([canonical(file)]);
        let mut next = 0;
        while next < set.len() {
            let named = set[next].clone();
            next += 1;
            for (path, text, real) in &texts.0 {
                if !seen.contains(real) && names(text, &named) {
                    seen.insert(real.clone());
                    set.push(path.clone());
                }
            }
        }
        // nearest first: the document that names the file itself before one naming that document
        set.into_iter().filter(|p| self.documents.contains(p)).collect()
    }

    /// Whether a root of the workspace other than `own` reads `file`, directly or through inputs: a fix that
    /// deletes or rewrites its content changes what that root reads too.
    pub fn read_by_other(&self, file: &Path, own: &Path, texts: &Texts) -> bool {
        let (own, readers) = (canonical(own), self.named_by(file, texts));
        let mut readers = readers.iter().map(|p| canonical(p)).filter(|p| *p != own).peekable();
        if readers.peek().is_none() {
            return false;
        }
        let roots: crate::fixed::HashSet<PathBuf> = self.roots().iter().map(|p| canonical(p)).collect();
        readers.any(|p| roots.contains(&p))
    }

    /// `seeds` and the project files they name, transitively (`forward`),
    /// or those naming them.
    fn reach(&self, mut set: Vec<PathBuf>, forward: bool) -> Vec<PathBuf> {
        let seeds = set.clone();
        let files = [&self.documents, &self.inputs, &self.packages, &self.classes, &self.bibliographies];
        let texts: Vec<(&PathBuf, String)> = files
            .into_iter()
            .flatten()
            .filter(|p| !seeds.iter().any(|s| crate::project::paths::same_file(p, s)))
            .map(|p| (p, if forward { String::new() } else { text_of(p) }))
            .collect();
        let mut next = 0;
        while next < set.len() {
            let file = set[next].clone();
            let own = if forward { text_of(&file) } else { String::new() };
            next += 1;
            for (path, text) in &texts {
                if !set.contains(path) && if forward { names(&own, path) } else { names(text, &file) } {
                    set.push(path.to_path_buf());
                }
            }
        }
        set
    }

    /// The documents each analyzed on its own: the one a run starts from,
    /// or every rival when nothing says which.
    pub fn roots(&self) -> Vec<PathBuf> {
        match self.rival_roots() {
            [] => self.root_document().into_iter().collect(),
            rivals => rivals.to_vec(),
        }
    }

    /// The inputs, packages, classes and bibliographies no document names,
    /// directly or through others: no root reads them. A bundle with no
    /// document claims none.
    pub fn unreachable(&self) -> Vec<PathBuf> {
        if self.documents.is_empty() {
            return Vec::new();
        }
        let reached = self.reach(self.documents.iter().cloned().chain(self.root_document()).collect(), true);
        let files = [&self.inputs, &self.packages, &self.classes, &self.bibliographies];
        files.into_iter().flatten().filter(|p| !reached.contains(p)).cloned().collect()
    }

    /// The project's packages and classes that read `file` as a part of
    /// their own (`\input{name-#1.code}`), nearest first.
    pub fn package_owners(&self, file: &Path) -> Vec<PathBuf> {
        self.packages
            .iter()
            .chain(&self.classes)
            .filter(|p| !crate::project::paths::same_file(p, file) && names(&text_of(p), file))
            .cloned()
            .collect()
    }

    /// The documents that could be the root, when more than one could and
    /// nothing in the project says which: each is analyzed on its own.
    pub fn rival_roots(&self) -> &[PathBuf] {
        match self.declared_root.is_none() && self.documents.len() > 1 {
            true => &self.documents,
            false => &[],
        }
    }

    /// The ignore files the walk honors, in the order the `ignore` crate
    /// applies them: what git itself would skip.
    pub fn honors() -> &'static [&'static str] {
        &[".gitignore", ".ignore", ".git/info/exclude", "core.excludesFile", "hidden files"]
    }

    /// One row per kind of file found, for `summary` and `query project`.
    pub fn rows(&self) -> Vec<(&'static str, Vec<PathBuf>)> {
        vec![
            ("documents", self.documents.clone()),
            ("inputs", self.inputs.clone()),
            ("classes", self.classes.clone()),
            ("packages", self.packages.clone()),
            ("build", self.build.clone()),
            ("bibliographies", self.bibliographies.clone()),
            ("literate", self.literate.clone()),
            ("typeset", self.typeset.clone()),
            ("not searched (project.depth)", self.not_searched.clone()),
            ("unreachable", self.unreachable()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document is one by the commands it runs, not by text it shows: a chapter that writes
    /// `\verb|\documentclass{article}|` or comments one out was linted alone with three false
    /// errors, and `\byenote` ended a file as `\bye`.
    #[test]
    fn a_document_is_known_by_its_commands_only() {
        for document in
            ["\\documentclass{article}", "x\n  \\begin {document}", "\\document", "\\bye", "Ü \\documentclass[a]{b}"]
        {
            assert!(is_document(document), "{document}");
        }
        for chapter in [
            "Use \\verb|\\documentclass{article}| first. \\foo",
            "\\verb*+\\begin{document}+ then \\verb!\\bye!",
            "% \\documentclass{article}\n\\section{A}",
            "\\byenote{x} \\begin{itemize}",
            "100\\% \\% \\documentclass",
        ] {
            assert_eq!(is_document(chapter), chapter.ends_with("\\documentclass"), "{chapter}");
        }
    }

    /// A macro's bare `{#1}` names no file; a part pattern around it (`{fancyqr-style-#1.code}`) does.
    /// Pins expand.tex's `\\def\\x#1{#1}` counted as reading `chapter.tex`.
    #[test]
    fn a_bare_parameter_names_no_file() {
        assert!(!names_by_pattern("\\def\\twice#1{#1#1}", "chapter", "chapter.tex"));
        assert!(names_by_pattern("\\input{fancyqr-style-#1.code}", "fancyqr-style-x", "fancyqr-style-x.code"));
    }

    /// A vendored bundle's `build.lua` names its own examples, so only the
    /// project's top-level build files hint at the root: the thesis at the top
    /// wins. `project.root` in `satex.yaml` overrides every guess.
    #[test]
    fn a_vendored_build_file_names_no_root() {
        let dir = std::env::temp_dir().join(format!("satex-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bundle = dir.join("vendor/bundle");
        std::fs::create_dir_all(&bundle).unwrap();
        let doc = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
        std::fs::write(dir.join("thesis.tex"), doc).unwrap();
        std::fs::write(dir.join("other.tex"), doc).unwrap();
        std::fs::write(bundle.join("example.tex"), doc).unwrap();
        std::fs::write(bundle.join("build.lua"), "typesetfiles = {\"example.tex\"}\n").unwrap();
        assert_eq!(scan(&dir).root_document(), Some(dir.join("other.tex")));
        std::fs::write(dir.join("satex.yaml"), "project:\n  root: thesis.tex\n").unwrap();
        assert_eq!(scan(&dir).root_document(), Some(dir.join("thesis.tex")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A thesis and a standalone figure beside it (`pipeline.tex`, which sorts
    /// first): the document that inputs the project's chapters is the root.
    /// Before, the two tied and the name decided, so `satex gui` opened the figure.
    #[test]
    fn the_document_reading_the_chapters_is_the_root() {
        let dir = repository().join(format!("target/scratch/satex-root-reads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("segments")).unwrap();
        std::fs::write(
            dir.join("pipeline.tex"),
            "\\documentclass{standalone}\n\\begin{document}\nx\n\\end{document}\n",
        )
        .unwrap();
        let thesis = "\\documentclass{report}\n\\begin{document}\n\\input{segments/intro}\n\\input{segments/end}\n\\end{document}\n";
        std::fs::write(dir.join("thesis.tex"), thesis).unwrap();
        std::fs::write(dir.join("segments/intro.tex"), "Intro.\n").unwrap();
        std::fs::write(dir.join("segments/end.tex"), "End.\n").unwrap();
        assert_eq!(scan(&dir).root_document(), Some(dir.join("thesis.tex")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TeX ends `\input name` at a comment, a command or any blank.
    #[test]
    fn a_name_ends_where_tex_ends_it() {
        let file = Path::new("chap1.tex");
        for load in
            ["\\input chap1%", "\\input chap1\\relax", "\\input  chap1\r\n", "\\input\nchap1\t", "\\include {chap1}"]
        {
            assert!(names(load, file), "{load:?}");
        }
        for other in ["\\input chap10", "see chap1 below", "\\inputchap1"] {
            assert!(!names(other, file), "{other:?}");
        }
    }

    /// A load past the bytes that classify a file still reaches it, the build table's `makefile` hints at
    /// the root, and a folder past `project.depth` is told, not dropped.
    #[test]
    fn whole_texts_one_build_table_and_a_told_cut() {
        let dir = std::env::temp_dir().join(format!("satex-discover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        let long = "% x\n".repeat(HEAD / 4 + 1);
        let doc = format!("\\documentclass{{article}}\n{long}\\input{{appendix}}\n");
        std::fs::write(dir.join("main.tex"), doc).unwrap();
        std::fs::write(dir.join("other.tex"), "\\documentclass{article}\n").unwrap();
        std::fs::write(dir.join("appendix.tex"), "x\n").unwrap();
        std::fs::write(dir.join("makefile"), "all:\n\tpdflatex other.tex\n").unwrap();
        let found = scan(&dir);
        assert_eq!(found.unreachable(), Vec::<PathBuf>::new());
        assert_eq!(found.root_document(), Some(dir.join("other.tex")));
        assert_eq!(found.not_searched, Vec::<PathBuf>::new());
        std::fs::write(dir.join("satex.yaml"), "project:\n  depth: 2\n").unwrap();
        assert_eq!(scan(&dir).not_searched, [dir.join("a/b")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Cargo runs a crate's tests in its folder.
    fn repository() -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).canonicalize().unwrap()
    }

    #[test]
    fn finds_the_documents_of_a_project() {
        let project = repository().join("tests/fixtures/project");
        let found = scan(&project);
        assert!(found.documents.iter().any(|p| p.ends_with("paper.tex")));
        assert!(found.packages.iter().any(|p| p.ends_with("mypackage.sty")));
        assert!(found.build.iter().any(|p| p.ends_with("latexmkrc")));
        // Two documents, neither named after the directory nor pointing at the
        // other: the choice is the first by name, and the caller is told so.
        assert_eq!(found.root_document(), Some(project.join("options.tex")));
        assert_eq!(found.rival_roots().len(), 2);
    }

    #[test]
    fn an_empty_root_is_the_current_directory() {
        assert_eq!(scan(Path::new("")).documents, scan(Path::new(".")).documents);
    }

    #[test]
    fn skips_what_git_ignores() {
        let root = repository();
        let found = scan(&root);
        assert!(
            !found.inputs.iter().any(|p| p.starts_with(root.join("target"))),
            "target/ is ignored in git, so it is ignored here"
        );
    }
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
            names(&text, Path::new("a.tex"));
            opens_document(&text);
        }
    }
}
