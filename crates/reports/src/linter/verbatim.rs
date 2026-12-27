//! Verbatim text, from the run itself: a verbatim environment changes the category code of `\`, so a
//! `OccKind::Catcode` occurrence for `\` at a `OccKind::BeginEnvironment` span is a body nothing in which was read as TeX.
//! Without a begin it is an inline reader (`\verb`, `\lstinline`), which ends on its line, or at its brace (`\url`).
//!
//! Such text is program text, not prose, so typography rules skip it. [`crate::linter::text::View::verbatim`]
//! is how a rule asks; it is built once per lint run.
//!
//! What an undefined command or environment leaves on the page is program text too: [`code`] adds it.

use crate::fixed::{HashMap, HashSet};
use std::collections::BTreeSet;
use std::rc::Rc;

use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::source::{byte_of_col, col_of_byte};
use crate::engine::tex::{FileId, Span};
use crate::linter::fix::{Sources, Text};

/// A file of the document itself, with its source.
pub struct File {
    pub id: FileId,
    pub text: Rc<Text>,
}

/// Every file of the document the run read, each once, whatever the path it was read by
/// (`\lstinputlisting{\jobname.tex}` finds the main file by its full one).
pub fn files(analysis: &Analysis, sources: &Sources) -> Vec<File> {
    let mut seen: HashSet<String> = HashSet::default();
    let mut out = Vec::new();
    for id in 0..analysis.files.len() as FileId {
        if !analysis.project_file(id) {
            continue;
        }
        let path = analysis.file_name(id).to_string();
        let (at, name) = (std::path::Path::new(&path), std::path::Path::new(&path).file_name());
        let again = |s: &String| {
            let s = std::path::Path::new(s);
            s.file_name() == name && crate::project::paths::same_file(s, at)
        };
        if seen.iter().any(again) {
            continue;
        }
        seen.insert(path.clone());
        let Some(text) = sources.get(&path) else { continue };
        out.push(File { id, text });
    }
    out
}

/// An environment the run read verbatim: the category code of `\` changed as it opened.
pub struct Verbatim {
    pub file: FileId,
    pub name: String,
    pub from: u32,
    /// The line of the `\end{…}` that closed it.
    pub to: u32,
    /// The column just past that `\end{…}`.
    pub after: u32,
}

/// What the run read verbatim: the environments, and where inline readers such as `\verb` start.
#[derive(Default)]
pub struct Verbatims {
    pub bodies: Vec<Verbatim>,
    /// A `\verb` and kin: from this column to the closing delimiter (or the line's end) nothing was read as TeX.
    /// One entry per line: only a braced argument goes on past its first.
    pub inline: Vec<(FileId, u32, u32, u32)>,
}

impl Verbatims {
    /// Adds the text from `at` to the line and column `reach`.
    fn cover(&mut self, at: Span, reach: (u32, u32)) {
        self.inline.push((at.file, at.line, at.col, if reach.0 == at.line { reach.1 } else { u32::MAX }));
        if reach.0 > at.line {
            let name = String::new();
            self.bodies.push(Verbatim { file: at.file, name, from: at.line, to: reach.0, after: reach.1 });
        }
    }
}

pub fn verbatims(analysis: &Analysis, files: &[File]) -> Verbatims {
    let texts: HashMap<FileId, Rc<Text>> = files.iter().map(|f| (f.id, f.text.clone())).collect();
    let start = crate::linter::shared::document_start(analysis);
    let mut escaped: HashSet<Span> = HashSet::default();
    let mut begins: HashMap<Span, &str> = HashMap::default();
    for occ in &analysis.facts.occurrences {
        match occ.kind {
            // what `\begin{document}` runs (biblatex reading its `.bbl`) sets `\` for a moment of its own
            OccKind::Catcode
                if verbatim_reader(occ) && texts.contains_key(&occ.span.file) && Some(occ.span) != start =>
            {
                escaped.insert(occ.span);
            }
            OccKind::BeginEnvironment if texts.contains_key(&occ.span.file) => {
                begins.insert(occ.span, &occ.key);
            }
            _ => {}
        }
    }
    if escaped.is_empty() {
        return Verbatims::default();
    }
    // Lines where the run expanded a control sequence typed there. listings makes `\` itself one.
    let read: HashSet<(FileId, u32)> = analysis
        .facts
        .expansions
        .iter()
        .filter(|e| !analysis.interner.name(e.name).starts_with(crate::engine::tex::ACTIVE))
        .filter(|e| {
            texts
                .get(&e.span.file)
                .is_some_and(|t| t.columns(e.span.line).get((e.span.col as usize).saturating_sub(1)) == Some(&'\\'))
        })
        .map(|e| (e.span.file, e.span.line))
        .collect();
    let mut out = Verbatims::default();
    for span in escaped {
        let Some(text) = texts.get(&span.file) else { continue };
        let Some(name) = begins.get(&span) else {
            let (last, end) = reader_end(text, span.line, span.col).unwrap_or((span.line, u32::MAX));
            out.inline.extend((span.line..=last).map(|line| {
                let from = if line == span.line { span.col } else { 1 };
                (span.file, line, from, if line == last { end } else { u32::MAX })
            }));
            continue;
        };
        // A body that expanded a typed command was read as TeX: `\` was sanitized only for a moment
        // (biblatex reading its `.bbl` at `\begin{document}`).
        if let Some((to, after)) = closing(text, name, span.line)
            && !(span.line + 1..to).any(|line| read.contains(&(span.file, line)))
        {
            out.bodies.push(Verbatim { file: span.file, name: (*name).to_string(), from: span.line, to, after });
        }
    }
    out
}

/// The line and column just past an inline reader's argument: `\name`, a star, `[…]`, then `{…}`
/// (which may run to the paragraph's end) or a text between two equal delimiters on the line. `None` otherwise.
fn reader_end(text: &Text, line: u32, col: u32) -> Option<(u32, u32)> {
    let chars: Vec<char> = text.line(line).chars().collect();
    let mut i = col.checked_sub(1)? as usize;
    (chars.get(i) == Some(&'\\')).then_some(())?;
    i += 1;
    while chars.get(i).is_some_and(|c| c.is_alphabetic() || *c == '@') {
        i += 1;
    }
    while chars.get(i).is_some_and(|c| *c == '*' || *c == ' ') {
        i += 1;
    }
    if chars.get(i) == Some(&'[') {
        i += chars[i..].iter().position(|c| *c == ']')? + 1;
    }
    let open = *chars.get(i)?;
    if open != '{' {
        return chars[i + 1..].iter().position(|c| *c == open).map(|j| (line, (i + j) as u32 + 3));
    }
    let mut depth = 0usize;
    let rest = (line + 1..=text.line_count() as u32).map(|n| (n, text.line(n))).take_while(|l| !l.1.trim().is_empty());
    for (n, body) in std::iter::once((line, text.line(line))).chain(rest) {
        for (j, c) in body.chars().enumerate().skip(if n == line { i + 1 } else { 0 }) {
            match c {
                '}' if depth == 0 => return Some((n, j as u32 + 2)),
                '}' => depth -= 1,
                '{' => depth += 1,
                _ => {}
            }
        }
    }
    None
}

/// Where the `\end{name}` that closes a body opened on `from` stands: its
/// line, and the column just past it.
fn closing(text: &Text, name: &str, from: u32) -> Option<(u32, u32)> {
    let (begin, needle) = (format!("\\begin{{{name}}}"), format!("\\end{{{name}}}"));
    let last = text.body().lines().count() as u32;
    for line in from..=last {
        let body = text.line(line);
        // On the opening line the body starts after `\begin{name}`.
        let start = match line == from {
            true => body.find(&begin).map_or(0, |at| at + begin.len()),
            false => 0,
        };
        if start > body.len() {
            continue;
        }
        if let Some(at) = body[start..].find(&needle) {
            let end = start + at + needle.len();
            return Some((line, body[..end].chars().count() as u32 + 1));
        }
    }
    None
}

/// The source lines every verbatim body covers, for asking whether a
/// position stands in one.
#[derive(Default)]
pub struct Bodies {
    inside: HashSet<(FileId, u32)>,
    /// The closing line of each body, with the column its text ends at.
    last: HashMap<(FileId, u32), u32>,
    /// A line inline readers ran on, with the columns each covered.
    from: HashMap<(FileId, u32), Vec<(u32, u32)>>,
}

impl Bodies {
    pub fn of(verbatims: &Verbatims) -> Bodies {
        let mut bodies = Bodies::default();
        for v in &verbatims.bodies {
            for line in v.from + 1..v.to {
                bodies.inside.insert((v.file, line));
            }
            let at = bodies.last.entry((v.file, v.to)).or_insert(v.after);
            *at = (*at).max(v.after);
        }
        for (file, line, col, end) in &verbatims.inline {
            bodies.from.entry((*file, *line)).or_default().push((*col, *end));
        }
        bodies
    }

    pub fn holds(&self, file: FileId, line: u32, col: u32) -> bool {
        self.inside.contains(&(file, line))
            || self.last.get(&(file, line)).is_some_and(|after| col < *after)
            || self
                .from
                .get(&(file, line))
                .is_some_and(|runs| runs.iter().any(|&(from, end)| (from..end).contains(&col)))
    }

    pub fn is_empty(&self) -> bool {
        self.inside.is_empty() && self.last.is_empty() && self.from.is_empty()
    }
}

/// Whether the run read any source verbatim at all, asked before the
/// document's files are read from disk for a document that has none.
fn any(analysis: &Analysis) -> bool {
    analysis.facts.occurrences.iter().any(verbatim_reader)
}

/// A category code change that stops `\` from being an escape: setting it
/// to 0 (`\ref`'s sanitizing restores it) reads nothing verbatim.
pub fn verbatim_reader(occ: &crate::analysis::facts::Occurrence) -> bool {
    occ.kind == OccKind::Catcode && occ.key == "\\" && occ.detail.as_deref() != Some("0")
}

fn verbatim_of(analysis: &Analysis, sources: &Sources) -> Verbatims {
    match any(analysis) {
        true => verbatims(analysis, &files(analysis, sources)),
        false => Verbatims::default(),
    }
}

/// What an editor has to leave as written without knowing any names.
#[derive(serde::Serialize)]
pub struct Called<'a> {
    /// Environments whose body the run read verbatim.
    pub envs: BTreeSet<&'a str>,
    /// Environments whose `\begin` made the end of a line active (`\obeylines`): a line break in one shows.
    pub lines: BTreeSet<&'a str>,
    /// Commands the files call that read verbatim.
    pub commands: BTreeSet<&'a str>,
}

/// The environments and commands of the document as [`Called`] says.
pub fn called(analysis: &Analysis) -> Called<'_> {
    let facts = &analysis.facts;
    let spans: HashSet<_> = facts.occurrences.iter().filter(|o| verbatim_reader(o)).map(|o| o.span).collect();
    let end = analysis.interner.lookup("end");
    let ends: HashSet<_> = (facts.expansions.iter())
        .filter(|e| Some(e.name) == end && e.within.is_none())
        .map(|e| (e.span.file, e.span.line))
        .collect();
    // the document's `\begin` may read verbatim for a moment: its `\end` is then a call, a verbatim body's is text
    let called: HashSet<&str> = (facts.occurrences.iter())
        .filter(|o| o.kind == OccKind::EndEnvironment && ends.contains(&(o.span.file, o.span.line)))
        .map(|o| o.key.as_str())
        .collect();
    let begins = || facts.occurrences.iter().filter(|o| o.kind == OccKind::BeginEnvironment);
    let envs = begins()
        .filter(|o| spans.contains(&o.span) && !called.contains(o.key.as_str()))
        .map(|o| o.key.as_str())
        .collect();
    let breaking: HashSet<_> = (facts.occurrences.iter())
        .filter(|o| o.kind == OccKind::Catcode && o.key == "\r" && o.detail.as_deref() == Some("13"))
        .map(|o| o.span)
        .collect();
    let lines = begins().filter(|o| breaking.contains(&o.span)).map(|o| o.key.as_str()).collect();
    let commands = (facts.expansions.iter())
        .filter(|e| e.within.is_none() && spans.contains(&e.span))
        .map(|e| analysis.interner.name(e.name))
        .filter(|n| !matches!(*n, "begin" | "end"))
        .collect();
    Called { envs, lines, commands }
}

/// Every position the run read verbatim, built once per lint run.
pub fn map(analysis: &Analysis, sources: &Sources) -> Bodies {
    Bodies::of(&verbatim_of(analysis, sources))
}

/// `name` from the kernel's message that `\begin{name}` is undefined.
pub fn undefined_environment(message: &str) -> Option<&str> {
    crate::linter::correctness::between(message, "LaTeX Error: Environment ", " undefined")
}

/// The verbatim bodies, and those plus what undefined commands and environments leave behind
/// (unknown code, not prose: nobody knows what TeX makes of those characters). Third, what undefined ones alone were
/// given to read: an error in there may follow from theirs.
pub fn code(analysis: &Analysis, sources: &Sources) -> [Bodies; 3] {
    let mut out = verbatim_of(analysis, sources);
    let verbatim = Bodies::of(&out);
    let mut lost = Verbatims::default();
    // Undefined commands and those `lints.quiet-arguments` names: their
    // arguments are read as code, not prose.
    let quiet = &analysis.settings.lints.quiet_arguments.commands;
    let commands = (analysis.facts.expansions.iter())
        .filter(|e| e.meaning.undefined() || quiet.iter().any(|q| analysis.interner.name(e.name) == q))
        .map(|e| (e.span, None, e.meaning.undefined()));
    let environments = crate::linter::shared::messages(analysis, |text| undefined_environment(text).map(drop))
        .map(|(_, o, ())| (o.span, undefined_environment(&o.key), true));
    // A command LaTeX or a package refused (`\usepackage` in the body) leaves its arguments to be set as text.
    let refused = (analysis.facts.occurrences.iter())
        .filter(|o| ["LaTeX Error", "Package ", "Class "].iter().any(|by| o.key.starts_with(by)))
        .filter(|o| crate::linter::shared::is_error(analysis, o))
        .map(|o| (o.span, None, false));
    let mut seen = HashSet::default();
    for (span, name, undefined) in commands.chain(environments).chain(refused) {
        if !seen.insert((span, name)) || !analysis.project_file(span.file) {
            continue;
        }
        let Some(text) = sources.get(analysis.file_name(span.file)) else { continue };
        // A quiet command is defined: it read its arguments and no more.
        let reach = match undefined {
            true => {
                name.and_then(|name| environment_end(&text, name, span)).unwrap_or_else(|| statement_end(&text, span))
            }
            false => arguments_end(&text, span),
        };
        out.cover(span, reach);
        if undefined {
            let read = name.and_then(|name| environment_end(&text, name, span));
            // the command itself is not in what it reads
            lost.cover(Span { col: span.col + 1, ..span }, read.unwrap_or_else(|| arguments_end(&text, span)));
        }
    }
    // An argument TeX scanned a number or length from is data, whatever it left over (`\cline{1-1,2-2}` sets `,2-2`).
    let document = |file: FileId| analysis.project_file(file);
    out.inline.extend(crate::analysis::roles::scanned_arguments(analysis).iter().filter(|a| document(a.0)));
    [verbatim, Bodies::of(&out), Bodies::of(&lost)]
}

/// Each character of `text` from `at` on, with its line and byte offset in
/// it. A comment is skipped, and so is what a `\` escapes. `None` marks a line's end.
/// A line is read only as far as the caller goes: a long one may hold a thousand commands.
fn walk(text: &Text, at: Span) -> impl Iterator<Item = (u32, usize, Option<char>)> + '_ {
    (at.line..=text.line_count() as u32).flat_map(move |line| {
        let body = text.line(line);
        let start = if line == at.line { byte_of_col(body, at.col.max(1)) } else { 0 };
        let mut chars = body[start..].char_indices();
        let read = std::iter::from_fn(move || {
            let (byte, c) = chars.next().filter(|(_, c)| *c != '%')?;
            if c == '\\' {
                chars.next();
            }
            Some((line, byte + start, Some(c)))
        });
        read.chain(std::iter::once((line, body.len(), None)))
    })
}

/// Where the `\end{name}` closing the `\begin{name}` at `at` ends, nested
/// ones counted. `None` when the file holds none, as in a macro's body.
fn environment_end(text: &Text, name: &str, at: Span) -> Option<(u32, u32)> {
    let (begin, end) = (format!("\\begin{{{name}}}"), format!("\\end{{{name}}}"));
    let mut depth = 0u32;
    for (line, byte, c) in walk(text, at) {
        let rest = &text.line(line)[byte..];
        if c == Some('\\') && rest.starts_with(&begin) {
            depth += 1;
        } else if c == Some('\\') && rest.starts_with(&end) {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some((line, col_of_byte(text.line(line), byte + end.len())));
            }
        }
    }
    None
}

/// Where the statement of the undefined command at `at` ends: past its
/// braced and bracketed arguments, however many lines they take, at the
/// first `;` outside them, the `}` closing the group it stands in, or the
/// line's end. A line opening with `{` or `[` carries on the arguments.
fn statement_end(text: &Text, at: Span) -> (u32, u32) {
    let (mut braces, mut brackets) = (0u32, 0u32);
    let mut last = at.line;
    for (line, byte, c) in walk(text, at) {
        last = line;
        match c {
            Some('{') => braces += 1,
            Some('}') if braces == 0 => return (line, col_of_byte(text.line(line), byte)),
            Some('}') => braces -= 1,
            Some('[') if braces == 0 => brackets += 1,
            Some(']') if braces == 0 => brackets = brackets.saturating_sub(1),
            Some(';') if braces == 0 && brackets == 0 => return (line, col_of_byte(text.line(line), byte + 1)),
            None if braces == 0 => {
                let next = text.line(line + 1).trim_start();
                if !next.starts_with(['{', '[']) && (brackets == 0 || next.is_empty()) {
                    break;
                }
            }
            _ => {}
        }
    }
    (last, u32::MAX)
}

/// Where the arguments of the command at `at` end: past its name, a star,
/// and the `{…}` and `[…]` that follow with nothing between, however many
/// lines one takes. What stands after them (`\todo{x})`) is the author's text.
fn arguments_end(text: &Text, at: Span) -> (u32, u32) {
    // The group open now: its closer and the braces open inside it.
    let mut group: Option<(char, u32)> = None;
    let (mut end, mut name) = ((at.line, at.col), true);
    for (line, byte, c) in walk(text, at).skip(1) {
        let Some(c) = c else {
            if group.is_none() {
                break;
            }
            continue;
        };
        let after = (line, col_of_byte(text.line(line), byte + c.len_utf8()));
        match (group, c) {
            (None, c) if name && (c.is_alphabetic() || c == '@' || c == '*') => end = after,
            (None, '{') => group = Some(('}', 0)),
            (None, '[') => group = Some((']', 0)),
            (None, _) => break,
            (Some((close, 0)), c) if c == close => (group, end) = (None, after),
            (Some((close, depth)), '{') => group = Some((close, depth + 1)),
            (Some((close, depth)), '}') => group = Some((close, depth.saturating_sub(1))),
            _ => {}
        }
        name &= group.is_none() && end == after;
    }
    match group {
        Some(_) => (text.line_count() as u32, u32::MAX),
        None => end,
    }
}
