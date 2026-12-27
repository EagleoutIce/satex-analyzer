//! What the document asks for and TeX's log says it does not get: warnings that end in no error, read
//! off the messages the run writes.

use crate::analysis::facts::Code;
use crate::engine::builtins::LoadKind;
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use regex::Regex;

pub static RULES: &[Rule] = &[Rule {
    code: Code::IgnoredRequest,
    since: "0.2.11",
    category: Category::Correctness,
    severity: Severity::Warning,
    summary: "TeX ignores what the document asks for",
    explanation: "\
Some mistakes end in no error.  LaTeX or a package only writes a warning, which is
easy to miss in the log, and goes on without what was asked:

- `\\documentclass[a4,twocolum]{article}`: no class or package reads these options
  (`Unused global option(s)`).  Right is `a4paper,twocolumn`.
- `\\textbf{\\textsc{Keeper}}` in Computer Modern: the font has no bold small caps, and
  the small caps are lost (`Font shape … undefined`).  Latin Modern has none either,
  TeX Gyre Pagella does.
- `\\hypersetup{pdfusetitle}`: hyperref reads this option only while it loads.
- `\\draw (q) -- (a);` where the node `a` stands in another picture: without
  `remember picture` the line ends at a wrong place (`Returning node center`).
- a `.sty` file whose `\\ProvidesPackage` names another package.

A warning is reported where its text matches `lints.ignored-request.messages`.  The rest
of the log is left out: another run removes most of those warnings, or another rule
reports them.  A font is reported once, and not where the warning changes nothing to
see: another code for the same bold (`b` for `bx`), or a symbol taken from another font.

Fix by correcting the option or the name, or by choosing a font that has the shape.",
    references: &[
        Ref { source: Source::Source2e, at: "ltclass.dtx" },
        Ref { source: Source::Source2e, at: "ltfssbas.dtx" },
    ],
    fixes: &[],
    engines: &[],
    run: ignored_request,
}];

/// The text of a warning without its line breaks, the package's name before each line, and its line number.
fn told(message: &str) -> Option<String> {
    let mut lines = message.trim_start().lines();
    let first = lines.next()?;
    let (who, _) = first.split_once(" Warning: ")?;
    let by = match who.split_once(' ') {
        Some(("Package" | "Class", name)) if !name.contains(' ') => name,
        Some(("LaTeX", "Font")) => "Font",
        None if who == "LaTeX" => who,
        _ => return None,
    };
    let prefix = format!("({by})");
    let rest = lines.take_while(|l| !l.trim().is_empty()).map(|l| l.strip_prefix(&prefix).unwrap_or(l));
    let text = std::iter::once(first).chain(rest).flat_map(str::split_whitespace).collect::<Vec<_>>().join(" ");
    let text = text.rsplit_once(" on input line ").map_or(text.as_str(), |(t, _)| t);
    Some(text.trim_end_matches(['.', ',']).to_string())
}

/// The names between a backquote and a quote, in order.
fn quoted(text: &str) -> Vec<&str> {
    text.split('`').skip(1).filter_map(|t| t.split_once('\'')).map(|(name, _)| name).collect()
}

/// A font's four parts, `encoding/family/series/shape`.
type Shape<'a> = [&'a str; 4];

/// The two shapes a warning about a substituted font quotes (`ltfssbas.dtx`, `\wrong@fontshape`).
fn substitution<'a>(names: &[&'a str]) -> Option<(Shape<'a>, Shape<'a>)> {
    let shape = |font: &'a str| Shape::try_from(font.split('/').collect::<Vec<_>>()).ok();
    let &[asked, set] = names else { return None };
    Some((shape(asked)?, shape(set)?))
}

/// Whether nothing changes to see: another code for the same bold (`b` for `bx`), or only another encoding.
fn look_alike([_, family, series, shape]: Shape, [_, family_set, series_set, shape_set]: Shape) -> bool {
    let same_weight = series == series_set || series.starts_with('b') && series_set.starts_with('b');
    family == family_set && shape == shape_set && same_weight
}

/// Whether `text` holds `option` in a bracketed list, as `[a4,twocolum]`.
fn lists(text: &str, option: &str) -> bool {
    let inside = text.split('[').skip(1).filter_map(|t| t.split_once(']'));
    !option.is_empty() && inside.flat_map(|(list, _)| list.split(',')).any(|word| word.trim() == option)
}

fn ignored_request(report: &mut Report) {
    let analysis = report.analysis();
    let warnings = crate::linter::shared::messages(analysis, told).filter(|(_, o, _)| o.certain);
    let warnings: Vec<_> = warnings.map(|(i, o, text)| (i, o.span, text)).collect();
    if warnings.is_empty() {
        return;
    }
    let listed = &analysis.settings.lints.ignored_request.messages;
    let listed: Vec<Regex> = listed.iter().filter_map(|source| Regex::new(source).ok()).collect();
    let mut seen = crate::fixed::HashSet::default();
    for (i, at, text) in warnings {
        let names = quoted(&text);
        // a substitution quotes two shapes: the one asked for and the one set
        let message = match substitution(&names) {
            Some((asked, set)) if look_alike(asked, set) => continue,
            Some(_) => format!("the font `{}` does not exist: `{}` is set in its place", names[0], names[1]),
            None if listed.iter().any(|regex| regex.is_match(&text)) => text.clone(),
            None => continue,
        };
        // At the load the warning quotes, or for one that lists the class's options at the class, else where the
        // document asked for the code that wrote it.
        let of_class = |l: &&crate::analysis::facts::Load| {
            l.kind == LoadKind::Class && l.by.is_none() && l.options.iter().any(|option| lists(&text, option))
        };
        let quoted_load =
            |l: &&crate::analysis::facts::Load| l.kind.is_package() && names.first() == Some(&l.name.as_str());
        let loads = &analysis.facts.loads;
        let quoted = loads.iter().find(quoted_load);
        // `\usepackage{styles/own}` of a file that calls itself `own` is the same package.
        let under_path = |asked: &str, own: &str| asked.rsplit_once('/').is_some_and(|(_, file)| file == own);
        if quoted.is_some() && matches!(names[..], [asked, own] if under_path(asked, own)) {
            continue;
        }
        let load = quoted.or_else(|| loads.iter().find(of_class));
        let (span, via) = crate::linter::shared::requested_at(analysis, report.text(), load.map_or(at, |l| l.span));
        if !seen.insert(message.clone()) || !report.text().document(span.file) {
            continue;
        }
        let message = via.map_or(message.clone(), |name| format!("reading {name}: {message}"));
        match crate::linter::shared::doubt(analysis, i) {
            Some(cause) => report.add_doubted(span, "", message, &cause),
            None => report.add(span, "", message, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warning_reads_as_one_line() {
        let text = "\nPackage hyperref Warning: Option `pdfusetitle' has already been used,\n(hyperref)                \
                    setting the option has no effect on input line 5.\n";
        let line =
            "Package hyperref Warning: Option `pdfusetitle' has already been used, setting the option has no effect";
        assert_eq!(told(text).as_deref(), Some(line));
        assert_eq!(told("a line of the document's own \\typeout"), None);
    }

    /// `\textbf` in cmss asks for `b` and gets `bx`, the same bold. `sc` lost to `n` shows.
    #[test]
    fn a_font_that_looks_the_same_is_no_loss() {
        let shows = |names: &[&str]| substitution(names).is_some_and(|(asked, set)| !look_alike(asked, set));
        assert!(!shows(&["T1/cmss/b/n", "T1/cmss/bx/n"]));
        assert!(shows(&["OT1/cmr/bx/sc", "OT1/cmr/bx/n"]));
        assert!(shows(&["OT1/pallatino/m/n", "OT1/cmr/m/n"]));
        assert!(!shows(&["OMS/cmtt/m/n", "OMS/cmsy/m/n", "textbraceleft"]));
    }
}
