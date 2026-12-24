//! A numbered display nothing refers to: the star form sets the same
//! mathematics without spending a number.

use crate::fixed::{HashMap, HashSet};
use std::rc::Rc;

use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::tex::{CatcodeTable, FileId, Span};
use crate::linter::fix::{Applicability, Edit, Edits, Fix, Pos, Scan, Text, insert, replace};
use crate::linter::text::View;
use crate::linter::xref::label_text;
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::queries::xref::number_refs;

pub static RULES: &[Rule] = &[
    Rule {
        code: "prefer-cleveref",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "hand-written name before a reference",
        explanation: "\
In `Section~\\ref{sec:x}` the word `Section` is typed by hand.  If the
section becomes an appendix, the word is wrong.  cleveref's `\\cref` and
`\\Cref` print the word from the label's counter.

A finding needs a word, or an abbreviation with a period, right before a
`\\ref`.  The word must name the kind of the label: its counter, the
counter's `\\<counter>name` or a `\\crefname` text, singular, plural or a
prefix.  So `see~\\ref{x}` gives no finding, and neither do a label the run
never found, `\\eqref`, `\\pageref` and `(\\ref{x})`.
`Sections~\\ref{a} and~\\ref{b}` is one finding.

With cleveref loaded, a finding needs cleveref to print the same word
(`Sec.` gives none where it prints `Section`), and the fix writes
`\\Cref{sec:x}`, or `\\cref` after a lowercase word.  Without cleveref, the
fix also loads it after the last `\\usepackage` of the preamble.

Fix by writing `\\Cref{sec:x}` and loading cleveref.",
        references: &[Ref { source: Source::Cleveref, at: "2" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: prefer_cleveref,
    },
    Rule {
        code: "bare-reference",
        since: "0.2.4",
        category: Category::Style,
        severity: Severity::Info,
        summary: "reference without a name",
        explanation: "\
`see \\ref{sec:x}` sets `see 2`: a number, not what it numbers.

A finding needs a `\\ref` to a label of a named kind (a sectioning unit, a
figure, anything with a `\\<counter>name` or cleveref name) with no word,
`\\S` or section sign before it.  Equations in parentheses, items, footnotes and the
next `\\ref` of a list never count.

The fix writes what the document uses: its own one-argument reference
command (as last defined), else `\\cref` (`\\Cref` opening a sentence), else
`\\autoref`.  Without these it only asks for the name, since any word it wrote
itself would change the typeset text.",
        references: &[Ref { source: Source::Cleveref, at: "2" }, Ref { source: Source::Hyperref, at: "4" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: bare_reference,
    },
    Rule {
        code: "reference-name-mismatch",
        since: "0.2.4",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "name does not match the label",
        explanation: "\
`Subsection~\\ref{sec:a}` or `Chapter~\\ref{sec:a}` for a section, or
`Figure~\\ref{tab:b}`, names the wrong kind of thing.  The general word for a
deeper unit is fine (a subsection is a section), and so is `Appendix` for a
section or chapter.  Names come from the counter, `\\<counter>name` (babel)
and cleveref.

Fix by writing the label's own name, or `\\Cref`.",
        references: &[Ref { source: Source::Cleveref, at: "2" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: reference_name_mismatch,
    },
    Rule {
        code: "unnumbered-label",
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "label records no number",
        explanation: "\
`\\label` records the number the last numbered thing set (`\\@currentlabel`).
A `\\label` before the kernel `\\caption` of its float, or before anything
numbered at all, records an empty number, so `\\ref` to it prints nothing.

A finding needs the label's number, as `\\ref` reads it back on every path,
to be empty, and a reference that prints it (`\\ref`, `\\eqref`, `\\cref`).
`\\pageref` and `\\nameref` alone are fine.

Fix by moving the `\\label` after the command that numbers (`\\caption`,
`\\section`, `\\item`).",
        references: &[Ref { source: Source::Source2e, at: "ltxref.dtx" }],
        fixes: &[],
        engines: &[],
        run: unnumbered_label,
    },
    Rule {
        code: "unreferenced-numbered-display",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "numbered display never referenced",
        explanation: "\
`\\begin{equation}` and its relatives step a counter and print a number
beside the display.  The starred forms set the same mathematics and spend no
number.

satex decides *numbered* by running the document: `\\refstepcounter`
redefines `\\@currentlabel` (clsguide § counters), so an environment whose
body redefined it stepped a counter.
A caption or a list item inside it takes the number instead, and
amsmath's `\\notag`, `\\nonumber` and `\\tag` say the display governs itself.

Fix by writing the starred environment and dropping the label that nothing
reads.",
        references: &[Ref { source: Source::Amsmath, at: "3.1" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: unreferenced_numbered_display,
    },
];

/// What the source says about one display: the `\label`s in its body, and
/// whether it governs its own number.  Neither leaves a fact.
struct Body {
    labels: Vec<(Pos, String)>,
    tagged: bool,
}

fn unreferenced_numbered_display(report: &mut Report) {
    let analysis = report.analysis();
    // `\@captype` and `\@listctr` say the kernel gave the number to a caption or item inside, not to the environment.
    let numbered: HashSet<&str> =
        analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Numbered).map(|o| o.key.as_str()).collect();
    let mut inner: HashSet<&str> = HashSet::default();
    for def in &analysis.facts.defs {
        let Some(env) = def.context.last() else { continue };
        if matches!(analysis.interner.name(def.name), "@captype" | "@listctr") {
            inner.insert(analysis.interner.name(*env));
        }
    }
    let referenced: HashSet<&str> =
        analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Ref).map(|o| o.key.as_str()).collect();
    let declared = report.index().labels();
    let view = report.text();
    let edits = report.edits();
    let closes = closes(analysis);
    let starred =
        |name: &str| analysis.interner.lookup(&format!("{name}*")).is_some_and(|sym| analysis.env.is_defined(sym));
    // the display, its name, the message, the starring edit and the labels it drops
    type Found = (Span, String, String, Vec<Edit>, Vec<Span>);
    let mut findings: Vec<Found> = Vec::new();
    // One body scan per candidate; the candidates are the document's displays. The rule stays linear in the source.
    let mut seen: HashSet<Span> = HashSet::default();
    for occurrence in &analysis.facts.occurrences {
        if occurrence.kind != OccKind::BeginEnvironment || !occurrence.certain {
            continue;
        }
        let name = occurrence.key.as_str();
        if name.ends_with('*') || !numbered.contains(name) || inner.contains(name) || !starred(name) {
            continue;
        }
        if !view.document(occurrence.span.file) || !seen.insert(occurrence.span) {
            continue;
        }
        let Some((path, text)) = edits.text(occurrence.span.file) else { continue };
        let Some((begin_star, from)) = star_of(&text, occurrence.span, "begin", name) else { continue };
        let Some(end) = closes.get(&occurrence.span) else { continue };
        let Some((end_star, _)) = star_of(&text, *end, "end", name) else { continue };
        let to = Pos::new(end.line, end.col);
        let tags = &analysis.settings.conventions.math.tags;
        let Some(body) = read_body(&text, view, occurrence.span.file, from, to, tags) else { continue };
        if body.tagged {
            continue;
        }
        if body.labels.iter().any(|(_, key)| referenced.contains(key.as_str())) {
            continue;
        }
        let here: Vec<&str> =
            body.labels.iter().map(|(_, key)| key.as_str()).filter(|key| declared.contains_key(key)).collect();
        let message = match here.as_slice() {
            [] => format!("{name} stepped a counter and carries no label, so its number cannot be referenced"),
            [one] => format!("{name} is numbered and its label `{one}` is never referenced"),
            many => format!(
                "{name} is numbered and none of its labels ({}) is referenced",
                many.iter().map(|key| format!("`{key}`")).collect::<Vec<_>>().join(", ")
            ),
        };
        let mut edit = vec![insert(path.clone(), begin_star, "*"), insert(path.clone(), end_star, "*")];
        for (at, key) in &body.labels {
            let span = Span { file: occurrence.span.file, line: at.line, col: at.col };
            edit.extend(edits.delete_command(span, key).unwrap_or_default());
        }
        let labels = body.labels.iter().map(|(at, _)| Span { file: occurrence.span.file, line: at.line, col: at.col });
        findings.push((occurrence.span, name.to_string(), message, edit, labels.collect::<Vec<_>>()));
    }
    for (span, name, message, edit, labels) in findings {
        if report.unread("referenced").is_some() {
            report.add_absent("referenced", span, &name, message, None);
            continue;
        }
        // Its labels stand with it: `unused-label` does not say them again (`COVERS`).
        let fix = Fix::new(format!("write the starred {name}"), Applicability::Unsafe, Some(edit));
        report.add_fix_related(span, &name, message, fix, &labels);
    }
}

/// Which `\end` closes each `\begin`, paired as the run met them, so a display nested in one of its own kind still finds its own.
fn closes(analysis: &Analysis) -> HashMap<Span, Span> {
    let mut open: HashMap<&str, Vec<Span>> = HashMap::default();
    let mut out = HashMap::default();
    for occurrence in &analysis.facts.occurrences {
        match occurrence.kind {
            OccKind::BeginEnvironment => open.entry(occurrence.key.as_str()).or_default().push(occurrence.span),
            OccKind::EndEnvironment => {
                if let Some(begin) = open.get_mut(occurrence.key.as_str()).and_then(Vec::pop) {
                    out.insert(begin, occurrence.span);
                }
            }
            _ => {}
        }
    }
    out
}

/// Where a `*` belongs in the `\begin{name}` or `\end{name}` at `span`, and
/// where the command ends, when the source really spells it there.
fn star_of(text: &Rc<Text>, span: Span, cs: &str, name: &str) -> Option<(Pos, Pos)> {
    let mut scan = Scan::at(text, Pos::new(span.line, span.col), CatcodeTable::latex())?;
    let head = scan.advance()?;
    if scan.name(&head)? != cs {
        return None;
    }
    let group = scan.group()?;
    (text.slice(group.inner_start, group.inner_end)?.trim() == name).then_some((group.inner_end, group.end))
}

/// The body between a display's halves, read as TeX's mouth reads the file: a label or tag only where the run read that command.
fn read_body(text: &Rc<Text>, view: &View, file: FileId, from: Pos, to: Pos, tags: &[String]) -> Option<Body> {
    let mut scan = Scan::at(text, from, CatcodeTable::latex())?;
    let mut body = Body { labels: Vec::new(), tagged: false };
    while let Some(lexeme) = scan.advance() {
        if lexeme.start >= to {
            break;
        }
        let (label, tag) = match scan.name(&lexeme).filter(|cs| view.read_as_lexed(file, lexeme.start, Some(cs))) {
            Some(cs) => (cs == "label", tags.iter().any(|t| *t == cs)),
            None => (false, false),
        };
        body.tagged |= tag;
        if label {
            let key = scan.group()?;
            body.labels.push((lexeme.start, text.slice(key.inner_start, key.inner_end)?.trim().to_string()));
        }
    }
    Some(body)
}

/// A hand-written name and the `\ref`s it stands in front of.
struct Named {
    file: crate::engine::tex::FileId,
    path: String,
    line: u32,
    /// Character columns, 0-based: the name's start and the end of the last `}`.
    start: usize,
    end: usize,
    word: String,
    labels: Vec<String>,
    source: String,
}

/// LaTeX's sectioning units, outermost first (`\part` to `\subparagraph`).
const SECTIONING: [&str; 7] =
    ["part", "chapter", "section", "subsection", "subsubsection", "paragraph", "subparagraph"];

/// One reference by number in the document's prose ([`number_refs`]).
#[derive(Clone)]
struct Site {
    span: Span,
    path: String,
    /// The source line's characters, and where in it the call's `\` stands and the `}` that closes its label ends.
    line: Vec<char>,
    at: usize,
    end: usize,
    label: String,
}

impl Site {
    /// [`name_before`] the reference, on the line above where it begins its own: the line, the name's start, the name.
    fn name(&self, edits: &Edits) -> Option<(u32, usize, String)> {
        if self.line[..self.at].iter().any(|c| !c.is_whitespace()) {
            return name_before(&self.line, self.at).map(|(start, word)| (self.span.line, start, word));
        }
        let above = self.span.line.checked_sub(1).filter(|l| *l > 0)?;
        let mut line: Vec<char> = edits.text(self.span.file)?.1.line(above).trim_end().chars().collect();
        line.push(' ');
        name_before(&line, line.len()).map(|(start, word)| (above, start, word))
    }

    /// The place of character `k` of the line.
    fn place(&self, k: usize) -> Pos {
        Pos::new(self.span.line, crate::engine::source::columns(&String::from_iter(&self.line[..k])) as u32 + 1)
    }
}

/// Shared by the rules on them ([`crate::linter::shared::Index::derived`]).
fn ref_sites(report: &Report) -> Vec<Site> {
    report.index().derived("", || read_ref_sites(report)).to_vec()
}

fn read_ref_sites(report: &Report) -> Vec<Site> {
    let (view, edits, analysis, index) = (report.text(), report.edits(), report.analysis(), report.index());
    analysis.timings.made("reference sites");
    let (set, bare) = (index.records_set(), index.kin(&analysis.settings.conventions.ties.bare));
    let refs =
        number_refs(analysis, &set, &bare).into_iter().filter(|r| view.prose_at(r.span) && r.close.line == r.span.line);
    refs.filter_map(|r| {
        let (path, text) = edits.text(r.span.file)?;
        let text = text.line(r.span.line);
        let chars_to = |col| text[..crate::engine::source::byte_of_col(text, col)].chars().count();
        let (at, end) = (chars_to(r.span.col), chars_to(r.close.col + 1));
        let line: Vec<char> = text.chars().collect();
        // The word before it decides: one set in math, code or typewriter type (`\texttt{see \ref{a}}`) is no prose.
        let before = line.get(..at)?.iter().rposition(|c| !c.is_whitespace() && *c != '~');
        let col = |k: usize| crate::engine::source::columns(&String::from_iter(&line[..k])) as u32 + 1;
        let set = before.and_then(|k| view.at_span(Span { col: col(k), ..r.span }));
        let prose = !set.is_some_and(|i| !view.is_text(i)) && end <= line.len();
        prose.then(|| Site { span: r.span, path, line, at, end, label: r.label.to_string() })
    })
    .collect()
}

/// The name tied or spaced directly before column `at`: letters with an optional period, and where it starts.
fn name_before(line: &[char], at: usize) -> Option<(usize, String)> {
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

/// Convention `tied-word-names-reference`: a word the document ties to its own references (`Abschnitt~\ref{a}`)
/// names their kind, so no language needs a word list. Each word comes with the one counter of the labels it
/// precedes. It counts before `conventions.ties.learned` references with one tied (a lone `text~\ref{a}` is no
/// naming) and never before references of two kinds (`siehe~\ref`).
#[derive(Default)]
struct Learned(HashMap<String, Vec<(Span, String, bool)>>, usize);

impl Learned {
    fn read(sites: &[Site], counters: &HashMap<&str, String>, least: usize) -> Self {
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
        Self(words, least)
    }

    /// The kind the document ties `word` to, from the references other than the one at `but`: a judgement of one
    /// site may leave that site out, so a word is never evidence about the references it was learned from alone.
    fn kind_of(&self, word: &str, but: Option<Span>) -> Option<&str> {
        let uses: Vec<_> = self.0.get(&word.to_lowercase())?.iter().filter(|u| Some(u.0) != but).collect();
        let kind = uses.first()?.1.as_str();
        (uses.len() >= self.1 && uses.iter().any(|u| u.2) && uses.iter().all(|u| u.1 == kind)).then_some(kind)
    }

    /// Whether the document ties `word` to references of any kind.
    fn names(&self, word: &str) -> bool {
        self.kind_of(word, None).is_some()
    }

    /// The kind the other references of the document tie `word` to.
    fn kind_elsewhere(&self, word: &str, site: Span) -> Option<&str> {
        self.kind_of(word, Some(site))
    }
}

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
    let labels = report.analysis().facts.occurrences.iter().filter(|o| o.kind == OccKind::Label);
    let found: Vec<(Span, String, usize)> = labels
        .filter(|o| label_text(report.analysis(), &o.key).is_some_and(|n| n.is_empty()))
        .filter_map(|o| Some((report.site(o).0, o.key.clone(), *refs.get(o.key.as_str())?)))
        .collect();
    for (span, key, n) in found {
        let refs = if n == 1 { "its reference prints".to_string() } else { format!("its {n} references print") };
        let message = format!("`\\label{{{key}}}` records an empty number, so {refs} nothing");
        report.add(
            span,
            &key,
            message,
            Some("move the `\\label` after what numbers it (`\\caption`), or into a numbered display".into()),
        );
    }
}

/// The counter each label was set after, and the sections and chapters among them numbered after the body restyled
/// their numbers (`\\appendix`, the `appendices` environment).
pub(crate) struct LabelCounters<'a> {
    of: HashMap<&'a str, String>,
    restyled: HashSet<&'a str>,
}

impl<'a> std::ops::Deref for LabelCounters<'a> {
    type Target = HashMap<&'a str, String>;
    fn deref(&self) -> &Self::Target {
        &self.of
    }
}

impl<'a> LabelCounters<'a> {
    /// The counter is read off what `\label` wrote (scope-correct, unlike a counter register read later): cleveref's
    /// `\newlabel{k@cref}{{[section][1][]1}...}`, else hyperref's anchor `section.1` at the end of `\newlabel{k}`.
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
            let found = cref.get(label).map(|c| c.to_string());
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
            // No anchor names it (an older kernel's `\label`): the counter the run had stepped.
            let found = found
                .filter(|c| !c.is_empty())
                .or_else(|| stepped.get(label).filter(|c| counter(c)).map(|c| c.to_string()));
            if let Some(c) = found {
                of.insert(label, c);
            }
        }
        Self { of, restyled: last.into_iter().filter(|(_, restyled)| *restyled).map(|(key, _)| key).collect() }
    }

    /// Whether `label` (of counter `kind`) is a section or chapter numbered after the body restyled its numbers.
    fn appendix_unit(&self, kind: &str, label: &str) -> bool {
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
pub(crate) fn names_counter(analysis: &Analysis, cleveref: bool, counter: &str, word: &str) -> bool {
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

fn prefer_cleveref(report: &mut Report) {
    let analysis = report.analysis();
    let edits = report.edits();
    let cleveref = crate::linter::shared::loaded(analysis, "cleveref");
    let counters = report.index().label_counters();
    let all_counters: std::collections::BTreeSet<&str> =
        analysis.facts.defs.iter().filter_map(|d| analysis.interner.name(d.name).strip_prefix("c@")).collect();
    let mut found: Vec<Named> = Vec::new();
    for Site { span, path, line, at, end, label } in ref_sites(report) {
        // After a plural name, `, ` `and~` or `or~` carry the list on.
        let joined = found.last_mut().filter(|n| {
            let gap: String = line.get(n.end..at).unwrap_or_default().iter().collect();
            let bare: String = gap.chars().filter(|c| !matches!(c, ' ' | ',' | '~')).collect();
            let plural = n.word.to_lowercase().ends_with('s');
            let same = counters.get(label.as_str()) == counters.get(n.labels[0].as_str());
            n.file == span.file
                && n.line == span.line
                && n.end <= at
                && plural
                && same
                && (matches!(bare.as_str(), "and" | "or") || (bare.is_empty() && gap.contains(',')))
        });
        if let Some(last) = joined {
            last.end = end;
            last.labels.push(label);
            last.source = line[last.start..end].iter().collect();
            continue;
        }
        let Some((start, word)) = name_before(&line, at) else { continue };
        // Only a word naming what the label counts is a reference name. A label of unknown kind may be named for any counter.
        let named = match counters.get(label.as_str()) {
            // cleveref names an appendix unit `\appendixname`, so `\Cref` would change the word.
            Some(c) if counters.appendix_unit(c, &label) => false,
            Some(c) => names_counter(analysis, cleveref, c, &word),
            None => all_counters.iter().any(|c| names_counter(analysis, cleveref, c, &word)),
        };
        if !named {
            continue;
        }
        let source = line[start..end].iter().collect();
        found.push(Named { file: span.file, path, line: span.line, start, end, word, labels: vec![label], source });
    }
    for n in found {
        let at = Span { file: n.file, line: n.line, col: n.start as u32 + 1 };
        let labels = n.labels.join(",");
        let command = if n.word.chars().next().is_some_and(char::is_uppercase) { r"\Cref" } else { r"\cref" };
        // The fix changes nothing on the page only where cleveref sets
        // the very word written: `Fig.` stays when it would set `Figure`.
        let form = &command[1..];
        let tail = if n.labels.len() > 1 { "@plural" } else { "" };
        let same = counters.get(n.labels[0].as_str()).is_some_and(|c| {
            crate::linter::shared::macro_text(analysis, &format!("{form}@{c}@name{tail}")).is_some_and(|t| t == n.word)
        });
        if cleveref && !same {
            continue;
        }
        let call = format!("{command}{{{labels}}}");
        let start = Pos::new(n.line, n.start as u32 + 1);
        let replace = replace(n.path, start, Pos::new(n.line, n.end as u32 + 1), call.clone());
        // Loaded, it asks for nothing more.
        let mut fixed = edits.ensure_package("cleveref");
        fixed.iter_mut().for_each(|e| e.push(replace.clone()));
        let (name, message, load) = match cleveref {
            true => ("cleveref", format!("`{call}` prints `{}` itself", n.source), ""),
            false => (
                "load",
                format!("with cleveref, `{call}` prints `{}` itself", n.source),
                "load cleveref (after hyperref) and ",
            ),
        };
        let fix = Fix::new(format!("{load}write `{call}`"), Applicability::Unsafe, fixed);
        report.add_fix(at, name, message, fix);
    }
}

/// Kinds a bare number never says enough for: those with a name but not an equation (set in parentheses by convention),
/// an item or a footnote.
fn has_name(analysis: &Analysis, cleveref: bool, kind: &str) -> bool {
    use crate::linter::shared::macro_text;
    let quiet = matches!(kind, "equation" | "subequation" | "footnote" | "mpfootnote" | "page" | "line")
        || kind.starts_with("enum");
    !quiet
        && (SECTIONING.contains(&kind)
            || macro_text(analysis, &format!("{kind}name")).is_some()
            || (cleveref && macro_text(analysis, &format!("cref@{kind}@name")).is_some())
            || heads_its_name(analysis, kind))
}

/// Whether one document call defined environment `kind` with its number `\the<kind>`: a theorem-like kind, whose head
/// prints the name that call gave (`\newtheorem`, `\declaretheorem`), whatever the package keeps of it.
fn heads_its_name(analysis: &Analysis, kind: &str) -> bool {
    let (defs, name) = (&analysis.facts.defs, |s| analysis.interner.name(s));
    let the = format!("the{kind}");
    let mut envs = defs.iter().filter(|d| d.tag == "environment" && d.package.is_none() && name(d.name) == kind);
    envs.any(|e| defs.iter().any(|t| t.span == e.span && name(t.name) == the))
}

/// The document's own one-argument commands that refer to a label, by the meaning the run gave them last: `Some(kind)`
/// for one writing a kind's name before `\ref{#1}`, `None` for one handing it to `\cref`, `\Cref` or `\autoref`.
fn own_ref_commands(analysis: &Analysis, cleveref: bool, kinds: &[&str]) -> Vec<(String, Option<String>)> {
    use crate::engine::tex::{Catcode, Meaning, Tok, text_of};
    let mut names: Vec<crate::engine::tex::Sym> =
        analysis.facts.defs.iter().filter(|d| d.package.is_none()).map(|d| d.name).collect();
    names.sort_unstable_by_key(|n| n.0);
    names.dedup();
    let mut out = Vec::new();
    for sym in names {
        let Meaning::Macro(m) = analysis.env.meaning(sym) else { continue };
        let toks = &m.replacement_text;
        if m.arity() != 1 {
            continue;
        }
        let call = toks.windows(4).position(|w| {
            matches!(w[1].tok, Tok::Chr(_, Catcode::Begin))
                && matches!(w[2].tok, Tok::Param(1))
                && matches!(w[3].tok, Tok::Chr(_, Catcode::End))
                && matches!(w[0].tok, Tok::Cs(c) if matches!(analysis.interner.name(c), "ref" | "cref" | "Cref" | "autoref"))
        });
        let Some(k) = call else { continue };
        let Tok::Cs(c) = toks[k].tok else { continue };
        let kind = match analysis.interner.name(c) {
            "ref" => {
                let before = text_of(&toks[..k], &analysis.interner);
                let word = before.trim_end_matches([' ', '~', '\u{a0}']).rsplit([' ', '~']).next().unwrap_or_default();
                match kinds.iter().find(|c| names_counter(analysis, cleveref, c, word)) {
                    Some(c) => Some(c.to_string()),
                    None => continue,
                }
            }
            _ => None,
        };
        out.push((analysis.interner.name(sym).to_string(), kind));
    }
    out
}

/// Whether the text before column `at` ends a sentence, or the line holds
/// nothing before it and the line above ends one (or there is none).
fn sentence_starts(lines: (&[char], Option<&str>), at: usize) -> bool {
    let before: String = lines.0[..at].iter().collect();
    let before = before.trim_end_matches([' ', '~']);
    let last = match before.trim_start().is_empty() {
        true => lines.1.map_or(Some('.'), |l| l.trim_end().chars().last()),
        false => before.chars().last(),
    };
    last.is_none_or(|c| matches!(c, '.' | '!' | '?'))
}

/// The environments each label sits in: `\newtheorem{lemma}[theorem]{Lemma}` counts with `theorem`, so the label's
/// counter does not say `Lemma`, the environment does.
fn label_environments(analysis: &Analysis) -> HashMap<&str, Vec<String>> {
    let envs = crate::linter::shared::environments(analysis, |_| true);
    let mut out: HashMap<&str, Vec<String>> = HashMap::default();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Label) {
        let inside = envs.iter().filter(|(b, e, _)| {
            b.file == o.span.file
                && (b.line, b.col) < (o.span.line, o.span.col)
                && (o.span.line, o.span.col) < (e.line, e.col)
        });
        out.entry(o.key.as_str()).or_default().extend(inside.map(|(.., k)| k.trim_end_matches('*').to_lowercase()));
    }
    out
}

fn bare_reference(report: &mut Report) {
    use crate::linter::shared::loaded;
    let analysis = report.analysis();
    let edits = report.edits();
    let counters = report.index().label_counters();
    let label_envs = std::cell::LazyCell::new(|| label_environments(analysis));
    if counters.is_empty() {
        return;
    }
    let (cleveref, hyperref) = (loaded(analysis, "cleveref"), loaded(analysis, "hyperref"));
    let mut kinds: Vec<&str> = counters.values().map(String::as_str).chain(SECTIONING).collect();
    kinds.sort_unstable();
    kinds.dedup();
    let own = own_ref_commands(analysis, cleveref, &kinds);
    let mut last: Option<(Span, usize)> = None;
    let mut found = Vec::new();
    let sites = ref_sites(report);
    let learned = Learned::read(&sites, counters, analysis.settings.conventions.ties.learned);
    for site in sites {
        let previous = last.replace((site.span, site.end));
        let Some(kind) = counters.get(site.label.as_str()) else { continue };
        if !has_name(analysis, cleveref, kind) {
            continue;
        }
        // In a table the column's header names what its cells number.
        if report.text().in_alignment(site.span) {
            continue;
        }
        let before: String = site.line[..site.at].iter().collect();
        let before = before.trim_end_matches([' ', '~']);
        if before.ends_with('(') || before.ends_with("\\S") || before.ends_with('§') {
            continue;
        }
        // A name before it, right or wrong, is another rule's business, as is the environment the label sits in
        // (`Lemma~\ref` of a lemma that counts as a theorem).
        if site.name(&edits).is_some_and(|(_, _, w)| {
            let mut named = kinds.iter().copied().chain(["figure", "table"]);
            named.any(|c| counters.names(analysis, cleveref, c, &site.label, &w))
                || learned.names(&w)
                || label_envs.get(site.label.as_str()).is_some_and(|e| e.contains(&w.to_lowercase()))
        }) {
            continue;
        }
        // The next `\ref` of a list: `Sections~\ref{a} and~\ref{b}`, `\ref{a}--\ref{b}`.
        if let Some((span, end)) = previous
            && (span.file, span.line) == (site.span.file, site.span.line)
        {
            let gap: String = site.line[end..site.at].iter().filter(|c| !matches!(c, ' ' | '~' | ',')).collect();
            if matches!(gap.as_str(), "" | "and" | "or" | "to" | "-" | "--") {
                continue;
            }
        }
        let above = (site.span.line > 1).then(|| edits.text(site.span.file)).flatten();
        let above = above.as_ref().map(|(_, t)| t.line(site.span.line - 1).to_string());
        let upper = sentence_starts((&site.line, above.as_deref()), site.at);
        found.push((site, kind.clone(), upper));
    }
    for (site, kind, upper) in found {
        let key = &site.label;
        // What the document itself writes for this kind, as the run left it.
        let own_kind = own.iter().find(|(_, k)| k.as_deref() == Some(kind.as_str()));
        let own_any = own.iter().find(|(_, k)| k.is_none());
        let call = match (own_kind.or(own_any), cleveref, hyperref) {
            (Some((name, _)), ..) => Some(format!("\\{name}{{{key}}}")),
            (None, true, _) => Some(crate::linter::xref::cref_call(upper, key)),
            (None, false, true) => Some(format!("\\autoref{{{key}}}")),
            // Any other name would be text the author never wrote: only a hint then.
            _ => None,
        };
        let typed: String = site.line[site.at..site.end].iter().collect();
        let message = format!("`{typed}` sets only the number of a {kind}, not what it numbers");
        let Some(call) = call else {
            report.add(site.span, "bare", message, Some(format!("write the name of the {kind} before it")));
            continue;
        };
        let (from, to) = (site.place(site.at), site.place(site.end));
        let edit = replace(site.path, from, to, call.clone());
        let fix = Fix::new(format!("write `{call}`"), Applicability::Unsafe, Some(vec![edit]));
        report.add_fix(site.span, "bare", message, fix);
    }
}

/// The name a kind is called by on the page: its `\<kind>name` text, else cleveref's, else the counter's own name,
/// capitalized like `word`.
fn kind_name(analysis: &Analysis, cleveref: bool, kind: &str, word: &str) -> String {
    use crate::linter::shared::macro_text;
    let name = macro_text(analysis, &format!("{kind}name"))
        .or_else(|| cleveref.then(|| macro_text(analysis, &format!("Cref@{kind}@name"))).flatten())
        .unwrap_or_else(|| kind.to_string());
    let mut chars = name.chars();
    let first = chars.next().map(|c| match word.chars().next().is_some_and(char::is_uppercase) {
        true => c.to_uppercase().collect::<String>(),
        false => c.to_lowercase().collect(),
    });
    first.unwrap_or_default() + chars.as_str()
}

fn reference_name_mismatch(report: &mut Report) {
    use crate::linter::shared::{loaded, macro_text};
    let (analysis, edits) = (report.analysis(), report.edits());
    let counters = report.index().label_counters();
    let cleveref = loaded(analysis, "cleveref");
    let comparable: Vec<&str> = SECTIONING.iter().copied().chain(["figure", "table"]).collect();
    let rank = |c: &str| SECTIONING.iter().position(|s| *s == c);
    let appendix = macro_text(analysis, "appendixname");
    let mut found = Vec::new();
    let sites = ref_sites(report);
    let learned = Learned::read(&sites, counters, analysis.settings.conventions.ties.learned);
    for site in sites {
        let Some(kind) = counters.get(site.label.as_str()).filter(|k| comparable.contains(&k.as_str())) else {
            continue;
        };
        let Some((line, start, word)) = site.name(&edits) else { continue };
        if counters.names(analysis, cleveref, kind, &site.label, &word) {
            continue;
        }
        let appendix_word = appendix.as_deref().is_some_and(|a| crate::linter::xref::names(a, &word));
        let said = match appendix_word && matches!(kind.as_str(), "section" | "chapter") {
            true => Some("appendix"),
            false => comparable
                .iter()
                .copied()
                .find(|c| names_counter(analysis, cleveref, c, &word))
                .or_else(|| learned.kind_elsewhere(&word, site.span).filter(|k| comparable.contains(k))),
        };
        let from_counter = appendix_word || comparable.iter().any(|c| names_counter(analysis, cleveref, c, &word));
        let Some(said) = said else { continue };
        // A deeper unit may go by the general word: a subsection is a section.
        let general = matches!(said, "section" | "subsection") && rank(said) < rank(kind);
        // A learned word of the label's own kind says nothing against it.
        if general || (!from_counter && said == kind.as_str()) {
            continue;
        }
        found.push((site, (line, start), word, said, kind.clone(), from_counter));
    }
    for (site, (line, start), word, said, kind, names_it) in found {
        let right = kind_name(analysis, cleveref, &kind, &word);
        let a = if said.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
        let message = format!("`{word}` names {a} {said}, but `{}` labels a {kind}", site.label);
        let text = edits.text(site.span.file).map(|(_, t)| t.line(line).to_string()).unwrap_or_default();
        let col = |k: usize| crate::engine::source::columns(&text.chars().take(k).collect::<String>()) as u32 + 1;
        let (from, to) = (Pos::new(line, col(start)), Pos::new(line, col(start + word.chars().count())));
        let at = Span { line, col: from.col, ..site.span };
        let edit = replace(site.path, from, to, right.clone());
        // A word only learned from the document may be no name at all: report it, never rewrite it.
        if !names_it {
            report.add(at, "mismatch", message, None);
            continue;
        }
        let fix = Fix::new(format!("write `{right}`"), Applicability::Unsafe, Some(vec![edit]));
        report.add_fix(at, "mismatch", message, fix);
    }
}
