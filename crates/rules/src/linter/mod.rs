//! The lint rules, a file per subject. What a rule is and how it runs is `satex_reports::linter`.

use crate::analysis::machine::Analysis;
use crate::queries::query::{Filter, Record};
use satex_reports::linter as given;
pub use satex_reports::linter::*;

/// The ways into the linter for a program that never called [`install`]: each brings the rules along.
macro_rules! with_rules {
    ($of:ident: $($(#[$doc:meta])* fn $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $out:ty;)*) => {$(
        $(#[$doc])*
        pub fn $name($($arg: $ty),*) -> $out {
            $crate::linter::install();
            $of::$name($($arg),*)
        }
    )*};
}

pub mod assertions;
pub mod bibdb;
pub mod bibliography;
pub mod build;
pub mod clones;
pub mod colors;
pub mod correctness;
pub mod dashes;
pub mod expl3;
pub mod files;
pub mod ignored;
pub mod italics;
pub mod labels;
pub mod languages;
pub mod layout;
pub mod links;
pub mod lists;
pub mod mathtext;
pub mod numbering;
pub mod packages;
pub mod pdf;
pub mod performance;
pub mod precision;
pub mod quotes;
pub mod sourcetext;
pub mod spacing;
pub mod spelled;
pub mod style;
pub mod suppress;
pub mod tables;
pub mod tagging;
pub mod texlive;
pub mod typography;
pub mod units;
pub mod xref;

/// Every rule, in the order of a report.
static RULES: &[&[Rule]] = &[
    correctness::RULES,
    expl3::RULES,
    bibliography::RULES,
    bibdb::RULES,
    links::RULES,
    pdf::RULES,
    packages::RULES,
    tagging::RULES,
    style::RULES,
    dashes::RULES,
    quotes::RULES,
    spacing::RULES,
    mathtext::RULES,
    numbering::RULES,
    labels::RULES,
    italics::RULES,
    sourcetext::RULES,
    typography::RULES,
    units::RULES,
    performance::RULES,
    precision::RULES,
    assertions::RULES,
    build::RULES,
    files::RULES,
    ignored::RULES,
    suppress::RULES,
    colors::RULES,
    languages::RULES,
    tables::RULES,
    layout::RULES,
    lists::RULES,
    xref::RULES,
    clones::RULES,
    spelled::RULES,
    texlive::RULES,
];

/// The rules that need less than the run, under the assumption that no build file decides what is
/// verbatim or which files are read. Every other rule needs the run.
// No labels or citations: `label=` keys and macros make them, the text scan misses those.
const NEEDS: [(&str, Needs); 10] = [
    ("build-command-placeholders", Needs::Text),
    ("misspelled-magic-comment", Needs::Text),
    ("build-engine-options", Needs::Text),
    ("hidden-characters", Needs::Text),
    ("comment-marker", Needs::Names),
    ("user-pattern", Needs::Names),
    ("clones", Needs::Names),
    ("missing-graphic", Needs::Keys),
    ("unresolved-file", Needs::Keys),
    ("duplicate-package", Needs::Keys),
];

/// Rules of the run whose finding is made of its own place: no later text and no further build run takes it back.
const PLACED: [&str; 12] = [
    "abbreviation-space",
    "command-terminated-space",
    "double-space",
    "doubled-punctuation",
    "ellipsis-dots",
    "math-shift-dollars",
    "old-font-command",
    "primitive-tex-command",
    "sentence-spacing",
    "space-before-punctuation",
    "wrong-dash",
    "wrong-quote-character",
];

/// Whether a prefix's finding of `code` may be shown to who is never told it was taken back.
pub fn certain(code: &str) -> bool {
    settled(code) || PLACED.contains(&code)
}

/// Gives this process its rules.
pub fn install() {
    satex_reports::linter::install(Rules { lists: RULES, needs: &NEEDS });
}

with_rules! { given:
    /// Every rule.
    fn all() -> impl Iterator<Item = &'static Rule>;
    fn explanation(code: &str) -> Option<&'static Rule>;
    /// The findings of a finished run.
    fn lint(analysis: &Analysis) -> Vec<Record>;
    fn lint_products(analysis: &Analysis, source: &str, filter: &Filter) -> Vec<Record>;
    fn lint_settled(analysis: &Analysis) -> Vec<Record>;
    fn lint_document(analysis: &Analysis) -> Vec<Record>;
    fn lint_document_keeping(analysis: &Analysis, prior: Option<(&Analysis, &Kept)>) -> (Vec<Record>, Kept);
    fn lint_prefix(prefix: &Analysis) -> Vec<Record>;
    fn settled(code: &str) -> bool;
    fn rules() -> Vec<Record>;
}

/// [`satex_reports::linter::apply`], with the rules.
pub mod apply {
    use super::{Analysis, Record};
    use crate::project::config::Config;
    use satex_reports::linter::apply as given;
    pub use satex_reports::linter::apply::*;

    with_rules! { given:
        fn read(analysis: &Analysis) -> Reading;
        fn fixpoint(main: &str, cfg: &Config, first: Reading, select: &dyn Fn(&Record) -> bool, unsafe_fixes: bool) -> Outcome;
    }
}

/// [`satex_reports::linter::early`], with the rules.
pub mod early {
    use super::{Analysis, Record};
    use crate::project::config::Config;
    use satex_reports::linter::early as given;
    pub use satex_reports::linter::early::*;

    with_rules! { given:
        fn lint(source: &str, main: &std::path::Path, cfg: &Config) -> (Analysis, Vec<Record>);
    }
}

/// [`satex_reports::linter::chktex`], with the rules.
pub mod chktex {
    use super::{Record, Rule};
    use satex_reports::linter::chktex as given;
    pub use satex_reports::linter::chktex::*;

    with_rules! { given:
        fn covered_by(number: u8) -> Vec<&'static Rule>;
        fn coverage() -> Vec<Record>;
    }
}

#[cfg(test)]
mod tests {
    /// A bug in one rule must not cost the user every other finding. The rule's findings up to the
    /// panic stand, and one finding of the gap rule names the rule and the place of the bug.
    #[test]
    fn a_rule_s_bug_is_one_finding() {
        use super::*;
        use crate::engine::tex::Span;
        use satex_reports::linter::shared::Index;
        install();
        fn buggy(report: &mut Report) {
            let start = Span { file: report.analysis.main_file, line: 1, col: 1 };
            report.add(start, "unused-label", "found before the bug".into(), None);
            panic!("a rule's bug");
        }
        let cfg = crate::project::config::Config {
            load: crate::project::config::Load {
                packages: false,
                classes: false,
                inputs: false,
                format: false,
                ..Default::default()
            },
            ..Default::default()
        };
        let analysis = crate::analysis::machine::Machine::analyze("a\\bye\n", None, &cfg);
        let sources = fix::Sources::default();
        let index = Index::of(&analysis, &sources);
        let text = text::View::of(&analysis, &sources);
        let rule: &'static Rule =
            Box::leak(Box::new(Rule { run: buggy, ..*explanation("unused-label").expect("a rule") }));
        let mut report = Report::new(&analysis, (&sources, &text, &index), rule, false);
        report.check();
        let said: Vec<(&str, &str)> = (report.out.iter())
            .map(|r| (r["code"].as_str().unwrap_or_default(), r["message"].as_str().unwrap_or_default()))
            .collect();
        assert_eq!(said.len(), 2, "{said:?}");
        assert_eq!(said[0], ("unused-label", "found before the bug"));
        assert_eq!(said[1].0, "unread-document");
        assert!(said[1].1.contains("in rule `unused-label`") && said[1].1.contains("a rule's bug"), "{said:?}");
        assert!(said[1].1.contains(file!()), "the bug's place is named: {said:?}");
    }

    /// [`super::NEEDS`] is the early tier, so a typo there would silently put a rule
    /// back into the run's tier. Every code it names is a rule's.
    #[test]
    fn early_tier_names_rules() {
        super::install();
        for code in super::PLACED {
            assert!(super::explanation(code).is_some(), "PLACED names `{code}`, which is no rule");
        }
        for (code, _) in super::NEEDS {
            assert!(super::explanation(code).is_some(), "NEEDS names `{code}`, which is no rule");
        }
    }

    /// `numbers.txt` counts up from 001 per category letter with no gap, names each code once, and marks lines
    /// no rule has as retired. A number is never given twice. A `# released` mark pins the lines before it.
    #[test]
    fn rule_numbers_are_stable() {
        super::install();
        use super::Category::{self, *};
        let lines: Vec<&str> = include_str!("../../../reports/src/data/lint-numbers.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .collect();
        let mut codes = std::collections::HashSet::new();
        let mut counts: std::collections::HashMap<char, usize> = Default::default();
        let letters = [Correctness, Security, Style, Performance, Precision].map(Category::letter);
        for line in &lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            let letter = words[0].chars().next().unwrap_or_default();
            assert!(letters.contains(&letter), "numbers.txt: {line} starts with no category's letter");
            let count = counts.entry(letter).or_default();
            *count += 1;
            assert_eq!(words[0], format!("{letter}{:03}", count), "numbers.txt counts up by one per letter: {line}");
            assert!(codes.insert(words[1]), "numbers.txt names `{}` twice", words[1]);
            let retired = words.get(2) == Some(&"retired");
            assert_eq!(super::all().any(|r| r.code == words[1]), !retired, "a rule's line is not retired: {line}");
        }
        for rule in super::all() {
            assert!(codes.contains(rule.code), "`{}` needs a number: append it to src/lint/numbers.txt", rule.code);
        }
        // A release's mark holds the hash of the numbered lines before it: a released line never changes.
        let numbered = |n: usize| lines.iter().take(n).copied().collect::<Vec<_>>().join("\n");
        let fnv = |t: &str| {
            t.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
        };
        for mark in include_str!("../../../reports/src/data/lint-numbers.txt")
            .lines()
            .filter_map(|l| l.strip_prefix("# released "))
        {
            let count: usize = mark.split_whitespace().nth(2).and_then(|n| n.parse().ok()).expect("a count");
            let hash = mark.rsplit("fnv ").next().and_then(|h| h.strip_suffix(')')).expect("a hash");
            assert_eq!(format!("{:016x}", fnv(&numbered(count))), hash, "a released number changed: {mark}");
        }
    }

    /// Whether `literal` joins clauses with `;` or `—`, outside its code
    /// spans, HTML entities and indented code lines. A lone `—` is a
    /// table's empty cell, not prose.
    fn joins_clauses(literal: &str) -> bool {
        // a mark alone is code that looks for it
        if matches!(literal, "—" | ";") {
            return false;
        }
        let prose: Vec<&str> = literal.lines().filter(|l| !l.starts_with("    ")).collect();
        let prose = prose.join("\n");
        let mut text = String::new();
        for (i, part) in prose.split('`').enumerate() {
            if i % 2 == 0 {
                text.push_str(part);
            }
        }
        let entity = |at: usize| {
            let start = text[..at].rfind('&').unwrap_or(at);
            start < at && text[start + 1..at].chars().all(|c| c.is_ascii_alphanumeric() || c == '#')
        };
        text.contains('—')
            || text.match_indices(';').any(|(at, _)| {
                let rest = &text[at + 1..];
                !entity(at) && (rest.is_empty() || rest.starts_with([' ', '\n']) || rest.starts_with("\\n"))
            })
    }

    /// Every rule and query says the release that first had it, as
    /// `major.minor.patch`, and none is newer than the next release (the
    /// crate's version, or its next patch while that one is out).
    #[test]
    fn every_rule_and_query_has_a_valid_since() {
        super::install();
        let version = |v: &str| -> Option<(u32, u32, u32)> {
            let parts: Vec<u32> = v.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
            <[u32; 3]>::try_from(parts).ok().map(|[a, b, c]| (a, b, c))
        };
        let (major, minor, patch) = version(env!("CARGO_PKG_VERSION")).unwrap();
        let next = (major, minor, patch + 1);
        let rules = super::all().map(|r| (r.code, r.since));
        let queries = crate::queries::query::Query::ALL.iter().map(|(n, q)| (*n, q.since()));
        for (name, since) in rules.chain(queries) {
            let parsed = version(since).unwrap_or_else(|| panic!("`{name}` has no valid since: `{since}`"));
            assert!(parsed <= next, "`{name}` is since {since}, newer than the next release");
        }
    }

    /// What satex says is short sentences: no string literal outside
    /// tests joins clauses with `;` or `—`. A literal that is code, not
    /// prose, says so in a `// not prose` comment on its line or the one
    /// above.
    #[test]
    fn no_message_joins_clauses() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let sources = ["src", "crates"].map(|dir| walkdir::WalkDir::new(std::path::Path::new(root).join(dir)));
        let files = sources.into_iter().flatten().filter_map(Result::ok);
        let mut joined = Vec::new();
        for path in files.map(|e| e.into_path()).filter(|p| p.extension().is_some_and(|e| e == "rs")) {
            let all = crate::project::overlay::read_to_string(&path).unwrap();
            let text = all.split("#[cfg(test)]").next().unwrap_or_default().as_bytes();
            let ident = |i: usize| i > 0 && (text[i - 1].is_ascii_alphanumeric() || text[i - 1] == b'_');
            let find = |from: usize, end: &[u8]| from + text[from..].windows(end.len()).position(|w| w == end).unwrap();
            let mut i = 0;
            while i < text.len() {
                i = match &text[i..] {
                    [b'/', b'/', ..] => find(i, b"\n"),
                    [b'\'', b'\\', ..] => find(i + 2, b"'") + 1,
                    [b'\'', _, b'\'', ..] => i + 3,
                    [b'r', b'#', b'"', ..] if !ident(i) => find(i + 3, b"\"#") + 2,
                    [b'r', b'"', ..] if !ident(i) => find(i + 2, b"\"") + 1,
                    [b'"', ..] => {
                        let mut end = i + 1;
                        while text[end] != b'"' {
                            end += if text[end] == b'\\' { 2 } else { 1 };
                        }
                        let literal = String::from_utf8_lossy(&text[i + 1..end]);
                        let before = String::from_utf8_lossy(&text[..i]);
                        let near = before.rsplitn(3, '\n').take(2).any(|l| l.contains("// not prose"));
                        let after = String::from_utf8_lossy(&text[end..]);
                        let marked = near || after.lines().next().is_some_and(|l| l.contains("// not prose"));
                        if !marked && joins_clauses(&literal) {
                            joined.push(format!("{}: {literal:?}", path.display()));
                        }
                        end + 1
                    }
                    _ => i + 1,
                };
            }
        }
        assert!(joined.is_empty(), "{joined:#?}");
    }
}
