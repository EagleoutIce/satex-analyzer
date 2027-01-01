//! What a run's answer owes to the date. A read of `\time` and the like counts when its value is used, not when a
//! package or `\everyjob` only passes it on into a name nothing uses later (pgf's seed, `\c_sys_minute_int`). A test a
//! package made on it counts for the minutes that come out the same.

use super::*;
use crate::engine::env::{Amb, Expr, Guard, ReadKind};

type Parts = u8;

/// The creation date but for its seconds, which would let nothing stand.
const DATE: Parts = 1 << CLOCK.len();
const ZONE: Parts = DATE << 1;
const ALL: Parts = ZONE | (ZONE - 1);
const TIME: usize = CLOCK.len() - 1;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ClockUse {
    values: [i64; CLOCK.len()],
    date: String,
    parts: Parts,
    /// `clock=now` in the document, whatever the settings say.
    now: bool,
    /// The minutes of the day in which the packages' tests come out the same.
    minutes: Option<(i64, i64)>,
}

impl ClockUse {
    /// Year, month, day and minute of the run.
    pub fn values(&self) -> [i64; CLOCK.len()] {
        self.values
    }

    /// Whether a run at the date `cfg` gives now comes out the same.
    pub fn holds(&self, cfg: &Config) -> bool {
        let clock = if self.now { Clock::Now } else { cfg.clock };
        let Some(now) = clock.resolve() else { return true };
        let used = |part: usize| self.parts & 1 << part != 0;
        CLOCK.iter().enumerate().all(|(i, (_, part, ..))| !used(i) || part(&now) == self.values[i])
            && self.minutes.is_none_or(|(from, to)| (from..=to).contains(&CLOCK[TIME].1(&now)))
            && {
                let (date, was) = (super::install::pdf_date(now), &self.date);
                (self.parts & DATE == 0 || date.get(..14) == was.get(..14))
                    && (self.parts & ZONE == 0 || date.get(16..) == was.get(16..))
            }
    }
}

/// `at` and the like are moments of [`crate::engine::env::LastUse`].
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct ClockUses {
    /// Where the document starts, past `\everyjob`.
    from: Option<u64>,
    /// A load recorded or served up to here told its uses itself.
    told: u64,
    /// The last `now` a directive set.
    set: Option<([i64; CLOCK.len()], String)>,
    parts: Parts,
    minutes: Option<(i64, i64)>,
    passed: Vec<(Sym, Parts, u64)>,
}

impl ClockUses {
    pub(super) fn join(&mut self, other: &ClockUses) {
        self.parts |= other.parts;
        self.set = other.set.clone().or(self.set.take());
        self.minutes = narrowed(self.minutes, other.minutes);
        self.passed.extend(other.passed.iter().filter(|p| !self.passed.contains(p)).copied().collect::<Vec<_>>());
    }
}

fn narrowed(a: Option<(i64, i64)>, b: Option<(i64, i64)>) -> Option<(i64, i64)> {
    a.zip(b).map(|(a, b)| (a.0.max(b.0), a.1.min(b.1))).or(a).or(b)
}

fn said(at: time::OffsetDateTime) -> ([i64; CLOCK.len()], String) {
    (CLOCK.map(|(_, part, ..)| part(&at)), super::install::pdf_date(at))
}

impl Machine<'_> {
    /// A name that holds one number of the date: a register, or a character of the creation date, `D:YYYYMMDDhhmmssZ`.
    fn clock_leaf(&self, sym: Sym) -> Option<Parts> {
        let name = self.out.interner.name(sym);
        if let Some(i) = CLOCK.iter().position(|(n, ..)| *n == name) {
            return Some(1 << i);
        }
        Some(match name.strip_prefix(CREATION_DATE)?.strip_prefix(' ')?.parse::<usize>().ok()? {
            0 | 1 | 14 | 15 => 0,
            2..=5 => 1,
            6 | 7 => 1 << 1,
            8 | 9 => 1 << 2,
            10..=13 => 1 << TIME,
            _ => ZONE,
        })
    }

    fn clock_part(&self, sym: Sym) -> Parts {
        if let Some(part) = self.clock_leaf(sym) {
            return part;
        }
        let whole = if self.out.interner.name(sym) == CREATION_DATE { DATE | ZONE } else { 0 };
        self.clock_uses.borrow().passed.iter().filter(|(s, ..)| *s == sym).fold(whole, |all, (_, p, _)| all | p)
    }

    fn clock_used_since(&self, name: &str, at: u64) -> bool {
        self.out.interner.lookup(name).is_some_and(|sym| self.env.last_use(sym) > at)
    }

    /// What was used outside a load that tells its own uses counts.
    pub(super) fn settle_clock(&self) {
        let mut uses = self.clock_uses.borrow_mut();
        let Some(from) = uses.from else { return };
        let at = from.max(uses.told);
        let names = CLOCK.iter().map(|(n, ..)| *n).chain([CREATION_DATE]).enumerate();
        let used = names.filter(|(_, name)| self.clock_used_since(name, at)).fold(0, |all, (i, _)| all | 1 << i);
        let used = if used & DATE != 0 { used | ZONE } else { used };
        uses.parts |= used;
    }

    /// A directive sets the clock. Writing its names is no use of them.
    pub(super) fn reset_clock(&mut self) {
        self.settle_clock();
        self.install_clock();
        self.install_ambient();
        self.clock_told();
        if self.cfg.clock == Clock::Now {
            self.clock_uses.get_mut().set = self.clock.map(said);
        }
    }

    /// The uses since [`Machine::settle_clock`] are those told by [`Machine::tell_clock`].
    pub(super) fn clock_told(&self) {
        self.clock_uses.borrow_mut().told = self.env.touched.now();
    }

    pub(super) fn tell_clock(&self, read: impl Iterator<Item = (Sym, u8)>, guards: &[Guard]) {
        // What a number is called is no use of its value.
        let used = read.filter(|(sym, bits)| bits & ReadKind::Value.bit() != 0 || self.clock_leaf(*sym).is_none());
        let mut parts = used.fold(0, |all, (sym, _)| all | self.clock_part(sym));
        for (a, relation, b, out) in guards {
            let mut leaves = Vec::new();
            a.leaves(&mut leaves);
            b.leaves(&mut leaves);
            let used = leaves.iter().fold(0, |all, sym| all | self.clock_part(*sym));
            if used & 1 << TIME == 0 || used & (DATE | ZONE) != 0 {
                parts |= used;
                continue;
            }
            let value = |minute: i64, e: &Expr| {
                e.eval(&|sym| match self.out.interner.name(sym) == CLOCK[TIME].0 {
                    true => Some(minute),
                    false => self.env.peek(sym.0).and_then(|b| b.value.as_int()),
                })
            };
            let same = |minute: &i64| {
                value(*minute, a).zip(value(*minute, b)).is_some_and(|(a, b)| {
                    *out == match relation {
                        '<' => a < b,
                        '>' => a > b,
                        _ => a == b,
                    }
                })
            };
            let now = self.clock.map(|at| CLOCK[TIME].1(&at)).filter(same);
            let Some(now) = now else {
                parts |= used;
                continue;
            };
            let from = (CLOCK[TIME].2..=now).rev().take_while(same).last().unwrap_or(now);
            let to = (now..=CLOCK[TIME].3).take_while(same).last().unwrap_or(now);
            parts |= used & !(1 << TIME);
            let mut uses = self.clock_uses.borrow_mut();
            uses.minutes = narrowed(uses.minutes, Some((from, to)));
        }
        self.clock_uses.borrow_mut().parts |= parts;
    }

    pub(super) fn pass_clock(&self, sym: Sym, amb: &Amb) {
        let mut sources = Vec::new();
        amb.sources(&mut sources);
        let parts = sources.iter().fold(0, |all, (s, _)| all | self.clock_part(*s));
        if parts != 0 {
            let at = self.env.touched.now();
            let mut uses = self.clock_uses.borrow_mut();
            uses.passed.retain(|(s, ..)| *s != sym);
            uses.passed.push((sym, parts, at));
        }
    }

    /// `\everyjob` ran since `began`: what holds a number or digits now may hold the date.
    pub(super) fn pass_job_clock(&self, began: crate::engine::env::Moment) {
        let changed = self.env.changed_since(began);
        let Some(now) = self.clock else { return };
        let (hour, minute) = (i64::from(now.hour()), i64::from(now.minute()));
        let numbers = [CLOCK[0].1(&now), CLOCK[1].1(&now), CLOCK[2].1(&now), CLOCK[TIME].1(&now), hour, minute];
        let day = super::install::pdf_date(now)[2..10].to_string();
        let dated = |i: u32, b: &Binding| {
            let digits = |m: &crate::engine::tex::MacroDef| -> String {
                let digit = |t: &Token| if let Tok::Chr(c @ '0'..='9', _) = t.tok { Some(c) } else { None };
                m.replacement_text.iter().filter_map(digit).collect()
            };
            // A name with a space is the machine's own.
            b.value.as_int().is_some_and(|n| numbers.contains(&n)) && !self.out.interner.name(Sym(i)).contains(' ')
                || b.meaning.as_macro().is_some_and(|m| digits(m).contains(&day))
        };
        let passed: Vec<_> = (0..self.out.interner.len() as u32)
            .filter(|&i| changed(i) && self.env.peek(i).is_some_and(|b| dated(i, b)))
            .map(|i| (Sym(i), ALL, 0))
            .collect();
        self.clock_uses.borrow_mut().passed.extend(passed);
    }

    /// The document starts: what it uses is noted from here.
    pub(super) fn start_clock(&self) {
        if !self.env.touched.on() {
            self.env.touched.track(Vec::new(), self.env.touched.now().max(self.out.steps), self.out.steps);
        }
        self.clock_uses.borrow_mut().from.get_or_insert(self.env.touched.now());
    }

    pub(super) fn clock_use(&self) -> ClockUse {
        self.settle_clock();
        let uses = self.clock_uses.borrow();
        let from = uses.from.unwrap_or(0);
        let passed = uses.passed.iter().filter(|(sym, _, at)| self.env.last_use(*sym) > from.max(*at));
        if self.cfg.verbose >= 3 {
            let names: Vec<String> =
                passed.clone().map(|(sym, parts, _)| format!("{} {parts:b}", self.out.interner.cs(*sym))).collect();
            crate::util::progress::note!("satex: uses of the date {:b}, passed on in {names:?}", uses.parts);
        }
        let parts = match uses.from {
            Some(_) => passed.fold(uses.parts, |all, (_, parts, _)| all | parts),
            None => ALL,
        };
        let (values, date) = uses.set.clone().or(self.clock.map(said)).unwrap_or_default();
        ClockUse { now: uses.set.is_some(), values, date, parts, minutes: uses.minutes }
    }
}
