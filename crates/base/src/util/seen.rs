//! Which parts of a run an answer read. The parts an edit may change alone are [`Seen`]: the way to one notes it, so
//! no reader says what it reads. [`crate::analysis::machine::Analysis::apart`] tells which of them differ between two
//! runs, and whether every other part is alike.

use std::cell::{Cell, RefCell};

use crate::fixed::HashSet;

pub type Parts = u32;

pub const TEXT: Parts = 1;
pub const SPACES: Parts = 1 << 1;
pub const LINES: Parts = 1 << 2;
pub const TYPES: Parts = 1 << 3;
pub const FONTS_OF_LENGTHS: Parts = 1 << 4;
pub const OVERFULL: Parts = 1 << 5;
pub const QUANTITIES: Parts = 1 << 6;
pub const CSNAMES: Parts = 1 << 7;
pub const READS: Parts = 1 << 8;
pub const LITERALS: Parts = 1 << 9;
pub const EXPANSIONS: Parts = 1 << 10;
pub const OCCURRENCES: Parts = 1 << 11;
pub const VERTICES: Parts = 1 << 12;
pub const ENV: Parts = 1 << 13;
pub const STEPS: Parts = 1 << 14;
pub const BUILD: Parts = 1 << 15;
pub const EDGES: Parts = 1 << 16;
pub const NAMES: Parts = 1 << 17;
pub const NAMES_HELD: Parts = 1 << 18;
pub const FONTS_SET: Parts = 1 << 19;
pub const DEFINITIONS: Parts = 1 << 20;
pub const CALLS: Parts = 1 << 21;
pub const GROUPS: Parts = 1 << 22;
pub const DIAGNOSTICS: Parts = 1 << 23;
pub const FOOTPRINTS: Parts = 1 << 24;
/// Never cleared: an answer kept from another ask, or cut by a limit, is alike in no later run.
pub const OPEN: Parts = 1 << 31;

pub fn names(parts: Parts) -> String {
    const WORDS: [&str; 25] = [
        "text",
        "spaces",
        "lines",
        "types",
        "fonts of lengths",
        "overfull lines",
        "quantities",
        "names formed",
        "names read",
        "literals",
        "expansions",
        "occurrences",
        "vertices",
        "bindings",
        "steps",
        "earlier runs",
        "edges",
        "names met",
        "names no longer met",
        "fonts set",
        "definitions",
        "calls",
        "groups",
        "diagnostics",
        "footprints",
    ];
    let words = WORDS.iter().enumerate().filter(|(i, _)| parts >> i & 1 == 1).map(|(_, name)| *name);
    let open = (parts & OPEN != 0).then_some("an answer no run is sure of");
    words.chain(open).collect::<Vec<_>>().join(", ")
}

thread_local! {
    static NOTED: Cell<Parts> = const { Cell::new(0) };
    static MISSED: RefCell<Option<HashSet<Box<str>>>> = const { RefCell::new(None) };
}

pub fn note(parts: Parts) {
    NOTED.set(NOTED.get() | parts);
}

pub fn missed(name: &str) {
    MISSED.with_borrow_mut(|missed| {
        if let Some(missed) = missed.as_mut().filter(|missed| !missed.contains(name)) {
            missed.insert(name.into());
        }
    });
}

pub fn own<T>(run: impl FnOnce() -> T) -> T {
    struct Around(Parts, Option<HashSet<Box<str>>>);
    impl Drop for Around {
        fn drop(&mut self) {
            NOTED.set(self.0 | NOTED.get() & OPEN);
            MISSED.set(self.1.take());
        }
    }
    let _around = Around(NOTED.get(), MISSED.take());
    run()
}

pub fn noting(on: bool) {
    MISSED.set(on.then(HashSet::default));
}

pub fn noted() -> (Parts, HashSet<Box<str>>) {
    (NOTED.take(), MISSED.with_borrow_mut(|missed| missed.as_mut().map(std::mem::take)).unwrap_or_default())
}

pub fn apart<T>(run: impl FnOnce() -> T) -> (T, Parts, HashSet<Box<str>>) {
    let around = (NOTED.take(), MISSED.replace(Some(HashSet::default())));
    let answer = run();
    let parts = NOTED.replace(around.0);
    (answer, parts, MISSED.replace(around.1).unwrap_or_default())
}

#[derive(Clone, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Seen<T, const PARTS: Parts>(T);

impl<T, const PARTS: Parts> std::ops::Deref for Seen<T, PARTS> {
    type Target = T;
    fn deref(&self) -> &T {
        note(PARTS);
        &self.0
    }
}

impl<T, const PARTS: Parts> std::ops::DerefMut for Seen<T, PARTS> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

impl<T, const PARTS: Parts> Seen<T, PARTS> {
    pub fn unnoted(&self) -> &T {
        &self.0
    }
}

impl<T, const PARTS: Parts> From<T> for Seen<T, PARTS> {
    fn from(part: T) -> Self {
        Seen(part)
    }
}

impl<T: IntoIterator, const PARTS: Parts> IntoIterator for Seen<T, PARTS> {
    type Item = T::Item;
    type IntoIter = T::IntoIter;
    fn into_iter(self) -> T::IntoIter {
        note(PARTS);
        self.0.into_iter()
    }
}

impl<'a, T, const PARTS: Parts> IntoIterator for &'a Seen<T, PARTS>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        (&**self).into_iter()
    }
}

pub mod flat {
    use super::{Parts, Seen};
    use crate::fixed::Chunked;

    pub fn serialize<S, T, const PARTS: Parts>(v: &Seen<Chunked<T>, PARTS>, s: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
        T: serde::Serialize + Clone + 'static,
    {
        crate::fixed::flat::serialize(&v.0, s)
    }

    pub fn deserialize<'de, D, T, const PARTS: Parts>(d: D) -> Result<Seen<Chunked<T>, PARTS>, D::Error>
    where
        D: serde::Deserializer<'de>,
        T: serde::Deserialize<'de> + Clone + 'static,
    {
        crate::fixed::flat::deserialize(d).map(Seen)
    }
}
