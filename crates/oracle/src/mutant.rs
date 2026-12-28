//! What the two halves of the mutation harness share: a clean document changed at one place, what a run found in it,
//! and what a runner of such changes does ([`super::mutate`] says what must follow, `session` how a kept state takes them).

use std::collections::BTreeMap;

use crate::util::digest::bytes_hash;

pub type Files = BTreeMap<String, String>;

#[derive(Clone, Debug)]
pub struct Doc {
    pub id: String,
    pub main: String,
    pub files: Files,
    pub engine: String,
    pub runs: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Edit {
    pub file: String,
    pub at: usize,
    pub old: String,
    pub new: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    Nothing,
    Local,
    Global,
}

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
    pub related: Vec<(String, u32)>,
}

#[derive(Clone, Debug, Default)]
pub struct Work {
    pub ran: u64,
    pub all: u64,
    pub placed: u64,
    pub skipped: u64,
    pub edited: Option<(String, u32)>,
    pub entered: Option<(String, u32)>,
    pub resumed: Option<(String, u32)>,
    pub met: Option<(String, u32)>,
    pub stood: Vec<&'static str>,
    pub apart: String,
    pub opened: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Step {
    pub found: Vec<Found>,
    pub said: Vec<String>,
    pub line_steps: BTreeMap<(String, u32), u64>,
    pub work: Option<Work>,
}

pub trait Runner {
    fn base(&self) -> &Step;
    fn edit(&mut self, edits: &[Edit]) -> Step;
    fn undo(&mut self) -> Step;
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
    pub fn command(&self) -> String {
        let places: Vec<String> = self.chain.iter().map(|m| format!("'{}'", m.place(""))).collect();
        format!("satex-oracle --mutants run {} {}", self.doc, places.join(" --then "))
    }
}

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

pub fn pick(seed: u64, share: u64, doc: &str, m: &Mutant) -> bool {
    share <= 1
        || bytes_hash(format!("{seed}|{doc}|{}|{}|{}:{}", m.op, m.file, m.line, m.col).as_bytes()).is_multiple_of(share)
}
