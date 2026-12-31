//! Whether a run read all of its document, in words.

use crate::analysis::facts::Code;
use crate::analysis::machine::Analysis;
use crate::queries::query::Record;
use crate::queries::records::shown;
use crate::util::plural;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Weight {
    Good,
    Imprecision,
    Warning,
}

pub fn incomplete(analysis: &Analysis, unchecked: usize) -> Option<String> {
    coverage(analysis, unchecked, false).1.strip_prefix("incomplete: ").map(str::to_string)
}

pub fn coverage(analysis: &Analysis, unchecked: usize, terminal: bool) -> (Weight, String) {
    let (weight, verdict) = wording(analysis, unchecked, terminal);
    if let Some(assumed) = analysis.preamble_unknown().filter(|_| !analysis.stopped()) {
        let shown = if terminal { "no document reads this file, its preamble is unknown" } else { &assumed.message };
        return (Weight::Warning, format!("incomplete: {shown} ({})", assumed.code));
    }
    match !verdict.starts_with("incomplete") && analysis.coverage().partial() {
        true => (Weight::Warning, "incomplete: the run did not read the whole document".to_string()),
        false => (weight, verdict),
    }
}

/// tex.web § 360: the document began, and its text ran out before TeX accepted `\end`.
fn never_ends(analysis: &Analysis) -> bool {
    let began = |o: &crate::analysis::facts::Occurrence| {
        o.kind == crate::engine::builtins::OccKind::BeginEnvironment && o.certain && o.key == "document"
    };
    !analysis.facts.job_ended && analysis.facts.occurrences.iter().any(began)
}

pub fn wording(analysis: &Analysis, unchecked: usize, terminal: bool) -> (Weight, String) {
    let place = |hit: &crate::analysis::machine::LimitHit| match hit.at.line {
        0 => String::new(),
        line => format!(" at {}:{line}", analysis.short_name(hit.at.file)),
    };
    if let Some(crate::analysis::machine::Gap::Fatal(at)) = analysis.coverage().first() {
        let at = format!(
            "{}:{}:{}",
            analysis.short_name(at.file),
            at.line,
            shown_col(analysis.file_name(at.file), at.line, at.col)
        );
        return match terminal {
            true => (Weight::Warning, format!("incomplete: TeX stops at {at}")),
            false => (Weight::Warning, format!("incomplete: TeX's fatal stop at {at} ended the run")),
        };
    }
    let stop = analysis.limits.iter().find(|h| matches!(h.key, "seconds" | "memory"));
    let unread =
        || analysis.facts.diagnostics.iter().filter(|d| matches!(d.code, Code::FileNotRead | Code::UnresolvedInput));
    let first = unread().find_map(|d| unread_name(&d.message)).map(crate::linter::shared::readable);
    let unread = unread().count();
    let lacking = || match (first, unread) {
        (Some(name), 1) => format!("1 file not read ({name})"),
        (Some(name), n) => format!("{n} files not read ({name} and {} more)", n - 1),
        (None, n) => format!("{} not read", plural(n, "file")),
    };
    let cut: Vec<String> = analysis
        .limits
        .iter()
        .filter(|h| !matches!(h.key, "seconds" | "memory"))
        .map(|h| format!("limits.{} = {}{}", h.key, h.shown(), place(h)))
        .collect();
    let mut gaps: Vec<(Code, &crate::analysis::facts::Diagnostic)> = Vec::new();
    for d in &analysis.facts.diagnostics {
        let gap = d.severity == crate::analysis::facts::Severity::Unsupported
            // An `Info` is a fact of the document, as a group still open at the main file's end: nothing was widened.
            || d.code.meaning().widens && d.severity != crate::analysis::facts::Severity::Info
            || d.code.meaning().reach == crate::analysis::facts::Reach::NotRun
            // TeX never gets past it, so later reads are not part of TeX's run.
            || d.code == Code::EndlessLoop && d.severity != crate::analysis::facts::Severity::Imprecision;
        if gap && !gaps.iter().any(|(c, _)| *c == d.code) {
            gaps.push((d.code, d));
        }
    }
    let gaps = match gaps.len() {
        0 => String::new(),
        n => {
            let name = |code: Code, d: &crate::analysis::facts::Diagnostic| match code {
                Code::LimitReached => format!("{} reached", d.message.split(' ').next().unwrap_or_default()),
                code => code.to_string(),
            };
            let at = |&(code, d): &(Code, &crate::analysis::facts::Diagnostic)| match d.span.line {
                0 => format!("{} ({})", d.message.split(": ").next().unwrap_or_default(), name(code, d)),
                line => format!("{} at {}:{line}", name(code, d), analysis.short_name(d.span.file)),
            };
            let shown: Vec<String> = gaps.iter().take(3).map(at).collect();
            let more = if n > 3 { format!(" and {} more", n - 3) } else { String::new() };
            format!("{}{more}", shown.join(", "))
        }
    };
    let unread_format = |d: &crate::analysis::facts::Diagnostic| d.code == Code::FormatTruncated && analysis.exhausted;
    if stop.is_none() && analysis.facts.diagnostics.iter().any(unread_format) {
        return (
            Weight::Warning,
            "incomplete: the format was not read to the end, nor the document analyzed".to_string(),
        );
    }
    let whole = stop.is_none() && !analysis.exhausted && unread == 0 && gaps.is_empty();
    if whole && unchecked > 0 {
        return (Weight::Warning, format!("incomplete: {} left unchecked by the rules", plural(unchecked, "part")));
    }
    if whole && cut.is_empty() && never_ends(analysis) {
        let message = match terminal {
            true => "complete, but TeX stops without a PDF",
            false => "complete: TeX finds no legal `\\end` at the end of the file and writes no PDF",
        };
        return (Weight::Warning, message.to_string());
    }
    if terminal {
        return match (stop, analysis.exhausted, unread, cut.is_empty()) {
            (Some(hit), ..) => {
                (Weight::Warning, format!("incomplete: limits.{} = {}{}", hit.key, hit.shown(), place(hit)))
            }
            (None, true, ..) => (Weight::Warning, "incomplete: budget ran out".to_string()),
            (None, false, n, _) if n > 0 => (Weight::Warning, format!("incomplete: {}", lacking())),
            (None, false, _, _) if !gaps.is_empty() => (Weight::Warning, format!("incomplete: {gaps}")),
            (None, false, _, false) => (Weight::Imprecision, format!("complete, approximated by {}", cut.join(", "))),
            _ => (Weight::Good, "complete".to_string()),
        };
    }
    match (stop, analysis.exhausted, unread, cut.is_empty()) {
        (Some(hit), ..) => {
            (Weight::Warning, format!("incomplete: limits.{} = {} stopped the run{}", hit.key, hit.shown(), place(hit)))
        }
        (None, true, ..) if !cut.is_empty() => {
            (Weight::Warning, format!("incomplete: {} stopped the run", cut[cut.len() - 1]))
        }
        (None, true, ..) => (Weight::Warning, "incomplete: the run's budget ran out".to_string()),
        (None, false, n, _) if n > 0 => (Weight::Warning, format!("incomplete: {}", lacking())),
        (None, false, _, _) if !gaps.is_empty() => (Weight::Warning, format!("incomplete: {gaps}")),
        (None, false, _, false) => {
            (Weight::Imprecision, format!("complete, approximated where {} cut it", cut.join(", ")))
        }
        _ => (Weight::Good, "complete: the run reached the end".to_string()),
    }
}

pub fn shown_col(path: &str, line: u32, col: u32) -> u32 {
    let at = shown(vec![Record::from_iter([
        ("path".into(), path.into()),
        ("line".into(), line.into()),
        ("col".into(), col.into()),
    ])]);
    at[0]["col"].as_u64().map_or(col, |c| c as u32)
}

fn unread_name(message: &str) -> Option<&str> {
    let quoted = message.strip_prefix("input file `").and_then(|m| m.split_once('`'));
    quoted.or_else(|| message.split_once(" exists but ")).map(|(name, _)| name)
}
