//! Numbers set next to their unit by hand, which siunitx does properly.

use crate::analysis::facts::Code;
use crate::fixed::HashSet;

use crate::analysis::facts::Quantity;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::FileId;
use crate::linter::fix::{Applicability, Fix};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};

pub static RULES: &[Rule] = &[
    Rule {
        code: Code::HandSetQuantity,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "hand-set number and unit",
        explanation: "\
`2ms` sets the number and the unit as one word, so the line may break
between them and the unit is italic in math.  The
[SI brochure](https://www.bipm.org/en/publications/si-brochure) (9th ed.,
§ 5.4.3) asks for a non-breaking space and an upright unit, and
[siunitx](https://ctan.org/pkg/siunitx) does both.

The rule reads what the run typeset: a digit run followed by letters or unit
signs (`\u{b0}C`, `\u{b5}m`, `m/s\u{b2}`) with no space token between them, where the unit is
one of `conventions.units.symbols`, with or without a prefix, and the document
set it itself.  A single italic letter in a formula (`$2N$`) is a variable.

Fix by loading `\\usepackage{siunitx}` and writing `\\qty{⟨number⟩}{⟨unit⟩}`.",
        references: &[Ref { source: Source::SiBrochure, at: "5.4.3" }, Ref { source: Source::Siunitx, at: "\\qty" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: hand_set_quantity,
    },
    Rule {
        code: Code::HandSetOrdinal,
        since: "0.2.11",
        category: Category::Style,
        severity: Severity::Info,
        summary: "ordinal ending typed by hand",
        explanation: "\
`2nd`, `3rd` and `21st` have the ending typed by hand, so a number that changes
keeps the old one (`22th`).  `\\nth{2}` of [nth](https://ctan.org/pkg/nth) adds
the ending that belongs to the number, and one option decides for all of
them whether it is raised (`\\usepackage[super]{nth}`).

The rule reads the digits and the ending the run set in one word, in the
languages of `lints.hand-set-ordinal.languages` (by `\\languagename`).  Numbers
with a separator (`1,000th`), fractions, code and raised endings
(`2\\textsuperscript{nd}`) are left alone.

Fix by loading `\\usepackage{nth}` and writing `\\nth{2}`.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: hand_set_ordinal,
    },
];

/// siunitx's macros for a symbol, reading a prefix off it when it has one, the
/// longest first (`da` before `d`). A unit TeX itself names (tex.web § 458) is
/// that length: `12pt` is no picotonne. It reads as SI only in a metric family,
/// where another of TeX's units splits onto the same symbol (`cm` and `mm`).
fn siunitx(units: &crate::project::config::Units, unit: &str) -> Option<String> {
    // A symbol siunitx has no macro for is written as it prints.
    let written = |symbol: &str, call: String| if symbol.starts_with('\\') { call } else { unit.to_string() };
    if let Some(symbol) = units.symbols.get(unit) {
        return Some(written(symbol, symbol.clone()));
    }
    let split = |unit: &str| {
        let mut prefixes: Vec<_> = units.prefixes.iter().collect();
        prefixes.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
        prefixes.into_iter().find_map(|(prefix, macros)| {
            let rest = unit.strip_prefix(prefix.as_str())?;
            let symbol = units.symbols.get(rest).filter(|_| !units.unprefixed.iter().any(|u| u == rest))?;
            Some((prefix.clone(), symbol.clone(), written(symbol, format!("{macros}{symbol}"))))
        })
    };
    let (prefix, symbol, call) = split(unit)?;
    let tex = |u: &str| crate::engine::value::UNITS.iter().any(|(name, ..)| *name == u);
    let family = || {
        let others = crate::engine::value::UNITS.iter().filter(|(name, ..)| *name != unit);
        others.filter_map(|(name, ..)| split(name)).any(|(p, s, _)| s == symbol && p != prefix)
    };
    (!tex(unit) || family()).then_some(call)
}

/// A unit as `\qty` takes it, and whether siunitx prints it as typed. One symbol is its macro; factors joined by `/`
/// or `\u{b7}`, or raised, are written literally (siunitx § 4.3), which prints them unchanged in plain ASCII letters.
pub(crate) fn unit(units: &crate::project::config::Units, spelled: &str) -> Option<(String, bool)> {
    const JOINS: [char; 3] = ['/', '\u{b7}', '\u{22c5}'];
    const POWERS: [(&str, &str); 6] = [
        ("\u{b2}", "^2"),
        ("\u{b3}", "^3"),
        ("\u{207b}\u{b9}", "^{-1}"),
        ("\u{207b}\u{b2}", "^{-2}"),
        ("\u{207b}\u{b3}", "^{-3}"),
        ("", ""),
    ];
    let raised = |c| "\u{b2}\u{b3}\u{207b}\u{b9}".contains(c);
    if !spelled.contains(|c| JOINS.contains(&c) || raised(c)) {
        return siunitx(units, spelled).map(|unit| (unit, true));
    }
    let (mut out, mut printed) = (String::new(), true);
    for part in spelled.split_inclusive(JOINS) {
        let factor = part.trim_end_matches(JOINS);
        let (symbol, power) = factor.split_at(factor.find(raised).unwrap_or(factor.len()));
        siunitx(units, symbol)?;
        let power = POWERS.iter().find(|p| p.0 == power)?.1;
        out.push_str(symbol);
        out.push_str(power);
        match &part[factor.len()..] {
            "" => {}
            "/" => out.push('/'),
            // siunitx's own product sign is a thin space, not the dot typed
            _ => {
                out.push('.');
                printed = false;
            }
        }
        printed &= symbol.is_ascii();
    }
    (!out.ends_with(['/', '.'])).then_some((out, printed))
}

/// What follows a number and is no unit, though spelled as one: a plural's `s`, or an ordinal's ending (`nd` is also
/// TeX's new Didot point).
pub(crate) fn counts(units: &crate::project::config::Units, number: &str, ending: &str) -> bool {
    plural(units, number, ending) || matches!(ending, "st" | "nd" | "rd" | "th")
}

/// `1980s` and `100s` are a plural, not seconds.
fn plural(units: &crate::project::config::Units, number: &str, unit: &str) -> bool {
    unit == "s" && number.len() >= units.plural && number.chars().all(|c| c.is_ascii_digit())
}

fn spaced(q: &Quantity) -> bool {
    q.unit_span.file != q.number_end.file
        || q.unit_span.line != q.number_end.line
        || q.unit_span.col != q.number_end.col + 1
}

/// `units.quantity`, or `units.legacy` where only that is defined, as
/// siunitx 2 called `\qty` `\SI`.
fn call(analysis: &Analysis, number: &str, unit: &str) -> String {
    let units = &analysis.settings.conventions.units;
    // Not loaded yet: the siunitx the fix loads has it, as its source spells it.
    let installed = || {
        crate::caches::distribution::tex_file(&analysis.distribution.roots, "siunitx.sty")
            .and_then(|f| crate::project::overlay::read_to_string(&f).ok())
    };
    let loaded = analysis.defined(&units.quantity) || analysis.defined(&units.legacy);
    let defined = |name: &str| match loaded {
        true => analysis.defined(name),
        false => installed().is_none_or(|text| text.contains(&format!("\\{name}"))),
    };
    let name = match !defined(&units.quantity) && defined(&units.legacy) {
        true => &units.legacy,
        false => &units.quantity,
    };
    format!("\\{name}{{{number}}}{{{unit}}}")
}

/// The files a `\usepackage` or `\documentclass` read.
fn package_files(analysis: &Analysis) -> HashSet<FileId> {
    analysis
        .facts
        .loads
        .iter()
        .filter(|load| matches!(load.kind, LoadKind::Package | LoadKind::Class))
        .filter_map(|load| load.file)
        .collect()
}

fn hand_set_quantity(report: &mut Report) {
    let analysis = report.analysis;
    let packages = package_files(analysis);
    let loaded = crate::linter::shared::loaded(analysis, "siunitx");
    let view = report.text();
    let document = |file| view.document(file);
    let quantities: Vec<Quantity> = analysis
        .facts
        .quantities
        .iter()
                // Set on every run, in the document's own text: a path that lost track of a key
                // may typeset a length no real run does.
        .filter(|q| {
            q.certain
                && document(q.span.file)
                && document(q.unit_span.file)
                // Typeset as prose or a formula, though a class's footnote or caption macro
                // set it: else a number read in a package's macro (a TikZ key) is no quantity.
                && view.at_span(q.span).map_or_else(
                    || !view.code_at(q.span) && !q.within.iter().any(|file| packages.contains(file)),
                    |i| view.is_prose_or_formula(i),
                )
                && !plural(&analysis.settings.conventions.units, &q.number, &q.unit)
                // `'90s`: an apostrophe for the elided century makes a decade
                && !view.at_span(q.span).and_then(|i| view.char_at(i.checked_sub(1)?)).is_some_and(|c| matches!(c, '\'' | '\u{2019}'))
                // `$2N$`: one letter in math italic is a variable
                && !(q.unit.chars().count() == 1 && view.at_span(q.unit_span).and_then(|i| view.family(i)) == Some(1))
        })
        .cloned()
        .collect();
    // Each fix brings the package in, as each may be the only one taken. Asked with the first: it may take a trial.
    let mut load = None;
    for q in quantities {
        // a slash that ends the word joins nothing: `5m/` before a line's end
        let spelled = q.unit.trim_end_matches('/');
        let Some((written, printed)) = unit(&analysis.settings.conventions.units, spelled) else { continue };
        let call = call(analysis, &q.number, &written);
        let via = q.via.map(|sym| report.cs(sym).trim_start_matches('\\').to_string());
        let mut edits = report.edits().quantity(&q, via.as_deref(), &call);
        if !loaded {
            let load = load.get_or_insert_with(|| report.edits().ensure_package("siunitx"));
            edits = edits.zip(load.clone()).map(|(edits, load)| [edits, load].concat());
        }
        let set = match (q.unit.chars().all(char::is_alphabetic), spaced(&q)) {
            (false, _) => "is set by hand",
            (true, true) => "spaces its unit by hand",
            (true, false) => "sets its unit as part of the same word",
        };
        let message = format!("{}{spelled} {set}, which siunitx does properly", q.number);
        match printed {
            true => report.add_fix(
                q.span,
                &q.unit,
                message,
                Fix::new(format!("write {call}"), Applicability::Unsafe, edits),
            ),
            false => report.add(q.span, &q.unit, message, Some(format!("write {call}, choosing its product sign"))),
        }
    }
}

/// The ending of the English ordinal of the number `digits` writes.
fn ending(digits: &str) -> &'static str {
    let tail = &digits.as_bytes()[digits.len().saturating_sub(2)..];
    match tail {
        [b'1', _] => "th",
        [.., b'1'] => "st",
        [.., b'2'] => "nd",
        [.., b'3'] => "rd",
        _ => "th",
    }
}

fn hand_set_ordinal(report: &mut Report) {
    // a longer number may exceed TeX's largest, 2147483647 (tex.web § 445)
    const DIGITS: usize = 9;
    let (analysis, view) = (report.analysis(), report.text());
    let languages = &analysis.settings.lints.hand_set_ordinal.languages;
    let mut found = Vec::new();
    for (i, _) in view.find(|c| matches!(c, 's' | 'n' | 'r' | 't')) {
        let digit = |k: usize| view.char_at(k).is_some_and(|c| c.is_ascii_digit());
        let end = view.word_range_after(i).end;
        if i == 0 || !digit(i - 1) || !matches!(view.slice(i..end), "st" | "nd" | "rd" | "th") {
            continue;
        }
        let first = (0..i).rev().take_while(|&k| digit(k)).last().unwrap_or(i);
        // `1,000th`, `3.5th`, `1/4th` and `A4th` go on to the left
        let goes_on = |c: char| c.is_alphanumeric() || matches!(c, '.' | ',' | '/' | '\'' | '_');
        if view.joined(first) && view.left(first, 1).is_some_and(goes_on)
            || i - first > DIGITS
            || digit(first) && view.char_at(first) == Some('0')
            || view.literal(first..end).is_none()
            || !(first..end).all(|k| view.is_word_prose(k))
        {
            continue;
        }
        let language = view.font(i).map(|f| f.language.trim());
        if language.is_some_and(|l| languages.iter().any(|c| c.eq_ignore_ascii_case(l))) {
            found.push((first, i, end));
        }
    }
    let loaded = crate::linter::shared::loaded(analysis, "nth");
    // an `\nth` of the document's own may do anything
    let taken = !loaded
        && analysis
            .interner
            .lookup("nth")
            .is_some_and(|s| analysis.env.meaning(s) != crate::engine::tex::Meaning::Undefined);
    let mut load = None;
    for (first, i, end) in found {
        let Some(span) = view.span(first) else { continue };
        let (number, typed) = (view.slice(first..i), view.slice(first..end));
        let (right, call) = (ending(number), format!("\\nth{{{number}}}"));
        let message = match typed.ends_with(right) {
            true => format!("`{typed}` has its ending typed by hand, which `{call}` of the nth package adds"),
            false => format!("`{typed}` has the wrong ending: the ordinal of {number} is `{number}{right}`"),
        };
        let mut edits = crate::linter::text::replace(&report.edits(), view, first..end, &call).filter(|_| !taken);
        if !loaded && edits.is_some() {
            let load = load.get_or_insert_with(|| report.edits().ensure_package("nth"));
            edits = edits.zip(load.clone()).map(|(edits, load)| [edits, load].concat());
        }
        report.add_fix(span, typed, message, Fix::new(format!("write `{call}`"), Applicability::Unsafe, edits));
    }
}

#[cfg(test)]
mod tests {
    /// Teens end in `th` whatever their last digit, in every hundred.
    #[test]
    fn endings_follow_the_last_two_digits() {
        let of = |n: &str| format!("{n}{}", super::ending(n));
        let all = ["1", "2", "3", "4", "10", "11", "12", "13", "21", "22", "23", "101", "111", "112", "1003", "2013"];
        let want = "1st 2nd 3rd 4th 10th 11th 12th 13th 21st 22nd 23rd 101st 111th 112th 1003rd 2013th";
        assert_eq!(all.map(of).join(" "), want);
    }
}
