//! The outcomes of `%\satex@assert`, `%\satex@assume` and
//! `%\satex@configure` ([`crate::analysis::machine::directive`]), joined over every
//! path that read them.

use crate::analysis::machine::Analysis;
use crate::analysis::machine::directive::{ASSUMED, CODES, FAILS, HOLDS, INVALID, OPEN, SKIPPED};
use crate::engine::tex::Span;
use std::collections::BTreeMap;

/// Each directive's messages per outcome code, in source order.
pub fn outcomes(analysis: &Analysis) -> BTreeMap<Span, BTreeMap<&'static str, Vec<String>>> {
    let mut out: BTreeMap<Span, BTreeMap<&'static str, Vec<String>>> = BTreeMap::new();
    for d in &analysis.facts.diagnostics {
        if CODES.contains(&d.code) {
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
pub fn verdicts(analysis: &Analysis) -> Vec<(Span, &'static str, String)> {
    let mut out = Vec::new();
    for (span, by) in outcomes(analysis) {
        let unreached = || {
            let skipped = by.get(SKIPPED)?.iter().find(|t| t.starts_with("\\satex@assert"))?;
            Some(format!("no path reads `{skipped}`"))
        };
        let assertion = match (by.contains_key(FAILS), by.contains_key(OPEN), by.contains_key(HOLDS)) {
            (true, ..) => first(by.get(FAILS)).map(|m| ("assertion-refuted", m)),
            (_, true, _) => first(by.get(OPEN)).map(|m| ("assertion-unknown", m)),
            (.., true) => first(by.get(HOLDS)).map(|m| ("assertion-proved", proof(&m))),
            _ => unreached().map(|m| ("assertion-unknown", m)),
        };
        let assumed = by.get(ASSUMED).map(|m| ("assumption-made", m.join(". ")));
        let invalid = first(by.get(INVALID)).map(|m| ("invalid-directive", m));
        out.extend([assertion, assumed, invalid].into_iter().flatten().map(|(code, m)| (span, code, m)));
    }
    out
}
