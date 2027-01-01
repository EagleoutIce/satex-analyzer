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

/// Whether the author can write `name` as a command: document letters only, or one character. `@`, `_` and `:` are
/// letters only in package code.
pub fn writable(name: &str) -> bool {
    name.chars().count() == 1 || name.chars().all(char::is_alphabetic)
}

/// How satex's own value names start, raw and as TeX prints them (tex.web § 49).
const MARKS: [&str; 2] = ["\u{2}", "^^B"];

pub fn names_internals(text: &str) -> bool {
    text.contains(|c| matches!(c, '\u{2}'..='\u{8}' | '\u{F0000}'..))
        || ["^^B", "\\^^C", "\\^^D"].iter().any(|m| text.contains(m))
}

static STATE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r#"(?:\\?\x04|\\\^\^D)([A-Za-z_]+)([^\s\\{}`'"),\]]*)"#).expect("a valid pattern")
});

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

pub fn names_state(name: &str) -> bool {
    STATE.captures(name).is_some_and(|c| c.get(0).is_some_and(|m| m.start() == 0) && &c[1] != "primitive")
}

pub fn is_bookkeeping(name: &str) -> bool {
    names_state(name) && STATE.captures(name).is_some_and(|c| state(&c).is_none())
}

/// Names satex made itself must never reach the author.
pub fn readable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut unknown = false;
    loop {
        let marks = MARKS.iter().filter_map(|m| rest.find(&format!("{m}unknown")).map(|at| (at, m.len())));
        let Some((at, mark)) = marks.min() else { break };
        unknown = true;
        out.push_str(&rest[..at]);
        let body = &rest[at + mark..];
        let body = body.split_once(':').map_or(body, |(_, b)| b);
        let kind = [crate::analysis::machine::TYPED_TEXT, crate::analysis::machine::explore::ONE_OF]
            .into_iter()
            .find(|k| body.starts_with(k));
        let body = &body[kind.map_or(0, str::len)..];
        // `one of:[a, b]` holds spaces, so the name ends after `]`
        let from = if body.starts_with('[') { body.find(']').map_or(0, |i| i + 1) } else { 0 };
        let end = body[from..]
            .find(|c: char| c.is_whitespace() || matches!(c, '`' | '\'' | '"'))
            .map_or(body.len(), |i| from + i);
        let head: String = match kind {
            None => body[..end].chars().take_while(|c| !c.is_control() && *c != '^').collect(),
            Some(_) => String::new(),
        };
        if head.is_empty() && out.ends_with('\\') {
            out.pop();
        }
        out.push_str(&head);
        out.push('…');
        rest = &body[end..];
    }
    out.push_str(rest);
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
    static NAMES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        let of = &crate::analysis::machine::ONE_OF_NAMES[1..];
        regex::Regex::new(&format!(r#"(?:\\?\x02|\\\^\^B){of}((?:(?:\x00|\^\^@)[^\x00\s`'"^]*)+)"#))
            .expect("a valid pattern")
    });
    static OTHER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(?:\\?\x02|\\\^\^B)(?:[a-z/]+(?: [a-z/]+){0,2}:[^\s`'"]*|([a-z/]+)(?: ([a-z/]+))?)"#)
            .expect("a valid pattern")
    });
    static CODE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?:\\?\x03|\\\^\^C)([A-Za-z]+)((?:\x03|\^\^C)any)?").expect("a valid pattern")
    });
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
        (Some(a), Some(b)) if known(&format!("{}{}", a.as_str(), b.as_str())) => {
            format!("\\{}{}", a.as_str(), b.as_str())
        }
        (_, Some(b)) if b.end() < out.len() => format!("… {}", b.as_str()),
        _ => "…".to_string(),
    });
    let out = CODE.replace_all(&out, |c: &regex::Captures| {
        let table = (1..=c[1].len()).rev().find(|&n| known(&c[1][..n]));
        match (table, c.get(2)) {
            (Some(n), None) => format!("\\{}`{}", &c[1][..n], &c[1][n..]),
            (Some(n), Some(_)) => format!("\\{}", &c[1][..n]),
            (None, _) if c[0].contains('^') => c[0].to_string(),
            (None, _) => "…".to_string(),
        }
    });
    let out = STATE.replace_all(&out, |c: &regex::Captures| state(c).unwrap_or_else(|| "…".to_string()));
    let out = INNER[0].replace_all(&out, |c: &regex::Captures| c.get(1).map_or("…", |m| m.as_str()).to_string());
    let out = if unknown { INNER[1].replace_all(&out, "…") } else { out };
    RUN.replace_all(&out, "…").into_owned()
}

/// Whether `\errmessage` raised it, under any name. A real run stops there (tex.web § 1283).
pub fn is_error(analysis: &Analysis, o: &crate::analysis::facts::Occurrence) -> bool {
    o.kind == OccKind::Message
        && o.detail.as_deref().and_then(|d| analysis.interner.lookup(d)).and_then(|d| analysis.env.meaning(d).prim())
            == Some(crate::engine::builtins::Primitive::Message { error: true })
}

fn in_library(analysis: &Analysis, s: Span) -> bool {
    analysis.facts.loads.iter().any(|l| l.file == Some(s.file) && l.kind.is_package())
}

fn typed_by_document<'a>(analysis: &'a Analysis, o: &'a Occurrence) -> impl Iterator<Item = (usize, usize)> + 'a {
    o.typed.iter().filter(|(.., s)| !in_library(analysis, *s)).map(|&(from, to, _)| (from as usize, to as usize))
}

fn phrase_at(analysis: &Analysis, o: &Occurrence, phrase: &str) -> Option<usize> {
    let typed = |at: usize| typed_by_document(analysis, o).any(|(from, to)| from < at + phrase.len() && at < to);
    o.key.match_indices(phrase).map(|(at, _)| at).find(|&at| !typed(at))
}

/// `parse` must also accept other letters in the parts the document types.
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

/// Occurrences of the expl3 message `module/name`, matched by its defining text up to the first parameter or
/// command.
pub fn said_message<'a>(analysis: &'a Analysis, message: &str) -> Vec<(&'a Occurrence, Option<Unsure>)> {
    let Some((words, defined)) = message_words(analysis, message) else { return Vec::new() };
    let messages = analysis.facts.occurrences.iter().enumerate().filter(|(_, o)| o.kind == OccKind::Message);
    let own = |o: &Occurrence| o.typed.iter().any(|(.., s)| *s == defined);
    messages
        .filter(|(_, o)| words.find(&o.key).is_some_and(|w| own(o) || phrase_at(analysis, o, w.as_str()).is_some()))
        .map(|(i, o)| (o, unsure_of(analysis, i, o)))
        .collect()
}

fn message_words(analysis: &Analysis, message: &str) -> Option<(regex::Regex, Span)> {
    let replacement = |name: &str| {
        let meaning = analysis.env.meaning(analysis.interner.lookup(name)?);
        Some(meaning.as_macro()?.replacement_text.clone())
    };
    let prefix = replacement("c__msg_text_prefix_tl")?;
    let prefix: String =
        prefix.iter().filter_map(|t| if let Tok::Chr(c, _) = t.tok { Some(c) } else { None }).collect();
    let body = replacement(&format!("{prefix}{message}"))?;
    let end = body.iter().position(|t| !matches!(t.tok, Tok::Chr(..))).unwrap_or(body.len());
    let text = crate::engine::tex::text_of(&body[..end], &analysis.interner);
    let words: Vec<String> = text.split_whitespace().map(regex::escape).collect();
    let module = regex::escape(message.split_once('/')?.0);
    let gap = format!(r"\s+(?:\({module}\)\s+)?");
    let words = regex::Regex::new(&words.join(&gap)).ok().filter(|_| !words.is_empty())?;
    Some((words, body.first()?.span))
}

fn unsure_of(analysis: &Analysis, index: usize, o: &Occurrence) -> Option<Unsure> {
    doubt(analysis, index).or((!o.certain).then_some(Unsure::Undecided))
}

/// Never stands in a file the run made up.
pub fn requested_at<'a>(analysis: &'a Analysis, view: &super::text::View, at: Span) -> (Span, Option<&'a str>) {
    let written = |file| file == analysis.main_file || analysis.facts.loads.iter().any(|l| l.file == Some(file));
    let (mut span, mut via) = (at, None);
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

#[derive(Clone, PartialEq, Debug)]
pub enum Unsure {
    Undecided,
    If(&'static str),
    After(Rest, String),
    /// Behind an error of the document, which is certain itself.
    AfterError(String),
}

impl Unsure {
    pub fn severity(&self) -> crate::linter::Severity {
        match self {
            Unsure::After(Rest::Gap, _) => crate::linter::Severity::Info,
            Unsure::AfterError(_) => crate::linter::Severity::Error,
            _ => crate::linter::Severity::Warning,
        }
    }

    pub fn note(&self) -> String {
        match self {
            Unsure::Undecided => " (possibly)".into(),
            Unsure::If(fact) => format!(" (only if {fact})"),
            Unsure::After(Rest::Assumed, cause) => format!(" (if {cause} holds)"),
            Unsure::After(Rest::Gap, cause) | Unsure::AfterError(cause) => {
                format!(" (may follow from {cause}: check that first)")
            }
        }
    }
}

/// An error after a doubtful row may be its echo, not TeX's.
pub fn doubt(analysis: &Analysis, index: usize) -> Option<Unsure> {
    gap_between(analysis, 0, index)
}

pub fn skipped_between(analysis: &Analysis, from: usize, to: usize) -> bool {
    analysis.facts.skipped_between(from, to)
}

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
        if load.kind.is_package() && load.status != crate::analysis::facts::LoadStatus::NotFound {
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

pub fn referable(o: &Occurrence) -> bool {
    o.kind == OccKind::Label && o.detail.as_deref().is_none_or(|head| matches!(head, "newlabel" | "zref@newlabel"))
}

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

/// Whether `body` reaches a command `wanted` accepts, following macros. A constant such as `` `\. `` (tex.web § 442)
/// is not a call.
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

pub(crate) fn objects(analysis: &Analysis) -> Vec<(Span, Span, String)> {
    let name = |sym| analysis.interner.name(sym);
    let mut floats: HashMap<&str, String> = HashMap::default();
    for def in analysis.facts.defs.iter().filter(|d| name(d.name) == "@captype") {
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

pub(super) type Derived = (std::rc::Rc<dyn std::any::Any>, std::rc::Rc<super::kept::Basis>);
pub(super) type Shared = HashMap<(std::any::TypeId, String), Derived>;

/// Built once per lint run, lazily.
pub struct Index<'a> {
    analysis: &'a Analysis,
    sources: &'a super::fix::Sources,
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
    pub(crate) bib: Once<crate::linter::bibdb::Bib>,
    pub(crate) made_bbl: Once<Option<crate::linter::bibdb::Made>>,
    /// What rules read off the whole run, shared by [`Index::derived`].
    pub(super) derived: RefCell<Shared>,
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
            made_bbl: Once::default(),
            derived: RefCell::default(),
            last,
        }
    }

    /// The first rule asking under `key` makes it for all.
    pub fn derived<T: 'static>(&self, key: &str, make: impl FnOnce() -> T) -> std::rc::Rc<T> {
        let id = (std::any::TypeId::of::<T>(), key.to_string());
        if let Some((found, basis)) = self.derived.borrow().get(&id) {
            self.sources.hang(basis);
            return found.clone().downcast().expect("stored under its type");
        }
        let (made, basis) = self.last.and_then(|last| last.shared(&id)).unwrap_or_else(|| {
            let (made, basis) = self.sources.basis(|| std::rc::Rc::new(make()));
            (made, basis)
        });
        self.sources.hang(&basis);
        self.derived.borrow_mut().insert(id, (made.clone(), basis));
        made.downcast().expect("stored under its type")
    }

    pub fn kin(&self, listed: &[String]) -> std::rc::Rc<crate::queries::xref::Kin> {
        self.derived(&listed.join("\n"), || crate::queries::xref::Kin::of(self.analysis, listed))
    }

    pub fn records_set(&self) -> std::rc::Rc<HashMap<Span, (usize, bool)>> {
        self.derived("", || crate::queries::xref::records_set(self.analysis))
    }

    pub fn written_definition(&self, def: &crate::analysis::facts::Definition) -> bool {
        use crate::engine::builtins::Primitive as P;
        if self.load_col.get(&(def.span.file, def.span.line)).is_some_and(|col| *col <= def.span.col) {
            return false;
        }
        matches!(self.analysis.env.meaning(def.by).prim(), None | Some(P::Def { .. }))
    }

    pub fn expanded(&self) -> &Names {
        self.expanded.get_or_init(self.sources, || Names::of(self.analysis.facts.expansions.iter().map(|e| e.name)))
    }

    pub fn first_loads(&self) -> &HashMap<&'a str, (Vec<String>, Span)> {
        self.first_loads.get_or_init(self.sources, || first_loads(self.analysis))
    }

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

    pub fn label_counters(&self) -> &crate::linter::numbering::LabelCounters<'a> {
        self.label_counters.get_or_init(self.sources, || crate::linter::numbering::LabelCounters::of(self.analysis))
    }

    fn macros(&self) -> &HashMap<Sym, Vec<&'a MacroDef>> {
        self.macros.get_or_init(self.sources, || {
            let mut out: HashMap<Sym, Vec<&'a MacroDef>> = HashMap::default();
            for d in self.analysis.facts.defs.iter().filter(|d| self.own(d.span.file)) {
                d.mac.as_ref().into_iter().for_each(|m| out.entry(d.name).or_default().push(m));
            }
            out
        })
    }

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

    pub fn in_body(&self, o: &Occurrence) -> Option<Span> {
        let at = [Some(o.span), o.expanded].into_iter().flatten().find(|s| self.bodies().contains(s))?;
        let calls: Vec<(Sym, Span)> = o.site.into_iter().chain(o.call).collect();
        let mut names: Vec<Sym> = calls.iter().map(|c| c.0).collect();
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

    pub fn stands(&self, o: &Occurrence) -> impl Iterator<Item = Span> {
        [Some(o.span), o.site.map(|s| s.1), o.expanded].into_iter().flatten()
    }

    pub fn stored(&self, o: &Occurrence) -> Option<Span> {
        let call = o.call.map(|c| c.1).filter(|at| self.own(at.file))?;
        let later = |at: &Span| at.file == call.file && !at.before(call.line, call.col);
        o.expanded.filter(|at| self.own(at.file) && !later(at) && !self.bodies().contains(at))
    }

    pub fn call(&self, o: &Occurrence) -> Option<(Sym, Span)> {
        let foreign = !self.own(o.span.file) || self.bodies().contains(&o.span);
        let outer = o.call.is_some_and(|(_, at)| at == o.span);
        let inner = o.site.filter(|(_, at)| (foreign || outer) && *at != o.span && self.own(at.file));
        inner.or(o.call.filter(|(_, at)| foreign && *at != o.span && self.own(at.file)))
    }

    pub fn document_start(&self) -> Option<Span> {
        *self.document_start.get_or_init(self.sources, || document_start(self.analysis))
    }

    pub fn group(&self, span: Span) -> Option<String> {
        let objects = self.objects.get_or_init(self.sources, || objects(self.analysis));
        let (begin, _, kind) = objects.iter().find(|(b, e, _)| b.file == span.file && (*b..=*e).contains(&span))?;
        Some(format!("{kind}@{}:{}", begin.line, begin.col))
    }

    pub fn recursion(&self) -> &[Recursion] {
        self.recursion.get_or_init(self.sources, || self.analysis.recursion())
    }

    pub fn load_spans(&self) -> &HashSet<Span> {
        self.load_spans.get_or_init(self.sources, || self.analysis.facts.loads.iter().map(|l| l.span).collect())
    }

    pub fn error_spans(&self) -> &HashMap<Span, Span> {
        self.error_spans.get_or_init(self.sources, || {
            let errors = self.analysis.facts.occurrences.iter().filter(|o| is_error(self.analysis, o));
            let mut places: HashMap<Span, Span> = HashMap::default();
            for o in errors {
                let body = self.in_body(o).filter(|at| *at != o.span);
                let hook = o.expanded.filter(|at| Some(o.span) == self.document_start() && self.own(at.file));
                [Some(o.span), body, hook].into_iter().flatten().for_each(|at| _ = places.entry(at).or_insert(o.span));
            }
            places
        })
    }

    pub fn unsure(&self, span: Span) -> Option<&Unsure> {
        let a = self.analysis;
        let build = || {
            // A finding at such a row's own place reports the row and does not rest on it.
            let first = |rest| {
                let rows = a.facts.diagnostics.iter().filter(|d| d.rest() == Some(rest));
                let d = rows.min_by_key(|d| d.after)?;
                let row = a.facts.diagnostics.iter().position(|r| std::ptr::eq(r, d))?;
                Some(((d.after, row, d.uses), [Some(d.span), d.origin], gap_between(a, 0, d.after)?))
            };
            let firsts = [first(Rest::Gap), first(Rest::Assumed)];
            let lacks = |d: &&crate::analysis::facts::Diagnostic| {
                d.code.meaning().reach == crate::analysis::facts::Reach::Lacks
            };
            let lacking: crate::fixed::HashSet<Span> =
                a.facts.diagnostics.iter().filter(lacks).map(|d| d.span).collect();
            let mut at: HashMap<Span, Option<Unsure>> = HashMap::default();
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
            // Expansions come in run order. An undefined name has no vertex, so the next expansion with one bounds
            // it. An expansion under an undecided conditional is unsure.
            let mut index = usize::MAX;
            for (met, e) in a.facts.expansions.iter().enumerate().rev() {
                index = e.node.map_or(index, |n| occurrences.partition_point(|o| o.node <= n));
                fact(e.span, e.meaning == Undefined, e.cds.is_empty(), (index, None), met);
            }
            at
        };
        self.unsure.get_or_init(self.sources, build).get(&span)?.as_ref()
    }

    pub fn own(&self, file: FileId) -> bool {
        let own = || self.analysis.project_file(file);
        self.origins.borrow_mut().get_mut(file as usize).map_or_else(own, |slot| *slot.get_or_insert_with(own))
    }

    pub fn origin(&self, file: FileId) -> &'static str {
        if self.own(file) { "document" } else { "library" }
    }

    pub fn own_definition(&self, def: &crate::analysis::facts::Definition) -> bool {
        def.package.is_none() && def.spelled && self.written_definition(def)
    }

    pub fn used_definition(&self, def: &crate::analysis::facts::Definition) -> bool {
        let live = self.live.get_or_init(self.sources, || live_vertices(self));
        live.get(def.node.index()).copied().unwrap_or(true)
    }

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

    pub fn implements_sibling(&self, def: &crate::analysis::facts::Definition) -> bool {
        let sites = self.sites.get_or_init(self.sources, || Sites::of(self.analysis));
        sites.group(def.span, def.by).any(|i| {
            let other = &self.analysis.facts.defs[i];
            other.name != def.name
                && other.mac.as_ref().is_some_and(|m| m.replacement_text.iter().any(|t| t.cs() == Some(def.name)))
        })
    }
}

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

/// The graph vertices a real read reaches, as a least fixpoint. A definition is live when a live vertex reads it. A
/// definition from a package is live anyway, as the package may read it later. The redefinition check of
/// `\renewcommand` is no use unless it prints the text (`\patchcmd`).
fn live_vertices(index: &Index) -> Vec<bool> {
    use crate::analysis::graph::{EdgeKind, VertexTag};
    let graph = &index.analysis.graph;
    let own: HashSet<crate::engine::env::NodeId> =
        index.analysis.facts.defs.iter().filter(|def| index.own_definition(def)).map(|def| def.node).collect();
    let env = &index.analysis.env;
    let defs = &index.analysis.facts.defs;
    let ours: HashSet<Sym> = defs.iter().filter(|d| index.own(d.span.file)).map(|d| d.name).collect();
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
        let follow = if definition(v) { EdgeKind::DEFINED_BY } else { EdgeKind::READS };
        for &(to, kind) in graph.outgoing(v) {
            if kind.intersects(follow) && !std::mem::replace(&mut live[to.index()], true) {
                work.push(to);
            }
        }
    }
    live
}

/// A runaway (tex.web §§ 336, 396) in library code whose unclosed `{` the document's call opened. Returns that call.
pub fn own_runaway(analysis: &Analysis, d: &crate::analysis::facts::Diagnostic) -> Option<(Span, String)> {
    let at = d.origin.filter(|_| d.code == Code::RunawayArgument && !analysis.project_file(d.span.file))?;
    let text = crate::project::overlay::read_to_string(analysis.file_path(at.file)?).ok()?;
    let start = text.split_inclusive('\n').take(usize::try_from(at.line).ok()?.checked_sub(1)?).map(str::len).sum();
    let rest = &text[start + crate::engine::source::byte_of_col(&text[start..], at.col)..];
    let name: String = rest.chars().skip(1).take_while(|c| c.is_ascii_alphabetic() || *c == '@').collect();
    let mut chars = rest.chars().skip(1 + name.len());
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

/// A proposal for the user to accept, never applied alone.
pub fn providing_package(analysis: &Analysis, name: &str) -> Option<String> {
    if nowhere(analysis, name) {
        return None;
    }
    let index = exports(analysis)?;
    let pick = index.package_for(name);
    let tries = analysis.settings.limits.provider_probes as usize;
    let proposed = index.proposed(name, pick.as_deref());
    // it must also load cleanly under the document's class
    let defines = |p: &String| defines(analysis, p, name);
    // Only a package whose run made the name is proposed.
    let tried = proposed.into_iter().take(tries);
    let found = first_defining(tried.map(|p| (defines(&p), p)));
    found.or_else(|| pick.filter(|p| defines(p).0))
}

fn defines(analysis: &Analysis, package: &str, name: &str) -> (bool, bool) {
    let run = probe(analysis, &[], package, "");
    (run.clean && run.own.contains(name), run.timed)
}

/// The first run that defines the name. None if the clock stopped an earlier one, so machine load never changes the
/// pick.
fn first_defining(mut runs: impl Iterator<Item = ((bool, bool), String)>) -> Option<String> {
    runs.find(|&((defines, timed), _)| defines || timed).and_then(|((defines, _), p)| defines.then_some(p))
}

/// The packages a user loads for `name`, best first. With `uses`, each is one the document's use of the name runs
/// clean under, in one of these texts.
pub fn packages_for(analysis: &Analysis, name: &str, call: Option<&str>, uses: &[String]) -> Vec<String> {
    if nowhere(analysis, name) {
        return Vec::new();
    }
    let Some(index) = exports(analysis) else { return Vec::new() };
    let mut providing = providing_package(analysis, name);
    // A package whose clean run loads the proven one brings the name too (graphicx for graphics).
    let base = providing.as_deref().map(package_file);
    let makes = |p: &String| {
        let run = probe(analysis, &[], p, "");
        run.clean && (run.own.contains(name) || base.as_ref().is_some_and(|b| run.loaded.contains(b)))
    };
    // A name made only where the use stands (`axis` in a picture) is made if the use runs clean.
    let proven = |p: &String| match uses {
        [] => makes(p),
        uses => uses.iter().any(|u| {
            let run = probe(analysis, &[], p, u);
            run.clean && (run.made.contains(name) || makes(p))
        }),
    };
    let called = |p: &String| call.filter(|_| provider(analysis, name).as_ref() == Some(p));
    if let Some(call) = providing.as_ref().and_then(called) {
        providing = provider_for(analysis, name, call, &[]).filter(proven).or(providing);
    }
    let mut packages = providing.as_deref().map(|p| index.wider(p, name)).unwrap_or_default();
    packages.retain(&proven);
    if packages.is_empty() {
        let tries = analysis.settings.limits.provider_probes as usize;
        let whole = providing.as_deref().and_then(|p| index.whole(p)).map(str::to_string);
        // Where the first provider cannot run the use, the next one that makes the name may.
        let others = std::iter::once_with(|| {
            let pick = index.package_for(name);
            let proposed = index.proposed(name, pick.as_deref());
            let later = index.later(name).into_iter().take(tries);
            pick.into_iter().chain(proposed.into_iter().take(tries)).chain(later)
        });
        let mut all = whole.into_iter().chain(providing).chain(others.flatten());
        // Past a trial the clock stopped none wins, so machine load never offers a worse one.
        packages.extend(all.find(|p| defines(analysis, p, name).1 || proven(p)).filter(&proven));
    }
    packages
}

/// What a document lacks to have a name.
pub struct Lacks {
    /// The line that loads it.
    pub load: String,
    /// Other packages or classes that define it, the most used first.
    pub others: Vec<String>,
    /// The smallest document with that line, and its run.
    pub text: String,
    pub run: Analysis,
}

pub fn lacks(analysis: &Analysis, name: &str) -> Option<Lacks> {
    let index = exports(analysis)?;
    let (text, load, own, all) = match index.classes_for(name) {
        classes if !classes.is_empty() => {
            let class = classes[0].clone();
            (trial(&class, &[], "", ""), format!("\\documentclass{{{class}}}"), class, classes)
        }
        _ => {
            let package = packages_for(analysis, name, None, &[]).into_iter().next()?;
            let text = trial(class_of(analysis), std::slice::from_ref(&package), "", "");
            (text, format!("\\usepackage{{{package}}}"), package, index.packages_defining(name))
        }
    };
    let run = crate::util::progress::trial(|| crate::analyze(&text, None, &analysis.settings));
    Some(Lacks { load, others: all.into_iter().filter(|p| *p != own).collect(), text, run })
}

/// Names like `name` that this run or an installed package defines, the most used first.
pub fn names_near(analysis: &Analysis, name: &str) -> Vec<String> {
    const SHOWN: usize = 3;
    let index = exports(analysis);
    let mut known = crate::queries::query::scope_names(analysis);
    known.extend(index.iter().flat_map(|e| e.written_names()).map(str::to_string));
    known.sort_unstable();
    known.dedup();
    let mut near = crate::util::nearest::near(name, &known);
    near.sort_by_cached_key(|&(edits, n)| (edits, std::cmp::Reverse(index.as_ref().map_or(0, |e| e.fame(n)))));
    near.into_iter().take(SHOWN).map(|(_, n)| n.to_string()).collect()
}

fn instead(index: &crate::caches::exports::Exports, package: &str, name: &str) -> Option<String> {
    let loads = |p: &str| index.load_count(&package_file(p));
    let wider = index.wider(package, name).into_iter().find(|p| loads(p) > loads(package));
    wider.or_else(|| index.whole(package).map(str::to_string))
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Probed {
    clean: bool,
    absent: bool,
    /// The clock stopped the probe. It proves nothing and no later package wins over it, so machine load never
    /// offers a worse one. Never cached.
    #[serde(skip)]
    timed: bool,
    /// Never cached: fetched, it can be tried.
    #[serde(skip)]
    missing: bool,
    own: std::sync::Arc<HashSet<String>>,
    made: std::sync::Arc<HashSet<String>>,
    /// The packages the run loaded, by file.
    loaded: std::sync::Arc<HashSet<String>>,
    cut: Option<String>,
}

pub fn missing_file(message: &str) -> Option<&str> {
    let rest = &message[message.find("File `")? + "File `".len()..];
    Some(&rest[..rest.find("' not found")?])
}

/// Whether one of `chosen` defines `name` while `call` runs (tikz's `
/// ode` exists only inside `tikzpicture`). `Err` if one of them is untried, listing the packages whose files were
/// missing (the playground fetches them and asks again).
pub fn defined_by(analysis: &Analysis, chosen: &[String], name: &str, call: &str) -> Result<bool, Vec<String>> {
    made_by(chosen.iter().map(|p| (p.as_str(), probe(analysis, &[], p, call))), name)
}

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

/// The document's class alone, and the settings it runs under.
fn class_alone(analysis: &Analysis) -> (String, crate::project::config::Config) {
    let mut settings = crate::caches::document::probing(&analysis.settings);
    settings.limits = analysis.settings.limits.clone();
    (trial(class_of(analysis), &[], "", ""), settings)
}

/// The settings of a trial under the document's class, whose `steps` come on top of `limits.provider_steps`.
fn beside_class(analysis: &Analysis, steps: u64) -> crate::project::config::Config {
    let mut settings = crate::caches::document::probing(&analysis.settings);
    settings.limits.steps = settings.limits.steps.saturating_add(steps);
    settings
}

/// What an earlier trial found. Without the steps of the class there was none.
fn known_trial(analysis: &Analysis, text: &str) -> Option<Probed> {
    let roots = &analysis.distribution.roots;
    let (alone, settings) = class_alone(analysis);
    let steps = crate::caches::document::known(&alone, roots, &settings)?;
    crate::caches::document::known(text, roots, &beside_class(analysis, steps))
}

/// Runs the class alone if its steps are not known. One that stops adds none.
fn trial_settings(analysis: &Analysis) -> crate::project::config::Config {
    use crate::caches::document::{once, remember};
    let roots = &analysis.distribution.roots;
    let (alone, settings) = class_alone(analysis);
    let mut timed = false;
    let run = || crate::util::progress::trial(|| crate::analyze(&alone, None, &settings));
    let steps = once(&alone, roots, &settings, run, |run: &Analysis| {
        timed = run.limits.iter().any(|l| l.key == "seconds");
        let steps = if run.stopped() { 0 } else { run.steps };
        (steps, !timed && !crate::analysis::probe::unwanted())
    });
    if timed && !crate::analysis::probe::unwanted() {
        remember(&alone, roots, &settings, &steps);
    }
    beside_class(analysis, steps)
}

/// One stopped by the clock is not cached.
fn probe(analysis: &Analysis, with: &[String], package: &str, call: &str) -> Probed {
    probe_beside(analysis, with, package, "", call)
}

fn probe_beside(analysis: &Analysis, with: &[String], package: &str, own: &str, call: &str) -> Probed {
    let loads = loads(with, package);
    let text = trial(class_of(analysis), &loads, own, call);
    let roots = &analysis.distribution.roots;
    match OPEN.with_borrow(Clone::clone) {
        Plan::Off if crate::analysis::probe::leaves_trials() => {
            return known_trial(analysis, &text).unwrap_or_else(|| {
                LEFT.set(LEFT.get() + 1);
                Probed::open()
            });
        }
        Plan::Off if crate::analysis::probe::trials_over(analysis.settings.limits.probe_seconds) => {
            return known_trial(analysis, &text).unwrap_or_else(|| {
                let why = format!("limits.probe_seconds = {} for all trials", analysis.settings.limits.probe_seconds);
                unchecked_trial(package, own, call, why, true);
                Probed::open()
            });
        }
        Plan::Off => {}
        Plan::Open(_) => return Probed::open(),
        Plan::Ahead => {
            return known_trial(analysis, &text).unwrap_or_else(|| {
                if own.is_empty() {
                    OPEN.set(Plan::Open(Trial { loads, call: call.into() }));
                }
                Probed::open()
            });
        }
    }
    let seconds = analysis.settings.limits.probe_seconds;
    let end = crate::analysis::probe::trials_end(seconds);
    let (probed, over) = crate::analysis::probe::until(end, || {
        let settings = trial_settings(analysis);
        let run = || crate::util::progress::trial(|| crate::analyze(&text, None, &settings));
        trial_once(&text, roots, &settings, run, |run| judge(run, &loads))
    });
    if over {
        unchecked_trial(package, own, call, format!("limits.probe_seconds = {seconds} for all trials"), true);
        return Probed::open();
    }
    if probed.timed || probed.missing {
        crate::util::seen::note(crate::util::seen::OPEN);
    }
    if let Some(why) = &probed.cut {
        unchecked_trial(package, own, call, why.clone(), probed.timed);
    }
    probed
}

fn unchecked_trial(package: &str, own: &str, call: &str, why: String, clock: bool) {
    let what = match call {
        _ if !own.is_empty() => format!("whether `{package}` leaves the document's own names"),
        "" => format!("whether `{package}` defines the names asked for"),
        call => format!("whether `{package}` takes `{call}`"),
    };
    crate::analysis::probe::unchecked(crate::analysis::probe::Unchecked { at: None, what, why, cut: true, clock });
}

fn class_of(analysis: &Analysis) -> &str {
    use crate::engine::builtins::LoadKind;
    let installed = |l: &&Load| l.kind == LoadKind::Class && l.file.is_some_and(|f| !analysis.project_file(f));
    analysis.facts.loads.iter().find(installed).map_or("article", |l| l.name.as_str())
}

fn loads(with: &[String], package: &str) -> Vec<String> {
    let mut loads = with.to_vec();
    if with.iter().all(|p| p != package) {
        loads.push(package.into());
    }
    loads
}

fn trial(class: &str, loads: &[String], own: &str, call: &str) -> String {
    let loads: String = loads.iter().map(|p| format!("\\usepackage{{{p}}}\n")).collect();
    format!("\\documentclass{{{class}}}\n{loads}{own}\\begin{{document}}\n{call}\n\\end{{document}}\n")
}

/// One the clock stopped is kept for this process only, so later askers do not rerun it.
fn trial_once(
    text: &str,
    roots: &[std::path::PathBuf],
    settings: &crate::project::config::Config,
    run: impl FnOnce() -> Analysis,
    judge: impl FnOnce(&Analysis) -> (Probed, bool),
) -> Probed {
    let probed = crate::caches::document::once(text, roots, settings, run, judge);
    if probed.timed && !crate::analysis::probe::unwanted() {
        crate::caches::document::remember(text, roots, settings, &probed);
    }
    probed
}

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

fn defs_from<'r>(run: &'r Analysis, package: &str) -> impl Iterator<Item = &'r Definition> {
    let own = package_file(package);
    let files: HashSet<FileId> = (0..run.files.len())
        .filter_map(|f| FileId::try_from(f).ok())
        .filter(|&f| owner(run, f) == Some(own.as_str()))
        .collect();
    run.facts.defs.iter().filter(move |d| files.contains(&d.span.file))
}

fn complaints(run: &Analysis) -> std::collections::BTreeSet<String> {
    let warns = |o: &&Occurrence| o.kind == OccKind::Message && o.key.contains(" Warning: ");
    let warnings = run.facts.occurrences.iter().filter(warns).map(|o| o.key.clone());
    run.facts.raised.iter().map(|e| e.text.clone()).chain(warnings).collect()
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Ordered {
    complaints: std::collections::BTreeSet<String>,
    holds: std::collections::BTreeMap<String, String>,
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

fn judge(run: &Analysis, loads: &[String]) -> (Probed, bool) {
    let package = loads.last().map_or("", String::as_str);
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
    let found = |l: &&crate::analysis::facts::Load| {
        l.kind.is_package() && l.status != crate::analysis::facts::LoadStatus::NotFound
    };
    let loaded = run.facts.loads.iter().filter(found).map(|l| package_file(&l.name)).collect::<HashSet<_>>();
    let hit = run.limits.iter().rfind(|l| matches!(l.key, "seconds" | "memory")).or(run.limits.last());
    let named = |key: &str| match key {
        "seconds" => "probe_seconds".to_string(),
        "steps" => "provider_steps".to_string(),
        key => key.to_string(),
    };
    let shown = |l: &crate::analysis::machine::LimitHit| match l.key {
        "steps" => run.settings.limits.provider_steps.to_string(),
        _ => l.shown(),
    };
    let cut =
        run.stopped().then(|| hit.map_or("a limit".into(), |l| format!("limits.{} = {}", named(l.key), shown(l))));
    let timed = run.limits.iter().any(|l| l.key == "seconds");
    let probed = Probed {
        clean: clean && cut.is_none(),
        absent: absent || cut.is_some(),
        missing: absent,
        own,
        made: all,
        loaded: std::sync::Arc::new(loaded),
        cut,
        timed,
    };
    // One its steps stopped is kept as unproven, under settings that include that limit.
    (probed, !timed && !absent && !crate::analysis::probe::unwanted())
}

impl Probed {
    fn open() -> Probed {
        crate::util::seen::note(crate::util::seen::OPEN);
        let (own, made, loaded) = Default::default();
        Probed { clean: false, absent: true, timed: true, missing: false, own, made, loaded, cut: None }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Trial {
    loads: Vec<String>,
    call: String,
}

#[derive(Clone, Default)]
enum Plan {
    #[default]
    Off,
    Ahead,
    Open(Trial),
}

thread_local!(static OPEN: std::cell::RefCell<Plan> = const { std::cell::RefCell::new(Plan::Off) });

thread_local!(static LEFT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });

/// An answer that raised this count is a guess and must stay open.
pub fn left() -> u64 {
    LEFT.get()
}

pub(crate) fn planning() -> bool {
    OPEN.with_borrow(|plan| !matches!(plan, Plan::Off))
}

struct Planned;

impl Drop for Planned {
    fn drop(&mut self) {
        OPEN.set(Plan::Off);
    }
}

const SIDE_BY_SIDE: usize = 4;

/// Makes the trials the asks will want ahead of time. The asks still decide and redo those nobody may keep.
pub fn ahead<A>(analysis: &Analysis, asks: &[A], ask: impl Fn(&A), call: impl Fn(&A) -> Option<String>) {
    use crate::project::overlay;
    if crate::analysis::probe::leaves_trials() {
        return;
    }
    let settings = crate::caches::document::probing(&analysis.settings);
    let (class, roots) = (class_of(analysis), &analysis.distribution.roots);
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
            if asked.contains(&open) && round.get(&open.loads).is_none_or(|calls| !calls.contains(&open.call)) {
                return false;
            }
            for t in std::iter::once(open).chain(also).filter(|t| asked.insert(t.clone())) {
                round.entry(t.loads).or_default().push(t.call);
            }
            true
        });
        if round.is_empty() || crate::analysis::probe::trials_over(analysis.settings.limits.probe_seconds) {
            break;
        }
        loads += round.len();
        let round: Vec<_> = round.into_iter().collect();
        let end = crate::analysis::probe::trials_end(analysis.settings.limits.probe_seconds);
        let (settings, over) = crate::analysis::probe::until(end, || trial_settings(analysis));
        if over {
            break;
        }
        let files = overlay::files();
        crate::util::parallel(workers, &round, |(packages, calls)| {
            overlay::with_files(files.clone(), || {
                crate::analysis::probe::within_run(started, || {
                    crate::engine::source::with(encoding, || {
                        crate::analysis::probe::until(end, || trials(class, packages, calls, roots, &settings))
                    })
                })
            })
        });
    }
    if analysis.settings.verbose >= 1 && loads > 0 {
        crate::util::progress::note!("satex: {} trials of packages made ahead in {loads} loads", asked.len());
    }
}

fn trials(
    class: &str,
    loads: &[String],
    calls: &[String],
    roots: &[std::path::PathBuf],
    settings: &crate::project::config::Config,
) {
    let mut states = (calls.len() > 1).then(|| crate::analysis::machine::Checkpoints::new(settings));
    for call in calls {
        if crate::analysis::probe::unwanted() {
            break;
        }
        let text = trial(class, loads, "", call);
        let run = || {
            crate::util::progress::trial(|| match &mut states {
                Some(states) => states.analyze_text(&text),
                None => crate::analyze(&text, None, settings),
            })
        };
        let judge = |run: &Analysis| {
            let (probed, keep) = judge(run, loads);
            (probed.clone(), keep && (calls.len() == 1 || probed.cut.is_none()))
        };
        trial_once(&text, roots, settings, run, judge);
    }
}

pub fn provider(analysis: &Analysis, name: &str) -> Option<String> {
    exports(analysis)?.package_for(name)
}

/// The installed package to load for `call` of `name`: the most loaded candidate under which the call runs without
/// certain error, at most `limits.provider_probes` tried, else [`provider`]. `with`: packages loaded for the other
/// names. A package named after `name` (`multirow`) is taken untried.
pub fn provider_for(analysis: &Analysis, name: &str, call: &str, with: &[String]) -> Option<String> {
    let tries = analysis.settings.limits.provider_probes as usize;
    let first = provider(analysis, name);
    if first.as_deref() == Some(name) {
        return first;
    }
    let others = exports(analysis)?.candidates(name).into_iter().filter_map(|f| f.package_stem().map(str::to_string));
    let packages: Vec<String> =
        first.clone().into_iter().chain(others.filter(|p| Some(p) != first.as_ref())).take(tries).collect();
    // Tried alone too, as another provider beside it can spoil the call (pgflibraryplotmarks for tikz's `\node`).
    let verdict = |p: &str| {
        let run = probe(analysis, with, p, call);
        match !run.clean && !with.is_empty() && probe(analysis, &[], p, call).clean {
            true => Probed { clean: true, ..run },
            false => run,
        }
    };
    pick(&packages, verdict, |p, of| package_loads(analysis, p, of)).or(first)
}

/// The first of `packages` under which the call runs clean, else the first untried, never a failed one. A
/// clock-stopped probe ends the search so load never changes the pick.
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

/// LaTeX refuses or loses a package that makes a name the document already has.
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
            let kept = both.iter().map(|n| format!("\\ifx\\{n}\\empty\\else\\errmessage{{\\string\\{n}}}\\fi"));
            !probe_beside(analysis, &[], package, &format!("{made}\n"), &kept.collect::<String>()).clean
        }
    }
}

pub fn loses(report: &crate::linter::Report, from: &str, to: &str) -> bool {
    let analysis = report.analysis();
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

fn package_of(index: &crate::caches::exports::Exports, name: &str) -> Option<String> {
    let package = index.package_for(name)?;
    Some(instead(index, &package, name).unwrap_or(package))
}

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

pub fn compatible(analysis: &Analysis, names: Vec<(String, String)>) -> Vec<(String, String)> {
    if !crate::analysis::tagging::of(analysis).is_some_and(|t| t.active() != Some(false)) {
        return names;
    }
    let files: Vec<String> = names.iter().map(|(_, p)| package_file(p)).collect();
    let codes = crate::analysis::tagging::statuses(analysis, &files);
    names.into_iter().zip(codes).filter(|(_, c)| !matches!(c, Some(1 | 2))).map(|(f, _)| f).collect()
}

pub fn requests_packages(analysis: &Analysis, name: Sym) -> bool {
    let Some(extension) = analysis.interner.lookup("@pkgextension") else { return false };
    analysis.facts.defs.iter().any(|def| {
        def.name == name
            && def.mac.as_ref().is_some_and(|m| m.replacement_text.iter().any(|t| t.cs() == Some(extension)))
    })
}

/// Name, file, role, arguments, how many load the file, and the packages [`Exports::whole`] and [`Exports::wider`] name.
/// The role is `first` for the file to load, `fallback` for another to try and `also` for one that defines the name too.
///
/// [`Exports::whole`]: crate::caches::exports::Exports::whole
/// [`Exports::wider`]: crate::caches::exports::Exports::wider
pub type Exported = (String, String, String, Option<String>, usize, [String; 2]);

pub fn export_names(analysis: &Analysis) -> Vec<Exported> {
    let Some(e) = exports(analysis) else { return Vec::new() };
    let mut instead: crate::fixed::HashMap<String, [String; 2]> = Default::default();
    let named = e.names(analysis.settings.limits.provider_probes as usize).into_iter();
    let rows = named.map(|(name, file)| {
        let package = file.without_sty();
        let args = match name.strip_prefix('=').filter(|n| !n.is_empty()) {
            Some(name) => e.arguments_in(name, &file),
            None if file.is_class_file() => e.arguments_in(&name, &file),
            None => e.arguments(&name, package),
        };
        let args = args.map(str::to_string);
        let loads = e.load_count(&file);
        let sty = |p: String| package_file(p);
        let instead = match name.starts_with(['+', '=']) {
            true => Default::default(),
            false => (instead.entry(file.clone()))
                .or_insert_with(|| {
                    let wider: Vec<String> = e.wider(package, &name).into_iter().map(sty).collect();
                    [e.whole(package).map(|p| sty(p.to_string())).unwrap_or_default(), wider.join(",")]
                })
                .clone(),
        };
        let (role, name) = match name.chars().next().filter(|_| name.len() > 1) {
            Some('+') => ("fallback", name[1..].to_string()),
            Some('=') => ("also", name[1..].to_string()),
            _ => ("first", name),
        };
        (name, file, role.to_string(), args, loads, instead)
    });
    let mut rows: Vec<Exported> = rows.collect();
    let rank = |role: &str| ["first", "fallback", "also"].iter().position(|r| *r == role);
    rows.sort_by(|a, b| (&a.0, &a.1, rank(&a.2)).cmp(&(&b.0, &b.1, rank(&b.2))));
    rows.dedup_by(|next, kept| {
        let same = (&next.0, &next.1) == (&kept.0, &kept.1);
        if same {
            kept.2 += &format!(", {}", next.2);
            kept.3 = kept.3.take().or(next.3.take());
        }
        same
    });
    rows.sort_by(|a, b| {
        (&a.0, !a.2.starts_with("first"), b.4, &a.1).cmp(&(&b.0, !b.2.starts_with("first"), a.4, &b.1))
    });
    rows
}

pub fn unread(analysis: &Analysis, sources: &super::fix::Sources) -> Vec<String> {
    let load = &analysis.settings.load;
    let mut files = super::fix::Edits { analysis, sources }.listed();
    files.retain(|f| match f.package_stem() {
        Some(package) => load.packages && !load.skip.iter().any(|s| s == package) && !loaded(analysis, package),
        None => load.classes && !load.skip.iter().any(|s| Some(s.as_str()) == f.class_stem()),
    });
    files
}

pub fn export_loads(analysis: &Analysis) -> Vec<(String, usize, String)> {
    let Some(e) = exports(analysis) else { return Vec::new() };
    e.loading().map(|(f, loads)| (f.to_string(), e.load_count(f), loads.join(","))).collect()
}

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

pub fn export_arguments(analysis: &Analysis, name: &str, package: &str) -> Option<String> {
    exports(analysis)?.arguments(name, package).map(str::to_string)
}

pub fn loading(analysis: &Analysis, package: &str) -> Option<Analysis> {
    let class = !installed_package(analysis, package);
    let text = match class {
        true => trial(package, &[], "", ""),
        false => trial(class_of(analysis), &[package.to_string()], "", ""),
    };
    let settings = if class { crate::caches::document::probing(&analysis.settings) } else { trial_settings(analysis) };
    let run = crate::util::progress::trial(|| crate::analyze(&text, None, &settings));
    (!run.stopped()).then_some(run)
}

pub fn installed_package(analysis: &Analysis, name: &str) -> bool {
    let file = package_file(name);
    exports(analysis).is_some_and(|e| e.files.contains(&file))
        || crate::caches::distribution::has_file(&analysis.distribution.roots, &file)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Guard {
    Refuses,
    Keeps,
    Blind,
}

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

pub fn users_of(analysis: &Analysis, file: &str) -> usize {
    exports(analysis).map_or(0, |e| e.users_of(file))
}

pub fn package_loads(analysis: &Analysis, a: &str, b: &str) -> bool {
    exports(analysis).is_some_and(|e| e.reaches(&package_file(a), &package_file(b)))
}

pub fn providing_library(analysis: &Analysis, name: &str) -> Option<String> {
    let tikz = loaded(analysis, "tikz");
    let usable = |load: &String| {
        load_parts(load).and_then(|(cmd, _)| analysis.interner.lookup(cmd)).is_some_and(|s| analysis.env.is_defined(s))
    };
    let exports = exports(analysis)?;
    let kinded = crate::caches::exports::DECLARED.map(|kind| format!("{kind}:{name}"));
    let mut providers = kinded.iter().flat_map(|n| exports.providers(std::slice::from_ref(n)));
    providers.find_map(|(file, _)| library_load(&file, tikz).filter(usable))
}

pub fn declared(analysis: &Analysis, kind: &str) -> Vec<(String, Vec<String>)> {
    exports(analysis).map_or(Vec::new(), |e| e.declared(kind))
}

pub fn library_declared(analysis: &Analysis, kind: &str) -> Vec<(String, String)> {
    let Some(index) = exports(analysis) else { return Vec::new() };
    let tikz = loaded(analysis, "tikz");
    index
        .declared(kind)
        .into_iter()
        .filter_map(|(name, files)| Some((name, files.iter().find_map(|f| library_load(f, tikz))?)))
        .collect()
}

fn library_load(file: &str, tikz: bool) -> Option<String> {
    let stem = file.strip_suffix(".code.tex")?;
    let (lib, pgf) = match stem.strip_prefix("tikzlibrary") {
        Some(lib) => (lib, false),
        None => (stem.strip_prefix("pgflibrary")?, !tikz),
    };
    Some(format!("\\use{}library{{{lib}}}", if pgf { "pgf" } else { "tikz" }))
}

pub fn load_parts(load: &str) -> Option<(&str, &str)> {
    let (cmd, rest) = load.trim().strip_prefix('\\')?.split_once('{')?;
    Some((cmd, rest.strip_suffix('}')?))
}

pub use crate::engine::tex::uncommented_text as uncommented;

type NameIndex = std::sync::Arc<std::sync::OnceLock<std::sync::Arc<crate::caches::exports::Exports>>>;

/// The export index and its definers. When a run knows a definer the index lacks, it is rebuilt with both, never
/// fewer: an index built without `
/// ewenvironment` would name amstex for `align`.
fn index(analysis: &Analysis) -> (NameIndex, std::sync::Arc<Vec<String>>) {
    type Held = (u64, std::sync::Arc<Vec<String>>, NameIndex);
    static INDEX: std::sync::Mutex<Option<Held>> = std::sync::Mutex::new(None);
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

fn run_definers(analysis: &Analysis) -> std::sync::Arc<Vec<String>> {
    type Of = (u64, std::sync::Arc<Vec<String>>);
    static KEPT: std::sync::Mutex<Vec<Of>> = std::sync::Mutex::new(Vec::new());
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

static BUILDS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The index of the whole installation takes seconds to build: findings that must come at once are open without it,
/// and a question that may be dropped is dropped while another thread builds.
pub fn exports(analysis: &Analysis) -> Option<std::sync::Arc<crate::caches::exports::Exports>> {
    use crate::analysis::probe::{abandon_if_stale, held_here, leaves_trials};
    if (leaves_trials() || held_here()) && !exports_ready(analysis) {
        if leaves_trials() {
            LEFT.set(LEFT.get() + 1);
            return None;
        }
        while BUILDS.load(std::sync::atomic::Ordering::Acquire) {
            crate::util::progress::pause();
            abandon_if_stale();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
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

/// The whole index takes a tenth of a second in a browser, so it waits for a typed name or an idle page.
fn exports_for(
    analysis: &Analysis,
    files: &[String],
    names: &[String],
) -> Option<std::sync::Arc<crate::caches::exports::Exports>> {
    type Part = (u64, Vec<String>, Vec<String>, std::sync::Arc<crate::caches::exports::Exports>);
    static PARTS: std::sync::Mutex<Vec<Part>> = std::sync::Mutex::new(Vec::new());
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

fn builder(analysis: &Analysis) -> impl FnOnce() -> crate::caches::exports::Exports + Send + use<> {
    let (roots, definers) = (analysis.distribution.roots.clone(), index(analysis).1);
    let cache = crate::caches::format::enabled_cache_dir(&analysis.settings);
    let limits = analysis.settings.limits.clone();
    move || crate::caches::exports::Exports::of(&roots, cache.as_deref(), &definers, &limits)
}

/// Whether no installed file holds `name`, known without the index: a misspelt name waits for none. After a few such
/// names the index is the cheaper answer.
fn nowhere(analysis: &Analysis, name: &str) -> bool {
    const SEARCHES: usize = 4;
    static ABSENT: std::sync::Mutex<(u64, Vec<String>)> = std::sync::Mutex::new((0, Vec::new()));
    if crate::analysis::probe::leaves_trials() || analysis.distribution.bundle.is_some() {
        return false;
    }
    let (index, definers) = index(analysis);
    if index.get().is_some() {
        return false;
    }
    let roots = &analysis.distribution.roots;
    let id = crate::caches::distribution::index_id(roots);
    let mut absent = crate::util::lock(&ABSENT);
    if absent.0 != id {
        *absent = (id, Vec::new());
    }
    if absent.1.iter().any(|n| n == name) {
        return true;
    }
    let cache = crate::caches::format::enabled_cache_dir(&analysis.settings);
    let nowhere = absent.1.len() < SEARCHES
        && crate::caches::exports::Exports::nowhere(
            roots,
            cache.as_deref(),
            &definers,
            &analysis.settings.limits,
            name,
        );
    if nowhere {
        absent.1.push(name.to_string());
    }
    nowhere
}

pub fn exports_ready(analysis: &Analysis) -> bool {
    let (index, _) = index(analysis);
    if index.get().is_some() || analysis.distribution.bundle.is_some() {
        return true;
    }
    use std::sync::atomic::Ordering::AcqRel;
    if BUILDS.swap(true, AcqRel) {
        return false;
    }
    let build = builder(analysis);
    let run = move || {
        let _ = crate::util::guard::caught(|| _ = index.get_or_init(|| std::sync::Arc::new(build())));
        BUILDS.store(false, std::sync::atomic::Ordering::Release);
    };
    let started = std::thread::Builder::new().name("exports".into()).spawn(run).is_ok();
    if !started {
        BUILDS.store(false, std::sync::atomic::Ordering::Release);
    }
    !started
}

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
            const MIN_DEFINITIONS: usize = 20;
            if defined.len() < MIN_DEFINITIONS {
                return false;
            }
            let Some((_, text)) = sources.text(*file) else { return false };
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

    #[test]
    fn unknown_values_read_as_one_ellipsis() {
        let raw = "Suggested extra height (\\-16384..16383#8970.8059.0\u{2}unknown name:text of:x .\\\u{2}unknown name:text of:y pt)";
        assert_eq!(readable(raw), "Suggested extra height (… pt)");
        let hashed = "Undefined color model `\u{2}unknown name:text of:a 498e155c8bbc32aad8afc2b7edaa6b2b, 553a8a6ec0bbc32aad8afc2b7edaa6b2'";
        assert_eq!(readable(hashed), "Undefined color model `…'");
        assert_eq!(readable("operator `\u{10fffc}'"), "operator `…'");
        assert_eq!(readable("width 3.5pt, 42 items"), "width 3.5pt, 42 items");
        let one_of = "divide `\\\u{2}unknown name:one of:[245f27822acc4a9e63a20e052daa6e22, \
                      bacbdd01d8bbacd1e2180721dad61bf7]\u{8}ds+ ' by zero";
        assert_eq!(readable(one_of), "divide `… ' by zero");
        assert_eq!(readable("calculate `1/0.\\\u{2}unknown digits:\u{4}23\u{5}5 '"), "calculate `1/0.… '");
        let printed = [
            (r"\^^Bunknown digits:-2147483648..2147483647#12.297145.0", "…"),
            (r"\^^Bunknown name:text of:dslo_*^^D5", "…"),
            (r"\^^Bcount10", r"\count10"),
        ];
        let math = "\u{e000}\u{6}1\u{e001}∑\u{e000}\u{6}\u{e001}";
        assert_eq!(readable(&format!("{math} \u{6}4")), format!("{math} …"));
        for (name, read) in printed {
            assert!(super::names_internals(name), "{name}");
            assert_eq!(readable(name), read);
        }
        assert!(!super::names_internals(r"\straftat{2c23b40e24b957da589ac529572b5849}"));
    }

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

    #[test]
    fn the_trials_of_a_run_share_their_seconds() {
        use crate::analysis::probe::{trials_over, within_run};
        within_run(None, || {
            assert!(!trials_over(1), "the first trial starts");
            std::thread::sleep(std::time::Duration::from_millis(1100));
            assert!(within_run(None, || trials_over(1)), "none is begun after them");
            let end = crate::analysis::probe::trials_end(1);
            let (stale, over) = crate::analysis::probe::until(end, crate::analysis::probe::unwanted);
            assert!(stale && over, "one that runs is stopped then");
        });
        assert!(!within_run(None, || trials_over(1)), "another run has its own");
        assert!(!trials_over(1), "outside a run each trial has only its own limits");
    }

    #[test]
    fn a_probe_is_bounded_by_steps_not_the_clock() {
        const STACK: usize = 2 << 20;
        const LIMIT: std::time::Duration = std::time::Duration::from_secs(900);
        let (done, ended) = std::sync::mpsc::channel();
        let run = move || {
            probes();
            done.send(()).expect("a waiting test");
        };
        std::thread::Builder::new().stack_size(STACK).spawn(run).expect("a thread");
        ended.recv_timeout(LIMIT).expect("the probes end in time, without a panic");
    }

    #[test]
    fn no_package_wins_over_a_preferred_one_the_clock_stopped() {
        let first = |runs: &[(bool, bool)]| {
            super::first_defining(runs.iter().enumerate().map(|(i, &run)| (run, i.to_string())))
        };
        assert_eq!(first(&[(false, false), (true, false)]).as_deref(), Some("1"));
        assert_eq!(first(&[(false, true), (true, false)]), None);
    }

    #[test]
    fn a_probe_the_clock_stopped_keeps_its_package_the_pick() {
        let probed = |clean, absent, timed| super::Probed {
            clean,
            absent,
            timed,
            missing: false,
            own: Default::default(),
            made: Default::default(),
            loaded: Default::default(),
            cut: timed.then(|| "limits.probe_seconds = 20".into()),
        };
        let packages: Vec<String> = ["amsfonts", "amssymb", "amstex"].map(String::from).into();
        let verdict = |p: &str| match p {
            "amsfonts" => probed(false, true, true),
            _ => probed(true, false, false),
        };
        assert_eq!(super::pick(&packages, verdict, |_, _| false).as_deref(), Some("amsfonts"));
        let verdict = |p: &str| match p {
            "amsfonts" => probed(false, true, false),
            _ => probed(p == "amstex", false, false),
        };
        assert_eq!(super::pick(&packages, verdict, |_, _| false).as_deref(), Some("amstex"));
    }

    #[test]
    fn an_untried_package_may_define_the_name() {
        let probed = |absent: bool, made: &[&str]| super::Probed {
            clean: !absent,
            absent,
            timed: false,
            missing: absent,
            own: Default::default(),
            made: std::sync::Arc::new(made.iter().map(|m| m.to_string()).collect()),
            loaded: Default::default(),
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
        let (alone, settings) = super::class_alone(&analysis);
        let roots = &analysis.distribution.roots;
        let class: u64 = crate::caches::document::known(&alone, roots, &settings).expect("its class was run");
        cfg.limits.provider_steps = class / 2;
        let analysis = crate::analyze(doc, None, &cfg);
        assert!(super::probe(&analysis, &[], "xspace", "\\xspace").clean, "the class takes none of xspace's steps");
        cfg.limits.provider_steps = 1;
        let mut analysis = crate::analyze(doc, None, &cfg);
        let cut = super::probe(&analysis, &[], "tikz", call);
        assert!(!cut.clean && cut.absent && !cut.timed, "cut by steps: untried, not refused");
        let text = super::trial("article", &["tikz".into()], "", call);
        let settings = super::trial_settings(&analysis);
        let kept = crate::caches::document::known::<super::Probed>(&text, &analysis.distribution.roots, &settings);
        assert!(kept.is_some_and(|k| !k.clean), "a stopped trial is remembered, so no run pays it again");
        assert!(
            cut.cut.as_deref().is_some_and(|c| c.contains("provider_steps")),
            "the cut names its limit: {:?}",
            cut.cut
        );
        analysis.settings.limits.steps = class / 2;
        let settings = super::trial_settings(&analysis);
        assert_eq!(settings.limits.steps, 1, "a class that stops lends its trials no steps");
        let (alone, settings) = super::class_alone(&analysis);
        let kept = crate::caches::document::known(&alone, &analysis.distribution.roots, &settings);
        assert_eq!(kept, Some(0_u64), "and is not run again");
    }
}

/// The inline math delimiters for a file (`conventions.math.inline`). `auto` takes `$` if `\(` is undefined or the
/// file only uses `$`, else `\(` (ltmath.dtx).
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
    let dollars = body.replace("\\\\", "").replace("\\$", "").replace("$$", "").contains('$');
    match !defined || (dollars && !body.contains("\\(")) {
        true => ("$", "$"),
        false => LATEX,
    }
}
