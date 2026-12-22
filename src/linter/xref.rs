//! Cross-references and author names typed by hand, which a label or bibliography
//! entry could supply. Also cleveref references to a label type with no format.

use std::sync::OnceLock;

use regex::Regex;

use crate::fixed::{HashMap, HashSet};

use crate::analysis::facts::ListItem;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::tex::Span;
use crate::linter::fix::{Applicability, Edit, Fix, Pos};
use crate::linter::numbering::{label_counters, names_counter, names_label};
use crate::linter::shared::{loaded, macro_text};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};

pub static RULES: &[Rule] = &[
    Rule {
        code: "hand-written-reference",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "number typed after a reference name",
        explanation: "\
`see Section 2` stays `2` when a section is added in front of it.  `\\ref`
prints the number the label has in this run, so it never goes stale.

A finding needs a word that names a kind of thing the document labels (a
counter's name, its `\\<counter>name` text such as `Figure`, a cleveref
name, or an abbreviation with a period such as `Eq.`), then a number or a
letter typed in the source, as in `Figure 2`, `Eq. (5)` or `Appendix A`.
The words come from the run, so babel's names count too.  Text in math,
verbatim or a comment is never read, and neither is a number `\\ref` set.

Where one label of that kind prints that very number, the fix writes
`\\cref` (`\\Cref` after a capital word), and loads cleveref when the
document does not.  cleveref then prints the word itself.  Otherwise the
finding asks for a label.

An `\\item` of a numbered list counts too, labelled or not, in enumitem's
inline lists as well: `see item (b)` or `in step 2`, where one item prints
`(b)` or `Step~2`.  Its words are the list counter's (`enumi`, its cleveref
name `item`) and the word its label format writes (`Step`).  The fix puts a
`\\label` right after that `\\item` and refers to it.  A number with no word
before it, `in 3.)`, is never read.",
        references: &[Ref { source: Source::Companion, at: "2.4" }, Ref { source: Source::Cleveref, at: "2" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: hand_written_reference,
    },
    Rule {
        code: "hand-written-author",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "author name typed before a citation",
        explanation: "\
In `Knuth \\cite{knuth84}` the name is typed by hand.  natbib's `\\citet` and
biblatex's `\\textcite` print the author from the entry and the citation
after it, so the two always agree.

A finding needs a citation of one key whose entry, in a database the run
read, has that author's last name right before it.  `Knuth and Plass` and
`Knuth et al.` count, as does a citation in brackets, `Knuth~[\\cite{k}]`.
It needs natbib or biblatex too: without `\\textcite`, `\\citet` or
`\\citeauthor`, there is nothing better to write.

Fix by writing `\\textcite{knuth84}`, `\\citet{knuth84}` or
`\\citeauthor{knuth84}~\\cite{knuth84}`.  These shorten a long author
list as the style says (biblatex's `maxcitenames`, natbib's `.bst`).

`Plass et al.` before a citation whose entry starts with another name, or
has fewer than three authors, gets a hint without an edit: the name or the
key may be the slip.",
        references: &[Ref { source: Source::Biblatex, at: "3.9.1" }, Ref { source: Source::Companion, at: "16.3" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: hand_written_author,
    },
    Rule {
        code: "et-al",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "et al. spelled by hand",
        explanation: "\
`et al.` shortens *et alii*.  `et` is a whole word, so only `al.` takes a
period.  `et. al.`, `et.al.`, `et al` and the spelled-out `et alii` or
`et alia` read as slips.  The fix writes `et al.` and keeps a tie the
source had.

A number in brackets typed after it, as in `Smith et al. [3]`, is a
citation typed by hand, so it does not follow the bibliography.  Write
`\\cite`, or `\\textcite` (biblatex) and `\\citet` (natbib), which print
the authors too.

Text in math, verbatim or a comment is never read.  The space after `al.`
is the business of `sentence-spacing`.",
        references: &[Ref { source: Source::Companion, at: "16.3" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: et_al,
    },
    Rule {
        code: "undefined-cref-format",
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "cleveref has no name for this label",
        explanation: "\
cleveref prints a reference with the format of the label's type: `\\cref`
the `cref` one, `\\Cref` the `Cref` one, `\\crefrange` the range ones.
`\\crefname` makes them all.  cleveref names the common types itself, and
a theorem's from its heading, but a counter of the document's own (a
`\\newcounter` stepped with `\\refstepcounter`) has none.  The reference
then prints `?? 1`, and cleveref warns that the `cref` reference format for
label type `task` is undefined.

The finding is that warning, raised by cleveref's own code in the run, at
the first reference of each type.  Where it was raised on only some paths
of the analysis, or after code the run could not follow, it is a hint.

Fix by naming the type after `\\usepackage{cleveref}`:
`\\crefname{task}{task}{tasks}`.",
        references: &[Ref { source: Source::Cleveref, at: "8.1.2" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: undefined_cref_format,
    },
    Rule {
        code: "build-never-settles",
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "reference changes on every run",
        explanation: "\
Each run reads the `.aux` file the run before wrote.  Where what a reference
prints moves the label it names (a `\\pageref` whose text decides a page
break), a run can write the very file an earlier run wrote.  The runs after
it then repeat for ever, and the text depends on how many ran: latexmk stops
after `$max_repeat` runs and says the build did not settle.

The finding is at each reference that takes turns, with the values it takes.
SaTeX runs the build itself and sees the repeated file.

Fix by breaking the cycle: make the decision not depend on the reference's
own value, or fix the page break by hand.",
        references: &[Ref { source: Source::Latexmk, at: "$max_repeat" }],
        fixes: &[],
        engines: &[],
        run: build_never_settles,
    },
];

pub(crate) use crate::queries::xref::label_text;

/// [`crate::queries::xref::unsettled`] at each reference.
fn build_never_settles(report: &mut Report) {
    for u in crate::queries::xref::unsettled(report.analysis()) {
        report.add(u.span, &u.reads, u.message(), None);
    }
}

/// What each `\label` of the document prints, read once per run.
fn label_texts(analysis: &Analysis) -> HashMap<&str, String> {
    let labels = analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Label);
    labels.filter_map(|o| Some((o.key.as_str(), label_text(analysis, &o.key)?))).collect()
}

/// Numbered items no `\label` names, each once, and only where every run made the same text.
fn unlabelled_items<'a>(analysis: &'a Analysis, texts: &HashMap<&str, String>) -> Vec<&'a ListItem> {
    let mut items: Vec<&ListItem> = Vec::new();
    let mut first: HashMap<Span, usize> = HashMap::default();
    let mut doubtful: HashSet<Span> = HashSet::default();
    for item in &analysis.facts.items {
        match first.get(&item.span) {
            Some(&k) if items[k].label != item.label => _ = doubtful.insert(item.span),
            Some(_) => {}
            None => {
                first.insert(item.span, items.len());
                items.push(item);
            }
        }
        if !item.certain {
            doubtful.insert(item.span);
        }
    }
    items.retain(|i| !doubtful.contains(&i.span));
    items.sort_by_key(|i| (i.span.file, i.span.line, i.span.col));
    // A label between an item and the next one that prints the item's text names it.
    let place = |s: Span| (s.file, s.line, s.col);
    let mut labels: Vec<(Span, &str)> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == OccKind::Label)
        .filter_map(|o| Some((o.span, texts.get(o.key.as_str())?.as_str())))
        .collect();
    labels.sort_by_key(|(at, _)| place(*at));
    let ends: Vec<Option<Span>> = (0..items.len()).map(|k| items.get(k + 1).map(|i| i.span)).collect();
    items
        .into_iter()
        .zip(ends)
        .filter(|(item, end)| {
            let from = labels.partition_point(|(at, _)| place(*at) <= place(item.span));
            let to = end.map_or(labels.len(), |e| labels.partition_point(|(at, _)| place(*at) < place(e)));
            !labels[from..to.max(from)].iter().any(|(at, text)| at.file == item.span.file && *text == item.label)
        })
        .map(|(item, _)| item)
        .collect()
}

/// An item's label split into the word its format writes and the number:
/// `Step~2` into `Step` and `2`; `(b)` has no word.
fn item_parts(label: &str) -> (Option<&str>, &str) {
    let word_end = label.find(|c: char| !c.is_alphabetic()).unwrap_or(label.len());
    match label[word_end..].strip_prefix(['~', ' ', '\u{a0}']) {
        Some(number) if word_end >= 2 => (Some(&label[..word_end]), number),
        _ => (None, label),
    }
}

/// A typed reference to one unlabelled item: label the item, refer to it.
fn refer_to_item(
    report: &mut Report,
    (at, end): (Span, u32),
    (word, number, paren): (&str, &str, bool),
    item: &ListItem,
    cleveref: bool,
) {
    let analysis = report.analysis();
    let edits = report.edits();
    let typed = if paren { format!("{word} ({number})") } else { format!("{word} {number}") };
    let key = crate::util::equiv::key(&item.label, crate::util::equiv::Level::Letters);
    let key = format!("item:{key}");
    let taken = analysis.facts.occurrences.iter().any(|o| o.kind == OccKind::Label && o.key == key);
    let own = item_parts(&item.label).0.is_some_and(|w| names(&w.to_lowercase(), &word.to_lowercase()));
    let call = if own {
        // The label prints the word itself: `Step~2`.
        format!(r"\ref{{{key}}}")
    } else if cleveref {
        let upper = word.chars().next().is_some_and(char::is_uppercase);
        format!("{}{{{key}}}", if upper { r"\Cref" } else { r"\cref" })
    } else if paren && !item.label.starts_with('(') {
        format!(r"{word}~(\ref{{{key}}})")
    } else {
        format!(r"{word}~\ref{{{key}}}")
    };
    // The label goes right after `\item`; never into `\item[…]`.
    let label_edit = edits.text(item.span.file).and_then(|(path, source)| {
        let line = source.line(item.span.line);
        let rest: String = line.chars().skip(item.span.col as usize - 1).collect();
        let after = rest.strip_prefix(r"\item")?;
        if after.starts_with(|c: char| c.is_alphabetic() || c == '@') || after.trim_start().starts_with('[') {
            return None;
        }
        let col = item.span.col + r"\item".len() as u32;
        Some(Edit {
            path,
            start: Pos::new(item.span.line, col),
            end: Pos::new(item.span.line, col),
            replacement: format!(r"\label{{{key}}}"),
        })
    });
    let use_edit = edits.text(at.file).map(|(path, _)| Edit {
        path,
        start: Pos::new(at.line, at.col),
        end: Pos::new(at.line, end),
        replacement: call.clone(),
    });
    let fix = match (taken, label_edit, use_edit) {
        (false, Some(label), Some(using)) => Some(vec![label, using]),
        _ => None,
    };
    let message = format!("`{typed}` is typed by hand, and the item at {} prints it", report.place(item.span));
    let fix = Fix::new(format!(r"label the item `\label{{{key}}}` and write `{call}`"), Applicability::Unsafe, fix);
    report.add_fix(at, "item", message, fix);
}

/// Whether `word` is `name`, or an abbreviation of it with a period.
pub(crate) fn names(name: &str, word: &str) -> bool {
    word == name || word.strip_suffix('.').is_some_and(|stem| stem.len() >= 2 && name.starts_with(stem))
}

/// The number or appendix letter at `at`, with its end: `2`, `3.1`, `2b`,
/// `A`, or `b` in parentheses.
fn number_at(chars: &[char], at: usize) -> Option<usize> {
    let c = *chars.get(at)?;
    let mut end = at + 1;
    if c.is_ascii_digit() {
        while end < chars.len()
            && (chars[end].is_ascii_digit()
                || (chars[end] == '.' && chars.get(end + 1).is_some_and(char::is_ascii_digit)))
        {
            end += 1;
        }
        // A nested item's number: `2b`.
        if chars.get(end).is_some_and(char::is_ascii_lowercase)
            && !chars.get(end + 1).is_some_and(|c| c.is_alphanumeric())
        {
            end += 1;
        }
    } else if c.is_ascii_lowercase() && at > 0 && chars[at - 1] == '(' {
        // An item's letter or roman number in parentheses: `(b)`, `(ii)`.
        while chars.get(end).is_some_and(char::is_ascii_lowercase) {
            end += 1;
        }
    } else if !c.is_ascii_uppercase() {
        return None;
    }
    (!chars.get(end).is_some_and(|c| c.is_alphanumeric())).then_some(end)
}

fn hand_written_reference(report: &mut Report) {
    let analysis = report.analysis();
    let view = report.text();
    let edits = report.edits();
    let counters = label_counters(analysis);
    let cleveref = loaded(analysis, "cleveref");
    // Only a kind the document labels is one it could refer to.
    let kinds: HashSet<&str> = counters.values().map(String::as_str).collect();
    let texts = label_texts(analysis);
    let items = unlabelled_items(analysis, &texts);
    if kinds.is_empty() && items.is_empty() {
        return;
    }
    // Each mention looks up the labels and items that print its number.
    let mut by_text: HashMap<&str, Vec<(&str, &str)>> = HashMap::default();
    for (key, c) in &counters {
        if let Some(text) = texts.get(key) {
            by_text.entry(text.as_str()).or_default().push((*key, c.as_str()));
        }
    }
    let mut by_number: HashMap<&str, Vec<&ListItem>> = HashMap::default();
    for item in &items {
        by_number.entry(item_parts(&item.label).1).or_default().push(item);
    }
    let appendix_name = macro_text(analysis, "appendixname");
    let chars: Vec<char> = view.chars().chars().collect();
    let mut findings = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        // A word starts where no letter of the same source text stands before it.
        let inside = i > 0
            && chars[i - 1].is_alphanumeric()
            && view
                .span(i - 1)
                .zip(view.span(i))
                .is_some_and(|(a, b)| a.file == b.file && a.line == b.line && a.col + 1 == b.col);
        if !chars[i].is_alphabetic() || inside {
            i += 1;
            continue;
        }
        while i < chars.len() && chars[i].is_alphabetic() {
            i += 1;
        }
        let letters = i - start;
        let mut word_end = i;
        if chars.get(word_end) == Some(&'.') {
            word_end += 1;
        }
        if letters < 2 || chars.get(word_end) != Some(&' ') {
            continue;
        }
        let mut at = word_end + 1;
        let paren = chars.get(at) == Some(&'(');
        at += paren as usize;
        let Some(number_end) = number_at(&chars, at) else { continue };
        let end = match paren {
            true if chars.get(number_end) == Some(&')') => number_end + 1,
            true => continue,
            false => number_end,
        };
        let number: String = chars[at..number_end].iter().collect();
        let word: String = chars[start..word_end].iter().collect();
        // Typed in one line, character by character: never a `\ref` number, nor math or verbatim text.
        let Some(first) = view.span(start) else { continue };
        // The space between is the source's ` ` or `~`, whatever the run
        // set for it.
        let typed = (start..end).filter(|&k| k != word_end).all(|k| {
            view.is_word_prose(k)
                && view.span(k).is_some_and(|s| {
                    s.file == first.file && s.line == first.line && s.col == first.col + (k - start) as u32
                })
        });
        let gap = edits.text(first.file).and_then(|(_, source)| {
            source.columns(first.line).get((first.col as usize - 1) + word_end - start).copied()
        });
        if !typed || !matches!(gap, Some(' ' | '~')) {
            continue;
        }
        // An appendix is a section or chapter under `\appendixname`.
        let appendix = appendix_name.as_deref().is_some_and(|n| names(n, &word));
        let named: Vec<&str> = kinds
            .iter()
            .copied()
            .filter(|c| {
                names_counter(analysis, cleveref, c, &word) || (appendix && matches!(*c, "section" | "chapter"))
            })
            .collect();
        let letter = number.chars().all(char::is_alphabetic);
        let named = match letter && !appendix && !named.contains(&"appendix") {
            true => Vec::new(),
            false => named,
        };
        let lower = word.to_lowercase();
        let item_word = |item: &ListItem| {
            let own = item_parts(&item.label).0.is_some_and(|w| names(&w.to_lowercase(), &lower));
            own || names_counter(analysis, cleveref, &item.counter, &word)
        };
        // Items whose `\ref` prints the number, bare or in the parentheses typed.
        let printing = by_number.get(number.as_str()).into_iter().chain(match paren {
            true => by_number.get(format!("({number})").as_str()),
            false => None,
        });
        let matched: Vec<&ListItem> = printing.flatten().copied().filter(|i| item_word(i)).collect();
        if named.is_empty() && matched.is_empty() {
            continue;
        }
        let same_text = by_text.get(number.as_str()).map_or(&[][..], Vec::as_slice);
        let mut labels: Vec<&str> = same_text
            .iter()
            .filter(|(key, c)| named.contains(c) && names_label(analysis, cleveref, c, key, &word))
            .map(|(key, _)| *key)
            .collect();
        labels.sort_unstable();
        let item = match (labels.as_slice(), matched.as_slice()) {
            ([], [item]) => Some(*item),
            _ => None,
        };
        findings.push((first, first.col + (end - start) as u32, word, number, paren, labels, item));
        i = end;
    }
    for (at, end, word, number, paren, labels, item) in findings {
        if let Some(item) = item {
            refer_to_item(report, (at, end), (&word, &number, paren), item, cleveref);
            continue;
        }
        let typed = match paren {
            true => format!("{word} ({number})"),
            false => format!("{word} {number}"),
        };
        let [key] = labels.as_slice() else {
            let message = format!("`{typed}` is typed by hand, so the number does not follow the document");
            report.add(at, "typed", message, Some("label the target and write `\\ref` to it".into()));
            continue;
        };
        // cleveref prints the word itself: the fix writes `\cref` (`\Cref` for a capital word) and
        // loads cleveref if needed, as prefer-cleveref does.
        let upper = word.chars().next().is_some_and(char::is_uppercase);
        let call = format!("{}{{{key}}}", if upper { r"\Cref" } else { r"\cref" });
        let replace = edits.text(at.file).map(|(path, _)| Edit {
            path,
            start: Pos::new(at.line, at.col),
            end: Pos::new(at.line, end),
            replacement: call.clone(),
        });
        let fix = replace.and_then(|r| {
            let mut all = edits.ensure_package("cleveref")?;
            all.push(r);
            Some(all)
        });
        let load = if cleveref { "" } else { "load cleveref and " };
        let message = format!("`{typed}` is typed by hand, and the label `{key}` has that number");
        report.add_fix(at, "labelled", message, Fix::new(format!("{load}write `{call}`"), Applicability::Unsafe, fix));
    }
}

/// The last names of an entry's `author` field, in order.
fn last_names(author: &str) -> Vec<String> {
    author
        .split(" and ")
        .map(|name| {
            let name: String = name.chars().filter(|c| !matches!(c, '{' | '}')).collect();
            match name.split_once(',') {
                Some((last, _)) => last.trim().to_string(),
                None => name.split_whitespace().last().unwrap_or_default().to_string(),
            }
        })
        .collect()
}

/// How the text may name the authors before a citation.
fn spellings(names: &[String]) -> Vec<String> {
    let Some(first) = names.first().filter(|n| !n.is_empty() && !n.contains('\\')) else { return Vec::new() };
    let mut out = vec![first.clone()];
    match names {
        [_, second] => out.extend([format!("{first} and {second}"), format!("{first} \\& {second}")]),
        [_, _, _, ..] => out.extend([format!("{first} et al."), format!("{first} et~al.")]),
        _ => {}
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.len()));
    out
}

static ET_AL_BEFORE: OnceLock<Regex> = OnceLock::new();

fn hand_written_author(report: &mut Report) {
    let analysis = report.analysis();
    let view = report.text();
    let edits = report.edits();
    let command = ["textcite", "citet", "citeauthor"].into_iter().find(|c| analysis.defined(c));
    let Some(command) = command else { return };
    let mut authors: std::collections::BTreeMap<String, String> = Default::default();
    let mut read = HashSet::default();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Bibliography) {
        let Some(path) = crate::plugins::bib::resolve(analysis, &o.key) else { continue };
        if !read.insert(path.clone()) {
            continue;
        }
        let Ok(text) = crate::project::overlay::read_to_string(&path) else { continue };
        for entry in crate::plugins::bib::entries(&text) {
            authors.entry(entry.key).or_insert(entry.author);
        }
    }
    // One citation per call: a call citing several keys names no one author. A citation that prints words of the
    // sentence itself (`conventions.ties.naming`, or a command that comes down to one) has its author already.
    let naming = crate::queries::xref::Kin::of(analysis, &analysis.settings.conventions.ties.naming);
    let mut keys: crate::fixed::HashMap<Span, Vec<(&str, Span)>> = Default::default();
    for o in &analysis.facts.occurrences {
        if let (OccKind::Cite, true, Some((_, close))) = (o.kind, view.document(o.span.file), o.arg) {
            keys.entry(o.span).or_default().push((&o.key, close));
        }
    }
    let named = |s: &Span| view.commands_at(*s).iter().any(|c| naming.has(analysis, *c));
    let mut keys: Vec<_> = keys.into_iter().filter(|(s, _)| !named(s)).collect();
    keys.sort_by_key(|(s, _)| (s.file, s.line, s.col));
    let other = ET_AL_BEFORE.get_or_init(|| Regex::new(r"(\p{Lu}[\p{L}'-]*)[ ~]+et[ ~]+al\.$").unwrap());
    for (span, mut keys) in keys {
        keys.dedup();
        let [(key, close)] = keys.as_slice() else { continue };
        let close = *close;
        if close.line != span.line {
            continue;
        }
        let Some(author) = authors.get(*key) else { continue };
        let Some((path, source)) = edits.text(span.file) else { continue };
        let line = source.line(span.line);
        let Some(call) = line.char_indices().nth(span.col as usize - 1).map(|(b, _)| b) else { continue };
        let rest = &line[call..];
        // The span may start after the call (`Hä~\cite{…}` in a caption), so check before slicing.
        let Some(word) = rest.strip_prefix('\\') else { continue };
        let name_len = word.find(|c: char| !c.is_ascii_alphabetic()).map_or(rest.len(), |k| k + 1);
        let name = &rest[1..name_len];
        // The arguments as written, up to the delimiter closing the key's.
        let close = line.char_indices().nth(close.col as usize - 1).map(|(b, _)| b + 1 - call);
        let Some(args) = close.and_then(|close| rest.get(name_len..close)) else { continue };
        let close = name_len + args.len();
        let before = line[..call].trim_end_matches([' ', '~']);
        let (before, open) = match before.strip_suffix(['[', '(']) {
            Some(b) => (b.trim_end_matches([' ', '~']), true),
            None => (before, false),
        };
        let mut end = call + close;
        if open {
            match line[end..].chars().next() {
                Some(']' | ')') => end += 1,
                _ => continue,
            }
        }
        let names = last_names(author);
        let col = |byte: usize| line[..byte].chars().count() as u32 + 1;
        // Prose the document set, not math, verbatim or a heading's argument read twice.
        let prose = |from: usize| {
            let at = Span { file: span.file, line: span.line, col: col(from) };
            view.at_span(at).is_some_and(|i| view.is_word_prose(i)).then_some(at)
        };
        let Some(typed) = spellings(&names).into_iter().find(|s| {
            before.strip_suffix(s.as_str()).is_some_and(|b| !b.chars().last().is_some_and(char::is_alphanumeric))
        }) else {
            // `Name et al.` that is not the entry's: a hint, no edit.
            if let Some(m) = other.captures(before).and_then(|c| c.get(0))
                && let Some(at) = prose(m.start())
            {
                let message = format!(
                    "`{}` is typed before the citation of `{key}`, whose entry names {}",
                    m.as_str(),
                    names.join(", ")
                );
                report.add(at, "unmatched", message, Some(format!("check the name, then write `\\{command}`")));
            }
            continue;
        };
        let Some(at) = prose(before.len() - typed.len()) else { continue };
        let replacement = match command {
            "citeauthor" => format!(r"\citeauthor{{{key}}}~\{name}{args}"),
            _ => format!(r"\{command}{args}"),
        };
        let edit = Edit { path, start: Pos::new(span.line, at.col), end: Pos::new(span.line, col(end)), replacement };
        let message = format!("`{typed}` is typed by hand before the citation of `{key}`");
        let fix = Fix::new(
            format!("write `{}` to print the author from the entry", edit.replacement),
            Applicability::Unsafe,
            Some(vec![edit]),
        );
        report.add_fix(at, "author", message, fix);
    }
}

/// The label type of cleveref's "reference format for label type undefined" warning, for the
/// `cref` and range forms.
fn cref_type(message: &str) -> Option<&str> {
    let rest = &message[message.find("reference ")?..];
    let rest = &rest[rest.find(" format for label type `")? + " format for label type `".len()..];
    let (kind, tail) = rest.split_once('\'')?;
    tail.trim_start().starts_with("undefined").then_some(kind)
}

fn undefined_cref_format(report: &mut Report) {
    let analysis = report.analysis();
    let view = report.text();
    let edits = report.edits();
    let load = analysis.facts.loads.iter().find(|l| l.kind.is_package() && l.name == "cleveref" && l.by.is_none());
    // Once per type: the first site that warned on every path, else the first.
    let mut types: Vec<(&str, Span, bool)> = Vec::new();
    for (i, o) in analysis.facts.occurrences.iter().enumerate() {
        let Some(kind) = (o.kind == OccKind::Message).then(|| cref_type(&o.key)).flatten() else { continue };
        if !view.document(o.span.file) {
            continue;
        }
        let sure = o.certain && crate::linter::shared::doubt(analysis, i).is_none();
        match types.iter_mut().find(|t| t.0 == kind) {
            Some(t) if sure && !t.2 => *t = (kind, o.span, sure),
            Some(_) => {}
            None => types.push((kind, o.span, sure)),
        }
    }
    for (kind, span, sure) in types {
        let severity = if sure { Severity::Warning } else { Severity::Hint };
        let maybe = if sure { "" } else { " on some paths of the analysis" };
        // A type made of unknown text has no name to write.
        let plain = !kind.is_empty() && kind.chars().all(|c| c.is_alphanumeric() || "@*-_:.".contains(c));
        if !plain {
            let message = format!("cleveref has no format for this reference's label type{maybe}, so it prints `??`");
            report.add_as(Severity::Hint, span, "unknown", message, Some("name the type with `\\crefname`".into()));
            continue;
        }
        let name = format!("\\crefname{{{kind}}}{{{kind}}}{{{kind}s}}");
        let message = format!("cleveref has no format for label type `{kind}`{maybe}, so the reference prints `??`");
        let fix = load.and_then(|l| edits.insert_after_load(l, &name));
        let fix = Fix::new(format!("name the type: `{name}`"), Applicability::Unsafe, fix);
        report.add_fix_as(severity, span, kind, message, fix);
    }
}

/// `et al.` in any spelling, with a citation number typed after it.
static ET_AL: OnceLock<Regex> = OnceLock::new();

fn et_al(report: &mut Report) {
    let view = report.text();
    let edits = report.edits();
    let form = ET_AL.get_or_init(|| {
        Regex::new(r"^([Ee]t)(\.?)((?:\\ |[ ~])*)(al(?:ii|ia|\.)?)(?:[ ~]*(\[[0-9][0-9,\- ]*\]))?").unwrap()
    });
    let mut seen = HashSet::default();
    let mut findings = Vec::new();
    for (i, _) in view.find(|c| matches!(c, 'e' | 'E')) {
        if view.char_at(i + 1) != Some('t') || !view.is_word_prose(i) {
            continue;
        }
        let Some(at) = view.span(i).filter(|s| seen.insert(*s)) else { continue };
        let Some((path, source)) = edits.text(at.file) else { continue };
        let line = source.line(at.line);
        let Some(byte) = line.char_indices().nth((at.col as usize).saturating_sub(1)).map(|(b, _)| b) else { continue };
        let Some(c) = form.captures(&line[byte..]) else { continue };
        let (dot, gap, al, (al_start, end)) = (&c[2], &c[3], &c[4], c.get(4).map_or((0, 0), |m| (m.start(), m.end())));
        let words = line[..byte].chars().last().is_some_and(char::is_alphanumeric)
            || line[byte + end..].chars().next().is_some_and(char::is_alphanumeric);
        let col = |k: usize| at.col + line[byte..byte + k].chars().count() as u32;
        let prose = |k: usize| view.at_span(Span { col: col(k), ..at }).is_some_and(|v| view.is_word_prose(v));
        // a macro after `al` may make the period (`et~al\\adddot`): the run reads `et al.`
        let made = al == "al" && dot.is_empty() && {
            let l = view.at_span(Span { col: col(end - 1), ..at });
            l.and_then(|l| view.char_at(l + 1)) == Some('.')
        };
        // `etal` without a gap or a period is no `et al.` at all.
        if words || made || (gap.is_empty() && dot.is_empty()) || !prose(al_start) {
            continue;
        }
        if !dot.is_empty() || gap.is_empty() || al != "al." {
            let want = format!("{}{}al.", &c[1], if gap.contains('~') { "~" } else { " " });
            let edit = Edit {
                path: path.clone(),
                start: Pos::new(at.line, at.col),
                end: Pos::new(at.line, col(end)),
                replacement: want.clone(),
            };
            let message = format!("`{}` is not how `et al.` is spelled", &line[byte..byte + end]);
            findings.push((
                at,
                "spelling",
                message,
                Fix::new(format!("write `{want}`"), Applicability::Unsafe, Some(vec![edit])),
            ));
        }
        if let Some(number) = c.get(5).filter(|m| prose(m.start())) {
            let message = format!("`{}` after `et al.` is a citation typed by hand", number.as_str());
            let hint = Fix::new("write `\\cite` with the entry's key", Applicability::Unsafe, None);
            findings.push((Span { col: col(number.start()), ..at }, "typed", message, hint));
        }
    }
    for (at, name, message, fix) in findings {
        report.add_fix(at, name, message, fix);
    }
}
