//! Quick-fix application for `satex lint --fix` and `--diff`.
//! Fixes apply in memory and the document is re-analyzed until none is left,
//! since one fix can enable another.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value as Json;

use crate::analysis::machine::Machine;
use crate::linter::fix::{Applicability, Edit, Pos, Text};
use crate::project::config::Config;
use crate::queries::query::Record;

/// Fix rounds at most. Fixes settle in two or three: a clashing option moved
/// to the first load leaves a duplicate load the next round deletes.
pub const MAX_ROUNDS: usize = 8;
/// Rounds undone at most, each one analysis for nothing.
const MAX_UNDONE: usize = 16;

/// One finding's fix, as its record carries it.
#[derive(Clone)]
struct Planned {
    /// Errors, then correctness warnings, then other warnings, then the rest: the gravest goes alone.
    rank: u8,
    code: String,
    place: String,
    edits: Vec<Edit>,
    /// What tells its finding from others ([`site`]).
    site: Site,
}

/// A finding's rule, message (its numbers aside: they move), file and place.
type Site = (String, String, String, Pos);

fn site(record: &Record) -> Site {
    let field = |k: &str| record.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
    let message = field("message").chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
    let number = |k: &str| record.get(k).and_then(Json::as_u64).unwrap_or_default() as u32;
    (field("code"), message, field("path"), Pos::new(number("line"), number("col")))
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
                site: site(record),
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

/// A fix left out: its edits overlap one applied before it, or applying it did not help.
pub struct Skipped {
    pub code: String,
    pub place: String,
    pub why: String,
}

fn overlaps(a: &Edit, b: &Edit) -> bool {
    // Two insertions at one place both go in, in fix order. The same one twice is one too many.
    let same_insertion = a.start == a.end && a == b;
    a.path == b.path && ((a.start < b.end && b.start < a.end) || same_insertion)
}

/// Apply each fix whose edits overlap no earlier one, gravest first and then in order of where they
/// start, so the result does not depend on rule order. `texts` holds every touched file's current text.
/// Gives the fixes applied.
fn apply_round(texts: &mut BTreeMap<String, String>, fixes: Vec<Planned>, skipped: &mut Vec<Skipped>) -> Vec<Planned> {
    let mut taken: Vec<(Edit, String)> = Vec::new();
    let mut applied = Vec::new();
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
                    (Some(a), Some(b)) => a <= b,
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
            let why = format!("overlaps {by} and was left for the next round");
            skipped.push(Skipped { code: fix.code, place: fix.place, why });
            continue;
        }
        let owner = format!("{} at {}", fix.code, fix.place);
        taken.extend(fix.edits.iter().map(|edit| (edit.clone(), owner.clone())));
        applied.push(fix);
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
fn analyze(main: &str, cfg: &Config, texts: &BTreeMap<String, String>) -> Option<Vec<Record>> {
    for (path, text) in texts {
        crate::project::overlay::set(Path::new(path), text.clone());
    }
    let source = crate::project::overlay::read_to_string(Path::new(main)).ok()?;
    let analysis = Machine::analyze(&source, Some(Path::new(main)), cfg);
    Some(crate::linter::lint(&analysis))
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

fn errors(records: &[Record]) -> usize {
    records.iter().filter(|r| r.get("severity").and_then(Json::as_str) == Some("error")).count()
}

/// The line that `at` of the file at `path` stands on once `fixes` are applied.
fn moved(fixes: &[Planned], path: &str, at: Pos) -> u32 {
    let before = fixes.iter().flat_map(|f| &f.edits).filter(|e| e.path == path && e.start < at);
    let by = |e: &Edit| {
        let made = if e.end <= at { e.replacement.matches('\n').count() } else { 0 };
        made as i64 - i64::from(e.end.line.min(at.line)) + i64::from(e.start.line)
    };
    u32::try_from(i64::from(at.line) + before.map(by).sum::<i64>()).unwrap_or(1).max(1)
}

/// Which of `fixes` left their finding standing: after them its place holds as many of its kind as before, less one
/// for each fix it got.
fn outlived(before: &[Record], after: &[Record], fixes: &[Planned]) -> Vec<bool> {
    let on = |(code, message, path, _): Site, line| (code, message, path, Pos::new(line, 1));
    let moved = |s: Site| {
        let line = moved(fixes, &s.2, s.3);
        on(s, line)
    };
    let mut left: BTreeMap<Site, i64> = BTreeMap::new();
    let sites: Vec<Site> = fixes.iter().map(|f| moved(f.site.clone())).collect();
    sites.iter().for_each(|s| *left.entry(s.clone()).or_default() += 1);
    let was = before.iter().map(|r| (moved(site(r)), -1));
    let is = after.iter().map(site).map(|s| {
        let line = s.3.line;
        (on(s, line), 1)
    });
    for (s, by) in was.chain(is) {
        left.entry(s).and_modify(|n| *n += by);
    }
    sites.iter().map(|s| left[s] > 0).collect()
}

/// What tells a fix undone once from others in later rounds: its rule, and each edit with the text of its line.
type Identity = (String, Vec<(String, String, String)>);

fn identity(fix: &Planned, texts: &BTreeMap<String, String>) -> Identity {
    let line = |e: &Edit| texts.get(&e.path).and_then(|t| t.lines().nth(e.start.line.max(1) as usize - 1));
    let edits = fix.edits.iter();
    let edits = edits.map(|e| (e.path.clone(), e.replacement.clone(), line(e).unwrap_or_default().to_string()));
    (fix.code.clone(), edits.collect())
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
    /// Safe fixes, and all, the rounds left unapplied, those undone aside.
    pub open: [usize; 2],
}

/// Fix and re-analyze until no fix applies, none changes anything, or
/// [`MAX_ROUNDS`] is reached. `main` is the document as the analysis names it, `found` all of its findings.
/// `select` keeps those to fix.
///
/// A round stands only if each of its fixes removed its finding and the document has no more errors than before.
/// Else its text goes back and the fixes at fault are out, or, with none known, fewer of them go in together: each
/// holds for the text before the round, not for the others' results (one deletes a `\label` another's `\ref` names).
pub fn fixpoint(
    main: &str,
    cfg: &Config,
    mut found: Vec<Record>,
    select: &dyn Fn(&Record) -> bool,
    unsafe_fixes: bool,
) -> Outcome {
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    let mut originals: BTreeMap<String, String> = BTreeMap::new();
    let (mut applied, mut rounds, mut undone) = (0, 0, 0);
    let mut skipped = Vec::new();
    let mut refused: std::collections::BTreeSet<Identity> = Default::default();
    let open =
        |found: &[Record], all: bool| planned(&found.iter().filter(|r| select(r)).cloned().collect::<Vec<_>>(), all);
    'rounds: while rounds < MAX_ROUNDS {
        let mut fixes = open(&found, unsafe_fixes);
        for edit in fixes.iter().flat_map(|fix| &fix.edits) {
            if !originals.contains_key(&edit.path)
                && let Ok(text) = crate::project::overlay::read_to_string(Path::new(&edit.path))
            {
                originals.insert(edit.path.clone(), text.clone());
                texts.insert(edit.path.clone(), text);
            }
        }
        fixes.retain(|fix| !refused.contains(&identity(fix, &texts)));
        if fixes.is_empty() {
            break;
        }
        rounds += 1;
        let before = texts.clone();
        loop {
            let mut put_off = Vec::new();
            let mut done = apply_round(&mut texts, std::mem::take(&mut fixes), &mut put_off);
            if done.is_empty() || texts == before {
                break 'rounds;
            }
            let Some(next) = analyze(main, cfg, &texts) else {
                texts = before;
                break 'rounds;
            };
            let stays = outlived(&found, &next, &done);
            let more = errors(&next).saturating_sub(errors(&found));
            if more == 0 && !stays.contains(&true) && (done.len() == 1 || !new_errors(&found, &next)) {
                applied += done.len();
                skipped.append(&mut put_off);
                found = next;
                break;
            }
            texts = before.clone();
            undone += 1;
            let alone = done.len() == 1;
            let mut stays = stays.into_iter();
            // With errors more, whose fault a finding left is stays open.
            let (out, kept): (Vec<Planned>, Vec<Planned>) =
                done.drain(..).partition(|_| stays.next() == Some(true) && more == 0 || alone);
            let refuse = !out.is_empty();
            for fix in out {
                refused.insert(identity(&fix, &before));
                let why = match more {
                    0 => "was undone: its finding stays".to_string(),
                    n => format!("was undone: {} more", crate::util::plural(n, "error")),
                };
                skipped.push(Skipped { code: fix.code, place: fix.place, why });
            }
            fixes = kept;
            if !refuse {
                fixes.truncate(fixes.len() / 2);
            }
            if undone == MAX_UNDONE {
                break 'rounds;
            }
            if fixes.is_empty() {
                break;
            }
        }
    }
    crate::project::overlay::clear();
    let open =
        [false, true].map(|all| open(&found, all).iter().filter(|f| !refused.contains(&identity(f, &texts))).count());
    let changed = texts
        .into_iter()
        .filter_map(|(path, text)| {
            let original = originals.remove(&path)?;
            (original != text).then_some((path, (original, text)))
        })
        .collect();
    let remaining = found.into_iter().filter(|r| select(r)).collect();
    Outcome { changed, applied, rounds, skipped, remaining, open }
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
            Planned {
                rank: 0,
                code: "one".into(),
                place: "1".into(),
                edits: vec![edit(2, 4, "X")],
                site: Default::default(),
            },
            Planned {
                rank: 0,
                code: "two".into(),
                place: "2".into(),
                edits: vec![edit(3, 5, "Y")],
                site: Default::default(),
            },
            Planned {
                rank: 0,
                code: "three".into(),
                place: "3".into(),
                edits: vec![edit(5, 5, "+")],
                site: Default::default(),
            },
        ];
        let mut skipped = Vec::new();
        assert_eq!(apply_round(&mut texts, fixes, &mut skipped).len(), 2);
        assert_eq!(texts["virtual.tex"], "aXd+ef\n");
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].code, "two");
    }
}
