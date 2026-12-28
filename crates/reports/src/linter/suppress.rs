//! Magic comments that suppress findings: `% satex-disable-next-line CODE`, `-line`, `-file`, and
//! `disable`/`enable` regions. Without codes they mean all. [`apply`] runs after every rule.

use crate::analysis::facts::Code;
use crate::analysis::machine::Analysis;
use crate::fixed::{HashMap, HashSet};
use crate::queries::query::Record;
use serde_json::json;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    NextLine,
    ThisLine,
    DisableFile,
    Disable,
    Enable,
}

/// Longest keyword first: `satex-disable-line` must not read as `satex-disable` plus a word.
pub const KEYWORDS: &[(&str, Kind)] = &[
    ("satex-disable-next-line", Kind::NextLine),
    ("satex-disable-line", Kind::ThisLine),
    ("satex-disable-file", Kind::DisableFile),
    ("satex-disable", Kind::Disable),
    ("satex-enable", Kind::Enable),
];

pub struct Directive {
    kind: Kind,
    codes: Option<Vec<String>>,
}

pub fn parse_directive(comment: &str) -> Option<Directive> {
    let rest = comment.trim_start();
    let (kind, rest) = KEYWORDS.iter().find_map(|(kw, kind)| rest.strip_prefix(kw).map(|r| (*kind, r)))?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let codes = Some(
        rest.split(|c: char| c == ',' || c.is_whitespace())
            .filter(|c| !c.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>(),
    )
    .filter(|v| !v.is_empty());
    Some(Directive { kind, codes })
}

#[derive(Default)]
pub struct FileSuppressions {
    empty: bool,
    file_all: bool,
    file_codes: HashSet<String>,
    next_line: HashMap<u32, Option<Vec<String>>>,
    this_line: HashMap<u32, Option<Vec<String>>>,
    regions: Vec<(u32, Directive)>,
}

impl FileSuppressions {
    pub fn suppressed(&self, line: u32, code: &str) -> bool {
        let names = |codes: &Option<Vec<String>>| codes.as_ref().is_none_or(|cs| cs.iter().any(|c| c == code));
        if self.file_all || self.file_codes.contains(code) {
            return true;
        }
        if self.this_line.get(&line).is_some_and(names) || self.next_line.get(&line).is_some_and(names) {
            return true;
        }
        // `all` after a bare `disable`, `exceptions` carved back by `enable`, `specific` named by a `disable` outside
        // `all`.
        let (mut all, mut specific, mut exceptions) = (false, HashSet::<&str>::default(), HashSet::<&str>::default());
        for (at, dir) in &self.regions {
            if *at > line {
                break;
            }
            match (dir.kind, &dir.codes) {
                (Kind::Disable, None) => {
                    all = true;
                    exceptions.clear();
                }
                (Kind::Disable, Some(cs)) if all => exceptions.retain(|e| !cs.iter().any(|c| c == e)),
                (Kind::Disable, Some(cs)) => specific.extend(cs.iter().map(String::as_str)),
                (Kind::Enable, None) => {
                    all = false;
                    specific.clear();
                    exceptions.clear();
                }
                (Kind::Enable, Some(cs)) if all => exceptions.extend(cs.iter().map(String::as_str)),
                (Kind::Enable, Some(cs)) => specific.retain(|s| !cs.iter().any(|c| c == s)),
                _ => {}
            }
        }
        if all { !exceptions.contains(code) } else { specific.contains(code) }
    }
}

pub fn unknown_finding(path: &str, line: u32, col: u32, code: &str) -> Record {
    let rule = crate::linter::explanation(Code::UnknownSuppressCode.as_str()).expect("a rule of its own");
    let mut record = serde_json::Map::new();
    record.insert("file".into(), json!(Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path)));
    record.insert("path".into(), json!(path));
    record.insert("line".into(), json!(line));
    record.insert("col".into(), json!(col));
    record.insert("code".into(), json!(rule.code));
    record.insert("number".into(), json!(rule.number()));
    record.insert("category".into(), json!(rule.category.as_str()));
    record.insert("severity".into(), json!(rule.severity.as_str()));
    record.insert("name".into(), json!(rule.code));
    record.insert("origin".into(), json!("document"));
    record.insert("message".into(), json!(format!("`{code}` is not a rule satex lint --rules knows")));
    record.insert("fix".into(), json!(null));
    record
}

pub fn scan(path: &str, text: &str, verbatim: impl Fn(u32, u32) -> bool) -> (FileSuppressions, Vec<Record>) {
    let mut sup = FileSuppressions { empty: true, ..FileSuppressions::default() };
    let mut warnings = Vec::new();
    if !text.contains("satex-") {
        return (sup, warnings);
    }
    for (ln, at, line) in crate::engine::tex::real_comments(text, verbatim) {
        let ln = ln as u32;
        let Some(mut dir) = parse_directive(&line[at + 1..]) else { continue };
        for code in dir.codes.iter_mut().flatten() {
            match crate::linter::explanation(code) {
                Some(rule) => *code = rule.code.to_string(),
                None => {
                    let col = line.find(code.as_str()).map_or(1, |b| crate::engine::source::col_of_byte(line, b));
                    warnings.push(unknown_finding(path, ln, col, code));
                }
            }
        }
        sup.empty = false;
        match dir.kind {
            Kind::NextLine => {
                sup.next_line.insert(ln + 1, dir.codes);
            }
            Kind::ThisLine => {
                sup.this_line.insert(ln, dir.codes);
            }
            Kind::DisableFile => match dir.codes {
                None => sup.file_all = true,
                Some(cs) => sup.file_codes.extend(cs),
            },
            Kind::Disable | Kind::Enable => sup.regions.push((ln, dir)),
        }
    }
    (sup, warnings)
}

/// Security findings are marked [`SUPPRESSED`](crate::linter::SUPPRESSED) instead of removed.
pub fn apply(analysis: &Analysis, records: Vec<Record>) -> Vec<Record> {
    let mut by_file: HashMap<String, FileSuppressions> = HashMap::default();
    let mut extra = Vec::new();
    let bodies = std::cell::LazyCell::new(|| super::verbatim::map(analysis, &Default::default()));
    for id in 0..analysis.files.len() as crate::engine::tex::FileId {
        if !analysis.project_file(id) {
            continue;
        }
        let path = analysis.file_name(id).to_string();
        if by_file.contains_key(&path) {
            continue;
        }
        let Ok(text) = crate::project::overlay::read_to_string(Path::new(&path)) else { continue };
        let (sup, warnings) = scan(&path, &text, |line, col| bodies.holds(id, line, col));
        extra.extend(warnings);
        by_file.insert(path, sup);
    }
    if by_file.values().all(|sup| sup.empty) {
        let mut out = records;
        out.extend(extra);
        return out;
    }
    let quiet = |r: &Record| {
        let path = r.get("path").and_then(|v| v.as_str());
        let code = r.get("code").and_then(|v| v.as_str());
        let line = r.get("line").and_then(|v| v.as_u64());
        match (path, code, line) {
            (Some(path), Some(code), Some(line)) => by_file.get(path).is_some_and(|s| s.suppressed(line as u32, code)),
            _ => false,
        }
    };
    let mut out = records;
    out.retain_mut(|r| {
        if !quiet(r) {
            return true;
        }
        let kept = crate::linter::is_security(r);
        if kept {
            r.insert(crate::linter::SUPPRESSED.into(), json!("document"));
        }
        kept
    });
    out.extend(extra);
    out
}
