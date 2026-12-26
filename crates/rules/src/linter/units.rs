//! Numbers set next to their unit by hand, which siunitx does properly.

use crate::fixed::HashSet;

use crate::analysis::facts::Quantity;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::FileId;
use crate::linter::fix::{Applicability, Fix};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};

pub static RULES: &[Rule] = &[Rule {
    code: "hand-set-quantity",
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

The rule reads what the run typeset: a digit run followed by letters with no
space token between them, where the unit is an SI symbol and the document
set it itself.  A single italic letter in a formula (`$2N$`) is a variable.

Fix by loading `\\usepackage{siunitx}` and writing `\\qty{⟨number⟩}{⟨unit⟩}`.",
    references: &[Ref { source: Source::SiBrochure, at: "5.4.3" }, Ref { source: Source::Siunitx, at: "\\qty" }],
    fixes: &[Applicability::Unsafe],
    engines: &[],
    run: hand_set_quantity,
}];

/// siunitx's macros for a symbol, reading a prefix off it when it has one, the
/// longest first (`da` before `d`). A unit TeX itself names (tex.web § 458) is
/// that length: `12pt` is no picotonne. It reads as SI only in a metric family,
/// where another of TeX's units splits onto the same symbol (`cm` and `mm`).
fn siunitx(units: &crate::project::config::Units, unit: &str) -> Option<String> {
    if let Some(unit) = units.symbols.get(unit) {
        return Some(unit.clone());
    }
    let split = |unit: &str| {
        let mut prefixes: Vec<_> = units.prefixes.iter().collect();
        prefixes.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
        prefixes.into_iter().find_map(|(prefix, macros)| {
            let rest = unit.strip_prefix(prefix.as_str())?;
            let symbol = units.symbols.get(rest).filter(|_| !units.unprefixed.iter().any(|u| u == rest))?;
            Some((prefix.clone(), symbol.clone(), format!("{macros}{symbol}")))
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
        let Some(unit) = siunitx(&analysis.settings.conventions.units, &q.unit) else { continue };
        let call = call(analysis, &q.number, &unit);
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
        report.add_fix(
            q.span,
            &q.unit,
            format!("{}{} {set}, which siunitx does properly", q.number, q.unit),
            Fix::new(format!("write {call}"), Applicability::Unsafe, edits),
        );
    }
}
