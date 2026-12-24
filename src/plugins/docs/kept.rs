//! Each package's mined entries kept with all they were read from: only a package whose manuals changed is mined again.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{Dirs, Entry, PLUGINS, mine};
use crate::caches::distribution::{Mark, TreeStamp, stamps_for, tex_file};
use crate::caches::format::{cache_key, touch};
use crate::project::config::DocsConfig;

/// What mining one package read: each file and folder as it was, and where the tree had each class asked for.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Sources {
    read: BTreeMap<PathBuf, Mark>,
    classes: BTreeMap<(PathBuf, String), Option<PathBuf>>,
}

thread_local!(static SEEN: RefCell<Option<Sources>> = const { RefCell::new(None) });

/// Notes `path` as it is before it is read.
pub(super) fn note(path: &Path) {
    SEEN.with_borrow_mut(|seen| {
        if let Some(seen) = seen {
            seen.read.entry(path.to_path_buf()).or_insert_with(|| Mark::of(path));
        }
    });
}

/// The class file `file` of the tree `root`, noted as asked.
pub(super) fn class(root: &Path, file: String) -> Option<PathBuf> {
    let at = tex_file(&[root.to_path_buf()], &file);
    SEEN.with_borrow_mut(|seen| {
        if let Some(seen) = seen {
            seen.classes.insert((root.to_path_buf(), file), at.clone());
        }
    });
    at
}

impl Sources {
    /// Whether mining would read the same now; `trees`: the trees' index is the one it was mined under.
    fn stand(&self, trees: bool) -> bool {
        let there = |((root, file), at): (&(PathBuf, String), &_)| tex_file(std::slice::from_ref(root), file) == *at;
        self.read.iter().all(|(path, mark)| mark.stands(path)) && (trees || self.classes.iter().all(there))
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Kept {
    /// The trees all of `packages` stand under.
    trees: Arc<Vec<TreeStamp>>,
    packages: HashMap<Dirs, (Sources, HashMap<String, Entry>)>,
}

/// The entries of each of `packages` ([`mine`]) in their order, and how many were mined for it: the others are kept
/// under `cache`, and read what they read then.
pub fn mine_all(
    cache: Option<&Path>,
    roots: &[PathBuf],
    config: &DocsConfig,
    workers: usize,
    packages: &[Dirs],
) -> (Vec<HashMap<String, Entry>>, usize) {
    let trees = stamps_for(roots, cache);
    let file = cache.map(|dir| {
        let mut key = crate::util::digest::Digest::new();
        key.put(&(config, roots));
        dir.join(format!("manuals-{}-{:016x}.postcard", cache_key(), key.0))
    });
    let mut kept: Kept = file.as_deref().and_then(crate::caches::kept).unwrap_or_default();
    let same = kept.trees == trees;
    let mined = crate::util::parallel(workers, packages, |dirs| {
        if kept.packages.get(dirs).is_some_and(|(sources, _)| sources.stand(same)) {
            return None;
        }
        SEEN.set(Some(Sources::default()));
        let entries = mine(PLUGINS, config, dirs);
        Some((SEEN.take().unwrap_or_default(), entries))
    });
    let made = mined.iter().flatten().count();
    for (dirs, package) in packages.iter().zip(mined) {
        kept.packages.extend(package.map(|package| (dirs.clone(), package)));
    }
    if let Some(file) = file {
        if made > 0 || !same {
            // one not asked for now was not held against other trees
            let asked: HashSet<&Dirs> = packages.iter().collect();
            let there = |d: &Dirs| [&d.source, &d.doc].into_iter().flatten().all(|d| d.is_dir());
            kept.packages.retain(|dirs, _| asked.contains(dirs) || same && there(dirs));
            kept.trees = trees;
            crate::caches::keep(&file, &kept);
        }
        touch(&file);
    }
    let entries = packages.iter().map(|dirs| kept.packages.remove(dirs).unwrap_or_default().1).collect();
    (entries, made)
}
