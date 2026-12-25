//! `\label`s whose number is not the one of the thing they stand at: none at all, or another counter's.

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::analysis::facts::Occurrence;
use crate::analysis::graph::VertexTag;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::mode::Modes;
use crate::engine::tex::{Catcode, Meaning, RegKind, Span, Tok};
use crate::fixed::{HashMap, HashSet};
use crate::linter::fix::{Edits, Pos};
use crate::linter::numbering::ref_words;
use crate::linter::shared::{environments, loaded};
use crate::linter::xref::label_text;
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};

pub static RULES: &[Rule] = &[Rule {
    code: "unnumbered-label",
    since: "0.2.11",
    category: Category::Correctness,
    severity: Severity::Warning,
    summary: "label records no number of its own",
    explanation: "\
`\\label` records the number the last numbered thing set (`\\@currentlabel`).
A `\\label` before the `\\caption` of its float records what was numbered
before the float: the section, or nothing at all.  `\\ref` then prints the
number of the section, or an empty text, and TeX says nothing.

    \\begin{figure}
      \\label{fig:oven}      % wrong: the number of the section
      \\caption{The oven.}
      \\label{fig:oven}      % right: the number of the figure
    \\end{figure}

A finding needs a reference that prints the number (`\\ref`, `\\eqref`,
`\\cref`).  `\\pageref` and `\\nameref` alone are fine.  Then either the
number, as `\\ref` reads it back on every path, is empty, or it is the one
of another counter than the thing the label stands at:

* a float whose `\\caption` follows the label
* a float, theorem, footnote or a command of your own right before the
  label, which numbered itself in its own group or with `\\stepcounter`
* a formula without a number, such as `equation*`
* an `\\item` without a number, as in `itemize`
* a starred heading such as `\\section*`, after which `\\ref` prints the
  number of the last `\\section`

Both numbers come from the run.  Except for a starred heading, a reference
that names what the label did record, as in `Section~\\ref{x}`, shows that
it is meant, so it does not count.  Neither does a label whose text the
document set itself (`\\@currentlabel`).

Fix by moving the `\\label` after the command that numbers (`\\caption`,
`\\section`, `\\item`), and by `\\refstepcounter` in place of `\\stepcounter`.",
    references: &[Ref { source: Source::Source2e, at: "ltxref.dtx" }],
    fixes: &[],
    engines: &[],
    run: unnumbered_label,
}];

/// A `\ref` that prints nothing: where the label stands, its key and how many references read it.
type Unread<'a> = (Span, &'a str, usize);

fn unnumbered_label(report: &mut Report) {
    // References that print the number: those that set none of the record's other groups (the page, the title).
    let analysis = report.analysis();
    let set = report.index().records_set();
    let mut refs: HashMap<&str, usize> = HashMap::default();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Ref) {
        if set.get(&o.span).is_none_or(|s| s.0 == 0) {
            *refs.entry(o.key.as_str()).or_default() += 1;
        }
    }
    let index = report.index();
    let empty = |o: &Occurrence| label_text(analysis, &o.key).is_some_and(|n| n.is_empty());
    // A `\label` in a macro body that is empty at every call is wrong there: said once, with the calls beside it.
    let mut places: HashMap<Span, usize> = HashMap::default();
    let mut found: Vec<(Span, bool, Vec<Unread>)> = Vec::new();
    for (n, o) in analysis.facts.occurrences.iter().enumerate().filter(|(_, o)| o.kind == OccKind::Label) {
        // an unknown command before it may have set the number
        if report.echo(n) {
            continue;
        }
        let (site, body) = (report.site(o).0, index.in_body(o));
        let at = body.unwrap_or(site);
        let i = *places.entry(at).or_insert(found.len());
        if i == found.len() {
            found.push((at, body.is_some(), Vec::new()));
        }
        match empty(o) {
            true => found[i].2.extend(refs.get(o.key.as_str()).map(|n| (site, o.key.as_str(), *n))),
            false => found[i].1 = false,
        }
    }
    for (body, whole, calls) in found {
        let said: Vec<Unread> = match calls.first() {
            Some(&(_, key, _)) if whole => {
                report.about(calls.iter().map(|c| report.at(c.0).noted("called here")).collect());
                vec![(body, key, calls.iter().map(|c| c.2).sum())]
            }
            _ => calls,
        };
        for (span, key, n) in said {
            let message = format!("`\\label{{{key}}}` records an empty number, so {} nothing", print(n));
            let help = "move the `\\label` after what numbers it (`\\caption`), or into a numbered display";
            report.add(span, key, message, Some(help.into()));
        }
    }
    for (key, m) in misplaced(report).iter() {
        report.add(m.span, key, m.message.clone(), Some(m.help.clone()));
    }
}

fn print(refs: usize) -> String {
    if refs == 1 { "its reference prints".into() } else { format!("its {refs} references print") }
}

/// `a figure`, `an equation`.
pub(crate) fn with_article(noun: &str) -> String {
    format!("{} {noun}", if noun.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" })
}

/// A label that records the number of another counter than the thing it stands at.
pub(crate) struct Misplaced {
    span: Span,
    message: String,
    help: String,
}

/// The misplaced labels by key: the rules on references leave these to the finding at the label.
pub(crate) fn misplaced(report: &Report) -> Rc<BTreeMap<String, Misplaced>> {
    report.index().derived("", || read_misplaced(report))
}

/// Where a call of the document steps a counter whose number some text shows (`\the⟨counter⟩` ran): the first
/// counter it steps, which numbers it (the others it resets). The graph has each step at that call.
fn steps(report: &Report) -> BTreeMap<Span, String> {
    let analysis = report.analysis();
    let own: Vec<bool> = (0..analysis.files.len()).map(|f| analysis.project_file(f as u16)).collect();
    let mut out: BTreeMap<Span, String> = BTreeMap::new();
    // `\setcounter` numbers nothing.
    let setcounter = analysis.interner.lookup("setcounter");
    let set = analysis.facts.expansions.iter().filter(|e| Some(e.name) == setcounter).map(|e| e.span);
    let set: HashSet<Span> = set.collect();
    for v in analysis.graph.vertices.iter() {
        if v.tag != VertexTag::VariableDefinition || !own.get(usize::from(v.span.file)).is_some_and(|own| *own) {
            continue;
        }
        let Some(counter) = analysis.interner.name(v.name).strip_prefix("c@") else { continue };
        // `\count0` to `\count9` number the page (tex.web § 1), which the output routine steps wherever it runs.
        let page = matches!(analysis.env.meaning(v.name), Meaning::Register(RegKind::Count, 0..=9));
        let shown = || {
            let printer = analysis.interner.lookup(&format!("the{counter}"));
            printer.is_some_and(|sym| report.index().expanded().contains(sym))
        };
        if !page && !out.contains_key(&v.span) && !set.contains(&v.span) && shown() {
            out.insert(v.span, counter.to_string());
        }
    }
    out
}

/// Whether nothing stands between `at` and the command at `from` with its arguments, or the group it stands in.
fn right_before(edits: &Edits, from: Span, at: Span) -> bool {
    let Some((_, text, mut scan, _)) = edits.command(from) else { return false };
    let to = Pos::of(at);
    // Most labels stand after typed text: what is before one tells without reading from `from` on.
    let code = |l: &str| {
        let end = l.match_indices('%').map(|(i, _)| i).find(|&i| !l[..i].ends_with('\\'));
        l[..end.unwrap_or(l.len())].trim_end().to_string()
    };
    let first: String = text.columns(at.line).iter().take(at.col as usize - 1).collect();
    let mut before = std::iter::once(code(&first)).chain((from.line..at.line).rev().map(|n| code(text.line(n))));
    let closes = |l: &str| {
        l.ends_with(['}', ']']) || l.rsplit_once('\\').is_some_and(|(_, cs)| cs.chars().all(|c| c.is_alphabetic()))
    };
    if !before.find(|l| !l.trim().is_empty()).is_some_and(|l| closes(&l)) {
        return false;
    }
    while scan.star() || scan.optional().is_some() || scan.group().is_some() {}
    let (mut depth, mut text) = (0, false);
    while let Some(next) = scan.advance() {
        if next.start >= to {
            return next.start == to && depth == 0 && !text;
        }
        match next.tok {
            Tok::Chr(_, Catcode::Space) => {}
            Tok::Chr(_, Catcode::End) if depth == 0 => text = false,
            Tok::Chr(_, Catcode::End) => depth -= 1,
            Tok::Chr(_, Catcode::Begin) => (depth, text) = (depth + 1, true),
            _ => text = true,
        }
    }
    false
}

/// The references to each label that print its number, and how many of them no typed word shows to be meant:
/// `Section~\ref{x}` asks for the section's number.
fn printing<'a>(report: &Report<'a>, recorded: &HashMap<&str, String>) -> HashMap<&'a str, [usize; 2]> {
    let (analysis, index) = (report.analysis(), report.index());
    let ties = &analysis.settings.conventions.ties;
    let (set, words) = (index.records_set(), ref_words(report));
    let (bare, naming) = (index.kin(&ties.bare), index.kin(&ties.naming));
    let cleveref = loaded(analysis, "cleveref");
    let prints = |o: &Occurrence| match set.get(&o.span) {
        Some(set) => set.0 == 0,
        // The number of cleveref's own record, or one set where the run kept no text.
        None => o.call.is_some_and(|(cs, _)| bare.has(analysis, cs) || naming.has(analysis, cs)),
    };
    let meant = |o: &Occurrence| {
        let (Some(word), Some(counter)) = (words.get(&o.span), recorded.get(o.key.as_str())) else { return false };
        index.label_counters().names(analysis, cleveref, counter, &o.key, word)
    };
    let mut out: HashMap<&str, [usize; 2]> = HashMap::default();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Ref && prints(o)) {
        let counts = out.entry(o.key.as_str()).or_default();
        *counts = [counts[0] + 1, counts[1] + usize::from(!meant(o))];
    }
    out
}

fn read_misplaced(report: &Report) -> BTreeMap<String, Misplaced> {
    let (analysis, index, edits) = (report.analysis(), report.index(), report.edits());
    let recorded = &index.label_counters().recorded;
    let refs = printing(report, recorded);
    let mut labels: HashMap<&str, Vec<&Occurrence>> = HashMap::default();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Label) {
        if refs.contains_key(o.key.as_str()) && analysis.project_file(o.span.file) {
            labels.entry(o.key.as_str()).or_default().push(o);
        }
    }
    // a label set twice is another rule's
    labels.retain(|_, sites| sites.iter().all(|o| o.span == sites[0].span));
    if labels.is_empty() {
        return BTreeMap::new();
    }
    let steps = steps(report);
    let envs = environments(analysis, |env| env != "document");
    let holding = |s: Span| envs.iter().filter(move |(b, e, _)| b.file == s.file && *b <= s && s < *e);
    let items: HashSet<&str> = analysis.facts.items.iter().map(|i| i.counter.as_str()).collect();
    let thing = |counter: &str| if items.contains(counter) { "item".to_string() } else { counter.to_string() };
    // The counters a display or an environment's own `\begin` steps: a label in either has its number.
    let numbered = analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Numbered);
    let by_env: HashSet<&String> = numbered.filter_map(|o| steps.get(&o.span)).collect();
    // The document's calls that decide a case: the labels' modes, the items, the headings of a counter's name.
    let mut modes: HashMap<Span, Modes> = HashMap::default();
    let (mut item_calls, mut headings) = (Vec::new(), Vec::new());
    for e in analysis.facts.expansions.iter().filter(|e| analysis.project_file(e.span.file)) {
        match analysis.interner.name(e.name) {
            "label" => _ = modes.insert(e.span, e.mode),
            "item" => item_calls.push(e.span),
            name if analysis.defined(&format!("c@{name}")) => headings.push(e.span),
            _ => {}
        }
    }
    item_calls.sort_unstable();
    headings.sort_unstable();
    let last = |calls: &[Span], at: Span| calls[..calls.partition_point(|s| *s < at)].last().copied();

    // What the label at `at` stands at, and what to do, where that is not what `counter` numbered. And whether a
    // reference is wrong even where it names `counter`.
    let place = |at: Span, counter: Option<&str>, special: bool| -> Option<(String, String, bool)> {
        let around = holding(at).next_back();
        let direct = |s: Span| holding(s).next_back().map(|e| e.0) == around.map(|e| e.0);
        let inside = |c: &str| around.is_some_and(|(b, e, _)| steps.range(*b..*e).any(|s| s.1 == c));
        // `counter` numbered something, and nothing in the label's own environment.
        let foreign = counter.filter(|c| steps.values().any(|s| s == c) && !inside(c));

        let captioned = |c: &str| analysis.defined(&format!("fnum@{c}"));
        if let Some((b, e, _)) = around
            && (foreign.is_some() || special)
            && !steps.range(*b..at).any(|s| captioned(s.1))
            && let Some((_, c)) = steps.range(at..*e).find(|s| captioned(s.1) && direct(*s.0))
        {
            let what = format!("of the {} its `\\caption` numbers", thing(c));
            return Some((what, "move the `\\label` after the `\\caption`".into(), false));
        }
        let foreign = foreign?;
        if modes.get(&at).is_some_and(|m| !m.is_empty() && m.within(Modes::ANY_MATH)) {
            let what = "of its formula, which has none".to_string();
            let help = "number the formula (`equation`, `align`) or give it a `\\tag`";
            return (!by_env.contains(&foreign.to_string())).then(|| (what, help.into(), false));
        }
        if let (Some((b, ..)), Some(item)) = (around, last(&item_calls, at))
            && *b < item
            && direct(item)
            && steps.range(item..at).next().is_none()
        {
            let what = "of its `\\item`, which has none".to_string();
            let help = "use a numbered list (`enumerate`), or refer to the item by its words";
            return (!items.contains(foreign)).then(|| (what, help.into(), false));
        }
        if let Some(heading) = last(&headings, at).filter(|h| h.file == at.file && !steps.contains_key(h)) {
            // The number of the last heading of the same kind. A `\subsection*` may well go by its section's.
            let named = |at| edits.command(at).is_some_and(|(_, _, scan, cs)| scan.name(&cs) == Some(foreign));
            let starred = named(heading) && edits.command(heading).is_some_and(|(_, _, mut scan, _)| scan.star());
            // `\refstepcounter{section}\section*{A}` numbers the heading by hand
            let itself = steps.range(..at).rfind(|s| s.1 == foreign).is_some_and(|s| named(*s.0));
            if starred && itself && right_before(&edits, heading, at) {
                let help = "number the heading, or refer to it by `\\nameref` or `\\pageref`";
                return Some(("of the starred heading before it, which has none".into(), help.into(), true));
            }
        }
        let (&before, by) = steps.range(..at).next_back().filter(|s| s.0.file == at.file)?;
        // What an environment read as an argument steps (a `frame`'s figure) stands at its `\begin`.
        if holding(at).any(|e| e.0 == before) {
            return None;
        }
        // The outermost environment that ended between that step and the label.
        let ended = holding(before).find(|e| e.1 < at);
        let (from, help) = match ended {
            Some((b, e, env)) => {
                let mut own = steps.range(*b..*e).filter(|s| holding(*s.0).next_back().map(|h| h.0) == Some(*b));
                // several numbers in it (a list): the label is of none in particular
                if own.next()?.1 != by || own.next().is_some() || steps.range(*b..*e).any(|s| s.1 == foreign) {
                    return None;
                }
                (*e, format!("move the `\\label` into the `{env}`, after what numbers it"))
            }
            None => {
                let step = format!("step `{by}` with `\\refstepcounter` in the group of the label");
                (before, format!("set the `\\label` in the argument of the command that numbers, or {step}"))
            }
        };
        (by != foreign && right_before(&edits, from, at))
            .then(|| (format!("of the {} before it", thing(by)), help, false))
    };

    let mut out = BTreeMap::new();
    for (key, sites) in labels {
        // A display's label stands at its key: `\label{` before it.
        let at = sites[0].span;
        let call = Span { col: at.col.saturating_sub("\\label{".len() as u32), ..at };
        let at = if modes.contains_key(&at) || !modes.contains_key(&call) { at } else { call };
        // one call that numbers and labels knows what it does
        if steps.contains_key(&at) {
            continue;
        }
        let Some(number) = label_text(analysis, key).filter(|n| !n.is_empty()) else { continue };
        let counter = recorded.get(key).map(String::as_str);
        // Code in the record in place of a number: the caption package's `??` with its own warning.
        let special = counter.is_none() && number_is_code(analysis, key);
        let Some((what, help, always)) = place(at, counter, special) else { continue };
        let [all, unmeant] = refs[key];
        let wrong = if always { all } else { unmeant };
        if wrong == 0 {
            continue;
        }
        let prints = print(wrong);
        let message = match counter {
            Some(c) => format!(
                "`\\label{{{key}}}` records the number of {}, not {what}, so {prints} `{number}`",
                with_article(&thing(c))
            ),
            None => format!("`\\label{{{key}}}` does not record the number {what}, so {prints} another text"),
        };
        out.insert(key.to_string(), Misplaced { span: report.site(sites[0]).0, message, help });
    }
    out
}

/// Whether the number a label recorded starts with a command.
fn number_is_code(analysis: &Analysis, key: &str) -> bool {
    let sym = analysis.interner.lookup(&format!("r@{key}"));
    let Some(Meaning::Macro(m)) = sym.map(|sym| analysis.env.meaning(sym)) else { return false };
    m.replacement_text.get(1).is_some_and(|t| t.cs().is_some())
}
