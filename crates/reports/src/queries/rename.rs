//! Renaming a name the document defines. One declaration defines a family of names from one key
//! (`\newcounter{step}`: `\c@step`, `\thestep`, `\p@step`, `\cl@step`, `\theHstep`), so they move
//! together with every site that spells the key. The family is the definitions one declaration span
//! records, keyed by their subject. A site the source does not spell stops the rename.

use crate::fixed::HashSet;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use crate::analysis::facts::{Definition, MeaningKind};
use crate::analysis::machine::Analysis;
use crate::engine::builtins::{LoadKind, OccKind, Primitive};
use crate::engine::tex::{Catcode, CatcodeTable, FileId, Span, Sym, Tok};
use crate::linter::fix::{Lexeme, Scan, Sources, editable};
use crate::linter::verbatim;
use crate::text::{Edit, Pos, Text};

/// A stretch of source that spells the key.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Site {
    pub path: String,
    pub start: Pos,
    pub end: Pos,
}

/// What a rename would touch.
pub struct Plan {
    pub key: String,
    /// The subject is a key (`{step}`), not a control sequence (`\greet`).
    pub keyed: bool,
    pub sites: Vec<Site>,
    names: Vec<String>,
}

impl Plan {
    /// The site the cursor stands in, if any.
    pub fn at(&self, path: &str, at: Pos) -> Option<&Site> {
        self.sites.iter().find(|s| s.path == path && s.start <= at && at <= s.end)
    }
}

fn cats(analysis: &Analysis, file: FileId) -> CatcodeTable {
    let mut cats = CatcodeTable::latex();
    if matches!(analysis.files.get(file as usize).map(|f| f.kind), Some(LoadKind::Package | LoadKind::Class)) {
        cats.set('@', Catcode::Letter);
    }
    cats
}

/// The path of a span's file, when a rename may write to it.
fn writable(analysis: &Analysis, file: FileId) -> Option<String> {
    let path = analysis.file_name(file).to_string();
    editable(analysis, &path).then_some(path)
}

fn scan_at(sources: &Sources, analysis: &Analysis, span: Span) -> Option<(String, Rc<Text>, Scan)> {
    let path = writable(analysis, span.file)?;
    let text = sources.get(&path)?;
    let scan = Scan::at(&text, Pos::of(span), cats(analysis, span.file))?;
    Some((path, text, scan))
}

/// Where `key` stands inside `name`, when it stands there once.
fn offset(name: &str, key: &str) -> Option<u32> {
    let mut found = name.match_indices(key);
    let (at, _) = found.next()?;
    found.next().is_none().then(|| name[..at].chars().count() as u32)
}

fn site(path: &str, at: Pos, key: &str) -> Site {
    Site { path: path.to_string(), start: at, end: end_of(at, key) }
}

/// Where `word` ends when it starts at `at`.
fn end_of(at: Pos, word: &str) -> Pos {
    Pos::new(at.line, at.col + word.chars().count() as u32)
}

/// Whether the text at `at` spells `word`.
fn spelled_at(text: &Text, at: Pos, word: &str) -> bool {
    text.slice(at, end_of(at, word)) == Some(word)
}

/// The definitions one declaration made, and the key it declared.
fn family<'a>(
    analysis: &'a Analysis,
    path: &str,
    at: Pos,
    name: &str,
    is_command: bool,
) -> Result<(Vec<&'a Definition>, String, bool), String> {
    // by name first: whether a file may be written costs a look at the disk
    let ours = |d: &&Definition| writable(analysis, d.span.file).is_some();
    let sym = analysis.interner.lookup(name);
    let spans: HashSet<Span> = if is_command {
        let of = sym.map(|sym| analysis.defs_of(sym)).unwrap_or_default();
        let named: Vec<&Definition> = of.iter().map(|&i| &analysis.facts.defs[i]).filter(ours).collect();
        if named.is_empty() {
            return Err(format!("`\\{name}` is not defined in this project"));
        }
        // The binding under the cursor, not every macro of the name.
        let here = |span: Span| analysis.file_name(span.file) == path && Pos::of(span) == at;
        let bound = named.iter().find(|d| here(d.span)).map(|d| d.span).or_else(|| {
            let call = analysis.facts.expansions.iter().find(|e| Some(e.name) == sym && here(e.span))?;
            let MeaningKind::Macro(node) = call.meaning else { return None };
            named.iter().find(|d| d.node == node).map(|d| d.span)
        });
        match bound {
            Some(span) => [span].into_iter().collect(),
            None => named.iter().map(|d| d.span).collect(),
        }
    } else {
        let defs = analysis.facts.defs.iter();
        defs.filter(|d| sym.is_some() && d.subject == sym).filter(ours).map(|d| d.span).collect()
    };
    let members: Vec<&Definition> = analysis.facts.defs.iter().filter(|d| spans.contains(&d.span)).collect();
    // A key no declaration turned into a name: a label, a citation. An environment or a command
    // whose definition the project may not edit is no such key: renaming it changes only its uses.
    if members.is_empty() {
        if let Some(owner) = defined_elsewhere(analysis, name) {
            return Err(format!(
                "`{name}` is defined by {owner}: renaming it here would only change its uses. Use 'Change environment' to switch this one."
            ));
        }
        return Ok((members, name.to_string(), true));
    }
    let subject = members.iter().find_map(|d| d.subject).map(|s| analysis.interner.name(s).to_string());
    let (key, keyed) = match subject {
        Some(key) => (key, true),
        None if is_command => (name.to_string(), false),
        None => return Err(format!("`{name}` is not a name this project declares")),
    };
    for member in &members {
        let spelled = analysis.interner.name(member.name);
        if offset(spelled, &key).is_none() {
            return Err(format!("`\\{spelled}` is declared with `{key}` but does not spell it once"));
        }
    }
    Ok((members, key, keyed))
}

/// Who defines `name` when the run used it as an environment or it names a defined control
/// sequence, and no file of the project does: the LaTeX kernel, else the file of its definition.
fn defined_elsewhere(analysis: &Analysis, name: &str) -> Option<String> {
    let env = (analysis.facts.occurrences.iter())
        .any(|o| matches!(o.kind, OccKind::BeginEnvironment | OccKind::EndEnvironment) && o.key == name);
    let sym = analysis.interner.lookup(name).filter(|s| analysis.env.is_defined(*s));
    if !env && sym.is_none() {
        return None;
    }
    let kernel = sym.is_some_and(|s| analysis.kernel_sites.contains_key(&s));
    match sym.and_then(|s| analysis.facts.defs.iter().rev().find(|d| d.name == s)) {
        Some(d) if writable(analysis, d.span.file).is_some() => None,
        Some(d) if !kernel => Some(format!("`{}`", analysis.short_name(d.span.file))),
        _ => Some("the LaTeX kernel".to_string()),
    }
}

/// Where a declaration spells its key. The span is the name when a call read it
/// (`\newcommand{\greet}`), the defining command otherwise.
fn declaration(
    sources: &Sources,
    analysis: &Analysis,
    span: Span,
    name: &str,
    key: &str,
    keyed: bool,
) -> Result<Site, String> {
    let unwritten = || format!("`{key}` is built while the document runs, not spelled at {}:{}", span.line, span.col);
    let (path, text, mut scan) = scan_at(sources, analysis, span)
        .ok_or_else(|| format!("`{key}` is declared in a file this project may not edit"))?;
    let inside = offset(name, key).unwrap_or(0);
    let spelled = |at: Pos, text: &Text| spelled_at(text, at, key).then(|| site(&path, at, key));
    let head = scan.peek().cloned();
    if head.as_ref().is_some_and(|l| scan.name(l) == Some(name)) {
        let at = head.map(|l| l.start).unwrap_or(Pos::of(span));
        scan.advance();
        return spelled(Pos::new(at.line, at.col + 1 + inside), &text).ok_or_else(unwritten);
    }
    if let Some(site) = keyed.then(|| spelled(Pos::of(span), &text)).flatten() {
        return Ok(site);
    }
    // The span is the defining call: the name is one of its arguments.
    scan.advance();
    for _ in 0..4 {
        scan.star();
        scan.optional();
        let Some(group) = scan.argument() else { break };
        if let [only] = &group.inner[..]
            && scan.name(only) == Some(name)
        {
            return spelled(Pos::new(only.start.line, only.start.col + 1 + inside), &text).ok_or_else(unwritten);
        }
        let written = text.slice(group.inner_start, group.inner_end).unwrap_or_default();
        if keyed && written.trim() == key {
            let skip = (written.len() - written.trim_start().len()) as u32;
            return Ok(site(&path, Pos::new(group.inner_start.line, group.inner_start.col + skip), key));
        }
    }
    Err(unwritten())
}

/// Every use of a family member the source spells out.
fn uses(
    analysis: &Analysis,
    sources: &Sources,
    members: &[&Definition],
    key: &str,
    keyed: bool,
) -> Result<Vec<Site>, String> {
    let names: BTreeSet<Sym> = members.iter().map(|d| d.name).collect();
    let mut out = Vec::new();
    for use_ in analysis.facts.expansions.iter().filter(|e| names.contains(&e.name)) {
        let spelled = analysis.interner.name(use_.name);
        let Some((path, text, mut scan)) = scan_at(sources, analysis, use_.span) else { continue };
        let inside = offset(spelled, key).unwrap_or(0);
        // A `\csname` site is recorded at the name's first character.
        let at = Pos::of(use_.span);
        if spelled_at(&text, at, spelled) {
            out.push(site(&path, Pos::new(at.line, at.col + inside), key));
            continue;
        }
        let Some(lexeme) = scan.advance() else { continue };
        match (scan.name(&lexeme), lexeme.tok) {
            (Some(found), _) if found == spelled => {
                out.push(site(&path, Pos::new(lexeme.start.line, lexeme.start.col + 1 + inside), key));
            }
            // Out of an expansion: nothing of the name is written here.
            (Some(_), _) => {}
            // A keyed family's names come out of the key, edited above.
            (None, Tok::Chr(_, Catcode::Letter | Catcode::Other)) if !keyed => {
                return Err(format!(
                    "`\\{spelled}` is built while the document runs at {}:{}, where a rename cannot reach it",
                    use_.span.line, use_.span.col
                ));
            }
            _ => {}
        }
    }
    Ok(out)
}

/// The namespace an occurrence's name lives in, as the kind that defines its names: a label, a
/// citation and a name a call declares (an environment, a counter, a glossary entry) may share
/// one spelling.
fn space(kind: OccKind) -> Option<OccKind> {
    match kind {
        OccKind::BeginEnvironment | OccKind::EndEnvironment => Some(OccKind::Key),
        _ => Some(kind.target().unwrap_or(kind)).filter(|k| SPACES.contains(k)),
    }
}

const SPACES: [OccKind; 3] = [OccKind::Label, OccKind::BibItem, OccKind::Key];

/// Where the databases spell the citation key: at its entry, and in the fields that name entries.
fn database(analysis: &Analysis, sources: &Sources, key: &str) -> Result<Vec<Site>, String> {
    let mut out = Vec::new();
    for entry in crate::plugins::bib::known(analysis) {
        let fields = (entry.fields.iter().zip(&entry.at))
            .filter(|((name, _), _)| crate::plugins::bib::ENTRY_FIELDS.iter().any(|f| name.eq_ignore_ascii_case(f)))
            .filter(|((_, value), _)| value.split(',').any(|v| v.trim() == key))
            .map(|(_, &(_, from, to))| (from, to));
        let head = (entry.key == key).then_some(entry.span);
        for (from, to) in head.into_iter().chain(fields) {
            let path = &entry.file;
            let refused = |why: &str| format!("`{key}` stands in `{path}`, {why}");
            if !editable(analysis, path) {
                return Err(refused("which this project may not edit"));
            }
            let text = sources.get(path).ok_or_else(|| refused("which cannot be read"))?;
            let written = text.body().get(from..to).unwrap_or_default();
            // the entry's key follows its opening delimiter, a field's value has its own
            let open = written.find(['{', '(', '"']).map_or(0, |i| i + 1);
            let end = if head == Some((from, to)) { written.find(',').unwrap_or(written.len()) } else { written.len() };
            let inner = written.get(open..end).unwrap_or_default().trim_end_matches(['}', '"', ')']);
            let start = from + open;
            let found = items(&text, text.pos(start), text.pos(start + inner.len()), key);
            if found.is_empty() {
                return Err(refused("which changed since it was read"));
            }
            out.extend(found.into_iter().map(|at| site(path, at, key)));
        }
    }
    Ok(out)
}

/// Where `key` stands in `from..to` as a whole item of a comma list (`\cref{a, b}`).
fn items(text: &Text, from: Pos, to: Pos, key: &str) -> Vec<Pos> {
    let (mut at, mut out) = (from, Vec::new());
    for item in text.slice(from, to).unwrap_or_default().split_inclusive(',') {
        let written = item.strip_suffix(',').unwrap_or(item);
        let lead = written.len() - written.trim_start().len();
        for (i, c) in item.char_indices() {
            if i == lead && written.trim() == key {
                out.push(at);
            }
            at = if c == '\n' { Pos::new(at.line + 1, 1) } else { Pos::new(at.line, at.col + 1) };
        }
    }
    out
}

/// What [`keys`] finds: the sites, the commands that read the key, and the calls that use it and
/// spell it nowhere, by command: a macro that holds it, or one that builds it.
type Keys = (Vec<Site>, BTreeSet<String>, BTreeMap<String, Span>);

/// Every call that reads the key of one namespace, and the commands that read it.
fn keys(analysis: &Analysis, sources: &Sources, key: &str, of: OccKind) -> Keys {
    let (mut out, mut readers, mut unspelled) = (Vec::new(), BTreeSet::new(), BTreeMap::new());
    for occ in analysis.facts.occurrences.iter().filter(|o| o.key == key && space(o.kind) == Some(of)) {
        let Some((path, text, mut scan)) = scan_at(sources, analysis, occ.span) else { continue };
        // A command that takes its argument as it is and reads it later (amsmath's `\label` in a
        // display) is recorded at the key.
        let at = Pos::of(occ.span);
        let end = end_of(at, key);
        let after = text.slice(end, Pos::new(end.line, end.col + 1)).unwrap_or_default();
        if spelled_at(&text, at, key) && !after.starts_with(|c: char| c.is_alphanumeric()) {
            out.push(site(&path, at, key));
            continue;
        }
        let Some(call) = scan.advance() else { continue };
        let Some(reader) = scan.name(&call).map(str::to_string) else { continue };
        let before = out.len();
        // `\newtheorem{thm}[x]{T}`: optionals around the key, or the key in one (`\newcounter{sub}[main]`).
        let mut optional = Vec::new();
        for _ in 0..3 {
            scan.star();
            if let Some(group) = scan.optional() {
                optional.extend(items(&text, group.inner_start, group.inner_end, key));
            }
            let Some(group) = scan.argument() else { break };
            let found = items(&text, group.inner_start, group.inner_end, key);
            out.extend(found.into_iter().map(|at| site(&path, at, key)));
            if out.len() > before {
                break;
            }
        }
        if out.len() == before {
            out.extend(optional.into_iter().map(|at| site(&path, at, key)));
        }
        match out.len() > before {
            true => _ = readers.insert(reader),
            false => _ = unspelled.entry(reader).or_insert(occ.span),
        }
    }
    (out, readers, unspelled)
}

/// Leaves the scan right after the name a declaration declares.
fn skip_head(scan: &mut Scan, text: &Text, span: Span, name: &str, subject: Option<&str>) {
    let head = scan.peek().cloned();
    if head.as_ref().is_some_and(|l| scan.name(l) == Some(name)) {
        scan.advance();
        return;
    }
    if let Some(key) = subject {
        let at = Pos::of(span);
        if spelled_at(text, at, key) {
            let end = end_of(at, key).col;
            while scan.peek().is_some_and(|l| l.start.line == at.line && l.start.col < end) {
                scan.advance();
            }
            return;
        }
    }
    scan.advance();
    for _ in 0..4 {
        scan.star();
        scan.optional();
        let Some(group) = scan.argument() else { break };
        let single = matches!(&group.inner[..], [only] if scan.name(only) == Some(name));
        let written = text.slice(group.inner_start, group.inner_end).unwrap_or_default();
        if single || subject.is_some_and(|key| written.trim() == key) {
            break;
        }
    }
}

/// What a declaration defines, as the file writes it: the token `\let`
/// copies, `\def`'s replacement text, or the groups after the name.
fn body_tokens(analysis: &Analysis, scan: &mut Scan, by: Sym) -> Vec<Lexeme> {
    match analysis.env.meaning(by).prim() {
        Some(Primitive::Let { .. }) => {
            scan.skip_spaces();
            scan.advance().into_iter().collect()
        }
        Some(Primitive::Def { .. }) => {
            while scan.peek().is_some_and(|l| !matches!(l.tok, Tok::Chr(_, Catcode::Begin))) {
                scan.advance();
            }
            scan.group().map(|g| g.inner).unwrap_or_default()
        }
        _ => {
            let mut out = Vec::new();
            loop {
                scan.star();
                if let Some(group) = scan.optional() {
                    out.extend(group.inner);
                    continue;
                }
                scan.skip_spaces();
                if !scan.peek().is_some_and(|l| matches!(l.tok, Tok::Chr(_, Catcode::Begin))) {
                    break;
                }
                match scan.group() {
                    Some(group) => out.extend(group.inner),
                    None => break,
                }
            }
            out
        }
    }
}

/// Family names inside a replacement text: a body that never expanded
/// records no site of its own.
fn bodies(
    analysis: &Analysis,
    sources: &Sources,
    members: &[&Definition],
    key: &str,
    keyed: bool,
    readers: &BTreeSet<String>,
    unspelled: &mut BTreeMap<String, Span>,
) -> Vec<Site> {
    let spelled: BTreeSet<&str> = members.iter().map(|d| analysis.interner.name(d.name)).collect();
    let mut seen: HashSet<Span> = HashSet::default();
    let (mut out, mut held) = (Vec::new(), BTreeSet::new());
    for def in analysis.facts.defs.iter().filter(|d| d.mac.is_some()) {
        if !seen.insert(def.span) {
            continue;
        }
        // Whichever name carries the subject says how the head is written.
        let at = analysis.facts.defs.iter().filter(|d| d.span == def.span);
        let head = at.clone().find(|d| d.subject.is_some()).unwrap_or(def);
        let name = analysis.interner.name(head.name).to_string();
        let subject = head.subject.map(|s| analysis.interner.name(s).to_string());
        let Some((path, text, mut scan)) = scan_at(sources, analysis, def.span) else { continue };
        skip_head(&mut scan, &text, def.span, &name, subject.as_deref());
        let tokens = body_tokens(analysis, &mut scan, def.by);
        let mut reader: Option<String> = None;
        for (i, lexeme) in tokens.iter().enumerate() {
            match lexeme.tok {
                Tok::Cs(_) => {
                    let Some(name) = scan.name(lexeme).map(str::to_string) else { continue };
                    if spelled.contains(name.as_str()) {
                        let inside = offset(&name, key).unwrap_or(0);
                        out.push(site(&path, Pos::new(lexeme.start.line, lexeme.start.col + 1 + inside), key));
                    }
                    reader = Some(name);
                }
                // `\stepcounter{step}` in a body that never ran.
                Tok::Chr(_, Catcode::Begin) => {
                    let ran = unspelled.contains_key(&name) || held.contains(&name);
                    if keyed && (ran || reader.as_deref().is_some_and(|r| readers.contains(r))) {
                        let close = tokens[i..].iter().find(|t| matches!(t.tok, Tok::Chr(_, Catcode::End)));
                        let found = items(&text, lexeme.end, close.map_or(lexeme.end, |c| c.start), key);
                        if ran && !found.is_empty() {
                            unspelled.remove(&name);
                            held.insert(name.clone());
                        }
                        out.extend(found.into_iter().map(|at| site(&path, at, key)));
                    }
                    reader = None;
                }
                Tok::Chr(_, Catcode::Space) => {}
                _ => reader = None,
            }
        }
    }
    out
}

/// Every place a file of the project writes a family member's name. The run records a macro it expands, not a name a
/// primitive reads (`\let\x\greet`, `\advance\c@step`). Verbatim text and comments stay.
fn written(analysis: &Analysis, sources: &Sources, members: &[&Definition], key: &str) -> Vec<Site> {
    let names: BTreeSet<&str> = members.iter().map(|d| analysis.interner.name(d.name)).collect();
    let files = verbatim::files(analysis, sources);
    let verbatim = verbatim::Bodies::of(&verbatim::verbatims(analysis, &files));
    let mut out = Vec::new();
    for file in &files {
        let Some(path) = writable(analysis, file.id) else { continue };
        let package = cats(analysis, file.id);
        for n in 1..=file.text.line_count() as u32 {
            let code = crate::engine::tex::uncommented(file.text.line(n));
            if !names.iter().any(|name| code.contains(name)) {
                continue;
            }
            let chars: Vec<char> = code.chars().collect();
            let letter = |i: usize| {
                let at = site(&path, Pos::new(n, i as u32 + 1), "");
                chars.get(i).is_some_and(|&c| package.get(c) == Catcode::Letter || letter_at(analysis, &at, c))
            };
            let mut i = 0;
            while i < chars.len() {
                if chars[i] != '\\' {
                    i += 1;
                    continue;
                }
                let end = (i + 1..).find(|&k| !letter(k)).unwrap_or(i + 1);
                let name: String = chars[i + 1..end].iter().collect();
                if names.contains(name.as_str()) && !verbatim.holds(file.id, n, i as u32 + 1) {
                    out.push(site(&path, Pos::new(n, i as u32 + 2 + offset(&name, key).unwrap_or(0)), key));
                }
                // a control symbol is one character long
                i = end.max(i + 2);
            }
        }
    }
    out
}

/// Whether each name of the family has this one definition in the project, so every place that writes it means it.
fn only_binding(analysis: &Analysis, members: &[&Definition], spans: &HashSet<Span>) -> bool {
    members.iter().all(|m| {
        let all = analysis.defs_of(m.name);
        let mut ours =
            all.iter().map(|&i| &analysis.facts.defs[i]).filter(|d| writable(analysis, d.span.file).is_some());
        ours.all(|d| spans.contains(&d.span))
    })
}

/// What a rename at `at` renames, without its sites ([`plan`] finds those): the key of a name
/// the project declares, or of a key it spells (a label, a citation).
pub fn target(analysis: &Analysis, path: &str, at: Pos, name: &str, is_command: bool) -> Result<String, String> {
    // a label or a citation is the project's own, whatever else has its name
    if !is_command && SPACES[..2].iter().any(|s| spelled_in(analysis, name, *s)) {
        return Ok(name.to_string());
    }
    let (members, key, _) = family(analysis, path, at, name, is_command)?;
    if members.is_empty() && !analysis.facts.occurrences.iter().any(|o| o.key == key) {
        return Err(format!("nothing in this project spells `{key}`"));
    }
    Ok(key)
}

/// Whether the document uses or defines `key` in a namespace.
fn spelled_in(analysis: &Analysis, key: &str, of: OccKind) -> bool {
    analysis.facts.occurrences.iter().any(|o| o.key == key && space(o.kind) == Some(of))
        || of == OccKind::BibItem && crate::plugins::bib::known(analysis).iter().any(|e| e.key == key)
}

/// What a rename of the name at `at` would touch: the names of the one namespace it stands in.
pub fn plan(
    analysis: &Analysis,
    sources: &Sources,
    path: &str,
    at: Pos,
    name: &str,
    is_command: bool,
) -> Result<Plan, String> {
    if !is_command {
        let held: Vec<OccKind> = SPACES.into_iter().filter(|s| spelled_in(analysis, name, *s)).collect();
        for of in held.iter().copied().filter(|s| *s != OccKind::Key) {
            let plan = sites_of(analysis, sources, &[], name.to_string(), true, of);
            // the only namespace with the name needs no site at the cursor
            if held.len() == 1 || plan.as_ref().is_ok_and(|p| p.at(path, at).is_some()) {
                return plan;
            }
        }
        if held.len() > 1 && !held.contains(&OccKind::Key) {
            return Err(format!("`{name}` is a label and a citation key: rename it where one of them is written"));
        }
    }
    let (members, key, keyed) = family(analysis, path, at, name, is_command)?;
    sites_of(analysis, sources, &members, key, keyed, OccKind::Key)
}

/// Every site of a key in one namespace, with the names its declaration made.
fn sites_of(
    analysis: &Analysis,
    sources: &Sources,
    members: &[&Definition],
    key: String,
    keyed: bool,
    of: OccKind,
) -> Result<Plan, String> {
    let mut sites = Vec::new();
    let spans: HashSet<Span> = members.iter().map(|d| d.span).collect();
    for span in &spans {
        let named = members.iter().find(|d| d.span == *span).map(|d| analysis.interner.name(d.name)).unwrap_or(&key);
        sites.push(declaration(sources, analysis, *span, named, &key, keyed)?);
    }
    sites.extend(uses(analysis, sources, members, &key, keyed)?);
    let (key_sites, readers, mut unspelled) = if keyed { keys(analysis, sources, &key, of) } else { Keys::default() };
    sites.extend(key_sites);
    if of == OccKind::BibItem {
        sites.extend(database(analysis, sources, &key)?);
    }
    sites.extend(bodies(analysis, sources, members, &key, keyed, &readers, &mut unspelled));
    // a keyed name set again (`\renewcommand\thestep`) is still the counter's
    if !members.is_empty() && (keyed || only_binding(analysis, members, &spans)) {
        sites.extend(written(analysis, sources, members, &key));
    }
    if let Some((command, at)) = unspelled.first_key_value() {
        return Err(format!(
            "`{key}` is built by `\\{command}` at {}:{}, where a rename cannot reach it",
            at.line, at.col
        ));
    }
    sites.sort();
    sites.dedup();
    if sites.is_empty() {
        return Err(format!("nothing in this project spells `{key}`"));
    }
    if sites.windows(2).any(|pair| pair[0].path == pair[1].path && pair[1].start < pair[0].end) {
        return Err(format!("the sites of `{key}` overlap, so renaming it is not safe"));
    }
    let names = members.iter().map(|d| analysis.interner.name(d.name).to_string()).collect();
    Ok(Plan { key, keyed, sites, names })
}

/// Whether `c` is a letter where `site` stands: an ASCII letter, or a character the last `\makeatletter` or `\catcode`
/// of the site's file before it made one.
fn letter_at(analysis: &Analysis, site: &Site, c: char) -> bool {
    c.is_ascii_alphabetic()
        || (analysis.facts.letters.iter())
            .filter(|(at, ch, _)| *ch == c && analysis.file_name(at.file) == site.path && Pos::of(*at) <= site.start)
            .max_by_key(|(at, ..)| Pos::of(*at))
            .is_some_and(|l| l.2)
}

/// The edits the plan carries out, once `new_name` is known to be free.
pub fn edits(plan: &Plan, analysis: &Analysis, new_name: &str) -> Result<Vec<Edit>, String> {
    let new_key = crate::engine::tex::bare_name(new_name);
    let valid = if plan.keyed {
        !new_key.is_empty()
            && !new_key.chars().any(|c| c.is_whitespace() || matches!(c, '{' | '}' | ',' | '%' | '\\' | '#'))
    } else {
        !new_key.is_empty() && new_key.chars().all(|c| plan.sites.iter().all(|site| letter_at(analysis, site, c)))
    };
    if !valid {
        return Err(format!("`{new_key}` is not a valid name here"));
    }
    if new_key == plan.key {
        return Ok(Vec::new());
    }
    // A name the rename builds has to be free.
    let held: BTreeSet<&str> = plan.names.iter().map(String::as_str).collect();
    for name in &plan.names {
        let renamed = name.replacen(&plan.key, new_key, 1);
        if held.contains(renamed.as_str()) {
            continue;
        }
        if analysis.defined(&renamed) {
            return Err(format!("`\\{renamed}` is already defined"));
        }
    }
    if plan.names.is_empty()
        && analysis
            .facts
            .occurrences
            .iter()
            .any(|o| o.key == new_key && matches!(o.kind, OccKind::Label | OccKind::BibItem))
    {
        return Err(format!("`{new_key}` is already used as a key"));
    }
    Ok(plan
        .sites
        .iter()
        .map(|s| Edit { path: s.path.clone(), start: s.start, end: s.end, replacement: new_key.to_string() })
        .collect())
}
