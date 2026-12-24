//! What a run reads outside its project and writes for another program to run. Both follow the files the run
//! opened, whatever command, macro or package named them: a text search finds a spelling only.

use std::path::{Path, PathBuf};

use crate::analysis::machine::Analysis;
use crate::engine::tex::Span;
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::project::paths::{dir_of, within};
use crate::queries::query::Record;

pub static RULES: &[Rule] = &[
    Rule {
        code: "foreign-read",
        since: "0.2.8",
        category: Category::Security,
        severity: Severity::Warning,
        summary: "reads a file outside the project",
        explanation: "\
TeX reads any file you can read: `openin_any` in `texmf.cnf` is `a`, for all, by
default.  So `\\openin`, `\\input` or `\\verbatiminput` of a document somebody sent
you can put `~/.ssh/config` or `/etc/passwd` into the PDF you send back.  The run
opened a file that is neither in the project nor in the TeX installation, and whose
name is not that of a TeX file, a bibliography, an image or a data table
(`lints.foreign-read.kinds`).  The document also does not build elsewhere.

Fix by copying the file into the project, or by removing the command.  Build
documents you do not trust with `openin_any=p`, which keeps TeX in the project.",
        references: &[Ref { source: Source::TeXWeb, at: "§ 1275" }, Ref { source: Source::TexLive, at: "openin_any" }],
        fixes: &[],
        engines: &[],
        run: foreign_read,
    },
    Rule {
        code: "runnable-write",
        since: "0.2.8",
        category: Category::Security,
        severity: Severity::Warning,
        summary: "writes a file that programs run",
        explanation: "\
TeX writes any file name in the project, without shell escape.  Some names are code
that a later command runs: `latexmk` runs `latexmkrc` as Perl, `make` runs a `Makefile`,
a shell its scripts.  So a document can wait for the next build to run a program.  TeX Live
refuses names with a leading dot (`openout_any=p`), other systems may not.  The names and
endings are `lints.runnable-write.names` and `lints.runnable-write.endings`.

Fix by removing the command, or by shipping the script as a file of the project.",
        references: &[
            Ref { source: Source::TeXWeb, at: "§ 1374" },
            Ref { source: Source::Latexmk, at: "CONFIGURATION/INITIALIZATION (RC) FILES" },
            Ref { source: Source::TexLive, at: "openout_any" },
        ],
        fixes: &[],
        engines: &[],
        run: runnable_write,
    },
];

/// Where the document's own files write the name of `file`, else the main file's start: a macro or a package may
/// build the name.
fn named_at(report: &Report, file: &Path) -> Span {
    let analysis = report.analysis();
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let own = (0..analysis.files.len() as crate::engine::tex::FileId).filter(|&f| report.index.own(f));
    let spots: Vec<_> = own.filter_map(|f| Some((f, report.edits().text(f)?.1))).collect();
    let at = |word: &str| {
        spots.iter().find_map(|(f, text)| {
            let at = text.pos(text.body().find(word)?);
            Some(Span { file: *f, line: at.line, col: at.col })
        })
    };
    at(&name).or_else(|| at(&stem)).unwrap_or(Span { file: analysis.main_file, line: 1, col: 1 })
}

fn ending(file: &Path) -> String {
    file.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// The files the run opened that neither the project nor the installation holds.
fn foreign(analysis: &Analysis) -> Vec<PathBuf> {
    let real = |p: &Path| p.canonicalize().ok();
    let Some(main) = analysis.files.get(analysis.main_file as usize).and_then(|f| real(Path::new(&f.path))) else {
        return Vec::new();
    };
    let mut homes: Vec<PathBuf> = analysis.distribution.roots.iter().filter_map(|r| real(r)).collect();
    homes.push(dir_of(&main).to_path_buf());
    let opened = analysis.files.iter().map(|f| f.path.as_str()).chain(analysis.facts.found.iter().map(String::as_str));
    let opened: std::collections::BTreeSet<PathBuf> =
        opened.filter_map(|p| real(Path::new(p))).filter(|p| crate::project::overlay::is_file(p)).collect();
    opened.into_iter().filter(|p| !homes.iter().any(|home| within(home, p))).collect()
}

/// [`foreign`] files of no kind that projects share: what `foreign-read` reports.
fn unshared(analysis: &Analysis) -> Vec<PathBuf> {
    let kinds = &analysis.settings.lints.foreign_read.kinds;
    foreign(analysis).into_iter().filter(|file| !kinds.contains(&ending(file))).collect()
}

/// Leaves out what the findings quote where the run read a file that is not the project's to show. A lint goes into
/// logs and annotations others read, and a document can put such a file into a message by any macro
/// (`\csname` of a line it read), so no word is trusted: a finding keeps its rule, its place and the rule's summary.
/// A file of the project's repository is the project's.
pub(crate) fn withhold(analysis: &Analysis, records: &mut Vec<Record>) {
    let mut files = unshared(analysis);
    if files.is_empty() {
        return;
    }
    files.retain(|file| !crate::project::paths::of_project(analysis.main_path(), file));
    let Some(first) = files.first() else { return };
    let note = format!("not quoted: `{}` outside the project was read", first.display());
    let theirs = |r: &Record| {
        let path = r.get("path").and_then(|p| Path::new(p.as_str()?).canonicalize().ok());
        path.is_some_and(|p| files.contains(&p))
    };
    records.retain(|r| !theirs(r));
    for record in records {
        let code = record.get("code").and_then(|c| c.as_str()).unwrap_or_default();
        let Some(rule) = crate::linter::explanation(code).filter(|r| !std::ptr::eq(*r, &RULES[0])) else { continue };
        record.insert("message".into(), format!("{} ({note})", rule.summary).into());
        record.insert("name".into(), "".into());
        record.insert("fix".into(), serde_json::Value::Null);
        ["edits", "applicability", "alternatives", "related"].iter().for_each(|k| _ = record.remove(*k));
    }
}

fn foreign_read(report: &mut Report) {
    let analysis = report.analysis();
    for file in unshared(analysis) {
        let (span, shown) = (named_at(report, &file), file.display().to_string());
        let message = format!("reads `{shown}`, which is outside the project and the TeX installation");
        report.add(span, &shown, message, Some("copy it into the project, or remove the command".into()));
    }
}

fn runnable_write(report: &mut Report) {
    let analysis = report.analysis();
    let runs = &analysis.settings.lints.runnable_write;
    for written in analysis.facts.written_files.iter() {
        let file = Path::new(written.trim());
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        if !runs.names.iter().any(|n| name == n.as_str()) && !runs.endings.contains(&ending(file)) {
            continue;
        }
        let message = format!("writes `{}`, which programs run as code", file.display());
        let help = "remove the command, or ship the file with the project";
        report.add(named_at(report, file), &name, message, Some(help.into()));
    }
}
