//! The bibliography databases a document names: where `\bibliography{refs}`
//! finds `refs.bib`, and the keys its entries declare.

use crate::analysis::facts::Occurrence;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::text::Text;
use names::von;
pub use names::{Name, NameStyle, format_name, names};
pub use satex_tex::plugins::bib::*;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub mod convert;

pub mod model;

mod names;

/// The `\bibliographystyle` a document that names none still needs written: none with
/// biblatex, or where a class or package chooses it.
pub fn missing_style(analysis: &Analysis) -> Option<&str> {
    let chosen = analysis.facts.occurrences.iter().any(|o| o.kind == OccKind::BibStyle)
        || analysis.facts.expansions.iter().any(|x| {
            matches!(analysis.interner.name(x.name), "bibliographystyle" | "bibliographystyle@latex" | "bibstyle")
        });
    let biblatex = analysis.facts.loads.iter().any(|l| l.name == "biblatex");
    (!chosen && !biblatex).then_some(analysis.settings.bib.style.as_str())
}

/// One entry of a `.bib` file: its key, the line its `@type{` opens on,
/// its type and what completion shows of it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Entry {
    pub key: String,
    pub line: u32,
    pub kind: String,
    pub title: String,
    pub author: String,
    pub year: String,
    /// Every field as written, its delimiters dropped, in entry order.
    pub fields: Vec<(String, String)>,
    /// The database it was read from, when known.
    pub file: String,
    /// The fields written bare: a number, a constant or a `#` concatenation.
    pub bare: Vec<String>,
    /// Per field, its bytes in the database: where its name starts, and its value with
    /// the delimiters.
    pub at: Vec<(usize, usize, usize)>,
    /// The entry's bytes, from its `@` to its close or its fault.
    pub span: (usize, usize),
    /// Where the entry breaks BibTeX's grammar: the byte, and what was expected there.
    pub fault: Option<(usize, &'static str)>,
}

/// The file BibTeX opens for a `\bibdata` or `\bibstyle` name: `ext` appended unless it is there
/// (`smith.2019` is `smith.2019.bib`).
pub fn bibtex_file(name: &str, ext: &str) -> String {
    match name.strip_suffix(ext).is_some_and(|n| n.ends_with('.')) {
        true => name.to_string(),
        false => format!("{name}.{ext}"),
    }
}

/// What names a database to its tool: BibTeX's `.aux` line, the element of biber's `.bcf`. The `detail` of an
/// [`OccKind::Bibliography`].
pub const BIBDATA: &str = "bibdata";

pub const DATASOURCE: &str = "bcf:datasource";

/// The file the tool opens for the database `name` that `by` names to it: biber takes the name as
/// written (biblatex manual § 3.8.1), BibTeX adds `.bib`.
pub fn opened(name: &str, by: Option<&str>) -> String {
    if by == Some(DATASOURCE) { name.to_string() } else { bibtex_file(name, "bib") }
}

/// What a run of the build wrote to `path`, the last one's first (`filecontents` writes only a file not there
/// yet): `Some(None)` where the text is not known.
pub(crate) fn made<'a>(analysis: &'a Analysis, path: &Path) -> Option<Option<&'a str>> {
    let base = crate::project::paths::dir_of(analysis.main_path());
    let mut runs = std::iter::once(&analysis.written).chain(analysis.written_runs.iter().rev()).flatten();
    let known = |t: &&str| !t.contains(crate::engine::tex::written_join);
    runs.find(|(name, _)| base.join(name) == path).map(|(_, text)| text.as_deref().filter(known))
}

/// The text of the database at `path`: what the build wrote, else the file, an open one as the editor holds it.
pub fn text(analysis: &Analysis, path: &Path) -> Option<String> {
    match made(analysis, path) {
        Some(text) => text.map(str::to_string),
        None => crate::project::overlay::read_to_string(path).ok(),
    }
}

/// Where a database's entries stand: `part` of `text`, the text of the file `path`.
pub struct Source {
    pub path: String,
    pub text: Rc<Text>,
    pub part: Range<usize>,
    /// The author's text. A database a package wrote for itself (biblatex's `\jobname-blx.bib`) is not.
    pub own: bool,
    pub by: Backend,
}

/// Who reads `analysis`'s databases, as outside a value `%` starts a comment for biber and breaks the entry for BibTeX:
/// biber where biblatex names them in its `.bcf`, BibTeX where the `.aux` does (`backend=bibtex` too), else the one
/// `% !BIB program` or `bib.backend` names.
pub fn reader(analysis: &Analysis) -> Backend {
    let named = named(analysis);
    let by = |element: &str| named.iter().any(|o| o.detail.as_deref() == Some(element));
    let assumed = || {
        let magic = crate::plugins::magic::value(&analysis.plugins.magic, "BIB program").map(str::trim);
        let program = magic.and_then(|m| Backend::ALL.iter().find(|b| b.as_str().eq_ignore_ascii_case(m)));
        program.copied().unwrap_or(analysis.settings.bib.backend)
    };
    match () {
        _ if by(DATASOURCE) => Backend::Biber,
        _ if by(BIBDATA) => Backend::Bibtex,
        _ => assumed(),
    }
}

/// Where the database at `path` stands, a file's text given by `get`: in its file, or for one the build
/// wrote (`filecontents`) in the document lines it was made of. `None` when it cannot be read.
pub fn source(analysis: &Analysis, path: &Path, get: impl Fn(&str) -> Option<Rc<Text>>) -> Option<Source> {
    let file = path.display().to_string();
    let by = reader(analysis);
    let whole = |text: Rc<Text>, own| Source { path: file.clone(), part: 0..text.body().len(), text, own, by };
    let Some(made) = made(analysis, path) else { return get(&file).map(|text| whole(text, true)) };
    let made = made?;
    let installed = |f: &str| analysis.distribution.roots.iter().any(|root| Path::new(f).starts_with(root));
    let spelled = analysis.files.iter().map(|f| &f.path).filter(|f| !installed(f)).find_map(|f| {
        let text = get(f)?;
        let part = lines_in(text.body(), made)?;
        Some(Source { path: f.clone(), text, part, own: true, by })
    });
    Some(spelled.unwrap_or_else(|| whole(Rc::new(Text::new(made.to_string())), false)))
}

/// The bytes of `text` whose lines are those of `made`, without the comment `filecontents` puts first.
/// TeX drops the spaces at a line's end.
fn lines_in(text: &str, made: &str) -> Option<Range<usize>> {
    let head = |l: &&str| l.starts_with("%%") || l.trim().is_empty();
    let made: Vec<&str> = made.trim_end().lines().skip_while(head).map(str::trim_end).collect();
    let lines: Vec<&str> = text.split('\n').collect();
    let same = |w: &[&str]| w.iter().map(|l| l.trim_end()).eq(made.iter().copied());
    let at = lines.windows(made.len().max(1)).position(same)?;
    let bytes = |lines: &[&str]| lines.iter().map(|l| l.len() + 1).sum::<usize>();
    let start = bytes(&lines[..at]);
    Some(start..start + bytes(&lines[at..at + made.len()]) - 1)
}

/// A database as its tool finds it, `by` as for [`opened`]: written by the build or beside the document
/// (btxdoc, "Using BibTeX"). The project walk is the fallback, for a database in a subdirectory.
pub fn resolve(analysis: &Analysis, name: &str, by: Option<&str>) -> Option<PathBuf> {
    let file = opened(name, by);
    let beside = crate::project::paths::dir_of(analysis.main_path()).join(&file);
    if made(analysis, &beside).is_some() || crate::project::overlay::is_file(&beside) {
        return Some(beside);
    }
    if let found @ Some(_) =
        analysis.plugins.discovery.bibliographies.iter().find(|path| path.ends_with(&file)).cloned()
    {
        return found;
    }
    // BIBINPUTS (kpathsea manual) resolves like TEXINPUTS: env, then latexmkrc/Makefile,
    // then satex.yaml. Relative directories are relative to the build's working directory.
    let bibinputs = crate::project::paths::effective(
        "BIBINPUTS",
        &analysis.project,
        &analysis.settings.paths.bibinputs,
        &analysis.project.root,
    );
    bibinputs.dirs.iter().map(|dir| dir.join(&file)).find(|path| crate::project::overlay::is_file(path))
}

/// What names the databases: the lines the bibliography tool reads, else (no such line) files the run mentions.
pub fn named(analysis: &Analysis) -> Vec<&Occurrence> {
    let all = analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Bibliography);
    let (tool, mentioned): (Vec<_>, Vec<_>) = all.partition(|o| o.detail.is_some());
    if tool.is_empty() { mentioned } else { tool }
}

/// The entries of every database the document names, once per analysis.
pub fn known(analysis: &Analysis) -> &[Entry] {
    analysis.bib.get_or_init(|| {
        let mut seen = std::collections::BTreeSet::new();
        (named(analysis).into_iter())
            .filter_map(|o| resolve(analysis, &o.key, o.detail.as_deref()))
            .filter(|path| seen.insert(path.clone()))
            .filter_map(|path| {
                let get = |f: &str| crate::project::overlay::read_to_string(Path::new(f)).ok().map(Text::new);
                source(analysis, &path, |f| get(f).map(Rc::new)).filter(|s| s.own)
            })
            .flat_map(|s| s.entries())
            .collect()
    })
}

impl Source {
    /// Its [`entries`], placed in the whole text.
    pub fn entries(&self) -> Vec<Entry> {
        let (text, from) = (self.text.body(), self.part.start);
        let lines = count_lines(&text[..from]);
        let mut out = read(&text[self.part.clone()], self.by, None);
        for e in &mut out {
            e.file.clone_from(&self.path);
            e.line += lines;
            e.span = (e.span.0 + from, e.span.1 + from);
            e.at.iter_mut().for_each(|a| *a = (a.0 + from, a.1 + from, a.2 + from));
            e.fault = e.fault.map(|(at, expected)| (at + from, expected));
        }
        out
    }
}

/// The fields whose value names entries: BibTeX's `crossref` (btxdoc § 3.2), and those of type
/// entry key in biblatex's data model (biblatex manual § 2.2.3).
pub const ENTRY_FIELDS: [&str; 5] = ["crossref", "xref", "xdata", "related", "entryset"];

/// The entries of a `.bib` file, read as BibTeX reads them (bibtex.web, "Reading the
/// database file(s)"). `@string`, `@preamble` and `@comment` declare no key; any other
/// entry's key runs from its opening delimiter to the first comma (btxdoc, "The database
/// files"). An entry breaking the grammar keeps the fields before the break and says where.
pub fn entries(text: &str) -> Vec<Entry> {
    read(text, Backend::Bibtex, None)
}

/// The databases' entries as the tool `by` hands them to the style: each value with its
/// `@string` constants (after the `style`'s own) and `#` concatenation expanded, constants
/// defined in database order. With them their `@preamble`s joined, BibTeX's `preamble$`.
pub fn database<'a>(
    texts: impl IntoIterator<Item = &'a str>,
    by: Backend,
    style: &[(String, String)],
) -> (Vec<Entry>, String) {
    let texts: Vec<&str> = texts.into_iter().collect();
    // Constants built from each other double with every line, so what they expand to is held to this.
    let room = (texts.iter().map(|t| t.len()).sum::<usize>()).saturating_mul(4).max(ROOM);
    let mut strings = Strings { known: HashMap::new(), preamble: String::new(), room };
    strings.known.extend(style.iter().map(|(name, value)| (name.to_ascii_lowercase(), value.clone())));
    let entries = texts.into_iter().flat_map(|text| read(text, by, Some(&mut strings))).collect();
    (entries, strings.preamble)
}

/// `e` with the fields its `crossref` parent in `all` has and it lacks, each under the name
/// `to(parent type, type, field)` gives it. Its `crossref` is dropped, as BibTeX drops it
/// for a parent not in the list.
pub fn inherit(e: &Entry, all: &[Entry], to: impl Fn(&str, &str, &str) -> Vec<String>) -> Entry {
    let Some(parent) = field(e, &["crossref"]).and_then(|k| all.iter().find(|p| p.key.eq_ignore_ascii_case(k))) else {
        return e.clone();
    };
    let mut out = e.clone();
    out.fields.retain(|f| f.0 != "crossref");
    for (name, value) in &parent.fields {
        for name in to(&parent.kind, &e.kind, name) {
            if field(&out, &[name.as_str()]).is_none() && !ENTRY_FIELDS.contains(&name.as_str()) {
                out.fields.push((name, value.clone()));
            }
        }
    }
    out
}

/// What a database's values may expand to in all, in bytes, where that is less than four times its size: no style
/// prints more of one.
const ROOM: usize = 4 << 20;

/// The `@string` constants defined so far, the last of a name, in lower case (bibtex.web, "Reading the database
/// file(s)": case is ignored), and the bytes values may still expand to.
struct Strings {
    known: HashMap<String, String>,
    preamble: String,
    room: usize,
}

/// A value as written, `bare`, with its constants replaced by their `strings` (a constant not
/// defined stays as written, as any does once the room is used up) and its pieces joined.
fn expand(raw: &str, strings: &mut Strings) -> String {
    let mut scan = Scan { text: raw, at: 0, close: '}', by: Backend::Bibtex };
    let mut out = String::new();
    loop {
        scan.space();
        match scan.peek() {
            Some(c @ ('{' | '"')) => match scan.delimited(c == '"') {
                Ok(piece) => out.push_str(piece),
                Err(_) => return raw.to_string(),
            },
            Some(_) => {
                let name = scan.name();
                let value = strings.known.get(&name.to_ascii_lowercase()).map_or(name, String::as_str);
                if out.len() + value.len() > strings.room {
                    strings.room = 0;
                    return raw.to_string();
                }
                out.push_str(value);
            }
            None => break,
        }
        scan.space();
        if !scan.eat('#') {
            break;
        }
    }
    strings.room = strings.room.saturating_sub(out.len());
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// [`entries`]; with `strings`, the `@string` constants defined so far, values expanded.
fn read(text: &str, by: Backend, mut strings: Option<&mut Strings>) -> Vec<Entry> {
    let mut out = Vec::new();
    let (mut line, mut counted, mut from) = (1u32, 0, 0);
    while let Some(at) = text[from..].find('@').map(|i| from + i) {
        from = at + 1;
        let rest = &text[from..];
        let kind_len = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
        let kind = rest[..kind_len].to_ascii_lowercase();
        let after = rest[kind_len..].trim_start();
        let Some(open) = after.chars().next().filter(|c| *c == '{' || *c == '(') else { continue };
        let close = if open == '(' { ')' } else { '}' };
        let mut scan = Scan { text, at: text.len() - after.len() + 1, close, by };
        scan.space();
        if matches!(kind.as_str(), "string" | "preamble") {
            let name = if kind == "string" { scan.name().to_ascii_lowercase() } else { String::new() };
            scan.space();
            if kind == "preamble" || scan.eat('=') {
                scan.space();
                let mut e = Entry::default();
                if scan.value(name.clone(), 0, &mut e).is_ok() {
                    // an `@` in its text starts no entry
                    from = scan.at;
                    if let Some(strings) = strings.as_deref_mut() {
                        let value = &e.fields[0].1;
                        let value = if e.bare.is_empty() { value.clone() } else { expand(value, strings) };
                        match kind.as_str() {
                            "string" => _ = strings.known.insert(name, value),
                            _ => strings.preamble.push_str(&value),
                        }
                    }
                }
            }
            continue;
        }
        if kind.is_empty() || kind == "comment" {
            continue;
        }
        let key = scan.take(|c| !c.is_whitespace() && c != ',' && (c != '}' || close == ')'));
        if key.is_empty() {
            continue;
        }
        line += count_lines(&text[counted..at]);
        counted = at;
        let mut entry = Entry { key: key.to_string(), line, kind, ..Default::default() };
        entry.fault = scan.fields(&mut entry).err().map(|expected| (scan.at, expected));
        entry.span = (at, scan.at);
        if let Some(strings) = strings.as_deref_mut() {
            for (_, value) in entry.fields.iter_mut().filter(|f| entry.bare.contains(&f.0)) {
                *value = expand(value, strings);
            }
            entry.bare.clear();
        }
        from = scan.at.max(from);
        for (name, value) in &entry.fields {
            match name.as_str() {
                "title" if entry.title.is_empty() => entry.title = unbraced(value),
                "author" if entry.author.is_empty() => entry.author = unbraced(value),
                "year" if entry.year.is_empty() => entry.year = value.clone(),
                _ => {}
            }
        }
        if entry.year.is_empty() {
            entry.year = year_of(&entry);
        }
        out.push(entry);
    }
    out
}

/// Whether `c` may stand in BibTeX's identifier.
fn identifier(c: char) -> bool {
    !c.is_whitespace() && !"\"#%'(),={}".contains(c)
}

/// Whether `name` is a field name to BibTeX: an identifier that does not start with a digit.
pub fn field_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && name.chars().all(identifier)
}

/// What BibTeX expects after a key or a value: the fault of a missing comma.
pub const COMMA: &str = "`,` or the entry's close";

/// A reader over one entry's body, after its key.
struct Scan<'a> {
    text: &'a str,
    at: usize,
    close: char,
    by: Backend,
}

impl<'a> Scan<'a> {
    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }
    fn take(&mut self, keep: impl Fn(char) -> bool) -> &'a str {
        let rest = &self.text[self.at..];
        let len = rest.find(|c| !keep(c)).unwrap_or(rest.len());
        self.at += len;
        &rest[..len]
    }
    /// Blanks, and biber's comments with them.
    fn space(&mut self) {
        self.take(char::is_whitespace);
        while self.by == Backend::Biber && self.peek() == Some('%') {
            self.take(|c| c != '\n');
            self.take(char::is_whitespace);
        }
    }
    fn eat(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        self.at += if found { c.len_utf8() } else { 0 };
        found
    }
    /// A field name or constant: BibTeX's identifier.
    fn name(&mut self) -> &'a str {
        self.take(identifier)
    }
    /// A `{…}` or `"…"` piece without its delimiters. Braces balance in both, and count
    /// whatever stands before them: BibTeX knows no `\{`.
    fn delimited(&mut self, quoted: bool) -> Result<&'a str, &'static str> {
        let start = self.at + 1;
        let mut depth = 0i32;
        for (i, c) in self.text[self.at..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                '"' if quoted && depth == 0 && i > 0 => depth = -1,
                _ => continue,
            }
            if depth < 0 || (depth == 0 && !quoted) {
                self.at += i + 1;
                // a `}` that closes nothing inside quotes
                return if quoted && c == '}' { Err("balanced braces") } else { Ok(&self.text[start..self.at - 1]) };
            }
        }
        self.at = self.text.len();
        Err(if quoted { "a closing `\"`" } else { "a closing `}`" })
    }
    /// The `, name = value` fields up to the entry's close, into `entry`. `Err` names
    /// what BibTeX expected where the entry breaks.
    fn fields(&mut self, entry: &mut Entry) -> Result<(), &'static str> {
        loop {
            self.space();
            if self.eat(self.close) {
                return Ok(());
            }
            if !self.eat(',') {
                return Err(COMMA);
            }
            self.space();
            if self.eat(self.close) {
                return Ok(());
            }
            let name_at = self.at;
            let name = self.name().to_ascii_lowercase();
            if !field_name(&name) {
                return Err("a field name");
            }
            self.space();
            if !self.eat('=') {
                return Err("`=`");
            }
            self.space();
            self.value(name, name_at, entry)?;
        }
    }
    /// The value of field `name` (named at `name_at`) into `entry`: a constant, a number or a
    /// concatenation as written, a lone delimited piece without its delimiters.
    fn value(&mut self, name: String, name_at: usize, entry: &mut Entry) -> Result<(), &'static str> {
        let value_at = self.at;
        let (mut pieces, mut inner, mut bare) = (0, "", false);
        loop {
            pieces += 1;
            match self.peek() {
                Some(c @ ('{' | '"')) => inner = self.delimited(c == '"')?,
                _ => {
                    bare = true;
                    if self.name().is_empty() {
                        return Err("a field value");
                    }
                }
            }
            let end = self.at;
            self.space();
            if !self.eat('#') {
                let value = if bare || pieces > 1 { &self.text[value_at..end] } else { inner };
                if bare || pieces > 1 {
                    entry.bare.push(name.clone());
                }
                entry.fields.push((name, value.split_whitespace().collect::<Vec<_>>().join(" ")));
                entry.at.push((name_at, value_at, end));
                return Ok(());
            }
            self.space();
        }
    }
}

/// What decides a virtual `.bbl` besides its entries.
#[derive(Default)]
pub struct Style<'a> {
    /// biber's list, as biblatex's `.bcf` names it; None with BibTeX.
    pub list: Option<&'a str>,
    /// Whether biber gives label dates (`labeldateparts`).
    pub dates: bool,
    pub natbib: bool,
    /// biber's `maxsortnames` and `minsortnames`: a longer name list sorts by the first `min` names.
    pub sort_names: Option<(usize, usize)>,
    /// biber's `useprefix`: a name sorts under its `von` part.
    pub prefix: bool,
    /// The `.bst`'s order and title case; a style not read sorts and changes nothing.
    pub model: model::Model,
    /// The databases' `@preamble`s: both tools write them before the entries, which use what they define.
    pub preamble: String,
    /// The keys cited that no database holds: biber says so in the `.bbl`, and biblatex then asks for no other run.
    pub missing: Vec<&'a str>,
}

/// What the bibliography tool would hand the typesetting pass: a `.bbl` of the cited
/// `entries`, written by satex itself and never read from a build: biber's format with a
/// list, else BibTeX's `thebibliography`. Entries go in the order the style sorts them by.
pub fn virtual_bbl(entries: &[&Entry], style: &Style) -> String {
    let mut entries = entries.to_vec();
    match style.list {
        Some(list) => {
            // biber's template names its keys, letter by letter: name, title, year (`d` descending), volume
            let template = list.split('/').next().unwrap_or_default();
            if template != "none" && template.chars().all(|c| "ntydv".contains(c)) {
                entries.sort_by_cached_key(|e| biber_key(e, template, style));
            }
            let preamble = match style.preamble.as_str() {
                "" => String::new(),
                text => format!("\\preamble{{%\n{text}%\n}}\n\n"),
            };
            biber_bbl(&entries, list, style).replacen("\\refsection", &format!("{preamble}\\refsection"), 1)
        }
        None => {
            if style.model.sorts {
                entries.sort_by_cached_key(|e| bibtex_key(e));
            }
            let preamble = Some(&style.preamble).filter(|p| !p.is_empty());
            preamble.map_or_else(String::new, |p| format!("{p}\n")) + &bibtex_bbl(&entries, style)
        }
    }
}

/// `purify$` and lower case: letters, digits and spaces only, a command's name dropped.
fn sortify(text: &str) -> String {
    let (mut out, mut chars) = (String::new(), text.chars().peekable());
    while let Some(c) = chars.next() {
        match c {
            '\\' => while chars.next_if(|c| c.is_alphabetic()).is_some() {},
            c if c.is_whitespace() || c == '-' || c == '~' => out.push(' '),
            c if c.is_alphanumeric() => out.extend(c.to_lowercase()),
            _ => {}
        }
    }
    out
}

/// A name list as it sorts: family then given names, purified.
fn name_key(e: &Entry) -> Option<String> {
    let who = names(field(e, &["author", "editor", "translator"])?);
    let part = |n: &Name| format!("{}  {}  {}", sortify(&n.family), sortify(&n.given), sortify(&n.suffix));
    Some(who.iter().map(part).collect::<Vec<_>>().join("   "))
}

/// What biber prints as `et al.` sorts after every name: its truncation mark.
const TRUNCATED: char = '\u{10FFFD}';

/// biber's name key: the names `style` leaves visible, a `von` part after its name unless
/// the style sorts under it, and the truncation mark where names were left out.
fn biber_name_key(e: &Entry, style: &Style) -> Option<String> {
    let (who, more) = listed(field(e, &["author", "editor", "translator"])?);
    let visible = style.sort_names.filter(|(max, _)| who.len() > *max).map_or(who.len(), |(_, min)| min);
    let part = |n: &Name| {
        let (von, last) = if style.prefix { ("", n.family.as_str()) } else { von(&n.family) };
        format!("{}  {}  {}  {}", sortify(last), sortify(&n.given), sortify(&n.suffix), sortify(von))
    };
    let mut key = who.iter().take(visible).map(part).collect::<Vec<_>>().join("   ").trim_end().to_string();
    if more || visible < who.len() {
        key.push(TRUNCATED);
    }
    Some(key)
}

/// The year as written: it may hold commands (`\noopsort{2001}2003`), so only a `date` is cut.
fn year_of(e: &Entry) -> String {
    let date = || field(e, &["date"]).map(|d| d.chars().take(4).collect());
    field(e, &["year"]).map(str::to_string).or_else(date).unwrap_or_default()
}

/// The sort key of `plain.bst`'s `presort`: names, year, the title without a leading article.
fn bibtex_key(e: &Entry) -> String {
    let title = sortify(field(e, &["title"]).unwrap_or_default());
    let title = ["a ", "an ", "the "].iter().find_map(|a| title.strip_prefix(a)).unwrap_or(&title).to_string();
    // no name: the `key` field, else the citation key's first three letters
    let name =
        name_key(e).unwrap_or_else(|| sortify(field(e, &["key"]).unwrap_or(&e.key[..e.key.floor_char_boundary(3)])));
    format!("{name}    {}    {title}", sortify(&year_of(e)))
}

/// The sort key of biber's `template`: a name sorts by its title when the entry has none.
fn biber_key(e: &Entry, template: &str, style: &Style) -> Vec<String> {
    let title = || sortify(field(e, &["sorttitle", "title"]).unwrap_or_default());
    let mut key: Vec<String> = Vec::new();
    for c in template.chars() {
        match c {
            'n' => key.push(biber_name_key(e, style).unwrap_or_else(title)),
            't' => key.push(title()),
            'y' => key.push(year_of(e)),
            'v' => key.push(format!("{:0>10}", field(e, &["volume"]).unwrap_or_default())),
            // descending: the year before it inverted
            _ => {
                let year = key.pop().unwrap_or_default();
                key.push(year.chars().map(|d| d.to_digit(10).map_or(d, |d| char::from(b'9' - d as u8))).collect());
            }
        }
    }
    key
}

/// BibTeX's `"t" change.case$`: lower case except the first character, one after a colon and
/// a space, and what braces protect (a `{\` group's command names only).
fn sentence_case(text: &str) -> String {
    let (mut out, mut depth, mut special, mut colon, mut command) = (String::new(), 0, false, 0, false);
    for (i, c) in text.char_indices() {
        match c {
            '{' => {
                depth += 1;
                special |= depth == 1 && text[i + 1..].starts_with('\\');
            }
            '}' => {
                depth -= 1;
                special &= depth > 0;
            }
            _ => {}
        }
        command = c == '\\' || (command && c.is_alphabetic());
        let keep = i == 0 || (depth > 0 && !special) || command || colon == 2;
        if keep {
            out.push(c)
        } else {
            out.extend(c.to_lowercase())
        }
        colon = match c {
            ':' if depth == 0 => 1,
            c if c.is_whitespace() && colon > 0 => 2,
            _ => 0,
        };
    }
    out
}

/// The list biblatex's `.bcf` names for biber; biber's default for a whole `.bcf` without one.
/// None where a line not known may have named any list.
pub fn bcf_datalist(bcf: Option<&str>) -> Option<&str> {
    let named = bcf.and_then(|t| t.split("<bcf:datalist").nth(1)?.split("name=\"").nth(1)?.split('"').next());
    let unknown = crate::engine::tex::UNKNOWN_ANY.to_string();
    match named {
        None if bcf.is_some_and(|t| t.lines().any(|l| l.trim_end() == unknown)) => None,
        _ => Some(named.unwrap_or("nty/global//global/global/global")),
    }
}

/// A name list without BibTeX's `and others`, and whether it ended in one.
fn listed(value: &str) -> (Vec<Name>, bool) {
    let mut who = names(value);
    let more = who.last().is_some_and(|n| n.family == "others" && n.given.is_empty());
    who.truncate(who.len() - usize::from(more));
    (who, more)
}

/// `text` split at each `sep` outside braces.
fn top_split<'a>(text: &'a str, sep: &str) -> Vec<&'a str> {
    let (mut parts, mut depth, mut start, mut escaped) = (Vec::new(), 0i32, 0, false);
    for (i, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if depth == 0 && i >= start && text[i..].starts_with(sep) => {
                parts.push(&text[start..i]);
                start = i + sep.len();
            }
            _ => {}
        }
    }
    parts.push(&text[start.min(text.len())..]);
    parts
}

/// A name part's first letter as TeX reads it: a brace group or an accent
/// command with its letter is one, never half a group or a bare escape.
fn first_letter(s: &str) -> &str {
    let mut depth = 0;
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            '\\' => {
                // the command, then the letter it applies to
                if chars.next_if(|(_, c)| !c.is_alphabetic()).is_none() {
                    while chars.next_if(|(_, c)| c.is_alphabetic()).is_some() {}
                }
                while chars.next_if(|(_, c)| *c == ' ').is_some() {}
                continue;
            }
            _ => {}
        }
        if depth <= 0 {
            return &s[..i + c.len_utf8()];
        }
    }
    s
}

/// A TeX-safe field value: the characters TeX reads as syntax escaped.
/// The letter a name or title sorts under, past braces and accents:
/// `{\\"O}sterle` sorts under `O`, not under a `{` no argument could close.
fn sort_initial(text: &str) -> String {
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let mut rest = chars.clone();
                if rest.next().is_some_and(|n| !n.is_alphabetic()) {
                    chars = rest;
                }
            }
            c if c.is_alphanumeric() => return c.to_uppercase().to_string(),
            _ => {}
        }
    }
    String::new()
}

pub(crate) fn safe(value: &str) -> String {
    let mut out = String::new();
    let mut prev = ' ';
    for c in value.chars() {
        if matches!(c, '%' | '&' | '#' | '_') && prev != '\\' {
            out.push('\\');
        }
        out.push(c);
        prev = c;
    }
    out
}

/// A field value as completion shows it: its braces dropped.
fn unbraced(value: &str) -> String {
    value.chars().filter(|c| !matches!(c, '{' | '}')).collect()
}

/// `text` closed with a period unless it ends a sentence already, as
/// BibTeX's `add.period$` does: braces at the end do not count.
fn sentence(text: &str) -> String {
    if text.trim_end_matches('}').ends_with(['.', '?', '!']) { text.to_string() } else { format!("{text}.") }
}

fn field<'a>(e: &'a Entry, names: &[&str]) -> Option<&'a str> {
    e.fields.iter().find(|(n, v)| names.contains(&n.as_str()) && !v.is_empty()).map(|(_, v)| v.as_str())
}

fn bibtex_bbl(entries: &[&Entry], style: &Style) -> String {
    let mut out = format!("\\begin{{thebibliography}}{{{}}}\n", "9".repeat(entries.len().to_string().len()));
    for e in entries {
        let (who, more) = listed(field(e, &["author", "editor"]).unwrap_or_default());
        let year = year_of(e);
        let written = &style.model.names;
        let author = written.list(&who, more, &written.format);
        if style.natbib {
            // natbib's styles cut a label of three or more names to the first
            let cut = who.len() > 2 || more;
            let short = match who.first() {
                None => e.key.clone(),
                Some(first) if cut => format_name(first, &written.label) + &written.others,
                Some(_) => written.list(&who, false, &written.label),
            };
            let long = if who.is_empty() { e.key.clone() } else { written.list(&who, more, &written.label) };
            out.push_str(&format!("\\bibitem[{}({year}){}]{{{}}}\n", safe(&short), safe(&long), e.key));
        } else {
            out.push_str(&format!("\\bibitem{{{}}}\n", e.key));
        }
        out.push_str(&format!("{}\n", sentence(&safe(&author))));
        if let Some(title) = field(e, &["title"]) {
            let lower = style.model.sentence_case.contains(&e.kind);
            let title = if lower { sentence_case(title) } else { title.to_string() };
            out.push_str(&format!("\\newblock {}\n", sentence(&safe(&title))));
        }
        let venue = field(e, &["journal", "journaltitle", "booktitle", "publisher", "school", "institution"]);
        let tail = [venue.map(safe), Some(year).filter(|y| !y.is_empty())].into_iter().flatten().collect::<Vec<_>>();
        if !tail.is_empty() {
            out.push_str(&format!("\\newblock {}\n", sentence(&tail.join(", "))));
        }
        out.push('\n');
    }
    out.push_str("\\end{thebibliography}\n");
    out
}

/// A 32-digit hex string standing for `text`, for the hashes biber gives names.
fn hash(text: &str) -> String {
    let fnv = |seed: u64| text.bytes().fold(seed, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("{:016x}{:016x}", fnv(0xcbf2_9ce4_8422_2325), fnv(0x8422_2325_cbf2_9ce4))
}

/// Fields biber hands over in a form of their own, or not at all.
const OWN_FORM: [&str; 18] = [
    "author",
    "editor",
    "translator",
    "publisher",
    "location",
    "address",
    "institution",
    "school",
    "organization",
    "url",
    "doi",
    "eprint",
    "file",
    "abstract",
    "keywords",
    "date",
    "month",
    "ids",
];

fn biber_bbl(entries: &[&Entry], list: &str, style: &Style) -> String {
    let dates = style.dates;
    let mut out = String::from(
        "% $ biblatex auxiliary file $\n% $ biblatex bbl format version 3.3 $\n% Do not modify the above lines!\n\
\\begingroup\n\\makeatletter\n\\@ifundefined{ver@biblatex.sty}\n  {\\@latex@error\n     {Missing 'biblatex' package}\n     \
{The bibliography requires the 'biblatex' package.}\n      \\aftergroup\\endinput}\n  {}\n\\endgroup\n\n\
\\refsection{0}\n",
    );
    out.push_str(&format!("  \\datalist[entry]{{{list}}}\n"));
    let initial = |s: &str| match first_letter(s) {
        "" => String::new(),
        lead => format!("{lead}\\bibinitperiod"),
    };
    // the field biber takes a label from: the first of its sources the entry has
    let source = |e: &Entry, from: &[&'static str]| from.iter().copied().find(|f| field(e, &[f]).is_some());
    let label_name = |e: &Entry| source(e, &["shortauthor", "author", "shorteditor", "editor", "translator"]);
    let dated = |e: &Entry| (dates && source(e, &["date", "year"]).is_some()).then(|| (name_key(e), year_of(e)));
    for (i, e) in entries.iter().enumerate() {
        out.push_str(&format!("    \\entry{{{}}}{{{}}}{{}}{{}}\n", e.key, e.kind));
        let mut sortinit = String::new();
        for role in ["author", "editor", "translator"] {
            let (who, more) = listed(field(e, &[role]).unwrap_or_default());
            if who.is_empty() {
                continue;
            }
            // `and others`: biblatex prints its `et al.`
            if more {
                let label = if label_name(e) == Some(role) { "\n      \\true{morelabelname}" } else { "" };
                out.push_str(&format!("      \\true{{more{role}}}{label}\n"));
            }
            out.push_str(&format!("      \\name{{{role}}}{{{}}}{{}}{{%\n", who.len()));
            for Name { family, given, suffix } in &who {
                // biber's form: `J\bibinitperiod\bibinitdelim K\bibinitperiod`
                let initials =
                    |part: &str| part.split_whitespace().map(initial).collect::<Vec<_>>().join("\\bibinitdelim ");
                let (prefix, last) = von(family);
                let prefix = match prefix {
                    "" => String::new(),
                    p => format!(",\n           prefix={{{}}},\n           prefixi={{{}}}", safe(p), initials(p)),
                };
                let jr = match suffix.as_str() {
                    "" => String::new(),
                    s => format!(",\n           suffix={{{}}},\n           suffixi={{{}}}", safe(s), initials(s)),
                };
                out.push_str(&format!(
                    "        {{{{hash={}}}{{%\n           family={{{}}},\n           familyi={{{}}},\n           given={{{}}},\n           giveni={{{}}}{prefix}{jr}}}}}%\n",
                    hash(&format!("{family},{given},{suffix}")),
                    safe(last),
                    initial(last),
                    safe(given),
                    initials(given)
                ));
            }
            out.push_str("      }\n");
            if sortinit.is_empty() {
                sortinit = sort_initial(&who[0].family);
            }
            let all = hash(
                &who.iter().map(|n| format!("{},{},{}", n.family, n.given, n.suffix)).collect::<Vec<_>>().join(";"),
            ); // not prose
            out.push_str(&format!("      \\strng{{namehash}}{{{all}}}\n      \\strng{{fullhash}}{{{all}}}\n"));
        }
        let lists = [("publisher", "publisher"), ("location", "location"), ("address", "location")]
            .into_iter()
            .chain([("institution", "institution"), ("school", "institution"), ("organization", "organization")]);
        for (given, made) in lists {
            if let Some(value) = field(e, &[given]) {
                out.push_str(&format!("      \\list{{{made}}}{{1}}{{%\n        {{{}}}%\n      }}\n", safe(value)));
            }
        }
        if sortinit.is_empty() {
            sortinit = field(e, &["title"]).map(sort_initial).unwrap_or_default();
        }
        out.push_str(&format!(
            "      \\field{{sortinit}}{{{sortinit}}}\n      \\field{{sortinithash}}{{{}}}\n",
            hash(&sortinit)
        ));
        if let Some(label) = dated(e) {
            // works of one name and year are told apart by `extradate`, in the list's order
            let same: Vec<usize> = (0..entries.len()).filter(|j| dated(entries[*j]).as_ref() == Some(&label)).collect();
            if same.len() > 1 {
                let n = same.iter().position(|j| *j == i).unwrap_or_default() + 1;
                out.push_str(&format!("      \\field{{extradate}}{{{n}}}\n"));
            }
            out.push_str("      \\field{extradatescope}{labelyear}\n      \\field{labeldatesource}{}\n");
        } else if dates {
            out.push_str("      \\field{labeldatesource}{nodate}\n");
        }
        if let Some(name) = label_name(e) {
            out.push_str(&format!("      \\field{{labelnamesource}}{{{name}}}\n"));
        }
        if let Some(title) = source(e, &["shorttitle", "title"]) {
            out.push_str(&format!("      \\field{{labeltitlesource}}{{{title}}}\n"));
        }
        for (name, value) in e.fields.iter().filter(|(n, v)| !v.is_empty() && !OWN_FORM.contains(&n.as_str())) {
            let name = if name == "journal" { "journaltitle" } else { name.as_str() };
            let value = safe(value);
            let value = if name == "pages" { value.replace("--", "\\bibrangedash ") } else { value };
            out.push_str(&format!("      \\field{{{name}}}{{{value}}}\n"));
        }
        if let Some(date) = field(e, &["date"]).filter(|_| field(e, &["year"]).is_none()) {
            out.push_str(&format!("      \\field{{year}}{{{}}}\n", date.chars().take(4).collect::<String>()));
        }
        for (name, value) in e.fields.iter().filter(|(n, v)| matches!(n.as_str(), "doi" | "url") && !v.is_empty()) {
            out.push_str(&format!("      \\verb{{{name}}}\n      \\verb {value}\n      \\endverb\n"));
        }
        out.push_str("    \\endentry\n");
    }
    out.push_str("  \\enddatalist\n");
    for e in entries {
        for alias in field(e, &["ids"]).into_iter().flat_map(crate::engine::tex::comma_split) {
            out.push_str(&format!("  \\keyalias{{{alias}}}{{{}}}\n", e.key));
        }
    }
    let missing: std::collections::BTreeSet<&str> = style.missing.iter().copied().collect();
    missing.iter().for_each(|key| out.push_str(&format!("  \\missing{{{key}}}\n")));
    out.push_str("\\endrefsection\n\\endinput\n");
    out
}

fn count_lines(text: &str) -> u32 {
    u32::try_from(text.bytes().filter(|b| *b == b'\n').count()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name that starts with a braced accent must not put its brace into
    /// `\\field{sortinit}`: the `.bbl` would never close it.
    /// biber's parser takes `%` outside a value as a comment, BibTeX stops there ("You're missing a field name").
    /// Checked with biber 2.22 and BibTeX 0.99e.
    #[test]
    fn a_percent_sign_is_a_comment_for_biber_alone() {
        let text =
            "@misc{a,\n title = {50% off}, % old = {1},\n%\n year = 2020 % , note = {x}\n}\n@misc{b, note = {n}}";
        let biber = read(text, Backend::Biber, None);
        let fields: Vec<&str> = biber[0].fields.iter().map(|f| f.0.as_str()).collect();
        assert_eq!((fields, biber[0].fault), (vec!["title", "year"], None));
        assert_eq!(biber[0].title, "50% off");
        let bibtex = read(text, Backend::Bibtex, None);
        assert_eq!((bibtex[0].fields.len(), bibtex[0].fault.map(|f| f.1)), (1, Some("a field name")));
        assert_eq!((biber[1].fields.len(), bibtex[1].fields.len()), (1, 1));
    }

    #[test]
    fn a_braced_accent_sorts_under_its_letter() {
        assert_eq!(sort_initial("{\\\"O}sterle"), "O");
        assert_eq!(sort_initial("{van} Berg"), "V");
        assert_eq!(sort_initial("\\AA ngstr"), "A");
        assert_eq!(sort_initial("{}"), "");
    }

    #[test]
    fn entries_carry_what_completion_shows() {
        let text = "@string{x = \"y\"}\n@Article{knuth84,\n  author = {Donald E. Knuth},\n  title = \"Literate {P}rogramming\",\n  year = 1984,\n}\n@book(lamport, title={\\LaTeX}, date={1994-01-01})\n";
        let e = entries(text);
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].key.as_str(), e[0].kind.as_str(), e[0].line), ("knuth84", "article", 2));
        assert_eq!(
            (e[0].author.as_str(), e[0].title.as_str(), e[0].year.as_str()),
            ("Donald E. Knuth", "Literate Programming", "1984")
        );
        assert_eq!((e[1].key.as_str(), e[1].title.as_str(), e[1].year.as_str()), ("lamport", "\\LaTeX", "1994"));
    }

    /// BibTeX splits names only outside braces: a corporate author is one
    /// family name and a braced particle stays with it. Splitting inside
    /// left `\\name` arguments unbalanced, so the `.bbl` never closed them.
    #[test]
    fn braced_names_split_outside_braces() {
        let pair = |f: &str, g: &str| Name { family: f.into(), given: g.into(), suffix: String::new() };
        assert_eq!(names("{GCC Development Team}"), [pair("{GCC Development Team}", "")]);
        assert_eq!(
            names("Alexander {von Rhein} and Th{\\\"u}m, Thomas"),
            [pair("{von Rhein}", "Alexander"), pair("Th{\\\"u}m", "Thomas")]
        );
        assert_eq!(names("{Smith and Sons}, Ltd"), [pair("{Smith and Sons}", "Ltd")]);
        let e = entries("@misc{k, author = {{GCC Development Team}}, title = {T}}").remove(0);
        let bbl = biber_bbl(&[&e], "x", &Style::default());
        assert_eq!(bbl.matches('{').count(), bbl.matches('}').count(), "{bbl}");
    }

    #[test]
    fn the_bbl_keeps_inner_braces_and_adds_no_second_period() {
        let text = "@book{k, author = {Donald E. Knuth}, title = {The {\\TeX}book}, publisher = {A.}}\n";
        let e = entries(text);
        assert_eq!(e[0].title, "The \\TeXbook");
        let bbl = virtual_bbl(&[&e[0]], &Style::default());
        assert!(bbl.contains("\\newblock The {\\TeX}book.\n"), "{bbl}");
        assert!(bbl.contains("\\newblock A.\n"), "{bbl}");
    }

    /// A `.bib` holds whatever its user typed: no field, entry or style file, however broken, ends the run. Pins `and and`,
    /// at which the split into names cut before where the last name began.
    #[test]
    fn no_bibliography_text_is_too_broken() {
        const PIECES: [&str; 40] = [
            "and",
            " and ",
            " ",
            ",",
            "{",
            "}",
            "~",
            "-",
            "--",
            "\\",
            "\\'",
            "{\\\"",
            "é",
            "ß",
            "\u{301}",
            "😀",
            "A",
            "von",
            "others",
            "Last",
            "%",
            "\"",
            "#",
            "@",
            "=",
            "(",
            ")",
            "/",
            "..",
            "1999",
            "-1",
            "99999999999999999999",
            "\n",
            "\t",
            "$",
            "jan",
            "@book{k,",
            "author",
            "https://x",
            ".",
        ];
        let text = |seed: u64| crate::util::scrambled(seed, &PIECES, 9);
        for seed in 0..20_000u64 {
            let part = |k: u64| text(seed * 8 + k);
            let mut entry = entries("@article{k, title={T}}\n")[0].clone();
            entry.fields = ["author", "editor", "title", "date", "pages", "year", "month"]
                .iter()
                .zip(0..)
                .map(|(f, k)| (f.to_string(), part(k)))
                .collect();
            let written = format!("@book{{k, author={{{}}}, title={}, {}}}", part(0), part(1), part(7));
            let (listed, preamble) = database([written.as_str(), &part(7)], Backend::Bibtex, &[]);
            let style = |list| Style {
                list,
                sort_names: Some((3, 1)),
                prefix: seed % 2 == 0,
                preamble: preamble.clone(),
                ..Style::default()
            };
            for e in listed.iter().chain([&entry]) {
                virtual_bbl(&[e], &style(None));
                virtual_bbl(&[e], &style(Some("nyt/global")));
                convert::key_for(e, &[]);
                convert::match_keys(e);
            }
            convert::parse(&part(7), &[]);
            model::bst(&part(7));
            model::datamodel(&part(7));
        }
    }

    #[test]
    fn biber_initials_are_whole_letters_kept_apart() {
        let text = "@book{k, author = {Doe, Ann Bea and {\\\"U}lm, \\'Eva}, title = {T}}\n";
        let bbl = virtual_bbl(&[&entries(text)[0]], &Style { list: Some("x"), ..Style::default() });
        assert!(bbl.contains("giveni={A\\bibinitperiod\\bibinitdelim B\\bibinitperiod}"), "{bbl}");
        assert!(bbl.contains("familyi={{\\\"U}\\bibinitperiod}"), "{bbl}");
        assert!(bbl.contains("giveni={\\'E\\bibinitperiod}"), "{bbl}");
    }
    /// A `.bcf` whose run left lines not known names no list for certain: biber's `nty`
    /// default holds only for a whole one. Bug pinned: a damaged run's `.bcf` made a
    /// `.bbl` sorted `nty` for a document that asked for `nyvt`.
    #[test]
    fn a_damaged_bcf_names_no_default_list() {
        let any = crate::engine::tex::UNKNOWN_ANY;
        let named = "<bcf:datalist type=\"entry\" name=\"nyvt/global//global/global/global\">";
        assert_eq!(
            bcf_datalist(Some(&format!("<bcf:controlfile>\n{named}\n{any}\n"))),
            Some("nyvt/global//global/global/global")
        );
        assert_eq!(bcf_datalist(Some(&format!("<bcf:controlfile>\n{any}\n"))), None);
        assert_eq!(bcf_datalist(Some("<bcf:controlfile>\n")), Some("nty/global//global/global/global"));
    }

    /// The reader follows BibTeX's grammar, so an entry breaks exactly where BibTeX
    /// says `I was expecting a `,' or a `}'`, keeps the fields before the break, and the next
    /// `@` starts over. Pins the old reader, which stopped without a word at a missing comma
    /// and at `"a" # b`, losing every field after it.
    #[test]
    fn entries_break_where_bibtex_does() {
        let text = "@article{ok, journal = \"J\" # jan, year = 2001}\n\
                    @article{nocomma, author = {A} title = {T}}\n\
                    @article{quote, author = \"A }\", title = {T}}\n\
                    @article{open, author = {A {B}, title = {T}}\n\
                    @article{eaten, title = {T}}\n";
        let e = entries(text);
        let keys: Vec<&str> = e.iter().map(|e| e.key.as_str()).collect();
        // the unclosed brace takes its entry's close, so BibTeX gives up at the next `@`: `eaten` is read
        assert_eq!(keys, ["ok", "nocomma", "quote", "open", "eaten"]);
        assert_eq!(e[0].fault, None);
        assert_eq!(e[0].fields, [("journal".into(), "\"J\" # jan".into()), ("year".into(), "2001".into())]);
        assert_eq!(e[0].bare, ["journal", "year"]);
        let expected: Vec<Option<&str>> = e.iter().map(|e| e.fault.map(|f| f.1)).collect();
        let comma = Some("`,` or the entry's close");
        assert_eq!(expected, [None, comma, Some("balanced braces"), comma, None]);
        assert_eq!(e[1].fields, [("author".into(), "A".into())]);
        // the break is where the reader stands: the `t` of `title`, the `@` of the next entry
        assert_eq!(e[1].fault.map(|f| &text[f.0..f.0 + 5]), Some("title"));
        assert_eq!(e[3].fault.map(|f| &text[f.0..f.0 + 5]), Some("@arti"));
    }

    /// BibTeX's `"t" change.case$` lowers all but the first letter, one after `: `, and
    /// what braces protect; a `{\\` group is a special character, its command name kept.
    #[test]
    fn sentence_case_lowers_what_bibtex_lowers() {
        assert_eq!(sentence_case("LaTeX: A Document {P}reparation System"), "Latex: A document {P}reparation system");
        assert_eq!(sentence_case("Über {\\\"O}l a:B"), "Über {\\\"o}l a:b");
    }

    /// A constant means what the last `@string` before it says, also one an earlier
    /// constant built, and one no database defines stays as written. The linter's reader keeps
    /// values as written.
    #[test]
    fn the_database_expands_strings_in_order() {
        let a =
            "@string{j = {J.}}\n@string{jj = j # \" Two\"}\n@misc{x, journal = jj # { 3}, note = nosuch, year = 1999}";
        let b = "@string{j = {K.}}\n@misc{y, journal = j}";
        let (db, _) = database([a, b], Backend::Bibtex, &[("nosuch".into(), "No such".into())]);
        let fields = |i: usize| db[i].fields.iter().map(|f| f.1.as_str()).collect::<Vec<_>>();
        assert_eq!(fields(0), ["J. Two 3", "No such", "1999"]);
        assert_eq!(fields(1), ["K."]);
        assert_eq!(database(["@misc{y, journal = j}"], Backend::Bibtex, &[]).0[0].fields[0].1, "j");
        assert_eq!(entries(a)[0].fields[0].1, "jj # { 3}");
    }

    /// A child keeps its own fields and gains its parent's under the names the rule
    /// gives; its `crossref` goes, as BibTeX drops it for a parent not in the list.
    #[test]
    fn a_child_inherits_what_it_lacks() {
        let db = entries("@inproceedings{a, title = {A}, crossref = {P}}\n@proceedings{p, title = {T}, year = 1843}");
        let to = |_: &str, _: &str, f: &str| vec![if f == "title" { "booktitle".to_string() } else { f.to_string() }];
        let got = inherit(&db[0], &db, to);
        let want = [("title", "A"), ("booktitle", "T"), ("year", "1843")].map(|(n, v)| (n.to_string(), v.to_string()));
        assert_eq!(got.fields, want);
    }

    /// Biber sorts a list longer than `maxsortnames` by its first names alone and puts
    /// it after every list that spells them out, and a `von` part does not decide the letter:
    /// a citation's number is its place in this order.
    #[test]
    fn biber_sorts_cut_lists_last_and_von_names_under_the_family() {
        let db = entries(
            "@misc{cut, author = {Wa, Jo and Ku, Ty and Li, Li and Ze, An}}\n@misc{full, author = {Wa, Jo and Li, Li}}\n\
             @misc{von, author = {Oe de Mo}}\n@misc{n, author = {Ni, Al}}\n@misc{more, author = {Wa, Jo and others}}",
        );
        let all: Vec<&Entry> = db.iter().collect();
        let style = |sort_names, prefix| Style { list: Some("nty/global"), sort_names, prefix, ..Style::default() };
        let order = |bbl: String| ["{von}", "{n}", "{full}", "{cut}", "{more}"].map(|k| bbl.find(k).unwrap());
        let o = order(virtual_bbl(&all, &style(Some((3, 1)), false)));
        assert!(o[0] < o[1] && o[1] < o[2] && o[2] < o[3] && o[2] < o[4], "{o:?}");
        let o = order(virtual_bbl(&all, &style(None, true)));
        assert!(o[1] < o[3] && o[3] < o[2] && o[0] < o[1], "{o:?}");
    }

    /// `and others` is no person: biber hands over the names before it and a flag
    /// that makes biblatex print its `et al.`, and a `von` part is a name part of its own.
    #[test]
    fn others_and_von_parts_reach_the_bbl_as_biber_writes_them() {
        let db = entries("@misc{a, author = {Jane Doe and others}}\n@misc{b, author = {van der Roe, Pat}}");
        let bbl = virtual_bbl(&[&db[0], &db[1]], &Style { list: Some("nty/global"), ..Style::default() });
        assert!(bbl.contains("\\true{moreauthor}\n      \\true{morelabelname}\n      \\name{author}{1}"), "{bbl}");
        assert!(!bbl.contains("others"), "{bbl}");
        assert!(bbl.contains("family={Roe}") && bbl.contains("prefix={van der}"), "{bbl}");
        assert!(bbl.contains("prefixi={v\\bibinitperiod\\bibinitdelim d\\bibinitperiod}"), "{bbl}");
        assert_eq!(names("Oe de Mo"), [Name { family: "de Mo".into(), given: "Oe".into(), suffix: String::new() }]);
        assert!(virtual_bbl(&[&db[0]], &Style::default()).contains("Jane Doe et~al."));
    }

    /// Biber names each cited key it found no entry for once, in order, behind the aliases (biber 2.21 on
    /// `\\cite{zz}\\cite{a}\\cite{zz}`). Bug pinned: without it a corrected key left the `.bbl` as it was, and biblatex,
    /// which tells by its checksum whether biber ran, asked for one more run for good.
    #[test]
    fn a_key_no_database_holds_is_named_in_the_bbl() {
        let db = entries("@misc{k, title = {T}}");
        let style = Style { list: Some("nty/global"), missing: vec!["zz", "a", "zz"], ..Style::default() };
        let bbl = virtual_bbl(&[&db[0]], &style);
        assert!(
            bbl.ends_with("  \\enddatalist\n  \\missing{a}\n  \\missing{zz}\n\\endrefsection\n\\endinput\n"),
            "{bbl}"
        );
    }

    /// A sorting style orders by names, year, then title without its article; biber's
    /// template letters name the keys (`ydnt`: newest first). Unknown letters keep citation order.
    #[test]
    fn entries_go_in_the_styles_order() {
        let db = entries(
            "@misc{b, author = {Bo Zed}, title = {The B}, year = 2001}\n@misc{a, author = {Al Zed}, title = {A}, year = 2000}\n\
             @misc{c, title = {Anon}, year = 2002}",
        );
        let all: Vec<&Entry> = db.iter().collect();
        let order = |bbl: String| ["{a}", "{b}", "{c}"].map(|k| bbl.find(k).unwrap());
        let bst = model::Model { sorts: true, ..Default::default() };
        let o = order(virtual_bbl(&all, &Style { model: bst, ..Style::default() }));
        assert!(o[2] < o[0] && o[0] < o[1], "{o:?}");
        let o = order(virtual_bbl(&all, &Style { list: Some("ydnt/global"), ..Style::default() }));
        assert!(o[2] < o[1] && o[1] < o[0], "{o:?}");
        let o = order(virtual_bbl(&all, &Style { list: Some("anyt/global"), ..Style::default() }));
        assert!(o[1] < o[0] && o[0] < o[2], "{o:?}");
    }

    /// A fix edits a field in place, so each field knows its bytes: where its name
    /// starts and its value with the delimiters. A lone key is an entry to BibTeX.
    #[test]
    fn fields_know_their_bytes() {
        let text = "@Book(k, Title = {A  {B}},\n  year=1984 )\n@misc{lone}";
        let e = entries(text);
        assert_eq!(e[0].fields, [("title".into(), "A {B}".into()), ("year".into(), "1984".into())]);
        let (name, from, to) = e[0].at[0];
        assert_eq!((&text[name..name + 5], &text[from..to]), ("Title", "{A  {B}}"));
        assert_eq!(&text[e[0].at[1].1..e[0].at[1].2], "1984");
        assert_eq!(&text[e[0].span.0..e[0].span.1], "@Book(k, Title = {A  {B}},\n  year=1984 )");
        assert_eq!((e[1].key.as_str(), e[1].fault, e[1].fields.len()), ("lone", None, 0));
    }
}
