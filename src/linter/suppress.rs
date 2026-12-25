//! Magic comments that suppress findings, read from the document's own text: `% satex-disable-next-line
//! CODE[,CODE]` suppresses the line after it, `% satex-disable-line …` (trailing on a line of code)
//! suppresses that line, and `% satex-disable CODE…` / `% satex-enable CODE…` open and close a region.
//! `% satex-disable-file CODE…` suppresses the whole file. Leaving off the codes means every code. A
//! rule's number (`C012`) names it too. [`apply`] runs once, after every rule has produced its
//! findings, so every output format and `--fix` (which relints after each round) see the same set.

use crate::fixed::{HashMap, HashSet};
use std::path::Path;

use serde_json::json;

use crate::analysis::machine::Analysis;
use crate::linter::{Category, Rule, Severity};
use crate::queries::query::Record;

pub static RULES: &[Rule] = &[Rule {
    code: "unknown-suppress-code",
    since: "0.1.0",
    category: Category::Style,
    severity: Severity::Warning,
    summary: "suppression names no rule",
    explanation: "\
A `satex-disable…`/`satex-enable` magic comment named a code that
`satex lint --rules` does not list, most often a typo.  It suppresses
nothing, since matching a finding's own code is all these comments do.

Fix by correcting the code, or removing it if the rule was renamed or
never existed.",
    // `suppress::apply` produces the finding while it scans every magic comment for the map. A second,
    // ordinary rule pass would repeat that scan.
    references: &[],
    fixes: &[],
    engines: &[],
    run: |_| {},
}];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    NextLine,
    ThisLine,
    DisableFile,
    Disable,
    Enable,
}

/// Longest keyword first: `satex-disable-line` must not read as `satex-disable` plus a word.
const KEYWORDS: &[(&str, Kind)] = &[
    ("satex-disable-next-line", Kind::NextLine),
    ("satex-disable-line", Kind::ThisLine),
    ("satex-disable-file", Kind::DisableFile),
    ("satex-disable", Kind::Disable),
    ("satex-enable", Kind::Enable),
];

struct Directive {
    kind: Kind,
    /// `None` means every code.
    codes: Option<Vec<String>>,
}

fn parse_directive(comment: &str) -> Option<Directive> {
    let rest = comment.trim_start();
    let (kind, rest) = KEYWORDS.iter().find_map(|(kw, kind)| rest.strip_prefix(kw).map(|r| (*kind, r)))?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None; // e.g. `satex-disable-foo`: not one of ours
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
struct FileSuppressions {
    /// No directive at all: the file suppresses nothing.
    empty: bool,
    file_all: bool,
    file_codes: HashSet<String>,
    next_line: HashMap<u32, Option<Vec<String>>>,
    this_line: HashMap<u32, Option<Vec<String>>>,
    /// `Disable`/`Enable` directives only, in source order.
    regions: Vec<(u32, Directive)>,
}

impl FileSuppressions {
    fn suppressed(&self, line: u32, code: &str) -> bool {
        let names = |codes: &Option<Vec<String>>| codes.as_ref().is_none_or(|cs| cs.iter().any(|c| c == code));
        if self.file_all || self.file_codes.contains(code) {
            return true;
        }
        if self.this_line.get(&line).is_some_and(names) || self.next_line.get(&line).is_some_and(names) {
            return true;
        }
        // A region's state as of `line`: `all` once a bare `disable` is seen, `exceptions` the codes an
        // `enable` carved back out, and `specific` the codes a `disable` named outside an `all`. Recomputed
        // per query: regions are few.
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

fn unknown_finding(path: &str, line: u32, col: u32, code: &str) -> Record {
    let mut record = serde_json::Map::new();
    record.insert("file".into(), json!(Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path)));
    record.insert("path".into(), json!(path));
    record.insert("line".into(), json!(line));
    record.insert("col".into(), json!(col));
    record.insert("code".into(), json!(RULES[0].code));
    record.insert("number".into(), json!(RULES[0].number()));
    record.insert("category".into(), json!(RULES[0].category.as_str()));
    record.insert("severity".into(), json!(RULES[0].severity.as_str()));
    record.insert("name".into(), json!(RULES[0].code));
    record.insert("origin".into(), json!("document"));
    record.insert("message".into(), json!(format!("`{code}` is not a rule satex lint --rules knows")));
    record.insert("fix".into(), json!(null));
    record
}

/// The magic comments of `text`, those left out whose place `verbatim` says the run read as text.
fn scan(path: &str, text: &str, verbatim: impl Fn(u32, u32) -> bool) -> (FileSuppressions, Vec<Record>) {
    let mut sup = FileSuppressions { empty: true, ..FileSuppressions::default() };
    let mut warnings = Vec::new();
    // every keyword starts so: the common file has none, and its comments are not looked for
    if !text.contains("satex-") {
        return (sup, warnings);
    }
    for (ln, at, line) in crate::engine::tex::real_comments(text) {
        let ln = ln as u32;
        if verbatim(ln, crate::engine::source::col_of_byte(line, at)) {
            continue;
        }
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

/// `records` with what magic comments suppressed removed (a security finding is marked
/// [`SUPPRESSED`](crate::linter::SUPPRESSED) instead), plus a warning for each code such a comment
/// named that no rule has.
pub fn apply(analysis: &Analysis, records: Vec<Record>) -> Vec<Record> {
    let mut by_file: HashMap<String, FileSuppressions> = HashMap::default();
    let mut extra = Vec::new();
    // an environment of the document's own that reads verbatim hides its `%` lines, as the kernel's do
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
    // Nothing to match against: the common document has no magic comment.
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
