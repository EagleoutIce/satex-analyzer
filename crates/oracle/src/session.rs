//! A document kept open as the editor keeps it: one set of [`Checkpoints`], edited and taken back step by step.
//! [`Checked`] holds each step against a run that shares nothing, against the step before, and its work against the
//! places the edit reaches.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::mutant::*;
use super::mutate::{found_in, page, write};
use crate::analysis::facts::MeaningKind;
use crate::analysis::machine::{Analysis, Checkpoints, Machine};
use crate::engine::tex::Span;
use crate::linter::Kept;
use crate::project::config::Config;
use crate::queries::query::Record;

/// Takes the name of a run before it begins.
type Hear = Box<dyn Fn(String)>;

thread_local! {
    static HEAR: RefCell<Option<Hear>> = const { RefCell::new(None) };
}

/// `f`, with what each run of this thread is told to `hear` before it begins: a run without an end has its name out.
pub fn telling<T>(hear: Hear, f: impl FnOnce() -> T) -> T {
    HEAR.set(Some(hear));
    let out = f();
    HEAR.set(None);
    out
}

fn tell(what: impl FnOnce() -> String) {
    HEAR.with_borrow(|hear| {
        if let Some(hear) = hear {
            hear(what());
        }
    });
}

/// Where `span` stands: file, line and column.
pub fn at(analysis: &Analysis, span: Span) -> String {
    format!("{}:{}:{}", analysis.file_name(span.file), span.line, span.col)
}

/// What a run says, a line per fact: diagnostics, facts in recording order, TeX's step count
/// ([`Analysis::tex_steps`]), what each name calls, the typeset text and the rows `satex query typeset` shows of it. Not the run's own step
/// count: replayed kept effects leave theirs out, and which ones a run holds depends on its history.
pub fn said(analysis: &Analysis) -> Vec<String> {
    let name = |sym| analysis.interner.name(sym).to_string();
    // Vertices compare by what they are: numbers differ between runs that may rejoin.
    let meaning = |m: MeaningKind| match m {
        MeaningKind::Macro(id) => match analysis.graph.vertex(id) {
            Some(v) => format!("Macro({:?} {} {})", v.tag, name(v.name), at(analysis, v.span)),
            None => "Macro(?)".to_string(),
        },
        other => format!("{other:?}"),
    };
    let facts = &analysis.facts;
    let diagnostics = facts
        .diagnostics
        .iter()
        .map(|d| format!("{:?}|{}|{}|{}|{}", d.severity, d.code, at(analysis, d.span), d.count, d.message));
    let defs = facts
        .defs
        .iter()
        .map(|d| format!("def|{}|{}|{}|{}|{}", name(d.name), name(d.by), d.tag, at(analysis, d.span), d.certain));
    let expansions = facts
        .expansions
        .iter()
        .map(|e| format!("use|{}|{}|{}|{}", name(e.name), at(analysis, e.span), e.count, meaning(e.meaning)));
    let occurrences = facts.occurrences.iter().map(|o| format!("occ|{:?}|{}|{}", o.kind, o.key, at(analysis, o.span)));
    let summary = [format!("steps|{}", analysis.tex_steps()), format!("typeset|{}", analysis.typeset)];
    let mut out: Vec<String> = diagnostics.chain(defs).chain(expansions).chain(occurrences).chain(summary).collect();
    out.extend(keyed(analysis));
    let calls = analysis.calls.own().filter(|(_, to)| !to.is_empty());
    out.extend(
        calls.map(|(from, to)| format!("calls|{}|{:?}", name(from), to.into_iter().map(name).collect::<Vec<_>>())),
    );
    out.push(format!("paragraphs|{:?}", facts.text.pars));
    crate::queries::query::typeset_each(analysis, &mut |row| {
        out.push(format!("row|{}", serde_json::Value::Object(row)))
    });
    number_in_order(&mut out);
    out
}

/// Counts the serials of unknown numbers in `lines` in the order they appear. A serial only tells two numbers apart. It is
/// TeX's steps where the number was made, which may be off by a constant between two runs that say the same. One number
/// taken for another still differs.
fn number_in_order(lines: &mut [String]) {
    let mark = crate::engine::scan::TYPED_DIGITS.trim_start_matches('\u{2}');
    let mut seen: satex_core::fixed::HashMap<String, usize> = Default::default();
    for line in lines.iter_mut().filter(|l| l.contains(mark)) {
        let mut parts = line.split(mark);
        let mut out = parts.next().unwrap_or_default().to_string();
        for part in parts {
            // the interval, for a slice of a number that number's as well
            let range = part.find(|c: char| !(c.is_ascii_digit() || ".-@:".contains(c))).unwrap_or(part.len());
            out.extend([mark, &part[..range]]);
            let Some(tail) = part[range..].strip_prefix('#') else {
                out.push_str(&part[range..]);
                continue;
            };
            let end = tail.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(tail.len());
            let serial = tail[..end].trim_end_matches('.');
            let next = seen.len();
            let k = *seen.entry(serial.to_string()).or_insert(next);
            out.push_str(&format!("#{k}{}", &tail[serial.len()..]));
        }
        *line = out;
    }
}

/// Facts by place in the project's files, in place order: a resumed run writes the edited lines'
/// entries into the last run's tables. Package-file facts depend on what a cache served, which other
/// tests compare. Each graph vertex is found at its site, and sites follow the vertices the edit moved.
fn keyed(analysis: &Analysis) -> Vec<String> {
    let facts = &analysis.facts;
    let own = |at: &Span| analysis.project_file(at.file);
    let mut out: Vec<String> = Vec::new();
    let place = |at: &Span| self::at(analysis, *at);
    out.extend(facts.types.iter().filter(|(at, _)| own(at)).map(|(at, ty)| format!("type|{}|{ty:?}", place(at))));
    out.extend(facts.csnames.iter().filter(|(at, _)| own(at)).map(|(at, r)| format!("csname|{}|{r:?}", place(at))));
    out.extend(facts.slots.iter().filter(|(at, _)| own(at)).map(|(at, slot)| format!("slot|{}|{slot}", place(at))));
    out.extend(facts.spaces.iter().filter(|(at, _)| own(at)).map(|(at, m)| format!("space|{}|{m:?}", place(at))));
    out.extend(facts.kept_spaces.iter().filter(|(at, _)| own(at)).map(|(at, _)| format!("kept space|{}", place(at))));
    let read = facts.lines.keys().filter(|(file, _)| analysis.project_file(*file));
    out.extend(read.map(|(file, line)| format!("line|{}:{line}", analysis.file_name(*file))));
    out.sort();
    let graph = &analysis.graph;
    let lost = (graph.vertices.iter().enumerate())
        .filter(|(i, v)| graph.find(v.span, v.name, v.tag).map(|id| id.index()) != Some(*i))
        .map(|(i, v)| format!("vertex {i} not at its site {}", self::at(analysis, v.span)));
    out.extend(lost);
    out
}

/// The first place `a` and `b` differ, if they do.
pub fn first_difference(a: &[String], b: &[String]) -> Option<(usize, Option<String>, Option<String>)> {
    (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i)).map(|i| (i, a.get(i).cloned(), b.get(i).cloned()))
}

/// How two steps that must say the same differ.
pub fn differs(a: &Step, b: &Step) -> Option<String> {
    let show = |line: Option<String>| line.map_or("nothing".to_string(), |l| l.chars().take(SHOWN).collect());
    let (i, a, b) = first_difference(&a.said, &b.said)?;
    Some(format!("line {i}: {:?} where {:?} is right", show(a), show(b)))
}

/// Characters shown of a line that differs.
const SHOWN: usize = 400;

/// The edits that take `edits` back, once they are applied.
pub fn inverse(edits: &[Edit]) -> Vec<Edit> {
    let shift = |e: &Edit| -> isize {
        let before = edits.iter().filter(|o| o.file == e.file && o.at < e.at);
        before.map(|o| o.new.len() as isize - o.old.len() as isize).sum()
    };
    let back = |e: &Edit| Edit {
        file: e.file.clone(),
        at: e.at.saturating_add_signed(shift(e)),
        old: e.new.clone(),
        new: e.old.clone(),
    };
    edits.iter().map(back).collect()
}

/// The edits that make `then` of `now`, one per file, the last file first.
pub fn between(now: &Files, then: &Files) -> Vec<Edit> {
    let whole = |(name, old): (&String, &String)| {
        let new = then.get(name).filter(|new| *new != old)?.clone();
        Some(super::shrink::trimmed(&Edit { file: name.clone(), at: 0, old: old.clone(), new }))
    };
    now.iter().rev().filter_map(whole).collect()
}

/// `edits`, meant for the text before `done`, for the text after it. `None` where they touch.
pub fn after(edits: &[Edit], done: &[Edit]) -> Option<Vec<Edit>> {
    let moved = |e: &Edit| {
        let mut at = e.at;
        // each of `done` in turn, as it was applied
        for d in done.iter().filter(|d| d.file == e.file) {
            if d.at + d.old.len() < at {
                at = at + d.new.len() - d.old.len();
            } else if at + e.old.len() >= d.at {
                return None;
            }
        }
        Some(Edit { at, ..e.clone() })
    };
    edits.iter().map(moved).collect()
}

/// A document open in an editor.
pub struct Session<'c> {
    dir: PathBuf,
    main: String,
    disk: Files,
    states: Vec<Files>,
    /// The texts the kept state is of.
    ran: Files,
    cfg: &'c Config,
    checkpoints: Checkpoints<'c>,
    last: Option<(Rc<Analysis>, Kept)>,
    /// The clean run.
    pub analysis: Rc<Analysis>,
    base: Step,
    current: Step,
}

impl<'c> Session<'c> {
    /// `doc` written to `dir` and opened.
    pub fn open(doc: &Doc, dir: &Path, cfg: &'c Config) -> std::io::Result<Session<'c>> {
        tell(|| format!("{} opened", doc.id));
        write(dir, &doc.files)?;
        let mut checkpoints = Checkpoints::new(cfg).checked();
        let main = dir.join(&doc.main);
        let build = || Machine::build(&mut checkpoints, &doc.files[&doc.main], &main, cfg, true);
        let analysis = Rc::new(crate::analysis::machine::counting(build));
        let (rows, kept) = crate::linter::lint_document_keeping(&analysis, None);
        let base = step(dir, &analysis, &rows, &checkpoints);
        Ok(Session {
            dir: dir.to_path_buf(),
            main: doc.main.clone(),
            disk: doc.files.clone(),
            states: vec![doc.files.clone()],
            ran: doc.files.clone(),
            cfg,
            checkpoints,
            last: Some((analysis.clone(), kept)),
            analysis,
            current: base.clone(),
            base,
        })
    }

    /// The last run.
    pub fn last(&self) -> Rc<Analysis> {
        self.last.as_ref().map_or(&self.analysis, |(a, _)| a).clone()
    }

    /// What the last run says.
    pub fn said(&self) -> Step {
        self.current.clone()
    }

    fn now(&self) -> &Files {
        self.states.last().unwrap_or(&self.disk)
    }

    /// `f` with the texts unsaved, as the editor holds them, and the main file's.
    fn unsaved<T>(&self, files: &Files, f: impl FnOnce(&str, &Path) -> T) -> T {
        for (name, text) in files.iter().filter(|(n, t)| **n != self.main && self.disk.get(*n) != Some(t)) {
            crate::project::overlay::set(&self.dir.join(name), text.clone());
        }
        let out = f(&files[&self.main], &self.dir.join(&self.main));
        crate::project::overlay::clear();
        out
    }

    fn run(&mut self) -> Step {
        let files = self.now().clone();
        let mut checkpoints = std::mem::replace(&mut self.checkpoints, Checkpoints::new(self.cfg).checked());
        let last = self.last.take();
        let (analysis, rows, kept) = self.unsaved(&files, |text, main| {
            let analysis = Rc::new(Machine::build(&mut checkpoints, text, main, self.cfg, true));
            let prior = last.as_ref().map(|(a, kept)| (&**a, kept));
            let (rows, kept) = crate::linter::lint_document_keeping(&analysis, prior);
            (analysis, rows, kept)
        });
        let c = &checkpoints;
        let place = |path: &str, line: u32| (self.name(path), line);
        let edited = files.iter().find_map(|(name, now)| {
            let was = self.ran.get(name).filter(|was| *was != now)?;
            Some((name.clone(), 1 + was.lines().zip(now.lines()).take_while(|(a, b)| a == b).count() as u32))
        });
        let work = Work {
            ran: c.ran.0,
            all: c.ran.1,
            placed: c.placed,
            skipped: c.skipped,
            edited,
            entered: c.entered.as_ref().map(|(path, line)| place(path, *line)),
            resumed: c.resumed.as_ref().map(|(path, line)| place(path, *line)),
            met: c.converged.as_ref().map(|(path, line, _)| place(path, *line)),
            stood: kept.stood.clone(),
            apart: kept.apart.clone(),
            opened: c.looked().iter().map(|p| p.to_string_lossy().into_owned()).collect(),
        };
        let made = Step { work: Some(work), line_steps: BTreeMap::new(), ..step(&self.dir, &analysis, &rows, c) };
        (self.checkpoints, self.last, self.ran) = (checkpoints, Some((analysis, kept)), files);
        self.current = made.clone();
        made
    }

    /// `path` as [`Files`] names it.
    fn name(&self, path: &str) -> String {
        named(&self.dir, path)
    }

    /// The build of the texts after `edits`, stopped for a newer text at its `asks`-th question whether it is stale:
    /// whether it was. The texts stay, the next step is that newer text.
    pub fn overtaken(&mut self, edits: &[Edit], asks: u32) -> bool {
        tell(|| format!("overtaken at question {asks}: {edits:?}"));
        let files = apply(self.now(), edits);
        let mut checkpoints = std::mem::replace(&mut self.checkpoints, Checkpoints::new(self.cfg).checked());
        let asked = Cell::new(0);
        let stale = Box::new(move || asked.replace(asked.get() + 1) >= asks);
        let stopped = self.unsaved(&files, |text, main| {
            let build = || Machine::build(&mut checkpoints, text, main, self.cfg, true);
            crate::analysis::probe::cancellable(stale, build).1
        });
        self.checkpoints = checkpoints;
        stopped
    }
}

/// `path` as [`Files`] names it, where it lies below `dir`.
fn named(dir: &Path, path: &str) -> String {
    Path::new(path).strip_prefix(dir).map_or(path.to_string(), |p| p.to_string_lossy().into_owned())
}

/// What a run says, with its findings and the files beside the document it looked for.
fn step(dir: &Path, analysis: &Analysis, rows: &[Record], checkpoints: &Checkpoints) -> Step {
    let mut lines = said(analysis);
    // How many steps TeX takes is counted, not run, where a run took a part of an earlier one.
    lines.retain(|l| !l.starts_with("steps|"));
    lines.push(page(analysis));
    lines.extend(rows.iter().map(|r| format!("finding|{}", serde_json::Value::Object(r.clone()))));
    let looked = checkpoints.looked();
    let beside: std::collections::BTreeSet<_> = looked.iter().filter(|p| p.starts_with(dir)).collect();
    lines.extend(beside.iter().map(|p| format!("looked|{}", p.display())));
    let steps = analysis.read_steps();
    let line_steps =
        steps.iter().map(|(&(file, line), &n)| ((named(dir, analysis.file_name(file)), line), n)).collect();
    Step { found: found_in(rows, dir), said: lines, line_steps, work: None }
}

impl Runner for Session<'_> {
    fn base(&self) -> &Step {
        &self.base
    }

    fn edit(&mut self, edits: &[Edit]) -> Step {
        self.states.push(apply(self.now(), edits));
        self.run()
    }

    fn undo(&mut self) -> Step {
        assert!(self.states.len() > 1, "nothing to take back");
        self.states.pop();
        self.run()
    }

    fn fresh(&mut self) -> Step {
        let files = self.now().clone();
        self.unsaved(&files, |text, main| {
            let mut checkpoints = Checkpoints::new(self.cfg).checked();
            let build = || Machine::build(&mut checkpoints, text, main, self.cfg, true);
            let analysis = crate::analysis::machine::counting(build);
            step(&self.dir, &analysis, &crate::linter::lint_document(&analysis), &checkpoints)
        })
    }
}

/// What a [`Checked`] counted.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    pub steps: usize,
    /// Steps held against a fresh run.
    pub fresh: usize,
    /// Steps that met the last run's state past the edit.
    pub met: usize,
    /// Runs stopped for a newer text.
    pub overtaken: usize,
    /// Steps run, and those full runs take.
    pub ran: (u64, u64),
}

impl std::ops::AddAssign for Tally {
    fn add_assign(&mut self, o: Tally) {
        (self.steps, self.fresh, self.met) = (self.steps + o.steps, self.fresh + o.fresh, self.met + o.met);
        self.overtaken += o.overtaken;
        self.ran = (self.ran.0 + o.ran.0, self.ran.1 + o.ran.1);
    }
}

/// A runner whose every step is held against what must be true of it (`target` of [`super::mutate::sweep`]).
/// An undo says what the step before the edit said. One edit in `share` says what a fresh run says.
/// A step runs no more than a full run, and for an edit of local effect no more than the lines from where it
/// went on to where it met the last run.
pub struct Checked<R: Runner> {
    pub runner: R,
    doc: String,
    share: u64,
    seed: u64,
    /// The mutant the next edit applies, where the caller knows it.
    pub told: Rc<RefCell<Option<Mutant>>>,
    /// What stands applied, with what each step said.
    chain: Vec<(Mutant, Step)>,
    /// All edits so far, those that took one back included.
    pub past: Vec<Mutant>,
    /// Where the last step's edit stood: a second step there finds its states placed.
    place: Option<(String, u32)>,
    pub failures: Vec<Failure>,
    pub tally: Tally,
}

impl<R: Runner> Checked<R> {
    pub fn new(runner: R, doc: &str, (share, seed): (u64, u64)) -> Checked<R> {
        let (told, chain, past) = (Rc::default(), Vec::new(), Vec::new());
        let (failures, tally) = (Vec::new(), Tally::default());
        Checked { runner, doc: doc.to_string(), share, seed, told, chain, past, place: None, failures, tally }
    }

    /// Applies `m`.
    pub fn apply(&mut self, m: &Mutant) -> Step {
        *self.told.borrow_mut() = Some(m.clone());
        self.edit(&m.edits)
    }

    /// Names the run that begins: what stands applied, `next` on top.
    fn tell(&self, how: &str, next: Option<&Mutant>) {
        let steps = self.chain.iter().map(|(m, _)| m).chain(next).map(|m| format!("{} {:?}", m.place(""), m.edits));
        tell(|| format!("{} {how}: {}", self.doc, steps.collect::<Vec<_>>().join(" then ")));
    }

    pub fn fail(&mut self, kind: Kind, what: String) {
        let chain = self.chain.iter().map(|(m, _)| m.clone()).collect();
        self.failures.push(Failure { doc: self.doc.clone(), chain, kind, what });
    }

    /// The step before the last edit standing.
    fn before(&self) -> &Step {
        match self.chain.len() {
            0 | 1 => self.runner.base(),
            n => &self.chain[n - 2].1,
        }
    }

    /// A step says what a fresh run of the same texts says: whether it was asked.
    pub fn against_fresh(&mut self, step: &Step) -> Step {
        self.tell("run afresh", None);
        let fresh = self.runner.fresh();
        self.tally.fresh += 1;
        if let Some(how) = differs(step, &fresh) {
            self.fail(Kind::Incremental, format!("not what a fresh run says, {how}"));
        }
        fresh
    }

    /// The bounds of a step's work. `full`: the steps per line of a full run of its texts, where counted.
    fn against_bounds(&mut self, m: &Mutant, step: &Step, full: Option<&BTreeMap<(String, u32), u64>>, again: bool) {
        let Some(w) = &step.work else { return };
        self.tally.steps += 1;
        self.tally.met += usize::from(w.met.is_some());
        self.tally.ran = (self.tally.ran.0 + w.ran, self.tally.ran.1 + w.all);
        let mut wrong = Vec::new();
        if w.ran > w.all {
            wrong.push(format!("ran {} of {} steps", w.ran, w.all));
        }
        // A name renamed where it is defined and used is another name of the run: every answer names names.
        if m.class == Class::Nothing && m.edits.len() == 1 && w.stood.is_empty() {
            wrong.push(format!("an edit TeX does not see, and every rule ran again: {}", w.apart));
        }
        if let (Some((edited, at)), Some((file, from))) = (&w.edited, &w.entered)
            && file == edited
            && from > at
        {
            wrong.push(format!("went on at line {from}, past the first changed line {at}"));
        }
        if let (Some(full), Some((file, from))) = (full, &w.resumed) {
            // Past a stretch it only skipped, the run took the lines to the end itself.
            let met = w.met.as_ref().filter(|(f, _)| f == file && w.skipped == 0);
            let to = met.map_or(u32::MAX, |(_, line)| *line);
            // in another file than it met: the lines of both count, which the run of one file bounds
            let between = |f: &String, line: u32| f != file || (*from..=to).contains(&line);
            let most: u64 = full.iter().filter(|((f, line), _)| between(f, *line)).map(|(_, n)| n).sum();
            if again && m.class != Class::Global && w.ran > most {
                wrong.push(format!(
                    "ran {} steps where the lines {from} to {:?} take {most} (met {:?}, placed {})",
                    w.ran,
                    w.met.as_ref().map(|(_, l)| l),
                    w.met,
                    w.placed
                ));
            }
        }
        for what in wrong {
            self.fail(Kind::Work, what);
        }
    }

    /// Whether the edit `m` is one of the share held against a fresh run.
    fn picked(&self, m: &Mutant) -> bool {
        pick(self.seed ^ self.past.len() as u64, self.share, &self.doc, m)
    }
}

/// A mutant for edits nobody named.
pub fn unnamed(op: &str, edits: &[Edit], files: &Files, class: Class) -> Mutant {
    let first = edits.iter().min_by_key(|e| (&e.file, e.at));
    let (file, at) = first.map_or((String::new(), 0), |e| (e.file.clone(), e.at));
    let head = files.get(&file).and_then(|t| t.get(..at)).unwrap_or_default();
    let line = head.matches('\n').count() as u32 + 1;
    let col = head.rsplit('\n').next().unwrap_or_default().chars().count() as u32 + 1;
    Mutant { op: op.to_string(), v: 0, file, line, col, edits: edits.to_vec(), class }
}

impl<R: Runner> Runner for Checked<R> {
    fn base(&self) -> &Step {
        self.runner.base()
    }

    fn edit(&mut self, edits: &[Edit]) -> Step {
        let told = self.told.borrow_mut().take().filter(|m| m.edits == edits);
        let m = told.unwrap_or_else(|| unnamed("edit", edits, &Files::new(), Class::Global));
        let here = Some((m.file.clone(), m.line));
        let again = std::mem::replace(&mut self.place, here.clone()) == here;
        self.tell("edited", Some(&m));
        let step = self.runner.edit(edits);
        let picked = self.picked(&m);
        self.past.push(m.clone());
        self.chain.push((m.clone(), step.clone()));
        let fresh = picked.then(|| self.against_fresh(&step));
        self.against_bounds(&m, &step, fresh.as_ref().map(|f| &f.line_steps), again);
        step
    }

    fn undo(&mut self) -> Step {
        self.tell("taken back", None);
        let step = self.runner.undo();
        let was = self.before().clone();
        if let Some(how) = differs(&step, &was) {
            self.fail(Kind::Incremental, format!("taken back, not what was said before, {how}"));
        }
        if let Some((m, _)) = self.chain.last().cloned() {
            let counted = Some(&was.line_steps).filter(|s| !s.is_empty());
            // the edit placed its states
            self.against_bounds(&m, &step, counted, true);
            let edits = inverse(&m.edits);
            self.past.push(Mutant { op: format!("undo-{}", m.op), edits, ..m });
        }
        self.chain.pop();
        step
    }

    fn fresh(&mut self) -> Step {
        self.runner.fresh()
    }
}

/// Whether `chain`, applied to a newly opened document, ends otherwise than a fresh run, and how.
pub fn replay(doc: &Doc, files: &Files, chain: &[Mutant], dir: &Path, cfg: &Config) -> Option<String> {
    replayed(doc, files, chain, dir, cfg)?.0
}

/// [`replay`], with the steps the fresh run took. `None` where a budget cut a run: the cut need not fall alike.
fn replayed(doc: &Doc, files: &Files, chain: &[Mutant], dir: &Path, cfg: &Config) -> Option<(Option<String>, u64)> {
    let _ = std::fs::remove_dir_all(dir);
    let mut session = Session::open(&Doc { files: files.clone(), ..doc.clone() }, dir, cfg).ok()?;
    let mut last = None;
    for m in chain {
        if session.last().exhausted {
            return None;
        }
        tell(|| format!("{} reduced: {files:?} with {:?}", doc.id, m.edits));
        last = Some(session.edit(&m.edits));
    }
    let (last, analysis) = (last?, session.last());
    if analysis.exhausted {
        return None;
    }
    Some((differs(&last, &session.fresh()), analysis.tex_steps()))
}

/// Steps [`reduced`] takes about at most, a try counted as runs of the whole document: per edit, the opening and the
/// fresh one. A document of 26M steps held a test for hours.
const REDUCING: u64 = 1_000_000_000;

/// How many times the steps of the whole document a part of it may take: a part that lost a brace may loop.
const RUNAWAY: u64 = 4;

/// The smallest document and chain found that still end otherwise than a fresh run, as text to paste into a test.
/// `None` where the chain alone does not repeat it.
pub fn reduced(doc: &Doc, chain: &[Mutant], dir: &Path, cfg: &Config) -> Option<String> {
    let (how, steps) = replayed(doc, &doc.files, chain, dir, cfg)?;
    how?;
    let mut cfg = cfg.clone();
    cfg.limits.steps = cfg.limits.steps.min(steps.saturating_mul(RUNAWAY));
    let left = Cell::new(REDUCING);
    let fails = |files: &Files, chain: &[Mutant]| {
        let Some(less) = left.get().checked_sub(steps.saturating_mul(chain.len() as u64 + 2)) else { return false };
        left.set(less);
        replay(doc, files, chain, dir, &cfg).is_some()
    };
    let (files, chain) = super::shrink::smallest(&doc.files, chain, &fails);
    let how = replay(doc, &files, &chain, dir, &cfg).unwrap_or_default();
    let texts: String = files.iter().map(|(name, text)| format!("--- {name}\n{text}")).collect();
    let edits: String = chain.iter().flat_map(|m| &m.edits).map(|e| format!("{e:?}\n")).collect();
    Some(format!("{texts}--- edits\n{edits}--- {how}"))
}

#[cfg(test)]
mod tests {
    /// Bug pinned: the numbers of pgf's PDF objects, all made 60 steps later in the kept run (CI, tikz/names-anchors).
    #[test]
    fn unknown_numbers_compare_by_which_are_one() {
        let said = |names: [&str; 3]| {
            let mut lines = names.map(|n| format!("occ|\u{2}unknown digits:0..8#{n} R")).to_vec();
            super::number_in_order(&mut lines);
            lines
        };
        let fresh = said(["3.205.0", "3.227.0", "3.205.0"]);
        assert_eq!(fresh, said(["3.265.0", "3.287.0", "3.265.0"]));
        assert_ne!(fresh, said(["3.265.0", "3.287.0", "3.287.0"]), "tied to the other");
        assert_ne!(fresh, said(["3.265.0", "3.287.0", "3.309.0"]), "split in two");
    }
}
