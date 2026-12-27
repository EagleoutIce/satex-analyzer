//! Early lints: rules whose [`Needs`] stop short of the run read a sketch of the document
//! first. The sketch takes files, verbatim bodies, labels, references, citations, packages
//! and graphics from the commands `lints.early` lists, with their standard meaning (assumption
//! `early-standard-names`). Its findings are provisional: the run confirms or
//! [`retracts`](retracted) them.

use crate::util::ends::{TEX, class_file, package_file};
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::analysis::facts::{Load, LoadStatus, Occurrence};
use crate::analysis::machine::Analysis;
use crate::engine::builtins::{LoadKind, OccKind};
use crate::engine::tex::{FileId, Span};
use crate::linter::Needs;
use crate::project::config::{Config, Early};
use crate::queries::query::Record;

/// Each control word call in `code` with a braced argument: its backslash, name, first `[…]`, argument.
fn calls(code: &str) -> Vec<(usize, &str, Option<&str>, &str)> {
    let mut out = Vec::new();
    for (at, _) in code.match_indices('\\') {
        let rest = &code[at + 1..];
        let name = &rest[..rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len())];
        let mut tail = rest[name.len()..].trim_start_matches(['*', ' ']);
        let mut options = None;
        while let Some(inner) = tail.strip_prefix('[') {
            let Some(close) = inner.find(']') else { break };
            options.get_or_insert(&inner[..close]);
            tail = inner[close + 1..].trim_start();
        }
        let Some(arg) = tail.strip_prefix('{') else { continue };
        let mut depth = 0usize;
        let close = arg.char_indices().find(|&(_, c)| {
            depth = match c {
                '{' => depth + 1,
                '}' if depth == 0 => return true,
                '}' => depth - 1,
                _ => depth,
            };
            false
        });
        if let (false, Some((close, _))) = (name.is_empty(), close) {
            out.push((at, name, options, &arg[..close]));
        }
    }
    out
}

fn occurrence(kind: OccKind, key: &str, detail: Option<&str>, span: Span) -> Occurrence {
    Occurrence {
        kind,
        key: key.to_string(),
        detail: detail.map(str::to_string),
        span,
        expanded: None,
        call: None,
        site: None,
        written: Box::default(),
        typed: Box::default(),
        package: None,
        node: crate::engine::env::NodeId(0),
        section: None,
        // The sketch follows one path, so the run's findings replace its own.
        certain: true,
        arg: None,
        draws: false,
    }
}

fn load(name: &str, kind: LoadKind, options: Option<&str>, span: Span, status: LoadStatus) -> Load {
    let options = options.map_or_else(Vec::new, |o| o.split(',').map(|o| o.trim().to_string()).collect());
    let (by, file, path, required, provided, call) = (None, None, None, None, None, None);
    Load {
        name: name.to_string(),
        kind,
        options,
        span,
        by,
        file,
        path,
        status,
        required,
        provided,
        depth: 0,
        certain: false,
        call,
    }
}

/// What the sketch guesses of the document's files, the main one first.
#[derive(Default)]
struct Guess {
    files: Vec<(PathBuf, String)>,
    occurrences: Vec<Occurrence>,
    loads: Vec<Load>,
    graphics: Vec<(Span, String)>,
    graphics_path: Vec<String>,
    /// `\input`s no file of the document's folder answers: looked up in the installation next.
    inputs: Vec<(Span, String)>,
    /// Classes and packages beside the document: their text alone, as their commands run on conditions.
    local: Vec<(PathBuf, String)>,
}

impl Guess {
    /// Reads the file `file`: its environments and verbatim starts (as
    /// [`crate::linter::verbatim::verbatims`] reads them), its keys, loads and inputs.
    fn read(&mut self, file: FileId, dir: &Path, early: &Early) {
        let text = self.files[file as usize].1.clone();
        let lines: Vec<&str> = text.lines().collect();
        let kinds = [
            (OccKind::Label, &early.labels),
            (OccKind::Ref, &early.references),
            (OccKind::Cite, &early.citations),
            (OccKind::Bibliography, &early.bibliographies),
        ];
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            let code = &line[..crate::engine::tex::comment_start(line).unwrap_or(line.len())];
            let at =
                |byte: usize| Span { file, line: i as u32 + 1, col: crate::engine::source::col_of_byte(line, byte) };
            let mut next = i + 1;
            for name in &early.inline_verbatim {
                for (b, _) in code.match_indices(&format!("\\{name}")) {
                    if !code[b + name.len() + 1..].starts_with(|c: char| c.is_alphabetic()) {
                        self.occurrences.push(occurrence(OccKind::Catcode, "\\", Some("12"), at(b)));
                    }
                }
            }
            for (b, name, options, arg) in calls(code) {
                // a parameter or command in the argument: a macro body's call, whose key only a run knows
                if name != "begin" && arg.contains(['#', '\\']) {
                    continue;
                }
                let span = at(b);
                let keys = || arg.split(',').map(str::trim).filter(|k| !k.is_empty());
                if name == "begin" {
                    self.occurrences.push(occurrence(OccKind::BeginEnvironment, arg, None, span));
                    if early.verbatim.iter().any(|v| v == arg) {
                        self.occurrences.push(occurrence(OccKind::Catcode, "\\", Some("12"), span));
                        let end = format!("\\end{{{arg}}}");
                        // a verbatim body is no TeX
                        next = (i..lines.len()).find(|&j| lines[j].contains(&end)).map_or(lines.len(), |j| j + 1);
                        break;
                    }
                } else if let Some((kind, _)) = kinds.iter().find(|(_, names)| names.iter().any(|n| n == name)) {
                    let one = *kind == OccKind::Label;
                    for key in keys().filter(|_| !one).chain(one.then_some(arg.trim())) {
                        self.occurrences.push(occurrence(*kind, key, None, span));
                    }
                } else if name == "documentclass" {
                    self.local(dir, &class_file(arg.trim()));
                } else if early.packages.iter().any(|n| n == name) {
                    for key in keys() {
                        self.local(dir, &package_file(key));
                        self.loads.push(load(key, LoadKind::Package, options, span, LoadStatus::Read));
                    }
                } else if early.graphics.iter().any(|n| n == name) {
                    self.occurrences.push(occurrence(OccKind::Graphics, arg.trim(), None, span));
                    self.graphics.push((span, arg.trim().to_string()));
                } else if name == "graphicspath" {
                    self.graphics_path
                        .extend(arg.split(['{', '}']).filter(|d| !d.trim().is_empty()).map(str::to_string));
                } else if early.inputs.iter().any(|n| n == name) {
                    // the name as the kernel's error spells it: as written, with the default extension
                    let asked = Path::new(arg.trim());
                    let asked =
                        if asked.extension().is_none() { asked.with_extension(TEX) } else { asked.to_path_buf() };
                    let path = dir.join(&asked);
                    if self.files.iter().any(|(p, _)| *p == path) {
                        continue;
                    }
                    match crate::project::overlay::read_to_string(&path) {
                        Ok(text) => self.files.push((path, text)),
                        // `\@missingfileerror`; `\include` only warns
                        Err(_) if name == "input" => {
                            self.inputs.push((span, asked.to_string_lossy().into_owned()));
                        }
                        Err(_) => {}
                    }
                }
            }
            i = next;
        }
    }

    /// Takes the class or package `name` of the document's folder, if it is there.
    fn local(&mut self, dir: &Path, file: &str) {
        let path = dir.join(file);
        if self.local.iter().all(|(p, _)| *p != path)
            && let Ok(text) = crate::project::overlay::read_to_string(&path)
        {
            self.local.push((path, text));
        }
    }

    /// `\@missingfileerror` for an `\input` that neither the document's folder nor kpathsea
    /// holds. `hyperref.sty`'s `\input{pd1enc.def}` is found in its own tree.
    fn missing_inputs(&mut self, dir: &Path, cfg: &Config) {
        let inputs = std::mem::take(&mut self.inputs);
        if inputs.is_empty() {
            return;
        }
        let project = crate::project::build_files::Project::discover_with(dir, &cfg.l3build);
        let mut resolver = crate::engine::loader::Resolver::for_project(cfg, &project);
        for (span, file) in inputs {
            if resolver.resolve(&file, LoadKind::Input, dir).is_none() {
                let message = format!("LaTeX Error: File `{file}' not found. (Default extension: tex)");
                self.occurrences.push(occurrence(OccKind::Message, &message, None, span));
            }
        }
    }

    /// Graphics no file is found for, in the main file's directory or `\graphicspath`'s, with
    /// one of `lints.early.graphic_extensions` when the name has none. `\Gin@getbase` also
    /// searches TeX's input path, so a name no folder holds is looked up there (`example-image`).
    fn missing_graphics(&mut self, dir: &Path, early: &Early, cfg: &Config) {
        let dirs: Vec<PathBuf> =
            std::iter::once(dir.to_path_buf()).chain(self.graphics_path.iter().map(|d| dir.join(d))).collect();
        let mut resolver = None;
        for (span, name) in std::mem::take(&mut self.graphics) {
            // graphics tries a dotted name as written, then `fig.v2` with each extension
            let ext = Path::new(&name).extension();
            let known = ext.is_some_and(|x| early.graphic_extensions.iter().any(|e| x.eq_ignore_ascii_case(e)));
            let suffixed = early.graphic_extensions.iter().filter(|_| !known).map(|e| format!("{name}.{e}"));
            let files: Vec<String> = ext.map(|_| name.clone()).into_iter().chain(suffixed).collect();
            let tried = |d: &PathBuf| files.iter().any(|f| crate::project::overlay::is_file(&d.join(f)));
            let mut installed = |files: &[String]| {
                let resolver = resolver.get_or_insert_with(|| {
                    let project = crate::project::build_files::Project::discover_with(dir, &cfg.l3build);
                    crate::engine::loader::Resolver::for_project(cfg, &project)
                });
                files.iter().any(|f| resolver.resolve(f, LoadKind::Input, dir).is_some())
            };
            if !dirs.iter().any(tried) && !installed(&files) {
                let message = format!("Package graphics Error: File `{name}' not found.");
                self.occurrences.push(occurrence(OccKind::Message, &message, None, span));
            }
        }
    }
}

/// The sketch of the document at `main` with text `source`: [`Analysis::sketch`] of the files
/// its input commands name, each read once so this ends.
pub fn sketch(source: &str, main: &Path, cfg: &Config) -> Analysis {
    let early = &cfg.lints.early;
    let dir = crate::project::paths::dir_of(main);
    let mut guess = Guess { files: vec![(main.to_path_buf(), source.to_string())], ..Default::default() };
    let mut at = 0;
    while at < guess.files.len() {
        guess.read(at as FileId, &dir, early);
        at += 1;
    }
    guess.missing_graphics(&dir, early, cfg);
    guess.missing_inputs(&dir, cfg);
    // after the last scan: they take the next file numbers and are not scanned
    guess.files.append(&mut guess.local);
    let paths: Vec<PathBuf> = guess.files.iter().map(|(p, _)| p.clone()).collect();
    let mut analysis = Analysis::sketch(source, &paths, cfg, guess.loads);
    *analysis.facts.occurrences = guess.occurrences.into();
    analysis
}

/// The early findings of `main`: rules that need no run, on its [`sketch`], marked `provisional`.
/// Empty when `lints.early.enabled` is off or the file is literate.
pub fn lint(source: &str, main: &Path, cfg: &Config) -> (Analysis, Vec<Record>) {
    let analysis = sketch(source, main, cfg);
    if !cfg.lints.early.enabled || crate::project::literate::Literate::of(main).is_some() {
        return (analysis, Vec::new());
    }
    let mut records = super::served(&analysis, super::lint_run(&analysis, true, |r| r.needs() < Needs::Run));
    for record in &mut records {
        record.insert("provisional".into(), json!(true));
        record.insert("assumes".into(), json!("early-standard-names"));
    }
    (analysis, records)
}

/// A finding's code, file, line, column and message.
type Key<'a> = (Option<&'a str>, Option<PathBuf>, Option<u64>, Option<u64>, Option<&'a str>);

/// Where a finding stands and what it says. An early and a run finding are one when these match.
fn key(r: &Record) -> Key<'_> {
    let path = r.get("path").and_then(|v| v.as_str()).map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.into()));
    let text = |k: &str| r.get(k).and_then(|v| v.as_str());
    let number = |k: &str| r.get(k).and_then(|v| v.as_u64());
    (text("code"), path, number("line"), number("col"), text("message"))
}

/// A finding's place: a run repeats it as it reads on, with a fuller message.
fn place(r: &Record) -> (Option<&str>, Option<&str>, Option<u64>, Option<u64>) {
    let text = |k: &str| r.get(k).and_then(|v| v.as_str());
    let number = |k: &str| r.get(k).and_then(|v| v.as_u64());
    (text("code"), text("path"), number("line"), number("col"))
}

/// Adds those of `found`, a prefix's findings, that `shown` lacks; how many.
pub fn add(shown: &mut Vec<Record>, found: Vec<Record>) -> usize {
    let new: Vec<Record> = found.into_iter().filter(|r| !shown.iter().any(|s| place(s) == place(r))).collect();
    shown.extend(new.iter().cloned());
    new.len()
}

/// The findings of a run's prefixes that its end (`last`) does not make. A run cut short takes
/// none back, as what it did not read may hold them.
pub fn taken_back<'a>(streamed: &'a [Record], last: &[Record], run: &Analysis) -> Vec<&'a Record> {
    let stands = |r: &&Record| !last.iter().any(|l| place(l) == place(r));
    streamed.iter().filter(|_| !run.stopped()).filter(stands).collect()
}

/// The early findings the run did not make though it could have. A run a budget stopped says
/// nothing, and one that left part of the document unread says nothing about that part
/// (see [`super::Report::unread`]).
pub fn retracted<'a>(early: &'a [Record], last: &[Record], run: &Analysis) -> Vec<&'a Record> {
    if run.stopped() {
        return Vec::new();
    }
    let whole = run.coverage().complete();
    let canonical = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    let read: crate::fixed::HashSet<PathBuf> = run.file_names().iter().map(|p| canonical(p)).collect();
    let judged = |r: &Record| {
        whole
            || r.get("origin").and_then(|v| v.as_str()) != Some("document")
            || r.get("path").and_then(|v| v.as_str()).is_some_and(|p| read.contains(&canonical(p)))
    };
    let made: crate::fixed::HashSet<_> = last.iter().map(key).collect();
    early.iter().filter(|r| judged(r) && !made.contains(&key(r))).collect()
}

/// The early findings the run neither made nor withdrew, in a part it did not read. They stay
/// provisional.
pub fn unchecked<'a>(early: &'a [Record], last: &[Record], run: &Analysis) -> Vec<&'a Record> {
    let made: crate::fixed::HashSet<_> = last.iter().map(key).collect();
    let gone: crate::fixed::HashSet<_> = retracted(early, last, run).into_iter().map(key).collect();
    early.iter().filter(|r| !made.contains(&key(r)) && !gone.contains(&key(r))).collect()
}

/// `early main.tex:3:5 S012 comment-marker: …`: how `satex lint` prints an early finding.
pub fn line(r: &Record) -> String {
    let text = |k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or_default();
    let number = |k: &str| r.get(k).and_then(|v| v.as_u64()).unwrap_or_default();
    let place = format!("{}:{}:{}", text("file"), number("line"), number("col"));
    format!("early {place} {}: {}", super::label(text("code")), text("message"))
}

/// What the run made of the `early` findings, or `None` when there were none.
pub fn verdict(early: &[Record], last: &[Record], run: &Analysis) -> Option<String> {
    if early.is_empty() {
        return None;
    }
    let made: crate::fixed::HashSet<_> = last.iter().map(key).collect();
    let confirmed = early.iter().filter(|r| made.contains(&key(r))).count();
    let gone = retracted(early, last, run);
    let open = unchecked(early, last, run).len();
    let mut out = format!("early findings: {confirmed} confirmed");
    if open > 0 {
        out += &format!(", {open} unchecked (the run did not read their part)");
    }
    if !gone.is_empty() {
        let places: Vec<String> = gone.iter().map(|r| line(r).replacen("early ", "", 1)).collect();
        out += &format!(", {} withdrawn: {}", gone.len(), places.join(", "));
    }
    Some(out)
}
