//! What a run reads outside its project and writes for another program to run. Both follow the files the run
//! opened, whatever command, macro or package named them: a text search finds a spelling only.

use crate::analysis::facts::Code;
use crate::analysis::machine::Analysis;
use crate::engine::tex::Span;
use crate::linter::Report;
use crate::project::paths::{dir_of, within};
use crate::queries::query::Record;
use std::path::{Path, PathBuf};

/// Where the document's own files write the name of `file`, else the main file's start: a macro or a package may
/// build the name.
pub fn named_at(report: &Report, file: &Path) -> Span {
    let analysis = report.analysis();
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    typed_at(report, &[&name, &stem]).unwrap_or(Span { file: analysis.main_file, line: 1, col: 1 })
}

/// The first place in the document's own files of the first of `words` they hold, an argument before running text.
pub fn typed_at(report: &Report, words: &[&str]) -> Option<Span> {
    let own = (0..report.analysis().files.len() as crate::engine::tex::FileId).filter(|&f| report.index.own(f));
    let texts: Vec<_> = own.filter_map(|f| Some((f, report.edits().text(f)?.1))).collect();
    // a brace on its line and no blank between: a name in an argument
    let argument = |body: &str, at: usize| {
        let open = body[..at].rfind(['{', '}', ' ', '\t', '\n']);
        open.is_some_and(|open| body[open..].starts_with('{'))
    };
    let first = |word: &str, wanted: &dyn Fn(&str, usize) -> bool| {
        texts.iter().find_map(|(file, text)| {
            let (at, _) = text.body().match_indices(word).find(|(at, _)| wanted(text.body(), *at))?;
            let at = text.pos(at);
            Some(Span { file: *file, line: at.line, col: at.col })
        })
    };
    let words = || words.iter().filter(|w| !w.is_empty());
    words().find_map(|w| first(w, &argument)).or_else(|| words().find_map(|w| first(w, &|_, _| true)))
}

pub fn ending(file: &Path) -> String {
    file.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// The folder of the main file, links resolved.
pub fn home(analysis: &Analysis) -> Option<PathBuf> {
    let main = analysis.files.get(analysis.main_file as usize)?;
    Some(dir_of(&Path::new(&main.path).canonicalize().ok()?).to_path_buf())
}

/// The files the run opened that neither the project nor the installation holds.
pub fn foreign(analysis: &Analysis) -> Vec<PathBuf> {
    let real = |p: &Path| p.canonicalize().ok();
    let Some(home) = home(analysis) else { return Vec::new() };
    let mut homes: Vec<PathBuf> = analysis.distribution.roots.iter().filter_map(|r| real(r)).collect();
    homes.push(home);
    let opened = analysis.files.iter().map(|f| f.path.as_str()).chain(analysis.facts.found.iter().map(String::as_str));
    let opened: std::collections::BTreeSet<PathBuf> =
        opened.filter_map(|p| real(Path::new(p))).filter(|p| crate::project::overlay::is_file(p)).collect();
    opened.into_iter().filter(|p| !homes.iter().any(|home| within(home, p))).collect()
}

/// [`foreign`] files of no kind that projects share: what `foreign-read` reports.
pub fn unshared(analysis: &Analysis) -> Vec<PathBuf> {
    let kinds = &analysis.settings.lints.foreign_read.kinds;
    foreign(analysis).into_iter().filter(|file| !kinds.contains(&ending(file))).collect()
}

/// [`unshared`] files that are not of the project's repository either: what the run read there is not the project's
/// to show or to send.
pub fn private(analysis: &Analysis) -> Vec<PathBuf> {
    let mut files = unshared(analysis);
    files.retain(|file| !crate::project::paths::of_project(analysis.main_path(), file));
    files
}

/// Leaves out what the findings quote where the run read a file that is not the project's to show. A lint goes into
/// logs and annotations others read, and a document can put such a file into a message by any macro
/// (`\csname` of a line it read), so no word is trusted: a finding keeps its rule, its place and the rule's summary.
/// A file of the project's repository is the project's.
pub fn withhold(analysis: &Analysis, records: &mut Vec<Record>) {
    let files = private(analysis);
    let Some(first) = files.first() else { return };
    let note = format!("not quoted: `{}` outside the project was read", first.display());
    let theirs = |r: &Record| {
        let path = r.get("path").and_then(|p| Path::new(p.as_str()?).canonicalize().ok());
        path.is_some_and(|p| files.contains(&p))
    };
    records.retain(|r| !theirs(r));
    for record in records {
        let code = record.get("code").and_then(|c| c.as_str()).unwrap_or_default();
        let Some(rule) = crate::linter::explanation(code).filter(|r| r.code != Code::ForeignRead) else { continue };
        record.insert("message".into(), format!("{} ({note})", rule.summary).into());
        record.insert("name".into(), "".into());
        record.insert("fix".into(), serde_json::Value::Null);
        ["edits", "applicability", "alternatives", "related"].iter().for_each(|k| _ = record.remove(*k));
    }
}

/// The files with characters on the page.
pub fn typeset(analysis: &Analysis) -> std::collections::HashSet<PathBuf> {
    let files: std::collections::HashSet<_> = analysis.facts.text.at.iter().map(|s| s.span.file).collect();
    let path = |f| Path::new(analysis.file_name(f)).canonicalize().ok();
    files.into_iter().filter_map(path).collect()
}

pub fn foreign_read(report: &mut Report) {
    let analysis = report.analysis();
    let foreign = unshared(analysis);
    if foreign.is_empty() {
        return;
    }
    let typeset = typeset(analysis);
    let private = private(analysis);
    for file in foreign {
        let (span, shown) = (named_at(report, &file), file.display().to_string());
        let then = if typeset.contains(&file) { ", and puts its text into the PDF" } else { "" };
        let unasked = analysis.settings.lints.links.network && private.contains(&file);
        let links = if unasked { ". No link is asked for, as a request could carry its text" } else { "" };
        let message = format!("reads `{shown}`, which is outside the project and the TeX installation{then}{links}");
        report.add(span, &shown, message, Some("copy it into the project, or remove the command".into()));
    }
}
