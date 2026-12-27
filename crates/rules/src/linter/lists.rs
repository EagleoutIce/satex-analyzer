//! Lists whose labels name their kind: counted labels (`1.`, `(b)`, `iii)`) mean an
//! `enumerate`, labels of words a `description`. Read from each list's source.

use crate::analysis::facts::Code;
use crate::engine::builtins::OccKind;
use crate::engine::tex::{Catcode, CatcodeTable, Meaning, Span, Tok, Token};
use crate::linter::fix::{Applicability, Edit, Fix, Pos, Scan, Text};
use crate::linter::text::View;
use crate::linter::{Category, Report, Rule, Severity};

pub static RULES: &[Rule] = &[
    Rule {
        code: Code::ItemizeNumbered,
        since: "0.2.1",
        category: Category::Style,
        severity: Severity::Info,
        summary: "numbered items in an itemize",
        explanation: "\
`\\item[1.]`, `\\item[2.]`, … in an `itemize` count by hand what `enumerate`
counts itself: an item added or moved leaves the numbers wrong, and
`\\label` cannot refer to them.  The fix turns the list into an `enumerate`
and drops the labels.  Labels of another shape (`(a)`, `iii)`) or a count
that does not start at 1 keep their look with
[enumitem](https://ctan.org/pkg/enumitem)'s `label` and `start` keys, and a
count that goes on from the list before with its `resume`.  A list that holds
another one needs a review: the inner list is then one level less deep and its
labels change.  A list of fewer
items than `lints.itemize-numbered.items` (2) is left alone.",
        references: &[],
        fixes: &[Applicability::Safe, Applicability::Unsafe],
        engines: &[],
        run: numbered,
    },
    Rule {
        code: Code::ItemizeDescribed,
        since: "0.2.1",
        category: Category::Style,
        severity: Severity::Info,
        summary: "labelled items in an itemize",
        explanation: "\
An `itemize` whose every `\\item[…]` names its item in words is a
`description`: that list sets each label in bold and hangs the text after
it, where `itemize` squeezes a long label into the space of a bullet.  A
label counts as words with at least `lints.itemize-described.letters` (4)
letters, set or not by a command, and no digit.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: described,
    },
    Rule {
        code: Code::CountMismatch,
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Info,
        summary: "list has another number of items than its lead-in says",
        explanation: "\
`There are four reasons:` before a list of three items: an item was added or
dropped, and the number in the sentence stayed.

The rule reads the words the run set before the colon that leads into a list, which
is any environment with `\\item`s.  They hold one number word of
`lints.count-mismatch.numbers`, with at most `lints.count-mismatch.words` (2)
words between it and the colon.  A word of `lints.count-mismatch.loose` beside
the number leaves the count open (`two of these:`, `at least two reasons:`) or
counts something else (`the two methods share:`, `step two:`).  Only a list
whose every item stands in its source and ran as often as the list is counted.

Fix by correcting the number, or the list.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: miscounted,
    },
];

/// One list as its source has it.
struct List {
    begin: Span,
    /// The environment name inside `\begin{…}` and `\end{…}`.
    names: [(Pos, Pos); 2],
    end: Pos,
    /// Each `\item`'s optional label: the source of `[…]`, where its brackets start and end.
    items: Vec<Option<(String, Pos, Pos)>>,
    /// The `[…]` after `\begin{…}`.
    options: Option<String>,
    /// Where each `\item` stands.
    places: Vec<Pos>,
    /// The other commands of the list's own level, and `\item` where one stands in a group.
    calls: Vec<String>,
}

/// Every list the run entered in a document file by an environment that `named` takes.
fn lists(report: &Report, named: impl Fn(&str) -> bool) -> Vec<(List, std::rc::Rc<Text>, String)> {
    let analysis = report.analysis();
    let (mut out, mut seen) = (Vec::new(), crate::fixed::HashSet::default());
    for o in &analysis.facts.occurrences {
        if o.kind != OccKind::BeginEnvironment || !o.certain || !named(&o.key) {
            continue;
        }
        let found = report.index().stands(o).find_map(|at| {
            let (path, text) = report.edits().text(at.file)?;
            Some((read(&text, report.text(), at)?, text, path))
        });
        // the text of a macro or a loop runs again
        out.extend(found.filter(|(list, ..)| seen.insert(list.begin)));
    }
    out
}

/// The list whose `\begin` stands at `begin`. Commands count as the run read them ([`View::read_as_lexed`]).
fn read(text: &Text, view: &View, begin: Span) -> Option<List> {
    let mut scan = Scan::at(text, Pos::new(begin.line, begin.col), CatcodeTable::latex())?;
    let head = scan.advance()?;
    (scan.name(&head)? == "begin").then_some(())?;
    let env = scan.group()?;
    let options = scan.optional().and_then(|g| Some(text.slice(g.inner_start, g.inner_end)?.to_string()));
    let (mut items, mut depth, mut nested) = (Vec::new(), 0usize, 0usize);
    let (mut places, mut calls) = (Vec::new(), Vec::new());
    while let Some(lexeme) = scan.advance() {
        // `\verb|\item{|`, `\item@x` under `\makeatletter`: no brace or command of the list's
        let name = matches!(lexeme.tok, Tok::Cs(_)).then(|| scan.name(&lexeme)).flatten();
        if matches!(lexeme.tok, Tok::Cs(_) | Tok::Chr(_, Catcode::Begin | Catcode::End))
            && !view.read_as_lexed(begin.file, lexeme.start, name)
        {
            continue;
        }
        match lexeme.tok {
            Tok::Chr(_, Catcode::Begin) => depth += 1,
            Tok::Chr(_, Catcode::End) if depth == 0 => return None,
            Tok::Chr(_, Catcode::End) => depth -= 1,
            Tok::Cs(_) if depth == 0 => match scan.name(&lexeme)? {
                "begin" => nested += 1,
                "end" if nested > 0 => nested -= 1,
                "end" => {
                    let close = scan.group()?;
                    let names = [(env.inner_start, env.inner_end), (close.inner_start, close.inner_end)];
                    return Some(List { begin, names, end: close.end, items, options, places, calls });
                }
                "item" if nested == 0 => {
                    places.push(lexeme.start);
                    let label = scan.optional();
                    items.push(
                        label.and_then(|g| Some((text.slice(g.inner_start, g.inner_end)?.to_string(), g.start, g.end))),
                    );
                }
                name if nested == 0 => calls.push(name.to_string()),
                _ => {}
            },
            Tok::Cs(_) if nested == 0 && scan.name(&lexeme) == Some("item") => calls.push("item".into()),
            _ => {}
        }
    }
    None
}

/// What a label shows, without command names, and where each shown character stands.
fn shown(label: &str) -> (Vec<char>, Vec<usize>) {
    let (mut chars, mut at, mut name) = (Vec::new(), Vec::new(), false);
    let mut iter = label.char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        if c == '\\' {
            // `\foo` is a name; `\%` and its kin show their character.
            name = iter.peek().is_some_and(|(_, n)| n.is_ascii_alphabetic());
            if !name && let Some((j, n)) = iter.next() {
                chars.push(n);
                at.push(j);
            }
            continue;
        }
        if name && c.is_ascii_alphabetic() {
            continue;
        }
        name = false;
        if !matches!(c, '{' | '}' | '$' | '~') {
            chars.push(c);
            at.push(i);
        }
    }
    (chars, at)
}

/// A counter's styles: enumitem's starred command and how a value reads.
const STYLES: [&str; 5] = ["arabic", "roman", "Roman", "alph", "Alph"];

fn value(style: &str, s: &str) -> Option<u32> {
    let roman = |s: &str| {
        let digit = |c| match c {
            'i' => Some(1),
            'v' => Some(5),
            'x' => Some(10),
            'l' => Some(50),
            'c' => Some(100),
            'd' => Some(500),
            'm' => Some(1000),
            _ => None,
        };
        let digits: Option<Vec<u32>> = s.chars().map(digit).collect();
        let digits = digits?;
        let n = digits.iter().enumerate().fold(0i64, |n, (k, &d)| {
            if digits.get(k + 1).is_some_and(|&next| next > d) { n - i64::from(d) } else { n + i64::from(d) }
        });
        // only the canonical spelling: `iiii` and `vx` are no numbers
        (n > 0 && crate::engine::exec::roman(n) == s).then_some(n as u32)
    };
    let alph = |s: &str| {
        let mut c = s.chars();
        let (first, rest) = (c.next()?, c.next());
        (rest.is_none() && first.is_ascii_lowercase()).then(|| first as u32 - 'a' as u32 + 1)
    };
    match style {
        "arabic" => s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse().ok()).flatten(),
        "roman" => roman(s),
        "Roman" => s.chars().all(|c| c.is_ascii_uppercase()).then(|| roman(&s.to_ascii_lowercase())).flatten(),
        "alph" => alph(s),
        _ => s.chars().all(|c| c.is_ascii_uppercase()).then(|| alph(&s.to_ascii_lowercase())).flatten(),
    }
}

/// Labels that count: the same text around a counter of one style, one up from the last.
/// Returns the enumitem label (`(\alph*)`) and the first value.
fn counted(labels: &[&str]) -> Option<(String, u32)> {
    let parts: Vec<_> = labels.iter().map(|l| (l, shown(l))).collect();
    STYLES.into_iter().find_map(|style| {
        let mut out: Option<(String, u32)> = None;
        for (k, (label, (chars, at))) in parts.iter().enumerate() {
            // the counter is the last run of letters and digits: `Step 7:` counts 7
            let hi = chars.len() - chars.iter().rev().position(char::is_ascii_alphanumeric)?;
            let lo = chars[..hi].iter().rposition(|c| !c.is_ascii_alphanumeric()).map_or(0, |p| p + 1);
            let n = value(style, &chars[lo..hi].iter().collect::<String>())?;
            let (start, end) = (at[lo], at[hi - 1] + chars[hi - 1].len_utf8());
            let shape = format!("{}\\{style}*{}", &label[..start], &label[end..]);
            match &out {
                None => out = Some((shape, n)),
                Some((s, first)) if *s == shape && n == first + k as u32 => {}
                _ => return None,
            }
        }
        out
    })
}

/// enumerate's own label at `depth` as the run left `\labelenumi` …
/// `\labelenumiv`, in enumitem's spelling: `\theenumi.` is `\arabic*.`.
fn default_label(analysis: &crate::analysis::machine::Analysis, depth: usize) -> Option<String> {
    let level = ["i", "ii", "iii", "iv"].get(depth)?;
    let text = |name: &str| match analysis.env.meaning(analysis.interner.lookup(name)?) {
        Meaning::Macro(m) if m.arity() == 0 => {
            Some(crate::engine::tex::detokenize(&m.replacement_text, &analysis.interner).replace(' ', ""))
        }
        _ => None,
    };
    let mut label = text(&format!("labelenum{level}"))?;
    let the = format!("\\theenum{level}");
    if label.contains(&the) {
        label = label.replace(&the, &text(&the[1..])?);
    }
    for style in STYLES {
        label = label.replace(&format!("\\@{style}\\c@enum{level}"), &format!("\\{style}*"));
    }
    Some(label)
}

/// The value an `enumerate`'s last item shows, when its options tell.
fn last(list: &List) -> Option<u32> {
    let options = list.options.as_deref().unwrap_or_default();
    let start = options.split(',').find_map(|kv| kv.split_once('=').filter(|(k, _)| k.trim() == "start"));
    let start = start.map_or(Some(1), |(_, v)| v.trim().parse().ok())?;
    (!options.contains("resume")).then(|| start + list.items.len() as u32 - 1)
}

fn numbered(report: &mut Report) {
    let least = report.analysis().settings.lints.itemize_numbered.items;
    let enumerates = lists(report, |name| name == "enumerate");
    for (list, text, path) in lists(report, |name| name == "itemize") {
        // an itemize whose keys set its labels is set up on purpose
        let set = list.options.as_deref().is_some_and(|keys| !keys.contains('=') || keys.contains("label"));
        let Some(labels) = labels(&list, least).filter(|_| !set) else { continue };
        let Some((shape, first)) = counted(&labels.iter().map(|(l, _, _)| l.as_str()).collect::<Vec<_>>()) else {
            continue;
        };
        let depth = |l: &List| enumerates.iter().filter(|(e, _, _)| inside(e, l)).count();
        let here = depth(&list);
        // the enumerate before at this depth that ends one short of `first`
        let resume = first > 1
            && (enumerates.iter().rev())
                .find(|(e, _, _)| e.begin.file == list.begin.file && pos(e.end) < key(list.begin) && depth(e) == here)
                .is_some_and(|(e, _, _)| last(e) == Some(first - 1));
        let mut keys = Vec::new();
        if default_label(report.analysis(), here).as_deref() != Some(shape.replace(' ', "").as_str()) {
            keys.push(format!("label={shape}"));
        }
        match (resume, first) {
            (true, _) => keys.push("resume".into()),
            (false, 1) => {}
            (false, n) => keys.push(format!("start={n}")),
        }
        let options = if keys.is_empty() { String::new() } else { format!("[{}]", keys.join(", ")) };
        let mut edits = rename(&list, &path, "enumerate");
        let close = Pos::new(list.names[0].1.line, list.names[0].1.col + 1);
        // behind the bracket of options already there
        let kept = list.options.as_ref().is_some_and(|_| !keys.is_empty());
        let (at, added) = match kept {
            true => (Pos::new(close.line, close.col + 1), format!("{}, ", keys.join(", "))),
            false => (close, options.clone()),
        };
        let apart = kept && !text.offset(close).is_some_and(|at| text.body()[at..].starts_with('['));
        edits.push(Edit { path: path.clone(), start: at, end: at, replacement: added });
        // `\item [x]` would take text in brackets for its label
        let mut bracketed = false;
        for (_, start, end) in &labels {
            let after = text.offset(*end).map_or("", |at| &text.body()[at..]);
            bracketed |= after.trim_start().starts_with('[');
            // one space behind `\item`, whatever stood behind the label: `\ignorespaces` skipped that
            let rest = after.trim_start_matches([' ', '\t']);
            let gap = if rest.is_empty() || rest.starts_with(['\n', '\r']) { "" } else { " " };
            let end = Pos::new(end.line, end.col + (after.len() - rest.len()) as u32);
            edits.push(Edit { path: path.clone(), start: *start, end, replacement: gap.into() });
        }
        let mut applicability = Applicability::Safe;
        let mut edits = (!apart).then_some(edits);
        // A list inside counts how deep it stands: its labels change with this one's kind.
        if bracketed || holds_list(report.analysis(), &list) {
            applicability = Applicability::Unsafe;
        }
        // keys without the package that reads them would not compile
        if !keys.is_empty() {
            applicability = Applicability::Unsafe;
            let load = report.edits().ensure_package("enumitem");
            edits = edits.zip(load).map(|(edits, load)| [edits, load].concat());
        }
        let how = if keys.is_empty() { String::new() } else { format!(" with enumitem's `{options}`") };
        let fix = Fix::new(format!("use `enumerate`{how} and drop the hand-written labels"), applicability, edits);
        report.add_fix(
            list.begin,
            "itemize",
            format!("this `itemize` counts its items by hand: use `enumerate`{how}"),
            fix,
        );
    }
}

fn described(report: &mut Report) {
    let settings = &report.analysis().settings.lints.itemize_described;
    let (least, letters) = (settings.items, settings.letters);
    for (list, _, path) in lists(report, |name| name == "itemize") {
        let Some(labels) = labels(&list, least) else { continue };
        let words = |l: &str| {
            let (chars, _) = shown(l);
            !chars.iter().any(char::is_ascii_digit) && chars.iter().filter(|c| c.is_alphabetic()).count() >= letters
        };
        if !labels.iter().all(|(l, _, _)| words(l)) {
            continue;
        }
        let fix = Fix::new(
            "use `description`, which sets each label in bold before its text",
            Applicability::Unsafe,
            Some(rename(&list, &path, "description")),
        );
        report.add_fix(
            list.begin,
            "itemize",
            "every item of this `itemize` is labelled with words: use `description`".into(),
            fix,
        );
    }
}

/// How many items `list` has, when the source shows them all: each `\item` ran as often as the `\begin`, no command
/// of the list and no environment of the document comes to another one, and no file is read into it.
fn items(report: &Report, list: &List, text: &Text) -> Option<usize> {
    let analysis = report.analysis();
    let runs = |at: Span| analysis.facts.expansions.iter().find(|e| e.span == at).map(|e| (e.count, e.cds.len()));
    let begin = runs(list.begin)?;
    let file = list.begin.file;
    let all = list.places.iter().all(|p| runs(Span::new(file, p.line, p.col)) == Some(begin));
    let within = |s: Span| s.file == file && key(list.begin) < key(s) && key(s) < pos(list.end);
    let reads = analysis.facts.loads.iter().any(|l| within(l.span));
    let item = |name: &str| {
        let Some(sym) = analysis.interner.lookup(name) else { return false };
        let meaning = analysis.env.meaning(sym);
        let body = meaning.as_macro().map(|m| &m.replacement_text[..]).unwrap_or_default();
        let is = |sym| analysis.interner.name(sym) == "item";
        is(sym) || crate::linter::shared::reaches(analysis, body, &mut |sym, _| is(sym).then_some(true))
    };
    let name = analysis.interner.lookup(text.slice(list.names[0].0, list.names[0].1)?.trim())?;
    // code of the document's own: what a package runs for its lists shows no item the source lacks
    let defs = analysis.facts.defs.iter().filter(|d| d.package.is_none());
    let made: crate::fixed::HashSet<_> = defs.map(|d| d.name).collect();
    // an environment of the document inside another one may add items of its own
    let nested = |body: &[Token]| {
        body.iter().enumerate().any(|(i, t)| {
            let begins = t.cs().is_some_and(|sym| analysis.interner.name(sym) == "begin");
            let named = body[i + 1..].iter().skip(1).map_while(|t| match t.tok {
                Tok::Chr(c, cat) if cat != Catcode::End => Some(c),
                _ => None,
            });
            begins && analysis.interner.lookup(&named.collect::<String>()).is_some_and(|sym| made.contains(&sym))
        })
    };
    let mut own = |sym, meaning: &Meaning| match analysis.interner.name(sym) {
        "item" => Some(true),
        _ if !made.contains(&sym) => Some(false),
        _ => meaning.as_macro().filter(|m| nested(&m.replacement_text)).map(|_| true),
    };
    let meaning = analysis.env.meaning(name);
    let hidden = meaning.as_macro().filter(|_| made.contains(&name)).is_some_and(|m| {
        nested(&m.replacement_text) || crate::linter::shared::reaches(analysis, &m.replacement_text, &mut own)
    });
    (all && !reads && !hidden && !list.calls.iter().any(|c| item(c))).then_some(list.places.len())
}

/// Where the last character that is no blank stands before `at`.
fn typed_before(text: &Text, at: Span) -> Option<(Span, char)> {
    let mut col = at.col as usize - 1;
    for line in (1..=at.line).rev() {
        let columns = text.columns(line);
        let end = if line == at.line { col.min(columns.len()) } else { columns.len() };
        if let Some(k) = columns[..end].iter().rposition(|c| !c.is_whitespace()) {
            return Some((Span { file: at.file, line, col: k as u32 + 1 }, columns[k]));
        }
        col = 0;
    }
    None
}

fn miscounted(report: &mut Report) {
    // bounds the words a lead-in is read back over
    const LEAD: usize = 200;
    let view = report.text();
    let settings = &report.analysis().settings.lints.count_mismatch;
    let loose = |w: &str| settings.loose.iter().any(|l| l == w);
    // `\item` makes an environment a list, whatever its name
    for (list, text, _) in lists(report, |name| name != "document") {
        let Some((colon, _)) = typed_before(&text, list.begin).filter(|(_, c)| *c == ':') else { continue };
        let Some(end) = view.at_span(colon).filter(|i| view.is_word_prose(*i)) else { continue };
        // the clause the colon ends, word by word, each with its first character
        let ends = |k: usize| view.char_at(k).is_some_and(|c| ".,;:!?()".contains(c)) || !view.is_text(k);
        let mut start = end;
        while start > 0 && end - start < LEAD && !view.starts_line(start) && !ends(start - 1) {
            start -= 1;
        }
        let mut words: Vec<(usize, String)> = Vec::new();
        for k in start..end {
            let Some(c) = view.char_at(k).filter(|c| c.is_alphanumeric() || matches!(c, '-' | '\'' | '’')) else {
                continue;
            };
            match words.last_mut().filter(|(at, w)| at + w.chars().count() == k) {
                Some((_, w)) => w.push(c),
                None => words.push((k, c.into())),
            }
        }
        let number = |w: &str| {
            let w = w.to_lowercase();
            settings.numbers.values().find_map(|all| Some((all, all.iter().position(|n| *n == w)? + 2)))
        };
        let mut counted = words.iter().enumerate().filter_map(|(k, (at, w))| Some((k, *at, w, number(w)?)));
        let (Some((k, at, word, (names, says))), None) = (counted.next(), counted.next()) else { continue };
        let near = [k.checked_sub(1), Some(k + 1)].into_iter().flatten().filter_map(|k| words.get(k));
        if words.len() - 1 - k > settings.words || near.into_iter().any(|(_, w)| loose(&w.to_lowercase())) {
            continue;
        }
        let Some(has) = items(report, &list, &text).filter(|has| *has != says && *has > 0) else { continue };
        let Some(span) = view.span(at).filter(|_| view.is_word_prose(at)) else { continue };
        let say = if has == 1 { "1 item".to_string() } else { format!("{has} items") };
        let message = format!("the text says `{word}`, and the list after it has {say}");
        // one item takes another grammar
        let right = has.checked_sub(2).and_then(|k| names.get(k)).map(|w| match word.starts_with(char::is_uppercase) {
            true => w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect(),
            false => w.clone(),
        });
        let range = at..at + word.chars().count();
        let (how, edits) = match right {
            Some(w) => {
                let edits = crate::linter::text::replace(&report.edits(), view, range, &w);
                (format!("write `{w}`, or correct the list"), edits)
            }
            None => ("correct the number or the list".to_string(), None),
        };
        report.add_fix(span, word, message, Fix::new(how, Applicability::Unsafe, edits));
    }
}

/// Every item's label, when each item has one and there are `least`.
fn labels(list: &List, least: usize) -> Option<Vec<(String, Pos, Pos)>> {
    (list.items.len() >= least.max(1)).then_some(())?;
    list.items.iter().cloned().collect()
}

/// The edits that name both ends of `list` `name`.
fn rename(list: &List, path: &str, name: &str) -> Vec<Edit> {
    list.names.iter().map(|&(start, end)| Edit { path: path.into(), start, end, replacement: name.into() }).collect()
}

/// Whether the run began another `itemize` or `enumerate` before the `\end` of `list`, in whatever file.
fn holds_list(analysis: &crate::analysis::machine::Analysis, list: &List) -> bool {
    let counts = |o: &&crate::analysis::facts::Occurrence| matches!(o.key.as_str(), "itemize" | "enumerate");
    let after = analysis.facts.occurrences.iter().skip_while(|o| o.span != list.begin).filter(counts).skip(1);
    let next = after.map(|o| o.kind).find(|k| matches!(k, OccKind::BeginEnvironment | OccKind::EndEnvironment));
    next == Some(OccKind::BeginEnvironment)
}

/// Whether `inner` stands inside `outer`.
fn inside(outer: &List, inner: &List) -> bool {
    outer.begin.file == inner.begin.file && key(outer.begin) < key(inner.begin) && pos(inner.end) < pos(outer.end)
}

fn key(span: Span) -> (u32, u32) {
    (span.line, span.col)
}

fn pos(p: Pos) -> (u32, u32) {
    (p.line, p.col)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each style counts, the text around the counter kept, formatting too.
    #[test]
    fn counted_labels_give_their_shape_and_start() {
        assert_eq!(counted(&["1.", "2.", "3."]), Some(("\\arabic*.".into(), 1)));
        assert_eq!(counted(&["(a)", "(b)"]), Some(("(\\alph*)".into(), 1)));
        assert_eq!(counted(&["iv)", "v)", "vi)"]), Some(("\\roman*)".into(), 4)));
        assert_eq!(counted(&["\\textbf{C.}", "\\textbf{D.}"]), Some(("\\textbf{\\Alph*.}".into(), 3)));
        assert_eq!(counted(&["Step 7:", "Step 8:"]), Some(("Step \\arabic*:".into(), 7)));
        // a gap, mixed shapes and words count nothing
        assert_eq!(counted(&["1.", "3."]), None);
        assert_eq!(counted(&["1.", "2)"]), None);
        assert_eq!(counted(&["Pro", "Con"]), None);
    }

    /// A roman label reads as `\romannumeral` writes it: `cd` is 400, so `cccc` counts nothing. A second
    /// spelling of the numerals had no `d` or `m`, and read every label from 400 up wrong.
    #[test]
    fn roman_labels_past_four_hundred_read_as_tex_writes_them() {
        assert_eq!(value("roman", "cdxcix"), Some(499));
        assert_eq!(value("roman", "mcm"), Some(1900));
        assert_eq!(value("roman", "cccc"), None);
    }

    #[test]
    fn a_label_shows_its_text_without_command_names() {
        let s = |l| shown(l).0.into_iter().collect::<String>();
        assert_eq!(s("\\textbf{Input:}"), "Input:");
        assert_eq!(s("$\\bullet$"), "");
        assert_eq!(s("50\\%"), "50%");
    }
}
