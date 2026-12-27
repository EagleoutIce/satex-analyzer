//! Quick-fixes: text edits that repair a finding. A span gives only where a command starts; the extent
//! of the change is read from the source there, tokenized as TeX's mouth tokenizes it.

use crate::fixed::HashMap;
use crate::util::ends::Ends as _;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::Path;
use std::rc::Rc;

use crate::analysis::facts::{CsnameRole, Definition, Load, Quantity};
use crate::analysis::machine::Analysis;
use crate::engine::builtins::{LoadKind, Primitive};
use crate::engine::tex::{Catcode, CatcodeTable, FileId, Interner, Mouth, Span, Sym, Tok};

use crate::text::Reads;
pub use crate::text::{Edit, Pos, Text};

/// Whether a fix can be applied unchecked. `Safe` keeps what the page reads, its words apart as before
/// (`tests/it/safe_fixes.rs` compares the pages). `Unsafe`
/// may not, or may change what the document means (a package deleted for its side effects, say).
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Applicability {
    Safe,
    Unsafe,
}

impl Applicability {
    pub fn as_str(self) -> &'static str {
        match self {
            Applicability::Safe => "safe",
            Applicability::Unsafe => "unsafe",
        }
    }

    pub fn parse(text: &str) -> Option<Applicability> {
        [Applicability::Safe, Applicability::Unsafe].into_iter().find(|a| a.as_str() == text)
    }
}

/// A rule's prose, and the edits that carry it out when the fix is mechanical.
#[derive(Clone)]
pub struct Fix {
    pub description: String,
    pub applicability: Applicability,
    pub edits: Vec<Edit>,
}

impl Fix {
    pub fn new(description: impl Into<String>, applicability: Applicability, edits: Option<Vec<Edit>>) -> Fix {
        Fix { description: description.into(), applicability, edits: edits.unwrap_or_default() }
    }

    /// What to do where no edit can be made.
    pub fn advice(description: impl Into<String>) -> Fix {
        Fix::new(description, Applicability::Unsafe, None)
    }
}

/// An answer and what it stands on.
type Based<T> = (T, Rc<super::kept::Basis>);

/// The files the fixes read, each once, through the overlay so a rerun sees the edited text.
#[derive(Default)]
pub struct Sources {
    /// The files asked for since the last [`Sources::read`].
    read: RefCell<Vec<String>>,
    /// Whether what an answer hangs on is noted ([`Sources::basis`]).
    pub(super) noting: Cell<bool>,
    /// The answers the one being made hangs on.
    pub(super) made: RefCell<Vec<Rc<super::kept::Basis>>>,
    /// While noting: what reading the texts asked of the disk. The lines read of them say more.
    pub(super) disk: RefCell<Vec<crate::project::overlay::Read>>,
    /// The buffer opened last: the text a request is about.
    asked: RefCell<Option<String>>,
    texts: RefCell<HashMap<String, Option<Rc<Text>>>>,
    /// [`editable`] canonicalizes the file and each installation root, so it runs once per path, not per fix.
    editable: RefCell<HashMap<String, bool>>,
    /// [`Sources::shared`], once per path: it reads every document of the folders.
    shared: RefCell<HashMap<String, bool>>,
    /// The workspace folders searched for roots, each once.
    scans: RefCell<HashMap<std::path::PathBuf, Rc<crate::plugins::discovery::Discovery>>>,
    /// The texts of the files each found, by folder.
    found: RefCell<HashMap<std::path::PathBuf, Rc<crate::plugins::discovery::Texts>>>,
    cats: RefCell<HashMap<FileId, CatcodeTable>>,
    /// [`Edits::calls`], once per file and kind of load.
    calls: RefCell<HashMap<(FileId, bool), Based<Calls>>>,
    /// [`crate::linter::shared::takes_a_name`], once per package: every finding of a rule may plan its load.
    takes: RefCell<HashMap<String, Based<bool>>>,
}

/// A file a rule asked for, its text then (`None`: not there), and what the rule read of it.
#[derive(Clone)]
pub struct Read(String, Option<(Rc<Text>, Rc<Reads>)>);

impl Read {
    pub(super) fn path(&self) -> &str {
        &self.0
    }
}

impl Sources {
    /// `text` as the open buffer of `path`: what edits to the file are planned against, editable where it lies.
    pub fn open(&self, path: &str, text: &str) {
        self.texts.borrow_mut().insert(path.to_string(), Some(Rc::new(Text::new(text.to_string()))));
        self.editable.borrow_mut().insert(path.to_string(), true);
        *self.asked.borrow_mut() = Some(path.to_string());
    }

    pub fn get(&self, path: &str) -> Option<Rc<Text>> {
        let known = self.texts.borrow().get(path).cloned();
        let text = known.unwrap_or_else(|| {
            let read = || crate::project::overlay::read_to_string(Path::new(path)).ok();
            let text = match self.noting.get() {
                true => {
                    let (text, disk) = crate::project::overlay::held(read);
                    self.disk.borrow_mut().extend(disk);
                    text
                }
                false => read(),
            };
            let text = text.map(|t| Rc::new(Text::new(t)));
            self.texts.borrow_mut().insert(path.to_string(), text.clone());
            text
        });
        let mut read = self.read.borrow_mut();
        if !read.iter().any(|p| p == path) {
            read.push(path.to_string());
        }
        text
    }

    /// The files asked for or read since the last call, and what was read of each: what the rule that ran
    /// meanwhile hangs on.
    pub(crate) fn read(&self) -> Vec<Read> {
        let asked = self.read.take();
        let texts = self.texts.borrow();
        let read = texts.iter().filter_map(|(path, text)| {
            let text = text.as_ref().map(|t| (t.clone(), Rc::new(t.take_read())));
            let any = asked.contains(path) || text.as_ref().is_some_and(|(_, read)| read.any());
            any.then(|| Read(path.clone(), text))
        });
        read.collect()
    }

    /// Whether what was `read` of a file reads alike now (asked without noting it as read).
    pub(crate) fn same(&self, Read(path, was): &Read) -> bool {
        let asked = self.read.borrow().len();
        let now = self.get(path);
        self.read.borrow_mut().truncate(asked);
        match (was, now) {
            (Some((was, read)), Some(now)) => was.reads_alike(&now, read),
            (was, now) => was.is_none() && now.is_none(),
        }
    }

    pub fn editable(&self, analysis: &Analysis, path: &str) -> bool {
        if let Some(&known) = self.editable.borrow().get(path) {
            return known;
        }
        let known = editable(analysis, path);
        self.editable.borrow_mut().insert(path.to_string(), known);
        known
    }
}

impl Sources {
    /// Whether the fix `edit` may be applied: its file is editable, and an edit that deletes or rewrites
    /// text does not land in a file another document reads (a `.bib` two documents share).
    pub(crate) fn changeable(&self, analysis: &Analysis, edit: &Edit) -> bool {
        self.editable(analysis, &edit.path) && (edit.start == edit.end || !self.shared(analysis, &edit.path))
    }

    /// Whether a root of the workspace other than the analyzed one reads the file at `path`. The main file
    /// itself never asks, so a document with edits only there searches nothing. The search is the one `satex lint` makes for its roots, once per [`Sources`], with the run's own scan
    /// standing for the main file's folder.
    fn shared(&self, analysis: &Analysis, path: &str) -> bool {
        if let Some(&known) = self.shared.borrow().get(path) {
            return known;
        }
        let (file, main) = (Path::new(path), Path::new(analysis.file_name(analysis.main_file)));
        let known = !crate::project::paths::same_file(file, main)
            && {
                let own = match crate::project::paths::dir_of(main) {
                    dir if dir.as_os_str().is_empty() => std::env::current_dir().unwrap_or_default(),
                    dir => dir,
                };
                // only a workspace the document stands in: another folder says nothing about its readers
                let holds = |dir: &std::path::PathBuf| matches!((dir.canonicalize(), own.canonicalize()), (Ok(d), Ok(o)) if o.starts_with(&d));
                let mut folders: Vec<_> = crate::plugins::discovery::workspace().into_iter().filter(holds).collect();
                folders.push(own.clone());
                folders.dedup_by(|a, b| crate::project::paths::same_file(a, b));
                let read_by_other = |dir: &std::path::PathBuf, found: &crate::plugins::discovery::Discovery| {
                    let mut texts = self.found.borrow_mut();
                    let texts = texts
                        .entry(dir.clone())
                        .or_insert_with(|| Rc::new(crate::plugins::discovery::Texts::of(found)));
                    found.read_by_other(file, main, texts)
                };
                folders.iter().any(|dir| {
                    // the run looked at the folder alone where that is no project
                    let settings = &analysis.settings;
                    let whole = crate::plugins::discovery::depth_around(dir, settings) == settings.project.depth;
                    match whole && crate::project::paths::same_file(dir, &own) && settings.plugins.discovery {
                        true => read_by_other(dir, &analysis.plugins.discovery),
                        false => {
                            let mut scans = self.scans.borrow_mut();
                            let found = scans.entry(dir.clone()).or_insert_with(|| {
                                let walkers = analysis.settings.limits.walkers();
                                Rc::new(crate::plugins::discovery::scan_with(dir, walkers, &analysis.settings))
                            });
                            read_by_other(dir, found)
                        }
                    }
                })
            };
        self.shared.borrow_mut().insert(path.to_string(), known);
        known
    }
}

/// A file a fix may change: one of the project's, beside or below the main file, not in the TeX installation.
/// No literate source: a fix there would change every file docstrip makes of it.
pub fn editable(analysis: &Analysis, path: &str) -> bool {
    crate::util::work::did("editable");
    let path = Path::new(path);
    if crate::project::literate::Literate::of(path).is_some() {
        return false;
    }
    let Ok(canonical) = path.canonicalize() else { return false };
    let installed = analysis
        .distribution
        .roots
        .iter()
        .filter_map(|root| root.canonicalize().ok())
        .any(|root| canonical.starts_with(root));
    let main = analysis.main_path().canonicalize();
    let project = main.ok().map(|main| crate::project::paths::dir_of(&main));
    !installed && project.is_some_and(|root| canonical.starts_with(root))
}

/// One token as read from the source, with where it starts and ends.
#[derive(Clone, Debug)]
pub struct Lexeme {
    pub tok: Tok,
    pub start: Pos,
    pub end: Pos,
}

/// A call in a file's text: the file, its text, the command's name and its argument.
pub type Call = (String, Rc<Text>, String, Group);
type Calls = Rc<Vec<Call>>;

/// `line` on a line of its own after `end`: at the start of the next line, or right after `end` when more follows.
fn insert_after(path: String, text: &Text, end: Pos, line: &str) -> Vec<Edit> {
    let columns = text.columns(end.line);
    let rest: String = columns.iter().skip(end.col as usize - 1).collect();
    let (at, new) = match rest.trim_start().is_empty() || rest.trim_start().starts_with('%') {
        true if (end.line as usize) < text.line_count() => (Pos::new(end.line + 1, 1), format!("{line}\n")),
        true => (Pos::new(end.line, columns.len() as u32 + 1), format!("\n{line}")),
        false => (end, format!("\n{line}\n")),
    };
    vec![insert(path, at, new)]
}

/// `{…}` or `[…]`: where the delimiters are, and the tokens between them.
#[derive(Clone)]
pub struct Group {
    pub start: Pos,
    pub end: Pos,
    pub inner_start: Pos,
    pub inner_end: Pos,
    pub inner: Vec<Lexeme>,
}

/// TeX's mouth, started at a position of a file instead of its beginning.
pub struct Scan {
    mouth: Mouth,
    cats: CatcodeTable,
    interner: Interner,
    origin: Pos,
    ahead: VecDeque<Lexeme>,
    /// The text's reads, and the last line marked in them.
    read: (Rc<Reads>, u32),
}

const SPACE: Catcode = Catcode::Space;

impl Scan {
    pub fn at(text: &Text, pos: Pos, cats: CatcodeTable) -> Option<Scan> {
        // The mouth reads what the engine reads, bytes or characters.
        let (chars, at, read) = text.chars_at(pos)?;
        let (mouth, read) = (Mouth::shared(chars, at, 0), (read, pos.line));
        Some(Scan { mouth, cats, interner: Interner::default(), origin: pos, ahead: VecDeque::new(), read })
    }

    fn translate(&self, line: u32, col: u32) -> Pos {
        match line {
            1 => Pos::new(self.origin.line, self.origin.col + col - 1),
            _ => Pos::new(self.origin.line + line - 1, col),
        }
    }

    /// The mouth has read up to where it stands, and may have looked whether a line follows.
    fn mark(&mut self) {
        let to = self.translate(self.mouth.here().line, 1).line + 1;
        if self.read.1 < to {
            self.read.0.mark(self.read.1 + 1, to);
            self.read.1 = to;
        }
    }

    fn lex(&mut self) -> Option<Lexeme> {
        let token = self.mouth.next(&self.cats, &mut self.interner);
        self.mark();
        let (token, here) = (token?, self.mouth.here());
        Some(Lexeme {
            tok: token.tok,
            start: self.translate(token.span.line, token.span.col),
            end: self.translate(here.line, here.col),
        })
    }

    pub fn advance(&mut self) -> Option<Lexeme> {
        self.ahead.pop_front().or_else(|| self.lex())
    }

    /// [`Mouth::typed_run`], with where it ends.
    pub fn typed_run(&mut self, stop: &str, out: &mut String) -> (u32, Pos) {
        let read = if self.ahead.is_empty() { self.mouth.typed_run(&self.cats, stop, out) } else { 0 };
        self.mark();
        let here = self.mouth.here();
        (read, self.translate(here.line, here.col))
    }

    pub fn peek(&mut self) -> Option<&Lexeme> {
        if self.ahead.is_empty() {
            let lexeme = self.lex()?;
            self.ahead.push_back(lexeme);
        }
        self.ahead.front()
    }

    /// What `\makeatletter` and its kin change for the lexemes still to come.
    pub fn set_cat(&mut self, c: char, cat: Catcode) {
        self.cats.set(c, cat);
    }

    pub fn name(&self, lexeme: &Lexeme) -> Option<&str> {
        match lexeme.tok {
            Tok::Cs(sym) => Some(self.interner.name(sym)),
            _ => None,
        }
    }

    pub fn skip_spaces(&mut self) {
        while self.peek().is_some_and(|l| matches!(l.tok, Tok::Chr(_, SPACE))) {
            self.advance();
        }
    }

    fn peek_is(&mut self, ch: char, cat: Catcode) -> bool {
        self.peek().is_some_and(|l| l.tok == Tok::Chr(ch, cat))
    }

    /// A balanced `{…}`, after the spaces TeX skips before an argument.
    pub fn group(&mut self) -> Option<Group> {
        self.skip_spaces();
        if !self.peek().is_some_and(|l| matches!(l.tok, Tok::Chr(_, Catcode::Begin))) {
            return None;
        }
        let open = self.advance()?;
        self.until(open, |_, _| false)
    }

    /// `[…]` when one follows, the way `\@ifnextchar[` looks for it.
    pub fn optional(&mut self) -> Option<Group> {
        self.delimited('[', ']')
    }

    /// `open … close` when `open` follows.
    pub fn delimited(&mut self, open: char, close: char) -> Option<Group> {
        self.skip_spaces();
        if !self.peek_is(open, Catcode::Other) {
            return None;
        }
        let open = self.advance()?;
        self.until(open, |tok, depth| depth == 0 && tok == Tok::Chr(close, Catcode::Other))
    }

    pub fn star(&mut self) -> bool {
        self.skip_spaces();
        let star = self.peek_is('*', Catcode::Other);
        if star {
            self.advance();
        }
        star
    }

    /// An undelimited argument: a group, or one token.
    pub fn argument(&mut self) -> Option<Group> {
        self.skip_spaces();
        if self.peek().is_some_and(|l| matches!(l.tok, Tok::Chr(_, Catcode::Begin))) {
            return self.group();
        }
        let token = self.advance()?;
        if matches!(token.tok, Tok::Chr(_, Catcode::End)) {
            return None;
        }
        Some(Group {
            start: token.start,
            end: token.end,
            inner_start: token.start,
            inner_end: token.end,
            inner: vec![token],
        })
    }

    fn until(&mut self, open: Lexeme, closes: impl Fn(Tok, u32) -> bool) -> Option<Group> {
        let mut depth = 0u32;
        let mut inner = Vec::new();
        loop {
            let lexeme = self.advance()?;
            let closed = closes(lexeme.tok, depth);
            let stray = matches!(lexeme.tok, Tok::Chr(_, Catcode::End)) && depth == 0;
            if closed || stray {
                return (closed || matches!(open.tok, Tok::Chr(_, Catcode::Begin))).then_some(Group {
                    start: open.start,
                    end: lexeme.end,
                    inner_start: open.end,
                    inner_end: lexeme.start,
                    inner,
                });
            }
            match lexeme.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ => {}
            }
            inner.push(lexeme);
        }
    }
}

/// The items of a comma list such as `\usepackage{a,b}`, with where each starts and ends. `None` when an item is not plain text.
fn list_items(group: &Group) -> Option<Vec<(Pos, Pos, String)>> {
    let mut items = Vec::new();
    let mut current: Option<(Pos, Pos, String)> = None;
    for lexeme in &group.inner {
        match lexeme.tok {
            Tok::Chr(',', Catcode::Other) => items.extend(current.take()),
            Tok::Chr(_, SPACE) => {}
            // `_` stands in keys: `\label{fig_a}`
            Tok::Chr(c, Catcode::Letter | Catcode::Other | Catcode::Sub) => {
                let item = current.get_or_insert_with(|| (lexeme.start, lexeme.end, String::new()));
                item.1 = lexeme.end;
                item.2.push(c);
            }
            _ => return None,
        }
    }
    items.extend(current);
    Some(items)
}

/// The edit that puts `text` in place of `start..end`.
pub fn replace(path: impl Into<String>, start: Pos, end: Pos, text: impl Into<String>) -> Edit {
    Edit { path: path.into(), start, end, replacement: text.into() }
}

/// The edit that inserts `text` at `at`.
pub fn insert(path: impl Into<String>, at: Pos, text: impl Into<String>) -> Edit {
    replace(path, at, at, text)
}

/// The edit that appends `added` to `text`, on a line of its own.
pub fn append(path: impl Into<String>, text: &Text, added: &str) -> Edit {
    let lead = if text.body().ends_with('\n') || text.body().is_empty() { "" } else { "\n" };
    insert(path, text.end(), format!("{lead}{added}"))
}

/// Builds the edits for one finding, against the analysis that produced it.
pub struct Edits<'a> {
    pub analysis: &'a Analysis,
    pub sources: &'a Sources,
}

impl<'a> Edits<'a> {
    /// A file's path and text, when a fix may change it or it is the piped document.
    pub fn text(&self, file: FileId) -> Option<(String, Rc<Text>)> {
        let path = self.analysis.file_name(file).to_string();
        self.path(&path)
    }

    /// [`replace`] in `file`, when a fix may change it.
    pub fn replace_in(&self, file: FileId, start: Pos, end: Pos, text: &str) -> Option<Edit> {
        self.text(file).map(|(path, _)| replace(path, start, end, text))
    }

    /// Insert `%` after the last character of a line: the fix for a line end that fell into a macro body
    /// as a stray space (tex.web § 347, state M, where `%` would swallow it).
    pub fn insert_percent(&self, span: Span) -> Option<Vec<Edit>> {
        let (path, _) = self.text(span.file)?;
        let pos = Pos::of(span);
        Some(vec![insert(path, pos, "%")])
    }

    /// Delete the line end at `span` and the next line's indentation, so the next line's `}` closes the body here.
    pub fn join_next_line(&self, span: Span) -> Option<Vec<Edit>> {
        let (path, text) = self.text(span.file)?;
        let indent = text.line(span.line + 1).chars().take_while(|c| c.is_whitespace()).count() as u32;
        let blanks = text.line(span.line).trim_end_matches(' ').chars().count() as u32 + 1;
        Some(vec![Edit {
            path,
            start: Pos::new(span.line, span.col.min(blanks)),
            end: Pos::new(span.line + 1, indent + 1),
            replacement: String::new(),
        }])
    }

    pub fn path(&self, path: &str) -> Option<(String, Rc<Text>)> {
        // A piped document is read like a file, though no fix lands in it ([`Sources::changeable`]).
        if path != crate::project::overlay::NO_FILE && !self.sources.editable(self.analysis, path) {
            return None;
        }
        Some((path.to_string(), self.sources.get(path)?))
    }

    /// The category codes of a file: LaTeX's, with `@` a letter in a package or class (set by `\usepackage`
    /// and `\documentclass`, source2e, ltclass.dtx).
    pub fn cats(&self, file: FileId) -> CatcodeTable {
        if let Some(cats) = self.sources.cats.borrow().get(&file) {
            return cats.clone();
        }
        let cats = self.build_cats(file);
        self.sources.cats.borrow_mut().insert(file, cats.clone());
        cats
    }

    fn build_cats(&self, file: FileId) -> CatcodeTable {
        let mut cats = CatcodeTable::latex();
        let kind = self.analysis.files.get(file as usize).map(|f| f.kind);
        if matches!(kind, Some(LoadKind::Package | LoadKind::Class)) {
            cats.set('@', Catcode::Letter);
        }
        cats
    }

    /// The source at a span, and the control sequence that starts there.
    pub fn command(&self, span: Span) -> Option<(String, Rc<Text>, Scan, Lexeme)> {
        let (path, text) = self.text(span.file)?;
        let mut scan = Scan::at(&text, Pos::of(span), self.cats(span.file))?;
        let cs = scan.advance()?;
        scan.name(&cs)?;
        Some((path, text, scan, cs))
    }

    fn meaning(&self, name: &str) -> Option<Primitive> {
        self.analysis.env.meaning(self.analysis.interner.lookup(name)?).prim()
    }

    /// `\par`, or a command the run saw end a paragraph.
    pub(crate) fn ends_paragraph(&self, name: &str) -> bool {
        let pars = &self.analysis.facts.paragraph_enders;
        name == "par" || self.analysis.interner.lookup(name).is_some_and(|sym| pars.contains(&sym))
    }

    fn defined(&self, name: &str) -> bool {
        self.analysis.defined(name)
    }

    /// Delete `\usepackage[…]{name}`, or only `name` when the command loads others too.
    pub fn delete_load(&self, load: &Load) -> Option<Vec<Edit>> {
        self.delete_load_at(load.span, &load.name)
    }

    /// [`Edits::delete_load`] of `name` at `span`. A load not found is named by its file: `zz.sty` for `\usepackage{zz}`.
    pub fn delete_load_at(&self, span: Span, name: &str) -> Option<Vec<Edit>> {
        let (path, text, mut scan, cs) = self.command(span)?;
        scan.optional();
        let list = scan.group()?;
        let items = list_items(&list)?;
        let stem = name.load_stem();
        let index = items.iter().position(|(_, _, item)| item == name || item == stem)?;
        let edit = match (index.checked_sub(1), items.get(index + 1)) {
            // the date after the list (`{array}[2020/01/01]`) goes too, else it is set as text
            (_, _) if items.len() == 1 => {
                let end = scan.optional().map_or(list.end, |date| date.end);
                return Some(vec![removal(&text, &path, cs.start, end)]);
            }
            (_, Some(next)) => Edit { path, start: items[index].0, end: next.0, replacement: String::new() },
            (Some(previous), None) => {
                Edit { path, start: items[previous].1, end: items[index].1, replacement: String::new() }
            }
            (None, None) => return None,
        };
        Some(vec![edit])
    }

    /// Where `name` stands in the list of the `\usepackage{a,b}` call at `span`.
    pub fn load_item(&self, span: Span, name: &str) -> Option<Span> {
        let (_, _, mut scan, _) = self.command(span)?;
        scan.optional();
        let (start, ..) = list_items(&scan.group()?)?.into_iter().find(|(_, _, item)| item == name)?;
        Some(Span::new(span.file, start.line, start.col))
    }

    /// The options and names of the `\cs[…]{a,b}` call at `span`.
    pub fn load_request(&self, span: Span) -> Option<(Vec<String>, Vec<String>)> {
        let (_, text, mut scan, _) = self.command(span)?;
        let options = match scan.optional() {
            Some(group) => crate::engine::tex::comma_split(text.slice(group.inner_start, group.inner_end)?),
            None => Vec::new(),
        };
        let names = list_items(&scan.group()?)?.into_iter().map(|(_, _, name)| name).collect();
        Some((options, names))
    }

    /// The date of the `\usepackage[…]{…}[date]` call at `span`: the kernel keeps it nowhere.
    pub fn load_date(&self, span: Span) -> Option<String> {
        let (_, text, mut scan, _) = self.command(span)?;
        scan.optional();
        scan.group()?;
        let date = scan.optional()?;
        Some(text.slice(date.inner_start, date.inner_end)?.trim().to_string())
    }

    /// Give a load the options it lacks, when it loads nothing else.
    pub fn add_options(&self, load: &Load, extra: &[&str]) -> Option<Vec<Edit>> {
        let (path, _, mut scan, cs) = self.command(load.span)?;
        let options = scan.optional();
        let list = scan.group()?;
        if list_items(&list)?.len() != 1 {
            return None;
        }
        let extra = extra.join(",");
        let edit = match options {
            None => Edit { path, start: cs.end, end: cs.end, replacement: format!("[{extra}]") },
            Some(group) => match group.inner.iter().rev().find(|l| !matches!(l.tok, Tok::Chr(_, SPACE))) {
                None => Edit { path, start: group.inner_start, end: group.inner_end, replacement: extra },
                Some(last) => Edit { path, start: last.end, end: last.end, replacement: format!(",{extra}") },
            },
        };
        Some(vec![edit])
    }

    /// Move a load to its own line before `at`: a load after `\begin{document}` goes to the preamble.
    pub fn move_before(&self, load: &Load, at: Span) -> Option<Vec<Edit>> {
        if at.file != load.span.file {
            return None;
        }
        let (_, text, mut scan, cs) = self.command(load.span)?;
        let options = scan.optional();
        let options = match &options {
            Some(group) => text.slice(group.start, group.end)?,
            None => "",
        };
        let name = scan.name(&cs)?.to_string();
        let date = self.load_date(load.span).map_or_else(String::new, |date| format!("[{date}]"));
        let mut edits = self.insert_before(at, &format!("\\{name}{options}{{{}}}{date}", load.name))?;
        edits.extend(self.delete_load(load)?);
        Some(edits)
    }

    /// A line written as the file's very first: the only place TeX reads a `%&` format line (web2c manual, "Format files").
    pub fn insert_first(&self, file: FileId, line: &str) -> Option<Vec<Edit>> {
        let (path, text) = self.text(file)?;
        // A file that already starts with `%&` has its format chosen.
        if text.line(1).trim_start().starts_with("%&") {
            return None;
        }
        let start = Pos::new(1, 1);
        Some(vec![insert(path, start, format!("{line}\n"))])
    }

    /// Load `package` in the preamble ([`Edits::load`]). `None` where a definition of the document's stands against it
    /// ([`crate::linter::shared::takes_a_name`]).
    pub fn ensure_package(&self, package: &str) -> Option<Vec<Edit>> {
        let load = self.load("usepackage", &[package], "")?;
        if load.is_empty() {
            return Some(load);
        }
        let known = self.sources.takes.borrow().get(package).cloned();
        let (takes, basis) = known.unwrap_or_else(|| {
            let ask = || crate::linter::shared::takes_a_name(self.analysis, package);
            let made = self.sources.basis(ask);
            if !crate::linter::shared::planning() {
                self.sources.takes.borrow_mut().insert(package.to_string(), made.clone());
            }
            made
        });
        self.sources.hang(&basis);
        (!takes).then_some(load)
    }

    /// The one planner of package and library loads: the edits that make the run load `items` by `\\cmd`
    /// (`usepackage`, `usetikzlibrary`, `usepgflibrary`), none where it does or the preamble's text lists them
    /// ([`Edits::unloaded`]). A library joins the last call of its command, in the list's separator (`{calc}` ->
    /// `{calc,positioning}`). Else the call goes on a line of its own: a package after the last `\usepackage`
    /// (hyperref asks to come late), else after `\documentclass` (before the document's own definitions, which a
    /// later package may clash with), else before `\begin{document}`; a library before it. Places come from the
    /// run's loads, so a file the root reads (`\input{preamble}`) gets its load where the run met it. Where the run met
    /// no preamble (none has read the document yet), after the last load of the open buffer's. `None` without one.
    pub fn load(&self, cmd: &str, items: &[&str], options: &str) -> Option<Vec<Edit>> {
        let (missing, calls) = self.unloaded(cmd, items);
        if missing.is_empty() {
            return Some(Vec::new());
        }
        let package = cmd == "usepackage";
        if let Some((path, text, _, list)) = calls.into_iter().rev().find(|(_, _, c, _)| !package && c == cmd) {
            let old = text.slice(list.inner_start, list.inner_end)?;
            let sep = if old.contains(", ") { ", " } else { "," };
            let lead = if old.trim().is_empty() { "" } else { sep };
            return Some(vec![insert(path, list.inner_end, format!("{lead}{}", missing.join(sep)))]);
        }
        let own = || self.analysis.facts.loads.iter().rev().filter(|l| l.by.is_none());
        let options = if options.is_empty() { String::new() } else { format!("[{options}]") };
        let line = format!("\\{cmd}{options}{{{}}}", missing.join(","));
        let after = |kind: LoadKind| own().filter(|l| l.kind == kind).find_map(|l| self.insert_after_load(l, &line));
        let before = || self.insert_before(crate::linter::shared::document_start(self.analysis)?, &line);
        let unread = || {
            let (path, text, _, list) = self.asked_calls(&["usepackage", "RequirePackage", "documentclass"]).pop()?;
            Some(insert_after(path, &text, list.end, &line))
        };
        match package {
            true => after(LoadKind::Package).or_else(|| after(LoadKind::Class)).or_else(before),
            false => before().or_else(|| after(LoadKind::Package)).or_else(|| after(LoadKind::Class)),
        }
        .or_else(unread)
    }

    /// The files the preamble's text loads (`amsmath.sty`, `article.cls`), whether or not the run has read them.
    pub fn listed(&self) -> Vec<String> {
        let names = |calls: &[Call], kind: LoadKind| -> Vec<String> {
            let names = calls.iter().flat_map(|(.., list)| list_items(list).into_iter().flatten());
            names.filter_map(|(_, _, name)| kind.file(&name)).collect()
        };
        let mut files = names(&self.unloaded("usepackage", &[]).1, LoadKind::Package);
        files.extend(names(&self.asked_calls(&["documentclass"]), LoadKind::Class));
        files
    }

    /// The calls of `kinds` in the preamble of the buffer asked about, while the run met no preamble: a document no run
    /// has read yet.
    fn asked_calls(&self, kinds: &[&str]) -> Vec<Call> {
        let package = |l: &Load| l.by.is_none() && matches!(l.kind, LoadKind::Package | LoadKind::Class);
        let met = self.analysis.facts.loads.iter().any(package)
            || crate::linter::shared::document_start(self.analysis).is_some();
        let asked = self.sources.asked.borrow().clone().filter(|_| !met);
        let Some((path, text)) = asked.and_then(|p| self.path(&p)) else { return Vec::new() };
        // no file of the run: a document's category codes
        self.calls(FileId::MAX, &path, &text, kinds)
    }

    /// What of `items` neither the run loads by `\\cmd` nor the preamble's text lists (an open buffer may be ahead
    /// of the run, or a `\\usetikzlibrary` there no load), and the text's calls of the command's kind: each
    /// call's file, name and list, top-level ones before `\\begin{document}` in the files the run's preamble
    /// spans, in order. A library is had under either command, `\\usetikzlibrary` reads pgf's too.
    pub fn unloaded(&self, cmd: &str, items: &[&str]) -> (Vec<String>, Vec<Call>) {
        let kinds: &[&str] = match cmd {
            "usepackage" => &["usepackage", "RequirePackage"],
            _ => &["usetikzlibrary", "usepgflibrary"],
        };
        let own = self.analysis.facts.loads.iter().filter(|l| l.by.is_none());
        let begin = crate::linter::shared::document_start(self.analysis).map(|s| s.file);
        let mut files: Vec<FileId> = Vec::new();
        for f in own.flat_map(|l| [Some(l.span.file), l.call.map(|c| c.file)]).chain([begin]).flatten() {
            if !files.contains(&f) {
                files.push(f);
            }
        }
        // each text is asked for here, so that what a rule read counts it
        let mut calls: Vec<Rc<Vec<Call>>> = (files.into_iter())
            .filter_map(|file| {
                let (path, text) = self.text(file)?;
                let known = self.sources.calls.borrow().get(&(file, cmd == "usepackage")).cloned();
                let (found, basis) = known.unwrap_or_else(|| {
                    let made = self.sources.basis(|| Rc::new(self.calls(file, &path, &text, kinds)));
                    self.sources.calls.borrow_mut().insert((file, cmd == "usepackage"), made.clone());
                    made
                });
                self.sources.hang(&basis);
                Some(found)
            })
            .collect();
        calls.push(Rc::new(self.asked_calls(kinds)));
        let calls = || calls.iter().flat_map(|c| c.iter());
        let listed: Vec<String> =
            calls().flat_map(|(.., list)| list_items(list)).flatten().map(|(_, _, i)| i).collect();
        let run = std::cell::LazyCell::new(|| crate::queries::preview::libraries(self.analysis));
        let have = |i: &str| match cmd {
            "usepackage" => crate::linter::shared::loaded(self.analysis, i),
            _ => kinds.iter().any(|c| run.contains(&format!("\\{c}{{{i}}}"))),
        };
        let mut missing: Vec<String> = Vec::new();
        for item in items.iter().map(|i| i.trim()).filter(|i| !i.is_empty()) {
            if !have(item) && !listed.iter().any(|l| l == item) && !missing.iter().any(|m| m == item) {
                missing.push(item.to_string());
            }
        }
        (missing, calls().cloned().collect())
    }

    /// The calls of `kinds` in `text` that [`Self::unloaded`] looks through.
    fn calls(&self, file: FileId, path: &str, text: &Rc<Text>, kinds: &[&str]) -> Vec<Call> {
        let mut calls = Vec::new();
        let Some(mut scan) = Scan::at(text, Pos::new(1, 1), self.cats(file)) else { return calls };
        let mut depth = 0u32;
        while let Some(lexeme) = scan.advance() {
            match (&lexeme.tok, scan.name(&lexeme).map(str::to_string)) {
                (Tok::Chr(_, Catcode::Begin), _) => depth += 1,
                (Tok::Chr(_, Catcode::End), _) => depth = depth.saturating_sub(1),
                (_, Some(name)) if name == "begin" => {
                    let env = scan.group().and_then(|g| text.slice(g.inner_start, g.inner_end).map(str::to_string));
                    if env.as_deref() == Some("document") {
                        break;
                    }
                }
                (_, Some(name)) if depth == 0 && kinds.contains(&name.as_str()) => {
                    scan.optional();
                    let Some(list) = scan.group() else { continue };
                    calls.push((path.to_string(), text.clone(), name, list));
                }
                _ => {}
            }
        }
        calls
    }

    /// A line of its own after the `\usepackage` or `\documentclass` that made `load`: at the start of the next
    /// line (the shape editors keep the cursor and undo by), or right after its argument when more follows
    /// (`\documentclass{article}\begin{document}`).
    pub fn insert_after_load(&self, load: &Load, line: &str) -> Option<Vec<Edit>> {
        let (path, text, mut scan, cs) = self.command(load.span)?;
        scan.name(&cs).filter(|n| matches!(*n, "usepackage" | "RequirePackage" | "documentclass"))?;
        scan.optional();
        Some(insert_after(path, &text, scan.group()?.end, line))
    }

    /// Insert a line before the line `at` starts, when `at` is the first thing on it.
    pub fn insert_before(&self, at: Span, line: &str) -> Option<Vec<Edit>> {
        let (path, text) = self.text(at.file)?;
        let at_line = text.line(at.line);
        let before = &at_line[..crate::engine::source::byte_of_col(at_line, at.col)];
        if !before.trim().is_empty() {
            return None;
        }
        let start = Pos::new(at.line, 1);
        Some(vec![insert(path, start, format!("{line}\n"))])
    }

    /// The name of the command written at `span`.
    pub fn command_name(&self, span: Span) -> Option<String> {
        let (_, _, scan, cs) = self.command(span)?;
        scan.name(&cs).map(str::to_string)
    }

    /// Replace the command `\from` at `span` by `\to`: `\newcommand` by `\renewcommand`, say. `None` where another stands.
    pub fn rename_command(&self, span: Span, from: &str, to: &str) -> Option<Vec<Edit>> {
        let (path, _, scan, cs) = self.command(span)?;
        (scan.name(&cs)? == from).then(|| vec![replace(path, cs.start, cs.end, format!("\\{to}"))])
    }

    /// Replace the definer `\from` of the name defined at `span` by `\to`: it stands right before the name
    /// (`\cs_new:Npn \x`), or at `span` itself.
    pub fn rename_definer(&self, span: Span, from: &str, to: &str) -> Option<Vec<Edit>> {
        self.rename_command(span, from, to).or_else(|| {
            let (path, text) = self.text(span.file)?;
            let line = text.line(span.line);
            let before = &line[..crate::engine::source::byte_of_col(line, span.col)];
            let kept = before.trim_end_matches([' ', '{']).strip_suffix(from)?.strip_suffix('\\')?;
            let at = Pos::new(span.line, crate::engine::source::columns(kept) as u32 + 1);
            let end = Pos::new(at.line, at.col + 1 + from.chars().count() as u32);
            Some(vec![replace(path, at, end, format!("\\{to}"))])
        })
    }

    /// The definition at `span` without `\long`: `*` after `\newcommand` and kin, whose definition stands at the new
    /// name, else the `\long` before a removed `\def`. `None` where another prefix stands between.
    pub fn unlong(&self, span: Span) -> Option<Vec<Edit>> {
        let (path, text, _, cs) = self.command(span)?;
        let line = text.line(cs.start.line);
        let before = &line[..crate::engine::source::byte_of_col(line, cs.start.col)];
        let at = |kept: &str| Pos::new(cs.start.line, crate::engine::source::columns(kept) as u32 + 1);
        let edit = |start, end, new: &str| Some(vec![Edit { path, start, end, replacement: new.to_string() }]);
        let maker = before.trim_end_matches([' ', '{']);
        if maker.ends_with("command") {
            return edit(at(maker), at(maker), "*");
        }
        let kept = before.trim_end().strip_suffix("\\long")?;
        edit(at(kept), cs.start, "")
    }

    /// The same command with `new` turned into `renew` or back, when the document has a command of that name
    /// (`\newcommand`, `\NewDocumentCommand`, …): LaTeX pairs its defining commands this way.
    pub fn counterpart(&self, name: &str, from: &str, to: &str) -> Option<String> {
        let capitalized = |s: &str| {
            let mut chars = s.chars();
            chars.next().map(|c| c.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
        };
        [(from.to_string(), to.to_string()), (capitalized(from), capitalized(to))]
            .into_iter()
            .find_map(|(from, to)| name.strip_prefix(&from).map(|rest| format!("{to}{rest}")))
            .filter(|renamed| self.defined(renamed))
    }

    /// The source a quantity was set from, up to where the observed unit text is complete. `via` is the control
    /// sequence the file called where the unit was set.
    pub fn quantity(&self, q: &Quantity, via: Option<&str>, replacement: &str) -> Option<Vec<Edit>> {
        /// Lexemes a unit may take before the source is given up on.
        const STEPS: usize = 8;
        let (span, number, unit) = (q.span, q.number.as_str(), q.unit.as_str());
        let (path, text) = self.text(span.file)?;
        let start = Pos::of(span);
        let mut scan = Scan::at(&text, start, self.cats(span.file))?;
        // A command sets the unit itself (`\%`, `\degree`) only if the unit's first character does not stand
        // after it: in `13\,ms` the letters set it, and `\,` is only spacing.
        let sets_unit =
            |at: Pos| q.unit_span.file != span.file || (q.unit_span.line, q.unit_span.col) <= (at.line, at.col);
        let mut digits = String::new();
        while let Some(Tok::Chr(c, Catcode::Other)) = scan.peek().map(|l| l.tok) {
            if !(c.is_ascii_digit() || (matches!(c, '.' | ',') && !digits.is_empty())) {
                break;
            }
            digits.push(c);
            scan.advance();
        }
        if digits != number {
            return None;
        }
        let mut seen = String::new();
        let mut end = None;
        // Whether a command stood for the rest of the unit rather than its source spelling.
        let mut by_command = false;
        for _ in 0..STEPS {
            if seen == unit {
                break;
            }
            let lexeme = scan.advance()?;
            match lexeme.tok {
                Tok::Chr(c, Catcode::Letter | Catcode::Other) => seen.push(c),
                // inputenc makes a sign like `\u{b0}` active; `~` is spacing.
                Tok::Chr(c, Catcode::Active) if !c.is_ascii() => seen.push(c),
                Tok::Chr(_, Catcode::Active) => {}
                Tok::Cs(_) => {
                    let name = scan.name(&lexeme)?.to_string();
                    if matches!(scan.peek().map(|l| l.tok), Some(Tok::Chr(_, Catcode::Begin))) {
                        let group = scan.group()?;
                        for inner in &group.inner {
                            match inner.tok {
                                Tok::Chr(c, Catcode::Letter | Catcode::Other) => seen.push(c),
                                _ => return None,
                            }
                        }
                        end = Some(group.end);
                        continue;
                    }
                    if !sets_unit(lexeme.start) {
                        // Spacing between the number and its unit: `13\,ms`.
                        end = Some(lexeme.end);
                        continue;
                    }
                    if name == "%" {
                        seen.push('%');
                    } else if via == Some(name.as_str())
                        && matches!(scan.peek().map(|l| l.tok), Some(Tok::Chr(_, Catcode::Letter)))
                    {
                        // Letters follow: the command printed the sign before them (`\textdegree C`).
                        seen.extend(unit.chars().nth(seen.chars().count()));
                    } else if via == Some(name.as_str()) {
                        seen = unit.to_string();
                        by_command = true;
                    }
                }
                _ => return None,
            }
            end = Some(lexeme.end);
        }
        if seen != unit {
            return None;
        }
        // The command stood for the whole unit, yet the source goes on with letters: not covered, so no edit.
        if by_command && matches!(scan.peek().map(|l| l.tok), Some(Tok::Chr(_, Catcode::Letter))) {
            return None;
        }
        Some(vec![Edit { path, start, end: end?, replacement: replacement.to_string() }])
    }

    /// `\vskip⟨glue⟩` at `span` as `\vspace{⟨glue⟩}`: the primitive and its glue (with the ending `\relax`)
    /// become a call of `command`.
    pub fn glue_call(&self, span: Span, command: &str) -> Option<Vec<Edit>> {
        let (path, text, _, cs) = self.command(span)?;
        let rest = &text.body()[text.offset(cs.end)?..];
        let length = glue(rest)?;
        let operand = rest[..length].trim();
        let after = rest[length..].trim_start_matches([' ', '\t']);
        let end = match after.strip_prefix("\\relax").filter(|r| !r.starts_with(|c: char| c.is_alphabetic())) {
            Some(r) => rest.len() - r.len(),
            None => length,
        };
        let end = text.pos(text.offset(cs.end)? + end);
        Some(vec![Edit { path, start: cs.start, end, replacement: format!("{command}{{{operand}}}") }])
    }

    /// The call `\cs{arg}` at `span` replaced by what `with` makes of its
    /// argument's text, deleted with its line when that is empty.
    pub fn replace_call(&self, span: Span, with: impl Fn(&str) -> String) -> Option<Vec<Edit>> {
        let (path, text, mut scan, cs) = self.command(span)?;
        let group = scan.group()?;
        let replacement = with(text.slice(group.inner_start, group.inner_end)?);
        Some(vec![match replacement.is_empty() {
            true => removal(&text, &path, cs.start, group.end),
            false => Edit { path, start: cs.start, end: group.end, replacement },
        }])
    }

    /// The call `\cs[…]` at `span` with its key `key` written `value`. `None` where its options hold a key not
    /// in `allowed`, a comment or an escaped character.
    pub fn replace_key(&self, span: Span, cs: &str, key: &str, value: &str, allowed: &[&str]) -> Option<Vec<Edit>> {
        let (path, text, mut scan, lexeme) = self.command(span)?;
        if scan.name(&lexeme)? != cs {
            return None;
        }
        scan.star();
        let opt = scan.optional()?;
        let (base, body) = (text.offset(opt.inner_start)?, text.slice(opt.inner_start, opt.inner_end)?);
        // `\,` or `\{` would hide a comma or brace from the split below.
        let escaped = body.split('\\').skip(1).any(|rest| !rest.starts_with(|c: char| c.is_alphabetic()));
        if body.contains('%') || escaped {
            return None;
        }
        let (mut depth, mut from, mut found) = (0, 0, None);
        for (i, c) in body.char_indices().chain([(body.len(), ',')]) {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                ',' if depth == 0 => {
                    let entry = &body[from..i];
                    let (name, _) = entry.split_once('=').unwrap_or((entry, ""));
                    match name.trim() {
                        "" => {}
                        n if !allowed.contains(&n) => return None,
                        n if n == key => {
                            let eq = from + entry.find('=')? + 1;
                            let lead = body[eq..i].len() - body[eq..i].trim_start().len();
                            found = Some((eq + lead, from + entry.trim_end().len()));
                        }
                        _ => {}
                    }
                    from = i + 1;
                }
                _ => {}
            }
        }
        let (start, end) = found?;
        Some(vec![Edit {
            path,
            start: text.pos(base + start),
            end: text.pos(base + end),
            replacement: value.to_string(),
        }])
    }

    /// Delete a command whose one argument reads `key`: `\label{sec:x}`.
    pub fn delete_command(&self, span: Span, key: &str) -> Option<Vec<Edit>> {
        self.delete_call(span, key).or_else(|| self.delete_call(self.command_of(span)?, key))
    }

    fn delete_call(&self, span: Span, key: &str) -> Option<Vec<Edit>> {
        let (path, text, mut scan, cs) = self.command(span)?;
        let group = scan.group()?;
        if text.slice(group.inner_start, group.inner_end)?.trim() != key {
            return None;
        }
        Some(vec![removal(&text, &path, cs.start, group.end)])
    }

    /// Where the command whose argument holds `span` stands. A span from a written line is recorded at the key's
    /// own text, the only span its tokens carry.
    pub fn command_of(&self, span: Span) -> Option<Span> {
        let (_, text) = self.text(span.file)?;
        let mut scan = Scan::at(&text, Pos::new(span.line, 1), self.cats(span.file))?;
        let mut last = None;
        while let Some(lexeme) = scan.advance() {
            if lexeme.start >= Pos::of(span) {
                break;
            }
            if scan.name(&lexeme).is_some() {
                last = Some(lexeme.start);
            }
        }
        last.map(|at| Span::new(span.file, at.line, at.col))
    }

    /// The text of the first braced argument of the command at `span`.
    pub fn argument(&self, span: Span) -> Option<String> {
        let (_, text, mut scan, _) = self.command(span)?;
        scan.star();
        while scan.optional().is_some() {}
        let group = scan.group()?;
        Some(text.slice(group.inner_start, group.inner_end)?.trim().to_string())
    }

    /// Replace the argument of `\end{old}`-like commands by `new`.
    pub fn replace_argument(&self, span: Span, old: &str, new: &str) -> Option<Vec<Edit>> {
        let (path, text, mut scan, _) = self.command(span)?;
        let group = scan.group()?;
        if text.slice(group.inner_start, group.inner_end)?.trim() != old {
            return None;
        }
        Some(vec![Edit { path, start: group.inner_start, end: group.inner_end, replacement: new.to_string() }])
    }

    /// The heading argument of the call at `span` (`\section*[…]{…}`), with each construct of `dropped` (`$` for
    /// math, else a command: `\alpha`, `\\`) wrapped in `\texorpdfstring`: the heading keeps it, the bookmark gets
    /// plain text. `span` is where the run dropped a token: the nearest call before it on its line or the few above
    /// whose argument holds it.
    pub fn texorpdfstring(&self, span: Span, dropped: &[String]) -> Option<Vec<Edit>> {
        let (_, text) = self.text(span.file)?;
        let at = Pos::of(span);
        // The argument holding the span. A span at the command itself (hyperref's warning for the whole title) is
        // the bookmark text: the last optional argument (`\section[short]{long}`), else the title.
        let heading = |line: u32, col: u32| {
            let (path, text, mut scan, _) = self.command(Span::new(span.file, line, col))?;
            scan.star();
            let mut short = None;
            while let Some(o) = scan.optional() {
                short = Some(o);
            }
            let group = scan.group()?;
            match (line, col) == (at.line, at.col) {
                true => Some((path, text, short.unwrap_or(group))),
                false => (group.inner_start <= at && at <= group.inner_end).then_some((path, text, group)),
            }
        };
        // a title may break over lines, so its command is looked for above the call
        const TITLE_LINES: u32 = 3;
        let (path, text, group) = (at.line.saturating_sub(TITLE_LINES)..=at.line).rev().find_map(|line| {
            let row = text.line(line);
            let cols: Vec<u32> = row
                .char_indices()
                .filter(|(_, c)| *c == '\\')
                .map(|(i, _)| row[..i].chars().count() as u32 + 1)
                .collect();
            cols.into_iter().rev().filter(|&c| line < at.line || c <= at.col).find_map(|c| heading(line, c))
        })?;
        let old = text.slice(group.inner_start, group.inner_end)?;
        let new = wrap_dropped(old, dropped);
        (new != old).then(|| vec![Edit { path, start: group.inner_start, end: group.inner_end, replacement: new }])
    }

    /// Replace item `old` of the call's key list by `new`: `\cite[p.~3]{a,b}`, `\ref{a}`, `\label{a}`. The list is
    /// the first `{…}` after the star and the optional arguments.
    pub fn replace_item(&self, span: Span, old: &str, new: &str) -> Option<Vec<Edit>> {
        let (path, _, mut scan, _) = self.command(span)?;
        scan.star();
        while scan.optional().is_some() {}
        let group = scan.group()?;
        let (mut start, mut end, _) = list_items(&group)?.into_iter().find(|(_, _, item)| item == old.trim())?;
        // the blanks around the item are part of `old`
        let mut dense = group.inner.iter().filter(|l| !matches!(l.tok, Tok::Chr(_, SPACE)));
        if old.starts_with(' ') {
            start = dense.clone().rfind(|l| l.end <= start).map_or(group.inner_start, |l| l.end);
        }
        if old.ends_with(' ') {
            end = dense.find(|l| l.start >= end).map_or(group.inner_end, |l| l.start);
        }
        Some(vec![Edit { path, start, end, replacement: new.to_string() }])
    }

    /// Delete a definition with lines of its own. `\def` reads a name, the parameter text up to `{`, and the
    /// replacement text (The TeXbook, ch. 20). A macro the file called for it, such as `\newcommand`, stands
    /// before the name and reads the arguments after it.
    pub fn delete_definition(&self, def: &Definition) -> Option<Vec<Edit>> {
        let by = self.analysis.interner.name(def.by);
        let name = self.analysis.interner.name(def.name);
        let primitive = self.analysis.env.meaning(def.by).prim();
        let at = match primitive {
            Some(_) => def.span,
            None => self.call_before(def.span, by)?,
        };
        let (path, text, mut scan, cs) = self.command(at)?;
        if scan.name(&cs)? != by {
            return None;
        }
        let body = match primitive {
            Some(Primitive::Def { .. }) => {
                let target = scan.advance()?;
                if scan.name(&target)? != name {
                    return None;
                }
                while !scan.peek().is_some_and(|l| matches!(l.tok, Tok::Chr(_, Catcode::Begin))) {
                    scan.advance()?;
                }
                scan.group()?
            }
            Some(_) => return None,
            None => {
                scan.star();
                let target = scan.argument()?;
                match target.inner.as_slice() {
                    [only] if scan.name(only) == Some(name) => {}
                    _ => return None,
                }
                let mut last = target;
                loop {
                    if let Some(optional) = scan.optional() {
                        last = optional;
                    } else if scan.peek().is_some_and(|l| matches!(l.tok, Tok::Chr(_, Catcode::Begin))) {
                        last = scan.group()?;
                    } else {
                        break;
                    }
                }
                last
            }
        };
        whole_lines(&text, &path, cs.start, body.end).map(|edit| vec![edit])
    }

    /// Where `\⟨command⟩` stands last before `span` on its line.
    pub fn call_before(&self, span: Span, command: &str) -> Option<Span> {
        let (_, text) = self.text(span.file)?;
        let line = Pos::new(span.line, 1);
        let at = text.slice(line, Pos::of(span))?.rfind(&format!("\\{command}"))? + text.offset(line)?;
        let pos = text.pos(at);
        Some(Span::new(span.file, pos.line, pos.col))
    }

    /// `\csname…\endcsname` as the run saw it, spelled with the command that does the same (`\@nameuse{…}`,
    /// `\csdef{…}`, …). Only if that command's name can be written in the file (with `@`: in a package or class).
    pub fn csname(&self, span: Span, role: CsnameRole, alternative: Sym) -> Option<Vec<Edit>> {
        let (path, text) = self.text(span.file)?;
        let cats = self.cats(span.file);
        let alternative = self.analysis.interner.name(alternative);
        if alternative.chars().any(|c| cats.get(c) != Catcode::Letter) {
            return None;
        }
        let mut prefixes = String::new();
        let start = match role {
            CsnameRole::Use => Pos::of(span),
            CsnameRole::Define { .. } | CsnameRole::Let => {
                let mut scan = Scan::at(&text, Pos::new(span.line, 1), cats.clone())?;
                let mut lexemes = Vec::new();
                while let Some(lexeme) = scan.advance() {
                    if lexeme.start >= Pos::of(span) {
                        break;
                    }
                    lexemes.push((scan.name(&lexeme).map(str::to_string), lexeme.start));
                }
                let Some((Some(definer), _)) = lexemes.pop() else { return None };
                let expected = match role {
                    CsnameRole::Define { global, expand } => Primitive::Def { global, expand },
                    _ => Primitive::Let { global: false, future: false },
                };
                if self.meaning(&definer) != Some(expected) {
                    return None;
                }
                // `\expandafter` reaches past each prefix to the definer (`\expandafter\protected\expandafter\def`),
                // or a prefix stands first (`\long\expandafter\def`). TeX expands after a prefix (tex.web § 1211),
                // so the prefixes go before the replacement as they stand. `\global` is in it already.
                let meaning = |k: usize| lexemes[k].0.as_deref().and_then(|n| self.meaning(n));
                let mut i = lexemes.len().checked_sub(1).filter(|&k| meaning(k) == Some(Primitive::ExpandAfter))?;
                let mut chain = Vec::new();
                while let Some(k) = i.checked_sub(1)
                    && let Some(Primitive::Prefix(prefix)) = meaning(k)
                {
                    let global = matches!(role, CsnameRole::Define { global: true, .. });
                    if !(global && prefix == crate::engine::builtins::Prefix::Global) {
                        chain.push(format!("\\{}", lexemes[k].0.as_deref().unwrap_or_default()));
                    }
                    i = k;
                    if let Some(k) = i.checked_sub(1).filter(|&k| meaning(k) == Some(Primitive::ExpandAfter)) {
                        i = k;
                    }
                }
                // An `\expandafter` before the chain would reach into it.
                if i.checked_sub(1).is_some_and(|k| meaning(k) == Some(Primitive::ExpandAfter)) {
                    return None;
                }
                chain.reverse();
                prefixes = chain.concat();
                lexemes[i].1
            }
            _ => return None,
        };
        let mut scan = Scan::at(&text, Pos::of(span), cats)?;
        let csname = scan.advance()?;
        if self.meaning(scan.name(&csname)?) != Some(Primitive::Csname) {
            return None;
        }
        let mut first = None;
        let mut depth = 0i32;
        let endcsname = loop {
            let lexeme = scan.advance()?;
            if scan.name(&lexeme).is_some_and(|n| self.meaning(n) == Some(Primitive::Endcsname)) {
                break lexeme;
            }
            match lexeme.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ => {}
            }
            if depth < 0 {
                return None;
            }
            first.get_or_insert(lexeme.start);
        };
        if depth != 0 {
            return None;
        }
        let inner = text.slice(first.unwrap_or(endcsname.start), endcsname.start)?;
        if role == CsnameRole::Let && scan.peek().is_some_and(|l| l.tok == Tok::Chr('=', Catcode::Other)) {
            return None;
        }
        let mut replacement = format!("{prefixes}\\{alternative}{{{inner}}}");
        // TeX skipped the spaces after `\endcsname`.  After `}` they would count.
        let end = match scan.peek() {
            Some(next) if next.start.line == endcsname.end.line => next.start,
            _ => {
                let end_line = text.line(endcsname.end.line);
                let rest = &end_line[crate::engine::source::byte_of_col(end_line, endcsname.end.col)..];
                let blank: usize = rest.chars().take_while(|c| cats_space(*c)).map(char::len_utf8).sum();
                if !rest[blank..].starts_with('%') {
                    replacement.push('%');
                }
                Pos::new(endcsname.end.line, endcsname.end.col + crate::engine::source::columns(&rest[..blank]) as u32)
            }
        };
        Some(vec![Edit { path, start, end, replacement }])
    }

    /// Append a package to a dependency file, after the directive of the entry before it.
    pub fn add_dependency(&self, file: &Path, package: &str, directive: Option<&str>) -> Option<Vec<Edit>> {
        let (path, text) = self.path(file.to_str()?)?;
        let line = match directive {
            Some(directive) => format!("{directive} {package}\n"),
            None => format!("{package}\n"),
        };
        // the project's own entries end where a `package` line starts another package's
        let other =
            (1..=text.line_count() as u32).find(|&n| words(text.line(n)).first().is_some_and(|(_, w)| *w == "package"));
        if let Some(n) = other {
            let at = Pos::new(n, 1);
            return Some(vec![insert(path, at, line)]);
        }
        let at = text.end();
        let replacement = match text.body().is_empty() || text.body().ends_with('\n') {
            true => line,
            false => format!("\n{line}"),
        };
        Some(vec![insert(path, at, replacement)])
    }

    /// Remove a package from its line of a dependency file, or the line when nothing else is on it.
    pub fn drop_dependency(&self, file: &Path, line: usize, package: &str) -> Option<Vec<Edit>> {
        let (path, text) = self.path(file.to_str()?)?;
        let line = line as u32;
        let words = words(text.line(line));
        let index = words.iter().position(|(_, word)| *word == package)?;
        let directive = |word: &str| matches!(word, "hard" | "soft");
        let others = words.iter().filter(|(_, word)| *word != package && !directive(word)).count();
        if others == 0 {
            let end = if (line as usize) < text.line_count() { Pos::new(line + 1, 1) } else { text.end() };
            return Some(vec![Edit { path, start: Pos::new(line, 1), end, replacement: String::new() }]);
        }
        let (col, word) = words[index];
        let start = Pos::new(line, col);
        let end = match words.get(index + 1) {
            Some((next, _)) => Pos::new(line, *next),
            None => Pos::new(line, col + crate::engine::source::columns(word) as u32),
        };
        let start = match (words.get(index + 1), index.checked_sub(1)) {
            (None, Some(previous)) => {
                Pos::new(line, words[previous].0 + crate::engine::source::columns(words[previous].1) as u32)
            }
            _ => start,
        };
        Some(vec![Edit { path, start, end, replacement: String::new() }])
    }
}

fn cats_space(c: char) -> bool {
    CatcodeTable::latex().get(c) == SPACE
}

/// Whitespace-separated words of a line with the column each starts at.
fn words(line: &str) -> Vec<(u32, &str)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in line.char_indices() {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(i0)) => {
                out.push((crate::engine::source::col_of_byte(line, i0), &line[i0..i]));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(i0) = start {
        out.push((crate::engine::source::col_of_byte(line, i0), &line[i0..]));
    }
    out
}

/// The lines from `start` to `end` when only blanks and a comment stand on them, deleted with their line ends.
fn whole_lines(text: &Text, path: &str, start: Pos, end: Pos) -> Option<Edit> {
    let start_line = text.line(start.line);
    let end_line = text.line(end.line);
    let before = &start_line[..crate::engine::source::byte_of_col(start_line, start.col)];
    let after = end_line[crate::engine::source::byte_of_col(end_line, end.col)..].trim_start();
    if !before.trim().is_empty() || !(after.is_empty() || after.starts_with('%')) {
        return None;
    }
    let end = if (end.line as usize) < text.line_count() { Pos::new(end.line + 1, 1) } else { text.end() };
    Some(Edit { path: path.to_string(), start: Pos::new(start.line, 1), end, replacement: String::new() })
}

fn letter(c: char) -> bool {
    c.is_alphabetic() || c == '@'
}

/// Whether `t` ends in a control word, which reads no blank behind it (tex.web § 354).
fn control_word(t: &str) -> bool {
    let head = t.trim_end_matches(letter);
    head.len() < t.len() && (head.len() - head.trim_end_matches('\\').len()) % 2 == 1
}

/// Where the line after `line` starts, or the end.
fn next_line(text: &Text, line: u32) -> Pos {
    if (line as usize) < text.line_count() { Pos::new(line + 1, 1) } else { text.end() }
}

/// Whether TeX set a space on each side of the character `at` to `end`, which cutting it would make one.
pub(super) fn parts_blanks(text: &Text, start: Pos, end: Pos) -> bool {
    let before = text.slice(Pos::new(start.line, 1), start);
    let (Some(before), Some(after)) = (before, text.slice(end, next_line(text, end.line))) else { return false };
    before.ends_with([' ', '\t'])
        && !before.trim().is_empty()
        && !control_word(before.trim_end())
        && after.chars().next().is_none_or(char::is_whitespace)
}

/// A deletion that leaves the text around it as TeX read it. A control word before it does not run on into the next
/// letters (`\foo\/bar`) nor take the space behind (`\foo\/ bar`, tex.web § 354), and a line it empties, where it is the
/// fix's only edit (`lone`), goes with it: a blank line would end the paragraph.
pub(super) fn parted(text: &Text, mut edit: Edit, lone: bool) -> Edit {
    let (Some(from), Some(to)) = (text.offset(edit.start), text.offset(edit.end)) else { return edit };
    let cut = if from <= to { text.slice(edit.start, edit.end).unwrap_or_default() } else { "" };
    if !edit.replacement.is_empty() || cut.trim().is_empty() {
        return edit;
    }
    // back to the line with the last text before the cut, and on to the end of its own
    let mut back =
        (1..=edit.start.line).rev().map(|line| text.slice(Pos::new(line, 1), edit.start).unwrap_or_default());
    let before = back.find(|t| !t.trim().is_empty()).unwrap_or_default();
    let after = text.slice(edit.end, next_line(text, edit.end.line)).unwrap_or_default();
    let next = after.chars().next();
    let blank_next = next.is_some_and(char::is_whitespace);
    // the blanks a control word took before the cut do not end its reach either (`\foo \/ bar`)
    if control_word(before) || blank_next && control_word(before.trim_end_matches([' ', '\t', '\n'])) {
        match next {
            Some(c) if letter(c) => edit.replacement = " ".into(),
            Some(c) if c.is_whitespace() && !control_word(cut) && !cut.starts_with(char::is_whitespace) => {
                edit.replacement = "{}".into();
            }
            _ => {}
        }
    }
    let blank = |line: Option<&str>| line.is_none_or(|l| l.trim().is_empty());
    if lone && !cut.ends_with('\n') && blank(before.rsplit('\n').next()) && blank(after.split('\n').next()) {
        edit.start.col = 1;
        edit.end = next_line(text, edit.end.line);
    }
    edit
}

/// Delete a command: its lines when it has them to itself, else just it.
fn removal(text: &Text, path: &str, start: Pos, end: Pos) -> Edit {
    whole_lines(text, path, start, end).unwrap_or_else(|| Edit {
        path: path.to_string(),
        start,
        end,
        replacement: String::new(),
    })
}

/// The bytes of `text` TeX reads as glue (tex.web § 461): a signed register, or a factor and a unit or register,
/// then `plus` and `minus` parts. `None` where a plain reading could misjudge.
fn glue(text: &str) -> Option<usize> {
    const UNITS: [&str; 12] = ["pt", "pc", "in", "bp", "cm", "mm", "dd", "cc", "sp", "em", "ex", "px"];
    let spaces = |at: usize| at + text[at..].len() - text[at..].trim_start_matches([' ', '\t']).len();
    let keyword = |at: usize, word: &str| {
        let at = spaces(at);
        text.get(at..at + word.len()).filter(|w| w.eq_ignore_ascii_case(word)).map(|_| at + word.len())
    };
    let register = |at: usize| {
        let rest = text[at..].strip_prefix('\\')?;
        let letters = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_alphabetic()).len();
        // A control symbol or `@`-name is no plain register.
        (letters > 0 && !rest[letters..].starts_with('@')).then_some(at + 1 + letters)
    };
    let dimen = |mut at: usize, fil: bool| -> Option<usize> {
        loop {
            at = spaces(at);
            match text[at..].chars().next()? {
                '+' | '-' => at += 1,
                _ => break,
            }
        }
        if let Some(end) = register(at) {
            return Some(end);
        }
        let digits = text[at..].len()
            - text[at..].trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ',').len();
        if digits == 0 || !text[at..at + digits].contains(|c: char| c.is_ascii_digit()) {
            return None;
        }
        at = spaces(at + digits);
        if let Some(end) = register(at) {
            return Some(end);
        }
        if fil && let Some(mut end) = keyword(at, "fil") {
            while text[end..].starts_with(['l', 'L']) {
                end += 1;
            }
            return Some(end);
        }
        let at = keyword(at, "true").unwrap_or(at);
        UNITS.iter().find_map(|unit| keyword(at, unit))
    };
    let mut end = dimen(0, false)?;
    for part in ["plus", "minus"] {
        if let Some(at) = keyword(end, part) {
            end = dimen(at, true)?;
        }
    }
    // A unit or keyword that runs on into a word was not one.
    text[end..].chars().next().is_none_or(|c| !c.is_ascii_alphabetic()).then_some(end)
}

#[cfg(test)]
mod glue_tests {
    use super::glue;

    /// The glue `\vskip` reads, from the source text after it.
    #[test]
    fn glue_is_read_as_tex_reads_it() {
        assert_eq!(glue("\\baselineskip\n"), Some("\\baselineskip".len()));
        assert_eq!(glue(" 1.5em plus 2pt minus 1fill text"), Some(" 1.5em plus 2pt minus 1fill".len()));
        assert_eq!(glue("-0.5\\baselineskip}"), Some("-0.5\\baselineskip".len()));
        assert_eq!(glue(" 3 true cm\\relax"), Some(" 3 true cm".len()));
        // Unclear: an `@` register, no unit, or a unit running into a word.
        assert_eq!(glue("\\z@skip"), None);
        assert_eq!(glue(" 3 apples"), None);
        assert_eq!(glue(" 3ptx"), None);
    }
}

/// `text` with each construct of `dropped` wrapped in `\texorpdfstring{⟨it⟩}{⟨plain⟩}`: math by its text with
/// command names spelled out, a command by its last argument, `\\` by a space.
fn wrap_dropped(text: &str, dropped: &[String]) -> String {
    let c: Vec<char> = text.chars().collect();
    // the end of the balanced group opening at `i`
    let group_end = |i: usize| {
        let mut depth = 0;
        for (j, &ch) in c.iter().enumerate().skip(i) {
            match ch {
                '{' | '[' if c[i] == ch => depth += 1,
                '}' if c[i] == '{' => depth -= 1,
                ']' if c[i] == '[' => depth -= 1,
                '\\' => continue,
                _ => {}
            }
            if depth == 0 {
                return Some(j + 1);
            }
        }
        None
    };
    let plain = |s: &str, names: bool| {
        let mut out = String::new();
        let mut it = s.chars().peekable();
        while let Some(ch) = it.next() {
            match ch {
                '\\' => {
                    let mut name = String::new();
                    while let Some(&n) = it.peek().filter(|n| n.is_ascii_alphabetic()) {
                        name.push(n);
                        it.next();
                    }
                    if names {
                        out.push_str(&name);
                    }
                }
                '{' | '}' | '$' => {}
                _ => out.push(ch),
            }
        }
        out.trim().to_string()
    };
    let (mut out, mut i) = (String::new(), 0);
    while i < c.len() {
        match c[i] {
            '\\' if i + 1 < c.len() => {
                let mut end = i + 2;
                if c[i + 1].is_ascii_alphabetic() {
                    while end < c.len() && c[end].is_ascii_alphabetic() {
                        end += 1;
                    }
                }
                let cs: String = c[i..end].iter().collect();
                // a construct already given its bookmark text stays as it is
                if cs == "\\texorpdfstring" {
                    let mut j = end;
                    while j < c.len() && c[j] == '{' {
                        let Some(e) = group_end(j) else { break };
                        j = e;
                    }
                    out.extend(&c[i..j]);
                    i = j;
                    continue;
                }
                if !dropped.contains(&cs) {
                    out.push_str(&cs);
                    i = end;
                    continue;
                }
                let (mut j, mut last) = (end, None);
                while j < c.len() && (c[j] == '{' || c[j] == '[') {
                    let Some(e) = group_end(j) else { break };
                    if c[j] == '{' {
                        last = Some((j + 1, e - 1));
                    }
                    j = e;
                }
                let call: String = c[i..j].iter().collect();
                let text = match last {
                    Some((a, b)) => plain(&c[a..b].iter().collect::<String>(), false),
                    None if cs == "\\\\" => " ".to_string(),
                    None => String::new(),
                };
                out.push_str(&format!("\\texorpdfstring{{{call}}}{{{text}}}"));
                i = j;
            }
            '$' if dropped.iter().any(|d| d == "$") => {
                let close = (i + 1..c.len()).find(|&j| c[j] == '$' && c[j - 1] != '\\');
                let Some(close) = close else {
                    out.push('$');
                    i += 1;
                    continue;
                };
                let math: String = c[i..=close].iter().collect();
                out.push_str(&format!("\\texorpdfstring{{{math}}}{{{}}}", plain(&math, true)));
                i = close + 1;
            }
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod parted_tests {
    use super::*;

    /// what a deletion leaves must read as before (tex.web § 354): a control word before it takes no letters and no
    /// space it did not take, and no line turns blank. Pins `\foo\/bar`, `\foo} is` and `}` on a line of its own, each
    /// called safe (2026-12-24).
    #[test]
    fn a_deletion_joins_nothing() {
        for (text, cut, want) in [
            ("\\foo\\/bar", "\\/", "\\foo bar"),
            ("\\foo\\/ bar", "\\/", "\\foo{} bar"),
            ("\\foo \\/ bar", "\\/", "\\foo {} bar"),
            ("\\foo \\/bar", "\\/", "\\foo bar"),
            ("\\foo\\relax bar", "\\relax", "\\foo bar"),
            ("\\foo\\/, bar", "\\/", "\\foo, bar"),
            ("\\\\foo\\/bar", "\\/", "\\\\foobar"),
            ("word\\/ bar", "\\/", "word bar"),
            ("a\n  }\nb\n", "}", "a\nb\n"),
            ("a\n}", "}", "a\n"),
            ("a ~b", " ", "a~b"),
        ] {
            let source = Text::new(text.to_string());
            let at = text.find(cut).unwrap();
            let edit = replace("x.tex", source.pos(at), source.pos(at + cut.len()), "");
            let edit = parted(&source, edit, true);
            let (from, to) = (source.offset(edit.start).unwrap(), source.offset(edit.end).unwrap());
            assert_eq!(format!("{}{}{}", &text[..from], edit.replacement, &text[to..]), want, "{text}");
        }
    }
}

#[cfg(test)]
mod blank_tests {
    use super::*;

    #[test]
    fn a_brace_between_blanks_parts_two_spaces() {
        for (text, want) in
            [("a } b", true), ("a }\nb", true), ("a} b", false), ("a }b", false), ("\\x } b", false), ("  } b", false)]
        {
            let source = Text::new(text.to_string());
            let at = text.find('}').unwrap();
            assert_eq!(parts_blanks(&source, source.pos(at), source.pos(at + 1)), want, "{text:?}");
        }
    }
}

#[cfg(test)]
mod pdf_string_tests {
    /// Pins the quick fix of `pdf-string-drops`.
    #[test]
    fn dropped_constructs_are_wrapped_in_place() {
        let w = |t: &str, d: &[&str]| super::wrap_dropped(t, &d.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(w("The $\\alpha$ case", &["$", "\\alpha"]), "The \\texorpdfstring{$\\alpha$}{alpha} case");
        assert_eq!(w("With \\\\ break", &["\\\\"]), "With \\texorpdfstring{\\\\}{ } break");
        assert_eq!(
            w("A \\textcolor{red}{x \\emph{y}} b", &["\\textcolor"]),
            "A \\texorpdfstring{\\textcolor{red}{x \\emph{y}}}{x y} b"
        );
        assert_eq!(w("Cost \\$5 and $x^2$", &["$"]), "Cost \\$5 and \\texorpdfstring{$x^2$}{x^2}");
        assert_eq!(w("Plain \\foo", &["\\bar"]), "Plain \\foo");
        let done = "\\texorpdfstring{$\\alpha$}{alpha} and $b$";
        assert_eq!(w(done, &["$", "\\alpha"]), "\\texorpdfstring{$\\alpha$}{alpha} and \\texorpdfstring{$b$}{b}");
    }
}
