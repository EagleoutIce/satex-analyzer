//! Early findings before the run ends: rules whose [`Needs`] stop short of it read a sketch of the
//! document. The run confirms or [`retracts`](retracted) them.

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
        certain: true,
        arg: None,
        draws: false,
        number: None,
        possible: false,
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

#[derive(Default)]
struct Guess {
    files: Vec<(PathBuf, String)>,
    occurrences: Vec<Occurrence>,
    loads: Vec<Load>,
    graphics: Vec<(Span, String)>,
    graphics_path: Vec<String>,
    inputs: Vec<(Span, String)>,
    local: Vec<(PathBuf, String)>,
}

impl Guess {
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
                    let asked = Path::new(arg.trim());
                    let asked =
                        if asked.extension().is_none() { asked.with_extension(TEX) } else { asked.to_path_buf() };
                    let path = dir.join(&asked);
                    if self.files.iter().any(|(p, _)| *p == path) {
                        continue;
                    }
                    match crate::project::overlay::read_to_string(&path) {
                        Ok(text) => self.files.push((path, text)),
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

    fn local(&mut self, dir: &Path, file: &str) {
        let path = dir.join(file);
        if self.local.iter().all(|(p, _)| *p != path)
            && let Ok(text) = crate::project::overlay::read_to_string(&path)
        {
            self.local.push((path, text));
        }
    }

    fn missing_inputs(&mut self, dir: &Path, cfg: &Config) {
        let inputs = std::mem::take(&mut self.inputs);
        // The document may write the file before it reads it: the run decides
        let writes = |(_, text): &(PathBuf, String)| ["\\openout", "{filecontents"].iter().any(|w| text.contains(w));
        if inputs.is_empty() || self.files.iter().chain(&self.local).any(writes) {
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

    fn missing_graphics(&mut self, dir: &Path, early: &Early, cfg: &Config) {
        let dirs: Vec<PathBuf> =
            std::iter::once(dir.to_path_buf()).chain(self.graphics_path.iter().map(|d| dir.join(d))).collect();
        let mut resolver = None;
        for (span, name) in std::mem::take(&mut self.graphics) {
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
    // Appended after the last scan: these take the next file numbers and are not scanned.
    guess.files.append(&mut guess.local);
    let paths: Vec<PathBuf> = guess.files.iter().map(|(p, _)| p.clone()).collect();
    let mut analysis = Analysis::sketch(source, &paths, cfg, guess.loads);
    *analysis.facts.occurrences = guess.occurrences.into();
    analysis
}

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

type Key<'a> = (Option<&'a str>, Option<PathBuf>, Option<u64>, Option<u64>, Option<&'a str>);

fn key(r: &Record) -> Key<'_> {
    let path = r.get("path").and_then(|v| v.as_str()).map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.into()));
    let text = |k: &str| r.get(k).and_then(|v| v.as_str());
    let number = |k: &str| r.get(k).and_then(|v| v.as_u64());
    (text("code"), path, number("line"), number("col"), text("message"))
}

fn place(r: &Record) -> (Option<&str>, Option<&str>, Option<u64>, Option<u64>) {
    let text = |k: &str| r.get(k).and_then(|v| v.as_str());
    let number = |k: &str| r.get(k).and_then(|v| v.as_u64());
    (text("code"), text("path"), number("line"), number("col"))
}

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

pub fn unchecked<'a>(early: &'a [Record], last: &[Record], run: &Analysis) -> Vec<&'a Record> {
    let made: crate::fixed::HashSet<_> = last.iter().map(key).collect();
    let gone: crate::fixed::HashSet<_> = retracted(early, last, run).into_iter().map(key).collect();
    early.iter().filter(|r| !made.contains(&key(r)) && !gone.contains(&key(r))).collect()
}

pub fn line(r: &Record) -> String {
    let text = |k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or_default();
    let number = |k: &str| r.get(k).and_then(|v| v.as_u64()).unwrap_or_default();
    let place = format!("{}:{}:{}", text("file"), number("line"), number("col"));
    format!("early {place} {}: {}", super::label(text("code")), text("message"))
}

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
        out += &format!(", {open} unchecked (their part was not read)");
    }
    if !gone.is_empty() {
        let places: Vec<String> = gone.iter().map(|r| line(r).replacen("early ", "", 1)).collect();
        out += &format!(", {} withdrawn: {}", gone.len(), places.join(", "));
    }
    Some(out)
}
