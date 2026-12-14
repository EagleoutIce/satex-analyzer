//! `satex clones`: the code TeX packages share. Finds the files and the package each belongs to,
//! and prints what [`crate::linter::clones::tree`] finds among them.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use crate::linter::clones::tree::{self, Changes, Place, Source};
use crate::project::config::{Config, PackageClones};
use crate::queries::query::Record;
use crate::util::plural;

/// What the command line asks for.
pub struct Asked<'a> {
    pub paths: &'a [PathBuf],
    pub installed: bool,
    pub against: &'a [PathBuf],
    pub packages: &'a [String],
    pub all: bool,
}

/// One record per finding, largest first within each `kind`: `file`, `block`, `packages`, `family`,
/// and one `summary`.
pub fn run(asked: &Asked, cfg: &Config) -> Result<Vec<Record>, String> {
    let mut installed = Vec::new();
    if asked.installed {
        installed = crate::caches::distribution::discover(&cfg.distribution_request()).distribution.roots;
        if installed.is_empty() {
            return Err("no TeX installation found (`texmf:` in satex.yaml names one)".into());
        }
    }
    let against: Vec<PathBuf> = asked.against.iter().cloned().chain(installed).collect();
    if asked.paths.is_empty() && against.is_empty() {
        return Err("name a package folder, a file or a TEXMF tree, or use --installed".into());
    }
    let walk = Walk::new(&cfg.clones)?;
    // only what the named paths copy, when there is something to compare them with
    let only_paths = !asked.paths.is_empty() && !against.is_empty();
    let mut sources: Vec<Source> = Vec::new();
    for (root, path) in asked.paths.iter().chain(&against).enumerate() {
        let path = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
        walk.read(&path, root, root < asked.paths.len() || !only_paths, &mut sources);
    }
    // a file two of the paths hold is read once, as the first of them names it
    sources.sort_by(|a, b| (&a.path, a.root).cmp(&(&b.path, b.root)));
    sources.dedup_by(|b, a| a.path == b.path);
    if sources.is_empty() {
        return Err(format!("no file matches `clones.files` ({})", cfg.clones.files.join(", ")));
    }
    for name in asked.packages {
        if !sources.iter().any(|s| s.package == *name) {
            return Err(format!("no package `{name}` in what was read"));
        }
    }
    if !asked.packages.is_empty() {
        sources.iter_mut().for_each(|s| s.subject &= asked.packages.contains(&s.package));
    }
    let cache = crate::caches::format::enabled_cache_dir(cfg).map(|d| d.join("clones"));
    crate::util::progress::phase("comparing packages");
    let found = tree::search(&sources, &cfg.clones, cache.as_deref());
    crate::util::progress::finish();
    Ok(records(&found?, &sources))
}

/// Which files are read, and whose they are.
struct Walk<'a> {
    files: globset::GlobSet,
    ignore: globset::GlobSet,
    cfg: &'a PackageClones,
}

impl<'a> Walk<'a> {
    fn new(cfg: &'a PackageClones) -> Result<Walk<'a>, String> {
        let set = |key: &str, globs: &[String]| {
            let mut set = globset::GlobSetBuilder::new();
            for glob in globs {
                set.add(globset::Glob::new(glob).map_err(|e| format!("clones.{key}: {e}"))?);
            }
            set.build().map_err(|e| format!("clones.{key}: {e}"))
        };
        Ok(Walk { files: set("files", &cfg.files)?, ignore: set("ignore", &cfg.ignore)?, cfg })
    }

    /// The files below `path`, or the file it is.
    fn read(&self, path: &Path, root: usize, subject: bool, out: &mut Vec<Source>) {
        let tree = path.ancestors().find(|dir| is_tree(dir));
        let owners = tree.map(owners).unwrap_or_default();
        let starts: Vec<PathBuf> = match tree == Some(path) {
            true => self.cfg.folders.iter().map(|f| path.join(f)).collect(),
            false => vec![path.to_path_buf()],
        };
        let mut files: Vec<PathBuf> = (starts.iter())
            .flat_map(|s| walkdir::WalkDir::new(s).follow_links(true))
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file())
            .map(walkdir::DirEntry::into_path)
            .filter(|p| {
                p == path || (self.files.is_match(p.file_name().unwrap_or_default()) && !self.ignore.is_match(p))
            })
            .collect();
        files.sort_unstable();
        // a folder with files of its own is one package, else each folder in it is
        let one = files.iter().any(|f| f.parent() == Some(path) || f == path);
        let folder = if path.is_file() { path.parent().unwrap_or(path) } else { path };
        let own = name_of(folder);
        for file in files {
            let below = |dir: &Path| file.strip_prefix(dir).map(Path::to_path_buf).unwrap_or_default();
            let package = match tree {
                Some(tree) => {
                    let inside = below(tree);
                    owners.get(&inside).cloned().unwrap_or_else(|| tree_package(&inside))
                }
                None if one => own.clone(),
                None => below(path).components().next().map_or(own.clone(), |c| name_of(Path::new(&c))),
            };
            out.push(Source { path: file, package, subject, root });
        }
    }
}

/// A TEXMF tree (TeX Directory Structure): macros stand in `tex/⟨format⟩/⟨package⟩`.
fn is_tree(dir: &Path) -> bool {
    ["latex", "generic", "plain"].iter().any(|format| dir.join("tex").join(format).is_dir())
}

fn name_of(dir: &Path) -> String {
    dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy().into_owned()
}

/// The package of a file in a tree: the folder below the format's.
fn tree_package(inside: &Path) -> String {
    let parts: Vec<_> = inside.components().filter(|c| matches!(c, Component::Normal(_))).collect();
    let at = if parts.len() > 3 { 2 } else { parts.len().saturating_sub(2) };
    parts.get(at).map_or(String::new(), |c| name_of(Path::new(c)))
}

/// The package of each file as TeX Live's own database, beside its tree, has it.
fn owners(tree: &Path) -> HashMap<PathBuf, String> {
    let database = tree.parent().map(|up| up.join("tlpkg/texlive.tlpdb"));
    let text = database.and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    let folder = format!("{}/", name_of(tree));
    let (mut out, mut package) = (HashMap::new(), "");
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("name ") {
            package = name;
        } else if let Some(file) = line.strip_prefix(' ') {
            let file = file.strip_prefix(&folder).or_else(|| file.strip_prefix("RELOC/"));
            if let Some(file) = file {
                out.insert(PathBuf::from(file.split(' ').next().unwrap_or(file)), package.to_string());
            }
        }
    }
    out
}

fn record(value: Value) -> Record {
    match value {
        Value::Object(map) => map.into_iter().collect(),
        _ => Record::new(),
    }
}

fn rounded(share: f64) -> f64 {
    (share * 1000.0).round() / 1000.0
}

fn records(found: &tree::Found, sources: &[Source]) -> Vec<Record> {
    let file = |i: usize| json!({ "package": sources[i].package, "file": sources[i].path.display().to_string() });
    let mut out = Vec::new();
    for whole in &found.whole {
        let places: Vec<Value> = whole.sources.iter().map(|&i| file(i)).collect();
        let same = if whole.identical { "identical" } else { "comments" };
        out.push(record(json!({ "kind": "file", "tokens": whole.tokens, "differs": same, "places": places })));
    }
    for block in &found.blocks {
        // the part of the smaller file
        let share = |p: &Place| {
            let files = [p.source, block.first.source].map(|i| found.counts[i].max(1));
            rounded((f64::from(p.tokens) / f64::from(files[0].min(files[1]))).min(1.0))
        };
        let place = |p: &Place| {
            let mut at = file(p.source);
            (at["line"], at["end_line"], at["tokens"]) = (json!(p.lines.0), json!(p.lines.1), json!(p.tokens));
            at
        };
        let copy = |(p, c): &(Place, Changes)| {
            let mut at = place(p);
            (at["share"], at["equal"]) = (json!(share(p)), json!(c.equal));
            at["changed"] = json!({ "names": c.names, "values": c.values, "tokens": c.tokens });
            at
        };
        let places: Vec<Value> = std::iter::once(place(&block.first)).chain(block.copies.iter().map(copy)).collect();
        let exact = block.copies.iter().all(|(_, c)| c.names + c.values + c.tokens == 0);
        let differs = if exact { "nothing" } else { "changed" };
        out.push(record(json!({
            "kind": "block", "tokens": block.copies.iter().map(|(_, c)| c.equal).max(), "name": block.name, "differs": differs, "places": places,
        })));
    }
    for s in &found.shared {
        out.push(record(json!({
            "kind": "packages", "tokens": s.tokens, "share": rounded(s.share), "packages": s.packages,
            "files": s.files, "blocks": s.blocks,
        })));
    }
    for (tokens, packages) in &found.families {
        out.push(record(json!({ "kind": "family", "tokens": tokens, "packages": packages })));
    }
    let unreadable: Vec<String> = found.unreadable.iter().map(|p| p.display().to_string()).collect();
    out.push(record(json!({
        "kind": "summary", "files": found.files, "packages": found.packages, "tables": found.tables,
        "literate": found.literate, "capped": found.capped, "unreadable": unreadable,
    })));
    out
}

/// The report as text: the largest rows of each part, and what was left out.
pub fn text(records: &[Record], asked: &Asked, cfg: &PackageClones) -> String {
    let rows = if asked.all { usize::MAX } else { cfg.rows };
    let of = |kind: &str| records.iter().filter(|r| r["kind"] == kind).collect::<Vec<_>>();
    let word = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let count = |v: &Value| v.as_u64().unwrap_or_default();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let percent = |v: &Value| format!("{:.0}%", 100.0 * v.as_f64().unwrap_or_default());
    // a long list ends in how many more there are
    let some = |items: Vec<String>, most: usize| match items.len() {
        n if n > most && !asked.all => format!("{}, +{}", items[..most].join(", "), n - most),
        _ => items.join(", "),
    };
    let short = |path: &Value| name_of(Path::new(&word(path)));
    let mut out = String::new();
    let mut part = |title: &str, kind: &str, row: &dyn Fn(&Record) -> String| {
        let all = of(kind);
        if all.is_empty() {
            return;
        }
        out.push_str(&format!("{title} ({})\n", all.len()));
        all.iter().take(rows).for_each(|r| out.push_str(&format!("{}\n", row(r).trim_end())));
        if all.len() > rows {
            out.push_str(&format!("  … {} more, --all lists them\n", all.len() - rows));
        }
        out.push('\n');
    };
    part("files in several packages", "file", &|r| {
        let places = list(&r["places"]);
        let same = if r["differs"] == "identical" { "identical" } else { "but for comments" };
        let at = places.iter().map(|p| format!("{}/{}", word(&p["package"]), short(&p["file"]))).collect();
        format!("{:>8}  {same:<16}  {}", count(&r["tokens"]), some(at, 4))
    });
    part("copied blocks", "block", &|r| {
        let places = list(&r["places"]);
        let mut at = places.iter().map(|p| {
            let lines = format!("{}-{}", count(&p["line"]), count(&p["end_line"]));
            format!("{}/{}:{lines}", word(&p["package"]), short(&p["file"]))
        });
        let first = at.next().unwrap_or_default();
        let copy = places.get(1).cloned().unwrap_or_default();
        let changed = &copy["changed"];
        let changes: Vec<String> = ["name", "value", "token"]
            .iter()
            .map(|what| (count(&changed[format!("{what}s")]) as usize, *what))
            .filter(|(n, _)| *n > 0)
            .map(|(n, what)| plural(n, what))
            .collect();
        let changes = if changes.is_empty() { "exact".to_string() } else { format!("{} changed", changes.join(", ")) };
        format!(
            "{:>8}  {:>4}  {}  {first}  =  {}  ({changes})",
            count(&r["tokens"]),
            percent(&copy["share"]),
            word(&r["name"]),
            some(at.collect(), 3)
        )
    });
    part("packages by what they share", "packages", &|r| {
        let names: Vec<String> = list(&r["packages"]).iter().map(word).collect();
        let (files, blocks) = (count(&r["files"]) as usize, count(&r["blocks"]) as usize);
        let what = format!("{}, {}", plural(files, "file"), plural(blocks, "block"));
        format!("{:>8}  {:>4}  {}  ({what})", count(&r["tokens"]), percent(&r["share"]), names.join("  "))
    });
    part("families", "family", &|r| {
        let names: Vec<String> = list(&r["packages"]).iter().map(word).collect();
        format!("{:>8}  {:>4}  {}", count(&r["tokens"]), names.len(), some(names, 8))
    });
    for r in of("summary") {
        let n = |key: &str| count(&r[key]) as usize;
        let mut notes = vec![format!("{} of {} read", plural(n("files"), "file"), plural(n("packages"), "package"))];
        let left = [
            (n("tables"), "left out as tables of data"),
            (n("literate"), "left out for the files docstrip wrote from them"),
            (list(&r["unreadable"]).len(), "not readable"),
        ];
        notes.extend(left.iter().filter(|l| l.0 > 0).map(|(n, why)| format!("{n} {why}")));
        if n("capped") > 0 {
            let (windows, most) = (plural(n("capped"), "window"), cfg.partners);
            notes.push(format!(
                "{windows} in more than {most} places, each compared with {most} others (`clones.partners`)"
            ));
        }
        out.push_str(&format!("{}\n", notes.join("\n")));
    }
    out
}
