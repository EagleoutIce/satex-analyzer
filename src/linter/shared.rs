use crate::fixed::{HashMap, HashSet};
use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;

use crate::analysis::facts::{Load, Occurrence, Rest};
use crate::analysis::machine::{Analysis, Recursion};
use crate::engine::builtins::OccKind;
use crate::engine::tex::{FileId, Span, Sym};

/// Whether the author can write `name` as a command: its characters are letters in the document (catcode 11),
/// or it is one character (`\\,`). `@`, `_` and `:` (`\\reserved@a`, expl3's `\\l__foo_tl`) are letters only in
/// package code, so a finding meant for the author never names such a command.
pub fn writable(name: &str) -> bool {
    name.chars().count() == 1 || name.chars().all(char::is_alphabetic)
}

/// `text` as the author reads it. An uncomputed name is held under satex's mark (`\u{2}unknown name:r@sec:…`),
/// raw in TeX's messages or `^^B` as TeX prints it. It becomes its known head and `…` (`\\r@sec:…`); an unknown
/// text becomes `…` alone.
pub fn readable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let raw = rest.find("\u{2}unknown").map(|at| (at, 1));
        let printed = rest.find("^^Bunknown").map(|at| (at, 3));
        let Some((at, mark)) = [raw, printed].into_iter().flatten().min() else { break };
        out.push_str(&rest[..at]);
        // the mark (`unknown name:`), an unknown text's kind (`text of:`), then the name to a space or quote
        let body = &rest[at + mark..];
        let body = body.split_once(':').map_or(body, |(_, b)| b);
        let kind = [crate::analysis::machine::TYPED_TEXT, crate::analysis::machine::explore::ONE_OF]
            .into_iter()
            .find(|k| body.starts_with(k));
        let body = &body[kind.map_or(0, str::len)..];
        let end = body.find(|c: char| c.is_whitespace() || matches!(c, '`' | '\'' | '"')).unwrap_or(body.len());
        let head: String = match kind {
            None => body[..end].chars().take_while(|c| !c.is_control() && *c != '^').collect(),
            Some(_) => String::new(),
        };
        if kind.is_some() && out.ends_with('\\') {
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
    let out = RAW.replace_all(&out, "…");
    RUN.replace_all(&out, "…").into_owned()
}

/// Whether `\\errmessage` raised the message, under any name (`\\tex_errmessage:D`, an alias): what stops a real
/// run (tex.web § 1283).
pub fn is_error(analysis: &Analysis, o: &crate::analysis::facts::Occurrence) -> bool {
    o.kind == OccKind::Message
        && o.detail.as_deref().and_then(|d| analysis.interner.lookup(d)).and_then(|d| analysis.env.meaning(d).prim())
            == Some(crate::engine::builtins::Primitive::Message { error: true })
}

/// Where the document asked for what stands at `span`, and the file it reads there that led to it: up the loads
/// from a library file to the document's request. A load no file's text asks for (a hook's code runs it) stands
/// in library code: the document's call it ran under is where its errors are the author's.
/// Where no text of the author asked (the document made for a package alone, what `load.expect` reads first), it
/// stays where it stands: such a file is the job's or one a load reads, never one the run made up.
pub fn requested_at<'a>(analysis: &'a Analysis, view: &super::text::View, at: Span) -> (Span, Option<&'a str>) {
    let written = |file| file == analysis.main_file || analysis.facts.loads.iter().any(|l| l.file == Some(file));
    let (mut span, mut via) = (at, None);
    for _ in 0..64 {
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

/// The tables and figures the run entered and left, outermost first.
pub(crate) fn objects(analysis: &Analysis) -> Vec<(Span, Span, &'static str)> {
    let kind = |key: &str| match key.trim_end_matches('*') {
        "table" | "sidewaystable" | "longtable" | "tabular" | "tabularx" => Some("table"),
        "figure" | "sidewaysfigure" => Some("figure"),
        _ => None,
    };
    let found = environments(analysis, |key| kind(key).is_some());
    found.into_iter().map(|(b, e, key)| (b, e, kind(key).unwrap_or("table"))).collect()
}

/// The environments named as `keep` wants that the run entered and left: where each began and
/// ended, outermost first.
pub(crate) fn environments(analysis: &Analysis, keep: impl Fn(&str) -> bool) -> Vec<(Span, Span, &str)> {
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

/// Maps the rules would each rebuild over the fact list: built once per lint run and shared via
/// [`crate::linter::Report`], lazily where a map costs more than its users.
pub struct Index<'a> {
    analysis: &'a Analysis,
    /// Leftmost column of a load on each line it stands on.
    load_col: HashMap<(FileId, u32), u32>,
    expanded: OnceCell<Names>,
    first_loads: OnceCell<HashMap<&'a str, (Vec<String>, Span)>>,
    definition_order: OnceCell<HashMap<Sym, Span>>,
    labels: OnceCell<BTreeMap<&'a str, &'a Occurrence>>,
    bodies: OnceCell<HashSet<Span>>,
    document_start: OnceCell<Option<Span>>,
    recursion: OnceCell<Vec<Recursion>>,
    load_spans: OnceCell<HashSet<Span>>,
    error_spans: OnceCell<HashSet<Span>>,
    unsure: OnceCell<HashMap<Span, Option<Unsure>>>,
    sites: OnceCell<Sites>,
    origins: RefCell<Vec<Option<&'static str>>>,
    live: OnceCell<Vec<bool>>,
    objects: OnceCell<Vec<(Span, Span, &'static str)>>,
    /// The `.bib` databases and the style's model, for the rules on them.
    pub(crate) bib: OnceCell<crate::linter::bibdb::Bib>,
}

impl<'a> Index<'a> {
    pub fn of(analysis: &'a Analysis) -> Index<'a> {
        let mut load_col: HashMap<(FileId, u32), u32> = HashMap::default();
        for load in &analysis.facts.loads {
            load_col
                .entry((load.span.file, load.span.line))
                .and_modify(|col| *col = (*col).min(load.span.col))
                .or_insert(load.span.col);
        }
        Index {
            analysis,
            load_col,
            expanded: OnceCell::new(),
            first_loads: OnceCell::new(),
            definition_order: OnceCell::new(),
            labels: OnceCell::new(),
            bodies: OnceCell::new(),
            document_start: OnceCell::new(),
            recursion: OnceCell::new(),
            load_spans: OnceCell::new(),
            error_spans: OnceCell::new(),
            unsure: OnceCell::new(),
            sites: OnceCell::new(),
            origins: RefCell::new(vec![None; analysis.files.len()]),
            live: OnceCell::new(),
            objects: OnceCell::new(),
            bib: OnceCell::new(),
        }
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
        self.expanded.get_or_init(|| Names::of(self.analysis.facts.expansions.iter().map(|e| e.name)))
    }

    pub fn first_loads(&self) -> &HashMap<&'a str, (Vec<String>, Span)> {
        self.first_loads.get_or_init(|| first_loads(self.analysis))
    }

    /// Each package load after that package's first, with the options the
    /// first load gave, where it stands, and that load itself.
    pub fn reloads(&'a self) -> impl Iterator<Item = (&'a Load, &'a [String], Span, Option<&'a Load>)> {
        let loads = &self.analysis.facts.loads;
        loads.iter().filter(|load| load.kind.is_package()).filter_map(|load| {
            let (options, at) = self.first_loads().get(load.name.as_str()).filter(|(_, at)| *at != load.span)?;
            let first = loads.iter().find(|l| l.span == *at && l.name == load.name);
            Some((load, options.as_slice(), *at, first))
        })
    }

    pub fn definition_order(&self) -> &HashMap<Sym, Span> {
        self.definition_order.get_or_init(|| definition_order(self.analysis))
    }

    pub fn labels(&self) -> &BTreeMap<&'a str, &'a Occurrence> {
        self.labels.get_or_init(|| labels(self.analysis))
    }

    /// The document call an occurrence came out of, when its own text is
    /// not the document's: a macro body or a package's code.
    pub fn call(&self, o: &Occurrence) -> Option<(Sym, Span)> {
        let bodies = self.bodies.get_or_init(|| {
            let defs = self.analysis.facts.defs.iter().filter(|d| self.origin(d.span.file) == "document");
            defs.filter_map(|d| d.mac.as_ref()).flat_map(|m| m.replacement_text.iter().map(|t| t.span)).collect()
        });
        let foreign = self.origin(o.span.file) != "document" || bodies.contains(&o.span);
        // The innermost command of the call's own text (`\begin{nb}` inside
        // `\sbox{…}{…}`) is closer than the call, for an occurrence at it too.
        let outer = o.call.is_some_and(|(_, at)| at == o.span);
        let inner = o.site.filter(|(_, at)| (foreign || outer) && self.origin(at.file) == "document");
        inner.or(o.call.filter(|(_, at)| foreign && *at != o.span && self.origin(at.file) == "document"))
    }

    pub fn document_start(&self) -> Option<Span> {
        *self.document_start.get_or_init(|| document_start(self.analysis))
    }

    /// The outermost table or figure around `span`, as `table@line:col`:
    /// findings on one object share it.
    pub fn group(&self, span: Span) -> Option<String> {
        let objects = self.objects.get_or_init(|| objects(self.analysis));
        let (begin, _, kind) = objects.iter().find(|(b, e, _)| b.file == span.file && (*b..=*e).contains(&span))?;
        Some(format!("{kind}@{}:{}", begin.line, begin.col))
    }

    /// [`Analysis::recursion`] runs two strongly-connected-component passes
    /// over the call graph, and several rules want the same answer.
    pub fn recursion(&self) -> &[Recursion] {
        self.recursion.get_or_init(|| self.analysis.recursion())
    }

    pub fn load_spans(&self) -> &HashSet<Span> {
        self.load_spans.get_or_init(|| self.analysis.facts.loads.iter().map(|l| l.span).collect())
    }

    /// Where an `\errmessage`-family occurrence stands.
    pub fn error_spans(&self) -> &HashSet<Span> {
        self.error_spans.get_or_init(|| {
            self.analysis.facts.occurrences.iter().filter(|o| is_error(self.analysis, o)).map(|o| o.span).collect()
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
                Some(((d.after, row), [Some(d.span), d.origin], gap_between(a, 0, d.after)?))
            };
            let firsts = [first(Rest::Gap), first(Rest::Assumed)];
            let mut at: HashMap<Span, Option<Unsure>> = HashMap::default();
            // `index`: the occurrences before the fact, and for a row its place among the rows.
            let mut fact = |span: Span, error: bool, certain: bool, index: (usize, Option<usize>)| {
                let rests = |((after, row), own, _): &&((usize, usize), [Option<Span>; 2], Unsure)| {
                    index.1.map_or(*after <= index.0, |at| *row < at) && !own.contains(&Some(span))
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
                fact(o.span, is_error(a, o), o.certain, (i, None));
            }
            let exact =
                |d: &&crate::analysis::facts::Diagnostic| d.severity == crate::analysis::facts::Severity::Warning;
            for (row, d) in a.facts.diagnostics.iter().enumerate().filter(|(_, d)| exact(d)) {
                [Some(d.span), d.origin]
                    .into_iter()
                    .flatten()
                    .for_each(|span| fact(span, true, true, (d.after, Some(row))));
            }
            use crate::analysis::facts::MeaningKind::Undefined;
            // Expansions and vertices come in run order. An undefined name has no vertex, so the occurrences before
            // the next expansion with one bound those before it. An expansion under an undecided conditional is
            // also unsure: its place differs per run.
            let mut index = usize::MAX;
            for e in a.facts.expansions.iter().rev() {
                index = e.node.map_or(index, |n| occurrences.partition_point(|o| o.node <= n));
                fact(e.span, e.meaning == Undefined, e.cds.is_empty(), (index, None));
            }
            at
        };
        self.unsure.get_or_init(build).get(&span)?.as_ref()
    }

    /// [`crate::queries::query::origin`], which compares whole paths, per file
    /// rather than per finding.
    pub fn origin(&self, file: FileId) -> &'static str {
        let mut origins = self.origins.borrow_mut();
        match origins.get_mut(file as usize) {
            Some(Some(known)) => known,
            Some(slot) => slot.insert(crate::queries::query::origin(self.analysis, file)),
            None => crate::queries::query::origin(self.analysis, file),
        }
    }

    /// Whether the document wrote `def`: made outside any package, by a
    /// command the document wrote, under a name its own files hold.
    pub fn own_definition(&self, def: &crate::analysis::facts::Definition) -> bool {
        def.package.is_none() && def.spelled && self.written_definition(def)
    }

    /// Whether what `def` made may be read: its graph vertex is live.
    pub fn used_definition(&self, def: &crate::analysis::facts::Definition) -> bool {
        let live = self.live.get_or_init(|| live_vertices(self));
        live.get(def.node.index()).copied().unwrap_or(true)
    }

    /// Whether another name the same call defined calls `def`, which makes
    /// `def` that name's implementation rather than a definition of its own:
    /// `\newcommand` writes both `\fe` and its `\\fe`.
    pub fn implements_sibling(&self, def: &crate::analysis::facts::Definition) -> bool {
        let sites = self.sites.get_or_init(|| Sites::of(self.analysis));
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
fn live_vertices(index: &Index) -> Vec<bool> {
    use crate::analysis::graph::{EdgeKind, VertexTag};
    let graph = &index.analysis.graph;
    let own: HashSet<crate::engine::env::NodeId> =
        index.analysis.facts.defs.iter().filter(|def| index.own_definition(def)).map(|def| def.node).collect();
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
            Some(_) => !made_of[v.index()],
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
    let at = d.origin.filter(|_| d.code == "runaway-argument" && !analysis.project_file(d.span.file))?;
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
    proposed.into_iter().take(tries).chain(pick).find(|p| {
        let run = probe(analysis, &[], p, "");
        run.clean && run.own.contains(name)
    })
}

/// The installed packages that define `name` and all that `package` defines ([`Exports::wider`]).
///
/// [`Exports::wider`]: crate::caches::exports::Exports::wider
pub fn wider_packages(analysis: &Analysis, package: &str, name: &str) -> Vec<String> {
    exports(analysis).map_or(Vec::new(), |e| e.wider(package, name))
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
    own: std::sync::Arc<HashSet<String>>,
    /// Every name the package's files defined during the run, in a group too.
    made: std::sync::Arc<HashSet<String>>,
}

/// A document of the run's class that loads `with`, then `package`, and makes `call`, run once per
/// process for that text and the settings it runs under. It runs without wall-clock limit: what
/// it says depends on the installation and the settings, never on the machine's load. Its step
/// limits bound it.
/// The file a LaTeX "File `⟨name⟩' not found" error names: a lookup that found nothing, not a
/// fault of the code that made it.
pub(crate) fn missing_file(message: &str) -> Option<&str> {
    let rest = &message[message.find("File `")? + "File `".len()..];
    Some(&rest[..rest.find("' not found")?])
}

/// Whether one of the packages `chosen` defines `name` while `call` runs (tikz's `\\node`, set only inside
/// `tikzpicture`). No index lists it as an export, but the name is that package's.
pub fn defined_by(analysis: &Analysis, chosen: &[String], name: &str, call: &str) -> bool {
    chosen.iter().any(|p| probe(analysis, &[], p, call).made.contains(name))
}

fn probe(analysis: &Analysis, with: &[String], package: &str, call: &str) -> Probed {
    use crate::engine::builtins::LoadKind;
    type Runs = HashMap<(u64, Vec<std::path::PathBuf>, String), Probed>;
    static RUNS: std::sync::Mutex<Option<Runs>> = std::sync::Mutex::new(None);
    // LaTeX's standard class where the run names none
    let class = analysis.facts.loads.iter().find(|l| l.kind == LoadKind::Class).map_or("article", |l| l.name.as_str());
    let loads: String = with.iter().filter(|p| *p != package).map(|p| format!("\\usepackage{{{p}}}\n")).collect();
    let text = format!(
        "\\documentclass{{{class}}}\n{loads}\\usepackage{{{package}}}\n\\begin{{document}}\n{call}\n\\end{{document}}\n"
    );
    let mut settings = analysis.settings.clone();
    // its own budget, never the run's: a probe of 100 paths ran past any limit (limits.seconds was 0 here).
    // Steps decide; the clock only stops a stuck one.
    settings.limits.steps = analysis.settings.limits.provider_steps;
    settings.limits.seconds = analysis.settings.limits.probe_seconds;
    let digest = crate::caches::format::digest(serde_json::to_string(&settings).unwrap_or_default().as_bytes());
    let key = (digest, analysis.distribution.roots.clone(), text);
    if let Some(p) = RUNS.lock().ok().and_then(|r| r.as_ref()?.get(&key).cloned()) {
        return p;
    }
    // The verdict outlives the process ([`Kept`]): a warm lint runs no probe again.
    let memo = |probed: &Probed| {
        RUNS.lock().ok().map(|mut runs| runs.get_or_insert_with(HashMap::default).insert(key.clone(), probed.clone()))
    };
    let kept = match crate::caches::document::Kept::find::<Probed>(&key.2, &settings) {
        Ok(probed) => {
            memo(&probed);
            return probed;
        }
        Err(kept) => kept,
    };
    let run = crate::analyze(&key.2, None, &settings);
    // a file the probe's document does not have (`example-image` where the playground's bundle
    // has not fetched it) says nothing about whether the package takes the call
    let fault = |e: &crate::analysis::facts::RaisedError| e.certain && missing_file(&e.text).is_none();
    let clean = !run.exhausted
        && !run.facts.raised.iter().any(fault)
        && !run.facts.diagnostics.iter().any(|d| d.code == "missing-end");
    let base =
        |file: FileId| run.files.get(usize::from(file)).map_or("", |f| f.path.rsplit('/').next().unwrap_or(&f.path));
    // a file is the package's own when the nearest package or class up its chain of loads is it
    let own = format!("{package}.sty");
    let mine = |mut file: FileId| {
        for _ in 0..run.files.len() {
            let name = base(file);
            if name.ends_with(".sty") || name.ends_with(".cls") {
                return name == own;
            }
            let Some(load) = run.facts.loads.iter().find(|l| l.file == Some(file)) else { return false };
            file = load.span.file;
        }
        false
    };
    let made: HashSet<Sym> = run.facts.defs.iter().filter(|d| mine(d.span.file)).map(|d| d.name).collect();
    let all = std::sync::Arc::new(made.iter().map(|&s| run.interner.name(s).to_string()).collect::<HashSet<_>>());
    let held = made.into_iter().filter(|&s| !matches!(run.env.meaning(s), crate::engine::tex::Meaning::Undefined));
    let own = std::sync::Arc::new(held.map(|s| run.interner.name(s).to_string()).collect::<HashSet<_>>());
    let absent =
        run.facts.loads.iter().any(|l| {
            l.name == package && l.kind.is_package() && l.status == crate::analysis::facts::LoadStatus::NotFound
        });
    // A probe the clock stopped says how loaded the machine was, not what the package does:
    // untried, for this ask only, and a later one runs it again.
    let timed = run.limits.iter().any(|l| l.key == "seconds");
    let probed = Probed { clean: clean && !timed, absent: absent || timed, own, made: all };
    // Nor does one stopped as unwanted say what the package does.
    if !timed && !crate::analysis::probe::unwanted() {
        kept.into_iter().for_each(|kept| kept.keep(&run, &probed));
        memo(&probed);
    }
    probed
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
pub fn provider_for(analysis: &Analysis, name: &str, call: &str, with: &[String]) -> Option<String> {
    let tries = analysis.settings.limits.provider_probes as usize;
    let first = provider(analysis, name);
    let others =
        exports(analysis)?.candidates(name).into_iter().filter_map(|f| f.strip_suffix(".sty").map(str::to_string));
    // The usual provider first: the others are tried only when the call fails under it.
    let packages = first.clone().into_iter().chain(others.filter(|p| Some(p) != first.as_ref())).take(tries);
    // The first the call runs clean under; else the first that could not be tried (not in a bundle
    // yet) before one under which it failed: an untried package may take it, a failed one does not.
    let mut untried: Vec<String> = Vec::new();
    for p in packages {
        let run = probe(analysis, with, &p, call);
        // alone, when another name's provider beside it spoiled the call (the index names
        // pgflibraryplotmarks for tikz's `\\node`; loaded first it broke the picture, and tcolorbox won)
        if run.clean || !with.is_empty() && probe(analysis, &[], &p, call).clean {
            return Some(p);
        }
        if run.absent {
            untried.push(p);
        }
    }
    // One that loads the other takes more calls: graphicx for graphics' `\includegraphics[width=1cm]{x}`.
    let of = untried.first().or(first.as_ref())?;
    untried.iter().find(|p| *p != of && package_loads(analysis, p, of)).or(Some(of)).cloned()
}

/// Whether `call` runs clean in a document that loads `package`.
pub fn takes(analysis: &Analysis, package: &str, call: &str) -> bool {
    probe(analysis, &[], package, call).clean
}

/// Names the installed packages define that `keep` takes (`env`: environments only), the `n` best by `rank`
/// (lowest first), each with the package to load for it ([`crate::caches::exports::Exports::package_for`]).
pub fn offered<K: Ord>(
    analysis: &Analysis,
    keep: impl Fn(&str) -> bool,
    env: bool,
    rank: impl Fn(&str) -> K,
    n: usize,
) -> Vec<(String, String)> {
    let Some(index) = exports(analysis) else { return Vec::new() };
    let mut names = index.named(keep, env);
    names.sort_by_cached_key(|n| (rank(n), n.clone()));
    names.into_iter().take(n).filter_map(|n| Some((index.package_for(&n)?, n)).map(|(p, n)| (n, p))).collect()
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

/// The names a document can write, each with the file to load for it
/// ([`crate::caches::exports::Exports::names`]): `satex query exports`, which the site build ships.
pub fn export_names(analysis: &Analysis) -> Vec<(String, String)> {
    exports(analysis).map(|e| e.names(analysis.settings.limits.provider_probes as usize)).unwrap_or_default()
}

/// Whether package `name` is installed: the exports index lists `name.sty`, or the installation's
/// file index does (a package that only loads others, as `libertinus` does, defines no name of its own).
pub fn installed_package(analysis: &Analysis, name: &str) -> bool {
    let file = format!("{name}.sty");
    exports(analysis).is_some_and(|e| e.files.contains(&file))
        || crate::caches::distribution::has_file(&analysis.distribution.roots, &file)
}

/// Whether installed package `a` loads package `b`, itself or through what it loads.
pub fn package_loads(analysis: &Analysis, a: &str, b: &str) -> bool {
    exports(analysis).is_some_and(|e| e.reaches(&format!("{a}.sty"), &format!("{b}.sty")))
}

/// The load of the pgf or TikZ library that declares `name`, an arrow tip,
/// shape or key a library error names: `\usetikzlibrary{arrows.meta}`.
pub fn providing_library(analysis: &Analysis, name: &str) -> Option<String> {
    let tikz = loaded(analysis, "tikz");
    // a load command the run defines: no `\usetikzlibrary` without TikZ
    let usable = |load: &String| {
        load_parts(load).and_then(|(cmd, _)| analysis.interner.lookup(cmd)).is_some_and(|s| analysis.env.is_defined(s))
    };
    let mut providers = exports(analysis)?.providers(&[name.to_string()]).into_iter();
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

pub(crate) use crate::engine::tex::uncommented_text as uncommented;

/// The packages `text`'s preamble loads by name (`\\usepackage`, `\\RequirePackage`), the run seen or not.
pub fn preamble_packages(text: &str) -> Vec<String> {
    let code = uncommented(text);
    let pre = &code[..code.find("\\begin{document}").unwrap_or(code.len())];
    let mut out = Vec::new();
    for k in ["\\usepackage", "\\RequirePackage"] {
        for (i, _) in pre.match_indices(k) {
            let mut r = pre[i + k.len()..].trim_start();
            if let Some(o) = r.strip_prefix('[') {
                r = o.find(']').map_or("", |j| &o[j + 1..]).trim_start();
            }
            let Some(list) = r.strip_prefix('{') else { continue };
            let Some(close) = list.find('}') else { continue };
            out.extend(list[..close].split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()));
        }
    }
    out
}

/// Where the load of `items` by `\\cmd` (`usepackage`, `usetikzlibrary`, `usepgflibrary`) goes in `text`'s
/// preamble, as (byte offset, text to insert); `None` when its calls already list every item. Packages are
/// seen by `\\usepackage` and `\\RequirePackage`, libraries by either library command (TikZ's reads pgf's).
/// A missing library joins the command's last call, comma-separated in the list's style (`{calc}` ->
/// `{calc,positioning}`). Otherwise the call goes on its own line: a package after the last top-level
/// `\\usepackage` or `\\documentclass` (before the preamble's definitions, which a later-loaded package may
/// clash with), a library before `\\begin{document}`. `Err` when `text` has no `\\begin{document}` and no call
/// to join: an `\\input` file, whose loads go in the root's preamble.
pub fn preamble_load(text: &str, cmd: &str, items: &[&str], options: &str) -> Result<Option<(usize, String)>, String> {
    let code = uncommented(text);
    let begin = code.find("\\begin{document}");
    let pre = &code[..begin.unwrap_or(code.len())];
    let package = cmd == "usepackage";
    let kinds: &[&str] =
        if package { &["usepackage", "RequirePackage", "documentclass"] } else { &["usetikzlibrary", "usepgflibrary"] };
    // the brace depth at a byte: a load inside a group (`\\AtEndPreamble{…}`) or a line that ends in one is no place
    let depth = |at: usize| {
        let b = &pre.as_bytes()[..at];
        (0..at).fold(0i32, |d, i| match b[i] {
            b'{' | b'}' if i > 0 && b[i - 1] == b'\\' => d,
            b'{' => d + 1,
            b'}' => d - 1,
            _ => d,
        })
    };
    let (mut have, mut last, mut after) = (Vec::new(), None, None);
    for k in kinds {
        for (i, _) in pre.match_indices(&format!("\\{k}")) {
            let rest = &pre[i + 1 + k.len()..];
            if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                continue;
            }
            let mut r = rest.trim_start();
            if let Some(o) = r.strip_prefix('[') {
                r = o.find(']').map_or("", |j| &o[j + 1..]).trim_start();
            }
            let Some(list) = r.strip_prefix('{') else { continue };
            let Some(close) = list.find('}') else { continue };
            let end = pre.len() - list.len() + close;
            // the class's line is a place only, its name no package
            if *k != "documentclass" {
                have.extend(list[..close].split(',').map(str::trim));
            }
            if *k == cmd && !package {
                last = Some((end, &list[..close]));
            }
            if package
                && depth(i) == 0
                && let Some(line) = pre[end..].find('\n').map(|j| end + j + 1)
                && depth(line) == 0
                && after.is_none_or(|a| a < line)
            {
                after = Some(line);
            }
        }
    }
    let mut missing: Vec<&str> = Vec::new();
    for i in items.iter().map(|i| i.trim()).filter(|i| !i.is_empty() && !have.contains(i)) {
        if !missing.contains(&i) {
            missing.push(i);
        }
    }
    if missing.is_empty() {
        return Ok(None);
    }
    if let Some((close, list)) = last {
        let sep = if list.contains(", ") { ", " } else { "," };
        let lead = if list.trim().is_empty() { "" } else { sep };
        return Ok(Some((close, format!("{lead}{}", missing.join(sep)))));
    }
    let call = format!(
        "\\{cmd}{}{{{}}}",
        if options.is_empty() { String::new() } else { format!("[{options}]") },
        missing.join(",")
    );
    let begin = begin.ok_or_else(|| format!("needs {call} in the preamble"))?;
    if let Some(after) = after {
        return Ok(Some((after, format!("{call}\n"))));
    }
    // before `\begin{document}`: on a line of its own, never above a class on the same line
    let line = code[..begin].rfind('\n').map_or(0, |i| i + 1);
    Ok(Some(match code[line..begin].trim().is_empty() {
        true => (line, format!("{call}\n")),
        false => (begin, format!("\n{call}\n")),
    }))
}

/// The installation's index of what each file defines, built once and cached. The playground's bundle holds few
/// packages, so it reads every installed name from `exports.tsv`, which the site build ships beside `ls-R`.
pub(crate) fn exports(analysis: &Analysis) -> Option<std::sync::Arc<crate::caches::exports::Exports>> {
    static INDEX: std::sync::Mutex<Option<(Vec<std::path::PathBuf>, std::sync::Arc<crate::caches::exports::Exports>)>> =
        std::sync::Mutex::new(None);
    let roots = &analysis.distribution.roots;
    let mut held = INDEX.lock().ok()?;
    if let Some((_, exports)) = held.as_ref().filter(|(r, _)| r == roots) {
        return Some(exports.clone());
    }
    let cfg = &analysis.settings;
    let cache = crate::caches::format::enabled_cache_dir(cfg);
    let shipped = (analysis.distribution.bundle.as_ref())
        .and_then(|bundle| crate::project::overlay::read_to_string(&bundle.join("exports.tsv")).ok());
    let exports = std::sync::Arc::new(match shipped {
        Some(text) => crate::caches::exports::Exports::of_names(&text),
        None => {
            let definers = crate::caches::exports::definers(analysis, &cfg.conventions.definers);
            crate::caches::exports::Exports::of(roots, cache.as_deref(), &definers)
        }
    });
    *held = Some((roots.clone(), exports.clone()));
    Some(exports)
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
            let Some((_, text)) = sources.text(*file) else { return false };
            let body = (1..=text.line_count() as u32)
                .filter(|&l| {
                    let t = text.line(l).trim();
                    !t.is_empty() && !t.starts_with('%')
                })
                .count();
            defined.len() >= 20 && defined.len() * 10 >= body * 9
        })
        .map(|(file, _)| file)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::preamble_load;

    /// Intuition: a library joins its command's last list in the list's style, and is not repeated when listed
    /// (a commented one does not count). A package, or a first library, gets its own line before `\\begin{document}`.
    /// A file without one (an `\\input` file) is an `Err`: the same rule for every writer.
    #[test]
    fn loads_join_the_preamble_s_list() {
        let doc = |pre: &str| format!("\\documentclass{{article}}\n{pre}\\begin{{document}}\nx\n\\end{{document}}\n");
        let at = |text: &str, cmd: &str, items: &[&str]| {
            preamble_load(text, cmd, items, "").map(|e| e.map(|(at, t)| format!("{}|{t}|{}", &text[..at], &text[at..])))
        };
        let t = doc("\\usetikzlibrary{calc}\n");
        let joined = at(&t, "usetikzlibrary", &["positioning", "calc", "positioning"]).unwrap().unwrap();
        assert!(joined.contains("\\usetikzlibrary{calc|,positioning|}"), "{joined}");
        let spaced = doc("\\usetikzlibrary{calc, arrows.meta}\n");
        assert!(at(&spaced, "usetikzlibrary", &["matrix"]).unwrap().unwrap().contains("arrows.meta|, matrix|}"));
        assert_eq!(at(&doc("\\usepgflibrary{arrows.meta}\n"), "usetikzlibrary", &["arrows.meta"]), Ok(None));
        let commented = doc("% \\usetikzlibrary{calc}\n");
        assert!(
            at(&commented, "usetikzlibrary", &["calc"])
                .unwrap()
                .unwrap()
                .ends_with("|\\usetikzlibrary{calc}\n|\\begin{document}\nx\n\\end{document}\n")
        );
        let pkg = at(&doc("\\usepackage{amsmath,array}\n"), "usepackage", &["array"]);
        assert_eq!(pkg, Ok(None));
        assert!(
            at(&doc(""), "usepackage", &["array"])
                .unwrap()
                .unwrap()
                .contains("|\\usepackage{array}\n|\\begin{document}")
        );
        assert!(at("\\begin{tabular}{l}\n\\end{tabular}\n", "usetikzlibrary", &["calc"]).is_err());
        // a one-line preamble: between the class and `\begin{document}`, once put above the class
        let one = at("\\documentclass{article}\\begin{document}\nx\n", "usetikzlibrary", &["calc"]).unwrap().unwrap();
        assert!(one.starts_with("\\documentclass{article}|\n\\usetikzlibrary{calc}\n|\\begin{document}"), "{one}");
    }

    /// Intuition: a new package goes right after the class or last top-level load, before the preamble's own
    /// definitions (a package loaded after them may clash: Insert ▸ Figure put graphicx after hello.tex's
    /// `\\newcommand`s). A load inside a group, or a line that opens one, is no place for it.
    #[test]
    fn a_package_goes_after_the_loads_before_the_definitions() {
        let at = |text: &str| {
            preamble_load(text, "usepackage", &["graphicx"], "").unwrap().map(|(at, t)| format!("{}|{t}|", &text[..at]))
        };
        let defs = "\\newcommand{\\greet}[1]{Hi #1}\n\\begin{document}\nx\n\\end{document}\n";
        let class = format!("\\documentclass[a4paper]{{article}}\n{defs}");
        assert_eq!(at(&class).unwrap(), "\\documentclass[a4paper]{article}\n|\\usepackage{graphicx}\n|");
        let loads =
            format!("\\documentclass{{article}}\n\\usepackage{{amsmath}} % math\n\\RequirePackage{{xcolor}}\n{defs}");
        assert!(at(&loads).unwrap().ends_with("\\RequirePackage{xcolor}\n|\\usepackage{graphicx}\n|"));
        let grouped = format!("\\documentclass{{article}}\n\\AtEndPreamble{{\\usepackage{{xcolor}}\n}}\n{defs}");
        assert!(at(&grouped).unwrap().starts_with("\\documentclass{article}\n|"));
    }
}

#[cfg(test)]
mod readable_tests {
    use super::readable;

    /// Intuition: what the run did not know shows as one `…`, never as satex's own names for it. Pins
    /// fse-2027's "Suggested extra height (\-16384..16383#8970.8059.0… .\… pt)" and color models listed
    /// as 32-digit digests.
    #[test]
    fn unknown_values_read_as_one_ellipsis() {
        let raw = "Suggested extra height (\\-16384..16383#8970.8059.0\u{2}unknown name:text of:x .\\\u{2}unknown name:text of:y pt)";
        assert_eq!(readable(raw), "Suggested extra height (… pt)");
        let hashed = "Undefined color model `\u{2}unknown name:text of:a 498e155c8bbc32aad8afc2b7edaa6b2b, 553a8a6ec0bbc32aad8afc2b7edaa6b2'";
        assert_eq!(readable(hashed), "Undefined color model `…'");
        assert_eq!(readable("operator `\u{10fffc}'"), "operator `…'");
        assert_eq!(readable("width 3.5pt, 42 items"), "width 3.5pt, 42 items");
    }
}

#[cfg(test)]
mod probe_tests {
    /// A probe is bounded by `limits.provider_steps`, the same on every machine: past them the package does not
    /// take the call, under any load. Pins a wall-clock budget (`probe_seconds`) that let a loaded machine change
    /// the answer, which the memo then kept.
    ///
    /// Intuition: a spawned thread gets 2 MiB by default. The run brings its own stack (`limits.stack`), so the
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

    fn probes() {
        if crate::project::paths::which("kpsewhich").is_err() {
            return;
        }
        let mut cfg = crate::project::config::Config::default();
        cfg.cache.dir = Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/scratch/probe-steps-test"));
        (cfg.limits.seconds, cfg.limits.probe_seconds) = (0, 0);
        let doc = "\\documentclass{article}\\begin{document}\\end{document}";
        let call = "\\tikz\\node{x};";
        let analysis = crate::analyze(doc, None, &cfg);
        assert!(super::probe(&analysis, &[], "tikz", call).clean, "tikz takes `\\tikz` within the default steps");
        cfg.limits.provider_steps = 1;
        let analysis = crate::analyze(doc, None, &cfg);
        let cut = super::probe(&analysis, &[], "tikz", call);
        assert!(!cut.clean && !cut.absent, "cut by steps: tried, and it did not take the call");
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
