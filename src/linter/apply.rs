//! Quick-fix application for `satex lint --fix` and `--diff`.
//! Fixes apply in memory and the document is re-analyzed until none is left,
//! since one fix can enable another.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value as Json;

use crate::analysis::machine::Machine;
use crate::linter::fix::{Applicability, Edit, Text};
use crate::project::config::Config;
use crate::queries::query::Record;

/// Fix rounds at most. Fixes settle in two or three: a clashing option moved
/// to the first load leaves a duplicate load the next round deletes.
pub const MAX_ROUNDS: usize = 8;

/// One finding's fix, as its record carries it.
#[derive(Clone)]
struct Planned {
    /// Errors, then correctness warnings, then other warnings, then the rest: the gravest goes alone.
    rank: u8,
    code: String,
    place: String,
    edits: Vec<Edit>,
}

fn place(record: &Record) -> String {
    let text = |key: &str| record.get(key).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string));
    format!(
        "{}:{}:{}",
        text("file").unwrap_or_default(),
        text("line").unwrap_or_default(),
        text("col").unwrap_or_default()
    )
}

/// The fixes a run may apply: safe ones, and unsafe ones when asked for.
pub fn applicable(record: &Record, unsafe_fixes: bool) -> bool {
    match record.get("applicability").and_then(Json::as_str).and_then(Applicability::parse) {
        Some(Applicability::Safe) => true,
        Some(Applicability::Unsafe) => unsafe_fixes,
        None => false,
    }
}

fn planned(records: &[Record], unsafe_fixes: bool) -> Vec<Planned> {
    let mut out: Vec<Planned> = records
        .iter()
        .filter(|record| applicable(record, unsafe_fixes))
        .filter_map(|record| {
            let edits: Option<Vec<Edit>> = record.get("edits")?.as_array()?.iter().map(Edit::from_json).collect();
            let field = |k: &str| record.get(k).and_then(Json::as_str);
            let rank = match field("severity") {
                Some("error") => 0,
                Some("warning") if field("category") == Some("correctness") => 1,
                Some("warning") => 2,
                _ => 3,
            };
            Some(Planned {
                rank,
                code: record.get("code").and_then(Json::as_str).unwrap_or_default().to_string(),
                place: place(record),
                edits: edits.filter(|edits| !edits.is_empty())?,
            })
        })
        .collect();
    // The gravest first, so that a style fix never holds back a correctness fix its edits overlap.
    out.sort_by(|a, b| {
        let key = |p: &Planned| (p.rank, p.edits[0].path.clone(), p.edits[0].start, p.edits[0].end, p.code.clone());
        key(a).cmp(&key(b))
    });
    out
}

/// A fix left out because its edits overlap one applied before it.
pub struct Skipped {
    pub code: String,
    pub place: String,
    pub by: String,
}

fn overlaps(a: &Edit, b: &Edit) -> bool {
    // Two insertions at one place both go in, in fix order. The same one twice is one too many.
    let same_insertion = a.start == a.end && a == b;
    a.path == b.path && ((a.start < b.end && b.start < a.end) || same_insertion)
}

/// Whether the lines `inserted` at byte `at` already stand there. A fix whose
/// finding outlives it (the run cannot see what it wrote) would write them every round.
fn standing(body: &str, at: usize, inserted: &str) -> bool {
    let lines = inserted.trim();
    inserted.contains('\n')
        && !lines.is_empty()
        && (body[..at].trim_end().strip_suffix(lines).is_some_and(|b| b.is_empty() || b.ends_with('\n'))
            || body[at..].trim_start().strip_prefix(lines).is_some_and(|a| a.is_empty() || a.starts_with(['\n', '\r'])))
}

/// Apply each fix whose edits overlap no earlier one, gravest first and then in order of where they
/// start, so the result does not depend on rule order. `texts` holds every touched file's current text.
fn apply_round(texts: &mut BTreeMap<String, String>, fixes: Vec<Planned>, skipped: &mut Vec<Skipped>) -> usize {
    let mut taken: Vec<(Edit, String)> = Vec::new();
    let mut applied = 0;
    for fix in fixes {
        for edit in &fix.edits {
            if !texts.contains_key(&edit.path)
                && let Ok(text) = crate::project::overlay::read_to_string(Path::new(&edit.path))
            {
                texts.insert(edit.path.clone(), text);
            }
        }
        let valid = fix.edits.iter().all(|edit| {
            texts.get(&edit.path).is_some_and(|body| {
                let text = Text::new(body.clone());
                match (text.offset(edit.start), text.offset(edit.end)) {
                    (Some(a), Some(b)) => a <= b && !(a == b && standing(body, a, &edit.replacement)),
                    _ => false,
                }
            })
        });
        if !valid {
            continue;
        }
        let clash = fix.edits.iter().enumerate().find_map(|(i, edit)| {
            let inner = fix.edits[..i].iter().any(|other| overlaps(edit, other));
            let outer = taken.iter().find(|(other, _)| overlaps(edit, other)).map(|(_, by)| by.clone());
            outer.or_else(|| inner.then(|| format!("{} at {}", fix.code, fix.place)))
        });
        if let Some(by) = clash {
            skipped.push(Skipped { code: fix.code, place: fix.place, by });
            continue;
        }
        let owner = format!("{} at {}", fix.code, fix.place);
        taken.extend(fix.edits.into_iter().map(|edit| (edit, owner.clone())));
        applied += 1;
    }
    let mut by_file: BTreeMap<String, Vec<(usize, Edit)>> = BTreeMap::new();
    for (index, (edit, _)) in taken.into_iter().enumerate() {
        by_file.entry(edit.path.clone()).or_default().push((index, edit));
    }
    for (path, mut edits) in by_file {
        let Some(body) = texts.get_mut(&path) else { continue };
        let text = Text::new(std::mem::take(body));
        // Backwards, so every offset still holds. At one place the replaced
        // range goes first, insertions before it, the first fix's first.
        edits.sort_by(|(i, a), (j, b)| (b.start, b.end, j).cmp(&(a.start, a.end, i)));
        let mut result = text.body().to_string();
        for (_, edit) in edits {
            let (Some(start), Some(end)) = (text.offset(edit.start), text.offset(edit.end)) else { continue };
            result.replace_range(start..end, &edit.replacement);
        }
        *body = result;
    }
    applied
}

/// The findings of the document with `texts` in place of the files.
fn analyze(
    main: &str,
    cfg: &Config,
    texts: &BTreeMap<String, String>,
    select: &dyn Fn(&Record) -> bool,
) -> Option<Vec<Record>> {
    for (path, text) in texts {
        crate::project::overlay::set(Path::new(path), text.clone());
    }
    let source = crate::project::overlay::read_to_string(Path::new(main)).ok()?;
    let analysis = Machine::analyze(&source, Some(Path::new(main)), cfg);
    Some(crate::linter::lint(&analysis).into_iter().filter(|r| select(r)).collect())
}

/// Whether `after` holds an error or warning, by rule and message, that `before` lacks.
fn new_errors(before: &[Record], after: &[Record]) -> bool {
    let key = |r: &Record| {
        let field = |k: &str| r.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
        matches!(field("severity").as_str(), "error" | "warning").then(|| (field("code"), field("message")))
    };
    let old: std::collections::BTreeSet<_> = before.iter().filter_map(key).collect();
    after.iter().filter_map(key).any(|k| !old.contains(&k))
}

/// What fixing the document came to.
pub struct Outcome {
    /// Every file changed, with its text before and after.
    pub changed: BTreeMap<String, (String, String)>,
    pub applied: usize,
    pub rounds: usize,
    pub skipped: Vec<Skipped>,
    /// The findings of the last analysis, of the fixed text.
    pub remaining: Vec<Record>,
}

/// Fix and re-analyze until no fix applies, none changes anything, or
/// [`MAX_ROUNDS`] is reached. `main` is the document as the analysis names it.
/// `select` keeps the findings in scope.
pub fn fixpoint(
    main: &str,
    cfg: &Config,
    first: Vec<Record>,
    select: &dyn Fn(&Record) -> bool,
    unsafe_fixes: bool,
) -> Outcome {
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    let mut originals: BTreeMap<String, String> = BTreeMap::new();
    let mut records = first;
    let mut applied = 0;
    let mut rounds = 0;
    let mut skipped = Vec::new();
    while rounds < MAX_ROUNDS {
        let fixes = planned(&records, unsafe_fixes);
        if fixes.is_empty() {
            break;
        }
        for edit in fixes.iter().flat_map(|fix| &fix.edits) {
            if !originals.contains_key(&edit.path)
                && let Ok(text) = crate::project::overlay::read_to_string(Path::new(&edit.path))
            {
                originals.insert(edit.path.clone(), text.clone());
                texts.insert(edit.path.clone(), text);
            }
        }
        let before = texts.clone();
        // The fix of the gravest finding alone, should the round's fixes clash.
        let first = fixes.first().cloned();
        let count = apply_round(&mut texts, fixes, &mut skipped);
        rounds += 1;
        if count == 0 || texts == before {
            break;
        }
        let mut next = analyze(main, cfg, &texts, select);
        // Each fix holds for the text before the round, not for the others'
        // results (one deletes a `\label` another's `\ref` names). A new finding
        // undoes the round, and the gravest fix goes in alone.
        if count > 1
            && let Some(first) = first
            && next.as_ref().is_some_and(|n| new_errors(&records, n))
        {
            texts = before;
            apply_round(&mut texts, vec![first], &mut skipped);
            next = analyze(main, cfg, &texts, select);
            applied += 1;
        } else {
            applied += count;
        }
        let Some(next) = next else { break };
        records = next;
    }
    crate::project::overlay::clear();
    let changed = texts
        .into_iter()
        .filter_map(|(path, text)| {
            let original = originals.remove(&path)?;
            (original != text).then_some((path, (original, text)))
        })
        .collect();
    Outcome { changed, applied, rounds, skipped, remaining: records }
}

/// Write the fixed files: the project's, never the installation's (see
/// [`crate::linter::fix::editable`]).
pub fn write(outcome: &Outcome) -> Result<(), String> {
    for (path, (_, text)) in &outcome.changed {
        crate::project::overlay::write(std::path::Path::new(path), text).map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(())
}

/// Context lines around a change, as `diff -u` prints them.
const CONTEXT: usize = 3;
/// Beyond this many cells the line diff replaces the changed region whole.
const MAX_TABLE: usize = 1 << 24;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Same,
    Delete,
    Insert,
}

/// Shortest line edit script, by the longest common subsequence after the
/// common prefix and suffix.
fn script(a: &[&str], b: &[&str]) -> Vec<Op> {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..].iter().rev().zip(b[prefix..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (a_mid, b_mid) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let (m, n) = (a_mid.len(), b_mid.len());
    let mut ops = vec![Op::Same; prefix];
    if (m + 1) * (n + 1) > MAX_TABLE {
        ops.extend(std::iter::repeat_n(Op::Delete, m));
        ops.extend(std::iter::repeat_n(Op::Insert, n));
    } else {
        let width = n + 1;
        let mut table = vec![0u32; (m + 1) * width];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                table[i * width + j] = if a_mid[i] == b_mid[j] {
                    table[(i + 1) * width + j + 1] + 1
                } else {
                    table[(i + 1) * width + j].max(table[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < m || j < n {
            if i < m && j < n && a_mid[i] == b_mid[j] {
                ops.push(Op::Same);
                i += 1;
                j += 1;
            } else if j == n || (i < m && table[(i + 1) * width + j] >= table[i * width + j + 1]) {
                ops.push(Op::Delete);
                i += 1;
            } else {
                ops.push(Op::Insert);
                j += 1;
            }
        }
    }
    ops.extend(std::iter::repeat_n(Op::Same, suffix));
    ops
}

fn push_line(out: &mut String, sign: char, line: &str) {
    out.push(sign);
    out.push_str(line);
    if !line.ends_with('\n') {
        out.push_str("\n\\ No newline at end of file\n");
    }
}

/// `path` as one form names it, whether it exists or not: canonical, else its nearest existing ancestor canonical
/// with the rest. A file not there yet and its directory then compare (Windows' `canonicalize` gives `\\?\D:\…`,
/// `absolute` gives `D:\…`: a file below the working directory was named by its whole path).
fn real(p: &Path) -> std::path::PathBuf {
    if let Ok(c) = p.canonicalize() {
        return c;
    }
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    for above in abs.ancestors().skip(1) {
        if let (Ok(c), Ok(rest)) = (above.canonicalize(), abs.strip_prefix(above)) {
            return c.join(rest);
        }
    }
    abs
}

/// A path as git writes it in a diff: on Windows `/` between parts, without the verbatim prefix `\\?\` (elsewhere a
/// `\\` is part of a name).
fn git_name(path: &str, windows: bool) -> String {
    if !windows {
        return path.to_string();
    }
    let path = path.replace('\\', "/");
    path.strip_prefix("//?/").filter(|p| !p.starts_with("UNC/")).map_or(path.clone(), str::to_string)
}

/// `old` against `new` in unified format, as `diff -u` writes it.
pub fn unified(path: &str, old: &str, new: &str) -> String {
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let ops = script(&a, &b);
    // Named as git does: from the working directory, else as `git diff --no-index` names it.
    // The file itself, however it was reached (`../chap/c1.tex` from `chap`, `./x.tex`): `patch` refuses a name with `..`.
    let file = real(Path::new(path));
    let here = std::env::current_dir().ok().and_then(|d| file.strip_prefix(real(&d)).ok().map(Path::to_path_buf));
    let shown = here
        .as_deref()
        .or(Some(&file))
        .and_then(Path::to_str)
        .map_or_else(|| path.to_string(), |p| git_name(p, cfg!(windows)));
    let shown = shown.trim_start_matches('/');
    let mut out = format!("--- a/{shown}\n+++ b/{shown}\n");
    // Positions in `ops`, and the line of each file they start at.
    let mut at_a = Vec::with_capacity(ops.len() + 1);
    let mut at_b = Vec::with_capacity(ops.len() + 1);
    let (mut i, mut j) = (0, 0);
    for op in &ops {
        at_a.push(i);
        at_b.push(j);
        match op {
            Op::Same => {
                i += 1;
                j += 1;
            }
            Op::Delete => i += 1,
            Op::Insert => j += 1,
        }
    }
    at_a.push(i);
    at_b.push(j);
    let changes: Vec<usize> = (0..ops.len()).filter(|k| ops[*k] != Op::Same).collect();
    let mut k = 0;
    while k < changes.len() {
        let start = changes[k].saturating_sub(CONTEXT);
        let mut last = changes[k];
        while k + 1 < changes.len() && changes[k + 1] <= last + 2 * CONTEXT + 1 {
            k += 1;
            last = changes[k];
        }
        let end = (last + 1 + CONTEXT).min(ops.len());
        let (a_len, b_len) = (at_a[end] - at_a[start], at_b[end] - at_b[start]);
        let first = |at: usize, len: usize| if len == 0 { at } else { at + 1 };
        out.push_str(&format!("@@ -{},{a_len} +{},{b_len} @@\n", first(at_a[start], a_len), first(at_b[start], b_len)));
        for index in start..end {
            match ops[index] {
                Op::Same => push_line(&mut out, ' ', a[at_a[index]]),
                Op::Delete => push_line(&mut out, '-', a[at_a[index]]),
                Op::Insert => push_line(&mut out, '+', b[at_b[index]]),
            }
        }
        k += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linter::fix::Pos;

    #[test]
    fn unified_diff_marks_the_changed_line() {
        let diff = unified("x.tex", "a\nb\nc\n", "a\nB\nc\n");
        assert_eq!(diff, "--- a/x.tex\n+++ b/x.tex\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n");
    }

    /// `git apply` and `patch -p1` read `a/⟨path⟩`, so an absolute path would
    /// give `a//home/…`. Paths below the working directory are named from there.
    #[test]
    fn unified_diff_names_a_file_as_git_does() {
        let here = std::env::current_dir().unwrap().join("x.tex");
        assert!(unified(here.to_str().unwrap(), "a\n", "b\n").starts_with("--- a/x.tex\n+++ b/x.tex\n"));
        // outside it, the whole path, as `git diff --no-index` writes it (`a/D:/elsewhere/x.tex` on Windows)
        #[cfg(unix)]
        assert!(unified("/elsewhere/x.tex", "a\n", "b\n").starts_with("--- a/elsewhere/x.tex\n"));
        assert_eq!(git_name(r"\\?\D:\elsewhere\x.tex", true), "D:/elsewhere/x.tex");
        assert_eq!(git_name(r"chap\c1.tex", true), "chap/c1.tex");
        assert_eq!(git_name(r"odd\name.tex", false), r"odd\name.tex");
        // An existing file reached through a detour has the same name: `patch -p1` refuses one with `..`.
        let dir = here.parent().unwrap();
        let detour = format!("{}/../{}/./Cargo.toml", dir.display(), dir.file_name().unwrap().display());
        assert!(unified(&detour, "a\n", "b\n").starts_with("--- a/Cargo.toml\n+++ b/Cargo.toml\n"), "{detour}");
    }

    #[test]
    fn unified_diff_of_a_deleted_line() {
        let diff = unified("x.tex", "a\nb\n", "a\n");
        assert_eq!(diff, "--- a/x.tex\n+++ b/x.tex\n@@ -1,2 +1,1 @@\n a\n-b\n");
    }

    #[test]
    fn overlapping_fixes_keep_the_first() {
        let edit = |start: u32, end: u32, text: &str| Edit {
            path: "virtual.tex".into(),
            start: Pos::new(1, start),
            end: Pos::new(1, end),
            replacement: text.into(),
        };
        let mut texts = BTreeMap::from([("virtual.tex".to_string(), "abcdef\n".to_string())]);
        let fixes = vec![
            Planned { rank: 0, code: "one".into(), place: "1".into(), edits: vec![edit(2, 4, "X")] },
            Planned { rank: 0, code: "two".into(), place: "2".into(), edits: vec![edit(3, 5, "Y")] },
            Planned { rank: 0, code: "three".into(), place: "3".into(), edits: vec![edit(5, 5, "+")] },
        ];
        let mut skipped = Vec::new();
        assert_eq!(apply_round(&mut texts, fixes, &mut skipped), 2);
        assert_eq!(texts["virtual.tex"], "aXd+ef\n");
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].code, "two");
    }

    /// A fix whose finding outlives it must not insert its line twice.
    #[test]
    fn a_line_already_at_the_insertion_point_is_not_inserted_again() {
        let at = Pos::new(2, 1);
        let edit = crate::linter::fix::insert("virtual.tex", at, "\\bye\n");
        let mut texts = BTreeMap::from([("virtual.tex".to_string(), "x\n\\bye\n".to_string())]);
        let fixes = vec![Planned { rank: 0, code: "missing-end".into(), place: "1".into(), edits: vec![edit] }];
        assert_eq!(apply_round(&mut texts, fixes, &mut Vec::new()), 0);
        assert_eq!(texts["virtual.tex"], "x\n\\bye\n");
    }
}
