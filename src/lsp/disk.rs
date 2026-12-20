//! What the results stand on besides the open buffers' texts: the files the runs and their rules
//! read or looked for, the `satex.yaml` in effect, and what the project's folders hold. Each is
//! recorded as it was found. [`Engine::look`] asks the disk again: what it finds otherwise makes the
//! results stale, whoever changed it and whether or not the client told.

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use super::{Engine, canonical};
use crate::plugins::discovery;
use crate::project::config::{Config, Profile};
use crate::project::overlay::{self, Read};

/// The settings for a file and its text, as `satex lint -f` makes them (`None`: the server's own),
/// with the files they came from.
pub type Configure = Box<dyn Fn(Option<(&Path, &str)>) -> Result<(Config, Vec<PathBuf>), String> + Send>;

/// The settings a root runs under, and what they stand on.
pub(super) struct Settings {
    pub cfg: &'static Config,
    /// What the text says the file is: it picks the `profiles` block.
    profile: Option<Profile>,
    reads: Vec<Read>,
    /// What of the files does not apply, as it was told.
    faults: Vec<String>,
}

impl Settings {
    /// Settings nobody read yet: they never hold.
    pub fn unread(cfg: &'static Config) -> Settings {
        Settings { cfg, profile: None, reads: Vec::new(), faults: Vec::new() }
    }

    fn holds(&self) -> bool {
        !self.reads.is_empty() && self.reads.iter().all(Read::holds)
    }
}

type Stamp = Option<(u64, std::time::SystemTime)>;

fn stamp(path: &Path) -> Stamp {
    std::fs::metadata(path).ok().and_then(|m| Some((m.len(), m.modified().ok()?)))
}

/// What a project folder holds, as discovery and the rules that list folders see it.
pub(super) struct Around {
    /// The folders and the files whose text discovery reads: one that moved has [`Self::key`] made again.
    stamps: Vec<(PathBuf, Stamp)>,
    key: u64,
}

impl Around {
    fn of(dir: &Path, cfg: &Config) -> Around {
        let (watched, names) = discovery::surroundings(dir, cfg);
        // stamped before they are read: a change in between is seen by the next look
        let stamps = watched.into_iter().map(|p| (stamp(&p), p)).map(|(s, p)| (p, s)).collect();
        let mut hasher = std::hash::DefaultHasher::new();
        names.hash(&mut hasher);
        format!("{:?}", crate::project::build_files::Project::discover_with(dir, &cfg.l3build)).hash(&mut hasher);
        format!("{:?}", discovery::scan_with(dir, cfg.limits.thread_count(), cfg)).hash(&mut hasher);
        Around { stamps, key: hasher.finish() }
    }
}

impl Engine {
    /// The settings `root` with the text `source` runs under: those `satex lint` of it has.
    pub(super) fn settings_of(&mut self, root: &Path, source: &str) -> &'static Config {
        let key = canonical(root);
        let profile = Some(Profile::detect(Some(root), source));
        if let Some(kept) = self.settings.get(&key).filter(|s| s.profile == profile && s.holds()) {
            return kept.cfg;
        }
        let kept = self.settings.get(&key).map_or(self.cfg, |s| s.cfg);
        let new = Settings { profile, ..self.read_settings(Some((root, source)), kept) };
        let cfg = new.cfg;
        self.settings.insert(key, new);
        cfg
    }

    /// The settings read again. Ones that do not read leave `last` in effect.
    fn read_settings(&mut self, at: Option<(&Path, &str)>, last: &'static Config) -> Settings {
        let dir = match at {
            Some((path, _)) => crate::project::paths::dir_of(path),
            None => self.root.clone(),
        };
        let mut reads: Vec<Read> = Config::places(&dir).iter().map(|p| Read::of(p)).collect();
        let (made, mut faults) = crate::project::config::warned(|| (self.configure)(at));
        let cfg = match made {
            Ok((cfg, layers)) => {
                reads.extend(layers.iter().filter(|l| !Config::places(&dir).contains(l)).map(|l| Read::of(l)));
                self.settled_on(cfg)
            }
            Err(why) => {
                eprintln!("satex: {why}");
                faults.push(why);
                last
            }
        };
        // an editor shows no server's stderr: each fault is told when it appears, not again while it stands
        let known = |f: &String| std::iter::once(&self.own).chain(self.settings.values()).any(|s| s.faults.contains(f));
        for fault in faults.iter().filter(|f| !known(f)) {
            let message = fault.strip_prefix("satex: ").unwrap_or(fault);
            let params = serde_json::json!({ "type": lsp_types::MessageType::WARNING, "message": message });
            self.notify_now(lsp_server::Notification::new("window/showMessage".into(), params));
        }
        if !std::ptr::eq(cfg, last) {
            // a rule turned off by a prompt is in the file now, or was turned on again there
            self.silenced.clear();
        }
        Settings { cfg, profile: None, reads, faults }
    }

    /// `cfg` as the runs hold it: equal settings are one, so they compare by address and
    /// settings changed back and forth take no more memory.
    pub(super) fn settled_on(&mut self, mut cfg: Config) -> &'static Config {
        // Completion reads the key family an argument feeds off the calls.
        cfg.record_arguments = true;
        let text = serde_json::to_string(&cfg).unwrap_or_default();
        self.configs.entry(text).or_insert_with(|| Box::leak(Box::new(cfg)))
    }

    /// The folder in which the roots of the file at `path` are searched.
    pub(super) fn searched(&self, path: &Path) -> PathBuf {
        match crate::project::paths::within(&self.root, path) {
            true => self.root.clone(),
            false => crate::project::paths::dir_of(path),
        }
    }

    /// Notes what `dir` holds, before a run reads it.
    pub(super) fn survey(&mut self, dir: PathBuf) {
        if !self.around.contains_key(&dir) {
            let around = Around::of(&dir, self.cfg);
            self.around.insert(dir, around);
        }
    }

    /// Compares what the results stand on with the disk: the documents whose results no longer
    /// stand are run next.
    pub(super) fn look(&mut self) {
        self.unlooked = false;
        if !self.own.holds() {
            self.own = self.read_settings(None, self.cfg);
            self.cfg = self.own.cfg;
        }
        // the roots whose run does not stand any more
        let mut stale: HashSet<PathBuf> = HashSet::new();
        let runs: Vec<(PathBuf, PathBuf, &'static Config)> = (self.runs.iter())
            .map(|(key, run)| (key.clone(), run.analysis.file_name(run.analysis.main_file).into(), run.cfg))
            .collect();
        for (key, root, cfg) in runs {
            let source = overlay::peek(&root).unwrap_or_default();
            let run = &self.runs[&key];
            // one marked stale before waits for its run already
            let holds = run.outside.as_ref().is_none_or(|o| o.iter().all(Read::holds));
            if !holds || !std::ptr::eq(self.settings_of(&root, &source), cfg) {
                stale.insert(key);
            }
        }
        let places: Vec<(super::Uri, Vec<PathBuf>, Option<PathBuf>, bool)> = (self.docs.iter())
            .filter_map(|(uri, doc)| {
                let analysis = doc.analysis.as_ref()?;
                let root = Path::new(analysis.file_name(analysis.main_file));
                let dirs = vec![self.searched(&doc.path), crate::project::paths::dir_of(root)];
                Some((uri.clone(), dirs, Some(canonical(root)), !discovery::is_document(&doc.text)))
            })
            .collect();
        self.around.retain(|dir, _| places.iter().any(|(_, dirs, ..)| dirs.contains(dir)));
        // the folders that hold something else, and those where only a file's text moved
        let (mut moved, mut touched) = (HashSet::new(), HashSet::new());
        for dir in places.iter().flat_map(|(_, dirs, ..)| dirs).collect::<HashSet<_>>() {
            let Some(around) = self.around.get(dir) else {
                self.survey(dir.clone());
                continue;
            };
            let moves: Vec<&PathBuf> = around.stamps.iter().filter(|(p, s)| stamp(p) != *s).map(|(p, _)| p).collect();
            if moves.is_empty() {
                continue;
            }
            // a folder's own stamp says only that a name came or went: the key has those
            if moves.iter().any(|p| !p.is_dir()) {
                touched.insert(dir.clone());
            }
            let now = Around::of(dir, self.cfg);
            if now.key != around.key {
                moved.insert(dir.clone());
            }
            self.around.insert(dir.clone(), now);
        }
        for (uri, dirs, root, input) in places {
            let has = |set: &HashSet<PathBuf>| dirs.iter().any(|d| set.contains(d));
            if has(&moved) {
                stale.extend(root.clone());
            }
            // which document reads an input file is asked again wherever one's text moved
            let again = root.is_some_and(|r| stale.contains(&r)) || input && has(&touched);
            if again && !self.dirty.contains(&uri) {
                self.dirty.push(uri);
            }
        }
        for root in &stale {
            if let Some(run) = self.runs.get_mut(root) {
                run.outside = None;
            }
            if let Some(checkpoints) = self.checkpoints.get_mut(root) {
                checkpoints.outside_changed();
            }
        }
    }
}
