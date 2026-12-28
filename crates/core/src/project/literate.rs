//! Literate TeX (`.dtx` and docstrip's batch files). satex runs docstrip itself, so a finding in `my.sty` points at the
//! line of `my.dtx`.

use crate::project::paths::same_file;
use crate::util::ends::{BATCH, DOCSTRIP, class_file, package_file};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::analysis::machine::{Analysis, Machine};
use crate::project::config::Config;
use crate::project::overlay::Read;

named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
    pub enum Literate {
        Dtx => "documented source (.dtx): its documentation, and each file docstrip makes of it",
        Ins => "docstrip installation script (.ins)",
    }
}

impl Literate {
    pub fn of(path: &Path) -> Option<Literate> {
        let ext = path.extension()?.to_str()?;
        DOCSTRIP.contains(&ext).then(|| if ext == BATCH { Literate::Ins } else { Literate::Dtx })
    }
}

#[derive(Debug)]
pub struct Product {
    pub text: String,
    pub origins: Vec<(usize, u32, u32)>,
    pub sources: Vec<PathBuf>,
    pub assumed: bool,
}

impl Product {
    pub fn of(&self, dtx: &Path) -> bool {
        self.sources.iter().any(|s| same_file(s, dtx))
    }

    pub fn stands(&self, main: Option<&Path>) -> PathBuf {
        let dtx = || self.sources.iter().find(|s| Literate::of(s) == Some(Literate::Dtx)).or(self.sources.first());
        match main.filter(|main| self.of(main)) {
            Some(main) => main.to_path_buf(),
            None => dtx().cloned().unwrap_or_default(),
        }
    }
}

thread_local! {
    /// Set during a batch run, which must not read products: that would run the batch file again, without end.
    static UNPACKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn unpacking<T>(run: impl FnOnce() -> T) -> T {
    crate::util::slot::within(&UNPACKING, true, run).0
}

pub type Products = BTreeMap<String, Arc<Product>>;

pub fn written(run: &Analysis) -> Products {
    let Some(origins) = &run.origins else { return Products::new() };
    let mut out = Products::new();
    for (name, text) in &run.written {
        let (Some(text), Some(lines)) = (text, origins.get(name)) else { continue };
        if reads(run, name) || text.lines().count() != lines.len() || text.contains(crate::engine::tex::TEXT_OR) {
            continue;
        }
        let mut sources: Vec<PathBuf> = Vec::new();
        let origins = lines
            .iter()
            .map(|at| {
                let path = Path::new(run.file_name(at.file));
                let source = sources.iter().position(|s| s == path).unwrap_or_else(|| {
                    sources.push(path.to_path_buf());
                    sources.len() - 1
                });
                (source, at.line, at.col)
            })
            .collect();
        out.insert(name.clone(), Arc::new(Product { text: text.clone(), origins, sources, assumed: false }));
    }
    out
}

fn reads(run: &Analysis, name: &str) -> bool {
    run.facts.loads.iter().any(|load| loads(&load.name, name))
}

pub fn loads(load: &str, name: &str) -> bool {
    load == name || format!("{load}.tex") == name
}

pub fn batches(dtx: &Path) -> Vec<PathBuf> {
    beside(dtx).into_iter().filter(|p| Literate::of(p) == Some(Literate::Ins)).collect()
}

pub fn project_batches(project: &crate::project::build_files::Project, cfg: &Config) -> Vec<PathBuf> {
    project.batches().into_iter().chain(cfg.load.unpack.iter().cloned()).collect()
}

pub fn beside(dtx: &Path) -> Vec<PathBuf> {
    let dir = dtx.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<_> =
        entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| Literate::of(p).is_some()).collect();
    out.sort();
    out
}

struct Kept {
    batch: PathBuf,
    key: u64,
    installation: crate::caches::distribution::Installation,
    reads: Vec<Read>,
    products: Arc<Products>,
}

static MEMO: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

fn batch_config(cfg: &Config) -> Config {
    let mut cfg = cfg.clone();
    cfg.load.product.clear();
    cfg.kernel = Some(crate::plugins::Kernel::Plain);
    cfg.interaction = crate::project::config::Interaction::Errorstopmode;
    cfg.answer = "y".into();
    cfg
}

pub fn unpack(batch: &Path, source: Option<&str>, cfg: &Config) -> Arc<Products> {
    use crate::project::overlay;
    let Some(source) = source.map(str::to_string).or_else(|| overlay::read_to_string(batch).ok()) else {
        return Arc::default();
    };
    let cfg = batch_config(cfg);
    let key = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        (&source, cfg.analysis_key()).hash(&mut hasher);
        hasher.finish()
    };
    let memo = crate::util::lock(&MEMO);
    let holds = |kept: &&Kept| {
        kept.batch == batch && kept.key == key && kept.installation.stands() && kept.reads.iter().all(Read::holds)
    };
    if let Some(kept) = memo.iter().find(holds) {
        overlay::served(&kept.reads);
        return kept.products.clone();
    }
    drop(memo);
    let recorder = overlay::Recorder::with_open();
    let run = Machine::unpack(&source, batch, &cfg);
    let reads = crate::caches::document::reads_of(&run, recorder.reads());
    overlay::served(&reads);
    let installation = run.distribution.installation.clone();
    let products = Arc::new(written(&run));
    let mut memo = crate::util::lock(&MEMO);
    memo.retain(|kept| kept.batch != batch);
    memo.push(Kept { batch: batch.to_path_buf(), key, installation, reads, products: products.clone() });
    products
}

pub fn assumed(dtx: &Path, source: &str) -> (String, String) {
    let mut options = std::collections::BTreeSet::new();
    for guard in source.lines().filter_map(|line| line.strip_prefix("%<")?.split_once('>')).map(|(guard, _)| guard) {
        if !guard.starts_with(['<', '@']) {
            options.extend(guard.split(|c: char| "*/+-!&|,()".contains(c)).map(str::trim).filter(|n| !n.is_empty()));
        }
    }
    options.remove("driver");
    let options: Vec<&str> = options.into_iter().collect();
    let file = dtx.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    let stem = dtx.file_stem().map(|n| n.to_string_lossy()).unwrap_or_default();
    let class = ["\\ProvidesClass", "\\ProvidesExplClass"].iter().any(|declares| source.contains(declares));
    let name = if class { class_file(&stem) } else { package_file(&stem) };
    let batch = format!(
        "\\input docstrip\n\\keepsilent\n\\askforoverwritefalse\n\\nopreamble\\nopostamble\n\
         \\generate{{\\file{{{name}}}{{\\from{{{file}}}{{{}}}}}}}\n\\endbatchfile\n",
        options.join(",")
    );
    (name, batch)
}

fn runs<'a>(
    dtx: &'a Path,
    source: &'a str,
    also: &'a [PathBuf],
    cfg: &'a Config,
) -> impl Iterator<Item = Arc<Products>> + 'a {
    let batches = batches(dtx).into_iter().chain(also.iter().cloned()).filter(move |batch| !same_file(batch, dtx));
    batches
        .map(move |batch| unpack(&batch, None, cfg))
        .chain(std::iter::once_with(move || unpack(dtx, Some(source), cfg)))
}

fn fallback(dtx: &Path, source: &str, cfg: &Config) -> Option<(String, Arc<Product>)> {
    let (name, batch) = assumed(dtx, source);
    let made = unpack(&dtx.with_extension("dtx.ins"), Some(&batch), cfg);
    let product = made.get(&name)?;
    let (text, origins, sources) = (product.text.clone(), product.origins.clone(), product.sources.clone());
    Some((name, Arc::new(Product { text, origins, sources, assumed: true })))
}

pub fn products(dtx: &Path, source: &str, also: &[PathBuf], cfg: &Config) -> Products {
    let mut out = Products::new();
    for products in runs(dtx, source, also, cfg) {
        for (name, product) in products.iter().filter(|(_, product)| product.of(dtx)) {
            out.entry(name.clone()).or_insert_with(|| product.clone());
        }
    }
    if out.is_empty() {
        out.extend(fallback(dtx, source, cfg));
    }
    out
}

pub fn product(dtx: &Path, source: &str, name: &str, also: &[PathBuf], cfg: &Config) -> Option<Arc<Products>> {
    let made = |products: &Arc<Products>| products.get(name).is_some_and(|product| product.of(dtx));
    let mut all = runs(dtx, source, also, cfg);
    if let Some(products) = all.by_ref().find(made) {
        return Some(products);
    }
    drop(all);
    if runs(dtx, source, also, cfg).any(|products| products.values().any(|product| product.of(dtx))) {
        return None;
    }
    fallback(dtx, source, cfg).filter(|(made, _)| made == name).map(|made| Arc::new(Products::from([made])))
}

pub fn unpacked(batches: &[PathBuf], cfg: &Config) -> Products {
    let mut out = Products::new();
    if UNPACKING.get() {
        return out;
    }
    for products in batches.iter().map(|batch| unpack(batch, None, cfg)) {
        for (name, product) in products.iter() {
            out.entry(name.clone()).or_insert_with(|| product.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_assumed_batch_file_turns_every_guard_on_but_the_driver() {
        let source = "%<*driver>\n%</driver>\n%<*package&(a|!b)>\n%<+extra>x\n%<<STOP\n%<@@=mod>\n";
        let (name, batch) = assumed(Path::new("dir/my.dtx"), source);
        assert_eq!(name, "my.sty");
        assert!(batch.contains("\\file{my.sty}{\\from{my.dtx}{a,b,extra,package}}"), "{batch}");
        for class in ["\\ProvidesClass{my}", "\\ProvidesExplClass{my}{2026-01-01}{1}{x}"] {
            assert_eq!(assumed(Path::new("my.dtx"), class).0, "my.cls");
        }
    }
}
