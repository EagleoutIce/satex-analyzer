//! What a lint leaves for the next one. An answer about a run (a rule's findings, an index the rules share) hangs on
//! what was read to make it: parts of the run ([`crate::util::seen`]), lines of its files ([`crate::text::Reads`]),
//! what was asked of the disk ([`crate::project::overlay`]) and other answers. Each is noted by the way to it, no rule
//! says what it reads. While all of it is alike the answer stands.

use std::cell::{OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use super::fix::{Read, Sources};
use super::shared::{Derived, Shared};
use crate::analysis::machine::Analysis;
use crate::engine::tex::Interner;
use crate::fixed::{HashMap, HashSet};
use crate::project::overlay;
use crate::queries::query::Record;
use crate::util::seen::{self, Parts};

#[derive(Default)]
pub struct Basis {
    pub(super) parts: Parts,
    missed: HashSet<Box<str>>,
    pub(super) files: Vec<Read>,
    pub(super) disk: Vec<overlay::Read>,
    pub(super) made: Vec<Rc<Basis>>,
}

impl Basis {
    fn is_empty(&self) -> bool {
        self.files.is_empty() && self.made.is_empty() && self.missed.is_empty()
    }
}

/// Every asker hangs on what the answer was made of.
pub struct Once<T>(OnceCell<(T, Rc<Basis>)>);

impl<T> Default for Once<T> {
    fn default() -> Self {
        Once(OnceCell::new())
    }
}

impl<T> Once<T> {
    pub(crate) fn get_or_init(&self, sources: &Sources, make: impl FnOnce() -> T) -> &T {
        let (answer, basis) = self.0.get_or_init(|| sources.basis(make));
        sources.hang(basis);
        answer
    }
}

pub struct Kept {
    pub(super) run: u64,
    rules: HashMap<&'static str, (Vec<Record>, Rc<Basis>)>,
    shared: Shared,
    pub stood: Vec<&'static str>,
    pub ran: Vec<(&'static str, String)>,
    pub apart: String,
    pub(super) noting: bool,
    pub(super) beside_raised: bool,
}

impl Kept {
    pub(super) fn of(analysis: &Analysis) -> Kept {
        let (rules, shared, stood, ran, apart) = Default::default();
        Kept { run: analysis.run, rules, shared, stood, ran, apart, noting: false, beside_raised: false }
    }

    pub(super) fn noting(analysis: &Analysis) -> Kept {
        Kept { noting: true, ..Kept::of(analysis) }
    }

    pub(super) fn share(&mut self, made: Shared, last: Option<&Last>) {
        self.shared = made;
        let Some(last) = last else { return };
        for (id, (answer, basis)) in &last.kept.shared {
            if !self.shared.contains_key(id) && last.alike(basis) {
                self.shared.insert(id.clone(), (answer.clone(), basis.clone()));
            }
        }
    }

    pub(super) fn keep(&mut self, rule: &'static str, found: &[Record], basis: Rc<Basis>) {
        self.rules.insert(rule, (found.to_vec(), basis));
    }
}

pub(super) struct Last<'a> {
    kept: &'a Kept,
    sources: &'a Sources,
    names: &'a Interner,
    apart: Parts,
    known: RefCell<HashMap<*const Basis, bool>>,
    disk: RefCell<HashMap<(PathBuf, overlay::Asked, u64), bool>>,
}

impl<'a> Last<'a> {
    pub(super) fn of(
        analysis: &'a Analysis,
        prior: (&Analysis, &'a Kept),
        sources: &'a Sources,
    ) -> (String, Option<Last<'a>>) {
        let (run, kept) = prior;
        let apart = match kept.run == run.run {
            true => analysis.apart(run),
            false => Err("another run linted".into()),
        };
        let (known, disk) = Default::default();
        match apart {
            Ok(apart) => (
                seen::names(apart & !seen::OPEN),
                Some(Last { kept, sources, names: &analysis.interner, apart, known, disk }),
            ),
            Err(what) => (format!("{what} (nothing stands)"), None),
        }
    }

    pub(super) fn stands(&self, rule: &str) -> Option<&'a (Vec<Record>, Rc<Basis>)> {
        self.kept.rules.get(rule).filter(|(_, basis)| self.alike(basis))
    }

    pub(super) fn shared(&self, id: &(std::any::TypeId, String)) -> Option<Derived> {
        self.kept.shared.get(id).filter(|(_, basis)| self.alike(basis)).cloned()
    }

    fn alike(&self, basis: &Rc<Basis>) -> bool {
        if let Some(&known) = self.known.borrow().get(&Rc::as_ptr(basis)) {
            return known;
        }
        let alike = basis.parts & self.apart == 0
            && !basis.missed.iter().any(|name| self.met(name))
            && basis.files.iter().all(|read| self.sources.same(read))
            && basis.disk.iter().all(|r| self.holds(r))
            && basis.made.iter().all(|made| self.alike(made));
        if alike {
            overlay::logged_again(&basis.disk);
        }
        self.known.borrow_mut().insert(Rc::as_ptr(basis), alike);
        alike
    }

    pub(super) fn why(&self, rule: &str) -> String {
        let Some((_, basis)) = self.kept.rules.get(rule) else { return "not kept".into() };
        let (mut parts, mut other, mut todo) = (0, Vec::new(), vec![basis]);
        while let Some(basis) = todo.pop() {
            if self.alike(basis) {
                continue;
            }
            parts |= basis.parts & self.apart;
            other.extend(basis.files.iter().filter(|f| !self.sources.same(f)).map(|f| f.path().to_string()));
            other.extend(basis.missed.iter().filter(|name| self.met(name)).map(|name| format!("the name `{name}`")));
            other.extend((!basis.disk.iter().all(|r| self.holds(r))).then(|| "the disk".into()));
            todo.extend(&basis.made);
        }
        other.extend((parts != 0).then(|| seen::names(parts)));
        other.sort_unstable();
        other.dedup();
        other.join(", ")
    }

    fn holds(&self, r: &overlay::Read) -> bool {
        let key = (r.path.clone(), r.asked, r.print);
        *self.disk.borrow_mut().entry(key).or_insert_with(|| r.holds())
    }

    fn met(&self, name: &str) -> bool {
        self.apart & seen::NAMES != 0 && self.names.lookup(name).is_some()
    }
}

impl Sources {
    /// What was read before stays noted for an enclosing caller.
    pub(crate) fn basis<T>(&self, f: impl FnOnce() -> T) -> (T, Rc<Basis>) {
        if !self.noting.get() {
            return (f(), Rc::default());
        }
        let before = self.taken();
        let (out, disk) = overlay::held(f);
        overlay::logged_again(&disk);
        let basis = Rc::new(Basis { disk, ..self.taken() });
        seen::note(before.parts);
        if !before.is_empty() {
            self.hang(&Rc::new(before));
        }
        (out, basis)
    }

    pub(crate) fn hang(&self, basis: &Rc<Basis>) {
        if !self.noting.get() {
            return;
        }
        let mut made = self.made.borrow_mut();
        if !made.iter().any(|b| Rc::ptr_eq(b, basis)) {
            made.push(basis.clone());
        }
    }

    fn taken(&self) -> Basis {
        let (parts, missed) = seen::noted();
        Basis { parts, missed, files: self.read(), disk: Vec::new(), made: self.made.take() }
    }
}
