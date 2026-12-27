//! The `.bib` databases a document loads, read as the bibliography tool reads them: which
//! calls load which file (twice is a slip), the entries and `@string`s each holds, and what
//! is wrong with them against the style's data model. The bibliography manager shows the
//! same findings as badges.

use crate::analysis::machine::Analysis;
use crate::engine::builtins::{LoadKind, OccKind};
use crate::engine::tex::{Span, written_join};
use crate::fixed::HashMap;
use crate::linter::fix::{Edit, Pos, Sources, Text};
use crate::plugins::bib::{self, DATASOURCE, Entry, bibtex_file, convert, model::Model};
use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;

/// The calls that name databases: BibTeX's and biblatex's.
pub const LOADERS: [&str; 4] = ["bibliography", "addbibresource", "addglobalbib", "addsectionbib"];

/// One database the run named to the bibliography tool, at the document's call that did.
pub struct Load {
    pub span: Span,
    pub name: String,
    pub path: Option<String>,
    /// biber opens the name as written, BibTeX adds `.bib`.
    pub biber: bool,
    /// Where the call's own text spells the name, a macro or a parameter does not.
    pub spelled: Option<Spelled>,
}

/// A name's bytes in the braces of a call: the call's file, its `\` to its brace, and the name.
#[derive(Clone)]
pub struct Spelled {
    pub file: String,
    pub call: (usize, usize),
    pub item: (usize, usize),
    /// How many names the call gives.
    pub names: usize,
}

impl Load {
    /// Whether the tool stops at it: no file has the name, which is known and no address or pattern.
    pub fn missing(&self) -> bool {
        let open = |c: char| written_join(c) || matches!(c, '\\' | '#' | '*' | '?');
        self.path.is_none() && !self.name.contains(open) && !self.name.contains("://")
    }
}

/// A `@string` constant: its name, value and line.
pub struct Constant {
    pub name: String,
    pub value: String,
    pub line: u32,
}

/// A database the run loads: the file its text stands in, the call that first names it, text, entries and constants.
pub struct Db {
    pub path: String,
    /// The database's own path ([`Load::path`]): `path` is the document for one `filecontents` writes.
    pub load: String,
    pub at: Span,
    pub text: Rc<Text>,
    /// The bytes of `text` that are the database.
    pub part: Range<usize>,
    /// The author's text: what a package wrote for itself declares keys, and is not judged.
    pub own: bool,
    pub entries: Vec<Entry>,
    pub constants: Vec<Constant>,
}

/// The databases with the style's model: built once per lint run ([`Report::bib`]).
pub struct Bib {
    pub loads: Vec<Load>,
    pub dbs: Vec<Db>,
    pub model: Model,
    /// The keys cited, as the reader compares them, and whether `\nocite{*}` cites all.
    pub cited: BTreeSet<String>,
    pub all: bool,
}

impl Bib {
    pub fn of(analysis: &Analysis, sources: &Sources) -> Bib {
        let (loads, dbs) = databases(analysis, sources);
        let main = analysis.file_name(analysis.main_file).to_string();
        let model = if dbs.is_empty() { Model::default() } else { bib::model::of(analysis, &main) };
        let (keys, all) = cited(analysis, sources);
        let cited = keys.into_iter().map(|k| model.key(k)).collect();
        Bib { loads, dbs, model, cited, all }
    }

    /// Whether a database entry declares `key`, as the style's reader compares keys. A faulty entry
    /// declares its key too (`malformed-bibliography-entry` reports the fault).
    pub fn declares(&self, key: &str) -> bool {
        entry(&self.dbs, &self.model, key).is_some()
    }

    /// Whether a citation names `e`.
    pub fn cites(&self, e: &Entry) -> bool {
        self.all || self.model.names(e).any(|k| self.cited.contains(&self.model.key(k)))
    }

    /// The databases that were not read: each may declare any key.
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

/// The entry `key` names, as the style's reader compares keys.
pub fn entry<'a>(dbs: &'a [Db], model: &Model, key: &str) -> Option<&'a Entry> {
    let key = model.key(key);
    let same = |e: &&Entry| model.names(e).any(|k| k.len() == key.len() && model.key(k) == key);
    dbs.iter().flat_map(|d| &d.entries).find(same)
}

/// The databases the run named to the bibliography tool, in its order, and what each holds. The run says what is
/// loaded, a name from a macro too and a rejected call not. The calls' text says where.
pub fn databases(analysis: &Analysis, sources: &Sources) -> (Vec<Load>, Vec<Db>) {
    let mut calls = calls(analysis, sources);
    let display = |p: std::path::PathBuf| p.display().to_string();
    let same = |a: &str, b: &str| bibtex_file(a, "bib") == bibtex_file(b, "bib");
    let mut loads: Vec<Load> = Vec::new();
    let named = bib::named(analysis);
    for o in &named {
        let path = bib::resolve(analysis, &o.key, o.detail.as_deref()).map(display);
        // no tool's line names it: a file read under two names is one load
        if o.detail.is_none() && path.is_some() && loads.iter().any(|l| l.path == path) {
            continue;
        }
        // the first call left that spells the name, else the computing one asked least
        // the call another load stands at is that one's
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
    // a loader that no package read here defines, or that no `\begin{document}` follows, names nothing to a tool:
    // its text is all there is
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

/// A call of the document that loads databases: its bytes, and the names its text spells, each once taken.
pub struct Call {
    span: Span,
    file: String,
    call: (usize, usize),
    items: Vec<((usize, usize), String)>,
    names: usize,
    /// A name comes from a macro or a parameter, and how many loads stand here for it.
    computed: bool,
    asked: usize,
    undefined: bool,
}

/// The document's own loading calls the run reached, in run order, each once.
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
        // a macro's call stands for the loader in its body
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

/// The braced argument after optional spaces, comments and `[…]` from byte `at`: its braces' bytes.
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

/// The `@string{name = value}` constants of a database, in order.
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

/// The constants a bare value uses: its words, numbers and quoted or braced parts left out.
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

/// The constants `e` uses that no database of `dbs` and no style constant defines.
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

/// `e`'s first `name` field with text.
pub fn field<'a>(e: &'a Entry, name: &str) -> Option<&'a str> {
    e.fields.iter().find(|f| f.0 == name && !f.1.trim().is_empty()).map(|f| f.1.as_str())
}

/// The fields `e` lacks that its type requires (an alternative given counts). A field
/// counts under the name its reader gives it, and so does what a `crossref` parent hands
/// down: everything with BibTeX, what the inheritance rules say with biber. `xref`
/// inherits nothing. A broken entry lacks nothing: what follows its break is lost, not
/// missing, and [`malformed_entry`] says so. `cites`: whether the document cites an entry.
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
    // biber sets some fields itself, and a `.bst` asks less of an entry that inherits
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

/// Two entries of the databases that name one work under different keys: (kept, dropped, why).
/// The kept one has more fields.
pub fn twins(dbs: &[Db]) -> Vec<(&Entry, &Entry, &'static str)> {
    let all: Vec<&Entry> = dbs.iter().flat_map(|d| &d.entries).collect();
    // `convert::same` pairs only entries that share a match key: compare within those groups.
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

/// The keys cited, and whether `\nocite{*}` cites all.
pub fn cited<'a>(analysis: &'a Analysis, sources: &Sources) -> (BTreeSet<&'a str>, bool) {
    let keys: BTreeSet<&str> =
        analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Cite).map(|o| o.key.as_str()).collect();
    // biblatex hands its `*` to biber alone, in no `\citation` line: the call says it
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

/// The lines of `e` in its database's text: what deleting it removes.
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
    // a blank line after it goes too
    let stop = if body[stop..].starts_with('\n') { stop + 1 } else { stop };
    Some((Pos::new(e.line, 1), text.pos(stop)))
}

/// The edits that rewrite each `\cite` of `from` to `to`: the key in each citing line.
pub fn recite(analysis: &Analysis, sources: &Sources, from: &str, to: &str) -> Vec<Edit> {
    let mut out: Vec<Edit> = Vec::new();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Cite && o.key == from) {
        let path = analysis.file_name(o.span.file).to_string();
        let Some(text) = sources.get(&path) else { continue };
        let line = text.line(o.span.line);
        let bound = |c: Option<char>| c.is_none_or(|c| matches!(c, '{' | '}' | ',' | ' ' | '\t'));
        for (i, _) in line.match_indices(from) {
            if bound(line[..i].chars().next_back()) && bound(line[i + from.len()..].chars().next()) {
                let col = |b: usize| line[..b].chars().count() as u32 + 1;
                let e = Edit {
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

/// Merging `drop` into `keep`: its fields `keep` lacks added before `keep`'s close, `drop`
/// deleted, its citations rewritten.
pub fn merge(analysis: &Analysis, sources: &Sources, dbs: &[Db], keep: &Entry, drop: &Entry) -> Option<Vec<Edit>> {
    let db = |e: &Entry| dbs.iter().find(|d| d.path == e.file);
    let (kt, dt) = (db(keep)?, db(drop)?);
    let (_, end) = entry_lines(&kt.text, keep)?;
    // the close: the last `}` or `)` before the entry's end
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
            path: kt.path.clone(),
            start: at,
            end: at,
            replacement: format!("{comma}{}", added.trim_end_matches(',')),
        });
    }
    let (from, to) = entry_lines(&dt.text, drop)?;
    edits.push(Edit { path: dt.path.clone(), start: from, end: to, replacement: String::new() });
    edits.extend(recite(analysis, sources, &drop.key, &keep.key));
    Some(edits)
}

/// `e`'s fields with text and their places: (index, name, value). A constant or a
/// concatenation is left out unless `bare`: its text is not what the reader sees.
pub fn written(e: &Entry, bare: bool) -> impl Iterator<Item = (usize, &str, &str)> {
    let fields = e.fields.iter().enumerate().map(|(i, f)| (i, f.0.as_str(), f.1.as_str()));
    fields.filter(move |f| !f.2.trim().is_empty() && (bare || !e.bare.iter().any(|b| b == f.1)))
}
