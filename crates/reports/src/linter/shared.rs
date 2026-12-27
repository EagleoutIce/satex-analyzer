use crate::analysis::facts::Code;
use crate::fixed::{HashMap, HashSet};
use crate::util::ends::{Ends as _, class_file, package_file};
use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::analysis::facts::{Definition, Load, Occurrence, Rest};
use crate::analysis::graph::ControlDep;
use crate::analysis::machine::{Analysis, Recursion};
use crate::engine::builtins::{OccKind, Primitive};
use crate::engine::tex::{FileId, MacroDef, Span, Sym, Tok, Token};
use crate::linter::kept::Once;

/// Whether the author can write `name` as a command: its characters are letters in the document (catcode 11),
/// or it is one character (`\\,`). `@`, `_` and `:` (`\\reserved@a`, expl3's `\\l__foo_tl`) are letters only in
/// package code, so a finding meant for the author never names such a command.
pub fn writable(name: &str) -> bool {
    name.chars().count() == 1 || name.chars().all(char::is_alphabetic)
}

/// What starts satex's own name of a value, raw and as TeX prints it (tex.web § 49, [`crate::engine::tex::Interner::cs`]).
const MARKS: [&str; 2] = ["\u{2}", "^^B"];

/// Whether `text` may hold a name satex made itself: only then [`readable`] is asked about a whole record.
pub fn names_internals(text: &str) -> bool {
    text.contains(|c| matches!(c, '\u{2}'..='\u{8}' | '\u{F0000}'..))
        || ["^^B", "\\^^C", "\\^^D"].iter().any(|m| text.contains(m))
}

/// A name of engine state ([`crate::engine::commands::ENGINE`]): the word its key begins with, and the rest of the key.
static STATE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r#"(?:\\?\x04|\\\^\^D)([A-Za-z_]+)([^\s\\{}`'"),\]]*)"#).expect("a valid pattern")
});

/// The state in TeX's words: the primitive its key begins with, and the number where the primitive takes one
/// (`box.facts.44` is `\\box44`). A frozen primitive ([`crate::engine::tex::FROZEN`]) is the primitive.
/// `None` for what TeX has no word for: satex's bookkeeping.
fn state(name: &regex::Captures) -> Option<String> {
    use crate::engine::builtins::Syntax;
    let (word, rest) = (&name[1], &name[2]);
    if let ("primitive", Some(of)) = (word, rest.strip_prefix('.')) {
        return Some(format!("\\{of}"));
    }
    let numbered = match crate::engine::exec::primitive_of_any(word)? {
        Primitive::Register(_) | Primitive::Command(Syntax::NumberText) => rest.rsplit('.').next(),
        _ => None,
    };
    let number = numbered.filter(|n| n.chars().all(|c| c.is_ascii_digit())).unwrap_or_default();
    Some(format!("\\{word}{number}"))
}

/// Whether `name` names engine state, by TeX's word for it or satex's.
pub fn names_state(name: &str) -> bool {
    STATE.captures(name).is_some_and(|c| c.get(0).is_some_and(|m| m.start() == 0) && &c[1] != "primitive")
}

/// Whether `name` names state TeX has no word for (`\u{4}page.wait`): a row about it says nothing to a user.
pub fn is_bookkeeping(name: &str) -> bool {
    names_state(name) && STATE.captures(name).is_some_and(|c| state(&c).is_none())
}

/// `text` as the author reads it. An uncomputed name is held under satex's mark (`\u{2}unknown name:r@sec:…`),
/// raw in TeX's messages or `^^B` as TeX prints it. It becomes its known head and `…` (`\\r@sec:…`); an unknown
/// text becomes `…` alone.
/// A register's own name (`\u{2}count3`) becomes the command that names it (`\\count3`), engine state the
/// primitive it belongs to ([`state`]), a code table's entry `\\sfcode` and the character. Any other is `…`.
pub fn readable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut unknown = false;
    loop {
        let marks = MARKS.iter().filter_map(|m| rest.find(&format!("{m}unknown")).map(|at| (at, m.len())));
        let Some((at, mark)) = marks.min() else { break };
        unknown = true;
        out.push_str(&rest[..at]);
        // the mark (`unknown name:`), an unknown text's kind (`text of:`), then the name to a space or quote
        let body = &rest[at + mark..];
        let body = body.split_once(':').map_or(body, |(_, b)| b);
        let kind = [crate::analysis::machine::TYPED_TEXT, crate::analysis::machine::explore::ONE_OF]
            .into_iter()
            .find(|k| body.starts_with(k));
        let body = &body[kind.map_or(0, str::len)..];
        // a set of names (`one of:[a, b]`) holds spaces: the name ends after its `]`
        let from = if body.starts_with('[') { body.find(']').map_or(0, |i| i + 1) } else { 0 };
        let end = body[from..]
            .find(|c: char| c.is_whitespace() || matches!(c, '`' | '\'' | '"'))
            .map_or(body.len(), |i| from + i);
        let head: String = match kind {
            None => body[..end].chars().take_while(|c| !c.is_control() && *c != '^').collect(),
            Some(_) => String::new(),
        };
        // the escape TeX printed before a name with no known head belongs to the unknown
        if head.is_empty() && out.ends_with('\\') {
            out.pop();
        }
        out.push_str(&head);
        out.push('…');
        rest = &body[end..];
    }
    out.push_str(rest);
    // a typed unknown digit's name (`\\-16384..16383#8970.8059.0`), a private-use mark (U+F0000 on), an unknown
    // text's digest (32 hex digits): each the `…` of a value the run did not know, one `…` for a run of them
    static RAW: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\\?-?\d+\.\.-?\d+#[0-9.]*\d|[\u{F0000}-\u{10FFFF}]|\b[0-9a-f]{32}\b")
            .expect("a valid pattern")
    });
    static RUN: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"…(?:[\s.,\\]*…)+").expect("a valid pattern"));
    static REGISTER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        let kinds: Vec<&str> = crate::engine::tex::RegKind::ALL.iter().map(|k| k.as_str()).collect();
        regex::Regex::new(&format!(r"\\?(?:\x02|\^\^B)((?:{})\d+)", kinds.join("|"))).expect("a valid pattern")
    });
    // a `\csname` that spelled one of several names, each after a NUL
    static NAMES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        let of = &crate::analysis::machine::ONE_OF_NAMES[1..];
        regex::Regex::new(&format!(r#"(?:\\?\x02|\\\^\^B){of}((?:(?:\x00|\^\^@)[^\x00\s`'"^]*)+)"#))
            .expect("a valid pattern")
    });
    // any other name of a value: words, and after a `:` what tells it from its like
    static OTHER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(?:\\?\x02|\\\^\^B)(?:[a-z/]+(?: [a-z/]+){0,2}:[^\s`'"]*|([a-z/]+)(?: ([a-z/]+))?)"#)
            .expect("a valid pattern")
    });
    static CODE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?:\\?\x03|\\\^\^C)([A-Za-z]+)((?:\x03|\^\^C)any)?").expect("a valid pattern")
    });
    // what is left of a name's inner marks: raw ones, and printed ones beside unknown text. A math note of a typeset
    // row ([`crate::queries::query::MATH_NOTE`]) is no name, a view reads it.
    static INNER: std::sync::LazyLock<[regex::Regex; 2]> = std::sync::LazyLock::new(|| {
        let raw = format!(r"({})|[\x02-\x08]\d*", crate::queries::query::MATH_NOTE);
        [&*raw, r"\^\^[B-H]\d*"].map(|p| regex::Regex::new(p).expect("a valid pattern"))
    });
    let known = |word: &str| crate::engine::exec::primitive_of_any(word).is_some();
    let out = RAW.replace_all(&out, "…");
    let out = REGISTER.replace_all(&out, r"\$1");
    let out = NAMES.replace_all(&out, |c: &regex::Captures| {
        let names = c[1].replace("^^@", "\0");
        let names: Vec<String> = names.split('\0').skip(1).map(|n| format!("\\{n}")).collect();
        format!("{{{}}}", names.join("|"))
    });
    let out = OTHER.replace_all(&out, |c: &regex::Captures| match (c.get(1), c.get(2)) {
        // `job name` is `\jobname`
        (Some(a), Some(b)) if known(&format!("{}{}", a.as_str(), b.as_str())) => {
            format!("\\{}{}", a.as_str(), b.as_str())
        }
        // a second word that ends the text is the name's, else it may be the text's
        (_, Some(b)) if b.end() < out.len() => format!("… {}", b.as_str()),
        _ => "…".to_string(),
    });
    let out = CODE.replace_all(&out, |c: &regex::Captures| {
        // the character stands right behind the table's name
        let table = (1..=c[1].len()).rev().find(|&n| known(&c[1][..n]));
        match (table, c.get(2)) {
            (Some(n), None) => format!("\\{}`{}", &c[1][..n], &c[1][n..]),
            (Some(n), Some(_)) => format!("\\{}", &c[1][..n]),
            // a document's own `\^^C`
            (None, _) if c[0].contains('^') => c[0].to_string(),
            (None, _) => "…".to_string(),
        }
    });
    let out = STATE.replace_all(&out, |c: &regex::Captures| state(c).unwrap_or_else(|| "…".to_string()));
    let out = INNER[0].replace_all(&out, |c: &regex::Captures| c.get(1).map_or("…", |m| m.as_str()).to_string());
    let out = if unknown { INNER[1].replace_all(&out, "…") } else { out };
    RUN.replace_all(&out, "…").into_owned()
}

/// Whether `\\errmessage` raised the message, under any name (`\\tex_errmessage:D`, an alias): what stops a real
/// run (tex.web § 1283).
pub fn is_error(analysis: &Analysis, o: &crate::analysis::facts::Occurrence) -> bool {
    o.kind == OccKind::Message
        && o.detail.as_deref().and_then(|d| analysis.interner.lookup(d)).and_then(|d| analysis.env.meaning(d).prim())
            == Some(crate::engine::builtins::Primitive::Message { error: true })
}

/// Whether a class or package holds `s`, the project's own ones too.
fn in_library(analysis: &Analysis, s: Span) -> bool {
    analysis.facts.loads.iter().any(|l| l.file == Some(s.file) && l.kind.is_package())
}

/// The parts of a message the document types itself (`\typeout{…}`, a file's name): they say nothing of the document.
fn typed_by_document<'a>(analysis: &'a Analysis, o: &'a Occurrence) -> impl Iterator<Item = (usize, usize)> + 'a {
    o.typed.iter().filter(|(.., s)| !in_library(analysis, *s)).map(|&(from, to, _)| (from as usize, to as usize))
}

/// Where library code writes `phrase` in the message.
fn phrase_at(analysis: &Analysis, o: &Occurrence, phrase: &str) -> Option<usize> {
    let typed = |at: usize| typed_by_document(analysis, o).any(|(from, to)| from < at + phrase.len() && at < to);
    o.key.match_indices(phrase).map(|(at, _)| at).find(|&at| !typed(at))
}

/// What `parse` reads in each message, with its place in run order, where the library's own words make it a message of
/// that kind: `parse` takes it also with other letters in the parts the document types.
pub fn messages<'a, T>(
    analysis: &'a Analysis,
    parse: impl Fn(&str) -> Option<T> + 'a,
) -> impl Iterator<Item = (usize, &'a Occurrence, T)> + 'a {
    let messages = analysis.facts.occurrences.iter().enumerate().filter(|(_, o)| o.kind == OccKind::Message);
    messages.filter_map(move |(i, o)| {
        let read = parse(&o.key)?;
        let mut masked = o.key.clone();
        for (from, to) in typed_by_document(analysis, o).collect::<Vec<_>>().into_iter().rev() {
            let other = |c: char| match c {
                c if c.is_numeric() => '0',
                c if c.is_alphabetic() => 'x',
                c => c,
            };
            let part: String = masked.get(from..to)?.chars().map(other).collect();
            masked.replace_range(from..to, &part);
        }
        (masked == o.key || parse(&masked).is_some()).then_some((i, o, read))
    })
}

/// The messages in which library code says `phrase`, with what follows it and what makes the message unsure.
pub fn said<'a>(
    analysis: &'a Analysis,
    phrase: &'a str,
) -> impl Iterator<Item = (&'a Occurrence, &'a str, Option<Unsure>)> + 'a {
    let says = move |o: &'a Occurrence| Some(&o.key[phrase_at(analysis, o, phrase)? + phrase.len()..]);
    let messages = analysis.facts.occurrences.iter().enumerate().filter(|(_, o)| o.kind == OccKind::Message);
    messages.filter_map(move |(i, o)| {
        let rest = says(o)?;
        Some((o, rest, unsure_of(analysis, i, o)))
    })
}

/// The messages of expl3's `module/name` (`\msg_new:nnn`), known by the words the run's definition of it gives them,
/// up to its first parameter or command.
pub fn said_message<'a>(analysis: &'a Analysis, message: &str) -> Vec<(&'a Occurrence, Option<Unsure>)> {
    let Some((words, defined)) = message_words(analysis, message) else { return Vec::new() };
    let messages = analysis.facts.occurrences.iter().enumerate().filter(|(_, o)| o.kind == OccKind::Message);
    // a document that rewords the message types those words itself
    let own = |o: &Occurrence| o.typed.iter().any(|(.., s)| *s == defined);
    messages
        .filter(|(_, o)| words.find(&o.key).is_some_and(|w| own(o) || phrase_at(analysis, o, w.as_str()).is_some()))
        .map(|(i, o)| (o, unsure_of(analysis, i, o)))
        .collect()
}

/// What matches the words `module/name` begins with, over the line breaks expl3 wraps them with, and where the first of
/// them is written.
fn message_words(analysis: &Analysis, message: &str) -> Option<(regex::Regex, Span)> {
    let replacement = |name: &str| {
        let meaning = analysis.env.meaning(analysis.interner.lookup(name)?);
        Some(meaning.as_macro()?.replacement_text.clone())
    };
    // untrimmed: the prefix `msg text > ` ends in a space
    let prefix = replacement("c__msg_text_prefix_tl")?;
    let prefix: String =
        prefix.iter().filter_map(|t| if let Tok::Chr(c, _) = t.tok { Some(c) } else { None }).collect();
    let body = replacement(&format!("{prefix}{message}"))?;
    let end = body.iter().position(|t| !matches!(t.tok, Tok::Chr(..))).unwrap_or(body.len());
    let text = crate::engine::tex::text_of(&body[..end], &analysis.interner);
    let words: Vec<String> = text.split_whitespace().map(regex::escape).collect();
    // a wrapped line starts with `(module)`
    let module = regex::escape(message.split_once('/')?.0);
    let gap = format!(r"\s+(?:\({module}\)\s+)?");
    let words = regex::Regex::new(&words.join(&gap)).ok().filter(|_| !words.is_empty())?;
    Some((words, body.first()?.span))
}

/// Why the message at `index` may not be said by every run.
fn unsure_of(analysis: &Analysis, index: usize, o: &Occurrence) -> Option<Unsure> {
    doubt(analysis, index).or((!o.certain).then_some(Unsure::Undecided))
}

/// Where the document asked for what stands at `span`, and the file it reads there that led to it: up the loads
/// from a library file to the document's request. A load no file's text asks for (a hook's code runs it) stands
/// in library code: the document's call it ran under is where its errors are the author's.
/// Where no text of the author asked (the document made for a package alone, what `load.expect` reads first), it
/// stays where it stands: such a file is the job's or one a load reads, never one the run made up.
pub fn requested_at<'a>(analysis: &'a Analysis, view: &super::text::View, at: Span) -> (Span, Option<&'a str>) {
    let written = |file| file == analysis.main_file || analysis.facts.loads.iter().any(|l| l.file == Some(file));
    let (mut span, mut via) = (at, None);
    // a chain with no cycle passes each load at most once
    for _ in 0..=analysis.facts.loads.len() {
        if view.document(span.file) {
            return if written(span.file) { (span, via) } else { (at, None) };
        }
        let Some(load) = analysis.facts.loads.iter().find(|l| l.file == Some(span.file)) else { break };
        via = Some(load.name.as_str());
        span = load.call.filter(|_| !view.document(load.span.file)).unwrap_or(load.span);
    }
    (at, None)
}

/// Why a finding is not in every run of the document.
#[derive(Clone, PartialEq, Debug)]
pub enum Unsure {
    /// On a path the run could not decide.
    Undecided,
    /// Only where a fact holds that the run could not decide, which this names.
    If(&'static str),
    /// After a row the run rests on ([`Diagnostic::rest`]), which this names.
    After(Rest, String),
}

impl Unsure {
    /// What a finding that would be an error is instead: possible where
    /// TeX may raise it, a note where the analysis may have caused it.
    pub fn severity(&self) -> crate::linter::Severity {
        match self {
            Unsure::After(Rest::Gap, _) => crate::linter::Severity::Info,
            _ => crate::linter::Severity::Warning,
        }
    }

    /// What ends the message of a finding that is not certain.
    pub fn note(&self) -> String {
        match self {
            Unsure::Undecided => " (on a path the run could not decide: TeX may raise it)".into(),
            Unsure::If(fact) => format!(" (only if {fact}, which the run could not decide)"),
            Unsure::After(Rest::Assumed, cause) => format!(" (holds if {cause} holds)"),
            Unsure::After(Rest::Gap, cause) => format!(" (may follow from {cause}: check that first)"),
        }
    }
}

/// The first row before the `index`th occurrence (run order) that the run rests on from there
/// ([`Diagnostic::rest`]: a limit, a cut, an engine error on an approximated path, a lost-state assumption).
/// An error after it may be its echo, not TeX's.
pub fn doubt(analysis: &Analysis, index: usize) -> Option<Unsure> {
    gap_between(analysis, 0, index)
}

/// Whether code the run did not follow (an undecided conditional whose arms were skipped, a call
/// or loop summarized, an expansion cut) lies between the `from`th and the `to`th occurrence:
/// what it wrote there is unknown.
pub fn skipped_between(analysis: &Analysis, from: usize, to: usize) -> bool {
    analysis.facts.skipped_between(from, to)
}

/// [`doubt`] between the `from`th and the `to`th occurrence: what the run
/// may have lost there (a closer an open operator waits for). A gap before
/// an assumption.
pub fn gap_between(analysis: &Analysis, from: usize, to: usize) -> Option<Unsure> {
    let rows = analysis.facts.diagnostics.iter().filter(|d| (from..=to).contains(&d.after));
    let (rest, d) =
        rows.filter_map(|d| Some((d.rest()?, d))).min_by_key(|(rest, d)| (std::cmp::Reverse(*rest), d.after))?;
    let (at, what) = (d.origin.unwrap_or(d.span), if rest == Rest::Gap { "analysis gap" } else { "assumption" });
    let place = format!("{}:{}:{}", analysis.short_name(at.file), at.line, at.col);
    Some(Unsure::After(rest, format!("the {what} at {place} ({})", d.code)))
}

pub use crate::analysis::machine::{loaded, macro_text};

pub fn first_loads(analysis: &Analysis) -> HashMap<&str, (Vec<String>, Span)> {
    let mut seen: HashMap<&str, (Vec<String>, Span)> = HashMap::default();
    for load in &analysis.facts.loads {
        if load.kind.is_package() {
            seen.entry(&load.name).or_insert_with(|| (load.options.clone(), load.span));
        }
    }
    seen
}

pub fn definition_order(analysis: &Analysis) -> HashMap<Sym, Span> {
    let mut first: HashMap<Sym, Span> = HashMap::default();
    for def in &analysis.facts.defs {
        first.entry(def.name).or_insert(def.span);
    }
    first
}

/// Whether the occurrence is a label a reference can name (`\newlabel`, zref's). Other `.aux` keys (biblatex's
/// back references) mark no place `\ref` or `\pageref` reads.
pub fn referable(o: &Occurrence) -> bool {
    o.kind == OccKind::Label && o.detail.as_deref().is_none_or(|head| matches!(head, "newlabel" | "zref@newlabel"))
}

/// The arms of undecided conditionals the occurrence stands in.
pub fn arms<'a>(analysis: &'a Analysis, o: &Occurrence) -> &'a [ControlDep] {
    analysis.graph.vertex(o.node).map_or(&[][..], |v| v.cds.as_slice())
}

pub fn labels(analysis: &Analysis) -> BTreeMap<&str, &Occurrence> {
    let mut out = BTreeMap::new();
    for occurrence in &analysis.facts.occurrences {
        if occurrence.kind == OccKind::Label {
            out.entry(occurrence.key.as_str()).or_insert(occurrence);
        }
    }
    out
}

pub fn document_start(analysis: &Analysis) -> Option<Span> {
    analysis
        .facts
        .occurrences
        .iter()
        .find(|o| o.kind == OccKind::BeginEnvironment && o.key == "document")
        .map(|o| o.span)
}

/// The command among `names` that `sym` is or, as a `\let` copy, means.
pub fn means(analysis: &Analysis, sym: Sym, names: &[&'static str]) -> Option<&'static str> {
    let meaning = analysis.env.meaning(sym);
    let own = analysis.interner.name(sym);
    names.iter().copied().find(|&n| n == own).or_else(|| {
        let same = |n: &&&str| analysis.interner.lookup(n).is_some_and(|s| analysis.env.meaning(s) == meaning);
        names
            .iter()
            .filter(|_| meaning != crate::engine::tex::Meaning::Undefined && !meaning.is_relax())
            .find(same)
            .copied()
    })
}

/// Whether the code `body` comes to a command that `wanted` accepts, by its name or meaning, followed through each
/// macro it names that `wanted` does not refuse. An alphabetic constant (`` `\. ``, tex.web § 442) is a number, not a call.
pub fn reaches(
    analysis: &Analysis,
    body: &[Token],
    wanted: &mut dyn FnMut(Sym, &crate::engine::tex::Meaning) -> Option<bool>,
) -> bool {
    let calls = |body: &[Token]| -> Vec<Sym> {
        let constant = |i: usize| i > 0 && matches!(body[i - 1].tok, Tok::Chr('`', _));
        (0..body.len()).filter(|&i| !constant(i)).filter_map(|i| body[i].cs()).collect()
    };
    let mut seen: HashSet<Sym> = HashSet::default();
    let mut work = calls(body);
    // Each macro once, so the walk ends.
    while let Some(sym) = work.pop() {
        if !seen.insert(sym) {
            continue;
        }
        let meaning = analysis.env.meaning(sym);
        match wanted(sym, &meaning) {
            Some(true) => return true,
            Some(false) => {}
            None => work.extend(meaning.as_macro().into_iter().flat_map(|m| calls(&m.replacement_text))),
        }
    }
    false
}

/// The tables and figures the run entered and left, outermost first, each with its kind: a float
/// is an environment whose code set `\@captype`, a table one that reaches `\@tabular`.
pub(crate) fn objects(analysis: &Analysis) -> Vec<(Span, Span, String)> {
    let name = |sym| analysis.interner.name(sym);
    let mut floats: HashMap<&str, String> = HashMap::default();
    for def in analysis.facts.defs.iter().filter(|d| name(d.name) == "@captype") {
        // `\captionof` in the text makes no object of the whole document
        let Some(env) = def.context.last().map(|&e| name(e)).filter(|&e| e != "document") else { continue };
        let Some(mac) = &def.mac else { continue };
        let kind = crate::engine::tex::text_of(&mac.replacement_text, &analysis.interner);
        floats.entry(env).or_insert(kind);
    }
    let mut tables: HashMap<String, bool> = HashMap::default();
    let tabular = |key: &str| {
        let Some(sym) = analysis.interner.lookup(key).filter(|_| key != "document") else { return false };
        let meaning = analysis.env.meaning(sym);
        let body = meaning.as_macro().map(|m| &m.replacement_text[..]).unwrap_or_default();
        reaches(analysis, body, &mut |sym, _| (name(sym) == "@tabular").then_some(true))
    };
    let entered = environments(analysis, |_| true);
    let kind = |key: &str| {
        let float = floats.get(key).or_else(|| floats.get(key.trim_end_matches('*'))).cloned();
        float.or_else(|| {
            let is = *tables.entry(key.to_string()).or_insert_with(|| tabular(key));
            is.then(|| "table".to_string())
        })
    };
    let mut kind = kind;
    entered.into_iter().filter_map(|(b, e, key)| Some((b, e, kind(key)?))).collect()
}

/// The environments named as `keep` wants that the run entered and left: where each began and
/// ended, outermost first.
pub fn environments(analysis: &Analysis, keep: impl Fn(&str) -> bool) -> Vec<(Span, Span, &str)> {
    let mut marks: Vec<(Span, bool, &str)> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| matches!(o.kind, OccKind::BeginEnvironment | OccKind::EndEnvironment) && keep(&o.key))
        .map(|o| (o.span, o.kind == OccKind::BeginEnvironment, o.key.as_str()))
        .collect();
    marks.sort_unstable();
    marks.dedup();
    let (mut open, mut out) = (Vec::new(), Vec::new());
    for (span, begin, key) in marks {
        if begin {
            open.push((span, key));
        } else if let Some(i) = open.iter().rposition(|(b, k): &(Span, &str)| *k == key && b.file == span.file) {
            let (b, k) = open.remove(i);
            out.push((b, span, k));
        }
    }
    out.sort_unstable();
    out
}

/// A set of [`Sym`]s as a bitmap: the rules ask after names far more often
/// than the run makes them.
#[derive(Default)]
pub struct Names(Vec<bool>);

impl Names {
    fn of(syms: impl Iterator<Item = Sym> + Clone) -> Names {
        let size = syms.clone().map(|s| s.0 as usize + 1).max().unwrap_or(0);
        let mut bits = vec![false; size];
        for sym in syms {
            bits[sym.0 as usize] = true;
        }
        Names(bits)
    }

    pub fn contains(&self, sym: Sym) -> bool {
        self.0.get(sym.0 as usize).copied().unwrap_or(false)
    }
}

/// An answer and what it hangs on ([`Index::derived`]).
pub(super) type Derived = (std::rc::Rc<dyn std::any::Any>, std::rc::Rc<super::kept::Basis>);
/// [`Derived`] by type and key.
pub(super) type Shared = HashMap<(std::any::TypeId, String), Derived>;

/// Maps the rules would each rebuild over the fact list: built once per lint run and shared via
/// [`crate::linter::Report`], lazily where a map costs more than its users.
pub struct Index<'a> {
    analysis: &'a Analysis,
    sources: &'a super::fix::Sources,
    /// Leftmost column of a load on each line it stands on.
    load_col: HashMap<(FileId, u32), u32>,
    expanded: Once<Names>,
    first_loads: Once<HashMap<&'a str, (Vec<String>, Span)>>,
    definition_order: Once<HashMap<Sym, Span>>,
    labels: Once<BTreeMap<&'a str, &'a Occurrence>>,
    label_counters: Once<crate::linter::numbering::LabelCounters<'a>>,
    bodies: Once<HashSet<Span>>,
    macros: Once<HashMap<Sym, Vec<&'a MacroDef>>>,
    ends: Once<HashMap<Span, Vec<&'a str>>>,
    document_start: Once<Option<Span>>,
    recursion: Once<Vec<Recursion>>,
    load_spans: Once<HashSet<Span>>,
    error_spans: Once<HashMap<Span, Span>>,
    unsure: Once<HashMap<Span, Option<Unsure>>>,
    sites: Once<Sites>,
    origins: RefCell<Vec<Option<bool>>>,
    live: Once<Vec<bool>>,
    looked: Once<HashSet<crate::engine::env::NodeId>>,
    objects: Once<Vec<(Span, Span, String)>>,
    /// The `.bib` databases and the style's model, for the rules on them.
    pub(crate) bib: Once<crate::linter::bibdb::Bib>,
    /// What rules read off the whole run and more than one asks for ([`Index::derived`]), by type and key.
    pub(super) derived: RefCell<Shared>,
    /// The last lint: what it read off the run stands like its findings.
    last: Option<&'a super::kept::Last<'a>>,
}

impl<'a> Index<'a> {
    pub fn of(analysis: &'a Analysis, sources: &'a super::fix::Sources) -> Index<'a> {
        Index::after(analysis, sources, None)
    }

    pub(super) fn after(
        analysis: &'a Analysis,
        sources: &'a super::fix::Sources,
        last: Option<&'a super::kept::Last<'a>>,
    ) -> Index<'a> {
        let mut load_col: HashMap<(FileId, u32), u32> = HashMap::default();
        for load in &analysis.facts.loads {
            load_col
                .entry((load.span.file, load.span.line))
                .and_modify(|col| *col = (*col).min(load.span.col))
                .or_insert(load.span.col);
        }
        Index {
            analysis,
            sources,
            load_col,
            expanded: Once::default(),
            first_loads: Once::default(),
            definition_order: Once::default(),
            labels: Once::default(),
            label_counters: Once::default(),
            bodies: Once::default(),
            macros: Once::default(),
            ends: Once::default(),
            document_start: Once::default(),
            recursion: Once::default(),
            load_spans: Once::default(),
            error_spans: Once::default(),
            unsure: Once::default(),
            sites: Once::default(),
            origins: RefCell::new(vec![None; analysis.files.len()]),
            live: Once::default(),
            looked: Once::default(),
            objects: Once::default(),
            bib: Once::default(),
            derived: RefCell::default(),
            last,
        }
    }

    /// What a rule reads off the whole run (the tables, the references by number, a command's kin), made by the
    /// first rule that asks under `key` and handed to the others of this lint: one place for all of them, where
    /// each rule that made its own paid for the whole document again.
    pub fn derived<T: 'static>(&self, key: &str, make: impl FnOnce() -> T) -> std::rc::Rc<T> {
        let id = (std::any::TypeId::of::<T>(), key.to_string());
        if let Some((found, basis)) = self.derived.borrow().get(&id) {
            self.sources.hang(basis);
            return found.clone().downcast().expect("stored under its type");
        }
        // `make` may ask for another derivation: no borrow is held meanwhile
        let (made, basis) = self.last.and_then(|last| last.shared(&id)).unwrap_or_else(|| {
            let (made, basis) = self.sources.basis(|| std::rc::Rc::new(make()));
            (made, basis)
        });
        self.sources.hang(&basis);
        self.derived.borrow_mut().insert(id, (made.clone(), basis));
        made.downcast().expect("stored under its type")
    }

    /// [`crate::queries::xref::Kin`] of `listed`, once per list.
    pub fn kin(&self, listed: &[String]) -> std::rc::Rc<crate::queries::xref::Kin> {
        self.derived(&listed.join("\n"), || crate::queries::xref::Kin::of(self.analysis, listed))
    }

    /// [`crate::queries::xref::records_set`], once.
    pub fn records_set(&self) -> std::rc::Rc<HashMap<Span, (usize, bool)>> {
        self.derived("", || crate::queries::xref::records_set(self.analysis))
    }

    /// [`written_definition`], against the prebuilt load lines.
    pub fn written_definition(&self, def: &crate::analysis::facts::Definition) -> bool {
        use crate::engine::builtins::Primitive as P;
        if self.load_col.get(&(def.span.file, def.span.line)).is_some_and(|col| *col <= def.span.col) {
            return false;
        }
        matches!(self.analysis.env.meaning(def.by).prim(), None | Some(P::Def { .. }))
    }

    /// Every name the run expanded.
    pub fn expanded(&self) -> &Names {
        self.expanded.get_or_init(self.sources, || Names::of(self.analysis.facts.expansions.iter().map(|e| e.name)))
    }

    pub fn first_loads(&self) -> &HashMap<&'a str, (Vec<String>, Span)> {
        self.first_loads.get_or_init(self.sources, || first_loads(self.analysis))
    }

    /// Each package load after that package's first, with the options the
    /// first load gave, where it stands, and that load itself. Not one whose options the package acted on
    /// again (xcolor's `table` loads colortbl then): that is neither a repetition nor a clash, unless they are the
    /// first load's. Nor one whose file was read again: LaTeX loads anew what forgot its load, as fontenc does.
    pub fn reloads(&'a self) -> impl Iterator<Item = (&'a Load, &'a [String], Span, Option<&'a Load>)> {
        let loads = &self.analysis.facts.loads;
        use crate::analysis::facts::LoadStatus;
        let acted = |l: &&Load| l.status == LoadStatus::Reconfigured && !l.options.is_empty();
        let again = |l: &&Load| l.kind.is_package() && l.status != LoadStatus::Read;
        loads.iter().filter(again).filter_map(move |load| {
            let (options, at) = self.first_loads().get(load.name.as_str()).filter(|(_, at)| *at != load.span)?;
            if acted(&load) && load.options != *options {
                return None;
            }
            let first = loads.iter().find(|l| l.span == *at && l.name == load.name);
            Some((load, options.as_slice(), *at, first))
        })
    }

    pub fn definition_order(&self) -> &HashMap<Sym, Span> {
        self.definition_order.get_or_init(self.sources, || definition_order(self.analysis))
    }

    pub fn labels(&self) -> &BTreeMap<&'a str, &'a Occurrence> {
        self.labels.get_or_init(self.sources, || labels(self.analysis))
    }

    /// The counter each label was set after.
    pub fn label_counters(&self) -> &crate::linter::numbering::LabelCounters<'a> {
        self.label_counters.get_or_init(self.sources, || crate::linter::numbering::LabelCounters::of(self.analysis))
    }

    /// The macros the document's own files define, by name.
    fn macros(&self) -> &HashMap<Sym, Vec<&'a MacroDef>> {
        self.macros.get_or_init(self.sources, || {
            let mut out: HashMap<Sym, Vec<&'a MacroDef>> = HashMap::default();
            for d in self.analysis.facts.defs.iter().filter(|d| self.own(d.span.file)) {
                d.mac.as_ref().into_iter().for_each(|m| out.entry(d.name).or_default().push(m));
            }
            out
        })
    }

    /// The environments begun or ended at a place.
    fn ends(&self) -> &HashMap<Span, Vec<&'a str>> {
        self.ends.get_or_init(self.sources, || {
            let mut out: HashMap<Span, Vec<&'a str>> = HashMap::default();
            let ends = |o: &&Occurrence| matches!(o.kind, OccKind::BeginEnvironment | OccKind::EndEnvironment);
            for o in self.analysis.facts.occurrences.iter().filter(ends) {
                let names = out.entry(o.span).or_default();
                if !names.contains(&o.key.as_str()) {
                    names.push(&o.key);
                }
            }
            out
        })
    }

    /// The places of every token of the document's own macro bodies: also those kept under a name made from the
    /// document's (`\\x` of an optional argument, xparse's `\x code`). A text a command stored under a name of its own
    /// (a title, a hook's code) is none.
    pub fn bodies(&self) -> &HashSet<Span> {
        self.bodies.get_or_init(self.sources, || {
            let name = |d: &crate::analysis::facts::Definition| self.analysis.interner.name(d.name);
            let defs = || self.analysis.facts.defs.iter().filter(|d| self.own(d.span.file));
            let spelled: HashSet<&str> = defs().filter(|d| d.spelled).map(name).collect();
            let from = |name: &str| spelled.contains(name.trim_start_matches('\\').split(' ').next().unwrap_or(name));
            defs()
                .filter(|d| d.spelled || from(name(d)))
                .filter_map(|d| d.mac.as_ref())
                .flat_map(|m| m.replacement_text.iter().map(|t| t.span))
                .collect()
        })
    }

    /// Where a macro body of the document's holds the command `o` came from, which the call at `o` runs, itself or
    /// through others of its macros. A body command read before that call has no part in `o`.
    pub fn in_body(&self, o: &Occurrence) -> Option<Span> {
        let at = [Some(o.span), o.expanded].into_iter().flatten().find(|s| self.bodies().contains(s))?;
        let calls: Vec<(Sym, Span)> = o.site.into_iter().chain(o.call).collect();
        let mut names: Vec<Sym> = calls.iter().map(|c| c.0).collect();
        // `\begin{x}` runs `\x`, and `\end{x}` runs `\endx`
        for name in calls.iter().filter_map(|c| self.ends().get(&c.1)).flatten() {
            names.extend(["", "end"].iter().filter_map(|k| self.analysis.interner.lookup(&format!("{k}{name}"))));
        }
        let mut seen: HashSet<Sym> = HashSet::default();
        while let Some(name) = names.pop() {
            if !seen.insert(name) {
                continue;
            }
            for text in self.macros().get(&name).into_iter().flatten().map(|m| &m.replacement_text) {
                if text.iter().any(|t| t.span == at) {
                    return Some(at);
                }
                names.extend(text.iter().filter_map(|t| t.cs()));
            }
        }
        None
    }

    /// Every place that may hold the command `o` came from, the call first, then the command of the call's own text
    /// (in a frame's body), then the text of a macro or a hook.
    pub fn stands(&self, o: &Occurrence) -> impl Iterator<Item = Span> {
        [Some(o.span), o.site.map(|s| s.1), o.expanded].into_iter().flatten()
    }

    /// Where the command `o` came from stands in a text the document wrote before the call that ran it and no macro
    /// body holds: a hook's code run by `\begin{document}`, a title set by `\maketitle`.
    pub fn stored(&self, o: &Occurrence) -> Option<Span> {
        let call = o.call.map(|c| c.1).filter(|at| self.own(at.file))?;
        let later = |at: &Span| at.file == call.file && !at.before(call.line, call.col);
        o.expanded.filter(|at| self.own(at.file) && !later(at) && !self.bodies().contains(at))
    }

    /// The document call an occurrence came out of, when its own text is
    /// not the document's: a macro body or a package's code.
    pub fn call(&self, o: &Occurrence) -> Option<(Sym, Span)> {
        let foreign = !self.own(o.span.file) || self.bodies().contains(&o.span);
        // The innermost command of the call's own text (`\begin{nb}` inside
        // `\sbox{…}{…}`) is closer than the call, for an occurrence at it too.
        let outer = o.call.is_some_and(|(_, at)| at == o.span);
        let inner = o.site.filter(|(_, at)| (foreign || outer) && *at != o.span && self.own(at.file));
        inner.or(o.call.filter(|(_, at)| foreign && *at != o.span && self.own(at.file)))
    }

    pub fn document_start(&self) -> Option<Span> {
        *self.document_start.get_or_init(self.sources, || document_start(self.analysis))
    }

    /// The outermost table or figure around `span`, as `table@line:col`:
    /// findings on one object share it.
    pub fn group(&self, span: Span) -> Option<String> {
        let objects = self.objects.get_or_init(self.sources, || objects(self.analysis));
        let (begin, _, kind) = objects.iter().find(|(b, e, _)| b.file == span.file && (*b..=*e).contains(&span))?;
        Some(format!("{kind}@{}:{}", begin.line, begin.col))
    }

    /// [`Analysis::recursion`] runs two strongly-connected-component passes
    /// over the call graph, and several rules want the same answer.
    pub fn recursion(&self) -> &[Recursion] {
        self.recursion.get_or_init(self.sources, || self.analysis.recursion())
    }

    pub fn load_spans(&self) -> &HashSet<Span> {
        self.load_spans.get_or_init(self.sources, || self.analysis.facts.loads.iter().map(|l| l.span).collect())
    }

    /// The places of errors, and of the macro body commands they came from, each with the place it is reported at.
    pub fn error_spans(&self) -> &HashMap<Span, Span> {
        self.error_spans.get_or_init(self.sources, || {
            let errors = self.analysis.facts.occurrences.iter().filter(|o| is_error(self.analysis, o));
            let mut places: HashMap<Span, Span> = HashMap::default();
            for o in errors {
                let body = self.in_body(o).filter(|at| *at != o.span);
                // code kept in a hook runs from `\begin{document}`
                let hook = o.expanded.filter(|at| Some(o.span) == self.document_start() && self.own(at.file));
                [Some(o.span), body, hook].into_iter().flatten().for_each(|at| _ = places.entry(at).or_insert(o.span));
            }
            places
        })
    }

    /// Why an error at `span` is not in every run, if it is not: the facts recorded there (an occurrence, an engine
    /// error's row, an undefined name), each certain or not ([`Unsure`]). A certain error fact backs every finding
    /// at its place.
    pub fn unsure(&self, span: Span) -> Option<&Unsure> {
        let a = self.analysis;
        let build = || {
            // The first gap and the first assumption in run order. A finding
            // at such a row's own place reports the row: it does not rest on it.
            let first = |rest| {
                let rows = a.facts.diagnostics.iter().filter(|d| d.rest() == Some(rest));
                let d = rows.min_by_key(|d| d.after)?;
                let row = a.facts.diagnostics.iter().position(|r| std::ptr::eq(r, d))?;
                Some(((d.after, row, d.uses), [Some(d.span), d.origin], gap_between(a, 0, d.after)?))
            };
            let firsts = [first(Rest::Gap), first(Rest::Assumed)];
            // a file that is not there is missing whatever an earlier gap hid
            let lacks = |d: &&crate::analysis::facts::Diagnostic| {
                d.code.meaning().reach == crate::analysis::facts::Reach::Lacks
            };
            let lacking: crate::fixed::HashSet<Span> =
                a.facts.diagnostics.iter().filter(lacks).map(|d| d.span).collect();
            let mut at: HashMap<Span, Option<Unsure>> = HashMap::default();
            // `index`: the occurrences before the fact, and for a row its place among the rows. `met`: an expansion's place.
            let mut fact = |span: Span, error: bool, certain: bool, index: (usize, Option<usize>), met: usize| {
                let rests = |((after, row, asked), own, _): &&((usize, usize, usize), [Option<Span>; 2], Unsure)| {
                    index.1.map_or(*after <= index.0, |at| *row < at)
                        && *asked <= met
                        && !own.contains(&Some(span))
                        && !lacking.contains(&span)
                };
                let after = || firsts.iter().flatten().find(rests).map(|(_, _, u)| u.clone());
                match if certain { after() } else { Some(Unsure::Undecided) } {
                    None if error => _ = at.insert(span, None),
                    None => {}
                    unsure => _ = at.entry(span).or_insert(unsure),
                }
            };
            let occurrences = &a.facts.occurrences;
            for (i, o) in occurrences.iter().enumerate() {
                fact(o.span, is_error(a, o), o.certain, (i, None), usize::MAX);
            }
            let exact =
                |d: &&crate::analysis::facts::Diagnostic| d.severity == crate::analysis::facts::Severity::Warning;
            for (row, d) in a.facts.diagnostics.iter().enumerate().filter(|(_, d)| exact(d)) {
                [Some(d.span), d.origin]
                    .into_iter()
                    .flatten()
                    .for_each(|span| fact(span, true, true, (d.after, Some(row)), usize::MAX));
            }
            use crate::analysis::facts::MeaningKind::Undefined;
            // Expansions and vertices come in run order. An undefined name has no vertex, so the occurrences before
            // the next expansion with one bound those before it. An expansion under an undecided conditional is
            // also unsure: its place differs per run.
            let mut index = usize::MAX;
            for (met, e) in a.facts.expansions.iter().enumerate().rev() {
                index = e.node.map_or(index, |n| occurrences.partition_point(|o| o.node <= n));
                fact(e.span, e.meaning == Undefined, e.cds.is_empty(), (index, None), met);
            }
            at
        };
        self.unsure.get_or_init(self.sources, build).get(&span)?.as_ref()
    }

    /// Whether `file` is the document's own ([`Analysis::project_file`], which compares
    /// whole paths), kept per file rather than asked per finding.
    pub fn own(&self, file: FileId) -> bool {
        let own = || self.analysis.project_file(file);
        self.origins.borrow_mut().get_mut(file as usize).map_or_else(own, |slot| *slot.get_or_insert_with(own))
    }

    /// `document` or `library`, as [`crate::queries::query::origin`] names [`Self::own`].
    pub fn origin(&self, file: FileId) -> &'static str {
        if self.own(file) { "document" } else { "library" }
    }

    /// Whether the document wrote `def`: made outside any package, by a
    /// command the document wrote, under a name its own files hold.
    pub fn own_definition(&self, def: &crate::analysis::facts::Definition) -> bool {
        def.package.is_none() && def.spelled && self.written_definition(def)
    }

    /// Whether what `def` made may be read: its graph vertex is live.
    pub fn used_definition(&self, def: &crate::analysis::facts::Definition) -> bool {
        let live = self.live.get_or_init(self.sources, || live_vertices(self));
        live.get(def.node.index()).copied().unwrap_or(true)
    }

    /// Whether anything read the meaning of `def` without running it: a test, `\meaning`, a `\let`.
    pub fn looked_at(&self, def: &crate::analysis::facts::Definition) -> bool {
        use crate::analysis::graph::{EdgeKind, VertexTag};
        let graph = &self.analysis.graph;
        let read = self.looked.get_or_init(self.sources, || {
            let uses = (0..graph.len()).map(crate::engine::env::NodeId::at);
            let uses = uses.filter(|&v| graph.vertex(v).is_some_and(|v| v.tag == VertexTag::Use));
            let reads = uses.flat_map(|v| graph.outgoing(v)).filter(|(_, kind)| kind.intersects(EdgeKind::READS));
            reads.map(|&(to, _)| to).collect()
        });
        read.contains(&def.node)
    }

    /// Whether another name the same call defined calls `def`, which makes
    /// `def` that name's implementation rather than a definition of its own:
    /// `\newcommand` writes both `\fe` and its `\\fe`.
    pub fn implements_sibling(&self, def: &crate::analysis::facts::Definition) -> bool {
        let sites = self.sites.get_or_init(self.sources, || Sites::of(self.analysis));
        sites.group(def.span, def.by).any(|i| {
            let other = &self.analysis.facts.defs[i];
            other.name != def.name
                && other.mac.as_ref().is_some_and(|m| m.replacement_text.iter().any(|t| t.cs() == Some(def.name)))
        })
    }
}

/// The definitions grouped by the call that made them, as a chain through
/// `next` so that the common one-definition site costs no allocation.
struct Sites {
    head: HashMap<(Span, Sym), u32>,
    next: Vec<u32>,
}

impl Sites {
    fn of(analysis: &Analysis) -> Sites {
        let defs = &analysis.facts.defs;
        let mut head: HashMap<(Span, Sym), u32> = HashMap::with_capacity_and_hasher(defs.len(), Default::default());
        let mut next = vec![u32::MAX; defs.len()];
        for (i, def) in defs.iter().enumerate().rev() {
            next[i] = head.insert((def.span, def.by), i as u32).unwrap_or(u32::MAX);
        }
        Sites { head, next }
    }

    fn group(&self, span: Span, by: Sym) -> impl Iterator<Item = usize> {
        let mut at = self.head.get(&(span, by)).copied().unwrap_or(u32::MAX);
        std::iter::from_fn(move || {
            let i = (at != u32::MAX).then_some(at as usize)?;
            at = self.next[i];
            Some(i)
        })
    }
}

/// The dependency-graph vertices a real read reaches: the least fixpoint of
/// "live" over the graph's edges (a reader depends on what it reads).
///
/// A call, a test and a value are live.  A definition is live when a live
/// vertex reads it, and then so is what it is defined by: its body, whose
/// mentions it reads, and for `\let` the read of the meaning it copies.  A
/// definition the document did not write is live whatever reads it, since
/// the package that made it may read it later (`\lstset`'s literate text).
/// The check a definer makes of the name it redefines (`\renewcommand`) is no use of it, unless it prints the text
/// (`\meaning` in `\@onelevel@sanitize`, `\patchcmd`): what it defines is made of that.
fn live_vertices(index: &Index) -> Vec<bool> {
    use crate::analysis::graph::{EdgeKind, VertexTag};
    let graph = &index.analysis.graph;
    let own: HashSet<crate::engine::env::NodeId> =
        index.analysis.facts.defs.iter().filter(|def| index.own_definition(def)).map(|def| def.node).collect();
    let env = &index.analysis.env;
    let defs = &index.analysis.facts.defs;
    let ours: HashSet<Sym> = defs.iter().filter(|d| index.own(d.span.file)).map(|d| d.name).collect();
    // a test stands at the name or at the definer's call (`\ifcsname` in `\renewcommand`)
    let call = |def: &crate::analysis::facts::Definition| {
        let made = graph.outgoing(def.node).iter().filter(|(_, kind)| kind.intersects(EdgeKind::SIDE_EFFECT_ON_CALL));
        let by = made.filter_map(|(to, _)| graph.vertex(*to)).find(|v| v.name == def.by);
        by.filter(|_| !ours.contains(&def.by)).map(|v| (v.span, def.name))
    };
    let checked: HashSet<(Span, Sym)> = (defs.iter())
        .filter(|def| own.contains(&def.node) && !matches!(env.meaning(def.by).prim(), Some(Primitive::Def { .. })))
        .flat_map(|def| [Some((def.span, def.name)), call(def)])
        .flatten()
        .collect();
    let own_check = |v: crate::engine::env::NodeId| {
        graph.vertex(v).is_some_and(|v| v.tag == VertexTag::Use && checked.contains(&(v.span, v.name)))
            && !graph.outgoing(v).iter().any(|(_, kind)| kind.intersects(EdgeKind::DEFINED_BY))
    };
    let tag = |v: crate::engine::env::NodeId| graph.vertex(v).map(|v| v.tag);
    let definition = |v: crate::engine::env::NodeId| tag(v) == Some(VertexTag::VariableDefinition);
    // The reads a definition is made of: live only with it.
    let mut made_of = vec![false; graph.len()];
    for v in (0..graph.len()).map(crate::engine::env::NodeId::at).filter(|&v| definition(v)) {
        for &(to, kind) in graph.outgoing(v) {
            if kind.intersects(EdgeKind::DEFINED_BY) {
                made_of[to.index()] = true;
            }
        }
    }
    let mut live = vec![false; graph.len()];
    let mut work: Vec<crate::engine::env::NodeId> = (0..graph.len())
        .map(crate::engine::env::NodeId::at)
        .filter(|&v| match tag(v) {
            Some(VertexTag::VariableDefinition) => !own.contains(&v),
            Some(VertexTag::MacroDefinition) | None => false,
            Some(_) => !made_of[v.index()] && !own_check(v),
        })
        .collect();
    for &v in &work {
        live[v.index()] = true;
    }
    while let Some(v) = work.pop() {
        // A definition passes life on to what makes it, a reader to what it reads.
        let follow = if definition(v) { EdgeKind::DEFINED_BY } else { EdgeKind::READS };
        for &(to, kind) in graph.outgoing(v) {
            if kind.intersects(follow) && !std::mem::replace(&mut live[to.index()], true) {
                work.push(to);
            }
        }
    }
    live
}

/// A runaway (tex.web §§ 336, 396) in library code whose unclosed text is the document's own: the call at the
/// diagnostic's origin opens a `{` that the file or paragraph ends inside. The message names that call.
pub fn own_runaway(analysis: &Analysis, d: &crate::analysis::facts::Diagnostic) -> Option<(Span, String)> {
    let at = d.origin.filter(|_| d.code == Code::RunawayArgument && !analysis.project_file(d.span.file))?;
    let text = crate::project::overlay::read_to_string(analysis.file_path(at.file)?).ok()?;
    let start = text.split_inclusive('\n').take(usize::try_from(at.line).ok()?.checked_sub(1)?).map(str::len).sum();
    let rest = &text[start + crate::engine::source::byte_of_col(&text[start..], at.col)..];
    let name: String = rest.chars().skip(1).take_while(|c| c.is_ascii_alphabetic() || *c == '@').collect();
    let mut chars = rest.chars().skip(1 + name.len());
    // Its arguments: `[…]` and `{…}` groups, up to a `}` that closes the
    // last one opened. Only a macro not `\long` ends at a blank line.
    let par = d.message.starts_with("Paragraph ended");
    let (mut depth, mut blank) = (0u32, false);
    let end = loop {
        let Some(c) = chars.next() else {
            if depth == 0 {
                return None;
            }
            break "the file ends inside it";
        };
        match c {
            '\n' if depth > 0 && blank && par => break "the paragraph ends inside it",
            '%' => {
                chars.by_ref().find(|&c| c == '\n');
                blank = true;
                continue;
            }
            '\n' => blank = true,
            c if c.is_whitespace() => continue,
            '[' if depth == 0 => {
                chars.by_ref().find(|&c| c == ']');
            }
            '{' => depth += 1,
            '}' if depth > 0 => depth -= 1,
            '\\' if depth > 0 => {
                chars.next();
            }
            _ if depth == 0 => return None,
            _ => {}
        }
        blank &= c == '\n';
    };
    let first = d.message.split(':').next().unwrap_or(&d.message);
    Some((at, format!("{}: the argument of `\\{name}` opened here never closes, {end}", first.trim_end())))
}

/// The installed package that, with what it loads, defines `name` (no backslash), per the cached index of what
/// each file defines ([`crate::caches::exports`]). It is a proposal the user accepts, never applied alone.
/// Completion offers the same package ([`crate::caches::exports::Exports::package_for`]): of several, the most
/// loaded, so `\includegraphics` is graphicx's.
pub fn providing_package(analysis: &Analysis, name: &str) -> Option<String> {
    let index = exports(analysis)?;
    let pick = index.package_for(name);
    // A package defining it through a definer this run never saw (url's `\DeclareUrlCommand`) says so in its own
    // run: at most `limits.provider_probes`, most loaded first.
    let tries = analysis.settings.limits.provider_probes as usize;
    // The index's own pick is checked too: a `\def\foo` in a macro body (pdfpages) is no definition a load makes.
    let proposed = index.proposed(name, pick.as_deref());
    // and must load clean under the document's class: beamer's `beamerbasetheorems` defines `theorem`, which an
    // article cannot load.
    let defines = |p: &String| defines(analysis, p, name);
    // A proposal needs its run's word. The index's pick stands unless its run refutes it: one the clock stopped
    // refutes nothing.
    let found = first_defining(proposed.into_iter().take(tries).map(|p| (defines(&p), p)));
    found.or_else(|| pick.filter(|p| matches!(defines(p), (true, _) | (_, true))))
}

/// Whether `package` loads clean and then holds a `name` of its own, and whether the clock stopped its run, which
/// leaves that open.
fn defines(analysis: &Analysis, package: &str, name: &str) -> (bool, bool) {
    let run = probe(analysis, &[], package, "");
    (run.clean && run.own.contains(name), run.timed)
}

/// Whether the index's word that `package` defines `name` stands: its own run does not refute it. The index knows
/// the installed file, and the project may have one of that name.
pub fn defines_still(analysis: &Analysis, package: &str, name: &str) -> bool {
    // one that could not be tried refutes nothing
    defines(analysis, package, name).0 || probe(analysis, &[], package, "").absent
}

/// The first of `runs`, each `((defines, timed), package)`, that defines the name. None where the clock stopped one
/// before it: that one was preferred and its verdict is open, so the machine's load never changes a pick.
fn first_defining(mut runs: impl Iterator<Item = ((bool, bool), String)>) -> Option<String> {
    runs.find(|&((defines, timed), _)| defines || timed).and_then(|((defines, _), p)| defines.then_some(p))
}

/// The installed packages that define `name` and all that `package` defines ([`Exports::wider`]).
///
/// [`Exports::wider`]: crate::caches::exports::Exports::wider
pub fn wider_packages(analysis: &Analysis, package: &str, name: &str) -> Vec<String> {
    exports(analysis).map_or(Vec::new(), |e| e.wider(package, name))
}

/// The package documents load to get `package`, where that is another one ([`Exports::whole`]): graphicx for graphics.
///
/// [`Exports::whole`]: crate::caches::exports::Exports::whole
pub fn whole_package(analysis: &Analysis, package: &str) -> Option<String> {
    exports(analysis)?.whole(package).map(str::to_string)
}

/// The package to offer for `name` of `package`: one that has all of it and is loaded more (xcolor for color, not amstex
/// for amsfonts), else the one it is a part of ([`whole_package`]).
fn instead(index: &crate::caches::exports::Exports, package: &str, name: &str) -> Option<String> {
    let loads = |p: &str| index.load_count(&package_file(p));
    let wider = index.wider(package, name).into_iter().find(|p| loads(p) > loads(package));
    wider.or_else(|| index.whole(package).map(str::to_string))
}

/// What one probe run said: whether its call ran clean, and the names the probed package's own
/// files define (the package, or a file it reads itself, never one another package reads) and
/// the run still holds at its end.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Probed {
    clean: bool,
    /// The package's file was not there to load (a bundle that fetches on demand), or the clock
    /// stopped the probe: the call untried.
    absent: bool,
    /// The clock stopped the probe: its verdict is open. It refutes nothing, and no package after it
    /// in an order of preference wins over it, so the machine's load never changes a pick. Never kept.
    #[serde(skip)]
    timed: bool,
    /// The package's own file was not there (a bundle not fetched yet): fetched, it can be tried. Never kept.
    #[serde(skip)]
    missing: bool,
    own: std::sync::Arc<HashSet<String>>,
    /// Every name the package's files defined during the run, in a group too.
    made: std::sync::Arc<HashSet<String>>,
    /// The limit that stopped the run: its verdict is no answer, and the rule says what it left unchecked.
    cut: Option<String>,
}

/// The file a LaTeX "File `⟨name⟩' not found" error names: a lookup that found nothing, not a
/// fault of the code that made it.
pub fn missing_file(message: &str) -> Option<&str> {
    let rest = &message[message.find("File `")? + "File `".len()..];
    Some(&rest[..rest.find("' not found")?])
}

/// Whether one of the packages `chosen` defines `name` while `call` runs (tikz's `\\node`, set only inside
/// `tikzpicture`). No index lists it as an export, but the name is that package's. `Err`: not checked, as one of
/// them is untried ([`Probed::absent`]), so it may define it; with the packages whose files were not there to
/// load (the playground fetches them, then asks again), none where a clock stopped the probe.
pub fn defined_by(analysis: &Analysis, chosen: &[String], name: &str, call: &str) -> Result<bool, Vec<String>> {
    made_by(chosen.iter().map(|p| (p.as_str(), probe(analysis, &[], p, call))), name)
}

/// [`defined_by`] over the probes of the chosen packages, in order.
fn made_by<'a>(probes: impl IntoIterator<Item = (&'a str, Probed)>, name: &str) -> Result<bool, Vec<String>> {
    let (mut untried, mut missing) = (false, Vec::new());
    for (package, run) in probes {
        if run.made.contains(name) {
            return Ok(true);
        }
        untried |= run.absent;
        if run.missing {
            missing.push(package.to_string());
        }
    }
    if untried { Err(missing) } else { Ok(false) }
}

/// A document of the run's class that loads `with`, then `package`, and makes `call`, run once per
/// process for that text and the settings it runs under. Its step limits decide; one the clock
/// (`limits.probe_seconds`) stopped is [`Probed::timed`], kept by nobody.
fn probe(analysis: &Analysis, with: &[String], package: &str, call: &str) -> Probed {
    probe_beside(analysis, with, package, "", call)
}

/// [`probe`] with `own` in the preamble after the loads: definitions of the document's.
fn probe_beside(analysis: &Analysis, with: &[String], package: &str, own: &str, call: &str) -> Probed {
    let loads = loads(with, package);
    let text = trial(class_of(analysis), &loads, own, call);
    let settings = crate::caches::document::probing(&analysis.settings);
    let roots = &analysis.distribution.roots;
    match OPEN.with_borrow(Clone::clone) {
        Plan::Off if crate::analysis::probe::leaves_trials() => {
            return crate::caches::document::known(&text, roots, &settings).unwrap_or_else(|| {
                LEFT.set(LEFT.get() + 1);
                Probed::open()
            });
        }
        Plan::Off => {}
        Plan::Open(_) => return Probed::open(),
        Plan::Ahead => {
            return crate::caches::document::known(&text, roots, &settings).unwrap_or_else(|| {
                // one beside definitions of the document's is no other ask's: left to this one
                if own.is_empty() {
                    OPEN.set(Plan::Open(Trial { loads, call: call.into() }));
                }
                Probed::open()
            });
        }
    }
    let run = || crate::util::progress::trial(|| crate::analyze(&text, None, &settings));
    let probed = trial_once(&text, roots, &settings, run, |run| judge(run, &loads));
    if probed.timed || probed.missing {
        crate::util::seen::note(crate::util::seen::OPEN);
    }
    if let Some(why) = &probed.cut {
        let what = match call {
            _ if !own.is_empty() => format!("whether `{package}` leaves the document's own names"),
            "" => format!("whether `{package}` defines the names asked for"),
            call => format!("whether `{package}` takes `{call}`"),
        };
        let gap =
            crate::analysis::probe::Unchecked { at: None, what, why: why.clone(), cut: true, clock: probed.timed };
        crate::analysis::probe::unchecked(gap);
    }
    probed
}

/// The first installed class the run loads, else LaTeX's standard one. A class of the document's own loads its whole
/// preamble, the package tried among it.
fn class_of(analysis: &Analysis) -> &str {
    use crate::engine::builtins::LoadKind;
    let installed = |l: &&Load| l.kind == LoadKind::Class && l.file.is_some_and(|f| !analysis.project_file(f));
    analysis.facts.loads.iter().find(installed).map_or("article", |l| l.name.as_str())
}

/// What a trial of `package` beside `with` loads. One among them stays in its place: the trials of all of them are one.
fn loads(with: &[String], package: &str) -> Vec<String> {
    let mut loads = with.to_vec();
    if with.iter().all(|p| p != package) {
        loads.push(package.into());
    }
    loads
}

/// The document of one trial ([`probe`]).
fn trial(class: &str, loads: &[String], own: &str, call: &str) -> String {
    let loads: String = loads.iter().map(|p| format!("\\usepackage{{{p}}}\n")).collect();
    format!("\\documentclass{{{class}}}\n{loads}{own}\\begin{{document}}\n{call}\n\\end{{document}}\n")
}

/// [`crate::caches::document::once`] for a trial: one the clock stopped says nothing to keep, yet stands for this
/// process. Each asker ran it again, three times the clock's limit in one lint.
fn trial_once(
    text: &str,
    roots: &[std::path::PathBuf],
    settings: &crate::project::config::Config,
    run: impl FnOnce() -> Analysis,
    judge: impl FnOnce(&Analysis) -> (Probed, bool),
) -> Probed {
    let probed = crate::caches::document::once(text, roots, settings, run, judge);
    // one stopped as unwanted was not tried at all
    if probed.timed && !crate::analysis::probe::unwanted() {
        crate::caches::document::remember(text, roots, settings, &probed);
    }
    probed
}

/// The package or class `file` belongs to: the nearest up its chain of loads.
fn owner(run: &Analysis, mut file: FileId) -> Option<&str> {
    for _ in 0..run.files.len() {
        let path = &run.files.get(usize::from(file))?.path;
        let name = path.rsplit('/').next().unwrap_or(path);
        if name.is_load_file() {
            return Some(name);
        }
        file = run.facts.loads.iter().find(|l| l.file == Some(file))?.span.file;
    }
    None
}

/// The definitions the files of `package` make in this run.
fn defs_from<'r>(run: &'r Analysis, package: &str) -> impl Iterator<Item = &'r Definition> {
    let own = package_file(package);
    let files: HashSet<FileId> = (0..run.files.len())
        .filter_map(|f| FileId::try_from(f).ok())
        .filter(|&f| owner(run, f) == Some(own.as_str()))
        .collect();
    run.facts.defs.iter().filter(move |d| files.contains(&d.span.file))
}

/// The errors a run may raise and the warnings its classes and packages print.
fn complaints(run: &Analysis) -> std::collections::BTreeSet<String> {
    let warns = |o: &&Occurrence| o.kind == OccKind::Message && o.key.contains(" Warning: ");
    let warnings = run.facts.occurrences.iter().filter(warns).map(|o| o.key.clone());
    run.facts.raised.iter().map(|e| e.text.clone()).chain(warnings).collect()
}

/// What the document's loads leave in some order of them, run without the rest of the document.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Ordered {
    complaints: std::collections::BTreeSet<String>,
    /// The names several files define, each with the file whose definition holds at the end.
    holds: std::collections::BTreeMap<String, String>,
    /// The run reached its end.
    whole: bool,
}

impl Ordered {
    fn of(run: &Analysis) -> Ordered {
        let mut makers: crate::fixed::HashMap<Sym, Vec<&str>> = Default::default();
        let mut lasting: Vec<&Definition> = run.facts.defs.iter().filter(|d| d.global || d.depth == 0).collect();
        lasting.sort_by_key(|d| d.node);
        for definition in lasting {
            let maker = owner(run, definition.span.file).filter(|_| definition.certain).unwrap_or_default();
            makers.entry(definition.name).or_default().push(maker);
        }
        let shared = makers.into_iter().filter(|(_, by)| by.iter().any(|maker| *maker != by[0]));
        let held = |(name, by): (Sym, Vec<&str>)| Some((run.interner.name(name).to_string(), by.last()?.to_string()));
        Ordered { complaints: complaints(run), holds: shared.filter_map(held).collect(), whole: !run.stopped() }
    }
}

/// Whether `package`'s definition of `name` holds once the document's class and packages are loaded as `loads`
/// orders them, with no error or warning the document lacks. `false` where the run of them does not tell.
pub fn holds_in_order(analysis: &Analysis, loads: &[&Load], package: &str, name: &str) -> bool {
    use crate::caches::document::{known, once, probing};
    let request = |l: &&Load| {
        let command = if l.kind == crate::engine::builtins::LoadKind::Package { "usepackage" } else { "documentclass" };
        let date = l.required.as_ref().map_or_else(String::new, |date| format!("[{date}]"));
        format!("\\{command}[{}]{{{}}}{date}\n", l.options.join(","), l.name)
    };
    let preamble: String = loads.iter().map(request).collect();
    let text = format!("{preamble}\\begin{{document}}\n\\end{{document}}\n");
    let mut settings = probing(&analysis.settings);
    // the project's own packages stand beside the document
    settings.search_paths.extend(analysis.main_path().parent().map(std::path::Path::to_path_buf));
    let roots = &analysis.distribution.roots;
    let ordered = if crate::analysis::probe::leaves_trials() {
        known(&text, roots, &settings).unwrap_or_else(|| {
            LEFT.set(LEFT.get() + 1);
            Ordered::default()
        })
    } else {
        let run = || crate::util::progress::trial(|| crate::analyze(&text, None, &settings));
        let timed = |run: &Analysis| run.limits.iter().any(|l| l.key == "seconds");
        once(&text, roots, &settings, run, |run| (Ordered::of(run), !timed(run) && !crate::analysis::probe::unwanted()))
    };
    ordered.whole
        && ordered.complaints.is_subset(&complaints(analysis))
        && ordered.holds.get(name).is_some_and(|file| *file == package_file(package))
}

/// What the run of a [`trial`] of `loads` says, and whether another may take its word. The names are the last load's.
fn judge(run: &Analysis, loads: &[String]) -> (Probed, bool) {
    let package = loads.last().map_or("", String::as_str);
    // a file the probe's document does not have (`example-image` where the playground's bundle
    // has not fetched it) says nothing about whether the package takes the call
    let fault = |e: &crate::analysis::facts::RaisedError| e.certain && missing_file(&e.text).is_none();
    let clean = !run.exhausted
        && !run.facts.raised.iter().any(fault)
        && !run.facts.diagnostics.iter().any(|d| d.code == Code::MissingEnd);
    let made: HashSet<Sym> = defs_from(run, package).map(|d| d.name).collect();
    let all = std::sync::Arc::new(made.iter().map(|&s| run.interner.name(s).to_string()).collect::<HashSet<_>>());
    let held = made.into_iter().filter(|&s| !matches!(run.env.meaning(s), crate::engine::tex::Meaning::Undefined));
    let own = std::sync::Arc::new(held.map(|s| run.interner.name(s).to_string()).collect::<HashSet<_>>());
    let absent = run.facts.loads.iter().any(|l| {
        loads.contains(&l.name) && l.kind.is_package() && l.status == crate::analysis::facts::LoadStatus::NotFound
    });
    // A probe a limit stopped is untried: it says nothing of what the package does.
    let hit = run.limits.iter().rfind(|l| matches!(l.key, "seconds" | "memory")).or(run.limits.last());
    // named as the user sets them: the probe's own clock and steps
    let named = |key: &str| match key {
        "seconds" => "probe_seconds".to_string(),
        "steps" => "provider_steps".to_string(),
        key => key.to_string(),
    };
    let cut =
        run.stopped().then(|| hit.map_or("a limit".into(), |l| format!("limits.{} = {}", named(l.key), l.shown())));
    // One the clock stopped says how loaded the machine was: for this ask only, a later one runs it again.
    let timed = run.limits.iter().any(|l| l.key == "seconds");
    let probed = Probed {
        clean: clean && cut.is_none(),
        absent: absent || cut.is_some(),
        missing: absent,
        own,
        made: all,
        cut,
        timed,
    };
    // Nor does one stopped as unwanted say what the package does, nor one whose package was not there yet.
    (probed, !timed && !absent && !crate::analysis::probe::unwanted())
}

impl Probed {
    /// The answer to a trial not made yet: a search it is asked in ends.
    fn open() -> Probed {
        crate::util::seen::note(crate::util::seen::OPEN);
        let (own, made) = Default::default();
        Probed { clean: false, absent: true, timed: true, missing: false, own, made, cut: None }
    }
}

/// What a trial tries ([`probe`]).
#[derive(Clone, PartialEq, Eq, Hash)]
struct Trial {
    loads: Vec<String>,
    call: String,
}

/// Whether trials are made as they are asked for, or [`ahead`] looks for the first one still to make.
#[derive(Clone, Default)]
enum Plan {
    #[default]
    Off,
    Ahead,
    Open(Trial),
}

thread_local!(static OPEN: std::cell::RefCell<Plan> = const { std::cell::RefCell::new(Plan::Off) });

thread_local!(static LEFT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });

/// How many trials this thread left so far ([`crate::analysis::probe::leaving_trials`]): an answer that raised it is a
/// guess, and stands open.
pub fn left() -> u64 {
    LEFT.get()
}

/// Whether an ask made now only plans trials ([`ahead`]): the next one may find them answered.
pub(crate) fn planning() -> bool {
    OPEN.with_borrow(|plan| !matches!(plan, Plan::Off))
}

/// Plans no more when it goes, as when an ask unwinds.
struct Planned;

impl Drop for Planned {
    fn drop(&mut self) {
        OPEN.set(Plan::Off);
    }
}

/// The most trials run side by side: each loads the kernel and holds a document of its own.
const SIDE_BY_SIDE: usize = 4;

/// Makes the trials `ask` of each of `asks` will want, so that it finds them answered. Which those are hangs on
/// answers, so each round runs the first open one of every ask. The trials of one package follow each other from one
/// load of it, and packages go side by side. `call`: the call an ask tries once a package is found, run with the search.
/// The asks still decide: a trial no one may keep (its clock ran out) they make themselves. None is made where they are
/// left.
pub fn ahead<A>(analysis: &Analysis, asks: &[A], ask: impl Fn(&A), call: impl Fn(&A) -> Option<String>) {
    use crate::project::overlay;
    if crate::analysis::probe::leaves_trials() {
        return;
    }
    let settings = crate::caches::document::probing(&analysis.settings);
    let (class, roots) = (class_of(analysis), &analysis.distribution.roots);
    // A thread that finds no kernel in the cache builds its own, and one whose work may be stopped is asked here.
    let alone = crate::analysis::probe::held_here() || crate::caches::format::enabled_cache_dir(&settings).is_none();
    let workers = if alone { 1 } else { analysis.settings.limits.workers(SIDE_BY_SIDE) };
    let (started, encoding) = (crate::analysis::probe::run_started(), crate::engine::source::encoding());
    let mut asked: HashSet<Trial> = HashSet::default();
    let mut loads = 0;
    let mut asks: Vec<&A> = asks.iter().collect();
    let _planned = Planned;
    loop {
        let mut round: std::collections::BTreeMap<Vec<String>, Vec<String>> = Default::default();
        asks.retain(|a| {
            OPEN.set(Plan::Ahead);
            ask(a);
            let Plan::Open(open) = OPEN.take() else { return false };
            let also = call(a).filter(|_| open.call.is_empty()).map(|call| Trial { call, ..open.clone() });
            // tried in an earlier round, and kept by no one
            if asked.contains(&open) && round.get(&open.loads).is_none_or(|calls| !calls.contains(&open.call)) {
                return false;
            }
            for t in std::iter::once(open).chain(also).filter(|t| asked.insert(t.clone())) {
                round.entry(t.loads).or_default().push(t.call);
            }
            true
        });
        if round.is_empty() {
            break;
        }
        loads += round.len();
        let round: Vec<_> = round.into_iter().collect();
        let files = overlay::files();
        crate::util::parallel(workers, &round, |(packages, calls)| {
            overlay::with_files(files.clone(), || {
                crate::analysis::probe::within_run(started, || {
                    crate::engine::source::with(encoding, || trials(class, packages, calls, roots, &settings))
                })
            })
        });
    }
    if analysis.settings.verbose >= 1 && loads > 0 {
        crate::util::progress::note!("satex: {} trials of packages made ahead in {loads} loads", asked.len());
    }
}

/// The trials of `calls`, each on from the state the one before it reached with `loads` loaded.
fn trials(
    class: &str,
    loads: &[String],
    calls: &[String],
    roots: &[std::path::PathBuf],
    settings: &crate::project::config::Config,
) {
    let mut states = (calls.len() > 1).then(|| crate::analysis::machine::Checkpoints::new(settings));
    for call in calls {
        let text = trial(class, loads, "", call);
        let run = || {
            crate::util::progress::trial(|| match &mut states {
                Some(states) => states.analyze_text(&text),
                None => crate::analyze(&text, None, settings),
            })
        };
        let judge = |run: &Analysis| {
            let (probed, keep) = judge(run, loads);
            // states held beside the run weigh on `limits.memory`: a cut here may be none alone
            (probed.clone(), keep && (calls.len() == 1 || probed.cut.is_none()))
        };
        trial_once(&text, roots, settings, run, judge);
    }
}

/// The installed package to load for `name`: a code file's own package, else the one that defines
/// it itself, the most loaded of several ([`crate::caches::exports::Exports::package_for`]).
pub fn provider(analysis: &Analysis, name: &str) -> Option<String> {
    // a name a code file defines is its package's (`tikzpicture` is tikz's, though forest `\let`s it)
    exports(analysis)?.package_for(name)
}

/// The installed package to load for `call`, a call of `name` the run lacks: of the packages that
/// may provide it ([`crate::caches::exports::Exports::candidates`]), the most loaded under which the
/// call runs clean, at most `limits.provider_probes` tried; else [`provider`]. Clean: a document of
/// the run's class that loads it and makes the call reaches `\end{document}` with no certain error,
/// TeX's verdict on the package's real code (graphics' `\includegraphics[width=1cm]{x}` reads to the
/// end for `[llx,lly]`'s comma). `with`: the packages the same write loads for the call's other names.
///
/// A package of the name's own that defines it (`multirow` for `\multirow`) is taken untried: a trial of a whole
/// table fails for faults of the table, and a package that merely loads it, stopped by the clock, would win.
pub fn provider_for(analysis: &Analysis, name: &str, call: &str, with: &[String]) -> Option<String> {
    let tries = analysis.settings.limits.provider_probes as usize;
    let first = provider(analysis, name);
    if first.as_deref() == Some(name) {
        return first;
    }
    let others = exports(analysis)?.candidates(name).into_iter().filter_map(|f| f.package_stem().map(str::to_string));
    // The usual provider first: the others are tried only when the call fails under it.
    let packages: Vec<String> =
        first.clone().into_iter().chain(others.filter(|p| Some(p) != first.as_ref())).take(tries).collect();
    // alone too, when another name's provider beside it spoiled the call (the index names
    // pgflibraryplotmarks for tikz's `\\node`; loaded first it broke the picture, and tcolorbox won)
    let verdict = |p: &str| {
        let run = probe(analysis, with, p, call);
        match !run.clean && !with.is_empty() && probe(analysis, &[], p, call).clean {
            true => Probed { clean: true, ..run },
            false => run,
        }
    };
    pick(&packages, verdict, |p, of| package_loads(analysis, p, of)).or(first)
}

/// Of `packages`, in order, the first the call runs clean under ([`Probed::clean`]); else the first that
/// could not be tried (not in a bundle yet) before one under which it failed: an untried package may take
/// it, a failed one does not. A probe the clock stopped ends the search: its package stays the pick, so a
/// loaded machine never lets a later one win. Of the untried, one that `loads` the first takes more calls
/// (graphicx for graphics' `\includegraphics[width=1cm]{x}`).
fn pick(
    packages: &[String],
    mut verdict: impl FnMut(&str) -> Probed,
    loads: impl Fn(&str, &str) -> bool,
) -> Option<String> {
    let mut untried: Vec<&String> = Vec::new();
    for p in packages {
        let run = verdict(p);
        if run.clean {
            return Some(p.clone());
        }
        if run.absent {
            untried.push(p);
        }
        if run.timed {
            break;
        }
    }
    let of = *untried.first()?;
    untried.iter().find(|p| **p != of && loads(p, of)).copied().or(Some(of)).cloned()
}

/// Whether `call` runs clean in a document that loads `package`, or the clock stopped its probe.
pub fn takes(analysis: &Analysis, package: &str, call: &str) -> bool {
    let run = probe(analysis, &[], package, call);
    run.clean || run.timed
}

/// Whether `call`, met in a formula (`math`) or in text, may run there under `package`: not when it fails there and runs
/// clean in the other mode (amsfonts' `\bold{x}` in text).
pub fn fits(analysis: &Analysis, package: &str, call: &str, math: bool) -> bool {
    let run = |math| probe(analysis, &[], package, &if math { format!("${call}$") } else { call.to_string() });
    let here = run(math);
    here.clean || here.absent || !run(!math).clean
}

/// Whether the document cannot load `package` as it is: it makes a name new that the package has (siunitx' `\\unit`),
/// which LaTeX refuses or the package loses. A trial with the names made in the preamble says so: a package may give a
/// name only where it is free (siunitx' `\\ms`, at `\\begin{document}`).
pub fn takes_a_name(analysis: &Analysis, package: &str) -> bool {
    analysis.timings.made("names a package takes");
    let facts = &analysis.facts;
    let made = |d: &&crate::analysis::facts::Definition| {
        d.package.is_none() && d.spelled && !d.redefines && guard(analysis.interner.name(d.by)) != Guard::Keeps
    };
    let names = facts.defs.iter().filter(made).map(|d| analysis.interner.name(d.name)).filter(|n| writable(n));
    let mut names = names.peekable();
    names.peek().is_some() && {
        let run = probe(analysis, &[], package, "");
        let both: std::collections::BTreeSet<&str> = names.filter(|n| run.own.contains(*n)).collect();
        !both.is_empty() && {
            let made: String = both.iter().map(|n| format!("\\newcommand*\\{n}{{}}")).collect();
            // siunitx sets `\ms` within its groups, and leaves the document's: what counts is the meaning in the text
            let kept = both.iter().map(|n| format!("\\ifx\\{n}\\empty\\else\\errmessage{{\\string\\{n}}}\\fi"));
            !probe_beside(analysis, &[], package, &format!("{made}\n"), &kept.collect::<String>()).clean
        }
    }
}

/// Whether the document writes a command that `from`, which it loads, defines and `to` does not (`\\verbatim` in a
/// definition, which fancyvrb leaves to the kernel). Only such a command makes a trial of `to`.
pub fn loses(report: &crate::linter::Report, from: &str, to: &str) -> bool {
    let analysis = report.analysis();
    // Another meaning a call gives a name known before (wrapfig's `\\par` beside a figure) is no command of the package,
    // unlike one its loading gives (verbatim's `\\verbatim`).
    let bodies: HashSet<Span> = defs_from(analysis, from)
        .filter_map(|d| d.mac.as_ref())
        .flat_map(|m| m.replacement_text.iter().map(|t| t.span))
        .collect();
    let own = |d: &&Definition| !d.redefines || !bodies.contains(&d.span);
    let old: HashSet<Sym> = defs_from(analysis, from).filter(own).map(|d| d.name).collect();
    let edits = report.edits();
    let written = |e: &&crate::analysis::facts::Expansion| {
        old.contains(&e.name)
            && analysis.project_file(e.span.file)
            && edits.command_name(e.span).is_some_and(|n| n == analysis.interner.name(e.name))
    };
    let mut used: HashSet<Sym> = analysis.facts.expansions.iter().filter(written).map(|e| e.name).collect();
    // what its file is known to define needs no trial, which would load the document's class
    let file = package_file(to);
    if let Some(index) = exports(analysis).filter(|_| !used.is_empty()) {
        used.retain(|&name| !index.candidates(analysis.interner.name(name)).contains(&file));
    }
    if used.is_empty() {
        return false;
    }
    let new = probe(analysis, &[], to, "");
    new.clean && used.iter().any(|&name| !new.own.contains(analysis.interner.name(name)))
}

/// Names the installed packages define that `keep` takes (`env`: environments only), the `n` best by `rank`
/// (lowest first), among equals the most widely used ([`crate::caches::exports::Exports::fame`]) and shortest, each with the package to load for it ([`crate::caches::exports::Exports::package_for`]).
pub fn offered<K: Ord>(
    analysis: &Analysis,
    keep: impl Fn(&str) -> bool,
    env: bool,
    rank: impl Fn(&str) -> K,
    n: usize,
) -> Vec<(String, String)> {
    let Some(index) = exports(analysis) else { return Vec::new() };
    let mut names = index.named(keep, env);
    names.sort_by_cached_key(|n| (rank(n), std::cmp::Reverse(index.fame(n)), n.len(), n.clone()));
    names.into_iter().filter_map(|n| Some((n.clone(), package_of(&index, &n)?))).take(n).collect()
}

/// The package to load for `name`: xcolor, not color, for `\\textcolor`, graphicx, not graphics, for
/// `\\includegraphics` ([`instead`]), as the fix of `undefined-control-sequence` picks it.
fn package_of(index: &crate::caches::exports::Exports, name: &str) -> Option<String> {
    let package = index.package_for(name)?;
    Some(instead(index, &package, name).unwrap_or(package))
}

/// The names `keep` takes that only a class not loaded has, the `n` best as in [`offered`], each with that class
/// ([`crate::caches::exports::Exports::class_for`]).
pub fn offered_classes<K: Ord>(
    analysis: &Analysis,
    keep: impl Fn(&str) -> bool,
    env: bool,
    rank: impl Fn(&str) -> K,
    n: usize,
) -> Vec<crate::caches::exports::Brought> {
    let Some(index) = exports(analysis) else { return Vec::new() };
    let mut names = index.classed(keep, env);
    let used = |c: &str| std::cmp::Reverse(index.load_count(&class_file(c)));
    names.sort_by_cached_key(|(n, c)| (rank(n), used(c), n.len(), n.clone()));
    names.truncate(n);
    names.into_iter().map(|(name, class)| of_class(&index, name, class)).collect()
}

fn of_class(index: &crate::caches::exports::Exports, name: String, class: String) -> crate::caches::exports::Brought {
    let args = index.arguments_in(&name, &class_file(&class)).map(str::to_string);
    crate::caches::exports::Brought { name, package: class, args }
}

/// Of the names in `completion.common`, those the run did not define and `known` does not hold, each with the package
/// to load for it, then those of a class (`\\chapter`): what authors type most, offered though not loaded. No
/// environments: they are typed in `\\begin{`.
pub fn common_unloaded(analysis: &Analysis, known: impl Fn(&str) -> bool) -> [Vec<crate::caches::exports::Brought>; 2] {
    let undefined = |n: &str| {
        let sym = analysis.interner.lookup(n);
        sym.is_none_or(|s| matches!(analysis.env.meaning(s), crate::engine::tex::Meaning::Undefined))
    };
    let common = analysis.settings.conventions.completion.common.iter();
    let mut names: Vec<String> = common.filter(|n| undefined(n) && !known(n)).cloned().collect();
    if names.is_empty() {
        return Default::default();
    }
    let ends: Vec<String> = names.iter().map(|n| format!("end{n}")).collect();
    let asked: Vec<String> = names.iter().chain(&ends).cloned().collect();
    let Some(index) = exports_for(analysis, &[], &asked) else { return Default::default() };
    names.retain(|n| !index.defined(&format!("end{n}")));
    let found = names.iter().filter_map(|n| Some((n.clone(), package_of(&index, n)?)));
    let found = compatible(analysis, found.filter(|(_, p)| !loaded(analysis, p)).collect());
    let packages = found.into_iter().map(|(name, package)| {
        let args = index.arguments(&name, &package).map(str::to_string);
        crate::caches::exports::Brought { name, package, args }
    });
    let classes = names.iter().filter_map(|n| Some(of_class(&index, n.clone(), index.class_for(n)?)));
    [packages.collect(), classes.collect()]
}

/// `names` with their packages, those left out that the tagging status calls incompatible while tagging is active or may be.
pub fn compatible(analysis: &Analysis, names: Vec<(String, String)>) -> Vec<(String, String)> {
    if !crate::analysis::tagging::of(analysis).is_some_and(|t| t.active() != Some(false)) {
        return names;
    }
    let files: Vec<String> = names.iter().map(|(_, p)| package_file(p)).collect();
    let codes = crate::analysis::tagging::statuses(analysis, &files);
    names.into_iter().zip(codes).filter(|(_, c)| !matches!(c, Some(1 | 2))).map(|(f, _)| f).collect()
}

/// Whether a meaning of `name` requests packages: its replacement text names the kernel's
/// `\@pkgextension`, as `\usepackage` and `\RequirePackage` do (latex.ltx, ltclass.dtx).
pub fn requests_packages(analysis: &Analysis, name: Sym) -> bool {
    let Some(extension) = analysis.interner.lookup("@pkgextension") else { return false };
    analysis.facts.defs.iter().any(|def| {
        def.name == name
            && def.mac.as_ref().is_some_and(|m| m.replacement_text.iter().any(|t| t.cs() == Some(extension)))
    })
}

/// A name, its file, arguments, loads, and the package it is a part of with those that replace it ([`export_names`]).
pub type Exported = (String, String, Option<String>, usize, [String; 2]);

/// The names a document can write, each with the file to load for it
/// ([`crate::caches::exports::Exports::names`]), the arguments the shipped index has for it
/// ([`crate::caches::exports::Exports::arguments`]), how many files load it, and the package it is a part of and those
/// that replace it, comma-separated: `satex query exports`, which the site build ships.
pub fn export_names(analysis: &Analysis) -> Vec<Exported> {
    let Some(e) = exports(analysis) else { return Vec::new() };
    let mut instead: crate::fixed::HashMap<String, [String; 2]> = Default::default();
    let named = e.names(analysis.settings.limits.provider_probes as usize).into_iter();
    named
        .map(|(name, file)| {
            let package = file.without_sty();
            let args = match name.strip_prefix('=').filter(|n| !n.is_empty()) {
                Some(name) => e.arguments_in(name, &file),
                None if file.is_class_file() => e.arguments_in(&name, &file),
                None => e.arguments(&name, package),
            };
            let args = args.map(str::to_string);
            let loads = e.load_count(&file);
            let sty = |p: String| package_file(p);
            // a `+name` names no definer to replace
            let instead = match name.starts_with(['+', '=']) {
                true => Default::default(),
                false => (instead.entry(file.clone()))
                    .or_insert_with(|| {
                        let wider: Vec<String> = e.wider(package, &name).into_iter().map(sty).collect();
                        [e.whole(package).map(|p| sty(p.to_string())).unwrap_or_default(), wider.join(",")]
                    })
                    .clone(),
            };
            (name, file, args, loads, instead)
        })
        .collect()
}

/// The files the preamble's text loads and the run has not read, as far as a run reads such files (`load`).
pub fn unread(analysis: &Analysis, sources: &super::fix::Sources) -> Vec<String> {
    let load = &analysis.settings.load;
    let mut files = super::fix::Edits { analysis, sources }.listed();
    files.retain(|f| match f.package_stem() {
        Some(package) => load.packages && !load.skip.iter().any(|s| s == package) && !loaded(analysis, package),
        None => load.classes && !load.skip.iter().any(|s| Some(s.as_str()) == f.class_stem()),
    });
    files
}

/// The files that load others whatever their options, each with how many files load it and those it loads
/// ([`crate::caches::exports::Exports::loading`]): rows without a name of `satex query exports`.
pub fn export_loads(analysis: &Analysis) -> Vec<(String, usize, String)> {
    let Some(e) = exports(analysis) else { return Vec::new() };
    e.loading().map(|(f, loads)| (f.to_string(), e.load_count(f), loads.join(","))).collect()
}

/// The names that packages the preamble's text loads and the run has not read yet (an edit since, or no run yet, then
/// its class's too) define, each with its package: in scope at the caret, though no run says so
/// ([`crate::caches::exports::Exports::brought`]).
pub fn brought(
    analysis: &Analysis,
    sources: &super::fix::Sources,
    keep: impl Fn(&str) -> bool,
    env: bool,
) -> Vec<crate::caches::exports::Brought> {
    let files = unread(analysis, sources);
    if files.is_empty() {
        return Vec::new();
    }
    exports_for(analysis, &files, &[]).map(|e| e.brought(&files, keep, env)).unwrap_or_default()
}

/// The names `keep` takes that `files`, which the text loads and no run has read, let a call read otherwise than the run
/// says ([`crate::caches::exports::Exports::called`]).
pub fn called(
    analysis: &Analysis,
    files: &[String],
    keep: impl Fn(&str) -> bool,
) -> Vec<crate::caches::exports::Brought> {
    if files.is_empty() {
        return Vec::new();
    }
    exports_for(analysis, files, &[]).map(|e| e.called(files, keep)).unwrap_or_default()
}

/// The arguments `name` reads as `package` defines it, as letters ([`crate::caches::exports::Exports::arguments`]).
pub fn export_arguments(analysis: &Analysis, name: &str, package: &str) -> Option<String> {
    exports(analysis)?.arguments(name, package).map(str::to_string)
}

/// The run of a document that only loads `package` (or the class of that name) under the class of `analysis`: what a
/// name it defines means, before a run of the document says so. A run of the engine, under a [`probe`]'s limits. `None`
/// where a limit ended it.
pub fn loading(analysis: &Analysis, package: &str) -> Option<Analysis> {
    let class = !installed_package(analysis, package);
    let text = match class {
        true => trial(package, &[], "", ""),
        false => trial(class_of(analysis), &[package.to_string()], "", ""),
    };
    let probing = crate::caches::document::probing(&analysis.settings);
    let run = crate::util::progress::trial(|| crate::analyze(&text, None, &probing));
    (!run.stopped()).then_some(run)
}

/// Whether package `name` is installed: the exports index lists `name.sty`, or the installation's
/// file index does (a package that only loads others, as `libertinus` does, defines no name of its own).
pub fn installed_package(analysis: &Analysis, name: &str) -> bool {
    let file = package_file(name);
    exports(analysis).is_some_and(|e| e.files.contains(&file))
        || crate::caches::distribution::has_file(&analysis.distribution.roots, &file)
}

/// What a definer does to a name that already has a meaning.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Guard {
    /// Raises `already defined` (`\newcommand`, `\NewDocumentCommand`, `\cs_new:Npn`).
    Refuses,
    /// Keeps the meaning (`\providecommand`).
    Keeps,
    /// Overwrites it (`\def`, `\DeclareRobustCommand`).
    Blind,
}

/// How `definer` treats a defined name, from its spelling: a `new` word refuses, `provide` keeps.
/// The seam for the footprint's record of the test a definition reads.
pub fn guard(definer: &str) -> Guard {
    let bare = definer.trim_start_matches('\\').to_lowercase();
    let words = bare.split(':').next().unwrap_or_default();
    if bare.starts_with("new") || words.split('_').any(|w| w == "new") {
        Guard::Refuses
    } else if bare.starts_with("provide") {
        Guard::Keeps
    } else {
        Guard::Blind
    }
}

/// How many installed files load the file named `file` (`x.sty`): 0 without an index.
pub fn users_of(analysis: &Analysis, file: &str) -> usize {
    exports(analysis).map_or(0, |e| e.users_of(file))
}

/// Whether installed package `a` loads package `b`, itself or through what it loads.
pub fn package_loads(analysis: &Analysis, a: &str, b: &str) -> bool {
    exports(analysis).is_some_and(|e| e.reaches(&package_file(a), &package_file(b)))
}

/// The load of the pgf or TikZ library that declares `name`, an arrow tip,
/// shape or key a library error names: `\usetikzlibrary{arrows.meta}`.
pub fn providing_library(analysis: &Analysis, name: &str) -> Option<String> {
    let tikz = loaded(analysis, "tikz");
    // a load command the run defines: no `\usetikzlibrary` without TikZ
    let usable = |load: &String| {
        load_parts(load).and_then(|(cmd, _)| analysis.interner.lookup(cmd)).is_some_and(|s| analysis.env.is_defined(s))
    };
    let exports = exports(analysis)?;
    // by its kind: a key `as node` is no macro `\\node`
    let kinded = crate::caches::exports::DECLARED.map(|kind| format!("{kind}:{name}"));
    let mut providers = kinded.iter().flat_map(|n| exports.providers(std::slice::from_ref(n)));
    providers.find_map(|(file, _)| library_load(&file, tikz).filter(usable))
}

/// The `kind` names (`mathfont`) the installation's files declare, each with the files declaring it.
pub fn declared(analysis: &Analysis, kind: &str) -> Vec<(String, Vec<String>)> {
    exports(analysis).map_or(Vec::new(), |e| e.declared(kind))
}

/// The `kind` names (`arrow`) the installation's pgf and TikZ libraries declare, each with the load
/// that brings it.
pub fn library_declared(analysis: &Analysis, kind: &str) -> Vec<(String, String)> {
    let Some(index) = exports(analysis) else { return Vec::new() };
    let tikz = loaded(analysis, "tikz");
    index
        .declared(kind)
        .into_iter()
        .filter_map(|(name, files)| Some((name, files.iter().find_map(|f| library_load(f, tikz))?)))
        .collect()
}

/// The load of a library file: `\usetikzlibrary` reads pgf's libraries too, so a TikZ document
/// asks for them with it.
fn library_load(file: &str, tikz: bool) -> Option<String> {
    let stem = file.strip_suffix(".code.tex")?;
    let (lib, pgf) = match stem.strip_prefix("tikzlibrary") {
        Some(lib) => (lib, false),
        None => (stem.strip_prefix("pgflibrary")?, !tikz),
    };
    Some(format!("\\use{}library{{{lib}}}", if pgf { "pgf" } else { "tikz" }))
}

/// A load string's command and item: `\\usetikzlibrary{calc}` -> (`usetikzlibrary`, `calc`).
pub fn load_parts(load: &str) -> Option<(&str, &str)> {
    let (cmd, rest) = load.trim().strip_prefix('\\')?.split_once('{')?;
    Some((cmd, rest.strip_suffix('}')?))
}

pub use crate::engine::tex::uncommented_text as uncommented;

type NameIndex = std::sync::Arc<std::sync::OnceLock<std::sync::Arc<crate::caches::exports::Exports>>>;

/// The index [`exports`] builds and the definers it is built with: by what the trees hold, as a server outlives an
/// installed package. A run that knows a definer the index was built without has it built again with both, never
/// with fewer: the first asker may be a run that loaded nothing (a server's blank one, without the
/// `\newenvironment` a class calls), and its index would name amstex for `align` in every document after it.
fn index(analysis: &Analysis) -> (NameIndex, std::sync::Arc<Vec<String>>) {
    type Held = (u64, std::sync::Arc<Vec<String>>, NameIndex);
    static INDEX: std::sync::Mutex<Option<Held>> = std::sync::Mutex::new(None);
    // a thread may still build it, and the trees it is of change: no answer made of it is kept
    crate::util::seen::note(crate::util::seen::OPEN);
    let id = crate::caches::distribution::index_id(&analysis.distribution.roots);
    let mine = run_definers(analysis);
    let mut held = crate::util::lock(&INDEX);
    let of = held.as_ref().filter(|(of, ..)| *of == id);
    if of.is_none_or(|(_, has, _)| mine.iter().any(|d| has.binary_search(d).is_err())) {
        let mut all: Vec<String> = of.map_or_else(Vec::new, |(_, has, _)| has.to_vec());
        all.extend(mine.iter().cloned());
        all.sort_unstable();
        all.dedup();
        *held = Some((id, all.into(), NameIndex::default()));
    }
    let (_, definers, index) = held.as_ref().expect("set above");
    (index.clone(), definers.clone())
}

/// [`crate::caches::exports::definers`] of `analysis`, which reads the files its definitions stand in: kept for the
/// runs that read the same ones. A bundle's index is shipped, whatever a run defines with.
fn run_definers(analysis: &Analysis) -> std::sync::Arc<Vec<String>> {
    type Of = (u64, std::sync::Arc<Vec<String>>);
    static KEPT: std::sync::Mutex<Vec<Of>> = std::sync::Mutex::new(Vec::new());
    /// A server's blank run and the runs of a few documents.
    const RUNS: usize = 8;
    if analysis.distribution.bundle.is_some() {
        return Default::default();
    }
    let conventions = &analysis.settings.conventions.definers;
    let format = analysis.format.as_ref().map_or(&[][..], |f| &f.definers);
    let files: Vec<&str> = analysis.files.iter().map(|f| f.path.as_str()).collect();
    let read = format!("{:?}", (files, format, conventions));
    let key = crate::caches::format::digest(read.as_bytes()) as u64;
    if let Some((_, known)) = crate::util::lock(&KEPT).iter().find(|(of, _)| *of == key) {
        return known.clone();
    }
    let definers = std::sync::Arc::new(crate::caches::exports::definers(analysis, conventions));
    let mut kept = crate::util::lock(&KEPT);
    kept.truncate(RUNS - 1);
    kept.insert(0, (key, definers.clone()));
    definers
}

/// The installation's index of what each file defines, built once and cached. The playground's bundle holds few
/// packages, so it reads every installed name from `exports.tsv`, which the site build ships beside `ls-R`.
pub fn exports(analysis: &Analysis) -> Option<std::sync::Arc<crate::caches::exports::Exports>> {
    let shipped = || {
        let bundle = analysis.distribution.bundle.as_ref()?;
        crate::project::overlay::read_to_string(&bundle.join("exports.tsv")).ok()
    };
    let build = || {
        std::sync::Arc::new(match shipped() {
            Some(text) => crate::caches::exports::Exports::of_names(&text),
            None => builder(analysis)(),
        })
    };
    Some(index(analysis).0.get_or_init(build).clone())
}

/// The index for what loads of `files` bring and which file `names` are of: the whole one where it is there, else the
/// shipped lines that say this ([`crate::caches::exports::Exports::of_part`]), kept for the next run. The whole takes a
/// tenth of a second in a browser: it waits for a name typed or a quiet page.
fn exports_for(
    analysis: &Analysis,
    files: &[String],
    names: &[String],
) -> Option<std::sync::Arc<crate::caches::exports::Exports>> {
    type Part = (u64, Vec<String>, Vec<String>, std::sync::Arc<crate::caches::exports::Exports>);
    static PARTS: std::sync::Mutex<Vec<Part>> = std::sync::Mutex::new(Vec::new());
    /// One for a document's loads, one for the common names it lacks, for two documents.
    const KEPT: usize = 4;
    let Some(bundle) = analysis.distribution.bundle.as_ref().filter(|_| index(analysis).0.get().is_none()) else {
        return exports(analysis);
    };
    let id = crate::caches::distribution::index_id(&analysis.distribution.roots);
    if let Some((.., part)) =
        crate::util::lock(&PARTS).iter().find(|(i, f, n, _)| (*i, &f[..], &n[..]) == (id, files, names))
    {
        return Some(part.clone());
    }
    let Ok(text) = crate::project::overlay::read_to_string(&bundle.join("exports.tsv")) else {
        return exports(analysis);
    };
    let part = std::sync::Arc::new(crate::caches::exports::Exports::of_part(&text, files, names));
    let mut parts = crate::util::lock(&PARTS);
    parts.truncate(KEPT - 1);
    parts.insert(0, (id, files.to_vec(), names.to_vec(), part.clone()));
    Some(part)
}

/// Reads the trees `analysis` found; apart from it, so another thread can.
fn builder(analysis: &Analysis) -> impl FnOnce() -> crate::caches::exports::Exports + Send + use<> {
    let (roots, definers) = (analysis.distribution.roots.clone(), index(analysis).1);
    let cache = crate::caches::format::enabled_cache_dir(&analysis.settings);
    let limits = analysis.settings.limits.clone();
    move || crate::caches::exports::Exports::of(&roots, cache.as_deref(), &definers, &limits)
}

/// Whether [`exports`] answers at once. If not, a thread builds the index, which takes seconds where none is cached:
/// for what a user waits for.
pub fn exports_ready(analysis: &Analysis) -> bool {
    let (index, _) = index(analysis);
    if index.get().is_some() || analysis.distribution.bundle.is_some() {
        return true;
    }
    static BUILDS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::AcqRel;
    if BUILDS.swap(true, AcqRel) {
        return false;
    }
    let build = builder(analysis);
    let run = move || {
        // a panic there leaves the index unbuilt: the next asker tries again
        let _ = crate::util::guard::caught(|| _ = index.get_or_init(|| std::sync::Arc::new(build())));
        BUILDS.store(false, std::sync::atomic::Ordering::Release);
    };
    // no thread to be had: built by whoever needs it
    let started = std::thread::Builder::new().name("exports".into()).spawn(run).is_ok();
    if !started {
        BUILDS.store(false, std::sync::atomic::Ordering::Release);
    }
    !started
}

/// The document's files that only define (`stats.tex`, the numbers a script writes for the text to
/// pick from): nine in ten of its non-blank, non-comment lines state a definition. Their unused
/// names are their data, their repeated lines a table of values.
pub fn definition_files(
    analysis: &crate::analysis::machine::Analysis,
    sources: &crate::linter::fix::Edits,
) -> crate::fixed::HashSet<crate::engine::tex::FileId> {
    let mut lines: crate::fixed::HashMap<crate::engine::tex::FileId, crate::fixed::HashSet<u32>> =
        crate::fixed::HashMap::default();
    for def in analysis.facts.defs.iter().filter(|d| d.stated && d.spelled) {
        lines.entry(def.span.file).or_default().insert(def.span.line);
    }
    lines
        .into_iter()
        .filter(|(file, defined)| {
            // a shorter file keeps its warnings, however much of it defines
            const MIN_DEFINITIONS: usize = 20;
            if defined.len() < MIN_DEFINITIONS {
                return false;
            }
            let Some((_, text)) = sources.text(*file) else { return false };
            // no more is read than tells
            let most = defined.len() * 10 / 9;
            let written = (1..=text.line_count() as u32).filter(|&l| {
                let t = text.line(l).trim();
                !t.is_empty() && !t.starts_with('%')
            });
            written.take(most + 1).count() <= most
        })
        .map(|(file, _)| file)
        .collect()
}

#[cfg(test)]
mod readable_tests {
    use super::readable;

    /// What the run did not know shows as one `…`, never as satex's own names for it. Pins
    /// fse-2027's "Suggested extra height (\-16384..16383#8970.8059.0… .\… pt)" and color models listed
    /// as 32-digit digests.
    /// Pins `calls` and `dependency-graph` printing `\^^Bunknown digits:…`: TeX's spelling of the mark passed the gate.
    #[test]
    fn unknown_values_read_as_one_ellipsis() {
        let raw = "Suggested extra height (\\-16384..16383#8970.8059.0\u{2}unknown name:text of:x .\\\u{2}unknown name:text of:y pt)";
        assert_eq!(readable(raw), "Suggested extra height (… pt)");
        let hashed = "Undefined color model `\u{2}unknown name:text of:a 498e155c8bbc32aad8afc2b7edaa6b2b, 553a8a6ec0bbc32aad8afc2b7edaa6b2'";
        assert_eq!(readable(hashed), "Undefined color model `…'");
        assert_eq!(readable("operator `\u{10fffc}'"), "operator `…'");
        assert_eq!(readable("width 3.5pt, 42 items"), "width 3.5pt, 42 items");
        // Pins a package's l3build tests: "divide `…]\u{8}ds+ '" and "calculate `1/0.\… '" printed satex's bytes.
        let one_of = "divide `\\\u{2}unknown name:one of:[245f27822acc4a9e63a20e052daa6e22, \
                      bacbdd01d8bbacd1e2180721dad61bf7]\u{8}ds+ ' by zero";
        assert_eq!(readable(one_of), "divide `… ' by zero");
        assert_eq!(readable("calculate `1/0.\\\u{2}unknown digits:\u{4}23\u{5}5 '"), "calculate `1/0.… '");
        let printed = [
            (r"\^^Bunknown digits:-2147483648..2147483647#12.297145.0", "…"),
            (r"\^^Bunknown name:text of:dslo_*^^D5", "…"),
            (r"\^^Bcount10", r"\count10"),
        ];
        // Pins `typeset`: each math note of `marked` lost its mark, and the document view set formulas as text.
        let math = "\u{e000}\u{6}1\u{e001}∑\u{e000}\u{6}\u{e001}";
        assert_eq!(readable(&format!("{math} \u{6}4")), format!("{math} …"));
        for (name, read) in printed {
            assert!(super::names_internals(name), "{name}");
            assert_eq!(readable(name), read);
        }
        assert!(!super::names_internals(r"\straftat{2c23b40e24b957da589ac529572b5849}"));
    }

    /// `\box44` is TeX's word for what satex keeps under `\^^Dbox.facts.44`. For `\^^Dpage.wait` it has
    /// none, so a row about it is no answer. Pins `feature-model` listing `\^^Dmarks.hist` and `\^^Dpage.wait` under
    /// `governs`, and `calls` a command `\^^Dpdfstring`. A document's own control characters stay.
    #[test]
    fn engine_state_reads_as_its_primitive() {
        let named = [
            (r"\^^Dbox.facts.44", r"\box44"),
            (r"\^^Dmarks.3", r"\marks3"),
            (r"\^^Dmarks.hist", r"\marks"),
            (r"\^^Dmarks.^^Dany", r"\marks"),
            (r"\^^Dhyphenation.0", r"\hyphenation"),
            (r"\^^Dfont12.hyphenchar", r"\font"),
            (r"\^^Dprimitive.relax", r"\relax"),
            ("\u{4}parshape", r"\parshape"),
            (r"\^^CsfcodeA", r"\sfcode`A"),
            (r"\^^Csfcode.", r"\sfcode`."),
            (r"\^^Csfcode^^Cany", r"\sfcode"),
            (r"\^^Bjob name", r"\jobname"),
            (r"\^^Bone of names:^^@a@b^^@c", r"{\a@b|\c}"),
            (r"\^^Bhanded argument:1", "…"),
            (r"\^^Bcreation date", r"\creationdate"),
        ];
        for (name, read) in named {
            assert!(super::names_internals(name), "{name}");
            assert!(!super::is_bookkeeping(name), "{name}");
            assert_eq!(readable(name), read, "{name}");
        }
        for name in [r"\^^Dpage.wait", r"\^^Dpdfstring", "\u{4}disc.page"] {
            assert!(super::is_bookkeeping(name), "{name}");
            assert_eq!(readable(&format!("sets {name} here")), "sets … here");
        }
        for text in ["^^D", r"\^^D", r"a^^A^^Pend", r"\^^Cx"] {
            assert!(!super::is_bookkeeping(text), "{text}");
            assert_eq!(readable(text), text);
        }
    }
}

#[cfg(test)]
mod probe_tests {
    /// A trial is made once a process, whatever stopped it. Bug pinned: one the clock stopped was kept by
    /// nobody, so every asker of a lint ran it again.
    #[test]
    fn a_trial_the_clock_stopped_is_made_once() {
        let cfg = crate::project::config::Config::default();
        let (text, mut runs) = ("% a trial the clock stops\n\\bye\n", 0);
        for _ in 0..3 {
            let run = || {
                runs += 1;
                crate::analyze(text, None, &cfg)
            };
            let probed = super::trial_once(text, &[], &cfg, run, |_| (super::Probed::open(), false));
            assert!(probed.timed);
        }
        assert_eq!(runs, 1);
    }

    /// A probe is bounded by `limits.provider_steps`, the same on every machine: past them the package does not
    /// take the call, under any load. Pins a wall-clock budget (`probe_seconds`) that let a loaded machine change
    /// the answer, which the memo then kept.
    ///
    /// A spawned thread gets 2 MiB by default. The run brings its own stack (`limits.stack`), so the
    /// probe and kernel build take what they take on the command line. Pins a kernel build on a 2 MiB thread: the
    /// stack's end cut its nesting, and it ran 13 minutes into 10 GB.
    #[test]
    fn a_probe_is_bounded_by_steps_not_the_clock() {
        /// What a spawned thread has by default.
        const STACK: usize = 2 << 20;
        /// A cold kernel build and two probes many times over, far below a hang.
        const LIMIT: std::time::Duration = std::time::Duration::from_secs(900);
        let (done, ended) = std::sync::mpsc::channel();
        let run = move || {
            probes();
            done.send(()).expect("a waiting test");
        };
        std::thread::Builder::new().stack_size(STACK).spawn(run).expect("a thread");
        ended.recv_timeout(LIMIT).expect("the probes end in time, without a panic");
    }

    /// A trial run the clock stopped says nothing about its package. Bug pinned: on a busy machine the next proposal won,
    /// and `\mathbb` loaded amstex instead of amsfonts.
    #[test]
    fn no_package_wins_over_a_preferred_one_the_clock_stopped() {
        let first = |runs: &[(bool, bool)]| {
            super::first_defining(runs.iter().enumerate().map(|(i, &run)| (run, i.to_string())))
        };
        assert_eq!(first(&[(false, false), (true, false)]).as_deref(), Some("1"));
        assert_eq!(first(&[(false, true), (true, false)]), None);
    }

    /// Which package a fix loads must not depend on how busy the machine was. Pins CI's
    /// `\mathbb` fix loading amstex: the clock stopped the probes of amsfonts, which then counted as
    /// untried, and the next candidate ran clean.
    #[test]
    fn a_probe_the_clock_stopped_keeps_its_package_the_pick() {
        let probed = |clean, absent, timed| super::Probed {
            clean,
            absent,
            timed,
            missing: false,
            own: Default::default(),
            made: Default::default(),
            cut: timed.then(|| "limits.probe_seconds = 20".into()),
        };
        let packages: Vec<String> = ["amsfonts", "amssymb", "amstex"].map(String::from).into();
        let verdict = |p: &str| match p {
            "amsfonts" => probed(false, true, true),
            _ => probed(true, false, false),
        };
        assert_eq!(super::pick(&packages, verdict, |_, _| false).as_deref(), Some("amsfonts"));
        // a file not there to load is no verdict either, but a later package that takes the call wins
        let verdict = |p: &str| match p {
            "amsfonts" => probed(false, true, false),
            _ => probed(p == "amstex", false, false),
        };
        assert_eq!(super::pick(&packages, verdict, |_, _| false).as_deref(), Some("amstex"));
    }

    /// A package whose probe never ran says nothing of the names its calls define. Pins the playground's
    /// Insert ▸ Draw a figure loading pgflibraryplotmarks beside tikz for `\\node`: tikz not fetched yet, its probe
    /// defined nothing, and the index's provider of `\\node` broke the picture, so no figure editor opened.
    #[test]
    fn an_untried_package_may_define_the_name() {
        let probed = |absent: bool, made: &[&str]| super::Probed {
            clean: !absent,
            absent,
            timed: false,
            missing: absent,
            own: Default::default(),
            made: std::sync::Arc::new(made.iter().map(|m| m.to_string()).collect()),
            cut: None,
        };
        assert_eq!(super::made_by([("tikz", probed(false, &["node"]))], "node"), Ok(true));
        assert_eq!(super::made_by([("tikz", probed(false, &["path"]))], "node"), Ok(false));
        assert_eq!(super::made_by([("tikz", probed(true, &[]))], "node"), Err(vec!["tikz".into()]), "fetch, then ask");
        assert_eq!(super::made_by([("pgf", probed(true, &[])), ("tikz", probed(false, &["node"]))], "node"), Ok(true));
        assert_eq!(super::made_by([], "node"), Ok(false), "no package chosen: the name needs its own");
    }

    fn probes() {
        if crate::project::paths::which("kpsewhich").is_err() {
            return;
        }
        let mut cfg = crate::project::config::Config::default();
        cfg.cache.dir = Some(
            std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).join("target/scratch/probe-steps-test"),
        );
        (cfg.limits.seconds, cfg.limits.probe_seconds) = (0, 0);
        let doc = "\\documentclass{article}\\begin{document}\\end{document}";
        let call = "\\tikz\\node{x};";
        let analysis = crate::analyze(doc, None, &cfg);
        assert!(super::probe(&analysis, &[], "tikz", call).clean, "tikz takes `\\tikz` within the default steps");
        cfg.limits.provider_steps = 1;
        let analysis = crate::analyze(doc, None, &cfg);
        let cut = super::probe(&analysis, &[], "tikz", call);
        // a probe a limit stopped is untried: no verdict, and the cut names the steps, not the clock
        assert!(!cut.clean && cut.absent && !cut.timed, "cut by steps: untried, not refused");
        assert!(
            cut.cut.as_deref().is_some_and(|c| c.contains("provider_steps")),
            "the cut names its limit: {:?}",
            cut.cut
        );
    }
}

/// The inline math delimiters to write in a file whose text is `body` (`conventions.math.inline`):
/// `auto` takes `$` where the run defined no `\\(` (plain TeX) or the file sets inline math with
/// `$` and never with `\\(`, else LaTeX's `\\(` (ltmath.dtx).
pub fn inline_math(analysis: &Analysis, body: &str) -> (&'static str, &'static str) {
    const LATEX: (&str, &str) = ("\\(", "\\)");
    match analysis.settings.conventions.math.inline.as_str() {
        "$" => return ("$", "$"),
        "\\(" => return LATEX,
        _ => {}
    }
    let defined = analysis
        .interner
        .lookup("(")
        .is_some_and(|s| !matches!(analysis.env.meaning(s), crate::engine::tex::Meaning::Undefined));
    // `$` an inline formula opens: not `\\$`, not one of a display's `$$`
    let dollars = body.replace("\\\\", "").replace("\\$", "").replace("$$", "").contains('$');
    match !defined || (dollars && !body.contains("\\(")) {
        true => ("$", "$"),
        false => LATEX,
    }
}
