//! What a use in the document's text came down to, read off what the run recorded there: the occurrence it made
//! with the argument that spells its key ([`Occurrence::arg`]), the characters it set, and the commands its own
//! commands call. A wrapper is then what it does, and no caller reads the source for a command's name.

use crate::analysis::facts::Occurrence;
use crate::analysis::machine::{Analysis, RunFiles};
use crate::engine::builtins::OccKind;
use crate::engine::tex::{Catcode, Meaning, Span, Sym, Tok};
use crate::fixed::{HashMap, HashSet};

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

pub fn label_text(analysis: &Analysis, key: &str) -> Option<String> {
    record(analysis, key).into_iter().next().map(|f| f.0)
}

pub(crate) fn records_set(analysis: &Analysis) -> HashMap<Span, (usize, bool)> {
    analysis.timings.made("records set");
    let text = &analysis.facts.text;
    let place = |s: Span| (s.line, s.col);
    let call = |o: &Occurrence| o.call.map_or(o.span, |c| c.1);
    let mut refs: HashMap<&str, Vec<&Occurrence>> = HashMap::default();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Ref) {
        refs.entry(o.key.as_str()).or_default().push(o);
    }
    // A served stretch names the `.aux` of the run that stored it, so the characters must spell the group too.
    let mut tokens: HashMap<(u32, u32), Vec<(&str, usize)>> = HashMap::default();
    let mut groups: HashMap<(&str, usize), String> = HashMap::default();
    for &key in refs.keys() {
        for (n, (group, spans)) in record(analysis, key).into_iter().enumerate() {
            spans.into_iter().for_each(|span| tokens.entry(place(span)).or_default().push((key, n)));
            groups.insert((key, n), group);
        }
    }
    let last = |key: &str, site: Span| {
        let before = refs[key].iter().map(|o| call(o)).filter(|c| c.file == site.file && place(*c) < place(site));
        before.max_by_key(|c| place(*c))
    };
    let of = |j: usize| tokens.get(&place(text.at[j].span)).filter(|_| !analysis.project_file(text.at[j].span.file));
    let mut runs: HashMap<(&str, Span), Vec<(usize, bool)>> = HashMap::default();
    let chars: Vec<char> = text.chars.chars().collect();
    let lines = text.line_starts();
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
            let ink = |j: &usize| !chars[*j].is_whitespace();
            let around = [(0..i).rev().find(ink), (end..n).find(ink)];
            let on_line =
                |j: &usize| lines.partition_point(|l| *l as usize <= *j) == lines.partition_point(|l| *l as usize <= i);
            let size = |j: usize| analysis.font_states.get(text.at[j].font_state as usize)?.size.parse::<f32>().ok();
            let mark = around[0].filter(on_line).and_then(|j| Some(size(i)? < size(j)?)).unwrap_or(false);
            runs.entry((key, from)).or_default().push((group, !mark && around.into_iter().flatten().all(typed)));
        }
        i = end;
    }
    let mut out = HashMap::default();
    for ((key, from), runs) in runs {
        let mut made: Vec<Span> = refs[key].iter().filter(|o| call(o) == from).map(|o| o.span).collect();
        made.sort_by_key(|s| place(*s));
        made.dedup();
        match runs.len() == made.len() {
            true => out.extend(made.into_iter().zip(runs)),
            false if runs.iter().all(|r| *r == runs[0]) => out.extend(made.into_iter().map(|s| (s, runs[0]))),
            false => {}
        }
    }
    out
}

pub struct NumberRef<'a> {
    pub span: Span,
    pub label: &'a str,
    pub close: Span,
}

pub fn number_refs<'a>(analysis: &'a Analysis, set: &HashMap<Span, (usize, bool)>, bare: &Kin) -> Vec<NumberRef<'a>> {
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

pub struct Kin {
    names: HashSet<Sym>,
    means: Vec<Meaning>,
}

impl Kin {
    pub(crate) fn of(analysis: &Analysis, listed: &[String]) -> Kin {
        analysis.timings.made("kin");
        let named = listed.iter().filter_map(|n| analysis.interner.lookup(n.trim_start_matches('\\')));
        let mut kin = Kin { names: named.collect(), means: Vec::new() };
        kin.means = kin.names.iter().map(|s| analysis.env.meaning(*s)).filter(|m| m.as_macro().is_some()).collect();
        let mut callers: HashMap<Sym, Vec<Sym>> = HashMap::default();
        for (from, to) in analysis.calls.edges() {
            callers.entry(to).or_default().push(from);
        }
        let mut todo: Vec<Sym> = callers.keys().copied().filter(|s| kin.has(analysis, *s)).collect();
        let defs = analysis.facts.defs.iter().filter(|d| analysis.project_file(d.span.file));
        let own: HashSet<Sym> = defs.map(|d| d.name).collect();
        while let Some(sym) = todo.pop() {
            let callers = callers.get(&sym).into_iter().flatten();
            todo.extend(callers.filter(|c| own.contains(*c) && kin.names.insert(**c)));
        }
        kin
    }

    pub fn has(&self, analysis: &Analysis, sym: Sym) -> bool {
        // A meaning is read where it stands, not copied: this is asked of every command that is called.
        self.names.contains(&sym) || analysis.env.read_meaning(sym).is_some_and(|b| self.means.contains(&b.meaning))
    }
}

pub struct Unsettled {
    pub span: Span,
    pub reads: String,
    pub values: Vec<String>,
}

impl Unsettled {
    pub fn message(&self) -> String {
        let (last, rest) = self.values.split_last().expect("a cycle has two values");
        format!("the build never settles: `{}` alternates between {} and {last}", self.reads, rest.join(", "))
    }
}

/// The references of a build that never settles. A run that writes the very files an earlier run
/// wrote, with other files between, starts a cycle: a run is a function of the files it reads, so
/// the next runs repeat the ones after that earlier run for ever. Every reader of a key whose line
/// differs round the cycle, with the values the line takes. Only runs that wrote known text count.
pub fn unsettled(analysis: &Analysis) -> Vec<Unsettled> {
    use crate::engine::tex::written_join;
    let runs = &analysis.written_runs;
    let known = |r: &[(String, Option<String>)]| {
        r.iter().all(|(_, t)| t.as_ref().is_some_and(|t| !t.chars().any(written_join)))
    };
    let cycle = (2..runs.len()).find_map(|r| {
        let from = (0..r - 1).rev().take_while(|&k| known(&runs[k])).find(|&k| runs[k] == runs[r])?;
        (known(&runs[r]) && runs[r - 1] != runs[r] && (from..r).all(|k| known(&runs[k]))).then_some(&runs[from..r])
    });
    let Some(cycle) = cycle else { return Vec::new() };
    let mut turns: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in cycle.iter().flat_map(|run| run.iter().filter_map(|(_, t)| t.as_deref())).flat_map(str::lines) {
        let key = crate::analysis::machine::line_key(line);
        match turns.iter_mut().find(|t| t.0 == key) {
            Some(t) if !t.1.contains(&line) => t.1.push(line),
            Some(_) => {}
            None => turns.push((key, vec![line])),
        }
    }
    let start = crate::linter::shared::document_start(analysis);
    let mut out = Vec::new();
    let holds = |run: &RunFiles, key: &str| {
        let lines = run.iter().filter_map(|(_, t)| t.as_deref()).flat_map(str::lines);
        lines.map(crate::analysis::machine::line_key).any(|k| k == key)
    };
    for (key, lines) in turns {
        let always = cycle.iter().all(|run| holds(run, key));
        if always && lines.len() == 1 {
            continue;
        }
        let mut values = if lines.len() > 1 { differing(&lines) } else { vec!["defined".to_string()] };
        // Where the build starts into the cycle depends on the files left to it, so the order says nothing.
        values.sort_by_key(|v| (v.parse::<i64>().ok(), v.clone()));
        values.extend((!always).then(|| "undefined".to_string()));
        let reads = analysis.facts.occurrences.iter().filter(|o| {
            matches!(o.kind, OccKind::Ref | OccKind::KeyUse | OccKind::Cite) && key.contains(&format!("{{{}}}", o.key))
        });
        for o in reads.filter(|o| crate::queries::query::origin(analysis, o.span.file) == "document") {
            let hook = o.expanded.filter(|at| start == Some(o.span) && analysis.project_file(at.file));
            let run = |at: Span| analysis.facts.expansions.iter().find(|x| x.span == at).map(|x| x.name);
            let (span, by) = hook.map_or((o.span, o.call.map(|c| c.0)), |at| (at, run(at)));
            let reads = format!("\\{}{{{}}}", by.map_or("", |s| analysis.interner.name(s)), o.key);
            if !out.iter().any(|u: &Unsettled| u.span == span) {
                out.push(Unsettled { span, reads, values: values.clone() });
            }
        }
    }
    out
}

fn differing(lines: &[&str]) -> Vec<String> {
    let chars: Vec<Vec<char>> = lines.iter().map(|l| l.chars().collect()).collect();
    let short = chars.iter().map(Vec::len).min().unwrap_or(0);
    let same = |f: &dyn Fn(&Vec<char>, usize) -> char| {
        (0..short).take_while(|&i| chars.iter().all(|c| f(c, i) == f(&chars[0], i))).count()
    };
    let (mut head, mut tail) = (same(&|c, i| c[i]), same(&|c, i| c[c.len() - 1 - i]));
    let word = |c: char| c.is_alphanumeric();
    while head > 0 && word(chars[0][head - 1]) {
        head -= 1;
    }
    while tail > 0 && word(chars[0][chars[0].len() - tail]) {
        tail -= 1;
    }
    let tail = tail.min(short - head);
    chars.iter().map(|c| c[head..c.len() - tail].iter().collect()).collect()
}
