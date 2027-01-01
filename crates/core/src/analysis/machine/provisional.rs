//! Splicing the last run's rest after an edit, once the states of the two runs meet. The exact splice gives the
//! run's result, the provisional one an early approximate one. Start at [`splice_out`].

use super::checkpoint::{Window, edited_lines, mentions};
use super::{Analysis, FormatInfo, Frame, Machine};
use std::rc::Rc;

impl Machine<'_> {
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
        for page in end.out.facts.text.pages.iter_mut().filter(|p| p.0 >= since.2) {
            page.2 = false;
        }
        (end.started, end.out.since) = (self.started, None);
        let Some((.., then)) = self.checkpoints.on.as_mut().and_then(|t| t.provisional.take()) else { return };
        then(end.conclude(id, &source));
    }
}

/// Leaves out what two runs differing by an earlier edit cannot share: source position, document mark, absolute call
/// counts.
pub(super) fn comparable_path(m: &Machine, lax: bool, since: Parted) -> String {
    format!("{:?}", comparable_state(m, lax, since))
}

pub(super) type Parted = (u64, u64, u64);

pub(super) fn comparable_state(m: &Machine, lax: bool, since: Parted) -> super::PathState {
    let from = since.0;
    let mut p = super::PathState { source_progress: 0, lines_read: 0, doc_mark: 0, ..m.save_path() };
    let view = |r: &Rc<super::calls::CallRec>| Rc::new(r.alike_view(lax).ending_view(*m.natural.peek(), m.input.len()));
    p.call_recs = Rc::new(p.call_recs.iter().map(view).collect());
    let ago = |(at, by, read): super::LoopId| match read > from {
        true => (at, by, 1 << 63 | m.source_progress.saturating_sub(read)),
        false => (at, by, read),
    };
    p.loop_bounds = p.loop_bounds.iter().map(|(id, bound, (_, n))| (ago(id), bound, (0, n))).collect();
    p.summary_of = Rc::new(p.summary_of.iter().map(|&id| ago(id)).collect());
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
    // tex.web § 342.
    if p.cell_base.is_none() {
        p.align_state = 0;
    }
    if lax {
        p.pages = 0;
    }
    p
}

fn bytes<T: serde::Serialize + ?Sized>(t: &T) -> Option<Vec<u8>> {
    postcard::to_allocvec(t).ok()
}

/// Not for values with hash maps, whose order differs between equal maps.
pub(super) fn same<T: serde::Serialize + ?Sized>(a: &T, b: &T) -> bool {
    matches!((bytes(a), bytes(b)), (Some(x), Some(y)) if x == y)
}

/// A row both runs hold differently must lie on an edited line with no token left.
fn rows<T: PartialEq + Clone, R: Rows<T>>(new: &R, at: &R, end: &mut R, edited: impl Fn(&T) -> bool) -> bool {
    rows_or(new, at, end, edited, |_| false, |_, _, _, _| None)
}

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
    let Some(&first) = differing.first() else { return true };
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
    if new.count() == at.count() {
        let read = |i: usize| end.row(i).cloned();
        let Some(set) = differing.iter().map(|&i| mine(i, &read)).collect::<Option<Vec<_>>>() else { return false };
        for (i, row) in differing.into_iter().zip(set.into_iter().flatten()) {
            end.put(i, row);
        }
        return true;
    }
    let read = |i: usize| end.row(i).cloned();
    let Some(head) = (first..new.count().max(at.count())).map(|i| mine(i, &read)).collect::<Option<Vec<_>>>() else {
        return false;
    };
    let rest: Vec<T> = (at.count()..end.count()).filter_map(|i| end.row(i)).cloned().collect();
    end.cut(first);
    end.add(head.into_iter().flatten().chain(rest));
    true
}

/// `None` where a changed row has no common site, or a site that made a row past `at` has one here.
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

/// Rows differing in modes are refused, since which the rest added is unknown.
pub(super) fn expansion_rerun(
    mine: &crate::analysis::facts::Expansion,
    at: &crate::analysis::facts::Expansion,
    end: &crate::analysis::facts::Expansion,
) -> Option<crate::analysis::facts::Expansion> {
    use crate::analysis::facts::Expansion;
    let bare = |e: &Expansion| Expansion { count: 0, also: None, ..e.clone() };
    (bare(mine) == bare(at) && end.count >= at.count).then(|| {
        let count = mine.count.saturating_add(end.count - at.count);
        let mut out = Expansion { count, also: mine.also.clone(), ..end.clone() };
        end.also().iter().for_each(|&(m, n)| out.was(m, n.saturating_sub(at.also_count(m))));
        out
    })
}

use crate::analysis::facts::Definition;
type Definitions = crate::fixed::Chunked<Definition>;

/// A row made again has the text the rest left, and is certain only if all were.
pub(super) fn definitions_by_site(
    mine: &Definitions,
    at: &Definitions,
    end: &Definitions,
    sites: impl Iterator<Item = (usize, Option<usize>, Option<usize>)>,
    made: impl Fn(usize) -> bool,
) -> Option<(Definitions, Vec<(usize, usize)>)> {
    let n = at.len();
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

fn rest_tells(mine: &Definition, at: &Definition) -> bool {
    (at.certain || !mine.certain) && mine.cds.iter().all(|c| at.cds.contains(c))
}

fn definition_rerun(mine: &Definition, at: &Definition, end: &Definition) -> Option<Definition> {
    let bare = |d: &Definition| Definition { mac: None, certain: false, cds: Vec::new(), ..d.clone() };
    (rest_tells(mine, at) && bare(mine) == bare(at) && bare(at) == bare(end)).then(|| Definition {
        certain: mine.certain && end.certain,
        cds: mine.cds.iter().filter(|c| end.cds.contains(c)).cloned().collect(),
        ..end.clone()
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Rest {
    Left,
    Remade,
    Joined,
}

impl super::Scratch {
    pub(super) fn made_since(&self, row: usize, at: u64) -> bool {
        self.defs_made.get(row).is_some_and(|&made| made >= at)
    }

    fn did(&self, row: usize, at: u64) -> Rest {
        match self.made_since(row, at) {
            true if self.site_texts.contains_key(&row) => Rest::Joined,
            true => Rest::Remade,
            false => Rest::Left,
        }
    }
}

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

/// The group ends of the new run, then those the kept run met after `at`. A row told twice says nothing new.
fn ends<T: PartialEq + Clone>(new: &[T], at: &[T], end: &mut Vec<T>) -> bool {
    let Some(rest) = end.get(at.len()..) else { return false };
    let mut rows = [new, rest].concat();
    rows.dedup();
    *end = rows;
    true
}

trait Rows<T> {
    fn row(&self, i: usize) -> Option<&T>;
    fn count(&self) -> usize;
    fn put(&mut self, i: usize, row: T);
    fn cut(&mut self, n: usize);
    fn add(&mut self, rows: impl Iterator<Item = T>);
    fn differing(&self, at: &Self) -> Vec<usize>;
}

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

/// An entry this run holds differently must be one the rest cannot touch.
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

trait Offsets: Sized + Clone + PartialEq {
    fn first(&self) -> u32;
    fn moved(&self, by: Move) -> Option<Self>;
}

pub(super) type Move = (u32, u32, i64);

/// `None` where one names a character the runs set apart.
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

impl Offsets for (u32, u32) {
    fn first(&self) -> u32 {
        self.0
    }
    fn moved(&self, by: Move) -> Option<Self> {
        Some((shift(self.0, by)?, shift(self.1, by)?))
    }
}

impl<T: Copy + PartialEq> Offsets for (u32, u32, T) {
    fn first(&self) -> u32 {
        self.0
    }
    fn moved(&self, by: Move) -> Option<Self> {
        Some((shift(self.0, by)?, shift(self.1, by)?, self.2))
    }
}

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

/// The rest may only add.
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

fn splice_text(
    new: &crate::analysis::facts::Text,
    at: &crate::analysis::facts::Text,
    end: &mut crate::analysis::facts::Text,
    resume: u32,
) -> Result<Move, &'static str> {
    let k = at.at.len();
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
        heads,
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
        parts,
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
    // The parts of the pages after this one are of as many pages later.
    let later = new.pages.len() as i64 - at.pages.len() as i64;
    let rest = parts.strip_prefix(&at.parts[..]).ok_or("text parts")?;
    let rest: Option<Vec<u32>> = rest.iter().map(|&p| u32::try_from(i64::from(p) + later).ok()).collect();
    *parts = [&new.parts[..], &rest.ok_or("text parts")?].concat();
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
        (offsets(&new.heads, &at.heads, heads, lens), "text heads"),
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
    for (.., marks) in &mut rules[new.rules.len()..] {
        *marks = (*marks + new.align.len() as u32).checked_sub(at.align.len() as u32).ok_or("text rules")?;
    }
    Ok(by)
}

pub(super) fn splice_records(
    new: &Machine,
    at: &Machine,
    end: &mut Machine,
    window: Option<Window>,
) -> Result<(), &'static str> {
    let span = |s: Span| window.is_none_or(|w| s.file == w.0 && (w.1..=w.2).contains(&s.line));
    // The rest does not read the edited file again, so whether a read at an earlier call there ran or was replayed is this run's to say.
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
    let last = |m: &Machine| {
        let reads = m.name_reads.list.iter().rev().take(8).enumerate();
        reads.filter(|(_, r)| open(r.place())).map(|(i, r)| (i, r.name, r.place())).collect::<Vec<_>>()
    };
    let before = before.filter(|_| last(new) == last(at));
    let past = |s: Span| span(s) || before.is_some_and(|b| s.file == b.0 && s.line < b.1) && !open(s);
    let reindex = !Rows::differing(&new.name_reads.list, &at.name_reads.list).is_empty();
    let mut reads = if reindex { std::mem::take(&mut end.name_reads).list } else { Default::default() };
    let a = rows(&new.written_lines, &at.written_lines, &mut end.written_lines, |r| span(r.place()));
    let b = !reindex && end.name_reads.list.count() >= at.name_reads.list.count()
        || rows(&new.name_reads.list, &at.name_reads.list, &mut reads, |r| past(r.place()));
    let c = rows(&new.key_names, &at.key_names, &mut end.key_names, |r| span(r.3));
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

fn unplaced<K>(window: Option<Window>) -> impl Fn(&K) -> bool {
    move |_| window.is_none()
}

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

trait Members<K> {
    fn all<'s>(&'s self) -> impl Iterator<Item = &'s K>
    where
        K: 's;
    fn has(&self, k: &K) -> bool;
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

/// Every field is listed, so a new one must say how it splices.
/// A field bound to `_` keeps the end's value: it must be equal here.
#[rustfmt::skip]
pub(super) fn splice_out(new: &Analysis, at: &Analysis, end: &mut Analysis, window: Option<Window>, resume: u32, lax: bool) -> Result<Move, &'static str> {
    let span = |s: &Span| window.is_none_or(|w| s.file == w.0 && (w.1..=w.2).contains(&s.line));
    let line = |k: &(crate::engine::tex::FileId, u32)| window.is_none_or(|w| k.0 == w.0 && (w.1..=w.2).contains(&k.1));
    let Analysis { interner, graph, calls, observed, files, main_file: _, literate: _, project: _, plugins: _, distribution: _,
        document_depth: _, preamble_cost: _, entry: _, format: _, config: _, settings: _, metadata: _, kernel_sites: _, fonts: _,
        font_states: _, env: _, wild: _, catcodes: _, facts, trace, typeset, steps, step_epoch, load_steps, served_steps, limits, lines, exhausted: _, stopped: _,
        journal_size: _, held_tokens_left: _, loop_heads, peak_paths, peak_output_paths, forks, output_forks, call_memo, call_memo_carried,
        joined_slots, memory_reported, untyped, package_caches, written: _, written_runs: _, build_runs: _, class_caches: _,
        cached_files, preamble: _, kernel: _, lua: _, timings: _, started: _, caching: _, hot: _, probes: _, faults: _, sandboxes: _, context_probes: _, run: _, since: _, stored,
        role_sources: _, tagging: _, probed_roles: _, bib: _, clock: _, labels_tested: _, defined: _, scope_rows: _, explained: _, said: _, build_pending: _, build_files: _, origins: _ } = end;
    let crate::analysis::facts::Facts { defs: _, touched: _, job_ended: _, written_files, absent, later_lines, found, unread: _, raw_read, shapes, types, length_fonts, vars,
        letters, expansions: _, loads, occurrences, literals, diagnostics, skips: _, csnames, slots, groups, ended, raised, spaces,
        kept_spaces, paragraph_enders, conditionals, quantities, colors, items, color_uses, color_stack, text,
        overfull, lines: line_reads, label_counters: _, reads } = facts;
    *stored = None;
    let (n, a) = (&new.facts, &at.facts);
    let more_names = new.interner.holds(interner);
    let alike = [
        (more_names || new.interner.holds(&at.interner) && at.interner.holds(&new.interner) && interner.holds(&at.interner), "names"),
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
        (rows(&new.files, &at.files, files, |_| window.is_none()), "files"),
        (same(&(new.main_file, &new.literate, &new.project, &new.plugins, new.distribution.read(), new.document_depth),
            &(at.main_file, &at.literate, &at.project, &at.plugins, at.distribution.read(), at.document_depth)), "setup"),
        (same(&(new.preamble_cost, &new.entry, new.format.as_ref().map(FormatInfo::read), &new.config, &new.metadata),
            &(at.preamble_cost, &at.entry, at.format.as_ref().map(FormatInfo::read), &at.config, &at.metadata))
            && new.kernel_sites == at.kernel_sites, "preamble"),
        ((&new.fonts, &new.font_states, &new.catcodes, new.exhausted) == (&at.fonts, &at.font_states, &at.catcodes, at.exhausted), "fonts"),
        ((&new.written, &new.written_runs, new.build_runs, &new.class_caches)
            == (&at.written, &at.written_runs, at.build_runs, &at.class_caches), "caches"),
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
    let moved = |c: u32| if c < by.1 { c } else { u32::try_from(i64::from(c) + by.2).unwrap_or(u32::MAX) };
    let at_literals: crate::fixed::Chunked<_> = (a.literals.iter().cloned()).map(|l| crate::analysis::facts::Literal { chars: moved(l.chars), ..l }).collect();
    for (i, l) in literals.iter_mut().enumerate() {
        l.chars = match i < a.literals.len() { true => moved(l.chars), false => shift(l.chars, by).ok_or("literals")? };
    }
    for (end, new) in [(loop_heads, new.loop_heads), (peak_paths, new.peak_paths),
        (peak_output_paths, new.peak_output_paths), (memory_reported, new.memory_reported)] {
        *end = (*end).max(new);
    }
    for (end, new, at) in [(steps, new.steps, at.steps),
        (load_steps, new.load_steps, at.load_steps), (served_steps, new.served_steps, at.served_steps),
        (lines, new.lines, at.lines), (forks, new.forks, at.forks), (output_forks, new.output_forks, at.output_forks),
        (joined_slots, new.joined_slots, at.joined_slots), (untyped, new.untyped, at.untyped)] {
        *end = end.saturating_sub(at) + new;
    }
    *step_epoch = (*step_epoch).max(new.step_epoch) + 1;
    for ((end, at), new) in call_memo.iter_mut().chain(call_memo_carried).zip(at.call_memo.into_iter().chain(at.call_memo_carried)).zip(new.call_memo.into_iter().chain(new.call_memo_carried)) {
        *end = end.saturating_sub(at) + new;
    }
    let rest = typeset.get(at.typeset.len()..).filter(|_| typeset.starts_with(&at.typeset)).map(str::to_string);
    *typeset = format!("{}{}", new.typeset, rest.ok_or("typeset")?);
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
        (rows(&n.vars, &a.vars, vars, |r| span(&r.span)), "vars"),
        (rows(&*n.letters, &*a.letters, &mut **letters, |r| span(&r.0)), "letters"),
        (rows(&n.loads, &a.loads, loads, |r| span(&r.span)), "loads"),
        (rows(&*n.reads, &*a.reads, &mut **reads, |r| span(&r.1)), "names read"),
        (rows(&*n.occurrences, &*a.occurrences, &mut **occurrences, |r| {
            span(&r.span) || [r.expanded, r.call.map(|c| c.1), r.site.map(|c| c.1), r.arg.map(|a| a.1)].iter().flatten().any(span)
        }), "occurrences"),
        (rows(&*n.literals, &at_literals, &mut **literals, |r| span(&r.at)), "literals"),
        (n.diagnostics.len() == a.diagnostics.len() && rows(&*n.diagnostics, &said, &mut **diagnostics, |r| span(&r.span)), "diagnostics"),
        (n.skips == a.skips, "skips"), (n.touched == a.touched, "touched"),
        (rows(&*n.groups, &*a.groups, &mut **groups, |r| span(&r.0)), "groups"),
        (ends(&n.ended, &a.ended, ended), "group ends"), (rows(&*n.raised, &*a.raised, &mut **raised, |r| span(&r.span)), "raised"),
        (rows(&*n.conditionals, &*a.conditionals, &mut **conditionals, |r| span(&r.at)), "conditionals"),
        (rows(&*n.quantities, &*a.quantities, &mut **quantities, |r| span(&r.span)), "quantities"),
        (rows(&n.colors, &a.colors, colors, |r| span(&r.span)), "colors"), (rows(&n.items, &a.items, items, |r| span(&r.span)), "items"),
        (n.label_counters == a.label_counters, "label counters"),
        (rows(&n.color_uses, &a.color_uses, color_uses, |r| span(&r.span)), "color uses"),
        (rows(&n.color_stack, &a.color_stack, color_stack, |r| span(&r.span)), "color stack"),
        (rows(&new.limits, &at.limits, limits, |r| span(&r.at)), "limits"), (rows(&new.trace, &at.trace, trace, |r| span(&r.span)), "trace"),
        (members(&n.written_files, &a.written_files, written_files, unplaced(window)), "written files"),
        (members(&new.cached_files, &at.cached_files, cached_files, unplaced(window)), "files served"),
        (members(&n.later_lines, &a.later_lines, later_lines, unplaced(window)), "lines of later pages"),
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
