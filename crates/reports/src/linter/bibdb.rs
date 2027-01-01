//! The `.bib` databases a document loads, read as the bibliography tool reads them: which
//! calls load which file (twice is a slip), the entries and `@string`s each holds, and what
//! is wrong with them against the style's data model. The bibliography manager shows the
//! same findings as badges.

use crate::analysis::machine::Analysis;
use crate::engine::builtins::{LoadKind, OccKind};
use crate::engine::tex::{Span, written_join};
use crate::fixed::HashMap;
use crate::linter::Place;
use crate::linter::fix::{Edit, Pos, Sources, Text};
use crate::plugins::bib::{self, DATASOURCE, Entry, bibtex_file, convert, model::Model};
use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;

pub const LOADERS: [&str; 4] = ["bibliography", "addbibresource", "addglobalbib", "addsectionbib"];

pub struct Load {
    pub span: Span,
    pub name: String,
    pub path: Option<String>,
    pub biber: bool,
    pub spelled: Option<Spelled>,
}

#[derive(Clone)]
pub struct Spelled {
    pub file: String,
    pub call: (usize, usize),
    pub item: (usize, usize),
    pub names: usize,
}

impl Load {
    pub fn missing(&self) -> bool {
        let open = |c: char| written_join(c) || matches!(c, '\\' | '#' | '*' | '?');
        self.path.is_none() && !self.name.contains(open) && !self.name.contains("://")
    }
}

pub struct Constant {
    pub name: String,
    pub value: String,
    pub line: u32,
}

pub struct Db {
    pub path: String,
    pub load: String,
    pub at: Span,
    pub text: Rc<Text>,
    pub part: Range<usize>,
    pub own: bool,
    pub entries: Vec<Entry>,
    pub constants: Vec<Constant>,
}

pub struct Bib {
    pub loads: Vec<Load>,
    pub dbs: Vec<Db>,
    pub model: Model,
    pub cited: BTreeSet<String>,
    pub all: bool,
}

/// The `.bbl` satex writes: its path, and from which line on its text comes from which field of a database.
pub type Made = (std::path::PathBuf, Vec<(u32, Option<Place>)>);

impl Bib {
    pub fn of(analysis: &Analysis, sources: &Sources) -> Bib {
        let (loads, dbs) = databases(analysis, sources);
        let main = analysis.file_name(analysis.main_file).to_string();
        let model = if dbs.is_empty() { Model::default() } else { bib::model::of(analysis, &main) };
        let (keys, all) = cited(analysis, sources);
        let cited = keys.into_iter().map(|k| model.key(k)).collect();
        Bib { loads, dbs, model, cited, all }
    }

    pub fn made(&self, analysis: &Analysis) -> Option<Made> {
        let (path, text) = crate::analysis::machine::Machine::made_bbl(analysis)?;
        let entries = self.dbs.iter().flat_map(|db| db.entries.iter().map(move |e| (db, e)));
        let mut by_key: HashMap<String, (&Db, &Entry)> = HashMap::default();
        for (db, e) in entries {
            self.model.names(e).for_each(|k| _ = by_key.entry(self.model.key(k)).or_insert((db, e)));
        }
        let lines: Vec<&str> = text.lines().map(str::trim_start).collect();
        let named = |line: &str, by: &[&str]| {
            by.iter().find_map(|cs| Some(line.strip_prefix(cs)?.split_once('}')?.0.to_string()))
        };
        let begins = |l: &str| l.starts_with("\\entry{") || l.starts_with("\\bibitem");
        let mut fields = Vec::new();
        let mut entry = None;
        for (i, line) in lines.iter().enumerate() {
            let field = if begins(line) {
                // the key ends the first line that ends in a group: a label may take lines of its own
                let own = lines[i..].iter().enumerate().take_while(|(k, l)| *k == 0 || !begins(l)).map(|(_, l)| l);
                let last = |l: &&str| Some(l.strip_suffix('}')?.rsplit_once('{')?.1.to_string());
                let key = named(line, &["\\entry{"]).or_else(|| own.into_iter().find_map(last));
                entry = key.and_then(|k| by_key.get(&self.model.key(&k)).copied());
                None
            } else {
                let field = named(line, &["\\field{", "\\verb{", "\\list{", "\\name{"]);
                if field.is_none() {
                    continue;
                }
                field
            };
            let place = entry.map(|(db, e)| {
                let pos = db.text.pos(self.field_start(e, field.as_deref()));
                Place::new(&db.path, pos.line, pos.col)
            });
            fields.push((i as u32 + 1, place));
        }
        Some((path, fields))
    }

    /// Where the field that biblatex calls `field` stands in `e`, else the entry.
    fn field_start(&self, e: &Entry, field: Option<&str>) -> usize {
        let same = |name: &str| {
            field.is_some_and(|f| {
                f == name || self.model.read_as(name) == f || matches!((name, f), ("journal", "journaltitle"))
            })
        };
        e.fields.iter().zip(&e.at).find(|((name, _), _)| same(name)).map_or(e.span.0, |(_, at)| at.0)
    }

    /// A faulty entry declares its key too.
    pub fn declares(&self, key: &str) -> bool {
        entry(&self.dbs, &self.model, key).is_some()
    }

    pub fn cites(&self, e: &Entry) -> bool {
        self.all || self.model.names(e).any(|k| self.cited.contains(&self.model.key(k)))
    }

    pub fn unread(&self) -> impl Iterator<Item = &Load> {
        self.loads.iter().filter(move |l| !self.dbs.iter().any(|d| Some(&d.load) == l.path.as_ref()))
    }

    /// A faulty entry whose break swallowed a later entry's `@`: the reader lost what follows, so a
    /// key missing here may sit there. BibTeX and biber skip a broken entry to the next `@` and read on,
    /// so a fault that swallows no `@` leaves the file read whole.
    pub fn lost(&self) -> Option<&str> {
        self.dbs.iter().find_map(|d| {
            let body = d.text.body();
            let eaten =
                |e: &Entry| e.fault.is_some() && body.get(e.span.0 + 1..e.span.1).is_some_and(|s| s.contains("\n@"));
            d.entries.iter().any(eaten).then_some(d.path.as_str())
        })
    }
}

pub fn entry<'a>(dbs: &'a [Db], model: &Model, key: &str) -> Option<&'a Entry> {
    let key = model.key(key);
    let same = |e: &&Entry| model.names(e).any(|k| k.len() == key.len() && model.key(k) == key);
    dbs.iter().flat_map(|d| &d.entries).find(same)
}

pub fn databases(analysis: &Analysis, sources: &Sources) -> (Vec<Load>, Vec<Db>) {
    let mut calls = calls(analysis, sources);
    let display = |p: std::path::PathBuf| p.display().to_string();
    let same = |a: &str, b: &str| bibtex_file(a, "bib") == bibtex_file(b, "bib");
    let mut loads: Vec<Load> = Vec::new();
    let named = bib::named(analysis);
    for o in &named {
        let path = bib::resolve(analysis, &o.key, o.detail.as_deref()).map(display);
        if o.detail.is_none() && path.is_some() && loads.iter().any(|l| l.path == path) {
            continue;
        }
        let other = |c: &Call| c.span != o.span && named.iter().any(|n| n.span == c.span && same(&n.key, &o.key));
        let item = |c: &Call| c.items.iter().position(|(_, n)| same(n, &o.key)).filter(|_| !other(c));
        let spells = calls.iter().enumerate().find_map(|(i, c)| Some((i, Some(item(c)?))));
        let computes = || calls.iter().enumerate().filter(|(_, c)| c.computed).min_by_key(|(_, c)| c.asked);
        let (mut span, mut spelled) = (o.span, None);
        if let Some((i, item)) = spells.or_else(|| Some((computes()?.0, None))) {
            let c = &mut calls[i];
            (span, c.asked) = (c.span, c.asked + usize::from(item.is_none()));
            let item = item.map(|k| c.items.remove(k).0);
            spelled = item.map(|item| Spelled { file: c.file.clone(), call: c.call, item, names: c.names });
        }
        let biber = o.detail.as_deref() == Some(DATASOURCE);
        loads.push(Load { span, name: o.key.clone(), path, biber, spelled });
    }
    for c in calls.into_iter().filter(|c| c.undefined || analysis.document_depth.is_none()) {
        for (item, name) in c.items {
            let path = bib::resolve(analysis, &name, None).map(display);
            let spelled = Some(Spelled { file: c.file.clone(), call: c.call, item, names: c.names });
            loads.push(Load { span: c.span, name, path, biber: false, spelled });
        }
    }
    let mut dbs: Vec<Db> = Vec::new();
    for l in &loads {
        let Some(path) = l.path.as_ref().filter(|p| !dbs.iter().any(|d| d.load == **p)) else { continue };
        let Some(from) = bib::source(analysis, path.as_ref(), |f| sources.get(f)) else { continue };
        let entries = from.entries();
        let body = from.text.body();
        let before = body[..from.part.start].matches('\n').count() as u32;
        let mut constants = constants(&body[from.part.clone()]);
        constants.iter_mut().for_each(|c| c.line += before);
        let bib::Source { path: file, text, part, own, .. } = from;
        dbs.push(Db { path: file, load: path.clone(), at: l.span, text, part, own, entries, constants });
    }
    (loads, dbs)
}

pub struct Call {
    span: Span,
    file: String,
    call: (usize, usize),
    items: Vec<((usize, usize), String)>,
    names: usize,
    computed: bool,
    asked: usize,
    undefined: bool,
}

pub fn calls(analysis: &Analysis, sources: &Sources) -> Vec<Call> {
    let mut out: Vec<Call> = Vec::new();
    let mut seen = BTreeSet::new();
    for x in &analysis.facts.expansions {
        let name = analysis.interner.name(x.name);
        let package = |k: LoadKind| matches!(k, LoadKind::Package | LoadKind::Class);
        if crate::linter::shared::means(analysis, x.name, &LOADERS).is_none()
            || analysis.files.get(usize::from(x.span.file)).is_none_or(|f| package(f.kind))
            || !seen.insert(x.span)
        {
            continue;
        }
        let file = analysis.file_name(x.span.file).to_string();
        let Some(text) = sources.get(&file) else { continue };
        let Some(at) = text.offset(Pos::new(x.span.line, x.span.col)) else { continue };
        let written = text.body()[at..].strip_prefix('\\').is_some_and(|t| t.starts_with(name));
        let Some((open, close)) = argument(text.body(), at + 1 + name.len()).filter(|_| written) else { continue };
        let mut from = open + 1;
        let mut items = Vec::new();
        for part in text.body()[open + 1..close].split(',') {
            let (n, lead) = (part.trim(), part.len() - part.trim_start().len());
            if !n.is_empty() {
                items.push(((from + lead, from + lead + n.len()), n.to_string()));
            }
            from += part.len() + 1;
        }
        let names = items.len();
        let computed = items.iter().any(|i| i.1.contains(['\\', '#']));
        let undefined = x.meaning.undefined();
        out.push(Call { span: x.span, file, call: (at, close + 1), items, names, computed, asked: 0, undefined });
    }
    out
}

pub fn argument(text: &str, mut at: usize) -> Option<(usize, usize)> {
    let b = text.as_bytes();
    loop {
        while b.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        match b.get(at)? {
            b'[' => at += text[at..].find(']')? + 1,
            b'%' => at += text[at..].find('\n')? + 1,
            b'{' => break,
            _ => return None,
        }
    }
    let mut depth = 0;
    for (i, c) in text[at..].bytes().enumerate() {
        match c {
            b'{' => depth += 1,
            b'}' if depth == 1 => return Some((at, at + i)),
            b'}' => depth -= 1,
            _ => {}
        }
    }
    None
}

pub fn constants(text: &str) -> Vec<Constant> {
    let mut out = Vec::new();
    let lower = text.to_ascii_lowercase();
    for (at, found) in lower.match_indices("@string") {
        let rest = &text[at + found.len()..];
        let Some(open) = rest.find(['{', '(']).filter(|o| rest[..*o].trim().is_empty()) else { continue };
        let body = &rest[open + 1..];
        let Some(eq) = body.find('=') else { continue };
        let name = body[..eq].trim().to_string();
        let value = body[eq + 1..].trim_start();
        let close = if rest[open..].starts_with('(') { ')' } else { '}' };
        let (mut depth, mut end) = (0i32, value.len());
        for (i, c) in value.char_indices() {
            match c {
                '{' => depth += 1,
                '}' if depth > 0 => depth -= 1,
                c if c == close && depth == 0 => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        let v = value[..end].trim();
        let v = v
            .strip_prefix('{')
            .and_then(|v| v.strip_suffix('}'))
            .or_else(|| v.strip_prefix('"').and_then(|v| v.strip_suffix('"')))
            .unwrap_or(v);
        let line = 1 + text[..at].matches('\n').count() as u32;
        out.push(Constant { name, value: v.to_string(), line });
    }
    out
}

pub fn words(value: &str) -> Vec<String> {
    let (mut out, mut depth, mut quoted, mut word) = (Vec::new(), 0i32, false, String::new());
    for c in value.chars().chain(std::iter::once(' ')) {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            '"' if depth == 0 => quoted = !quoted,
            c if depth == 0 && !quoted && (c.is_whitespace() || c == '#') => {
                if !word.is_empty() && !word.bytes().all(|b| b.is_ascii_digit()) {
                    out.push(std::mem::take(&mut word));
                }
                word.clear();
                continue;
            }
            c if depth == 0 && !quoted => word.push(c),
            _ => {}
        }
    }
    out
}

pub fn undefined(e: &Entry, dbs: &[Db], model: &Model) -> Vec<String> {
    let known = |w: &str| {
        dbs.iter().flat_map(|d| &d.constants).any(|c| c.name.eq_ignore_ascii_case(w))
            || model.macros.iter().any(|m| m.0.eq_ignore_ascii_case(w))
    };
    let mut out: Vec<String> = Vec::new();
    for (_, value) in e.fields.iter().filter(|f| e.bare.contains(&f.0)) {
        out.extend(words(value).into_iter().filter(|w| !known(w) && !out.contains(w)).collect::<Vec<_>>());
    }
    out
}

pub fn field<'a>(e: &'a Entry, name: &str) -> Option<&'a str> {
    e.fields.iter().find(|f| f.0 == name && !f.1.trim().is_empty()).map(|f| f.1.as_str())
}

pub fn missing(e: &Entry, dbs: &[Db], model: &Model, cites: impl Fn(&Entry) -> bool) -> Vec<String> {
    let parent = field(e, "crossref").and_then(|k| entry(dbs, model, k));
    // a set takes its fields from its members (biblatex manual, §2.2.3 `entryset`)
    let set = model.biblatex && field(e, "entryset").is_some();
    if set || e.fault.is_some() || (model.custom && (parent.is_some() || model.biblatex)) {
        return Vec::new();
    }
    // the fields of the `@xdata` it names are its own (biblatex manual, § 3.15.6)
    let mut parts = vec![e];
    let mut at = 0;
    while let Some(part) = parts.get(at).copied().filter(|_| model.biblatex) {
        at += 1;
        for data in field(part, "xdata").into_iter().flat_map(|v| v.split(',')) {
            let data = entry(dbs, model, data.trim());
            parts.extend(data.filter(|d| !parts.iter().any(|p| std::ptr::eq(*p, *d))));
        }
    }
    fn given<'a>(of: &'a Entry, model: &'a Model) -> impl Iterator<Item = &'a str> {
        of.fields.iter().filter(|f| !f.1.trim().is_empty()).map(|f| model.read_as(&f.0))
    }
    let has = |n: &str| {
        parts.iter().any(|e| given(e, model).any(|f| f == n))
            || parent.is_some_and(|p| match model.biblatex {
                true => given(p, model).any(|f| model.inherited(&p.kind, &e.kind, f).iter().any(|to| to == n)),
                false => given(p, model).any(|f| f == n),
            })
    };
    let set = |n: &str| model.biblatex && model.type_sets.iter().any(|s| s.0 == e.kind && s.1 == n);
    // BibTeX lists a parent cited itself or by two cited entries (`min-crossrefs`, btxdoc § 4), and asks less of a
    // child that names a listed one
    let kept = parent.is_some_and(|p| {
        let names = |e: &&Entry| field(e, "crossref").is_some_and(|k| model.key(k) == model.key(&p.key));
        let children = dbs.iter().flat_map(|d| &d.entries).filter(names).filter(|e| cites(e));
        cites(p) || children.take(2).count() == 2
    });
    let spared = model.uncrossed.iter().find(|u| kept && u.0 == e.kind).map(|u| u.1.as_slice());
    let needs = model.required_of(model.kind(&e.kind)).iter().filter(|alt| !spared.unwrap_or_default().contains(alt));
    needs.filter(|alt| !alt.iter().any(|f| has(f) || set(f))).map(|alt| alt.join(" or ")).collect()
}

pub fn twins(dbs: &[Db]) -> Vec<(&Entry, &Entry, &'static str)> {
    let all: Vec<&Entry> = dbs.iter().flat_map(|d| &d.entries).collect();
    let mut groups: HashMap<(bool, String), Vec<usize>> = HashMap::default();
    for (i, e) in all.iter().enumerate() {
        convert::match_keys(e).into_iter().for_each(|k| groups.entry(k).or_default().push(i));
    }
    let mut pairs: Vec<(usize, usize)> = groups
        .values()
        .flat_map(|g| g.iter().enumerate().flat_map(|(n, &i)| g[n + 1..].iter().map(move |&j| (i, j))))
        .collect();
    pairs.sort_unstable();
    pairs.dedup();
    let mut out = Vec::new();
    for (a, b) in pairs.into_iter().map(|(i, j)| (all[i], all[j])) {
        if a.key == b.key || !convert::same(a, b) {
            continue;
        }
        let doi = |e: &Entry| e.fields.iter().any(|f| f.0 == "doi");
        let why = if doi(a) && doi(b) { "the same DOI" } else { "the same title" };
        let (keep, drop) = if b.fields.len() > a.fields.len() { (b, a) } else { (a, b) };
        out.push((keep, drop, why));
    }
    out
}

pub fn cited<'a>(analysis: &'a Analysis, sources: &Sources) -> (BTreeSet<&'a str>, bool) {
    let keys: BTreeSet<&str> =
        analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Cite).map(|o| o.key.as_str()).collect();
    let star = |x: &crate::analysis::facts::Expansion| {
        let text = sources.get(analysis.file_name(x.span.file))?;
        let at = text.offset(Pos::new(x.span.line, x.span.col))?;
        let (open, close) = argument(text.body(), at + "\\nocite".len())?;
        (text.body()[open + 1..close].trim() == "*").then_some(())
    };
    let nocite = |x: &&crate::analysis::facts::Expansion| analysis.interner.name(x.name) == "nocite";
    let all = keys.contains("*") || analysis.facts.expansions.iter().filter(nocite).any(|x| star(x).is_some());
    (keys, all)
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub fn entry_lines(text: &Text, e: &Entry) -> Option<(Pos, Pos)> {
    let body = text.body();
    let start = text.offset(Pos::new(e.line, 1))?;
    let at = start + body[start..].find('@')?;
    let open = at + body[at..].find(['{', '('])?;
    let (mut depth, mut end) = (0i32, None);
    for (i, c) in body[open..].bytes().enumerate() {
        match c {
            b'{' | b'(' => depth += 1,
            b'}' | b')' => {
                depth -= 1;
                if depth == 0 {
                    end = Some(open + i + 1);
                    break;
                }
            }
            _ => {}
        }
    }
    let end = end?;
    let stop = body[end..].find('\n').map_or(body.len(), |i| end + i + 1);
    let stop = if body[stop..].starts_with('\n') { stop + 1 } else { stop };
    Some((Pos::new(e.line, 1), text.pos(stop)))
}

pub fn recite(analysis: &Analysis, sources: &Sources, from: &str, to: &str) -> Vec<Edit> {
    let mut out: Vec<Edit> = Vec::new();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Cite && o.key == from) {
        let path = analysis.file_name(o.span.file).to_string();
        let Some(text) = sources.get(&path) else { continue };
        let line = text.line(o.span.line);
        let bound = |c: Option<char>| c.is_none_or(|c| matches!(c, '{' | '}' | ',' | ' ' | '\t'));
        for (i, _) in line.match_indices(from) {
            if bound(line[..i].chars().next_back()) && bound(line[i + from.len()..].chars().next()) {
                let col = |b: usize| crate::engine::source::col_of_byte(line, b);
                let e = Edit {
                    was: None,
                    path: path.clone(),
                    start: Pos::new(o.span.line, col(i)),
                    end: Pos::new(o.span.line, col(i + from.len())),
                    replacement: to.into(),
                };
                if !out.iter().any(|x| x.path == e.path && x.start == e.start) {
                    out.push(e);
                }
            }
        }
    }
    out
}

/// The renamed citations `cited` of `from`, with no list left naming `to` twice.
fn once(sources: &Sources, cited: Vec<Edit>, from: &str, to: &str) -> Vec<Edit> {
    let mut out: Vec<Edit> = Vec::new();
    for edit in cited {
        let listed = sources.get(&edit.path).and_then(|text| {
            let dropped = unlisted(text.body(), text.offset(edit.start)?, from, to)?;
            Some(dropped.map(|(a, b, new)| (text.pos(a), text.pos(b), new)))
        });
        let edit = match listed {
            Some(Some((start, end, replacement))) => Edit { start, end, replacement, ..edit },
            _ => edit,
        };
        if !out.iter().any(|x| x.path == edit.path && x.start == edit.start) {
            out.push(edit);
        }
    }
    out
}

/// What replaces the key list around byte `at` of `body` where renaming `from` to `to` would name `to` twice: the list
/// without the repeats, or nothing for a further group of a `\…cites` that names only `to`.
/// `None`: the plain rename does.
fn unlisted(body: &str, at: usize, from: &str, to: &str) -> Option<Option<(usize, usize, String)>> {
    let open = body[..at].rfind('{')?;
    let close = at + body[at..].find('}')?;
    let inner = &body[open + 1..close];
    if inner.contains(['%', '{']) {
        return None;
    }
    let items: Vec<&str> = inner.split(',').collect();
    let named = |i: &&str| i.trim() == from || i.trim() == to;
    let head = body[..open].trim_end();
    if items.iter().all(named) && head.ends_with('}') {
        let before = head.rfind('{')?;
        let earlier = head[before + 1..head.len() - 1].split(',').any(|i| named(&i));
        let mut command = head[..before].trim_end();
        while command.ends_with(['}', ']']) {
            command = command[..command.rfind(['{', '['])?].trim_end();
        }
        if earlier && command.ends_with("cites") {
            return Some(Some((head.len(), close + 1, String::new())));
        }
    }
    if items.iter().filter(|i| named(i)).count() < 2 {
        return None;
    }
    let mut kept: Vec<String> = Vec::new();
    let mut seen = false;
    for item in items {
        if !named(&item) {
            kept.push(item.to_string());
        } else if !std::mem::replace(&mut seen, true) {
            kept.push(item.replace(item.trim(), to));
        }
    }
    let list = kept.join(",");
    let list = if inner.starts_with(char::is_whitespace) { list } else { list.trim_start().to_string() };
    Some(Some((open + 1, close, list)))
}

pub fn merge(analysis: &Analysis, sources: &Sources, dbs: &[Db], keep: &Entry, drop: &Entry) -> Option<Vec<Edit>> {
    let db = |e: &Entry| dbs.iter().find(|d| d.path == e.file);
    let (kt, dt) = (db(keep)?, db(drop)?);
    let (_, end) = entry_lines(&kt.text, keep)?;
    let close = kt.text.body()[..kt.text.offset(end)?].rfind(['}', ')'])?;
    let before = kt.text.body()[..close].trim_end();
    let comma = if before.ends_with(',') { "" } else { "," };
    let added: String = drop
        .fields
        .iter()
        .filter(|f| !keep.fields.iter().any(|k| k.0 == f.0))
        .map(|(n, v)| if drop.bare.contains(n) { format!("\n  {n} = {v},") } else { format!("\n  {n} = {{{v}}},") })
        .collect();
    let mut edits = Vec::new();
    if !added.is_empty() {
        let at = kt.text.pos(before.len());
        edits.push(Edit {
            was: None,
            path: kt.path.clone(),
            start: at,
            end: at,
            replacement: format!("{comma}{}", added.trim_end_matches(',')),
        });
    }
    let (from, to) = entry_lines(&dt.text, drop)?;
    edits.push(Edit { was: None, path: dt.path.clone(), start: from, end: to, replacement: String::new() });
    let cited = recite(analysis, sources, &drop.key, &keep.key);
    edits.extend(once(sources, cited, &drop.key, &keep.key));
    Some(edits)
}

pub fn written(e: &Entry, bare: bool) -> impl Iterator<Item = (usize, &str, &str)> {
    let fields = e.fields.iter().enumerate().map(|(i, f)| (i, f.0.as_str(), f.1.as_str()));
    fields.filter(move |f| !f.2.trim().is_empty() && (bare || !e.bare.iter().any(|b| b == f.1)))
}
