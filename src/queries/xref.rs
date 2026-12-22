//! What the document says before its references. `ref_sites` reads every `\ref` of the document's own prose once,
//! `name_before` the word tied or spaced in front of it, and [`Learned`] the words the document itself ties to
//! references of one kind: convention `tied-word-names-reference`, so no language needs a word list.

use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::tex::Span;
use crate::fixed::HashMap;
use crate::linter::fix::Edits;
use crate::linter::text::View;

/// The `\ref{label}` at `at`: the label and the column after its `}`.
pub(crate) fn ref_at(line: &[char], at: usize) -> Option<(String, usize)> {
    let head: Vec<char> = r"\ref{".chars().collect();
    if line.get(at..at + head.len())? != head.as_slice() {
        return None;
    }
    let close = at + head.len() + line[at + head.len()..].iter().position(|&c| c == '}')?;
    Some((line[at + head.len()..close].iter().collect(), close + 1))
}

/// One `\ref{label}` typed in the document's own text.
pub(crate) struct Site {
    pub span: Span,
    pub path: String,
    /// The source line, and the columns (0-based) of the `\` and after the `}`.
    pub line: Vec<char>,
    pub at: usize,
    pub end: usize,
    pub label: String,
}

/// Every `\ref{label}` of the document's own files, once per place, in order.
pub(crate) fn ref_sites(analysis: &Analysis, view: &View, edits: &Edits) -> Vec<Site> {
    let mut spans: Vec<Span> = (analysis.facts.occurrences.iter())
        .filter(|o| o.kind == OccKind::Ref && view.prose_at(o.span))
        .map(|o| o.span)
        .collect();
    spans.sort_by_key(|s| (s.file, s.line, s.col));
    spans.dedup();
    spans
        .into_iter()
        .filter_map(|span| {
            let (path, text) = edits.text(span.file)?;
            let line: Vec<char> = text.line(span.line).chars().collect();
            let at = span.col as usize - 1;
            let (label, end) = ref_at(&line, at)?;
            // The word before it decides: one set in math, code or
            // typewriter type (`\texttt{see \ref{a}}`) is no prose.
            let before = line[..at].iter().rposition(|c| !c.is_whitespace() && *c != '~');
            let set = before.and_then(|k| view.at_span(Span { col: k as u32 + 1, ..span }));
            if set.is_some_and(|i| !view.is_text(i)) {
                return None;
            }
            Some(Site { span, path, line, at, end, label })
        })
        .collect()
}

/// The name tied or spaced directly before column `at`: letters with an optional period, and where it starts.
pub(crate) fn name_before(line: &[char], at: usize) -> Option<(usize, String)> {
    let sep = at.checked_sub(1).filter(|&k| matches!(line[k], '~' | ' '))?;
    let mut start = sep;
    if start > 0 && line[start - 1] == '.' {
        start -= 1;
    }
    let letters = start;
    while start > 0 && line[start - 1].is_alphabetic() {
        start -= 1;
    }
    let word: String = line[start..sep].iter().collect();
    let odd = start > 0 && (line[start - 1].is_alphanumeric() || matches!(line[start - 1], '\\' | '@' | '_' | ':'));
    (letters - start >= 2 && !odd).then_some((start, word))
}

/// Words the document ties to its own references (`Abschnitt~\ref{a}`), each with the one counter of the labels it
/// precedes. A word counts only when it stands before at least two references with one tied (a lone `text~\ref{a}` is
/// no naming) and never when it precedes references of two kinds (`siehe~\ref`). A judgement of one site may leave
/// that site out (`but`), so a word is never evidence about the references it was learned from alone.
#[derive(Default)]
pub(crate) struct Learned(HashMap<String, Vec<(Span, String, bool)>>);

impl Learned {
    pub(crate) fn read(sites: &[Site], counters: &HashMap<&str, String>) -> Self {
        let mut words: HashMap<String, Vec<(Span, String, bool)>> = HashMap::default();
        for site in sites {
            let Some(kind) = counters.get(site.label.as_str()) else { continue };
            let Some((_, word)) = name_before(&site.line, site.at) else { continue };
            words.entry(word.to_lowercase()).or_default().push((
                site.span,
                kind.clone(),
                site.line[site.at - 1] == '~',
            ));
        }
        Self(words)
    }

    /// The kind the document ties `word` to, from the references other than the one at `but`.
    fn kind_of(&self, word: &str, but: Option<Span>) -> Option<&str> {
        let uses: Vec<_> = self.0.get(&word.to_lowercase())?.iter().filter(|u| Some(u.0) != but).collect();
        let kind = uses.first()?.1.as_str();
        (uses.len() >= 2 && uses.iter().any(|u| u.2) && uses.iter().all(|u| u.1 == kind)).then_some(kind)
    }

    /// Whether the document ties `word` to references of any kind.
    pub(crate) fn names(&self, word: &str) -> bool {
        self.kind_of(word, None).is_some()
    }

    /// The kind the other references of the document tie `word` to.
    pub(crate) fn kind_elsewhere(&self, word: &str, site: Span) -> Option<&str> {
        self.kind_of(word, Some(site))
    }
}
