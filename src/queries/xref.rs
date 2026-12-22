//! What a use in the document's text came down to, read off what the run recorded there: the occurrence it made
//! with the argument that spells its key ([`Occurrence::arg`]), the characters it set, and the commands its own
//! commands call. A wrapper is then what it does, and no caller reads the source for a command's name.

use crate::analysis::facts::Occurrence;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::tex::{Catcode, Meaning, Span, Sym, Tok};
use crate::fixed::{HashMap, HashSet};

/// The groups of a label's record `\r@key`, read from the `.aux` line the run wrote: the number, the page, and
/// what a package adds (hyperref: the title, the anchor). Each with its tokens' places.
fn record(analysis: &Analysis, key: &str) -> Vec<(String, Vec<Span>)> {
    let sym = analysis.interner.lookup(&format!("r@{key}"));
    let Some(Meaning::Macro(m)) = sym.map(|sym| analysis.env.meaning(sym)) else { return Vec::new() };
    let (mut fields, mut depth, mut from) = (Vec::new(), 0, 0);
    for (i, t) in m.replacement_text.iter().enumerate() {
        match t.tok {
            Tok::Chr(_, Catcode::Begin) => {
                depth += 1;
                from = if depth == 1 { i + 1 } else { from };
            }
            Tok::Chr(_, Catcode::End) => {
                depth -= 1;
                if depth == 0 {
                    let group = &m.replacement_text[from..i];
                    let text = crate::engine::tex::label_text_of(group, &analysis.interner);
                    fields.push((text, group.iter().map(|t| t.span).collect()));
                }
            }
            _ => {}
        }
    }
    fields
}

/// What `\ref{key}` prints: the first group of the label's record.
pub(crate) fn label_text(analysis: &Analysis, key: &str) -> Option<String> {
    record(analysis, key).into_iter().next().map(|f| f.0)
}

/// What each reference set of its label's record, by where the reference stands: the group (0 the number, 1 the
/// page), and whether it set that alone, with no text of a command's around it. Read off the typeset characters:
/// each stands where its token was read, and a record's tokens stand in its `.aux` line. A reference that set
/// nothing of the record (an empty number) has no entry, nor has one whose characters no rule below assigns.
pub(crate) fn records_set(analysis: &Analysis) -> HashMap<Span, (usize, bool)> {
    let text = &analysis.facts.text;
    let place = |s: Span| (s.line, s.col);
    let call = |o: &Occurrence| o.call.map_or(o.span, |c| c.1);
    let mut refs: HashMap<&str, Vec<&Occurrence>> = HashMap::default();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Ref) {
        refs.entry(o.key.as_str()).or_default().push(o);
    }
    // Where each record's tokens stand in its line, whatever the file: a served stretch names the `.aux` file
    // of the run that stored it. The characters must then spell the group too.
    let mut tokens: HashMap<(u32, u32), Vec<(&str, usize)>> = HashMap::default();
    let mut groups: HashMap<(&str, usize), String> = HashMap::default();
    for &key in refs.keys() {
        for (n, (group, spans)) in record(analysis, key).into_iter().enumerate() {
            spans.into_iter().for_each(|span| tokens.entry(place(span)).or_default().push((key, n)));
            groups.insert((key, n), group);
        }
    }
    // The call of a reference to `key` read last before `site`.
    let last = |key: &str, site: Span| {
        let before = refs[key].iter().map(|o| call(o)).filter(|c| c.file == site.file && place(*c) < place(site));
        before.max_by_key(|c| place(*c))
    };
    let of = |j: usize| tokens.get(&place(text.at[j].span)).filter(|_| !analysis.project_file(text.at[j].span.file));
    // The runs of characters set from one group of one record at one place of the file.
    let mut runs: HashMap<(&str, Span), Vec<(usize, bool)>> = HashMap::default();
    let chars: Vec<char> = text.chars.chars().collect();
    let n = text.at.len().min(text.site.len()).min(chars.len());
    let mut i = 0;
    while i < n {
        let site = text.site[i];
        let read = of(i).into_iter().flatten().filter_map(|&(key, group)| Some((last(key, site)?, key, group)));
        let Some((from, key, group)) = read.max_by_key(|r| place(r.0)) else {
            i += 1;
            continue;
        };
        let same = |j: usize| text.site[j] == site && of(j).is_some_and(|t| t.contains(&(key, group)));
        let end = (i..n).find(|&j| !same(j)).unwrap_or(n);
        if groups[&(key, group)].contains(chars[i..end].iter().collect::<String>().trim()) {
            let typed = |j: usize| {
                let at = text.at[j].span;
                text.site[j] != site || at.file == site.file && place(from) <= place(at) && place(at) < place(site)
            };
            // The nearest characters around it that are no space: text the file does not hold between the call
            // and where it had read to is a command's own.
            let ink = |j: &usize| !chars[*j].is_whitespace();
            let around = [(0..i).rev().find(ink), (end..n).find(ink)];
            runs.entry((key, from)).or_default().push((group, around.into_iter().flatten().all(typed)));
        }
        i = end;
    }
    let mut out = HashMap::default();
    for ((key, from), runs) in runs {
        let mut made: Vec<Span> = refs[key].iter().filter(|o| call(o) == from).map(|o| o.span).collect();
        made.sort_by_key(|s| place(*s));
        made.dedup();
        // One run per reference, in order. Else (a loop set them again) what all runs agree on.
        match runs.len() == made.len() {
            true => out.extend(made.into_iter().zip(runs)),
            false if runs.iter().all(|r| *r == runs[0]) => out.extend(made.into_iter().map(|s| (s, runs[0]))),
            false => {}
        }
    }
    out
}

/// A reference by number in the document's own text: where its call stands, its label, and the delimiter closing
/// the argument that spells the label.
pub(crate) struct NumberRef<'a> {
    pub span: Span,
    pub label: &'a str,
    pub close: Span,
}

/// Every reference of the document's files that sets its label's number and nothing of its own around it, once
/// per place, in order: `\ref`, its starred form, and a command of the document that comes down to it. Where
/// the run kept no characters to tell (a stretch served from a cache), [`Kin`] of `conventions.ties.bare` is one.
pub(crate) fn number_refs(analysis: &Analysis) -> Vec<NumberRef<'_>> {
    let set = records_set(analysis);
    let bare = Kin::of(analysis, &analysis.settings.conventions.ties.bare);
    let alone = |o: &Occurrence| match set.get(&o.span) {
        Some(set) => *set == (0, true),
        None => o.call.is_some_and(|c| bare.has(analysis, c.0)),
    };
    let mut refs: Vec<NumberRef> = (analysis.facts.occurrences.iter())
        .filter(|o| o.kind == OccKind::Ref && analysis.project_file(o.span.file))
        .filter(|o| alone(o))
        .filter_map(|o| Some(NumberRef { span: o.span, label: &o.key, close: o.arg?.1 }))
        .collect();
    refs.sort_by_key(|r| (r.span.file, r.span.line, r.span.col));
    refs.dedup_by_key(|r| r.span);
    refs
}

/// The commands that are one of `listed` (spelled with their backslash), mean the same as one, or are the
/// document's own and come down to one through its own commands.
pub(crate) struct Kin {
    names: HashSet<Sym>,
    means: Vec<Meaning>,
}

impl Kin {
    pub(crate) fn of(analysis: &Analysis, listed: &[String]) -> Kin {
        let named = listed.iter().filter_map(|n| analysis.interner.lookup(n.trim_start_matches('\\')));
        let mut kin = Kin { names: named.collect(), means: Vec::new() };
        // A copy of a listed macro. A name left as `\relax` by a test for it is no command.
        kin.means = kin.names.iter().map(|s| analysis.env.meaning(*s)).filter(|m| m.as_macro().is_some()).collect();
        let mut callers: HashMap<Sym, Vec<Sym>> = HashMap::default();
        for (from, to) in analysis.calls.edges() {
            callers.entry(to).or_default().push(from);
        }
        let mut todo: Vec<Sym> = callers.keys().copied().filter(|s| kin.has(analysis, *s)).collect();
        // Through the document's own commands only: a package's command names many it never runs.
        let defs = analysis.facts.defs.iter().filter(|d| analysis.project_file(d.span.file));
        let own: HashSet<Sym> = defs.map(|d| d.name).collect();
        while let Some(sym) = todo.pop() {
            let callers = callers.get(&sym).into_iter().flatten();
            todo.extend(callers.filter(|c| own.contains(*c) && kin.names.insert(**c)));
        }
        kin
    }

    pub(crate) fn has(&self, analysis: &Analysis, sym: Sym) -> bool {
        self.names.contains(&sym) || self.means.contains(&analysis.env.meaning(sym))
    }
}
