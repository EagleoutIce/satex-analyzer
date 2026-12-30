//! Phase and per-file timings.

use std::time::{Duration, Instant};

use crate::engine::tex::{FileId, Sym};

named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
    pub enum Phase {
        Discovery => "discovery",
        Format => "format",
        Document => "document",
        Hooks => "hooks",
        Lint => "lint",
        Fix => "fix",
    }
}

pub type Written = (u64, u32, String);

fn top<T, K: Ord>(items: impl Iterator<Item = T>, n: usize, key: impl FnMut(&T) -> K) -> Vec<T> {
    let mut out: Vec<T> = items.collect();
    out.sort_unstable_by_key(key);
    out.truncate(n);
    out
}

#[derive(Clone)]
struct Open {
    file: FileId,
    since: Instant,
    inside: Duration,
    /// The cache that served parts of it, and how long that took.
    served: Option<(std::path::PathBuf, Duration)>,
}

#[derive(Clone, Default)]
pub struct Timings {
    enabled: bool,
    phases: Vec<(Phase, Duration)>,
    open: Option<(Phase, Instant)>,
    files: Vec<(Duration, u64)>,
    stack: Vec<Open>,
    calls: crate::fixed::HashMap<Sym, u64>,
    site: Option<(FileId, u32)>,
    site_tokens: u64,
    sites: crate::fixed::HashMap<(FileId, u32), u64>,
    written: crate::fixed::HashMap<(FileId, u32), Written>,
    after: crate::fixed::Mutex<Vec<(Phase, Duration)>>,
    main_line: u32,
    main_lines: Vec<u64>,
    main_tokens: u64,
    main_since: u64,
    rules: crate::fixed::Mutex<crate::fixed::HashMap<&'static str, (Duration, usize)>>,
    made: crate::fixed::Mutex<crate::fixed::HashMap<&'static str, usize>>,
}

impl Timings {
    pub fn new(enabled: bool) -> Self {
        Self { enabled, ..Default::default() }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn start(&mut self, phase: Phase) {
        self.finish();
        self.open = Some((phase, Instant::now()));
    }

    pub fn finish(&mut self) {
        if let Some((phase, since)) = self.open.take() {
            self.phases.push((phase, since.elapsed()));
        }
    }

    pub fn restore(&mut self, phases: Vec<(Phase, Duration)>) {
        self.phases = phases;
    }

    pub fn after(&mut self, mut earlier: Timings) {
        earlier.finish();
        self.phases.splice(..0, earlier.phases);
    }

    pub fn enter_file(&mut self, file: FileId) {
        self.stack.push(Open { file, since: Instant::now(), inside: Duration::ZERO, served: None });
    }

    pub fn leave_file(&mut self) {
        let Some(Open { file, since, inside, served }) = self.stack.pop() else { return };
        let total = since.elapsed();
        if let Some(parent) = self.stack.last_mut() {
            parent.inside += total;
        }
        let own = total.saturating_sub(inside);
        self.file_slot(file).0 += own;
        if let Some((cache, took)) = served {
            crate::util::progress::package_ran(&cache, own.saturating_sub(took));
        }
    }

    /// A cache served a part of the file read now.
    pub fn served(&mut self, cache: &std::path::Path, took: Duration) {
        if let Some(open) = self.stack.last_mut() {
            open.served.get_or_insert_with(|| (cache.into(), Duration::ZERO)).1 += took;
        }
    }

    /// `of` ran beside this one and stands where the run goes on.
    pub fn leave_to(&mut self, of: &Timings) {
        while self.stack.len() > of.stack.len() {
            self.leave_file();
        }
    }

    fn file_slot(&mut self, file: FileId) -> &mut (Duration, u64) {
        let slot = file as usize;
        if self.files.len() <= slot {
            self.files.resize(slot + 1, (Duration::ZERO, 0));
        }
        &mut self.files[slot]
    }

    pub fn count_call(&mut self, sym: Sym) {
        *self.calls.entry(sym).or_default() += 1;
    }

    pub fn top_calls(&self, n: usize) -> Vec<(Sym, u64)> {
        top(self.calls.iter().map(|(&s, &c)| (s, c)), n, |&(s, c)| (std::cmp::Reverse(c), s))
    }

    pub fn at_site(&mut self, file: FileId, line: u32) {
        if let Some(site) = self.site
            && self.site_tokens > 0
        {
            *self.sites.entry(site).or_default() += std::mem::take(&mut self.site_tokens);
        }
        self.site = Some((file, line));
    }

    pub fn top_sites(&self, n: usize) -> Vec<((FileId, u32), u64)> {
        let mut sites = self.sites.clone();
        if let Some(site) = self.site {
            *sites.entry(site).or_default() += self.site_tokens;
        }
        top(sites.into_iter().filter(|&(_, c)| c > 0), n, |&(s, c)| (std::cmp::Reverse(c), s))
    }

    pub fn written_line(&mut self, site: (FileId, u32), steps: u64, text: &str) {
        let entry = self.written.entry(site).or_insert_with(|| (0, 0, text.chars().take(100).collect()));
        entry.0 += steps;
        entry.1 += 1;
    }

    pub fn top_written(&self, n: usize) -> Vec<((FileId, u32), Written)> {
        top(self.written.iter().map(|(&s, w)| (s, w.clone())), n, |(s, w)| (std::cmp::Reverse(w.0), *s))
    }

    pub fn at_main_line(&mut self, line: u32) {
        if line != self.main_line {
            let (old, n) = (self.main_line as usize, self.main_tokens - self.main_since);
            if old > 0 && n > 0 {
                if self.main_lines.len() <= old {
                    self.main_lines.resize(old + 1, 0);
                }
                self.main_lines[old] += n;
            }
            (self.main_line, self.main_since) = (line, self.main_tokens);
        }
    }

    #[inline]
    pub fn count_main_token(&mut self) {
        self.main_tokens += 1;
    }

    pub fn main_heat(&self) -> impl Iterator<Item = (u32, u64)> + '_ {
        let (line, open) = (self.main_line as usize, self.main_tokens - self.main_since);
        let len = self.main_lines.len().max(if line > 0 && open > 0 { line + 1 } else { 0 });
        (0..len).filter_map(move |i| {
            let n = self.main_lines.get(i).copied().unwrap_or(0) + if i == line && i > 0 { open } else { 0 };
            (n > 0).then_some((i as u32, n))
        })
    }

    pub fn rule(&self, code: &'static str, elapsed: Duration, found: usize) {
        crate::util::lock(&self.rules).insert(code, (elapsed, found));
    }

    pub fn made(&self, what: &'static str) {
        *crate::util::lock(&self.made).entry(what).or_default() += 1;
    }

    pub fn makes(&self) -> Vec<(&'static str, usize)> {
        let mut out: Vec<_> = crate::util::lock(&self.made).iter().map(|(w, n)| (*w, *n)).collect();
        out.sort_unstable();
        out
    }

    pub fn rules(&self) -> Vec<(&'static str, Duration, usize)> {
        let mut out: Vec<_> = crate::util::lock(&self.rules).iter().map(|(c, (t, n))| (*c, *t, *n)).collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        out
    }

    pub fn count_token(&mut self) {
        if self.site.is_some() {
            self.site_tokens += 1;
        }
        if let Some(file) = self.stack.last().map(|open| open.file) {
            self.file_slot(file).1 += 1;
        }
    }

    pub fn credit_tokens(&mut self, file: FileId, tokens: u64) {
        if !self.enabled || tokens == 0 {
            return;
        }
        self.file_slot(file).1 += tokens;
    }

    pub fn record(&self, phase: Phase, elapsed: Duration) {
        crate::util::lock(&self.after).push((phase, elapsed));
    }

    pub fn around<T>(&self, phase: Phase, work: impl FnOnce() -> T) -> T {
        let since = Instant::now();
        let out = work();
        self.record(phase, since.elapsed());
        out
    }

    pub fn phases(&self) -> Vec<(Phase, Duration)> {
        let mut out = self.phases.clone();
        {
            let after = crate::util::lock(&self.after);
            out.extend(after.iter().copied());
        }
        out
    }

    pub fn by_file(&self) -> Vec<(FileId, Duration, u64)> {
        let mut out: Vec<(FileId, Duration, u64)> = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, (time, tokens))| !time.is_zero() || *tokens > 0)
            .map(|(id, (time, tokens))| (id as FileId, *time, *tokens))
            .collect();
        out.sort_by_key(|(_, time, _)| std::cmp::Reverse(*time));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_are_clocked_without_counting_tokens() {
        let mut t = Timings::new(false);
        t.start(Phase::Document);
        t.finish();
        t.around(Phase::Lint, || ());
        assert_eq!(t.phases().iter().map(|p| p.0).collect::<Vec<_>>(), [Phase::Document, Phase::Lint]);
        assert!(!t.is_enabled());
    }
}
