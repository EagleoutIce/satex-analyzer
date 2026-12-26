//! A numbered display nothing refers to: the star form sets the same
//! mathematics without spending a number.

use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::fixed::{HashMap, HashSet};
use crate::queries::xref::label_text;

/// The counter each label was set after, and the sections and chapters among them numbered after the body restyled
/// their numbers (`\\appendix`, the `appendices` environment).
pub struct LabelCounters<'a> {
    of: HashMap<&'a str, String>,
    /// The counter the run saw each label's number made of ([`crate::analysis::facts::Facts::label_counters`]).
    pub recorded: HashMap<&'a str, String>,
    restyled: HashSet<&'a str>,
}

impl<'a> std::ops::Deref for LabelCounters<'a> {
    type Target = HashMap<&'a str, String>;
    fn deref(&self) -> &Self::Target {
        &self.of
    }
}

impl<'a> LabelCounters<'a> {
    /// The counter of the number: cleveref's `\newlabel{k@cref}{{[section][1][]1}...}`, else the one the run saw it
    /// made of, else the anchor `section.1` at the end of `\newlabel{k}`. The anchor is global, the number is not:
    /// after `\end{figure}` the anchor is the figure's, the number the section's.
    /// For a label set twice the last line holds, as LaTeX redefines it each time.
    pub fn of(analysis: &'a Analysis) -> Self {
        // the last line of each label (`k@cref[section]…`), and every line by its text
        let mut cref: HashMap<&str, &str> = HashMap::default();
        let mut lines: Vec<(&str, usize)> = Vec::new();
        for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Write) {
            let Some(line) = o.key.strip_prefix("\\newlabel") else { continue };
            for (at, mark) in line.match_indices("@cref[") {
                let rest = &line[at + mark.len()..];
                if let Some(end) = rest.find(']') {
                    cref.insert(&line[..at], &rest[..end]);
                }
            }
            lines.push((line, lines.len()));
        }
        lines.sort_unstable();
        let mut labels: Vec<&str> =
            analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Label).map(|o| o.key.as_str()).collect();
        labels.sort_unstable();
        labels.dedup();
        let counter =
            |name: &str| analysis.interner.lookup(&format!("c@{name}")).is_some_and(|sym| analysis.env.is_defined(sym));
        let mut stepped: HashMap<&str, &str> = HashMap::default();
        let mut last: HashMap<&str, bool> = HashMap::default();
        for (key, c, restyled) in &analysis.facts.label_counters {
            last.insert(key, *restyled);
            if !c.is_empty() {
                stepped.insert(key, c);
            }
        }
        let mut of = HashMap::default();
        for (i, &label) in labels.iter().enumerate() {
            // An empty number is no number, whatever counter stepped last: no kind is claimed for it.
            if label_text(analysis, label).is_some_and(|n| n.is_empty()) {
                continue;
            }
            let found = cref.get(label).filter(|c| !c.is_empty());
            let found = found.or_else(|| stepped.get(label).filter(|c| counter(c))).map(|c| c.to_string());
            let found = found.or_else(|| {
                // The anchor is glued to the text before it: the counter is the longest tail of that text some `\c@`
                // register names. A label that is a prefix of another is not told apart.
                if labels.get(i + 1).is_some_and(|next| next.starts_with(label)) {
                    return None;
                }
                let own =
                    lines[lines.partition_point(|l| l.0 < label)..].iter().map(|(l, at)| (l.strip_prefix(label), at));
                let own = own.map_while(|(rest, at)| Some((rest?, at)));
                let (rest, _) = own.filter(|(rest, _)| !rest.starts_with('@')).max_by_key(|(_, at)| **at)?;
                let tail =
                    rest.len() - rest.chars().rev().take_while(|c| c.is_ascii_alphanumeric() || *c == '.').count();
                let name = &rest[tail..rest[tail..].find('.')? + tail];
                (0..name.len())
                    .filter(|&k| name.is_char_boundary(k))
                    .map(|k| &name[k..])
                    .find(|n| counter(n))
                    .map(str::to_string)
            });
            if let Some(c) = found {
                of.insert(label, c);
            }
        }
        let recorded = stepped.into_iter().map(|(key, c)| (key, c.to_string())).collect();
        Self {
            of,
            recorded,
            restyled: last.into_iter().filter(|(_, restyled)| *restyled).map(|(key, _)| key).collect(),
        }
    }

    /// Whether `label` (of counter `kind`) is a section or chapter numbered after the body restyled its numbers.
    pub fn appendix_unit(&self, kind: &str, label: &str) -> bool {
        matches!(kind, "section" | "chapter") && self.restyled.contains(label)
    }

    /// Whether `word` names what `label` (of counter `kind`) is: the counter's name, or `\\appendixname` for an
    /// appendix's unit.
    pub fn names(&self, analysis: &Analysis, cleveref: bool, kind: &str, label: &str, word: &str) -> bool {
        let appendix = || {
            let name = crate::linter::shared::macro_text(analysis, "appendixname");
            self.appendix_unit(kind, label) && name.is_some_and(|a| crate::linter::xref::names(&a, word))
        };
        names_counter(analysis, cleveref, kind, word) || appendix()
    }
}

/// Whether `word` names the kind of thing `counter` counts: the counter's name, its `\<counter>name` macro, or a
/// cleveref name in the singular, plural or as an abbreviation with a period.
pub fn names_counter(analysis: &Analysis, cleveref: bool, counter: &str, word: &str) -> bool {
    use crate::linter::shared::macro_text;
    let mut names = vec![counter.to_string()];
    names.extend(macro_text(analysis, &format!("{counter}name")));
    if cleveref {
        for form in ["cref", "Cref"] {
            for tail in ["", "@plural"] {
                names.extend(macro_text(analysis, &format!("{form}@{counter}@name{tail}")));
            }
        }
    }
    let lower = word.to_lowercase();
    let (stem, abbreviated) = lower.strip_suffix('.').map_or((lower.as_str(), false), |w| (w, true));
    names.iter().map(|n| n.to_lowercase()).any(|n| {
        if abbreviated {
            n.starts_with(stem)
        } else {
            n == stem || n.strip_suffix('s') == Some(stem) || stem.strip_suffix('s') == Some(n.as_str())
        }
    })
}
