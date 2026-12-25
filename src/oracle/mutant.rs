//! What the two halves of the mutation harness share: a clean document changed at one place, what a run found in it,
//! and what a runner of such changes does ([`super::mutate`] says what must follow, `session` how a kept state takes them).

use std::collections::BTreeMap;

use crate::util::digest::bytes_hash;

/// File name beside the main file → text.
pub type Files = BTreeMap<String, String>;

/// A document, by `AREA/NAME`.
#[derive(Clone, Debug)]
pub struct Doc {
    pub id: String,
    pub main: String,
    pub files: Files,
    pub engine: String,
    pub runs: u8,
}

/// `old` at byte `at` of `file` becomes `new`. A mutant's edits are sorted by (file, at) descending, so they apply in order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Edit {
    pub file: String,
    pub at: usize,
    pub old: String,
    pub new: String,
}

/// What an edit may reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    Nothing,
    Local,
    Global,
}

/// An operator applied at one place. `v` is the hash of what makes its edit (find, where, unless, put).
#[derive(Clone, Debug)]
pub struct Mutant {
    pub op: String,
    pub v: u32,
    pub file: String,
    pub line: u32,
    pub col: u32,
    pub edits: Vec<Edit>,
    pub class: Class,
}

impl Mutant {
    /// `ref-typo@12:9`, with the file where it is not the main one.
    pub fn place(&self, main: &str) -> String {
        match self.file == main {
            true => format!("{}@{}:{}", self.op, self.line, self.col),
            false => format!("{}@{}:{}:{}", self.op, self.file, self.line, self.col),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Found {
    pub code: String,
    pub severity: String,
    pub file: String,
    pub line: u32,
    pub col: u32,
    pub message: String,
    /// The other places it is about, by path and line.
    pub related: Vec<(String, u32)>,
}

/// What a resumed run did. `None` in a fresh run's step.
#[derive(Clone, Debug, Default)]
pub struct Work {
    pub ran: u64,
    pub all: u64,
    pub placed: u64,
    pub skipped: u64,
    /// The first line that differs from the text the kept state is of.
    pub edited: Option<(String, u32)>,
    /// Where the build's first run resumed, and where its last one did.
    pub entered: Option<(String, u32)>,
    pub resumed: Option<(String, u32)>,
    pub met: Option<(String, u32)>,
    pub stood: Vec<&'static str>,
    /// How the run differs from the last one linted, in words ([`crate::linter::kept::Kept::apart`]).
    pub apart: String,
    pub opened: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Step {
    pub found: Vec<Found>,
    /// What the run says, a line per fact. A line `page|…` holds the text of the page ([`super::mutate::page`]).
    pub said: Vec<String>,
    /// The run's steps by the line it was reading, where it counted them.
    pub line_steps: BTreeMap<(String, u32), u64>,
    pub work: Option<Work>,
}

pub trait Runner {
    fn base(&self) -> &Step;
    /// The texts after `edits`, on whatever state the runner keeps.
    fn edit(&mut self, edits: &[Edit]) -> Step;
    /// Takes the last `edit` back.
    fn undo(&mut self) -> Step;
    /// A run of the current texts that shares nothing.
    fn fresh(&mut self) -> Step;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Missed,
    Extra,
    Moved,
    Lost,
    SiteLost,
    Unrecorded,
    Stale,
    Incremental,
    Work,
    Order,
}

#[derive(Clone, Debug)]
pub struct Failure {
    pub doc: String,
    pub chain: Vec<Mutant>,
    pub kind: Kind,
    pub what: String,
}

impl Failure {
    /// Runs this chain alone.
    pub fn command(&self) -> String {
        let places: Vec<String> = self.chain.iter().map(|m| format!("'{}'", m.place(""))).collect();
        format!("satex-oracle --mutants run {} {}", self.doc, places.join(" --then "))
    }
}

/// `files` after `edits`. Panics where an `old` does not stand at its place.
pub fn apply(files: &Files, edits: &[Edit]) -> Files {
    let mut out = files.clone();
    for e in edits {
        let text = out.get_mut(&e.file).unwrap_or_else(|| panic!("no file {}", e.file));
        let to = e.at + e.old.len();
        assert_eq!(text.get(e.at..to), Some(e.old.as_str()), "{} at byte {}", e.file, e.at);
        text.replace_range(e.at..to, &e.new);
    }
    out
}

/// Whether the seed picks this mutant for a share of one in `share`. A site's choice does not move when others come.
pub fn pick(seed: u64, share: u64, doc: &str, m: &Mutant) -> bool {
    share <= 1
        || bytes_hash(format!("{seed}|{doc}|{}|{}|{}:{}", m.op, m.file, m.line, m.col).as_bytes()).is_multiple_of(share)
}
