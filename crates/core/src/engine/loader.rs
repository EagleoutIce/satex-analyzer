use crate::fixed::HashMap;
use crate::util::ends::{CLS, LOADED, TEX};
use std::cell::OnceCell;
use std::path::{Path, PathBuf};

use crate::caches::distribution::{self, Distribution, Request, Trees};
use crate::engine::builtins::LoadKind;
pub use satex_tex::engine::loader::*;

fn extensions(kind: LoadKind) -> &'static [&'static str] {
    match kind {
        LoadKind::Class => &[CLS],
        LoadKind::Package | LoadKind::Inherited => &LOADED,
        LoadKind::Lua => &["lua"],
        _ => &[TEX],
    }
}

pub fn other_program(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()? {
        "mp" => Some("MetaPost"),
        "mf" => Some("Metafont"),
        "bst" => Some("BibTeX"),
        _ => None,
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Resolver {
    local: Vec<PathBuf>,
    output: Option<PathBuf>,
    request: Request,
    pub(crate) cut: bool,
    #[serde(skip)]
    trees: OnceCell<Trees>,
    cache: HashMap<(String, LoadKind), Option<PathBuf>>,
    #[serde(skip)]
    asked: Vec<(String, LoadKind)>,
    #[serde(skip)]
    unpacked: std::collections::BTreeMap<String, (PathBuf, std::sync::Arc<crate::project::literate::Product>)>,
    hidden: Option<crate::project::config::Load>,
    dev: bool,
}

impl Resolver {
    pub fn new(local: Vec<PathBuf>, request: Request) -> Self {
        Self {
            local,
            output: None,
            request,
            cut: false,
            trees: OnceCell::new(),
            cache: HashMap::default(),
            asked: Vec::new(),
            unpacked: Default::default(),
            hidden: None,
            dev: false,
        }
    }

    pub fn for_project(cfg: &crate::project::config::Config, project: &crate::project::build_files::Project) -> Self {
        let kpse = crate::project::paths::effective_all(project, &cfg.paths, &project.root);
        let texinputs = kpse.iter().find(|e| e.variable == "TEXINPUTS").map(|e| e.dirs.clone()).unwrap_or_default();
        let search = cfg.search_paths.iter().cloned().chain(project.search_paths()).chain(texinputs).collect();
        let mut request = cfg.distribution_request();
        request.kpse_env = crate::project::paths::env_vars(&kpse);
        let output =
            crate::project::paths::output_dir(project, &cfg.paths.output_directory, &project.root).map(|o| o.dir);
        let hidden = (!cfg.load.build_files).then(|| cfg.load.clone());
        let mut resolver = Self::new(search, request).with_output(output).with_hidden(hidden);
        resolver.cut = kpse.iter().any(|e| e.cut);
        for (name, made) in
            crate::project::literate::unpacked(&crate::project::literate::project_batches(project, cfg), cfg)
        {
            resolver.unpack(&name, made.stands(None), made, false);
        }
        resolver
    }

    pub(crate) fn output(&self) -> Option<&std::path::Path> {
        self.output.as_deref()
    }

    pub fn with_output(mut self, dir: Option<PathBuf>) -> Self {
        self.output = dir;
        self
    }

    pub fn with_hidden(mut self, load: Option<crate::project::config::Load>) -> Self {
        self.hidden = load;
        self
    }

    fn hidden(&self, file: &Path) -> bool {
        self.hidden.as_ref().is_some_and(|load| load.is_build_file(file))
    }

    fn left(&self, directory: &Path, file: &str, base: &Path) -> bool {
        let at = directory.join(file);
        let beside = self.output.as_deref() == Some(directory) && self.hidden(&base.join(file));
        (self.hidden(&at) || beside) && !crate::project::overlay::holds(&at)
    }

    pub fn unpack(
        &mut self,
        file: &str,
        source: PathBuf,
        product: std::sync::Arc<crate::project::literate::Product>,
        replace: bool,
    ) {
        if replace || !self.unpacked.contains_key(file) {
            self.unpacked.insert(file.to_string(), (source, product));
            self.cache.clear();
        }
    }

    pub fn product(
        &self,
        name: &str,
        kind: LoadKind,
        path: &Path,
    ) -> Option<&std::sync::Arc<crate::project::literate::Product>> {
        let found = candidates(name, kind).iter().find_map(|file| self.unpacked.get(file))?;
        (found.0 == path).then_some(&found.1)
    }

    pub(crate) fn develops(&mut self, dev: bool) {
        if std::mem::replace(&mut self.dev, dev) != dev {
            self.cache.clear();
        }
    }

    pub(crate) fn dev_file(&self, name: &str) -> Option<PathBuf> {
        self.dev.then(|| self.distribution().find(crate::util::kpathsea::Format::DevTex, name)).flatten()
    }

    fn trees(&self) -> &Trees {
        self.trees.get_or_init(|| distribution::discover(&self.request))
    }

    pub fn distribution(&self) -> &Distribution {
        &self.trees().distribution
    }

    pub(crate) fn within(&mut self, run: &Distribution) {
        if !run.roots.is_empty() {
            (self.request.roots, self.trees) = (run.roots.clone(), OnceCell::new());
        }
    }

    pub(crate) fn fresh(&self) -> Self {
        Self { trees: OnceCell::new(), cache: HashMap::default(), asked: Vec::new(), ..self.clone() }
    }

    pub(crate) fn renew(&mut self, now: &mut Resolver, base: &Path) -> bool {
        let same = self.cache.iter().all(|((name, kind), hit)| now.resolve(name, *kind, base) == *hit);
        if same {
            self.trees = now.trees.clone();
        }
        same
    }

    pub(crate) fn unpacked_since(&self, met: &Self) -> bool {
        let same = |(a, b): (&(PathBuf, _), &(PathBuf, _))| a.0 == b.0 && std::sync::Arc::ptr_eq(&a.1, &b.1);
        !self.unpacked.keys().eq(met.unpacked.keys()) || !self.unpacked.values().zip(met.unpacked.values()).all(same)
    }

    pub fn resolve(&mut self, name: &str, kind: LoadKind, base: &Path) -> Option<PathBuf> {
        self.asked.push((name.to_string(), kind));
        if let Some(hit) = self.cache.get(&(name.to_string(), kind)) {
            self.probe_again(name, kind, base, hit.as_deref());
            return hit.clone();
        }
        let found = self.search_uncached(name, kind, base);
        self.cache.insert((name.to_string(), kind), found.clone());
        found
    }

    pub fn font(&mut self, name: &str, ext: &str, base: &Path) -> Option<PathBuf> {
        self.resolve(&crate::engine::tfm::with_extension(name, ext), LoadKind::Font, base)
    }

    pub fn lookups(&self) -> impl Iterator<Item = (&(String, LoadKind), &Option<PathBuf>)> {
        self.cache.iter()
    }

    pub fn asked(&self) -> usize {
        self.asked.len()
    }

    pub fn asked_since(&self, from: usize) -> impl Iterator<Item = (&(String, LoadKind), &Option<PathBuf>)> {
        let mut seen = std::collections::HashSet::new();
        let asked = self.asked.get(from..).unwrap_or(&self.asked);
        asked.iter().filter(move |key| seen.insert(*key)).filter_map(|key| Some((key, self.cache.get(key)?)))
    }

    /// Takes over the lookups of a stretch this run does not run again. False where one found another file here.
    pub(crate) fn ask_too<'k>(
        &mut self,
        lookups: impl Iterator<Item = (&'k (String, LoadKind), &'k Option<PathBuf>)>,
    ) -> bool {
        lookups.into_iter().all(|(key, found)| {
            self.asked.push(key.clone());
            self.cache.entry(key.clone()).or_insert_with(|| found.clone()) == found
        })
    }

    pub fn case_mismatch(&self, name: &str, kind: LoadKind, base: &Path) -> Option<String> {
        let candidates = candidates(name, kind);
        let searched =
            self.places(&candidates, kind, base).filter(|(directory, file)| !self.left(directory, file, base));
        searched.filter_map(|(directory, file)| crate::project::overlay::other_case(&directory.join(file))).last()
    }

    fn places<'p>(
        &'p self,
        candidates: &'p [String],
        kind: LoadKind,
        base: &'p Path,
    ) -> impl Iterator<Item = (&'p Path, &'p str)> + 'p {
        candidates.iter().flat_map(move |file| {
            let font = kind == LoadKind::Font;
            let output = self.output.as_deref().filter(|_| !font && !Path::new(file).is_absolute());
            let local = self.local.iter().filter(move |_| !font).map(PathBuf::as_path);
            let dirs = output.into_iter().chain(std::iter::once(base)).chain(local);
            dirs.map(move |directory| (directory, file.as_str()))
        })
    }

    fn probe_again(&self, name: &str, kind: LoadKind, base: &Path, hit: Option<&Path>) {
        let candidates = candidates(name, kind);
        for (directory, file) in self.places(&candidates, kind, base) {
            let at = directory.join(file);
            match self.left(directory, file, base) {
                true => crate::project::overlay::probed_own(&at),
                false => crate::project::overlay::probed(&at),
            }
            if hit == Some(at.as_path()) {
                return;
            }
        }
    }

    pub(crate) fn search_uncached(&self, name: &str, kind: LoadKind, base: &Path) -> Option<PathBuf> {
        let candidates = candidates(name, kind);
        for (directory, file) in self.places(&candidates, kind, base) {
            let at = directory.join(file);
            if self.left(directory, file, base) {
                crate::project::overlay::probed_own(&at);
                continue;
            }
            if let Some(path) = exact_file(directory, file, HOST) {
                return Some(path);
            }
        }
        if let Some((dtx, _)) = candidates.iter().find_map(|file| self.unpacked.get(file)) {
            return Some(dtx.clone());
        }
        candidates.iter().find_map(|file| match spells_a_path(file) {
            _ if kind == LoadKind::Font => self.trees().font(file),
            false if let Some(found) = self.dev_file(file) => Some(found),
            true => self.trees().get_under(file),
            false if kind == LoadKind::Lua => self.trees().get_lua(file),
            false => self.trees().get(file),
        })
    }
}

fn spells_a_path(name: &str) -> bool {
    Path::new(name).parent().is_some_and(|parent| !parent.as_os_str().is_empty())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Fs {
    folding: bool,
}

pub(crate) const HOST: Fs = Fs { folding: false };
#[cfg(test)]
pub(crate) const FOLDING: Fs = Fs { folding: true };

impl Fs {
    fn is_file(self, path: &Path) -> bool {
        crate::project::overlay::probed(path);
        crate::project::overlay::holds(path) || path.is_file() || (self.folding && folded_file(path))
    }

    fn case_counts(self, dir: &Path, name: &std::ffi::OsStr) -> bool {
        let turn = |c: char| if c.is_ascii_lowercase() { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() };
        let turned = name.to_str().filter(|n| n.is_ascii()).map(|n| n.chars().map(turn).collect::<String>());
        !self.folding && turned.is_some_and(|t| *name != *t && dir.join(t).symlink_metadata().is_err())
    }
}

fn folded_file(path: &Path) -> bool {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return false };
    let Some(name) = name.to_str() else { return false };
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    entries
        .flatten()
        .any(|e| e.file_name().to_str().is_some_and(|f| f.eq_ignore_ascii_case(name)) && e.path().is_file())
}

enum Step {
    Name(std::ffi::OsString),
    Up,
    Root(std::ffi::OsString),
}

fn steps(rel: &Path) -> Vec<Step> {
    use std::path::Component;
    let mut steps = Vec::new();
    for component in rel.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(steps.last(), Some(Step::Name(_))) {
                    steps.pop();
                } else {
                    steps.push(Step::Up);
                }
            }
            Component::Normal(name) => steps.push(Step::Name(name.to_os_string())),
            root => steps.push(Step::Root(root.as_os_str().to_os_string())),
        }
    }
    steps
}

/// kpathsea matches `ls-R` case-sensitively, so a name must be spelled on disk as written, also where NTFS or APFS
/// would fold it.
fn exact_file(dir: &Path, rel: &str, fs: Fs) -> Option<PathBuf> {
    let path = dir.join(rel);
    if !fs.is_file(&path) {
        return None;
    }
    if crate::project::overlay::holds(&path) {
        return Some(path);
    }
    let mut at = dir.to_path_buf();
    let mut rooted = false;
    for step in steps(Path::new(rel)) {
        match step {
            Step::Up => at.push(".."),
            Step::Root(root) => {
                if !std::mem::replace(&mut rooted, true) {
                    at = PathBuf::new();
                }
                at.push(root);
            }
            Step::Name(name) => {
                let listed =
                    || std::fs::read_dir(&at).is_ok_and(|mut e| e.any(|e| e.is_ok_and(|e| e.file_name() == name)));
                if !fs.case_counts(&at, &name) && !listed() {
                    return None;
                }
                at.push(name);
            }
        }
    }
    Some(path)
}

fn from_home(name: &str, home: impl Fn() -> Option<PathBuf>) -> Option<String> {
    let rest = name.strip_prefix('~').filter(|r| r.is_empty() || r.starts_with('/'))?;
    Some(format!("{}{rest}", home()?.to_str()?.trim_end_matches('/')))
}

fn candidates(name: &str, kind: LoadKind) -> Vec<String> {
    if kind == LoadKind::Font {
        return vec![name.to_string()];
    }
    let expanded = from_home(name, crate::project::paths::home_dir);
    let name = expanded.as_deref().unwrap_or(name);
    let mut candidates: Vec<String> = Vec::with_capacity(4);
    let dotted = Path::new(name).file_name().is_some_and(|f| f.as_encoded_bytes().first() == Some(&b'.'));
    let whole = dotted || Path::new(name).extension().is_some();
    if whole {
        candidates.push(name.to_string());
    }
    for extension in extensions(kind) {
        candidates.push(format!("{name}.{extension}"));
    }
    if !whole && kind == LoadKind::Input && !name.is_empty() {
        candidates.insert(1, name.to_string());
    }
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_is_only_an_extension_is_itself_a_candidate() {
        assert_eq!(candidates(".tex", LoadKind::Input)[0], ".tex");
    }

    #[test]
    fn a_name_without_an_extension_is_read_after_its_tex_file() {
        assert_eq!(candidates("notes", LoadKind::Input), ["notes.tex", "notes"]);
        assert_eq!(candidates("notes.txt", LoadKind::Input)[0], "notes.txt");
        assert!(!candidates("notes", LoadKind::Package).contains(&"notes".to_string()));
    }

    fn scratch(name: &str) -> crate::util::TestDir {
        let dir = crate::util::TestDir::new(&format!("loader-{name}"));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("MyPkg.sty"), "").unwrap();
        std::fs::write(dir.join("sub").join("Deep.tex"), "").unwrap();
        dir
    }

    fn tree(name: &str) -> crate::util::TestDir {
        let dir = crate::util::TestDir::new(&format!("loader-{name}"));
        std::fs::create_dir_all(dir.join("doc").join("deeper")).unwrap();
        std::fs::create_dir_all(dir.join("template")).unwrap();
        std::fs::write(dir.join("template").join("MyCls.cls"), "").unwrap();
        std::fs::write(dir.join("doc").join("Local.sty"), "").unwrap();
        dir
    }

    #[test]
    fn a_name_resolves_only_when_it_is_spelled_the_way_the_disk_spells_it() {
        let dir = scratch("exact");
        for fs in [HOST, FOLDING] {
            assert_eq!(exact_file(&dir, "MyPkg.sty", fs), Some(dir.join("MyPkg.sty")), "{fs:?}");
            assert_eq!(exact_file(&dir, "sub/Deep.tex", fs), Some(dir.join("sub/Deep.tex")), "{fs:?}");
            assert_eq!(exact_file(&dir, "mypkg.sty", fs), None, "{fs:?}");
            assert_eq!(exact_file(&dir, "MYPKG.STY", fs), None, "{fs:?}");
            assert_eq!(exact_file(&dir, "sub/deep.tex", fs), None, "{fs:?}");
        }
    }

    #[test]
    fn the_folding_filesystem_this_is_tested_against_really_does_fold() {
        let dir = scratch("folding");
        assert!(FOLDING.is_file(&dir.join("mypkg.sty")));
        assert!(!HOST.is_file(&dir.join("mypkg.sty")) || cfg!(any(windows, target_os = "macos")));
        assert!(!FOLDING.is_file(&dir.join("other.sty")));
    }

    #[test]
    fn a_missing_file_resolves_on_no_filesystem() {
        let dir = scratch("missing");
        for fs in [HOST, FOLDING] {
            assert_eq!(exact_file(&dir, "nothing.sty", fs), None, "{fs:?}");
            assert_eq!(exact_file(&dir, "sub", fs), None, "{fs:?}");
        }
    }

    #[test]
    fn a_path_leading_out_of_the_document_directory_resolves() {
        let dir = tree("parent");
        let doc = dir.join("doc");
        let deeper = doc.join("deeper");
        for fs in [HOST, FOLDING] {
            assert_eq!(
                exact_file(&doc, "../template/MyCls.cls", fs),
                Some(doc.join("../template/MyCls.cls")),
                "{fs:?}"
            );
            assert_eq!(exact_file(&doc, "./Local.sty", fs), Some(doc.join("./Local.sty")), "{fs:?}");
            assert_eq!(exact_file(&doc, "deeper/../Local.sty", fs), Some(doc.join("deeper/../Local.sty")), "{fs:?}");
            assert_eq!(
                exact_file(&deeper, "../../template/MyCls.cls", fs),
                Some(deeper.join("../../template/MyCls.cls")),
                "{fs:?}"
            );
            assert_eq!(exact_file(&doc, "../template", fs), None, "{fs:?}");
        }
    }

    #[test]
    fn a_path_leading_out_of_the_document_directory_is_still_spelled_exactly() {
        let dir = tree("parent-case");
        let doc = dir.join("doc");
        assert!(FOLDING.is_file(&doc.join("../template/mycls.cls")));
        for fs in [HOST, FOLDING] {
            assert_eq!(exact_file(&doc, "../template/mycls.cls", fs), None, "{fs:?}");
            assert_eq!(exact_file(&doc, "../Template/MyCls.cls", fs), None, "{fs:?}");
            assert_eq!(exact_file(&doc, "./local.sty", fs), None, "{fs:?}");
            assert_eq!(exact_file(&doc, "deeper/../local.sty", fs), None, "{fs:?}");
        }
    }

    #[test]
    fn a_name_that_spells_a_path_is_not_a_distribution_file_name() {
        assert!(spells_a_path("../template/MyCls.cls"));
        assert!(spells_a_path("sub/deep.tex"));
        assert!(!spells_a_path("article.cls"));
        assert!(!spells_a_path("MyPkg.sty"));
    }

    #[test]
    fn a_case_mismatch_is_found_through_a_parent_directory_too() {
        if cfg!(any(target_os = "windows", target_os = "macos")) {
            return;
        }
        let dir = tree("parent-mismatch");
        let doc = dir.join("doc");
        assert_eq!(crate::project::overlay::other_case(&doc.join("../template/MyCls.cls")), None);
        assert_eq!(
            crate::project::overlay::other_case(&doc.join("../template/mycls.cls")),
            Some("MyCls.cls".to_string())
        );
    }

    #[test]
    fn the_other_case_of_a_missing_name_is_found_on_asking() {
        if cfg!(any(target_os = "windows", target_os = "macos")) {
            return;
        }
        let dir = scratch("asked-case");
        let late = dir.join("late");
        std::fs::create_dir_all(&late).unwrap();
        for at in [dir.join("MyPkg.sty"), late.join("MYPKG.sty"), dir.join("there.sty")] {
            std::fs::write(at, "").unwrap();
        }
        let mut resolver = Resolver::new(vec![late], Request::default());
        assert_eq!(resolver.resolve("mypkg", LoadKind::Package, &dir), None);
        assert_eq!(resolver.case_mismatch("mypkg", LoadKind::Package, &dir).as_deref(), Some("MYPKG.sty"));
        assert_eq!(resolver.case_mismatch("nowhere", LoadKind::Package, &dir), None);
        assert_eq!(resolver.resolve("there", LoadKind::Package, &dir), Some(dir.join("there.sty")));
        assert!(HOST.case_counts(&dir, "there.sty".as_ref()));
        assert!(!HOST.case_counts(&dir, "123".as_ref()), "a name without letters has no other case");
        std::fs::write(dir.join("THERE.STY"), "").unwrap();
        assert!(!HOST.case_counts(&dir, "there.sty".as_ref()), "both there: the listing tells");
    }

    #[test]
    fn case_mismatch_is_detected_when_file_exists_with_different_case() {
        let dir = crate::util::TestDir::new("loader-case-mismatch");
        std::fs::write(dir.join("MyPkg.sty"), "").unwrap();
        std::fs::write(dir.join("Deep.tex"), "").unwrap();

        assert_eq!(
            crate::project::overlay::other_case(&dir.join("MyPkg.sty")),
            None,
            "exact match should not be detected as mismatch"
        );
        assert_eq!(
            crate::project::overlay::other_case(&dir.join("Deep.tex")),
            None,
            "exact match should not be detected as mismatch"
        );

        let mypkg_lower = crate::project::overlay::other_case(&dir.join("mypkg.sty"));
        let deep_lower = crate::project::overlay::other_case(&dir.join("deep.tex"));

        if !cfg!(any(target_os = "windows", target_os = "macos")) {
            assert_eq!(mypkg_lower, Some("MyPkg.sty".to_string()), "case mismatch should be detected");
            assert_eq!(deep_lower, Some("Deep.tex".to_string()), "case mismatch should be detected");
        }
    }
}
