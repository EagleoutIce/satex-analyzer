use crate::analysis::facts::Code;
use std::io::Write;

use super::{Context, Format, Output, parse_filter};
use crate::cli::render;
use crate::linter as lint;
use crate::linter::apply::{self, Outcome};
use crate::project::config::FailOn;
use crate::queries::query::Record;

#[derive(Clone, Copy, Default)]
pub struct Fixing {
    pub fix: bool,
    pub unsafe_fixes: bool,
    pub diff: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Selection<'a> {
    pub filter: Option<&'a str>,
    pub all: bool,
    pub rules: bool,
    pub explain: Option<&'a str>,
    pub chktex: bool,
    pub style: bool,
}

pub fn failure(records: &[Record], analysis: &crate::analysis::machine::Analysis, fail_on: FailOn) -> Option<String> {
    let count = |severities: &[&str]| {
        records
            .iter()
            .filter(|r| !lint::suppressed(r))
            .filter(|r| r.get("severity").and_then(|v| v.as_str()).is_some_and(|v| severities.contains(&v)))
            .count()
    };
    let found = match fail_on {
        FailOn::Never => return None,
        FailOn::Error | FailOn::Incomplete => (count(&["error"]), "error"),
        FailOn::Warning => (count(&["error", "warning"]), "error or warning"),
    };
    let incomplete = || crate::cli::render::incomplete(analysis, crate::cli::render::unchecked(records)).is_some();
    match (found, fail_on == FailOn::Incomplete && incomplete()) {
        ((0, _), false) => None,
        ((0, _), true) => Some("the run did not read the whole document".into()),
        ((n, what), _) => Some(format!(
            "{n} finding{} of severity {what} (lints.fail-on: {})",
            if n == 1 { "" } else { "s" },
            fail_on.as_str()
        )),
    }
}

/// The `name` of the finding that says a run was cut short.
pub const INCOMPLETE: &str = "incomplete-run";

/// What every format owes a run that did not read the whole document: the findings its text alone already gives, added
/// to `records`, and the finding that says so. A format without a closing line would otherwise read as clean.
pub fn close(records: &mut Vec<Record>, analysis: &crate::analysis::machine::Analysis, source: &str) -> Option<Record> {
    if !analysis.coverage().complete() || analysis.stopped() {
        let main = analysis.main_path();
        if main.is_file() {
            let (_, mut early) = crate::linter::early::lint(source, main, &analysis.settings);
            early.retain(|r| r["origin"] == "document");
            let open: Vec<_> =
                crate::linter::early::unchecked(&early, records, analysis).into_iter().cloned().collect();
            records.extend(open);
        }
    }
    let why = crate::cli::render::incomplete(analysis, crate::cli::render::unchecked(records))?;
    let rule = crate::linter::explanation(Code::UnreadDocument.as_str())?;
    let main = analysis.main_path();
    let record = serde_json::json!({
        "code": rule.code, "number": rule.number(), "category": rule.category.as_str(), "severity": "info",
        "name": INCOMPLETE, "reference": "", "origin": "build", "fix": null,
        "file": main.file_name().unwrap_or_default().to_string_lossy(), "path": main.display().to_string(),
        "line": 1, "col": 1, "message": format!("incomplete: {why}"),
    });
    record.as_object().cloned()
}

pub fn run(
    context: &Context,
    selection: Selection<'_>,
    fixing: Fixing,
    out: &mut impl Write,
) -> Result<Output, String> {
    let Selection { filter, all, rules, explain, chktex, style } = selection;
    if fixing.diff && context.format != Format::Text {
        return Err(format!("`--diff` prints a unified diff, never `--format {}`", context.format.as_str()));
    }
    if rules {
        return Ok(Output::Records(lint::rules()));
    }
    if chktex {
        return Ok(Output::Records(lint::chktex::coverage()));
    }
    if let Some(code) = explain {
        let rule = lint::explanation(code).ok_or_else(|| {
            let codes: Vec<String> = lint::all().map(|r| r.code.to_string()).collect();
            let near =
                crate::util::nearest::closest(code, &codes).map_or(".".into(), |n| format!(": did you mean `{n}`?"));
            format!("no rule called `{code}`{near} `satex lint --rules` lists them")
        })?;
        let text = match context.format {
            Format::Json => serde_json::to_string_pretty(&serde_json::json!({
                "code": rule.code,
                "number": rule.number(),
                "since": rule.since,
                "engines": rule.engines.iter().map(|e| e.as_str()).collect::<Vec<_>>(),
                "category": rule.category.as_str(),
                "severity": rule.severity.as_str(),
                "summary": rule.summary,
                "explanation": lint::cite::linkify_citations(rule.explanation),
                "references": rule.references.iter()
                    .map(|r| serde_json::json!({"cite": r.cite(), "url": r.url()}))
                    .collect::<Vec<_>>(),
            }))
            .map_err(|e| e.to_string())?,
            _ => {
                let sources = match rule.references.is_empty() {
                    true => String::new(),
                    false => format!(
                        "\n\nSee {}.",
                        rule.references
                            .iter()
                            .map(|r| format!("[{}]({})", r.cite(), r.url()))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                };
                format!(
                    "{}  {}\n{}\n\n{}{sources}\n\nTurn it off with `lint_off: [{name}]` in satex.yaml, \
                     or `--set 'lint_off+=[{name}]'`.",
                    render::heading(&lint::label(rule.code.as_str())),
                    render::label(&format!(
                        "{} / {} / since {}",
                        rule.category.as_str(),
                        rule.severity.as_str(),
                        rule.since
                    )),
                    rule.summary,
                    rule.explanation,
                    name = rule.code.as_str()
                )
            }
        };
        let _ = writeln!(out, "{text}");
        return Ok(Output::Done);
    }
    let filter = parse_filter(filter)?;
    let select = |record: &Record| (all || record["origin"] != "library") && filter.accepts(record);
    let timings = &context.analysis.timings;
    let every = crate::queries::query::Filter::Always;
    let asked = if fixing.fix || fixing.diff { &every } else { &filter };
    let found = timings
        .around(crate::util::timing::Phase::Lint, || lint::lint_products(context.analysis, context.source, asked));
    super::known_fields(&filter, &found, "finding")?;
    let fixes = (fixing.fix || fixing.diff) && !style;
    if !fixes {
        let outside = lint::left_outside(context.analysis, &found).filter(|_| !all);
        let records: Vec<Record> = found.into_iter().filter(|r| select(r)).chain(outside).collect();
        if !style {
            return Ok(Output::Lint(records));
        }
        return Ok(Output::Records(lint::style_candidates(&records, &context.analysis.settings.lints.style_prompt)));
    }
    let (hidden, found): (Vec<Record>, Vec<Record>) = found.into_iter().partition(lint::suppressed);
    let analysis = context.analysis;
    let main = analysis.file_name(analysis.main_file).to_string();
    if !std::path::Path::new(&main).is_file() {
        return Err("`--fix` and `--diff` change files: name the document with -f".into());
    }
    let outside = lint::left_outside(analysis, &found).filter(|_| !all);
    let outcome = timings.around(crate::util::timing::Phase::Fix, || {
        apply::fixpoint(&main, &analysis.settings, apply::reading(analysis, found), &select, fixing.unsafe_fixes)
    });
    let summary = summary(&outcome, fixing);
    if fixing.diff {
        for (path, (old, new)) in &outcome.changed {
            let _ = write!(out, "{}", apply::unified(path, old, new));
        }
        anstream::eprintln!("{summary}");
        return Ok(Output::Done);
    }
    // a rename over a read-only file would lift the protection
    let protected = |p: &str| std::fs::metadata(p).is_ok_and(|m| m.permissions().readonly());
    if let Some(path) = outcome.changed.keys().find(|p| protected(p)) {
        return Err(format!("{path} is read-only: nothing was fixed"));
    }
    apply::write(&outcome)?;
    let changed = !outcome.changed.is_empty();
    let remaining = outcome.remaining.into_iter().chain(hidden.into_iter().filter(&select)).chain(outside).collect();
    Ok(Output::Fixed { remaining, summary, changed })
}

fn summary(outcome: &Outcome, fixing: Fixing) -> String {
    let verb = if fixing.diff { "would fix" } else { "fixed" };
    let mut text = format!(
        "{verb} {} in {} {}, {} remaining",
        outcome.applied,
        outcome.rounds,
        if outcome.rounds == 1 { "round" } else { "rounds" },
        outcome.remaining.len()
    );
    let [safe, all] = outcome.open;
    let more = all - safe;
    if safe > 0 {
        text.push_str(&format!(", {safe} still fixable after {} rounds", outcome.rounds));
    }
    if more > 0 && !fixing.unsafe_fixes {
        text.push_str(&format!(" ({more} more with --unsafe-fixes)"));
    }
    for skipped in &outcome.skipped {
        text.push_str(&format!("\n{} at {} {}", skipped.code, skipped.place, skipped.why));
    }
    text
}
