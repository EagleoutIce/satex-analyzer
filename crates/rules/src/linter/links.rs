//! Links of a document and its bibliography: `\url` and `\href` URLs, `\doi` DOIs, and the
//! `url`, `doi` and `eprint` fields of cited entries. Offline: what is wrong with one as
//! written, and whether the style prints it once, twice or not at all. With `lints.links.network`
//! set: whether it still leads somewhere.

use crate::analysis::facts::Code;
use std::collections::HashMap;

use crate::analysis::machine::Analysis;
use crate::engine::tex::{Catcode, Span, Sym, Tok};
use crate::linter::bibdb::{self, Bib, Db, Verdict, verdict};
use crate::linter::files::private;
use crate::linter::fix::{Applicability, Edit, Fix, Pos};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::plugins::bib::Entry;
use crate::plugins::links::{self as net, Answer, Probe};
use crate::project::config::LinkRules;

pub static RULES: &[Rule] = &[
    Rule {
        code: Code::MalformedDoi,
        since: "0.2.8",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "DOI that is no DOI, or not bare",
        explanation: "\
A DOI is `10.`, a registrant code of four to nine digits, `/` and a suffix
without spaces: `10.1000/xyz123`. A `doi` field and `\\doi` take it bare. The
style puts the resolver in front: biblatex prints `https://doi.org/` and the
field. A field that holds a link (`https://doi.org/10.1000/xyz`), a `doi:`
prefix or an escaped slash (`10.1000%2Fxyz`) becomes a link that leads
nowhere.

Fix by writing the DOI bare. The quick fix does so, keeping its case: DOIs
ignore it. It changes what is printed.",
        references: &[Ref { source: Source::Biblatex, at: "§2.2.2" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: malformed_doi,
    },
    Rule {
        code: Code::MalformedUrl,
        since: "0.2.8",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "URL that does not link where it reads",
        explanation: "\
A link needs a scheme: hyperref makes `www.example.org` a link to a file of
that name. It has no spaces, a host after `//`, and a `%` only before two hex
digits. A `url` field is verbatim, and so is `\\url` without hyperref: a `\\_`
stays in it as a backslash. Inside another command's argument TeX has read the URL before
`\\url` sees it: there `%` starts a comment and `#` is a parameter, so they
need `\\%` and `\\#`.

Fix by correcting the URL.",
        references: &[Ref { source: Source::Hyperref, at: "§4.1" }, Ref { source: Source::Biblatex, at: "§2.2.2" }],
        fixes: &[],
        engines: &[],
        run: malformed_url,
    },
    Rule {
        code: Code::DoiInUrlField,
        since: "0.2.8",
        category: Category::Style,
        severity: Severity::Info,
        summary: "resolver link in `url` where `doi` belongs",
        explanation: "\
An entry whose `url` is a DOI's resolver link (`https://doi.org/10.1000/xyz`)
and that has no `doi` prints a URL where the style prints DOIs its own way.
Reported only where the style prints `doi` for the entry's type.

The quick fix moves the DOI to a `doi` field. It changes what is printed.",
        references: &[Ref { source: Source::Biblatex, at: "§2.2.2" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: doi_in_url,
    },
    Rule {
        code: Code::RedundantUrl,
        since: "0.2.8",
        category: Category::Style,
        severity: Severity::Info,
        summary: "`url` and `doi` printed for one target",
        explanation: "\
An entry with a `doi` and a `url` that is the DOI's resolver link, in any
spelling, prints the same link twice where the style prints both. What the
style prints comes from the run: biblatex's `doi` and `url` options (global,
per type through `\\ExecuteBibliographyOptions[type]`, per entry through
`options`), or the fields the `.bst`'s function for the type reads.

The quick fix deletes the `url` and its `urldate`. The page then has one link.",
        references: &[
            Ref { source: Source::Biblatex, at: "§3.1.2.1" },
            Ref { source: Source::Bibtex, at: "The entries" },
        ],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: redundant_url,
    },
    Rule {
        code: Code::UnprintedLink,
        since: "0.2.8",
        category: Category::Style,
        severity: Severity::Info,
        summary: "entry's `url`, `doi` or `eprint` the style never prints",
        explanation: "\
An entry with a `url`, a `doi` or an `eprint` whose style prints none of them
loses its link. biblatex prints them only with its `url`, `doi` and `eprint`
options on, and a `.bst` only where its function for the type reads the field.
`plain.bst` and `unsrt.bst` read none.

Fix by turning the option on, globally, per type or in the entry's `options`,
as the finding names. With BibTeX, by a style that prints the field.",
        references: &[
            Ref { source: Source::Biblatex, at: "§3.1.2.1" },
            Ref { source: Source::Bibtex, at: "The entries" },
        ],
        fixes: &[],
        engines: &[],
        run: unprinted_link,
    },
    Rule {
        code: Code::DeadLink,
        since: "0.2.8",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "link whose target is gone",
        explanation: "\
Asks the host of each link the document and its cited entries give, and the
DOI resolver of each DOI. A link is dead where the host answers 404 or 410, or
no such host exists. A DOI is dead where the resolver does not know it. A link
that gives no answer in time, or one that says nothing of it (403, 503), is a
note.

Off unless `lints.links.network` is on in the user's own config: a project's
config cannot turn it on. Answers are kept for `lints.links.cache_days`.
`satex lint` waits `lints.links.wait` seconds for them in all, an editor shows
them at its next lint. `concurrency` and `host_interval_ms` bound the requests.
Only a link written out in a file of the project is asked for, none that a
macro makes, and none at all where the document reads a file outside the
project that `foreign-read` reports: a request could carry what it holds.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: dead_link,
    },
    Rule {
        code: Code::MovedLink,
        since: "0.2.8",
        category: Category::Style,
        severity: Severity::Info,
        summary: "link that redirects permanently",
        explanation: "\
A link whose host answers only with permanent redirects (301, 308) has moved.
`http://` that now redirects to `https://` is the common case. Checked with
`dead-link`, under the same switch.

The quick fix writes where it leads now. The new place may be a different
page than intended, so it is unsafe.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: moved_link,
    },
    Rule {
        code: Code::MisleadingLink,
        since: "0.2.11",
        category: Category::Security,
        severity: Severity::Warning,
        summary: "link that names another host than it opens",
        explanation: "\
The reader sees `www.example.org` and a click opens another host:
`\\href{https://evil.example/}{www.example.org}`.  Reported where the shown text is an
address by itself.  A subdomain is the same host, and `www.` counts for nothing.

Fix by showing the address the link opens, or a text that is no address.",
        references: &[Ref { source: Source::Hyperref, at: "§4.1" }],
        fixes: &[],
        engines: &[],
        run: misleading_link,
    },
];

/// The host `text` shows a reader, where it is one address: with a scheme, `www.`, a path, or an ending `like` has too.
fn shown_host(text: &str, like: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(|c: char| c.is_whitespace() || c == '@' || c == '\\') {
        return None;
    }
    if text.contains("://") {
        return net::host(text);
    }
    let host = net::host(&format!("x://{text}"))?;
    let labels: Vec<&str> = host.split('.').collect();
    let plain = |l: &&str| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-');
    let ending = *labels.last().filter(|_| labels.len() > 1 && labels.iter().all(plain))?;
    // a path after a dotted name whose ending is a word (`lab.example.xy/paper`)
    let path = text.contains('/') && ending.len() > 1 && ending.chars().all(char::is_alphabetic);
    let known = DOMAINS.split_whitespace().any(|d| d.eq_ignore_ascii_case(ending));
    (path || known || like.rsplit('.').next() == Some(ending) || labels[0] == "www").then_some(host)
}

/// Top-level domains no file ending is like.
const DOMAINS: &str = include_str!("domains.txt");

fn misleading_link(report: &mut Report) {
    let sources = report.edits().sources;
    for w in linked(report).into_iter().filter(|w| !w.doi && !w.passed && w.command != "url") {
        let Some(source) = sources.get(&w.path) else { continue };
        let Some((from, to)) = bibdb::argument(source.body(), w.to + 1) else { continue };
        let Some(target) = net::host(&w.link()) else { continue };
        // the text inside `\texttt{…}` and its like
        let shown = joined(&source.body()[from + 1..to]);
        let mut shown = shown.trim();
        while let Some((_, inner)) = shown.strip_prefix('\\').and_then(|s| s.strip_suffix('}')?.split_once('{')) {
            shown = inner.trim();
        }
        let shown = unescaped(shown);
        let Some(host) = shown_host(&shown, &target) else { continue };
        let bare = |h: &str| h.strip_prefix("www.").unwrap_or(h).to_string();
        let (a, b) = (bare(&host), bare(&target));
        let below = |a: &str, b: &str| a.strip_suffix(b).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'));
        if !below(&a, &b) && !below(&b, &a) {
            let message = format!("the link reads `{host}` and opens `{target}`");
            report.add(w.span, &w.command, message, Some(format!("show `{target}`, or correct the link")));
        }
    }
}

/// A link written in the document: the call, the argument's bytes in its file, the text.
struct Written {
    span: Span,
    path: String,
    from: usize,
    to: usize,
    raw: String,
    command: String,
    doi: bool,
    /// The call stands in another command's argument: TeX read it before the call.
    nested: bool,
    /// `command` is a macro of the document that hands this argument to a link.
    passed: bool,
    /// The argument is read as a verbatim text: `\url` where no hyperref rewrites `\_`, `\%` and `\#` in it.
    verbatim: bool,
    /// `raw` is what the macros in the argument stand for: no edit of the argument writes it.
    computed: bool,
}

impl Written {
    /// The link the call makes: `\%` and `\#` are the characters where they are escapes.
    fn link(&self) -> String {
        match self.verbatim && !self.nested {
            true => self.raw.clone(),
            false => ["%", "#", "_", "&"].iter().fold(self.raw.clone(), |t, c| t.replace(&format!("\\{c}"), c)),
        }
        .trim()
        .to_string()
    }

    fn edit(&self, report: &Report, text: &str) -> Option<Vec<Edit>> {
        let source = report.edits().sources.get(&self.path).filter(|_| !self.computed)?;
        let (start, end) = (source.pos(self.from), source.pos(self.to));
        Some(vec![Edit { path: self.path.clone(), start, end, replacement: text.into() }])
    }
}

/// Every address the document's own calls link, with its call.
pub(super) fn addresses(report: &Report) -> Vec<(Span, String)> {
    linked(report).into_iter().map(|w| (w.span, w.raw)).collect()
}

/// The links of the calls `lints.links` names, in the document's own files.
fn written(report: &Report) -> Vec<Written> {
    written_by(report, &[&report.analysis().settings.lints.links])
}

/// [`written`] for a security rule: a project adds commands to the user's list, and takes none away.
fn linked(report: &Report) -> Vec<Written> {
    let settings = &report.analysis().settings;
    written_by(report, &[&settings.lints.links, &settings.users().lints.links])
}

fn written_by(report: &Report, cfgs: &[&LinkRules]) -> Vec<Written> {
    let analysis = report.analysis();
    let sources = report.edits().sources;
    let macros = macro_text(report);
    let hyperref = crate::analysis::machine::loaded(analysis, "hyperref");
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for x in &analysis.facts.expansions {
        let name = analysis.interner.name(x.name);
        let doi = cfgs.iter().any(|cfg| cfg.doi_commands.iter().any(|c| c == name));
        if !(doi || cfgs.iter().any(|cfg| cfg.commands.iter().any(|c| c == name)))
            || !report.wanted(x.span)
            || !seen.insert(x.span)
            || unlinked(report, x)
        {
            continue;
        }
        // the document's own calls, not a package's or a style's (`\url{#1}` in a definition)
        if !report.index().own(x.span.file) {
            continue;
        }
        let path = analysis.file_name(x.span.file).to_string();
        let Some(text) = sources.get(&path) else { continue };
        let body = text.body();
        let Some(at) = text.offset(Pos::new(x.span.line, x.span.col)) else { continue };
        // the call as written at its place, not one a macro of the document makes
        if !body[at..].strip_prefix('\\').is_some_and(|r| r.starts_with(name)) {
            continue;
        }
        let Some((open, close)) = bibdb::argument(body, at + 1 + name.len()) else { continue };
        let raw = joined(&body[open + 1..close]);
        // the caller writes this link: `#1` of a macro's text is its parameter
        if has_parameter(&raw)
            && let Some(name) = macros.get(&x.span)
        {
            out.extend(passed(report, *name, raw.trim(), &macros).map(|w| Written { doi, ..w }));
            continue;
        }
        // a macro in an expanded argument gives the link: its source is not the URL
        let computed = (name != "url" || x.tokenized) && has_command(&raw);
        let raw = if computed { expanded(analysis, &raw) } else { Some(raw) };
        let Some(raw) = raw else { continue };
        out.push(Written {
            span: x.span,
            path,
            from: open + 1,
            to: close,
            raw,
            command: name.into(),
            doi,
            nested: x.tokenized,
            passed: false,
            verbatim: name == "url" && !hyperref,
            computed,
        });
    }
    out
}

/// The links the document's calls of `name` write, where the macro hands its parameter `raw` (`#1`) to a link as it is.
/// A call in another macro's text, or one whose arguments are not all braced, is left out.
fn passed(report: &Report, name: Sym, raw: &str, macros: &HashMap<Span, Sym>) -> impl Iterator<Item = Written> {
    let analysis = report.analysis();
    let sources = report.edits().sources;
    let nth = raw.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()).filter(|n| *n > 0);
    // `\newcommand\x[1][d]` runs a helper under another name, so its optional argument never counts here
    let plain = analysis.env.meaning(name).as_macro().is_some_and(|m| m.undelimited().is_some());
    let command = analysis.interner.name(name).to_string();
    let calls = analysis.facts.expansions.iter().filter(move |x| {
        plain
            && x.name == name
            && report.wanted(x.span)
            && report.index().own(x.span.file)
            && !macros.contains_key(&x.span)
    });
    calls.filter_map(move |x| {
        let path = analysis.file_name(x.span.file).to_string();
        let text = sources.get(&path)?;
        let (body, at) = (text.body(), text.offset(Pos::new(x.span.line, x.span.col))?);
        body[at..].strip_prefix('\\').filter(|r| r.starts_with(&command))?;
        let mut close = at + command.len();
        let mut open = close;
        for _ in 0..nth? {
            // `argument` skips `[…]`, which a mandatory argument is not
            if !body[close + 1..].trim_start().starts_with('{') {
                return None;
            }
            (open, close) = bibdb::argument(body, close + 1)?;
        }
        let raw = joined(&body[open + 1..close]);
        let whole = !has_command(&raw) && !has_parameter(&raw);
        let (from, to, command) = (open + 1, close, command.clone());
        whole.then_some(Written {
            span: x.span,
            path,
            from,
            to,
            raw,
            command,
            doi: false,
            nested: true,
            passed: true,
            verbatim: false,
            computed: false,
        })
    })
}

/// Whether the call `x` runs a definition of the document's own that comes to no link command: `\renewcommand{\url}`
/// with a text that only prints it. A command the project's settings add is what they say.
fn unlinked(report: &Report, x: &crate::analysis::facts::Expansion) -> bool {
    let analysis = report.analysis();
    let known = LinkRules::default();
    let links = |name: &str| known.commands.iter().chain(&known.doi_commands).any(|c| c == name.trim_end());
    let own = |at: Span| report.index().own(at.file);
    let crate::analysis::facts::MeaningKind::Macro(node) = x.meaning else { return false };
    let mut defs = analysis.facts.defs.iter().filter(|d| d.name == x.name && d.node == node && own(d.span));
    let text = defs.find_map(|d| d.mac.as_deref());
    links(analysis.interner.name(x.name))
        && text.is_some_and(|m| {
            // through the document's own macros: a package's code names a link for reasons of its own
            let ours = |s: Sym| analysis.facts.defs.iter().any(|d| d.name == s && own(d.span));
            !crate::linter::shared::reaches(analysis, &m.replacement_text, &mut |s, _| match s != x.name
                && links(analysis.interner.name(s))
            {
                true => Some(true),
                false => (!ours(s)).then_some(false),
            })
        })
}

/// `text` with each macro that is plain characters written out: `None` where another command stands in it.
fn expanded(analysis: &Analysis, text: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        let after = &rest[at + 1..];
        let name = &after[..after.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(after.len())];
        out.push_str(&rest[..at]);
        if name.is_empty() {
            // `\%`, `\_`: [`Written::link`] reads it
            let end = after.chars().next().map_or(0, char::len_utf8);
            out.push('\\');
            out.push_str(&after[..end]);
            rest = &after[end..];
            continue;
        }
        let meaning = analysis.interner.lookup(name).map(|s| analysis.env.meaning(s))?;
        for t in &*meaning.as_macro().filter(|m| m.arity() == 0)?.replacement_text {
            match t.tok {
                Tok::Chr(c, Catcode::Letter | Catcode::Other) => out.push(c),
                _ => return None,
            }
        }
        rest = after[name.len()..].trim_start();
    }
    Some(out + rest)
}

/// Whether `text` names a command.
fn has_command(text: &str) -> bool {
    text.match_indices('\\').any(|(at, _)| text[at + 1..].starts_with(|c: char| c.is_ascii_alphabetic()))
}

/// A link as TeX reads it over line ends: a `%` before one takes it away with the next line's
/// blanks, as a comment or as url.sty's `\Url@percent`.
fn joined(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let line = if out.ends_with('%') { line.trim_start() } else { line };
        if out.ends_with('%') {
            out.pop();
        }
        match line.strip_suffix('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)) {
            Some(cut) if cut.ends_with('%') && !cut.ends_with("\\%") => out.push_str(cut),
            _ => out.push_str(line),
        }
    }
    out
}

/// Where the replacement texts of the document's own macros name a command, each with its macro.
fn macro_text(report: &Report) -> HashMap<Span, Sym> {
    let own = report.analysis().facts.defs.iter().filter(|d| report.index().own(d.span.file));
    let tokens = own.filter_map(|d| Some((d.name, d.mac.as_deref()?)));
    let commands = tokens.flat_map(|(name, m)| m.replacement_text.iter().map(move |t| (t, name)));
    commands.filter(|(t, _)| t.cs().is_some()).map(|(t, name)| (t.span, name)).collect()
}

/// Whether `text` holds a parameter as a replacement text writes it: an unescaped `#` and a digit.
fn has_parameter(text: &str) -> bool {
    text.match_indices('#').any(|(at, _)| {
        !text[..at].ends_with('\\') && text[at + 1..].starts_with(|c: char| c.is_ascii_digit() && c != '0')
    })
}

/// A link of an entry: the field's index and name, the link, and whether it is a DOI.
struct Field {
    at: usize,
    name: String,
    link: String,
    doi: bool,
}

/// The links of `e`: `url`, `doi`, an `eprint` whose type `lints.links.eprint` resolves, and
/// `\url{…}` and `\doi{…}` in other fields (`howpublished`, `note`).
fn fields(e: &Entry, cfg: &LinkRules) -> Vec<Field> {
    let mut out = Vec::new();
    let archive = bibdb::field(e, "eprinttype").or_else(|| bibdb::field(e, "archiveprefix"));
    let resolver = archive.and_then(|a| cfg.eprint.get(&a.trim().to_lowercase()));
    for (at, name, value) in bibdb::written(e, false) {
        let field = |link: String, doi: bool| Field { at, name: name.to_string(), link, doi };
        match name {
            "doi" => out.push(field(value.trim().to_string(), true)),
            "url" => out.push(field(value.trim().to_string(), false)),
            "eprint" => out.extend(resolver.map(|r| field(r.replace("{id}", value.trim()), false))),
            _ => {
                for (command, doi) in
                    cfg.commands.iter().map(|c| (c, false)).chain(cfg.doi_commands.iter().map(|c| (c, true)))
                {
                    let call = format!("\\{command}");
                    for (start, _) in value.match_indices(&call) {
                        let next = value[start + call.len()..].chars().next();
                        if next.is_some_and(|c| c.is_ascii_alphabetic()) {
                            continue;
                        }
                        if let Some((open, close)) = bibdb::argument(value, start + call.len()) {
                            out.push(field(value[open + 1..close].trim().to_string(), doi));
                        }
                    }
                }
            }
        }
    }
    out
}

/// Whether the style prints `field` of `e`, with what would print it: `Some((false, how))`
/// where it does not. `None` where the run does not say (biblatex's option is no style toggle,
/// or the `.bst` has no function for the type).
fn printed(analysis: &Analysis, bib: &Bib, e: &Entry, field: &str) -> Option<(bool, String)> {
    let model = &bib.model;
    if crate::analysis::machine::loaded(analysis, "biblatex") {
        let kind = model.kind(&e.kind);
        let entry = bibdb::field(e, "options").and_then(|o| option(o, field));
        let typed = || {
            crate::analysis::machine::macro_text(analysis, &format!("blx@opts@type@{kind}"))
                .and_then(|t| option(&t, field))
        };
        let (on, how) = match (entry, typed()) {
            (Some(on), _) => (on, format!("`{field}=true` in the entry's `options`")),
            (None, Some(on)) => (on, format!("`\\ExecuteBibliographyOptions[{kind}]{{{field}=true}}`")),
            (None, None) => {
                (toggle(analysis, &format!("etb@tgl@bbx:{field}"))?, format!("biblatex's option `{field}=true`"))
            }
        };
        let read = model.types.is_empty() || model.reads(kind, field);
        return Some((on && read, how));
    }
    if model.bibtex && model.types.contains(&e.kind) {
        return Some((model.reads(&e.kind, field), "a style that prints it".into()));
    }
    None
}

/// The value `options` (`url=false, doi`) gives `key`: the last one, a bare key is true.
fn option(options: &str, key: &str) -> Option<bool> {
    let mut found = None;
    for item in options.split(',') {
        let (k, v) = item.split_once('=').unwrap_or((item, "true"));
        if k.trim() == key {
            found = match v.trim() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            };
        }
    }
    found
}

/// The state of etoolbox's toggle `name` at the run's end: `\@firstoftwo` true,
/// `\@secondoftwo` false, else unknown.
fn toggle(analysis: &Analysis, name: &str) -> Option<bool> {
    let meaning = |n: &str| analysis.interner.lookup(n).map(|s| analysis.env.meaning(s));
    let now = meaning(name)?;
    now.as_macro()?;
    if Some(&now) == meaning("@firstoftwo").as_ref() {
        Some(true)
    } else if Some(&now) == meaning("@secondoftwo").as_ref() {
        Some(false)
    } else {
        None
    }
}

/// The entry's DOI: its `doi`, else a resolver link in its `url`. With the `url`'s index.
fn doi_of(e: &Entry, cfg: &LinkRules) -> (Option<String>, Option<(usize, String)>) {
    let doi = bibdb::field(e, "doi").and_then(net::doi).filter(|d| net::valid_doi(d));
    let url = bibdb::written(e, false).find(|f| f.1 == "url");
    let url_doi = url.and_then(|(i, _, v)| Some((i, net::doi_of_url(v, &cfg.doi_resolver)?)));
    (doi, url_doi)
}

fn malformed_doi(report: &mut Report) {
    for w in written(report).into_iter().filter(|w| w.doi) {
        let link = w.link();
        let (message, bare) = doi_fault(&link, false);
        let Some(message) = message else { continue };
        let message = format!("`\\{}` has `{link}`, {message}", w.command);
        match bare {
            Some(bare) => {
                let edits = w.edit(report, &bare);
                report.add_fix(
                    w.span,
                    &w.command,
                    message,
                    Fix::new(format!("write `{bare}`"), Applicability::Unsafe, edits),
                );
            }
            None => report.add(w.span, &w.command, message, Some("correct the DOI".into())),
        }
    }
    let cfg = report.analysis().settings.lints.links.clone();
    bibdb::judge(report, false, |bib, db, e| {
        let mut out = Vec::new();
        // biber hands a `doi` on verbatim, a `.bst` as TeX text
        let verbatim = bib.model.biblatex;
        for f in fields(e, &cfg).into_iter().filter(|f| f.doi) {
            let (Some(message), bare) = doi_fault(&f.link, verbatim && f.name == "doi") else { continue };
            let mut v =
                verdict(Severity::Warning, format!("has the `{}` `{}`, {message}", f.name, f.link), "correct the DOI");
            if let Some(bare) = bare.filter(|_| f.name == "doi" && (verbatim || !f.link.contains('\\'))) {
                (v.2, v.3) = (format!("write `{bare}`"), vec![bibdb::set_value(db, e, f.at, &bare)]);
            }
            out.push(v);
        }
        out
    });
}

/// `text` with `\_` and its kin as the characters.
fn unescaped(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek().is_some_and(|n| !n.is_ascii_alphabetic()) => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    out
}

/// What is wrong with `text` as a DOI, and the bare DOI where it holds one. Unless
/// `verbatim`, TeX reads the text: `\_` is the character there.
fn doi_fault(text: &str, verbatim: bool) -> (Option<String>, Option<String>) {
    let read = if verbatim { text.trim().to_string() } else { unescaped(text.trim()) };
    match net::doi(text) {
        Some(d) if net::valid_doi(&d) && d == read => (None, None),
        Some(d) if net::valid_doi(&d) => (Some("not the bare DOI".into()), Some(d)),
        _ => (Some("which is no DOI".into()), None),
    }
}

fn malformed_url(report: &mut Report) {
    for w in written(report).into_iter().filter(|w| !w.doi) {
        let raw = w.raw.trim();
        // in an argument TeX read `%` and `#` already: a comment and a parameter
        let unescaped = |c: char| raw.match_indices(c).any(|(at, _)| !raw[..at].ends_with('\\'));
        let fault = match (w.nested, unescaped('%'), unescaped('#')) {
            (true, true, _) => Some("has a `%` in an argument, where it starts a comment".to_string()),
            (true, _, true) => Some("has a `#` in an argument, where it needs `\\#`".to_string()),
            _ => net::url_fault(&w.link(), w.verbatim),
        };
        if let Some(fault) = fault {
            report.add(
                w.span,
                &w.command,
                format!("`\\{}` link `{raw}` {fault}", w.command),
                Some("correct the URL".into()),
            );
        }
    }
    let cfg = report.analysis().settings.lints.links.clone();
    bibdb::judge(report, false, |_, _, e| {
        let links = fields(e, &cfg).into_iter().filter(|f| !f.doi);
        let faults = links.filter_map(|f| Some((net::url_fault(&f.link, true)?, f)));
        faults
            .map(|(fault, f)| {
                verdict(
                    Severity::Warning,
                    format!("has the `{}` `{}`. The link {fault}", f.name, f.link),
                    "correct the URL",
                )
            })
            .collect()
    });
}

fn doi_in_url(report: &mut Report) {
    let (analysis, cfg) = (report.analysis(), report.analysis().settings.lints.links.clone());
    bibdb::judge(report, false, |bib, db, e| {
        let (doi, url) = doi_of(e, &cfg);
        let (None, Some((i, d)), None) = (doi, url, bibdb::field(e, "doi")) else { return Vec::new() };
        if !printed(analysis, bib, e, "doi").is_some_and(|p| p.0) {
            return Vec::new();
        }
        let mut v =
            verdict(Severity::Info, format!("has its DOI `{d}` in `url`. The style prints `doi`"), "move it to `doi`");
        let name = e.at[i].0;
        (v.3, v.4) = (
            vec![bibdb::put(db, name, name + "url".len(), "doi"), bibdb::set_value(db, e, i, &d)],
            Applicability::Unsafe,
        );
        vec![v]
    });
}

fn redundant_url(report: &mut Report) {
    let (analysis, cfg) = (report.analysis(), report.analysis().settings.lints.links.clone());
    bibdb::judge(report, false, |bib, db, e| {
        let (Some(doi), Some((i, url))) = doi_of(e, &cfg) else { return Vec::new() };
        let both = ["doi", "url"].iter().all(|f| printed(analysis, bib, e, f).is_some_and(|p| p.0));
        if net::doi_key(&doi) != net::doi_key(&url) || !both {
            return Vec::new();
        }
        let message = "prints its DOI twice: as `doi` and as the resolver link in `url`".to_string();
        let mut v = verdict(Severity::Info, message, "delete `url`");
        v.3 = drops(db, e, &[i]);
        if let Some(date) = e.fields.iter().position(|f| f.0 == "urldate") {
            v.3 = drops(db, e, &[i, date]);
        }
        vec![v]
    });
}

/// The edits that delete fields `at` of `e`, merged where they touch.
fn drops(db: &Db, e: &Entry, at: &[usize]) -> Vec<Edit> {
    let mut edits: Vec<Edit> = at.iter().map(|&i| bibdb::drop_field(db, e, i)).collect();
    edits.sort_by_key(|x| (x.start.line, x.start.col));
    edits.dedup_by(|b, a| {
        let touch = (b.start.line, b.start.col) <= (a.end.line, a.end.col);
        if touch {
            a.end = b.end;
        }
        touch
    });
    edits
}

fn unprinted_link(report: &mut Report) {
    let (analysis, cfg) = (report.analysis(), report.analysis().settings.lints.links.clone());
    bibdb::judge(report, false, |bib, _, e| {
        let mut names: Vec<&str> = fields(e, &cfg)
            .iter()
            .filter_map(|f| ["doi", "url", "eprint"].into_iter().find(|n| *n == f.name))
            .collect();
        names.dedup();
        let said: Option<Vec<(bool, String)>> = names.iter().map(|f| printed(analysis, bib, e, f)).collect();
        let Some(said) = said.filter(|s| !s.is_empty() && s.iter().all(|p| !p.0)) else { return Vec::new() };
        let named = names.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(" and ");
        let what = if names.len() > 1 { "prints none of them" } else { "never prints it" };
        let mut how: Vec<String> = said.into_iter().map(|p| p.1).collect();
        how.dedup();
        vec![verdict(
            Severity::Info,
            format!("has {named}, but the style {what}"),
            format!("show it with {}", how.join(" or ")),
        )]
    });
}

/// The hosts' answer to every link that stands as it is in a file of the project, `None` with the network off. The
/// editor waits for none: late answers arrive at its next lint.
///
/// A request tells its host what it asks for, so none may depend on a file that is not the project's: a link that a
/// macro makes is left out, and once such a file was read ([`private`]) each is, as the document may link one page or
/// another by what it read.
fn checked(report: &Report) -> Option<(Vec<Written>, HashMap<Probe, Answer>)> {
    let analysis = report.analysis();
    let cfg = &analysis.settings.lints.links;
    if !cfg.network || !private(analysis).is_empty() {
        return None;
    }
    // what a run writes is no source: it holds what a macro made of it
    let main = analysis.main_path();
    let of_project = |path: &str| {
        let path = std::path::Path::new(path);
        !analysis.build_file(path) && crate::project::paths::of_project(main, path)
    };
    let written: Vec<Written> = written(report).into_iter().filter(|w| !w.computed && of_project(&w.path)).collect();
    let mut probes: Vec<Probe> = written.iter().filter_map(|w| probe(&w.link(), w.doi, cfg)).collect();
    let bib = report.bib();
    let dbs = bib.dbs.iter().filter(|d| of_project(&d.path));
    for e in dbs.flat_map(|d| &d.entries).filter(|e| bib.cites(e)) {
        probes.extend(fields(e, cfg).iter().filter_map(|f| probe(&f.link, f.doi, cfg)));
    }
    probes.sort_by(|a, b| a.url.cmp(&b.url));
    probes.dedup();
    let dir = crate::caches::format::cache_dir(&analysis.settings);
    let setup = net::Net {
        timeout: std::time::Duration::from_secs(cfg.timeout.into()),
        redirects: cfg.redirects,
        private_hosts: cfg.private_hosts,
        concurrency: cfg.concurrency,
        host_interval: std::time::Duration::from_millis(cfg.host_interval_ms),
        cache_days: cfg.cache_days,
        dir: dir.map(|d| d.join("links")),
    };
    let wait = if report.editor() { 0 } else { cfg.wait };
    Some((written, net::answers(&probes, &setup, std::time::Duration::from_secs(wait.into()))))
}

/// The characters a DOI keeps percent-encoded in a resolver URL (DOI Handbook 2.5.2.4).
const ENCODE: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'{')
    .add(b'}')
    .add(b'^')
    .add(b'`')
    .add(b'|')
    .add(b'\\');

/// What [`checked`] asks of `link`: its host, or the resolver for a DOI. None for non-web links and non-DOIs.
fn probe(link: &str, doi: bool, cfg: &LinkRules) -> Option<Probe> {
    if doi {
        let d = net::doi(link).filter(|d| net::valid_doi(d))?;
        let encoded = percent_encoding::utf8_percent_encode(&d, ENCODE);
        return Some(Probe { url: format!("{}{encoded}", cfg.doi_resolver), first: true });
    }
    let url = link.trim();
    let web = ["http://", "https://"].iter().any(|s| url.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s)));
    (web && net::url_fault(url, false).is_none()).then(|| Probe { url: url.into(), first: false })
}

/// Runs `say` on the answer to every link: the document's at their calls, the entries' at their citations.
fn network(report: &mut Report, say: impl Fn(&Answer, &str, bool) -> Option<(Severity, String, Option<String>)>) {
    let Some((written, answers)) = checked(report) else { return };
    let cfg = report.analysis().settings.lints.links.clone();
    for w in written {
        let link = w.link();
        let Some((severity, message, to)) = probe(&link, w.doi, &cfg).and_then(|p| say(answers.get(&p)?, &link, w.doi))
        else {
            continue;
        };
        let message = format!("`\\{}` link `{link}` {message}", w.command);
        match to.filter(|_| w.link() == w.raw.trim()) {
            Some(to) => {
                let edits = w.edit(report, &to);
                report.add_fix_as(
                    severity,
                    w.span,
                    &w.command,
                    message,
                    Fix::new(format!("write `{to}`"), Applicability::Unsafe, edits),
                );
            }
            None => report.add_as(severity, w.span, &w.command, message, None),
        }
    }
    bibdb::judge(report, false, |_, db, e| {
        let mut out: Vec<Verdict> = Vec::new();
        for f in fields(e, &cfg) {
            let Some((severity, message, to)) =
                probe(&f.link, f.doi, &cfg).and_then(|p| say(answers.get(&p)?, &f.link, f.doi))
            else {
                continue;
            };
            let mut v = verdict(
                severity,
                format!("has the `{}` `{}`, which {message}", f.name, f.link),
                "correct the link, or delete it",
            );
            if let Some(to) = to.filter(|_| f.name == "url") {
                (v.2, v.3, v.4) =
                    (format!("write `{to}`"), vec![bibdb::set_value(db, e, f.at, &to)], Applicability::Unsafe);
            }
            out.push(v);
        }
        out
    });
}

fn dead_link(report: &mut Report) {
    network(report, |answer, _, doi| match answer {
        Answer::Dead(_) if doi => Some((Severity::Warning, "is a DOI the resolver does not know".into(), None)),
        Answer::Dead(why) => Some((Severity::Warning, format!("is dead: {why}"), None)),
        Answer::Unreachable(why) => Some((Severity::Info, format!("gave no answer: {why}"), None)),
        _ => None,
    });
}

fn moved_link(report: &mut Report) {
    network(report, |answer, _, _| match answer {
        Answer::Moved(to) => Some((Severity::Info, format!("has moved to `{to}`"), Some(to.clone()))),
        _ => None,
    });
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A DOI, an option list or a text with escapes of any shape is read.
    #[test]
    fn no_link_field_is_too_broken() {
        const OWN: [&str; 12] = [",", "=", "url", "true", "10.", "/", "https://", "doi:", "#1", "_", "(", ")"];
        for text in crate::util::broken(&OWN, 10, 10_000) {
            option(&text, "url");
            option(&text, &text);
            unescaped(&text);
            doi_fault(&text, false);
            doi_fault(&text, true);
            shown_host(&text, &text);
            has_command(&text);
            joined(&text);
            has_parameter(&text);
        }
    }
}
