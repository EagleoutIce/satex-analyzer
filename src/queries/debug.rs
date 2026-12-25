//! The debugger: the run's trace as records, and the walks over them that every front end shares.
//!
//! The core keeps one hook, [`Machine::record_with`](crate::analysis::machine::Machine::record_with): with
//! `trace: true` it appends an [`Event`] per step to `Analysis::trace`. Everything else is here. [`Steps`] turns
//! events into records once, and the front ends read only those records: `satex trace` prints them, the stepper
//! (`cli::stepper`, and the line stepper of `trace -i` on a pipe) walks them, `query --request` and the language
//! server's `satex/query` hand them to the playground, and `satex-doc` films them. A step's call nesting is its
//! `depth`: [`calls`] and [`within`] read the calls around a step and the steps inside one.
use crate::analysis::machine::{Analysis, Event, Step};
use crate::engine::tex::{Meaning, Span, Sym};
use crate::fixed::HashMap;
use crate::queries::query::{Record, place};
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeSet;

/// A trace record's fields, read the same way by every front end: a missing or mistyped field reads empty.
pub trait Fields {
    fn field(&self, key: &str) -> Option<&Json>;
    fn text(&self, key: &str) -> &str {
        self.field(key).and_then(Json::as_str).unwrap_or_default()
    }
    fn num(&self, key: &str) -> u64 {
        self.field(key).and_then(Json::as_u64).unwrap_or_default()
    }
    fn list(&self, key: &str) -> &[Json] {
        self.field(key).and_then(Json::as_array).map_or(&[], Vec::as_slice)
    }
}

impl Fields for Record {
    fn field(&self, key: &str) -> Option<&Json> {
        self.get(key)
    }
}

impl Fields for Json {
    fn field(&self, key: &str) -> Option<&Json> {
        self.get(key)
    }
}

impl<T: Fields + ?Sized> Fields for &T {
    fn field(&self, key: &str) -> Option<&Json> {
        (**self).field(key)
    }
}

/// The calls step `at` runs inside, outermost first: the last `expand` step of each smaller depth before it.
pub fn calls<R: Fields>(steps: &[R], at: usize) -> Vec<usize> {
    let (mut depth, mut found) = (steps[at].num("depth"), Vec::new());
    for i in (0..at).rev() {
        if depth > 0 && steps[i].num("depth") < depth && steps[i].text("step") == "expand" {
            depth = steps[i].num("depth");
            found.push(i);
        }
    }
    found.reverse();
    found
}

/// The steps right after `at` that its call runs: those deeper than it, up to the first that is not.
pub fn within<R: Fields>(steps: &[R], at: usize) -> &[R] {
    let depth = steps[at].num("depth");
    let rest = &steps[at + 1..];
    &rest[..rest.iter().position(|r| r.num("depth") <= depth).unwrap_or(rest.len())]
}

/// Whether a step belongs to the document's own files, and is no bookkeeping on an internal register
/// (`\^^Bcount188`, named by a control character) the kernel's allocators keep.
pub fn user_code(analysis: &Analysis, event: &Event) -> bool {
    analysis.project_file(event.span.file) && !analysis.interner.name(event.name).starts_with(|c: char| c.is_control())
}

/// Each step to `keep`, with what a macro call inserts and the text a step set at its own position (`\meaning`,
/// `\the`, a character). A run has many steps.
pub fn steps(analysis: &Analysis, keep: impl Fn(&Event) -> bool) -> Vec<Record> {
    let steps = Steps::new(analysis);
    analysis.trace.iter().filter(|e| keep(e)).map(|e| steps.record(e)).collect()
}

/// What a step's record reads besides its event, gathered once per run.
pub struct Steps<'a> {
    analysis: &'a Analysis,
    aliases: HashMap<String, Vec<String>>,
    /// The text set at each place.
    set: HashMap<Span, String>,
    calls: HashMap<(Span, Sym), &'a crate::analysis::facts::Expansion>,
    defs: HashMap<crate::engine::env::NodeId, &'a crate::analysis::facts::Definition>,
    chars: Vec<char>,
}

impl<'a> Steps<'a> {
    pub fn new(analysis: &'a Analysis) -> Steps<'a> {
        let mut set: HashMap<Span, String> = HashMap::default();
        for (c, spot) in analysis.facts.text.chars.chars().zip(&analysis.facts.text.at) {
            set.entry(spot.span).or_default().push(c);
        }
        Steps {
            analysis,
            aliases: register_aliases(analysis),
            set,
            calls: analysis.facts.expansions.iter().map(|e| ((e.span, e.name), e)).collect(),
            defs: analysis.facts.defs.iter().map(|d| (d.node, d)).collect(),
            chars: analysis.facts.text.chars.chars().collect(),
        }
    }

    /// The paragraph so far at a step: its characters from the paragraph's start, only the end of a long one.
    fn so_far(&self, n: u32) -> String {
        const SO_FAR_CHARS: usize = 200;
        let text = &self.analysis.facts.text;
        let n = (n as usize).min(self.chars.len());
        let start = text.par_starts.iter().map(|(at, _)| *at as usize).take_while(|at| *at <= n).last().unwrap_or(0);
        let from =
            text.pars.iter().map(|at| *at as usize).filter(|at| *at <= n).max().map_or(start, |end| start.max(end));
        self.chars[from.max(n.saturating_sub(SO_FAR_CHARS))..n].iter().collect()
    }

    pub fn record(&self, event: &Event) -> Record {
        let analysis = self.analysis;
        let mut record = place(analysis, event.span);
        record.insert("index".into(), json!(event.index));
        record.insert("event".into(), json!(event.nth));
        record.insert("depth".into(), json!(event.depth));
        record.insert("step".into(), json!(event.kind.as_str()));
        let name = match (event.name, event.kind) {
            (Sym(0), Step::OpenGroup) => "{".to_string(),
            (Sym(0), Step::CloseGroup) => "}".to_string(),
            // a file step names the package (no backslash: it is no control sequence) or else the file
            (Sym(0), Step::OpenFile | Step::CloseFile) => analysis.short_name(event.span.file).to_string(),
            (sym, Step::OpenFile | Step::CloseFile) => analysis.interner.name(sym).to_string(),
            (sym, _) => step_name(analysis, sym),
        };
        record.insert("name".into(), json!(name));
        let expand = matches!(event.kind, Step::Expand);
        record.insert("detail".into(), json!(if expand { None } else { event.detail.as_deref() }));
        let call = expand.then(|| self.calls.get(&(event.span, event.name))).flatten();
        let def = call.and_then(|call| match call.meaning {
            crate::analysis::facts::MeaningKind::Macro(n) => {
                self.defs.get(&n).and_then(|d| Some((*call, d.mac.as_ref()?)))
            }
            _ => None,
        });
        if let Some(c) = &event.call {
            record.insert("parameters".into(), json!(c.parameters));
            record.insert("body".into(), json!(c.body));
            record.insert("arguments".into(), json!(c.arguments));
        }
        if expand && let Some(body) = event.detail.as_deref() {
            record.insert("inserts".into(), json!(body));
        } else if let Some((call, m)) = def {
            let args: Vec<Vec<_>> = call.arguments.iter().map(|a| a.to_vec()).collect();
            if let Some(body) = crate::analysis::machine::substitute(m, &args, usize::MAX) {
                record.insert("inserts".into(), json!(analysis.spelled(&body)));
            }
        }
        if !event.fork.is_empty() {
            record.insert("fork".into(), json!(event.fork.as_ref()));
        }
        if let Some(text) = self.set.get(&event.span) {
            record.insert("sets".into(), json!(text));
        }
        let paragraph = self.so_far(event.set);
        if !paragraph.is_empty() {
            record.insert("set_so_far".into(), json!(paragraph));
        }
        record.insert("ahead".into(), json!(event.ahead.as_deref()));
        if !event.queued.is_empty() {
            record.insert(
                "tokens".into(),
                json!(event.queued.iter().map(|(t, c)| json!([t.as_ref(), c])).collect::<Vec<_>>()),
            );
        }
        if !event.meanings.is_empty() {
            let meanings: Map<String, Json> =
                event.meanings.iter().map(|(s, m)| (step_name(analysis, *s), json!(m.as_ref()))).collect();
            record.insert("meanings".into(), Json::Object(meanings));
        }
        let named: Map<String, Json> = std::iter::once(event.name)
            .chain(event.meanings.iter().map(|(s, _)| *s))
            .map(|s| step_name(analysis, s))
            .filter_map(|n| Some((n.clone(), json!(self.aliases.get(&n)?))))
            .collect();
        if !named.is_empty() {
            record.insert("aliases".into(), Json::Object(named));
        }
        if let Some(state) = &event.state {
            record.insert("state".into(), (**state).clone());
        }
        record
    }
}

/// What the top-level calls of `file` did, at most 8 lines: what a macro inserts and what it defines, the text a
/// primitive sets, each conditional's outcome and each undefined command. `rows` are trace records, `source` the
/// file's text, `shown` which of them may make a line.
pub fn compact(rows: &[Record], file: &str, source: &str, shown: impl Fn(&Record) -> bool) -> Vec<String> {
    let lines: Vec<&str> = source.lines().collect();
    let ours: Vec<&Record> = rows.iter().filter(|r| r.text("file") == file || r.num("depth") != 0).collect();
    let short = |s: &str, n: usize| crate::util::elide(s, n + 1);
    // The call as written: from its column to the first space.
    let written = |r: &Record| {
        let (l, c) = (r.num("line") as usize, r.field("col").and_then(Json::as_u64).unwrap_or(1) as usize);
        let text = lines.get(l.wrapping_sub(1)).and_then(|t| t.get(c.saturating_sub(1)..)).unwrap_or("");
        text.split_whitespace().next().unwrap_or("").trim_end_matches(',').to_string()
    };
    let mut out: Vec<String> = Vec::new();
    for (i, r) in ours.iter().enumerate() {
        // an error counts wherever a call of the file meets it
        let top = r.field("depth").and_then(Json::as_u64) == Some(0) || r.text("step") == "undefined";
        if r.text("file") != file || !top || !shown(r) {
            continue;
        }
        let name = r.text("name");
        if matches!(
            name,
            "\\documentclass"
                | "\\makeatletter"
                | "\\makeatother"
                | "\\usepackage"
                | "\\begin"
                | "\\end"
                | "\\document"
        ) {
            continue;
        }
        let call = match r.text("step") {
            "expand" | "undefined" => name.to_string(),
            _ => written(r),
        };
        let at = format!("l.{} {call}", r.field("line").unwrap_or(&Json::Null));
        let then = match (r.text("step"), r.field("detail").and_then(Json::as_str)) {
            ("condition", Some("undecided")) => "undecided".to_string(),
            ("undefined", _) => "undefined".to_string(),
            ("branch", Some(arm)) if !out.last().is_some_and(|l| l.starts_with(&at)) => arm.to_string(),
            ("expand", _) if r.get("inserts").is_some() => {
                let mut defines: Vec<String> = (within(&ours, i).iter())
                    .filter(|n| n.text("step") == "define")
                    .filter_map(|n| n.field("name")?.as_str().map(str::to_string))
                    .collect();
                let inserts = short(r.text("inserts"), 40);
                let inserts = if inserts.is_empty() { "nothing".to_string() } else { inserts };
                defines.dedup();
                const DEFINES_SHOWN: usize = 3;
                if defines.len() > DEFINES_SHOWN {
                    let more = format!("… {} more", defines.len() - DEFINES_SHOWN);
                    defines.truncate(DEFINES_SHOWN);
                    defines.push(more);
                }
                match defines.is_empty() {
                    true => inserts,
                    false => format!("{inserts} (defines {})", defines.join(" ")),
                }
            }
            _ => match r.field("sets").and_then(Json::as_str) {
                Some(text) => short(text, 30),
                None => continue,
            },
        };
        let entry = format!("{at} ⇒ {then}");
        if out.last() != Some(&entry) {
            out.push(entry);
        }
    }
    // the last of these lines counts the rest
    const LINES_CAP: usize = 8;
    if out.len() > LINES_CAP {
        let more = out.len() - (LINES_CAP - 1);
        out.truncate(LINES_CAP - 1);
        out.push(format!("… {more} more"));
    }
    out
}

/// The names allocated to each register, by the register as [`step_name`] writes it (`\count188`): a
/// `\countdef`-style name's own register, and the box of a `\chardef` constant made by an allocation macro, the
/// macro that made such names (`\newbox` gives `\@tempboxa` its number so).
pub(crate) fn register_aliases(analysis: &Analysis) -> HashMap<String, Vec<String>> {
    use crate::engine::tex::RegKind;
    let meaning = |sym| analysis.env.meaning(sym);
    let register = |m: &Meaning| matches!(m, Meaning::Register(k, _) if !matches!(k, RegKind::Char | RegKind::MathChar | RegKind::UMathChar));
    let allocators: BTreeSet<Sym> =
        analysis.facts.defs.iter().filter(|d| register(&meaning(d.name))).filter_map(|d| d.via).collect();
    let boxes: BTreeSet<Sym> =
        analysis.facts.defs.iter().filter(|d| d.via.is_some_and(|v| allocators.contains(&v))).map(|d| d.name).collect();
    let mut out: HashMap<String, Vec<String>> = HashMap::default();
    for i in 0..analysis.interner.len() as u32 {
        let sym = Sym(i);
        let key = match meaning(sym) {
            Meaning::Register(RegKind::Char, n) if boxes.contains(&sym) => format!("\\{}{n}", RegKind::Box.as_str()),
            m @ Meaning::Register(kind, n) if register(&m) => format!("\\{}{n}", kind.as_str()),
            _ => continue,
        };
        out.entry(key).or_default().push(analysis.interner.cs(sym));
    }
    out
}

/// A trace step's name: a register addressed by number as TeX writes it (`\count188`), not by the slot satex keeps
/// its value in.
fn step_name(analysis: &Analysis, sym: Sym) -> String {
    let name = analysis.interner.name(sym);
    match name.strip_prefix(crate::analysis::machine::REGISTER_PREFIX) {
        Some(rest)
            if rest.trim_end_matches(|c: char| c.is_ascii_digit()).chars().all(|c| c.is_ascii_lowercase())
                && rest.ends_with(|c: char| c.is_ascii_digit()) =>
        {
            format!("\\{rest}")
        }
        _ => analysis.interner.cs(sym),
    }
}
