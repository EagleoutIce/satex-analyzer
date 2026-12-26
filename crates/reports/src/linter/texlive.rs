//! `texlive-compat`: what the document uses that some TeX Live release in the
//! configured range lacks. Answers come from the version database ([`crate::tlver`]),
//! never from a table here. Each release answers yes, no or unknown. Only a definite
//! no warns, and unknown is one info, never "ok".

use crate::analysis::facts::{Expansion, Load, MeaningKind};
use crate::analysis::machine::Analysis;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::{Catcode, CatcodeTable, FileId, Span, Sym};
use crate::linter::bibdb::file_name as base;
use crate::linter::fix::{Edits, Pos, Scan, Sources};
use crate::project::config::Profile;
use crate::tlver::{Avail, Presence, TlDb, VerSet};
use std::collections::HashSet;

/// One use the document makes, and each database release's answer for it.
pub struct Row {
    /// `\NewDocumentCommand`, `\usepackage{p}`, `\usepackage[o]{p}`, `\usepackage{p}[date]`.
    pub what: String,
    pub span: Span,
    pub cells: Vec<Avail>,
    /// Held by the format: its releases are named with their kernel date.
    pub kernel: bool,
}

/// The releases `settings.texlive` asks for, `None` when the rule is off.
pub fn selected(analysis: &Analysis, db: &dyn TlDb) -> Result<Option<VerSet>, String> {
    Ok(analysis.settings.texlive.wanted()?.map(|(min, max, list)| db.select(min, max, list)))
}

/// Every use the document's own files make that the database can speak to, in source order.
pub fn rows(analysis: &Analysis, db: &dyn TlDb) -> Vec<Row> {
    let n = db.versions().len();
    let cells = |f: &dyn Fn(usize) -> Avail| (0..n).map(f).collect::<Vec<_>>();
    let mut rows = Vec::new();
    let sources = Sources::default();
    let edits = Edits { analysis, sources: &sources };
    // the document made to load a package alone is none of the author's: its loads and calls are no uses
    let made = |f: usize| analysis.files[f].path == crate::analysis::machine::ALONE;
    let own: Vec<bool> = (0..analysis.files.len()).map(|f| analysis.project_file(f as FileId) && !made(f)).collect();
    let own = |s: Span| own.get(usize::from(s.file)).copied().unwrap_or(false);
    let read: HashSet<&str> = analysis.files.iter().map(|f| base(&f.path)).collect();
    let engine = analysis.plugins.engine.as_str();
    // a probe loads a package without options: what the document's options make it define or load, no
    // release's database saw, so no absence through those files is certain (`xcolor[table]`'s `\rowcolors`).
    // A load the format's hooks make after such a package may be one it registered there.
    let loaded: HashSet<FileId> = analysis.facts.loads.iter().filter_map(|l| l.file).collect();
    let (mut optioned, mut direct): (HashSet<&str>, HashSet<&str>) = (HashSet::new(), HashSet::new());
    for l in analysis.facts.loads.iter().filter(|l| l.kind.is_package()) {
        let parent = analysis.files.get(usize::from(l.span.file)).map(|f| base(&f.path));
        let by_format = !loaded.contains(&l.span.file) && !own(l.span) && !optioned.is_empty();
        let path = l.file.and_then(|f| analysis.files.get(usize::from(f))).map(|f| base(&f.path));
        if let Some(path) =
            path.filter(|_| !l.options.is_empty() || by_format || parent.is_some_and(|p| optioned.contains(p)))
        {
            optioned.insert(path);
            if !l.options.is_empty() {
                direct.insert(path);
            }
        }
    }
    // a name's answers: the run's engine and the files the run read provide it; one file's facts are one answer
    let answer = |cs: &str| {
        let mut reached: Vec<(&str, Presence)> = Vec::new();
        for f in db.name(cs) {
            let file = f.provider.file.as_str();
            let ours = match file.strip_prefix(crate::tlver::extract::ENGINES) {
                Some(e) => e == engine,
                None => read.contains(base(file)),
            };
            match reached.iter_mut().find(|(b, _)| *b == base(file)) {
                _ if !ours => {}
                Some((_, p)) => (p.present, p.known) = (p.present.or(f.presence.present), p.known.or(f.presence.known)),
                None => reached.push((base(file), f.presence)),
            }
        }
        // options explain no absence of a name the optionless probe of a file the document gives options saw
        // it define (biblatex's `\AtNextRefsection`); they do of one a file an option loads defines (`\rowcolors`)
        let plain = reached.iter().any(|(b, p)| direct.contains(b) && p.present.0 != 0);
        let open = !plain && reached.iter().any(|(b, _)| optioned.contains(b));
        // a release that ships a file but has no name of it recorded ran it to no effect: not absent there
        let silent: Vec<(Presence, crate::tlver::VerSet)> =
            reached.iter().filter_map(|(b, _)| Some((db.package(b)?.presence, db.defining(b)?))).collect();
        let blind = |i: usize| silent.iter().any(|(p, named)| p.at(i) == Avail::Yes && !named.has(i));
        let at = |i: usize| match reached
            .iter()
            .map(|(_, p)| p.at(i))
            .fold(if reached.is_empty() { Avail::Unknown } else { Avail::No }, either)
        {
            Avail::No if open || blind(i) => Avail::Unknown,
            other => other,
        };
        cells(&at)
    };
    // only a load the document's text names is its requirement: none the kernel or a package makes
    // (`epstopdf-base` from latex.ltx, `latex-lab-testphase-latest` from `\DocumentMetadata`)
    let named = |l: &&Load| {
        let stem = |n: &str| n.strip_suffix(".sty").or_else(|| n.strip_suffix(".cls")).unwrap_or(n).to_string();
        edits.text(l.span.file).is_none()
            || edits.load_request(l.span).is_some_and(|(_, names)| names.iter().any(|n| stem(n) == l.name))
    };
    for load in analysis
        .facts
        .loads
        .iter()
        .filter(|l| l.kind.is_package() && l.depth == 0 && l.by.is_none() && own(l.span))
        .filter(named)
    {
        let ext = if load.kind == LoadKind::Class { "cls" } else { "sty" };
        let file = format!("{}.{ext}", load.name);
        let fact = db.package(&file);
        let has = |i| fact.map_or(Avail::Unknown, |f| f.presence.at(i));
        let head = if ext == "cls" { "documentclass" } else { "usepackage" };
        let row = |what, cells, rows: &mut Vec<Row>| rows.push(Row { what, span: load.span, cells, kernel: false });
        row(format!("\\{head}{{{}}}", load.name), cells(&has), &mut rows);
        let required = load.required.clone().or_else(|| edits.load_date(load.span));
        // `[=name]` rolls back to a release the file declares, `[=date]` to whatever it has: only a warning
        let rollback = required.as_deref().and_then(|r| r.strip_prefix('=')).map(str::trim);
        if let (Some(name), Some(_)) = (rollback.filter(|r| !r.starts_with(|c: char| c.is_ascii_digit())), fact) {
            let known = db.release(&file, name);
            row(format!("\\{head}{{{}}}[={name}]", load.name), cells(&|i| both(has(i), known.at(i))), &mut rows);
        }
        if let (Some(date), Some(fact), None) = (&required, fact, rollback) {
            let at = |i: usize| {
                let year = db.versions()[i].year;
                let ident = fact.idents.iter().filter(|(from, ..)| *from <= year).max_by_key(|(from, ..)| *from);
                let fresh = |d: &str| match d.is_empty() {
                    true => Avail::Unknown,
                    false if digits(d) >= digits(date) => Avail::Yes,
                    false => Avail::No,
                };
                both(has(i), ident.map_or(Avail::Unknown, |(_, d, _)| fresh(d)))
            };
            row(format!("\\{head}{{{}}}[{date}]", load.name), cells(&at), &mut rows);
        }
        let mut records = None;
        for option in &load.options {
            let (key, value) = split_key(option);
            let known = db.option(&file, key);
            if known.present.0 != 0 {
                row(format!("\\{head}[{key}]{{{}}}", load.name), cells(&|i| both(has(i), known.at(i))), &mut rows);
                continue;
            }
            // an option no release declares is a key of the package's option families (biblatex's
            // `pluralothers`), or one the database cannot see (`\DeclareOption*`)
            let what = |k: &str| format!("\\{head}[{k}]{{{}}}", load.name);
            let records = records.get_or_insert_with(|| crate::queries::query::option_records(analysis, &load.name));
            let mut keys = key_rows(analysis, records, &what, key, value, true, true);
            keys.retain(|k| k.heard(db));
            // the option is asked even where nothing is known of it: no row would read as fine. Where the
            // package is missing is the package row's finding, not the option's too.
            if keys.is_empty() {
                row(what(key), cells(&|_| Avail::Unknown), &mut rows);
            }
            for key in keys {
                let cells = key.cells(&answer);
                row(key.what, cells.into_iter().enumerate().map(|(i, a)| both(has(i), a)).collect(), &mut rows);
            }
        }
    }
    // per name: 0 never defined in the run (the format's), 1 by a package, 2 by the document
    let mut defined = vec![0u8; analysis.interner.len()];
    for def in analysis.facts.defs.iter() {
        let at = &mut defined[def.name.0 as usize];
        *at = (*at).max(1 + u8::from(own(def.span)));
    }
    let guarded = guards(analysis, &edits, &own);
    // a use is a control sequence the document's text spells there: no letter of a verbatim body, no name
    // package code builds (`\T1/cmr/m/n/10`, `\^^Badjust`) at a document position
    let spelled = |u: &Expansion| {
        let name = analysis.interner.name(u.name);
        // the text itself, whatever catcodes read it (`\ExplSyntaxOn` makes `_` and `:` letters)
        match edits.text(u.span.file) {
            Some((_, text)) => text.offset(Pos::of(u.span)).is_some_and(|at| {
                let rest = text.body()[at..].strip_prefix('\\').and_then(|r| r.strip_prefix(name));
                // the whole name: `\sec` does not stand at `\section`
                rest.is_some_and(|r| !(name.ends_with(char::is_alphabetic) && r.starts_with(char::is_alphabetic)))
            }),
            // a text no file holds (a test's string) cannot be read again: every use stands
            None => true,
        }
    };
    // the commands some use gives `*` or `[…]`
    let optional: HashSet<Sym> = analysis
        .facts
        .expansions
        .iter()
        .filter(|u| own(u.span))
        .filter(|u| {
            let Some((_, text)) = edits.text(u.span.file) else { return false };
            let name = analysis.interner.name(u.name);
            let after = text.offset(Pos::of(u.span)).and_then(|at| text.body()[at..].strip_prefix('\\'));
            after.and_then(|r| r.strip_prefix(name)).is_some_and(|r| r.trim_start().starts_with(['*', '[']))
        })
        .map(|u| u.name)
        .collect();
    let private = analysis.settings.texlive.private;
    let mut seen = HashSet::new();
    let mut once = HashSet::new();
    let mut families = std::collections::HashMap::new();
    for use_ in analysis.facts.expansions.iter() {
        // a meaning the run could not settle is no evidence either way; one undefined in every run is this
        // release's "no", asked of the others where some release had it (`\pgfversiondatetime`, gone in 2022)
        let gone = use_.meaning == MeaningKind::Undefined;
        let settled = !use_.meaning.undefined() && use_.meaning != MeaningKind::Unknown;
        if !own(use_.span) || !(settled || gone) || defined[use_.name.0 as usize] == 2 {
            continue;
        }
        // a control symbol TeX itself has (`\ `, `\/`) is in every release, and no file of one defines it
        let symbol = analysis.interner.name(use_.name);
        if use_.meaning == MeaningKind::Primitive
            && symbol.chars().count() == 1
            && !symbol.starts_with(char::is_alphabetic)
        {
            continue;
        }
        if guarded.iter().any(|g| g.holds(use_.span)) || !spelled(use_) {
            continue;
        }
        let (env, keys) = call_keys(analysis, &edits, use_, &mut families);
        // an environment is a use as its command is: `\begin{NiceTabular}` asks for `\NiceTabular`
        let theirs = |e: &String| analysis.interner.lookup(e).is_some_and(|s| defined[s.0 as usize] != 2);
        if let Some(env) = env.filter(theirs).filter(|e| once.insert(e.clone())) {
            rows.push(Row { cells: answer(&env), what: format!("\\begin{{{env}}}"), span: use_.span, kernel: false });
        }
        for key in keys.into_iter().filter(|k| k.heard(db) && once.insert(k.what.clone())) {
            rows.push(Row { cells: key.cells(&answer), what: key.what, span: use_.span, kernel: false });
        }
        let cs = analysis.interner.cs(use_.name);
        let hidden = !private && (cs.contains('@') || cs.contains("__"));
        if hidden || !seen.insert(use_.name) {
            continue;
        }
        // a name the run never defined is the format's, but a primitive is its engine's
        let kernel = defined[use_.name.0 as usize] == 0 && use_.meaning != MeaningKind::Primitive;
        let mut cells = answer(&cs);
        // A release without the helper this run's document command keeps its body in (ltcmd's `\x code`)
        // defined the command another way: which `*` and `[…]` it took there is not known.
        let code = format!("{} code", analysis.interner.name(use_.name));
        if optional.contains(&use_.name) && analysis.interner.lookup(&code).is_some_and(|s| analysis.env.is_defined(s))
        {
            for (cell, helper) in cells.iter_mut().zip(answer(&format!("\\{code}"))) {
                if *cell == Avail::Yes && helper == Avail::No {
                    *cell = Avail::Unknown;
                }
            }
        }
        // the undefined-name rules speak for a name no read file of any release had
        if !gone || cells.iter().any(|c| *c != Avail::Unknown) {
            rows.push(Row { cells, what: cs, span: use_.span, kernel });
        }
    }
    if matches!(analysis.settings.profile, Some(Profile::Package | Profile::Class)) {
        let unrun = Unrun { analysis, edits: &edits, own: &own, defined: &defined, seen: &seen, guarded: &guarded };
        rows.extend(unrun.rows(&answer, &mut once));
    }
    rows
}

/// The names a package's or class's own text spells that no run executed: a body runs only when a
/// document calls it, so `\IfBlankTF` in a command would pass unasked. Reported only where one release
/// has the name and another lacks it, so a name of the package's own making stays quiet.
pub struct Unrun<'a> {
    analysis: &'a Analysis,
    edits: &'a Edits<'a>,
    own: &'a dyn Fn(Span) -> bool,
    defined: &'a [u8],
    seen: &'a HashSet<Sym>,
    guarded: &'a [Guard],
}

impl Unrun<'_> {
    pub fn rows(&self, answer: &dyn Fn(&str) -> Vec<Avail>, once: &mut HashSet<String>) -> Vec<Row> {
        let a = self.analysis;
        let private = a.settings.texlive.private;
        let mut rows = Vec::new();
        for (f, file) in a.files.iter().enumerate() {
            let f = f as FileId;
            let ours = (self.own)(Span { file: f, line: 1, col: 1 });
            let Some((_, text)) = self
                .edits
                .text(f)
                .filter(|_| ours && Profile::of_name(Some(std::path::Path::new(&file.path))).is_some())
            else {
                continue;
            };
            let mut cats = CatcodeTable::latex();
            cats.set('@', Catcode::Letter);
            if ["\\ExplSyntaxOn", "\\ProvidesExpl"].iter().any(|s| text.body().contains(s)) {
                cats.set('_', Catcode::Letter);
                cats.set(':', Catcode::Letter);
            }
            let Some(mut scan) = Scan::at(&text, Pos::new(1, 1), cats) else { continue };
            while let Some(lexeme) = scan.advance() {
                let Some(name) = scan.name(&lexeme) else { continue };
                let sym = a.interner.lookup(name).map(|s| (s, self.defined.get(s.0 as usize).copied().unwrap_or(0)));
                let span = Span { file: f, line: lexeme.start.line, col: lexeme.start.col };
                let ran = sym.is_some_and(|(s, d)| d == 2 || self.seen.contains(&s));
                let cs = format!("\\{name}");
                if ran
                    || !private && (cs.contains('@') || cs.contains("__"))
                    || self.guarded.iter().any(|g| g.holds(span))
                {
                    continue;
                }
                let cells = answer(&cs);
                if cells.contains(&Avail::No) && cells.contains(&Avail::Yes) && once.insert(cs.clone()) {
                    let kernel = sym.is_none_or(|(_, d)| d == 0);
                    rows.push(Row { cells, what: cs, span, kernel });
                }
            }
        }
        rows
    }
}

/// The keys a family stores, by the command or environment whose argument it reads ([`query::options`]).
pub type Families = std::collections::HashMap<String, Vec<crate::queries::query::Record>>;

/// What the document's text gives the call at `use_`: the environment a `\begin{env}` opens, when the run
/// defined it, and the keys of its key list (`\includegraphics[alt=…]`, `\begin{tcolorbox}[…]`, `\tcbset{…}`).
/// Each key with its row's text, the macro storing it in this run, and whether a release without it stops
/// (no `.unknown` handler takes it).
pub fn call_keys(
    analysis: &Analysis,
    edits: &Edits,
    use_: &Expansion,
    families: &mut Families,
) -> (Option<String>, Vec<KeyRow>) {
    use crate::queries::query;
    let Some((_, text, mut scan, cs)) = edits.command(use_.span) else { return (None, Vec::new()) };
    let name = scan.name(&cs).unwrap_or_default().to_string();
    let (owner, head) = match name.as_str() {
        "begin" => match scan.group().and_then(|g| text.slice(g.inner_start, g.inner_end)) {
            Some(env) => (env.trim().to_string(), format!("\\begin{{{}}}", env.trim())),
            None => return (None, Vec::new()),
        },
        _ => (name.clone(), format!("\\{name}")),
    };
    let env = (name == "begin" && analysis.interner.lookup(&owner).is_some_and(|s| analysis.env.is_defined(s)))
        .then(|| owner.clone());
    // the optional argument, else the first braced one (`\tcbset{…}`)
    let list = scan.optional().or_else(|| scan.group()).and_then(|g| text.slice(g.inner_start, g.inner_end));
    let items = list.map(crate::engine::tex::comma_split).unwrap_or_default();
    // the keys are asked of a probe run of the command, which costs what a call of it does: only for an
    // argument that reads as a key list, not for a tree or a formula (`\xytree{a & \b}`)
    if !items.iter().any(|item| is_key(split_key(item).0)) {
        return (env, Vec::new());
    }
    let records = families.entry(owner.clone()).or_insert_with(|| query::options(analysis, &owner));
    let field = |r: &query::Record, f: &str| r.get(f).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    if !records.iter().any(|r| !field(r, "name").is_empty()) {
        return (env, Vec::new());
    }
    let mut out = Vec::new();
    // a pgf family's `.unknown` handler may take a key a release lacks: then no stop is certain
    let mut pgf: Vec<String> = records.iter().map(|r| field(r, "family")).filter(|f| f.starts_with('/')).collect();
    pgf.sort();
    pgf.dedup();
    let stops = items.is_empty()
        || !pgf.iter().any(|family| !query::pgfkeys(analysis, Some(&format!("{family}/.unknown"))).is_empty());
    for item in items {
        let (key, value) = split_key(&item);
        out.extend(key_rows(analysis, records, &|k| format!("{head}[{k}]"), key, value, stops, false));
    }
    (env, out)
}

/// Whether `key` can name a key: what is built by TeX code is none the database holds.
fn is_key(key: &str) -> bool {
    !key.is_empty() && !key.contains(['\\', '{', '}', '#'])
}

/// `key=value` as its key and value, both trimmed.
pub fn split_key(item: &str) -> (&str, Option<&str>) {
    match item.split_once('=') {
        Some((k, v)) => (k.trim(), Some(v.trim())),
        None => (item.trim(), None),
    }
}

/// A key or a key's value the document gives, and the macros any of which makes it exist in a release.
pub struct KeyRow {
    what: String,
    names: Vec<String>,
    /// Whether a release without them stops (no handler takes what it lacks).
    stops: bool,
    /// Whether the names are guessed: from a sibling key (a key this run lacks), or from a value (enumitem's
    /// `series=a` builds a name the document's own run defines). One no release's file defines is no
    /// evidence, so the row is dropped rather than unknown everywhere (`xcolor[usenames]`).
    guessed: bool,
}

impl KeyRow {
    pub fn heard(&self, db: &dyn TlDb) -> bool {
        !self.guessed || self.names.iter().any(|n| !db.name(n).is_empty())
    }

    pub fn cells(&self, answer: &dyn Fn(&str) -> Vec<Avail>) -> Vec<Avail> {
        let answers: Vec<Vec<Avail>> = self.names.iter().map(|n| answer(n)).collect();
        let n = answers.first().map_or(0, Vec::len);
        let cell = |i: usize| answers.iter().map(|a| a[i]).reduce(either).unwrap_or(Avail::Unknown);
        (0..n).map(cell).map(|a| if a == Avail::No && !self.stops { Avail::Unknown } else { a }).collect()
    }
}

/// The rows of `key` (with `value`) in the key list `head` reads, by the family `records` of this run.
/// A key the run defines is its storing macro. One it lacks is named as each family stores its keys,
/// read off a sibling (`\pgfk@/tcb/colframe/.@cmd` makes `/tcb/alt` `\pgfk@/tcb/alt/.@cmd`): a release
/// that had it says so, where this run's kernel or package dropped it (fancyvrb's `file_ext`). A value is
/// the macro the key's code builds from `#1` (`\ifcsdef{blx@opt@uniquename@#1}`, pgfplots' `compat`):
/// one the run defined; its absence stops only where the code tests for it (a conditional's argument).
pub fn key_rows(
    analysis: &Analysis,
    records: &[crate::queries::query::Record],
    what: &dyn Fn(&str) -> String,
    key: &str,
    value: Option<&str>,
    stops: bool,
    listed: bool,
) -> Vec<KeyRow> {
    fn field<'a>(r: &'a crate::queries::query::Record, f: &str) -> &'a str {
        r.get(f).and_then(|v| v.as_str()).unwrap_or_default()
    }
    // the key as its family's records spell it: a full pgf path, or relative to the family
    fn relative(r: &crate::queries::query::Record) -> &str {
        let (full, family) = (field(r, "key"), field(r, "family"));
        full.strip_prefix(family).map_or(full, |k| k.trim_start_matches('/'))
    }
    let named: Vec<&crate::queries::query::Record> = records.iter().filter(|r| !field(r, "name").is_empty()).collect();
    if !is_key(key) || named.is_empty() {
        return Vec::new();
    }
    let own: Vec<&&crate::queries::query::Record> =
        named.iter().filter(|r| field(r, "key") == key || relative(r) == key).collect();
    let mut out = Vec::new();
    // a key the run lacks counts only in a list that is surely one of keys: given a value, or a load's options
    if own.is_empty() && (value.is_some() || listed) {
        // one name per family, as a sibling of it is stored
        let mut names: Vec<String> = Vec::new();
        for r in &named {
            let (name, rel) = (field(r, "name"), relative(r));
            // the key's place in its macro's name: whole, after a separator, before one or the end
            let whole = |at: &usize| {
                name[..*at].ends_with(['/', '@', ':', ' '])
                    && name[at + rel.len()..].chars().next().is_none_or(|c| c == '/')
            };
            let Some(at) = name.rmatch_indices(rel).map(|(at, _)| at).find(whole).filter(|_| !rel.is_empty()) else {
                continue;
            };
            let built = format!("{}{key}{}", &name[..at], &name[at + rel.len()..]);
            if !names.contains(&built) {
                names.push(built);
            }
        }
        if !names.is_empty() {
            out.push(KeyRow { what: what(key), names, stops, guessed: true });
        }
        return out;
    }
    if own.is_empty() {
        return out;
    }
    let names = own.iter().map(|r| field(r, "name").to_string()).collect();
    out.push(KeyRow { what: what(key), names, stops, guessed: false });
    let Some(value) = value.filter(|v| !v.is_empty() && !v.contains(['\\', '{', '}', '#', ' ', ','])) else {
        return out;
    };
    let (mut names, mut tested) = (Vec::new(), false);
    for r in &own {
        let code = field(r, "value");
        for (at, _) in code.match_indices("#1") {
            let part = |c: char| !matches!(c, '{' | '}' | '\\' | '#') && !c.is_whitespace();
            let left: String =
                code[..at].chars().rev().take_while(|&c| part(c)).collect::<Vec<_>>().into_iter().rev().collect();
            let right: String = code[at + 2..].chars().take_while(|&c| part(c)).collect();
            if left.is_empty() && right.is_empty() {
                continue;
            }
            let built = format!("{left}{value}{right}");
            // the run's names holding it (`pgfk@` before a pgf path)
            let found =
                analysis.facts.defs.iter().map(|d| analysis.interner.name(d.name)).find(|n| n.ends_with(&built));
            let Some(found) = found else { continue };
            let before = code[..at - left.len()].trim_end();
            let test = before.strip_suffix('{').unwrap_or(before).trim_end();
            let opener = test.rsplit('\\').next().unwrap_or_default();
            tested |= opener
                .chars()
                .take_while(|c| c.is_alphabetic() || *c == '@' || *c == '_')
                .collect::<String>()
                .contains("if");
            let cs = format!("\\{found}");
            if !names.contains(&cs) {
                names.push(cs);
            }
        }
    }
    if !names.is_empty() {
        out.push(KeyRow { what: what(&format!("{key}={value}")), names, stops: stops && tested, guessed: true });
    }
    out
}

/// Present only if the package and what it is asked for are.
pub fn both(a: Avail, b: Avail) -> Avail {
    match (a, b) {
        (Avail::No, _) | (_, Avail::No) => Avail::No,
        (Avail::Yes, Avail::Yes) => Avail::Yes,
        _ => Avail::Unknown,
    }
}

/// Present if one provider has it.
pub fn either(a: Avail, b: Avail) -> Avail {
    match (a, b) {
        (Avail::Yes, _) | (_, Avail::Yes) => Avail::Yes,
        (Avail::No, Avail::No) => Avail::No,
        _ => Avail::Unknown,
    }
}

/// A date's digits: `2022-01-01` and `2022/01/01` alike.
pub fn digits(date: &str) -> String {
    date.chars().filter(char::is_ascii_digit).collect()
}

/// The braced arguments of a document call to the format's version test: the document picks their code per release.
pub struct Guard {
    file: crate::engine::tex::FileId,
    from: Pos,
    to: Pos,
}

impl Guard {
    pub fn holds(&self, s: Span) -> bool {
        s.file == self.file && (self.from..self.to).contains(&Pos::of(s))
    }
}

pub fn guards(analysis: &Analysis, edits: &Edits, own: &dyn Fn(Span) -> bool) -> Vec<Guard> {
    // `\@ifl@t@r` is the one date test every `\IfFormatAtLeastTF` and `\@ifpackagelater` runs
    let Some(test) = analysis.interner.lookup("@ifl@t@r") else { return Vec::new() };
    // every name whose text reaches the test: callers added pass by pass, a few passes deep
    let mut tests = vec![false; analysis.interner.len()];
    tests[test.0 as usize] = true;
    let mut grew = true;
    while grew {
        grew = false;
        for (from, to) in analysis.calls.edges() {
            if tests[to.0 as usize] && !tests[from.0 as usize] {
                (tests[from.0 as usize], grew) = (true, true);
            }
        }
    }
    let mut out = Vec::new();
    for e in analysis.facts.expansions.iter().filter(|e| own(e.span) && tests[e.name.0 as usize]) {
        let Some((_, text)) = edits.text(e.span.file) else { continue };
        let Some(mut scan) = Scan::at(&text, Pos::of(e.span), CatcodeTable::latex()) else { continue };
        scan.advance();
        let groups: Vec<_> = std::iter::from_fn(|| scan.group()).take(4).collect();
        if let (Some(first), Some(last)) = (groups.first(), groups.last()) {
            out.push(Guard { file: e.span.file, from: first.start, to: last.end });
        }
    }
    out
}

/// Runs the packages and classes the document loaded from this installation that no database
/// layer has run yet ([`crate::tlver::extract::on_demand`]), so their cells are computed, not
/// unknown. Only `satex query compat` does this: a lint never runs anything.
pub fn complete(analysis: &Analysis) -> Result<(), String> {
    let settings = &analysis.settings;
    let Some(cache) = crate::caches::format::cache_dir(settings) else {
        return Ok(());
    };
    // each loaded file's installation: the folder above it holding `tlpkg/texlive.tlpdb`
    let mut wanted: std::collections::BTreeMap<std::path::PathBuf, Vec<String>> = Default::default();
    for path in analysis.facts.loads.iter().filter(|l| l.kind.is_package()).filter_map(|l| l.path.as_deref()) {
        let path = std::path::Path::new(path);
        if let Some(root) = path.ancestors().find(|a| crate::project::overlay::is_file(&a.join("tlpkg/texlive.tlpdb")))
        {
            wanted.entry(root.to_path_buf()).or_default().push(base(&path.to_string_lossy()).to_string());
        }
    }
    for (root, mut files) in wanted {
        files.sort();
        files.dedup();
        crate::tlver::extract::on_demand(&cache, &root, &files).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The version database under the satex cache, `None` without one.
pub fn open(settings: &crate::project::config::Config) -> Option<Box<dyn TlDb>> {
    let dir = crate::caches::format::cache_dir(settings)?;
    crate::tlver::load(&dir).ok()
}
/// Per row, the releases older than the LaTeX date a file it rests on requires (`\NeedsTeXFormat{LaTeX2e}[date]`):
/// the one writing the use, and the one a load asks for. What is missing there is not claimed.
pub fn unclaimed(analysis: &Analysis, db: &dyn TlDb, rows: &[Row]) -> Vec<VerSet> {
    let sources = Sources::default();
    let edits = Edits { analysis, sources: &sources };
    let mut dates: std::collections::HashMap<FileId, String> = Default::default();
    let mut date = |f: FileId| {
        dates
            .entry(f)
            .or_insert_with(|| {
                let Some((_, text)) = edits.text(f) else { return String::new() };
                text.body().lines().map(crate::engine::tex::uncommented).find_map(needed_date).unwrap_or_default()
            })
            .clone()
    };
    rows.iter()
        .map(|row| {
            let loaded = analysis.facts.loads.iter().filter(|l| l.span == row.span && row.what.contains(&l.name));
            let need = std::iter::once(row.span.file).chain(loaded.filter_map(|l| l.file)).map(&mut date).max();
            let need = need.unwrap_or_default();
            let older = db.versions().iter().enumerate().filter(|(_, v)| digits(&v.kernel_date) < need);
            VerSet::of(older.map(|(i, _)| i))
        })
        .collect()
}

/// The digits of the date `line` requires of the LaTeX format.
fn needed_date(line: &str) -> Option<String> {
    let rest = line.split_once("\\NeedsTeXFormat")?.1.trim_start().strip_prefix("{LaTeX2e}")?;
    let date = rest.trim_start().strip_prefix('[')?.split_once(']')?.0;
    Some(digits(date))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each call was probed for its key families, whatever its argument: a tree drawn by `\xytree{…}`
    /// cost a probe of minutes that no key row came from.
    #[test]
    fn a_call_is_probed_for_keys_only_where_its_argument_reads_as_a_key_list() {
        let dir = std::env::temp_dir().join(format!("satex-call-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("doc.tex");
        let source = "\\def\\tree#1{}\n\\def\\set#1{}\n\\tree{a & \\b}\n\\set{draft}\n";
        std::fs::write(&path, source).unwrap();
        let analysis = crate::analysis::machine::Machine::analyze(source, Some(&path), &Default::default());
        let sources = Sources::default();
        let edits = Edits { analysis: &analysis, sources: &sources };
        let mut families = Families::default();
        for use_ in analysis.facts.expansions.iter() {
            call_keys(&analysis, &edits, use_, &mut families);
        }
        assert_eq!(families.keys().collect::<Vec<_>>(), ["set"]);
        std::fs::remove_dir_all(dir).ok();
    }
}
