use super::handlers::{Arg, argument_at, uncommented};
use crate::analysis::machine::Analysis;
use crate::analysis::roles::{self, KeyKind, RoleKind, Ty};
use crate::engine::builtins::{LoadKind, OccKind};
use crate::engine::tex::{FileId, Span};
use crate::fixed::HashSet;
use crate::text::{Pos, Text};

pub(super) const ENDS: &str = "{}[](),=;\\ \t%";

pub(super) const LINES: u32 = 12;

pub(super) struct Place {
    pub cmd: String,
    pub open: char,
    pub groups: String,
    pub inside: String,
    pub at: Pos,
}

impl Place {
    pub fn arg(&self) -> Arg<'_> {
        Arg { cmd: &self.cmd, open: self.open, groups: &self.groups, col: self.at.col, inside: &self.inside }
    }

    pub fn environment(&self) -> Option<String> {
        let name = self.groups.trim_start().strip_prefix('{').filter(|_| self.cmd == "begin")?;
        Some(name.split_once('}')?.0.trim().to_string())
    }

    pub fn brackets(&self) -> usize {
        let mut depth = 0i32;
        let opens = |c: &char| {
            depth += i32::from(matches!(c, '{' | '[')) - i32::from(matches!(c, '}' | ']'));
            *c == '[' && depth == 1
        };
        self.groups.chars().filter(opens).count()
    }

    pub fn nth(&self) -> usize {
        roles::braced_groups(&self.groups).len()
    }
}

pub(super) struct Hit {
    pub ty: Ty,
    pub prefix: String,
    pub suffix: String,
    pub file: bool,
    pub defines: bool,
    pub typed: Option<String>,
    pub value: bool,
}

impl Hit {
    pub fn of(ty: Ty) -> Hit {
        Hit { ty, prefix: String::new(), suffix: String::new(), file: false, defines: false, typed: None, value: false }
    }

    pub fn names_key(&self) -> bool {
        self.ty == Ty::Key(KeyKind::Declared)
            && !self.value
            && ![&self.prefix, &self.suffix].iter().any(|a| a.contains([',', '=']))
    }
}

pub(super) struct Item {
    pub typed: String,
    pub col: u32,
}

pub(super) struct At {
    pub hits: Vec<Hit>,
    pub place: Option<Place>,
    pub item: Item,
}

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
    if let Some(file) = file {
        let span = Span { file, line: pos.line, col: at.item.col };
        let read = analysis.facts.types.get(&span).copied();
        if let Some(prefix) = analysis.facts.slot(span) {
            let ty = read.filter(|t| matches!(t, Ty::Key(_) | Ty::File(_))).unwrap_or(Ty::Name);
            at.hits.push(Hit { prefix: prefix.to_string(), ..Hit::of(ty) });
        } else if let Some(ty) = read.filter(|t| *t != Ty::Bottom)
            // an option the run read as a key is still one of the load's options, offered as those
            && !at.hits.iter().any(|h| h.ty == Ty::Options)
        {
            at.hits.push(Hit::of(ty));
        }
    }
    // nothing is written there yet for the run to say what it names, so the command is asked
    let lists = |h: &Hit| {
        !h.prefix.is_empty() || matches!(h.ty, Ty::Key(_) | Ty::File(_) | Ty::Named(_) | Ty::Reg(_) | Ty::Register)
    };
    if !at.hits.iter().any(lists)
        && let Some(p) = at.place.as_ref().filter(|p| p.open == '{' && p.environment().is_none())
        && let Some(sym) = analysis.interner.lookup(&p.cmd)
    {
        if at.item.typed.is_empty()
            && p.inside.trim().is_empty()
            && let Some(prefix) = crate::analysis::probe::name_prefix(analysis, sym, &p.groups)
        {
            at.hits.push(Hit { prefix, ..Hit::of(Ty::Name) });
        } else if in_preamble(doc, p.at) {
            // a command the body refuses is asked where it stands: its keys are the names of the store it looks them
            // up in, as for a key that is half typed
            let stores = crate::analysis::probe::preamble_stores(analysis, sym, &p.groups, p.open);
            at.hits.extend(stores.into_iter().map(|prefix| Hit { prefix, ..Hit::of(Ty::Name) }));
        }
    }
    at.hits.extend(super::handlers::node_hits(analysis, doc, pos));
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

/// Whether `at` stands before the `\begin{document}` of its file.
fn in_preamble(doc: &Text, at: Pos) -> bool {
    let begins = |n: u32| uncommented(doc.line(n)).contains("\\begin{document}");
    !(1..=at.line).any(begins) && (at.line + 1..at.line + LINES * 8).any(begins)
}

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

/// Only the definition or a complete probe can deny it, as the calls seen are just examples (`\today{…}` is only a group).
fn reads(analysis: &Analysis, p: &Place) -> bool {
    use crate::engine::tex::ArgType as A;
    let env = p.environment();
    let name = env.as_deref().unwrap_or(&p.cmd);
    let nth = p.nth().saturating_sub(usize::from(env.is_some()));
    let named = |r: &roles::Role| r.arg == nth && !matches!(r.kind, RoleKind::Type(_));
    if p.open == '{' && roles::roles(analysis, name).iter().any(named) {
        return true;
    }
    let Some(sym) = analysis.interner.lookup(name) else { return true };
    let items = crate::queries::query::call_items(analysis, sym, true);
    let Some(items) = items else { return true };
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

fn argument_types(analysis: &Analysis, p: &Place) -> Vec<Hit> {
    if !reads(analysis, p) {
        return Vec::new();
    }
    let mut out = argument_roles(analysis, p);
    let loads = out.iter().any(|h| h.ty == Ty::Options);
    let value = roles::value_key(&p.inside, p.inside.len()).and_then(|k| roles::value_type(analysis, k));
    if let Some(ty) = value.filter(|_| !loads) {
        out.insert(0, Hit { value: true, ..Hit::of(ty) });
    }
    out
}

fn argument_roles(analysis: &Analysis, p: &Place) -> Vec<Hit> {
    if let Some(env) = p.environment().filter(|_| p.open == '{') {
        let nth = p.nth() - 1;
        let roles = roles::roles(analysis, &env);
        let named = roles.iter().filter(|r| r.arg == nth && matches!(r.ty(), Ty::Key(k) if k != KeyKind::Any));
        return named.map(|r| Hit { prefix: r.prefix.clone(), suffix: r.suffix.clone(), ..Hit::of(r.ty()) }).collect();
    }
    let mut all = roles::roles_probed(analysis, &p.cmd);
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
    let mine: Vec<&roles::Role> =
        all.iter().filter(|r| r.arg == nth && !matches!(r.ty(), Ty::Key(KeyKind::Any) | Ty::Bottom)).collect();
    let mut out: Vec<Hit> = mine
        .iter()
        .map(|r| Hit {
            defines: matches!(r.kind, RoleKind::Occ(OccKind::Label | OccKind::BibItem | OccKind::Key)),
            ..hit(r.ty(), &r.prefix, &r.suffix, matches!(r.kind, RoleKind::Load(_)))
        })
        .collect();
    let keyed = mine.iter().all(|r| match r.kind {
        RoleKind::Occ(k) => matches!(k, OccKind::Key | OccKind::KeyUse),
        RoleKind::Load(_) => false,
        RoleKind::Type(t) => !matches!(t, Ty::Key(_) | Ty::File(_)) || t == Ty::Key(KeyKind::Color),
    });
    let path = p.inside.split(',').any(|k| k.trim_start().starts_with('/'));
    let named = out.iter().any(Hit::names_key);
    if keyed && (path || (!named && super::handlers::reads_keys(analysis, &p.arg(), ""))) {
        out.insert(0, hit(Ty::Key(KeyKind::Option), "", "", false));
    }
    out
}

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

pub(super) fn file_of(analysis: &Analysis, path: &str) -> Option<crate::engine::tex::FileId> {
    let path = std::path::Path::new(path);
    (0..analysis.files.len())
        .filter_map(|i| crate::engine::tex::FileId::try_from(i).ok())
        .find(|&i| crate::project::paths::same_file(std::path::Path::new(analysis.file_name(i)), path))
}

/// A command's output carries the command's place: only a `\` set there is the `\` itself.
pub(super) fn set_as_text(analysis: &Analysis, span: Span) -> bool {
    set_at(analysis, span, |c| c == '\\')
}

fn set_at(analysis: &Analysis, span: Span, is: impl Fn(char) -> bool) -> bool {
    let text = &analysis.facts.text;
    text.chars.chars().zip(&text.at).any(|(c, s)| s.span == span && is(c))
}

pub(super) fn ran(analysis: &Analysis, doc: &Text, file: FileId) -> HashSet<usize> {
    (analysis.facts.expansions.iter().filter(|e| e.span.file == file && e.within.is_none()))
        .filter_map(|e| doc.offset(Pos::new(e.span.line, e.span.col)))
        .collect()
}

pub(super) fn read_as_text(analysis: &Analysis, span: Span) -> bool {
    let backslash = format!("{}\\", crate::engine::tex::ACTIVE);
    set_as_text(analysis, span)
        || analysis.facts.expansions.iter().any(|e| e.span == span && analysis.interner.name(e.name) == backslash)
}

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
