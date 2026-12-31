//! What a command's arguments are (label, key, file or [`Ty`]), for completion and signatures: from the run's evidence,
//! then from the flow through project macros, then from a seed of conventions.

use crate::analysis::machine::Analysis;
use crate::engine::builtins::{LoadKind, OccKind};
use crate::engine::tex::{Catcode, MacroDef, ParamItem, RegKind, Sym, Tok, Token, group_end};
pub use satex_tex::analysis::roles::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleKind {
    Occ(OccKind),
    Load(LoadKind),
    Type(Ty),
}

impl RoleKind {
    pub fn ty(self) -> Ty {
        use FileKind as F;
        match self {
            RoleKind::Occ(OccKind::Bibliography) => Ty::File(F::Bib),
            RoleKind::Occ(OccKind::BibStyle) => Ty::File(F::Bst),
            RoleKind::Occ(OccKind::Graphics) => Ty::File(F::Graphic),
            RoleKind::Occ(OccKind::Ref | OccKind::Label) => Ty::Key(KeyKind::Label),
            RoleKind::Occ(OccKind::Cite | OccKind::BibItem) => Ty::Key(KeyKind::Cite),
            RoleKind::Occ(OccKind::BeginEnvironment | OccKind::EndEnvironment) => Ty::Key(KeyKind::Environment),
            RoleKind::Occ(OccKind::Key | OccKind::KeyUse) => Ty::Key(KeyKind::Declared),
            RoleKind::Occ(OccKind::Entry) => Ty::Key(KeyKind::Entry),
            RoleKind::Occ(OccKind::Write | OccKind::Message) => Ty::Bottom,
            RoleKind::Occ(OccKind::Section | OccKind::Contents) => Ty::Text,
            RoleKind::Occ(_) => Ty::Key(KeyKind::Any),
            RoleKind::Load(LoadKind::Class) => Ty::File(F::Cls),
            RoleKind::Load(LoadKind::Package) => Ty::File(F::Sty),
            RoleKind::Load(LoadKind::Input | LoadKind::Include) => Ty::File(F::Tex),
            RoleKind::Load(_) => Ty::File(F::Any),
            RoleKind::Type(t) => t,
        }
    }
}

impl std::fmt::Display for RoleKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RoleKind::Occ(k) => f.write_str(k.as_str()),
            RoleKind::Load(k) => f.write_str(k.as_str()),
            RoleKind::Type(t) => t.fmt(f),
        }
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{} {}", self.arg + 1, self.kind)?;
        if !self.prefix.is_empty() {
            write!(f, " after {}", self.prefix)?;
        }
        if !self.suffix.is_empty() {
            write!(f, " before {}", self.suffix)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Role {
    pub arg: usize,
    pub kind: RoleKind,
    pub prefix: String,
    pub suffix: String,
}

impl Role {
    pub fn ty(&self) -> Ty {
        match self.kind {
            RoleKind::Load(LoadKind::Package) if !self.prefix.is_empty() => Ty::File(FileKind::Theme),
            k => k.ty(),
        }
    }
}

const DEPTH: usize = 6;

pub fn roles(analysis: &Analysis, cmd: &str) -> Vec<Role> {
    roles_typed(analysis, sources(analysis), cmd)
}

pub fn roles_probed(analysis: &Analysis, cmd: &str) -> Vec<Role> {
    let names = |r: &Role| match r.kind {
        RoleKind::Occ(_) | RoleKind::Load(_) => true,
        RoleKind::Type(t) => matches!(t, Ty::Key(_) | Ty::File(_)),
    };
    let seen = roles(analysis, cmd);
    if seen.iter().any(names) {
        return seen;
    }
    let probed =
        analysis.interner.lookup(cmd).map(|s| crate::analysis::probe::argument_roles(analysis, s)).unwrap_or_default();
    seen.into_iter().filter(|r| !names(r)).chain(probed).collect()
}

pub fn optional_types(analysis: &Analysis, cmd: &str) -> Vec<(usize, Ty)> {
    let mut out: Vec<(usize, Ty)> = Vec::new();
    for (arg, ty, _) in sources(analysis).typed_in(cmd).filter(|(.., optional)| *optional) {
        join_at(&mut out, arg, ty);
    }
    out
}

fn join_at(types: &mut Vec<(usize, Ty)>, arg: usize, ty: Ty) {
    match types.iter_mut().find(|(a, _)| *a == arg) {
        Some((_, t)) => *t = t.join(ty),
        None => types.push((arg, ty)),
    }
}

fn roles_typed(analysis: &Analysis, sources: &Sources, cmd: &str) -> Vec<Role> {
    let mut out = roles_at(analysis, sources, cmd, 0);
    let defines = |arg: usize, out: &[Role]| {
        out.iter()
            .any(|r| r.arg == arg && matches!(r.kind, RoleKind::Occ(OccKind::Label | OccKind::BibItem | OccKind::Key)))
    };
    let all = out.clone();
    out.retain(|r| !(matches!(r.kind, RoleKind::Occ(OccKind::Ref | OccKind::KeyUse)) && defines(r.arg, &all)));
    let mut joined: Vec<Role> = Vec::new();
    for r in out.iter().filter(|r| matches!(r.kind, RoleKind::Type(_))) {
        match joined.iter_mut().find(|j| j.arg == r.arg) {
            Some(j) => j.kind = RoleKind::Type(j.kind.ty().join(r.kind.ty())),
            None => joined.push(r.clone()),
        }
    }
    out.retain(|r| !matches!(r.kind, RoleKind::Type(_)));
    let body = analysis.interner.lookup(cmd).and_then(|s| analysis.env.meaning(s).as_macro().cloned());
    let (statics, pairs) = body.map(|m| assigned(analysis, &m.replacement_text)).unwrap_or_default();
    for (reg, value) in pairs {
        let named = joined.iter().find(|j| j.arg == reg).map(|j| j.kind.ty());
        if let Some(Ty::Reg(kind)) = named
            && !joined.iter().any(|j| j.arg == value)
            && Ty::Reg(kind).parent().leq(Ty::Quantity)
        {
            joined.push(Role {
                arg: value,
                kind: RoleKind::Type(Ty::Reg(kind).parent()),
                prefix: String::new(),
                suffix: String::new(),
            });
        }
    }
    for (arg, ty) in statics {
        if !joined.iter().any(|j| j.arg == arg) {
            joined.push(Role { arg, kind: RoleKind::Type(ty), prefix: String::new(), suffix: String::new() });
        }
    }
    out.extend(joined);
    out.sort_by_key(|r| (r.arg, r.prefix.clone(), r.kind.to_string()));
    out.dedup();
    out
}

pub fn arg_types(roles: &[Role]) -> Vec<(usize, Ty)> {
    let read = |r: &&Role| {
        let others = |f: &dyn Fn(&Role) -> bool| roles.iter().any(|o| o.arg == r.arg && f(o));
        let file = |o: &Role| !matches!(o.kind, RoleKind::Type(_)) && matches!(o.ty(), Ty::File(_));
        match r.kind {
            RoleKind::Type(t) => t != Ty::Name || !others(&|o| !matches!(o.kind, RoleKind::Type(_))),
            _ if r.ty() == Ty::Key(KeyKind::Declared)
                && others(&|o| matches!(o.ty(), Ty::Key(k) if k != KeyKind::Declared && k != KeyKind::Any)) =>
            {
                false
            }
            _ => !others(&|o| matches!(o.kind, RoleKind::Type(t) if t != Ty::Name)) && (file(r) || !others(&file)),
        }
    };
    let mut out: Vec<(usize, Ty)> = Vec::new();
    for r in roles.iter().filter(read) {
        join_at(&mut out, r.arg, r.ty());
    }
    out.retain(|(_, t)| *t != Ty::Bottom);
    out.sort_by_key(|(arg, _)| *arg);
    out
}

type ParamTypes = Vec<(usize, Ty)>;

type Typed = crate::fixed::HashMap<String, Vec<(usize, Ty, bool)>>;

fn lined_text(analysis: &Analysis, file: crate::engine::tex::FileId) -> Option<(String, Vec<usize>)> {
    let path = &analysis.files.get(usize::from(file))?.path;
    let text = crate::project::overlay::read_to_string(std::path::Path::new(path)).ok()?;
    let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    Some((text, starts))
}

fn typed(analysis: &Analysis) -> (Typed, Vec<(String, Ty)>, Vec<Scanned>) {
    let mut texts: crate::fixed::HashMap<crate::engine::tex::FileId, Option<(String, Vec<usize>)>> = Default::default();
    let own: Vec<bool> =
        (0..analysis.files.len()).map(|f| analysis.project_file(f as crate::engine::tex::FileId)).collect();
    let own = |f: crate::engine::tex::FileId| own.get(usize::from(f)).copied().unwrap_or(false);
    let defs = || analysis.facts.defs.iter().filter(|d| own(d.span.file));
    let name = |at: &crate::engine::tex::Span| matches!(analysis.facts.types.get(at), Some(Ty::Named(_)));
    let start = |d: &crate::analysis::facts::Definition| {
        d.mac.as_ref()?.replacement_text.first().map(|t| t.span).filter(|at| !name(at))
    };
    let bodies: Vec<crate::engine::tex::Span> = defs().filter_map(start).collect();
    let files = defs().map(|d| d.span.file).chain(bodies.iter().chain(analysis.facts.types.keys()).map(|at| at.file));
    for file in files {
        texts.entry(file).or_insert_with(|| lined_text(analysis, file));
    }
    let source = |at: crate::engine::tex::Span| -> Option<(&str, usize)> {
        let (text, lines) = texts.get(&at.file)?.as_ref()?;
        let start = *lines.get(usize::try_from(at.line).ok()?.checked_sub(1)?)?;
        Some((text, start + crate::engine::source::byte_of_col(&text[start..], at.col)))
    };
    let bodies: crate::fixed::HashSet<(crate::engine::tex::FileId, usize)> =
        bodies.iter().filter_map(|at| Some((at.file, source(*at)?.1))).collect();
    let named: crate::fixed::HashSet<(crate::engine::tex::FileId, usize)> = defs()
        .filter_map(|d| {
            let (text, byte) = source(d.span)?;
            let rest = text[byte..].strip_prefix('\\')?.strip_prefix(analysis.interner.name(d.name))?;
            (!rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '@')).then_some((d.span.file, byte))
        })
        .collect();
    let calls = |file, text: &str, cmd: &str| !named.contains(&(file, cmd.as_ptr().addr() - text.as_ptr().addr() - 1));
    let mut out = Typed::default();
    for d in defs() {
        let Some(at) = start(d) else { continue };
        let Some((text, byte)) = source(at) else { continue };
        let Some((cmd, arg, _, optional)) = enclosing_call(text, byte) else { continue };
        if !calls(at.file, text, cmd) {
            continue;
        }
        let name = analysis.interner.name(d.name);
        if cmd != name && name.strip_suffix(' ') != Some(cmd) && analysis.defined(cmd) {
            out.entry(cmd.to_string()).or_default().push((arg, Ty::Body, optional));
        }
    }
    let mut values = Vec::new();
    let mut scanned = Vec::new();
    let mut typed: Vec<_> = analysis.facts.types.iter().collect();
    typed.sort_unstable_by_key(|(at, _)| **at);
    for (at, ty) in typed {
        let Some((text, byte)) = source(*at) else { continue };
        let key = value_key(text, byte);
        if let Some(key) = key {
            values.push((key.to_string(), *ty));
        }
        let Some((cmd, arg, open, optional)) = enclosing_call(text, byte) else { continue };
        if !calls(at.file, text, cmd) {
            continue;
        }
        let (cmd, arg) = match environment(text, cmd) {
            Some(env) if optional => (env, arg),
            Some(env) if arg > 0 => (env, arg - 1),
            _ => (cmd, arg),
        };
        if !optional && matches!(ty, Ty::Number | Ty::Dimen | Ty::Glue | Ty::MuGlue | Ty::Quantity) {
            let (_, lines) = texts.get(&at.file).and_then(Option::as_ref).expect("read");
            scanned.extend(group_columns(text, lines, at.file, open));
        }
        let first = text.len() - text[open + 1..].trim_start().len();
        let Some(sym) = analysis.interner.lookup(cmd) else { continue };
        let meaning = analysis.env.meaning(sym);
        let command = !matches!(meaning, crate::engine::tex::Meaning::Register(..))
            && !matches!(meaning.prim(), Some(crate::engine::builtins::Primitive::Register(_)));
        if command && !bodies.contains(&(at.file, first)) {
            // the value of one key types the key; the argument holding it is a key list
            let keyed = key.is_some_and(|k| k.starts_with(char::is_alphabetic));
            out.entry(cmd.to_string()).or_default().push((arg, if keyed { Ty::Options } else { *ty }, optional));
        }
    }
    scanned.sort_unstable();
    scanned.dedup();
    (out, values, scanned)
}

fn group_columns(text: &str, lines: &[usize], file: crate::engine::tex::FileId, open: usize) -> Vec<Scanned> {
    let b = text.as_bytes();
    let (mut depth, mut close) = (0, text.len());
    for (i, c) in b.iter().enumerate().skip(open) {
        match c {
            b'{' if i == 0 || b[i - 1] != b'\\' => depth += 1,
            b'}' if b[i - 1] != b'\\' => depth -= 1,
            b'\n' if b.get(i + 1) == Some(&b'\n') => return Vec::new(),
            _ => {}
        }
        if depth == 0 {
            close = i;
            break;
        }
    }
    let line_of = |byte: usize| lines.partition_point(|&start| start <= byte);
    (line_of(open)..=line_of(close))
        .map(|line| {
            let start = lines[line - 1];
            let text_line = text[start..].lines().next().unwrap_or("");
            let from = if start <= open { open + 1 } else { start };
            let to = close.min(start + text_line.len());
            let col = |byte: usize| crate::engine::source::col_of_byte(text_line, byte - start);
            (file, line as u32, col(from.min(to)), col(to))
        })
        .collect()
}

pub type Scanned = (crate::engine::tex::FileId, u32, u32, u32);

pub fn value_key(text: &str, at: usize) -> Option<&str> {
    let b = text.as_bytes();
    let mut depth = 0i32;
    for i in (0..at.min(b.len())).rev() {
        match b[i] {
            b'}' | b']' => depth += 1,
            b'{' | b'[' if depth > 0 => depth -= 1,
            b'{' | b'[' if text[..i].trim_end().ends_with('=') => {}
            b'=' if depth == 0 => {
                let lead = text[..i].trim_end();
                let start = lead
                    .char_indices()
                    .rfind(|(_, c)| !(c.is_alphanumeric() || " -_".contains(*c)))
                    .map_or(0, |(k, c)| k + c.len_utf8());
                let key = lead[start..].trim();
                let opens = lead[..start].is_empty() || lead[..start].ends_with([',', '[', '{']);
                return (opens && !key.is_empty()).then_some(key);
            }
            b',' | b'{' | b'[' | b'\\' | b'\n' if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

pub fn value_type(analysis: &Analysis, key: &str) -> Option<Ty> {
    let named = |t: &Ty| matches!(t, Ty::Key(k) if !matches!(k, KeyKind::Option | KeyKind::Pgf | KeyKind::Any));
    let seen = sources(analysis).values.iter().filter(|(k, t)| k == key && named(t)).map(|(_, t)| *t);
    let seed = matches!(key, "language" | "alsolanguage" | "defaultdialect").then_some(Ty::Key(KeyKind::Language));
    seen.reduce(Ty::join).filter(named).or(seed)
}

fn enclosing_call(text: &str, at: usize) -> Option<(&str, usize, usize, bool)> {
    let b = text.as_bytes();
    let back = |i: usize| i.checked_sub(1).filter(|j| !(b[*j] == b'\n' && b.get(j + 1) == Some(&b'\n')));
    let (mut i, mut depth, mut bracket) = (at, 0, 0);
    loop {
        i = back(i)?;
        match b[i] {
            b'}' => depth += 1,
            b'{' if depth == 0 => break,
            b'{' => depth -= 1,
            b']' if depth == 0 => bracket += 1,
            b'[' if depth == 0 && bracket == 0 => break,
            b'[' if depth == 0 => bracket -= 1,
            _ => {}
        }
    }
    let (open, optional) = (i, b[i] == b'[');
    let mut arg = 0;
    loop {
        while back(i).is_some_and(|j| b[j].is_ascii_whitespace()) {
            i -= 1;
        }
        let (open, close) = match b.get(back(i)?)? {
            b'}' => (b'{', b'}'),
            b']' => (b'[', b']'),
            _ => break,
        };
        arg += usize::from((open == b'[') == optional);
        let mut depth = 0;
        loop {
            i = back(i)?;
            depth += i32::from(b[i] == close) - i32::from(b[i] == open);
            if depth == 0 {
                break;
            }
        }
    }
    if back(i).is_some_and(|j| b[j] == b'*') {
        i -= 1;
    }
    let end = i;
    while back(i).is_some_and(|j| b[j].is_ascii_alphabetic() || b[j] == b'@') {
        i -= 1;
    }
    (back(i).is_some_and(|j| b[j] == b'\\') && i < end).then(|| (&text[i..end], arg, open, optional))
}

fn roles_at(analysis: &Analysis, sources: &Sources, cmd: &str, depth: usize) -> Vec<Role> {
    let mut out = evidence(analysis, sources, cmd);
    out.extend(sources.typed_in(cmd).filter(|(.., optional)| !optional).map(|(arg, ty, _)| Role {
        arg,
        kind: RoleKind::Type(ty),
        prefix: String::new(),
        suffix: String::new(),
    }));
    let body = project_body(analysis, sources, cmd);
    if let Some(body) = &body
        && depth < DEPTH
    {
        out.extend(flow(analysis, sources, body, depth));
    }
    let decides = |r: &Role| match r.kind {
        RoleKind::Occ(k) => !matches!(k, OccKind::Key | OccKind::KeyUse),
        RoleKind::Load(_) => true,
        RoleKind::Type(_) => false,
    };
    if body.is_none() && !out.iter().any(decides) {
        out.extend(seed(cmd));
    }
    out
}

#[derive(Clone, Default)]
pub struct Sources {
    typed: Typed,
    values: Vec<(String, Ty)>,
    calls: crate::project::told::Told<Calls>,
    scanned: Vec<Scanned>,
    bodies: crate::project::told::Told<crate::fixed::HashMap<crate::engine::tex::Sym, usize>>,
}

impl Sources {
    fn typed_in(&self, cmd: &str) -> impl Iterator<Item = (usize, Ty, bool)> {
        self.typed.get(cmd).into_iter().flatten().copied()
    }
}

#[derive(Clone, Default)]
struct Calls {
    texts: Vec<String>,
    calls: Vec<Call>,
    named: crate::fixed::HashMap<String, Vec<usize>>,
}

fn name_run(name: &str) -> &str {
    &name[..name.find(|c: char| !c.is_ascii_alphabetic() && c != '@').unwrap_or(name.len())]
}

#[derive(Clone)]
struct Call {
    lines: Vec<(usize, std::ops::Range<usize>)>,
    key: String,
    kind: RoleKind,
}

pub fn scanned_arguments(analysis: &Analysis) -> &[Scanned] {
    &sources(analysis).scanned
}

fn sources(analysis: &Analysis) -> &Sources {
    analysis.role_sources.get_or_init(|| {
        let (typed, values, scanned) = typed(analysis);
        Sources { typed, values, scanned, ..Default::default() }
    })
}

fn calls(analysis: &Analysis) -> Calls {
    let occurrences = analysis
        .facts
        .occurrences
        .iter()
        .map(|o| (o.call.map_or(o.span, |c| c.1), Some(o.span), o.key.as_str(), RoleKind::Occ(o.kind)));
    let colors = (analysis.facts.color_uses.iter())
        .filter_map(|u| Some((u.call?, None, u.name.as_str(), RoleKind::Type(Ty::Key(KeyKind::Color)))));
    let loads =
        analysis.facts.loads.iter().map(|l| (l.call.unwrap_or(l.span), None, l.name.as_str(), RoleKind::Load(l.kind)));
    let mut texts: Vec<(String, Vec<usize>)> = Vec::new();
    let mut known: crate::fixed::HashMap<crate::engine::tex::FileId, Option<usize>> = Default::default();
    let calls: Vec<Call> = occurrences
        .chain(colors)
        .chain(loads)
        .filter_map(|(at, own, key, kind)| {
            let file = (*known.entry(at.file).or_insert_with(|| {
                texts.push(lined_text(analysis, at.file)?);
                Some(texts.len() - 1)
            }))?;
            let (text, starts) = &texts[file];
            let rest = |at: crate::engine::tex::Span| {
                let start = *starts.get(usize::try_from(at.line).ok()?.checked_sub(1)?)?;
                let line = text[start..].lines().next()?;
                let from = crate::engine::source::byte_of_col(line, at.col);
                line.get(from..)?.starts_with('\\').then_some((file, start + from..start + line.len()))
            };
            let lines: Vec<_> =
                [Some(at), own.filter(|o| o.file == at.file)].into_iter().flatten().filter_map(rest).collect();
            (!lines.is_empty()).then(|| Call { lines, key: key.to_string(), kind })
        })
        .collect();
    let mut named: crate::fixed::HashMap<String, Vec<usize>> = Default::default();
    for (i, call) in calls.iter().enumerate() {
        for (text, line) in &call.lines {
            let at = named.entry(name_run(&texts[*text].0[line.start + 1..line.end]).to_string()).or_default();
            if at.last() != Some(&i) {
                at.push(i);
            }
        }
    }
    Calls { texts: texts.into_iter().map(|(text, _)| text).collect(), calls, named }
}

fn evidence(analysis: &Analysis, sources: &Sources, cmd: &str) -> Vec<Role> {
    let calls = sources.calls.get_or_init(|| calls(analysis));
    let named = calls.named.get(name_run(cmd)).into_iter().flatten();
    named.filter_map(|&i| held_role(&calls.texts, &calls.calls[i], cmd)).collect()
}

fn held_role(texts: &[String], Call { lines, key, kind }: &Call, cmd: &str) -> Option<Role> {
    let (arg, prefix, suffix) = lines.iter().find_map(|(text, line)| {
        call_arguments(&texts[*text][line.clone()], cmd)?.iter().enumerate().find_map(|(i, held)| {
            if let Some(prefix) = key.strip_suffix(held.as_str()).filter(|_| !held.is_empty()) {
                return Some((i, prefix.to_string(), String::new()));
            }
            // tex.web § 530: the loaded name may have gained a `.tex` the argument leaves out.
            if matches!(kind, RoleKind::Load(_)) && key.strip_suffix(".tex") == Some(held.as_str()) {
                return Some((i, String::new(), String::new()));
            }
            let item = held.split(',').map(str::trim).filter(|t| !t.is_empty()).find(|t| key.contains(*t))?;
            let (prefix, suffix) = key.rsplit_once(item)?;
            (matches!(kind, RoleKind::Load(_)) && !(prefix.is_empty() && matches!(suffix, "" | ".tex")))
                .then(|| (i, prefix.to_string(), suffix.to_string()))
        })
    })?;
    Some(Role { arg, kind: *kind, prefix, suffix })
}

fn call_arguments(line: &str, cmd: &str) -> Option<Vec<String>> {
    let rest = line.strip_prefix('\\')?.strip_prefix(cmd)?;
    if rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '@') {
        return None;
    }
    Some(braced_groups(rest.trim_start_matches('*')))
}

pub fn braced_groups(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    while let Some(open) = rest.chars().next().filter(|c| matches!(c, '{' | '[')) {
        let close = if open == '{' { '}' } else { ']' };
        let mut depth = 0;
        let end = rest.char_indices().find_map(|(i, c)| {
            depth += i32::from(c == open) - i32::from(c == close);
            (c == close && depth == 0).then_some(i)
        });
        let Some(end) = end else { break };
        if open == '{' {
            out.push(rest[1..end].trim().to_string());
        }
        rest = rest[end + 1..].trim_start();
    }
    out
}

fn project_body(analysis: &Analysis, sources: &Sources, cmd: &str) -> Option<std::rc::Rc<[Token]>> {
    let bodies = sources.bodies.get_or_init(|| {
        let defs = analysis.facts.defs.iter().enumerate();
        defs.filter(|(_, d)| d.mac.is_some() && analysis.project_file(d.span.file)).map(|(i, d)| (d.name, i)).collect()
    });
    let at = bodies.get(&analysis.interner.lookup(cmd)?)?;
    Some(analysis.facts.defs[*at].mac.as_ref()?.replacement_text.rc())
}

fn flow(analysis: &Analysis, sources: &Sources, body: &[Token], depth: usize) -> Vec<Role> {
    let mut out = Vec::new();
    for (at, t) in body.iter().enumerate() {
        let Tok::Cs(sym) = t.tok else { continue };
        let callee = analysis.interner.name(sym);
        let groups = body_groups(&body[at + 1..]);
        if groups.iter().all(|g| param_after(analysis, g).is_none()) {
            continue;
        }
        let known = roles_at(analysis, sources, callee, depth + 1);
        for (j, group) in groups.iter().enumerate() {
            let Some((i, prefix)) = param_after(analysis, group) else { continue };
            let whole = |r: &&Role| !matches!(r.kind, RoleKind::Type(_)) || prefix.is_empty() && r.prefix.is_empty();
            for r in known.iter().filter(|r| r.arg == j).filter(whole) {
                out.push(Role {
                    arg: i,
                    kind: r.kind,
                    prefix: format!("{}{prefix}", r.prefix),
                    suffix: r.suffix.clone(),
                });
            }
        }
    }
    out
}

/// tex.web §§ 1224, 1057
fn assigned(analysis: &Analysis, body: &[Token]) -> (ParamTypes, Vec<(usize, usize)>) {
    use crate::engine::builtins::{Primitive as P, Typeset};
    let toks: Vec<&Token> =
        body.iter().filter(|t| !matches!(t.tok, Tok::Chr(_, Catcode::Space) | Tok::Chr('=', Catcode::Other))).collect();
    let prim = |k: usize| match toks.get(k)?.tok {
        Tok::Cs(s) => analysis.env.meaning(s).prim(),
        _ => None,
    };
    let starts = |k: usize| {
        k == 0
            || matches!(toks[k - 1].tok, Tok::Chr(_, Catcode::Begin | Catcode::End))
            || matches!(prim(k - 1), Some(P::Relax | P::Prefix(_) | P::Arith(_)))
    };
    let param = |k: usize| match toks.get(k)?.tok {
        Tok::Param(n) => Some(usize::from(n).saturating_sub(1)),
        _ => None,
    };
    let mut out = Vec::new();
    let mut pairs = Vec::new();
    let mut csname = None;
    for k in 0..toks.len() {
        match prim(k) {
            Some(P::Csname) => csname = Some(k),
            Some(P::Endcsname) => csname = None,
            _ => {}
        }
        let Some(i) = param(k) else { continue };
        if csname.is_some() {
            out.push((i, Ty::Name));
            continue;
        }
        let Some(before) = k.checked_sub(1) else { continue };
        let head = match prim(before) {
            Some(P::Endcsname) => (0..before).rev().find(|&h| prim(h) == Some(P::Csname)),
            _ => Some(before),
        };
        let reg = match toks[before].tok {
            Tok::Cs(s) => Ty::of_meaning(&analysis.env.meaning(s)),
            _ => None,
        };
        let scans = prim(before).and_then(crate::engine::builtins::pdf_string_skip);
        let ty = match (prim(before), reg, param(before)) {
            _ if scans == Some(Typeset::Number) => Some(Ty::Number),
            _ if scans == Some(Typeset::Dimen) => Some(Ty::Dimen),
            _ if scans == Some(Typeset::Glue) => Some(Ty::Glue),
            _ if !head.is_some_and(starts) => None,
            (_, Some(Ty::Reg(kind)), _) => Some(Ty::Reg(kind).parent()).filter(|t| t.leq(Ty::Quantity)),
            _ if !(head.is_some_and(|h| h > 0 && matches!(prim(h - 1), Some(P::Arith(_))))
                || prim(k + 1) == Some(P::Relax)) =>
            {
                None
            }
            (_, _, Some(j)) if j != i => {
                out.push((j, Ty::Register));
                pairs.push((j, i));
                Some(Ty::Quantity)
            }
            (Some(P::Endcsname), ..) => Some(Ty::Quantity),
            _ => None,
        };
        out.extend(ty.map(|t| (i, t)));
    }
    let mut joined: Vec<(usize, Ty)> = Vec::new();
    for (i, t) in out {
        join_at(&mut joined, i, t);
    }
    (joined, pairs)
}

fn body_groups(tokens: &[Token]) -> Vec<&[Token]> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(t) = tokens.get(i) {
        match t.tok {
            Tok::Chr(_, Catcode::Space) => i += 1,
            Tok::Chr('[', Catcode::Other) => {
                let Some(end) = tokens[i..].iter().position(|t| t.tok == Tok::Chr(']', Catcode::Other)) else { break };
                i += end + 1;
            }
            Tok::Chr(_, Catcode::Begin) => {
                let Some(end) = group_end(tokens, i + 1) else { break };
                out.push(&tokens[i + 1..end]);
                i = end + 1;
            }
            _ => break,
        }
    }
    out
}

fn param_after(analysis: &Analysis, group: &[Token]) -> Option<(usize, String)> {
    let (last, before) = group.split_last()?;
    let Tok::Param(n) = last.tok else { return None };
    let prefix = crate::engine::tex::text_of(before, &analysis.interner);
    before.iter().all(|t| matches!(t.tok, Tok::Chr(..))).then(|| (usize::from(n).saturating_sub(1), prefix))
}

fn seed(cmd: &str) -> Vec<Role> {
    use LoadKind as L;
    use OccKind as O;
    let first = |kind| vec![Role { arg: 0, kind, prefix: String::new(), suffix: String::new() }];
    if let Some(kind) = crate::engine::builtins::load_command(cmd) {
        return first(RoleKind::Load(kind));
    }
    match cmd {
        "includeonly" => first(RoleKind::Load(L::Include)),
        "begin" => first(RoleKind::Occ(O::BeginEnvironment)),
        "end" => first(RoleKind::Occ(O::EndEnvironment)),
        "includegraphics" => first(RoleKind::Occ(O::Graphics)),
        "label" => first(RoleKind::Occ(O::Label)),
        "crefrange" | "Crefrange" => (0..2)
            .map(|arg| Role { arg, kind: RoleKind::Occ(O::Ref), prefix: String::new(), suffix: String::new() })
            .collect(),
        "ref" | "eqref" | "pageref" | "autoref" | "nameref" | "cref" | "Cref" | "cpageref" | "Cpageref" | "vref"
        | "Vref" | "labelcref" | "subref" => first(RoleKind::Occ(O::Ref)),
        "cite" | "nocite" => first(RoleKind::Occ(O::Cite)),
        "minted" | "mintinline" | "inputminted" | "newminted" | "newmint" | "newmintinline" | "newmintedfile" => {
            first(RoleKind::Type(Ty::Key(KeyKind::Language)))
        }
        _ => Vec::new(),
    }
}

pub fn yields(analysis: &Analysis, mac: &crate::engine::tex::MacroDef) -> Option<Ty> {
    use crate::engine::builtins::{Primitive as P, TextOf};
    let toks = &mac.replacement_text;
    let quantity = |k: RegKind| match k {
        k if k == RegKind::Count || k.is_constant() => Some(Ty::Number),
        RegKind::Dimen => Some(Ty::Dimen),
        RegKind::Skip => Some(Ty::Glue),
        RegKind::MuSkip => Some(Ty::MuGlue),
        _ => None,
    };
    let of = |t: Option<&crate::engine::tex::Token>| match Ty::of_meaning(&analysis.env.meaning(t?.cs()?))? {
        Ty::Number => Some(Ty::Number),
        Ty::Reg(k) => quantity(k),
        _ => None,
    };
    match toks.first()?.tok {
        Tok::Cs(sym) => match analysis.env.meaning(sym).prim() {
            Some(P::Text(TextOf::Number)) => Some(Ty::Number),
            Some(P::Text(TextOf::The)) => of(toks.get(1)),
            _ if toks.len() == 1 => of(toks.first()),
            _ => None,
        },
        _ => {
            let text = crate::engine::tex::detokenize(toks, &analysis.interner);
            let text = text.trim();
            match (text.parse::<i64>().is_ok(), crate::engine::value::parse_dimen(text).is_some()) {
                (true, _) => Some(Ty::Number),
                (_, true) => Some(Ty::Dimen),
                _ => None,
            }
        }
    }
}

pub fn takes_release(analysis: &Analysis, cmd: &str) -> bool {
    let Some(sym) = analysis.interner.lookup(cmd) else { return false };
    let bodies = Bodies(analysis);
    bodies.all(sym).iter().any(|m| !body_date_slots(&bodies, m, DATE_DEPTH, &mut Default::default()).is_empty())
}

struct Bodies<'a>(&'a Analysis);

impl Bodies<'_> {
    fn get(&self, sym: Sym) -> Option<Rc<MacroDef>> {
        let kernel = self.0.kernel.as_ref().and_then(|k| k.meaning(sym).as_macro().cloned());
        kernel.or_else(|| self.0.env.meaning(sym).as_macro().cloned())
    }

    fn all(&self, sym: Sym) -> Vec<Rc<MacroDef>> {
        let mut out: Vec<Rc<MacroDef>> = Vec::new();
        let defs = self.0.defs_of(sym);
        let made = defs.iter().filter_map(|&i| self.0.facts.defs[i].mac.clone());
        for m in self.get(sym).into_iter().chain(made) {
            if !out.iter().any(|o| Rc::ptr_eq(o, &m)) {
                out.push(m);
            }
        }
        out
    }

    fn is(&self, t: &Token, p: crate::engine::builtins::Primitive) -> bool {
        matches!(t.tok, Tok::Cs(s) if self.0.env.meaning(s).prim() == Some(p))
    }
}

type Known = crate::fixed::HashMap<Sym, (usize, Vec<usize>)>;

const DATE_DEPTH: usize = 9;

fn date_slots(bodies: &Bodies<'_>, sym: Sym, depth: usize, known: &mut Known) -> Vec<usize> {
    if let Some((_, done)) = known.get(&sym).filter(|(d, _)| *d >= depth) {
        return done.clone();
    }
    let Some(mac) = bodies.get(sym) else { return Vec::new() };
    known.insert(sym, (depth, Vec::new()));
    let out = body_date_slots(bodies, &mac, depth, known);
    known.insert(sym, (depth, out.clone()));
    out
}

fn body_date_slots(bodies: &Bodies<'_>, mac: &MacroDef, depth: usize, known: &mut Known) -> Vec<usize> {
    use crate::engine::builtins::Primitive as P;
    if mac.parameter_text.items.iter().any(|i| matches!(i, ParamItem::Lit(Tok::Chr('/', _)))) {
        return vec![0];
    }
    let mut out: Vec<usize> = Vec::new();
    if depth == 0 {
        return out;
    }
    let toks: Vec<&Token> =
        mac.replacement_text.iter().filter(|t| !matches!(t.tok, Tok::Chr(_, Catcode::Space))).collect();
    let param = |t: &&Token| match t.tok {
        Tok::Param(n) => Some(usize::from(n).saturating_sub(1)),
        _ => None,
    };
    for (k, t) in toks.iter().enumerate() {
        let Tok::Cs(c) = t.tok else { continue };
        let slots = date_slots(bodies, c, depth - 1, known);
        let Some(&last) = slots.iter().max() else { continue };
        if let Some(callee) = bodies.get(c) {
            let (args, _) = call_args(bodies, &toks[k + 1..], &callee, last + 1);
            for arg in slots.iter().filter_map(|&p| args.get(p)) {
                if !arg.iter().any(|t| bodies.is(t, P::Csname)) {
                    out.extend(arg.iter().filter_map(param));
                }
            }
        }
    }
    let arity = usize::from(mac.arity());
    let branch = toks.last().is_some_and(|t| bodies.is(t, P::Fi));
    for (c, supplied) in tails(bodies, &toks, branch) {
        let slots = date_slots(bodies, c, depth - 1, known);
        out.extend(slots.into_iter().filter(|q| *q >= supplied).map(|q| arity + q - supplied));
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn tails(bodies: &Bodies<'_>, toks: &[&Token], branch: bool) -> Vec<(Sym, usize)> {
    use crate::engine::builtins::Primitive as P;
    let mut out = Vec::new();
    let mut depth = 0i32;
    for (k, t) in toks.iter().enumerate() {
        match t.tok {
            Tok::Chr(_, Catcode::Begin) => depth += 1,
            Tok::Chr(_, Catcode::End) => depth -= 1,
            Tok::Cs(c) if depth == 0 => {
                let rest = &toks[k + 1..];
                if let Some(callee) = bodies.get(c) {
                    let (args, end) = call_args(bodies, rest, &callee, usize::from(callee.arity()));
                    let ends_arm = rest.get(end).is_some_and(|t| bodies.is(t, P::Else) || bodies.is(t, P::Fi));
                    if end == rest.len() || branch && ends_arm {
                        out.push((c, args.len()));
                        for arg in args.iter().filter(|a| !a.is_empty()) {
                            out.extend(tails(bodies, arg, false));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// tex.web § 392
fn call_args<'a>(bodies: &Bodies<'_>, toks: &[&'a Token], callee: &MacroDef, n: usize) -> (Vec<Vec<&'a Token>>, usize) {
    use crate::engine::builtins::Primitive as P;
    let items = &callee.parameter_text.items;
    let mut out = Vec::new();
    let mut i = 0;
    let mut j = 0;
    let item = |i: usize| -> usize {
        let mut e = i;
        let mut depth = 0i32;
        let csname = bodies.is(toks[i], P::Csname);
        while let Some(t) = toks.get(e) {
            e += 1;
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ if csname && bodies.is(t, P::Endcsname) => break,
                _ => {}
            }
            if depth <= 0 && !csname {
                break;
            }
        }
        e
    };
    let unbrace =
        |i: usize, e: usize| match e >= i + 2 && matches!(toks[i].tok, Tok::Chr(_, Catcode::Begin)) && item(i) == e {
            true => toks[i + 1..e - 1].to_vec(),
            false => toks[i..e].to_vec(),
        };
    while out.len() < n && i < toks.len() {
        match items.get(j) {
            Some(ParamItem::Lit(lit)) => {
                if toks[i].tok != *lit {
                    break;
                }
                i += 1;
                j += 1;
            }
            Some(ParamItem::Param(..)) => {
                let delim: Vec<&Tok> = items[j + 1..]
                    .iter()
                    .map_while(|d| match d {
                        ParamItem::Lit(t) => Some(t),
                        ParamItem::Param(..) => None,
                    })
                    .collect();
                j += 1 + delim.len();
                if delim.is_empty() {
                    let e = item(i);
                    out.push(unbrace(i, e));
                    i = e;
                    continue;
                }
                let mut e = i;
                while e < toks.len() && !toks[e..].iter().map(|t| &t.tok).take(delim.len()).eq(delim.iter().copied()) {
                    e = item(e);
                }
                if e >= toks.len() {
                    return (out, toks.len());
                }
                out.push(unbrace(i, e));
                i = e + delim.len();
            }
            None => {
                let e = item(i);
                out.push(unbrace(i, e));
                i = e;
            }
        }
    }
    (out, i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_after_a_character_of_several_bytes() {
        assert_eq!(value_key("∅,a∅ key=v", 14), None);
        assert_eq!(value_key("∅,key=v", 8), Some("key"));
    }

    #[test]
    fn a_name_finds_what_a_look_through_the_run_finds() {
        let dir = crate::util::TestDir::new("roles");
        for file in ["one.tex", "two.tex"] {
            std::fs::write(dir.join(file), "\\relax\n").unwrap();
        }
        let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\_=11 \\def\\take#1{\\input{#1}}\\def\\take_two#1#2{\\count1=#2 \\input{#1}}\\def\\taker#1{#1}\n\
            \\take{one}\n\\take_two{two}{12}\n\\input{one}\n\\taker{x}\n\\def\\taker#1{\\take{#1}}\n\\taker{two}\n";
        let mut cfg = crate::project::config::Config::default();
        (cfg.load.format, cfg.record_arguments) = (false, true);
        let main = dir.join("main.tex");
        std::fs::write(&main, source).unwrap();
        let analysis = crate::analysis::machine::Machine::analyze(source, Some(&main), &cfg);
        let sources = sources(&analysis);
        let seen = sources.calls.get_or_init(|| calls(&analysis));
        let (mut found, mut looked) = (0, 0);
        for i in 0..analysis.interner.len() as u32 {
            let name = analysis.interner.name(crate::engine::tex::Sym(i));
            let through: Vec<Role> = seen.calls.iter().filter_map(|c| held_role(&seen.texts, c, name)).collect();
            assert_eq!(evidence(&analysis, sources, name), through, "\\{name}");
            let mut defs = analysis.facts.defs.iter().rev();
            let body = defs.find(|d| {
                analysis.interner.name(d.name) == name && analysis.project_file(d.span.file) && d.mac.is_some()
            });
            let body = body.and_then(|d| Some(d.mac.as_ref()?.replacement_text.rc()));
            assert_eq!(format!("{:?}", project_body(&analysis, sources, name)), format!("{body:?}"), "\\{name}");
            found += through.len();
            if name != "catcode" {
                looked += seen.named.get(name_run(name)).map_or(0, Vec::len);
            }
        }
        assert!(found >= 3, "the calls are seen: {found}");
        assert!(looked <= 2 * found, "{looked} calls looked at for {found}");
        assert!(roles(&analysis, "taker").iter().any(|r| r.arg == 0 && matches!(r.kind, RoleKind::Load(_))));
    }
}
