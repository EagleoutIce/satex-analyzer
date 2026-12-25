use std::io::Write;

use super::{Context, Format, Output, parse_filter};
use crate::cli::render;
use crate::linter as lint;
use crate::linter::apply::{self, Outcome};
use crate::project::config::FailOn;
use crate::queries::query::Record;

/// What `satex lint` does with the fixes: `--fix` writes them, `--diff`
/// prints them, `--unsafe-fixes` lets either take the unsafe ones too.
#[derive(Clone, Copy, Default)]
pub struct Fixing {
    pub fix: bool,
    pub unsafe_fixes: bool,
    pub diff: bool,
}

/// Which findings `satex lint` is asked for: the rule filter, whether
/// findings from loaded files count, and the listings that report on the
/// rules themselves instead of the document.
#[derive(Clone, Copy, Default)]
pub struct Selection<'a> {
    pub filter: Option<&'a str>,
    pub all: bool,
    pub rules: bool,
    pub explain: Option<&'a str>,
    pub chktex: bool,
    pub style: bool,
}

/// Why `satex lint` fails under `fail_on`, or `None`: the findings it shows and whether the run read
/// the document, the two facts a CI job cares about.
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
    // the printed verdict and this one are one function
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
                    "{}  {}\n{}\n\n{}{sources}",
                    render::heading(&lint::label(rule.code)),
                    render::label(&format!(
                        "{} / {} / since {}",
                        rule.category.as_str(),
                        rule.severity.as_str(),
                        rule.since
                    )),
                    rule.summary,
                    rule.explanation
                )
            }
        };
        let _ = writeln!(out, "{text}");
        return Ok(Output::Done);
    }
    let filter = parse_filter(filter)?;
    let select = |record: &Record| (all || record["origin"] != "library") && filter.accepts(record);
    let timings = &context.analysis.timings;
    // a fix is judged by every finding
    let every = crate::queries::query::Filter::Always;
    let asked = if fixing.fix || fixing.diff { &every } else { &filter };
    let found = timings
        .around(crate::util::timing::Phase::Lint, || lint::lint_products(context.analysis, context.source, asked));
    super::known_fields(&filter, &found, "finding")?;
    let fixes = (fixing.fix || fixing.diff) && !style;
    if !fixes {
        let records: Vec<Record> = found.into_iter().filter(|r| select(r)).collect();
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
    let outcome = timings.around(crate::util::timing::Phase::Fix, || {
        apply::fixpoint(
            &main,
            &analysis.settings,
            apply::Reading { found, ..apply::read(analysis) },
            &select,
            fixing.unsafe_fixes,
        )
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
    // the caller ends it like every lint: listing, verdict, exit code
    let remaining = outcome.remaining.into_iter().chain(hidden.into_iter().filter(&select)).collect();
    Ok(Output::Fixed { remaining, summary, changed })
}

/// `fixed 3 in 2 rounds, 4 remaining (1 more with --unsafe-fixes)`, and a
/// line for every fix that was put off because it overlapped another.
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
