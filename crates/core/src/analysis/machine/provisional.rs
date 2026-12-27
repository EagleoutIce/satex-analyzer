//! Splicing the last run's rest after an edit. The exact splice and the provisional one
//! (the lax page model) both reuse it once the states meet.

use super::checkpoint::{Window, edited_lines, mentions};
use super::{Analysis, FormatInfo, Frame, Machine};
use std::rc::Rc;

impl Machine<'_> {
    /// [`super::RunHooks::provisional`]: the state equals `old`'s but for the page being built, so the
    /// last run's rest, spliced in, is what the lax page model shows. Its pages are not exact. Once per run, this run goes on exact.
    pub(super) fn lax_splice(&mut self, old: &Machine, reads: usize, at: u64) {
        if !self.checkpoints.on.as_mut().is_some_and(|t| t.prior.rest_holds(reads)) {
            return;
        }
        let Some(taking) = self.checkpoints.on.as_ref() else { return };
        let (Some((id, source, _)), Some(edit), Some(end)) =
            (&taking.provisional, &taking.prior.edit, &taking.prior.end)
        else {
            return;
        };
        if self.mode != crate::engine::mode::Modes::VERTICAL || self.differs_from(old, true).is_some() {
            return;
        }
        let Some(window) = edited_lines(
            &self.input,
            &old.input,
            &self.out.files,
            edit,
            taking.prior.window_in(&self.out.files, &old.out.files),
        ) else {
            return;
        };
        if self.before_window(window) {
            return;
        }
        let since = taking.since;
        let (mine, theirs) = (comparable_path(self, true, taking.parted), comparable_path(old, true, taking.parted));
        let traces =
            [&mine, &self.env.trace((since.0, since.1), &[]), &theirs, &old.env.trace((since.0, since.1), &[])];
        if mine != theirs || traces.iter().any(|t| mentions(t, window)) {
            return;
        }
        let (id, source, mut end) = (*id, source.clone(), (**end).clone());
        if splice_out(&self.out, &old.out, &mut end.out, Some(window), since.2, true).is_err()
            || splice_sites(&self.out, &old.out, &mut end.out, Some(window), (&end.scratch, at)).is_err()
            || splice_records(self, old, &mut end, Some(window)).is_err()
        {
            return;
        }
        // Where the rest's pages break, the lax model cannot know.
        for page in end.out.facts.text.pages.iter_mut().filter(|p| p.0 >= since.2) {
            page.2 = false;
        }
        (end.started, end.out.since) = (self.started, None);
        let Some((.., then)) = self.checkpoints.on.as_mut().and_then(|t| t.provisional.take()) else { return };
        then(end.conclude(id, &source));
    }
}

/// A machine's path state, as two runs differing by an edit before here are compared. Leaves out the
/// source position, the document mark and absolute call counts ([`super::calls::CallRec::alike_view`]). `lax` also leaves out the page.
pub(super) fn comparable_path(m: &Machine, lax: bool, since: Parted) -> String {
    format!("{:?}", comparable_state(m, lax, since))
}

/// The source read, groups opened and assignments made when two runs parted.
pub(super) type Parted = (u64, u64, u64);

/// [`comparable_path`] before it is written out. A loop is named by the source read when it began,
/// or by how long ago if it began since the runs parted (`since`).
pub(super) fn comparable_state(m: &Machine, lax: bool, since: Parted) -> super::PathState {
    let from = since.0;
    let mut p = super::PathState { source_progress: 0, doc_mark: 0, ..m.save_path() };
    let view = |r: &Rc<super::calls::CallRec>| Rc::new(r.alike_view(lax).ending_view(*m.natural.peek(), m.input.len()));
    p.call_recs = Rc::new(p.call_recs.iter().map(view).collect());
    let ago = |(at, by, read): super::LoopId| match read > from {
        true => (at, by, 1 << 63 | m.source_progress.saturating_sub(read)),
        false => (at, by, read),
    };
    p.loop_bounds = p.loop_bounds.iter().map(|(id, bound, (_, n))| (ago(id), bound, (0, n))).collect();
    p.summary_of = Rc::new(p.summary_of.iter().map(|&id| ago(id)).collect());
    // A token list holds the group and assignment count it was pushed at, likewise.
    let (groups, assigned) = (m.env.group_ids().0, m.env.assignments);
    for frame in p.input.0.iter_mut() {
        if let super::Frame::Tokens { at, .. } = frame
            && (at.1 > since.1 || at.2 > since.2)
        {
            let ago =
                |now: u64, then: u64, from: u64| if then > from { 1 << 63 | now.saturating_sub(then) } else { then };
            (at.1, at.2) = (ago(groups, at.1, since.1), ago(assigned, at.2, since.2));
        }
    }
    // `align_state` counts only inside an alignment cell (tex.web § 342). Outside one it is no state.
    if p.cell_base.is_none() {
        p.align_state = 0;
    }
    if lax {
        // Output routines fired so far, and the braces they read: the page builder's.
        p.pages = 0;
    }
    p
}

/// Serde's bytes of `t`, to compare values of any recorded type.
fn bytes<T: serde::Serialize + ?Sized>(t: &T) -> Option<Vec<u8>> {
    postcard::to_allocvec(t).ok()
}

/// Equal bytes. Only for values without hash maps, whose order differs between equal maps.
pub(super) fn same<T: serde::Serialize + ?Sized>(a: &T, b: &T) -> bool {
    matches!((bytes(a), bytes(b)), (Some(x), Some(y)) if x == y)
}

/// `end` becomes `new`'s rows, updated by what the last run changed after `at`, and the rows it added.
/// Rows are kept per index and a site's row is updated in place, so a row both runs hold differently must
/// lie on an edited line no token of which is left. Only differing rows are read and written.
fn rows<T: PartialEq + Clone, R: Rows<T>>(new: &R, at: &R, end: &mut R, edited: impl Fn(&T) -> bool) -> bool {
    rows_or(new, at, end, edited, |_| false, |_, _, _, _| None)
}

/// [`rows`], but a row `remade` by the rest is what `again` makes of it: of its index, this run's row, the last run's
/// then and at its end.
fn rows_or<T: PartialEq + Clone, R: Rows<T>>(
    new: &R,
    at: &R,
    end: &mut R,
    edited: impl Fn(&T) -> bool,
    remade: impl Fn(usize) -> bool,
    again: impl Fn(usize, &T, &T, &T) -> Option<T>,
) -> bool {
    if end.count() < at.count() {
        return false;
    }
    let differing = new.differing(at);
    // This run holds the rows the last one held here: the end's stand, none is copied.
    let Some(&first) = differing.first() else { return true };
    // The row this run holds at `i`, if the end may take it: the rest left the last run's alone.
    let mine = |i: usize, end: &dyn Fn(usize) -> Option<T>| match (new.row(i), at.row(i)) {
        (Some(mine), Some(was)) if mine == was => Some(end(i)),
        (Some(mine), Some(was)) if remade(i) => again(i, mine, was, &end(i)?).map(Some),
        (None, Some(_)) if remade(i) => None,
        (Some(mine), Some(was)) if end(i).as_ref() == Some(was) && edited(mine) && edited(was) => {
            Some(Some(mine.clone()))
        }
        (None, Some(was)) if end(i).as_ref() == Some(was) && edited(was) => Some(None),
        (Some(mine), None) if edited(mine) => Some(Some(mine.clone())),
        _ => None,
    };
    // No row came or went: each differing one is set where it stands.
    if new.count() == at.count() {
        let read = |i: usize| end.row(i).cloned();
        let Some(set) = differing.iter().map(|&i| mine(i, &read)).collect::<Option<Vec<_>>>() else { return false };
        for (i, row) in differing.into_iter().zip(set.into_iter().flatten()) {
            end.put(i, row);
        }
        return true;
    }
    // Rows came or went: the end's rows from the first differing one are placed anew.
    let read = |i: usize| end.row(i).cloned();
    let Some(head) = (first..new.count().max(at.count())).map(|i| mine(i, &read)).collect::<Option<Vec<_>>>() else {
        return false;
    };
    let rest: Vec<T> = (at.count()..end.count()).filter_map(|i| end.row(i)).cloned().collect();
    end.cut(first);
    end.add(head.into_iter().flatten().chain(rest));
    true
}

/// The rows of a run rejoining the last one: this run's (`mine`), with what the last run did to its rows
/// from state `at` to `end`. A row rerun in place is found by the site naming it (`sites`: per site of `end`'s run its row there, at `at` and in this run), so rows added
/// before the meeting move nothing. Added rows follow this run's ([`super::Machine::rows_renumbered`]).
/// `None` where a changed row has no common site, or a site that made a row past `at` has one here.
/// A changed row held otherwise than at `at` takes the rest's change from `rerun`, or `None` if it gives none.
pub(super) fn rows_by_site<T: Clone + PartialEq>(
    mine: &crate::fixed::Chunked<T>,
    at: &crate::fixed::Chunked<T>,
    end: &crate::fixed::Chunked<T>,
    sites: impl Iterator<Item = (usize, Option<usize>, Option<usize>)>,
    rerun: impl Fn(&T, &T, &T) -> Option<T>,
) -> Option<crate::fixed::Chunked<T>> {
    let n = at.len();
    if end.len() < n {
        return None;
    }
    let changed: Vec<usize> = end.differing(at, |a, b| a == b).into_iter().filter(|&j| j < n).collect();
    let mut wanted: crate::fixed::HashMap<usize, Option<usize>> = changed.iter().map(|&j| (j, None)).collect();
    for (row, was, here) in sites {
        if row >= n {
            // A site the rest met first: this run must not have met it before.
            if here.is_some() {
                return None;
            }
            continue;
        }
        let Some(slot) = wanted.get_mut(&row) else { continue };
        let here = here.filter(|_| was == Some(row))?;
        if slot.replace(here).is_some_and(|m| m != here) {
            return None;
        }
    }
    let mut out = mine.clone();
    for (j, m) in wanted {
        let m = m?;
        out[m] = match mine[m] == at[j] {
            true => end[j].clone(),
            false => rerun(&mine[m], &at[j], &end[j])?,
        };
    }
    out.extend(end.iter_from(n).cloned());
    Some(out)
}

/// [`rows_by_site`]'s `rerun` for expansions: a site met again adds to its count and modes
/// ([`super::Machine::expand`]). Rows differing only by count take the rest's count. Rows differing by modes are refused: which the rest added is unknown.
pub(super) fn expansion_rerun(
    mine: &crate::analysis::facts::Expansion,
    at: &crate::analysis::facts::Expansion,
    end: &crate::analysis::facts::Expansion,
) -> Option<crate::analysis::facts::Expansion> {
    let bare = |e: &crate::analysis::facts::Expansion| crate::analysis::facts::Expansion { count: 0, ..e.clone() };
    (bare(mine) == bare(at) && end.count >= at.count).then(|| crate::analysis::facts::Expansion {
        count: mine.count.saturating_add(end.count - at.count),
        ..end.clone()
    })
}

use crate::analysis::facts::Definition;
type Definitions = crate::fixed::Chunked<Definition>;

/// The definitions of a run rejoining the last one: this run's (`mine`), then the rows the last run
/// added after `at`. A row made again since (`made`) has the text it left, certain only if all were
/// ([`crate::analysis::facts::Definition::rerun`]). `sites` as for [`rows_by_site`]. Also gives this run's row of each one
/// made again. `None` where such a row is not held by both, or only the last run's was uncertain or outside a conditional before.
pub(super) fn definitions_by_site(
    mine: &Definitions,
    at: &Definitions,
    end: &Definitions,
    sites: impl Iterator<Item = (usize, Option<usize>, Option<usize>)>,
    made: impl Fn(usize) -> bool,
) -> Option<(Definitions, Vec<(usize, usize)>)> {
    let n = at.len();
    // Changed other than by being made again (a tag): not known how.
    if end.len() < n || end.differing(at, |a, b| a == b).into_iter().any(|r| r < n && !made(r)) {
        return None;
    }
    let mut again: crate::fixed::HashMap<usize, usize> = Default::default();
    for (row, was, here) in sites {
        if row >= n {
            if here.is_some() {
                return None;
            }
        } else if made(row) {
            let here = here.filter(|_| was == Some(row))?;
            if again.insert(row, here).is_some_and(|h| h != here) {
                return None;
            }
        }
    }
    // One no site names any more.
    if (0..n).any(|r| made(r) && !again.contains_key(&r)) {
        return None;
    }
    let mut out = mine.clone();
    for (&r, &h) in &again {
        if !rest_tells(&mine[h], &at[r]) {
            return None;
        }
        Definition::rerun(&mut out, h, end[r].certain, end[r].mac.clone(), &end[r].cds);
    }
    out.extend(end.iter_from(n).cloned());
    Some((out, again.into_iter().collect()))
}

/// Whether what the last run's rest did to its row `at` tells what it does to `mine`: not where only `at` was uncertain
/// or outside a conditional.
fn rest_tells(mine: &Definition, at: &Definition) -> bool {
    (at.certain || !mine.certain) && mine.cds.iter().all(|c| at.cds.contains(c))
}

/// `mine` made again by the rest that made `end` of `at`, where only what a run anew changes differs
/// ([`Definition::rerun`]).
fn definition_rerun(mine: &Definition, at: &Definition, end: &Definition) -> Option<Definition> {
    let bare = |d: &Definition| Definition { mac: None, certain: false, cds: Vec::new(), ..d.clone() };
    (rest_tells(mine, at) && bare(mine) == bare(at) && bare(at) == bare(end)).then(|| Definition {
        certain: mine.certain && end.certain,
        cds: mine.cds.iter().filter(|c| end.cds.contains(c)).cloned().collect(),
        ..end.clone()
    })
}

/// What the last run's rest did to a definition it held.
#[derive(Clone, Copy, PartialEq)]
enum Rest {
    Left,
    Remade,
    /// Made again on some paths: its text is joined from those of before too.
    Joined,
}

impl super::Scratch {
    /// Whether the run made definition `row` again from its time `at` on.
    pub(super) fn made_since(&self, row: usize, at: u64) -> bool {
        self.defs_made.get(row).is_some_and(|&made| made >= at)
    }

    /// What the run did to definition `row` from its time `at` on.
    fn did(&self, row: usize, at: u64) -> Rest {
        match self.made_since(row, at) {
            true if self.site_texts.contains_key(&row) => Rest::Joined,
            true => Rest::Remade,
            false => Rest::Left,
        }
    }
}

/// [`splice_out`] for the definitions and expansions, whose rows both runs number alike. `scratch` is what the last run
/// left, `at` its time where the two meet.
pub(super) fn splice_sites(
    new: &Analysis,
    old: &Analysis,
    end: &mut Analysis,
    window: Option<Window>,
    (scratch, at): (&super::Scratch, u64),
) -> Result<(), &'static str> {
    let edited = |s: &Span| window.is_none_or(|w| s.file == w.0 && (w.1..=w.2).contains(&s.line));
    let (new, old, end) = (&new.facts, &old.facts, &mut end.facts);
    let defs = rows_or(
        &*new.defs,
        &*old.defs,
        &mut *end.defs,
        |r| edited(&r.span) || r.call.as_ref().is_some_and(edited),
        |row| scratch.did(row, at) != Rest::Left,
        |row, mine, was, end| definition_rerun(mine, was, end).filter(|_| scratch.did(row, at) == Rest::Remade),
    );
    if !defs {
        return Err("defs");
    }
    let expansions = rows(&*new.expansions, &*old.expansions, &mut *end.expansions, |r| edited(&r.span));
    expansions.then_some(()).ok_or("expansions")
}

/// A list [`rows`] reads by index: a `Vec`, or a [`crate::fixed::Chunked`] checkpoints share.
trait Rows<T> {
    fn row(&self, i: usize) -> Option<&T>;
    fn count(&self) -> usize;
    fn put(&mut self, i: usize, row: T);
    /// Keeps the first `n` rows.
    fn cut(&mut self, n: usize);
    fn add(&mut self, rows: impl Iterator<Item = T>);
    /// Where the rows are not `at`'s, in order; a longer one's rest too.
    fn differing(&self, at: &Self) -> Vec<usize>;
}

/// The [`Rows`] of a list type with `len`, `get`, `truncate`, `extend` and indexing; `differing` as given.
macro_rules! rows {
    ($ty:ty, [$($bound:tt)*], |$s:ident, $at:ident| $differing:expr) => {
        impl<T: $($bound)*> Rows<T> for $ty {
            fn row(&self, i: usize) -> Option<&T> {
                self.get(i)
            }
            fn count(&self) -> usize {
                self.len()
            }
            fn put(&mut self, i: usize, row: T) {
                self[i] = row;
            }
            fn cut(&mut self, n: usize) {
                self.truncate(n);
            }
            fn add(&mut self, rows: impl Iterator<Item = T>) {
                self.extend(rows);
            }
            fn differing(&self, at: &Self) -> Vec<usize> {
                let ($s, $at) = (self, at);
                $differing
            }
        }
    };
}
rows!(Vec<T>, [PartialEq], |s, at| (0..s.len().max(at.len())).filter(|&i| s.get(i) != at.get(i)).collect());
rows!(crate::fixed::Chunked<T>, [Clone + PartialEq], |s, at| crate::fixed::Chunked::differing(s, at, |a, b| a == b));

/// `end` becomes `new` with the entries the last run changed after `at`. An entry this run holds
/// differently must be one the rest cannot touch: on an edited line (`window`) with no token left,
/// or one that counts visits the rest left as `at` has them. Written in place: nothing is copied.
fn keyed<K: std::hash::Hash + Eq + Clone, V: PartialEq + Clone, S: std::hash::BuildHasher>(
    new: &std::collections::HashMap<K, V, S>,
    at: &std::collections::HashMap<K, V, S>,
    end: &mut std::collections::HashMap<K, V, S>,
    window: impl Fn(&K) -> bool,
) -> bool {
    let gone = at.keys().filter(|k| !new.contains_key(k));
    let differing: Vec<&K> = new.iter().filter(|(k, v)| at.get(k) != Some(v)).map(|(k, _)| k).chain(gone).collect();
    if !differing.iter().all(|k| end.get(k) == at.get(k) && window(k)) {
        return false;
    }
    for k in differing {
        match new.get(k) {
            Some(v) => end.insert(k.clone(), v.clone()),
            None => end.remove(k),
        };
    }
    true
}

/// [`keyed`] for the shared tables.
fn hot<K: std::hash::Hash + Eq + Clone, V: PartialEq + Clone>(
    new: &crate::fixed::HotMap<K, V>,
    at: &crate::fixed::HotMap<K, V>,
    end: &mut crate::fixed::HotMap<K, V>,
    window: impl Fn(&K) -> bool,
) -> bool {
    let differing = new.differing(at);
    if !differing.iter().all(|k| end.get(k) == at.get(k) && window(k)) {
        return false;
    }
    for k in differing {
        match new.get(&k) {
            Some(v) => end.insert_mut(k, v.clone()),
            None => end.remove(&k),
        }
    }
    true
}

/// A value holding offsets into the characters set (how many came before).
trait Offsets: Sized + Clone + PartialEq {
    /// The first offset.
    fn first(&self) -> u32;
    /// Every offset moved by [`shift`].
    fn moved(&self, by: Move) -> Option<Self>;
}

/// Where the differently set characters begin and end, in the last run's count, and how far later ones moved.
pub(super) type Move = (u32, u32, i64);

/// Character ranges a state holds (`then`), as this run counts them: those the stretch left as the state it began
/// at had them (`met`) are this run's (`mine`), those it added move with the rest ([`shift`]). `None` where one
/// names a character the runs set apart, or the runs held other ranges before the stretch.
pub(super) fn ranges_moved(
    mine: &[(u32, u32)],
    met: &[(u32, u32)],
    then: &[(u32, u32)],
    by: Move,
) -> Option<Vec<(u32, u32)>> {
    if then == met {
        return Some(mine.to_vec());
    }
    let alike = then.iter().zip(met).take_while(|(a, b)| a == b).count();
    let kept = mine.get(..alike).filter(|_| mine.len() == met.len() || alike == 0)?;
    let rest = then[alike..].iter().map(|r| r.moved(by));
    kept.iter().copied().map(Some).chain(rest).collect()
}

/// An offset before the differing characters stays, one after them moves, one among them is unknown.
pub(super) fn shift(x: u32, (resume, from, by): Move) -> Option<u32> {
    match x {
        _ if x < resume => Some(x),
        _ if x < from => None,
        _ => u32::try_from(i64::from(x) + by).ok(),
    }
}

impl Offsets for u32 {
    fn first(&self) -> u32 {
        *self
    }
    fn moved(&self, by: Move) -> Option<Self> {
        shift(*self, by)
    }
}

/// A character range.
impl Offsets for (u32, u32) {
    fn first(&self) -> u32 {
        self.0
    }
    fn moved(&self, by: Move) -> Option<Self> {
        Some((shift(self.0, by)?, shift(self.1, by)?))
    }
}

/// A character range and what lies under it or how it is posed.
impl<T: Copy + PartialEq> Offsets for (u32, u32, T) {
    fn first(&self) -> u32 {
        self.0
    }
    fn moved(&self, by: Move) -> Option<Self> {
        Some((shift(self.0, by)?, shift(self.1, by)?, self.2))
    }
}

/// An offset and what was set there.
macro_rules! offset_first {
    ($($t:ty),*) => {$(
        impl Offsets for $t {
            fn first(&self) -> u32 {
                self.0
            }
            fn moved(&self, by: Move) -> Option<Self> {
                let mut x = *self;
                x.0 = shift(x.0, by)?;
                Some(x)
            }
        }
    )*};
}
use crate::analysis::facts::{Align, Indent, Rule, Shape};
use crate::engine::tex::Span;
offset_first!(
    (u32, Span),
    (u32, Span, bool),
    (u32, Span, u32, u16),
    (u32, Align),
    (u32, u16),
    (u32, crate::engine::value::Scaled),
    (u32, Shape),
    (u32, Indent),
    (u32, crate::engine::env::NodeId, u32),
    (u32, bool, u32),
    (u32, Rule, Span, u32),
    (u32, crate::engine::linebreak::Params),
    (u32, crate::analysis::facts::LineEnd),
    (u32, crate::engine::value::Num)
);

/// `end` becomes `new`'s list and the rest's additions, moved by `by` (a longer word moves every later character).
/// The rest may only add, and what it reads of the list (its last entry against the characters so far) must match in both runs.
fn offsets<T: Offsets>(new: &[T], at: &[T], end: &mut Vec<T>, (now, then, by): (u32, u32, Move)) -> bool {
    let rel = |l: &[T], len: u32| l.last().map(|x| i64::from(x.first()) - i64::from(len));
    let reads_alike = match (rel(new, now), rel(at, then)) {
        (Some(x), Some(y)) => x == y || (x < 0 && y < 0),
        (x, y) => x == y,
    };
    let Some(rest) = end.get(at.len()..).filter(|_| reads_alike && end[..at.len()] == *at) else { return false };
    let Some(rest) = rest.iter().map(|x| x.moved(by)).collect::<Option<Vec<T>>>() else { return false };
    *end = new.iter().cloned().chain(rest).collect();
    true
}

/// [`crate::analysis::facts::Text`] spliced: per character this run's, then the rest's, offsets moved. A stack the rest pops must match here.
fn splice_text(
    new: &crate::analysis::facts::Text,
    at: &crate::analysis::facts::Text,
    end: &mut crate::analysis::facts::Text,
    resume: u32,
) -> Result<Move, &'static str> {
    let k = at.at.len();
    // Characters both runs set alike keep their offsets before the edit, and move together after it.
    let from = (resume as usize).min(k).min(new.at.len());
    let resume = from + new.at.iter_from(from).zip(at.at.iter_from(from)).take_while(|(a, b)| a == b).count();
    let (mine, theirs): (Vec<char>, Vec<char>) =
        (new.chars.chars().skip(resume).collect(), at.chars.chars().skip(resume).take(k - resume).collect());
    let same = |i: usize, j: usize| new.at[i] == at.at[j] && new.site.get(i) == at.site.get(j);
    let tail = (1..=mine.len().min(theirs.len()))
        .take_while(|&n| mine[mine.len() - n] == theirs[theirs.len() - n] && same(new.at.len() - n, k - n))
        .count();
    let resume = resume as u32;
    let by = (resume, (k - tail) as u32, new.at.len() as i64 - k as i64);
    let lens = (new.at.len() as u32, k as u32, by);
    let crate::analysis::facts::Text {
        chars,
        at: spots,
        site,
        closed,
        pars,
        par_starts,
        kept,
        rigid,
        open,
        arms,
        repeats,
        numbers,
        hyphens,
        passed,
        hyphenated,
        placed,
        dropped,
        boxed,
        inserts,
        rules,
        align,
        math,
        accents,
        unskips,
        held,
        eaten,
        skips,
        shapes,
        indents,
        pages,
        fills,
        open_pages: _,
        frames,
        poses,
        backgrounds,
        page_drawn,
        breaks,
        lines,
        lost,
    } = end;
    let per_char = spots.starts_with(&at.at) && site.starts_with(&at.site);
    if !per_char || new.open != at.open || new.open_pages != at.open_pages {
        return Err("text");
    }
    chars.0 = new.chars.0.followed_by(&chars.0, k);
    *spots = new.at.followed_by(spots, k);
    *site = new.site.followed_by(site, k);
    *page_drawn |= new.page_drawn;
    *open = open.iter().map(|&x| shift(x, by)).collect::<Option<_>>().ok_or("open")?;
    *hyphenated = match *hyphenated == at.hyphenated {
        true => new.hyphenated,
        false => shift(*hyphenated, by).ok_or("hyphenated")?,
    };
    #[rustfmt::skip]
    let lists = [
        (offsets(&new.closed, &at.closed, closed, lens), "text closed"), (offsets(&new.pars, &at.pars, pars, lens), "text pars"),
        (offsets(&new.par_starts, &at.par_starts, par_starts, lens), "text par starts"), (offsets(&new.kept, &at.kept, kept, lens), "text kept"),
        (offsets(&new.rigid, &at.rigid, rigid, lens), "text rigid"),
        (offsets(&new.arms, &at.arms, arms, lens), "text arms"), (offsets(&new.repeats, &at.repeats, repeats, lens), "text repeats"),
        (offsets(&new.numbers, &at.numbers, numbers, lens), "text numbers"),
        (offsets(&new.hyphens, &at.hyphens, hyphens, lens), "text hyphens"),
        (offsets(&new.passed, &at.passed, passed, lens), "text passed"), (offsets(&new.placed, &at.placed, placed, lens), "text placed"),
        (offsets(&new.dropped, &at.dropped, dropped, lens), "text dropped"), (offsets(&new.inserts, &at.inserts, inserts, lens), "text inserts"),
        (offsets(&new.boxed, &at.boxed, boxed, lens), "text boxed"),
        (offsets(&new.rules, &at.rules, rules, lens), "text rules"), (offsets(&new.align, &at.align, align, lens), "text align"),
        (offsets(&new.math, &at.math, math, lens), "text math"), (offsets(&new.skips, &at.skips, skips, lens), "text skips"),
        (offsets(&new.accents, &at.accents, accents, lens), "text accents"), (offsets(&new.unskips, &at.unskips, unskips, lens), "text unskips"),
        (offsets(&new.eaten, &at.eaten, eaten, lens), "text eaten"), (offsets(&new.held, &at.held, held, lens), "text held"),
        (offsets(&new.shapes, &at.shapes, shapes, lens), "text shapes"), (offsets(&new.pages, &at.pages, pages, lens), "text pages"),
        // The rest counts them ([`crate::analysis::observe::page_fill`]).
        (new.fills.iter().map(|f| (f.1, f.2)).eq(at.fills.iter().map(|f| (f.1, f.2)))
            && offsets(&new.fills, &at.fills, fills, lens), "text fills"),
        (offsets(&new.frames, &at.frames, frames, lens), "text frames"),
        (offsets(&new.poses, &at.poses, poses, lens), "text poses"),
        (offsets(&new.backgrounds, &at.backgrounds, backgrounds, lens), "text backgrounds"),
        (offsets(&new.breaks, &at.breaks, breaks, lens), "text breaks"),
        (offsets(&new.lines, &at.lines, lines, lens), "text lines"), (offsets(&new.lost, &at.lost, lost, lens), "text lost"),
        (offsets(&new.indents, &at.indents, indents, lens), "text indents"),
    ];
    if let Some((_, what)) = lists.into_iter().find(|(ok, _)| !ok) {
        return Err(what);
    }
    // The rest's rules count the marks before them, whose number the edit may have changed.
    for (.., marks) in &mut rules[new.rules.len()..] {
        *marks = (*marks + new.align.len() as u32).checked_sub(at.align.len() as u32).ok_or("text rules")?;
    }
    Ok(by)
}

/// [`splice_out`] for what a run records outside its analysis ([`crate::analysis::observe::relate`]):
/// the lines written, the names read, the names defined from keys.
pub(super) fn splice_records(
    new: &Machine,
    at: &Machine,
    end: &mut Machine,
    window: Option<Window>,
) -> Result<(), &'static str> {
    let span = |s: Span| window.is_none_or(|w| s.file == w.0 && (w.1..=w.2).contains(&s.line));
    // A read stands at its call in a file. The rest does not read the edited file again, so it makes none at a call
    // on an earlier line that is over: whether that one ran or was replayed, which its context tells, is this run's to say.
    let here = |file: crate::engine::tex::FileId| {
        new.input.iter().try_fold(u32::MAX, |line, f| match f {
            Frame::File { mouth, .. } if mouth.file == file => Some(line.min(mouth.here().line)),
            Frame::File { .. } => Some(line),
            _ => None,
        })
    };
    let before = window.and_then(|w| Some((w.0, here(w.0)?)));
    let calls = || new.file_call.iter().chain(new.file_calls.iter().filter_map(|c| c.1.as_ref()));
    let open = |s: Span| calls().any(|c| c.1 == s);
    // A call that goes on looks at the last few reads before it adds one (`observe::read_sym`).
    let last = |m: &Machine| {
        let reads = m.name_reads.list.iter().rev().take(8).enumerate();
        reads.filter(|(_, r)| open(r.place())).map(|(i, r)| (i, r.name, r.place())).collect::<Vec<_>>()
    };
    let before = before.filter(|_| last(new) == last(at));
    let past = |s: Span| span(s) || before.is_some_and(|b| s.file == b.0 && s.line < b.1) && !open(s);
    // The names read are indexed: kept where this run read what the last one had.
    let reindex = !Rows::differing(&new.name_reads.list, &at.name_reads.list).is_empty();
    let mut reads = if reindex { std::mem::take(&mut end.name_reads).list } else { Default::default() };
    let a = rows(&new.written_lines, &at.written_lines, &mut end.written_lines, |r| span(r.place()));
    let b = !reindex && end.name_reads.list.count() >= at.name_reads.list.count()
        || rows(&new.name_reads.list, &at.name_reads.list, &mut reads, |r| past(r.place()));
    let c = rows(&new.key_names, &at.key_names, &mut end.key_names, |r| span(r.3));
    // The conditionals are found by place: kept where both runs hold the same rows. One the rest met first and this
    // run had met too would stand twice.
    let mut d = true;
    if !Rows::differing(&*new.out.facts.conditionals, &*at.out.facts.conditionals).is_empty() {
        let rows = end.out.facts.conditionals.iter().enumerate();
        let found = rows.map(|(i, c)| (c.at, i)).collect::<crate::fixed::LookupMap<_, _>>();
        d = found.len() == end.out.facts.conditionals.len();
        end.cond_sites = found;
    }
    let checks = [
        (d, "conditionals"),
        (a, "lines written"),
        (b, "names read"),
        (c, "names from keys"),
        (new.stream_files == at.stream_files, "stream files"),
    ];
    if reindex {
        end.name_reads = crate::analysis::observe::NameReads::of(reads);
    }
    checks.into_iter().find(|(ok, _)| !ok).map_or(Ok(()), |(_, what)| Err(what))
}

/// No key is on an edited line: a key may differ only where no window bounds the edit.
fn unplaced<K>(window: Option<Window>) -> impl Fn(&K) -> bool {
    move |_| window.is_none()
}

/// [`keyed`] for a set.
fn members<K: Clone, S: Members<K>>(new: &S, at: &S, end: &mut S, window: impl Fn(&K) -> bool) -> bool {
    let differing: Vec<(&K, bool)> = (new.all().filter(|k| !at.has(k)).map(|k| (k, true)))
        .chain(at.all().filter(|k| !new.has(k)).map(|k| (k, false)))
        .collect();
    if !differing.iter().all(|(k, _)| end.has(k) == at.has(k) && window(k)) {
        return false;
    }
    for (k, held) in differing {
        end.hold(k, held);
    }
    true
}

/// A set [`members`] reads and writes by member.
trait Members<K> {
    fn all<'s>(&'s self) -> impl Iterator<Item = &'s K>
    where
        K: 's;
    fn has(&self, k: &K) -> bool;
    /// `k` in the set, or out of it.
    fn hold(&mut self, k: &K, held: bool);
}

macro_rules! members {
    ($($set:ident: $($bound:path),+;)+) => {$(
        impl<K: Clone $(+ $bound)+> Members<K> for $set<K> {
            fn all<'s>(&'s self) -> impl Iterator<Item = &'s K> where K: 's {
                self.iter()
            }
            fn has(&self, k: &K) -> bool {
                self.contains(k)
            }
            fn hold(&mut self, k: &K, held: bool) {
                match held {
                    true => self.insert(k.clone()),
                    false => self.remove(k),
                };
            }
        }
    )+};
}
use crate::fixed::HashSet;
use std::collections::BTreeSet;
members! { HashSet: std::hash::Hash, Eq; BTreeSet: Ord; }

/// The last run's end `end` with this run's record up to here (`new`) in place of its own (`at`).
/// Every field is listed: a new one must say how. One bound to `_` is kept from the end: equal here, so the
/// rest left it as the last run's end has it. Rows may differ on the edited lines of `window`,
/// or anywhere without one ([`Machine::rejoin`]). Definitions and expansions are left to [`splice_sites`]. End names are
/// this run's where it holds them all, else must equal its own.
#[rustfmt::skip]
pub(super) fn splice_out(new: &Analysis, at: &Analysis, end: &mut Analysis, window: Option<Window>, resume: u32, lax: bool) -> Result<Move, &'static str> {
    let span = |s: &Span| window.is_none_or(|w| s.file == w.0 && (w.1..=w.2).contains(&s.line));
    let line = |k: &(crate::engine::tex::FileId, u32)| window.is_none_or(|w| k.0 == w.0 && (w.1..=w.2).contains(&k.1));
    // Kept as the run's end has them: its clock and the caches filled after it.
    let Analysis { interner, graph, calls, observed, files, main_file: _, literate: _, project: _, plugins: _, distribution: _,
        document_depth: _, preamble_cost: _, entry: _, format: _, config: _, settings: _, metadata: _, kernel_sites: _, fonts: _,
        font_states: _, env: _, wild: _, catcodes: _, facts, trace, typeset, steps, step_epoch, load_steps, served_steps, limits, lines, exhausted: _, stopped: _,
        journal_size: _, held_tokens_left: _, loop_heads, peak_paths, peak_output_paths, forks, output_forks, call_memo, call_memo_carried,
        joined_slots, memory_reported, untyped, package_caches, written: _, written_runs: _, build_runs: _, class_caches: _,
        cached_files, preamble: _, kernel: _, timings: _, started: _, caching: _, hot: _, probes: _, faults: _, sandboxes: _, context_probes: _, run: _, since: _, stored,
        role_sources: _, tagging: _, probed_roles: _, bib: _, defined: _, scope_rows: _, explained: _, said: _, build_pending: _, build_files: _, origins: _ } = end;
    let crate::analysis::facts::Facts { defs: _, touched: _, job_ended: _, written_files, absent, found, unread: _, raw_read, shapes, types, length_fonts, vars,
        letters, expansions: _, loads, occurrences, literals, diagnostics, skips: _, csnames, slots, groups, raised, spaces,
        kept_spaces, paragraph_enders, conditionals, quantities, colors, items, color_uses, color_stack, text,
        overfull, lines: line_reads, label_counters: _, reads } = facts;
    // spliced, it is no stored copy
    *stored = None;
    let (n, a) = (&new.facts, &at.facts);
    let more_names = new.interner.holds(interner);
    // What this run recorded must be what the last one had here: the rest then leaves the same.
    let alike = [
        // This run began with the last run's names ([`super::Checkpoints::analyze`]): the end takes its.
        // Or both hold the same names here: the end's are those plus the rest's.
        (more_names || new.interner.holds(&at.interner) && at.interner.holds(&new.interner) && interner.holds(&at.interner), "names"),
        // The edited line's nodes sit at other columns: the end takes this run's, the provisional one the last run's.
        // Or this run was seeded with the last run's vertices: the end's graph is this run's plus the rest's.
        // A rejoin joined it already ([`super::Machine::rejoin`], no window).
        (match new.graph.holds(&at.graph) {
            true => window.is_none() || new.graph.rejoined_alike(&at.graph, graph).map(|g| *graph = g).is_some(),
            false => new.graph.len() == at.graph.len() && (lax || graph.splice(&new.graph, &at.graph, span)),
        }, "graph"),
        (match (calls.spliced(&new.calls, &at.calls), observed.spliced(&new.observed, &at.observed)) {
            (Some(c), Some(o)) => {
                (*calls, *observed) = (c.into(), o.into());
                true
            }
            _ => false,
        }, "calls"),
        // A build file the last run looked for and this one read ([`FileInfo::sought`]) stays read where the rest left it.
        (rows(&new.files, &at.files, files, |_| window.is_none()), "files"),
        (same(&(new.main_file, &new.literate, &new.project, &new.plugins, &new.distribution, new.document_depth),
            &(at.main_file, &at.literate, &at.project, &at.plugins, &at.distribution, at.document_depth)), "setup"),
        (same(&(new.preamble_cost, &new.entry, new.format.as_ref().map(FormatInfo::read), &new.config, &new.metadata),
            &(at.preamble_cost, &at.entry, at.format.as_ref().map(FormatInfo::read), &at.config, &at.metadata))
            && new.kernel_sites == at.kernel_sites, "preamble"),
        ((&new.fonts, &new.font_states, &new.catcodes, new.exhausted) == (&at.fonts, &at.font_states, &at.catcodes, at.exhausted), "fonts"),
        ((&new.written, &new.written_runs, new.build_runs, &new.class_caches)
            == (&at.written, &at.written_runs, at.build_runs, &at.class_caches), "caches"),
        // Which loads were served or recorded is a report, so only a rejoined run may differ.
        (new.package_caches == at.package_caches || window.is_none() && package_caches.starts_with(&at.package_caches), "caches met"),
        (new.preamble.is_some() == at.preamble.is_some()
            && new.kernel.is_some() == at.kernel.is_some() && same(&new.settings, &at.settings), "settings"),
    ];
    if let Some((_, what)) = alike.into_iter().find(|(ok, _)| !ok) {
        return Err(what);
    }
    if more_names {
        *interner = new.interner.clone();
    }
    if new.package_caches != at.package_caches {
        package_caches.splice(..at.package_caches.len(), new.package_caches.iter().cloned());
    }
    let by = splice_text(&n.text, &a.text, text, resume)?;
    // A literal holds the characters set before it. The rest's move with them. The last run's before the meeting line are compared as this run set them.
    let moved = |c: u32| if c < by.1 { c } else { u32::try_from(i64::from(c) + by.2).unwrap_or(u32::MAX) };
    let at_literals: crate::fixed::Chunked<_> = (a.literals.iter().cloned()).map(|l| crate::analysis::facts::Literal { chars: moved(l.chars), ..l }).collect();
    for (i, l) in literals.iter_mut().enumerate() {
        l.chars = match i < a.literals.len() { true => moved(l.chars), false => shift(l.chars, by).ok_or("literals")? };
    }
    // Reports: final working-set sizes are the end's, a peak is the higher of both runs'.
    for (end, new) in [(loop_heads, new.loop_heads), (peak_paths, new.peak_paths),
        (peak_output_paths, new.peak_output_paths), (memory_reported, new.memory_reported)] {
        *end = (*end).max(new);
    }
    // Counts: the rest's share added to this run's.
    for (end, new, at) in [(steps, new.steps, at.steps),
        (load_steps, new.load_steps, at.load_steps), (served_steps, new.served_steps, at.served_steps),
        (lines, new.lines, at.lines), (forks, new.forks, at.forks), (output_forks, new.output_forks, at.output_forks),
        (joined_slots, new.joined_slots, at.joined_slots), (untyped, new.untyped, at.untyped)] {
        *end = end.saturating_sub(at) + new;
    }
    // The steps were set, not counted on.
    *step_epoch = (*step_epoch).max(new.step_epoch) + 1;
    for ((end, at), new) in call_memo.iter_mut().chain(call_memo_carried).zip(at.call_memo.into_iter().chain(at.call_memo_carried)).zip(new.call_memo.into_iter().chain(new.call_memo_carried)) {
        *end = end.saturating_sub(at) + new;
    }
    let rest = typeset.get(at.typeset.len()..).filter(|_| typeset.starts_with(&at.typeset)).map(str::to_string);
    *typeset = format!("{}{}", new.typeset, rest.ok_or("typeset")?);
    // A row says how many occurrences and uses came before it: of one made alike this run's count stands, of one the
    // rest made the last run's moves by what this run made more.
    let mut said = a.diagnostics.to_vec();
    for ((was, mine), last) in said.iter_mut().zip(n.diagnostics.iter()).zip(diagnostics.iter_mut()) {
        for d in [was, last] {
            (d.after, d.uses) = (mine.after, mine.uses);
        }
    }
    let more = |new: usize, was: usize| new as isize - was as isize;
    let by_rows = (more(n.occurrences.len(), a.occurrences.len()), more(n.expansions.len(), a.expansions.len()));
    if by_rows != (0, 0) {
        for d in diagnostics.iter_mut().skip(said.len()) {
            (d.after, d.uses) = (d.after.saturating_add_signed(by_rows.0), d.uses.saturating_add_signed(by_rows.1));
        }
    }
    let checks = [
        // Made in a package's file by a call on an edited line: that call's place moved.
        (rows(&n.vars, &a.vars, vars, |r| span(&r.span)), "vars"),
        (rows(&*n.letters, &*a.letters, &mut **letters, |r| span(&r.0)), "letters"),
        (rows(&n.loads, &a.loads, loads, |r| span(&r.span)), "loads"),
        (rows(&*n.reads, &*a.reads, &mut **reads, |r| span(&r.1)), "names read"),
        // Raised in a package's file by a call on an edited line: that call's place moved.
        (rows(&*n.occurrences, &*a.occurrences, &mut **occurrences, |r| {
            span(&r.span) || [r.expanded, r.call.map(|c| c.1), r.site.map(|c| c.1), r.arg.map(|a| a.1)].iter().flatten().any(span)
        }), "occurrences"),
        (rows(&*n.literals, &at_literals, &mut **literals, |r| span(&r.at)), "literals"),
        // A repeat is counted on its first row, which `diag_seen` names by index.
        (n.diagnostics.len() == a.diagnostics.len() && rows(&*n.diagnostics, &said, &mut **diagnostics, |r| span(&r.span)), "diagnostics"),
        // Skips stand at occurrence counts: alike, so the end's stand.
        (n.skips == a.skips, "skips"), (n.touched == a.touched, "touched"),
        (rows(&*n.groups, &*a.groups, &mut **groups, |r| span(&r.0)), "groups"), (rows(&*n.raised, &*a.raised, &mut **raised, |r| span(&r.span)), "raised"),
        (rows(&*n.conditionals, &*a.conditionals, &mut **conditionals, |r| span(&r.at)), "conditionals"),
        (rows(&*n.quantities, &*a.quantities, &mut **quantities, |r| span(&r.span)), "quantities"),
        (rows(&n.colors, &a.colors, colors, |r| span(&r.span)), "colors"), (rows(&n.items, &a.items, items, |r| span(&r.span)), "items"),
        // Keyed by label, not place: the end keeps the last run's where they agree.
        (n.label_counters == a.label_counters, "label counters"),
        (rows(&n.color_uses, &a.color_uses, color_uses, |r| span(&r.span)), "color uses"),
        (rows(&n.color_stack, &a.color_stack, color_stack, |r| span(&r.span)), "color stack"),
        (rows(&new.limits, &at.limits, limits, |r| span(&r.at)), "limits"), (rows(&new.trace, &at.trace, trace, |r| span(&r.span)), "trace"),
        (members(&n.written_files, &a.written_files, written_files, unplaced(window)), "written files"),
        (members(&new.cached_files, &at.cached_files, cached_files, unplaced(window)), "files served"),
        (members(&n.absent, &a.absent, absent, unplaced(window)), "absent"), (members(&n.found, &a.found, found, unplaced(window)), "found"),
        (members(&n.raw_read, &a.raw_read, raw_read, unplaced(window)), "files read raw"),
        (hot(&n.kept_spaces, &a.kept_spaces, kept_spaces, span), "kept spaces"),
        (members(&*n.paragraph_enders, &*a.paragraph_enders, &mut **paragraph_enders, unplaced(window)), "paragraph enders"),
        (keyed(&n.shapes, &a.shapes, shapes, unplaced(window)), "shapes"), (keyed(&n.types, &a.types, types, span), "types"),
        (keyed(&n.length_fonts, &a.length_fonts, length_fonts, span), "length fonts"),
        (keyed(&n.csnames, &a.csnames, csnames, span), "csnames"), (keyed(&n.slots, &a.slots, slots, span), "slots"),
        (hot(&n.spaces, &a.spaces, spaces, span), "spaces"), (keyed(&n.overfull, &a.overfull, overfull, |_| true), "overfull"),
        (keyed(&n.lines, &a.lines, line_reads, line), "lines read"),
    ];
    checks.into_iter().find(|(ok, _)| !ok).map_or(Ok(by), |(_, what)| Err(what))
}
