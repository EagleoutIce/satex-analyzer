//! Operators: what people do wrong to a document, as data (`tests/mutants/operators.yaml`), and what must follow.
//! An operator finds its places in the facts of the clean run, never by a pattern over the source, so a comment or a
//! verbatim text is no place. [`sites`] makes the mutants, [`verdict`] holds a run's findings against the operator's
//! claim and against what TeX said ([`super::truth`]), [`sweep`] does so for a document on any [`Runner`].

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::mutant::*;
use super::truth::{Known, Tex, Truth};
use crate::analysis::facts::Definition;
use crate::analysis::machine::{Analysis, Checkpoints, Machine};
use crate::engine::builtins::{LoadKind, OccKind};
use crate::engine::mode::Modes;
use crate::engine::tex::{Catcode, CatcodeTable, FileId, Meaning, Span, Tok};
use crate::linter::fix::{Lexeme, Scan};
use crate::project::config::Config;
use crate::text::{Pos, Text};

/// Which row of the run an operator changes: one field names the kind, its value which of them (`any` for all).
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Find {
    /// A control sequence the document's text spells and the run executed. Parts: `escape`, `name`, `cs` (both), `arg`, `open`, `close` (the last braced argument).
    call: Option<String>,
    /// An [`OccKind`] by name. Parts: `key`, and those of its call.
    occurrence: Option<String>,
    /// A definition by this command. Parts: `by`, `name`, `body`.
    def: Option<String>,
    /// A [`LoadKind`] by name. Part: `key`.
    load: Option<String>,
    /// Characters set one after the other, as the document types them: these, or `digit`, `letter`.
    char: Option<String>,
    /// A space token of the text.
    space: bool,
    /// A character with a meaning to TeX. A `^` or `_` has the part `script`.
    token: Option<String>,
    /// Inline math between `$`. Parts: `open`, `inner`, `close`.
    math: bool,
    /// The environment's full rows (its column count of cells). Parts: `last` (the point after the last cell), `sep`.
    row: Option<String>,
    /// The environment. Part: `column`, the letter of its last column.
    table: Option<String>,
    /// `comment` (part `comment`), `text` or `blank`. Part: `end`.
    line: Option<String>,
}

/// Filters on the row.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Where {
    /// `preamble` or `body`.
    part: Option<String>,
    /// `main`, or the extension of another file of the document.
    file: Option<String>,
    /// `text`, `math` or `vertical`: the modes the row was met in.
    mode: Option<String>,
    /// The innermost environment is one of these.
    env: Vec<String>,
    not_env: Vec<String>,
    /// The row's name or key is one of these, or none of those.
    is: Vec<String>,
    not: Vec<String>,
    /// The fewest braced arguments, and the fewest characters of the last one.
    args: usize,
    long: usize,
    /// Something of the document uses it: a reference, a citation, a call.
    used: bool,
    /// What stands right before and after: `digit`, `letter`, `space`, `word` (a space and a letter), `end` (of the line),
    /// `ref` (a reference's call), else these characters.
    before: Option<String>,
    after: Option<String>,
    /// Only spaces lie between a call of this command and the row (its part `previous`).
    follows: Option<String>,
    /// The part `inner` or `body` holds one of these characters.
    has: Option<String>,
    /// Only the first of a `line`, `env` or `file`.
    once: Option<String>,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Put {
    /// The part of the row to change; `before` and `after` are the points around it, `line` its lines when it stands
    /// alone on them, `body` the point after `\begin{document}`.
    at: String,
    /// The text to put there. `{part}` is the text of a part, `{other}` the key of another row of the same kind, `{swap}`
    /// the changed part with two of its characters swapped.
    replace: String,
    /// Change this part of every use as well.
    #[serde(default)]
    uses: bool,
}

/// One or several.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(untagged)]
pub enum Some1<T> {
    One(T),
    Many(Vec<T>),
}

impl<T> Default for Some1<T> {
    fn default() -> Self {
        Some1::Many(Vec::new())
    }
}

impl<T> Some1<T> {
    pub fn all(&self) -> &[T] {
        match self {
            Some1::One(x) => std::slice::from_ref(x),
            Some1::Many(xs) => xs,
        }
    }
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Add {
    /// The rule, or `error` for any finding of that severity. Of several, one is enough.
    code: Some1<String>,
    /// `site`, `use` and `def` (each of them), `new` (where text was moved or copied to), `later` (the later one of the
    /// two rows alike), `rows` (each full row), `end` (the last line), `tex` (the line TeX names). Of several, one is enough.
    at: Some1<String>,
}

/// The findings of the mutant without those of the base.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Expect {
    add: Vec<Add>,
    /// Rules that may come or go anywhere: right, but not the point.
    may: Vec<String>,
    /// From the first error on anything may come or go: it follows.
    after: bool,
    /// Nothing is claimed: only TeX's word counts.
    any: bool,
    /// The edit takes a use away or renames: what comes or goes below a warning is its consequence.
    info: bool,
}

/// What TeX must say, checked when the truth is recorded.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Claim {
    /// An error with one of these texts.
    Error(Some1<String>),
    /// A warning with this text and no error.
    Warning(String),
    /// No error.
    Silent,
    /// No error, and the same page.
    Same,
    #[default]
    Any,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Op {
    pub id: String,
    /// Why people do it, or why it must change nothing.
    pub why: String,
    #[serde(skip)]
    pub v: u32,
    find: Find,
    #[serde(default, rename = "where")]
    keep: Where,
    /// Guards left out: `built`, `uncertain`, `in-definition` hold unless named here.
    #[serde(default)]
    allow: Vec<String>,
    put: Some1<Put>,
    #[serde(default)]
    pub expect: Expect,
    #[serde(default, with = "serde_yaml_ng::with::singleton_map_recursive")]
    pub tex: Claim,
    pub class: Class,
    /// Of a hundred places, how many may contradict the claim before the operator itself is wrong.
    #[serde(default)]
    pub tolerance: usize,
}

/// The operators of `yaml`, each with the hash of what makes its edits.
pub fn operators(yaml: &str) -> Result<Vec<Op>, String> {
    let raw: Vec<serde_yaml_ng::Value> = serde_yaml_ng::from_str(yaml).map_err(|e| e.to_string())?;
    let read = |v: serde_yaml_ng::Value| {
        let makes = ["find", "where", "allow", "put"].map(|k| v.get(k).cloned());
        let hash = crate::util::digest::bytes_hash(serde_json::to_string(&makes).unwrap_or_default().as_bytes());
        let id = v.get("id").and_then(|i| i.as_str()).unwrap_or("?").to_string();
        let op: Op = serde_yaml_ng::from_value(v).map_err(|e| format!("{id}: {e}"))?;
        Ok(Op { v: hash as u32, ..op })
    };
    raw.into_iter().map(read).collect()
}

/// A mutant, and the lines (in the changed text) its operator's claims speak of.
#[derive(Clone, Debug)]
pub struct Site {
    pub mutant: Mutant,
    pub places: BTreeMap<&'static str, Vec<(String, u32)>>,
}

/// A row of the run, with its parts in the source.
#[derive(Clone, Debug, Default)]
struct Row {
    file: usize,
    whole: Range<usize>,
    parts: BTreeMap<&'static str, Range<usize>>,
    /// The name or key as the run knows it.
    key: String,
    modes: Option<Modes>,
    args: usize,
    certain: bool,
    /// The parts `name` or `key` of what uses it, and its whole places.
    uses: Vec<(usize, Range<usize>, bool)>,
    /// Lines a claim names.
    lines: Vec<(usize, u32)>,
}

/// A token and its bytes.
type Lexed = (Lexeme, Range<usize>);
/// An environment: file, name, `\begin{…}`, `\end{…}`.
type Env = (usize, String, Range<usize>, Range<usize>);

struct Source {
    name: String,
    text: Text,
    id: FileId,
    cats: CatcodeTable,
    lexemes: Vec<Lexed>,
}

/// The clean run, indexed by source place.
pub struct Base<'a> {
    a: &'a Analysis,
    files: Vec<Source>,
    /// In document order.
    envs: Vec<Env>,
    /// Bodies of definitions.
    bodies: Vec<(usize, Range<usize>)>,
    /// Places typeset as they stand.
    set: BTreeMap<(usize, usize), (char, usize)>,
    /// Lines on several paths or in a loop.
    unsure: BTreeSet<(usize, u32)>,
    /// Every call the text spells.
    calls: Vec<Row>,
    body: usize,
}

const DOCUMENT: &str = "document";

impl<'a> Base<'a> {
    pub fn new(doc: &Doc, a: &'a Analysis) -> Base<'a> {
        let dir = crate::project::paths::dir_of(a.main_path());
        let id = |name: &str| {
            let at = |f: &crate::analysis::machine::FileInfo| {
                crate::project::paths::same_file(Path::new(&f.path), &dir.join(name))
            };
            a.files.iter().position(at).and_then(|i| FileId::try_from(i).ok())
        };
        let source = |(name, text): (&String, &String)| {
            let (id, text) = (id(name)?, Text::new(text.clone()));
            let mut cats = CatcodeTable::latex();
            if name.ends_with(".sty") || name.ends_with(".cls") {
                cats.set('@', Catcode::Letter);
            }
            let mut lexemes = Vec::new();
            if !name.ends_with(".bib") {
                let mut scan = Scan::at(&text, Pos::new(1, 1), cats.clone())?;
                while let Some(l) = scan.advance() {
                    if let (Some(from), Some(to)) = (text.offset(l.start), text.offset(l.end)) {
                        lexemes.push((l, from..to.max(from)));
                    }
                }
            }
            Some(Source { name: name.clone(), text, id, cats, lexemes })
        };
        let files: Vec<Source> = doc.files.iter().filter_map(source).collect();
        let empty = (Vec::new(), Vec::new(), BTreeMap::new(), BTreeSet::new());
        let mut base = Base {
            a,
            files,
            envs: empty.0,
            bodies: empty.1,
            set: empty.2,
            unsure: empty.3,
            calls: Vec::new(),
            body: 0,
        };
        let text = &a.facts.text;
        for (i, (c, spot)) in text.chars.chars().zip(text.at.iter()).enumerate() {
            if let Some((f, at)) = base.at(spot.span) {
                base.set.entry((f, at)).or_insert((c, i));
                if !spot.certain {
                    base.unsure.insert((f, spot.span.line));
                }
            }
        }
        let doubtful = text.arms.iter().map(|(i, ..)| *i).chain(text.repeats.iter().copied());
        for spot in doubtful.filter_map(|i| text.at.get(i as usize)) {
            if let Some((f, _)) = base.at(spot.span) {
                base.unsure.insert((f, spot.span.line));
            }
        }
        for d in a.facts.defs.iter() {
            if let Some((f, _, body)) = base.definition(d) {
                base.bodies.extend(body.into_iter().map(|b| (f, b)));
            }
        }
        base.envs = base.environments();
        base.calls = base.rows(&Find { call: Some("any".into()), ..Find::default() });
        let begins = base.envs.iter().find(|e| e.1 == DOCUMENT).map(|e| base.files[e.0].text.pos(e.2.end).line + 1);
        base.body = base.main().and_then(|m| m.text.offset(Pos::new(begins?, 1))).unwrap_or(0);
        base
    }

    fn main(&self) -> Option<&Source> {
        self.files.iter().find(|f| f.id == self.a.main_file)
    }

    /// The place of `span` in a file of the document.
    fn at(&self, span: Span) -> Option<(usize, usize)> {
        let f = self.files.iter().position(|f| f.id == span.file)?;
        Some((f, self.files[f].text.offset(Pos::new(span.line, span.col))?))
    }

    fn span(&self, file: usize, at: usize) -> Span {
        let pos = self.files[file].text.pos(at);
        Span::new(self.files[file].id, pos.line, pos.col)
    }

    fn line(&self, (file, at): (usize, usize)) -> u32 {
        self.files[file].text.pos(at).line
    }

    fn text(&self, file: usize, r: &Range<usize>) -> &str {
        self.files[file].text.body().get(r.clone()).unwrap_or_default()
    }

    /// The lexemes of `file` from byte `at` on.
    fn from(&self, file: usize, at: usize) -> &[Lexed] {
        let all = &self.files[file].lexemes;
        &all[all.partition_point(|(_, r)| r.start < at)..]
    }

    /// The control sequence spelled at `span`: its name's characters.
    fn spelled(&self, span: Span, name: &str) -> Option<(usize, Range<usize>)> {
        let (f, at) = self.at(span)?;
        let rest = self.files[f].text.body()[at..].strip_prefix('\\')?;
        let ends = |c: char| self.files[f].cats.get(c) != Catcode::Letter && c != '@';
        let whole =
            !name.ends_with(char::is_alphabetic) || rest[name.len().min(rest.len())..].chars().next().is_none_or(ends);
        (rest.starts_with(name) && whole).then(|| (f, at + 1..at + 1 + name.len()))
    }

    /// The group (`{…}`, or `[…]` with `open` `[`) that starts at the first lexeme of `rest` that is no space, and what follows it.
    fn group<'b>(&self, rest: &'b [Lexed], open: char) -> Option<(Range<usize>, &'b [Lexed])> {
        let spaces = rest.iter().take_while(|(l, _)| matches!(l.tok, Tok::Chr(_, Catcode::Space))).count();
        let rest = &rest[spaces..];
        let is = |tok: Tok, c: char, cat: Catcode| matches!(tok, Tok::Chr(x, k) if k == cat && (x == c || cat != Catcode::Other));
        let (first, cat) = (rest.first()?, if open == '{' { Catcode::Begin } else { Catcode::Other });
        if !is(first.0.tok, open, cat) {
            return None;
        }
        let mut depth = 0usize;
        for (i, (l, r)) in rest.iter().enumerate().skip(1) {
            match l.tok {
                Tok::Chr(']', Catcode::Other) if open == '[' && depth == 0 => {
                    return Some((first.1.start..r.end, &rest[i + 1..]));
                }
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) if depth == 0 => {
                    return (open == '{').then(|| (first.1.start..r.end, &rest[i + 1..]));
                }
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ => {}
            }
        }
        None
    }

    /// The arguments the text gives the call whose name ends at `at`, as far as the run saw the command read them.
    fn arguments(&self, file: usize, at: usize, shape: &str) -> (Vec<(char, Range<usize>)>, usize) {
        let (mut rest, mut out, mut end) = (self.from(file, at), Vec::new(), at);
        for item in shape.chars().filter(|c| "*[{".contains(*c)) {
            if item == '*' {
                if let Some((_, r)) = rest.first().filter(|(l, _)| matches!(l.tok, Tok::Chr('*', _))) {
                    (rest, end) = (&rest[1..], r.end);
                }
            } else if let Some((r, after)) = self.group(rest, item) {
                (rest, end) = (after, r.end);
                out.push((item, r));
            } else if item == '{' {
                break;
            }
        }
        (out, end)
    }

    /// The text of the definition `d` the document spells: its file, the range of all of it, and of its bodies.
    fn definition(&self, d: &Definition) -> Option<(usize, Range<usize>, Vec<Range<usize>>)> {
        let (f, at) = self.at(d.key).filter(|_| d.spelled)?;
        let mut rest = self.from(f, at);
        // a name that a macro defines (`\newcommand{\x}`) is where the run places it: the command stands before
        if rest.first().is_some_and(|(_, r)| self.text(f, r).strip_prefix('\\') == Some(self.a.interner.name(d.name))) {
            let all = &self.files[f].lexemes;
            let skipped =
                |l: &Lexed| matches!(l.0.tok, Tok::Chr('*', _) | Tok::Chr(_, Catcode::Begin | Catcode::Space));
            let before = all[..all.len() - rest.len()].iter().rposition(|l| !skipped(l));
            if let Some(i) = before.filter(|&i| matches!(all[i].0.tok, Tok::Cs(_))) {
                rest = &all[i..];
            }
        }
        let (start, command) =
            rest.first().filter(|(l, _)| matches!(l.tok, Tok::Cs(_))).map(|(_, r)| (r.start, self.text(f, r)))?;
        rest = &rest[1..];
        if rest.first().is_some_and(|(l, _)| matches!(l.tok, Tok::Chr('*', _))) {
            rest = &rest[1..];
        }
        let environment = command.trim_end().ends_with("environment");
        // the name, braced or bare
        rest = match self.group(rest, '{') {
            Some((_, after)) => after,
            None => rest.get(1..)?,
        };
        // the parameters: all up to the body's brace
        let open = rest.iter().position(|(l, _)| matches!(l.tok, Tok::Chr(_, Catcode::Begin)))?;
        let paragraph = rest[..open].iter().any(|(l, _)| matches!(l.tok, Tok::Cs(_)));
        let mut bodies = Vec::new();
        rest = &rest[open..];
        for _ in 0..=usize::from(environment) {
            let (r, after) = self.group(rest, '{')?;
            bodies.push(r);
            rest = after;
        }
        let named = self.text(f, &(start..bodies[0].start)).contains(self.a.interner.name(d.name));
        (named && !paragraph).then(|| (f, start..bodies.last().map_or(start, |b| b.end), bodies))
    }

    /// The environments whose `\begin` and `\end` the text spells, by nesting.
    fn environments(&self) -> Vec<Env> {
        let mut open: Vec<(usize, String, Range<usize>)> = Vec::new();
        let mut out = Vec::new();
        for o in self.a.facts.occurrences.iter() {
            let begins = o.kind == OccKind::BeginEnvironment;
            if !begins && o.kind != OccKind::EndEnvironment {
                continue;
            }
            let Some((f, name)) = self.spelled(o.span, if begins { "begin" } else { "end" }) else { continue };
            let Some((r, _)) = self.group(self.from(f, name.end), '{') else { continue };
            let whole = name.start - 1..r.end;
            if begins {
                open.push((f, o.key.clone(), whole));
            } else if let Some(i) = open.iter().rposition(|e| e.0 == f && e.1 == o.key) {
                let (f, key, begin) = open.swap_remove(i);
                open.truncate(i);
                out.push((f, key, begin, whole));
            }
        }
        out.sort_by_key(|e| (e.0, e.2.start));
        out.dedup();
        out
    }

    /// The innermost environment around a place.
    fn env(&self, file: usize, at: usize) -> Option<&Env> {
        self.envs.iter().filter(|e| e.0 == file && e.2.end <= at && at <= e.3.start).max_by_key(|e| e.2.start)
    }

    fn call(&self, span: Span, name: &str, modes: Option<Modes>) -> Option<Row> {
        let (f, spelled) = self.spelled(span, name)?;
        let shape = self.a.interner.lookup(name).and_then(|s| self.a.facts.shapes.get(&s)).map_or("", String::as_str);
        let (arguments, end) = self.arguments(f, spelled.end, shape);
        let mut parts = BTreeMap::from([
            ("escape", spelled.start - 1..spelled.start),
            ("name", spelled.clone()),
            ("cs", spelled.start - 1..spelled.end),
        ]);
        let braced: Vec<&Range<usize>> = arguments.iter().filter(|a| a.0 == '{').map(|a| &a.1).collect();
        if let Some(last) = braced.last() {
            parts.extend([
                ("arg", (*last).clone()),
                ("open", last.start..last.start + 1),
                ("close", last.end - 1..last.end),
            ]);
        }
        let certain = true;
        let (key, args) = (name.to_string(), braced.len());
        Some(Row { file: f, whole: spelled.start - 1..end, parts, key, modes, args, certain, ..Row::default() })
    }

    /// The call at `span` with the item of its comma list that spells `key`.
    fn keyed(&self, span: Span, key: &str, certain: bool) -> Option<Row> {
        let (f, at) = self.at(span)?;
        let name: String = match self.from(f, at).first()? {
            (l, r) if matches!(l.tok, Tok::Cs(_)) && r.start == at => {
                self.text(f, r).trim_start_matches('\\').trim_end().to_string()
            }
            _ => return None,
        };
        let mut row = self.call(span, &name, None)?;
        row.certain = certain;
        // a command the run saw read nothing (`\begin`) still has its text
        let mut rest = self.from(f, row.parts["name"].end);
        while let Some((r, after)) = self.group(rest, '{').or_else(|| self.group(rest, '[')) {
            rest = after;
            row.whole.end = row.whole.end.max(r.end);
            let inner = r.start + 1..r.end - 1;
            let mut from = inner.start;
            for item in self.text(f, &inner).split(',') {
                let start = from + item.len() - item.trim_start().len();
                from += item.len() + 1;
                let item = item.trim();
                let same =
                    item == key || key.strip_prefix(item).is_some_and(|k| k.starts_with('.') && !item.is_empty());
                if same && !row.parts.contains_key("key") {
                    row.parts.insert("key", start..start + item.len());
                    if item.len() == inner.len() {
                        row.parts.insert("single", inner.clone());
                    }
                }
            }
            if row.parts.contains_key("key") {
                break;
            }
        }
        row.key = key.to_string();
        Some(row)
    }

    /// The rows `find` names, in document order.
    fn rows(&self, find: &Find) -> Vec<Row> {
        let facts = &self.a.facts;
        let is = |want: &str, name: &str| want == "any" || want == name;
        let name = |s| self.a.interner.name(s);
        let mut out: Vec<Row> = Vec::new();
        if let Some(want) = &find.call {
            let calls = facts.expansions.iter().filter(|e| is(want, name(e.name)) && !e.meaning.undefined());
            out.extend(calls.filter_map(|e| {
                let row = self.call(e.span, name(e.name), Some(e.mode))?;
                Some(Row { certain: e.cds.is_empty(), ..row })
            }));
        }
        if let Some(want) = &find.occurrence {
            let user = facts.occurrences.iter().filter(|o| o.kind.target().is_some_and(|t| t.as_str() == want));
            let users: Vec<Row> = user.filter_map(|o| self.keyed(o.span, &o.key, o.certain)).collect();
            for o in facts.occurrences.iter().filter(|o| o.kind.as_str() == want) {
                let row = self.keyed(o.span, &o.key, o.certain).or_else(|| self.entry(o.span, &o.key));
                out.extend(row.map(|row| Row { uses: self.used(&users, &o.key, "key"), ..row }));
            }
        }
        if let Some(want) = &find.def {
            for d in facts.defs.iter() {
                let Some((f, whole, bodies)) = self.definition(d) else { continue };
                let Some((_, by)) = self.spelled(self.span(f, whole.start), want) else { continue };
                let key = name(d.name).to_string();
                let Some(at) = self.text(f, &(by.end..whole.end)).find(&format!("\\{key}")) else { continue };
                let named = by.end + at + 1..by.end + at + 1 + key.len();
                let calls: Vec<Row> = (facts.expansions.iter().filter(|e| e.name == d.name))
                    .filter_map(|e| self.call(e.span, &key, None))
                    .collect();
                let uses = self.used(&calls, &key, "name");
                let parts = BTreeMap::from([("by", by), ("name", named), ("body", bodies[0].clone())]);
                out.push(Row { file: f, whole, parts, key, uses, certain: d.certain, ..Row::default() });
            }
        }
        if let Some(want) = &find.load {
            for l in facts.loads.iter().filter(|l| is(want, l.kind.as_str())) {
                let Some(row) = self.keyed(l.span, &l.name, l.certain) else { continue };
                let uses =
                    if l.kind == LoadKind::Package { self.uses_of_package(&l.name, row.whole.end) } else { Vec::new() };
                out.push(Row { uses, ..row });
            }
        }
        if let Some(want) = &find.char {
            out.extend(self.set.iter().filter_map(|(&(f, at), &(_, i))| {
                let body = self.files[f].text.body();
                // a ligature (`--`) sets one character, placed at any of those typed
                let at = (0..want.len())
                    .filter_map(|k| at.checked_sub(k))
                    .find(|&a| {
                        !["digit", "letter"].contains(&want.as_str())
                            && body.get(a..).is_some_and(|t| t.starts_with(want.as_str()))
                    })
                    .unwrap_or(at);
                let text = &body[at..];
                let len = match want.as_str() {
                    "digit" => text.starts_with(|c: char| c.is_ascii_digit()).then_some(1)?,
                    "letter" => text.starts_with(|c: char| c.is_ascii_alphabetic()).then_some(1)?,
                    these => text.starts_with(these).then_some(these.len())?,
                };
                let spot = facts.text.at.get(i)?;
                // read from the file itself, not out of a macro's argument
                // (the file then stands at it, or right behind it)
                let (site, span) = (facts.text.site.get(i)?, spot.span);
                ((site.file, site.line) == (span.file, span.line)
                    && site.col.checked_sub(span.col).is_some_and(|d| d <= 1))
                .then_some(())?;
                Some(Row {
                    file: f,
                    whole: at..at + len,
                    modes: Some(spot.modes),
                    certain: spot.certain,
                    ..Row::default()
                })
            }));
        }
        if find.space {
            out.extend(facts.spaces.iter().filter_map(|(span, modes)| {
                let (f, at) = self.at(*span)?;
                let row = Row { file: f, whole: at..at + 1, modes: Some(*modes), certain: true, ..Row::default() };
                (self.text(f, &row.whole) == " ").then_some(row)
            }));
        }
        if let Some(want) = &find.token {
            out.extend(self.tokens(want));
        }
        if find.math {
            out.extend(self.math());
        }
        for (want, rows) in [(&find.row, true), (&find.table, false)] {
            let Some(want) = want else { continue };
            for e in self.envs.iter().filter(|e| e.1 == *want) {
                let Some((table, full)) = self.table(e) else { continue };
                out.extend(if rows { full } else { vec![table] });
            }
        }
        if let Some(want) = &find.line {
            let magic =
                |f: &Source| crate::plugins::magic::scan(f.text.body()).into_iter().map(|m| m.line as u32).collect();
            let magic: Vec<Vec<u32>> = self.files.iter().map(magic).collect();
            for ((id, line), read) in facts.lines.iter() {
                let Some(f) = self.files.iter().position(|f| f.id == *id) else { continue };
                let text = &self.files[f].text;
                let Some(from) = text.offset(Pos::new(*line, 1)) else { continue };
                let whole = from..from + text.line(*line).len();
                let mut parts = BTreeMap::from([("end", whole.end..whole.end)]);
                let comment = read.comment.and_then(|c| text.offset(Pos::new(*line, c)));
                parts.extend(comment.map(|c| ("comment", c..whole.end)));
                let kind = match comment {
                    Some(_) => "comment",
                    None if text.line(*line).trim().is_empty() => "blank",
                    None => "text",
                };
                // The runner reads the first, satex and the editors the others.
                let told = text.line(*line).starts_with("%!") || magic[f].contains(line);
                if is(want, kind) && !told {
                    out.push(Row { file: f, whole, parts, certain: true, ..Row::default() });
                }
            }
        }
        out.sort_by_key(|r| (r.file, r.whole.start, r.parts.get("key").map(|k| k.start)));
        out.dedup_by(|b, a| {
            let same = (a.file, &a.whole, &a.parts) == (b.file, &b.whole, &b.parts);
            if same {
                (a.certain, a.modes) = (a.certain && b.certain, a.modes.zip(b.modes).map(|(x, y)| x.union(y)));
            }
            same
        });
        out
    }

    /// An entry of a `.bib` file: `@book{key,`.
    fn entry(&self, span: Span, key: &str) -> Option<Row> {
        let (f, at) = self.at(span)?;
        let body = self.files[f].text.body();
        let start = at + body[at..].find(key).filter(|n| !body[at..at + n].contains('\n'))?;
        let parts = BTreeMap::from([("key", start..start + key.len())]);
        Some(Row {
            file: f,
            whole: at..start + key.len(),
            parts,
            key: key.to_string(),
            certain: true,
            ..Row::default()
        })
    }

    /// Where `rows` name `key`: the characters, or the whole row where its text does not spell it.
    fn used(&self, rows: &[Row], key: &str, part: &str) -> Vec<(usize, Range<usize>, bool)> {
        let mut out: Vec<_> = (rows.iter().filter(|r| r.key == key))
            .map(|r| (r.file, r.parts.get(part).unwrap_or(&r.whole).clone(), r.parts.contains_key(part)))
            .collect();
        out.sort_by_key(|u| (u.0, u.1.start));
        out.dedup();
        out
    }

    /// The calls and environments of the document whose meaning the package `name` made.
    fn uses_of_package(&self, name: &str, after: usize) -> Vec<(usize, Range<usize>, bool)> {
        let facts = &self.a.facts;
        let package = self.a.interner.lookup(name);
        let made: BTreeSet<&str> =
            facts.defs.iter().filter(|d| d.package == package).map(|d| self.a.interner.name(d.name)).collect();
        let calls = facts.expansions.iter().filter_map(|e| {
            let name = self.a.interner.name(e.name);
            (package.is_some() && made.contains(name)).then(|| self.spelled(e.span, name)).flatten()
        });
        let envs =
            self.envs.iter().filter(|e| package.is_some() && made.contains(e.1.as_str())).map(|e| (e.0, e.2.clone()));
        let mut out: Vec<_> = calls.chain(envs).filter(|(_, r)| r.start >= after).map(|(f, r)| (f, r, true)).collect();
        out.sort_by_key(|u| (u.0, u.1.start));
        out
    }

    /// Live characters `want`: tokens of a line the run read, not typeset as they stand.
    fn tokens(&self, want: &str) -> Vec<Row> {
        let mut out = Vec::new();
        for (f, file) in self.files.iter().enumerate() {
            for (i, (l, r)) in file.lexemes.iter().enumerate() {
                let live = self.text(f, r) == want
                    && self.a.facts.lines.contains_key(&(file.id, l.start.line))
                    && !self.set.contains_key(&(f, r.start));
                if !live {
                    continue;
                }
                let rest = &file.lexemes[i + 1..];
                let script = match self.group(rest, '{') {
                    Some((g, _)) => Some(r.start..g.end),
                    None => rest
                        .first()
                        .filter(|(l, _)| matches!(l.tok, Tok::Chr(_, Catcode::Letter | Catcode::Other)))
                        .map(|(_, g)| r.start..g.end),
                };
                let parts = script.into_iter().map(|s| ("script", s)).collect();
                out.push(Row { file: f, whole: r.clone(), parts, certain: true, ..Row::default() });
            }
        }
        out
    }

    /// Inline formulas: a `$` and the next one of the same paragraph, no `$$`.
    fn math(&self) -> Vec<Row> {
        let all = self.tokens("$");
        let mut out = Vec::new();
        let mut i = 0;
        while let Some([open, close]) = all.get(i..i + 2) {
            let inner = open.whole.end..close.whole.start;
            let text = self.text(open.file, &inner);
            i += 1;
            if open.file != close.file || inner.is_empty() || text.contains("\n\n") {
                continue;
            }
            i += 1;
            let parts =
                BTreeMap::from([("open", open.whole.clone()), ("inner", inner), ("close", close.whole.clone())]);
            out.push(Row {
                file: open.file,
                whole: open.whole.start..close.whole.end,
                parts,
                certain: true,
                ..Row::default()
            });
        }
        out
    }

    /// A `tabular`-like environment, `[pos]{spec}` after its `\begin`: itself, and its rows with as many cells as columns.
    fn table(&self, (f, key, begin, end): &Env) -> Option<(Row, Vec<Row>)> {
        let rest = self.from(*f, begin.end);
        let rest = self.group(rest, '[').map_or(rest, |(_, after)| after);
        let (spec, mut rest) = self.group(rest, '{')?;
        let (mut columns, mut letter) = (0usize, None);
        let mut cells = self.from(*f, spec.start + 1);
        while let Some(((l, r), after)) = cells.split_first().filter(|((_, r), _)| r.end < spec.end) {
            cells = after;
            let Tok::Chr(c, _) = l.tok else { return None };
            match c {
                'l' | 'c' | 'r' => (columns, letter) = (columns + 1, Some(r.clone())),
                'p' | 'm' | 'b' => {
                    (columns, letter) = (columns + 1, None);
                    cells = self.group(cells, '{')?.1;
                }
                '@' | '!' | '>' | '<' => cells = self.group(cells, '{')?.1,
                '|' | ' ' => {}
                _ => return None,
            }
        }
        let mut full = Vec::new();
        let (mut cut, mut nested, mut merged, mut last) = (0usize, 0usize, false, spec.end);
        while let Some(((l, r), after)) = rest.split_first().filter(|((_, r), _)| r.end <= end.start) {
            rest = after;
            let text = self.text(*f, r).trim_end();
            match (l.tok, text) {
                (Tok::Chr(_, Catcode::Begin), _) | (_, "\\begin") => nested += 1,
                (Tok::Chr(_, Catcode::End), _) | (_, "\\end") => nested = nested.saturating_sub(1),
                (_, "&") if nested == 0 => cut += 1,
                (_, "\\multicolumn") => merged = true,
                (_, "\\\\" | "\\tabularnewline") if nested == 0 => {
                    if cut + 1 == columns && !merged && columns > 1 {
                        let parts = BTreeMap::from([("last", last..last), ("sep", r.start..r.start + text.len())]);
                        full.push(Row { file: *f, whole: last..r.end, parts, certain: true, ..Row::default() });
                    }
                    (cut, merged) = (0, false);
                }
                _ => {}
            }
            if !matches!(l.tok, Tok::Chr(_, Catcode::Space)) {
                last = r.start + text.len();
            }
        }
        let parts = letter.into_iter().map(|c| ("column", c)).collect();
        let lines = full.iter().map(|r| (*f, self.line((*f, r.whole.start)))).collect();
        let table =
            Row { file: *f, whole: begin.clone(), parts, key: key.clone(), certain: true, lines, ..Row::default() };
        Some((table, full))
    }

    /// Why `op` leaves `row` out, if it does.
    fn skip(&self, op: &Op, row: &Row, refs: &BTreeSet<(usize, usize)>) -> Option<&'static str> {
        let (keep, f, at) = (&op.keep, row.file, row.whole.start);
        let (file, main) = (&self.files[f], self.files[f].id == self.a.main_file);
        let allowed = |g: &str| op.allow.iter().any(|a| a == g);
        let near = |want: &str, text: &str, at: usize| match want {
            "digit" => text.starts_with(|c: char| c.is_ascii_digit()),
            "letter" => text.starts_with(|c: char| c.is_ascii_alphabetic()),
            "space" => text.starts_with(' '),
            "word" => text.strip_prefix(' ').is_some_and(|t| t.starts_with(|c: char| c.is_ascii_alphabetic())),
            "end" => text.is_empty() || text.starts_with('\n'),
            "ref" => refs.contains(&(f, at)),
            these => text.starts_with(these),
        };
        let body = file.text.body();
        let before: String = body[..at].chars().next_back().into_iter().collect();
        let within = |names: &[String]| self.env(f, at).is_some_and(|e| names.contains(&e.1));
        let mode = |want: &str, m: Modes| match want {
            "text" => m.without(Modes::ANY_HORIZONTAL).is_empty(),
            "math" => m.without(Modes::ANY_MATH).is_empty(),
            _ => m.without(Modes::ANY_VERTICAL).is_empty(),
        };
        let arg = row.parts.get("arg").map_or(0, |a| self.text(f, a).chars().count().saturating_sub(2));
        let held = |these: &str| {
            let of = row.parts.get("inner").or(row.parts.get("body"));
            of.is_some_and(|r| self.text(f, r).contains(|c: char| these.contains(c)))
        };
        let out = match () {
            _ if keep.part.as_deref().is_some_and(|p| (p == "body") != (!main || at >= self.body)) => "other part",
            _ if keep.file.as_deref().is_some_and(|k| (k == "main") != main || !main && !file.name.ends_with(k)) => {
                "other file"
            }
            _ if keep.mode.as_deref().zip(row.modes).is_some_and(|(w, m)| !mode(w, m)) => "other mode",
            _ if !keep.env.is_empty() && !within(&keep.env) || within(&keep.not_env) => "other environment",
            _ if !keep.is.is_empty() && !keep.is.contains(&row.key) || keep.not.contains(&row.key) => "named out",
            _ if row.args < keep.args || arg < keep.long => "too few arguments",
            _ if keep.used && row.uses.is_empty() => "unused",
            _ if keep.before.as_deref().is_some_and(|w| !near(w, &before, at)) => "other neighbor",
            _ if keep.after.as_deref().is_some_and(|w| !near(w, &body[row.whole.end..], row.whole.end)) => {
                "other neighbor"
            }
            _ if keep.follows.is_some() && self.previous(row).map(|p| p.key) != keep.follows => "other neighbor",
            _ if keep.has.as_deref().is_some_and(|w| !held(w)) => "without it",
            _ if !allowed("in-definition") && self.bodies.iter().any(|(g, b)| *g == f && b.contains(&at)) => {
                "in a definition"
            }
            _ if !allowed("uncertain") && (!row.certain || self.unsure.contains(&(f, self.line((f, at))))) => {
                "uncertain"
            }
            _ => return None,
        };
        Some(out)
    }

    /// The call that ends right before `row`, spaces aside.
    fn previous(&self, row: &Row) -> Option<Row> {
        let before = self.text(row.file, &(0..row.whole.start)).trim_end().len();
        let calls = self.calls.iter().filter(|c| c.file == row.file && c.whole.start < row.whole.start);
        // the run does not see every argument a command reads (`\caption`): the groups behind it are its own
        let ends = |c: &&Row| c.whole.end == before || self.arguments(c.file, c.whole.end, "[{").1 == before;
        let mut call = calls.clone().find(|c| c.whole.end == before).or_else(|| calls.into_iter().find(ends))?.clone();
        call.whole.end = before;
        Some(call)
    }

    /// The lines of `whole` when nothing else stands on them, with their ends.
    fn lines(&self, file: usize, whole: &Range<usize>) -> Option<Range<usize>> {
        let body = self.files[file].text.body();
        let from = body[..whole.start].rfind('\n').map_or(0, |n| n + 1);
        let to = body[whole.end..].find('\n').map_or(body.len(), |n| whole.end + n + 1);
        (body[from..whole.start].trim().is_empty() && body[whole.end..to].trim().is_empty()).then_some(from..to)
    }

    /// The part `at` of `row`: its file and characters.
    fn part(&self, row: &Row, at: &str) -> Option<(usize, Range<usize>)> {
        let r = match at {
            "whole" => row.whole.clone(),
            "before" => row.whole.start..row.whole.start,
            "after" => row.whole.end..row.whole.end,
            // of several packages in one call the line stands for all of them
            "line" if row.parts.contains_key("key") && !row.parts.contains_key("single") => return None,
            "previous" => self.previous(row)?.whole.clone(),
            "line" => self.lines(row.file, &row.whole)?,
            "document" => {
                return Some((self.files.iter().position(|f| f.id == self.a.main_file)?, self.body..self.body));
            }
            part => row.parts.get(part)?.clone(),
        };
        Some((row.file, r))
    }

    /// The text `put` leaves at `at`: `{part}` filled from the row.
    fn fill(&self, put: &Put, row: &Row, old: &str, other: Option<&str>) -> Result<String, &'static str> {
        let (mut out, mut rest) = (String::new(), put.replace.as_str());
        while let Some((before, after)) = rest.split_once('{') {
            let Some((part, tail)) =
                after.split_once('}').filter(|(p, _)| p.chars().all(|c| c.is_ascii_lowercase()) && !p.is_empty())
            else {
                out.push_str(before);
                out.push('{');
                rest = after;
                continue;
            };
            out.push_str(before);
            out += &match part {
                "other" => other.ok_or("no other")?.to_string(),
                "swap" => swapped(old).ok_or("nothing to swap")?,
                part => {
                    let (f, r) = self.part(row, part).ok_or("no such part")?;
                    self.text(f, &r).to_string()
                }
            };
            rest = tail;
        }
        Ok(out + rest)
    }

    /// The mutant `op` makes of `row`, or why there is none.
    fn mutant(&self, op: &Op, row: &Row, rows: &[Row]) -> Result<Site, &'static str> {
        let mut edits: Vec<Edit> = Vec::new();
        let mut moved = None;
        let other = rows.iter().find(|r| r.key != row.key && !r.key.is_empty());
        for put in op.put.all() {
            let missing = match put.at.as_str() {
                "line" => "not alone on its line",
                "key" | "name" => "built",
                _ => "no such part",
            };
            let (f, r) = self.part(row, &put.at).ok_or(missing)?;
            let old = self.text(f, &r).to_string();
            let new = self.fill(put, row, &old, other.map(|o| o.key.as_str()))?;
            if old == new {
                return Err("nothing changes");
            }
            let known = |name: &str| {
                let sym = self.a.interner.lookup(name);
                sym.is_some_and(|s| !matches!(self.a.env.meaning(s), Meaning::Undefined))
            };
            if put.at == "name" && known(&new) {
                return Err("a name in use");
            }
            if old.is_empty() || !r.is_empty() && new.len() > old.len() && new.contains(&old) && new.contains('\n') {
                moved = Some((f, r.start + if old.is_empty() { 0 } else { old.len() }));
            }
            if put.uses {
                for (g, u, spelled) in &row.uses {
                    if !spelled {
                        return Err("built");
                    }
                    edits.push(Edit {
                        file: self.files[*g].name.clone(),
                        at: u.start,
                        old: old.clone(),
                        new: new.clone(),
                    });
                }
            }
            edits.push(Edit { file: self.files[f].name.clone(), at: r.start, old, new });
        }
        edits.sort_by(|a, b| (&b.file, b.at).cmp(&(&a.file, a.at)));
        edits.dedup();
        let at = |f: usize, at: usize| {
            (
                self.files[f].name.clone(),
                shifted(&edits, &self.files[f].name, self.files[f].text.body(), self.line((f, at))),
            )
        };
        let site = at(row.file, row.whole.start);
        let each = |us: &[(usize, Range<usize>, bool)]| -> Vec<(String, u32)> {
            us.iter().map(|u| at(u.0, u.1.start)).collect()
        };
        let new = |(f, o): (usize, usize)| {
            let base = &self.files[f];
            let before: isize = (edits.iter().filter(|e| {
                e.file == base.name
                    && e.at < o
                    && e.at + e.old.len() <= o
                    && !(e.new.contains(&e.old) && !e.old.is_empty())
            }))
            .map(|e| lines(&e.new) - lines(&e.old))
            .sum();
            (base.name.clone(), (self.line((f, o)) as isize + before) as u32)
        };
        let mut places = BTreeMap::from([("site", vec![site.clone()]), ("use", each(&row.uses))]);
        places.insert(
            "rows",
            row.lines.iter().map(|(f, l)| at(*f, self.files[*f].text.offset(Pos::new(*l, 1)).unwrap_or(0))).collect(),
        );
        places.extend(moved.map(|m| ("new", vec![new(m)])));
        let first = other.filter(|o| o.file == row.file).map(|o| at(o.file, o.whole.start));
        places.insert("later", vec![first.into_iter().chain([site]).max_by_key(|p| p.1).expect("the site")]);
        let main = &self.files[self.files.iter().position(|f| f.id == self.a.main_file).ok_or("no main file")?];
        let last = main.text.pos(main.text.body().trim_end().len()).line;
        places.insert("end", vec![(main.name.clone(), shifted(&edits, &main.name, main.text.body(), last))]);
        let from = self.files[row.file].text.pos(row.parts.get("key").unwrap_or(&row.whole).start);
        let file = self.files[row.file].name.clone();
        Ok(Site {
            mutant: Mutant { op: op.id.clone(), v: op.v, file, line: from.line, col: from.col, edits, class: op.class },
            places,
        })
    }
}

fn lines(text: &str) -> isize {
    text.matches('\n').count() as isize
}

/// Where line `line` of `file` (whose text is `body`) stands after `edits`.
fn shifted(edits: &[Edit], file: &str, body: &str, line: u32) -> u32 {
    let start = body.split_inclusive('\n').take(line.saturating_sub(1) as usize).map(str::len).sum::<usize>();
    let above = edits.iter().filter(|e| e.file == file && (e.at < start || e.at == start && e.old.is_empty()));
    let moved: isize = above.map(|e| lines(&e.new) - lines(&e.old)).sum();
    (line as isize + moved).max(1) as u32
}

/// `text` with the first two neighbors that differ swapped, its first character kept.
fn swapped(text: &str) -> Option<String> {
    let mut chars: Vec<char> = text.chars().collect();
    let i = (1..chars.len().saturating_sub(1)).find(|&i| chars[i] != chars[i + 1])?;
    chars.swap(i, i + 1);
    Some(chars.into_iter().collect())
}

/// How often an operator left a row out, by reason.
pub type Skips = BTreeMap<(String, &'static str), usize>;

/// The mutants `op` makes of the document, in document order.
pub fn sites(base: &Base, op: &Op, skips: &mut Skips) -> Vec<Site> {
    let rows = base.rows(&op.find);
    let refs: BTreeSet<(usize, usize)> =
        match [&op.keep.before, &op.keep.after].iter().any(|w| w.as_deref() == Some("ref")) {
            true => {
                let find = Find { occurrence: Some(OccKind::Ref.as_str().into()), ..Find::default() };
                base.rows(&find).iter().map(|r| (r.file, r.whole.start)).collect()
            }
            false => BTreeSet::new(),
        };
    let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut out = Vec::new();
    for row in &rows {
        let made = match base.skip(op, row, &refs) {
            Some(why) => Err(why),
            None => {
                let once = op.keep.once.as_deref().map(|per| match per {
                    "line" => base.line((row.file, row.whole.start)) as usize,
                    "env" => base.env(row.file, row.whole.start).map_or(0, |e| e.2.start),
                    _ => 0,
                });
                match once.is_none_or(|per| seen.insert((row.file, per))) {
                    true => base.mutant(op, row, &rows),
                    false => Err("not the first"),
                }
            }
        };
        match made {
            Ok(site) => out.push(site),
            Err(why) => *skips.entry((op.id.clone(), why)).or_default() += 1,
        }
    }
    out
}

/// The text of the page, a line per paragraph.
pub fn page(analysis: &Analysis) -> String {
    let mut out = String::from("page|");
    crate::queries::query::typeset_each(analysis, &mut |r| {
        out.push_str(r.get("text").and_then(|t| t.as_str()).unwrap_or_default());
        out.push('\n');
    });
    out
}

/// What `satex lint` reports in the document's own files.
pub fn found(analysis: &Analysis) -> Vec<Found> {
    found_in(&crate::linter::lint_document(analysis), &crate::project::paths::dir_of(analysis.main_path()))
}

/// The findings `rows` of a lint of the document in `dir`.
pub fn found_in(rows: &[crate::queries::query::Record], dir: &Path) -> Vec<Found> {
    let text =
        |r: &crate::queries::query::Record, k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let number =
        |r: &crate::queries::query::Record, k: &str| r.get(k).and_then(|v| v.as_u64()).unwrap_or_default() as u32;
    let mut out: Vec<Found> = (rows.iter())
        .map(|r| {
            let file = |r: &crate::queries::query::Record| {
                let path = text(r, "path");
                Path::new(&path).strip_prefix(dir).map_or(path.clone(), |p| p.to_string_lossy().into_owned())
            };
            let about = r.get("related").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|p| p.as_object());
            let related = about.map(|p| (file(p), number(p, "line"))).collect();
            let file = file(r);
            let (code, severity, message) = (text(r, "code"), text(r, "severity"), text(r, "message"));
            Found { code, severity, file, line: number(r, "line"), col: number(r, "col"), message, related }
        })
        .collect();
    out.sort();
    out
}

/// A finding without what an edit elsewhere moves: its place in the line, and the numbers it counts.
type Key = (String, String, String, u32, String);

fn key(f: &Found) -> Key {
    let mut message = String::new();
    for c in f.message.chars() {
        match c.is_ascii_digit() {
            true if message.ends_with('#') => {}
            true => message.push('#'),
            false => message.push(c),
        }
    }
    (f.code.clone(), f.severity.clone(), f.file.clone(), f.line, message)
}

const ERROR: &str = "error";

/// What contradicts the operator's claim or TeX's word in the findings of a mutant. Empty: SaTeX is right.
pub fn verdict(op: &Op, site: &Site, tex: &Tex, doc: &Doc, base: &Step, step: &Step) -> Vec<(Kind, String)> {
    let m = &site.mutant;
    let shift = |f: &Found| {
        let body = doc.files.get(&f.file).map_or("", String::as_str);
        Found { line: shifted(&m.edits, &f.file, body, f.line), ..f.clone() }
    };
    let mut gone: Vec<Key> = base.found.iter().map(|f| key(&shift(f))).collect();
    let mut added: Vec<Key> = step.found.iter().map(key).collect();
    added.retain(|f| match gone.iter().position(|g| g == f) {
        Some(i) => {
            gone.swap_remove(i);
            false
        }
        None => true,
    });
    let said = |f: &Key| format!("{}:{}: {} {}: {}", f.2, f.3, f.1, f.0, f.4);
    let mut out = Vec::new();
    // TeX's word, whatever the operator claims
    let errs: Vec<&Key> = added.iter().filter(|f| f.1 == ERROR).collect();
    let named = match tex {
        Tex::Error { file, line, .. } => Some((file.clone(), *line)),
        _ => None,
    };
    let causes = site.places.values().flatten().chain(&named);
    let blamed: BTreeSet<&(String, u32)> = causes.collect();
    match tex {
        Tex::Error { line, text, .. } if !errs.iter().any(|f| blamed.contains(&(f.2.clone(), f.3))) => {
            let at = errs.first().map_or(String::new(), |f| format!(" (its first: {})", said(f)));
            out.push((
                if errs.is_empty() { Kind::Missed } else { Kind::Moved },
                format!("TeX's error on line {line}, {text:?}, is none of SaTeX's{at}"),
            ));
        }
        Tex::Error { .. } => {}
        _ => out.extend(errs.first().map(|f| (Kind::Extra, format!("TeX raises no error: {}", said(f))))),
    }
    if op.expect.any {
        return out;
    }
    let at = |place: &str| -> Vec<(String, u32)> {
        match place {
            "tex" => named.iter().cloned().collect(),
            place => site.places.get(place).cloned().unwrap_or_default(),
        }
    };
    let mut wanted = vec![false; added.len()];
    for add in &op.expect.add {
        let codes = add.code.all();
        let right = |f: &Key| codes.iter().any(|c| *c == f.0 || c == ERROR && f.1 == ERROR);
        let mut missing = Vec::new();
        let hit = add.at.all().iter().any(|place| {
            let lines = at(place);
            let lost: Vec<_> = (lines.iter())
                .filter(|(file, line)| !added.iter().any(|f| right(f) && (&f.2, f.3) == (file, *line)))
                .collect();
            for (i, f) in added.iter().enumerate() {
                wanted[i] |= right(f) && lines.contains(&(f.2.clone(), f.3));
            }
            missing.extend(lost.iter().map(|(file, line)| format!("{file}:{line}")));
            lost.is_empty() && !lines.is_empty()
        });
        if !hit {
            let elsewhere: Vec<String> = added.iter().filter(|f| right(f)).map(said).collect();
            let kind = if elsewhere.is_empty() { Kind::Missed } else { Kind::Moved };
            out.push((
                kind,
                format!(
                    "{} at {} ({}){}",
                    codes.join("/"),
                    add.at.all().join("/"),
                    missing.join(" "),
                    elsewhere.first().map_or(String::new(), |e| format!(", but {e}"))
                ),
            ));
        }
    }
    // what follows the first error is its echo
    let first = errs.iter().map(|f| f.3).chain(blamed.iter().map(|p| p.1)).min().unwrap_or(u32::MAX);
    let excused = |f: &Key| {
        let consequence = op.expect.info && f.1 != ERROR && f.1 != "warning";
        consequence || op.expect.may.contains(&f.0) || op.expect.after && (f.3 >= first || f.2 != m.file)
    };
    let extra = added.iter().zip(&wanted).filter(|(f, w)| !**w && !excused(f));
    out.extend(extra.map(|(f, _)| (Kind::Extra, said(f))));
    out.extend(gone.iter().filter(|f| !excused(f)).map(|f| (Kind::Lost, said(f))));
    if m.class == Class::Nothing {
        let page = |s: &Step| s.said.iter().find(|l| l.starts_with("page|")).cloned();
        if let (Some(a), Some(b)) = (page(base), page(step))
            && a != b
        {
            let (was, is) = a.lines().zip(b.lines()).find(|(a, b)| a != b).unwrap_or((a.as_str(), b.as_str()));
            out.push((Kind::Extra, format!("the page changes: {was:?} becomes {is:?}")));
        }
    }
    out
}

/// What a sweep over a document did.
#[derive(Default)]
pub struct Swept {
    pub failures: Vec<Failure>,
    /// Failures an entry of the ledger covers, by the entry's row.
    pub known: BTreeMap<usize, usize>,
    pub mutants: usize,
    pub skips: Skips,
    /// Mutants per operator.
    pub sites: BTreeMap<String, usize>,
    /// Steps run, and those fresh runs take, over all resumed steps.
    pub ran: (u64, u64),
}

/// Every mutant of `doc` that `pick` takes, applied and undone on `runner`, its findings held against operator and truth.
/// A wrong one is run again fresh: right then, the kept state is at fault.
pub fn sweep(
    doc: &Doc,
    base: &Base,
    corpus: &Corpus,
    pick: &dyn Fn(&Mutant) -> bool,
    runner: &mut dyn Runner,
) -> Swept {
    let mut out = Swept::default();
    let truth = corpus.truth.get(&doc.id);
    let fail = |kind, chain, what| Failure { doc: doc.id.clone(), chain, kind, what };
    let Some(truth) = truth.filter(|t| t.hash == super::truth::hash(doc)) else {
        out.failures.push(fail(
            Kind::Stale,
            vec![],
            format!("no truth for this text: satex-oracle --mutants record {}", doc.id),
        ));
        return out;
    };
    let mut all: Vec<(&Op, Site)> = Vec::new();
    let mut held: BTreeSet<usize> = BTreeSet::new();
    for op in &corpus.ops {
        if truth.ops.get(&op.id) != Some(&op.v) {
            out.failures.push(fail(
                Kind::Stale,
                vec![],
                format!("{} changed: satex-oracle --mutants record {}", op.id, doc.id),
            ));
            continue;
        }
        let found = sites(base, op, &mut out.skips);
        out.sites.insert(op.id.clone(), found.len());
        all.extend(found.into_iter().map(|s| (op, s)));
    }
    all.sort_by_key(|(_, s)| (s.mutant.class == Class::Global, s.mutant.edits.first().map(|e| (e.file.clone(), e.at))));
    let clean = runner.base().clone();
    let mut failures = Vec::new();
    for (op, site) in &all {
        let m = &site.mutant;
        let Some(i) = truth.row(m) else {
            failures.push(fail(Kind::Unrecorded, vec![m.clone()], "no truth recorded for this place".into()));
            continue;
        };
        held.insert(i);
        let row = &truth.rows[i];
        if row.refuted || !pick(m) {
            continue;
        }
        let step = runner.edit(&m.edits);
        out.mutants += 1;
        if let Some(w) = &step.work {
            out.ran = (out.ran.0 + w.ran, out.ran.1 + w.all);
        }
        let wrong = verdict(op, site, &row.tex, doc, &clean, &step);
        let kept = step.work.is_some() && !wrong.is_empty() && {
            verdict(op, site, &row.tex, doc, &clean, &runner.fresh()).is_empty()
        };
        failures.extend(
            wrong
                .into_iter()
                .map(|(kind, what)| fail(if kept { Kind::Incremental } else { kind }, vec![m.clone()], what)),
        );
        runner.undo();
    }
    let ran: BTreeSet<&str> =
        corpus.ops.iter().filter(|o| truth.ops.get(&o.id) == Some(&o.v)).map(|o| o.id.as_str()).collect();
    for (i, row) in truth.rows.iter().enumerate().filter(|(i, r)| !held.contains(i) && ran.contains(r.op.as_str())) {
        let what = format!(
            "{}@{}:{}:{}, recorded as {:?} → {:?}, is no place any more (row {i})",
            row.op, row.file, row.line, row.col, row.old, row.new
        );
        failures.push(fail(Kind::SiteLost, vec![], what));
    }
    for f in failures {
        match corpus.known.iter().position(|k| k.covers(&f)) {
            Some(k) => *out.known.entry(k).or_default() += 1,
            None => out.failures.push(f),
        }
    }
    out
}

/// Operators, documents, truth and ledger of a checkout.
pub struct Corpus {
    pub ops: Vec<Op>,
    pub docs: Vec<Doc>,
    pub truth: BTreeMap<String, Truth>,
    pub known: Vec<Known>,
}

impl Corpus {
    pub fn read(root: &Path) -> Result<Corpus, String> {
        let text = |p: &str| std::fs::read_to_string(root.join(p)).map_err(|e| format!("{p}: {e}"));
        let docs = super::truth::documents(root);
        let truth =
            docs.iter().filter_map(|d| Some((d.id.clone(), Truth::read(&super::truth::path(root, &d.id))?))).collect();
        Ok(Corpus {
            ops: operators(&text("tests/mutants/operators.yaml")?)?,
            docs,
            truth,
            known: super::truth::ledger(&text("tests/mutants/known.tsv")?)?,
        })
    }
}

/// Every edit on a run of its own.
pub struct Fresh {
    dir: PathBuf,
    main: String,
    disk: Files,
    states: Vec<Files>,
    cfg: Rc<Config>,
    pub analysis: Rc<Analysis>,
    base: Step,
}

impl Fresh {
    /// `doc` written to `dir` and run with `cfg`.
    pub fn new(doc: &Doc, dir: &Path, cfg: Config) -> std::io::Result<Fresh> {
        write(dir, &doc.files)?;
        let (cfg, files) = (Rc::new(cfg), doc.files.clone());
        let analysis = Rc::new(analyze(dir, &doc.main, &files, &files, &cfg));
        let base = step(&analysis);
        Ok(Fresh {
            dir: dir.to_path_buf(),
            main: doc.main.clone(),
            disk: files.clone(),
            states: vec![files],
            cfg,
            analysis,
            base,
        })
    }

    fn now(&self) -> &Files {
        self.states.last().unwrap_or(&self.disk)
    }
}

/// `files` below `dir`.
pub fn write(dir: &Path, files: &Files) -> std::io::Result<()> {
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(crate::project::paths::dir_of(&path))?;
        std::fs::write(path, text)?;
    }
    Ok(())
}

/// A run of `files`, which stand in `dir` as `disk`. What differs stays in the overlay until [`step`] has linted it:
/// rules read the files too.
fn analyze(dir: &Path, main: &str, disk: &Files, files: &Files, cfg: &Config) -> Analysis {
    for (name, text) in files.iter().filter(|(n, t)| disk.get(*n) != Some(t)) {
        crate::project::overlay::set(&dir.join(name), text.clone());
    }
    let mut checkpoints = Checkpoints::new(cfg);
    Machine::build(&mut checkpoints, &files[main], &dir.join(main), cfg, false)
}

/// What `analysis` found and said; the overlay of its run goes with it.
fn step(analysis: &Analysis) -> Step {
    let step = Step {
        found: found(analysis),
        said: vec![format!("steps|{}", analysis.tex_steps()), page(analysis)],
        ..Step::default()
    };
    crate::project::overlay::clear();
    step
}

impl Runner for Fresh {
    fn base(&self) -> &Step {
        &self.base
    }

    fn edit(&mut self, edits: &[Edit]) -> Step {
        self.states.push(apply(self.now(), edits));
        self.fresh()
    }

    /// The step before is not run again: its texts are those of a run made already.
    fn undo(&mut self) -> Step {
        self.states.pop();
        match self.states.len() {
            1 => self.base.clone(),
            _ => self.fresh(),
        }
    }

    fn fresh(&mut self) -> Step {
        step(&analyze(&self.dir, &self.main, &self.disk, self.now(), &self.cfg))
    }
}
