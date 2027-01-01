//! Quick-fix application for `satex lint --fix` and `--diff`.
//! Fixes apply in memory and the document is re-analyzed until none is left,
//! since one fix can enable another.

use crate::analysis::facts::Code;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use serde_json::Value as Json;

use crate::analysis::machine::{Analysis, BuildPending, Checkpoints, Machine};
use crate::linter::fix::{Applicability, Edit, Pos};
use crate::project::config::Config;
use crate::queries::query::Record;

pub const MAX_ROUNDS: usize = 8;
const MAX_UNDONE: usize = 16;

pub const CHANGED: &str = "the page would read otherwise";

#[derive(Clone)]
struct Planned {
    rank: u8,
    code: String,
    place: String,
    edits: Vec<Edit>,
    safe: bool,
    site: Site,
}

type Site = (String, String, String, Pos);

fn site(record: &Record) -> Site {
    let field = |k: &str| record.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
    let message = field("message").chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
    let number = |k: &str| record.get(k).and_then(Json::as_u64).unwrap_or_default() as u32;
    (field("code"), message, field("path"), Pos::new(number("line"), number("col")))
}

fn place(record: &Record) -> String {
    let text = |key: &str| record.get(key).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string));
    format!(
        "{}:{}:{}",
        text("file").unwrap_or_default(),
        text("line").unwrap_or_default(),
        text("col").unwrap_or_default()
    )
}

pub fn applicable(record: &Record, unsafe_fixes: bool) -> bool {
    match record.get("applicability").and_then(Json::as_str).and_then(Applicability::parse) {
        Some(Applicability::Safe) => true,
        Some(Applicability::Unsafe) => unsafe_fixes,
        None => false,
    }
}

fn planned(records: &[Record], unsafe_fixes: bool) -> Vec<Planned> {
    let mut out: Vec<Planned> = records
        .iter()
        .filter(|record| applicable(record, unsafe_fixes))
        .filter_map(|record| {
            let edits: Option<Vec<Edit>> = record.get("edits")?.as_array()?.iter().map(Edit::from_json).collect();
            let field = |k: &str| record.get(k).and_then(Json::as_str);
            let rank = match field("severity") {
                Some("error") => 0,
                Some("warning") if field("category") == Some("correctness") => 1,
                Some("warning") => 2,
                _ => 3,
            };
            Some(Planned {
                rank,
                code: record.get("code").and_then(Json::as_str).unwrap_or_default().to_string(),
                place: place(record),
                edits: edits.filter(|edits| !edits.is_empty())?,
                safe: applicable(record, false),
                site: site(record),
            })
        })
        .collect();
    out.sort_by(|a, b| {
        let key = |p: &Planned| (p.rank, p.edits[0].path.clone(), p.edits[0].start, p.edits[0].end, p.code.clone());
        key(a).cmp(&key(b))
    });
    out
}

#[derive(Clone)]
pub struct Skipped {
    pub code: String,
    pub place: String,
    pub why: String,
}

fn overlaps(a: &Edit, b: &Edit) -> bool {
    let same_insertion = a.start == a.end && a == b;
    a.path == b.path && ((a.start < b.end && b.start < a.end) || same_insertion)
}

fn meet(a: &Edit, b: &Edit) -> bool {
    let cuts = |e: &Edit| e.start < e.end && e.replacement.is_empty();
    a.path == b.path && cuts(a) && cuts(b) && (a.end == b.start || b.end == a.start)
}

/// Sorted so that the result does not depend on rule order.
fn apply_round(texts: &mut BTreeMap<String, String>, fixes: Vec<Planned>, skipped: &mut Vec<Skipped>) -> Vec<Planned> {
    let mut taken: Vec<(Edit, String)> = Vec::new();
    let mut applied = Vec::new();
    for fix in fixes {
        for edit in &fix.edits {
            if !texts.contains_key(&edit.path)
                && let Ok(text) = crate::project::overlay::read_to_string(Path::new(&edit.path))
            {
                texts.insert(edit.path.clone(), text);
            }
        }
        let valid = fix.edits.iter().all(|edit| {
            texts.get(&edit.path).is_some_and(|body| {
                let text = crate::project::overlay::text_of(Path::new(&edit.path), body.clone());
                match (text.offset(edit.start), text.offset(edit.end)) {
                    (Some(a), Some(b)) => a <= b,
                    _ => false,
                }
            })
        });
        if !valid {
            continue;
        }
        let stale = fix.edits.iter().any(|edit| {
            let text = |body: &String| crate::project::overlay::text_of(Path::new(&edit.path), body.clone());
            texts.get(&edit.path).is_some_and(|body| !edit.fits(&text(body)))
        });
        if stale {
            let why = "the file does not hold the text the fix was made for".to_string();
            skipped.push(Skipped { code: fix.code, place: fix.place, why });
            continue;
        }
        let clash = fix.edits.iter().enumerate().find_map(|(i, edit)| {
            let inner = fix.edits[..i].iter().any(|other| overlaps(edit, other));
            let outer =
                taken.iter().find(|(other, _)| overlaps(edit, other) || meet(edit, other)).map(|(_, by)| by.clone());
            outer.or_else(|| inner.then(|| format!("{} at {}", fix.code, fix.place)))
        });
        if let Some(by) = clash {
            let why = format!("overlaps {by} and was left for the next round");
            skipped.push(Skipped { code: fix.code, place: fix.place, why });
            continue;
        }
        let owner = format!("{} at {}", fix.code, fix.place);
        taken.extend(fix.edits.iter().map(|edit| (edit.clone(), owner.clone())));
        applied.push(fix);
    }
    let mut by_file: BTreeMap<String, Vec<(usize, Edit)>> = BTreeMap::new();
    for (index, (edit, _)) in taken.into_iter().enumerate() {
        by_file.entry(edit.path.clone()).or_default().push((index, edit));
    }
    for (path, mut edits) in by_file {
        let Some(body) = texts.get_mut(&path) else { continue };
        let text = crate::project::overlay::text_of(Path::new(&path), std::mem::take(body));
        // Backwards, so every offset still holds. At one place the replaced
        // range goes first, insertions before it, the first fix's first.
        edits.sort_by(|(i, a), (j, b)| (b.start, b.end, j).cmp(&(a.start, a.end, i)));
        let mut result = text.body().to_string();
        for (_, edit) in edits {
            let (Some(start), Some(end)) = (text.offset(edit.start), text.offset(edit.end)) else { continue };
            result.replace_range(start..end, &edit.replacement);
        }
        *body = result;
    }
    applied
}

#[derive(Clone)]
pub struct Reading {
    pub found: Vec<Record>,
    pub page: String,
    pub ends: bool,
    pub left: BuildPending,
}

pub fn read(analysis: &Analysis) -> Reading {
    reading(analysis, crate::linter::lint(analysis))
}

pub fn reading(analysis: &Analysis, found: Vec<Record>) -> Reading {
    let text = &analysis.facts.text;
    let (taken, mut pars) = (text.taken(), text.pars.iter().peekable());
    let taken: crate::fixed::HashSet<u32> = taken.into_iter().collect();
    let mut page = String::new();
    for (i, c) in (0u32..).zip(text.chars.chars()) {
        if std::iter::from_fn(|| pars.next_if(|end| **end <= i)).count() > 0 && !page.is_empty() {
            page.truncate(page.trim_end().len());
            page.push('\n');
        }
        if c != ' ' || !taken.contains(&i) && !page.is_empty() && !page.ends_with([' ', '\n']) {
            page.push(c);
        }
    }
    page.truncate(page.trim_end().len());
    let ends = analysis.coverage().ended() && !analysis.facts.diagnostics.iter().any(|d| d.code == Code::MissingEnd);
    let files = if analysis.starts_anew() { Vec::new() } else { analysis.build_files.clone() };
    let runs = (*analysis.written_runs).clone();
    Reading { found, page, ends, left: BuildPending { files, runs, ..Default::default() } }
}

/// All runs since `started` share one `limits.seconds`: `None` once spent.
fn analyze(
    main: &str,
    states: &mut Checkpoints<'_>,
    texts: &BTreeMap<String, String>,
    started: Instant,
) -> Option<Reading> {
    let cfg = states.cfg();
    let seconds = cfg.limits.seconds;
    let spent = move || seconds > 0 && started.elapsed().as_secs() >= seconds;
    if spent() {
        return None;
    }
    for (path, text) in texts {
        crate::project::overlay::set(Path::new(path), text.clone());
    }
    let main = Path::new(main);
    let source = crate::project::overlay::read_to_string(main).ok()?;
    let (found, cut) = crate::analysis::probe::cancellable(Box::new(spent), || {
        read(&match crate::plugins::discovery::is_document(&source) {
            true => Machine::build(states, &source, main, cfg, false),
            false => Machine::analyze(&source, Some(main), cfg),
        })
    });
    (!cut).then_some(found)
}

fn new_errors(before: &[Record], after: &[Record]) -> bool {
    let key = |r: &Record| {
        let field = |k: &str| r.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
        matches!(field("severity").as_str(), "error" | "warning").then(|| (field("code"), field("message")))
    };
    let old: std::collections::BTreeSet<_> = before.iter().filter_map(key).collect();
    after.iter().filter_map(key).any(|k| !old.contains(&k))
}

fn errors(records: &[Record]) -> usize {
    records.iter().filter(|r| r.get("severity").and_then(Json::as_str) == Some("error")).count()
}

fn moved(
    fixes: &[Planned],
    path: &str,
    at: Pos,
    [old, new]: [&BTreeMap<String, String>; 2],
) -> std::ops::RangeInclusive<Pos> {
    let (Some(old), Some(new)) = (old.get(path), new.get(path)) else { return at..=at };
    let of = |body: &String| crate::project::overlay::text_of(Path::new(path), body.clone());
    let (old, new) = (of(old), of(new));
    let Some(place) = old.offset(at) else { return at..=at };
    let (mut from, mut to) = (place, place);
    for edit in fixes.iter().flat_map(|f| &f.edits).filter(|e| e.path == path) {
        let (Some(a), Some(b)) = (old.offset(edit.start), old.offset(edit.end)) else { continue };
        let written = edit.replacement.len();
        match (a, b) {
            _ if a > place => {}
            _ if a == place && b == place => to += written,
            _ if b <= place => (from, to) = (from + written + a - b, to + written + a - b),
            _ => (from, to) = (from + a - place, to + a + written - place),
        }
    }
    new.pos(from)..=new.pos(to)
}

fn swapped(before: &[Record], after: &[Record], fix: &Planned, texts: [&BTreeMap<String, String>; 2]) -> Vec<Site> {
    let place = moved(std::slice::from_ref(fix), &fix.site.2, fix.site.3, texts);
    let error = |r: &&Record| r.get("severity").and_then(Json::as_str) == Some("error");
    let old: std::collections::BTreeSet<_> = before.iter().filter(error).map(site).map(|s| (s.0, s.1)).collect();
    let here = |s: &Site| s.2 == fix.site.2 && place.contains(&s.3) && !old.contains(&(s.0.clone(), s.1.clone()));
    after.iter().filter(error).map(site).filter(here).collect()
}

fn outlived(after: &[Record], fixes: &[Planned], texts: [&BTreeMap<String, String>; 2]) -> Vec<bool> {
    let after: Vec<Site> = after.iter().map(site).collect();
    let stands = |fix: &Planned| {
        let (code, message, path, at) = &fix.site;
        let place = moved(fixes, path, *at, texts);
        let wrote = |s: &Site| {
            let edits = fix.edits.iter().filter(|e| e.path == s.2 && e.start < e.end && !e.replacement.is_empty());
            edits.map(|e| moved(fixes, &s.2, e.start, texts)).any(|r| r.contains(&s.3) && s.3 != *r.end())
        };
        let same = |s: &Site| &s.1 == message && &s.2 == path && place.contains(&s.3);
        after.iter().any(|s| &s.0 == code && (same(s) || wrote(s)))
    };
    fixes.iter().map(stands).collect()
}

type Identity = (String, Vec<(String, String, String)>);

fn identity(fix: &Planned, texts: &BTreeMap<String, String>) -> Identity {
    let line = |e: &Edit| texts.get(&e.path).and_then(|t| t.lines().nth(e.start.line.max(1) as usize - 1));
    let edits = fix.edits.iter();
    let edits = edits.map(|e| (e.path.clone(), e.replacement.clone(), line(e).unwrap_or_default().to_string()));
    (fix.code.clone(), edits.collect())
}

pub struct Outcome {
    pub changed: BTreeMap<String, (String, String)>,
    pub applied: usize,
    pub rounds: usize,
    pub skipped: Vec<Skipped>,
    pub remaining: Vec<Record>,
    pub open: [usize; 2],
}

#[derive(Clone)]
struct State {
    texts: BTreeMap<String, String>,
    found: Vec<Record>,
    page: String,
    ends: bool,
    applied: usize,
    rounds: usize,
    skipped: Vec<Skipped>,
    refused: BTreeMap<Identity, (usize, String)>,
}

impl State {
    fn refuse(&mut self, fix: Planned, harm: &Harm) {
        self.refused.insert(identity(&fix, &self.texts), (self.applied, fix.place.clone()));
        let why = match harm {
            Harm::End => "was undone: TeX would no longer reach the document's end".to_string(),
            Harm::Errors(n) => format!("was undone: {} more", crate::util::plural(*n, "error")),
            Harm::Swapped => "was undone: another error takes its finding's place".to_string(),
            Harm::Page => format!("was undone: {CHANGED}"),
            Harm::Stays => "was undone: its finding stays".to_string(),
        };
        self.skipped.push(Skipped { code: fix.code, place: fix.place, why });
    }

    /// Take back in what was left out before the last fix was applied: it failed on another text (one of two equal loads
    /// is unused, and deleting it left the other). Whether there was any.
    fn reconsider(&mut self) -> bool {
        let applied = self.applied;
        let (old, kept) = std::mem::take(&mut self.refused).into_iter().partition(|(_, (at, _))| *at < applied);
        self.refused = kept;
        let old: BTreeMap<Identity, (usize, String)> = old;
        self.skipped.retain(|s| !old.iter().any(|((code, _), (_, place))| (code, place) == (&s.code, &s.place)));
        !old.is_empty()
    }

    fn roll_back(&mut self, trial: Trial, originals: &BTreeMap<String, String>) {
        let Trial { mut before, fix, .. } = trial;
        for (path, text) in originals {
            before.texts.entry(path.clone()).or_insert_with(|| text.clone());
        }
        let harm = match errors(&self.found).saturating_sub(errors(&before.found)) {
            0 => Harm::Swapped,
            n => Harm::Errors(n),
        };
        before.refuse(fix, &harm);
        *self = before;
    }
}

enum Harm {
    End,
    Errors(usize),
    Swapped,
    Page,
    Stays,
}

struct Trial {
    before: State,
    fix: Planned,
    swapped: Vec<Site>,
}

impl Trial {
    fn open(&self, now: &State) -> bool {
        let left = || now.found.iter().map(site).any(|s| self.swapped.iter().any(|w| (&w.0, &w.1) == (&s.0, &s.1)));
        errors(&now.found) > errors(&self.before.found) || !self.swapped.is_empty() && left()
    }
}

/// A round stands only if each fix removed its finding, adds no errors, still reaches the end and, for safe fixes
/// alone, leaves the pages' text. An error's fix may stand on trial, as one error can hide others.
pub fn fixpoint(
    main: &str,
    cfg: &Config,
    Reading { found, page, ends, left }: Reading,
    select: &dyn Fn(&Record) -> bool,
    unsafe_fixes: bool,
) -> Outcome {
    let mut now = State {
        texts: BTreeMap::new(),
        found,
        page,
        ends,
        applied: 0,
        rounds: 0,
        skipped: Vec::new(),
        refused: Default::default(),
    };
    let mut originals: BTreeMap<String, String> = BTreeMap::new();
    let mut states = Checkpoints::new(cfg);
    let pending = |left: BuildPending| Some((None, left)).filter(|(_, left)| !left.files.is_empty());
    states.pending = pending(left);
    let (mut undone, started) = (0, Instant::now());
    let mut trial: Option<Trial> = None;
    let open =
        |found: &[Record], all: bool| planned(&found.iter().filter(|r| select(r)).cloned().collect::<Vec<_>>(), all);
    'rounds: while now.rounds < MAX_ROUNDS && undone < MAX_UNDONE {
        let mut fixes = open(&now.found, unsafe_fixes);
        for edit in fixes.iter().flat_map(|fix| &fix.edits) {
            if !originals.contains_key(&edit.path)
                && let Ok(text) = crate::project::overlay::read_to_string(Path::new(&edit.path))
            {
                originals.insert(edit.path.clone(), text.clone());
                now.texts.insert(edit.path.clone(), text);
            }
        }
        fixes.retain(|fix| !now.refused.contains_key(&identity(fix, &now.texts)));
        if fixes.is_empty() {
            let Some(failed) = trial.take() else {
                if now.reconsider() {
                    continue;
                }
                break;
            };
            now.roll_back(failed, &originals);
            undone += 1;
            continue;
        }
        now.rounds += 1;
        let before = now.texts.clone();
        loop {
            let mut put_off = Vec::new();
            let mut done = apply_round(&mut now.texts, std::mem::take(&mut fixes), &mut put_off);
            if done.is_empty() || now.texts == before {
                break 'rounds;
            }
            let Some(Reading { found: next, page, ends, left }) = analyze(main, &mut states, &now.texts, started)
            else {
                now.texts = before;
                break 'rounds;
            };
            states.pending = pending(left);
            let stays = outlived(&next, &done, [&before, &now.texts]);
            let more = errors(&next).saturating_sub(errors(&now.found));
            let alone = done.len() == 1;
            let swapped = if alone { swapped(&now.found, &next, &done[0], [&before, &now.texts]) } else { Vec::new() };
            let uncovers = (more > 0 || !swapped.is_empty()) && alone && done[0].rank == 0 && trial.is_none();
            let reads = page == now.page || !done.iter().all(|fix| fix.safe);
            let lost = now.ends && !ends;
            let clean = more == 0 && swapped.is_empty() && (alone || !new_errors(&now.found, &next));
            if !stays.contains(&true) && reads && !lost && (uncovers || clean) {
                if uncovers {
                    let start = State { texts: before, ..now.clone() };
                    trial = Some(Trial { before: start, fix: done[0].clone(), swapped });
                }
                now.applied += done.len();
                now.skipped.append(&mut put_off);
                (now.found, now.page, now.ends) = (next, page, ends);
                trial = trial.filter(|t| t.open(&now));
                break;
            }
            now.texts = before.clone();
            undone += 1;
            let mut stays = stays.into_iter();
            let (out, kept): (Vec<Planned>, Vec<Planned>) =
                done.drain(..).partition(|_| stays.next() == Some(true) && more == 0 || alone);
            let refuse = !out.is_empty();
            let harm = match more {
                _ if !alone => Harm::Stays,
                _ if lost => Harm::End,
                0 if !swapped.is_empty() => Harm::Swapped,
                0 if !reads => Harm::Page,
                0 => Harm::Stays,
                n => Harm::Errors(n),
            };
            for fix in out {
                now.refuse(fix, &harm);
            }
            fixes = kept;
            if !refuse {
                fixes.truncate(fixes.len() / 2);
            }
            if undone == MAX_UNDONE {
                break 'rounds;
            }
            if fixes.is_empty() {
                break;
            }
        }
    }
    if let Some(failed) = trial {
        now.roll_back(failed, &originals);
    }
    crate::project::overlay::clear();
    let State { texts, found, applied, rounds, skipped, refused, .. } = now;
    let open = [false, true]
        .map(|all| open(&found, all).iter().filter(|f| !refused.contains_key(&identity(f, &texts))).count());
    let changed = texts
        .into_iter()
        .filter_map(|(path, text)| {
            let original = originals.remove(&path)?;
            (original != text).then_some((path, (original, text)))
        })
        .collect();
    let remaining = found.into_iter().filter(|r| select(r)).collect();
    Outcome { changed, applied, rounds, skipped, remaining, open }
}

/// Write the fixed files: the project's, never the installation's (see
/// [`crate::linter::fix::editable`]).
pub fn write(outcome: &Outcome) -> Result<(), String> {
    for (path, (_, text)) in &outcome.changed {
        crate::project::overlay::write(std::path::Path::new(path), text).map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(())
}

const CONTEXT: usize = 3;
const MAX_TABLE: usize = 1 << 24;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Same,
    Delete,
    Insert,
}

fn script(a: &[&str], b: &[&str]) -> Vec<Op> {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..].iter().rev().zip(b[prefix..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (a_mid, b_mid) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let (m, n) = (a_mid.len(), b_mid.len());
    let mut ops = vec![Op::Same; prefix];
    if (m + 1) * (n + 1) > MAX_TABLE {
        ops.extend(std::iter::repeat_n(Op::Delete, m));
        ops.extend(std::iter::repeat_n(Op::Insert, n));
    } else {
        let width = n + 1;
        let mut table = vec![0u32; (m + 1) * width];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                table[i * width + j] = if a_mid[i] == b_mid[j] {
                    table[(i + 1) * width + j + 1] + 1
                } else {
                    table[(i + 1) * width + j].max(table[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < m || j < n {
            if i < m && j < n && a_mid[i] == b_mid[j] {
                ops.push(Op::Same);
                i += 1;
                j += 1;
            } else if j == n || (i < m && table[(i + 1) * width + j] >= table[i * width + j + 1]) {
                ops.push(Op::Delete);
                i += 1;
            } else {
                ops.push(Op::Insert);
                j += 1;
            }
        }
    }
    ops.extend(std::iter::repeat_n(Op::Same, suffix));
    ops
}

fn push_line(out: &mut String, sign: char, line: &str) {
    out.push(sign);
    out.push_str(line);
    if !line.ends_with('\n') {
        out.push_str("\n\\ No newline at end of file\n");
    }
}

fn real(p: &Path) -> std::path::PathBuf {
    if let Ok(c) = p.canonicalize() {
        return c;
    }
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    for above in abs.ancestors().skip(1) {
        if let (Ok(c), Ok(rest)) = (above.canonicalize(), abs.strip_prefix(above)) {
            return c.join(rest);
        }
    }
    abs
}

fn git_name(path: &str, windows: bool) -> String {
    if !windows {
        return path.to_string();
    }
    let path = path.replace('\\', "/");
    path.strip_prefix("//?/").filter(|p| !p.starts_with("UNC/")).map_or(path.clone(), str::to_string)
}

pub fn unified(path: &str, old: &str, new: &str) -> String {
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let ops = script(&a, &b);
    // `patch` refuses a name with `..`, so names are resolved first.
    let file = real(Path::new(path));
    let here = std::env::current_dir().ok().and_then(|d| file.strip_prefix(real(&d)).ok().map(Path::to_path_buf));
    let shown = here
        .as_deref()
        .or(Some(&file))
        .and_then(Path::to_str)
        .map_or_else(|| path.to_string(), |p| git_name(p, cfg!(windows)));
    let shown = shown.trim_start_matches('/');
    let mut out = format!("--- a/{shown}\n+++ b/{shown}\n");
    let mut at_a = Vec::with_capacity(ops.len() + 1);
    let mut at_b = Vec::with_capacity(ops.len() + 1);
    let (mut i, mut j) = (0, 0);
    for op in &ops {
        at_a.push(i);
        at_b.push(j);
        match op {
            Op::Same => {
                i += 1;
                j += 1;
            }
            Op::Delete => i += 1,
            Op::Insert => j += 1,
        }
    }
    at_a.push(i);
    at_b.push(j);
    let changes: Vec<usize> = (0..ops.len()).filter(|k| ops[*k] != Op::Same).collect();
    let mut k = 0;
    while k < changes.len() {
        let start = changes[k].saturating_sub(CONTEXT);
        let mut last = changes[k];
        while k + 1 < changes.len() && changes[k + 1] <= last + 2 * CONTEXT + 1 {
            k += 1;
            last = changes[k];
        }
        let end = (last + 1 + CONTEXT).min(ops.len());
        let (a_len, b_len) = (at_a[end] - at_a[start], at_b[end] - at_b[start]);
        let first = |at: usize, len: usize| if len == 0 { at } else { at + 1 };
        out.push_str(&format!("@@ -{},{a_len} +{},{b_len} @@\n", first(at_a[start], a_len), first(at_b[start], b_len)));
        for index in start..end {
            match ops[index] {
                Op::Same => push_line(&mut out, ' ', a[at_a[index]]),
                Op::Delete => push_line(&mut out, '-', a[at_a[index]]),
                Op::Insert => push_line(&mut out, '+', b[at_b[index]]),
            }
        }
        k += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `limits.seconds` is what the user waits. Bug pinned: each round of `--fix` got the whole limit anew,
    /// so a document whose every run took minutes was not done after 45 at a limit of 10.
    #[test]
    fn the_rounds_share_one_time_limit() {
        let mut cfg = Config::default();
        cfg.limits.seconds = 5;
        let spent = Instant::now().checked_sub(std::time::Duration::from_secs(5)).unwrap();
        assert!(
            analyze("none.tex", &mut Checkpoints::new(&cfg), &BTreeMap::from([("none.tex".into(), "x".into())]), spent)
                .is_none()
        );
        crate::project::overlay::clear();
    }

    #[test]
    fn unified_diff_marks_the_changed_line() {
        let diff = unified("x.tex", "a\nb\nc\n", "a\nB\nc\n");
        assert_eq!(diff, "--- a/x.tex\n+++ b/x.tex\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n");
    }

    /// `git apply` and `patch -p1` read `a/⟨path⟩`, so an absolute path would
    /// give `a//home/…`. Paths below the working directory are named from there.
    #[test]
    fn unified_diff_names_a_file_as_git_does() {
        let here = std::env::current_dir().unwrap().join("x.tex");
        assert!(unified(here.to_str().unwrap(), "a\n", "b\n").starts_with("--- a/x.tex\n+++ b/x.tex\n"));
        #[cfg(unix)]
        assert!(unified("/elsewhere/x.tex", "a\n", "b\n").starts_with("--- a/elsewhere/x.tex\n"));
        assert_eq!(git_name(r"\\?\D:\elsewhere\x.tex", true), "D:/elsewhere/x.tex");
        assert_eq!(git_name(r"chap\c1.tex", true), "chap/c1.tex");
        assert_eq!(git_name(r"odd\name.tex", false), r"odd\name.tex");
        let dir = here.parent().unwrap();
        let detour = format!("{}/../{}/./Cargo.toml", dir.display(), dir.file_name().unwrap().display());
        assert!(unified(&detour, "a\n", "b\n").starts_with("--- a/Cargo.toml\n+++ b/Cargo.toml\n"), "{detour}");
    }

    #[test]
    fn unified_diff_of_a_deleted_line() {
        let diff = unified("x.tex", "a\nb\n", "a\n");
        assert_eq!(diff, "--- a/x.tex\n+++ b/x.tex\n@@ -1,2 +1,1 @@\n a\n-b\n");
    }

    #[test]
    fn a_fix_its_rule_would_write_over_again_leaves_its_finding() {
        let at = |col: u32| Pos::new(1, col);
        let edit = |from: u32, to: u32, text: &str| Edit {
            was: None,
            path: "virtual.tex".into(),
            start: at(from),
            end: at(to),
            replacement: text.into(),
        };
        let record = |message: &str, col: u32| {
            let r =
                serde_json::json!({"code": "rule", "message": message, "path": "virtual.tex", "line": 1, "col": col});
            r.as_object().unwrap().clone()
        };
        let text = |t: &str| BTreeMap::from([("virtual.tex".to_string(), t.to_string())]);
        let found = record("`ab` is wrong", 1);
        for (edit, new, after, stays) in [
            (edit(1, 3, "xyz"), "xyz cd", record("`xyz` is wrong", 1), true),
            (edit(1, 3, "xyz"), "xyz cd", record("`cd` is wrong", 5), false),
            (edit(1, 1, "x"), "xab cd", record("`b` is wrong", 2), false),
        ] {
            let fix = Planned {
                rank: 0,
                code: "rule".into(),
                place: "1".into(),
                edits: vec![edit],
                safe: false,
                site: site(&found),
            };
            assert_eq!(outlived(&[after], &[fix], [&text("ab cd"), &text(new)]), [stays], "{new}");
        }
    }

    #[test]
    fn overlapping_fixes_keep_the_first() {
        let edit = |start: u32, end: u32, text: &str| Edit {
            was: None,
            path: "virtual.tex".into(),
            start: Pos::new(1, start),
            end: Pos::new(1, end),
            replacement: text.into(),
        };
        let fix = |code: &str, edit| Planned {
            rank: 0,
            code: code.into(),
            place: "1".into(),
            edits: vec![edit],
            safe: true,
            site: (code.into(), String::new(), "virtual.tex".into(), Pos::new(1, 1)),
        };
        let mut texts = BTreeMap::from([("virtual.tex".to_string(), "abcdef\n".to_string())]);
        let fixes = vec![fix("one", edit(2, 4, "X")), fix("two", edit(3, 5, "Y")), fix("three", edit(5, 5, "+"))];
        let mut skipped = Vec::new();
        assert_eq!(apply_round(&mut texts, fixes, &mut skipped).len(), 2);
        assert_eq!(texts["virtual.tex"], "aXd+ef\n");
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].code, "two");
        let fixes = vec![fix("one", edit(1, 2, "")), fix("two", edit(2, 3, ""))];
        assert_eq!(apply_round(&mut texts, fixes, &mut Vec::new()).len(), 1);
    }
}
