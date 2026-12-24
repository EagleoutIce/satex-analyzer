//! Phase and per-file timings.

use std::time::{Duration, Instant};

use crate::engine::tex::{FileId, Sym};

named_enum! {
    /// One stage of a run. [`Timings::phases`] records how long each took.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
    pub enum Phase {
        Discovery => "discovery",
        Format => "format",
        Document => "document",
        Hooks => "hooks",
        /// Running the lint rules over the finished analysis.
        Lint => "lint",
        /// Applying quick-fixes and re-analyzing.
        Fix => "fix",
    }
}

/// Tokens, line count, and first line's text of a writing line's output.
pub type Written = (u64, u32, String);

/// The `n` items of least `key`, in its order.
fn top<T, K: Ord>(items: impl Iterator<Item = T>, n: usize, key: impl FnMut(&T) -> K) -> Vec<T> {
    let mut out: Vec<T> = items.collect();
    out.sort_unstable_by_key(key);
    out.truncate(n);
    out
}

/// Per-[`Phase`] totals, always clocked. Token counts per file, line and macro
/// only when enabled, as they slow every read.
#[derive(Clone, Default)]
pub struct Timings {
    enabled: bool,
    phases: Vec<(Phase, Duration)>,
    open: Option<(Phase, Instant)>,
    files: Vec<(Duration, u64)>,
    stack: Vec<(FileId, Instant, Duration)>,
    /// How often each macro was expanded: where a slow run loops.
    calls: crate::fixed::HashMap<Sym, u64>,
    /// Tokens per project line, packages' work included.
    site: Option<(FileId, u32)>,
    /// Tokens of `site` not yet in `sites`: a hash per token costs more than a count.
    site_tokens: u64,
    sites: crate::fixed::HashMap<(FileId, u32), u64>,
    /// Cost of each written line where it is read back, per writing line.
    written: crate::fixed::HashMap<(FileId, u32), Written>,
    /// Phases timed after the analysis, behind a lock: readers hold only `&self`.
    after: crate::fixed::Mutex<Vec<(Phase, Duration)>>,
    /// Always counted: tokens per main-file line (`main_line`, 0 before the first).
    main_line: u32,
    main_lines: Vec<u64>,
    /// Tokens read in all, and at the start of `main_line`. Folded into `main_lines` on change.
    main_tokens: u64,
    main_since: u64,
    /// Each lint rule's last run over this analysis: its time and findings.
    rules: crate::fixed::Mutex<crate::fixed::HashMap<&'static str, (Duration, usize)>>,
    /// How often each derivation the rules share was made over this analysis ([`Timings::made`]).
    made: crate::fixed::Mutex<crate::fixed::HashMap<&'static str, usize>>,
}

impl Timings {
    pub fn new(enabled: bool) -> Self {
        Self { enabled, ..Default::default() }
    }

    /// Whether tokens are counted. The fast paths step aside then, so benchmarks must not enable it.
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

    /// The phases of a stored run, which this one reports in place of its own.
    pub fn restore(&mut self, phases: Vec<(Phase, Duration)>) {
        self.phases = phases;
    }

    /// Puts the phases of the run this one started over from first.
    pub fn after(&mut self, mut earlier: Timings) {
        earlier.finish();
        self.phases.splice(..0, earlier.phases);
    }

    // always on: two clock reads per file
    pub fn enter_file(&mut self, file: FileId) {
        self.stack.push((file, Instant::now(), Duration::ZERO));
    }

    pub fn leave_file(&mut self) {
        let Some((file, since, children)) = self.stack.pop() else { return };
        let total = since.elapsed();
        if let Some(parent) = self.stack.last_mut() {
            parent.2 += total;
        }
        self.file_slot(file).0 += total.saturating_sub(children);
    }

    /// `file`'s (time, tokens), made where missing.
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

    /// The `n` macros expanded most often, most first.
    pub fn top_calls(&self, n: usize) -> Vec<(Sym, u64)> {
        top(self.calls.iter().map(|(&s, &c)| (s, c)), n, |&(s, c)| (std::cmp::Reverse(c), s))
    }

    /// The project file's line read last: the tokens read next are its cost.
    pub fn at_site(&mut self, file: FileId, line: u32) {
        if let Some(site) = self.site
            && self.site_tokens > 0
        {
            *self.sites.entry(site).or_default() += std::mem::take(&mut self.site_tokens);
        }
        self.site = Some((file, line));
    }

    /// The `n` costliest project lines, most first.
    pub fn top_sites(&self, n: usize) -> Vec<((FileId, u32), u64)> {
        let mut sites = self.sites.clone();
        if let Some(site) = self.site {
            *sites.entry(site).or_default() += self.site_tokens;
        }
        top(sites.into_iter().filter(|&(_, c)| c > 0), n, |&(s, c)| (std::cmp::Reverse(c), s))
    }

    /// A line `site` wrote, run where it is read back, took `steps`.
    pub fn written_line(&mut self, site: (FileId, u32), steps: u64, text: &str) {
        let entry = self.written.entry(site).or_insert_with(|| (0, 0, text.chars().take(100).collect()));
        entry.0 += steps;
        entry.1 += 1;
    }

    /// The `n` writing lines whose written lines cost most, most first.
    pub fn top_written(&self, n: usize) -> Vec<((FileId, u32), Written)> {
        top(self.written.iter().map(|(&s, w)| (s, w.clone())), n, |(s, w)| (std::cmp::Reverse(w.0), *s))
    }

    /// The main file's line read last: the tokens read next are its heat.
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

    /// The main file's lines that read tokens: (line, tokens).
    pub fn main_heat(&self) -> impl Iterator<Item = (u32, u64)> + '_ {
        let (line, open) = (self.main_line as usize, self.main_tokens - self.main_since);
        let len = self.main_lines.len().max(if line > 0 && open > 0 { line + 1 } else { 0 });
        (0..len).filter_map(move |i| {
            let n = self.main_lines.get(i).copied().unwrap_or(0) + if i == line && i > 0 { open } else { 0 };
            (n > 0).then_some((i as u32, n))
        })
    }

    /// A lint rule ran over this analysis in `elapsed`, finding `found`.
    pub fn rule(&self, code: &'static str, elapsed: Duration, found: usize) {
        if let Ok(mut rules) = self.rules.lock() {
            rules.insert(code, (elapsed, found));
        }
    }

    /// `what`, read off the whole run for the rules (the tables, a command's kin), was made once more.
    pub fn made(&self, what: &'static str) {
        if let Ok(mut made) = self.made.lock() {
            *made.entry(what).or_default() += 1;
        }
    }

    /// How often each derivation was made, by name.
    pub fn makes(&self) -> Vec<(&'static str, usize)> {
        let mut out: Vec<_> = self.made.lock().map(|m| m.iter().map(|(w, n)| (*w, *n)).collect()).unwrap_or_default();
        out.sort_unstable();
        out
    }

    /// The rules' last runs, slowest first.
    pub fn rules(&self) -> Vec<(&'static str, Duration, usize)> {
        let mut out: Vec<_> =
            self.rules.lock().map(|r| r.iter().map(|(c, (t, n))| (*c, *t, *n)).collect()).unwrap_or_default();
        out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        out
    }

    pub fn count_token(&mut self) {
        if self.site.is_some() {
            self.site_tokens += 1;
        }
        if let Some(&(file, _, _)) = self.stack.last() {
            self.file_slot(file).1 += 1;
        }
    }

    /// Credits the tokens a replayed package-cache segment stands for, which
    /// [`Self::count_token`] never saw.
    pub fn credit_tokens(&mut self, file: FileId, tokens: u64) {
        if !self.enabled || tokens == 0 {
            return;
        }
        self.file_slot(file).1 += tokens;
    }

    /// Time a phase that runs after the analysis: the linter, the fixes.
    pub fn record(&self, phase: Phase, elapsed: Duration) {
        if let Ok(mut after) = self.after.lock() {
            after.push((phase, elapsed));
        }
    }

    /// Run `work`, timing it as `phase`.
    pub fn around<T>(&self, phase: Phase, work: impl FnOnce() -> T) -> T {
        let since = Instant::now();
        let out = work();
        self.record(phase, since.elapsed());
        out
    }

    pub fn phases(&self) -> Vec<(Phase, Duration)> {
        let mut out = self.phases.clone();
        if let Ok(after) = self.after.lock() {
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

    /// `--stats-json` reports phases for the benchmarks. It once also counted tokens, which leave the
    /// fast paths, so the published times came from a slower satex.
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
