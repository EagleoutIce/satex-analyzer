//! The type of the text at a position ([`type_at`]), from the run's facts:
//! what TeX read the text as (`Facts::types`), the kind of name a
//! `\csname` formed from it (`Facts::slots`), else the role of the
//! argument it stands in ([`roles::roles_probed`]) for text the run has
//! not seen. Completion and hover ask it, then offer what fits the type.

use super::handlers::{Arg, argument_at, uncommented};
use crate::analysis::machine::Analysis;
use crate::analysis::roles::{self, KeyKind, RoleKind, Ty};
use crate::engine::builtins::{LoadKind, OccKind};
use crate::engine::tex::{FileId, Span};
use crate::fixed::HashSet;
use crate::text::{Pos, Text};

/// What ends a name typed in an argument: a group, a list's comma, a key's `=`, a space.
pub(super) const ENDS: &str = "{}[](),=;\\ \t%";

/// How many lines before the cursor an argument may have opened.
pub(super) const LINES: u32 = 12;

/// The argument the cursor is in, from the `\` of its command: owned, as it may span lines.
pub(super) struct Place {
    pub cmd: String,
    pub open: char,
    pub groups: String,
    pub inside: String,
    /// Where the command's `\` stands.
    pub at: Pos,
}

impl Place {
    pub fn arg(&self) -> Arg<'_> {
        Arg { cmd: &self.cmd, open: self.open, groups: &self.groups, col: self.at.col, inside: &self.inside }
    }

    /// The environment whose argument it is (`\\begin{minted}{…}`), its name aside.
    pub fn environment(&self) -> Option<String> {
        let name = self.groups.trim_start().strip_prefix('{').filter(|_| self.cmd == "begin")?;
        Some(name.split_once('}')?.0.trim().to_string())
    }

    /// How many `[…]` stand before it.
    pub fn brackets(&self) -> usize {
        let mut depth = 0i32;
        let opens = |c: &char| {
            depth += i32::from(matches!(c, '{' | '[')) - i32::from(matches!(c, '}' | ']'));
            *c == '[' && depth == 1
        };
        self.groups.chars().filter(opens).count()
    }

    /// Which braced argument it is, from 0.
    pub fn nth(&self) -> usize {
        roles::braced_groups(&self.groups).len()
    }
}

/// One type the text at the cursor has, and the name it is part of.
pub(super) struct Hit {
    pub ty: Ty,
    /// What the code puts before and after the text to form the name it reads:
    /// a `\csname`'s `r@`, a library's `tikzlibrary` and `.code.tex`.
    pub prefix: String,
    pub suffix: String,
    /// Whether the code reads a file so named.
    pub file: bool,
    /// Whether the text defines the name rather than refers to one (`\label{…}`).
    pub defines: bool,
    /// The part of the item the name is, where only its end is (`b` of `a.b`, a node's anchor).
    pub typed: Option<String>,
    /// Whether the text is a key's value (`language=…`): only values fit there.
    pub value: bool,
}

impl Hit {
    pub fn of(ty: Ty) -> Hit {
        Hit { ty, prefix: String::new(), suffix: String::new(), file: false, defines: false, typed: None, value: false }
    }

    /// Whether the text is a declared key's whole name (`\gls{⟨label⟩}`), not an item of a
    /// list a key is read from (`\pgfkeys{/demo/.cd,⟨keys⟩}`).
    pub fn names_key(&self) -> bool {
        self.ty == Ty::Key(KeyKind::Declared)
            && !self.value
            && ![&self.prefix, &self.suffix].iter().any(|a| a.contains([',', '=']))
    }
}

/// The name at the cursor: its start and what is typed of it.
pub(super) struct Item {
    pub typed: String,
    /// The column of its first character.
    pub col: u32,
}

/// Everything [`type_at`] found: the types, the argument, the item.
pub(super) struct At {
    pub hits: Vec<Hit>,
    pub place: Option<Place>,
    pub item: Item,
}

/// The types of the text at `pos` of `path`: what the argument's command takes, then what the run read
/// there. Nothing in a comment, a control sequence's name, or text the run set verbatim.
pub(super) fn type_at(analysis: &Analysis, doc: &Text, path: &str, pos: Pos) -> At {
    let line = doc.line(pos.line);
    let cut = crate::engine::source::byte_of_col(line, pos.col);
    let (before, after) = line.split_at(cut);
    let typed: String =
        before.chars().rev().take_while(|c| !ENDS.contains(*c)).collect::<Vec<_>>().into_iter().rev().collect();
    let item = Item { col: pos.col - crate::engine::source::columns(&typed) as u32, typed };
    let mut at = At { hits: Vec::new(), place: None, item };
    let code = uncommented(before);
    let lead = &before[..before.len() - at.item.typed.len()];
    if code.len() < before.len() {
        return at;
    }
    if let Some(k) = overlay(analysis, doc, path, pos, &at.item) {
        let typed = at.item.typed[k + 1..].trim_end_matches('>').to_string();
        at.item = Item { col: at.item.col + crate::engine::source::columns(&at.item.typed[..=k]) as u32, typed };
        at.hits.push(Hit::of(Ty::Overlay));
        return at;
    }
    if lead.ends_with('\\') {
        return at;
    }
    at.place = place(doc, pos);
    let file = file_of(analysis, path);
    if let (Some(file), Some(p)) = (file, &at.place)
        && set_as_text(analysis, Span { file, line: p.at.line, col: p.at.col })
    {
        return at;
    }
    if let Some(p) = &at.place {
        at.hits.extend(argument_types(analysis, p));
    }
    // what the run made of this very text
    if let Some(file) = file {
        let span = Span { file, line: pos.line, col: at.item.col };
        let read = analysis.facts.types.get(&span).copied();
        if let Some(prefix) = analysis.facts.slots.get(&span) {
            let ty = read.filter(|t| matches!(t, Ty::Key(_) | Ty::File(_))).unwrap_or(Ty::Name);
            at.hits.push(Hit { prefix: prefix.clone(), ..Hit::of(ty) });
        } else if let Some(ty) = read.filter(|t| *t != Ty::Bottom) {
            at.hits.push(Hit::of(ty));
        }
    }
    at.hits.extend(super::handlers::node_hits(analysis, doc, pos));
    // a number the run set on the page (`(5in)`) is text
    if let Some(n) = dimension(before, after)
        && !file.is_some_and(|file| {
            set_at(analysis, Span { file, line: pos.line, col: pos.col - n as u32 }, |c| c.is_ascii_digit() || c == '.')
        })
    {
        at.hits.push(Hit::of(Ty::Dimen));
    }
    // a type below another says more of the text: a label's slot is no bare name
    let tys: Vec<Ty> = at.hits.iter().map(|h| h.ty).collect();
    at.hits.retain(|h| !tys.iter().any(|t| *t != h.ty && t.leq(h.ty)));
    at
}

/// The byte of the `<` in `item` when the text after it is an overlay specification: the run read
/// text there as one, or the command or environment before the `<` reads one elsewhere in the file.
fn overlay(analysis: &Analysis, doc: &Text, path: &str, pos: Pos, item: &Item) -> Option<usize> {
    let k = item.typed.rfind('<')?;
    if item.typed[k + 1..].trim_end_matches('>').contains(['>', '<']) {
        return None;
    }
    let file = file_of(analysis, path)?;
    let col = item.col + crate::engine::source::columns(&item.typed[..=k]) as u32;
    let read = |line: u32, col: u32| analysis.facts.types.get(&Span { file, line, col }) == Some(&Ty::Overlay);
    if read(pos.line, col) {
        return Some(k);
    }
    // what stands before a `<`: a control word, or a `\begin`'s `{name}`
    let head = |line: &str, lt: usize| -> Option<String> {
        let before = &line[..lt];
        let word = before.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '@');
        if word.len() < before.len() && word.ends_with('\\') {
            return Some(before[word.len() - 1..].to_string());
        }
        let open = before.strip_suffix('}')?.rfind("\\begin{")?;
        Some(before[open..].to_string())
    };
    let line = doc.line(pos.line);
    let lt = crate::engine::source::byte_of_col(line, col - 1);
    let mine = head(line, lt)?;
    let seen = analysis.facts.types.iter().filter(|(s, t)| **t == Ty::Overlay && s.file == file).any(|(s, _)| {
        let l = doc.line(s.line);
        let at = crate::engine::source::byte_of_col(l, s.col);
        at > 0 && l.get(at - 1..at) == Some("<") && head(l, at - 1).as_deref() == Some(mine.as_str())
    });
    seen.then_some(k)
}

/// Whether a call of the place's command may read an argument there: text in braces after a command without arguments
/// (`\\today{…}`) is a group of its own. Only what bounds the call denies one: its definition, or a whole probe. The
/// calls the run saw are examples, and code that tests for a character (TikZ's `\\node`) reads on by what it finds.
fn reads(analysis: &Analysis, p: &Place) -> bool {
    use crate::engine::tex::ArgType as A;
    let env = p.environment();
    let name = env.as_deref().unwrap_or(&p.cmd);
    let nth = p.nth().saturating_sub(usize::from(env.is_some()));
    // a call was seen to name something there, or the conventions say so, whatever a probe of a run that ended in
    // an error reads (`\\end` where an environment is still open)
    let named = |r: &roles::Role| r.arg == nth && !matches!(r.kind, RoleKind::Type(_));
    if p.open == '{' && roles::roles(analysis, name).iter().any(named) {
        return true;
    }
    let Some(sym) = analysis.interner.lookup(name) else { return true };
    let meaning = analysis.env.meaning(sym);
    let items = crate::queries::query::call_bounds(analysis, sym, meaning.as_macro().map(|m| &**m), true);
    let Some(items) = items else { return true };
    // an item no bracket shows (a delimited text, a keyword, a character tested for) leaves the count open
    let open = |i: &A| matches!(i, A::Until(_) | A::Quantity(_) | A::Keyword { .. } | A::Literal(_) | A::TokenFlag(_));
    if items.iter().any(open) {
        return true;
    }
    let braced = |i: &&A| matches!(i, A::Mandatory | A::Embellishment(_) | A::Delimited { open: '{', .. });
    let bracketed = |i: &&A| matches!(i, A::Optional(_) | A::Delimited { open: '[', .. });
    match p.open {
        '{' => nth < items.iter().filter(braced).count(),
        _ => p.brackets() < items.iter().filter(bracketed).count(),
    }
}

/// What the argument `p` takes, by its command's roles: per role of a
/// braced one, the key list or the options of a bracketed one.
fn argument_types(analysis: &Analysis, p: &Place) -> Vec<Hit> {
    if !reads(analysis, p) {
        return Vec::new();
    }
    let mut out = argument_roles(analysis, p);
    // a key's value of a kind the run read there before
    let loads = out.iter().any(|h| h.ty == Ty::Options);
    let value = roles::value_key(&p.inside, p.inside.len()).and_then(|k| roles::value_type(analysis, k));
    if let Some(ty) = value.filter(|_| !loads) {
        out.insert(0, Hit { value: true, ..Hit::of(ty) });
    }
    out
}

fn argument_roles(analysis: &Analysis, p: &Place) -> Vec<Hit> {
    // an environment's arguments after its name are its command's (`\begin{minted}{python}`)
    if let Some(env) = p.environment().filter(|_| p.open == '{') {
        let nth = p.nth() - 1;
        let roles = roles::roles(analysis, &env);
        let named = roles.iter().filter(|r| r.arg == nth && matches!(r.ty(), Ty::Key(k) if k != KeyKind::Any));
        return named.map(|r| Hit { prefix: r.prefix.clone(), suffix: r.suffix.clone(), ..Hit::of(r.ty()) }).collect();
    }
    let mut all = roles::roles_probed(analysis, &p.cmd);
    // a command the run looked colors up or defined them through: which argument names one, from its probe
    let sym = analysis.interner.lookup(&p.cmd);
    let via = |s| {
        analysis.facts.color_uses.iter().any(|u| u.via == Some(s))
            || analysis.facts.colors.iter().any(|c| c.via == Some(s))
    };
    if sym.is_some_and(via) && !all.iter().any(|r| r.kind == RoleKind::Type(Ty::Key(KeyKind::Color))) {
        let probed = sym.map(|s| crate::analysis::probe::argument_roles(analysis, s)).unwrap_or_default();
        all.extend(probed.into_iter().filter(|r| r.kind == RoleKind::Type(Ty::Key(KeyKind::Color))));
    }
    let hit = |ty, prefix: &str, suffix: &str, file| Hit {
        prefix: prefix.into(),
        suffix: suffix.into(),
        file,
        ..Hit::of(ty)
    };
    if p.open == '[' {
        let loads = all.iter().any(|r| matches!(r.kind, RoleKind::Load(LoadKind::Class | LoadKind::Package)));
        return vec![hit(if loads { Ty::Options } else { Ty::Key(KeyKind::Option) }, "", "", false)];
    }
    let nth = p.nth();
    // a role of no kind of name (a message, a write carrying the text) offers nothing
    let mine: Vec<&roles::Role> =
        all.iter().filter(|r| r.arg == nth && !matches!(r.ty(), Ty::Key(KeyKind::Any) | Ty::Bottom)).collect();
    let mut out: Vec<Hit> = mine
        .iter()
        .map(|r| Hit {
            defines: matches!(r.kind, RoleKind::Occ(OccKind::Label | OccKind::BibItem | OccKind::Key)),
            ..hit(r.ty(), &r.prefix, &r.suffix, matches!(r.kind, RoleKind::Load(_)))
        })
        .collect();
    // a key list: a command the run saw store keys, or a `/path` in the list. A colour may stand in one
    // (`\\tikzset{red}`)
    let keyed = mine.iter().all(|r| match r.kind {
        RoleKind::Occ(k) => matches!(k, OccKind::Key | OccKind::KeyUse),
        RoleKind::Load(_) => false,
        RoleKind::Type(t) => !matches!(t, Ty::Key(_) | Ty::File(_)) || t == Ty::Key(KeyKind::Color),
    });
    let path = p.inside.split(',').any(|k| k.trim_start().starts_with('/'));
    // an argument that names a declared key whole is no list
    let named = out.iter().any(Hit::names_key);
    if keyed && (path || (!named && super::handlers::reads_keys(analysis, &p.arg()))) {
        out.insert(0, hit(Ty::Key(KeyKind::Option), "", "", false));
    }
    out
}

/// The argument the cursor is in, opened on its line or one of the
/// [`LINES`] before; their comments left out.
fn place(doc: &Text, pos: Pos) -> Option<Place> {
    let first = pos.line.saturating_sub(LINES).max(1);
    let mut text = String::new();
    let mut starts = Vec::new();
    for n in first..pos.line {
        starts.push((text.len(), n));
        text.push_str(uncommented(doc.line(n)));
        text.push('\n');
    }
    starts.push((text.len(), pos.line));
    let line = doc.line(pos.line);
    text.push_str(&line[..crate::engine::source::byte_of_col(line, pos.col)]);
    let arg = argument_at(&text)?;
    // the `\`'s line and column, from its offset in the window
    let off = text.len() - arg.inside.len() - 1 - arg.groups.len();
    let off = text[..off].rfind('\\')?;
    let &(start, n) = starts.iter().rev().find(|(s, _)| *s <= off)?;
    let at = Pos::new(n, crate::engine::source::col_of_byte(&text[start..], off - start));
    Some(Place {
        cmd: arg.cmd.to_string(),
        open: arg.open,
        groups: arg.groups.to_string(),
        inside: arg.inside.to_string(),
        at,
    })
}

/// The id of the file at `path` in the run.
pub(super) fn file_of(analysis: &Analysis, path: &str) -> Option<crate::engine::tex::FileId> {
    let path = std::path::Path::new(path);
    (0..analysis.files.len())
        .filter_map(|i| crate::engine::tex::FileId::try_from(i).ok())
        .find(|&i| crate::project::paths::same_file(std::path::Path::new(analysis.file_name(i)), path))
}

/// Whether the run set the `\` at `span` as a character (`verbatim`). A command's
/// output carries the command's place: only a `\` set there is the `\` itself.
pub(super) fn set_as_text(analysis: &Analysis, span: Span) -> bool {
    set_at(analysis, span, |c| c == '\\')
}

/// Whether the run set a character `is` takes at `span`.
fn set_at(analysis: &Analysis, span: Span, is: impl Fn(char) -> bool) -> bool {
    let text = &analysis.facts.text;
    text.chars.chars().zip(&text.at).any(|(c, s)| s.span == span && is(c))
}

/// The bytes of `doc`, the file `file`, at which a command the file itself calls ran: not one in an arm
/// TeX skipped, in a comment, in a listing or in a macro's body.
pub(super) fn ran(analysis: &Analysis, doc: &Text, file: FileId) -> HashSet<usize> {
    (analysis.facts.expansions.iter().filter(|e| e.span.file == file && e.within.is_none()))
        .filter_map(|e| doc.offset(Pos::new(e.span.line, e.span.col)))
        .collect()
}

/// [`set_as_text`], or the run expanded the `\` as an active character (listings' code):
/// no control sequence starts there. A listing's own `\end{lstlisting}` reads so too.
pub(super) fn read_as_text(analysis: &Analysis, span: Span) -> bool {
    let backslash = format!("{}\\", crate::engine::tex::ACTIVE);
    set_as_text(analysis, span)
        || analysis.facts.expansions.iter().any(|e| e.span == span && analysis.interner.name(e.name) == backslash)
}

/// Whether a number with a unit's first letters stands at the cursor (`2.5c`) where a quantity goes:
/// an argument's or a key's value, or after a control word (`\\vskip 2c`). Returns how far back it starts.
fn dimension(before: &str, after: &str) -> Option<usize> {
    let letters = before.chars().rev().take_while(char::is_ascii_alphabetic).count();
    let head = &before[..before.len() - letters];
    let digits = head.chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').count();
    let lead = head[..head.len() - digits].trim_end_matches([' ', '-', '+']);
    let word = lead.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '@');
    (digits > 0
        && (lead.ends_with(['{', '[', '(', '=', ',']) || (word.len() < lead.len() && word.ends_with('\\')))
        && !after.starts_with(|c: char| c.is_ascii_alphanumeric()))
    .then_some(digits + letters)
}
