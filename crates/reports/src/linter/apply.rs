//! Quick-fix application for `satex lint --fix` and `--diff`.
//! Fixes apply in memory and the document is re-analyzed until none is left,
//! since one fix can enable another.

use crate::analysis::facts::Code;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use serde_json::Value as Json;

use crate::analysis::machine::{Analysis, BuildPending, Checkpoints, Machine};
use crate::linter::fix::{Applicability, Edit, Pos, Text};
use crate::project::config::Config;
use crate::queries::query::Record;

/// Fix rounds at most. Fixes settle in two or three: a clashing option moved
/// to the first load leaves a duplicate load the next round deletes. The cap
/// stops fixes that undo each other.
pub const MAX_ROUNDS: usize = 8;
/// Rounds undone at most, each one analysis for nothing.
const MAX_UNDONE: usize = 16;

/// Why a safe fix was undone that [`read`] shows to change the page.
pub const CHANGED: &str = "the page would read otherwise";

/// One finding's fix, as its record carries it.
#[derive(Clone)]
struct Planned {
    /// Errors (0), then correctness warnings, then other warnings, then the rest: the gravest goes alone.
    rank: u8,
    code: String,
    place: String,
    edits: Vec<Edit>,
    /// It keeps what the page reads ([`Applicability::Safe`]).
    safe: bool,
    /// What tells its finding from others ([`site`]).
    site: Site,
}

/// A finding's rule, message (its numbers aside: they move), file and place.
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

/// The fixes a run may apply: safe ones, and unsafe ones when asked for.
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
    // The gravest first, so that a style fix never holds back a correctness fix its edits overlap.
    out.sort_by(|a, b| {
        let key = |p: &Planned| (p.rank, p.edits[0].path.clone(), p.edits[0].start, p.edits[0].end, p.code.clone());
        key(a).cmp(&key(b))
    });
    out
}

/// A fix left out: its edits overlap one applied before it, or applying it did not help.
#[derive(Clone)]
pub struct Skipped {
    pub code: String,
    pub place: String,
    pub why: String,
}

fn overlaps(a: &Edit, b: &Edit) -> bool {
    // Two insertions at one place both go in, in fix order. The same one twice is one too many.
    let same_insertion = a.start == a.end && a == b;
    a.path == b.path && ((a.start < b.end && b.start < a.end) || same_insertion)
}

/// Two deletions side by side: what each leaves was judged with the other's text still there (`\foo\/\/bar`).
fn meet(a: &Edit, b: &Edit) -> bool {
    let cuts = |e: &Edit| e.start < e.end && e.replacement.is_empty();
    a.path == b.path && cuts(a) && cuts(b) && (a.end == b.start || b.end == a.start)
}

/// Apply each fix whose edits overlap no earlier one, gravest first and then in order of where they
/// start, so the result does not depend on rule order. `texts` holds every touched file's current text.
/// Gives the fixes applied.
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
                let text = Text::new(body.clone());
                match (text.offset(edit.start), text.offset(edit.end)) {
                    (Some(a), Some(b)) => a <= b,
                    _ => false,
                }
            })
        });
        if !valid {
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
        let text = Text::new(std::mem::take(body));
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

/// What a run says of the document's text.
#[derive(Clone)]
pub struct Reading {
    pub found: Vec<Record>,
    /// What its pages read: the characters set, a line per paragraph, one space for several.
    pub page: String,
    /// TeX reaches the document's end.
    pub ends: bool,
    /// The files its build left: where the next build starts.
    pub left: BuildPending,
}

/// The [`Reading`] of `analysis`.
pub fn read(analysis: &Analysis) -> Reading {
    reading(analysis, crate::linter::lint(analysis))
}

/// [`read`] with the findings `found` of `analysis`.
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
    let (files, runs) = (analysis.build_files.clone(), (*analysis.written_runs).clone());
    Reading { found, page, ends, left: BuildPending { files, runs, ..Default::default() } }
}

/// [`read`] of the document with `texts` in place of the files, on from the last round's states. The runs since
/// `started` share one `limits.seconds`: `None` once it is spent.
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

/// Whether `after` holds an error or warning, by rule and message, that `before` lacks.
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

/// Where `at` of the file at `path` stands once `fixes` turned `old` into `new`: a range where one of them wrote there.
fn moved(
    fixes: &[Planned],
    path: &str,
    at: Pos,
    [old, new]: [&BTreeMap<String, String>; 2],
) -> std::ops::RangeInclusive<Pos> {
    let (Some(old), Some(new)) = (old.get(path), new.get(path)) else { return at..=at };
    let (old, new) = (Text::new(old.clone()), Text::new(new.clone()));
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

/// The errors of `after`, by rule and message, that stand where the finding of `fix`, the one fix made, stood, and
/// that `before` lacks: what it put in place of its finding.
fn swapped(before: &[Record], after: &[Record], fix: &Planned, texts: [&BTreeMap<String, String>; 2]) -> Vec<Site> {
    let place = moved(std::slice::from_ref(fix), &fix.site.2, fix.site.3, texts);
    let error = |r: &&Record| r.get("severity").and_then(Json::as_str) == Some("error");
    let old: std::collections::BTreeSet<_> = before.iter().filter(error).map(site).map(|s| (s.0, s.1)).collect();
    let here = |s: &Site| s.2 == fix.site.2 && place.contains(&s.3) && !old.contains(&(s.0.clone(), s.1.clone()));
    after.iter().filter(error).map(site).filter(here).collect()
}

/// Which of `fixes` left their finding standing: after them one of its kind is where it stood, or one of its rule in
/// what it wrote over other text (a name written over again and again).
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

/// What tells a fix undone once from others in later rounds: its rule, and each edit with the text of its line.
type Identity = (String, Vec<(String, String, String)>);

fn identity(fix: &Planned, texts: &BTreeMap<String, String>) -> Identity {
    let line = |e: &Edit| texts.get(&e.path).and_then(|t| t.lines().nth(e.start.line.max(1) as usize - 1));
    let edits = fix.edits.iter();
    let edits = edits.map(|e| (e.path.clone(), e.replacement.clone(), line(e).unwrap_or_default().to_string()));
    (fix.code.clone(), edits.collect())
}

/// What fixing the document came to.
pub struct Outcome {
    /// Every file changed, with its text before and after.
    pub changed: BTreeMap<String, (String, String)>,
    pub applied: usize,
    pub rounds: usize,
    pub skipped: Vec<Skipped>,
    /// The findings of the last analysis, of the fixed text.
    pub remaining: Vec<Record>,
    /// Safe fixes, and all, the rounds left unapplied, those undone aside.
    pub open: [usize; 2],
}

/// How far [`fixpoint`] has come.
#[derive(Clone)]
struct State {
    texts: BTreeMap<String, String>,
    /// All findings of `texts`.
    found: Vec<Record>,
    /// What its pages read ([`read`]).
    page: String,
    ends: bool,
    applied: usize,
    rounds: usize,
    skipped: Vec<Skipped>,
    /// The fixes left out, each with how many were applied before it and its place then.
    refused: BTreeMap<Identity, (usize, String)>,
}

impl State {
    /// Leave `fix` out from here on, for `harm`.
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

    /// Go back to where `trial` began, without its fix. A file first edited since keeps its original.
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

/// Why a fix is undone, the gravest first.
enum Harm {
    End,
    Errors(usize),
    Swapped,
    Page,
    Stays,
}

/// An error's fix that brought others.
struct Trial {
    before: State,
    fix: Planned,
    /// Those that took its finding's place ([`swapped`]).
    swapped: Vec<Site>,
}

impl Trial {
    /// Whether `now` still has what the fix brought.
    fn open(&self, now: &State) -> bool {
        let left = || now.found.iter().map(site).any(|s| self.swapped.iter().any(|w| (&w.0, &w.1) == (&s.0, &s.1)));
        errors(&now.found) > errors(&self.before.found) || !self.swapped.is_empty() && left()
    }
}

/// Fix and re-analyze until no fix applies, none changes anything, or
/// [`MAX_ROUNDS`] is reached. `main` is the document as the analysis names it, `read` what [`read`] gives of it.
/// `select` keeps those to fix.
///
/// A round stands only if each of its fixes removed its finding, the document has no more errors than before, still
/// reaches its end, and, with safe fixes alone, the pages read the same ([`read`]).
/// Else its text goes back and the fixes at fault are out, or, with none known, fewer of them go in together: each
/// holds for the text before the round, not for the others' results (one deletes a `\label` another's `\ref` names).
///
/// An error can hide others: the `$` TeX inserts before a `\sum` in text also covers a `\frac` after it. So an error's
/// fix that removed it stands on trial with more errors, or with another in its place, until later rounds remove them.
/// If they do not, everything since goes back with it.
///
/// The runs of all rounds together take `limits.seconds` at most, as the run before them did: past it the round being
/// tried goes back and the rest stays open.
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
            // With errors more, whose fault a finding left is stays open.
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

/// Context lines around a change, as `diff -u` prints them.
const CONTEXT: usize = 3;
/// Beyond this many cells (64 MiB of `u32`) the line diff replaces the changed region whole.
const MAX_TABLE: usize = 1 << 24;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Same,
    Delete,
    Insert,
}

/// Shortest line edit script, by the longest common subsequence after the
/// common prefix and suffix.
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

/// `path` as one form names it, whether it exists or not: canonical, else its nearest existing ancestor canonical
/// with the rest. A file not there yet and its directory then compare (Windows' `canonicalize` gives `\\?\D:\…`,
/// `absolute` gives `D:\…`: a file below the working directory was named by its whole path).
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

/// A path as git writes it in a diff: on Windows `/` between parts, without the verbatim prefix `\\?\` (elsewhere a
/// `\\` is part of a name).
fn git_name(path: &str, windows: bool) -> String {
    if !windows {
        return path.to_string();
    }
    let path = path.replace('\\', "/");
    path.strip_prefix("//?/").filter(|p| !p.starts_with("UNC/")).map_or(path.clone(), str::to_string)
}

/// `old` against `new` in unified format, as `diff -u` writes it.
pub fn unified(path: &str, old: &str, new: &str) -> String {
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let ops = script(&a, &b);
    // Named as git does: from the working directory, else as `git diff --no-index` names it.
    // The file itself, however it was reached (`../chap/c1.tex` from `chap`, `./x.tex`): `patch` refuses a name with `..`.
    let file = real(Path::new(path));
    let here = std::env::current_dir().ok().and_then(|d| file.strip_prefix(real(&d)).ok().map(Path::to_path_buf));
    let shown = here
        .as_deref()
        .or(Some(&file))
        .and_then(Path::to_str)
        .map_or_else(|| path.to_string(), |p| git_name(p, cfg!(windows)));
    let shown = shown.trim_start_matches('/');
    let mut out = format!("--- a/{shown}\n+++ b/{shown}\n");
    // Positions in `ops`, and the line of each file they start at.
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
        // outside it, the whole path, as `git diff --no-index` writes it (`a/D:/elsewhere/x.tex` on Windows)
        #[cfg(unix)]
        assert!(unified("/elsewhere/x.tex", "a\n", "b\n").starts_with("--- a/elsewhere/x.tex\n"));
        assert_eq!(git_name(r"\\?\D:\elsewhere\x.tex", true), "D:/elsewhere/x.tex");
        assert_eq!(git_name(r"chap\c1.tex", true), "chap/c1.tex");
        assert_eq!(git_name(r"odd\name.tex", false), r"odd\name.tex");
        // An existing file reached through a detour has the same name: `patch -p1` refuses one with `..`.
        let dir = here.parent().unwrap();
        let detour = format!("{}/../{}/./Cargo.toml", dir.display(), dir.file_name().unwrap().display());
        assert!(unified(&detour, "a\n", "b\n").starts_with("--- a/Cargo.toml\n+++ b/Cargo.toml\n"), "{detour}");
    }

    #[test]
    fn unified_diff_of_a_deleted_line() {
        let diff = unified("x.tex", "a\nb\n", "a\n");
        assert_eq!(diff, "--- a/x.tex\n+++ b/x.tex\n@@ -1,2 +1,1 @@\n a\n-b\n");
    }

    /// A fix whose rule finds fault again with the very words it wrote has not settled its finding, whatever
    /// the message says of them now. Pins a definer's new name written over the name it defines, eight rounds long.
    #[test]
    fn a_fix_its_rule_would_write_over_again_leaves_its_finding() {
        let at = |col: u32| Pos::new(1, col);
        let edit = |from: u32, to: u32, text: &str| Edit {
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
        // two deletions side by side wait for each other: the second is judged on the text the first leaves
        let fixes = vec![fix("one", edit(1, 2, "")), fix("two", edit(2, 3, ""))];
        assert_eq!(apply_round(&mut texts, fixes, &mut Vec::new()).len(), 1);
    }
}
