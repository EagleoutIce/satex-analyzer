//! The outcomes of `%\satex@assert`, `%\satex@assume` and
//! `%\satex@configure` ([`crate::analysis::machine::directive`]), joined over every
//! path that read them.

use crate::analysis::facts::Code;
use crate::analysis::machine::Analysis;
use crate::engine::tex::Span;
use std::collections::BTreeMap;

/// Each directive's messages per outcome code, in source order.
pub fn outcomes(analysis: &Analysis) -> BTreeMap<Span, BTreeMap<Code, Vec<String>>> {
    let mut out: BTreeMap<Span, BTreeMap<Code, Vec<String>>> = BTreeMap::new();
    for d in &analysis.facts.diagnostics {
        if d.code.meaning().directive {
            let messages = out.entry(d.span).or_default().entry(d.code).or_default();
            if !messages.contains(&d.message) {
                messages.push(d.message.clone());
            }
        }
    }
    out
}

/// The path's message with "on every path" after the condition: `c` holds on every path: what it read.
pub fn proof(message: &str) -> String {
    match message.split_once("` holds") {
        Some((cond, rest)) => format!("{cond}` holds on every path{rest}"),
        None => format!("{message} on every path"),
    }
}

pub fn first(messages: Option<&Vec<String>>) -> Option<String> {
    let messages = messages?;
    let more = messages.len().saturating_sub(1);
    let first = messages.first()?.clone();
    Some(if more > 0 { format!("{first} (and on {more} more paths)") } else { first })
}

/// Every directive's findings, joined over the paths: where, the rule and
/// the message.
pub fn verdicts(analysis: &Analysis) -> Vec<(Span, Code, String)> {
    let mut out = Vec::new();
    for (span, by) in outcomes(analysis) {
        let unreached = || {
            let skipped = by.get(&Code::DirectiveSkipped)?.iter().find(|t| t.starts_with("\\satex@assert"))?;
            Some(format!("no path reads `{skipped}`"))
        };
        let assertion = match (
            by.contains_key(&Code::AssertFails),
            by.contains_key(&Code::AssertOpen),
            by.contains_key(&Code::AssertHolds),
        ) {
            (true, ..) => first(by.get(&Code::AssertFails)).map(|m| (Code::AssertionRefuted, m)),
            (_, true, _) => first(by.get(&Code::AssertOpen)).map(|m| (Code::AssertionUnknown, m)),
            (.., true) => first(by.get(&Code::AssertHolds)).map(|m| (Code::AssertionProved, proof(&m))),
            _ => unreached().map(|m| (Code::AssertionUnknown, m)),
        };
        let assumed = by.get(&Code::Assumed).map(|m| (Code::AssumptionMade, m.join(". ")));
        let invalid = first(by.get(&Code::DirectiveInvalid)).map(|m| (Code::InvalidDirective, m));
        out.extend([assertion, assumed, invalid].into_iter().flatten().map(|(code, m)| (span, code, m)));
    }
    out
}
