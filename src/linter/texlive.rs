//! `texlive-compat`: what the document uses that some TeX Live release in the
//! configured range lacks. Answers come from the version database ([`crate::tlver`]),
//! never from a table here. Each release answers yes, no or unknown. Only a definite
//! no warns, and unknown is one info, never "ok".

use std::collections::HashSet;

use super::{Category, Ref, Report, Rule, Severity, Source};
use crate::analysis::facts::{Expansion, Load, MeaningKind};
use crate::analysis::machine::Analysis;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::{Catcode, CatcodeTable, FileId, Span, Sym};
use crate::linter::bibdb::file_name as base;
use crate::linter::fix::{Edits, Pos, Scan, Sources};
use crate::project::config::Profile;
use crate::tlver::{Avail, Presence, TlDb, VerSet};

pub static RULES: &[Rule] = &[
    Rule {
        code: "texlive-compat",
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "not in every TeX Live release supported",
        explanation: "\
The document uses a command, environment, key, package, option, package date
or rollback that a TeX Live release in the supported range does not have:
`\\NewDocumentCommand` needs
`xparse` before the LaTeX kernel of 2020-10-01, and `\\usepackage{p}[2022/01/01]`
fails with every release that ships an older `p`.  The range is
`texlive: {min: 2020, max: latest}` or `texlive: {years: [2019, 2025]}` in
`satex.yaml`, or `lint --texlive 2020..`. Without one the rule is off.
`satex query compat` prints the whole table.

The answers come from the TeX Live version database (`satex cache tlver`), which
records what each release's files define.  A release the database cannot
answer for is reported once as unverified, never as fine.  The rule skips
what the document defines itself, names its text does not spell (a listing's
letters, font names), loads the kernel makes for it, and what it uses under a
version test such as
`\\IfFormatAtLeastTF`, which picks the code for each release itself.  Of a
package or class it also asks the names its text spells in code the run did
not execute, such as the body of a command no one calls, and reports those
only where one release has the name and another lacks it.  Without a
database, or without data for a release asked for, it says so.  It
checks the files the run read: a release that loads a command through other
files than this one is outside its view.

Fix by loading the package that provides the command in the older releases,
guarding the use with `\\IfFormatAtLeastTF`, or raising `texlive.min`.",
        references: &[Ref { source: Source::LatexNews, at: "issues 31–42" }],
        fixes: &[],
        engines: &[],
        run: compat,
    },
    Rule {
        code: "texlive-name-clash",
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "a name other TeX Live packages define too",
        explanation: "\
The package or class under analysis defines a name that other files of TeX
Live define as well, so a document loading both gets only one of the two
meanings.  It is an error when one side refuses a defined name: the second
`\\newcommand\\openbox` stops with `Command \\openbox already defined`.  It is a
warning when both overwrite or keep (`\\def`, `\\providecommand`): the file
loaded last wins, silently.  The finding names the files most often loaded
first.  Only names the package makes on its own path, new to the run, count.

The answers come from the TeX Live version database (`satex cache tlver`), over the
releases `texlive` selects, else over all it holds.  Without a database the
rule says so once.  A release whose extraction did not settle every file is
named: a file the database lacks may define the name too.

Fix by renaming the command with a prefix of the package, or by defining it
only where the other package is absent.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: clash,
    },
];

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
        let at = |i: usize| match reached
            .iter()
            .map(|(_, p)| p.at(i))
            .fold(if reached.is_empty() { Avail::Unknown } else { Avail::No }, either)
        {
            Avail::No if open => Avail::Unknown,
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
            for key in key_rows(analysis, records, &what, key, value, true, true).into_iter().filter(|k| k.heard(db)) {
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
        let cells = answer(&cs);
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
struct Unrun<'a> {
    analysis: &'a Analysis,
    edits: &'a Edits<'a>,
    own: &'a dyn Fn(Span) -> bool,
    defined: &'a [u8],
    seen: &'a HashSet<Sym>,
    guarded: &'a [Guard],
}

impl Unrun<'_> {
    fn rows(&self, answer: &dyn Fn(&str) -> Vec<Avail>, once: &mut HashSet<String>) -> Vec<Row> {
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
type Families = std::collections::HashMap<String, Vec<crate::queries::query::Record>>;

/// What the document's text gives the call at `use_`: the environment a `\begin{env}` opens, when the run
/// defined it, and the keys of its key list (`\includegraphics[alt=…]`, `\begin{tcolorbox}[…]`, `\tcbset{…}`).
/// Each key with its row's text, the macro storing it in this run, and whether a release without it stops
/// (no `.unknown` handler takes it).
fn call_keys(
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
    let records = families.entry(owner.clone()).or_insert_with(|| query::options(analysis, &owner));
    let field = |r: &query::Record, f: &str| r.get(f).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    // the optional argument, else the first braced one (`\tcbset{…}`)
    let list = match records.iter().any(|r| !field(r, "name").is_empty()) {
        true => scan.optional().or_else(|| scan.group()).and_then(|g| text.slice(g.inner_start, g.inner_end)),
        false => None,
    };
    let mut out = Vec::new();
    let items = list.map(crate::engine::tex::comma_split).unwrap_or_default();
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

/// `key=value` as its key and value, both trimmed.
fn split_key(item: &str) -> (&str, Option<&str>) {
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
    fn heard(&self, db: &dyn TlDb) -> bool {
        !self.guessed || self.names.iter().any(|n| !db.name(n).is_empty())
    }

    fn cells(&self, answer: &dyn Fn(&str) -> Vec<Avail>) -> Vec<Avail> {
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
fn key_rows(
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
    if key.is_empty() || named.is_empty() || key.contains(['\\', '{', '}', '#']) {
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
fn both(a: Avail, b: Avail) -> Avail {
    match (a, b) {
        (Avail::No, _) | (_, Avail::No) => Avail::No,
        (Avail::Yes, Avail::Yes) => Avail::Yes,
        _ => Avail::Unknown,
    }
}

/// Present if one provider has it.
fn either(a: Avail, b: Avail) -> Avail {
    match (a, b) {
        (Avail::Yes, _) | (_, Avail::Yes) => Avail::Yes,
        (Avail::No, Avail::No) => Avail::No,
        _ => Avail::Unknown,
    }
}

/// A date's digits: `2022-01-01` and `2022/01/01` alike.
fn digits(date: &str) -> String {
    date.chars().filter(char::is_ascii_digit).collect()
}

/// The braced arguments of a document call to the format's version test: the document picks their code per release.
struct Guard {
    file: crate::engine::tex::FileId,
    from: Pos,
    to: Pos,
}

impl Guard {
    fn holds(&self, s: Span) -> bool {
        s.file == self.file && (self.from..self.to).contains(&Pos::of(s))
    }
}

fn guards(analysis: &Analysis, edits: &Edits, own: &dyn Fn(Span) -> bool) -> Vec<Guard> {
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

/// The releases of `set` as `2019, 2020`.
fn years(db: &dyn TlDb, set: &[usize]) -> String {
    set.iter().map(|&i| db.versions()[i].year.to_string()).collect::<Vec<_>>().join(", ")
}

/// What a row with a definite no in `set` says, `None` when it has none.
pub fn message(db: &dyn TlDb, row: &Row, set: VerSet) -> Option<String> {
    let index: Vec<usize> = (0..row.cells.len()).filter(|&i| set.has(i)).collect();
    let no: Vec<usize> = index.iter().copied().filter(|&i| row.cells[i] == Avail::No).collect();
    let (&first, &last) = (no.first()?, no.last()?);
    let yes = |i: Option<&usize>| i.copied().filter(|&i| row.cells[i] == Avail::Yes);
    // the release right after the last no, or right before the first, has it: a boundary
    let after =
        yes(index.iter().find(|&&i| i > last)).filter(|_| no.len() == index.iter().take_while(|&&i| i <= last).count());
    let before =
        yes(index.iter().rev().find(|&&i| i < first)).filter(|_| index.iter().all(|&i| i < first || no.contains(&i)));
    let named = |i: usize| {
        let v = &db.versions()[i];
        if row.kernel {
            format!("TeX Live {} (kernel {})", v.year, v.kernel_date)
        } else {
            format!("TeX Live {}", v.year)
        }
    };
    let what = &row.what;
    Some(match (after, before) {
        (Some(y), _) => format!("`{what}` needs {} or newer: not in {}", named(y), years(db, &no)),
        (_, Some(y)) => format!("`{what}` is gone from {}: last in {}", years(db, &no), named(y)),
        _ => format!("`{what}` is not in TeX Live {}", years(db, &no)),
    })
}

/// The rows some release of `set` cannot answer for, and those releases.
pub fn unverified(rows: &[Row], set: VerSet) -> (Vec<&Row>, Vec<usize>) {
    let open = |r: &Row| (0..r.cells.len()).filter(|&i| set.has(i) && r.cells[i] == Avail::Unknown).collect::<Vec<_>>();
    let rows: Vec<&Row> = rows.iter().filter(|r| !open(r).is_empty()).collect();
    let mut versions: Vec<usize> = rows.iter().flat_map(|r| open(r)).collect();
    versions.sort_unstable();
    versions.dedup();
    (rows, versions)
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

fn compat(report: &mut Report) {
    let analysis = report.analysis();
    let Ok(Some(_)) = analysis.settings.texlive.wanted() else { return };
    match open(&analysis.settings) {
        Some(db) => run_with(report, &*db),
        None => {
            let message = "compatibility with older TeX Live is not checked: no version database".into();
            report.add_as(
                Severity::Info,
                Span::default(),
                "texlive",
                message,
                Some("`satex cache tlver fetch`".into()),
            );
        }
    }
}

/// The rule against `db`: what [`compat`] does once the database is open.
pub fn run_with(report: &mut Report, db: &dyn TlDb) {
    let analysis = report.analysis();
    let set = match selected(analysis, db) {
        Ok(Some(set)) => set,
        Ok(None) => return,
        Err(e) => return report.add(Span::default(), "texlive", e, None),
    };
    let absent = crate::queries::compat::absent(analysis, db).unwrap_or_default();
    if !absent.is_empty() {
        let message = format!("not checked for TeX Live {}: the version database has no data", absent.join(", "));
        report.add_as(Severity::Info, Span::default(), "texlive", message, None);
    }
    let rows = rows(analysis, db);
    for row in &rows {
        if let Some(message) = message(db, row, set).filter(|_| report.wanted(row.span)) {
            report.add(row.span, &row.what, message, None);
        }
    }
    let (open, versions) = unverified(&rows, set);
    if let Some(first) = open.first() {
        let message = format!(
            "{} uses could not be checked for TeX Live {}: not in the version database",
            open.len(),
            years(db, &versions)
        );
        report.add_as(Severity::Info, first.span, "texlive", message, Some("`satex query compat` lists them".into()));
    }
}

/// A finding of `texlive-name-clash`, for the rule and its tests.
pub struct Clash {
    pub span: Span,
    pub name: String,
    pub severity: Severity,
    pub message: String,
}

/// The names the analyzed package or class introduces on its own path, first definition each:
/// spelled in its main file, certain, new to the run, no option.
// TODO(footprint): once `analysis::footprint` lands, take these from `Footprint::file(main).writes`
// (certain, guard not `Later`, not read before) and the other side's guard from its `Test` flag.
fn introduced(analysis: &Analysis) -> Vec<&crate::analysis::facts::Definition> {
    let mut seen = HashSet::new();
    let first = analysis
        .facts
        .defs
        .iter()
        .filter(|d| d.span.file == analysis.main_file && d.spelled && d.tag != "option" && seen.insert(d.name));
    // what the format or another file of the run may have defined is no name of the package's own
    let kernel = |s: Sym| analysis.kernel.as_ref().is_some_and(|k| k.is_defined(s));
    let elsewhere: HashSet<Sym> =
        analysis.facts.defs.iter().filter(|d| d.span.file != analysis.main_file).map(|d| d.name).collect();
    let new = |d: &&crate::analysis::facts::Definition| !d.redefines && !kernel(d.name) && !elsewhere.contains(&d.name);
    let names: Vec<_> = first.filter(|d| d.certain && d.stated).filter(new).collect();
    // `\endX` beside `\X`: one environment
    let ours: HashSet<Sym> = names.iter().map(|d| d.name).collect();
    let half = |d: &&crate::analysis::facts::Definition| {
        let cs = analysis.interner.name(d.name);
        cs.strip_prefix("end").and_then(|x| analysis.interner.lookup(x)).is_some_and(|x| ours.contains(&x))
    };
    names.iter().filter(|d| !half(d)).copied().collect()
}

/// The clashes of the analyzed package or class with the files of `db`, `None` without a database.
pub fn clashes(analysis: &Analysis, db: Option<&dyn TlDb>) -> Vec<Clash> {
    use crate::linter::shared::{Guard as Definer, guard};
    let names = introduced(analysis);
    let Some(first) = names.first().map(|d| d.span) else { return Vec::new() };
    let info = |message: String| Clash { span: first, name: "texlive".into(), severity: Severity::Info, message };
    let Some(db) = db else {
        let message = format!("no TeX Live version database: {} names unchecked for clashes", names.len());
        return vec![info(message)];
    };
    let set = match selected(analysis, db) {
        Ok(Some(set)) => set,
        Ok(None) => VerSet::of(0..db.versions().len()),
        Err(e) => return vec![Clash { severity: Severity::Error, ..info(e) }],
    };
    let stem = |p: &str| base(p).rsplit_once('.').map_or(base(p), |(s, _)| s).to_string();
    let own = stem(analysis.file_name(analysis.main_file));
    let mut out = Vec::new();
    for def in &names {
        let cs = analysis.interner.cs(def.name);
        // per other file: its flags and the selected releases holding the name
        let mut others: Vec<(String, u8, VerSet)> = Vec::new();
        for f in db.name(&cs).iter().filter(|f| stem(&f.provider.file) != own) {
            let present = f.presence.present.and(set);
            match others.iter_mut().find(|o| o.0 == f.provider.file) {
                Some(o) => (o.1, o.2) = (o.1 | f.flags.0, o.2.or(present)),
                None if !present.is_empty() => others.push((f.provider.file.clone(), f.flags.0, present)),
                None => {}
            }
        }
        if others.is_empty() {
            continue;
        }
        let mut rank: Vec<(std::cmp::Reverse<usize>, &str)> = others
            .iter()
            .map(|o| (std::cmp::Reverse(crate::linter::shared::users_of(analysis, base(&o.0))), base(&o.0)))
            .collect();
        rank.sort();
        let shown = analysis.settings.texlive.clash_files.max(1);
        let mut files = rank.iter().take(shown).map(|r| r.1).collect::<Vec<_>>().join(", ");
        if rank.len() > shown {
            files.push_str(&format!(" and {} more", rank.len() - shown));
        }
        let within = others.iter().fold(VerSet::default(), |s, o| s.or(o.2));
        if within != set {
            files.push_str(&format!(" (TeX Live {})", years(db, &within.iter().collect::<Vec<_>>())));
        }
        let what = match crate::queries::query::environment_name(analysis, def.name) {
            Some(env) => format!("environment `{env}`"),
            None => format!("`{cs}`"),
        };
        let theirs = others.iter().fold(0, |f, o| f | o.1);
        let by = analysis.interner.cs(def.by);
        let (severity, mut why) = match guard(&by) {
            Definer::Refuses => (Severity::Error, format!("loading one of them first stops `{by}` here with \"already defined\"")),
            _ if theirs & crate::tlver::Flags::TEST != 0 => (
                Severity::Error,
                "their definition tests the name, so loaded after this package it raises \"already defined\" or keeps this one".into(),
            ),
            Definer::Keeps => (Severity::Warning, format!("`{by}` here keeps theirs when they load first")),
            Definer::Blind => (Severity::Warning, "the file loaded last wins".into()),
        };
        if theirs == 0 {
            why.push_str(" (how they define it is not recorded)");
        }
        out.push(Clash {
            span: def.span,
            name: cs.to_string(),
            severity,
            message: format!("{what} is also defined by {files}: {why}"),
        });
    }
    // a release with unsettled files may hold more definers than the database names
    let open: Vec<usize> = set
        .iter()
        .filter(|&i| db.runs().get(i).is_none_or(|r| !r.partial.is_empty() || !r.failed.is_empty() || r.unrun > 0))
        .collect();
    if !open.is_empty() {
        let message = format!(
            "{} names checked against a partial database for TeX Live {}: files it did not settle may define them too",
            names.len(),
            years(db, &open)
        );
        out.push(info(message));
    }
    out
}

fn clash(report: &mut Report) {
    let analysis = report.analysis();
    if !matches!(analysis.settings.profile, Some(Profile::Package | Profile::Class)) {
        return;
    }
    let db = open(&analysis.settings);
    for c in clashes(analysis, db.as_deref()) {
        if report.wanted(c.span) {
            report.add_as(c.severity, c.span, &c.name, c.message, None);
        }
    }
}
