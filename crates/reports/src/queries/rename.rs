//! Renaming a name the document defines. One declaration defines a family of names from one key
//! (`\newcounter{step}`: `\c@step`, `\thestep`, `\p@step`, `\cl@step`, `\theHstep`), so they move
//! together with every site that spells the key. The family is the definitions one declaration span
//! records, keyed by their subject. A site the source does not spell stops the rename.

use crate::fixed::HashSet;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use crate::analysis::facts::Definition;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::{LoadKind, OccKind, Primitive};
use crate::engine::tex::{Catcode, CatcodeTable, FileId, Span, Sym, Tok};
use crate::linter::fix::{Lexeme, Scan, Sources, editable};
use crate::linter::verbatim;
use crate::text::{Edit, Pos, Text};

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Site {
    pub path: String,
    pub start: Pos,
    pub end: Pos,
}

pub struct Plan {
    pub key: String,
    pub keyed: bool,
    pub sites: Vec<Site>,
    names: Vec<String>,
}

impl Plan {
    pub fn at(&self, path: &str, at: Pos) -> Option<&Site> {
        self.sites.iter().find(|s| s.path == path && s.start <= at && at <= s.end)
    }
}

/// The catcodes the run had where it read `at`, as far as they decide where a name ends.
fn cats(analysis: &Analysis, file: FileId, at: Pos) -> CatcodeTable {
    let mut cats = CatcodeTable::latex();
    if matches!(analysis.files.get(file as usize).map(|f| f.kind), Some(LoadKind::Package | LoadKind::Class)) {
        cats.set('@', Catcode::Letter);
    }
    let before = |l: &&(Span, char, bool)| l.0.file == file && Pos::of(l.0) <= at;
    let mut set: Vec<_> = analysis.facts.letters.iter().filter(before).collect();
    set.sort_by_key(|l| Pos::of(l.0));
    for &&(_, c, letter) in &set {
        if letter || cats.get(c) == Catcode::Letter {
            cats.set(c, if letter { Catcode::Letter } else { Catcode::Other });
        }
    }
    cats
}

fn writable(analysis: &Analysis, file: FileId) -> Option<String> {
    let path = analysis.file_name(file).to_string();
    editable(analysis, &path).then_some(path)
}

fn scan_at(sources: &Sources, analysis: &Analysis, span: Span) -> Option<(String, Rc<Text>, Scan)> {
    let path = analysis.file_name(span.file).to_string();
    let text = sources.get(&path).filter(|_| sources.editable(analysis, &path))?;
    let scan = Scan::at(&text, Pos::of(span), cats(analysis, span.file, Pos::of(span)))?;
    Some((path, text, scan))
}

fn offset(name: &str, key: &str) -> Option<u32> {
    let mut found = name.match_indices(key);
    let (at, _) = found.next()?;
    found.next().is_none().then(|| crate::engine::source::columns(&name[..at]) as u32)
}

fn site(path: &str, at: Pos, key: &str) -> Site {
    Site { path: path.to_string(), start: at, end: end_of(at, key) }
}

fn end_of(at: Pos, word: &str) -> Pos {
    at.past(word)
}

fn spelled_at(text: &Text, at: Pos, word: &str) -> bool {
    text.slice(at, end_of(at, word)) == Some(word)
}

fn family<'a>(
    analysis: &'a Analysis,
    name: &str,
    is_command: bool,
) -> Result<(Vec<&'a Definition>, String, bool), String> {
    let ours = |d: &&Definition| writable(analysis, d.span.file).is_some();
    let sym = analysis.interner.lookup(name);
    let spans: HashSet<Span> = if is_command {
        let of = sym.map(|sym| analysis.defs_of(sym)).unwrap_or_default();
        let named: Vec<&Definition> = of.iter().map(|&i| &analysis.facts.defs[i]).filter(ours).collect();
        if named.is_empty() {
            return Err(format!("`\\{name}` is not defined in this project"));
        }
        named.iter().map(|d| d.span).collect()
    } else {
        let defs = analysis.facts.defs.iter();
        defs.filter(|d| sym.is_some() && d.subject == sym).filter(ours).map(|d| d.span).collect()
    };
    let mut members: Vec<&Definition> = analysis.facts.defs.iter().filter(|d| spans.contains(&d.span)).collect();
    // `\renewcommand{\thestep}` binds a name of the family again.
    let names: HashSet<Sym> = members.iter().map(|d| d.name).collect();
    let again = |d: &&Definition| names.contains(&d.name) && !spans.contains(&d.span);
    members.extend(analysis.facts.defs.iter().filter(again).filter(ours));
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
            let lead = &written[..written.len() - written.trim_start().len()];
            return Ok(site(&path, group.inner_start.past(lead), key));
        }
    }
    Err(unwritten())
}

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
            (Some(_), _) => {}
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

/// The places whose characters became one of `names`, or a name formed at a site of the key already found: a label's
/// `r@⟨key⟩`, a colour's `\color@⟨key⟩` out of `⟨key⟩!50`.
fn formed(
    analysis: &Analysis,
    sources: &Sources,
    members: &[&Definition],
    key: &str,
    keyed: bool,
    known: Vec<Site>,
) -> Vec<Site> {
    let mut names: BTreeSet<String> = members.iter().map(|d| analysis.interner.name(d.name).to_string()).collect();
    let mut places = Vec::new();
    for (span, slots) in analysis.facts.slots.iter() {
        let path = analysis.file_name(span.file);
        let Some(text) = sources.get(path).filter(|_| sources.editable(analysis, path)) else { continue };
        for slot in &slots.0 {
            let name = crate::engine::source::as_written(&slot.name);
            let before: String = slot.name.chars().take(slot.from as usize).collect();
            let from = crate::engine::source::as_written(&before).chars().count() as u32;
            for (byte, _) in name.match_indices(key) {
                let into = name[..byte].chars().count() as u32;
                let read: String = name[..byte + key.len()].chars().skip(from as usize).collect();
                let at = Pos::new(span.line, span.col + into.saturating_sub(from));
                if into >= from && spelled_at(&text, Pos::of(*span), &read) {
                    places.push((name.to_string(), into, site(path, at, key)));
                }
            }
        }
    }
    places.retain(|(name, into, _)| offset(name, key).is_none_or(|once| once == *into));
    if keyed {
        let known: BTreeSet<Site> = known.into_iter().collect();
        let told = places.iter().filter(|(name, _, at)| name != key && known.contains(at));
        names.extend(told.map(|(name, ..)| name.clone()));
    }
    places.into_iter().filter(|(name, ..)| names.contains(name)).map(|(.., at)| at).collect()
}

fn space(kind: OccKind) -> Option<OccKind> {
    match kind {
        OccKind::BeginEnvironment | OccKind::EndEnvironment => Some(OccKind::Key),
        _ => Some(kind.target().unwrap_or(kind)).filter(|k| SPACES.contains(k)),
    }
}

const SPACES: [OccKind; 3] = [OccKind::Label, OccKind::BibItem, OccKind::Key];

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

fn items(text: &Text, from: Pos, to: Pos, key: &str) -> Vec<Pos> {
    let (mut at, mut out) = (from, Vec::new());
    for item in text.slice(from, to).unwrap_or_default().split_inclusive(',') {
        let written = item.strip_suffix(',').unwrap_or(item);
        let lead = written.len() - written.trim_start().len();
        for (i, c) in item.char_indices() {
            if i == lead && written.trim() == key {
                out.push(at);
            }
            at = if c == '\n' { Pos::new(at.line + 1, 1) } else { at.past(&item[i..i + c.len_utf8()]) };
        }
    }
    out
}

type Keys = (Vec<Site>, BTreeSet<String>, BTreeMap<String, Span>);

fn keys(analysis: &Analysis, sources: &Sources, key: &str, of: OccKind) -> Keys {
    let (mut out, mut readers, mut unspelled) = (Vec::new(), BTreeSet::new(), BTreeMap::new());
    for occ in analysis.facts.occurrences.iter().filter(|o| o.key == key && space(o.kind) == Some(of)) {
        let Some((path, text, mut scan)) = scan_at(sources, analysis, occ.span) else { continue };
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

/// Where the project's own files spell the command `name` in code, neither in a comment nor in verbatim text.
pub fn spellings(analysis: &Analysis, sources: &Sources, name: &str) -> Vec<Site> {
    written(analysis, sources, &BTreeSet::from([name]), name)
}

fn written(analysis: &Analysis, sources: &Sources, names: &BTreeSet<&str>, key: &str) -> Vec<Site> {
    let files = verbatim::files(analysis, sources);
    let verbatim = verbatim::Bodies::of(&verbatim::verbatims(analysis, &files));
    let mut out = Vec::new();
    for file in &files {
        let Some(path) = writable(analysis, file.id) else { continue };
        let package = cats(analysis, file.id, Pos::new(0, 0));
        for n in 1..=file.text.line_count() as u32 {
            let code = crate::engine::tex::uncommented(file.text.line(n));
            if !names.iter().any(|name| code.contains(name)) {
                continue;
            }
            let col = |i: usize| crate::engine::source::col_of_byte(code, i);
            let letter = |i: usize| {
                let at = site(&path, Pos::new(n, col(i)), "");
                code[i..].chars().next().filter(|&c| package.get(c) == Catcode::Letter || letter_at(analysis, &at, c))
            };
            let mut i = 0;
            while let Some(found) = code[i..].find('\\') {
                let (slash, from) = (i + found, i + found + 1);
                let mut end = from;
                while let Some(c) = letter(end) {
                    end += c.len_utf8();
                }
                let name = &code[from..end];
                if names.contains(name) && !verbatim.holds(file.id, n, col(slash)) {
                    let at = Pos::new(n, col(from) + offset(name, key).unwrap_or(0));
                    out.push(site(&path, at, key));
                }
                // past the name, or past the one character of `\%`
                i = if end > from { end } else { from + code[from..].chars().next().map_or(0, char::len_utf8) };
            }
        }
    }
    out
}

fn only_binding(analysis: &Analysis, members: &[&Definition], spans: &HashSet<Span>) -> bool {
    members.iter().all(|m| {
        let all = analysis.defs_of(m.name);
        let mut ours =
            all.iter().map(|&i| &analysis.facts.defs[i]).filter(|d| writable(analysis, d.span.file).is_some());
        ours.all(|d| spans.contains(&d.span))
    })
}

pub fn target(analysis: &Analysis, name: &str, is_command: bool) -> Result<String, String> {
    if !is_command && SPACES[..2].iter().any(|s| spelled_in(analysis, name, *s)) {
        return Ok(name.to_string());
    }
    let (members, key, _) = family(analysis, name, is_command)?;
    if members.is_empty() && !analysis.facts.occurrences.iter().any(|o| o.key == key) {
        return Err(format!("nothing in this project spells `{key}`"));
    }
    Ok(key)
}

fn spelled_in(analysis: &Analysis, key: &str, of: OccKind) -> bool {
    analysis.facts.occurrences.iter().any(|o| o.key == key && space(o.kind) == Some(of))
        || of == OccKind::BibItem && crate::plugins::bib::known(analysis).iter().any(|e| e.key == key)
}

fn plan(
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
            let plan = sites_of(analysis, sources, &[], name.to_string(), true, of, (path, at));
            if held.len() == 1 || plan.as_ref().is_ok_and(|p| p.at(path, at).is_some()) {
                return plan;
            }
        }
        if held.len() > 1 && !held.contains(&OccKind::Key) {
            return Err(format!("`{name}` is a label and a citation key: rename it where one of them is written"));
        }
    }
    let (members, key, keyed) = family(analysis, name, is_command)?;
    sites_of(analysis, sources, &members, key, keyed, OccKind::Key, (path, at))
}

fn sites_of(
    analysis: &Analysis,
    sources: &Sources,
    members: &[&Definition],
    key: String,
    keyed: bool,
    of: OccKind,
    (path, at): (&str, Pos),
) -> Result<Plan, String> {
    let asked = site(path, at, &key);
    let mut sites = Vec::new();
    let spans: HashSet<Span> = members.iter().map(|d| d.span).collect();
    for span in &spans {
        // A declaration may record helpers of its own before the name it spells, as `\foo code` before `\foo`.
        let mut found = Err(format!("`{key}` is declared nowhere"));
        for member in members.iter().filter(|d| d.span == *span) {
            found = declaration(sources, analysis, *span, analysis.interner.name(member.name), &key, keyed);
            if found.is_ok() {
                break;
            }
        }
        match found {
            Ok(site) => sites.push(site),
            // the proof tells whether a later one the source does not spell moved with the rest
            Err(why) if spans.len() == 1 => return Err(why),
            Err(_) => {}
        }
    }
    sites.extend(uses(analysis, sources, members, &key, keyed)?);
    let (key_sites, readers, mut unspelled) = if keyed { keys(analysis, sources, &key, of) } else { Keys::default() };
    sites.extend(key_sites);
    if of == OccKind::BibItem {
        sites.extend(database(analysis, sources, &key)?);
    }
    sites.extend(bodies(analysis, sources, members, &key, keyed, &readers, &mut unspelled));
    if !members.is_empty() && (keyed || only_binding(analysis, members, &spans)) {
        let names = members.iter().map(|d| analysis.interner.name(d.name)).collect();
        sites.extend(written(analysis, sources, &names, &key));
    }
    // the place asked for tells the namespace only where nothing else does
    let known = if sites.is_empty() { vec![asked] } else { sites.clone() };
    sites.extend(formed(analysis, sources, members, &key, keyed, known));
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
    for site in &sites {
        if sources.get(&site.path).is_none_or(|t| t.slice(site.start, site.end) != Some(key.as_str())) {
            let Pos { line, col } = site.start;
            return Err(format!("`{key}` is not at {}:{line}:{col}, so nothing is renamed", site.path));
        }
    }
    if sites.windows(2).any(|pair| pair[0].path == pair[1].path && pair[1].start < pair[0].end) {
        return Err(format!("the sites of `{key}` overlap, so renaming it is not safe"));
    }
    let names = members.iter().map(|d| analysis.interner.name(d.name).to_string()).collect();
    Ok(Plan { key, keyed, sites, names })
}

fn letter_at(analysis: &Analysis, site: &Site, c: char) -> bool {
    c.is_ascii_alphabetic()
        || (analysis.facts.letters.iter())
            .filter(|(at, ch, _)| *ch == c && analysis.file_name(at.file) == site.path && Pos::of(*at) <= site.start)
            .max_by_key(|(at, ..)| Pos::of(*at))
            .is_some_and(|l| l.2)
}

fn edits(plan: &Plan, analysis: &Analysis, new_name: &str) -> Result<Vec<Edit>, String> {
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
        .map(|s| Edit { was: None, path: s.path.clone(), start: s.start, end: s.end, replacement: new_key.to_string() })
        .collect())
}

#[derive(Debug)]
pub struct Renamed {
    pub edits: Vec<Edit>,
    /// Where the old name still stands, for the user to read.
    pub note: Option<String>,
}

/// Places a note names before it counts the rest.
const NAMED: usize = 3;

fn told(key: &str, left: &[(String, u32)]) -> Option<String> {
    let places: Vec<String> = left.iter().take(NAMED).map(|(path, line)| format!("{path}:{line}")).collect();
    let (last, first) = places.split_last()?;
    let places = match (left.len() - places.len(), first) {
        (0, []) => format!("{last}, which the run did not reach"),
        (0, _) => format!("{} and {last}, which the run did not reach", first.join(", ")),
        (n, _) => {
            let first = first.join(", ");
            format!("{first}, {last} and {} the run did not reach", crate::util::plural(n, "more place"))
        }
    };
    Some(format!("`{key}` still stands in {places}"))
}

/// Where the project's own files still write the old name, by path and line: as a control word, or bare in a group or
/// `\csname` of code the run did not reach. What it reached and left alone is another name.
fn left(analysis: &Analysis, sources: &Sources, plan: &Plan, edits: &[Edit]) -> Vec<(String, u32)> {
    let files = verbatim::files(analysis, sources);
    let verbatim = verbatim::Bodies::of(&verbatim::verbatims(analysis, &files));
    let read = files.iter().map(|f| (Some(f.id), analysis.file_name(f.id).to_string(), f.text.clone()));
    let main = analysis.main_path();
    let dir = crate::project::paths::dir_of(main);
    let found = crate::plugins::discovery::scan_with(&dir, analysis.settings.limits.walkers(), &analysis.settings);
    let met = |path: &std::path::Path| {
        let same =
            |f: &verbatim::File| crate::project::paths::same_file(std::path::Path::new(analysis.file_name(f.id)), path);
        files.iter().any(same)
    };
    let unread = found.named_from(main).into_iter().filter(|p| !met(p)).filter_map(|path| {
        let path = path.to_string_lossy().into_owned();
        let text = sources.get(&path).filter(|t| !crate::util::is_binary(t.body().as_bytes()))?;
        Some((None, path, text))
    });
    let covered: BTreeSet<(&str, Pos)> = edits.iter().map(|e| (e.path.as_str(), e.start)).collect();
    let mut names: BTreeSet<&str> = plan.names.iter().map(String::as_str).collect();
    names.insert(&plan.key);
    // each place with the command that takes its group
    let (mut found, mut ran) = (Vec::new(), HashSet::<Span>::default());
    for (id, path, text) in read.chain(unread) {
        if !sources.editable(analysis, &path) {
            continue;
        }
        let code = crate::engine::tex::uncommented_text(text.body());
        for name in &names {
            let into = offset(name, &plan.key).unwrap_or(0);
            for (from, _) in code.match_indices(name) {
                let (before, after) = (&code[..from], &code[from + name.len()..]);
                let at = text.pos(from);
                let word = before.ends_with('\\') && plan.names.iter().any(|n| n == name) && {
                    let next = Site { path: path.clone(), start: at, end: at };
                    !after.starts_with(|c| letter_at(analysis, &next, c))
                };
                let taker = if word { None } else { taker(before, after) };
                let key = Pos::new(at.line, at.col + into);
                if !word && taker.is_none()
                    || covered.contains(&(path.as_str(), key))
                    || id.is_some_and(|id| verbatim.holds(id, at.line, at.col))
                {
                    continue;
                }
                let span = |at: Pos| Span { file: id.unwrap_or_default(), line: at.line, col: at.col };
                let own: Vec<Span> = id.iter().flat_map(|_| taker.map(|t| span(text.pos(t)))).collect();
                let own: Vec<Span> = own.into_iter().chain(id.filter(|_| !word).map(|_| span(at))).collect();
                ran.extend(own.iter().copied());
                found.push((path.clone(), at, own));
            }
        }
    }
    if found.is_empty() {
        return Vec::new();
    }
    let facts = &analysis.facts;
    let mut met: HashSet<Span> = HashSet::default();
    met.extend(ran.iter().filter(|s| facts.slots.contains_key(s)));
    met.extend(facts.expansions.iter().map(|e| e.span).filter(|s| ran.contains(s)));
    met.extend(facts.occurrences.iter().map(|o| o.span).filter(|s| ran.contains(s)));
    met.extend(facts.text.at.iter().map(|s| s.span).filter(|s| ran.contains(s)));
    found.retain(|(.., own)| !own.iter().any(|s| met.contains(s)));
    let shown = |path: &str| {
        std::path::Path::new(path).strip_prefix(&dir).unwrap_or(std::path::Path::new(path)).display().to_string()
    };
    let main = analysis.file_name(analysis.main_file);
    let mut out: Vec<_> = found.into_iter().map(|(path, at, _)| (path != main, shown(&path), at)).collect();
    out.sort();
    out.dedup();
    out.into_iter().map(|(_, path, at)| (path, at.line)).collect()
}

/// The control word that takes the group (`{x}`, `[a,x]`, `{x!50}`) or the `\csname` a bare name between `before` and
/// `after` is a whole item of, by its byte.
fn taker(before: &str, after: &str) -> Option<usize> {
    let (head, tail) = (before.trim_end(), after.trim_start());
    if let Some(at) = head.strip_suffix("csname") {
        return tail.starts_with("\\endcsname").then(|| at.rfind('\\')).flatten();
    }
    if !head.ends_with(['{', '[', ',', '=']) || !tail.starts_with(['}', ']', ',', '=', '!']) {
        return None;
    }
    // an empty line ends an argument, as it ends the search
    let part = head.rfind("\n\n").map_or(0, |i| i + 1);
    let mut depth = 0;
    let open = head[part..].char_indices().rev().find(|(_, c)| {
        match c {
            '}' | ']' => depth += 1,
            '{' | '[' if depth > 0 => depth -= 1,
            '{' | '[' => return true,
            _ => {}
        }
        false
    });
    let open = part + open?.0;
    // items of running text hold spaces
    let list = &head[open + 1..];
    if list.split(',').any(|item| !item.contains(['=', '{']) && item.trim().contains(char::is_whitespace)) {
        return None;
    }
    let mut at = open;
    let mut depth = 0;
    for (i, c) in head[part..open].char_indices().rev() {
        match c {
            '}' | ']' => depth += 1,
            '{' | '[' if depth > 0 => depth -= 1,
            '{' | '[' => break,
            '\\' if depth == 0 => return Some(part + i),
            _ => {}
        }
        at = part + i;
    }
    Some(at)
}

/// The one way to a rename. `run` analyzes the document again as `analysis` did, with the edited texts in the overlay.
/// The edits are handed out only if that run gives the same document but for the name.
pub fn rename(
    analysis: &Analysis,
    sources: &Sources,
    (path, at): (&str, Pos),
    (name, is_command): (&str, bool),
    new_name: &str,
    run: impl FnOnce() -> Option<Analysis>,
) -> Result<Renamed, String> {
    let plan = plan(analysis, sources, path, at, name, is_command)?;
    let edits = edits(&plan, analysis, new_name)?;
    if edits.is_empty() {
        return Ok(Renamed { edits, note: None });
    }
    if analysis.stopped() {
        return Err(format!("the run stops early, so nothing shows that renaming `{}` is safe", plan.key));
    }
    let mut texts: BTreeMap<&str, String> = BTreeMap::new();
    for edit in edits.iter().rev() {
        let text = sources.get(&edit.path).ok_or_else(|| format!("{} cannot be read", edit.path))?;
        let new = texts.entry(&edit.path).or_insert_with(|| text.body().to_string());
        let (Some(from), Some(to)) = (text.offset(edit.start), text.offset(edit.end)) else {
            return Err(format!("{}:{} changed since it was read", edit.path, edit.start.line));
        };
        new.replace_range(from..to, &edit.replacement);
    }
    let files = texts.into_iter().map(|(path, text)| (std::path::Path::new(path), text));
    let after = {
        let _placed = crate::project::overlay::placed(crate::project::overlay::set, files);
        run().filter(|a| !a.stopped())
    };
    let after = after.ok_or_else(|| format!("the run with `{new_name}` did not end, so nothing was renamed"))?;
    let new = crate::engine::tex::bare_name(new_name);
    match (Proof { plan: &plan, new, edits: &edits }).parts(analysis, &after) {
        Some((place, what)) => {
            Err(format!("renaming `{}` to `{new}` would change the document at {place}: {what}", plan.key))
        }
        None => {
            let note = told(&plan.key, &left(analysis, sources, &plan, &edits));
            Ok(Renamed { edits, note })
        }
    }
}

/// A row of what a run did, by file and line: an edit moves columns only.
type Row = ((String, u32), String);

struct Proof<'a> {
    plan: &'a Plan,
    new: &'a str,
    edits: &'a [Edit],
}

impl Proof<'_> {
    /// Where the two runs first part and how.
    fn parts(&self, before: &Analysis, after: &Analysis) -> Option<(String, String)> {
        let (was, is) = (Self::rows(before, |t| self.canon(t)), Self::rows(after, |t| self.canon(t)));
        let named = |of: &Analysis, name: &dyn Fn(&str) -> String| -> BTreeSet<Row> {
            let own = of.facts.defs.iter().filter(|d| of.project_file(d.span.file));
            own.map(|d| (row(of, d.span), format!("`\\{}` is bound", name(of.interner.name(d.name))))).collect()
        };
        let moved = |name: &str| match self.plan.names.iter().any(|n| n == name) {
            true => name.replacen(&self.plan.key, self.new, 1),
            false => name.to_string(),
        };
        // A key also names what no family holds (`r@⟨key⟩`), so the other names are told apart up to the key.
        let held: BTreeSet<String> = self.plan.names.iter().map(|n| moved(n)).chain(self.plan.names.clone()).collect();
        let rest = |name: &str| if held.contains(name) { name.to_string() } else { self.canon(name) };
        let names = [named(before, &|n| rest(&moved(n))), named(after, &|n| rest(n))];
        let mut first: Vec<(&Row, bool)> = names[0].difference(&names[1]).map(|r| (r, true)).collect();
        first.extend(names[1].difference(&names[0]).map(|r| (r, false)));
        first.extend(was.difference(&is).map(|r| (r, true)));
        first.extend(is.difference(&was).map(|r| (r, false)));
        let page = self.page(before, after).map(|(at, what)| (row(before, at), what));
        let told = |(row, lost): (&Row, bool)| {
            (row.0.clone(), format!("{} {}", row.1, if lost { "only before" } else { "only after" }))
        };
        let found = first.into_iter().map(told).chain(page).min()?;
        let ((path, line), what) = found;
        Some((format!("{path}:{line}"), what))
    }

    fn canon(&self, text: &str) -> String {
        text.replace(self.new, &self.plan.key)
    }

    /// What a run reports, how it decides and which colours it finds.
    fn rows(of: &Analysis, canon: impl Fn(&str) -> String) -> BTreeSet<Row> {
        let facts = &of.facts;
        // messages count columns
        let said =
            |text: &str| -> String { canon(text).chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect() };
        let own = |span: &Span| of.project_file(span.file);
        let mut out: BTreeSet<Row> =
            facts.diagnostics.iter().map(|d| (row(of, d.span), format!("`{}`", said(&d.message)))).collect();
        out.extend(facts.raised.iter().map(|r| (row(of, r.span), format!("`{}`", said(&r.text)))));
        out.extend(
            facts.conditionals.iter().filter(|c| own(&c.at)).map(|c| {
                (row(of, c.at), format!("`\\{}` takes its arm {:?}", canon(of.interner.name(c.name)), c.taken))
            }),
        );
        out.extend(facts.color_uses.iter().filter(|c| own(&c.span)).map(|c| {
            let known = if c.defined { "known" } else { "not known" };
            (row(of, c.span), format!("the color `{}` is {known}", canon(&c.name)))
        }));
        out
    }

    /// The pages' characters, their fonts and the pages' ends. A character may differ only where an edited name is
    /// printed.
    fn page(&self, before: &Analysis, after: &Analysis) -> Option<(Span, String)> {
        let (was, is) = (&before.facts.text, &after.facts.text);
        let [a, b] = [was, is].map(|t| t.chars.chars().collect::<Vec<char>>());
        let [key, new] = [&self.plan.key[..], self.new].map(|n| n.chars().collect::<Vec<char>>());
        let at = |i: usize| was.at.get(i).or(was.at.iter().next_back()).map_or(Span::default(), |s| s.span);
        let shown = |t: &[char], i: usize| t[i.min(t.len())..].iter().take(PART).collect::<String>();
        let edited = |span: Span| {
            let (path, at) = (before.file_name(span.file), Pos::of(span));
            // a control sequence starts one before its name
            let from = |e: &Edit| Pos::new(e.start.line, e.start.col.saturating_sub(1));
            self.edits.iter().any(|e| e.path == path && from(e) <= at && at < e.end)
        };
        let (mut i, mut j, mut printed) = (0, 0, false);
        while i < a.len() || j < b.len() {
            if i < a.len() && j < b.len() && a[i] == b[j] {
                (i, j) = (i + 1, j + 1);
                continue;
            }
            let back = (0..=key.len().min(i).min(j))
                .find(|&p| a[i - p..].starts_with(&key) && b[j - p..].starts_with(&new) && edited(at(i - p)));
            let Some(p) = back else {
                return Some((at(i), format!("the page reads `{}` and then `{}`", shown(&a, i), shown(&b, j))));
            };
            (i, j, printed) = (i - p + key.len(), j - p + new.len(), true);
        }
        let ends = |t: &crate::analysis::facts::Text| t.pages.iter().map(|p| (p.0, p.2)).collect::<Vec<_>>();
        if was.pages.len() != is.pages.len() || !printed && ends(was) != ends(is) {
            return Some((at(a.len()), "the pages end elsewhere".to_string()));
        }
        if printed {
            return None;
        }
        let state =
            |of: &Analysis, i: usize| format!("{:?}", of.font_states.get(usize::from(of.facts.text.at[i].font_state)));
        let mut same: BTreeSet<(u16, u16)> = BTreeSet::new();
        let other = (0..was.at.len().min(is.at.len())).find(|&i| {
            let pair = (was.at[i].font_state, is.at[i].font_state);
            !same.contains(&pair) && (state(before, i) != state(after, i) || !same.insert(pair))
        })?;
        Some((at(other), format!("`{}` is set in another font", shown(&a, other))))
    }
}

/// Characters of the page a refusal shows.
const PART: usize = 20;

fn row(analysis: &Analysis, span: Span) -> (String, u32) {
    (analysis.short_name(span.file).to_string(), span.line)
}
