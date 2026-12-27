//! Code clones: blocks of the document's own source that repeat with only their values changed. Files are read
//! as TeX's mouth reads them: each run of letters and other characters is one value, and windows of normalized
//! tokens are hashed. Pairs sharing a window are extended, chained across small gaps, cut to balanced blocks and
//! grouped. Aligning a group's places gives the holes a macro takes as parameters.

use crate::analysis::facts::Code;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::{CatcodeTable, FileId, Span, Tok};
use crate::fixed::{HashMap, HashSet};
use crate::linter::fix::{Applicability, Edit, Fix, Pos, Scan, Text};
use crate::linter::verbatim::{self, Bodies};
use crate::linter::{Category, Report, Rule, Severity};
use crate::project::config::Clones;
pub use satex_reports::linter::clones::*;
use std::rc::Rc;

pub static RULES: &[Rule] = &[Rule {
    code: Code::Clones,
    since: "0.2.0",
    category: Category::Style,
    severity: Severity::Info,
    summary: "repeated block of source",
    explanation: "\
Two figures that differ only in the width, the file, the caption and the
label are one macro used twice. Copies drift apart when one is edited and
the other is not.

The rule reads the document's own files token by token, as TeX reads them,
with comments and spaces dropped. A run of letters and other characters is
a value. Blocks that match up to their values are clones, and so are blocks
that match after a few inserted or deleted tokens (`lints.clones.similarity`).
The finding stands at the first block and names the other places. Its
message lists each hole, the places where the blocks differ, with the values
there.

A clone shares at least `min_tokens` tokens, and its values take at most
`max_value_share` of it, so paragraphs and lists of items are no clones.
Library code is never read. Two of the document's macros with the same body
are reported too.

A clone is reported only when a macro saves text: the shared characters each
further place drops must exceed `parameter_cost` (12) per argument at every
call by `min_saved` (20).  Two places of a short line with three values are
no clone. Fifty characters with one short value are.  A clone needing more
than `max_parameters` (TeX allows 9) is not reported at all.

Fix by defining one macro with a parameter per hole and using it at every
place. It is unsafe: the macro's name is a guess.",
    references: &[],
    fixes: &[Applicability::Unsafe],
    engines: &[],
    run: clones,
}];

fn clones(report: &mut Report) {
    let analysis = report.analysis();
    let cfg = &analysis.settings.lints.clones;
    // a run still reading has not seen every place: it would name some, then others
    if !cfg.enabled || analysis.prefix() {
        return;
    }
    let sources = report.edits().sources;
    let main = analysis.main_path();
    let frozen = crate::linter::Frozen::new(&analysis.settings.project, &[crate::project::paths::dir_of(main)]);
    let bodies = verbatim::map(analysis, sources);
    let start = report.index().document_start();
    let mut lexer = Lexer::new(cfg);
    let mut texts = Texts::default();
    // A file that sets no text only defines (`stats.tex`, a script's output): its lines repeat by nature.
    let data_files = crate::linter::shared::definition_files(analysis, &report.edits());
    // TeX source is what a load read, whatever its name: `\openin` and graphics register files too
    let loads = analysis.facts.loads.iter().filter(|l| !matches!(l.kind, LoadKind::Lua | LoadKind::Font));
    let loaded: HashSet<FileId> = loads.filter_map(|l| l.file).collect();
    for file in verbatim::files(analysis, sources) {
        let path = analysis.file_name(file.id);
        let kind = analysis.files.get(file.id as usize).map(|f| f.kind);
        let package = matches!(kind, Some(LoadKind::Package | LoadKind::Class));
        if (!package && data_files.contains(&file.id))
            || crate::linter::written_by_run(path)
            || file.id != analysis.main_file && !loaded.contains(&file.id)
            || frozen.holds(std::path::Path::new(path))
        {
            continue;
        }
        let from = start.filter(|s| s.file == file.id).map(|s| Pos::new(s.line, s.col));
        let cats = report.edits().cats(file.id);
        lexer.file(file.id, &file.text, cats, &bodies, |p| !package && from.is_none_or(|f| p >= f));
        texts.insert(file.id, file.text);
    }
    let Lexer { names, out: units, .. } = lexer;
    let search = Search::new(&units, &names, cfg);
    let mut taken: HashSet<String> = HashSet::default();
    // a place no line of was run, set or stored (behind `\endinput`, in an arm never taken) is no copy
    let lines = |at: Span| (at.file, at.line);
    let mut run: HashSet<(FileId, u32)> = analysis.facts.expansions.iter().map(|e| lines(e.span)).collect();
    run.extend(analysis.facts.text.at.iter().map(|s| lines(s.span)));
    run.extend(report.index().bodies().iter().map(|at| lines(*at)));
    let live = |&(from, to): &(u32, u32)| {
        let (first, last) = (&units[from as usize], &units[to as usize - 1]);
        (first.start.line..=last.end.line).any(|line| run.contains(&(first.file, line)))
    };
    for mut group in search.groups(&texts) {
        let kept: Vec<bool> = group.places.iter().map(live).collect();
        for list in std::iter::once(&mut group.places).chain(&mut group.holes) {
            let mut kept = kept.iter();
            list.retain(|_| *kept.next().unwrap_or(&true));
        }
        if group.places.len() < 2 {
            continue;
        }
        finding(report, &search, &group, &texts, start, &mut taken);
    }
    same_bodies(report);
}

/// The clone groups of `source` read as one LaTeX file's body: each group's
/// places and holes, for tests and measurements without a run.
pub fn groups_in(source: &str, cfg: &Clones) -> Vec<(usize, usize)> {
    let text = Rc::new(Text::new(source.to_string()));
    let mut lexer = Lexer::new(cfg);
    lexer.file(0, &text, CatcodeTable::latex(), &Bodies::default(), |_| true);
    let search = Search::new(&lexer.out, &lexer.names, cfg);
    search.groups(&Texts::from_iter([(0, text)])).iter().map(|g| (g.places.len(), g.holes.len())).collect()
}

/// What a hole is the value of: the key before its `=`, else the nearest command before it.
fn label(search: &Search, at: u32, from: u32) -> String {
    let u = search.u;
    if at >= from + 2 && search.text(at - 1) == "=" && u[at as usize - 2].kind == Kind::Value {
        return format!("`{}`", search.text(at - 2));
    }
    // Back over whole groups and options, and out of the one the hole is in.
    let mut depth = 0;
    for i in (from..at).rev() {
        let unit = u[i as usize];
        match (unit.kind, search.text(i)) {
            (Kind::Close, _) | (Kind::Mark, "]") => depth += 1,
            (Kind::Open, _) | (Kind::Mark, "[") => depth = (depth - 1).max(0),
            (Kind::Cs, name) if depth == 0 => return format!("`{name}`"),
            _ => {}
        }
    }
    "a value".to_string()
}

fn finding(
    report: &mut Report,
    search: &Search,
    group: &Group,
    texts: &Texts,
    start: Option<Span>,
    taken: &mut HashSet<String>,
) {
    let u = search.u;
    let places = &group.places;
    let at = span(&u[places[0].0 as usize]);
    if !report.wanted(at) {
        return;
    }
    let slice = |(file, from, to): (FileId, Pos, Pos)| -> String {
        texts.get(&file).and_then(|t| t.slice(from, to)).unwrap_or_default().to_string()
    };
    let values: Vec<Vec<String>> = group
        .holes
        .iter()
        .map(|hole| {
            hole.iter().zip(places.iter()).map(|(&h, &p)| slice(region(search, p, h)).trim().to_string()).collect()
        })
        .collect();
    // characters of a value, so a hole's values fit one line of the message
    const SHOWN: usize = 25;
    let shown = |v: &str| match v.is_empty() {
        true => "nothing".to_string(),
        false => crate::util::elide(&v.replace('\n', " "), SHOWN),
    };
    // how many places and values the message lists: a block may repeat hundreds of times
    const LISTED: usize = 9;
    let listed = |mut all: Vec<String>, by: &str| {
        let more = all.len().saturating_sub(LISTED);
        all.truncate(LISTED);
        format!("{}{}", all.join(by), if more > 0 { format!(" and {more} more") } else { String::new() })
    };
    let described: Vec<String> = group
        .holes
        .iter()
        .zip(&values)
        .map(|(hole, vals)| {
            let vals = listed(vals.iter().map(|v| shown(v)).collect(), " / ");
            format!("{} ({vals})", label(search, hole[0].0, places[0].0))
        })
        .collect();
    let others = listed(places[1..].iter().map(|p| report.place(span(&u[p.0 as usize]))).collect(), ", ");
    let message = match described.len() {
        0 => format!("this block repeats unchanged at {others}"),
        n => format!(
            "this block repeats at {others} and differs only in {n} {}: {}",
            if n == 1 { "place" } else { "places" },
            described.join(", ")
        ),
    };
    let name = search.text(places[0].0).to_string();
    let related: Vec<Span> = places[1..].iter().map(|p| span(&u[p.0 as usize])).collect();
    let fix = macro_fix(report, search, group, &values, texts, start, taken);
    report.add_fix_related(at, &name, message, fix, &related);
}

/// The fix: one `\newcommand` with a parameter per hole, used at every place.
fn macro_fix(
    report: &Report,
    search: &Search,
    group: &Group,
    values: &[Vec<String>],
    texts: &Texts,
    start: Option<Span>,
    taken: &mut HashSet<String>,
) -> Fix {
    let u = search.u;
    let places = &group.places;
    let n = group.holes.len();
    // The macro's name, from the block's first environment or command.
    let analysis = report.analysis();
    let base: String = (places[0].0..places[0].1)
        .map(|i| search.text(i))
        .find(|t| t.starts_with('\\'))
        .map(|t| t.trim_start_matches("\\begin{").chars().filter(char::is_ascii_alphabetic).collect())
        .filter(|b: &String| !b.is_empty())
        .unwrap_or_else(|| "repeated".to_string());
    let free = |name: &String| {
        !taken.contains(name) && analysis.interner.lookup(name).is_none_or(|s| !analysis.env.is_defined(s))
    };
    let name = std::iter::once(format!("{base}block"))
        .chain(('b'..='z').map(|c| format!("{base}block{c}")))
        .find(free)
        .unwrap_or_else(|| format!("{base}blockzz"));
    taken.insert(name.clone());
    let advice = format!(
        "define `\\{name}` with {} and use it at all {} places",
        crate::util::plural(n, "parameter"),
        places.len()
    );
    let none = || Fix::new(advice.clone(), Applicability::Unsafe, None);
    let slice = |(file, from, to): (FileId, Pos, Pos)| -> Option<String> {
        texts.get(&file).and_then(|t| t.slice(from, to)).map(str::to_string)
    };
    // A `#` belongs to a definition, a comment would swallow the brace after a value.
    let commented = |text: &str| text.lines().any(|l| crate::engine::tex::comment_start(l).is_some());
    let param = (places[0].0..places[0].1).any(|i| u[i as usize].kind == Kind::Param);
    let holes_ok = group.holes.iter().all(|hole| {
        hole.iter().zip(places.iter()).all(|(&h, &p)| {
            !(h.0..h.1).any(|i| u[i as usize].kind == Kind::Param)
                && slice(region(search, p, h)).is_some_and(|t| !commented(&t))
        })
    });
    if param || !holes_ok {
        return none();
    }
    // The body: the first place with each hole a parameter.
    let t = places[0];
    let file = u[t.0 as usize].file;
    let mut body = String::new();
    let mut from = u[t.0 as usize].start;
    for (k, hole) in group.holes.iter().enumerate() {
        let (_, start, end) = region(search, t, hole[0]);
        let Some(before) = slice((file, from, start)) else { return none() };
        let Some(inside) = slice((file, start, end)) else { return none() };
        let lead = &inside[..inside.len() - inside.trim_start().len()];
        let trail = if inside.trim().is_empty() { "" } else { &inside[inside.trim_end().len()..] };
        body.push_str(&before);
        body.push_str(&format!("{lead}#{}{trail}", k + 1));
        from = end;
    }
    let Some(rest) = slice((file, from, u[t.1 as usize - 1].end)) else { return none() };
    body.push_str(&rest);
    let arity = if n == 0 { String::new() } else { format!("[{n}]") };
    let definition = format!("\\newcommand{{\\{name}}}{arity}{{{body}}}\n");
    // Before `\begin{document}` when every place is in the body, else before the first place.
    let edits_of = report.edits();
    let at_start = start.filter(|_| places.iter().all(|p| u[p.0 as usize].body));
    let (def_file, def_at) = match at_start {
        Some(s) => (s.file, Pos::new(s.line, 1)),
        None => (file, Pos::new(u[t.0 as usize].start.line, 1)),
    };
    let Some((def_path, _)) = edits_of.text(def_file) else { return none() };
    let mut edits = Vec::new();
    let mut defined = false;
    for (i, &p) in places.iter().enumerate() {
        let unit = u[p.0 as usize];
        let Some((path, _)) = edits_of.text(unit.file) else { return none() };
        let args: String = values.iter().map(|v| format!("{{{}}}", v[i])).collect();
        let mut replacement = format!("\\{name}{}", if n == 0 { "{}" } else { &args });
        if path == def_path && unit.start == def_at {
            replacement.insert_str(0, &definition);
            defined = true;
        }
        edits.push(Edit { path, start: unit.start, end: u[p.1 as usize - 1].end, replacement });
    }
    if !defined {
        edits.push(Edit { path: def_path, start: def_at, end: def_at, replacement: definition });
    }
    Fix::new(advice, Applicability::Unsafe, Some(edits))
}

/// Two of the document's macros with the same body: the later one is defined through the earlier.
fn same_bodies(report: &mut Report) {
    let analysis = report.analysis();
    let index = report.index();
    let mut seen: HashMap<String, (crate::engine::tex::Sym, Span)> = HashMap::default();
    let mut names: HashSet<crate::engine::tex::Sym> = HashSet::default();
    let mut found = Vec::new();
    // two values of a data file that happen to be equal are no copy
    let data_files = crate::linter::shared::definition_files(analysis, &report.edits());
    for def in &analysis.facts.defs {
        if def.tag != "macro"
            || !index.own_definition(def)
            || index.implements_sibling(def)
            || data_files.contains(&def.span.file)
            || !names.insert(def.name)
        {
            continue;
        }
        let Some(mac) = def.mac.as_ref().filter(|m| !m.replacement_text.is_empty()) else { continue };
        // Written with `\def` and its kin, or with `\newcommand`'s, whose body a fix can rewrite.
        let by = analysis.interner.name(def.by);
        let command = match analysis.env.meaning(def.by).prim() {
            // `\edef` stores a value: equal ones are no copy.
            Some(crate::engine::builtins::Primitive::Def { expand: false, .. }) => None,
            None if matches!(by, "newcommand" | "renewcommand" | "providecommand") => {
                report.edits().call_before(def.span, by)
            }
            _ => continue,
        };
        let toks: Vec<Tok> = mac.replacement_text.iter().map(|t| t.tok).collect();
        let key = format!("{:?}|{:?}|{}|{}|{}", mac.parameter_text, toks, mac.long, mac.protected, mac.outer);
        match seen.get(&key) {
            Some(&(first, at)) => found.push((def.span, def.name, first, at, mac.arity(), command)),
            None => drop(seen.insert(key, (def.name, def.span))),
        }
    }
    for (span, name, first, at, arity, command) in found {
        let (name, first) = (report.cs(name), report.cs(first));
        let call: String = std::iter::once(first.clone()).chain((1..=arity).map(|i| format!("{{#{i}}}"))).collect();
        let message = format!("`{name}` has the same body as `{first}`, defined at {}", report.place(at));
        let edits = command.and_then(|at| body_edit(&report.edits(), at, &call));
        let fix = Fix::new(format!("define `{name}` as `{call}`"), Applicability::Unsafe, edits);
        report.add_fix(span, &name, message, fix);
    }
}

/// The edit that makes the body of the `\newcommand` at `span` read `call`.
fn body_edit(edits: &crate::linter::fix::Edits, span: Span, call: &str) -> Option<Vec<Edit>> {
    let (path, text) = edits.text(span.file)?;
    let mut scan = Scan::at(&text, Pos::new(span.line, span.col), edits.cats(span.file))?;
    scan.advance()?;
    scan.star();
    scan.argument()?;
    scan.optional();
    if scan.optional().is_some() {
        return None;
    }
    let body = scan.group()?;
    Some(vec![Edit { path, start: body.inner_start, end: body.inner_end, replacement: call.to_string() }])
}
