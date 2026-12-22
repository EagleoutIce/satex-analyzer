//! Literate TeX sources: the `.dtx` docstrip works on and the batch programs that drive it.
//!
//! satex runs docstrip itself (`docstrip.tex`, as TeX does): a batch run reads the sources with `\read` and
//! writes each product with `\write`, and the run keeps where every written line came from
//! ([`Analysis::origins`]). A [`Product`] is such a file. It is read like any file, its tokens standing where
//! the batch run copied them from, so a finding in `my.sty` points at the line of `my.dtx`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::analysis::machine::{Analysis, Machine};
use crate::project::config::Config;

named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
    pub enum Literate {
        /// A documented source: documentation and code in one file.
        Dtx => "documented source (.dtx): its documentation, and each file docstrip makes of it",
        /// A batch file that drives the extraction.
        Ins => "docstrip installation script (.ins)",
    }
}

impl Literate {
    pub fn of(path: &Path) -> Option<Literate> {
        match path.extension()?.to_str()? {
            "dtx" | "fdd" => Some(Literate::Dtx),
            "ins" => Some(Literate::Ins),
            _ => None,
        }
    }
}

/// A file a batch run wrote, line for line.
#[derive(Debug)]
pub struct Product {
    pub text: String,
    /// For each line of `text`: the source (an index of `sources`), line and column its first character came from.
    pub origins: Vec<(usize, u32, u32)>,
    pub sources: Vec<PathBuf>,
    /// No batch file was found to make it: all code of the source but the `driver`'s ([`assumed`]).
    pub assumed: bool,
}

impl Product {
    /// Whether lines of it came from `dtx`.
    pub fn of(&self, dtx: &Path) -> bool {
        self.sources.iter().any(|s| same(s, dtx))
    }

    /// The source that stands for the product as a path: `main` if lines came from it, else the first
    /// documented source lines came from.
    pub fn stands(&self, main: Option<&Path>) -> PathBuf {
        let dtx = || self.sources.iter().find(|s| Literate::of(s) == Some(Literate::Dtx)).or(self.sources.first());
        match main.filter(|main| self.of(main)) {
            Some(main) => main.to_path_buf(),
            None => dtx().cloned().unwrap_or_default(),
        }
    }
}

thread_local! {
    /// Set while a batch run starts: it reads no products itself.
    static UNPACKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `start`, the start of a batch run.
pub(crate) fn unpacking<T>(start: impl FnOnce() -> T) -> T {
    let nested = UNPACKING.replace(true);
    let started = start();
    UNPACKING.set(nested);
    started
}

pub type Products = BTreeMap<String, Arc<Product>>;

fn same(a: &Path, b: &Path) -> bool {
    a == b || a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(a, b)| a == b)
}

/// The files `run` wrote whose every line has a known origin, but those it read back itself (a batch file it
/// generated, an `.aux`): they are part of the program that ran, not what it made.
pub fn written(run: &Analysis) -> Products {
    let Some(origins) = &run.origins else { return Products::new() };
    let read =
        |name: &str| run.facts.loads.iter().any(|load| load.name == name || format!("{}.tex", load.name) == name);
    let mut out = Products::new();
    for (name, text) in &run.written {
        let (Some(text), Some(lines)) = (text, origins.get(name)) else { continue };
        if read(name) || text.lines().count() != lines.len() || text.contains(crate::engine::tex::TEXT_OR) {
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

/// The batch files beside `dtx`.
pub fn batches(dtx: &Path) -> Vec<PathBuf> {
    beside(dtx).into_iter().filter(|p| Literate::of(p) == Some(Literate::Ins)).collect()
}

/// The literate files in the directory of `dtx`, sorted: what a product of it may be made from.
pub fn beside(dtx: &Path) -> Vec<PathBuf> {
    let dir = dtx.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<_> =
        entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| Literate::of(p).is_some()).collect();
    out.sort();
    out
}

/// What each batch run made, with the project files it read and their texts then: an edit of one runs it again.
type Memo = Vec<(PathBuf, Vec<(PathBuf, Option<String>)>, Arc<Products>)>;
static MEMO: Mutex<Memo> = Mutex::new(Vec::new());

fn text_of(path: &Path) -> Option<String> {
    crate::project::overlay::read_to_string(path).ok()
}

/// Keeps what the run of `batch` (text `source`) made ([`written`]) for [`unpack`].
fn remember(batch: &Path, source: &str, run: &Analysis) -> Arc<Products> {
    let products = Arc::new(written(run));
    let own = |id: &usize| *id != usize::from(run.main_file) && run.project_file(*id as crate::engine::tex::FileId);
    let read: Vec<_> = (0..run.files.len())
        .filter(own)
        .map(|id| PathBuf::from(&run.files[id].path))
        .map(|path| (text_of(&path), path))
        .map(|(text, path)| (path, text))
        .chain([(batch.to_path_buf(), Some(source.to_string()))])
        .collect();
    let mut memo = MEMO.lock().unwrap_or_else(|e| e.into_inner());
    memo.retain(|(path, ..)| path != batch);
    memo.push((batch.to_path_buf(), read, products.clone()));
    products
}

/// What running the batch program `batch` makes: `source` is its text where it is no file (or an edited one).
/// One run per process and state of the files it read.
pub fn unpack(batch: &Path, source: Option<&str>, cfg: &Config) -> Arc<Products> {
    let known = {
        let memo = MEMO.lock().unwrap_or_else(|e| e.into_inner());
        memo.iter()
            .find(|(path, read, _)| {
                path == batch
                    && read.iter().all(|(file, text)| match source.filter(|_| file == batch) {
                        Some(source) => text.as_deref() == Some(source),
                        None => *text == text_of(file),
                    })
            })
            .map(|(.., products)| products.clone())
    };
    if let Some(products) = known {
        return products;
    }
    let Some(source) = source.map(str::to_string).or_else(|| text_of(batch)) else { return Arc::default() };
    remember(batch, &source, &Machine::unpack(&source, batch, cfg))
}

/// The named assumption *all but driver*, as a batch file: no batch program makes anything of `dtx`, so its
/// package or class is taken to be all its code but what the guard `driver` holds, the documentation's own
/// (docstrip.dtx, "Producing the documentation"). Returns the product's name and the batch file's text.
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
    let extension = if source.contains("\\ProvidesClass") { "cls" } else { "sty" };
    let name = format!("{stem}.{extension}");
    let batch = format!(
        "\\input docstrip\n\\keepsilent\n\\askforoverwritefalse\n\\nopreamble\\nopostamble\n\
         \\generate{{\\file{{{name}}}{{\\from{{{file}}}{{{}}}}}}}\n\\endbatchfile\n",
        options.join(",")
    );
    (name, batch)
}

/// The batch runs that may make a file of `dtx` (text `source`), cheapest first: the batch files beside it, `also`
/// (the project's unpack files), then the `.dtx` itself, which a self-extracting one unpacks in (`tex my.dtx`).
fn runs<'a>(
    dtx: &'a Path,
    source: &'a str,
    also: &'a [PathBuf],
    cfg: &'a Config,
) -> impl Iterator<Item = Arc<Products>> + 'a {
    let batches = batches(dtx).into_iter().chain(also.iter().cloned()).filter(move |batch| !same(batch, dtx));
    batches
        .map(move |batch| unpack(&batch, None, cfg))
        .chain(std::iter::once_with(move || unpack(dtx, Some(source), cfg)))
}

/// The one file [`assumed`] makes of `dtx`.
fn fallback(dtx: &Path, source: &str, cfg: &Config) -> Option<(String, Arc<Product>)> {
    let (name, batch) = assumed(dtx, source);
    // under a name no batch file beside the source has
    let made = unpack(&dtx.with_extension("dtx.ins"), Some(&batch), cfg);
    let product = made.get(&name)?;
    let (text, origins, sources) = (product.text.clone(), product.origins.clone(), product.sources.clone());
    Some((name, Arc::new(Product { text, origins, sources, assumed: true })))
}

/// The files docstrip makes of `dtx`, each a program of its own: what the [`runs`] write that holds a line of
/// `dtx`. Where no run makes any, the one file of [`assumed`].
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

/// The product `name` of `dtx` with every file made beside it, which it may read: the first of the [`runs`] to
/// make it.
pub fn product(dtx: &Path, source: &str, name: &str, also: &[PathBuf], cfg: &Config) -> Option<Arc<Products>> {
    let made = |products: &Arc<Products>| products.get(name).is_some_and(|product| product.of(dtx));
    let mut all = runs(dtx, source, also, cfg);
    if let Some(products) = all.by_ref().find(made) {
        return Some(products);
    }
    drop(all);
    // No run makes it: the assumed file, if no run makes any file of the source at all.
    if runs(dtx, source, also, cfg).any(|products| products.values().any(|product| product.of(dtx))) {
        return None;
    }
    fallback(dtx, source, cfg).filter(|(made, _)| made == name).map(|made| Arc::new(Products::from([made])))
}

/// What the batch files `batches` make, the first to write a name standing. Nothing for a batch run itself.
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

    /// The assumed batch file lists every guard name but `driver`, so each guard expression is true but
    /// for the driver's: a block guarded `!driver` or `a&b` is read as it would be with all options on.
    #[test]
    fn the_assumed_batch_file_turns_every_guard_on_but_the_driver() {
        let source = "%<*driver>\n%</driver>\n%<*package&(a|!b)>\n%<+extra>x\n%<<STOP\n%<@@=mod>\n";
        let (name, batch) = assumed(Path::new("dir/my.dtx"), source);
        assert_eq!(name, "my.sty");
        assert!(batch.contains("\\file{my.sty}{\\from{my.dtx}{a,b,extra,package}}"), "{batch}");
        assert_eq!(assumed(Path::new("my.dtx"), "\\ProvidesClass{my}").0, "my.cls");
    }
}
