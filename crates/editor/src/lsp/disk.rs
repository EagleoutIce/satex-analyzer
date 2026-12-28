use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use super::{Engine, canonical};
use crate::caches::distribution::Mark;
use crate::plugins::discovery;
use crate::project::config::{Config, Profile};
use crate::project::overlay::{self, Read};

pub type Configure = Box<dyn Fn(Option<(&Path, &str)>) -> Result<(Config, Vec<PathBuf>), String> + Send>;

pub(super) struct Settings {
    pub cfg: &'static Config,
    profile: Option<Profile>,
    reads: Vec<Read>,
    faults: Vec<String>,
}

impl Settings {
    pub fn unread(cfg: &'static Config) -> Settings {
        Settings { cfg, profile: None, reads: Vec::new(), faults: Vec::new() }
    }

    fn holds(&self) -> bool {
        !self.reads.is_empty() && self.reads.iter().all(Read::holds)
    }
}

pub(super) struct Around {
    marks: Vec<(PathBuf, Mark)>,
    key: u64,
}

impl Around {
    fn of(dir: &Path, cfg: &Config) -> Around {
        let (watched, names) = discovery::surroundings(dir, cfg);
        // Marks are taken before reading, so a change in between shows at the next look.
        let marks = watched.into_iter().map(|p| (Mark::of(&p), p)).map(|(m, p)| (p, m)).collect();
        let mut hasher = std::hash::DefaultHasher::new();
        names.hash(&mut hasher);
        format!("{:?}", crate::project::build_files::Project::discover_with(dir, &cfg.l3build)).hash(&mut hasher);
        let found = discovery::scan_with(dir, cfg.limits.walkers(), cfg);
        format!("{:?}", discovery::Discovery { others: Vec::new(), ..found }).hash(&mut hasher);
        Around { marks, key: hasher.finish() }
    }
}

impl Engine {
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
                crate::util::progress::note!("satex: {why}");
                faults.push(why);
                last
            }
        };
        // an editor shows no server stderr, so each fault is reported when it appears
        let known = |f: &String| std::iter::once(&self.own).chain(self.settings.values()).any(|s| s.faults.contains(f));
        for fault in faults.iter().filter(|f| !known(f)) {
            let message = fault.strip_prefix("satex: ").unwrap_or(fault);
            let params = serde_json::json!({ "type": lsp_types::MessageType::WARNING, "message": message });
            self.notify_now(lsp_server::Notification::new("window/showMessage".into(), params));
        }
        if !std::ptr::eq(cfg, last) {
            self.silenced.clear();
        }
        Settings { cfg, profile: None, reads, faults }
    }

    /// Equal settings are one value, so runs compare them by address.
    pub(super) fn settled_on(&mut self, mut cfg: Config) -> &'static Config {
        cfg.record_arguments = true;
        let text = serde_json::to_string(&cfg).unwrap_or_default();
        self.configs.entry(text).or_insert_with(|| Box::leak(Box::new(cfg)))
    }

    pub(super) fn searched(&self, path: &Path) -> PathBuf {
        match crate::project::paths::within(&self.root, path) {
            true => self.root.clone(),
            false => crate::project::paths::dir_of(path),
        }
    }

    pub(super) fn survey(&mut self, dir: PathBuf) {
        if !self.around.contains_key(&dir) {
            let around = Around::of(&dir, self.cfg);
            self.around.insert(dir, around);
        }
    }

    /// The installation is asked only when `idle`, as a tree without an `ls-R` costs a look per folder.
    pub(super) fn look(&mut self, idle: bool) {
        self.unlooked = false;
        let clock = std::time::Instant::now();
        self.looked = clock;
        let trees = idle && self.trees_due.is_none_or(|at| clock >= at);
        let mut installed: Vec<(crate::caches::distribution::Installation, bool)> = Vec::new();
        if !self.own.holds() {
            self.own = self.read_settings(None, self.cfg);
            self.cfg = self.own.cfg;
        }
        let mut stale: HashSet<PathBuf> = HashSet::new();
        let runs: Vec<(PathBuf, PathBuf, &'static Config)> = (self.runs.iter())
            .map(|(key, run)| (key.clone(), run.analysis.file_name(run.analysis.main_file).into(), run.cfg))
            .collect();
        for (key, root, cfg) in runs {
            let source = overlay::peek(&root).unwrap_or_default();
            let run = &self.runs[&key];
            let holds = run.outside.as_ref().is_none_or(|o| o.iter().all(Read::holds));
            let installation = &run.analysis.distribution.installation;
            let stands = !trees
                || installed.iter().find(|(i, _)| i == installation).map(|i| i.1).unwrap_or_else(|| {
                    installed.push((installation.clone(), installation.stands()));
                    installed.last().is_some_and(|i| i.1)
                });
            if !holds || !stands || !std::ptr::eq(self.settings_of(&root, &source), cfg) {
                stale.insert(key);
            }
        }
        if trees {
            self.trees_due = Some(std::time::Instant::now() + 100 * clock.elapsed());
        }
        let places: Vec<(super::Uri, Vec<PathBuf>, Option<PathBuf>, bool)> = (self.docs.iter())
            .filter_map(|(uri, doc)| {
                let analysis = doc.analysis.as_ref()?;
                let root = analysis.main_path();
                let dirs = vec![self.searched(&doc.path), crate::project::paths::dir_of(root)];
                Some((uri.clone(), dirs, Some(canonical(root)), !discovery::is_document(&doc.text)))
            })
            .collect();
        self.around.retain(|dir, _| places.iter().any(|(_, dirs, ..)| dirs.contains(dir)));
        let (mut moved, mut touched) = (HashSet::new(), HashSet::new());
        for dir in places.iter().flat_map(|(_, dirs, ..)| dirs).collect::<HashSet<_>>() {
            let Some(around) = self.around.get(dir) else {
                self.survey(dir.clone());
                continue;
            };
            let moves: Vec<&PathBuf> = around.marks.iter().filter(|(p, m)| !m.stands(p)).map(|(p, _)| p).collect();
            if moves.is_empty() {
                continue;
            }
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
                if let Some(root) = &root {
                    self.past.remove(root);
                }
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_the_build_writes_changes_nothing_a_run_stands_on() {
        let name = format!("../../target/scratch/around-{}", std::process::id());
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.tex"), "x\n").unwrap();
        let cfg = Config::default();
        let before = Around::of(&dir, &cfg).key;
        std::fs::write(dir.join("main.log"), "x\n").unwrap();
        assert_eq!(Around::of(&dir, &cfg).key, before);
        std::fs::write(dir.join("plot.png"), "x\n").unwrap();
        assert_ne!(Around::of(&dir, &cfg).key, before);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
