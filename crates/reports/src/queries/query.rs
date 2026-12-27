//! Queries and filters over a finished analysis.
//! Filters: `tag=switch and package~^my` evaluated against record fields.

use crate::analysis::facts::Code;
use crate::fixed::{HashMap, HashSet};
use crate::util::ends::{Ends as _, LOADED};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use regex::Regex;
use std::fmt::Write as _;

use serde_json::{Map, Value as Json, json};

use super::interface::stem;
use crate::analysis::facts::{Definition, LineEnd, Load, LoadStatus, Rule, Wrote};
use crate::analysis::graph::{EdgeKind, View};
use crate::analysis::machine::{Analysis, Counters};
use crate::analysis::probe::{is_if_setter, is_key};
use crate::engine::builtins::{LoadKind, OccKind};
use crate::engine::commands::UNKNOWN_FONT;
use crate::engine::env::NodeId;
use crate::engine::tex::{Catcode, FileId, Meaning, Span, Sym, Tok, Token, group_end};

pub type Record = Map<String, Json>;

/// A comparison in a [`Filter::Test`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Eq,
    Ne,
    Match,
    NotMatch,
    Lt,
    Le,
    Gt,
    Ge,
    Contains,
}

/// A boolean expression over a [`Record`]'s fields, parsed from `--filter`.
#[derive(Debug)]
pub enum Filter {
    Always,
    Test { field: String, op: Op, operand: String, regex: Option<Regex> },
    And(Box<Filter>, Box<Filter>),
    Or(Box<Filter>, Box<Filter>),
    Not(Box<Filter>),
}

impl Filter {
    pub fn parse(text: &str) -> Result<Filter, String> {
        let tokens = lex_filter(text)?;
        let mut parser = FilterParser { tokens, pos: 0 };
        let filter = parser.disjunction()?;
        if parser.pos != parser.tokens.len() {
            return Err("trailing input after the filter expression".into());
        }
        Ok(filter)
    }

    /// The fields the filter tests.
    pub fn fields(&self) -> Vec<&str> {
        match self {
            Filter::Always => Vec::new(),
            Filter::Test { field, .. } => vec![field.as_str()],
            Filter::And(a, b) | Filter::Or(a, b) => [a.fields(), b.fields()].concat(),
            Filter::Not(a) => a.fields(),
        }
    }

    /// What the filter says of a record with the fields `known`, whatever its others: `None` where they decide.
    pub fn decided(&self, known: &Record) -> Option<bool> {
        match self {
            Filter::Always => Some(true),
            Filter::And(a, b) => match (a.decided(known), b.decided(known)) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            },
            Filter::Or(a, b) => match (a.decided(known), b.decided(known)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            },
            Filter::Not(a) => a.decided(known).map(|holds| !holds),
            Filter::Test { field, .. } => known.contains_key(field).then(|| self.accepts(known)),
        }
    }

    pub fn accepts(&self, record: &Record) -> bool {
        match self {
            Filter::Always => true,
            Filter::And(a, b) => a.accepts(record) && b.accepts(record),
            Filter::Or(a, b) => a.accepts(record) || b.accepts(record),
            Filter::Not(a) => !a.accepts(record),
            Filter::Test { field, op, operand, regex } => {
                let Some(value) = record.get(field) else { return false };
                let text = render_field(value);
                // `name=twice` also finds `\twice`
                let bare = if field == "name" { text.strip_prefix('\\') } else { None };
                match op {
                    Op::Eq => text == *operand || bare == Some(operand.as_str()),
                    Op::Ne => text != *operand && bare != Some(operand.as_str()),
                    Op::Contains => text.contains(operand.as_str()),
                    Op::Match | Op::NotMatch => {
                        let hit =
                            regex.as_ref().is_some_and(|r| r.is_match(&text) || bare.is_some_and(|b| r.is_match(b)));
                        if *op == Op::Match { hit } else { !hit }
                    }
                    _ => {
                        let (Some(a), Some(b)) = (value.as_f64(), operand.parse::<f64>().ok()) else {
                            return false;
                        };
                        match op {
                            Op::Lt => a < b,
                            Op::Le => a <= b,
                            Op::Gt => a > b,
                            Op::Ge => a >= b,
                            _ => unreachable!("comparison operators only"),
                        }
                    }
                }
            }
        }
    }
}

fn render_field(value: &Json) -> String {
    match value {
        Json::String(s) => s.clone(),
        Json::Null => String::new(),
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Lexeme {
    Word(String),
    Operator(Op),
    Open,
    Close,
}

const OPERATORS: [(&str, Op); 9] = [
    ("!~", Op::NotMatch),
    ("!=", Op::Ne),
    (">=", Op::Ge),
    ("<=", Op::Le),
    ("~=", Op::Contains),
    ("~", Op::Match),
    ("=", Op::Eq),
    (">", Op::Gt),
    ("<", Op::Lt),
];

fn lex_filter(text: &str) -> Result<Vec<Lexeme>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '(' || c == ')' {
            out.push(if c == '(' { Lexeme::Open } else { Lexeme::Close });
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            let mut word = String::new();
            i += 1;
            while i < chars.len() && chars[i] != c {
                word.push(chars[i]);
                i += 1;
            }
            if i == chars.len() {
                return Err(format!("missing closing `{c}`"));
            }
            i += 1;
            out.push(Lexeme::Word(word));
            continue;
        }
        if let Some(&(symbol, op)) = operator_at(&chars[i..]) {
            out.push(Lexeme::Operator(op));
            i += symbol.chars().count();
            continue;
        }
        let mut word = String::new();
        while i < chars.len() {
            let c = chars[i];
            if c.is_whitespace() || c == '(' || c == ')' || operator_at(&chars[i..]).is_some() {
                break;
            }
            word.push(c);
            i += 1;
        }
        out.push(Lexeme::Word(word));
    }
    Ok(out)
}

/// The operator `rest` starts with.
fn operator_at(rest: &[char]) -> Option<&'static (&'static str, Op)> {
    OPERATORS.iter().find(|(symbol, _)| symbol.chars().enumerate().all(|(i, c)| rest.get(i) == Some(&c)))
}

struct FilterParser {
    tokens: Vec<Lexeme>,
    pos: usize,
}

impl FilterParser {
    fn peek(&self) -> Option<&Lexeme> {
        self.tokens.get(self.pos)
    }

    fn eat_word(&mut self, word: &str) -> bool {
        if matches!(self.peek(), Some(Lexeme::Word(w)) if w.eq_ignore_ascii_case(word)) {
            self.pos += 1;
            return true;
        }
        false
    }

    fn eat(&mut self, lexeme: &Lexeme) -> bool {
        if self.peek() == Some(lexeme) {
            self.pos += 1;
            return true;
        }
        false
    }

    fn disjunction(&mut self) -> Result<Filter, String> {
        let mut left = self.conjunction()?;
        while self.eat_word("or") || self.eat_word("||") {
            left = Filter::Or(Box::new(left), Box::new(self.conjunction()?));
        }
        Ok(left)
    }

    fn conjunction(&mut self) -> Result<Filter, String> {
        let mut left = self.unary()?;
        while self.eat_word("and") || self.eat_word("&&") {
            left = Filter::And(Box::new(left), Box::new(self.unary()?));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Filter, String> {
        if self.eat_word("not") || self.eat_word("!") {
            return Ok(Filter::Not(Box::new(self.unary()?)));
        }
        if self.eat(&Lexeme::Open) {
            let inner = self.disjunction()?;
            if !self.eat(&Lexeme::Close) {
                return Err("missing `)`".into());
            }
            return Ok(inner);
        }
        let Some(Lexeme::Word(field)) = self.peek().cloned() else {
            return Err("expected a field name".into());
        };
        self.pos += 1;
        let op = match self.peek() {
            Some(Lexeme::Operator(op)) => *op,
            _ => {
                return Err(format!("`{field}` is not a test: expected field=value"));
            }
        };
        self.pos += 1;
        let Some(Lexeme::Word(operand)) = self.peek().cloned() else {
            let quoted = if matches!(self.peek(), Some(Lexeme::Open | Lexeme::Close)) {
                ": quote a value with parentheses"
            } else {
                ""
            };
            return Err(format!("`{field}` has no value to compare against{quoted}"));
        };
        self.pos += 1;
        // `arity>x` would select nothing, which reads as "none found"
        if matches!(op, Op::Lt | Op::Le | Op::Gt | Op::Ge) && operand.parse::<f64>().is_err() {
            return Err(format!("`{field}` is compared with a number, and `{operand}` is none"));
        }
        let regex = matches!(op, Op::Match | Op::NotMatch)
            .then(|| Regex::new(&operand))
            .transpose()
            .map_err(|e| e.to_string())?;
        Ok(Filter::Test { field, op, operand, regex })
    }
}

/// The named views `satex query` prints, each backed by a function here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    Definitions,
    Expansions,
    Dependencies,
    Occurrences,
    Recursion,
    Calls,
    DependencyGraph,
    Trace,
    Files,
    Diagnostics,
    Distribution,
    Catcodes,
    SideEffects,
    Project,
    Plugins,
    /// Takes the text to look for: see [`produces`].
    Produces,
    Gaps,
    /// The keys defined when the run ended, whichever system stores them: see [`all_keys`].
    Keys,
    /// Takes a name: see [`options`].
    Options,
    /// See [`typeset`].
    Typeset,
    /// Drawn by TeX: see [`crate::queries::preview::sheet`].
    Previews,
    /// Library search index: [`crate::queries::library::library`].
    Library,
    /// Type plugins: [`crate::lsp::plugins`].
    TypePlugins,
    /// PDF tagging as `\DocumentMetadata` set it up: [`crate::analysis::tagging`].
    Tagging,
    /// Names installed packages define, with their load file: [`crate::linter::shared::export_names`].
    Exports,
    /// Punctuation that became a letter, per user file: [`letters`].
    Letters,
    /// Which TeX Live releases have each use: [`crate::queries::compat`].
    Compat,
    /// A package's options and keys with their constraints: [`crate::queries::features`].
    FeatureModel,
    /// Each is a command of its own: see [`crate::cli::Command::folded`].
    Summary,
    Scope,
    Explain,
    Controls,
    Tokens,
    Updates,
    Clones,
    /// Which TeX Live releases ship a name or file: [`crate::cli::tlver::lookup`].
    Tlver,
    /// The document's headings, captions and list lines: [`crate::queries::outline`].
    Outline,
}

impl Query {
    /// One row per query, by group: `--list`, the wiki and the playground show this order.
    /// Columns: name, query, the heading it stands under, the release that first had it, what it answers.
    #[rustfmt::skip]
    const TABLE: [(&'static str, Query, &'static str, &'static str, &'static str); 37] = [
        ("definitions", Query::Definitions, "Names", "0.1.0", "every macro, environment and register the document or its packages define"),
        ("letters", Query::Letters, "Names", "0.2.6", "where a punctuation character becomes a letter or stops being one: what names are typeable where", ),
        ("options", Query::Options, "Names", "0.1.0", "the keys an environment or command's optional argument accepts"),
        ("keys", Query::Keys, "Names", "0.1.0", "every key defined at the end of the run (pgfkeys, l3keys, keyval) and what each does"),
        ("exports", Query::Exports, "Names", "0.2.5", "the names installed packages define, each with the package or library to load", ),
        ("library", Query::Library, "Names", "0.2.10", "every installed name and the run's keys, with their documentation", ),
        ("scope", Query::Scope, "Names", "0.2.11", "the control sequences visible at `--at` for completion", ),
        ("explain", Query::Explain, "Names", "0.2.11", "what each named control sequence means and where it comes from", ),
        ("controls", Query::Controls, "Names", "0.2.11", "everything a switch, option or conditional governs, or without a name the ones in effect", ),
        ("feature-model", Query::FeatureModel, "Names", "0.2.11", "a package's options and keys as a feature model: types, defaults and what setting each implies, overrides or excludes", ),
        ("trace", Query::Trace, "What the run did", "0.1.0", "every step: macro expansions, primitives run, changes made (only with `trace: true`, or use `satex trace`)", ),
        ("expansions", Query::Expansions, "What the run did", "0.1.0", "how often each macro was expanded during the run", ),
        ("calls", Query::Calls, "What the run did", "0.1.0", "which control sequences each macro's body invokes"),
        ("recursion", Query::Recursion, "What the run did", "0.1.0", "macros that call themselves, directly or through others", ),
        ("side-effects", Query::SideEffects, "What the run did", "0.1.0", "definitions and assignments a macro makes when called", ),
        ("catcodes", Query::Catcodes, "What the run did", "0.1.0", "explicit \\catcode assignments the document makes"),
        ("occurrences", Query::Occurrences, "What the run did", "0.1.0", "package banners, passed options and other one-off events", ),
        ("produces", Query::Produces, "What the run did", "0.1.0", "where a given text can come from, expanded or not"),
        ("tokens", Query::Tokens, "What the run did", "0.2.11", "the token stream the mouth produces, before anything is expanded", ),
        ("files", Query::Files, "Files and setup", "0.1.0", "every file read, in the order it was opened"),
        ("dependencies", Query::Dependencies, "Files and setup", "0.1.0", "files, packages and classes read, and what loaded each", ),
        ("dependency-graph", Query::DependencyGraph, "Files and setup", "0.1.0", "the program dependence graph as records: calls, definitions and uses, and what each depends on", ),
        ("project", Query::Project, "Files and setup", "0.1.0", "document class, engine and build settings detected or assumed, and the detected TeX installation with its searched trees", ),
        ("distribution", Query::Distribution, "", "0.1.0", "the detected TeX installation, version and searched trees", ),
        ("compat", Query::Compat, "Files and setup", "0.2.11", "per TeX Live release (`--texlive`), whether it has each command, package, option and package date the document uses: `ok`, `no` or `?`", ),
        ("summary", Query::Summary, "Files and setup", "0.2.11", "what the document and every file it loads contribute", ),
        ("updates", Query::Updates, "Files and setup", "0.2.11", "whether each loaded package is its newest release", ),
        ("clones", Query::Clones, "Files and setup", "0.2.11", "code that stands in more than one package", ),
        ("tlver", Query::Tlver, "Files and setup", "0.2.11", "which TeX Live releases ship each named control sequence, package or file, from the version database", ),
        ("outline", Query::Outline, "The typeset result", "0.2.11", "headings, captions and what \\addcontentsline and \\addtocontents add, with number, page and label", ),
        ("typeset", Query::Typeset, "The typeset result", "0.2.0", "the text the document typesets, one row per paragraph", ),
        ("previews", Query::Previews, "The typeset result", "0.2.0", "every arrow tip, shape, pattern and font sample completion can show, drawn by TeX", ),
        ("tagging", Query::Tagging, "The typeset result", "0.2.5", "PDF tagging: whether it is on, the standard, language, title and each package's status", ),
        ("diagnostics", Query::Diagnostics, "What SaTeX itself decided", "0.1.0", "what satex noticed while interpreting, apart from lint rules", ),
        ("gaps", Query::Gaps, "What SaTeX itself decided", "0.1.0", "constructs the run could not interpret, grouped by cause", ),
        ("plugins", Query::Plugins, "What SaTeX itself decided", "0.1.0", "what each plugin chose for this run, and why", ),
        ("type-plugins", Query::TypePlugins, "What SaTeX itself decided", "0.2.0", "the editor's type plugins: the types each triggers on and its features", ),
    ];

    /// The names of [`Query::TABLE`] in its order.
    pub const ALL: [(&'static str, Query); 37] = {
        let mut all = [("", Query::Files); 37];
        let mut i = 0;
        while i < 37 {
            all[i] = (Self::TABLE[i].0, Self::TABLE[i].1);
            i += 1;
        }
        all
    };

    fn row(self) -> &'static (&'static str, Query, &'static str, &'static str, &'static str) {
        Self::TABLE.iter().find(|r| r.1 == self).expect("every query has a row")
    }

    /// The names lists and completion offer: all but a retired one, which stands under no heading and
    /// answers old scripts.
    pub fn listed() -> impl Iterator<Item = (&'static str, Query)> {
        Self::ALL.into_iter().filter(|(_, query)| !query.group().is_empty())
    }

    /// The query `name` stands for. `pgfkeys` is what `keys` was called up to 0.2.10.
    pub fn parse(name: &str) -> Option<Query> {
        let name = if name == "pgfkeys" { "keys" } else { name };
        Self::TABLE.iter().find(|r| r.0 == name).map(|r| r.1)
    }

    pub fn name(self) -> &'static str {
        self.row().0
    }

    /// The heading the query stands under in `--list` and the wiki.
    pub fn group(self) -> &'static str {
        self.row().2
    }

    /// The satex release that first had the query.
    pub fn since(self) -> &'static str {
        self.row().3
    }

    /// The columns its table shows, the row's subject first, where the usual ones miss some of its fields.
    pub fn columns(self) -> &'static [&'static str] {
        match self {
            Query::FeatureModel => &[
                "feature",
                "type",
                "default",
                "initial",
                "value",
                "implies",
                "overrides",
                "excludes",
                "loads",
                "passes",
                "governs",
                "errors",
                "effects",
                "note",
                "file",
            ],
            Query::Keys => &[
                "key", "dialect", "kind", "target", "argument", "default", "initial", "choices", "value", "package",
                "file",
            ],
            Query::Outline => &["title", "kind", "number", "page", "label", "file"],
            Query::Recursion => &["name", "kind", "cycle", "file"],
            Query::Dependencies => &["name", "kind", "options", "by", "status", "file"],
            _ => &[],
        }
    }

    /// What to say beside an empty answer.
    pub fn none(self) -> &'static str {
        match self {
            Query::Trace => "`satex trace` shows the run's steps",
            Query::Gaps => "the run left nothing uninterpreted",
            Query::Keys => "the run declared no key",
            Query::Catcodes => "the run changed no category code",
            Query::Recursion => "no macro calls itself",
            Query::Diagnostics => "the run reported nothing",
            Query::Tlver => "`satex cache tlver fetch` downloads the version database",
            _ => "the run found none in this document",
        }
    }

    /// The one-line answer `--list`, the wiki and the playground show.
    pub fn about(self) -> &'static str {
        self.row().4
    }
}

/// One row per cause the run could not interpret, with its count and first place.
/// Widened recursions and both-arm analyses of undecided conditionals are sound
/// choices, not gaps, so they are not listed.
fn gaps(analysis: &Analysis) -> Vec<Record> {
    let mut seen: Vec<(Code, usize, &crate::analysis::facts::Diagnostic)> = Vec::new();
    for diagnostic in &analysis.facts.diagnostics {
        if diagnostic.severity != crate::analysis::facts::Severity::Unsupported {
            continue;
        }
        match seen.iter_mut().find(|(code, _, _)| *code == diagnostic.code) {
            Some((_, count, _)) => *count += diagnostic.count as usize,
            None => seen.push((diagnostic.code, diagnostic.count as usize, diagnostic)),
        }
    }
    seen.sort_by_key(|(code, count, _)| (std::cmp::Reverse(*count), *code));
    seen.into_iter()
        .map(|(code, count, first)| {
            let mut record = place(analysis, first.span);
            record.insert("code".into(), json!(code));
            record.insert("count".into(), json!(count));
            record.insert("severity".into(), json!(crate::analysis::facts::Severity::Unsupported.as_str()));
            record.insert("message".into(), json!(first.message.clone()));
            record
        })
        .collect()
}

/// The text the document typesets, one record per paragraph, then the
/// named assumptions it rests on. Text under an undecided conditional reads
/// `{taken|not taken}`, with a part per arm of an `\ifcase` that sets text. Text in a box reads `⟦…⟧`: it reaches the page only
/// if the box is used. `c…` is a character a loop sets any number of times.
/// `·` is a possible hyphen gap (tex.web § 923). A run cut short ends in a
/// `⟨?⟩` paragraph with `cut`: `kernel` if only the kernel was read partly
/// (then it is the only paragraph), `run` if the document was. `kept` marks a
/// paragraph no page break may part from what follows (a heading), `open` one
/// whose end some path made and another may not have.
/// `│` is a `\vrule` (a table's `|`), `―` an `\hrule`, `▬` a wider `\vrule` (`\rule`).
/// A `page` record follows the paragraph before a `\shipout`. A paragraph set
/// wholly in boxes never placed is `held`; `placed` ranks it by when its box shipped.
/// `align` also marks glue that may stretch or shrink: `fill` (infinite in a
/// line), `hskip`, `vskip` (between lines) and `parskip`, as `fill 0.0pt plus 1.0fill`.
/// It marks `sub`/`sup` … `scriptend`, `hide` … `show` (text set off the page),
/// `frame` … `frameend` (rules around boxes), `pose A B C D N` … `poseend` (a box
/// of `N` characters under a matrix, `\rotatebox`, `\scalebox`), `ground COLOR`
/// … `groundend` (a `\colorbox`'s ground under its text) and `bar W H` (a `\rule`'s size in pt).
/// `keys` lists the labels, references and citations of the user's files with
/// the place in `detail` where each stands. `fonts` lists where the font changes,
/// as [`font_styles`] names it.
/// A `choice` key before a `{…|…}` names the conditional's node, as its cause's
/// `on` does, and its `arms` the text of each path: true and false where the cause has a `test`.
/// `align` marks a limit `over` or `under` its operator (tagged `L`) and `eqno`/`leqno`
/// before an equation's number. `envs` names every environment a paragraph stands in,
/// `origins` where its characters were read if not where set (a `\title`'s argument).
/// Boxes lost unused (a measurement) set nothing.
/// `linebreaks` lists a paragraph's lines as the run's breaker set them, where all are known.
fn typeset(analysis: &Analysis) -> Vec<Record> {
    let mut out = Vec::new();
    typeset_each(analysis, &mut |row| out.push(row));
    out
}

/// The rows of [`typeset_each`] on their way out, one at a time: a reader that keeps none
/// (a message per part, one paragraph's rows) never holds the document's.
struct Rows<'a> {
    sink: &'a mut dyn FnMut(Record),
    /// Set while the rows are of no use: those of a kernel read only partly.
    cut: bool,
}

impl Rows<'_> {
    fn push(&mut self, row: Record) {
        let is = |k: &str, v: Json| row.get(k) == Some(&v);
        // `\end{document}`'s closing `\par` sets nothing on a line: no row
        let blank = is("kind", json!("paragraph")) && is("line", json!(0)) && is("detail", json!(""));
        if !self.cut && !blank {
            (self.sink)(row);
        }
    }
}

/// Whether `modes` are a box's: a character set there and on no page is not what the reader sees.
fn in_box(modes: crate::engine::mode::Modes) -> bool {
    use crate::engine::mode::Modes;
    modes.within(Modes::INTERNAL_VERTICAL.union(Modes::RESTRICTED_HORIZONTAL))
}

/// The keys of `file` from the next one not taken that stand `before`, `named` being in order of place.
fn keys_run<T, U>(
    named: &[(Span, T, U)],
    next_key: &mut std::collections::HashMap<FileId, usize>,
    file: FileId,
    before: impl Fn((u32, u32)) -> bool,
) -> std::ops::Range<usize> {
    let from = *next_key.entry(file).or_insert_with(|| named.partition_point(|(s, ..)| s.file < file));
    from..from + named[from..].iter().take_while(|(s, ..)| s.file == file && before((s.line, s.col))).count()
}

/// [`typeset`]'s rows, each handed to `sink` as soon as it is whole.
pub fn typeset_each(analysis: &Analysis, sink: &mut dyn FnMut(Record)) {
    let text = &analysis.facts.text;
    let mut arms = text.arms.iter().peekable();
    let mut math = math_atoms(text, &analysis.settings.conventions.math_symbols, 0..text.at.len());
    let marks = script_marks(text, &mut math);
    // each mark with its place in `text.align`: rules set before it go first
    let mut aligns = text.align.iter().zip(&marks).enumerate().filter(|(_, (_, m))| !m.is_empty()).peekable();
    // A partly read kernel leaves format names as text (`\documentclass`), so no text is sure.
    let kernel_cut = analysis
        .facts
        .diagnostics
        .iter()
        .any(|d| matches!(d.code, Code::FormatTruncated | Code::FormatIncomplete | Code::PreloadTruncated));
    let mut out = Rows { sink, cut: kernel_cut };
    let (mut line, mut first, mut choice) = (String::new(), None, None::<Choice>);
    let mut causes: Vec<Cause> = Vec::new();
    let close = |line: &mut String, choice: &mut Option<Choice>, causes: &mut Vec<Cause>| {
        if let Some((on, site, arms)) = choice.take() {
            let arms = arm_texts(analysis, on, arms);
            // what every arm set is no choice
            if arms.iter().all(|a| *a == arms[0]) {
                line.push_str(&arms[0]);
                return;
            }
            let _ = write!(line, "{}{}{}", note("{"), arms.join(&note("|")), note("}"));
            causes.push(Cause::Choice(on, site, arms.iter().map(|a| unmarked(a)).collect()));
        }
    };
    let (on_page, lost) = reach(text);
    // The user's keys (occurrences with a role), each marked `KEY` before the first character read
    // past it. A key in the preamble (`\newglossaryentry`) stands nowhere on the page.
    let body = analysis
        .facts
        .occurrences
        .iter()
        .find(|o| o.kind == OccKind::BeginEnvironment && o.key == "document")
        .map(|o| o.span);
    let mut named: Vec<(Span, &'static str, &str)> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind.role().is_some())
        .filter(|o| analysis.project_file(o.span.file))
        .filter(|o| body.is_none_or(|b| b.file != o.span.file || (b.line, b.col) < (o.span.line, o.span.col)))
        .map(|o| (o.span, o.kind.as_str(), o.key.as_str()))
        .collect();
    named.sort_by_key(|(s, ..)| (s.file, s.line, s.col));
    let styles = font_styles(analysis);
    let mut style = "";
    let mut keys: Keys<'_> = Default::default();
    let mut next_key: std::collections::HashMap<FileId, usize> = Default::default();
    let (glyphs, joined) = glyphs(analysis);
    let (empty, set): (Vec<Drawn>, Vec<Drawn>) = drawn_boxes(analysis).into_iter().partition(|d| d.4);
    let mut order = ReadingOrder::of(analysis);
    let mut boxes: Vec<_> =
        empty.into_iter().map(|(at, label, sketch, ..)| (order.of_span(at), label, sketch)).collect();
    boxes.sort_by(|a, b| a.0.cmp(&b.0));
    let mut boxes = boxes.into_iter().peekable();
    let pictures: Vec<(Span, Span, Json)> =
        set.into_iter().map(|(from, _, sketch, to, _)| (from, to, sketch)).collect();
    let mut sketches: Vec<Json> = Vec::new();
    let pictures_at: Vec<(Span, Span)> = pictures.iter().map(|p| (p.0, p.1)).collect();
    // A paragraph ends where its environment (a figure, a listing) changes. A picture is one environment.
    let inner = |e: &(Span, Span, String)| {
        pictures_at.iter().any(|(from, to)| {
            from.file == e.0.file
                && (from.line, from.col) < (e.0.line, e.0.col)
                && (e.0.line, e.0.col) < (to.line, to.col)
        })
    };
    let envs: Vec<_> = environments(analysis).into_iter().filter(|e| !inner(e)).collect();
    // looked up once per source line: the characters of a line share it
    let mut by_line: HashMap<(FileId, u32), Option<usize>> = HashMap::default();
    let mut env_at = |s: Span| {
        *by_line.entry((s.file, s.line)).or_insert_with(|| {
            let begun = envs.partition_point(|(f, ..)| (f.file, f.line) <= (s.file, s.line));
            envs[..begun].iter().rposition(|(f, t, _)| f.file == s.file && s.line <= t.line)
        })
    };
    // A rule's environment is where it was set: an opening rule is not the last one's.
    let rule_envs: Vec<Option<usize>> = text.rules.iter().map(|r| env_at(r.2)).collect();
    let mut rules = text.rules.iter().zip(rule_envs).peekable();
    // `outer`: the outermost environment, its start line (one per instance) and labels.
    let tag_env = |record: &mut Record, k: usize| {
        record.insert("env".into(), json!(envs[k].2));
        let within = |s: &Span, (f, t, _): &(Span, Span, String)| {
            s.file == f.file && (f.line, f.col) <= (s.line, s.col) && s.line <= t.line
        };
        let (from, ..) = &envs[k];
        let outer = envs.iter().find(|e| within(from, e)).unwrap_or(&envs[k]);
        // how many of the user's environments it stands in, itself included
        record.insert("depth".into(), json!(envs.iter().filter(|e| within(from, e)).count().max(1)));
        let labels: Vec<&str> =
            named.iter().filter(|(s, kind, _)| *kind == "label" && within(s, outer)).map(|n| n.2).collect();
        record.insert("outer".into(), json!({"env": outer.2, "line": outer.0.line, "labels": labels}));
        // Outermost first, with each one's start and end lines.
        let chain: Vec<Json> = envs
            .iter()
            .filter(|e| within(from, e))
            .map(|(f, t, name)| json!({"env": name, "line": f.line, "end": t.line}))
            .collect();
        record.insert("envs".into(), json!(chain));
    };
    let mut env: Option<usize> = None;
    // text set while the drawing stands off the page (beamer's covered text, \pgfsys@begininvisible
    // shifting by 2000bp): `hide` and `show` marks around it, so a view keeps its space but not its ink
    let hidden = invisible(&analysis.facts.literals);
    let mut ink_off = false;
    // the paragraph's first character on the page
    let mut seg_from: Option<u32> = None;
    // A character's box rank in page order: a frame's title goes above its body, though set after it.
    let rank = |i: u32| text.placed.iter().position(|r| r.0 <= i && i < r.1);
    // the footnotes' text and where its first character was set: the row's line, not the next paragraph's
    let (mut foot, mut foot_at) = (String::new(), None::<Span>);
    let push_foot = |out: &mut Rows, foot: &mut String, at: Span, keys: &mut Keys<'_>| {
        if foot.trim().is_empty() {
            foot.clear();
            keys.clear();
            return;
        }
        let mut record = paragraph(analysis, at, &std::mem::take(foot), Vec::new(), keys);
        record.insert("footnote".into(), json!(true));
        out.push(record);
    };
    // Where the paragraph's and its footnotes' characters stand, and the user's files (no `.aux`).
    let (mut places, mut foot_places, mut foot_keys) = (Places::default(), Places::default(), Keys::new());
    let mut documents: HashMap<FileId, &'static str> = HashMap::default();
    let bodies = Bodies::new(analysis);
    // the paragraph's lines as the run's breaker set them, where all are known
    let taken: std::collections::HashSet<u32> = text.taken().into_iter().collect();
    let linebreaks = |began: u32, end: u32, record: &mut Record| {
        let off = |k: usize| {
            lost[k] || taken.contains(&(k as u32)) || text.inserts.iter().any(|&(a, b)| (a..b).contains(&(k as u32)))
        };
        if let Some(lines) = crate::plugins::typeset::lines::of_paragraph(text, &glyphs, off, began, end) {
            record.insert("linebreaks".into(), json!(lines));
        }
    };
    // A paragraph's record from its line, first site, causes and keys, and from the rank, start, end
    // and environment of its characters.
    let finished = |(line, at, causes, keys): (&str, Span, Vec<Cause>, &mut Keys<'_>),
                    (seg_from, began, end, env): (Option<u32>, u32, u32, Option<usize>),
                    sketches: &mut Vec<Json>| {
        let shown = held(line);
        let mut record = paragraph(analysis, at, shown.as_deref().unwrap_or(line), causes, keys);
        if shown.is_some() {
            record.insert("held".into(), json!(true));
        }
        if let Some(k) = seg_from.and_then(rank) {
            record.insert("placed".into(), json!(k));
        }
        par_start(text, (began, end), &mut record);
        linebreaks(began, end, &mut record);
        attach_sketches(&mut record, sketches);
        if let Some(k) = env {
            tag_env(&mut record, k);
            stand_in_body(&mut record, (envs[k].0.line, envs[k].1.line));
            attach_picture(analysis, &mut record, &pictures);
        }
        record
    };
    // a paragraph's end at a character lost unused, carried to the next one kept
    let mut ended: Option<u32> = None;
    // where the paragraph being set began: its `\parskip` is the one in force there
    let mut began = 0usize;
    // A page `\shipout`, after the paragraph it followed: its number and line.
    let mut pages = text.pages.iter().enumerate().peekable();
    // Pages filled before the `k`th shipped; pages break only where forced.
    let fills = text.filled();
    let filled = |k: usize, sure: bool| fills.iter().filter(|f| f.2 as usize <= k && (f.1 || !sure)).count();
    // Unbounded page length before group `g` ends: any number of pages may have filled.
    let open = |g: usize| text.open_pages.iter().any(|&o| (o as usize) < g);
    // A page only some paths ship may be missing: each one lowers the least page number.
    let unsure = |pages: &[(u32, Span, bool)]| pages.iter().filter(|p| !p.2).count();
    let shipped = |k: usize, at: Span, last: bool| {
        let (lo, n) = (k + 1 + filled(k, true) - unsure(&text.pages[..k]), k + 1 + filled(k, false));
        let page = match (open(k + 1), lo == n) {
            (true, _) => format!("page {lo}–?"),
            (false, true) => format!("page {n}"),
            (false, false) => format!("page {lo}–{n}"),
        };
        let sure = text.pages[k].2;
        let mut record = place(analysis, at);
        record.insert("kind".into(), json!("page"));
        record.insert("page".into(), json!(n));
        record.insert("last".into(), json!(last));
        record.insert("maybe".into(), json!(!sure));
        // this page, or every page after it, only some paths ship
        let rest = &text.pages[k + 1..];
        let maybe = if !sure || !rest.is_empty() && unsure(rest) == rest.len() { " maybe" } else { "" };
        let next = if lo == n && !open(k + 1) { format!("{page} → {}", n + 1) } else { format!("{page} → next") };
        let detail =
            if last { format!("{page}{}", if sure { "" } else { " maybe" }) } else { format!("{next}{maybe}") };
        record.insert("detail".into(), json!(detail));
        record
    };
    // A page the run did not break though it filled: pdfTeX breaks it at or before here.
    let mut next_fill = fills.iter().enumerate().peekable();
    let fill = |k: usize, sure: bool, at: Span| {
        let shipped = fills[k].2 as usize;
        let n = k + 1 + shipped;
        let lo = n - unsure(&text.pages[..shipped.min(text.pages.len())]);
        let mut record = place(analysis, at);
        record.insert("kind".into(), json!("page"));
        record.insert("page".into(), json!(n));
        record.insert("last".into(), json!(false));
        record.insert("filled".into(), json!(if sure { "surely" } else { "maybe" }));
        let by = if sure { "by here" } else { "maybe by here" };
        let detail = match (open(shipped), lo == n) {
            (true, _) => format!("page {lo}–? → next {by}"),
            (false, true) => format!("page {n} → {} {by}", n + 1),
            (false, false) => format!("page {lo}–{n} → next {by}"),
        };
        record.insert("detail".into(), json!(detail));
        record
    };
    // Pages shipped and filled before `i`, in order: a fill precedes the page shipped after it.
    let total = text.pages.len();
    let mut breaks = |out: &mut Rows, i: usize, site: Span| loop {
        let page = pages.peek().filter(|(_, p)| p.0 as usize <= i).map(|(k, _)| *k);
        if let Some((k, &(_, sure, _))) =
            next_fill.next_if(|(_, f)| f.0 as usize <= i && page.is_none_or(|p| f.2 as usize <= p))
        {
            out.push(fill(k, sure, site));
        } else if let Some((k, &(_, at, _))) = pages.next_if(|(_, p)| p.0 as usize <= i) {
            out.push(shipped(k, at, i == usize::MAX && k + 1 == total));
        } else {
            break;
        }
    };
    // Framed, turned or scaled boxes, each marked at its ends, nested as they are.
    let pose = |&(from, to, m): &(u32, u32, [i32; 4])| {
        let [a, b, c, d] = m.map(|v| f64::from(v) / 1000.0);
        (from, to, format!("pose {a} {b} {c} {d} {}", to - from), "poseend")
    };
    // a colored ground (`\colorbox`), inside the frame of the same text (`\fcolorbox`)
    let ground = |&(from, to, state): &(u32, u32, Option<u16>)| {
        // row 0 is a state the run did not know, and a color it cannot read is none
        let color = &analysis.font_states.get(usize::from(state.filter(|&s| s != 0)?))?.color;
        let rgb = if color.is_empty() { [0.0; 3] } else { crate::util::color::driver_rgb(color)? };
        Some((from, to, format!("ground {}", crate::util::color::hex(rgb)), "groundend"))
    };
    let mut grounds: Vec<_> = text.backgrounds.iter().filter_map(ground).collect();
    grounds.sort();
    grounds.dedup();
    let spans: Vec<_> = (text.frames.iter().map(|f| (f.0, f.1, "frame".to_string(), "frameend")))
        .chain(text.poses.iter().map(pose))
        .chain(grounds)
        .collect();
    let mut frame_ends = {
        let mut v: Vec<_> = spans.iter().rev().map(|s| (s.1, s.3, std::cmp::Reverse(s.0))).collect();
        v.sort_by_key(|f| (f.0, f.2));
        v.into_iter().peekable()
    };
    let mut frame_starts = {
        let mut v: Vec<_> = spans.iter().map(|s| (s.0, std::cmp::Reverse(s.1), s.2.as_str())).collect();
        v.sort_by_key(|f| (f.0, f.1));
        v.into_iter().peekable()
    };
    // closing an environment for `next`: an alignment beginning here belongs to it, so do its rules
    let mut flush =
        |i: usize, line: &mut String, keys: &mut std::collections::VecDeque<_>, next: Option<Option<usize>>| {
            let closing = next.is_some();
            // marks up to here, but not past a rule set before them
            let first_rule = rules.peek().filter(|(r, _)| r.0 as usize <= i).map_or(u32::MAX, |(r, _)| r.3);
            while let Some((_, (_, mark))) = aligns.next_if(|(k, a)| {
                a.0.0 as usize <= i
                    && (*k as u32) < first_rule
                    && !(closing && a.0.1 == crate::analysis::facts::Align::Begin)
            }) {
                line.push(KEY);
                keys.push_back((ALIGN, mark.as_str().into()));
            }
            // a framed box ends: the rules that drew its frame are the frame
            let (mut framed, mut grounded) = (None, None);
            while let Some((end, mark, _)) = frame_ends.next_if(|e| e.0 as usize <= i) {
                line.push(KEY);
                keys.push_back((ALIGN, mark.into()));
                framed = if mark == "frameend" { Some(end) } else { framed };
                grounded = if mark == "groundend" { Some(end) } else { grounded };
            }
            // Rules here (a `\toprule`) and the marks set before them, in set order.
            loop {
                let before = (line.len(), keys.len());
                let held = aligns.peek().filter(|(_, a)| a.0.0 as usize <= i).map_or(u32::MAX, |(k, _)| *k as u32);
                while let Some((&(at, rule, _, marks), _)) =
                    rules.next_if(|(r, e)| r.0 as usize <= i && r.3 <= held && !(e.is_some() && next == Some(*e)))
                {
                    if framed == Some(at) && !matches!(rule, Rule::Bar(..)) {
                        continue;
                    }
                    // the bar that takes no width (`\rlap`) at a ground's end is the ground
                    let flat =
                        |k: usize| matches!(text.align.get(k), Some((_, crate::analysis::facts::Align::BoxTo(0))));
                    if grounded == Some(at) && matches!(rule, Rule::Bar(..)) && marks > 0 && flat(marks as usize - 1) {
                        grounded = None;
                        continue;
                    }
                    rule_note(line, keys, rule);
                }
                // then the marks after those rules
                while let Some((_, (_, mark))) = aligns.next_if(|(k, a)| {
                    a.0.0 as usize <= i
                        && rules.peek().is_none_or(|(r, _)| r.0 as usize > i || r.3 > *k as u32)
                        && !(closing && a.0.1 == crate::analysis::facts::Align::Begin)
                }) {
                    line.push(KEY);
                    keys.push_back((ALIGN, mark.as_str().into()));
                }
                if (line.len(), keys.len()) == before {
                    break;
                }
            }
        };
    for (i, (c, spot)) in text.chars.chars().zip(&text.at).enumerate() {
        // a box lost unused (a measurement) never reaches the page
        if lost[i] {
            // The paragraph's end ends it before the next kept character.
            if text.pars.binary_search(&(i as u32)).is_ok() {
                ended.get_or_insert(i as u32);
            }
            continue;
        }
        // where the paragraph ended: here, or at a character lost on the way
        let end = text.pars.binary_search(&(i as u32)).is_ok().then_some(i as u32).or(ended.take());
        let site = Span {
            file: text.site.get(i).map_or(spot.span.file, |s| s.file),
            ..text.site.get(i).copied().unwrap_or(spot.span)
        };
        let run = keys_run(&named, &mut next_key, site.file, |at| at < (site.line, site.col));
        let (from, upto) = (run.start, run.end);
        // A key read from a paragraph's start (`\ref` opening it), or in the environment it begins (`\begin{lemma}\label{l}`), is its.
        let starts = text
            .par_starts
            .binary_search_by_key(&end.unwrap_or(i as u32), |s| s.0)
            .ok()
            .map(|k| text.par_starts[k].1)
            .filter(|e| e.file == site.file);
        let here = env_at(site);
        let cut = from
            + named[from..upto].partition_point(|(s, ..)| {
                starts.is_none_or(|e| (s.line, s.col) < (e.line, e.col))
                    && !(here.is_some() && here != env && env_at(*s) == here)
            });
        put_keys(&named[from..cut], &mut line, &mut choice, &mut keys);
        next_key.insert(site.file, upto);
        // A key of the file read from, where the user's line stands for it (a `.bbl`).
        let read = spot.span;
        let read_keys = match read.file != site.file {
            true => {
                let run = keys_run(&named, &mut next_key, read.file, |at| at < (read.line, read.col));
                next_key.insert(read.file, run.end);
                run
            }
            false => 0..0,
        };
        let mut taken_by: Vec<u32> = Vec::new();
        let mut arm = None;
        while let Some(a) = arms.next_if(|a| a.0 as usize <= i) {
            if a.0 as usize == i && arm.is_none_or(|(_, on, _)| on == a.1) {
                arm = Some(*a);
                taken_by.push(a.2);
            }
        }
        let boxed = !on_page[i] && in_box(spot.modes);
        let unknown = crate::engine::tex::is_unknown_char(c);
        let mut c = if unknown { note(&text.unknown_at(i as u32)) } else { glyphs[i].clone() };
        if unknown {
            causes.push(Cause::Unknown(site, c.clone()));
        }
        if text.repeats.binary_search(&(i as u32)).is_ok() {
            c = format!("{c}{}", note("…"));
        }
        if text.hyphens.binary_search(&(i as u32)).is_ok() {
            // a line the breaker ended here sets the hyphen: plain text
            let at = text.lines.partition_point(|l| (l.0 as usize) < i);
            let set = text.lines[at..].iter().take_while(|l| l.0 as usize == i).any(|l| l.1 == LineEnd::Hyphen);
            let passed = text.passed.binary_search(&(i as u32)).is_ok();
            c = match (set, passed) {
                (true, _) => format!("-{c}"),
                (_, true) => c,
                _ => format!("{}{c}", note("·")),
            };
        }
        if text.math.binary_search_by_key(&(i as u32), |m| m.0).is_ok() && c_is_space(&c) {
            c.clear();
        } else if let Some(&(tag, glyph)) = math.get(&i).filter(|_| !unknown) {
            c = format!(
                "{}{}{}",
                note(&format!("{MATH}{tag}")),
                glyph.map_or(c, String::from),
                note(&MATH.to_string())
            );
        }
        let lands = on_page[i] && !c.is_empty() && !c_is_space(&c);
        let piece = if boxed { format!("{}{c}{}", note("⟦"), note("⟧")) } else { c };
        // An insert (a footnote) goes to the foot after the paragraph that set it.
        if text.inserts.iter().any(|&(a, b)| (a..b).contains(&(i as u32))) {
            if !piece.trim().is_empty() {
                foot_at.get_or_insert(site);
                foot_places.mark(analysis, &mut documents, &bodies, site, spot, &piece, &mut foot, &mut foot_keys);
            }
            foot.push_str(&piece);
            put_keys(&named[cut..upto], &mut line, &mut choice, &mut keys);
            put_keys(&named[read_keys], &mut line, &mut choice, &mut keys);
            continue;
        }
        // the rules and marks closing an environment belong to it
        if env.is_some() && here != env {
            flush(i, &mut line, &mut keys, Some(here));
        }
        // a line of marks alone (a `\label` before a list's `\par`) waits for the paragraph's text
        if (end.is_some() || here != env) && line.chars().any(|c| c != KEY && !c.is_whitespace()) {
            // the keys left in the outermost environment it ends: a float's `\label` after its caption
            let inside = |e: &(Span, Span, String), s: Span| {
                s.file == e.0.file && (e.0.line, e.0.col) <= (s.line, s.col) && (s.line, s.col) <= (e.1.line, e.1.col)
            };
            let outer = env.map(|k| envs.iter().find(|e| inside(e, envs[k].0)).unwrap_or(&envs[k]));
            if let Some((f, t, _)) = outer.filter(|o| here.is_none_or(|h| !inside(o, envs[h].0))) {
                let left = keys_run(&named, &mut next_key, f.file, |at| at <= (t.line, t.col));
                next_key.insert(f.file, left.end);
                put_keys(&named[left], &mut line, &mut choice, &mut keys);
            }
            close(&mut line, &mut choice, &mut causes);
            let end = end.unwrap_or(i as u32);
            let mut record = finished(
                (&line, first.take().unwrap_or(site), std::mem::take(&mut causes), &mut keys),
                (seg_from.take(), began as u32, end, env),
                &mut sketches,
            );
            line.clear();
            ink_off = false;
            if text.kept.binary_search(&end).is_ok() {
                record.insert("kept".into(), json!(true));
            }
            if text.open.binary_search(&end).is_ok() {
                record.insert("open".into(), json!(true));
            }
            out.push(record);
            push_foot(&mut out, &mut foot, foot_at.take().unwrap_or(site), &mut foot_keys);
            foot_places = Places::default();
            breaks(&mut out, i, site);
            style = "";
            // Each row marks its own sites: `\maketitle`'s date follows no mark of the author line.
            places = Places::default();
        }
        put_keys(&named[cut..upto], &mut line, &mut choice, &mut keys);
        put_keys(&named[read_keys], &mut line, &mut choice, &mut keys);
        if let Some(end) = end {
            began = end as usize;
        }
        env = here;
        // A picture or graphic the document set before this character, in the environment it enters.
        while let Some((_, label, sketch)) = boxes.next_if(|(at, ..)| order.past(at, site)) {
            line.push_str(&note(&format!("▢ {label}")));
            sketches.push(sketch);
        }
        let fresh = first.is_none();
        if !piece.trim().is_empty() {
            first.get_or_insert(site);
        }
        if lands {
            seg_from.get_or_insert(i as u32);
        }
        flush(i, &mut line, &mut keys, None);
        match arm {
            Some((_, on, _)) => {
                if choice.as_ref().is_some_and(|(n, ..)| *n != on) {
                    close(&mut line, &mut choice, &mut causes);
                }
                // which switch the choice is, before its `{`: a view shows one arm at a time
                if choice.is_none() {
                    line.push(KEY);
                    keys.push_back((CHOICE, on.to_string().into()));
                }
                let arms = &mut choice.get_or_insert_with(|| (on, site, [(0, String::new())].into())).2;
                for arm in taken_by {
                    arms.entry(arm).or_default().push_str(&piece);
                }
            }
            None => {
                close(&mut line, &mut choice, &mut causes);
                // a hyphenation point stands before the character's keys: they belong to the glyph
                let hyphen = note("·");
                let piece = match piece.strip_prefix(hyphen.as_str()) {
                    Some(glyph) => {
                        line.push_str(&hyphen);
                        glyph.to_string()
                    }
                    None => piece,
                };
                if !piece.trim().is_empty() {
                    places.mark(analysis, &mut documents, &bodies, site, spot, &piece, &mut line, &mut keys);
                    // a page that broke before the paragraph's first character stands before it
                    if fresh {
                        // characters boxed up to the paragraph's start are its own (a heading's number)
                        let start = text.par_starts.get(text.par_starts.partition_point(|s| (s.0 as usize) < i));
                        let own = |s: u32| text.boxed.iter().any(|b| b.0 as usize <= i && b.1 == s);
                        let upto = start.map(|s| s.0).filter(|&s| s as usize > i && own(s));
                        breaks(&mut out, upto.map_or(i, |s| s as usize), site);
                    }
                }
                // a font set under an undecided conditional shows from the next sure character
                let now = styles.get(usize::from(spot.font_state)).map_or("", String::as_str);
                if now != style {
                    style = now;
                    line.push(KEY);
                    keys.push_back((FONT, now.into()));
                }
                if let Some(lig) = &joined[i] {
                    line.push(KEY);
                    keys.push_back((LIG, lig.as_str().into()));
                }
                while let Some((.., mark)) = frame_starts.next_if(|s| s.0 as usize <= i) {
                    line.push(KEY);
                    keys.push_back((ALIGN, mark.into()));
                }
                let off = hidden.iter().any(|r| r.contains(&(i as u32)));
                if off != ink_off {
                    line.push(KEY);
                    keys.push_back((ALIGN, if off { "hide" } else { "show" }.into()));
                    ink_off = off;
                }
                line.push_str(&piece);
            }
        }
    }
    close(&mut line, &mut choice, &mut causes);
    // a key no character followed is the last paragraph's, never dropped
    for (k, (s, ..)) in named.iter().enumerate() {
        if next_key.get(&s.file).is_none_or(|&at| k >= at) {
            put_keys(&named[k..=k], &mut line, &mut choice, &mut keys);
        }
    }
    for (_, label, sketch) in boxes {
        line.push_str(&note(&format!("▢ {label}")));
        sketches.push(sketch);
    }
    for (_, (_, mark)) in aligns {
        line.push(KEY);
        keys.push_back((ALIGN, mark.as_str().into()));
    }
    for (_, mark, _) in frame_ends {
        line.push(KEY);
        keys.push_back((ALIGN, mark.into()));
    }
    for (&(_, rule, ..), _) in rules {
        rule_note(&mut line, &mut keys, rule);
    }
    if !line.trim().is_empty() {
        out.push(finished(
            (&line, first.unwrap_or_default(), causes, &mut keys),
            (seg_from, began as u32, text.at.len() as u32, env),
            &mut sketches,
        ));
    }
    push_foot(&mut out, &mut foot, foot_at.or(first).unwrap_or_default(), &mut foot_keys);
    breaks(&mut out, usize::MAX, first.unwrap_or_default());
    out.cut = false;
    if kernel_cut || analysis.exhausted {
        let mut rest = paragraph(
            analysis,
            Span::default(),
            &note("⟨?⟩"),
            vec![Cause::Unknown(Span::default(), "⟨?⟩".into())],
            &mut Default::default(),
        );
        rest.insert("cut".into(), json!(if kernel_cut { "kernel" } else { "run" }));
        out.push(rest);
    }
    let mut named: Vec<Code> = Vec::new();
    for d in analysis.facts.diagnostics.iter().filter(|d| d.severity == crate::analysis::facts::Severity::Assumption) {
        if !named.contains(&d.code) {
            named.push(d.code);
            let mut record = place(analysis, d.span);
            record.insert("kind".into(), json!("assumption"));
            record.insert("origin".into(), json!(origin(analysis, d.span.file)));
            record.insert("detail".into(), json!(d.code));
            out.push(record);
        }
    }
}

/// Keys marked where the text stands: in the first arm of a choice being set, else in the line.
fn put_keys<'a>(
    named: &[(Span, &'a str, &'a str)],
    line: &mut String,
    choice: &mut Option<Choice>,
    keys: &mut Keys<'a>,
) {
    for &(_, kind, key) in named {
        keys.push_back((kind, key.into()));
        match choice.as_mut() {
            Some((_, _, arms)) => arms.entry(0).or_default().push(KEY),
            None => line.push(KEY),
        }
    }
}

/// A rule between characters, as a `bar W H` mark (size in pt).
fn rule_note(line: &mut String, keys: &mut Keys<'_>, rule: Rule) {
    if let Rule::Bar(w, h) = rule {
        line.push(KEY);
        keys.push_back((
            ALIGN,
            format!(
                "bar {:.2} {:.2}",
                w as f64 / crate::engine::value::UNIT as f64,
                h as f64 / crate::engine::value::UNIT as f64
            )
            .into(),
        ));
    }
    line.push_str(&note(rule.glyph()));
}

/// Character ranges set far off the page: a `1 0 0 1 x y cm` of at least
/// `OFF_PAGE` bp not moved back, as pgf's `\pgfsys@begininvisible` does for beamer's covered text.
pub fn invisible(literals: &crate::fixed::Chunked<crate::analysis::facts::Literal>) -> Vec<std::ops::Range<u32>> {
    const OFF_PAGE: f64 = 1000.0;
    let (mut out, mut shift, mut from) = (Vec::new(), (0.0, 0.0), None);
    for l in literals {
        let words: Vec<&str> = l.text.split_whitespace().collect();
        for w in words.windows(7).filter(|w| w[6] == "cm" && w[..4] == ["1", "0", "0", "1"]) {
            let (Ok(x), Ok(y)) = (w[4].parse::<f64>(), w[5].parse::<f64>()) else { continue };
            shift = (shift.0 + x, shift.1 + y);
        }
        let off = f64::max(shift.0.abs(), shift.1.abs()) >= OFF_PAGE;
        match (off, from) {
            (true, None) => from = Some(l.chars),
            (false, Some(a)) => {
                out.push(a..l.chars);
                from = None;
            }
            _ => {}
        }
    }
    if let Some(a) = from {
        out.push(a..u32::MAX);
    }
    out
}

/// Per character: whether a placed box carried it to the page, or only lost boxes set it.
pub fn reach(text: &crate::analysis::facts::Text) -> (Vec<bool>, Vec<bool>) {
    let mark = |ranges: &[(u32, u32)]| {
        let mut out = vec![false; text.at.len()];
        for &(from, to) in ranges {
            let end = out.len();
            out[(from as usize).min(end)..(to as usize).min(end)].fill(true);
        }
        out
    };
    let on_page = mark(&text.placed);
    let lost = mark(&text.dropped).into_iter().zip(&on_page).map(|(d, p)| d && !p).collect();
    (on_page, lost)
}

/// How many characters of what a call typesets a hover shows.
const PREVIEW: usize = 100;

/// What the call at `at` typesets as Markdown: the characters read up to the
/// place past it, at most [`PREVIEW`] then `…`, in a code span; an undecided
/// conditional's arms as `a` / `b`.
pub fn typeset_by(analysis: &Analysis, at: Span) -> Option<String> {
    let text = &analysis.facts.text;
    let pos = |s: &Span| (s.line, s.col);
    // The next call the file makes itself, not one in this call's expansion: the reader stops there at most.
    let next = analysis
        .facts
        .expansions
        .iter()
        .filter(|e| e.within.is_none() && e.span.file == at.file && pos(&e.span) > pos(&at))
        .map(|e| pos(&e.span))
        .min();
    let (on_page, _) = reach(text);
    // a box measured and never placed (`\settowidth`) is not what the reader sees
    let boxed = |i: usize| !on_page[i] && in_box(text.at[i].modes);
    // What it sets: the text read right after it from this file, and all text read from other files on the way.
    let here = |i: usize| text.site[i].file == at.file;
    let n = text.site.len().min(text.at.len());
    let start = (0..n).rev().find(|&i| here(i) && pos(&text.site[i]) <= pos(&at)).map_or(0, |i| i + 1);
    let own = (start..n).find(|&i| here(i) && !boxed(i)).map(|i| pos(&text.site[i]))?;
    if next.is_some_and(|n| own > n) {
        return None;
    }
    let end = (start..n).find(|&i| here(i) && pos(&text.site[i]) > own).unwrap_or(n);
    // runs of plain text and of alternatives, each alternative's arms by the arm taken
    let mut runs: Vec<(Option<crate::engine::env::NodeId>, BTreeMap<u32, String>)> = Vec::new();
    let mut shown = 0;
    // `\accent` and the letter under it read as the letter TeX sets (OT1's `ü`)
    let mine = |a: &&(u32, u16)| (start..end).contains(&(a.0 as usize));
    let slots = if text.accents.iter().any(|a| mine(&a)) { encoding_slots(analysis) } else { Default::default() };
    let accented = |i: usize, c: char| {
        let &(at, accent) = text.accents.iter().filter(mine).find(|a| a.0 as usize == i)?;
        let state = analysis.font_states.get(usize::from(text.at.get(at as usize)?.font_state))?;
        slots.get(&*state.encoding)?.accented(accent, &public(c))
    };
    for (i, c) in text.chars.chars().enumerate().take(end).skip(start) {
        if shown == PREVIEW {
            break;
        }
        if boxed(i) || here(i) && pos(&text.site[i]) != own {
            continue;
        }
        let c = if crate::engine::tex::is_unknown_char(c) {
            text.unknown_at(i as u32)
        } else {
            accented(i, c).unwrap_or_else(|| public(c))
        };
        // a new paragraph (each line of a table of contents) reads apart from the last
        let c = if i > start && text.pars.binary_search(&(i as u32)).is_ok() { format!(" {c}") } else { c };
        shown += c.chars().count();
        let arm = text.arms.binary_search_by_key(&(i as u32), |a| a.0).ok().map(|k| text.arms[k]);
        let on = arm.map(|(_, on, _)| on);
        if runs.last().is_none_or(|(o, _)| *o != on) {
            runs.push((on, [(0, String::new())].into()));
        }
        let last = runs.last_mut().expect("pushed");
        last.1.entry(arm.map_or(0, |(_, _, arm)| arm)).or_default().push_str(&c);
    }
    let code = |s: &str| crate::util::markdown::code(s.trim());
    let mut out: String = runs
        .iter()
        .filter(|(_, arms)| arms.values().any(|a| !a.trim().is_empty()))
        .map(|(on, arms)| match on {
            None => code(&arms[&0]),
            Some(on) => arm_texts(analysis, *on, arms.clone()).iter().map(|a| code(a)).collect::<Vec<_>>().join(" / "),
        })
        .collect::<Vec<_>>()
        .join(" ");
    if shown == PREVIEW {
        out.push_str(" …");
    }
    (!out.is_empty()).then_some(out)
}

/// The texts of the choice at `on`, one per arm that sets some and an empty one where another may set nothing: the second
/// arm of a test, and of an `\ifcase` (tex.web § 509) one it was not seen to set or, all alike, the number past its arms.
fn arm_texts(analysis: &Analysis, on: crate::engine::env::NodeId, arms: BTreeMap<u32, String>) -> Vec<String> {
    use crate::engine::builtins::{Cond, Primitive};
    let mut arms: Vec<String> = arms.into_values().collect();
    let site = analysis.graph.vertex(on);
    let case = site.filter(|v| analysis.env.meaning(v.name).prim() == Some(Primitive::If(Cond::Case)));
    let more = case.is_some_and(|v| {
        let marks = analysis.facts.conditionals.iter().find(|c| c.at == v.span).map(|c| c.arms.len());
        marks.is_none_or(|marks| arms.len() <= marks) || arms.iter().all(|a| *a == arms[0])
    });
    if (arms.len() == 1 || more) && !arms.iter().any(String::is_empty) {
        arms.push(String::new());
    }
    arms
}

/// A choice being set: where paths parted, the first user site it is set at, and the text by arm:
/// the first arm, and each other that sets some.
type Choice = (crate::engine::env::NodeId, Span, BTreeMap<u32, String>);

/// What made a character of the typeset text uncertain.
enum Cause {
    /// A `{a|b}` choice set where paths parted at this node (an undecided
    /// conditional or a split), first set at this place in the user's files,
    /// with the text of the first arm and of each other that sets some.
    Choice(crate::engine::env::NodeId, Span, Vec<String>),
    /// A character the run could not compute, set here, as shown.
    Unknown(Span, String),
}

/// Reading order of places in different files: a file's text stands where it was first read from, so a place is
/// the places its files were read from, outermost first, then its own. File numbers are no order: the main file's
/// text after an `\input` comes after the whole file read.
pub(super) struct ReadingOrder {
    /// Where each file was first read from.
    from: HashMap<FileId, Span>,
    /// Per file asked: the places leading to it.
    chains: HashMap<FileId, Vec<(u32, u32)>>,
}

impl ReadingOrder {
    pub(super) fn of(analysis: &Analysis) -> Self {
        let mut from = HashMap::default();
        for load in &analysis.facts.loads {
            if let Some(file) = load.file.filter(|&f| f != analysis.main_file) {
                from.entry(file).or_insert(load.span);
            }
        }
        ReadingOrder { from, chains: HashMap::default() }
    }

    fn chain(&mut self, file: FileId) -> &[(u32, u32)] {
        let from = &self.from;
        self.chains.entry(file).or_insert_with(|| {
            // no longer than the files there are, should two read each other
            let up = std::iter::successors(from.get(&file), |s| from.get(&s.file)).take(from.len());
            let mut chain: Vec<_> = up.map(|s| (s.line, s.col)).collect();
            chain.reverse();
            chain
        })
    }

    pub(super) fn of_span(&mut self, at: Span) -> Vec<(u32, u32)> {
        let mut out = self.chain(at.file).to_vec();
        out.push((at.line, at.col));
        out
    }

    /// Whether `site` is read after the place `at`.
    fn past(&mut self, at: &[(u32, u32)], site: Span) -> bool {
        let chain = self.chain(site.file);
        at.iter().copied().lt(chain.iter().copied().chain([(site.line, site.col)]))
    }
}

/// A picture or graphic: where it begins, its label, its sketch (or `null`), where it ends, and
/// whether the run set no character in it.
type Drawn = (Span, String, Json, Span, bool);

/// Pictures and graphics of the user's files holding no character the run saw
/// (an empty `tikzpicture`), each where it begins, in reading order.
fn drawn_boxes(analysis: &Analysis) -> Vec<Drawn> {
    let text = &analysis.facts.text;
    let mut sites: Vec<(FileId, u32, u32)> = text.site.iter().map(|s| (s.file, s.line, s.col)).collect();
    // the characters of calls: a picture's own spaces are no text
    let mut inked: Vec<_> =
        text.chars.chars().zip(&sites).filter(|(c, _)| !c.is_whitespace()).map(|(_, s)| *s).collect();
    inked.sort_unstable();
    sites.sort_unstable();
    let key = |s: Span| (s.file, s.line, s.col);
    let empty = |from: Span, to: Span| {
        let i = sites.partition_point(|s| *s < key(from));
        sites.get(i).is_none_or(|s| *s > key(to))
    };
    let blank = |from: Span, to: Span| {
        let i = inked.partition_point(|s| *s < key(from));
        inked.get(i).is_none_or(|s| *s > key(to))
    };
    let mut out = Vec::new();
    // each open environment, and whether a picture its code ran (a `forest`'s) ended in it
    let mut open: Vec<(&str, Span, bool)> = Vec::new();
    let mut written = written_by(analysis);
    // a build file read back (`.ind`, `.bbl`) draws nothing the document wrote
    let ours = |o: &&crate::analysis::facts::Occurrence| analysis.project_file(o.span.file);
    for o in analysis.facts.occurrences.iter().filter(ours) {
        match o.kind {
            OccKind::BeginEnvironment => open.push((o.key.as_str(), o.span, false)),
            OccKind::EndEnvironment => {
                if let Some(k) = open.iter().rposition(|(name, ..)| *name == o.key) {
                    let (name, from, drew) = open.remove(k);
                    let own = written(name, from);
                    let drawing = o.draws;
                    if drawing
                        && !own
                        && let Some(outer) = open.last_mut()
                    {
                        outer.2 = true;
                    }
                    // Text an environment reads back at its end (a frame) is placed after `\end{…}`.
                    let end = Span { col: o.span.col + format!("\\end{{{name}}}").len() as u32, ..o.span };
                    // What the picture drew, read from the literals the run wrote.
                    // Any other environment that only draws (`pgfpicture`) is a picture too, unless one
                    // inside it already is.
                    let holds = |d: &Drawn| !d.2.is_null() && key(d.0) > key(from) && key(d.3) < key(o.span);
                    let draws = drawing || drew || (blank(from, end) && !out.iter().any(holds));
                    let sketch = match draws && own && from.file == o.span.file && name != "document" {
                        true => crate::queries::picture::draw(analysis, from, end).unwrap_or(Json::Null),
                        false => Json::Null,
                    };
                    // The document body is the page stream itself, no box on it: an empty document sets nothing.
                    let body = open.is_empty() && name == "document";
                    if from.file == o.span.file && own && !body && (empty(from, end) || !sketch.is_null()) {
                        // An empty one holding others (a figure of one picture) stands for them.
                        out.retain(|d: &Drawn| !(key(d.0) > key(from) && key(d.3) < key(o.span)));
                        // a picture drawn at its `\end` (a tree) sets its text there
                        out.push((from, name.to_string(), sketch, end, empty(from, if drew { end } else { o.span })));
                    }
                }
            }
            OccKind::Graphics => out.push((o.span, o.key.clone(), Json::Null, o.span, true)),
            _ => {}
        }
    }
    // the pictures of calls in the text (`\tikz`, a macro drawing one): an environment's frame stands
    // at its `\begin` or `\end`, one whose call sets text (a heading, a `\tcbox`) goes with it
    let mut source = Sources::default();
    let held = out.iter().map(|d| (d.0, d.3)).chain(pictures(analysis));
    let mut held: Vec<_> = held.map(|(from, to)| (key(from), key(to))).collect();
    held.sort_unstable();
    // each with the furthest end of those begun so far
    for k in 1..held.len() {
        held[k].1 = held[k].1.max(held[k - 1].1);
    }
    let covered = |s: Span| held[..held.partition_point(|h| h.0 <= key(s))].last().is_some_and(|h| key(s) <= h.1);
    for (at, sketch) in crate::queries::picture::inline(analysis, covered) {
        let ours = analysis.project_file(at.file);
        let frames = ["\\begin", "\\end"].iter().any(|c| source.from(analysis, at).is_some_and(|t| t.starts_with(c)));
        let to = source.call_end(analysis, at).unwrap_or(at);
        let i = inked.partition_point(|s| *s < key(at));
        if ours && !frames && inked.get(i).is_none_or(|s| *s > key(to)) {
            out.push((at, "tikz".into(), sketch, to, true));
        }
    }
    out.sort_by_key(|d| key(d.0));
    out.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    out
}

/// The picture environments the user's files begin, as the places they begin and end.
fn pictures(analysis: &Analysis) -> impl Iterator<Item = (Span, Span)> {
    closed_environments(analysis).into_iter().filter(|(_, end)| end.draws).map(|(from, end)| (from, end.span))
}

/// The sketches of the pictures a paragraph's `▢` notes stand for, in order, `null` for one without.
fn attach_sketches(record: &mut Record, sketches: &mut Vec<Json>) {
    let drawn = std::mem::take(sketches);
    if drawn.iter().any(|s| !s.is_null()) {
        record.insert("sketches".into(), Json::Array(drawn));
    }
}

/// The `sketch` of the picture a paragraph set inside, from the pictures with text.
fn attach_picture(analysis: &Analysis, record: &mut Record, pictures: &[(Span, Span, Json)]) {
    let at = |key: &str| record.get(key).and_then(Json::as_u64).unwrap_or(0) as u32;
    let (line, col) = (at("line"), at("col"));
    let path = record.get("path").and_then(Json::as_str).unwrap_or("");
    let inside = |(from, to, _): &&(Span, Span, Json)| {
        analysis.file_name(from.file) == path
            && (from.line, from.col) <= (line, col)
            && (line, col) <= (to.line, to.col)
    };
    if let Some((.., sketch)) = pictures.iter().find(inside) {
        record.insert("sketch".into(), sketch.clone());
    }
}

/// Whether `at` begins environment `name` itself: beamer's own `pgfpicture` inside `\begin{frame}` reports at the frame's place.
fn written_by(analysis: &Analysis) -> impl FnMut(&str, Span) -> bool + '_ {
    let mut source = Sources::default();
    // a text read from no file (an unsaved buffer) cannot tell: kept
    move |name, at| {
        source.from(analysis, at).is_none_or(|rest| {
            rest.strip_prefix("\\begin").is_some_and(|r| r.trim_start().starts_with(&format!("{{{name}}}")))
        })
    }
}

/// The texts of the run's files, each read once: an open buffer's, else the file's (the editor's
/// newest begins its environments).
#[derive(Default)]
struct Sources(HashMap<FileId, Option<String>>);

impl Sources {
    /// The source from a place on, `None` where no file holds it.
    fn from(&mut self, analysis: &Analysis, at: Span) -> Option<&str> {
        let text = self.0.entry(at.file).or_insert_with(|| {
            crate::project::overlay::read_to_string(std::path::Path::new(analysis.file_name(at.file))).ok()
        });
        let line = (at.line as usize).saturating_sub(1);
        let rest = text.as_deref()?.splitn(line + 1, '\n').nth(line).unwrap_or_default();
        let row = rest.split('\n').next().unwrap_or_default();
        Some(&rest[crate::engine::source::byte_of_col(row, at.col)..])
    }

    /// Where the call at a place ends, the `[…]` and `{…}` written after it included.
    fn call_end(&mut self, analysis: &Analysis, at: Span) -> Option<Span> {
        let rest = self.from(analysis, at)?;
        let mut left = rest.strip_prefix('\\')?.trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == '@');
        while let Some((_, after)) = ['{', '[']
            .iter()
            .zip(['}', ']'])
            .find_map(|(&open, close)| crate::plugins::docs::markup::group(left.trim_start(), open, close))
        {
            left = after;
        }
        let call = &rest[..rest.len() - left.len()];
        let lines = call.matches('\n').count() as u32;
        let last = call.rsplit('\n').next().unwrap_or_default().chars().count() as u32;
        Some(Span { line: at.line + lines, col: last + if lines == 0 { at.col } else { 1 }, ..at })
    }
}

/// The environments the user's files begin, `document` aside, with their start and end.
pub fn environments(analysis: &Analysis) -> Vec<(Span, Span, String)> {
    closed_environments(analysis).into_iter().map(|(from, end)| (from, end.span, end.key.clone())).collect()
}

/// [`environments`], each as its start and the occurrence that ends it.
fn closed_environments(analysis: &Analysis) -> Vec<(Span, &crate::analysis::facts::Occurrence)> {
    let mut open: Vec<(&str, Span)> = Vec::new();
    let mut out = Vec::new();
    let mut written = written_by(analysis);
    for o in analysis.facts.occurrences.iter().filter(|o| analysis.project_file(o.span.file)) {
        match o.kind {
            OccKind::BeginEnvironment if o.key != "document" && written(&o.key, o.span) => {
                open.push((o.key.as_str(), o.span))
            }
            OccKind::EndEnvironment => {
                if let Some(k) = open.iter().rposition(|(name, _)| *name == o.key) {
                    out.push((open.remove(k).1, o));
                }
            }
            _ => {}
        }
    }
    out.sort_by_key(|(f, _)| (f.file, f.line, f.col));
    out
}

/// How a font sets a character after the text held for it.
#[derive(PartialEq)]
pub(crate) enum Set {
    /// Joined onto that text, which now shows `.0`; `.1` is the glyph a ligature set.
    Joins(String, Option<u32>),
    /// By itself, shown as `.0` where the font's mapping replaces it.
    Own(Option<String>),
}

/// Runs of characters and what a font's mapping replaces each with.
type Mapping = std::rc::Rc<HashMap<String, String>>;

/// The fonts' ligature programs: a TFM's, or a native font's TECkit mapping (`tex-text`).
pub(crate) struct Ligatures<'a> {
    analysis: &'a Analysis,
    fonts: crate::plugins::typeset::Fonts<'a>,
    maps: HashMap<String, Option<Mapping>>,
    mapped: HashMap<u16, Option<Mapping>>,
}

impl<'a> Ligatures<'a> {
    pub(crate) fn of(analysis: &'a Analysis) -> Self {
        let fonts = crate::plugins::typeset::Fonts::of(analysis);
        Ligatures { analysis, fonts, maps: Default::default(), mapped: Default::default() }
    }

    fn mapping(&mut self, font: u16) -> Option<Mapping> {
        let (analysis, maps) = (self.analysis, &mut self.maps);
        let read = |name: &String| {
            let base = crate::project::paths::dir_of(analysis.main_path());
            let path = crate::engine::tfm::locate(&base, &analysis.distribution.roots, name, "map")?;
            let pairs = crate::engine::native::mapping_pairs(&crate::util::read_to_string(path).ok()?)?;
            let spell = |s: Vec<u32>| s.into_iter().filter_map(char::from_u32).collect::<String>();
            Some(Mapping::new(pairs.into_iter().map(|(from, to)| (spell(from), spell(to))).collect()))
        };
        let of = || {
            let name = crate::engine::native::font_mapping(&analysis.fonts.get(&u32::from(font))?.name)?.to_string();
            maps.entry(name).or_insert_with_key(read).clone()
        };
        self.mapped.entry(font).or_insert_with(of).clone()
    }

    /// How `font` sets `c` after `held`: the characters TeX joined so far and the glyph they set.
    pub(crate) fn set(&mut self, font: u16, held: Option<(&str, u32)>, c: char) -> Set {
        // The mapping replaces the longest run it names; a run it only begins stays as it is.
        if let Some(map) = self.mapping(font) {
            let run = held.filter(|(run, _)| !run.is_empty()).map(|(run, _)| format!("{run}{c}"));
            return match run.filter(|run| map.keys().any(|k| k.starts_with(run))) {
                Some(run) => Set::Joins(map.get(&run).cloned().unwrap_or(run), None),
                None => Set::Own(map.get(&c.to_string()).cloned()),
            };
        }
        if let Some((run, left)) = held
            && let Some((metrics, size)) = self.fonts.metrics(font)
            && let Some(crate::engine::tfm::LigKern::Lig { op: 0, char }) = metrics.lig_kern(left, c as u32, size)
        {
            let shown = match format!("{run}{c}").as_str() {
                "--" => "–",
                "---" => "—",
                "``" => "“",
                "''" => "”",
                "!`" => "¡",
                "?`" => "¿",
                ",," => "„",
                "<<" => "«",
                ">>" => "»",
                s => s,
            }
            .to_string();
            return Set::Joins(shown, Some(char));
        }
        Set::Own(None)
    }
}

/// Each character as set: an `\unskip`ed space and a ligature's joined-in character (tex.web § 1035)
/// are empty, and the first shows the ligature in Unicode (`--` an en dash). At each ligature's
/// first character: what the font joined and the glyph set.
fn glyphs(analysis: &Analysis) -> (Vec<String>, Vec<Option<String>>) {
    let text = &analysis.facts.text;
    let mut ligatures = Ligatures::of(analysis);
    let glyphs = Glyphs::with(analysis, &mut ligatures.fonts);
    let shown = |c: char, spot: &crate::analysis::facts::Spot| glyphs.char(spot.font_state, c);
    let mut out: Vec<String> = text.chars.chars().zip(&text.at).map(|(c, spot)| public(shown(c, spot))).collect();
    for &(at, accent) in &text.accents {
        let Some(spot) = text.at.get(at as usize) else { continue };
        if let Some(accented) = glyphs.slots(spot.font_state).and_then(|s| s.accented(accent, &out[at as usize])) {
            out[at as usize] = accented;
        }
    }
    for at in text.taken() {
        out[at as usize].clear();
    }
    // the characters as typed: ligatures join slots, not what they show
    let mut seq: Vec<String> = text
        .chars
        .chars()
        .zip(&out)
        .map(|(c, shown)| if shown.is_empty() { String::new() } else { c.to_string() })
        .collect();
    let mut held: Option<(usize, u32)> = None;
    // the fonts an unknown current font may be: any that sets characters
    let any: Vec<u16> = analysis.fonts.keys().filter_map(|&f| u16::try_from(f).ok()).filter(|&f| f != 0).collect();
    for (i, (c, spot)) in text.chars.chars().zip(&text.at).enumerate() {
        let state = analysis.font_states.get(usize::from(spot.font_state)).map_or(0, |s| s.font);
        let joined = held.filter(|&(j, _)| {
            let prev = &text.at[j];
            prev.font_state == spot.font_state && prev.certain && spot.certain && !spot.broken
        });
        let held_run = joined.map(|(j, glyph)| (seq[j].as_str(), glyph));
        let mut set_in = |font: u16| ligatures.set(font, held_run, c);
        let set = match any.split_first() {
            Some((&first, rest)) if state == UNKNOWN_FONT => {
                let set = set_in(first);
                rest.iter().all(|&f| set_in(f) == set).then_some(set)
            }
            _ => Some(set_in(state)),
        };
        match set {
            Some(Set::Joins(shown, glyph)) => {
                let Some((j, _)) = joined else { continue };
                seq[j].push(c);
                out[j] = shown;
                out[i].clear();
                // a mapping goes on matching its run; a ligature goes on from the glyph it set
                if let Some(glyph) = glyph {
                    held = Some((j, glyph));
                }
            }
            Some(Set::Own(shown)) => {
                if let Some(to) = shown {
                    out[i] = to;
                }
                held = Some((i, c as u32));
            }
            // the fonts it may be set them differently: what shows is not known
            None => {
                if let Some((j, _)) = joined {
                    out[j] = UNKNOWN.to_string();
                }
                out[i] = UNKNOWN.to_string();
                held = None;
            }
        }
    }
    // each ligature: the characters the font joined and the glyph it set, at its first character
    let joined = seq.iter().zip(&out).map(|(s, o)| (s.chars().count() > 1).then(|| format!("{s}\u{1}{o}"))).collect();
    (out, joined)
}

/// Whether a font lays its slots out as its encoding says: it joins `--` into a dash (cmr: slot 123), with `{`, `|` and `\\`
/// a dash, a dash and a quote. cmtt has the characters themselves there (fntguide § 4.2). Without metrics the encoding
/// is all there is to go by.
fn sets_dashes(fonts: &mut crate::plugins::typeset::Fonts, font: u16) -> bool {
    use crate::engine::tfm::LigKern;
    let hyphen = u32::from('-');
    (fonts.metrics(font)).is_none_or(|(m, size)| matches!(m.lig_kern(hyphen, hyphen, size), Some(LigKern::Lig { .. })))
}

/// What each character set in each font state of the run shows: the slot its font's encoding gives it.
pub(crate) struct Glyphs<'a> {
    encodings: HashMap<String, Slots<'a>>,
    /// Per font state: its encoding, and whether its font lays the slots out as cmr does (it joins `--` into slot 123),
    /// so that a printable ASCII slot holds the symbol the encoding names, not the character itself (cmtt).
    states: Vec<(String, bool)>,
}

impl<'a> Glyphs<'a> {
    pub(crate) fn of(analysis: &'a Analysis) -> Self {
        Glyphs::with(analysis, &mut crate::plugins::typeset::Fonts::of(analysis))
    }

    fn with(analysis: &'a Analysis, fonts: &mut crate::plugins::typeset::Fonts) -> Self {
        let states =
            (analysis.font_states.iter()).map(|s| (s.encoding.to_string(), sets_dashes(fonts, s.font))).collect();
        Glyphs { encodings: encoding_slots(analysis), states }
    }

    fn slots(&self, state: u16) -> Option<&Slots<'a>> {
        self.encodings.get(&self.states.get(usize::from(state))?.0)
    }

    /// `base` under the accent in slot `accent` of the font state `state` ([`Slots::accented`]).
    pub(crate) fn accented(&self, state: u16, accent: u16, base: &str) -> Option<String> {
        self.slots(state)?.accented(accent, base)
    }

    /// What `c`, a slot of the font state `state`, shows. Glue is no slot, and slot 32 is `\u{2423}`
    /// ([`Machine::note_char`]): where the encoding names no symbol, OT1's stroke of `ł`.
    pub(crate) fn char(&self, state: u16, c: char) -> char {
        let joins = self.states.get(usize::from(state)).is_some_and(|s| s.1);
        match self.slots(state) {
            _ if c == ' ' => c,
            Some(slots) if joins || slots.symbolic() || c < ' ' || !c.is_ascii() => match c {
                '\u{2423}' => slots.symbol(32).unwrap_or(NOTE_OPEN),
                c => slots.decode(c),
            },
            _ => c,
        }
    }
}

/// What an 8-bit font encoding's slots stand for, read from the run's own declarations: `\DeclareTextSymbol` made
/// `\<enc>\<command>` a `\chardef` of the slot, `\DeclareTextAccent` an `\add@accent{slot}` macro, `\DeclareTextComposite`
/// `\<enc>\<accent>-<base>` a one-character macro, and `\DeclareUnicodeCharacter` (inputenc) `\u8:<bytes>` an
/// `\IeC{<command>}`, which says what Unicode character a command stands for, as TU's `\TU\<command>` does
/// ([`unicode_symbols`]). There is no second reading of the
/// `.def` files.
pub(crate) struct Slots<'a> {
    /// The command each slot is the symbol of.
    symbols: HashMap<u32, String>,
    /// The accent command whose accent a slot holds (`\"`).
    accents: HashMap<u32, String>,
    /// Slots of accent-and-base composites, and the character each stands for.
    composed: HashMap<u32, char>,
    /// The character an accent command makes of a base (`\"` and `u` make `ü`).
    unicode: std::rc::Rc<HashMap<(String, String), char>>,
    commands: std::rc::Rc<TextCommands<'a>>,
}

/// What character each text command stands for. [`unicode_symbols`] is a run of its own, so it is asked only for a
/// slot that holds a symbol.
struct TextCommands<'a> {
    analysis: &'a Analysis,
    /// What the run itself declared (inputenc).
    declared: HashMap<String, char>,
    all: std::cell::OnceCell<HashMap<String, char>>,
    /// The command each character is the symbol of (`ı` is `\i`), for a composite over a command's base.
    names: std::cell::OnceCell<HashMap<char, String>>,
}

impl TextCommands<'_> {
    /// TU's own first: inputenc maps both `~` and U+02DC to `\textasciitilde`, TU's slot of it is `~`.
    fn all(&self) -> &HashMap<String, char> {
        self.all.get_or_init(|| {
            let mut all = (*unicode_symbols(self.analysis)).clone();
            self.declared.iter().for_each(|(command, &c)| _ = all.entry(command.clone()).or_insert(c));
            all
        })
    }

    fn name(&self, c: char) -> Option<&String> {
        self.names.get_or_init(|| self.all().iter().map(|(command, c)| (*c, command.clone())).collect()).get(&c)
    }
}

impl Slots<'_> {
    /// The symbol in `slot`: unknown where the run does not say what its command stands for.
    fn symbol(&self, slot: u32) -> Option<char> {
        let command = self.symbols.get(&slot)?;
        Some(self.commands.all().get(command).copied().unwrap_or(UNKNOWN))
    }

    /// What slot `c` of this encoding sets: its symbol, else the slot itself where it is ASCII, else unknown
    /// (`U+FFFD`), never the Latin-1 character of the same number. Past 255 there is no slot: it is pTeX's kanji.
    pub(crate) fn decode(&self, c: char) -> char {
        match self.symbol(c as u32).or_else(|| self.composed.get(&(c as u32)).copied()) {
            Some(shown) => shown,
            None if c.is_ascii() || u32::from(c) > 0xFF => c,
            None => UNKNOWN,
        }
    }

    /// Whether the encoding sets symbols at the slots of ASCII letters or digits (OMS: `\{` is slot 102), so that
    /// no font of it holds the characters themselves, as cmtt does of a text encoding.
    fn symbolic(&self) -> bool {
        self.symbols.keys().any(|&slot| char::from_u32(slot).is_some_and(|c| c.is_ascii_alphanumeric()))
    }

    /// `base` under the accent in slot `accent`: the composed character, else the two in a row.
    pub(crate) fn accented(&self, accent: u16, base: &str) -> Option<String> {
        let command = self.accents.get(&u32::from(accent))?;
        let spelled = base.chars().next().and_then(|c| self.commands.name(c)).map(|c| format!("\\{c}"));
        let key = |base: String| self.unicode.get(&(command.clone(), base));
        Some(key(base.to_string()).or_else(|| key(spelled?))?.to_string())
    }
}

/// A slot whose character the run does not determine.
const UNKNOWN: char = '\u{FFFD}';

/// Per font encoding of the run (`OMS`), what its slots stand for. `\{` sets slot 102 of an OMS font, which is `{`, not `f`.
pub(crate) fn encoding_slots(analysis: &Analysis) -> HashMap<String, Slots<'_>> {
    use crate::engine::tex::{Meaning, Sym, Tok};
    let mut out = HashMap::default();
    let encodings: std::collections::BTreeSet<&str> =
        analysis.font_states.iter().map(|s| &*s.encoding).filter(|e| !e.is_empty() && *e != "TU").collect();
    if encodings.is_empty() {
        return out;
    }
    let names = analysis.interner.names();
    let name = |s: Sym| analysis.interner.name(s);
    let body = |i: usize| match analysis.env.meaning(Sym(i as u32)) {
        Meaning::Macro(m) => Some(m),
        _ => None,
    };
    // `\u8:<bytes>`: the character, and the command or accent and base its `\IeC` makes it of
    let mut unicode: HashMap<(String, String), char> = HashMap::default();
    let mut declared: HashMap<String, char> = HashMap::default();
    for (i, n) in names.iter().enumerate().filter(|(_, n)| n.starts_with("u8:")) {
        let bytes: Vec<u8> = n[3..].chars().filter_map(|c| u8::try_from(u32::from(c)).ok()).collect();
        let Some(c) = std::str::from_utf8(&bytes).ok().and_then(|s| s.chars().next()) else { continue };
        let Some(m) = body(i) else { continue };
        let mut parts: Vec<String> = Vec::new();
        // `\@tabacckludge'` is how the kernel spells `\'` where tabbing may redefine it
        let mut kludge = false;
        for t in m.replacement_text.iter() {
            match t.tok {
                Tok::Cs(s) if name(s) == "IeC" => {}
                Tok::Cs(s) if name(s) == "@tabacckludge" => kludge = true,
                Tok::Chr(c, _) if std::mem::take(&mut kludge) => parts.push(format!("\\{c}")),
                Tok::Cs(s) => parts.push(format!("\\{}", name(s))),
                Tok::Chr('{' | '}', _) => {}
                Tok::Chr(c, _) => parts.push(c.to_string()),
                Tok::Param(_) => parts.clear(),
            }
        }
        let control = |p: &str| p.strip_prefix('\\').map(str::to_string);
        match &parts[..] {
            [command] => _ = control(command).map(|command| declared.entry(command).or_insert(c)),
            [accent, base] => _ = control(accent).map(|accent| unicode.insert((accent, base.clone()), c)),
            _ => {}
        }
    }
    let (all, names_of) = Default::default();
    let commands = std::rc::Rc::new(TextCommands { analysis, declared, all, names: names_of });
    let unicode = std::rc::Rc::new(unicode);
    for encoding in encodings {
        let (prefix, composite) = (format!("{encoding}\\"), format!("\\{encoding}\\"));
        let (mut symbols, mut accents, mut composed): (HashMap<u32, String>, HashMap<u32, String>, HashMap<u32, char>) =
            Default::default();
        for (i, n) in names.iter().enumerate() {
            if let Some(command) = n.strip_prefix(&prefix) {
                match analysis.env.meaning(Sym(i as u32)) {
                    Meaning::Register(kind, slot) if kind.is_constant() => {
                        symbols.insert(u32::from(slot), command.to_string());
                    }
                    // `\add@accent{<slot>}` after the composite lookup
                    Meaning::Macro(m) => {
                        let toks: Vec<_> = m.replacement_text.iter().map(|t| t.tok).collect();
                        let at = toks.iter().position(|t| matches!(t, Tok::Cs(s) if name(*s) == "add@accent"));
                        let digits: String = (at.map(|a| &toks[a + 1..]).unwrap_or_default().iter())
                            .skip(1)
                            .map_while(|t| match t {
                                Tok::Chr(d, _) if d.is_ascii_digit() => Some(*d),
                                _ => None,
                            })
                            .collect();
                        if let Ok(slot) = digits.parse() {
                            accents.insert(slot, command.to_string());
                        }
                    }
                    _ => {}
                }
            } else if let Some((accent, base)) = n.strip_prefix(&composite).and_then(|r| r.split_once('-')) {
                // a one-character macro: the composite's slot
                let base = base.to_string();
                let letter =
                    body(i).and_then(|m| match m.replacement_text.iter().map(|t| t.tok).collect::<Vec<_>>()[..] {
                        [Tok::Chr(slot, _)] => Some(slot),
                        _ => None,
                    });
                if let (Some(slot), Some(&c)) = (letter, unicode.get(&(accent.to_string(), base))) {
                    composed.insert(slot as u32, c);
                }
            }
        }
        out.insert(
            encoding.to_string(),
            Slots { symbols, accents, composed, unicode: unicode.clone(), commands: commands.clone() },
        );
    }
    out
}

/// The character each text command stands for, from the TU encoding, whose slots are Unicode code points. LaTeX's own
/// `tuenc.def` declares it, read once under the document's own kernel: its test for XeTeX is told yes, and each slot is
/// kept as written, as pdfTeX's `\chardef` ends at 255. A XeTeX kernel for it is a second one, which the browser lacks.
fn unicode_symbols(analysis: &Analysis) -> std::sync::Arc<HashMap<String, char>> {
    use crate::engine::tex::{Meaning, Sym, Tok};
    let mut settings = crate::caches::document::probing(&analysis.settings);
    // what the file declares, never the machine's load: steps bound it, the clock would cut a cold kernel build short
    settings.limits.seconds = 0;
    let text = concat!(
        "\\documentclass{article}\\expandafter\\def\\csname XeTeXrevision\\endcsname{}",
        "\\def\\DeclareTextSymbol#1#2#3{\\expandafter\\def\\csname#2\\string#1\\endcsname{#3}}",
        "\\makeatletter\\input{tuenc.def}\\stop\n"
    );
    let run = || crate::analyze(text, None, &settings);
    crate::caches::document::once(text, &analysis.distribution.roots, &settings, run, |run| {
        let names = run.interner.names();
        let symbols = names.iter().enumerate().filter_map(|(i, n)| {
            let command = n.strip_prefix("TU\\").filter(|n| n.chars().all(char::is_alphabetic))?;
            let Meaning::Macro(m) = run.env.meaning(Sym(i as u32)) else { return None };
            // a symbol's `"0024`, or a command's first: `\remove@tlig{"0027}`, `\iffontchar\font"2217 …`. An accent
            // has an argument, and its slot is no character of its own.
            let toks = m.replacement_text.iter().map(|t| t.tok);
            if toks.clone().any(|t| matches!(t, Tok::Param(_))) {
                return None;
            }
            let hex = toks.skip_while(|t| !matches!(t, Tok::Chr('"', _))).skip(1).map_while(|t| match t {
                Tok::Chr(d, _) if d.is_ascii_hexdigit() => Some(d),
                _ => None,
            });
            let c = char::from_u32(u32::from_str_radix(&hex.collect::<String>(), 16).ok()?)?;
            Some((command.to_string(), c))
        });
        (std::sync::Arc::new(symbols.collect()), !run.stopped())
    })
}

/// A character as typeset text: satex's private-use sentinels vanish.
pub(crate) fn public(c: char) -> String {
    match c {
        '\u{10FD00}'..='\u{10FFFF}' | '\u{E000}'..='\u{F8FF}' => String::new(),
        _ => c.to_string(),
    }
}

fn strip_private(s: &str) -> String {
    s.chars().map(public).collect()
}

/// `s` in at most 61 columns.
fn clip(s: &str) -> String {
    crate::util::elide(s, 61)
}

const NOTE: (char, char) = (NOTE_OPEN, NOTE_CLOSE);
const NOTE_OPEN: char = '\u{E000}';
const NOTE_CLOSE: char = '\u{E001}';

/// Where a key [`typeset`] lists stands in the text, removed by [`paragraph`].
const KEY: char = '\u{E002}';

/// The kind of a [`KEY`] before an undecided conditional's `{`: the node where its paths parted.
const CHOICE: &str = "choice";

/// The kind of a [`KEY`] that marks a font change, not a key.
const FONT: &str = "font";

/// The kind of a [`KEY`] that marks where the text moves on to another source line: the number.
const LINE: &str = "line";

/// The kind of a [`KEY`] before a character that does not follow the last one in the source:
/// its file, `\u{1}`, line and column. The characters after it count on from that column,
/// or with `:0` after the column (a piece of several characters) all stand there.
const SITE: &str = "site";

/// The kind of a [`KEY`] before a character read elsewhere than where it was set: file, `\u{1}`,
/// line and column, `\u{1}` and the file's [`source_kind`], then `\u{1}`, macro and `\u{1}`, its
/// definition's line when read from a definition's replacement text, and `\u{1}g` when expanding a
/// control sequence there made it (`\number`, `\the`); empty where the characters are read where
/// they are set again.
const ORIGIN: &str = "origin";

/// The kind of a [`KEY`] where the math mode changes: `inline`, `display`, `math` (either), or
/// empty where the text leaves math.
const MATH_MODE: &str = "math";

/// What wrote `file`: `document` (the project), `build` (a file the run wrote and reads back: `.toc`, `.aux`),
/// `class`, `package` or `kernel` (the format's files).
fn source_kind(analysis: &Analysis, file: FileId) -> &'static str {
    if analysis.project_file(file) {
        return "document";
    }
    let name = analysis.file_name(file);
    if analysis.build_file(Path::new(name)) {
        return "build";
    }
    if format_file(name) {
        return "kernel";
    }
    // a class's option file is the class's: walk out to the load that read it
    let reader = |&at: &FileId| analysis.facts.loads.iter().find(|l| l.file == Some(at)).map(|l| l.span.file);
    let mut kinds = std::iter::successors(Some(file), reader)
        .take(analysis.files.len())
        .filter_map(|f| analysis.files.get(usize::from(f)).map(|f| f.kind));
    match kinds.find(|k| matches!(k, LoadKind::Class | LoadKind::Package)) {
        Some(LoadKind::Class) => "class",
        _ => "package",
    }
}

/// Whether the file at `name` is one of the format's.
pub fn format_file(name: &str) -> bool {
    let base = Path::new(name).file_name().map_or(name.into(), |f| f.to_string_lossy());
    base.ends_with(".ltx") || (base.starts_with("lt") && name.contains("/base/")) || base.starts_with("expl3")
}

/// The marks waiting for their [`KEY`] in a paragraph's text: kind and value.
type Keys<'a> = std::collections::VecDeque<(&'a str, std::borrow::Cow<'a, str>)>;

/// Where a stream of set characters (a paragraph's, a footnote's) stands in the sources: the
/// [`LINE`], [`SITE`] and [`ORIGIN`] marks it still owes, each only where the last one stops.
#[derive(Default)]
struct Places {
    /// The source line the text stands on now.
    on_line: Option<(FileId, u32)>,
    /// The site of the last character set: the next one marks its own unless it follows.
    last_site: Option<Span>,
    /// The last site mark stands for every character up to the next mark (`same`), not for a run of columns.
    stays: bool,
    /// The same for where the last character was read.
    last_origin: Option<Span>,
    /// The math mode of the last character: [`MATH_MODE`]'s value.
    last_math: &'static str,
}

/// Each replacement-text token written in its definition's own file: the macro, its line and
/// whether the token is a control sequence (a character read there was made by expanding it:
/// `\number`, `\the`). A token from elsewhere (`\title`'s argument kept in `\@title`) is no text
/// of the macro's. Indexed per file on the first lookup there: a typeset view looks up only the
/// few files its characters were read in, not every package's definitions.
/// A file's macro texts by the span they were made at: name, parameter count, long.
type FileBodies = HashMap<Span, (Sym, u32, bool)>;

struct Bodies<'a> {
    analysis: &'a Analysis,
    /// The definitions with a macro text, by the file they were made in.
    by_file: std::cell::OnceCell<HashMap<FileId, Vec<usize>>>,
    files: std::cell::RefCell<HashMap<FileId, FileBodies>>,
}

impl<'a> Bodies<'a> {
    fn new(analysis: &'a Analysis) -> Self {
        Bodies { analysis, by_file: Default::default(), files: Default::default() }
    }

    fn get(&self, at: Span) -> Option<(Sym, u32, bool)> {
        let defs = &self.analysis.facts.defs;
        let mut files = self.files.borrow_mut();
        let file = files.entry(at.file).or_insert_with(|| {
            let by_file = self.by_file.get_or_init(|| {
                let mut by: HashMap<FileId, Vec<usize>> = HashMap::default();
                for (i, d) in defs.iter().enumerate().filter(|(_, d)| d.mac.is_some()) {
                    by.entry(d.span.file).or_default().push(i);
                }
                by
            });
            // in definition order, so a later definition's token wins as in one map of all
            let own = by_file.get(&at.file).into_iter().flatten().map(|&i| &defs[i]);
            own.filter_map(|d| Some((d, d.mac.as_ref()?)))
                .flat_map(|(d, m)| {
                    let own = m.replacement_text.iter().filter(move |t| t.span.file == d.span.file);
                    own.map(move |t| (t.span, (d.name, d.span.line, t.cs().is_some())))
                })
                .collect()
        });
        file.get(&at).copied()
    }
}

impl Places {
    /// Marks `piece` (no blank), set at `site` and read at `read`: its line, its site and, read in
    /// the user's files elsewhere than set (`\title`'s argument by `\maketitle`), where it was read.
    #[allow(clippy::too_many_arguments)]
    fn mark<'a>(
        &mut self,
        analysis: &Analysis,
        documents: &mut HashMap<FileId, &'static str>,
        bodies: &Bodies,
        site: Span,
        spot: &crate::analysis::facts::Spot,
        piece: &str,
        line: &mut String,
        keys: &mut Keys<'a>,
    ) {
        use crate::engine::mode::Modes;
        let read = spot.span;
        // a macro's argument read on its line (`\textbf{word}`): set where reading stood after
        // it, its letters stand at their own columns. A macro's own text keeps its call's site.
        let site = match unmarked(piece).chars().count() == 1
            && (read.file, read.line) == (site.file, site.line)
            && read.col < site.col
            && bodies.get(read).is_none()
        {
            true => Span { col: read.col + 1, ..read },
            false => site,
        };
        let math = match spot.modes {
            m if !m.meets(Modes::ANY_MATH) => "",
            m if m.within(Modes::DISPLAY_MATH) => "display",
            m if m.within(Modes::MATH) => "inline",
            _ => "math",
        };
        if math != self.last_math {
            line.push(KEY);
            keys.push_back((MATH_MODE, math.into()));
            self.last_math = math;
        }
        let here = (site.file, site.line);
        if self.on_line.is_some_and(|at| at != here) {
            line.push(KEY);
            keys.push_back((LINE, site.line.to_string().into()));
        }
        self.on_line = Some(here);
        // a piece of several characters (a note, a math atom) shares its site, and so do the
        // characters a macro's use set one after the other: one mark for all of them
        let single = unmarked(piece).chars().count() == 1;
        let last = self.last_site.filter(|_| single);
        let follows =
            !self.stays && last.is_some_and(|l| (l.file, l.line, l.col + 1) == (site.file, site.line, site.col));
        let stays = last == Some(site);
        if !(follows || stays && self.stays) {
            line.push(KEY);
            let file = analysis.file_name(site.file);
            let step = if single && !stays { "" } else { ":0" };
            // the site is where reading stood after the character: one column back is its own
            // (a macro's text: the last letter of its name)
            let col = site.col.saturating_sub(1).max(1);
            keys.push_back((SITE, format!("{file}\u{1}{}:{col}{step}", site.line).into()));
            self.stays = stays;
        }
        self.last_site = single.then_some(site);
        // a character read elsewhere than where it was set (the user's files or library code): where
        // it was read, as long as the next ones follow on
        // (a build file's text is never written where it is set: a contents line is the heading's)
        let own = single.then_some(read).filter(|o| {
            o.line > 0
                && ((o.file, o.line) != (site.file, site.line)
                    || analysis.build_file(Path::new(analysis.file_name(o.file))))
        });
        let follows = match (own, self.last_origin) {
            (Some(o), Some(l)) => (l.file, l.line, l.col + 1) == (o.file, o.line, o.col),
            (None, None) => true,
            _ => false,
        };
        if !follows {
            line.push(KEY);
            let at = own.map(|o| {
                let kind = *documents.entry(o.file).or_insert_with(|| source_kind(analysis, o.file));
                let def = bodies.get(o).map_or(String::new(), |(name, line, made)| {
                    format!("\u{1}{}\u{1}{line}{}", analysis.interner.cs(name), if made { "\u{1}g" } else { "" })
                });
                format!("{}\u{1}{}:{}\u{1}{kind}{def}", analysis.file_name(o.file), o.line, o.col)
            });
            keys.push_back((ORIGIN, at.unwrap_or_default().into()));
        }
        self.last_origin = own;
    }
}

/// The kind of a [`KEY`] that marks an alignment's part, not a key.
const ALIGN: &str = "align";

/// The kind of a [`KEY`] before a ligature: what the font joined, `\u{1}`, the glyph set.
const LIG: &str = "lig";

/// [`crate::plugins::typeset::fontat::font_styles`], each with `\u{1}` and its CSS color when it has one.
pub(crate) fn font_styles(analysis: &Analysis) -> Vec<String> {
    let styles = crate::plugins::typeset::fontat::font_styles(analysis);
    (styles.into_iter().zip(&analysis.font_states))
        .map(|(style, s)| match css_color(&s.color) {
            Some(color) => format!("{style}\u{1}{color}"),
            None => style,
        })
        .collect()
}

/// The color a driver's `\current@color` sets as CSS `#rrggbb`. `None` for black or no color.
fn css_color(spec: &str) -> Option<String> {
    crate::util::color::driver_rgb(spec).filter(|c| *c != [0.0; 3]).map(crate::util::color::hex)
}

fn c_is_space(c: &str) -> bool {
    c == " "
}

/// The kind of a note that marks math: the class of the atom set next, `i` for
/// an italic letter, then an empty note closes it.
const MATH: char = '\u{6}';
/// How a math note begins.
pub(crate) const MATH_NOTE: &str = "\u{E000}\u{6}";

/// The slot of the symbol family (OMS, family 2) a math code names, as the character it draws.
/// Math classes of an atom (tex.web § 1151).
const LARGE: u16 = 1;
const BINARY: u16 = 2;
const RELATION: u16 = 3;
const OPENING: u16 = 4;
const CLOSING: u16 = 5;
const PUNCTUATION: u16 = 6;
/// The class of a math code that takes its family from `\fam` (tex.web § 1151) acts as ordinary.
const VARIABLE: u16 = 7;

/// How each character set in math stands in its formula: the class of its atom and the glyph its
/// math code draws, when that is not the character. A binary operator at the start of a formula
/// or after another operator (a large one too), relation, opening or punctuation, or before a relation, closing or
/// punctuation, is ordinary (tex.web § 728). A letter of the math italic family is tagged `i`.
pub(crate) fn math_atoms(
    text: &crate::analysis::facts::Text,
    symbols: &std::collections::BTreeMap<u32, char>,
    within: std::ops::Range<usize>,
) -> HashMap<usize, (char, Option<char>)> {
    let mut out = HashMap::default();
    let mut formulas: Vec<Vec<(usize, u16)>> = Vec::new();
    // the characters `within`, from its start
    let chars: Vec<char> = text.chars.chars().skip(within.start).take(within.len()).collect();
    let from = text.math.partition_point(|m| (m.0 as usize) < within.start);
    let to = text.math.partition_point(|m| (m.0 as usize) < within.end);
    for &(at, code) in &text.math[from..to] {
        let at = at as usize;
        match formulas.last_mut() {
            Some(f) if f.last().is_some_and(|&(p, _)| p + 1 == at) => f.push((at, code)),
            _ => formulas.push(vec![(at, code)]),
        }
    }
    for formula in formulas {
        // math ignores spaces (tex.web § 1045): they are no atoms
        let formula: Vec<(usize, u16)> =
            formula.into_iter().filter(|&(at, _)| chars[at - within.start] != ' ').collect();
        let classes: Vec<u16> = formula.iter().map(|&(_, c)| (c >> 12).min(VARIABLE)).collect();
        let mut before: Option<u16> = None;
        for (k, &(at, code)) in formula.iter().enumerate() {
            let mut class = if classes[k] == VARIABLE { 0 } else { classes[k] };
            let starts = before.is_none_or(|b| matches!(b, LARGE | BINARY | RELATION | OPENING | PUNCTUATION));
            let ends = classes.get(k + 1).is_none_or(|n| matches!(*n, RELATION | CLOSING | PUNCTUATION));
            if class == BINARY && (starts || ends) {
                class = 0;
            }
            before = Some(class);
            let family = (code >> 8) & 0xf;
            let glyph = symbols.get(&u32::from(code & 0xfff)).copied();
            let tag = if class == 0 && family == 1 { 'i' } else { char::from(b'0' + class as u8) };
            out.insert(at, (tag, glyph));
        }
    }
    out
}

/// The name of each alignment mark, a script set as a limit above (`over`) or below (`under`) its
/// operator: an operator atom in display math or after `\limits`, not after `\nolimits`, and not
/// itself in a script (tex.web §§ 749, 1159). Its nucleus is tagged `L`. `\limits` marks are empty.
pub(crate) fn script_marks(
    text: &crate::analysis::facts::Text,
    math: &mut HashMap<usize, (char, Option<char>)>,
) -> Vec<String> {
    use crate::analysis::facts::Align;
    let chars: Vec<char> = text.chars.chars().collect();
    let mut switch = None::<(u32, bool)>;
    // the nucleus of each script open now; the last closed one's end and nucleus
    let mut open: Vec<Option<usize>> = Vec::new();
    let mut last: Option<(u32, Option<usize>)> = None;
    let mut out = Vec::new();
    for &(at, mark) in &text.align {
        out.push(match mark {
            Align::Limits(on) => {
                switch = Some((at, on));
                String::new()
            }
            Align::Script(sup) => {
                // a script right after another one's end shares its nucleus (`_{i=1}^{N}`)
                let nucleus = match last.take() {
                    Some((end, j)) if end == at => j,
                    _ => (0..at as usize).rev().find(|&j| chars[j] != ' '),
                };
                let op = nucleus.filter(|j| math.get(j).is_some_and(|m| matches!(m.0, '1' | 'L')));
                let limit = op.is_some_and(|j| match switch.filter(|s| s.0 as usize > j) {
                    Some((_, on)) => on,
                    None => open.is_empty() && text.at[j].modes.within(crate::engine::mode::Modes::DISPLAY_MATH),
                });
                if let Some(j) = op.filter(|_| limit) {
                    math.entry(j).and_modify(|m| m.0 = 'L');
                }
                open.push(nucleus);
                match (limit, sup) {
                    (true, true) => "over".into(),
                    (true, false) => "under".into(),
                    _ => mark.name(),
                }
            }
            Align::ScriptEnd => {
                last = open.pop().map(|j| (at, j));
                mark.name()
            }
            _ => mark.name(),
        });
    }
    out
}

/// `s` as satex's own notation, not a typeset character.
fn note(s: &str) -> String {
    format!("{}{s}{}", NOTE.0, NOTE.1)
}

/// A paragraph wholly in never-placed boxes (a float the run could not follow) is held:
/// its text without box notes. Text boxed among placed text stays boxed.
fn held(line: &str) -> Option<String> {
    let (open, close) = (note("⟦"), note("⟧"));
    let visible = |s: &str| unmarked(s).chars().any(|c| c != KEY && !c.is_whitespace());
    let mut outside = String::new();
    for (k, part) in line.split(open.as_str()).enumerate() {
        outside.push_str(if k == 0 { part } else { part.split_once(close.as_str()).map_or("", |(_, rest)| rest) });
    }
    let bare = line.replace(open.as_str(), "").replace(close.as_str(), "");
    (bare != line && !visible(&outside) && visible(&bare)).then_some(bare)
}

fn unmarked(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // a math note holds no text of its own
            NOTE_OPEN if chars.peek() == Some(&MATH) => chars.by_ref().take_while(|&c| c != NOTE_CLOSE).for_each(drop),
            NOTE_OPEN | NOTE_CLOSE => {}
            c => out.push(c),
        }
    }
    out
}

/// A paragraph record: `detail` is plain, `marked` wraps the notation in
/// private-use characters, `causes` says why each choice or unknown is there.
/// A paragraph's start as the run set it: its alignment, `\parskip` above it, `\parindent`
/// and the indent it got (`indented`: `false` after `\noindent` or a heading, unset when not known).
fn par_start(text: &crate::analysis::facts::Text, (began, end): (u32, u32), record: &mut Record) {
    let pt = |v: i64| v as f64 / f64::from(1 << 16);
    if let Ok(k) = text.shapes.binary_search_by_key(&began, |s| s.0) {
        let shape = text.shapes[k].1;
        record.insert("just".into(), json!(shape.just()));
        // the lines as broken (§ 815: the parameters at the paragraph's end), else as they would be here
        let broken = text.breaks[..text.breaks.partition_point(|b| b.0 <= end)].last().filter(|b| b.0 > began);
        let (width, skips, passes) = broken.map_or((shape.width, shape.skips, shape.passes), |(_, p)| {
            (Some(p.width), [p.left, p.right, p.fill].map(Some), Some([p.pretolerance, p.tolerance, p.emergency]))
        });
        if let (Some(width), [Some(left), Some(right), Some(fill)]) = (width, skips) {
            let glue = |g: crate::engine::value::Glue| {
                json!([pt(g.width), pt(g.stretch.amount), g.stretch.order, pt(g.shrink.amount), g.shrink.order])
            };
            let mut lines = json!({ "broken": broken.is_some(), "width": pt(width), "left": glue(left), "right": glue(right), "fill": glue(fill) });
            // `\pretolerance`, `\tolerance`, `\emergencystretch`, where all are known
            if let Some([pre, tolerance, emergency]) = passes {
                lines["passes"] = json!([pre, tolerance, pt(emergency)]);
            }
            record.insert("shape".into(), lines);
        }
    }
    if let Ok(k) = text.skips.binary_search_by_key(&began, |s| s.0) {
        record.insert("skip".into(), json!(pt(text.skips[k].1)));
    }
    if let Ok(k) = text.indents.binary_search_by_key(&began, |s| s.0) {
        let i = text.indents[k].1;
        if let Some(p) = i.parindent {
            record.insert("parindent".into(), json!(pt(p)));
        }
        if let Some(w) = i.lead.known() {
            record.insert("indent".into(), json!(pt(w)));
        }
        if let Some(w) = i.margin.known().filter(|&w| w != 0) {
            record.insert("margin".into(), json!(pt(w)));
        }
        if i.lead.lo > 0 || i.lead.known() == Some(0) {
            record.insert("indented".into(), json!(i.lead.lo > 0));
        }
    }
}

/// A body its environment collected and read again (beamer's frame) is set at the `\end`: a row there whose text was
/// written between the two stands where it was written.
fn stand_in_body(record: &mut Record, (from, to): (u32, u32)) {
    if record.get("line").and_then(Json::as_u64) != Some(to.into()) {
        return;
    }
    let written = record.get("origins").and_then(|o| o.get(0)).filter(|o| {
        o["source"] == "document"
            && o.get("path").is_none()
            && o["line"].as_u64().is_some_and(|l| l >= from.into() && l < to.into())
    });
    if let Some((line, col)) = written.map(|o| (o["line"].clone(), o["col"].clone())) {
        record.insert("line".into(), line);
        record.insert("col".into(), col);
    }
}

fn paragraph(analysis: &Analysis, at: Span, marked: &str, causes: Vec<Cause>, keys: &mut Keys<'_>) -> Record {
    // marks (keys, an alignment's or a box's end) at the ends hold no space before or after them
    let ends = |chars: &mut dyn Iterator<Item = char>| {
        chars.take_while(|&c| c == KEY || c.is_whitespace()).filter(|&c| c == KEY).count()
    };
    let core = marked.trim_matches(|c: char| c == KEY || c.is_whitespace());
    let (head, tail) = (ends(&mut marked.chars()), if core.is_empty() { 0 } else { ends(&mut marked.chars().rev()) });
    let marked = tidy(&format!("{}{core}{}", KEY.to_string().repeat(head), KEY.to_string().repeat(tail)));
    let (mut placed, mut fonts, mut aligned, mut ligatures, mut lines, mut sites, mut offset) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), 0);
    let (mut origins, mut modes) = (Vec::new(), Vec::new());
    let at_file = at.file;
    for c in unmarked(&marked).chars() {
        if c != KEY {
            offset += 1;
        } else if let Some((kind, key)) = keys.pop_front() {
            if kind == FONT {
                let (style, color) = key.split_once('\u{1}').unwrap_or((&key, ""));
                let mut font = json!({ "style": style, "at": offset });
                if !color.is_empty() {
                    font["color"] = json!(color);
                }
                fonts.push(font);
            } else if kind == SITE {
                let (file, at) = key.split_once('\u{1}').unwrap_or_default();
                let mut parts = at.split(':').map(|n| n.parse::<u32>().unwrap_or(0));
                let (line, col) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
                let mut site = json!({ "line": line, "col": col, "at": offset });
                if parts.next() == Some(0) {
                    site["same"] = json!(true);
                }
                if file != analysis.file_name(at_file) {
                    site["path"] = json!(file);
                }
                sites.push(site);
            } else if kind == ORIGIN {
                let mut origin = json!({ "at": offset });
                let mut parts = key.split('\u{1}');
                if let (Some(file), Some(at)) = (parts.next(), parts.next()) {
                    let (line, col) = at.split_once(':').unwrap_or_default();
                    origin["line"] = json!(line.parse::<u32>().unwrap_or(0));
                    origin["col"] = json!(col.parse::<u32>().unwrap_or(0));
                    if file != analysis.file_name(at_file) {
                        origin["path"] = json!(file);
                    }
                    origin["source"] = json!(parts.next().unwrap_or("document"));
                    // read from a macro's replacement text: that macro and the line it is defined on
                    if let (Some(name), Some(line)) = (parts.next(), parts.next()) {
                        origin["def"] = json!(name);
                        origin["def_line"] = json!(line.parse::<u32>().unwrap_or(0));
                    }
                    if parts.next() == Some("g") {
                        origin["generated"] = json!(true);
                    }
                }
                origins.push(origin);
            } else if kind == MATH_MODE {
                modes.push(json!({ "mode": key, "at": offset }));
            } else if kind == LINE {
                lines.push(json!({ "line": key.parse::<u32>().unwrap_or(0), "at": offset }));
            } else if kind == ALIGN {
                aligned.push(json!({ "mark": key, "at": offset }));
            } else if kind == LIG {
                let (from, to) = key.split_once('\u{1}').unwrap_or((&key, &key));
                ligatures.push(json!({ "from": from, "to": to, "at": offset }));
            } else {
                let role = OccKind::named(kind).and_then(OccKind::role);
                placed.push(json!({ "kind": kind, "key": key, "role": role, "at": offset }));
            }
        }
    }
    let marked: String = marked.chars().filter(|&c| c != KEY).collect();
    let mut record = place(analysis, at);
    put_nonempty(&mut record, "keys", placed);
    put_nonempty(&mut record, "lines", lines);
    put_nonempty(&mut record, "sites", sites);
    put_nonempty(&mut record, "origins", origins);
    put_nonempty(&mut record, "math", modes);
    if fonts.iter().any(|f| f["style"] != "" || f.get("color").is_some()) {
        record.insert("fonts".into(), json!(fonts));
    }
    put_nonempty(&mut record, "align", aligned);
    put_nonempty(&mut record, "ligatures", ligatures);
    record.insert("kind".into(), json!("paragraph"));
    record.insert("detail".into(), json!(unmarked(&marked)));
    record.insert("marked".into(), json!(marked));
    let mut seen: Vec<(String, u32)> = Vec::new();
    let mut why = Vec::new();
    for cause in causes {
        let (mut switch, mut cycle) = (None, None);
        let (mark, line, test, reads, parted) = match cause {
            Cause::Choice(on, set, arms) => {
                let mark = format!("{{{}}}", arms.join("|"));
                switch = Some((on, arms));
                let vertex = analysis.graph.vertices.get(on.index());
                let site = vertex.map(|v| v.span).unwrap_or_default();
                let (test, reads) = test_text(analysis, site);
                // A test in library code is named by what it tested, at the user's line that led there.
                match analysis.project_file(site.file) && !test.is_empty() {
                    true => (mark, site.line, test, reads, String::new()),
                    false => {
                        // a name the run made up (an unknown value's) says less than its place
                        let name = vertex.map(|v| analysis.interner.name(v.name)).unwrap_or_default();
                        let named = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphabetic() || c == '@');
                        let file = analysis.file_name(site.file);
                        let file = Path::new(file).file_name().map_or(file.into(), |f| f.to_string_lossy());
                        let parted = if named { format!("`\\{name}`") } else { format!("{file}:{}", site.line) };
                        (mark, set.line, String::new(), Vec::new(), parted)
                    }
                }
            }
            Cause::Unknown(site, shown) => {
                // a value the build's runs take in turn ([`crate::queries::xref::unsettled`])
                let turn = crate::queries::xref::unsettled(analysis)
                    .into_iter()
                    .find(|u| (u.span.file, u.span.line) == (site.file, site.line));
                if let Some(u) = turn {
                    cycle = Some(u.message());
                }
                (shown, site.line, String::new(), Vec::new(), String::new())
            }
        };
        if !seen.contains(&(mark.clone(), line)) {
            seen.push((mark.clone(), line));
            let mut cause = json!({"mark": clip(&strip_private(&mark)), "line": line, "test": clip(&strip_private(&test)), "reads": reads});
            if !parted.is_empty() {
                cause["parted"] = json!(strip_private(&parted));
            }
            if let Some(cycle) = cycle {
                cause["cycle"] = json!(cycle);
            }
            if let Some((on, arms)) = switch {
                cause["on"] = json!(on.to_string());
                cause["arms"] = json!(arms.iter().map(|a| clip(&strip_private(a))).collect::<Vec<_>>());
            }
            why.push(cause);
        }
    }
    put_nonempty(&mut record, "causes", why);
    record
}

/// The source of the undecided test of the conditional at `site`, and the
/// control sequences it reads.
fn test_text(analysis: &Analysis, site: Span) -> (String, Vec<String>) {
    let Some(cond) = analysis.facts.conditionals.iter().find(|c| c.at == site) else { return Default::default() };
    let Ok(source) = crate::project::overlay::read_to_string(Path::new(analysis.file_name(site.file))) else {
        return Default::default();
    };
    let Some(row) = source.lines().nth((site.line as usize).saturating_sub(1)) else { return Default::default() };
    let end = cond
        .test_end
        .filter(|e| e.file == site.file && e.line == site.line && e.col > site.col)
        .map_or(row.len(), |e| crate::engine::source::byte_of_col(row, e.col));
    let row = &row[crate::engine::source::byte_of_col(row, site.col).min(end)..end];
    let test = row.split('%').next().unwrap_or("").trim().to_string();
    let reads = regex::Regex::new(r"\\(?:[A-Za-z@]+|.)")
        .map(|re| re.find_iter(&test).skip(1).map(|m| m.as_str().to_string()).collect())
        .unwrap_or_default();
    (test, reads)
}

/// Adjacent box marks and unknown characters merged. A box that ends where
/// the next begins is one box, the position marks between them kept inside.
fn tidy(line: &str) -> String {
    let (open, shut) = NOTE;
    let (end, begin) = (format!("{open}⟧{shut}"), format!("{open}⟦{shut}"));
    let mut joined = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(&end) {
        let after = &rest[at + end.len()..];
        let keys = after.chars().take_while(|&c| c == KEY).count();
        joined.push_str(&rest[..at]);
        match after[keys * KEY.len_utf8()..].starts_with(&begin) {
            true => {
                joined.push_str(&after[..keys * KEY.len_utf8()]);
                rest = &after[keys * KEY.len_utf8() + begin.len()..];
            }
            false => {
                joined.push_str(&end);
                rest = after;
            }
        }
    }
    joined.push_str(rest);
    let (mut line, two) = (joined, format!("⟨?⟩{shut}{open}⟨?⟩"));
    while line.contains(&two) {
        line = line.replace(&two, "⟨?⟩");
    }
    regex::Regex::new(&format!("{open}⟦{shut}\\s*{open}⟧{shut}"))
        .map_or(line.clone(), |blank| blank.replace_all(&line, "").into_owned())
        .replace(&format!("{open}{shut}"), "")
        .trim()
        .to_string()
}

/// [`typeset`]'s paragraphs paired in order with the engine's. A computed paragraph
/// that may be empty and does not match stands alone; an open one (it may go on into
/// the next) not covering the next set one pairs with the ones it may go on into.
/// Each pair: the set text (empty: none) and the computed range.
pub fn pair_paragraphs(computed: &[(String, bool)], set: &[String]) -> Vec<(String, std::ops::Range<usize>)> {
    let text = |r: std::ops::Range<usize>| computed[r].iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(" ");
    let mut pairs = Vec::new();
    let mut engine = set.iter().peekable();
    let mut k = 0;
    while k < computed.len() {
        let e = engine.peek().map(|e| e.as_str());
        let mut end = k + 1;
        if let Some(e) = e {
            let mut j = k + 1;
            while typeset_verdict(&text(k..j), e) == "DIFFERS" && computed[j - 1].1 && j < computed.len() {
                j += 1;
            }
            if typeset_verdict(&text(k..j), e) != "DIFFERS" {
                end = j;
            }
        }
        let c = text(k..end);
        let alone = typeset_verdict(&c, "") != "DIFFERS" && e.is_none_or(|e| typeset_verdict(&c, e) == "DIFFERS");
        // Past the last set one, an open paragraph's next one may be its own rest.
        if let Some(last) = pairs.last_mut().filter(|_| e.is_none() && !alone && computed[k - 1].1) {
            let (set, range): &mut (String, std::ops::Range<usize>) = last;
            if typeset_verdict(&text(range.start..end), set) != "DIFFERS" {
                range.end = end;
                k = end;
                continue;
            }
        }
        let e = if alone { String::new() } else { engine.next().cloned().unwrap_or_default() };
        pairs.push((e, k..end));
        k = end;
    }
    pairs.extend(engine.map(|e| (e.clone(), computed.len()..computed.len())));
    pairs
}

/// How the text [`typeset`] computes compares with what an engine set,
/// whitespace aside: `equal`, `covers` (the engine's text is one of the
/// choices, so sound), or `DIFFERS` (unsound).
pub fn typeset_verdict(computed: &str, typeset: &str) -> &'static str {
    // a number of several values, or unknown text ([`crate::analysis::facts::Text::unknown_at`])
    static NUMBER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"⟨(?:any number|-?\d+ (?:or more|or less|or -?\d+|to -?\d+))⟩").expect("a pattern")
    });
    // Rules are drawn, not characters an engine's log lists.
    let squeeze = |s: &str| {
        NUMBER
            .replace_all(&s.replace("⟨?⟩", "\u{10FFFA}"), "\u{10FFFF}")
            .chars()
            .filter(|c| !c.is_whitespace() && !matches!(c, '│' | '―' | '▬'))
            .collect::<String>()
    };
    // a picture's note names what was drawn there, no text of it
    let mut parts = computed.split("▢ ");
    let mut text = parts.next().unwrap_or_default().to_string();
    for part in parts {
        text.push_str(part.trim_start_matches(|c: char| c.is_alphanumeric() || matches!(c, '@' | '*' | '-')));
    }
    let (computed, typeset) = (squeeze(&text), squeeze(typeset));
    if computed == typeset {
        return "equal";
    }
    // the choices open here: a `|` or `}` outside of them is a character
    let (mut pattern, mut choices) = (String::from("^"), 0);
    for c in computed.chars() {
        match c {
            '{' => {
                choices += 1;
                pattern.push_str("(?:");
            }
            '|' if choices > 0 => pattern.push('|'),
            '}' if choices > 0 => {
                choices -= 1;
                pattern.push(')');
            }
            '⟦' => pattern.push_str("(?:"),
            '⟧' => pattern.push_str(")?"),
            crate::engine::tex::UNKNOWN_CHAR => pattern.push_str(".+?"),
            // unknown text may be none (`\romannumeral 0`, an empty list)
            crate::engine::tex::UNKNOWN_ANY => pattern.push_str(".*?"),
            '…' => pattern.push('+'),
            '·' => pattern.push_str("-?"),
            c => pattern.push_str(&regex::escape(&c.to_string())),
        }
    }
    pattern.push('$');
    match regex::Regex::new(&pattern) {
        Ok(re) if re.is_match(&typeset) => "covers",
        _ => "DIFFERS",
    }
}

pub fn run(analysis: &Analysis, query: Query, filter: &Filter) -> Vec<Record> {
    let all = match query {
        Query::Definitions => definitions(analysis),
        Query::Expansions => expansions(analysis),
        Query::Dependencies => dependencies(analysis),
        Query::Occurrences => occurrences(analysis),
        Query::Recursion => recursion(analysis),
        Query::Calls => calls(analysis),
        Query::DependencyGraph => dependency_graph(analysis, None),
        Query::Trace => crate::queries::debug::steps(analysis, |_| true),
        Query::Files => files(analysis),
        Query::Diagnostics => diagnostics(analysis),
        Query::Distribution => distribution(analysis),
        Query::Catcodes => catcodes(analysis),
        Query::Letters => letters(analysis),
        Query::SideEffects => side_effects(analysis),
        Query::Project => project(analysis),
        Query::Plugins => plugins(analysis),
        // `--text` arrives too late for `run`: `cmd::query` calls `produces` directly. The editor lists its plugins.
        Query::Produces
        | Query::TypePlugins
        | Query::Summary
        | Query::Scope
        | Query::Explain
        | Query::Controls
        | Query::Tokens
        | Query::Updates
        | Query::Clones
        | Query::Tlver => Vec::new(),
        Query::Gaps => gaps(analysis),
        Query::Keys => all_keys(analysis, None),
        Query::Library => crate::queries::library::library(analysis),
        Query::FeatureModel => crate::queries::features::feature_model(analysis, &[]).unwrap_or_default(),
        // `--for` arrives too late for `run`: `cmd::query` calls `options` directly.
        Query::Options => Vec::new(),
        Query::Typeset => typeset(analysis),
        Query::Outline => crate::queries::outline::outline(analysis),
        Query::Tagging => tagging(analysis),
        Query::Compat => crate::linter::texlive::open(&analysis.settings)
            .map(|db| crate::queries::compat::records(analysis, &*db))
            .unwrap_or_default(),
        Query::Exports => crate::linter::shared::export_names(analysis)
            .into_iter()
            .map(|(name, file, args, loads, [whole, wider])| {
                let args = args.map(|args| ("args".to_string(), json!(args)));
                let instead = [("whole", whole), ("wider", wider)].into_iter().filter(|(_, p)| !p.is_empty());
                let args = args.into_iter().chain(instead.map(|(k, p)| (k.to_string(), json!(p))));
                let row = [("name", json!(name)), ("file", json!(file)), ("loads", json!(loads))];
                row.map(|(k, v)| (k.to_string(), v)).into_iter().chain(args).collect()
            })
            .chain(crate::linter::shared::export_loads(analysis).into_iter().map(|(file, loads, always)| {
                let row =
                    [("name", json!("")), ("file", json!(file)), ("loads", json!(loads)), ("always", json!(always))];
                row.map(|(k, v)| (k.to_string(), v)).into_iter().collect()
            }))
            .collect(),
        Query::Previews => crate::queries::preview::sheet(analysis)
            .into_iter()
            .map(|(name, svg)| Record::from_iter([("name".to_string(), json!(name)), ("svg".to_string(), json!(svg))]))
            .collect(),
    };
    all.into_iter().filter(|r| filter.accepts(r)).collect()
}

pub fn place(analysis: &Analysis, span: Span) -> Record {
    crate::util::work::did("place");
    let mut record = Map::new();
    record.insert("file".into(), json!(analysis.short_name(span.file)));
    record.insert("path".into(), json!(analysis.file_name(span.file)));
    record.insert("line".into(), json!(span.line));
    record.insert("col".into(), json!(span.col));
    record
}

fn symbol(analysis: &Analysis, sym: Option<Sym>) -> Json {
    match sym {
        Some(s) => json!(analysis.interner.name(s)),
        None => Json::Null,
    }
}

/// `document` for the project's files ([`Analysis::project_file`]); `library` for everything
/// else the run read, the files it or its programs built too.
pub fn origin(analysis: &Analysis, file: crate::engine::tex::FileId) -> &'static str {
    if analysis.project_file(file) { "document" } else { "library" }
}

fn definitions(analysis: &Analysis) -> Vec<Record> {
    // the document's own macros are tried here, a library's never
    let rows = crate::analysis::probe::showing([], || definitions_among(analysis, |_| true));
    crate::analysis::answers::save(analysis, true);
    rows
}

/// Per part among `defs` (by index): the main name of the call that made it. Where the call wrote control
/// sequences, those are its main names. Else, of the names built from its text, the shortest new one.
fn parts(analysis: &Analysis, calls: &HashSet<Span>) -> HashMap<usize, Sym> {
    let mut made: HashMap<Span, Vec<(usize, &Definition)>> = HashMap::default();
    for (i, def) in analysis.facts.defs.iter().enumerate() {
        if let Some(at) = def.call.as_ref().filter(|at| calls.contains(at)) {
            made.entry(*at).or_default().push((i, def));
        }
    }
    let mut out = HashMap::default();
    for group in made.values() {
        let named: Vec<Sym> = group.iter().filter(|(_, d)| d.wrote == Wrote::Name).map(|(_, d)| d.name).collect();
        let built = group.iter().filter(|(_, d)| d.wrote == Wrote::Text);
        let shortest = built.min_by_key(|(i, d)| (d.redefines, analysis.interner.name(d.name).chars().count(), *i));
        let Some(main) = named.first().copied().or_else(|| shortest.map(|(_, d)| d.name)) else { continue };
        for &(i, def) in group {
            let part = !named.is_empty() || def.wrote == Wrote::Text;
            if part && def.name != main && !named.contains(&def.name) {
                out.insert(i, main);
            }
        }
    }
    out
}

fn definitions_among(analysis: &Analysis, keep: impl Fn(&Definition) -> bool) -> Vec<Record> {
    let kept = || analysis.facts.defs.iter().enumerate().filter(|(_, def)| keep(def));
    let counters = std::cell::OnceCell::new();
    let part_of = parts(analysis, &kept().filter_map(|(_, def)| def.call).collect());
    kept()
        .map(|(i, def)| {
            let mut record = place(analysis, def.span);
            record.insert("name".into(), json!(analysis.interner.cs(def.name)));
            record.insert("tag".into(), json!(def.tag));
            record.insert("by".into(), json!(analysis.interner.cs(def.by)));
            insert_comment(&mut record, analysis, def.span);
            record.insert("subject".into(), symbol(analysis, def.subject));
            if def.tag == "counter" {
                let counters = counters.get_or_init(|| Counters::of(analysis));
                put_nonempty(
                    &mut record,
                    "same_counter",
                    counters.others_of_register(analysis.interner.name(def.name)),
                );
            }
            record.insert("part_of".into(), json!(part_of.get(&i).map(|&main| analysis.interner.cs(main))));
            // The package whose file it stands in. A kernel command run while one loads defines in the kernel.
            let loading = def.package.map(|p| analysis.interner.name(p));
            let file = analysis.file_name(def.span.file);
            let kind = analysis.files.get(usize::from(def.span.file)).map(|f| f.kind);
            let own = matches!(kind, Some(LoadKind::Package | LoadKind::Class));
            let package = match Path::new(file).file_stem().and_then(|s| s.to_str()) {
                Some(stem) if own => Some(stem),
                _ if format_file(file) => None,
                _ => loading,
            };
            record.insert("package".into(), json!(package));
            record.insert("loading".into(), json!(loading.filter(|l| Some(*l) != package)));
            record.insert("origin".into(), json!(origin(analysis, def.span.file)));
            record.insert("mode".into(), json!(def.mode.as_str()));
            record.insert("arity".into(), json!(def.arity()));
            let mac = def.mac.as_deref();
            // the document's own are worked out for the listing, a library's as far as they are kept
            let view = analysis.project_file(def.span.file).then_some(crate::analysis::probe::State::End);
            record.insert("takes".into(), takes_of(analysis, def.name, mac, view));
            let probe = view.and_then(|_| probed(analysis, def.name, mac, view));
            let read = probe.as_ref().filter(|p| p.complete).map(|p| &p.spec);
            let spec = read.or(mac.and_then(|m| m.arg_spec.as_ref()));
            record.insert("signature".into(), json!(spec.map(|s| &s.raw)));
            put_nonempty(&mut record, "left_out", read.map_or_else(Vec::new, |s| left_out(&s.items)));
            record.insert("parameters".into(), json!(mac.map(|m| m.parameter_text.render(&analysis.interner))));
            record.insert("global".into(), json!(def.global));
            record.insert("certain".into(), json!(def.certain));
            record.insert("depth".into(), json!(def.depth));
            record.insert("node".into(), json!(def.node));
            record.insert("body".into(), json!(mac.map(|m| analysis.spelled(&m.replacement_text))));
            record
        })
        .collect()
}

fn expansions(analysis: &Analysis) -> Vec<Record> {
    expansions_among(analysis, |_| true)
}

fn expansions_among(analysis: &Analysis, keep: impl Fn(&crate::analysis::facts::Expansion) -> bool) -> Vec<Record> {
    analysis
        .facts
        .expansions
        .iter()
        .filter(|use_| keep(use_))
        .map(|use_| {
            let mut record = place(analysis, use_.span);
            record.insert("name".into(), json!(analysis.interner.cs(use_.name)));
            record.insert("meaning".into(), json!(use_.meaning.as_str()));
            // The `node` of the definition this call resolved to.
            record.insert(
                "definition".into(),
                match use_.meaning {
                    crate::analysis::facts::MeaningKind::Macro(def) => json!(def),
                    _ => Json::Null,
                },
            );
            record.insert("package".into(), symbol(analysis, use_.package));
            record.insert("within".into(), symbol(analysis, use_.within));
            record.insert("node".into(), json!(use_.node));
            record.insert("count".into(), json!(use_.count));
            record.insert("mode".into(), json!(use_.mode.names()));
            // The texts its parameters took: none for a macro that reads
            // what follows itself (`\documentclass` through `\@ifnextchar`).
            record.insert(
                "arguments".into(),
                json!(use_.arguments.iter().map(|a| analysis.spelled(a)).collect::<Vec<_>>()),
            );
            record.insert("conditional".into(), json!(!use_.cds.is_empty()));
            record
        })
        .collect()
}

fn dependencies(analysis: &Analysis) -> Vec<Record> {
    analysis
        .facts
        .loads
        .iter()
        .map(|load| {
            let mut record = place(analysis, load.span);
            record.insert("name".into(), json!(load.name));
            record.insert("kind".into(), json!(load.kind.as_str()));
            record.insert("options".into(), json!(load.options));
            record.insert("by".into(), symbol(analysis, load.by));
            record.insert("status".into(), json!(load.status.as_str()));
            record.insert("depth".into(), json!(load.depth));
            record.insert("certain".into(), json!(load.certain));
            record.insert("resolved".into(), json!(load.path.is_some()));
            record.insert("path".into(), json!(load.path));
            // `\ProvidesPackage{p}[2019/01/01 v1.0 …]`: what the file says it is.
            record.insert(
                "provided".into(),
                json!(identification(analysis, load.file).or_else(|| load.provided.clone())),
            );
            // The TeX Live package depp would name for the file.
            let texlive = load.path.as_deref().and_then(|p| analysis.settings.depp.package_of(p));
            record.insert("texlive".into(), json!(texlive));
            record
        })
        .collect()
}

fn occurrences(analysis: &Analysis) -> Vec<Record> {
    occurrences_of(analysis, |_| true)
}

/// The `expansions` records of the control sequence printed as `name`, and its `definitions`: no record is built of
/// another name, of which a run has hundreds of thousands.
pub fn calls_and_definitions_of(analysis: &Analysis, name: &str) -> (Vec<Record>, Vec<Record>) {
    let known: std::cell::RefCell<HashMap<Sym, bool>> = Default::default();
    // by what it prints as: two names may print alike
    let is = |sym: Sym| *known.borrow_mut().entry(sym).or_insert_with(|| analysis.interner.cs(sym) == name);
    (expansions_among(analysis, |e| is(e.name)), definitions_among(analysis, |d| is(d.name)))
}

/// The `occurrences` records of one kind: a reader of the sections builds no record of the rest.
pub fn occurrences_of(analysis: &Analysis, keep: impl Fn(OccKind) -> bool) -> Vec<Record> {
    occurrences_among(analysis, |occ| keep(occ.kind))
}

/// The `occurrences` records of one key.
pub fn occurrences_with(analysis: &Analysis, key: &str) -> Vec<Record> {
    occurrences_among(analysis, |occ| occ.key == key)
}

fn occurrences_among(analysis: &Analysis, keep: impl Fn(&crate::analysis::facts::Occurrence) -> bool) -> Vec<Record> {
    analysis
        .facts
        .occurrences
        .iter()
        .filter(|occ| keep(occ))
        .map(|occ| {
            let mut record = place(analysis, occ.span);
            record.insert("kind".into(), json!(occ.kind.as_str()));
            record.insert("key".into(), json!(occ.key));
            if let Some(role) = occ.kind.role() {
                record.insert("role".into(), json!(role));
            }
            if let Some(target) = occ.kind.target() {
                record.insert("target".into(), json!(target.as_str()));
            }
            record.insert("detail".into(), json!(occ.detail));
            record.insert("expanded".into(), occ.expanded.map_or(Json::Null, |s| Json::Object(place(analysis, s))));
            record.insert("section".into(), json!(occ.section));
            record.insert("package".into(), symbol(analysis, occ.package));
            record.insert("node".into(), json!(occ.node));
            record
        })
        .collect()
}

fn recursion(analysis: &Analysis) -> Vec<Record> {
    let defined: BTreeMap<Sym, Span> = analysis.facts.defs.iter().map(|d| (d.name, d.span)).collect();
    analysis
        .recursion()
        .into_iter()
        .filter(|r| defined.contains_key(&r.name))
        .map(|crate::analysis::machine::Recursion { name: sym, cycle, observed }| {
            let span = defined.get(&sym).copied().unwrap_or_default();
            let mut record = place(analysis, span);
            record.insert("name".into(), json!(analysis.interner.cs(sym)));
            record.insert("kind".into(), json!(if cycle.len() > 1 { "mutual" } else { "direct" }));
            record.insert("observed".into(), json!(observed));
            record.insert("cycle".into(), json!(cycle.iter().map(|s| analysis.interner.cs(*s)).collect::<Vec<_>>()));
            record
        })
        .collect()
}

fn calls(analysis: &Analysis) -> Vec<Record> {
    let mut out = Vec::new();
    for (caller, callee) in analysis.calls.edges() {
        let mut record = Map::new();
        record.insert("name".into(), json!(analysis.interner.cs(caller)));
        record.insert("callee".into(), json!(analysis.interner.cs(callee)));
        out.push(record);
    }
    out
}

/// The graph's nodes as records, cut down as `view` says: a group is a record tagged `package`.
pub fn dependency_graph(analysis: &Analysis, view: Option<&View>) -> Vec<Record> {
    // By target: the order they were added in depends on which kept effects were replayed.
    let mut outgoing: BTreeMap<usize, Vec<Json>> = BTreeMap::new();
    for ((from, to), kind) in analysis.graph.view_edges(view) {
        outgoing.entry(from).or_default().push(json!({ "to": to, "types": kind.names() }));
    }
    let mut out: Vec<Record> = analysis
        .graph
        .vertices
        .iter()
        .enumerate()
        .filter(|&(id, _)| view.is_none_or(|view| view.node[id] == Some(id)))
        .map(|(id, vertex)| {
            let mut record = place(analysis, vertex.span);
            record.insert("node".into(), json!(id));
            record.insert("tag".into(), json!(vertex.tag.as_str()));
            record.insert("name".into(), json!(vertex.render(&analysis.interner)));
            record.insert("edges".into(), json!(outgoing.remove(&id).unwrap_or_default()));
            record.insert("controls".into(), json!(vertex.cds.len()));
            record
        })
        .collect();
    for (group, (name, count)) in view.iter().flat_map(|view| view.groups.iter().enumerate()) {
        let id = analysis.graph.vertices.len() + group;
        let mut record = Map::new();
        record.insert("node".into(), json!(id));
        record.insert("tag".into(), json!("package"));
        record.insert("name".into(), json!(name));
        record.insert("edges".into(), json!(outgoing.remove(&id).unwrap_or_default()));
        record.insert("count".into(), json!(count));
        out.push(record);
    }
    out
}

fn files(analysis: &Analysis) -> Vec<Record> {
    analysis
        .files
        .iter()
        .enumerate()
        .map(|(id, info)| {
            let mut record = Map::new();
            record.insert("id".into(), json!(id));
            record.insert("file".into(), json!(analysis.short_name(id as crate::engine::tex::FileId)));
            record.insert("path".into(), json!(info.path));
            record.insert("kind".into(), json!(info.kind.as_str()));
            record
        })
        .chain(analysis.facts.absent.iter().map(|name| {
            let mut record = Map::new();
            record.insert("file".into(), json!(name));
            record.insert("kind".into(), json!("absent"));
            record
        }))
        // found by `\openin` and never input: the run's path depends on them all the same
        .chain(analysis.facts.found.iter().filter(|path| !analysis.files.iter().any(|f| &f.path == *path)).map(
            |path| {
                let mut record = Map::new();
                record.insert("file".into(), json!(path.rsplit('/').next()));
                record.insert("path".into(), json!(path));
                record.insert("kind".into(), json!("probed"));
                record
            },
        ))
        .collect()
}

fn side_effects(analysis: &Analysis) -> Vec<Record> {
    analysis
        .graph
        .vertices
        .iter()
        .enumerate()
        .filter_map(|(id, vertex)| {
            // The first in the files: the order the edges were added in depends on which kept effects
            // were replayed.
            let caused_by = analysis
                .graph
                .outgoing(NodeId::at(id))
                .iter()
                .filter(|(_, kind)| kind.intersects(EdgeKind::SIDE_EFFECT_ON_CALL))
                .filter_map(|&(to, _)| analysis.graph.vertex(to))
                .min_by_key(|v| (v.span.file, v.span.line, v.span.col, analysis.interner.name(v.name)))?;
            let mut record = place(analysis, vertex.span);
            record.insert("name".into(), json!(vertex.render(&analysis.interner)));
            record.insert("tag".into(), json!(vertex.tag.as_str()));
            record.insert("by".into(), json!(caused_by.render(&analysis.interner)));
            record.insert("detail".into(), json!(format!("while expanding at {}", caused_by.span)));
            Some(record)
        })
        .collect()
}

fn catcodes(analysis: &Analysis) -> Vec<Record> {
    let base = crate::analysis::machine::FormatInfo::table(analysis.format.as_ref());
    analysis
        .catcodes
        .diff(&base)
        .into_iter()
        .map(|(character, code)| {
            let mut record = Map::new();
            record.insert("key".into(), json!(character.to_string()));
            record.insert("code".into(), json!(code));
            record.insert("kind".into(), json!(crate::engine::tex::Catcode::from_u8(code).map(|c| format!("{c:?}"))));
            record.insert("detail".into(), json!(format!("was {:?}", base.get(character))));
            record
        })
        .collect()
}

/// The run's letter changes in user files, in order: `char` became a letter (`letter`) or stopped
/// being one at `file:line:col` (line 0: the letters the file opened with). Replayed up to a place
/// they give the non-alphabetic letters there, as [`crate::analysis::facts::Facts::letters_at`].
fn letters(analysis: &Analysis) -> Vec<Record> {
    (analysis.facts.letters.iter())
        .map(|&(span, character, letter)| {
            let mut record = place(analysis, span);
            record.insert("char".into(), json!(character.to_string()));
            record.insert("letter".into(), json!(letter));
            record
        })
        .collect()
}

/// The TeX installation the run found: the row `project` shows of it.
fn installation(analysis: &Analysis) -> Record {
    let found = &analysis.distribution;
    let mut record = facts_of(found);
    record.insert("kind".into(), json!("installation"));
    record.insert("detail".into(), json!(found.describe()));
    record.insert("roots".into(), json!(found.roots.iter().map(|r| r.display().to_string()).collect::<Vec<_>>()));
    record
}

/// The installation's facts, as `project` and `distribution` name them.
fn facts_of(found: &crate::caches::distribution::Distribution) -> Record {
    let mut record = Map::new();
    record.insert("discovery".into(), json!(found.discovery.as_str()));
    record.insert("year".into(), json!(found.year));
    record.insert("format".into(), json!(found.format_version));
    record.insert("indexed".into(), json!(found.indexed));
    record
}

/// `project` says the same of the installation; this older name adds what the index holds.
fn distribution(analysis: &Analysis) -> Vec<Record> {
    let found = &analysis.distribution;
    let mut record = facts_of(found);
    record.insert("message".into(), json!(found.describe()));
    let mut out = vec![record];
    for root in &found.roots {
        let mut record = Map::new();
        record.insert("kind".into(), json!("texmf-tree"));
        record.insert("root".into(), json!(root.display().to_string()));
        out.push(record);
    }
    // What the index holds: each directory of a tree with how many files.
    let mut dirs: std::collections::BTreeMap<(String, String), usize> = Default::default();
    for (_, path) in crate::caches::distribution::files_with(&found.roots, "") {
        let Some(root) = found.roots.iter().find(|r| path.starts_with(r)) else { continue };
        let dir = path.parent().and_then(|d| d.strip_prefix(root).ok()).map(|d| d.display().to_string());
        *dirs.entry((root.display().to_string(), dir.unwrap_or_default())).or_default() += 1;
    }
    for ((root, dir), count) in dirs {
        let mut record = Map::new();
        record.insert("kind".into(), json!("directory"));
        record.insert("root".into(), json!(root));
        record.insert("name".into(), json!(dir));
        record.insert("count".into(), json!(count));
        out.push(record);
    }
    out
}

/// One row per fact of [`crate::analysis::tagging`], then one per loaded file the status list
/// names or lacks. Without `\DocumentMetadata` only the statuses: what turning tagging on meets.
fn tagging(analysis: &Analysis) -> Vec<Record> {
    let row = |kind: &str, name: Json, detail: Json| {
        Record::from_iter([("kind".into(), json!(kind)), ("name".into(), name), ("detail".into(), detail)])
    };
    let status = |s: &crate::analysis::tagging::Status| row("status", json!(s.file), json!(s.meaning()));
    let Some(t) = crate::analysis::tagging::of(analysis) else {
        return crate::analysis::tagging::loaded(analysis).iter().map(status).collect();
    };
    use crate::analysis::tagging::Val;
    fn val(v: &Val) -> Json {
        match v {
            Val::Empty => Json::Null,
            Val::Text(text) => json!(text),
            Val::OneOf(vals) => vals.iter().map(val).collect(),
            Val::Unknown => json!("⟨?⟩"),
        }
    }
    let mut out = vec![
        row("tagging", val(&t.tagging), json!(analysis.plugins.engine.as_str())),
        row("running", val(&t.running), Json::Null),
        row("modules", json!(t.modules), Json::Null),
        row("marked", json!(t.marked.iter().map(|(tag, n)| format!("{tag} ×{n}")).collect::<Vec<_>>()), Json::Null),
        row("standard", json!(t.standards), Json::Null),
        row("lang", val(&t.lang), json!({ "set": val(&t.lang_set) })),
        row("title", val(&t.title), Json::Null),
        row("pdfversion", val(&t.pdfversion), Json::Null),
    ];
    out.extend(t.statuses.iter().map(status));
    out
}

fn plugins(analysis: &Analysis) -> Vec<Record> {
    analysis
        .plugins
        .rows()
        .into_iter()
        .map(|(kind, value, source)| {
            let mut record = Map::new();
            record.insert("kind".into(), json!(kind.as_str()));
            record.insert("name".into(), json!(value));
            record.insert("detail".into(), json!(source));
            record
        })
        .collect()
}

fn project(analysis: &Analysis) -> Vec<Record> {
    let identity = identity(analysis);
    let mut first = Map::new();
    first.insert("kind".into(), json!("document"));
    first.insert("detail".into(), json!(identity.kind));
    first.insert("name".into(), json!(identity.class));
    first.insert("message".into(), json!(format!("engine {} ({})", identity.engine, identity.engine_source)));
    // the LaTeX kernel's release the run read (`\fmtversion`): what a writer may use (`\mathcolor` from 2022-06)
    if let Some(kernel) = crate::analysis::machine::macro_text(analysis, "fmtversion") {
        first.insert("kernel".into(), json!(kernel));
    }
    let mut out = vec![first, installation(analysis)];
    for file in &analysis.project.files {
        let mut record = Map::new();
        record.insert("kind".into(), json!(file.tool));
        record.insert("name".into(), json!(file.path.display().to_string()));
        record.insert(
            "detail".into(),
            json!(file.settings.iter().map(|(key, value)| format!("{key}={value}")).collect::<Vec<_>>().join(", ")),
        );
        out.push(record);
    }
    // Where a run with no file named starts. A tree can hold thousands, so `count` is what the row is for.
    for (kind, paths) in analysis.plugins.discovery.rows() {
        if paths.is_empty() {
            continue;
        }
        let mut record = Map::new();
        record.insert("kind".into(), json!(kind));
        record.insert("count".into(), json!(paths.len()));
        let shown = paths.len().min(FOUND_SHOWN);
        let mut detail = paths[..shown].iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
        if shown < paths.len() {
            detail.push_str(&format!(", +{}", paths.len() - shown));
        }
        record.insert("detail".into(), json!(detail));
        out.push(record);
    }
    out
}

fn diagnostics(analysis: &Analysis) -> Vec<Record> {
    analysis
        .facts
        .diagnostics
        .iter()
        .map(|d| {
            let mut record = place(analysis, d.span);
            record.insert("severity".into(), json!(d.severity.as_str()));
            record.insert("code".into(), json!(d.code));
            record.insert("message".into(), json!(d.message));
            record.insert("count".into(), json!(d.count));
            let origin = d.origin.map(|o| format!("{}:{}:{}", analysis.short_name(o.file), o.line, o.col));
            record.insert("origin".into(), json!(origin));
            record
        })
        .collect()
}

/// Direction of the `satex slice` walk from its criteria: backward (what they depend on) or forward (what depends on them).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    Backward,
    Forward,
}

const SLICE_EDGES: EdgeKind = EdgeKind(
    EdgeKind::READS.0
        | EdgeKind::DEFINED_BY.0
        | EdgeKind::EXPANDS.0
        | EdgeKind::ARGUMENT.0
        | EdgeKind::SIDE_EFFECT_ON_CALL.0
        | EdgeKind::CONTROL.0,
);

/// Where `satex slice --at` points: the main file unless a file is named,
/// which is how a position in an `\input`ed file is reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct At {
    pub file: Option<String>,
    pub line: u32,
    pub col: u32,
    /// The end of a range, inclusive: `LINE:COL`, with `u32::MAX` as the
    /// column when only a line was given, meaning the end of that line.
    pub end: Option<(u32, u32)>,
}

/// `LINE:COL`, or a bare `LINE` with the column `bare`.
pub fn parse_position(text: &str, bare: u32) -> Result<(u32, u32), String> {
    let bad = |()| format!("`{text}` is no position: use LINE or LINE:COL, lines from 1");
    let (line, col) = text.split_once(':').map_or((text, None), |(line, col)| (line, Some(col)));
    let line = line.trim().parse().ok().filter(|&line| line > 0).ok_or_else(|| bad(()))?;
    Ok((line, col.map_or(Ok(bare), |col| col.trim().parse().map_err(|_| bad(())))?))
}

/// Splits the `FILE:` off a place or range, and off a word that names a file with its line (`a.tex:12`):
/// `sub/a.tex:12:3` is `(sub/a.tex, 12:3)`. `12:3`, `40:` and a bare `a.tex` name no file. A drive's colon
/// is the name's own (`C:\a.tex:12`).
pub fn split_file(text: &str) -> (Option<&str>, &str) {
    let numeric = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    let mut parts = text.split(':');
    let first = parts.next().unwrap_or_default();
    let drive = first.len() == 1 && first.bytes().all(|b| b.is_ascii_alphabetic());
    let name = match parts.next().filter(|next| drive && !numeric(next)) {
        Some(path) => first.len() + 1 + path.len(),
        None => first.len(),
    };
    match numeric(first) || name >= text.len() {
        true => (None, text),
        false => (Some(&text[..name]), &text[name + 1..]),
    }
}

/// The one rule on a place past its file's end: it names nothing, and every command says so the same way.
/// The last line is the one after the last line end, where text may be added.
pub fn line_in(text: &str, line: u32, file: Option<&str>) -> Result<(), String> {
    match (1..=text.matches('\n').count() as u32 + 1).contains(&line) {
        true => Ok(()),
        false => Err(format!("{} has no line {line}", file.unwrap_or("the file"))),
    }
}

impl At {
    pub fn here(line: u32, col: u32) -> At {
        At { file: None, line, col, end: None }
    }

    /// `[FILE:]LINE[:COL]`, as every `--at` reads a place; `bare` is the column of a bare line. A trailing
    /// `-LINE[:COL]` behind a place makes it a range that runs to that column, or to the end of that line.
    pub fn parse(text: &str, bare: u32) -> Result<At, String> {
        let end = |text: &str| match text.split_once(':') {
            Some((line, col)) => Some((line.trim().parse().ok()?, col.trim().parse().ok()?)),
            None => Some((text.trim().parse().ok()?, u32::MAX)),
        };
        let start = |text: &str| {
            let (file, rest) = split_file(text);
            let (line, col) = parse_position(rest, bare)?;
            Ok(At { file: file.map(str::to_string), line, col, end: None })
        };
        // a `-` with no place before it is the file name's own (`chapter-2:5`)
        let range = text.rsplit_once('-').and_then(|(from, to)| Some(At { end: Some(end(to)?), ..start(from).ok()? }));
        range.map_or_else(|| start(text), Ok)
    }

    /// The file the place is in, a file the run read that has the line ([`line_in`]); `source` is the main
    /// file's text. What every command does first with a place it is given.
    pub fn placed(&self, analysis: &Analysis, source: &str) -> Result<FileId, String> {
        let file = self.file(analysis).ok_or_else(|| format!("no file {self} was read"))?;
        match self.file.as_deref().filter(|_| file != analysis.main_file) {
            None => line_in(source, self.line, None)?,
            // a file that is gone since the run read it has no line to count
            Some(name) => crate::project::overlay::read_to_string(Path::new(analysis.file_name(file)))
                .map_or(Ok(()), |text| line_in(&text, self.line, Some(name)))?,
        }
        Ok(file)
    }

    /// The file the position is in.  The run records a file under the path
    /// it resolved it to, which may be relative or absolute, so either name
    /// may be the longer one and a common tail is enough to identify it.
    pub fn file(&self, analysis: &Analysis) -> Option<FileId> {
        let Some(wanted) = &self.file else { return Some(analysis.main_file) };
        let wanted = std::path::Path::new(wanted);
        (0..analysis.files.len() as FileId).find(|&id| {
            let path = std::path::Path::new(analysis.file_name(id));
            path.ends_with(wanted)
                || wanted.ends_with(path)
                || crate::project::config::names_file(analysis.file_name(id), &wanted.to_string_lossy())
        })
    }
}

impl std::fmt::Display for At {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // `u32::MAX` stands for "wherever on the line", the column `explain`
        // fills in for a `@line`/`@file:line` suffix that named no column.
        let col = (self.col != u32::MAX).then_some(self.col);
        match (&self.file, col) {
            (Some(file), Some(col)) => write!(f, "{file}:{}:{col}", self.line),
            (Some(file), None) => write!(f, "{file}:{}", self.line),
            (None, Some(col)) => write!(f, "{}:{col}", self.line),
            (None, None) => write!(f, "{}", self.line),
        }?;
        match self.end {
            Some((line, u32::MAX)) => write!(f, "-{line}"),
            Some((line, col)) => write!(f, "-{line}:{col}"),
            None => Ok(()),
        }
    }
}

fn resolve(analysis: &Analysis, names: &[String], at: Option<&At>, direction: Direction) -> Vec<NodeId> {
    // `\~` names the control symbol and `~` names the name or, for a single
    // character, the active character, which lives apart from it (tex.web § 222).
    let named = |name: &str| {
        names.iter().any(|wanted| match wanted.strip_prefix('\\') {
            Some(cs) => name == cs,
            None => name == wanted || name.strip_prefix(crate::engine::tex::ACTIVE).is_some_and(|c| c == wanted),
        })
    };
    let mut out: Vec<NodeId> = analysis
        .graph
        .vertices
        .iter()
        .enumerate()
        .filter(|(_, vertex)| named(analysis.interner.name(vertex.name)))
        .map(|(id, _)| NodeId::at(id))
        .collect();
    // A key the document declares (`\label`) is what its declaration makes of it: `\ref` depends on it, not it on `\ref`.
    let vertex = |id: &NodeId| &analysis.graph.vertices[id.index()];
    let declared: BTreeSet<(Sym, Span)> = (out.iter().map(vertex))
        .filter(|v| v.key && v.tag == crate::analysis::graph::VertexTag::VariableDefinition)
        // The `.aux` declares it again, from the run before.
        .filter(|v| inlined(analysis, v.span.file))
        .map(|v| (v.name, v.span))
        .collect();
    if direction == Direction::Backward && !declared.is_empty() {
        let vertices = analysis.graph.vertices.iter().enumerate();
        // The commands there. A key's own vertex may be made at the end of the run, with all of the document before it.
        let commands = vertices.filter(|(_, v)| !v.key && declared.iter().any(|d| d.1 == v.span));
        let commands: Vec<NodeId> = commands.map(|(id, _)| NodeId::at(id)).collect();
        let stands: BTreeSet<Span> = commands.iter().map(|id| vertex(id).span).collect();
        out.retain(|id| {
            let v = vertex(id);
            let alone = declared.contains(&(v.name, v.span)) && !stands.contains(&v.span);
            !v.key || alone || !declared.iter().any(|d| d.0 == v.name)
        });
        out.extend(commands);
    }
    if let Some(at) = at {
        out.extend(at_position(analysis, at));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// What `--at` names: a [`Span`] is a point, so the construct at it is the last one beginning
/// at or before its column, or the line's first one for a leading brace.
fn at_position(analysis: &Analysis, at: &At) -> Vec<NodeId> {
    let Some(file) = at.file(analysis) else { return Vec::new() };
    if let Some(end) = at.end {
        let start = (at.line, at.col);
        let pos = |id: usize| {
            let span = analysis.graph.vertices[id].span;
            (span.file == file).then_some((span.line, span.col))
        };
        let inside: Vec<NodeId> = (0..analysis.graph.vertices.len())
            .filter(|&id| pos(id).is_some_and(|p| p >= start && p <= end))
            .map(NodeId::at)
            .collect();
        if !inside.is_empty() {
            return inside;
        }
        // Plain text names no construct: the last one before it reads it.
        let last = (0..analysis.graph.vertices.len()).filter_map(pos).filter(|&p| p < start).max();
        return (0..analysis.graph.vertices.len())
            .filter(|&id| last.is_some() && pos(id) == last)
            .map(NodeId::at)
            .collect();
    }
    let on_line = || {
        analysis.graph.vertices.iter().enumerate().filter(move |(_, v)| v.span.file == file && v.span.line == at.line)
    };
    let Some(col) = on_line()
        .map(|(_, v)| v.span.col)
        .filter(|start| *start <= at.col)
        .max()
        .or_else(|| on_line().map(|(_, v)| v.span.col).min())
    else {
        return Vec::new();
    };
    on_line().filter(|(_, v)| v.span.col == col).map(|(id, _)| NodeId::at(id)).collect()
}

pub fn slice(analysis: &Analysis, names: &[String], at: Option<&At>, direction: Direction) -> Vec<Record> {
    // A point on no construct's line (plain text, a macro body): the brace-balanced lines around it.
    // A comment-only line stays empty.
    let region = at.filter(|a| a.end.is_none()).and_then(|a| {
        let file = a.file(analysis)?;
        if analysis.graph.vertices.iter().any(|v| v.span.file == file && v.span.line == a.line) {
            return None;
        }
        let text = crate::project::overlay::read_to_string(Path::new(analysis.file_name(file))).ok()?;
        let lines: Vec<&str> = text.lines().collect();
        let region = balanced_lines(&lines, &BTreeSet::from([a.line]));
        let code = |l: &u32| {
            let t = lines.get(*l as usize - 1).copied().unwrap_or_default();
            !t[..crate::engine::tex::comment_start(t).unwrap_or(t.len())].trim().is_empty()
        };
        let (first, last) = (*region.first()?, *region.last()?);
        region.iter().any(code).then(|| At { line: first, col: 1, end: Some((last, u32::MAX)), ..a.clone() })
    });
    let at = region.as_ref().or(at);
    let mut records = slice_from(analysis, resolve(analysis, names, at, direction), direction);
    // A range of lines keeps its lines, also the text no vertex stands for.
    if let Some((at, file, (last, _))) = at.and_then(|at| Some((at, at.file(analysis)?, at.end?))) {
        // The run's end ships out the last page, and with it all that is on it.
        let main = analysis.main_file;
        let ends = frame(analysis, &[]).ends;
        let first = match file == main && (at.line..=last).any(|l| ends.contains(&l)) {
            true => 1,
            false => at.line,
        };
        records.extend(line_records(analysis, file, first, last));
    }
    records
}

/// Slice on each occurrence or definition `filter` accepts, e.g. `kind=begin-environment and key=figure`:
/// a query over the records `satex query occurrences` and `satex query definitions` print.
pub fn slice_matching(analysis: &Analysis, filter: &Filter, direction: Direction) -> Vec<Record> {
    let criteria: Vec<NodeId> = occurrences(analysis)
        .into_iter()
        .chain(definitions(analysis))
        .filter(|record| filter.accepts(record))
        .filter_map(|record| record.get("node").and_then(Json::as_u64))
        .map(|node| NodeId(node as u32))
        .collect();
    slice_from(analysis, criteria, direction)
}

/// The last vertex a backward slice reaches: the one before the first main-file construct after
/// every criterion, or none if a criterion lies outside the main file.
fn slice_limit(analysis: &Analysis, criteria: &[NodeId]) -> NodeId {
    let main = analysis.main_file;
    let spans: Vec<_> = criteria.iter().filter_map(|&id| analysis.graph.vertex(id)).map(|v| v.span).collect();
    if spans.is_empty() || spans.len() != criteria.len() || spans.iter().any(|s| s.file != main) {
        return NodeId(u32::MAX);
    }
    // Whole lines: what stands after a criterion on its line is part of the same statement.
    let last = spans.iter().map(|s| s.line).max().unwrap_or(0);
    let limit = analysis
        .graph
        .vertices
        .iter()
        .position(|v| v.span.file == main && v.span.line > last)
        .map_or(NodeId(u32::MAX), |first| NodeId((first as u32).saturating_sub(1)));
    // A token stored on its line and run later (a key's value) is reached past that line: its run bounds it.
    criteria.iter().copied().fold(limit, NodeId::max)
}

/// A backward slice from `nodes` that answers a body vertex to its own call.
fn backward(analysis: &Analysis, nodes: &[NodeId], limit: NodeId) -> Vec<NodeId> {
    let bound = slice_bound(analysis, limit, true);
    // What a kept call ran is asked for as that call ran it, not for each call that runs the same body.
    let criteria = nodes.iter().map(|&id| (id, analysis.graph.entry(id, &bound.home)));
    analysis.graph.slice_until(criteria, SLICE_EDGES, false, &bound)
}

/// Trimmed (`slice.trim`), a load and `\begin{document}` are opaque: what
/// reads their effects depends on the definitions their files made, not on
/// the whole call, so a package nothing uses stays out.
fn slice_bound(analysis: &Analysis, limit: NodeId, calls: bool) -> crate::analysis::graph::SliceBound {
    let mut opaque = crate::fixed::HashSet::default();
    if analysis.settings.slice.trim {
        let main = analysis.main_file;
        let calls: BTreeSet<Span> = analysis
            .facts
            .loads
            .iter()
            .filter(|load| {
                matches!(load.kind, LoadKind::Package | LoadKind::Class | LoadKind::Inherited | LoadKind::Input)
            })
            .filter(|load| load.file.is_some_and(|file| !inlined(analysis, file)))
            .filter_map(|load| load.call.or(Some(load.span)))
            .filter(|span| span.file == main)
            .collect();
        opaque.extend(
            (0..analysis.graph.vertices.len())
                .map(NodeId::at)
                .filter(|&id| straight(analysis, &analysis.graph.vertices[id.index()]))
                .filter(|&id| calls.contains(&analysis.graph.vertices[id.index()].span)),
        );
        opaque.extend(frame_construct(analysis, &frame(analysis, &[])));
    }
    // The files whose calls tell one expansion of a body from another.
    let files = (0..analysis.files.len() as FileId).filter(|&file| calls && inlined(analysis, file));
    let home: crate::fixed::HashSet<FileId> = files.collect();
    crate::analysis::graph::SliceBound { limit, home, opaque }
}

/// The vertices of `\begin{document}`, from its backslash to its closing brace.
fn frame_construct(analysis: &Analysis, frame: &Frame) -> crate::fixed::HashSet<NodeId> {
    let spans: Vec<(Span, u32)> = frame
        .nodes
        .iter()
        .filter_map(|&id| analysis.graph.vertex(id))
        .filter_map(|v| Some((v.span, *frame.widths.get(&v.span)?)))
        .collect();
    (0..analysis.graph.vertices.len())
        .map(NodeId::at)
        .filter(|&id| {
            let v = &analysis.graph.vertices[id.index()];
            straight(analysis, v)
                && spans.iter().any(|(s, w)| {
                    s.file == v.span.file && s.line == v.span.line && (s.col..s.col + w).contains(&v.span.col)
                })
        })
        .collect()
}

/// What the criteria run besides themselves: every vertex of a file one of
/// them inputs, and of the files that one inputs in turn.
fn runs(analysis: &Analysis, criteria: &[NodeId]) -> Vec<NodeId> {
    let spans: BTreeSet<Span> = criteria.iter().filter_map(|&id| analysis.graph.vertex(id)).map(|v| v.span).collect();
    let mut files: BTreeSet<FileId> = analysis
        .facts
        .loads
        .iter()
        .filter(|load| load.kind == LoadKind::Input && spans.contains(&load.call.unwrap_or(load.span)))
        .filter_map(|load| load.file)
        .collect();
    loop {
        let more: Vec<FileId> = analysis
            .facts
            .loads
            .iter()
            .filter(|load| load.kind == LoadKind::Input && files.contains(&load.span.file))
            .filter_map(|load| load.file)
            .filter(|file| !files.contains(file))
            .collect();
        if more.is_empty() {
            break;
        }
        files.extend(more);
    }
    let vertices = analysis.graph.vertices.iter().enumerate();
    criteria
        .iter()
        .copied()
        .chain(vertices.filter(|(_, v)| files.contains(&v.span.file)).map(|(id, _)| NodeId::at(id)))
        .collect()
}

/// Lines a slice keeps whole, also the text no vertex stands for.
fn line_records(analysis: &Analysis, file: FileId, first: u32, last: u32) -> impl Iterator<Item = Record> + '_ {
    (first..=last).map(move |line| {
        let mut record = place(analysis, Span::new(file, line, 1));
        record.insert("tag".into(), json!("line"));
        record.insert("file_id".into(), json!(file));
        record
    })
}

/// Whether one box or insert holds all the text set from `begin` to `end`, whose lines are one file's.
fn in_a_box(analysis: &Analysis, begin: &Span, end: &Span) -> bool {
    let text = &analysis.facts.text;
    let set =
        |s: &crate::analysis::facts::Spot| s.span.file == begin.file && (begin.line..=end.line).contains(&s.span.line);
    let mut set = text.at.iter().enumerate().filter(|(_, s)| set(s)).map(|(i, _)| i);
    let Some(first) = set.next() else { return false };
    let last = set.next_back().unwrap_or(first);
    text.boxed.iter().chain(&text.inserts).any(|&(from, to)| from as usize <= first && last < to as usize)
}

fn slice_from(analysis: &Analysis, criteria: Vec<NodeId>, direction: Direction) -> Vec<Record> {
    let forward = direction == Direction::Forward;
    let bound = slice_bound(analysis, if forward { NodeId(u32::MAX) } else { slice_limit(analysis, &criteria) }, true);
    // An environment asked for is kept whole. So is the innermost one around what is asked for, which sets one formula
    // or list, and each set in a box (a float): all of it makes the box's size.
    let asked: BTreeSet<Span> = criteria.iter().filter_map(|&id| analysis.graph.vertex(id)).map(|v| v.span).collect();
    let holds = |(begin, end, _): &(Span, Span, String), at: &Span| {
        at.file == begin.file && (begin.line..=end.line).contains(&at.line)
    };
    let mut whole = if forward { Vec::new() } else { environments(analysis) };
    whole.retain(|env| asked.iter().any(|at| holds(env, at)));
    let innermost: BTreeSet<Span> =
        asked.iter().filter_map(|at| whole.iter().filter(|env| holds(env, at)).map(|env| env.0).next_back()).collect();
    whole
        .retain(|(begin, end, _)| asked.contains(begin) || innermost.contains(begin) || in_a_box(analysis, begin, end));
    let mut criteria = runs(analysis, &criteria);
    let kept = loop {
        let kept = analysis.graph.slice_until(criteria.iter().map(|&c| (c, None)), SLICE_EDGES, forward, &bound);
        // What a kept call wrote to a file the next run reads (`.aux`) depends on it too.
        let read = if forward { read_back(analysis, &kept) } else { Vec::new() };
        if read.is_empty() {
            break kept;
        }
        criteria.extend(read);
    };
    kept.into_iter()
        .filter_map(|id| {
            let vertex = analysis.graph.vertex(id)?;
            let mut record = place(analysis, vertex.span);
            record.insert("node".into(), json!(id));
            record.insert("tag".into(), json!(vertex.tag.as_str()));
            record.insert("name".into(), json!(vertex.render(&analysis.interner)));
            Some(record)
        })
        .chain(whole.iter().flat_map(|(begin, end, name)| {
            line_records(analysis, begin.file, begin.line, end.line).map(move |mut record| {
                record.insert("name".into(), json!(name));
                record
            })
        }))
        .collect()
}

/// The source the slice keeps, in the order the run read it: a file of the
/// same kind as the one sliced, which runs and gives the criterion the same
/// value.
///
/// Each kept line grows to the smallest brace-balanced region around it, so a multi-line definition comes out whole.
/// An `\input` line sits where its file became visible; a package's or class's lines are
/// represented by the line that loads it. Text is kept a line at a time, so everything the run
/// did on a kept line is part of the slice, and so are the frame (class, `document`, the end of
/// a plain run), the catcodes the lines were read under, and the surrounding environments.
pub fn reconstruct(analysis: &Analysis, slice: &[Record], source: &str) -> String {
    reconstruct_mapped(analysis, slice, source).0
}

/// [`reconstruct`], with the line of the document each line of it comes
/// from: `(file, line)`, `None` for one it adds.
pub fn reconstruct_mapped(analysis: &Analysis, slice: &[Record], source: &str) -> (String, Vec<Option<(String, u32)>>) {
    let mut nodes: BTreeSet<NodeId> = slice
        .iter()
        .filter_map(|record| record.get("node").and_then(Json::as_u64))
        .map(|node| NodeId(node as u32))
        .collect();
    let mut texts: BTreeMap<FileId, Vec<String>> = BTreeMap::new();
    texts.insert(analysis.main_file, source.lines().map(str::to_string).collect());
    let frame = frame(analysis, &texts[&analysis.main_file]);
    // The frame and an environment's end read what the whole run wrote (`\begin{document}` reads the
    // `.aux`): what stands after the slice is kept out of what they pull in.
    // The statement the run reached last in the document's own files runs to the next line of that file.
    let reach = |ids: &mut dyn Iterator<Item = NodeId>| {
        let main = analysis.main_file;
        let last = ids
            .filter_map(|id| Some((id, analysis.graph.vertex(id)?)))
            .filter(|(_, v)| inlined(analysis, v.span.file))
            .filter(|(_, v)| !(v.span.file == main && frame.ends.contains(&v.span.line)))
            // A key is made at its command's place when the run ends.
            .filter(|(_, v)| !(v.key && v.tag == crate::analysis::graph::VertexTag::VariableDefinition))
            .max_by_key(|(id, _)| *id);
        match last {
            Some((id, last)) => analysis
                .graph
                .vertices
                .iter_from(id.index())
                .position(|v| v.span.file == last.span.file && v.span.line > last.span.line)
                .map_or(NodeId(u32::MAX), |next| NodeId((id.0 + next as u32).saturating_sub(1))),
            None => NodeId(u32::MAX),
        }
    };
    // Trimmed, the frame keeps its lines but not what only `\begin{document}` reads (package hooks, `.aux`).
    // The document's catcode changes stay either way; a package's stay inside its load.
    let trim = analysis.settings.slice.trim;
    let construct = frame_construct(analysis, &frame);
    let loads = slice_bound(analysis, NodeId(u32::MAX), false).opaque;
    let from: Vec<NodeId> =
        frame.nodes.iter().copied().filter(|n| !trim || !construct.contains(n) && !loads.contains(n)).collect();
    let limit = reach(&mut nodes.iter().chain(&from).copied());
    nodes.extend(backward(analysis, &from, limit));
    let mut framing: BTreeMap<FileId, BTreeSet<u32>> = BTreeMap::new();
    for record in slice.iter().filter(|r| r.get("tag").and_then(Json::as_str) == Some("line")) {
        let (Some(file), Some(line)) =
            (record.get("file_id").and_then(Json::as_u64), record.get("line").and_then(Json::as_u64))
        else {
            continue;
        };
        if let Some((file, lines)) = home(analysis, file as FileId, line as u32, line as u32) {
            framing.entry(file).or_default().extend(lines);
        }
    }
    framing.entry(analysis.main_file).or_default().extend(frame.lines.iter().copied());
    framing.entry(analysis.main_file).or_default().extend(option_lines(analysis));
    // The magic comments pick the build (`% !TeX program = tex`): the slice asks for the same one.
    let magic = crate::plugins::magic::scan_with(source, &analysis.settings.magic);
    framing.entry(analysis.main_file).or_default().extend(magic.iter().map(|m| m.line as u32));
    let peeks = peeks(analysis);
    let written = Written::of(analysis);
    let lines = loop {
        let lines = kept_lines(analysis, &nodes, &peeks, &framing, &mut texts);
        let extra: Vec<NodeId> = on_kept_lines(analysis, &lines, &frame.ends, &loads)
            .into_iter()
            .chain(enclosing_environments(analysis, &lines))
            .chain(written_back(analysis, &written, &nodes))
            .filter(|node| !nodes.contains(node))
            .filter(|node| !trim || !construct.contains(node))
            .collect();
        let groups = enclosing_groups(analysis, &lines);
        let conditionals = enclosing_conditionals(analysis, &lines);
        let peeked = unanswered_peeks(analysis, &nodes, &peeks, &lines, &texts);
        let paragraphs = enclosing_paragraphs(analysis, &lines, &frame.lines);
        if extra.is_empty()
            && groups.is_empty()
            && conditionals.is_empty()
            && peeked.is_empty()
            && paragraphs.is_empty()
        {
            break lines;
        }
        for (file, line) in groups.into_iter().chain(conditionals).chain(peeked).chain(paragraphs) {
            framing.entry(file).or_default().insert(line);
        }
        let limit = reach(&mut nodes.iter().chain(&extra).copied());
        nodes.extend(extra.iter().copied());
        nodes.extend(backward(analysis, &extra, limit));
    };
    let lines = whole_inputs(analysis, lines, &mut texts);
    // Sorted by place in the main file: a main-file line by its number, an `\input` line by where its file appeared.
    let mut chunks: Vec<((u32, u32, u32), FileId, u32)> = Vec::new();
    for (&file, numbers) in &lines {
        let key = |line: u32| {
            if file == analysis.main_file {
                return (line, 0, 0);
            }
            match analysis.entry.get(file as usize).copied().flatten() {
                Some(entry) => (entry.line, entry.col, u32::from(file) + 1),
                None => (0, 0, u32::from(file) + 1),
            }
        };
        for &number in numbers {
            // An `\input` line whose file is inlined here is not run itself: it would read the file twice.
            if let Some(target) = input_stand_in(analysis, file, number)
                && lines.contains_key(&target)
            {
                continue;
            }
            chunks.push((key(number), file, number));
        }
    }
    chunks.sort_by_key(|(key, file, number)| (*key, *file, *number));
    let mut out = String::new();
    let mut origin = Vec::new();
    let mut current: Option<FileId> = None;
    let alone = analysis.settings.slice.standalone && !frame.class.is_empty();
    let stand_ins = if alone { stand_ins(analysis, &texts) } else { Default::default() };
    for (_, file, number) in chunks {
        let Some(line) = texts.get(&file).and_then(|t| t.get(number as usize - 1)) else {
            continue;
        };
        let line = stand_ins.get(&(file, number)).unwrap_or(line);
        if current != Some(file) && file != analysis.main_file {
            let _ = writeln!(out, "%% from {}", analysis.file_name(file));
            origin.push(None);
        }
        current = Some(file);
        let _ = writeln!(out, "{line}");
        origin.push(Some((analysis.file_name(file).to_string(), number)));
    }
    if !alone {
        return (out, origin);
    }
    let out = standalone(analysis, &out, &lines);
    let added = out.lines().count().saturating_sub(origin.len());
    (out, std::iter::repeat_n(None, added).chain(origin).collect())
}

/// An `\input` file whose code lines are all kept is read by its own load line, not inlined. Inner files first.
fn whole_inputs(
    analysis: &Analysis,
    mut lines: BTreeMap<FileId, BTreeSet<u32>>,
    texts: &mut BTreeMap<FileId, Vec<String>>,
) -> BTreeMap<FileId, BTreeSet<u32>> {
    let code = |line: &String| !line[..crate::engine::tex::comment_start(line).unwrap_or(line.len())].trim().is_empty();
    loop {
        let whole = lines.iter().find_map(|(&file, kept)| {
            let load = analysis.facts.loads.iter().find(|l| l.kind == LoadKind::Input && l.file == Some(file))?;
            let text = texts.get(&file)?;
            let nested =
                lines.keys().any(|&f| f != file && loaded_by(analysis, f).is_some_and(|l| l.span.file == file));
            let all = (1..=text.len() as u32).all(|n| kept.contains(&n) || !code(&text[n as usize - 1]));
            (file != analysis.main_file && !nested && all && inlined(analysis, load.span.file))
                .then_some((file, load.span))
        });
        let Some((file, at)) = whole else { return lines };
        if let std::collections::btree_map::Entry::Vacant(e) = texts.entry(at.file) {
            let Ok(text) = crate::project::overlay::read_to_string(Path::new(analysis.file_name(at.file))) else {
                return lines;
            };
            e.insert(text.lines().map(str::to_string).collect());
        }
        lines.remove(&file);
        lines.entry(at.file).or_default().insert(at.line);
    }
}

/// `slice.standalone`: the reconstruction as one file compiling in an empty directory. Local files go
/// in front as `filecontents*`; [`stand_ins`] has swapped the graphics.
fn standalone(analysis: &Analysis, text: &str, inlined: &BTreeMap<FileId, BTreeSet<u32>>) -> String {
    let main = analysis.main_path();
    let root = std::fs::canonicalize(main).ok().and_then(|p| Some(p.parent()?.to_path_buf())).unwrap_or_default();
    let local = |path: &Path| !installed(analysis, path);
    let written =
        |path: &Path| analysis.facts.written_files.iter().any(|w| Path::new(w).file_name() == path.file_name());
    // `filecontents` holds text: a picture that has no stand-in stays named, and TeX says it is missing.
    let picture = |path: &Path| {
        (analysis.facts.occurrences.iter())
            .any(|o| o.kind == OccKind::Graphics && o.detail.as_deref().is_some_and(|d| Path::new(d) == path))
    };
    let mut files = project_files(analysis, text);
    files.retain(|(path, _)| !picture(path));
    let mut head = String::new();
    let mut seen = BTreeSet::new();
    loop {
        for (path, relative) in std::mem::take(&mut files) {
            if !local(&path) || written(&path) || !seen.insert(relative.clone()) {
                continue;
            }
            let Ok(contents) = crate::project::overlay::read_to_string(&path) else { continue };
            let _ = writeln!(
                head,
                "\\begin{{filecontents*}}[overwrite]{{{}}}\n{}\n\\end{{filecontents*}}",
                relative.to_string_lossy(),
                contents.trim_end()
            );
        }
        // A file whose lines are in the text already needs no copy. One a copied file reads needs its own.
        let named = |name: &str| {
            let stem = name.strip_suffix(".tex").unwrap_or(name);
            text.contains(stem) || head.contains(stem)
        };
        files.extend(analysis.facts.loads.iter().filter(|load| named(&load.name)).filter_map(|load| {
            let file = load.file.filter(|f| !inlined.contains_key(f))?;
            let path = std::fs::canonicalize(analysis.file_name(file)).ok()?;
            let relative = path.strip_prefix(&root).map(Path::to_path_buf).ok()?;
            Some((path, relative)).filter(|(_, relative)| !seen.contains(relative))
        }));
        files.retain(|(path, _)| local(path) && !written(path));
        if files.is_empty() {
            break;
        }
    }
    head + text
}

/// The lines of `texts` with each graphic the run placed swapped for `example-image`, where its call spells the
/// file ([`Occurrence::arg`]). A command of the installation gets the original's size in the options before the
/// file. One the document defines takes arguments of its own, so only its file changes.
fn stand_ins(analysis: &Analysis, texts: &BTreeMap<FileId, Vec<String>>) -> HashMap<(FileId, u32), String> {
    let own = |name: Sym| analysis.facts.defs.iter().any(|d| d.name == name && analysis.project_file(d.span.file));
    // each with the file the run found
    let mut graphics: Vec<(Span, Span, &str)> = (analysis.facts.occurrences.iter())
        .filter(|o| o.kind == OccKind::Graphics)
        .filter_map(|o| {
            let (at, close) = o.arg.filter(|(at, close)| at.line == close.line)?;
            Some((at, close, o.detail.as_deref()?))
        })
        .collect();
    // Last first: an edit moves nothing before it.
    graphics.sort_by_key(|g| std::cmp::Reverse((g.0.file, g.0.line, g.0.col)));
    graphics.dedup_by_key(|g| (g.0, g.1));
    let mut out: HashMap<(FileId, u32), String> = HashMap::default();
    for (at, close, found) in graphics {
        let Some(line) = texts.get(&at.file).and_then(|t| t.get(at.line as usize - 1)) else { continue };
        let line = out.entry((at.file, at.line)).or_insert_with(|| line.clone());
        let (from, to) =
            (crate::engine::source::byte_of_col(line, at.col), crate::engine::source::byte_of_col(line, close.col));
        let Some(rest) = line.get(to..) else { continue };
        // The call as written before the file's argument: its command, a star, the options.
        let before = line.get(..from.saturating_sub(1)).unwrap_or_default();
        let call = before.trim_end();
        let (call, options) = match call.strip_suffix(']').and_then(|c| c.rsplit_once('[')) {
            Some((call, options)) => (call.trim_end(), options),
            None => (call, ""),
        };
        let name = call.trim_end_matches('*').rsplit_once('\\').map_or("", |n| n.1);
        let Some(sized) = example_image(Path::new(found), options) else { continue };
        *line = match analysis.interner.lookup(name).filter(|n| !name.is_empty() && !own(*n)) {
            Some(_) => format!("{call}[{sized}]{{example-image{rest}"),
            None => format!("{before}{{example-image{rest}"),
        };
    }
    out
}

/// The options that draw `example-image` as large as `file` with `options`:
/// its natural size as the bounding box, a trim as the viewport it leaves,
/// and no page, since the example has one.
fn example_image(path: &Path, options: &str) -> Option<String> {
    let bytes = crate::util::read(path).ok()?;
    let pdf = bytes.starts_with(b"%PDF");
    let mut keys: Vec<(String, String)> = options
        .split(',')
        .filter_map(|o| {
            let (k, v) = o.split_once('=').unwrap_or((o, ""));
            (!k.trim().is_empty()).then(|| (k.trim().to_string(), v.trim().to_string()))
        })
        .collect();
    let page = keys.iter().find(|(k, _)| k == "page").and_then(|(_, v)| v.parse().ok()).unwrap_or(1);
    // also the resolution assumed for a raster image that names none
    const BP_PER_INCH: i64 = 72;
    let (w, h) = match pdf {
        true => crate::engine::pdfbox::page_box(&bytes, "crop", page)?,
        false => crate::engine::pdfbox::raster_size(&bytes, BP_PER_INCH)?,
    };
    // The box in scaled points, as the engine measures the file itself.
    let bb = format!("bb=0 0 {w}sp {h}sp");
    let bp = |sp: i64| sp as f64 / crate::engine::value::UNIT as f64 * BP_PER_INCH as f64 / 72.27;
    let (w, h) = (bp(w), bp(h));
    keys.retain(|(k, _)| k != "page");
    for (k, v) in &mut keys {
        if k != "trim" {
            continue;
        }
        let t: Vec<f64> = v.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        let [l, b, r, top] = t[..] else { return None };
        (*k, *v) = ("viewport".into(), format!("{l} {b} {} {}", w - r, h - top));
    }
    let rest: Vec<String> = keys.into_iter().map(|(k, v)| if v.is_empty() { k } else { format!("{k}={v}") }).collect();
    Some(std::iter::once(bb).chain(rest).collect::<Vec<_>>().join(","))
}

/// Project files a reconstruction needs beside it: local packages and classes, and the graphics and
/// bibliographies it names, each at the path an exported project keeps it (relative to the main file).
/// Only files the text names are listed, so a slice that never reaches a figure does not pull its image, and only
/// the project's own: a slice is made to be passed on, and a document can name any file of its reader.
pub fn project_files(analysis: &Analysis, text: &str) -> Vec<(PathBuf, PathBuf)> {
    let main_dir = analysis.main_path().parent().unwrap_or_else(|| Path::new(""));
    let local =
        |path: &Path| !installed(analysis, path) && crate::project::paths::of_project(analysis.main_path(), path);
    // Both sides canonical: `-f paper.tex` has folder `""`, and its copy is named by the absolute path.
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let main_abs = canonical(if main_dir.as_os_str().is_empty() { Path::new(".") } else { main_dir });
    let relative_to_main = |path: &Path| -> PathBuf {
        (canonical(path).strip_prefix(&main_abs).map(Path::to_path_buf))
            .unwrap_or_else(|_| PathBuf::from(path.file_name().unwrap_or_default()))
    };
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
    let mut out = Vec::new();
    for load in &analysis.facts.loads {
        if !matches!(load.kind, LoadKind::Package | LoadKind::Class | LoadKind::Inherited) {
            continue;
        }
        let Some(path) = load.path.as_deref().map(Path::new) else { continue };
        if !local(path) || !text.contains(&load.name) || !seen.insert(canonical(path)) {
            continue;
        }
        out.push((path.to_path_buf(), relative_to_main(path)));
    }
    for occurrence in &analysis.facts.occurrences {
        if !matches!(occurrence.kind, OccKind::Graphics | OccKind::Bibliography | OccKind::BibStyle) {
            continue;
        }
        for key in occurrence.key.split(',').map(str::trim).filter(|k| !k.is_empty()) {
            // a picture's key is the file TeX found: the text may leave out its folder (`\graphicspath`) and extension
            let (found, spelled) = match occurrence.kind {
                OccKind::Bibliography => (main_dir.join(format!("{key}.bib")), Some(key)),
                OccKind::BibStyle => (main_dir.join(format!("{key}.bst")), Some(key)),
                _ => (
                    occurrence.detail.as_deref().map_or_else(|| main_dir.join(key), PathBuf::from),
                    Path::new(key).file_stem().and_then(|stem| stem.to_str()),
                ),
            };
            if !spelled.is_some_and(|name| text.contains(name)) || !found.is_file() || !local(&found) {
                continue;
            }
            if seen.insert(canonical(&found)) {
                let relative = relative_to_main(&found);
                out.push((found, relative));
            }
        }
    }
    out
}

/// What every run of the main file needs whatever the criterion: its class, `document`
/// environment, identification (for a package or class), catcodes it changes, and what ends the run.
struct Frame {
    nodes: Vec<NodeId>,
    lines: Vec<u32>,
    /// The lines that end the run.  What they read is kept out of the slice:
    /// nothing after the criterion can change what it printed.
    ends: Vec<u32>,
    /// How many columns `\begin{document}` takes, by its span.
    widths: BTreeMap<Span, u32>,
    /// The lines that load the class: none in plain TeX or a package.
    class: Vec<u32>,
}

fn frame(analysis: &Analysis, main: &[String]) -> Frame {
    let main_file = analysis.main_file;
    let here = || analysis.facts.occurrences.iter().filter(move |o| o.span.file == main_file);
    let document = |o: &&crate::analysis::facts::Occurrence| o.key == "document";
    let widths = here()
        .filter(|o| o.kind == OccKind::BeginEnvironment && document(o))
        .map(|o| (o.span, format!("\\begin{{{}}}", o.key).len() as u32))
        .collect();
    let nodes: Vec<NodeId> = here()
        .filter(|o| match o.kind {
            OccKind::Catcode | OccKind::Identification => true,
            OccKind::BeginEnvironment => document(o),
            _ => false,
        })
        .map(|o| o.node)
        .collect();
    let mut lines: Vec<u32> = analysis
        .facts
        .loads
        .iter()
        .filter(|load| load.kind == LoadKind::Class && load.span.file == main_file)
        .map(|load| load.span.line)
        .collect();
    let mut ends: Vec<u32> =
        here().filter(|o| o.kind == OccKind::EndEnvironment && document(o)).map(|o| o.span.line).collect();
    let library = analysis.files.get(main_file as usize).is_some_and(|f| f.kind.is_package());
    if lines.is_empty()
        && ends.is_empty()
        && !library
        && let Some(last) = main.iter().rposition(|line| !line.split('%').next().unwrap_or_default().trim().is_empty())
    {
        ends.push(last as u32 + 1);
    }
    let class = lines.clone();
    // A run that never reached `\end{document}` says nothing about what
    // follows where it stopped: the whole file stays.
    if !class.is_empty() && ends.is_empty() {
        lines.extend(1..=main.len() as u32);
    }
    lines.extend(ends.iter().copied());
    Frame { nodes, lines, ends, widths, class }
}

/// A package or a class sliced on its own: the lines that declare its
/// options and what of its own reads them (`\ProcessOptions`).  Its options
/// are its input, and a real caller passes some this run never saw.
fn option_lines(analysis: &Analysis) -> Vec<u32> {
    let main = analysis.main_file;
    if !analysis.files.get(main as usize).is_some_and(|f| f.kind.is_package()) {
        return Vec::new();
    }
    let options: Vec<NodeId> =
        analysis.facts.defs.iter().filter(|d| d.tag == "option" && d.span.file == main).map(|d| d.node).collect();
    let bound = crate::analysis::graph::SliceBound {
        limit: NodeId(u32::MAX),
        home: Default::default(),
        opaque: Default::default(),
    };
    analysis
        .graph
        .slice_until(options.into_iter().map(|c| (c, None)), SLICE_EDGES, true, &bound)
        .into_iter()
        .filter_map(|id| analysis.graph.vertex(id))
        .filter(|v| straight(analysis, v) && v.span.file == main)
        .map(|v| v.span.line)
        .collect()
}

/// Everything the run did on a kept line, read from the file itself rather
/// than produced by an expansion.
///
/// So is what the calls there read in their bodies (`\maketitle`'s `\@title`), except inside `opaque` ones.
fn on_kept_lines(
    analysis: &Analysis,
    lines: &BTreeMap<FileId, BTreeSet<u32>>,
    ends: &[u32],
    opaque: &crate::fixed::HashSet<NodeId>,
) -> Vec<NodeId> {
    let main = analysis.main_file;
    let mut kept: Vec<bool> = Vec::with_capacity(analysis.graph.vertices.len());
    // A body vertex comes after its call.
    for (id, v) in analysis.graph.vertices.iter().enumerate() {
        // A token a library macro expands (`\state` inside `\typeout`) is
        // read on its line too, so not only straight vertices count.
        let own = !(v.span.file == main && ends.contains(&v.span.line))
            && lines.get(&v.span.file).is_some_and(|kept| kept.contains(&v.span.line));
        // What stands in the document after a call and its arguments is in no body the call ran: it only looked there.
        let beyond = |w: NodeId| {
            let call = analysis.graph.vertices[w.index()].span;
            call.file == v.span.file
                && inlined(analysis, call.file)
                && v.span.line > analysis.graph.extent(call).unwrap_or(call.line).max(call.line)
        };
        let called = v.within.is_some_and(|w| !opaque.contains(&w) && kept.get(w.index()) == Some(&true) && !beyond(w));
        kept.push(own || called && !opaque.contains(&NodeId::at(id)));
    }
    (0..kept.len()).filter(|&i| kept[i]).map(NodeId::at).collect()
}

/// Who wrote what the run reads back: each line of a file the build writes itself (`.aux`, `.toc`), with the
/// calls of the document's own files whose `\write` holds it.
struct Written<'a> {
    /// What the last run read, by file.
    lines: BTreeMap<FileId, Vec<&'a str>>,
    /// Each write of the document's ([`bare`]) and its call.
    writes: Vec<(String, Span)>,
}

impl<'a> Written<'a> {
    fn of(analysis: &'a Analysis) -> Self {
        // The run before the last wrote what the last one read.
        let runs = &analysis.written_runs;
        let read = runs.len().checked_sub(2).map_or(&analysis.written, |last| &runs[last]);
        let wrote = |file: usize| {
            let path = Path::new(analysis.file_name(file as FileId));
            let ours = |name: &str| Path::new(name).file_name() == path.file_name();
            analysis.facts.written_files.iter().any(|name| ours(name)).then(|| {
                let text = read.iter().find(|(name, _)| ours(name)).and_then(|(_, text)| text.as_deref());
                (file as FileId, text.map(|t| t.lines().collect()).unwrap_or_default())
            })
        };
        let writes = analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Write);
        Written {
            lines: (0..analysis.files.len()).filter_map(wrote).collect(),
            writes: writes
                .filter_map(|o| Some((bare(&o.key), o.call?.1)))
                .filter(|(_, call)| inlined(analysis, call.file))
                .collect(),
        }
    }

    /// The calls that wrote `line` of `file`: those with a write that holds the line's known text in order. A line
    /// no write holds may come from any of them.
    fn writers(&self, file: FileId, line: u32) -> BTreeSet<Span> {
        let text = self.lines.get(&file).and_then(|l| l.get(line as usize - 1)).copied().unwrap_or_default();
        let code = bare(&text[..crate::engine::tex::comment_start(text).unwrap_or(text.len())]);
        let holds = |write: &str| {
            let known = code.split(crate::engine::tex::is_unknown_char).filter(|part| !part.is_empty());
            known.into_iter().try_fold(write, |rest, part| Some(rest.split_once(part)?.1)).is_some()
        };
        let known = code.contains(|c| !crate::engine::tex::is_unknown_char(c));
        let from: BTreeSet<Span> =
            self.writes.iter().filter(|(write, _)| known && holds(write)).map(|(_, call)| *call).collect();
        if from.is_empty() { self.writes.iter().map(|(_, call)| *call).collect() } else { from }
    }
}

/// `text` as a write's record and a file's line both spell it: without spaces, braces and escape characters.
fn bare(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace() && !matches!(c, '{' | '}' | '\\')).collect()
}

/// The vertices the run read straight from the document at one of `calls`.
fn called_at(analysis: &Analysis, calls: &BTreeSet<Span>) -> Vec<NodeId> {
    (0..analysis.graph.vertices.len())
        .map(NodeId::at)
        .filter(|&id| straight(analysis, &analysis.graph.vertices[id.index()]))
        .filter(|&id| calls.contains(&analysis.graph.vertices[id.index()].span))
        .collect()
}

/// The writes a kept line read back depends on: a vertex of a file the run
/// wrote itself (the `.aux`) stands for the calls that wrote its line.
/// The run before wrote the whole file, so a write after the reader counts.
fn written_back(analysis: &Analysis, written: &Written, nodes: &BTreeSet<NodeId>) -> Vec<NodeId> {
    let lines: BTreeSet<(FileId, u32)> = nodes
        .iter()
        .filter_map(|&id| analysis.graph.vertex(id))
        .filter(|v| written.lines.contains_key(&v.span.file))
        .map(|v| (v.span.file, v.span.line))
        .collect();
    let calls: BTreeSet<Span> = lines.into_iter().flat_map(|(file, line)| written.writers(file, line)).collect();
    if calls.is_empty() { Vec::new() } else { called_at(analysis, &calls) }
}

/// The other way round: what the run read back of the lines a call among `kept` wrote, without what is in `kept`.
fn read_back(analysis: &Analysis, kept: &[NodeId]) -> Vec<NodeId> {
    let written = Written::of(analysis);
    let have: BTreeSet<NodeId> = kept.iter().copied().collect();
    let calls: BTreeSet<Span> = kept.iter().filter_map(|&id| analysis.graph.vertex(id)).map(|v| v.span).collect();
    let mut read: BTreeMap<(FileId, u32), Vec<NodeId>> = BTreeMap::new();
    for (id, v) in analysis.graph.vertices.iter().enumerate() {
        if written.lines.contains_key(&v.span.file) && !have.contains(&NodeId::at(id)) {
            read.entry((v.span.file, v.span.line)).or_default().push(NodeId::at(id));
        }
    }
    read.retain(|&(file, line), _| written.writers(file, line).iter().any(|call| calls.contains(call)));
    read.into_values().flatten().collect()
}

/// Both ends of every environment that holds a kept line: a line kept
/// without the environment around it runs outside the group the environment
/// opens, and without whatever its `\begin` sets up.
fn enclosing_environments(analysis: &Analysis, lines: &BTreeMap<FileId, BTreeSet<u32>>) -> Vec<NodeId> {
    let mut out = Vec::new();
    for (&file, kept) in lines {
        for (begin, end) in environment_pairs(analysis, file) {
            if kept.range(begin.span.line..=end.span.line).next().is_some() {
                out.extend([begin.node, end.node]);
            }
        }
    }
    out
}

/// The `\begin`/`\end` pairs of `file`, matched by name.
fn environment_pairs(
    analysis: &Analysis,
    file: FileId,
) -> Vec<(&crate::analysis::facts::Occurrence, &crate::analysis::facts::Occurrence)> {
    let mut open: Vec<&crate::analysis::facts::Occurrence> = Vec::new();
    let mut marks: Vec<&crate::analysis::facts::Occurrence> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.span.file == file && matches!(o.kind, OccKind::BeginEnvironment | OccKind::EndEnvironment))
        .collect();
    marks.sort_by_key(|o| (o.span.line, o.span.col));
    let mut out = Vec::new();
    for mark in marks {
        if mark.kind == OccKind::BeginEnvironment {
            open.push(mark);
            continue;
        }
        let Some(at) = open.iter().rposition(|b| b.key == mark.key) else { continue };
        out.push((open[at], mark));
        open.truncate(at);
    }
    out
}

/// Both ends of every `\begingroup … \endgroup` that holds a kept line and
/// is not kept whole yet: without them what the group rolls back would stay.
fn enclosing_groups(analysis: &Analysis, lines: &BTreeMap<FileId, BTreeSet<u32>>) -> Vec<(FileId, u32)> {
    let mut out = Vec::new();
    for (open, close) in &analysis.facts.groups {
        let Some(kept) = lines.get(&open.file) else { continue };
        if kept.range(open.line..=close.line).next().is_none() {
            continue;
        }
        for line in [open.line, close.line] {
            if !kept.contains(&line) {
                out.push((open.file, line));
            }
        }
    }
    out
}

/// Every line of a paragraph that a kept line sets a character of: TeX
/// breaks a paragraph into lines as a whole, so where a character lands
/// depends on all of it.  The paragraphs are the run's ([`paragraphs`]), each the
/// lines of its file from its first character to its last.
fn enclosing_paragraphs(
    analysis: &Analysis,
    lines: &BTreeMap<FileId, BTreeSet<u32>>,
    frame: &[u32],
) -> Vec<(FileId, u32)> {
    let text = &analysis.facts.text;
    // A space shows only when its glue stays (tex.web § 816): one a
    // paragraph's end removes is no part of it.
    let shows = |s: &crate::analysis::facts::Spot, c: char| {
        !c.is_whitespace() || analysis.facts.kept_spaces.contains_key(&s.span)
    };
    // The frame's lines are kept whatever the criterion.
    let mine = |s: &crate::analysis::facts::Spot| !(s.span.file == analysis.main_file && frame.contains(&s.span.line));
    // Per paragraph: its lines by file, and whether a kept line sets a character of it.
    type Lines = BTreeMap<FileId, (u32, u32)>;
    let mut spans: BTreeMap<usize, (Lines, bool)> = BTreeMap::new();
    for ((of, spot), c) in paragraphs(text).into_iter().zip(&text.at).zip(text.chars.chars()) {
        if !shows(spot, c) || !inlined(analysis, spot.span.file) {
            continue;
        }
        let (files, touched) = spans.entry(of).or_default();
        let line = spot.span.line;
        let range = files.entry(spot.span.file).or_insert((line, line));
        *range = (range.0.min(line), range.1.max(line));
        *touched |= mine(spot) && lines.get(&spot.span.file).is_some_and(|k| k.contains(&line));
    }
    let mut out = Vec::new();
    for (&file, &(a, b)) in spans.values().filter(|p| p.1).flat_map(|p| &p.0) {
        let kept = lines.get(&file);
        out.extend((a..=b).filter(|l| !kept.is_some_and(|k| k.contains(l))).map(|l| (file, l)));
    }
    out
}

/// The paragraph of each character. What is set into a box register or an insert (a float, a footnote) is set apart
/// from the paragraph it stands in, which goes on after it: TeX saves its list on the nest (tex.web § 216).
fn paragraphs(text: &crate::analysis::facts::Text) -> Vec<usize> {
    let mut apart: Vec<(u32, u32)> =
        text.boxed.iter().chain(&text.inserts).copied().filter(|(from, to)| from < to).collect();
    apart.sort_unstable_by_key(|&(from, to)| (from, std::cmp::Reverse(to)));
    let (mut apart, mut ends) = (apart.into_iter().peekable(), text.pars.iter().peekable());
    let begins = |at: u32| text.par_starts.binary_search_by_key(&at, |s| s.0).is_ok();
    let mut last = 0;
    let mut next = || {
        last += 1;
        last
    };
    // The lists being built: the page, then each box in it, with its end and its paragraph.
    let mut lists = vec![(u32::MAX, 0)];
    (0..text.at.len() as u32)
        .map(|i| {
            let ended = std::iter::from_fn(|| ends.next_if(|&&end| end <= i)).last() == Some(&i);
            let was = lists.len();
            while lists.last().is_some_and(|list| list.0 <= i) {
                lists.pop();
            }
            // Right after a box, the end may be the one of the box's last paragraph.
            if ended && (lists.len() == was || begins(i)) {
                lists.last_mut().expect("the page").1 = next();
            }
            while let Some((_, to)) = apart.next_if(|a| a.0 <= i) {
                lists.push((to, next()));
            }
            lists.last().expect("the page").1
        })
        .collect()
}

/// The lines of each conditional the slice holds a part of: where its `\if`, an `\else` or its `\fi` is kept, all of
/// these are, since one alone skips other text or is an error. A line of an arm the run took alone needs none of them,
/// a line of an undecided one all. A library's conditionals are kept whole, since who loads it decides what they take.
fn enclosing_conditionals(analysis: &Analysis, lines: &BTreeMap<FileId, BTreeSet<u32>>) -> Vec<(FileId, u32)> {
    let library = analysis.files.get(analysis.main_file as usize).is_some_and(|f| f.kind.is_package());
    let kept = |at: &(FileId, u32)| lines.get(&at.0).is_some_and(|kept| kept.contains(&at.1));
    let mut out = Vec::new();
    for cond in &analysis.facts.conditionals {
        let Some(fi) = cond.fi.filter(|_| inlined(analysis, cond.at.file)) else { continue };
        let whole = || (cond.at.line..=fi.line).map(|line| (cond.at.file, line));
        let marks = || [cond.at, fi].into_iter().chain(cond.arms.iter().copied()).map(|s| (s.file, s.line));
        if marks().any(|at| kept(&at)) || (library || cond.undecided) && whole().any(|at| kept(&at)) {
            let part: Vec<_> = if library { whole().collect() } else { marks().collect() };
            out.extend(part.into_iter().filter(|at| !kept(at)));
        }
    }
    out
}

/// The lines each file keeps for `nodes`: a line of a package or a class
/// stands for the line that loads it, and every kept line is grown until its
/// braces balance.  `texts` gathers the text of every file that keeps a line.
fn kept_lines(
    analysis: &Analysis,
    nodes: &BTreeSet<NodeId>,
    peeks: &crate::fixed::HashSet<NodeId>,
    framing: &BTreeMap<FileId, BTreeSet<u32>>,
    texts: &mut BTreeMap<FileId, Vec<String>>,
) -> BTreeMap<FileId, BTreeSet<u32>> {
    let mut wanted = framing.clone();
    for &node in nodes.iter().filter(|node| !peeks.contains(node)) {
        let Some(vertex) = analysis.graph.vertex(node) else { continue };
        let line = vertex.span.line;
        // A command whose arguments ran past its own line keeps them all.
        let last = analysis.graph.extent(vertex.span).unwrap_or(line).max(line);
        let Some((file, lines)) = home(analysis, vertex.span.file, line, last) else { continue };
        wanted.entry(file).or_default().extend(lines);
    }
    let mut out = BTreeMap::new();
    for (file, lines) in wanted {
        if let std::collections::btree_map::Entry::Vacant(e) = texts.entry(file) {
            let Ok(text) = crate::project::overlay::read_to_string(Path::new(analysis.file_name(file))) else {
                continue;
            };
            e.insert(text.lines().map(str::to_string).collect());
        }
        let text: Vec<&str> = texts[&file].iter().map(String::as_str).collect();
        out.insert(file, balanced_lines(&text, &lines));
    }
    out
}

/// Tokens of the document only looked at by a lookahead made elsewhere
/// (`\@ifnextchar` lets `\@let@token` to the next token): what the peek
/// reads is whichever token comes next, not the line it stands on.
fn peeks(analysis: &Analysis) -> crate::fixed::HashSet<NodeId> {
    let graph = &analysis.graph;
    (0..graph.vertices.len())
        .map(NodeId::at)
        .flat_map(|from| graph.outgoing(from).iter().map(move |&(to, kind)| (from, to, kind)))
        .filter(|&(from, to, kind)| {
            let (by, read) = (&graph.vertices[from.index()], &graph.vertices[to.index()]);
            kind.intersects(EdgeKind::DEFINED_BY)
                && by.tag == crate::analysis::graph::VertexTag::VariableDefinition
                && read.tag == crate::analysis::graph::VertexTag::Use
                && straight(analysis, read)
                && (by.span.file, by.span.line) != (read.span.file, read.span.line)
                && inlined(analysis, read.span.file)
        })
        .map(|(_, to, _)| to)
        .collect()
}

/// The lines of the peeked tokens whose place the slice gives to a token
/// that may answer the peek differently.  A macro call answers it like any
/// other: a lookahead tests for a character or an implicit one, never for
/// one particular macro (a convention).
fn unanswered_peeks(
    analysis: &Analysis,
    nodes: &BTreeSet<NodeId>,
    peeks: &crate::fixed::HashSet<NodeId>,
    lines: &BTreeMap<FileId, BTreeSet<u32>>,
    texts: &BTreeMap<FileId, Vec<String>>,
) -> Vec<(FileId, u32)> {
    let call_at = |file: FileId, line: u32, col: u32| {
        let text = texts.get(&file).and_then(|t| t.get(line as usize - 1)).map_or("", String::as_str);
        let starts = text.get(col as usize - 1..).is_some_and(|rest| {
            rest.strip_prefix('\\').is_some_and(|r| r.starts_with(|c: char| c.is_ascii_alphabetic()))
        });
        starts
            && analysis.graph.vertices.iter().any(|v| {
                straight(analysis, v)
                    && v.tag == crate::analysis::graph::VertexTag::MacroCall
                    && (v.span.file, v.span.line, v.span.col) == (file, line, col)
            })
    };
    nodes
        .iter()
        .filter(|node| peeks.contains(node))
        .filter_map(|&node| analysis.graph.vertex(node).map(|v| v.span))
        .filter(|span| !lines.get(&span.file).is_some_and(|kept| kept.contains(&span.line)))
        .filter(|span| {
            let next = lines.get(&span.file).and_then(|kept| {
                kept.range(span.line + 1..).find_map(|&line| {
                    let text = texts.get(&span.file)?.get(line as usize - 1)?;
                    let code = &text[..crate::engine::tex::comment_start(text).unwrap_or(text.len())];
                    let col = code.len() - code.trim_start().len();
                    (!code.trim().is_empty()).then_some((line, col as u32 + 1))
                })
            });
            !(call_at(span.file, span.line, span.col) && next.is_some_and(|(line, col)| call_at(span.file, line, col)))
        })
        .map(|span| (span.file, span.line))
        .collect()
}

/// Where lines `first..=last` of `file` go: in place for the main file or an `\input` it inlines,
/// else at the line that loads it (a package's or class's lines only make sense inside it), nowhere if the run began with it loaded.
fn home(analysis: &Analysis, file: FileId, first: u32, last: u32) -> Option<(FileId, Vec<u32>)> {
    if inlined(analysis, file) {
        return Some((file, (first..=last).collect()));
    }
    let load = loaded_by(analysis, file)?;
    // A load made under a call of the document's own (`\usetikzlibrary`) stands at that call.
    let at = load.call.filter(|call| call.file != file && inlined(analysis, call.file)).unwrap_or(load.span);
    home(analysis, at.file, at.line, at.line)
}

/// The file an `\input` at `(file, line)` reads, when inlined there rather than represented by its load line
/// (running both would read it twice).
fn input_stand_in(analysis: &Analysis, file: FileId, line: u32) -> Option<FileId> {
    analysis.facts.loads.iter().find_map(|load| {
        (load.kind == LoadKind::Input && load.span.file == file && load.span.line == line)
            .then_some(load.file)
            .flatten()
            .filter(|&target| inlined(analysis, target))
    })
}

fn loaded_by(analysis: &Analysis, file: FileId) -> Option<&Load> {
    analysis.facts.loads.iter().find(|load| load.file == Some(file) && load.span.file != file)
}

/// Whether the run read `v` straight from its file: no expansion made it,
/// or, in an `\input` file, only the library macro that reads the file.
fn straight(analysis: &Analysis, v: &crate::analysis::graph::Vertex) -> bool {
    let input = v.span.file != analysis.main_file && inlined(analysis, v.span.file);
    v.within.and_then(|w| analysis.graph.vertex(w)).is_none_or(|w| input && !inlined(analysis, w.span.file))
}

/// Whether `path` lies in a TeX tree of the installation.
fn installed(analysis: &Analysis, path: &Path) -> bool {
    analysis.distribution.roots.iter().any(|root| path.starts_with(root))
}

/// Whether a file's own lines go into the reconstruction: the main file and what it reads as input,
/// not packages or classes. Not build-written files (`.aux`, `.toc`): the slice's build writes them again.
fn inlined(analysis: &Analysis, file: FileId) -> bool {
    if file != analysis.main_file && analysis.settings.load.is_build_file(Path::new(analysis.file_name(file))) {
        return false;
    }
    let mut file = file;
    for _ in 0..analysis.files.len() {
        if file == analysis.main_file {
            return true;
        }
        // An installed file stands at its load, also one read as input (`\DocumentMetadata`'s): its code is no document's.
        if installed(analysis, Path::new(analysis.file_name(file))) {
            return false;
        }
        let Some(load) = loaded_by(analysis, file) else { return false };
        if matches!(load.kind, LoadKind::Package | LoadKind::Class | LoadKind::Inherited) {
            return false;
        }
        file = load.span.file;
    }
    false
}

/// The wanted lines grown until their braces balance: for each one, the
/// smallest run of lines around it that begins and ends at brace depth zero.
///
/// Only braces count: a macro that opens a `\begingroup` and leaves its `\endgroup` to another
/// would drag the rest of the file into every slice below it.
fn balanced_lines(text: &[&str], wanted: &BTreeSet<u32>) -> BTreeSet<u32> {
    let mut before = Vec::with_capacity(text.len());
    let mut depth = 0i32;
    for line in text {
        before.push(depth);
        depth += brace_delta(line);
    }
    let after = |i: usize| before.get(i + 1).copied().unwrap_or(depth);
    let mut out = BTreeSet::new();
    for &number in wanted {
        let Some(i) = (number as usize).checked_sub(1) else { continue };
        if i >= before.len() {
            continue;
        }
        let lo = (0..=i).rev().find(|&j| before[j] == 0).unwrap_or(0);
        let hi = (i..before.len()).find(|&k| after(k) == 0).unwrap_or(before.len() - 1);
        out.extend((lo..=hi).map(|j| j as u32 + 1));
    }
    out
}

/// How much one line changes the brace depth: `\{` is no group, and a
/// comment adds nothing (The TeXbook, ch. 2).
fn brace_delta(line: &str) -> i32 {
    let code = &line[..crate::engine::tex::comment_start(line).unwrap_or(line.len())];
    let mut delta = 0;
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '{' => delta += 1,
            '}' => delta -= 1,
            _ => {}
        }
    }
    delta
}

/// Records in the order the run meets them, the document's own first.
pub fn in_document_order(analysis: &Analysis, records: &mut [Record]) {
    let main = analysis.file_name(analysis.main_file).to_string();
    records.sort_by_key(|record| {
        let path = record.get("file").and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let line = record.get("line").and_then(serde_json::Value::as_u64).unwrap_or(0);
        let col = record.get("col").and_then(serde_json::Value::as_u64).unwrap_or(0);
        (u8::from(!main.ends_with(&path)), path, line, col)
    });
}

/// Whether `name` now means `\iftrue` or `\iffalse`: a switch's value.
fn switch_truth(analysis: &Analysis, name: Sym) -> Option<&'static str> {
    match analysis.env.meaning(name).prim() {
        Some(crate::engine::builtins::Primitive::If(crate::engine::builtins::Cond::True)) => Some("true"),
        Some(crate::engine::builtins::Primitive::If(crate::engine::builtins::Cond::False)) => Some("false"),
        _ => None,
    }
}

/// A macro that only expands to `\iftrue` or `\iffalse`: a toggle (etoolbox's `\newtoggle`).
fn macro_switch(analysis: &Analysis, def: &crate::analysis::facts::Definition) -> Option<&'static str> {
    let mac = def.mac.as_ref().filter(|mac| mac.arity() == 0)?;
    match &mac.replacement_text[..] {
        [one] => switch_truth(analysis, one.cs()?),
        _ => None,
    }
}

/// Whether `def` declares a toggle (etoolbox's `\newtoggle`): a macro that selects one of two arguments.
fn declares_toggle(analysis: &Analysis, def: &crate::analysis::facts::Definition) -> bool {
    let by = analysis.interner.name(def.by);
    (by.starts_with("new") || by.starts_with("provide")) && def.mac.as_ref().is_some_and(|m| m.is_toggle())
}

/// The value of a toggle, by the argument it selects.
fn toggle_truth(analysis: &Analysis, name: Sym) -> Option<&'static str> {
    let (_, pick) = analysis.env.meaning(name).as_macro()?.selects()?;
    Some(if pick? == 1 { "true" } else { "false" })
}

pub fn switches(analysis: &Analysis, all: bool) -> Vec<Record> {
    let main = analysis.main_file;
    let governs = governed_counts(analysis, all);
    let mut out = Vec::new();
    let mut seen: BTreeMap<String, ()> = BTreeMap::new();
    for def in &analysis.facts.defs {
        let name = analysis.interner.name(def.name);
        let dialect = analysis.interner.name(def.by);
        let toggle = declares_toggle(analysis, def);
        let truth = match &def.mac {
            Some(_) if toggle => toggle_truth(analysis, def.name),
            Some(_) => macro_switch(analysis, def),
            None => switch_truth(analysis, def.name),
        };
        if def.mac.is_some() && truth.is_none() && !toggle {
            continue;
        }
        // A `\newif` conditional, or any name meaning `\iftrue` or `\iffalse` (`\let\my@ifdraft\iffalse`).
        let declared = (dialect.starts_with("new") || dialect.starts_with("provide"))
            && (name.starts_with("if") || dialect.contains("if"));
        if truth.is_none() && !declared && !toggle {
            continue;
        }
        if !all && def.span.file != main {
            continue;
        }
        if seen.insert(name.to_string(), ()).is_some() {
            continue;
        }
        let value = truth.unwrap_or("undecided");
        let mut record = place(analysis, def.span);
        record.insert("tag".into(), json!("switch"));
        record.insert("name".into(), json!(analysis.interner.cs(def.name)));
        record.insert("by".into(), json!(format!("\\{dialect}")));
        record.insert("value".into(), json!(value));
        record.insert("governs".into(), json!(governs.get(&def.name).unwrap_or(&0)));
        out.push(record);
    }
    for load in &analysis.facts.loads {
        if load.options.is_empty() || (!all && load.span.file != main) {
            continue;
        }
        let mut record = place(analysis, load.span);
        record.insert("tag".into(), json!("option"));
        record.insert("name".into(), json!(load.name.clone()));
        record.insert("by".into(), json!(load.kind.as_str()));
        record.insert("value".into(), json!(load.options.join(", ")));
        // what the load passed: a later `\KOMAoptions`/`\hypersetup` can change a key option, so no value in effect
        record.insert("detail".into(), json!("given at load"));
        out.push(record);
    }
    // What a setter called later set (`\KOMAoptions{paper=letter}`, `\hypersetup`): the keys of a package's
    // options its call looked up ([`crate::analysis::facts::Facts::reads`]), one row per call and package
    let mut later: BTreeMap<(Span, Sym, String), Vec<&str>> = BTreeMap::new();
    let mut offered: BTreeMap<String, Vec<(String, Option<String>)>> = BTreeMap::new();
    for &(call, at, read) in &analysis.facts.reads {
        let Some((_, _, key)) = key_store(analysis, analysis.interner.name(read)) else { continue };
        let def = analysis.facts.defs.iter().find(|d| d.name == read);
        let Some(package) = def.and_then(|d| d.package).map(|p| analysis.interner.name(p).to_string()) else {
            continue;
        };
        let options = offered.entry(package.clone()).or_insert_with(|| package_options(analysis, &package));
        if (!all && at.file != main) || !options.iter().any(|(o, _)| o == key) {
            continue;
        }
        let keys = later.entry((at, call, package)).or_default();
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    for ((at, call, package), keys) in later {
        // the call's expansion: the last one of it at or before the read
        let given = (analysis.facts.expansions.iter())
            .filter(|e| e.name == call && e.span.file == at.file && (e.span.line, e.span.col) <= (at.line, at.col))
            .max_by_key(|e| (e.span.line, e.span.col))
            .and_then(|e| e.arguments.iter().map(|a| analysis.spelled(a)).find(|a| keys.iter().any(|k| a.contains(k))));
        let mut record = place(analysis, at);
        record.insert("tag".into(), json!("option"));
        record.insert("name".into(), json!(package));
        record.insert("by".into(), json!(analysis.interner.cs(call)));
        record.insert("value".into(), json!(given.unwrap_or_else(|| keys.join(", "))));
        record.insert("detail".into(), json!("set later"));
        out.push(record);
    }
    out.extend(offered_options(analysis, all));
    out
}

/// What conditionals govern: each definition and use recorded under one, with its dependences, the
/// conditionals' own tokens left out. Without `all` only what stands in the project's files.
fn governed(
    analysis: &Analysis,
    all: bool,
) -> impl Iterator<Item = (&[crate::analysis::graph::ControlDep], Span, &'static str, Sym)> {
    use crate::engine::builtins::Primitive::{Else, Fi, If, Or};
    let shown: Vec<bool> = (0..analysis.files.len()).map(|f| all || analysis.project_file(f as FileId)).collect();
    let defs = analysis.facts.defs.iter().map(|d| (&d.cds[..], d.span, d.tag, d.name));
    let uses = (analysis.facts.expansions.iter())
        .filter(|e| !e.cds.is_empty())
        .filter(|e| !matches!(analysis.env.meaning(e.name).prim(), Some(Else | Or | Fi | If(_))))
        .map(|e| (&e.cds[..], e.span, "use", e.name));
    defs.chain(uses)
        .filter(move |(cds, span, ..)| !cds.is_empty() && shown.get(usize::from(span.file)).is_none_or(|s| *s))
}

/// How many rows [`controls`] gives each conditional.
fn governed_counts(analysis: &Analysis, all: bool) -> HashMap<Sym, usize> {
    let mut out = HashMap::default();
    for (cds, ..) in governed(analysis, all) {
        let by: BTreeSet<Sym> = cds.iter().filter_map(|cd| Some(analysis.graph.vertex(cd.on)?.name)).collect();
        by.into_iter().for_each(|name| *out.entry(name).or_default() += 1);
    }
    out
}

/// How many options a package's row names before it is cut short.
const OFFERED_SHOWN: usize = 8;

/// How many paths a `project` row names before it is cut short.
const FOUND_SHOWN: usize = 8;

/// What each package accepts, as [`package_options`] gives it (the options it passes on included),
/// the ones the document passes first, and `*` where its `\DeclareOption*` takes any other option.
fn offered_options(analysis: &Analysis, all: bool) -> Vec<Record> {
    // every package the run read, at its first `\DeclareOption`, else where it was loaded
    let mut by_package: BTreeMap<String, Span> = BTreeMap::new();
    for def in analysis.facts.defs.iter().filter(|d| d.tag == "option") {
        if let Some(package) = def.package.map(|p| analysis.interner.name(p)) {
            by_package.entry(package.to_string()).or_insert(def.span);
        }
    }
    for load in &analysis.facts.loads {
        by_package.entry(load.name.clone()).or_insert(load.span);
    }
    // What the package switches on by itself, before the document says anything: the options its
    // `\ExecuteOptions` calls ran (clsguide § 4.4), a `key=value` by its key.
    let mut defaults: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let execute = analysis.interner.lookup("ExecuteOptions");
    for e in analysis.facts.expansions.iter().filter(|e| Some(e.name) == execute) {
        let (Some(package), Some(list)) = (e.package, e.arguments.first()) else { continue };
        let list = analysis.spelled(list);
        let ran = list.split(',').filter_map(|o| Some(o.split('=').next()?.trim().to_string()));
        defaults.entry(analysis.interner.name(package).to_string()).or_default().extend(ran.filter(|o| !o.is_empty()));
    }

    let mut out = Vec::new();
    for (package, span) in by_package {
        let mut names: Vec<String> = package_options(analysis, &package).into_iter().map(|(name, _)| name).collect();
        let open = takes_any_option(analysis, &package);
        if names.is_empty() && !open {
            continue;
        }
        let passed: Vec<String> = analysis
            .facts
            .loads
            .iter()
            .filter(|load| load.name == package)
            .flat_map(|load| load.options.iter().map(|o| o.split('=').next().unwrap_or_default().trim().to_string()))
            .collect();
        let empty = Vec::new();
        let default = defaults.get(&package).unwrap_or(&empty);
        names.sort_by_key(|name| (!passed.contains(name), !default.contains(name), name.clone()));
        let mut names: Vec<String> = names
            .iter()
            .map(|name| match (passed.contains(name), default.contains(name)) {
                (true, _) => format!("{name} (given)"),
                (_, true) => format!("{name} (default)"),
                _ => name.clone(),
            })
            .collect();
        if open {
            names.push("* (any other)".into());
        }
        let shown = if all { names.len() } else { names.len().min(OFFERED_SHOWN) };
        let mut value = names[..shown].join(", ");
        if shown < names.len() {
            value.push_str(&format!(", +{}", names.len() - shown));
        }
        let mut record = place(analysis, span);
        record.insert("tag".into(), json!("offers"));
        record.insert("name".into(), json!(package));
        record.insert("count".into(), json!(names.len()));
        record.insert("value".into(), json!(value));
        out.push(record);
    }
    out
}

/// `package`'s own `\DeclareOption*`, not the kernel's `\let` resetting the handler at each load.
pub(crate) fn declared_handler<'a>(
    analysis: &'a Analysis,
    package: &str,
) -> Option<&'a crate::analysis::facts::Definition> {
    analysis.facts.defs.iter().rev().find(|d| {
        analysis.interner.name(d.name) == "default@ds"
            && d.package.is_some_and(|p| analysis.interner.name(p) == package)
            && !(d.tag == "alias" && is_kernel_file(analysis, d.span.file))
    })
}

/// Whether `package`'s `\DeclareOption*` code takes options it does not name, other than by handing
/// them to a key family or another package ([`option_handler`]): inputenc's `\inputencoding{\CurrentOption}`
/// reads any encoding there is a file for. The kernel's own handlers (`\OptionNotUsed`,
/// `\@unknownoptionerror`) take none.
fn takes_any_option(analysis: &Analysis, package: &str) -> bool {
    let body = |name: &str| analysis.interner.lookup(name).and_then(|s| analysis.env.meaning(s).as_macro().cloned());
    let refusers = [body("OptionNotUsed"), body("@unknownoptionerror")];
    let Some(mac) = declared_handler(analysis, package).and_then(|d| d.mac.as_ref()) else { return false };
    let (families, passed) = option_handler(analysis, package);
    families.is_empty()
        && passed.is_empty()
        && option_families(analysis, package).is_empty()
        && !refusers.iter().flatten().any(|r| r.replacement_text == mac.replacement_text)
}

/// The values a load option `key=` takes, read off the code of the package and of the packages it
/// passes options to: what its options set the key to (`a4paper` is `paper=a4`), and the words its
/// key's code compares the value with (`\Ifstr{#1}{landscape}`).
pub fn option_values(analysis: &Analysis, package: &str, key: &str) -> Vec<String> {
    let set =
        Regex::new(&format!(r"(?:^|[,{{\s]){}\s*=\s*([A-Za-z0-9][\w.:-]*)", regex::escape(key))).expect("valid regex");
    let mut packages = BTreeSet::from([package.to_string()]);
    packages.extend(option_handler(analysis, package).1);
    // and what those load: KOMA's `paper=` values live in typearea
    loop {
        let more: Vec<String> = analysis
            .facts
            .loads
            .iter()
            .filter(|l| l.by.is_some_and(|b| packages.iter().any(|q| stem(q) == stem(analysis.interner.name(b)))))
            .map(|l| stem(&l.name).to_string())
            .filter(|n| !packages.iter().any(|q| stem(q) == n))
            .collect();
        if more.is_empty() {
            break;
        }
        packages.extend(more);
    }
    let mut out = BTreeSet::new();
    for def in &analysis.facts.defs {
        let Some(mac) = def.mac.as_ref() else { continue };
        let body = analysis.spelled(&mac.replacement_text);
        let name = analysis.interner.name(def.name);
        let ours = def.package.is_some_and(|p| packages.iter().any(|q| stem(q) == stem(analysis.interner.name(p))));
        if !ours {
            continue;
        }
        out.extend(set.captures_iter(&body).map(|c| c[1].to_string()));
        if name.ends_with(&format!("@{key}")) && name.contains("KV@") {
            out.extend(handler_values(analysis, &body));
            // `paper={a4paper}` handing its value to `\setkeys`: the family's flag keys are its values
            if body.contains("\\setkeys") && body.contains("{#1}") {
                out.extend(
                    package_options(analysis, package)
                        .into_iter()
                        .filter(|(_, d)| d.as_deref() == Some("true"))
                        .map(|(k, _)| k),
                );
            }
        }
    }
    out.into_iter().collect()
}

/// The words a key handler's `body` selects its value among: those it compares `#1` with
/// (`\Ifstr{#1}{landscape}`), the cases of a switch (`\lstKV@SwitchCases{#1}{fixed:…\\flexible:…}`),
/// and the names that follow the prefix of a `\csname⟨prefix⟩#1\endcsname` it calls (`lst@column@`:
/// the macros the run defined by that prefix).
pub(crate) fn handler_values(analysis: &Analysis, body: &str) -> BTreeSet<String> {
    static COMPARED: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    static CASES: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    static SELECT: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    static CS: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let compared = COMPARED.get_or_init(|| Regex::new(r"\{#1\}\s*\{([^{}\\#]*)\}").expect("valid regex"));
    let cases = CASES.get_or_init(|| Regex::new(r"SwitchCases\s*\{#+\d\}\s*\{").expect("valid regex"));
    let select = SELECT.get_or_init(|| {
        Regex::new(r"\\csname\s*((?:[^#\\{}]|\\[A-Za-z@]+\s?)*)#+\d\s*\\endcsname").expect("valid regex")
    });
    let cs = CS.get_or_init(|| Regex::new(r"\\([A-Za-z@]+)\s?").expect("valid regex"));
    // one word, or the list xkeyval's `\XKV@checkchoice{#1}{a,b,c}` (`\define@choicekey`, `\define@boolkey`) takes
    let word = |w: &&str| {
        w.starts_with(|c: char| c.is_ascii_alphabetic()) && w.chars().all(|c| c.is_alphanumeric() || "_.-".contains(c))
    };
    let mut out: BTreeSet<String> = compared
        .captures_iter(body)
        .flat_map(|c| c[1].split(',').map(str::trim).filter(word).map(str::to_string).collect::<Vec<_>>())
        .collect();
    for m in cases.find_iter(body) {
        let (mut depth, rest) = (1, &body[m.end()..]);
        let end = rest.char_indices().find_map(|(i, c)| {
            depth += (c == '{') as i32 - (c == '}') as i32;
            (depth == 0).then_some(i)
        });
        let text = end.map_or(rest, |e| &rest[..e]);
        let word = |c: &str| c.split_once(':').map(|(w, _)| w.trim().to_string());
        out.extend(text.split("\\\\").filter_map(word).filter(|w| w.chars().all(|c| c.is_alphanumeric() || c == '-')));
    }
    for c in select.captures_iter(body) {
        // the prefix with the macros in it read as the text they hold (`\@lst` is `lst`)
        let mut known = true;
        let prefix = cs.replace_all(&c[1], |m: &regex::Captures| {
            let text = analysis
                .interner
                .lookup(&m[1])
                .and_then(|s| Some(analysis.spelled(&analysis.env.meaning(s).as_macro()?.replacement_text)));
            known &= text.is_some();
            text.unwrap_or_default()
        });
        let prefix: String = prefix.split_whitespace().collect();
        if !known || prefix.is_empty() {
            continue;
        }
        out.extend(analysis.facts.defs.iter().filter_map(|d| {
            let rest = analysis.interner.name(d.name).strip_prefix(&prefix)?;
            (!rest.is_empty() && rest.chars().all(|c| c.is_alphanumeric() || c == '-')).then(|| rest.to_string())
        }));
    }
    out
}

/// The values `cmd`'s key `key` takes when its handler is a keyval macro, as [`handler_values`]
/// reads them off the code the run stored for it.
pub fn key_values(analysis: &Analysis, cmd: &str, key: &str) -> Vec<String> {
    let records = options(analysis, cmd);
    let store = records.iter().find_map(|r| {
        (r.get("key")?.as_str()? == key).then_some(())?;
        Some(format!("{}{key}", r.get("store")?.as_str()?))
    });
    let Some(store) = store.filter(|s| s != key) else { return Vec::new() };
    let bodies = analysis.facts.defs.iter().filter(|d| analysis.interner.name(d.name) == store);
    let bodies = bodies.filter_map(|d| Some(analysis.spelled(&d.mac.as_ref()?.replacement_text)));
    bodies.flat_map(|b| handler_values(analysis, &b)).collect::<BTreeSet<_>>().into_iter().collect()
}

/// The options `package` (a class or package name) declares, each with its
/// default when one is known: `\DeclareOption`'s, and the keys of the
/// family named after the package (kvoptions uses `\@currname`, xkeyval's
/// `\DeclareOptionX` `\@currname.\@currext`).
pub fn package_options(analysis: &Analysis, package: &str) -> Vec<(String, Option<String>)> {
    let mut out: BTreeMap<String, Option<String>> = BTreeMap::new();
    options_into(analysis, package, &mut BTreeSet::new(), &mut out);
    out.into_iter().collect()
}

/// `package`'s options into `out`, with those of every package its
/// `\DeclareOption*` handler passes `\CurrentOption` on to (`seen` breaks
/// cycles).
fn options_into(
    analysis: &Analysis,
    package: &str,
    seen: &mut BTreeSet<String>,
    out: &mut BTreeMap<String, Option<String>>,
) {
    if !seen.insert(package.to_string()) {
        return;
    }
    for def in &analysis.facts.defs {
        if def.tag == "option" && def.package.is_some_and(|p| analysis.interner.name(p) == package) {
            let name = def.subject.map(|s| analysis.interner.name(s)).unwrap_or_default();
            if name.starts_with(|c: char| c.is_ascii_alphanumeric()) && !analysis.settings.conventions.is_internal(name)
            {
                out.entry(name.to_string()).or_default();
            }
        }
    }
    let (families, passed) = option_handler(analysis, package);
    for family in option_family_names(analysis, package, families) {
        for (key, _, default) in keyval_keys(analysis, &format!("KV@{family}@")) {
            out.entry(key).or_insert(default.flatten());
        }
    }
    let module = option_module(analysis, package);
    for key in l3keys(analysis, Some(&module)) {
        let Some(name) = key.get("key").and_then(Json::as_str).and_then(|k| k.strip_prefix(&module)) else { continue };
        if !name.contains('/') && !internal_key(analysis, &format!("{module}{name}")) {
            out.entry(name.to_string()).or_insert(key.get("default").and_then(Json::as_str).map(str::to_string));
        }
    }
    // pgfopts' `\ProcessPgfOptions{/⟨package⟩}`: a package that declares no option yet marks its options
    // processed as `\ProcessOptions` does (`\let\@unprocessedoptions\relax`) takes them as keys of its pgf family
    let mine =
        |d: &&crate::analysis::facts::Definition| d.package.is_some_and(|p| analysis.interner.name(p) == package);
    let processed = analysis.interner.lookup("@unprocessedoptions");
    if !analysis.facts.defs.iter().filter(mine).any(|d| d.tag == "option")
        && (analysis.facts.defs.iter()).any(|d| {
            Some(d.name) == processed
                && LOADED.iter().any(|e| crate::queries::interface::ends(analysis, d, &format!("{package}.{e}")))
        })
    {
        let family = format!("/{package}/");
        for key in stored_keys(analysis, Some(&family)) {
            let Some(name) = key.get("key").and_then(Json::as_str).and_then(|k| k.strip_prefix(&family)) else {
                continue;
            };
            if !name.is_empty() && !name.contains('/') && !internal_key(analysis, &format!("{family}{name}")) {
                out.entry(name.to_string()).or_insert(key.get("default").and_then(Json::as_str).map(str::to_string));
            }
        }
    }
    for target in passed {
        options_into(analysis, &target, seen, out);
    }
}

/// The keyval families `package`'s options are keys of: those named after it, those its `\DeclareOption*`
/// hands options to (`families`) and those it is a member of; only without handed families the ones the run
/// saw it declare or set options in.
fn option_family_names(analysis: &Analysis, package: &str, families: Vec<String>) -> Vec<String> {
    // xkeyval's `\DeclareOptionX` keeps options in the family named by the file: then the family named like
    // the package holds keys only (pkc's `\define@key{pkc}{size}`: pdflatex "Unknown option `size'";
    // todonotes' `linecolor`), else it is the options' (caption's `\DeclareCaptionOption`)
    let by_file = |ext: &str| !keyval_keys(analysis, &format!("KV@{package}{ext}@")).is_empty();
    let [sty, cls] = LOADED.map(|ext| format!(".{ext}"));
    let ext = if by_file(&sty) || by_file(&cls) { [&sty, &cls, &sty] } else { [&String::new(), &sty, &cls] };
    let own = ext.map(|ext| format!("{package}{ext}"));
    // biblatex's entry options `blx@opt@ent` are no package options
    let found = if families.is_empty() { option_families(analysis, package) } else { BTreeSet::new() };
    own.into_iter().chain(families).chain(member_families(analysis, package)).chain(found).collect()
}

/// The l3keys module `package`'s options are keys of: `\ProcessKeyOptions[⟨module⟩]` (default the package's
/// name, clsguide § 4.6) stores itself as the package's option handler `\opt@handler@⟨package⟩.⟨ext⟩`.
fn option_module(analysis: &Analysis, package: &str) -> String {
    let handler = LOADED.iter().find_map(|ext| {
        let sym = analysis.interner.lookup(&format!("opt@handler@{package}.{ext}"))?;
        let body = analysis.spelled(&analysis.env.meaning(sym).as_macro()?.replacement_text);
        let module = body.split_once('[')?.1.split_once(']')?.0.trim().trim_matches(['{', '}']).trim().to_string();
        (!module.is_empty()).then_some(module)
    });
    format!("{}/", handler.as_deref().unwrap_or(package))
}

/// The key records of `package`'s own options, without those of the packages it passes them to.
fn option_records_of(analysis: &Analysis, package: &str) -> Vec<Record> {
    let families = option_family_names(analysis, package, option_handler(analysis, package).0);
    let index = KeyIndex::default();
    let mut out: Vec<Record> = (families.into_iter())
        .flat_map(|family| keyval_rows(analysis, &index, &format!("KV@{family}@"), &family))
        .collect();
    out.extend(l3keys(analysis, Some(&option_module(analysis, package))));
    out
}

/// The key records of the options `package` takes, with those of every package it passes options on to.
pub fn option_records(analysis: &Analysis, package: &str) -> Vec<Record> {
    let mut seen = BTreeSet::new();
    let mut todo = vec![package.to_string()];
    let mut out = Vec::new();
    while let Some(p) = todo.pop() {
        if seen.insert(p.clone()) {
            out.extend(option_records_of(analysis, &p));
            todo.extend(option_handler(analysis, &p).1);
        }
    }
    out
}

/// The keyval families the run saw `package` use for its options, of which it declared the most keys: one
/// whose key named like a given option ran while it loaded (`\ProcessKeyvalOptions{Hyp}` setting
/// `colorlinks`), or one with a key whose stored code opens by handing the package's name to the macro
/// that runs the option (kvoptions' `\KVO@boolkey{hyperref}…`, `\KVO@voidkey{bookmark}…`), so a bad value is
/// reported as the package's. A key that only warns in the package's name later (hyperref's `Field` keys) is none.
pub(crate) fn option_families(analysis: &Analysis, package: &str) -> BTreeSet<String> {
    let family = |name: Sym| {
        let (family, key) = analysis.interner.name(name).strip_prefix("KV@")?.rsplit_once('@')?;
        (!key.is_empty() && key != "default" && !family.is_empty()).then(|| family.to_string())
    };
    let ours = |p: Option<Sym>| p.is_some_and(|p| analysis.interner.name(p) == package);
    let names_package = |d: &crate::analysis::facts::Definition| {
        let Some(m) = d.mac.as_ref() else { return false };
        let body = analysis.spelled(&m.replacement_text);
        let rest = body.trim_start().strip_prefix('\\').and_then(|b| b.split_once(['{', ' ']).map(|(_, r)| r));
        rest.is_some_and(|r| {
            r.trim_start().trim_start_matches('{').strip_prefix(package).is_some_and(|r| r.starts_with('}'))
        })
    };
    let declared =
        analysis.facts.defs.iter().filter(|d| ours(d.package) && family(d.name).is_some() && names_package(d));
    // a key named like an option the document passed, run while the package loaded
    let given = given_options(analysis, package);
    let named = |name: Sym| analysis.interner.name(name).rsplit_once('@').is_some_and(|(_, k)| given.contains(k));
    let ran = analysis.facts.expansions.iter().filter(|e| ours(e.package) && named(e.name));
    let found: BTreeSet<String> = declared.map(|d| d.name).chain(ran.map(|e| e.name)).filter_map(family).collect();
    found.into_iter().filter(|f| declares_most(analysis, package, f)).collect()
}

/// Whether `package` declared the most keys of the keyval family `family`: a family is the options of
/// that package alone. bookmark adds keys to hyperref's `Hyp` and sets them while it loads, and
/// metropolis' inner theme adds `standout` to beamer's `beamerframe`: neither family is theirs.
fn declares_most(analysis: &Analysis, package: &str, family: &str) -> bool {
    let store = format!("KV@{family}@");
    let mut counts: HashMap<Sym, usize> = HashMap::default();
    for d in analysis.facts.defs.iter() {
        let key = analysis.interner.name(d.name).strip_prefix(&store);
        if let (Some(key), Some(p)) = (key, d.package)
            && !key.contains('@')
        {
            *counts.entry(p).or_default() += 1;
        }
    }
    let mine = analysis.interner.lookup(package).and_then(|me| counts.get(&me)).copied().unwrap_or(0);
    mine > 0 && counts.values().all(|&n| n <= mine)
}

/// The options the document passed `package`, by key (`paper` of `paper=a4`).
fn given_options<'a>(analysis: &'a Analysis, package: &str) -> BTreeSet<&'a str> {
    (analysis.facts.loads.iter().filter(|l| l.name == package))
        .flat_map(|l| l.options.iter().map(|o| o.split('=').next().unwrap_or_default().trim()))
        .collect()
}

/// The keyval families of a family `package` is a member of: scrbase's
/// `\DefineFamilyKey` stores `paper` of scrartcl as `\KV@KOMA.typearea.sty@paper`,
/// and the class processes every member of `KOMA`, the family its own
/// `KOMA.scrartcl.cls` names.
fn member_families(analysis: &Analysis, package: &str) -> BTreeSet<String> {
    let families: BTreeSet<&str> = analysis
        .facts
        .defs
        .iter()
        .filter_map(|d| analysis.interner.name(d.name).strip_prefix("KV@")?.split_once('@').map(|(f, _)| f))
        .collect();
    let own = LOADED.map(|ext| format!(".{package}.{ext}"));
    let parents: BTreeSet<&str> = families.iter().filter_map(|f| own.iter().find_map(|o| f.strip_suffix(o))).collect();
    families
        .into_iter()
        .filter(|f| parents.iter().any(|p| f.strip_prefix(p).is_some_and(|m| m.starts_with('.'))))
        .map(str::to_string)
        .collect()
}

/// Where a package's unnamed options go through its `\DeclareOption*`
/// handler (`\default@ds`, clsguide § 4.5): the key families a dispatcher
/// in the package's code is handed `\CurrentOption`, or a macro the
/// handler names, for, and the packages or classes the handler passes
/// `\CurrentOption` on to. biblatex sets `blx@opt@ldt` keys at once and
/// collects the rest in `\blx@theoptions` for `blx@opt@pre`; graphicx
/// passes its options to graphics.
pub(crate) fn option_handler(analysis: &Analysis, package: &str) -> (Vec<String>, Vec<String>) {
    static NAME: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    static DISPATCH: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    static PASS: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let name = NAME.get_or_init(|| Regex::new(r"\\[A-Za-z@]+").expect("valid regex"));
    let dispatch =
        DISPATCH.get_or_init(|| Regex::new(r"\\[A-Za-z@]*setkeys\s*\{([^{}]*)\}\s*\{([^{}]*)\}").expect("valid regex"));
    let pass = PASS.get_or_init(|| {
        Regex::new(r"\\PassOptionsTo(?:Package|Class)\s*(?:\{\s*\\CurrentOption\s*\}|\\CurrentOption)\s*\{([^{}]*)\}")
            .expect("valid regex")
    });
    let own = analysis.facts.defs.iter().filter(|d| d.package.is_some_and(|p| analysis.interner.name(p) == package));
    let bodies: Vec<(&str, String)> = own
        .filter_map(|d| Some((analysis.interner.name(d.name), analysis.spelled(&d.mac.as_ref()?.replacement_text))))
        .collect();
    let mut named: BTreeSet<&str> = BTreeSet::from(["\\CurrentOption"]);
    let mut passed: Vec<String> = Vec::new();
    for (_, body) in bodies.iter().filter(|(n, _)| *n == "default@ds") {
        named.extend(name.find_iter(body).map(|m| m.as_str()));
        passed.extend(
            pass.captures_iter(body).flat_map(|c| c[1].split(',').map(|t| t.trim().to_string()).collect::<Vec<_>>()),
        );
    }
    // A package that declares no option of its own reads its option list itself (geometry's
    // `\ProcessOptionsKV{Gm}`): its options are the keys of the keyval families it defines
    let own: Vec<&crate::analysis::facts::Definition> = analysis
        .facts
        .defs
        .iter()
        .filter(|d| d.package.is_some_and(|p| analysis.interner.name(p) == package))
        .collect();
    // xkeyval's `\DeclareOptionX` keeps options in the family named by the file (`KV@pkc.sty@color`):
    // then the package's other families are keys, not options (pdflatex: "Unknown option `size'")
    let file_family = [".sty@", ".cls@"].map(|ext| format!("KV@{package}{ext}"));
    let by_file =
        own.iter().any(|d| file_family.iter().any(|f| analysis.interner.name(d.name).starts_with(f.as_str())));
    let reads_options =
        !own.iter().any(|d| d.tag == "option") && !by_file && option_families(analysis, package).is_empty();
    let mut out: Vec<String> = Vec::new();
    if reads_options {
        for d in &own {
            let family =
                analysis.interner.name(d.name).strip_prefix("KV@").and_then(|r| r.split_once('@')).map(|(f, _)| f);
            if let Some(family) = family.filter(|f| !out.iter().any(|o| o == f) && declares_most(analysis, package, f))
            {
                out.push(family.to_string());
            }
        }
    }
    if named.len() == 1 {
        return (out, passed);
    }
    for (_, body) in &bodies {
        for c in dispatch.captures_iter(body) {
            let family = c[1].trim().to_string();
            if name.find_iter(&c[2]).any(|m| named.contains(m.as_str())) && !out.contains(&family) {
                out.push(family);
            }
        }
    }
    (out, passed)
}

/// `satex query controls`: what each of `names` governs, or with none named the document's switches
/// (all with `all`), in document order. `all` adds what stands in the kernel and the packages. Several names share one table; each row's `for` names its name.
pub fn controls_of(analysis: &Analysis, names: &[String], all: bool) -> Vec<Record> {
    let mut records = if names.is_empty() {
        switches(analysis, all)
    } else {
        let mut out = Vec::new();
        for name in names {
            for mut record in controls(analysis, name, all) {
                record.insert("for".into(), json!(crate::engine::tex::bare_name(name)));
                out.push(record);
            }
        }
        out
    };
    in_document_order(analysis, &mut records);
    records
}

/// What `name` governs, in the project's files or (`all`) also in the kernel and the packages.
pub fn controls(analysis: &Analysis, name: &str, all: bool) -> Vec<Record> {
    let bare = crate::engine::tex::bare_name(name);
    if bare.is_empty() {
        return Vec::new();
    }
    let mut wanted = crate::analysis::facts::switches_named(&analysis.interner, analysis.facts.defs.iter(), bare);
    let toggles: BTreeSet<Sym> =
        analysis.facts.defs.iter().filter(|d| declares_toggle(analysis, d)).map(|d| d.name).collect();
    for full in toggles.into_iter().map(|t| analysis.interner.name(t)) {
        if full != bare && crate::analysis::facts::toggle_named(full, bare) {
            wanted.push((full.to_string(), format!("the toggle `{bare}`")));
        }
    }
    // the switch itself, as `controls` without a name lists it, so a switch nothing was seen to depend on
    // still answers with its value and place
    let named = |r: &Record| {
        let name = r.get("name").and_then(Json::as_str).map(crate::engine::tex::bare_name);
        name.is_some_and(|n| wanted.iter().any(|(w, _)| w == n))
    };
    let mut out: Vec<Record> =
        switches(analysis, true).into_iter().filter(|r| r["tag"] == "switch" && named(r)).collect();
    // it governs what the rows below list, as without a name
    let counts = governed_counts(analysis, all);
    for row in &mut out {
        let sym = row["name"].as_str().and_then(|n| analysis.interner.lookup(crate::engine::tex::bare_name(n)));
        row.insert("governs".into(), json!(sym.and_then(|s| counts.get(&s)).unwrap_or(&0)));
    }
    for (cds, span, tag, name) in governed(analysis, all) {
        // One row names every switch asked for it depends on: an option may set several.
        let (mut means, mut detail) = (Vec::new(), Vec::new());
        for cd in cds {
            let Some(vertex) = analysis.graph.vertex(cd.on) else { continue };
            let switch = analysis.interner.name(vertex.name);
            let Some((_, how)) = wanted.iter().find(|(w, _)| w == switch) else { continue };
            detail.push(format!("\\{switch} = {}", cd.arm_name()));
            // What the name was taken to mean, said on every row it answers.
            if !how.is_empty() {
                means.push(format!("\\{switch}, {how}"));
            }
        }
        if detail.is_empty() {
            continue;
        }
        let mut record = place(analysis, span);
        if !means.is_empty() {
            record.insert("means".into(), json!(means.join(", ")));
        }
        record.insert("tag".into(), json!(tag));
        record.insert("name".into(), json!(analysis.interner.cs(name)));
        record.insert("detail".into(), json!(detail.join(", ")));
        out.push(record);
    }
    out
}

/// One file in the `satex query summary` tree: what it defines, provides and
/// costs, with its `\input`/`\usepackage` children nested inside.
pub struct Node {
    pub name: String,
    pub path: String,
    pub kind: &'static str,
    pub status: &'static str,
    pub options: Vec<String>,
    pub identification: Option<String>,
    pub span: Option<Span>,
    pub provides: BTreeMap<&'static str, Vec<String>>,
    pub catcodes: Vec<String>,
    pub tokens: u64,
    pub millis: f64,
    /// Whether the tokens and time above are what a package-cache replay
    /// stands for rather than what this run counted token by token.
    pub cached: bool,
    pub children: Vec<Node>,
}

impl Node {
    fn empty(name: String, kind: &'static str) -> Node {
        Node {
            name,
            path: String::new(),
            kind,
            status: "read",
            options: Vec::new(),
            identification: None,
            span: None,
            provides: BTreeMap::new(),
            catcodes: Vec::new(),
            tokens: 0,
            millis: 0.0,
            cached: false,
            children: Vec::new(),
        }
    }

    fn to_json(&self) -> Json {
        json!({
            "name": self.name,
            "path": self.path,
            "kind": self.kind,
            "status": self.status,
            "options": self.options,
            "identification": self.identification,
            "provides": self.provides,
            "catcodes": self.catcodes,
            "tokens": self.tokens,
            "millis": self.millis,
            "cached": self.cached,
            "requires": self.children.iter().map(Node::to_json).collect::<Vec<_>>(),
        })
    }
}

pub fn summary(analysis: &Analysis) -> Node {
    let mut by_file: BTreeMap<FileId, Node> = BTreeMap::new();
    for (id, info) in analysis.files.iter().enumerate() {
        let id = id as FileId;
        let mut node = Node::empty(analysis.short_name(id).to_string(), info.kind.as_str());
        node.path = info.path.clone();
        node.cached = analysis.cached_files.contains(&id);
        by_file.insert(id, node);
    }

    for def in &analysis.facts.defs {
        let Some(node) = by_file.get_mut(&def.span.file) else { continue };
        let shown = def
            .subject
            .map(|s| analysis.interner.name(s).to_string())
            .unwrap_or_else(|| analysis.interner.cs(def.name));
        let slot = node.provides.entry(def.tag).or_default();
        if !slot.contains(&shown) {
            slot.push(shown);
        }
    }
    for occurrence in &analysis.facts.occurrences {
        let Some(node) = by_file.get_mut(&occurrence.span.file) else { continue };
        match occurrence.kind {
            OccKind::Identification => {
                node.identification = Some(occurrence.detail.clone().unwrap_or_default().trim().to_string())
            }
            OccKind::Catcode => {
                node.catcodes.push(format!("{}={}", occurrence.key, occurrence.detail.clone().unwrap_or_default()))
            }
            OccKind::Label | OccKind::Ref | OccKind::Cite | OccKind::BeginEnvironment => {
                let tag = match occurrence.kind {
                    OccKind::Label => "labels",
                    OccKind::Ref => "references",
                    OccKind::Cite => "citations",
                    _ => "environments used",
                };
                let slot = node.provides.entry(tag).or_default();
                if !slot.contains(&occurrence.key) {
                    slot.push(occurrence.key.clone());
                }
            }
            _ => {}
        }
    }
    // the text form is no list of records: names are made readable here, for it and the JSON alike
    for node in by_file.values_mut() {
        node.provides.retain(|_, names| {
            let mut seen = std::collections::HashSet::new();
            names.retain(|n| !crate::linter::shared::is_bookkeeping(n));
            for n in names.iter_mut().filter(|n| crate::linter::shared::names_internals(n)) {
                *n = crate::linter::shared::readable(n);
            }
            names.retain(|n| seen.insert(n.clone()));
            !names.is_empty()
        });
    }
    for (id, elapsed, tokens) in analysis.timings.by_file() {
        if let Some(node) = by_file.get_mut(&id) {
            node.tokens = tokens;
            node.millis = elapsed.as_secs_f64() * 1000.0;
        }
    }

    let mut loads_in: BTreeMap<FileId, Vec<&Load>> = BTreeMap::new();
    for load in &analysis.facts.loads {
        loads_in.entry(load.span.file).or_default().push(load);
    }
    let mut reader: BTreeMap<FileId, Span> = BTreeMap::new();
    for load in &analysis.facts.loads {
        if let Some(child) = load.file
            && load.status == LoadStatus::Read
        {
            reader.entry(child).or_insert(load.span);
        }
    }
    let main = analysis.main_file;
    let mut open = Vec::new();
    attach(main, &mut by_file, &loads_in, &reader, &mut open)
        .unwrap_or_else(|| Node::empty(crate::analysis::machine::NO_FILE.into(), "input"))
}

fn attach(
    file: FileId,
    by_file: &mut BTreeMap<FileId, Node>,
    loads_in: &BTreeMap<FileId, Vec<&Load>>,
    reader: &BTreeMap<FileId, Span>,
    open: &mut Vec<FileId>,
) -> Option<Node> {
    let mut node = by_file.remove(&file)?;
    open.push(file);
    for load in loads_in.get(&file).into_iter().flatten() {
        let read_here = load.file.is_some_and(|child| reader.get(&child) == Some(&load.span) && !open.contains(&child));
        let mut child = match load.file.filter(|_| read_here) {
            Some(id) => attach(id, by_file, loads_in, reader, open),
            None => None,
        }
        .unwrap_or_else(|| Node::empty(load.name.clone(), load.kind.as_str()));
        child.options = load.options.clone();
        child.status = load.status.as_str();
        child.span = Some(load.span);
        child.kind = load.kind.as_str();
        node.children.push(child);
    }
    open.pop();
    Some(node)
}

pub fn identification(analysis: &Analysis, file: Option<FileId>) -> Option<String> {
    let file = file?;
    analysis
        .facts
        .occurrences
        .iter()
        .find(|occurrence| occurrence.kind == OccKind::Identification && occurrence.span.file == file)
        .and_then(|occurrence| occurrence.detail.clone())
        .map(|detail| detail.trim().to_string())
}

/// What kind of TeX file this is and what it was built with: document, class
/// or package, the `\documentclass` in force, and the engine `summary`
/// reports.
pub struct Identity<'a> {
    pub kind: &'static str,
    pub class: Option<String>,
    pub class_options: Vec<String>,
    pub engine: &'a str,
    pub engine_source: &'static str,
    pub project: Vec<String>,
}

pub fn identity(analysis: &Analysis) -> Identity<'_> {
    let main = analysis.main_file;
    let class = analysis.facts.loads.iter().find(|load| load.kind == LoadKind::Class && load.span.file == main);
    let body = analysis.document_depth.is_some();
    let context = analysis.plugins.kernel == crate::plugins::Kernel::Context;
    let kind = match analysis.files.get(main as usize).map(|file| file.kind) {
        // satex does not interpret the ConTeXt kernel: it reports only that the file is ConTeXt.
        _ if context => "ConTeXt document (experimental)",
        // A `.dtx` is docs and code, a `.ins` extracts the code: neither is a document.
        _ if analysis.literate.is_some() => {
            analysis.literate.map(crate::project::literate::Literate::as_str).unwrap_or_default()
        }
        Some(LoadKind::Package) => "LaTeX2e package",
        Some(LoadKind::Class) => "LaTeX2e document class",
        _ => match (class.is_some(), body) {
            (true, true) => "LaTeX2e document",
            (true, false) => "LaTeX2e preamble",
            (false, true) => "LaTeX2e document without \\documentclass",
            (false, false) => "TeX input",
        },
    };
    Identity {
        kind,
        class: class.map(|load| match identification(analysis, load.file) {
            Some(provided) => format!("{} [{provided}]", load.name),
            None => load.name.clone(),
        }),
        class_options: class.map(|load| load.options.clone()).unwrap_or_default(),
        engine: analysis.plugins.program.as_str(),
        engine_source: analysis.plugins.source(crate::plugins::Kind::Engine),
        project: analysis.project.describe(),
    }
}

pub fn summary_json(analysis: &Analysis) -> Json {
    let root = summary(analysis);
    let identity = identity(analysis);
    json!({
        "identified": identity.kind,
        "profile": analysis.settings.profile.map(crate::project::config::Profile::as_str),
        "class": identity.class,
        "class_options": identity.class_options,
        // The document properties, as the summary shows them and as the
        // token list they were made from.
        "metadata": analysis.metadata.iter().map(|entry| json!({
            "field": entry.field, "text": entry.text, "source": entry.source,
        })).collect::<Vec<_>>(),
        "engine": { "name": identity.engine, "from": identity.engine_source },
        "plugins": analysis.plugins.rows().iter().map(|(kind, value, source)| json!({
            "kind": kind.as_str(), "value": value, "from": source,
        })).collect::<Vec<_>>(),
        "project": identity.project,
        "distribution": analysis.distribution.describe(),
        "format": analysis.format.as_ref().map(|f| json!({
            "source": f.source, "definitions": f.definitions, "cached": f.cached,
        })),
        "files": analysis.files.len(),
        "tokens": analysis.steps,
        "document": root.to_json(),
    })
}

pub fn render_json(records: &[Record]) -> String {
    serde_json::to_string_pretty(records).unwrap_or_else(|e| e.to_string())
}

/// Whether a name is satex's own bookkeeping, never spelled by a document: empty (a placeholder),
/// or holding a character that cannot print on its own line.
fn unprintable_name(name: &str) -> bool {
    name.is_empty() || name.chars().any(|c| c.is_control())
}

/// A name only a package's or the kernel's own internals would spell, by
/// `conventions.internal` (LaTeX2e's `@`, expl3's `:` and `__`).
fn internal_name(analysis: &Analysis, name: &str) -> bool {
    // A name a `\csname`-style construction built out of another one's own
    // spelling (`\@testopt`'s internal partner for `\section`, say) carries
    // a literal backslash as its first character; no document ever writes
    // that out by hand.
    // So does the robust partner `\X␣` of `\DeclareRobustCommand`.
    // `\\` itself (named `\`) is the forced line break, a whole control symbol: no internal
    analysis.settings.conventions.is_internal(name) || (name.len() > 1 && name.starts_with('\\')) || name.ends_with(' ')
}

/// Where a name in scope came from, for `scope`'s ordering and its
/// `package` field: the document's own project first, then the class and
/// packages it loaded, then the kernel — `tier` is the sort key, `origin`
/// what `package` shows.
pub(crate) fn origin_of(analysis: &Analysis, package: Option<Sym>, file: FileId) -> (u8, Json) {
    // A package the project ships is that package (`mypackage`), not the document.
    let ours = analysis.project_file(file);
    match package {
        Some(sym) => (if ours { 0 } else { 1 }, json!(analysis.interner.name(sym))),
        None if ours => (0, json!("document")),
        // Installation content with no package attributed to it (a
        // package's own sub-file, an encoding definition file): named by
        // the file it came from; a package or class file by its stem.
        None => {
            let short = analysis.short_name(file);
            (1, json!(short.load_stem()))
        }
    }
}

/// `satex query scope`: the control sequences a completion at this position could
/// offer, one row per name — the meaning in force there, not a log of
/// everything the run ever touched. `all` adds the names a document never
/// spells: package and kernel internals (`internal_name`), and the ones the
/// tag whitelist does not recognize as a name a document would look up
/// (registers and the like, which crowd out the useful hundred with the
/// tens of thousands the kernel allocates for its own bookkeeping).
/// `does` is the one-line description of a documented kernel command.
pub fn scope(analysis: &Analysis, before: Option<(FileId, u32, u32)>, all: bool) -> Vec<Record> {
    scope_kept(analysis, before, all, &Filter::Always)
}

/// [`scope`] without the rows `filter` refuses by what [`ScopeRow::FIXED`] names.
fn scope_kept(analysis: &Analysis, before: Option<(FileId, u32, u32)>, all: bool, filter: &Filter) -> Vec<Record> {
    let named = |sym: &Sym| {
        let known = Record::from_iter([("name".to_string(), json!(analysis.interner.cs(*sym)))]);
        filter.decided(&known) != Some(false)
    };
    // the most typed names are worked out for a listing: all of them take minutes with some packages
    let tried: Vec<Sym> = typed_most(analysis).into_iter().filter(named).collect();
    try_names(analysis, &tried);
    crate::analysis::answers::save(analysis, true);
    crate::analysis::probe::showing(tried, || {
        let kept = |row: &&ScopeRow| {
            let fixed = row.record.iter().filter(|(field, _)| ScopeRow::FIXED.contains(&field.as_str()));
            filter.decided(&fixed.map(|(field, value)| (field.clone(), value.clone())).collect()) != Some(false)
        };
        let rows = scope_named(analysis, before, all, |_| true).into_iter().filter(kept);
        let rows: Vec<_> = rows.map(|row| (late(analysis, row), row)).collect();
        let full = rows.into_iter().map(|(known, row)| {
            let mut record = row.full(analysis);
            record.extend(known);
            record
        });
        full.collect()
    })
}

/// What is worked out of a row's name by now ([`completion_fields`]): a row is made once, maybe before its name was
/// asked.
fn late(analysis: &Analysis, row: &ScopeRow) -> Record {
    let mut known = Record::new();
    if let Some(sym) = analysis.interner.lookup(&row.name) {
        completion_fields(analysis, sym, &mut known);
    }
    known
}

/// [`scope`] lean: each name with its tag, shape (`effective`) and package only, what a
/// completion list shows; the rest (`usage`, `does`, the place) is what [`ScopeRow::full`] adds.
pub fn scope_lean(analysis: &Analysis, all: bool) -> Vec<Record> {
    let lean = |row: &ScopeRow| {
        let mut record = row.lean_known();
        record.extend(late(analysis, row));
        record
    };
    scope_named(analysis, None, all, |_| true).into_iter().map(lean).collect()
}

/// The first sentence of `does`, at most [`DOC_CHARS`] characters, its Markdown marks dropped:
/// the line a completion item shows beside the name.
pub fn short_doc(does: &str) -> String {
    let plain: String =
        does.lines().map(str::trim).take_while(|l| !l.is_empty()).collect::<Vec<_>>().join(" ").replace(['`', '*'], "");
    let sentence = plain.split_inclusive(". ").next().unwrap_or(&plain).trim();
    match sentence.char_indices().nth(DOC_CHARS) {
        Some((cut, _)) => format!("{}…", sentence[..cut].trim_end()),
        None => sentence.to_string(),
    }
}

/// The longest line [`short_doc`] gives.
pub const DOC_CHARS: usize = 80;

/// The names [`scope`] shows with `all` at the run's end, without building their records:
/// those the run defined and those its end state holds.
pub fn scope_names(analysis: &Analysis) -> Vec<String> {
    let held = (0..analysis.interner.len() as u32)
        .map(Sym)
        .filter(|&s| !matches!(analysis.env.meaning(s), Meaning::Undefined));
    let names: BTreeSet<Sym> = analysis.facts.defs.iter().map(|d| d.name).chain(held).collect();
    names.into_iter().map(|s| analysis.interner.name(s)).filter(|n| !unprintable_name(n)).map(str::to_string).collect()
}

/// The rows of [`scope`] of the names `named` keeps, sorted. It is asked of the bare name in lower case.
pub fn scope_named(
    analysis: &Analysis,
    before: Option<(FileId, u32, u32)>,
    all: bool,
    named: impl Fn(&str) -> bool,
) -> Vec<&ScopeRow> {
    let mut out = scope_unsorted(analysis, before, all, named);
    out.sort_by(|a, b| {
        (a.tier, a.record.get("name").and_then(Json::as_str))
            .cmp(&(b.tier, b.record.get("name").and_then(Json::as_str)))
    });
    out
}

/// [`scope_named`] for who ranks them anew.
pub fn scope_unsorted(
    analysis: &Analysis,
    before: Option<(FileId, u32, u32)>,
    all: bool,
    named: impl Fn(&str) -> bool,
) -> Vec<&ScopeRow> {
    let rows = kept(&analysis.scope_rows, || scope_rows(analysis));
    let places = rows.places(analysis);
    let defs = &analysis.facts.defs;
    // A definition in a file no user file reads (the kernel's, run by
    // `\begin{document}`) has no place there: it holds once the run has
    // passed the first call made at or after the position.
    let placed = |f: FileId| f == analysis.main_file || analysis.entry.get(f as usize).copied().flatten().is_some();
    let cut = before.and_then(|at| places.next_call(at));
    let visible = |def: &crate::analysis::facts::Definition| match before {
        None => true,
        Some((file, line, col)) if placed(def.span.file) => analysis.visible_in(def.span, file, line, col),
        Some(_) => cut.is_none_or(|cut| def.node < cut),
    };
    // a project's own group may still be open at the position
    let holds = |d: &crate::analysis::facts::Definition| {
        lasting(d, &places.top) || (before.is_some() && analysis.project_file(d.span.file))
    };
    // a name with a lasting definition shows that one, else its latest, which never hides the format's own
    let latest = |sym: Sym, of: &[usize]| {
        let mut passing = None;
        for &i in of.iter().rev().filter(|&&i| visible(&defs[i])) {
            if holds(&defs[i]) {
                return Some(i);
            }
            passing = passing.or(Some(i));
        }
        passing.filter(|_| !analysis.kernel_sites.contains_key(&sym))
    };
    let shown = |row: &&ScopeRow| all || row.plain;
    let row = |i: usize| crate::util::progress::built(&rows.defs[i], || def_row(analysis, i));
    let names = places.names.iter().filter(|(_, lower, _)| {
        crate::util::progress::pause();
        named(lower)
    });
    // an internal name is dropped before its row is built: most of a format's names are
    let names = names.filter(|(sym, ..)| all || !internal_name(analysis, analysis.interner.name(*sym)));
    // all its definitions stand after the position (`\write`, wrapped at `\end{document}`): the format's meaning
    // holds there, which [`ScopeRows::rest`] leaves to the definitions
    let format = |sym: Sym| {
        let made = || format_row(analysis, sym);
        places.format.get(&sym).and_then(|cell| crate::util::progress::built(cell, made).as_ref())
    };
    let made = names.filter_map(|(sym, _, of)| match latest(*sym, of) {
        Some(i) => row(i).as_ref(),
        None => format(*sym),
    });
    let made = made.filter(shown);
    let rest = rows.rest.iter().zip(&places.rest).filter(|(_, lower)| named(lower)).map(|(row, _)| row).filter(shown);
    made.chain(rest).collect()
}

/// The calls of each file by line and column, each with a node.
type CallsByPlace = HashMap<FileId, Vec<((u32, u32), NodeId)>>;

/// What [`scope_unsorted`] and a list's ranks read of the whole run for a position, found by name and by place: a
/// list is asked for with every key.
struct ListIndex {
    /// [`file_depths`].
    top: HashMap<FileId, u16>,
    /// Each defined name, bare and in lower case, with its places in `facts.defs`.
    names: Vec<(Sym, Box<str>, Vec<usize>)>,
    /// The names of [`ScopeRows::rest`], alike.
    rest: Vec<Box<str>>,
    /// The calls of each file by place, each with the first node made at it or after.
    calls: CallsByPlace,
    /// The names with definitions that the format has a meaning for, each with its row of that meaning once asked.
    format: HashMap<Sym, std::sync::OnceLock<Option<ScopeRow>>>,
    /// How often the project's own text calls each name, and which it calls on each line, with the columns.
    uses: HashMap<Sym, u32>,
    lines: HashMap<(FileId, u32), Vec<(Sym, u32)>>,
}

impl ListIndex {
    fn new(analysis: &Analysis, rest: &[ScopeRow]) -> Self {
        let lower = |name: &str| crate::engine::tex::bare_name(name).to_lowercase().into_boxed_str();
        let mut defs: BTreeMap<Sym, Vec<usize>> = BTreeMap::new();
        for (i, def) in analysis.facts.defs.iter().enumerate() {
            crate::util::progress::pause();
            defs.entry(def.name).or_default().push(i);
        }
        // those [`ScopeRows::rest`] holds are not asked of it
        let top = file_depths(analysis);
        let formats = |sym: &Sym, of: &[usize]| {
            let kernel = analysis.kernel.as_ref().is_some_and(|k| !matches!(k.meaning(*sym), Meaning::Undefined));
            kernel && of.iter().any(|&i| recorded(analysis, &analysis.facts.defs[i], &top))
        };
        let format = defs.iter().filter(|(sym, of)| formats(sym, of)).map(|(sym, _)| (*sym, Default::default()));
        let format = format.collect();
        let names = defs.into_iter().map(|(sym, of)| (sym, lower(analysis.interner.name(sym)), of)).collect();
        let mut calls: CallsByPlace = HashMap::default();
        let mut uses: HashMap<Sym, u32> = HashMap::default();
        let mut lines: HashMap<(FileId, u32), Vec<(Sym, u32)>> = HashMap::default();
        for e in &analysis.facts.expansions {
            crate::util::progress::pause();
            if let Some(node) = e.node {
                calls.entry(e.span.file).or_default().push(((e.span.line, e.span.col), node));
            }
            if e.within.is_none() && analysis.project_file(e.span.file) {
                *uses.entry(e.name).or_default() += 1;
                lines.entry((e.span.file, e.span.line)).or_default().push((e.name, e.span.col));
            }
        }
        for of in calls.values_mut() {
            of.sort_unstable();
            let mut first = None;
            for (_, node) in of.iter_mut().rev() {
                *node = first.map_or(*node, |f: NodeId| f.min(*node));
                first = Some(*node);
            }
        }
        let rest = rest.iter().map(|r| lower(&r.name)).collect();
        ListIndex { top, names, rest, format, calls, uses, lines }
    }

    /// The first node a call at the position or after it in its file made.
    fn next_call(&self, (file, line, col): (FileId, u32, u32)) -> Option<NodeId> {
        let of = self.calls.get(&file)?;
        of.get(of.partition_point(|(at, _)| *at < (line, col))).map(|(_, node)| *node)
    }
}

/// How often the project's own text calls `sym`, the name being typed at the position aside: a half-typed `\t` would
/// beat `\textbf`.
pub fn uses_beside(analysis: &Analysis, sym: Sym, (file, line, col): (FileId, u32, u32)) -> u32 {
    let rows = kept(&analysis.scope_rows, || scope_rows(analysis));
    let places = rows.places(analysis);
    let Some(all) = places.uses.get(&sym) else { return 0 };
    let long = analysis.interner.name(sym).chars().count() as u32 + 1;
    let typing = |at: &&(Sym, u32)| at.0 == sym && (1..=long).contains(&col.wrapping_sub(at.1));
    all - places.lines.get(&(file, line)).map_or(0, |of| of.iter().filter(typing).count() as u32)
}

/// One name [`scope`] may show, its tier, and whether a document spells it. `record` is the
/// lean part, `more` what only a full row shows: made when first asked, most rows never are.
#[derive(Clone)]
pub struct ScopeRow {
    name: String,
    tier: u8,
    /// Shared, so a row carried into the next run costs no copy.
    record: std::sync::Arc<Record>,
    plain: bool,
    of: RowOf,
    more: std::sync::OnceLock<std::sync::Arc<Record>>,
}

/// What a [`ScopeRow`] shows: a definition (its index in `facts.defs`) or a name only the
/// run's end state holds.
#[derive(Clone, Copy)]
enum RowOf {
    Def(usize),
    Held(Sym),
    /// A name's meaning in the format, where the run's definitions do not hold yet.
    Format(Sym),
}

impl ScopeRow {
    /// What every row has from the start, and nothing found later changes.
    const FIXED: [&str; 3] = ["name", "tag", "package"];

    /// The lean record: name, tag, shape and package.
    pub fn lean(&self) -> &Record {
        &self.record
    }

    /// The lean record with its short `doc` where the full row was made already: never made for it.
    pub fn lean_known(&self) -> Record {
        let mut record = (*self.record).clone();
        if let Some(doc) = self.more.get().and_then(|m| m.get("doc")) {
            record.insert("doc".into(), doc.clone());
        }
        record
    }

    /// The whole record: the lean one with the place, `usage` and what the documentation says.
    pub fn full(&self, analysis: &Analysis) -> Record {
        let mut record = (*self.record).clone();
        record.extend(self.more(analysis).clone());
        record
    }

    /// What [`ScopeRow::full`] adds to the lean record.
    pub fn more(&self, analysis: &Analysis) -> &Record {
        // a probe in it may pause, and a request answered there may ask for the same row
        crate::util::progress::built(&self.more, || std::sync::Arc::new(self.more_of(analysis))).as_ref()
    }

    fn more_of(&self, analysis: &Analysis) -> Record {
        let held;
        let (sym, mac, span) = match self.of {
            RowOf::Def(i) => {
                let def = &analysis.facts.defs[i];
                (def.name, def.mac.as_deref(), Some(def.span))
            }
            RowOf::Held(sym) | RowOf::Format(sym) => {
                held = match (self.of, &analysis.kernel) {
                    (RowOf::Format(_), Some(kernel)) => kernel.meaning(sym),
                    _ => analysis.env.meaning(sym),
                };
                (sym, held.as_macro().map(|m| &**m), None)
            }
        };
        let mut record = span.map(|span| place(analysis, span)).unwrap_or_default();
        if span.is_none() {
            record.insert("provider".into(), json!("kernel"));
        }
        let file = span.and_then(|s| Some((analysis.files.get(usize::from(s.file))?.path.as_str(), s.line as usize)));
        let said = super::said::said(analysis, &self.name, file, true);
        // the comment block above a definition in the project's files names its arguments
        let comment = span.and_then(|s| source_comment(analysis, s));
        let params = comment.as_ref().map_or(&[][..], |c| &c.params[..]);
        record.insert("usage".into(), json!(usage_of(analysis, sym, mac, None, said.usage.as_deref(), params)));
        super::said::insert(&mut record, &said);
        if let Some(does) = record.get("does").and_then(Json::as_str) {
            record.insert("doc".into(), json!(short_doc(does)));
        }
        record
    }
}

/// What [`scope`] shows of each definition, made when a position first
/// shows it, then of each name only the run's end state holds: kept per
/// analysis, cut to a position per request.
pub struct ScopeRows {
    defs: Vec<std::sync::OnceLock<Option<ScopeRow>>>,
    rest: Vec<ScopeRow>,
    places: std::sync::OnceLock<ListIndex>,
}

/// For a run that differs in its text alone ([`Analysis::carry`]): its places are its own.
impl Clone for ScopeRows {
    fn clone(&self) -> Self {
        ScopeRows { defs: self.defs.clone(), rest: self.rest.clone(), places: Default::default() }
    }
}

impl ScopeRows {
    fn places(&self, analysis: &Analysis) -> &ListIndex {
        crate::util::progress::built(&self.places, || ListIndex::new(analysis, &self.rest))
    }
}

fn def_row(analysis: &Analysis, i: usize) -> Option<ScopeRow> {
    let def = &analysis.facts.defs[i];
    let name = analysis.interner.name(def.name);
    if unprintable_name(name) {
        return None;
    }
    let mut record = Map::new();
    record.insert("name".into(), json!(analysis.interner.cs(def.name)));
    record.insert("tag".into(), json!(def.tag));
    record.insert("effective".into(), json!(effective_of(analysis, def.name, def.mac.as_deref(), None)));
    let (tier, origin) = origin_of(analysis, def.package, def.span.file);
    record.insert("package".into(), origin);
    let plain = !internal_name(analysis, name);
    if plain {
        completion_fields(analysis, def.name, &mut record);
    }
    let record = std::sync::Arc::new(record);
    Some(ScopeRow { name: name.to_string(), tier, record, plain, of: RowOf::Def(i), more: Default::default() })
}

/// The row of `sym` as the format has it. Its arguments only where the run's end means the same: the probe asks there.
fn format_row(analysis: &Analysis, sym: Sym) -> Option<ScopeRow> {
    let meaning = analysis.kernel.as_ref()?.meaning(sym);
    let name = analysis.interner.name(sym);
    if unprintable_name(name) {
        return None;
    }
    let mut record = Map::new();
    record.insert("name".into(), json!(analysis.interner.cs(sym)));
    record.insert("tag".into(), json!(meaning.kind()));
    let mac = meaning.as_macro().map(|m| &**m);
    record.insert("effective".into(), json!(effective_of(analysis, sym, mac, None)));
    record.insert("package".into(), json!("kernel"));
    let plain = !internal_name(analysis, name);
    if plain && analysis.env.meaning(sym) == meaning {
        completion_fields(analysis, sym, &mut record);
    }
    let record = std::sync::Arc::new(record);
    let (of, more) = (RowOf::Format(sym), Default::default());
    Some(ScopeRow { name: name.to_string(), tier: 2, record, plain, of, more })
}

/// Whether `def` is its name's row, or the meaning at the run's end is.
fn recorded(analysis: &Analysis, def: &crate::analysis::facts::Definition, top: &HashMap<FileId, u16>) -> bool {
    lasting(def, top) || !analysis.kernel_sites.contains_key(&def.name)
}

fn scope_rows(analysis: &Analysis) -> ScopeRows {
    scope_rows_from(analysis, None)
}

/// [`scope_rows`] of `analysis` built now, the rows of the format's names taken from `prior`'s
/// where the name has the same number and meaning in both: an edit seldom changes them.
pub fn carry_scope(prior: &Analysis, analysis: &Analysis) {
    if let Some(rows) = prior.scope_rows.get().map(|k| k.get::<ScopeRows>()) {
        kept(&analysis.scope_rows, || scope_rows_from(analysis, Some((prior, rows))));
    }
}

fn scope_rows_from(analysis: &Analysis, prior: Option<(&Analysis, &ScopeRows)>) -> ScopeRows {
    // the names both runs number alike: a meaning that names others means the same in both
    let same = prior.map_or(0, |(p, _)| analysis.interner.alike(&p.interner) as u32);
    let kept: HashMap<&str, &ScopeRow> =
        prior.map(|(_, rows)| rows.rest.iter().map(|r| (r.name.as_str(), r)).collect()).unwrap_or_default();
    // a definition's row, from the prior run's where a file outside the project made the same
    // definition at the same place: an edit changes the project's files only
    fn path(a: &Analysis, f: FileId) -> &str {
        a.files.get(usize::from(f)).map_or("", |f| f.path.as_str())
    }
    let built: HashMap<(&str, &str, u32, u32), (&crate::analysis::facts::Definition, &ScopeRow)> = prior
        .map(|(p, rows)| {
            (p.facts.defs.iter().zip(&rows.defs))
                .filter_map(|(d, row)| {
                    Some((
                        (p.interner.name(d.name), path(p, d.span.file), d.span.line, d.span.col),
                        (d, row.get()?.as_ref()?),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let defs = (analysis.facts.defs.iter().enumerate())
        .map(|(i, d)| {
            let cell = std::sync::OnceLock::new();
            let key = (analysis.interner.name(d.name), path(analysis, d.span.file), d.span.line, d.span.col);
            if d.name.0 < same
                && !analysis.project_file(d.span.file)
                && let Some((p, row)) = built.get(&key)
                && p.mac == d.mac
                && p.package.map(|s| s.0) == d.package.map(|s| s.0)
                && d.package.is_none_or(|s| s.0 < same)
            {
                let _ = cell.set(Some(ScopeRow { of: RowOf::Def(i), ..(*row).clone() }));
            }
            cell
        })
        .collect();
    // the names a definition shows; one with only passing definitions shows the format's meaning
    let top = file_depths(analysis);
    let shows_def: BTreeSet<Sym> =
        (analysis.facts.defs.iter()).filter(|d| recorded(analysis, d, &top)).map(|d| d.name).collect();
    let mut rest = Vec::new();
    for i in 0..analysis.interner.len() as u32 {
        crate::util::progress::pause();
        let sym = Sym(i);
        // A name the document defines later is not the kernel's meaning: `env.meaning` is the run's final state.
        if shows_def.contains(&sym) {
            continue;
        }
        let meaning = analysis.env.meaning(sym);
        if matches!(meaning, Meaning::Undefined) {
            continue;
        }
        let name = analysis.interner.name(sym);
        let tag = meaning.kind();
        // Without `all`: invokable commands only, not the registers and characters the kernel holds one of
        // per number, which would outnumber the useful names many times over.
        if unprintable_name(name) {
            continue;
        }
        // a math character constant (`\alpha`, `\sum`) is spelled like a command
        let math_char = matches!(
            meaning,
            Meaning::Register(crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar, _)
        );
        let plain = !internal_name(analysis, name) && (matches!(tag, "primitive" | "macro") || math_char);
        // `\X` and `\endX` both macros: an environment the format made
        let base = name.strip_prefix("end").filter(|b| !b.is_empty()).unwrap_or(name);
        let partner = if base.len() == name.len() { format!("end{name}") } else { base.to_string() };
        let paired = tag == "macro"
            && analysis.interner.lookup(&partner).is_some_and(|p| analysis.env.meaning(p).as_macro().is_some());
        let tag = if paired { "environment" } else { tag };
        if let Some((p, _)) = prior
            && i < same
            && let Some(row) = kept.get(name)
            && row.plain == plain
            && row.record.get("tag").and_then(Json::as_str) == Some(tag)
            && p.env.meaning(sym) == meaning
        {
            rest.push(ScopeRow { of: RowOf::Held(sym), ..(*row).clone() });
            continue;
        }
        let mut record = Map::new();
        record.insert("name".into(), json!(analysis.interner.cs(sym)));
        record.insert("tag".into(), json!(tag));
        record.insert("effective".into(), json!(effective_of(analysis, sym, meaning.as_macro().map(|m| &**m), None)));
        record.insert("package".into(), json!("kernel"));
        // only the names a document spells: the kernel's tens of thousands of internals are not followed
        if plain {
            completion_fields(analysis, sym, &mut record);
        }
        let (of, more) = (RowOf::Held(sym), Default::default());
        let record = std::sync::Arc::new(record);
        rest.push(ScopeRow { name: name.to_string(), tier: 2, record, plain, of, more });
    }
    ScopeRows { defs, rest, places: Default::default() }
}

/// What a completion list needs of `sym` beyond its shape, cheap enough for every name in scope:
/// `args`, the arguments a call reads as letters (`m` mandatory, `o` optional, `s` a star:
/// `\\section` is `som`, empty for none) when they are all of these, absent while not known ([`call_items`]),
/// and `math` where it is known to need math ([`crate::analysis::probe::needs_math`]).
fn completion_fields(analysis: &Analysis, sym: Sym, record: &mut Record) {
    if let Some(args) = arg_letters(analysis, sym) {
        record.insert("args".into(), json!(args));
    }
    if crate::analysis::probe::known_math(analysis, sym) == Some(true) {
        record.insert("math".into(), json!(true));
    }
}

/// The names authors type most (`completion.common`, `completion.pick`) that the run knows.
fn typed_most(analysis: &Analysis) -> Vec<Sym> {
    let cfg = &analysis.settings.conventions.completion;
    cfg.common.iter().chain(&cfg.pick).filter_map(|n| analysis.interner.lookup(n)).collect()
}

/// Works out what the names a list offers take, those authors type most first (`completion.common`,
/// `completion.pick`), with `all` every name [`scope_lean`] lists: so the list writes them as a hover does. A run of
/// the engine each ([`crate::analysis::probe::work_out`]): for a listing or an idle server, never for an answer.
pub fn probe_offered(analysis: &Analysis, all: bool) {
    let first = typed_most(analysis);
    let rest = match all {
        true => scope_named(analysis, None, false, |_| true),
        false => Vec::new(),
    };
    // of thousands of names only those an author types: `\msg text > …` and `\c_…` are in no list of the document's text
    let typed = |row: &&&ScopeRow| row.plain && crate::linter::shared::writable(row.name.trim_start_matches('\\'));
    let rest = rest.iter().filter(typed).filter_map(|row| analysis.interner.lookup(&row.name));
    try_names(analysis, &first);
    // of the others a list asks for math what it shows
    let defined = |sym: &Sym| !matches!(analysis.env.meaning(*sym), Meaning::Undefined);
    crate::analysis::probe::work_out(analysis, rest.filter(defined));
}

/// What `syms` take and whether they need math.
fn try_names(analysis: &Analysis, syms: &[Sym]) {
    let defined = |sym: &Sym| !matches!(analysis.env.meaning(*sym), Meaning::Undefined);
    let syms = || syms.iter().copied().filter(defined);
    crate::analysis::probe::work_out(analysis, syms());
    for sym in syms() {
        crate::analysis::probe::needs_math(analysis, sym);
        crate::util::progress::pause();
    }
}

/// The `\env` of each environment an author is likely to begin: those the project's text begins, those it defines, then
/// those of `completion.common`.
pub fn likely_environments(analysis: &Analysis) -> Vec<Sym> {
    let lookup = |name: &str| analysis.interner.lookup(name);
    let begun = (analysis.facts.occurrences.iter())
        .filter(|o| o.kind == OccKind::BeginEnvironment && analysis.project_file(o.span.file))
        .filter_map(|o| lookup(&o.key));
    let own = analysis.facts.defs.iter().filter(|d| analysis.project_file(d.span.file)).map(|d| d.name);
    let common = analysis.settings.conventions.completion.common.iter().filter_map(|n| lookup(n));
    let ends = |sym: &Sym| {
        let end = lookup(&format!("end{}", analysis.interner.name(*sym)));
        end.is_some_and(|end| analysis.env.is_defined(end)) && analysis.env.is_defined(*sym)
    };
    let mut seen = crate::fixed::HashSet::<Sym>::default();
    begun.chain(own).chain(common).filter(|sym| seen.insert(*sym) && ends(sym)).collect()
}

/// What an idle server works out unasked: what the likely environments' `\begin` reads, then what the commands the
/// project's own text calls take, those nearest `near` (a file and line) first. At most `left` names that need a run of
/// the engine; kept answers cost none.
pub fn probe_used(analysis: &Analysis, near: Option<(FileId, u32)>, left: &mut usize) {
    let mut used: Vec<(u32, Sym)> = (analysis.facts.expansions.iter())
        .filter(|e| e.package.is_none() && analysis.project_file(e.span.file))
        .map(|e| {
            let near = near.filter(|n| n.0 == e.span.file);
            (near.map_or(u32::MAX, |n| n.1.abs_diff(e.span.line)), e.name)
        })
        .collect();
    used.sort_by_key(|u| u.0);
    let mut seen = crate::fixed::HashSet::<Sym>::default();
    let environments = likely_environments(analysis).into_iter().map(|sym| (sym, true));
    for (sym, environment) in environments.chain(used.into_iter().map(|(_, sym)| (sym, false))) {
        if *left == 0 {
            break;
        }
        if !seen.insert(sym) || matches!(analysis.env.meaning(sym), Meaning::Undefined) {
            continue;
        }
        let ((), runs) = crate::util::work::during("probe", || match environment {
            true => _ = crate::analysis::probe::begun(analysis, sym),
            false => {
                crate::analysis::probe::work_out(analysis, [sym]);
                crate::analysis::probe::needs_math(analysis, sym);
            }
        });
        *left -= usize::from(runs > 0);
        crate::util::progress::pause();
    }
}

/// Ends what a list had no time for ([`crate::analysis::probe::in_time`]): for an idle server, as [`probe_offered`].
pub fn probe_left(analysis: &Analysis) {
    let next = || crate::util::lock(&analysis.sandboxes.left).last().copied();
    while let Some(sym) = next() {
        crate::analysis::probe::work_out(analysis, [sym]);
        crate::util::lock(&analysis.sandboxes.left).retain(|s| *s != sym);
    }
}

/// The arguments a call of `sym` reads as `m`, `o` and `s` letters ([`completion_fields`]), from
/// [`call_items`] without a new probe: empty where it reads none. `None` where that is not known yet, or an argument
/// is of another kind (delimited, a keyword).
pub fn arg_letters(analysis: &Analysis, sym: Sym) -> Option<String> {
    letters_of(&call_items(analysis, sym, false)?)
}

/// `read`, all a call reads, in the letters of [`arg_letters`]. Text up to the brace of the next argument
/// (`\\def\\textcolor#1#{…}`) may be empty, so a call leaves it out as it does an optional argument: `o`.
pub fn letters_of(read: &[crate::engine::tex::ArgType]) -> Option<String> {
    use crate::engine::tex::ArgType as A;
    (read.iter().enumerate())
        .map(|(at, i)| match i {
            A::Mandatory => Some('m'),
            A::Optional(_) | A::Delimited { open: '[', close: ']', required: false, .. } => Some('o'),
            A::Until(end) if end == "{" && matches!(read.get(at + 1), Some(A::Mandatory)) => Some('o'),
            A::Star => Some('s'),
            _ => None,
        })
        .collect()
}

/// What a call of `sym` reads, item by item, where the sandbox saw all of it ([`crate::analysis::probe::takes`]):
/// worked out now with `probe`, else as far as it is kept. `None` while it is not known, never "reads nothing". A
/// control sequence a macro's own parameter took (`\newcommand{\x}`) is a mandatory argument. One a primitive reads
/// straight (`\let`) stays what it is: no braces may hold it.
pub fn call_items(analysis: &Analysis, sym: Sym, probe: bool) -> Option<Vec<crate::engine::tex::ArgType>> {
    use crate::engine::tex::ArgType as A;
    let found = match probe {
        true => crate::analysis::probe::takes(analysis, sym),
        false => crate::analysis::probe::taken(analysis, sym).flatten(),
    }?;
    let bare = found.bare.clone();
    let mut items = found.whole()?;
    for (i, item) in items.iter_mut().enumerate() {
        if matches!(item, A::Quantity(k) if k == "cs") && !bare.contains(&i) {
            *item = A::Mandatory;
        }
    }
    Some(items)
}

/// Arguments a command consumes, as a range: its parameter text, plus what it dispatches on (a star, the next character).
/// `max` is `null` when unbounded (`\csname`, `\halign`); `render::plain` shows `1-3` or `1+`.
/// What the command was seen to read, in order: `{1}` mandatory, `[2]` optional, `*` a star.
/// Recorded while it runs, so it is what the command really consumes.
fn observed_shape(
    analysis: &Analysis,
    sym: crate::engine::tex::Sym,
    slot: &dyn Fn(u8, char) -> String,
) -> Option<String> {
    let shape = analysis.facts.shapes.get(&sym)?;
    let mut out = String::new();
    let mut items = shape.chars();
    let mut n = 0u8;
    while let Some(open) = items.next() {
        if open == '*' {
            out.push('*');
            continue;
        }
        let close = items.next()?;
        n += 1;
        let _ = write!(out, "{open}{}{close}", slot(n, open));
    }
    Some(out)
}

/// How many items a shape holds: a `*` stands on its own, and every other
/// item is the pair of delimiters around it, whatever they are — `xparse`
/// takes `D<>{…}` as readily as `O{…}`.
fn shape_items(shape: &str) -> usize {
    let stars = shape.matches('*').count();
    stars + (shape.chars().count() - stars) / 2
}

/// `min` counts the mandatory arguments in an observed shape, `max` every
/// item in it.
fn shape_bounds(shape: &str) -> (u8, Option<u8>) {
    let mandatory = shape.matches('{').count() as u8;
    (mandatory, Some(shape_items(shape) as u8))
}

/// What a call of the macro `sym` reads, where the sandbox saw all of it ([`crate::analysis::probe::takes`]).
pub fn signature(analysis: &Analysis, sym: crate::engine::tex::Sym) -> Option<crate::engine::tex::ArgSpec> {
    crate::analysis::probe::takes(analysis, sym).filter(|p| p.complete && !p.refused()).map(|p| p.spec)
}

/// The environment `\begin{name}` runs `sym` for: a macro `\name` beside a macro `\endname`, as
/// `\begin` and `\end` call them (ltmiscen), or a definition recorded as an environment's half.
pub fn environment_name(analysis: &Analysis, sym: crate::engine::tex::Sym) -> Option<String> {
    let cs = analysis.interner.cs(sym);
    let name = crate::engine::tex::bare_name(&cs);
    let end = analysis.interner.lookup(&format!("end{name}"));
    let halves = analysis.env.meaning(sym).as_macro().is_some()
        && end.is_some_and(|e| analysis.env.meaning(e).as_macro().is_some());
    (halves || analysis.defs_of(sym).iter().any(|&i| analysis.facts.defs[i].tag == "environment"))
        .then(|| name.to_string())
}

/// What the sandbox says a call of `sym` reads ([`crate::analysis::probe`]), in one notation
/// ([`crate::analysis::probe::raw_of`]): worked out now at the state `view` names, in a listing (`view` none) as far
/// as it is kept. Of `mac` where it is no longer the meaning in force, and while nothing is worked out, what its
/// parameter text reads (tex.web § 391): a lower bound, never complete.
fn probed(
    analysis: &Analysis,
    sym: crate::engine::tex::Sym,
    mac: Option<&crate::engine::tex::MacroDef>,
    view: Option<crate::analysis::probe::State>,
) -> Option<crate::analysis::probe::Probed> {
    use crate::analysis::probe::{self, State};
    let own = || {
        let spec = crate::engine::tex::ArgSpec::from_parameter_text(&mac?.parameter_text, &analysis.interner)?;
        let spec = crate::engine::tex::ArgSpec { raw: probe::raw_of(&spec.items), ..spec };
        Some(probe::Probed { spec, complete: false, error: None, forms: Vec::new(), body: false, bare: Vec::new() })
    };
    let current = analysis.env.meaning(sym);
    let found = match view {
        // a state the run kept runs the meaning in force there; one it did not keep is the end of the run's
        Some(State::Preamble) if analysis.preamble.is_some() => probe::probe(analysis, sym, State::Preamble),
        Some(State::Start) if analysis.preamble.is_some() && analysis.kernel.is_some() => {
            probe::probe(analysis, sym, State::Start)
        }
        _ if mac.is_some_and(|m| !current.as_macro().is_some_and(|c| c.same_as(m))) => None,
        None => probe::taken(analysis, sym).flatten(),
        Some(_) => {
            probe::show(sym);
            probe::probe(analysis, sym, State::End)
        }
    };
    found.or_else(own)
}

/// The fewest arguments `def` takes: those of its parameter text (tex.web § 391), and what a kept answer adds.
pub fn takes_min(analysis: &Analysis, def: &crate::analysis::facts::Definition) -> Option<u8> {
    Some(takes_of(analysis, def.name, def.mac.as_deref(), None).get("min")?.as_u64()? as u8)
}

/// Arguments a command consumes, as `{min, max}`: its mandatory items. `max` is `null` when unbounded
/// (`\csname`, `\halign`) or unseen: not worked out yet, or the sandbox did not see the call's end. A primitive's
/// bounds are what was seen of it, else its catalog entry.
fn takes_of(
    analysis: &Analysis,
    sym: crate::engine::tex::Sym,
    mac: Option<&crate::engine::tex::MacroDef>,
    view: Option<crate::analysis::probe::State>,
) -> Json {
    let (mut low, mut high) = match analysis.env.meaning(sym).prim() {
        Some(prim) => match analysis.facts.shapes.get(&sym) {
            Some(shape) => shape_bounds(shape),
            None => crate::engine::builtins::takes(prim),
        },
        None => (0, Some(0)),
    };
    if let Some(mac) = mac {
        (low, high) = (mac.parameter_text.arity, None);
        if let Some(p) = probed(analysis, sym, Some(mac), view) {
            use crate::engine::tex::ArgType as A;
            // a star or token flag is a form of the call, no argument (`\section*` takes one or two)
            let arguments = p.spec.items.iter().filter(|i| !matches!(i, A::Literal(_) | A::Star | A::TokenFlag(_)));
            let needed =
                |i: &&A| matches!(i, A::Mandatory | A::Until(_) | A::Quantity(_) | A::Delimited { required: true, .. });
            // a text up to a `{` may be empty
            let needed = |i: &&A| needed(i) && !matches!(i, A::Until(d) if d == "{");
            low = arguments.clone().filter(needed).count() as u8;
            // an environment's body grab ends what `\begin` reads: its end is seen
            let seen = p.body || p.complete && !p.refused();
            high = seen.then_some(arguments.count() as u8);
        }
        // A call that was seen to read more than that settles it.
        if let Some((seen_low, seen_high)) = analysis.facts.shapes.get(&sym).map(|s| shape_bounds(s)) {
            low = low.max(seen_low);
            high = match (high, seen_high) {
                (Some(h), Some(seen)) => Some(h.max(seen)),
                _ => None,
            };
        }
    }
    // a macro's end unseen is no bound: `unseen` says so, apart from an unbounded primitive's
    match (high, mac) {
        (None, Some(_)) => json!({ "min": low, "max": high, "unseen": true }),
        _ => json!({ "min": low, "max": high }),
    }
}

/// What a call to this command looks like: `*?` when it takes a star,
/// `[n]` for an optional argument (`[default]` when the default shows),
/// `{n}` for a mandatory one, `…` where the probe could not see the end.
/// A primitive the probe finds nothing for shows the bounds
/// `builtins::takes` gives it, mandatory arguments first.
fn effective_of(
    analysis: &Analysis,
    sym: crate::engine::tex::Sym,
    mac: Option<&crate::engine::tex::MacroDef>,
    view: Option<crate::analysis::probe::State>,
) -> String {
    shape_of(analysis, sym, mac, view, None)
}

/// How a call of `sym` reads, each argument by name, never a bare number
/// or a default: the name the documentation's usage line `doc` gives the
/// argument in the same kind of bracket, in order, else the type the run
/// gives it, else its place (`⟨arg2⟩`).
fn usage_of(
    analysis: &Analysis,
    sym: crate::engine::tex::Sym,
    mac: Option<&crate::engine::tex::MacroDef>,
    view: Option<crate::analysis::probe::State>,
    doc: Option<&str>,
    said: &[(u8, String)],
) -> String {
    let calls = std::cell::RefCell::new(Vec::new());
    shape_of(
        analysis,
        sym,
        mac,
        view,
        Some(&|n, open| {
            calls.borrow_mut().push((n, open));
            String::new()
        }),
    );
    let calls = calls.into_inner();
    // `{⟨cmd⟩}[⟨nargs⟩]`: each placeholder with the bracket before it.
    let given: Vec<(char, &str)> = doc
        .map(|d| {
            d.split('⟨')
                .zip(d.split('⟨').skip(1))
                // a bare placeholder (`\tl_set:Nn ⟨tl var⟩`) is a mandatory argument
                .filter_map(|(before, p)| {
                    let open = before.chars().last().filter(|c| "[(<".contains(*c)).unwrap_or('{');
                    Some((open, p.split_once('⟩')?.0))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut documented: HashMap<u8, &str> = HashMap::default();
    let mut next = 0;
    for &(n, open) in &calls {
        if let Some(k) = given[next.min(given.len())..].iter().position(|(o, _)| *o == open) {
            documented.insert(n, given[next + k].1);
            next += k + 1;
        }
    }
    let types = match calls.iter().any(|(n, _)| *n > 0) {
        true => slot_types(analysis, sym, probed(analysis, sym, mac, view).as_ref()).1,
        false => Vec::new(),
    };
    let typed = |n: u8| {
        use crate::analysis::roles::Ty;
        types
            .iter()
            .find(|(k, t)| *k == usize::from(n) && !matches!(t, Ty::Bottom | Ty::Top))
            .map(|(_, t)| t.to_string())
    };
    let line = shape_of(
        analysis,
        sym,
        mac,
        view,
        Some(&|n, _| {
            let commented = said.iter().find(|(k, _)| *k == n).map(|(_, t)| t.trim_end_matches('.').to_string());
            let name = commented.or_else(|| documented.get(&n).map(|d| d.to_string())).or_else(|| typed(n));
            let place = if n == 0 { "command".to_string() } else { format!("arg{n}") };
            format!("⟨{}⟩", name.unwrap_or(place))
        }),
    );
    // an environment as it is written: `\begin{name}`, its arguments, its body, `\end{name}`
    let cs = analysis.interner.cs(sym);
    match (environment_name(analysis, sym), line.strip_prefix(cs.as_str())) {
        (Some(env), Some(args)) => {
            let body = if args.ends_with('…') { "" } else { " … " };
            format!("\\begin{{{env}}}{args}{body}\\end{{{env}}}")
        }
        _ => line,
    }
}

/// [`effective_of`]; with `named`, each argument by the name it gives
/// argument `n` opened by a bracket (`0`: the name a definer defines),
/// a default as a hint (`[⟨arguments⟩ = 0]`), never as the label.
fn shape_of(
    analysis: &Analysis,
    sym: crate::engine::tex::Sym,
    mac: Option<&crate::engine::tex::MacroDef>,
    view: Option<crate::analysis::probe::State>,
    named: Option<&dyn Fn(u8, char) -> String>,
) -> String {
    let slot = |n: u8, open: char| named.map_or_else(|| n.to_string(), |f| f(n, open));
    use crate::engine::tex::ArgType as A;
    let cs = analysis.interner.cs(sym);
    let mut body = String::new();
    let mut star = false;
    let mut n = 0u8;
    let primitive = analysis.env.meaning(sym).prim().filter(|_| mac.is_none());
    // plain TeX reads an undelimited argument as a token or a group: its usage shows no braces
    let bare = std::cell::Cell::new(0);
    let undelimited = |n: u8| match named.is_some() && analysis.plugins.kernel.is_plain_family() {
        true => {
            bare.set(bare.get() + 1);
            slot(n, '{')
        }
        false => format!("{{{}}}", slot(n, '{')),
    };
    // A definer reads a parameter text, which no probe can count: its
    // syntax is The TeXbook's.
    let definer = matches!(primitive, Some(crate::engine::builtins::Primitive::Def { .. }));
    if let Some(rest) =
        definer.then(|| crate::knowledge::primitives::usage(crate::engine::tex::bare_name(&cs))).flatten()
    {
        return format!("{cs}{rest}");
    }
    let found = match primitive {
        // A primitive's syntax is not all arguments (`\def`, `\count0=`):
        // the probe counts only when it read some.
        Some(_) => probed(analysis, sym, None, view).filter(|p| p.complete && !p.spec.items.is_empty()),
        None => mac.and_then(|m| probed(analysis, sym, Some(m), view)),
    };
    match (found, mac, primitive) {
        (Some(p), ..) => {
            for item in &p.spec.items {
                match item {
                    A::Star => star = true,
                    A::Mandatory => {
                        n += 1;
                        body.push_str(&undelimited(n));
                    }
                    // its default shows, and it takes its parameter number all the same:
                    // `#1` of the types is the optional argument
                    A::Optional(optional) => {
                        n += 1;
                        let _ = match (optional.left_out.text(), named) {
                            (Some(default), Some(_)) => write!(body, "[{} = {default}]", slot(n, '[')),
                            (Some(default), None) => write!(body, "[{default}]"),
                            (None, _) => write!(body, "[{}]", slot(n, '[')),
                        };
                    }
                    A::TokenFlag(c) => {
                        let _ = write!(body, "{c}?");
                    }
                    A::Keyword { word, value } => {
                        let value = value.as_deref().map(|v| format!(" ⟨{v}⟩")).unwrap_or_default();
                        let _ = write!(body, " [{word}{value}]");
                    }
                    A::Quantity(value) if value == crate::analysis::probe::SWITCH => body.push_str(value),
                    A::Quantity(value) if value == "cs" && named.is_some() => {
                        let _ = write!(body, "{{{}}}", slot(0, '{'));
                    }
                    A::Quantity(value) => {
                        let _ = write!(body, "⟨{value}⟩");
                    }
                    A::Delimited { open, close, required, optional } => {
                        n += 1;
                        let mark = if *required { "" } else { "?" };
                        let _ = match optional.left_out.text() {
                            Some(d) if named.is_some() => write!(body, "{open}{} = {d}{close}{mark}", slot(n, *open)),
                            Some(d) => write!(body, "{open}{d}{close}{mark}"),
                            None => write!(body, "{open}{}{close}{mark}", slot(n, *open)),
                        };
                    }
                    A::Embellishment(marks) => {
                        for (c, _) in marks {
                            n += 1;
                            let _ = write!(body, "{c}{{{}}}?", slot(n, '{'));
                        }
                    }
                    // `#{`: a text of its own, no group, and the `{` stays for what follows to read
                    A::Until(delimiter) if delimiter == "{" => {
                        n += 1;
                        body.push_str(&slot(n, '{'));
                    }
                    A::Until(delimiter) => {
                        n += 1;
                        let _ = write!(body, "{{{}}}{delimiter}", slot(n, '{'));
                    }
                    // A control word's name ends before the text, which
                    // the call writes after a space.
                    A::Literal(text) => {
                        let word = crate::engine::tex::bare_name(&cs).chars().count() > 1
                            || cs.chars().last().is_some_and(char::is_alphabetic);
                        if body.is_empty() && word && text.starts_with(char::is_alphabetic) {
                            body.push(' ');
                        }
                        body.push_str(text);
                    }
                }
            }
            if !p.complete {
                body.push('…');
            }
        }
        (None, Some(mac), _) => {
            for _ in 0..mac.parameter_text.arity {
                n += 1;
                body.push_str(&undelimited(n));
            }
        }
        // no complete probe: The TeXbook's syntax where one is known, not a count of arguments
        // only while the name still means its own primitive (`\let\def\relax` does not)
        (None, None, Some(prim))
            if crate::knowledge::primitives::usage(crate::engine::tex::bare_name(&cs)).is_some()
                && crate::engine::builtins::primitive_names(analysis.plugins.engine)
                    .get(crate::engine::tex::bare_name(&cs))
                    == Some(&prim) =>
        {
            return format!(
                "{cs}{}",
                crate::knowledge::primitives::usage(crate::engine::tex::bare_name(&cs)).unwrap_or_default()
            );
        }
        (None, None, Some(prim)) => {
            let (low, high) = crate::engine::builtins::takes(prim);
            for i in 1..=low {
                let _ = write!(body, "{{{}}}", slot(i, '{'));
            }
            match high {
                Some(high) => {
                    for i in (low + 1)..=high {
                        let _ = write!(body, "[{}]", slot(i, '['));
                    }
                }
                None => body.push_str("[..]"),
            }
        }
        (None, None, None) => {}
    }
    // A star that only some calls use is optional, not part of every call,
    // so it reads as `*?` (the way an optional argument reads as `[…]`).
    let declared = format!("{}{body}", if star { "*?" } else { "" });
    // What the command was seen to read wins when it read more than that.
    let seen = analysis.facts.shapes.get(&sym);
    let stated = declared.chars().filter(|c| matches!(c, '{' | '[' | '(' | '*')).count() + bare.get();
    if let (Some(shape), Some(observed)) = (seen, observed_shape(analysis, sym, &slot))
        && shape_items(shape) > stated
    {
        return format!("{cs}{observed}");
    }
    format!("{cs}{declared}")
}

/// What the macro's body expanded while it ran, unlike `calls` (names merely named): each
/// [`crate::analysis::facts::Expansion`] with this macro as caller, deduplicated and capped.
/// Empty if never invoked. Split by conditional nesting: a name outside every `\if…` arm, or in
/// an outermost test, always runs (`expands`); one inside an arm may (`may_expand`).
fn insert_expands(record: &mut Record, analysis: &Analysis, sym: Sym, mac: &crate::engine::tex::MacroDef) {
    use crate::engine::builtins::Primitive as P;
    let mut always = BTreeSet::new();
    let mut depth = 0usize;
    for token in mac.replacement_text.iter() {
        let crate::engine::tex::Tok::Cs(name) = token.tok else { continue };
        match analysis.env.meaning(name) {
            Meaning::Primitive(P::If(_)) => {
                if depth == 0 {
                    always.insert(name);
                }
                depth += 1;
            }
            Meaning::Primitive(P::Fi) => depth = depth.saturating_sub(1),
            Meaning::Primitive(P::Else | P::Or) => {}
            _ if depth == 0 => {
                always.insert(name);
            }
            _ => {}
        }
    }
    // callees listed, definite and potential together
    const CALLEE_CAP: usize = 12;
    let mut seen = BTreeSet::new();
    let (mut definite, mut potential) = (Vec::new(), Vec::new());
    for expansion in &analysis.facts.expansions {
        // A test is a callee; the arms' ends are not.
        let test = matches!(analysis.env.meaning(expansion.name), Meaning::Primitive(P::Else | P::Or | P::Fi));
        // a value the run did not know (`\year`'s digits) stands where a token was: no callee
        let value = analysis.interner.name(expansion.name).starts_with(crate::engine::tex::UNKNOWN_PREFIX);
        if expansion.within != Some(sym) || test || value || !seen.insert(expansion.name) || seen.len() > CALLEE_CAP {
            continue;
        }
        let list = if always.contains(&expansion.name) { &mut definite } else { &mut potential };
        list.push(json!(analysis.interner.cs(expansion.name)));
    }
    for (key, list) in [("expands", definite), ("may_expand", potential)] {
        put_nonempty(record, key, list);
    }
}

/// The names the document's calls of `sym` define and leave defined after
/// the call: made globally or at the call's own group level (`\pgfmathparse`
/// leaves `\pgfmathresult`). `creates` lists the public ones, `creates_internal`
/// the internal ones by the naming conventions.
/// Up to how many created names a record lists, per kind.
const CREATED: usize = 24;

/// What [`record_for_def`] reads of the whole run, alike for every definition.
#[derive(Clone)]
pub struct Explained {
    /// The project's calls that load no file (what one defines is its own), in run order, with their group depth.
    calls: Vec<(crate::engine::env::NodeId, Sym, u16)>,
    /// [`crate::analysis::probe::all_environments`].
    environments: Vec<Sym>,
}

/// The answer of type `T` a run keeps in `slot`, made on first use.
fn kept<T: Clone + 'static>(slot: &std::sync::OnceLock<crate::project::told::Kept>, make: impl FnOnce() -> T) -> &T {
    crate::util::progress::built(slot, || crate::project::told::Kept::new(make())).get()
}

fn explained(analysis: &Analysis) -> &Explained {
    kept(&analysis.explained, || {
        let loading: BTreeSet<(FileId, u32, u32)> =
            analysis.facts.loads.iter().filter_map(|l| l.call).map(|c| (c.file, c.line, c.col)).collect();
        let project: Vec<bool> = (0..analysis.files.len()).map(|f| analysis.project_file(f as FileId)).collect();
        let own = |file: FileId| project.get(usize::from(file)).copied().unwrap_or_else(|| analysis.project_file(file));
        let mut calls: Vec<(crate::engine::env::NodeId, Sym, u16)> = (analysis.facts.expansions.iter())
            .filter(|e| own(e.span.file) && !loading.contains(&(e.span.file, e.span.line, e.span.col)))
            .filter_map(|e| Some((e.node?, e.name, e.depth)))
            .collect();
        calls.sort_by_key(|c| c.0);
        Explained { calls, environments: crate::analysis::probe::all_environments(analysis) }
    })
}

fn insert_creates(record: &mut Record, analysis: &Analysis, sym: Sym) {
    let calls = &explained(analysis).calls;
    let (mut public, mut internal) = (BTreeSet::new(), BTreeSet::new());
    for def in &analysis.facts.defs {
        let Some(&(_, call, depth)) = calls.get(calls.partition_point(|c| c.0 <= def.node).wrapping_sub(1)) else {
            continue;
        };
        if call != sym || def.name == sym || !(def.global || def.depth <= depth) {
            continue;
        }
        let name = analysis.interner.name(def.name);
        // A name no one can write (`\OT1/cmr/m/n/10`, `\<-6>msam5`: fonts the selection loaded)
        // is listed in neither kind. Letters, `@`, `_` and `:` can be written, letters alone by anyone.
        let one = name.chars().count() == 1;
        if !one && !name.chars().all(|c| c.is_alphabetic() || "@_:".contains(c)) {
            continue;
        }
        let spelled = one || name.chars().all(char::is_alphabetic);
        match analysis.settings.conventions.is_internal(name) || !spelled {
            true => internal.insert(analysis.interner.cs(def.name)),
            false => public.insert(analysis.interner.cs(def.name)),
        };
    }
    for (key, names) in [("creates", public), ("creates_internal", internal)] {
        put_nonempty(record, key, names.into_iter().take(CREATED).collect());
    }
}

/// `list` under `key`, unless it is empty.
/// The counter whose register the command `name` is.
pub fn counter_of<'a>(analysis: &Analysis, name: &'a str) -> Option<&'a str> {
    let count = |m: Meaning| matches!(m, Meaning::Register(crate::engine::tex::RegKind::Count, _));
    analysis.interner.lookup(name).filter(|s| count(analysis.env.meaning(*s)))?;
    let prefix = crate::analysis::machine::counter_prefix(&analysis.interner, &analysis.env)?;
    name.strip_prefix(prefix.as_str()).filter(|n| !n.is_empty() && !prefix.is_empty())
}

/// The other names of the counter whose register `sym` is.
fn insert_same_counter(record: &mut Record, analysis: &Analysis, sym: Sym, meaning: &Meaning) {
    if matches!(meaning, Meaning::Register(crate::engine::tex::RegKind::Count, _)) {
        let names = Counters::of(analysis);
        put_nonempty(record, "same_counter", names.others_of_register(analysis.interner.name(sym)));
    }
}

fn put_nonempty<T: serde::Serialize>(record: &mut Record, key: &str, list: Vec<T>) {
    if !list.is_empty() {
        record.insert(key.into(), json!(list));
    }
}

/// `body` and, when the meaning is a primitive rather than a macro, the
/// `kind: "primitive"` marker: a primitive has no replacement text, so its
/// body is its own name, the way `\show` would report it (tex.web § 1294).
fn body_of(
    analysis: &Analysis,
    sym: crate::engine::tex::Sym,
    mac: Option<&crate::engine::tex::MacroDef>,
) -> (Json, bool) {
    match mac {
        Some(m) => (json!(analysis.spelled(&m.replacement_text)), false),
        None => match analysis.env.meaning(sym) {
            // A name `\let` to a primitive (a `\newif` switch is `\iffalse`)
            // shows the primitive by its own name.
            Meaning::Primitive(p) => {
                let names = crate::engine::builtins::primitive_names(analysis.plugins.engine);
                let own = |n: &str| names.get(n) == Some(&p);
                let name = analysis.interner.name(sym);
                let shown = match own(name) {
                    true => name.to_string(),
                    false => names.keys().filter(|n| own(n)).min().cloned().unwrap_or_else(|| name.to_string()),
                };
                (json!(format!("\\{shown}")), true)
            }
            _ => (Json::Null, false),
        },
    }
}

/// Where a command is documented, and the link opening it: expl3 names in interface3, a package's
/// manual on CTAN, a LaTeX2e command in the kernel sources, a primitive in the TeX reference (an anchor each).
/// `kernel` is true for a name with no site of its own or one defined in the format file.
/// `"class"` for a name a loaded `\documentclass` defined, else `"package"`: the label `explain` gives.
fn class_or_package(analysis: &Analysis, package: Option<Sym>, file: FileId) -> &'static str {
    match (package, analysis.files.get(file as usize).map(|f| f.kind)) {
        (Some(_), Some(LoadKind::Class)) => "class",
        _ => "package",
    }
}

/// The manual that documents `sym`, and its page. `file` is where it is defined, when the run saw that.
fn documentation(
    analysis: &Analysis,
    sym: crate::engine::tex::Sym,
    package: Option<&str>,
    is_class: bool,
    meaning: &Meaning,
    kernel: bool,
    file: Option<crate::engine::tex::FileId>,
) -> Option<(String, String)> {
    let name = analysis.interner.name(sym);
    let path = file.and_then(|f| analysis.files.get(usize::from(f))).map(|f| f.path.as_str());
    if let Some(pkg) = package {
        let what = if is_class { "class" } else { "package" };
        return Some((format!("{what} {pkg}"), ctan(analysis, pkg, path)));
    }
    let source2e = || ("The LaTeX2e sources, source2e".to_string(), crate::plugins::docs::texdoc::url("source2e"));
    let engine = analysis.plugins.engine;
    // the kernel's `\let\MessageBreak\relax` is the kernel's command, not the primitive
    let renamed = kernel
        && analysis.kernel_sites.contains_key(&sym)
        && !crate::engine::builtins::primitive_names(engine).contains_key(name);
    if let Meaning::Primitive(p) = meaning
        && !renamed
    {
        let Some(primitive) = crate::engine::builtins::primitive_of(name, *p, engine) else {
            // a kernel command satex models with a primitive of its own
            return Some(source2e());
        };
        let manual = crate::engine::builtins::manual(primitive, engine)?;
        return Some((manual.title.to_string(), reference_link(manual, primitive)));
    }
    if !kernel {
        return None;
    }
    // expl3's public names, its private ones (`__`), and the switches its code defines
    let home = analysis.kernel_sites.get(&sym).and_then(|s| analysis.files.get(usize::from(s.file)));
    let expl3 = home.is_some_and(|f| f.path.contains("expl3"));
    if name.contains("__") && name.contains(':') {
        return Some(("source3".into(), crate::plugins::docs::texdoc::url("source3")));
    }
    if name.contains(':') || expl3 {
        return Some(("interface3".into(), crate::plugins::docs::texdoc::url("interface3")));
    }
    Some(match guides(analysis).get(name) {
        Some(guide) => (guide.clone(), crate::plugins::docs::texdoc::url(guide)),
        None => source2e(),
    })
}

/// The LaTeX guide that declares each kernel command, from the guides the installation holds: a `decl` block of
/// `usrguide`, `clsguide` and the others, a `function` block of a kernel module with a manual of its own (`lthooks`).
fn guides(analysis: &Analysis) -> &'static HashMap<String, String> {
    static GUIDES: std::sync::OnceLock<HashMap<String, String>> = std::sync::OnceLock::new();
    GUIDES.get_or_init(|| {
        let mut found = HashMap::default();
        for root in &analysis.distribution.roots {
            let doc = root.join("doc/latex/base");
            let files = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
            let mut all: Vec<std::path::PathBuf> = files(&doc);
            all.extend::<Vec<_>>(files(&root.join("source/latex/base")));
            all.sort();
            for file in all {
                let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
                let (guide, block) = match file.extension().and_then(|e| e.to_str()) {
                    Some("tex") if stem.ends_with("guide") => (stem.to_string(), "decl"),
                    Some("dtx") if doc.join(format!("{stem}-doc.pdf")).exists() => (format!("{stem}-doc"), "function"),
                    _ => continue,
                };
                let Ok(text) = crate::util::read(&file) else { continue };
                let text = String::from_utf8_lossy(&text);
                for part in text.split(&format!("\\begin{{{block}}}")).skip(1) {
                    // a `function` block names its commands in its argument, a `decl` block in its body
                    let end = if block == "decl" { "\\end{decl}" } else { "}" };
                    for word in part.split(end).next().unwrap_or_default().split('\\').skip(1) {
                        let name: String = word.chars().take_while(|c| c.is_ascii_alphabetic() || *c == '@').collect();
                        if name.chars().any(char::is_uppercase) {
                            found.entry(name).or_insert_with(|| guide.clone());
                        }
                    }
                }
            }
        }
        found
    })
}

/// The CTAN page of a package or class: its own where the file has a manual of its own (`array` in `tools/`), else that
/// of the package it belongs to (`scrkbase` in `koma-script/`, `pgfsys` below `pgf/`). Without the manuals, a folder
/// that holds no package of its name is taken for a bundle of packages with a page each.
pub fn ctan(analysis: &Analysis, name: &str, path: Option<&str>) -> String {
    let owner = path.and_then(|p| {
        let whole = analysis.settings.depp.package_of(p)?;
        let dir = Path::new(p).parent()?;
        let manuals = std::path::PathBuf::from(dir.to_str()?.replacen("/tex/", "/doc/", 1));
        let own = match manuals.is_dir() {
            true => manuals.join(format!("{name}.pdf")).exists(),
            false => dir.ends_with(&whole) && !LOADED.iter().any(|e| dir.join(format!("{whole}.{e}")).exists()),
        };
        (!own).then_some(whole)
    });
    format!("https://ctan.org/pkg/{}", owner.as_deref().unwrap_or(name))
}

/// One line per documented kernel command: what it is for. A primitive's is in its engine's entry.
const DESCRIPTIONS: &str = include_str!("../data/describe.tsv");

/// The one-line description of a kernel or primitive command, by name
/// without the backslash.
pub fn describe(name: &str) -> Option<&'static str> {
    static TABLE: std::sync::OnceLock<HashMap<&'static str, &'static str>> = std::sync::OnceLock::new();
    let primitive = crate::engine::engines::entry_of_any(name).map(|entry| entry.about);
    primitive.or_else(|| {
        TABLE.get_or_init(|| DESCRIPTIONS.lines().filter_map(|l| l.split_once('\t')).collect()).get(name).copied()
    })
}

/// What `name` with this meaning does: a kernel macro that took a
/// primitive's name (`\end`) has a row of its own, `latex:end`; the
/// primitive's row never describes it.
pub(crate) fn describe_meaning(analysis: &Analysis, name: &str, meaning: &Meaning) -> Option<&'static str> {
    if meaning.as_macro().is_none() {
        // a copy (`\tex_aftergroup:D`) does what the primitive it holds does
        let held = || analysis.interner.lookup(name).map(|sym| analysis.interner.name(analysis.env.identity(sym)));
        return describe(name).or_else(|| describe(held()?));
    }
    let does = describe(&format!("latex:{name}")).or_else(|| {
        (!crate::engine::builtins::primitive_names(analysis.plugins.engine).contains_key(name))
            .then(|| describe(name))
            .flatten()
    })?;
    // the document's own `\def\bar` is not the kernel's: satex's line is about that one
    let of_name = analysis.interner.lookup(name).map(|sym| analysis.defs_of(sym)).unwrap_or_default();
    let own = (of_name.iter().rev().map(|&i| &analysis.facts.defs[i]))
        .find(|d| d.mac.as_ref().zip(meaning.as_macro()).is_some_and(|(a, b)| a.same_as(b)))
        .is_some_and(|d| analysis.project_file(d.span.file));
    (!own).then_some(does)
}

/// Adds the `documentation`/`reference` link and, when the name has one, the
/// `does` description.
fn document(
    record: &mut Record,
    analysis: &Analysis,
    sym: crate::engine::tex::Sym,
    meaning: &Meaning,
    found: Option<(String, String)>,
) {
    let Some((doc, link)) = found else { return };
    record.insert("documentation".into(), json!(doc));
    record.insert("reference".into(), json!(link));
    if let Some(text) = describe_meaning(analysis, analysis.interner.name(sym), meaning) {
        record.insert("does".into(), json!(text));
    }
}

/// The page of `manual` that documents `name`, with an anchor where it has one per command.
fn reference_link(manual: &crate::engine::engines::Manual, name: &str) -> String {
    if !manual.anchors {
        return crate::plugins::docs::texdoc::url(manual.texdoc);
    }
    // The TeX reference manual gives every primitive its own anchor, the symbols one with their meaning.
    let anchor = match name {
        " " => "%5C]%20(control%20space)",
        "/" => "/%20(italic%20correction)",
        "-" => "-%20(discretionary%20hyphen)",
        name => name,
    };
    format!("https://www.tug.org/utilities/plain/cseq.html#{anchor}-rp")
}

/// Whether `file` is the format's own source, so a definition found there is
/// the kernel's, not the document's or a package's.
pub fn is_kernel_file(analysis: &Analysis, file: crate::engine::tex::FileId) -> bool {
    analysis.format.as_ref().is_some_and(|f| analysis.file_name(file) == f.source)
}

/// A record for one recorded [`crate::analysis::facts::Definition`]: what it is, what
/// it takes, what it does — the branch `explain` uses when the run recorded
/// a `\def`-family site for the name.
/// Which part of the run a record describes: all of it, or the preamble or
/// the document body when the two see different meanings.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Window {
    All,
    Preamble,
    Document,
    /// The document's start, where a name means what the format made it.
    Start,
}

impl Window {
    fn view(self) -> Option<crate::analysis::probe::State> {
        use crate::analysis::probe::State;
        Some(match self {
            Window::Preamble => State::Preamble,
            Window::Start => State::Start,
            Window::All | Window::Document => State::End,
        })
    }
}

/// How often `sym` was expanded within `window`.
fn uses_in(analysis: &Analysis, sym: Sym, window: Window) -> u32 {
    let boundary = explain_boundary(analysis, &ExplainAt::Preamble).ok().flatten();
    analysis
        .facts
        .expansions
        .iter()
        .filter(|e| e.name == sym)
        .filter(|e| match (window, boundary, e.node) {
            (Window::All, ..) | (_, None, _) => true,
            (Window::Preamble | Window::Start, Some(b), Some(n)) => n < b,
            (Window::Document, Some(b), Some(n)) => n >= b,
            (_, Some(_), None) => false,
        })
        .map(|e| e.count)
        .sum()
}

/// The other names one call defined together (`\newcounter{x}`'s `\c@x`, `\thex`). Package code's
/// definitions share the document's call that ran it; the document's own `\def`s stand where written.
/// Split as `creates` is: names a document spells, then the code's own.
fn defined_together(analysis: &Analysis, def: &crate::analysis::facts::Definition) -> [Vec<String>; 2] {
    let mut out: [Vec<String>; 2] = Default::default();
    for d in analysis.facts.defs.iter().filter(|d| d.name != def.name && d.span == def.span) {
        let name = analysis.interner.name(d.name);
        let spelled = name.chars().count() == 1 || name.chars().all(char::is_alphabetic);
        out[usize::from(internal_name(analysis, name) || !spelled)].push(analysis.interner.cs(d.name));
    }
    for names in &mut out {
        names.sort();
        names.dedup();
    }
    out
}

/// What the comment block above a definition says, as `comment` and per
/// argument `arguments` (`% #1 is the name`).
fn insert_comment(record: &mut Record, analysis: &Analysis, at: Span) {
    let Some(doc) = source_comment(analysis, at) else { return };
    record.insert("comment".into(), json!(doc.text));
    let args: Vec<String> = doc.params.iter().map(|(n, text)| format!("⟨arg{n}⟩ {text}")).collect();
    put_nonempty(record, "arguments", args);
}

/// The comment block above a definition in the project's own files, read
/// from the source.
fn source_comment(analysis: &Analysis, at: Span) -> Option<crate::knowledge::doccomment::DocComment> {
    if !analysis.project_file(at.file) {
        return None;
    }
    let path = analysis.files.get(usize::from(at.file))?.path.clone();
    let text = crate::project::overlay::read_to_string(Path::new(&path)).ok()?;
    crate::knowledge::doccomment::above(&text, at.line as usize, &analysis.settings.docs.comment_markers)
}

/// Every earlier meaning of `def`'s name, oldest first, each with the names a `\let` saved it as.
/// `None` if `def` is the only meaning.
fn redefinition_chain(analysis: &Analysis, def: &crate::analysis::facts::Definition) -> Option<Json> {
    use crate::analysis::facts::Definition;
    let mut prior: Vec<&Definition> = analysis
        .facts
        .defs
        .iter()
        .filter(|d| d.name == def.name && d.node < def.node && d.via != Some(d.name))
        .filter(|d| d.tag != "alias" && d.span != def.span && !is_kernel_file(analysis, d.span.file))
        .collect();
    prior.sort_by_key(|d| d.node);
    prior.dedup_by_key(|d| d.span);
    let kernel = analysis.kernel_sites.get(&def.name).copied();
    if prior.is_empty() && kernel.is_none_or(|k| k.file == def.span.file && k.line == def.span.line) {
        return None;
    }
    // The kernel's own meaning, which a `\let` before any redefinition copies.
    let kernel_body =
        analysis.kernel.as_ref().and_then(|k| k.meaning(def.name).as_macro().map(|m| m.replacement_text.clone()));
    let copies: Vec<&Definition> = analysis
        .facts
        .defs
        .iter()
        .filter(|d| d.tag == "alias" && d.name != def.name && d.node < def.node)
        .filter(|d| d.mac.is_some())
        .collect();
    let saved = |from: Option<&Definition>, to: &Definition| -> Vec<String> {
        let mut names: Vec<String> = copies
            .iter()
            .filter(|c| c.node > from.map_or(NodeId(0), |f| f.node) && c.span.file == to.span.file && c.node < to.node)
            .filter(|c| {
                let b = &c.mac.as_ref().expect("filtered").replacement_text;
                let original = match from {
                    Some(f) => f.mac.as_ref().map(|m| &m.replacement_text),
                    None => kernel_body.as_ref(),
                };
                // `\let` copies the body: the same tokens from the same places. A body replayed
                // from a cache is a copy of its own, so identity alone differs cold and warm.
                original.is_some_and(|a| {
                    a.is(b)
                        || !a.is_empty()
                            && a.len() == b.len()
                            && a.iter().zip(b.iter()).all(|(x, y)| x == y && x.span == y.span)
                })
            })
            .map(|c| analysis.interner.cs(c.name))
            .collect();
        names.sort();
        names.dedup();
        names
    };
    let step = |span: Span, package: Option<Sym>, role: &str, saved: Vec<String>| {
        let mut step = place(analysis, span);
        step.insert("role".into(), json!(role));
        let owner = class_or_package(analysis, package, span.file);
        // a hook-run definition names no package: its file does
        let named = match package {
            Some(p) => Some(analysis.interner.name(p).to_string()),
            None if !analysis.project_file(span.file) => {
                Path::new(&analysis.file_name(span.file)).file_stem().and_then(|n| n.to_str()).map(str::to_string)
            }
            None => None,
        };
        step.insert("package".into(), json!(named));
        step.insert("from".into(), json!(owner));
        put_nonempty(&mut step, "saved", saved);
        Json::Object(step)
    };
    let mut steps: Vec<Json> = Vec::new();
    let mut before: Option<&Definition> = None;
    if let Some(k) = kernel {
        let mut s = step(k, None, "kernel", Vec::new());
        s["package"] = json!("kernel");
        steps.push(s);
    }
    for (i, d) in prior.iter().copied().chain(std::iter::once(def)).enumerate() {
        let role = if i == prior.len() { "in force" } else { "redefined" };
        let tail = saved(before, d);
        if let Some(last) = steps.last_mut().filter(|_| !tail.is_empty()) {
            last["saved"] = json!(tail);
        }
        steps.push(step(d.span, d.package, role, Vec::new()));
        before = Some(d);
    }
    Some(Json::Array(steps))
}

fn record_for_def(analysis: &Analysis, def: &crate::analysis::facts::Definition, window: Window) -> Record {
    let mut record = place(analysis, def.span);
    if let Some(chain) = redefinition_chain(analysis, def) {
        record.insert("chain".into(), chain);
    }
    record.insert("name".into(), json!(analysis.interner.cs(def.name)));
    record.insert("tag".into(), json!(def.tag));
    record.insert("by".into(), json!(analysis.interner.cs(def.by)));
    insert_same_counter(&mut record, analysis, def.name, &analysis.env.meaning(def.name));
    insert_comment(&mut record, analysis, def.span);
    for (key, names) in ["together", "together_internal"].into_iter().zip(defined_together(analysis, def)) {
        put_nonempty(&mut record, key, names);
    }
    let made = analysis.defs_of(def.name);
    if made.iter().map(|&i| &analysis.facts.defs[i]).any(|d| d.via == Some(def.name) && d.node > def.node) {
        record.insert("once".into(), json!(true));
    }
    // A class is loaded the same way a package is (`def.package` names
    // either), but reads oddly as "package article" for a `\documentclass`;
    // the file it came from says which it really is.
    // What the format's file defines is the format's, whatever was being loaded when the run saw it.
    let kernel = is_kernel_file(analysis, def.span.file);
    let package = def.package.filter(|_| !kernel);
    let kind = class_or_package(analysis, package, def.span.file);
    record.insert(kind.into(), if kernel { json!("kernel") } else { symbol(analysis, package) });
    record.insert("arity".into(), json!(def.arity()));
    insert_call_shape(&mut record, analysis, def.name, def.mac.as_deref(), window.view(), true);
    record.insert("certain".into(), json!(def.certain));
    record.insert("context".into(), json!(def_context_label(analysis, &[(def.context.to_vec(), def.via)])));
    let (body, primitive) = body_of(analysis, def.name, def.mac.as_deref());
    record.insert("body".into(), body);
    if let Some(pretty) = super::pretty::of(analysis, def.mac.as_deref()) {
        record.insert("pretty".into(), json!(pretty));
    }
    if let Some(texts) = site_alternatives(analysis, def.mac.as_deref()) {
        let one_of: Vec<Json> = texts.into_iter().map(|b| json!({ "line": def.span.line, "body": b })).collect();
        record.insert("one_of".into(), json!(one_of));
    }
    insert_alternatives(&mut record, analysis, def);
    if primitive {
        record.insert("kind".into(), json!("primitive"));
    }
    // A register is read, not expanded: a count of expansions would call a used one unused.
    if !matches!(analysis.env.meaning(def.name), crate::engine::tex::Meaning::Register(kind, _) if !kind.is_constant())
    {
        record.insert("uses".into(), json!(uses_in(analysis, def.name, window)));
    }
    // What the run expanded while executing the body (`calls` gives the names it merely names).
    if let Some(mac) = def.mac.as_deref() {
        insert_expands(&mut record, analysis, def.name, mac);
        insert_creates(&mut record, analysis, def.name);
    }
    if !kernel && package.is_none() {
        hide_helpers(&mut record, analysis);
    }
    let package_name = package.map(|p| analysis.interner.name(p));
    let (name, meaning, file) = (def.name, analysis.env.meaning(def.name), Some(def.span.file));
    let found = documentation(analysis, name, package_name, kind == "class", &meaning, kernel, file);
    document(&mut record, analysis, name, &meaning, found);
    insert_said(&mut record, analysis, def);
    record
}

/// A document's definition as it was written: the internal helpers its definer stored or ran
/// (`\@protected@testopt` of `\newcommand`, `\__cmd_start_env:nnnnn` of `\NewDocumentEnvironment`)
/// move to `…_internal` keys, which `--json` keeps and the text leaves out.
fn hide_helpers(record: &mut Record, analysis: &Analysis) {
    let internal = |n: &str| analysis.settings.conventions.is_internal(crate::engine::tex::bare_name(n));
    for key in ["expands", "may_expand"] {
        let Some(Json::Array(names)) = record.remove(key) else { continue };
        let (hidden, shown): (Vec<Json>, Vec<Json>) = names.into_iter().partition(|n| n.as_str().is_some_and(internal));
        for (key, list) in [(key.to_string(), shown), (format!("{key}_internal"), hidden)] {
            put_nonempty(record, &key, list);
        }
    }
    let head = record
        .get("body")
        .and_then(Json::as_str)
        .and_then(|b| b.split([' ', '{']).next())
        .filter(|h| h.starts_with('\\'));
    if head.is_some_and(internal) {
        let body = record.remove("body").unwrap_or_default();
        record.insert("body_internal".into(), body);
    }
}

/// What documents the name, from the chain of sources ([`super::said`]): its description and where it
/// comes from (a manual, the comment above the definition), else the sources asked. A text the record
/// has stays.
fn insert_said(record: &mut Record, analysis: &Analysis, def: &crate::analysis::facts::Definition) {
    let at = analysis.files.get(usize::from(def.span.file)).map(|f| (f.path.as_str(), def.span.line as usize));
    let said = super::said::said(analysis, analysis.interner.name(def.name), at, false);
    let mut fresh = Record::default();
    super::said::insert(&mut fresh, &said);
    let bare = !record.contains_key("does");
    for key in ["does", "does_from", "tried", "via"].into_iter().filter(|_| bare) {
        if let Some(v) = fresh.remove(key) {
            record.insert(key.into(), v);
        }
    }
    if let (Some(m), false) = (fresh.remove("manual"), record.contains_key("reference")) {
        record.insert("documentation".into(), json!(m[0]));
        record.insert("reference".into(), json!(m[1]));
    }
}

/// The numbered arguments of a signature, by their place in the usage line
/// (`effective_of` counts the same).
fn argument_slots(items: &[crate::engine::tex::ArgType]) -> Vec<(usize, &crate::engine::tex::ArgType)> {
    use crate::engine::tex::ArgType as A;
    let mut n = 0;
    let mut out = Vec::new();
    for item in items {
        match item {
            A::Mandatory | A::Optional(_) | A::Delimited { .. } | A::Until(_) => {
                n += 1;
                out.push((n, item));
            }
            A::Embellishment(marks) => n += marks.len(),
            _ => {}
        }
    }
    out
}

/// What each argument a call may leave out holds then, where that was seen: `#1 no value`, `#1 {}`, `#1 {default}`.
fn left_out(items: &[crate::engine::tex::ArgType]) -> Vec<String> {
    use crate::engine::tex::{ArgType as A, LeftOut};
    let holds = |left_out: &LeftOut| match left_out {
        LeftOut::Unknown => None,
        LeftOut::NoValue => Some("no value".to_string()),
        LeftOut::Default(d) => Some(format!("{{{d}}}")),
    };
    let (mut n, mut out) = (0, Vec::new());
    for item in items {
        match item {
            A::Mandatory | A::Until(_) => n += 1,
            A::Optional(o) | A::Delimited { optional: o, .. } => {
                n += 1;
                // a required one that is missing is an error
                let error = matches!((item, &o.left_out), (A::Delimited { required: true, .. }, LeftOut::NoValue));
                let key = o.key.as_ref().map(|key| format!(" (={{{key}}})"));
                let read = key.or(o.tight.then(|| " (!)".to_string())).unwrap_or_default();
                out.extend(holds(&o.left_out).filter(|_| !error).map(|holds| format!("#{n} {holds}{read}")));
            }
            A::Embellishment(marks) => marks.iter().for_each(|(_, left_out)| {
                n += 1;
                out.extend(holds(left_out).map(|holds| format!("#{n} {holds}")));
            }),
            _ => {}
        }
    }
    out
}

/// What a call of `sym` reads: `takes`, `signature`, `effective`, the
/// `error` the probe raised if any, and with `forms` the forms it found.
fn insert_call_shape(
    record: &mut Record,
    analysis: &Analysis,
    sym: Sym,
    mac: Option<&crate::engine::tex::MacroDef>,
    view: Option<crate::analysis::probe::State>,
    forms: bool,
) {
    record.insert("takes".into(), takes_of(analysis, sym, mac, view));
    // A primitive the TeXbook gives a syntax for shows it; one that reads a
    // parameter text (`\def`) has no argument shape a probe could find.
    let name = analysis.interner.name(sym);
    let syntax = crate::knowledge::primitives::usage(name)
        .filter(|_| matches!(analysis.env.meaning(sym), Meaning::Primitive(_)));
    if let Some(rest) = syntax {
        record.insert("syntax".into(), json!(format!("\\{name}{rest}")));
    }
    let probe = probed(analysis, sym, mac, view).filter(|_| !syntax.is_some_and(|s| s.contains("⟨parameter text⟩")));
    record.insert(
        "signature".into(),
        match &probe {
            Some(p) if p.complete => json!(p.spec.raw),
            Some(p) => json!(format!("{}…", p.spec.raw)),
            None => Json::Null,
        },
    );
    if let Some(p) = probe.as_ref().filter(|p| forms && !p.forms.is_empty()) {
        record.insert("forms".into(), json!(p.forms.iter().map(|f| f.raw.clone()).collect::<Vec<_>>()));
    }
    put_nonempty(record, "left_out", probe.as_ref().map_or_else(Vec::new, |p| left_out(&p.spec.items)));
    let (named, types) = slot_types(analysis, sym, probe.as_ref());
    put_nonempty(record, "roles", named);
    put_nonempty(record, "types", types.iter().map(|(arg, t)| format!("#{arg} {t}")).collect());
    record.insert("effective".into(), json!(effective_of(analysis, sym, mac, view)));
    // as a list writes it ([`completion_fields`]): one answer for both, worked out now for the name asked for
    if let Some(args) = call_items(analysis, sym, true).and_then(|read| letters_of(&read)) {
        record.insert("args".into(), json!(args));
    }
    let said: Vec<(u8, String)> = (record.get("arguments").and_then(Json::as_array).into_iter().flatten())
        .filter_map(|a| {
            let (n, text) = a.as_str()?.strip_prefix("⟨arg")?.split_once("⟩ ")?;
            Some((n.parse().ok()?, text.to_string()))
        })
        .collect();
    // the argument names of its manual, where one is mined by now
    let manual = super::said::said(analysis, name, None, false).usage;
    record.insert("usage".into(), json!(usage_of(analysis, sym, mac, view, manual.as_deref(), &said)));
    // what the expansion gives where TeX reads a quantity (`\the\c@page`: a number)
    if let Some(ty) = mac.and_then(|m| crate::analysis::roles::yields(analysis, m)) {
        record.insert("yields".into(), json!(ty.to_string()));
    }
    if let Some(error) = probe.and_then(|p| p.error) {
        record.insert("error".into(), json!(error));
    }
}

/// What the run says each numbered argument of `sym` is: its roles,
/// written with the argument's place (`#2`), and its type by place.
fn slot_types(
    analysis: &Analysis,
    sym: Sym,
    probe: Option<&crate::analysis::probe::Probed>,
) -> (Vec<String>, Vec<(usize, crate::analysis::roles::Ty)>) {
    let roles = crate::analysis::roles::roles(analysis, analysis.interner.name(sym));
    // Roles and types name the braced arguments; the record names every
    // argument by its place in the usage line.
    let slots = argument_slots(probe.map_or(&[][..], |p| &p.spec.items[..]));
    // A braced group stands for the next item that reads one: a numbered
    // argument, or a name the call defines (`\newcommand{\x}`), which has
    // no number and takes no type here.
    let braced_items: Vec<Option<usize>> = probe
        .map_or(&[][..], |p| &p.spec.items[..])
        .iter()
        .filter_map(|item| {
            use crate::engine::tex::ArgType as A;
            match item {
                // the text up to a `{` has no braces of its own (xcolor's `[model]`)
                A::Until(delimiter) if delimiter == "{" => None,
                A::Mandatory | A::Until(_) => slots.iter().find(|(_, i)| std::ptr::eq(*i, item)).map(|(n, _)| Some(*n)),
                A::Quantity(k) if k == "cs" => Some(None),
                _ => None,
            }
        })
        .collect();
    let place_of_braced = |braced: usize| braced_items.get(braced).copied().unwrap_or(Some(braced + 1));
    let place = |braced: usize| place_of_braced(braced).unwrap_or(0);
    let named: Vec<String> = roles
        .iter()
        .filter(|r| !matches!(r.kind, crate::analysis::roles::RoleKind::Type(_)))
        .map(|r| {
            let at = place_of_braced(r.arg).map_or("⟨cs⟩".to_string(), |n| format!("#{n}"));
            ToString::to_string(r).replacen(&format!("#{}", r.arg + 1), &at, 1)
        })
        .collect();
    use crate::analysis::roles::{RoleKind, Ty};
    let mut types: Vec<(usize, Ty)> = crate::analysis::roles::arg_types(&roles)
        .into_iter()
        .filter_map(|(arg, t)| Some((place_of_braced(arg)?, t)))
        .collect();
    // What the run read in the `[…]` arguments, each at its optional slot.
    let is_optional = |i: &crate::engine::tex::ArgType| {
        use crate::engine::tex::ArgType as A;
        matches!(i, A::Optional(_) | A::Delimited { required: false, .. })
    };
    let optional: Vec<usize> = slots.iter().filter(|(_, i)| is_optional(i)).map(|(n, _)| *n).collect();
    for (j, t) in crate::analysis::roles::optional_types(analysis, analysis.interner.name(sym)) {
        types.extend(optional.get(j).map(|n| (*n, t)));
    }
    // The options a loading command takes before the name it loads.
    for r in roles.iter().filter(|r| {
        matches!(
            r.kind,
            RoleKind::Load(crate::engine::builtins::LoadKind::Package | crate::engine::builtins::LoadKind::Class)
        )
    }) {
        let name = place(r.arg);
        if let Some((n, _)) = slots.iter().rev().find(|(n, i)| *n < name && is_optional(i)) {
            types.push((*n, Ty::Options));
        }
    }
    // The release a command asks for in the optional argument its options do not fill
    // (`\documentclass[⟨options⟩]{⟨class⟩}[⟨date⟩]`, `\NeedsTeXFormat{LaTeX2e}[⟨date⟩]`).
    if crate::analysis::roles::takes_release(analysis, analysis.interner.name(sym))
        && let Some(n) = optional.iter().rev().find(|n| !types.iter().any(|(m, _)| m == *n))
    {
        types.push((*n, Ty::Date));
    }
    // A control sequence the call defines as a conditional (`\newif`).
    let mut place_of = 0;
    for item in probe.map_or(&[][..], |p| &p.spec.items[..]) {
        use crate::engine::tex::ArgType as A;
        match item {
            A::Quantity(k) if k == crate::analysis::probe::SWITCH => types.push((place_of + 1, Ty::Switch)),
            A::Mandatory | A::Optional(_) | A::Delimited { .. } | A::Until(_) => place_of += 1,
            A::Embellishment(marks) => place_of += marks.len(),
            _ => {}
        }
    }
    types.sort_by_key(|(n, _)| *n);
    types.dedup_by_key(|(n, _)| *n);
    (named, types)
}

/// The run called `sym` without error: its uses decide, not a text-mode probe, where `\mathcal` errs
/// though math uses did not.
fn went_through(analysis: &Analysis, sym: Sym) -> bool {
    analysis.facts.expansions.iter().any(|e| e.name == sym && e.node.is_some())
        && !analysis.facts.raised.iter().any(|r| r.name == sym)
}

/// A record for a name with no recorded definition site: a kernel primitive
/// or macro this run never redefined, reported from its final meaning —
/// the branch `explain` falls back to.
fn record_for_kernel(analysis: &Analysis, sym: Sym, window: Window) -> Option<Record> {
    record_for_meaning(analysis, sym, window, analysis.env.meaning(sym))
}

/// [`record_for_kernel`] of the meaning `sym` has somewhere else than at
/// the end of the run.
fn record_for_meaning(analysis: &Analysis, sym: Sym, window: Window, meaning: Meaning) -> Option<Record> {
    if matches!(meaning, Meaning::Undefined) {
        return None;
    }
    let mut record = Map::new();
    record.insert("name".into(), json!(analysis.interner.cs(sym)));
    record.insert("tag".into(), json!(meaning.kind()));
    insert_same_counter(&mut record, analysis, sym, &meaning);
    record.insert("package".into(), json!("kernel"));
    // Where the kernel defined it, when the format remembers; otherwise the
    // format's own source, which is all satex knows for a name it models
    // itself.
    match analysis.kernel_sites.get(&sym) {
        Some(span) => {
            let mut place = place(analysis, *span);
            record.append(&mut place);
        }
        None => match analysis.format.as_ref() {
            Some(f) => {
                record.insert("path".into(), json!(f.source));
                let short = std::path::Path::new(&f.source).file_name().and_then(|n| n.to_str()).unwrap_or(&f.source);
                record.insert("file".into(), json!(short));
            }
            None => {
                record.insert("path".into(), Json::Null);
            }
        },
    }
    // The arguments the command reads itself: a macro's parameter text, or,
    // for a primitive, what satex was seen to read for it.  `takes` adds
    // what the commands it dispatches to read on top of that.
    let arity = match meaning.as_macro() {
        Some(mac) => mac.arity(),
        None => analysis.facts.shapes.get(&sym).map(|shape| shape_bounds(shape).1.unwrap_or(0)).unwrap_or_else(|| {
            meaning
                .prim()
                .map_or(0, |p| crate::engine::builtins::takes(p).1.unwrap_or(crate::engine::builtins::takes(p).0))
        }),
    };
    record.insert("arity".into(), json!(arity));
    record.insert("context".into(), json!(where_label(analysis, &[Vec::new()])));
    insert_call_shape(&mut record, analysis, sym, meaning.as_macro().map(|m| &**m), window.view(), false);
    let (body, primitive) = body_of(analysis, sym, meaning.as_macro().map(|m| &**m));
    record.insert("body".into(), body);
    if let Some(pretty) = super::pretty::of(analysis, meaning.as_macro().map(|m| &**m)) {
        record.insert("pretty".into(), json!(pretty));
    }
    if primitive {
        record.remove("tag");
        record.insert("kind".into(), json!("primitive"));
    }
    if let Some(mac) = meaning.as_macro() {
        insert_expands(&mut record, analysis, sym, mac);
        insert_creates(&mut record, analysis, sym);
    }
    // a macro the document made in the kernel's place is not the kernel's
    let kernel = meaning.as_macro().is_none() || analysis.kernel.as_ref().is_some_and(|k| k.meaning(sym) == meaning);
    let found = documentation(analysis, sym, None, false, &meaning, kernel, None);
    document(&mut record, analysis, sym, &meaning, found);
    Some(record)
}

/// A `satex query explain` location suffix, `NAME@LOCATION`: which of a name's
/// possibly several definitions to report, the way `latexdef` lets a
/// document pick where it asks.  `explain_at` resolves it to a graph node;
/// definitions at or before that node are in force there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExplainAt {
    /// `document`: the meaning at the end of the run — the same one shown
    /// without a suffix when there is only one, asked for explicitly.
    Doc,
    /// `preamble`: the meaning right before `\begin{document}`.
    Preamble,
    /// `after:NAME`: the meaning right after this package or class
    /// finished contributing what it defined.
    After(String),
    /// `LINE` or `FILE:LINE`: the meaning in force at that position,
    /// the main file unless another one is named.
    At(At),
}

impl std::fmt::Display for ExplainAt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExplainAt::Doc => write!(f, "document"),
            ExplainAt::Preamble => write!(f, "preamble"),
            ExplainAt::After(name) => write!(f, "after {name}"),
            ExplainAt::At(at) => write!(f, "{at}"),
        }
    }
}

/// Where `explain --at` asks: `preamble`, `document`, `[FILE:]LINE[:COL]`, or `after:PACKAGE`.
pub fn parse_explain_at(loc: &str) -> Result<ExplainAt, String> {
    let at = match loc {
        "document" | "doc" => Some(ExplainAt::Doc),
        "preamble" => Some(ExplainAt::Preamble),
        _ if loc.starts_with("after:") && loc.len() > 6 => Some(ExplainAt::After(loc["after:".len()..].to_string())),
        // a whole line unless a column is named
        _ => At::parse(loc, u32::MAX).ok().filter(|at| at.end.is_none()).map(ExplainAt::At),
    };
    at.ok_or_else(|| format!("`{loc}` is no place: use preamble, document, [FILE:]LINE[:COL] or after:PACKAGE"))
}

/// `--at TEXT` as `explain` and `scope` take it, on the command line and in a request: parsed, and
/// naming a line its file has.
fn asked_at(analysis: &Analysis, source: &str, text: &str) -> Result<ExplainAt, String> {
    let at = parse_explain_at(text)?;
    if let ExplainAt::At(place) = &at {
        place.placed(analysis, source)?;
    }
    Ok(at)
}

/// [`explain_at`] as asked for by `satex query explain` and a request's `explain` entry.
pub fn explain_asked(
    analysis: &Analysis,
    source: &str,
    names: &[String],
    all: bool,
    at: Option<&str>,
) -> Result<(Vec<Record>, Vec<String>), String> {
    let at = at.map(|text| asked_at(analysis, source, text)).transpose()?;
    if names.is_empty() {
        return Err("`explain` needs a name, such as `\\par`".into());
    }
    let asked = names.iter().filter_map(|n| analysis.interner.lookup(crate::engine::tex::bare_name(n)));
    let found = crate::analysis::probe::showing(asked, || explain_at(analysis, names, all, at.as_ref()));
    crate::analysis::answers::save(analysis, true);
    found
}

/// [`scope`] at the place `at` names, as `satex query scope` and a request's `scope` entry ask.
///
/// Rows whose name, tag or package `filter` refuses are left out: nothing is tried or looked up for them.
pub fn scope_asked(
    analysis: &Analysis,
    source: &str,
    at: Option<&str>,
    all: bool,
    filter: &Filter,
) -> Result<Vec<Record>, String> {
    let at = at.map(|text| asked_at(analysis, source, text)).transpose()?;
    let main = analysis.main_file;
    let here = |span: crate::engine::tex::Span| (span.file, span.line, span.col);
    let before = match &at {
        None | Some(ExplainAt::Doc) => None,
        Some(ExplainAt::At(place)) => {
            // a bare line is its start
            let col = if place.col == u32::MAX { 1 } else { place.col };
            Some((place.placed(analysis, source)?, place.line, col))
        }
        Some(at @ ExplainAt::Preamble) => {
            explain_boundary(analysis, at)?;
            let begin =
                |o: &&crate::analysis::facts::Occurrence| o.kind == OccKind::BeginEnvironment && o.key == "document";
            analysis.facts.occurrences.iter().find(begin).map(|o| here(o.span))
        }
        // what the document does first once the package is done
        Some(at @ ExplainAt::After(_)) => {
            let boundary = explain_boundary(analysis, at)?;
            let calls = analysis.facts.expansions.iter().filter(|e| e.span.file == main);
            calls.filter(|e| e.node > boundary).min_by_key(|e| e.node).map(|e| here(e.span))
        }
    };
    let found = scope_kept(analysis, before, all, filter);
    // whether a field no row left has is one at all, the others say
    let told = |field: &str| ScopeRow::FIXED.contains(&field) || found.iter().any(|r| r.contains_key(field));
    Ok(if filter.fields().into_iter().all(told) { found } else { scope(analysis, before, all) })
}

/// The graph node a location names: every definition at or before it is in
/// force there.  `Ok(None)` means no cutoff — the end of the run, where
/// every recorded definition is in force.
fn explain_boundary(analysis: &Analysis, at: &ExplainAt) -> Result<Option<NodeId>, String> {
    match at {
        ExplainAt::Doc => Ok(None),
        ExplainAt::Preamble => analysis
            .facts
            .occurrences
            .iter()
            .find(|o| o.kind == OccKind::BeginEnvironment && o.key == "document")
            .map(|o| Some(o.node))
            .ok_or_else(|| "no `\\begin{document}` in this run, so `--at preamble` names no position".into()),
        ExplainAt::After(pkg) => {
            let name_is_pkg = |p: Option<Sym>| p.is_some_and(|p| analysis.interner.name(p) == pkg);
            analysis
                .facts
                .defs
                .iter()
                .filter(|d| name_is_pkg(d.package))
                .map(|d| d.node)
                .chain(analysis.facts.occurrences.iter().filter(|o| name_is_pkg(o.package)).map(|o| o.node))
                .max()
                .map(Some)
                .ok_or_else(|| format!("`{pkg}` was not loaded in this run, so `--at after:{pkg}` names no position"))
        }
        // Where no construct stands (a comment, an empty line), what is in force is what was before the
        // next one in the file, and after the last one what the run ends with.
        ExplainAt::At(at) => Ok(at_position(analysis, at).into_iter().min().or_else(|| {
            let file = at.file(analysis)?;
            let next = analysis.graph.vertices.iter().position(|v| v.span.file == file && v.span.line > at.line)?;
            Some(NodeId::at(next.saturating_sub(1)))
        })),
    }
}

/// The definitions of `sym` the use at `node` read on some path, in order:
/// more than one where paths that defined it differently joined.
fn defs_reaching(analysis: &Analysis, sym: Sym, node: NodeId) -> Vec<&crate::analysis::facts::Definition> {
    let read: std::collections::HashSet<NodeId> = analysis
        .graph
        .outgoing(node)
        .iter()
        .filter(|(_, kind)| kind.intersects(crate::analysis::graph::EdgeKind::READS))
        .map(|(n, _)| *n)
        .collect();
    let mut defs: Vec<_> = analysis.facts.defs.iter().filter(|d| d.name == sym && read.contains(&d.node)).collect();
    defs.sort_by_key(|d| d.node);
    defs
}

/// What the name may mean where the run ends, when paths that joined left it several meanings and `def` made one
/// of them: every text in `body`, each with its line in `one_of`, and `defined` when a path left the name undefined.
fn insert_alternatives(record: &mut Record, analysis: &Analysis, def: &crate::analysis::facts::Definition) {
    let latest = || def_at(analysis, def.name, None).is_some_and(|d| d.node == def.node);
    let Some(may) = analysis.env.slot(def.name).and_then(|b| b.may.clone()).filter(|_| latest()) else { return };
    if may.iter().any(|m| matches!(m, Meaning::Undefined)) {
        record.insert("defined".into(), json!("on some paths"));
    }
    let made = |mac: &crate::engine::tex::MacroDef| {
        let same = |d: &&crate::analysis::facts::Definition| {
            d.name == def.name && d.mac.as_ref().is_some_and(|m| m.replacement_text[..] == mac.replacement_text[..])
        };
        analysis.facts.defs.iter().rev().find(same).map(|d| d.span)
    };
    let mut one_of: Vec<(String, Option<crate::engine::tex::Span>)> =
        (may.iter().filter_map(|m| m.as_macro())).map(|m| (analysis.spelled(&m.replacement_text), made(m))).collect();
    // in the order the source states them, not the order the paths joined
    one_of.sort_by_key(|(_, at)| *at);
    one_of.dedup_by(|a, b| a.0 == b.0);
    if one_of.len() > 1 {
        let bodies: Vec<&str> = one_of.iter().map(|(body, _)| body.as_str()).collect();
        record.insert("body".into(), json!(bodies.join(" | ")));
        // the one definition laid out is not the meaning
        record.remove("pretty");
        let rows: Vec<Json> =
            one_of.iter().map(|(body, at)| json!({ "line": at.map(|s| s.line), "body": body })).collect();
        record.insert("one_of".into(), json!(rows));
    }
}

fn def_body(analysis: &Analysis, def: &crate::analysis::facts::Definition) -> String {
    match site_alternatives(analysis, def.mac.as_deref()) {
        Some(texts) => format!("one of: {}", texts.join(" | ")),
        None => def.mac.as_ref().map(|m| analysis.spelled(&m.replacement_text)).unwrap_or_default(),
    }
}

/// The texts several paths gave one definition site, when its body is the
/// one-of token standing for them.
fn site_alternatives(analysis: &Analysis, mac: Option<&crate::engine::tex::MacroDef>) -> Option<Vec<String>> {
    let [t] = &mac?.replacement_text[..] else { return None };
    let sym = t.cs()?;
    let name = analysis.interner.name(sym).strip_prefix(crate::analysis::machine::UNKNOWN_NAME)?;
    name.strip_prefix(crate::analysis::machine::explore::ONE_OF)?;
    let may = analysis.env.slot(sym)?.may.clone()?;
    Some(may.iter().filter_map(|m| m.as_macro()).map(|m| analysis.spelled(&m.replacement_text)).collect())
}

/// The latest definition of `sym` at or before `boundary`; `None` for the
/// boundary means no cutoff, so the latest definition overall.
fn def_at(analysis: &Analysis, sym: Sym, boundary: Option<NodeId>) -> Option<&crate::analysis::facts::Definition> {
    let top = file_depths(analysis);
    let defs = || analysis.facts.defs.iter().filter(|d| d.name == sym).filter(|d| boundary.is_none_or(|b| d.node <= b));
    let lasting = || defs().filter(|d| lasting(d, &top));
    (lasting().filter(|d| d.via != Some(sym)).max_by_key(|d| d.node))
        .or_else(|| lasting().max_by_key(|d| d.node))
        // a passing one only for a name the format does not define
        .or_else(|| defs().filter(|_| !analysis.kernel_sites.contains_key(&sym)).max_by_key(|d| d.node))
}

/// The group depth each file's own top-level code ran at: the least depth
/// of a definition it made.
fn file_depths(analysis: &Analysis) -> HashMap<FileId, u16> {
    let mut top: HashMap<FileId, u16> = HashMap::default();
    for d in &analysis.facts.defs {
        let at = top.entry(d.span.file).or_insert(d.depth);
        *at = (*at).min(d.depth);
    }
    top
}

/// Whether `def` outlives the code that made it: global, or local at its
/// file's top level. A local one inside a group its file's code opened
/// (`ifthen`'s `\let\ref…` while `\ifthenelse` runs) ends with that group.
fn lasting(def: &crate::analysis::facts::Definition, top: &HashMap<FileId, u16>) -> bool {
    def.global || top.get(&def.span.file).is_none_or(|t| def.depth <= *t)
}

/// The environments open at `node`, outermost first, replayed from the recorded begin and end occurrences.
fn context_at(analysis: &Analysis, node: NodeId) -> Vec<Sym> {
    let mut occurrences: Vec<&crate::analysis::facts::Occurrence> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| {
            matches!(o.kind, OccKind::BeginEnvironment | OccKind::EndEnvironment)
                && o.key != "document"
                && o.node <= node
        })
        .collect();
    occurrences.sort_by_key(|o| o.node);
    let mut stack: Vec<Sym> = Vec::new();
    for o in occurrences {
        let Some(sym) = analysis.interner.lookup(&o.key) else { continue };
        match o.kind {
            OccKind::BeginEnvironment => stack.push(sym),
            OccKind::EndEnvironment => {
                if let Some(pos) = stack.iter().rposition(|s| *s == sym) {
                    stack.remove(pos);
                }
            }
            _ => {}
        }
    }
    stack
}

/// One environment stack, as `explain` shows it: the names it holds,
/// outermost to innermost.
fn context_path(analysis: &Analysis, ctx: &[Sym]) -> String {
    ctx.iter().map(|s| analysis.interner.name(*s)).collect::<Vec<_>>().join(" > ")
}

/// The environment stacks a meaning holds under, as one hedged label (`"outside environments"`,
/// `"e.g. in enumerate, itemize"`, or both): what calls or probes saw, not the full story (`def_context_label`).
fn where_label(analysis: &Analysis, contexts: &[Vec<Sym>]) -> String {
    let outside = contexts.iter().any(|c| c.is_empty());
    let rest: Vec<String> = contexts.iter().filter(|c| !c.is_empty()).map(|c| context_path(analysis, c)).collect();
    match (outside, rest.is_empty()) {
        (true, true) => "outside environments".to_string(),
        (true, false) => format!("outside environments, e.g. in {}", rest.join(", ")),
        (false, _) => format!("e.g. in {}", rest.join(", ")),
    }
}

/// How far a begin-code walk goes: shallow, so a mechanism of a few environments (`\list`) is told
/// apart from generic code nearly everything reaches (`\@ifdefinable`).
const MECHANISM_DEPTH: usize = 2;
const MECHANISM_CAP: usize = 200;

/// Environments whose static call-graph reach includes `via`: those that could run the code making a
/// definition while `via` expands (`\list` reaches `itemize`, `enumerate`). From the run's call graph, not a name table.
fn reaching_environments(analysis: &Analysis, via: Sym) -> Vec<Sym> {
    (explained(analysis).environments.iter().copied())
        .filter(|&env| {
            env == via
                || crate::analysis::probe::closure_bounded(analysis, env, MECHANISM_DEPTH, MECHANISM_CAP).contains(&via)
        })
        .collect()
}

/// How many other environments a `"via"` mechanism names before `"…"`.
const MECHANISM_SHOWN: usize = 3;

/// One definition's context as `explain` names it: the mechanism behind it
/// when the macro expanding at the time (`via`) is itself reached by more
/// than one environment (`"environments via \list: itemize, enumerate,
/// description, …"`), that macro alone when it is the only environment
/// known to reach it (`"loud"`), or, lacking either, the plain environment
/// stack that was open (`ctx`) — `None` for "outside any environment".
fn context_piece(analysis: &Analysis, ctx: &[Sym], via: Option<Sym>) -> Option<String> {
    if ctx.is_empty() {
        return None;
    }
    if let Some(via) = via {
        let mut reaching = reaching_environments(analysis, via);
        reaching.retain(|&e| e != via);
        if !reaching.is_empty() {
            let shown: Vec<&str> = reaching.iter().take(MECHANISM_SHOWN).map(|s| analysis.interner.name(*s)).collect();
            let mut label = format!("environments via \\{}: {}", analysis.interner.name(via), shown.join(", "));
            if reaching.len() > MECHANISM_SHOWN {
                label.push_str(", …");
            }
            return Some(label);
        }
    }
    Some(context_path(analysis, ctx))
}

/// Several (context, mechanism) pairs a *definition* holds under, as one
/// label: `def_context_label` derives the fullest story it can — a
/// mechanism (`"in environments via \list: …"`) where the run's own call
/// graph gives one, the plain environment otherwise — unlike [`where_label`],
/// which only ever reports the one instance a call or probe happened to see.
fn def_context_label(analysis: &Analysis, entries: &[(Vec<Sym>, Option<Sym>)]) -> String {
    let mut outside = false;
    let mut pieces: Vec<String> = Vec::new();
    for (ctx, via) in entries {
        match context_piece(analysis, ctx, *via) {
            None => outside = true,
            Some(piece) => {
                let piece = format!("in {piece}");
                if !pieces.contains(&piece) {
                    pieces.push(piece);
                }
            }
        }
    }
    match (outside, pieces.is_empty()) {
        (true, true) => "outside environments".to_string(),
        (true, false) => format!("outside environments, {}", pieces.join(", ")),
        (false, _) => pieces.join(", "),
    }
}

/// What a `\def`-family definition's replacement amounts to, for telling
/// two definitions with the same meaning apart from two with different
/// ones: a macro's own body, or a coarse tag for anything else (a register,
/// a switch) satex does not print.
fn meaning_identity(analysis: &Analysis, def: &crate::analysis::facts::Definition) -> String {
    match &def.mac {
        Some(m) => analysis.spelled(&m.replacement_text),
        None => format!("<{}>", def.tag),
    }
}

/// A name's distinct meanings, by the environment each definition was made in; `None` when all were
/// made in one place (the preamble/document split already tells those apart). Equal bodies are one meaning, shown once.
/// Only the first `most`, with how many more there are.
fn context_meanings(analysis: &Analysis, sym: Sym, most: usize) -> Option<(Vec<Record>, usize)> {
    let mut defs: Vec<&crate::analysis::facts::Definition> =
        analysis.facts.defs.iter().filter(|d| d.name == sym).collect();
    if defs.is_empty() {
        return None;
    }
    defs.sort_by_key(|d| d.node);
    let all_same = defs.iter().all(|d| d.context.as_ref() == defs[0].context.as_ref());
    let has_outside = defs.iter().any(|d| d.context.is_empty());
    // One definition made outside any environment is exactly what the
    // preamble/document split already covers.
    if defs.len() < 2 && has_outside {
        return None;
    }
    if defs.len() >= 2 && all_same {
        return None;
    }
    let mut groups: Vec<(String, Vec<&crate::analysis::facts::Definition>)> = Vec::new();
    for def in &defs {
        let id = meaning_identity(analysis, def);
        match groups.iter_mut().find(|(k, _)| *k == id) {
            Some((_, ds)) => ds.push(def),
            None => groups.push((id, vec![def])),
        }
    }
    let left = groups.len().saturating_sub(most);
    let mut records: Vec<Record> = groups
        .into_iter()
        .take(most)
        .map(|(_, ds)| {
            let mut record = record_for_def(analysis, ds[ds.len() - 1], Window::All);
            let entries: Vec<(Vec<Sym>, Option<Sym>)> = ds.iter().map(|d| (d.context.to_vec(), d.via)).collect();
            record.insert("context".into(), json!(def_context_label(analysis, &entries)));
            record
        })
        .collect();
    // Every recorded definition sits inside some environment — kernel code
    // (`\list`'s own `\def\@itemlabel{#1}`) re-run at the same site never
    // shows what it means outside one — so the baseline the probe finds
    // there, outside any environment, is a meaning of its own.
    if !has_outside && let Some(base) = record_for_kernel(analysis, sym, Window::All) {
        records.push(base);
    }
    Some((records, left))
}

/// Meanings by environment context for a name without its own redefinition, when calling it differed
/// by what was open (`\item` outside a list or inside `\trivlist`): one record per distinct error across the
/// contexts it was really called in. `None` if only one context was seen, so `base` is the whole story.
fn split_by_environment(analysis: &Analysis, sym: Sym, base: &Record) -> Option<Vec<Record>> {
    let mut contexts: Vec<Vec<Sym>> = vec![Vec::new()];
    for e in analysis.facts.expansions.iter().filter(|e| e.name == sym) {
        if let Some(node) = e.node {
            let ctx = context_at(analysis, node);
            if !contexts.contains(&ctx) {
                contexts.push(ctx);
            }
        }
    }
    if contexts.len() <= 1 {
        return None;
    }
    let errors = contexts.into_iter().map(|ctx| {
        let error = analysis
            .facts
            .raised
            .iter()
            .find(|r| r.name == sym && r.context.as_ref() == ctx.as_slice())
            .map(|r| r.text.clone());
        (error, ctx)
    });
    meanings_by_error(analysis, base, errors)
}

/// Environment-context meanings for a name with no real use to read them
/// off of (a run with no `\item` inside a list, say): found by really
/// probing the command from inside every environment
/// [`crate::analysis::probe::probe_contexts`] found worth trying, and comparing what
/// each raises against `base`'s own (probed outside any environment)
/// error. `None` when none of them differed.
fn probe_context_meanings(analysis: &Analysis, sym: Sym, base: &Record) -> Option<Vec<Record>> {
    // The bare call hands its `.` to a mandatory argument: what it raises
    // then is about that argument (`\end{.}`), as in the signature probe.
    if base.get("takes").and_then(|t| t.get("min")).and_then(Json::as_u64).unwrap_or(0) > 0 {
        return None;
    }
    let errors = crate::analysis::probe::probe_contexts(analysis, sym)
        .into_iter()
        .map(|(env, error)| (error, env.map_or_else(Vec::new, |e| vec![e])));
    meanings_by_error(analysis, base, errors)
}

/// One copy of `base` per distinct error among `errors`, each labelled with
/// every context that raised it.  `None` when they all raised the same.
fn meanings_by_error(
    analysis: &Analysis,
    base: &Record,
    errors: impl Iterator<Item = (Option<String>, Vec<Sym>)>,
) -> Option<Vec<Record>> {
    let mut groups: Vec<(Option<String>, Vec<Vec<Sym>>)> = Vec::new();
    for (error, ctx) in errors {
        match groups.iter_mut().find(|(e, _)| *e == error) {
            Some((_, ctxs)) => ctxs.push(ctx),
            None => groups.push((error, vec![ctx])),
        }
    }
    if groups.len() <= 1 {
        return None;
    }
    Some(
        groups
            .into_iter()
            .map(|(error, ctxs)| {
                let mut record = base.clone();
                match error {
                    Some(text) => {
                        record.insert("error".into(), json!(text));
                    }
                    None => {
                        record.remove("error");
                    }
                }
                record.insert("context".into(), json!(where_label(analysis, &ctxs)));
                record
            })
            .collect(),
    )
}

/// `satex query explain`: what names mean, from the definition site nearest the place asked about,
/// or the kernel's meaning for a name never redefined.
///
/// Without a `@location` suffix or `all`, a name with several definitions shows at most two: its
/// meaning before `\begin{document}` and at the run's end, when they differ. A `@location` asks for
/// one meaning; `all` lists every definition. Returns the records plus a footer hint per name with
/// definitions left out.
pub fn explain(analysis: &Analysis, names: &[String], all: bool) -> Result<(Vec<Record>, Vec<String>), String> {
    explain_at(analysis, names, all, None)
}

/// [`explain`] at one place instead of the preamble/document view.
pub fn explain_at(
    analysis: &Analysis,
    names: &[String],
    all: bool,
    at: Option<&ExplainAt>,
) -> Result<(Vec<Record>, Vec<String>), String> {
    explain_most(analysis, names, all, at, usize::MAX).map(|(records, hints, _)| (records, hints))
}

/// [`explain`] of one name, of its meanings by environment only the first `most`, with how many more there are.
pub fn explain_first(analysis: &Analysis, name: &str, most: usize) -> Result<(Vec<Record>, usize), String> {
    explain_most(analysis, &[name.to_string()], false, None, most).map(|(records, _, left)| (records, left))
}

fn explain_most(
    analysis: &Analysis,
    names: &[String],
    all: bool,
    at: Option<&ExplainAt>,
    most: usize,
) -> Result<(Vec<Record>, Vec<String>, usize), String> {
    let mut left = 0;
    let mut out = Vec::new();
    let mut hints = Vec::new();
    let mut asked = BTreeSet::new();
    for raw in names {
        if raw.trim().is_empty() {
            return Err("no control sequence named: give a name such as `\\par`".into());
        }
        let name = crate::engine::tex::bare_name(raw);
        // A lone character written without a backslash is the active character when it is one.
        let active = (name.len() == raw.len() && name.chars().count() == 1)
            .then(|| analysis.interner.lookup(&format!("{}{name}", crate::engine::tex::ACTIVE)))
            .flatten()
            .filter(|&s| analysis.env.is_defined(s));
        let Some(sym) = active.or_else(|| analysis.interner.lookup(name)) else { continue };
        // a name given twice (`\\x x`) is answered once
        if !asked.insert(sym) {
            continue;
        }
        let total = analysis.facts.defs.iter().filter(|d| d.name == sym).count();
        if let Some(at) = at {
            let boundary = explain_boundary(analysis, at)?;
            let window = if matches!(at, ExplainAt::Preamble) { Window::Preamble } else { Window::All };
            let nodes = match at {
                ExplainAt::At(a) => at_position(analysis, a),
                _ => boundary.into_iter().collect(),
            };
            let mut reached: Vec<_> = nodes.into_iter().flat_map(|n| defs_reaching(analysis, sym, n)).collect();
            reached.sort_by_key(|d| d.node);
            reached.dedup_by_key(|d| d.node);
            // The definition the use read beats the latest one before it: a group may have restored it.
            match reached.last().copied().or_else(|| def_at(analysis, sym, boundary)) {
                Some(def) => {
                    let mut record = record_for_def(analysis, def, window);
                    record.insert("when".into(), json!(at.to_string()));
                    if reached.len() > 1 {
                        let one_of: Vec<serde_json::Value> = reached
                            .iter()
                            .map(|d| json!({ "line": d.span.line, "body": def_body(analysis, d), "chain": redefinition_chain(analysis, d) }))
                            .collect();
                        record.insert("one_of".into(), json!(one_of));
                    }
                    out.push(record);
                }
                // No definition at that point. A name the run never defines keeps its kernel meaning throughout, so that
                // still answers. One the run defines later has no meaning yet: the last meaning is not the kernel's.
                None if total > 0 && !analysis.kernel_sites.contains_key(&sym) => {
                    hints.push(format!(
                        "`\\{name}` has no meaning at {at}: defined {}",
                        redefinitions(analysis, sym, total)
                    ));
                }
                None => {
                    if let Some(mut record) = record_for_kernel(analysis, sym, window) {
                        record.insert("when".into(), json!(at.to_string()));
                        out.push(record);
                    }
                }
            }
            continue;
        }
        if all {
            let mut defs: Vec<&crate::analysis::facts::Definition> =
                analysis.facts.defs.iter().filter(|d| d.name == sym).collect();
            defs.sort_by_key(|d| d.node);
            if defs.is_empty() {
                out.extend(record_for_kernel(analysis, sym, Window::All));
            } else {
                out.extend(defs.into_iter().map(|def| record_for_def(analysis, def, Window::All)));
            }
            continue;
        }
        let before = out.len();
        // Definitions made in different environments are their own axis; the preamble/document split applies only when that axis is silent.
        if let Some((meanings, more)) = context_meanings(analysis, sym, most) {
            left += more;
            out.extend(meanings);
        } else {
            let doc_def = def_at(analysis, sym, None);
            let preamble_boundary = explain_boundary(analysis, &ExplainAt::Preamble).ok().flatten();
            let preamble_call = preamble_boundary.and_then(|b| {
                analysis
                    .facts
                    .expansions
                    .iter()
                    .filter(|e| e.name == sym && e.span.file == analysis.main_file)
                    .filter_map(|e| e.node)
                    .filter(|n| *n <= b)
                    .max()
            });
            let preamble_def = preamble_boundary.and_then(|b| def_at(analysis, sym, Some(preamble_call.unwrap_or(b))));
            match (preamble_def, doc_def) {
                (None, None) => {
                    let mut base = record_for_kernel(analysis, sym, Window::All);
                    // Real uses in the run, when there were any of note;
                    // otherwise the same question asked of the probe, so a
                    // run with no `\item` inside a list still finds one, and
                    // its error stands only where no use decided.
                    let decided = went_through(analysis, sym);
                    if decided && let Some(b) = &mut base {
                        b.remove("error");
                    }
                    let split = base.as_ref().and_then(|b| {
                        split_by_environment(analysis, sym, b)
                            .or_else(|| (!decided).then(|| probe_context_meanings(analysis, sym, b)).flatten())
                    });
                    match split {
                        Some(split) => out.extend(split),
                        None => out.extend(base),
                    }
                }
                // Only one of the two exists, or they agree: nothing to tell
                // apart, so `when` would only be noise on the one record shown.
                // Used in the preamble with the meaning the format gave it,
                // which the run later replaced (`\documentclass` by an
                // error): both, each where it holds.
                (None, Some(doc))
                    if preamble_call.is_some()
                        && analysis.kernel.as_ref().is_some_and(|kernel| {
                            !matches!(kernel.meaning(sym), Meaning::Undefined)
                                && doc.mac.as_deref() != kernel.meaning(sym).as_macro().map(|m| &**m)
                        }) =>
                {
                    let kernel = analysis.kernel.as_ref().map(|k| k.meaning(sym)).unwrap_or(Meaning::Undefined);
                    if let Some(mut record) = record_for_meaning(analysis, sym, Window::Start, kernel) {
                        record.insert("when".into(), json!("preamble"));
                        out.push(record);
                    }
                    let mut record = record_for_def(analysis, doc, Window::Document);
                    record.insert("when".into(), json!("document"));
                    out.push(record);
                }
                (None, Some(def)) | (Some(def), None) => out.push(record_for_def(analysis, def, Window::All)),
                (Some(a), Some(b)) if a.node == b.node => out.push(record_for_def(analysis, b, Window::All)),
                (Some(preamble), Some(doc)) => {
                    let mut record = record_for_def(analysis, preamble, Window::Preamble);
                    record.insert("when".into(), json!("preamble"));
                    out.push(record);
                    let mut record = record_for_def(analysis, doc, Window::Document);
                    record.insert("when".into(), json!("document"));
                    out.push(record);
                }
            }
        }
        let shown = out.len() - before;
        // a count register: the value the run ended with (`\c@topnumber` 2), where the run knows it exactly
        if let Meaning::Register(crate::engine::tex::RegKind::Count, n) = analysis.env.meaning(sym) {
            let slot = format!("{}count{n}", crate::analysis::machine::REGISTER_PREFIX);
            if let Some(v) = analysis.interner.lookup(&slot).and_then(|s| analysis.env.slot_value(s)) {
                for r in &mut out[before..] {
                    r.insert("value".into(), json!(v));
                }
            }
        }
        if total > shown {
            if let Some(first) = out.get_mut(before) {
                first.insert("redefined".into(), json!(redefinitions(analysis, sym, total)));
            }
            hints.push(format!("`\\{name}` has {total} definitions. `--all` lists every one"));
        }
    }
    // A name nothing answers for would otherwise print nothing at all.
    for raw in names {
        let bare = crate::engine::tex::bare_name(raw);
        let name = format!("\\{bare}");
        let named = |r: &Record| r.get("name").and_then(|n| n.as_str()).is_some_and(|n| n == name || n == bare);
        // once per name, however it was spelled (`x` and `\\x`), and not after a more exact answer
        if !out.iter().any(named) && !hints.iter().any(|h| h.starts_with(&format!("`{name}` has no meaning"))) {
            hints.push(match analysis.may_be_named(bare) {
                true => format!("`{name}` may have a meaning: the run built a name it knows only in part"),
                false => format!("`{name}` has no meaning the run gave it"),
            });
        }
    }
    Ok((out, hints, left))
}

/// `N× [file:line, …]`: where a name was defined, the first few places.
fn redefinitions(analysis: &Analysis, sym: Sym, total: usize) -> String {
    const SHOWN: usize = 3;
    let mut places: Vec<String> = Vec::new();
    for def in analysis.facts.defs.iter().filter(|d| d.name == sym) {
        let place = format!("{}:{}", analysis.short_name(def.span.file), def.span.line);
        if !places.contains(&place) {
            places.push(place);
        }
    }
    let more = if places.len() > SHOWN { ", …" } else { "" };
    places.truncate(SHOWN);
    format!("{total}× [{}{more}]", places.join(", "))
}

/// How much of the text a record matched in its `detail` shows.
const EXCERPT: usize = 120;

/// A one-line, bounded view of the text a match sits in.
fn excerpt(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(EXCERPT) {
        Some((at, _)) => format!("{}…", &flat[..at]),
        None => flat,
    }
}

/// What the documentation of each package the run read a file of says
/// about its commands ([`crate::plugins::docs::kept`]): a record per entry, `dir`
/// the documentation directory mined for `package_file`. The playground's build keeps them as
/// `.satex-docs` files there, for a bundle without the sources.
pub fn docs(analysis: &Analysis) -> Vec<Record> {
    use crate::plugins::docs::{Dirs, kept::mine_all, mined};
    let (config, roots) = (&analysis.settings.docs, &analysis.distribution.roots);
    let mut seen = std::collections::HashSet::new();
    let (mut packages, mut places) = (Vec::new(), Vec::new());
    for file in &analysis.files {
        let path = Path::new(&file.path);
        // a package's every file, pgf's `.code.tex` too, but no project file
        if !roots.iter().any(|r| path.starts_with(r)) {
            continue;
        }
        let Some(dirs) = Dirs::of(config, path).filter(|d| seen.insert(d.clone())) else { continue };
        let Some(dir) = dirs.doc.clone().or_else(|| dirs.source.clone()) else { continue };
        packages.push(dirs);
        places.push((dir, &file.path));
    }
    let cache = crate::caches::format::enabled_cache_dir(&analysis.settings);
    let (mined, _) = mine_all(cache.as_deref(), roots, config, analysis.settings.limits.workers(8), &packages);
    let mut out = Vec::new();
    for ((dir, file), entries) in places.iter().zip(mined) {
        for entry in entries.values() {
            let Json::Object(mut record) = mined::row(entry) else { continue };
            record.insert("dir".into(), json!(dir.display().to_string()));
            record.insert("package_file".into(), json!(file));
            out.push(record);
        }
    }
    let key = |r: &Record| {
        (r["dir"].as_str().unwrap_or_default().to_string(), r["name"].as_str().unwrap_or_default().to_string())
    };
    out.sort_by_key(key);
    out
}

/// Each name (with or without its backslash) and the package of the
/// installation that defines it, the most loaded of several
/// ([`crate::caches::exports::Exports::provider`]); a name no file defines is left out.
pub fn providers(analysis: &Analysis, names: &[String]) -> Vec<Record> {
    let exports = crate::caches::exports::Exports::of(
        &analysis.distribution.roots,
        crate::caches::format::enabled_cache_dir(&analysis.settings).as_deref(),
        &crate::caches::exports::definers(analysis, &analysis.settings.conventions.definers),
        &analysis.settings.limits,
    );
    names
        .iter()
        .filter_map(|name| {
            let bare = name.trim_start_matches('\\').to_string();
            let file = exports.provider(&bare)?;
            let mut record = Record::new();
            record.insert("name".into(), json!(format!("\\{bare}")));
            record.insert("package".into(), json!(file.without_sty()));
            Some(record)
        })
        .collect()
}

/// Everything that can produce a piece of text, whatever it takes to get
/// there: `satex query produces --text 1.5cm`.
///
/// The search text is a literal, case-sensitive substring.  `1.5cm`,
/// `\textbf` and `(a|b)` all stand for themselves — no metacharacters, no
/// word boundaries — so a magic number reads here the way it reads in the
/// source.  `--filter` narrows the records afterwards, and its `~` operator
/// is where a regular expression belongs.
///
/// `kind` says how the text comes about:
///
/// * `source` — it stands in a file the run read, expansion or no expansion;
///   `tag` says what kind of file, or `comment` where the line comments it out.
/// * `macro body` — a replacement text carries it, reported at the definition.
/// * `value` — a register, counter or length holds it, as the value prints:
///   a dimension in points, whatever unit was written.
/// * `occurrence` — a recorded key or detail is it: a label, a citation, a
///   file name, a section title.
/// * `metadata` — the expanded `\title`, `\author` or `\date`.
/// * `expansion` — a call the run expanded is it, or took it as an argument.
pub fn produces(analysis: &Analysis, source: &str, text: &str) -> Vec<Record> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut out = literal_source(analysis, source, text);
    // Where each name was last given what it holds: an assignment where the
    // graph recorded one (`\setlength` makes no definition), the definition
    // site otherwise.
    let mut sites: BTreeMap<Sym, Span> = BTreeMap::new();
    for def in &analysis.facts.defs {
        sites.insert(def.name, def.span);
        let Some(mac) = &def.mac else { continue };
        if unprintable_name(analysis.interner.name(def.name)) {
            continue;
        }
        let body = analysis.spelled(&mac.replacement_text);
        if !body.contains(text) {
            continue;
        }
        let name = json!(analysis.interner.cs(def.name));
        out.push(hit(analysis, Some(def.span), "macro body", json!(def.tag), name, excerpt(&body)));
    }
    for vertex in &analysis.graph.vertices {
        if vertex.tag == crate::analysis::graph::VertexTag::VariableDefinition {
            sites.insert(vertex.name, vertex.span);
        }
    }
    for i in 0..analysis.interner.len() as u32 {
        let sym = Sym(i);
        let value = analysis.env.value(sym);
        if matches!(value, crate::engine::value::Value::Unknown) {
            continue;
        }
        // A token register holds text rather than a number, and that text is
        // what it produces.
        let rendered = match &value {
            crate::engine::value::Value::Toks(tokens) => analysis.spelled(tokens),
            other => other.render(),
        };
        if !rendered.contains(text) {
            continue;
        }
        let tag = json!(analysis.env.meaning(sym).kind());
        let name = json!(analysis.interner.cs(sym));
        out.push(hit(analysis, sites.get(&sym).copied(), "value", tag, name, rendered));
    }
    for occurrence in &analysis.facts.occurrences {
        let detail = occurrence.detail.as_deref().unwrap_or_default();
        let matched = if occurrence.key.contains(text) {
            &occurrence.key
        } else if detail.contains(text) {
            detail
        } else {
            continue;
        };
        let (tag, name) = (json!(occurrence.kind.as_str()), json!(occurrence.key));
        out.push(hit(analysis, Some(occurrence.span), "occurrence", tag, name, excerpt(matched)));
    }
    for entry in &analysis.metadata {
        if !entry.text.contains(text) && !entry.source.contains(text) {
            continue;
        }
        // `\title` and friends store their argument in `\@title`, which is
        // where the document said it.
        let field = entry.field;
        let site = analysis.interner.lookup(&format!("@{field}")).and_then(|sym| sites.get(&sym));
        let name = json!(format!("\\{field}"));
        let mut record = hit(analysis, site.copied(), "metadata", json!(field), name, excerpt(&entry.text));
        // What the text was made of, so the rendering loses nothing.
        record.insert("source".into(), json!(excerpt(&entry.source)));
        out.push(record);
    }
    for use_ in &analysis.facts.expansions {
        let name = analysis.interner.cs(use_.name);
        let argument = use_.arguments.iter().map(|a| analysis.spelled(a)).find(|a| a.contains(text));
        let matched = match (name.contains(text), argument) {
            (_, Some(argument)) => argument,
            (true, None) => name.clone(),
            (false, None) => continue,
        };
        let tag = json!(use_.meaning.as_str());
        out.push(hit(analysis, Some(use_.span), "expansion", tag, json!(name), excerpt(&matched)));
    }
    out
}

/// A [`produces`] row, placed where its site is known.
fn hit(analysis: &Analysis, span: Option<Span>, kind: &str, tag: Json, name: Json, detail: String) -> Record {
    let mut record = span.map_or_else(Map::new, |span| place(analysis, span));
    record.insert("kind".into(), json!(kind));
    record.insert("tag".into(), tag);
    record.insert("name".into(), name);
    record.insert("detail".into(), json!(detail));
    record
}

/// Where the text stands in the source itself, in every file the run read.
/// The main file's text is the one the run was given, which may have come
/// from standard input; the rest are read back from disk.
fn literal_source(analysis: &Analysis, source: &str, text: &str) -> Vec<Record> {
    let mut out = Vec::new();
    for id in 0..analysis.files.len() as FileId {
        let read;
        let body = if id == analysis.main_file && !source.is_empty() {
            source
        } else {
            match crate::project::overlay::read_to_string(Path::new(analysis.file_name(id))) {
                Ok(content) => {
                    read = content;
                    &read
                }
                Err(_) => continue,
            }
        };
        let kind = analysis.files[id as usize].kind.as_str();
        for (number, line) in body.lines().enumerate() {
            let comment = crate::engine::tex::comment_start(line);
            let mut from = 0;
            while let Some(found) = line[from..].find(text) {
                let at = from + found;
                let col = line[..at].chars().count() as u32 + 1;
                let mut record = place(analysis, Span::new(id, number as u32 + 1, col));
                record.insert("kind".into(), json!("source"));
                record.insert(
                    "tag".into(),
                    json!(if comment.is_some_and(|start| at >= start) { "comment" } else { kind }),
                );
                record.insert("detail".into(), json!(excerpt(line)));
                out.push(record);
                from = at + text.len();
            }
        }
    }
    out
}

/// The pgfkeys a run left registered.  pgfkeys keeps a key as control
/// sequences named after its path (pgfmanual, "Key Management"): the value
/// of `/a/b` in `\pgfk@/a/b`, its code in `\pgfk@/a/b/.@cmd` and its default
/// in `\pgfk@/a/b/.@def`.  The handler that made the key is read off the code
/// pgfkeys stored for it: `.style` stores `\pgfkeysalso{…}`, `.is if` a call
/// of `\pgfkeys@handle@boolean`, `.is choice` code that defines
/// `\pgfkeys@was@choice`, `.is family` code that sets `\pgfkeysdefaultpath`.
pub fn pgfkeys(analysis: &Analysis, prefix: Option<&str>) -> Vec<Record> {
    const STORE: &str = "pgfk@";
    #[derive(Default)]
    struct Key {
        value: Option<Sym>,
        code: Option<Sym>,
        default: Option<Sym>,
        args: Option<Sym>,
    }
    let mut keys: BTreeMap<String, Key> = BTreeMap::new();
    let index = KeyIndex::default();
    for at in 0..analysis.interner.len() as u32 {
        let sym = Sym(at);
        let Some(stored) = analysis.interner.name(sym).strip_prefix(STORE) else { continue };
        if !stored.starts_with('/') || !matches!(analysis.env.meaning(sym), Meaning::Macro(_)) {
            continue;
        }
        // `\newif\ifpgfk@/a/familyactive` makes the setters
        // `\pgfk@/a/familyactivetrue` and `…false`, which are not keys.
        if is_if_setter(analysis, STORE, stored) {
            continue;
        }
        let (path, part) = match stored.rsplit_once("/.@") {
            Some((path, part)) => (path, Some(part)),
            None => (stored, None),
        };
        if prefix.is_some_and(|prefix| !path.starts_with(prefix)) {
            continue;
        }
        let key = keys.entry(path.to_string()).or_default();
        match part {
            None => key.value = Some(sym),
            Some("cmd") => key.code = Some(sym),
            Some("def") => key.default = Some(sym),
            Some("args") => key.args = Some(sym),
            Some(_) => {}
        }
    }
    let body = |sym: Sym| match analysis.env.meaning(sym) {
        Meaning::Macro(m) => Some(m),
        _ => None,
    };
    let text = |sym: Option<Sym>| match sym.and_then(body) {
        Some(m) => json!(analysis.spelled(&m.replacement_text)),
        None => Json::Null,
    };
    // A choice's values are the keys stored one level below it (`/tcb/halign/left`, pgfmanual `.is choice`).
    let below = |path: &str| -> Vec<String> {
        let stem = format!("{path}/");
        let rest = keys.range(stem.clone()..).take_while(|(p, _)| p.starts_with(&stem));
        let rest = rest.filter(|(_, k)| k.code.is_some()).map(|(p, _)| &p[stem.len()..]);
        rest.filter(|r| !r.contains('/') && !r.starts_with('.') && *r != "unknown").map(str::to_string).collect()
    };
    keys.iter()
        .filter(|(_, key)| key.value.is_some() || key.code.is_some())
        .map(|(path, key)| {
            let code = key.code.and_then(body);
            let first = code.as_ref().and_then(|m| m.replacement_text.first().and_then(|t| t.cs()));
            let first = first.map(|s| analysis.interner.name(s)).unwrap_or_default();
            let handler = match (&code, first) {
                (None, _) => "initial",
                (Some(_), "pgfkeysalso") => "style",
                // `.style n args` keeps the style in `/.@@body`, which its code reads with its values
                // (`.append style` leaves a `style`)
                (Some(_), "pgfkeysvalueof")
                    if key.args.is_some()
                        && (analysis.interner.lookup(&format!("{STORE}{path}/.@@body")).and_then(body))
                            .and_then(|m| m.replacement_text.first().and_then(|t| t.cs()))
                            .is_some_and(|s| analysis.interner.name(s) == "pgfkeysalso") =>
                {
                    "style args"
                }
                (Some(_), "pgfkeys@handle@boolean") => "is if",
                (Some(m), "def")
                    if m.replacement_text
                        .get(1)
                        .and_then(|t| t.cs())
                        .is_some_and(|s| analysis.interner.name(s) == "pgfkeys@was@choice") =>
                {
                    "is choice"
                }
                (Some(m), "edef")
                    if m.replacement_text
                        .get(1)
                        .and_then(|t| t.cs())
                        .is_some_and(|s| analysis.interner.name(s) == "pgfkeysdefaultpath") =>
                {
                    "is family"
                }
                (Some(_), _) if key.args.is_some() => "code args",
                (Some(_), _) => "code",
            };
            let sym = key.code.or(key.value);
            let site = sym.map_or(Span::default(), |sym| defined_at(analysis, sym));
            let mut record = place(analysis, site);
            // where the key's code itself is defined, in the library: what go-to-definition opens
            if let Some(site) = sym.and_then(|sym| declared_at(analysis, sym, "pgfkeys")) {
                record.insert("defined".into(), json!(place(analysis, site)));
            }
            record.insert("key".into(), json!(path));
            // the macro that stores it, as a release's database names it
            record.insert("name".into(), sym.map_or(Json::Null, |s| json!(analysis.interner.cs(s))));
            let spelled = |sym: Option<Sym>| text(sym).as_str().map(str::to_string).unwrap_or_default();
            let (handler, target) = match pgf_target(&spelled(key.code), &spelled(key.value)) {
                Some((kind, target)) if matches!(handler, "code" | "initial") => (kind, json!(target)),
                // `.search also` makes the family's `.unknown` code try the paths it names
                _ if path.ends_with("/.unknown") && spelled(key.code).contains("searchalso") => {
                    let code = spelled(key.code);
                    ("search also", json!(search_paths(&code)))
                }
                _ => (handler, Json::Null),
            };
            record.insert("kind".into(), json!(handler));
            if !target.is_null() {
                record.insert("target".into(), target);
            }
            record.insert(
                "value".into(),
                match handler {
                    "initial" => text(key.value),
                    _ => text(key.code),
                },
            );
            // A key with code can hold a value as well, as `.is family` does.
            record.insert("detail".into(), if handler == "initial" { Json::Null } else { text(key.value) });
            // the value the key was declared with, before the document set it (`regular polygon sides/.initial=5`)
            if let Some(first) = key.value.and_then(|v| analysis.facts.defs.iter().find(|d| d.name == v)) {
                let first = first.mac.as_ref().map(|m| analysis.spelled(&m.replacement_text));
                record.insert("initial".into(), first.map_or(Json::Null, |f| json!(f)));
            }
            let choices = match handler {
                "is choice" => below(path),
                // `\pgfkeys@handle@boolean` takes these two words and errs on others
                "is if" => vec!["true".into(), "false".into()],
                _ => Vec::new(),
            };
            put_nonempty(&mut record, "choices", choices);
            // `.value required` stores `\pgfkeysvaluerequired` as the default, `.value forbidden` adds a check to the code
            let argument = match () {
                _ if spelled(key.default).trim() == "\\pgfkeysvaluerequired" => Json::from("required"),
                _ if spelled(key.code).contains("/errors/value forbidden/") => Json::from("forbidden"),
                _ => Json::Null,
            };
            // the marker of a required value is no value the key has
            record.insert("default".into(), if argument == "required" { Json::Null } else { text(key.default) });
            record.insert("argument".into(), argument);
            if let Some(sym) = sym {
                key_facts(analysis, &index, &mut record, sym, path, "pgfkeys");
            }
            record
        })
        .collect()
}

/// The paths a family's `.unknown` code made by `.search also` tries (`/tikz`): the paths it names,
/// not the handler's own (`/handlers/.unknown/.@cmd`).
fn search_paths(code: &str) -> Vec<&str> {
    static PATH: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let path = PATH.get_or_init(|| Regex::new(r"/[A-Za-z][^,{}=\s\\]*").expect("valid regex"));
    path.find_iter(code).map(|m| m.as_str()).filter(|p| !p.contains("/.")).collect()
}

/// What a pgfkeys handler made of a key, read off the code and value it stored (pgfmanual § 87.4): the macro
/// `.store in` (`\def\x{#1}`) and `.estore in` set, the path `.forward to` hands the value on to (code ending
/// `\pgfkeys{⟨path⟩={#1}}`), the key `.link` reads (`\pgfkeysvalueof{⟨path⟩}` as value).
fn pgf_target(code: &str, value: &str) -> Option<(&'static str, String)> {
    static SHAPES: std::sync::OnceLock<[Regex; 3]> = std::sync::OnceLock::new();
    let [store, forward, link] = SHAPES.get_or_init(|| {
        [r"^\\(e?)def (\\[^\s{]+) ?\{#1\}$", r"\\pgfkeys \{([^={}]+)=\{#1\}\}$", r"^\\pgfkeysvalueof \{([^{}]+)\}$"]
            .map(|r| Regex::new(r).expect("valid regex"))
    });
    let code = code.trim();
    if let Some(c) = store.captures(code) {
        return Some((if c[1].is_empty() { "store in" } else { "estore in" }, c[2].to_string()));
    }
    if let Some(c) = forward.captures(code) {
        return Some(("forward to", c[1].trim().to_string()));
    }
    let c = link.captures(value.trim()).filter(|_| code.is_empty())?;
    Some(("link", c[1].trim().to_string()))
}

/// The keys l3keys holds (`\keys_define:nn`): each `key code > ⟨path⟩`
/// macro, with its type (`choice`) and default, as [`pgfkeys`] gives pgf's.
fn l3keys(analysis: &Analysis, prefix: Option<&str>) -> Vec<Record> {
    let text = |root: &str, path: &str| {
        let sym = analysis.interner.lookup(&format!("key {root} > {path}"))?;
        let m = analysis.env.meaning(sym).as_macro()?.clone();
        Some(analysis.spelled(&m.replacement_text))
    };
    let keys: BTreeMap<&str, Sym> = (0..analysis.interner.len() as u32)
        .map(Sym)
        .filter_map(|sym| Some((analysis.interner.name(sym).strip_prefix("key code > ")?, sym)))
        .filter(|(path, sym)| {
            prefix.is_none_or(|p| path.starts_with(p)) && analysis.env.meaning(*sym).as_macro().is_some()
        })
        .collect();
    let index = KeyIndex::default();
    // `.value_required:n` and `.value_forbidden:n` let `key check > ⟨path⟩` mean l3keys' own checker
    let checkers = ["required", "forbidden"].map(|rule| {
        (rule, analysis.interner.lookup(&format!("__keys_check_{rule}:")).map(|s| analysis.env.meaning(s)))
    });
    keys.iter()
        .map(|(&path, &sym)| {
            let mut record = place(analysis, defined_at(analysis, sym));
            if let Some(site) = declared_at(analysis, sym, "keys_define:nn") {
                record.insert("defined".into(), json!(place(analysis, site)));
            }
            record.insert("key".into(), json!(path));
            record.insert("name".into(), json!(analysis.interner.cs(sym)));
            let kind = text("type", path).unwrap_or_else(|| "code".into());
            // a choice's values are the keys one level below it (`.choices:nn`, `.bool_set:N`'s `true` and `false`)
            if kind == "choice" {
                let stem = format!("{path}/");
                let below = keys.range(stem.as_str()..).take_while(|(p, _)| p.starts_with(&stem));
                let choices: Vec<&str> =
                    below.map(|(p, _)| &p[stem.len()..]).filter(|c| !c.contains('/') && *c != "unknown").collect();
                record.insert("choices".into(), json!(choices));
            }
            record.insert("kind".into(), json!(kind));
            record.insert("default".into(), text("default", path).map_or(Json::Null, |d| json!(d)));
            let check = analysis.interner.lookup(&format!("key check > {path}")).map(|s| analysis.env.meaning(s));
            let argument = checkers.iter().find(|(_, m)| check.is_some() && *m == check).map(|(rule, _)| *rule);
            record.insert("argument".into(), argument.map_or(Json::Null, |a| json!(a)));
            key_facts(analysis, &index, &mut record, sym, path, "l3keys");
            record
        })
        .collect()
}

/// The keys pgfkeys and l3keys hold under `prefix`: a path with `/`
/// between its parts, from `/` for pgf's.
pub fn stored_keys(analysis: &Analysis, prefix: Option<&str>) -> Vec<Record> {
    let mut keys = pgfkeys(analysis, prefix);
    keys.extend(l3keys(analysis, prefix));
    keys
}

/// Every key the run defined, whichever system stores it: pgfkeys and l3keys ([`stored_keys`]) and the
/// keyval stores (`⟨store⟩⟨family⟩@⟨key⟩`, as `family/key`), each row with its `dialect`. What the
/// `keys` and `library` queries list.
pub fn all_keys(analysis: &Analysis, prefix: Option<&str>) -> Vec<Record> {
    let mut keys = stored_keys(analysis, prefix);
    // `KV@` is keyval's store; a private one (enumitem's `enitkv@`, xkeyval's `\define@key[⟨prefix⟩]`)
    // shows by the `⟨store⟩⟨family⟩@⟨key⟩@default` a key with a default value keeps beside its code
    let names: BTreeSet<&str> = analysis.facts.defs.iter().map(|d| analysis.interner.name(d.name)).collect();
    let stores: BTreeSet<(String, String)> = names
        .iter()
        .filter_map(|name| {
            let code = name.strip_suffix("@default").filter(|code| names.contains(code));
            let (store, key) = code.or(name.strip_prefix("KV@").map(|_| *name))?.rsplit_once('@')?;
            // keyval's family is all between `KV@` and the key (biblatex's `blx@opt@pre`)
            let (prefix, family) = store.strip_prefix("KV@").map(|f| ("KV", f)).or(store.rsplit_once('@'))?;
            (!prefix.is_empty() && !family.is_empty() && !key.is_empty() && key != "default")
                .then(|| (format!("{store}@"), family.to_string()))
        })
        .collect();
    let index = KeyIndex::default();
    for (store, family) in stores {
        let family = family.as_str();
        for mut row in keyval_rows(analysis, &index, &store, family) {
            let path = format!("{family}/{}", row.get("key").and_then(Json::as_str).unwrap_or_default());
            if prefix.is_none_or(|p| path.starts_with(p)) {
                row.insert("key".into(), json!(path));
                keys.push(row);
            }
        }
    }
    // a choice's values (`graphics/draft/true`) are values, no keys
    let choosers: BTreeSet<String> = keys
        .iter()
        .filter(|r| r.get("choices").is_some_and(|c| c.as_array().is_some_and(|c| !c.is_empty())))
        .filter_map(|r| Some(r.get("key")?.as_str()?.to_string()))
        .collect();
    for row in &mut keys {
        let up = row.get("key").and_then(Json::as_str).and_then(|k| k.rsplit_once('/')).map(|(up, _)| up.to_string());
        if let Some(up) = up.filter(|up| choosers.contains(up)) {
            row.insert("value_of".into(), json!(up));
        }
    }
    keys
}

/// Whether a key's path names something a document cannot set: a handler (`/.unknown`, `.cd`) or an
/// internal part (`@`, expl3 `__`, the conventions' `internal` patterns). The one rule every key query uses.
pub(crate) fn internal_key(analysis: &Analysis, path: &str) -> bool {
    // l3keys answers a key it lacks with `⟨module⟩/unknown`, pgfkeys with `/.unknown`
    path.rsplit('/').next() == Some("unknown")
        || path.split('/').any(|part| part.starts_with('.') || analysis.settings.conventions.is_internal(part))
}

/// What [`key_facts`] reads of the run per stored key, gathered once per query on first use: each
/// name's definitions, and the first run of each macro that took arguments.
#[derive(Default)]
struct KeyIndex<'a> {
    defs: std::cell::OnceCell<HashMap<Sym, Vec<&'a crate::analysis::facts::Definition>>>,
    runs: std::cell::OnceCell<HashMap<Sym, &'a crate::analysis::facts::Expansion>>,
}

impl<'a> KeyIndex<'a> {
    fn defs(&self, analysis: &'a Analysis, sym: Sym) -> &[&'a crate::analysis::facts::Definition] {
        let defs = self.defs.get_or_init(|| {
            let mut by: HashMap<Sym, Vec<_>> = HashMap::default();
            analysis.facts.defs.iter().for_each(|d| by.entry(d.name).or_default().push(d));
            by
        });
        defs.get(&sym).map_or(&[], Vec::as_slice)
    }

    fn first_run(&self, analysis: &'a Analysis, sym: Sym) -> Option<&'a crate::analysis::facts::Expansion> {
        let runs = self.runs.get_or_init(|| {
            let mut first: HashMap<Sym, &crate::analysis::facts::Expansion> = HashMap::default();
            analysis.facts.expansions.iter().filter(|e| !e.arguments.is_empty()).for_each(|e| {
                first.entry(e.name).or_insert(e);
            });
            first
        });
        runs.get(&sym).copied()
    }
}

/// The fields every key row carries: its system, the package whose load declared it, whether it is
/// internal ([`internal_key`]), `may` where every definition of it stands on an undecided path only, and
/// `initial`, the value its code first ran with while that package loaded (l3keys' `.initial:n`, a
/// package's own `\setkeys` at load): what holds before the document sets it.
fn key_facts<'a>(
    analysis: &'a Analysis,
    index: &KeyIndex<'a>,
    record: &mut Record,
    sym: Sym,
    path: &str,
    dialect: &str,
) {
    let defs = index.defs(analysis, sym);
    let package = defs.first().and_then(|d| d.package);
    record.insert("dialect".into(), json!(dialect));
    record.insert("package".into(), symbol(analysis, package));
    record.insert("internal".into(), json!(internal_key(analysis, path)));
    record.insert("may".into(), json!(!defs.is_empty() && defs.iter().all(|d| !d.certain)));
    let run = index.first_run(analysis, sym).filter(|e| package.is_some() && e.package == package);
    // a value holding a parameter (`##1`) is a definition's text handed on, not a value the key ran with
    let value = run.and_then(|e| e.arguments.first()).map(|v| analysis.spelled(v).trim().to_string());
    // nor is a value the document gave as a load option (`\usepackage[paper=b5]{fmkv}` runs `paper`): the
    // package's processing of its option list runs the key with it
    let key = path.rsplit(['/', '@']).next().unwrap_or(path);
    let given =
        |v: &str| {
            let name = package.map(|p| analysis.interner.name(p));
            analysis.facts.loads.iter().filter(|l| Some(l.name.as_str()) == name).flat_map(|l| &l.options).any(|o| {
                o.split_once('=').is_some_and(|(k, w)| k.trim() == key && w.trim().trim_matches(['{', '}']) == v)
            })
        };
    if let Some(value) = value.filter(|v| !v.contains('#') && !given(v) && !record.contains_key("initial")) {
        record.insert("initial".into(), json!(value));
    }
}

/// Whether `key`, declared by a call of `name`, is the key family that call sets
/// (`\\pgfkeys{/demo/.cd,…}` names `/demo`), by what its code was seen reading: an option path,
/// no entry a document declares (`\\newglossaryentry{graph}` sets the family `glossentry`).
pub fn is_key_family(analysis: &Analysis, name: &str, key: &str) -> bool {
    let key = key.trim_matches('/');
    let Some(sym) = analysis.interner.lookup(name) else { return false };
    key_family(analysis, sym).iter().any(|(_, families)| families.iter().any(|f| f.trim_matches('/') == key))
}

/// Whether a called name is a key dispatcher, and the prefix its keys are stored under. pgfkeys and
/// l3keys keep their own store ([`pgfkeys`]); each keyval dialect (keyval, xkeyval, a package's private
/// copy like enumitem's `\enitkv@setkeys`) stores keys under a prefix tied to its setter's name
/// (`KV@…`, `enitkv@…`). The convention, not one package's spelling, keeps this generic.
fn key_dispatch(name: &str) -> Option<KeyDialect<'_>> {
    match name {
        "pgfkeys" | "pgfqkeys" | "keys_set:nn" => Some(KeyDialect::Pgf),
        _ => name.strip_suffix("setkeys").map(|prefix| match prefix.is_empty() {
            true => KeyDialect::Keyval("KV@"),
            false => KeyDialect::Keyval(prefix),
        }),
    }
}

enum KeyDialect<'a> {
    Pgf,
    Keyval(&'a str),
}

/// The key family and dialect a name's code read its optional argument with: the first argument of a
/// call [`key_dispatch`] recognizes, in the dynamic call tree below `sym`, walked breadth-first
/// (enumitem's `itemize` reads its keys several helpers deep). Read from recorded calls, not a table.
/// Environments are asked for by base name (`itemize`, not `\begin{itemize}`).
fn key_family(analysis: &Analysis, sym: Sym) -> Vec<(KeyDialect<'_>, Vec<String>)> {
    // The static call graph, not `within`: `\@testopt`-style dispatch
    // re-invokes the command with no enclosing macro. What ran still answers,
    // via the family argument recorded with an expansion.
    const MAX_VISITED: usize = 4_000;
    let mut by_name: HashMap<Sym, Vec<&crate::analysis::facts::Expansion>> = HashMap::default();
    for e in &analysis.facts.expansions {
        by_name.entry(e.name).or_default().push(e);
    }
    // Names with many meanings (`\reserved@a`, `\next`) are scratch storage: an edge through one links unrelated code.
    // The walk also stops at chains a command's options do not travel.
    const SCRATCH_DEFS: usize = 4;
    const MAX_DEPTH: usize = 6;
    let mut bodies: HashMap<Sym, BTreeSet<String>> = HashMap::default();
    for d in &analysis.facts.defs {
        bodies.entry(d.name).or_default().insert(meaning_identity(analysis, d));
    }
    let defined: HashMap<Sym, usize> = bodies.into_iter().map(|(k, v)| (k, v.len())).collect();
    let mut candidates: Vec<(usize, KeyDialect<'_>, Vec<String>)> = Vec::new();
    let mut seen: BTreeSet<Sym> = BTreeSet::from([sym]);
    let mut frontier = vec![(sym, 0usize)];
    let mut parent: HashMap<Sym, Sym> = HashMap::default();
    while let Some((current, depth)) = frontier.pop() {
        if let Some(dialect) = key_dispatch(analysis.interner.name(current)) {
            // The call this name's own code made comes first: the library
            // calls the same dispatcher for its own keys.
            let mut calls: Vec<_> = by_name.get(&current).into_iter().flatten().collect();
            calls.sort_by_key(|e| !e.within.is_some_and(|w| seen.contains(&w)));
            // A dispatcher whose argument the run did not record is read
            // off the body of the macro that called it on the way here:
            // `\def\fa[#1]{\pgfkeys{/fa/.cd,#1}}`, `\tikzset`'s `\pgfqkeys{/tikz}`.
            let spelled = format!("\\{} {{", analysis.interner.name(current));
            let from_body = parent.get(&current).into_iter().find_map(|&s| {
                let m = analysis.env.meaning(s).as_macro()?.clone();
                let body = analysis.spelled(&m.replacement_text);
                let at = body.find(&spelled)? + spelled.len();
                Some(body[at..].split('}').next()?.to_string())
            });
            // The calls made on the way here, and the document's own (`\@testopt` re-invokes a command with
            // no enclosing macro), not those a package made while it loaded (kvoptions' `\kvsetkeys{KVO}`).
            let calls =
                calls.into_iter().filter(|e| e.within.is_some_and(|w| seen.contains(&w)) || e.package.is_none());
            let texts = calls.into_iter().filter_map(|e| Some(analysis.spelled(e.arguments.first()?)));
            let mut found: Vec<String> = texts
                .chain(from_body)
                .flat_map(|text| {
                    // `\pgfkeys`/`\pgfqkeys` take one argument that mixes the
                    // path with the assignments under it (`/mytool/.cd,width=2cm`),
                    // so only what precedes the first comma is the path;
                    // `\setkeys`-style dispatchers pass families, xkeyval's a list (`qr,fancyqr`).
                    let paths: Vec<String> = match dialect {
                        KeyDialect::Pgf => text.split(',').next().into_iter().map(str::to_string).collect(),
                        _ => text.split(',').map(str::to_string).collect(),
                    };
                    let pgf = matches!(dialect, KeyDialect::Pgf);
                    paths.into_iter().filter_map(move |path| {
                        let path = path.trim();
                        let family = match pgf {
                            true if path.starts_with('/') => path.trim_end_matches("/.cd").to_string(),
                            _ => path.trim_start_matches('/').split('/').next()?.to_string(),
                        };
                        (!family.is_empty()).then_some(family)
                    })
                })
                .collect();
            // Every family the code reads, in the order it was seen to
            // (enumitem reads `enumitem-resume` and `enumitem`).
            let mut known = BTreeSet::new();
            found.retain(|f| known.insert(f.clone()));
            if !found.is_empty() {
                candidates.push((depth, dialect, found));
            }
        }
        let Some(index) = analysis.calls.get(current).filter(|_| depth < MAX_DEPTH) else { continue };
        for &target in analysis.calls.calls(index) {
            let callee = analysis.calls.name(target as usize);
            if seen.len() >= MAX_VISITED {
                break;
            }
            if defined.get(&callee).copied().unwrap_or(0) > SCRATCH_DEFS {
                continue;
            }
            if seen.insert(callee) {
                parent.insert(callee, current);
                frontier.push((callee, depth + 1));
            }
        }
    }
    // Nearest first: the caller tries them until one names keys the run defined.
    candidates.sort_by_key(|(depth, ..)| *depth);
    candidates.into_iter().map(|(_, dialect, found)| (dialect, found)).collect()
}

/// The key families the run saw calls of `sym` look a key up in ([`crate::analysis::facts::Facts::reads`]), in
/// the order first read: a setter's keys are those of the families it read, whatever scratch macro dispatched
/// them. An environment's calls are the `\begin`s that opened it.
fn reached_families(analysis: &Analysis, sym: Sym) -> Vec<(KeyDialect<'_>, String)> {
    let name = analysis.interner.name(sym);
    let opened: BTreeSet<Span> = (analysis.facts.occurrences.iter())
        .filter(|o| o.kind == OccKind::BeginEnvironment && o.key == name)
        .map(|o| o.span)
        .collect();
    let mut out: Vec<(KeyDialect<'_>, String)> = Vec::new();
    for &(call, at, read) in &analysis.facts.reads {
        if call != sym && !opened.contains(&at) {
            continue;
        }
        if let Some((dialect, family, _)) = key_store(analysis, analysis.interner.name(read))
            && !out.iter().any(|(_, f)| *f == family)
        {
            out.push((dialect, family));
        }
    }
    out
}

/// The key system and family of a key's stored code, by the name it is stored under: pgfkeys'
/// `pgfk@⟨path⟩/.@cmd`, l3keys' `key code > ⟨path⟩` (the family is the path above the key), keyval's
/// `⟨store⟩⟨family⟩@⟨key⟩` where the store holds that key (`KV@`, enumitem's `enitkv@`).
fn key_store<'a>(analysis: &Analysis, name: &'a str) -> Option<(KeyDialect<'a>, String, &'a str)> {
    let path = (name.strip_prefix("pgfk@").map(|p| p.strip_suffix("/.@cmd").unwrap_or(p)))
        .or_else(|| name.strip_prefix("key code > "));
    if let Some(path) = path {
        let (family, key) = path.rsplit_once('/')?;
        return (!family.is_empty() && !internal_key(analysis, key))
            .then(|| (KeyDialect::Pgf, family.to_string(), key));
    }
    // keyval's family is all between `KV@` and the key (`blx@opt@pre`), a private store's after its first `@`
    let at = if name.starts_with("KV@") { 3 } else { name.find('@')? + 1 };
    let (family, key) = name[at..].rsplit_once('@')?;
    let store = &name[..at];
    let held = keyval_keys(analysis, &format!("{store}{family}@")).iter().any(|(k, ..)| k == key);
    (held && !family.is_empty()).then(|| (KeyDialect::Keyval(store), family.to_string(), key))
}

/// `satex query options`: the keys an environment or command's optional argument accepts, from the key
/// family its code was seen reading. `\begin{itemize}[…]` reads enumitem's `itemize` family once enumitem
/// is loaded, else none. Without a key dispatcher, falls back to the call shape `explain` shows (`enumerate`'s label template).
pub fn options(analysis: &Analysis, name: &str) -> Vec<Record> {
    let wanted = crate::engine::tex::bare_name(name);
    let Some(sym) = analysis.interner.lookup(wanted) else { return Vec::new() };
    // The nearest key family whose keys the run defined: a wrapper named like a dispatcher
    // (`\enit@setkeys`) passes no family keys are stored under. Where the run saw the name called,
    // only a family its calls looked keys up in; else all of those (`\KOMAoptions` dispatches through `\@tempb`).
    // A dispatcher itself (`\pgfkeys`, `\setkeys`) sets whatever family its text names: its calls tell no family.
    let reached = match key_dispatch(wanted) {
        Some(_) => Vec::new(),
        None => reached_families(analysis, sym),
    };
    let seen = |f: &String| reached.is_empty() || reached.iter().any(|(_, g)| g == f);
    let found = key_family(analysis, sym)
        .into_iter()
        .map(|(dialect, families)| (dialect, families.into_iter().filter(seen).collect::<Vec<_>>()))
        .filter(|(_, families)| !families.is_empty())
        .map(|(dialect, families)| family_keys(analysis, dialect, families))
        .find(|keys| !keys.is_empty())
        .or_else(|| {
            let keys: Vec<Record> = reached
                .into_iter()
                .flat_map(|(dialect, family)| family_keys(analysis, dialect, vec![family]))
                .collect();
            (!keys.is_empty()).then_some(keys)
        });
    let Some(keys) = found else {
        let mac = analysis.env.meaning(sym).as_macro().map(|m| (**m).clone());
        let shape = usage_of(analysis, sym, mac.as_ref(), Some(crate::analysis::probe::State::End), None, &[]);
        if !shape.contains('[') {
            return Vec::new();
        }
        let mut record = Map::new();
        record.insert("name".into(), json!(analysis.interner.cs(sym)));
        record.insert("kind".into(), json!("positional"));
        record.insert(
            "detail".into(),
            json!(format!("takes an optional argument ({shape}) not read through a recognized key family")),
        );
        return vec![record];
    };
    keys
}

/// The stored key `key` of the list `cmd` reads (`thick` in `\draw[thick]`,
/// `every node/.style` in `\tikzset{…}`): the record [`options`] gives it,
/// with `defined` moved to the key's own line and that line's `comment`.
/// A pgf key no family stores goes to the family's `.unknown` handler
/// (`red`, `->`), marked `unknown`.
pub fn resolve_key(analysis: &Analysis, cmd: &str, key: &str) -> Option<Record> {
    // A handler after the key defines it: `every node/.style`.
    let key = key.split("/.").next()?.trim();
    let text = |r: &Record, f: &str| r.get(f).and_then(Json::as_str).unwrap_or_default().to_string();
    let options = options(analysis, cmd);
    let named = |r: &&Record| {
        let full = text(r, "key");
        full == key || full.strip_prefix(&text(r, "family")).map(|k| k.trim_start_matches('/')) == Some(key)
    };
    let mut record = match options.iter().find(named) {
        Some(r) => r.clone(),
        // a path names its key whatever families the command reads (`\pgfkeys{/demo}`)
        None if key.starts_with('/') => stored_keys(analysis, Some(key)).into_iter().find(|r| text(r, "key") == key)?,
        None => {
            let mut families: Vec<String> = options.iter().map(|r| text(r, "family")).collect();
            families.dedup();
            families.into_iter().filter(|f| f.starts_with('/')).find_map(|family| {
                let handler = format!("{family}/.unknown");
                let mut r = pgfkeys(analysis, Some(&handler)).into_iter().find(|r| text(r, "key") == handler)?;
                r.insert("family".into(), json!(family));
                r.insert("unknown".into(), json!(true));
                Some(r)
            })?
        }
    };
    // a keyval key's own record is its defining line
    let call = record.get("defined").and_then(Json::as_object).cloned().or_else(|| Some(record.clone()));
    let name = text(&record, "key").rsplit('/').next().unwrap_or(key).to_string();
    let site = call.as_ref().filter(|_| !record.contains_key("unknown")).and_then(|c| key_line(c, &name));
    if let Some(site) = &site {
        record.insert("defined".into(), Json::Object(site.clone()));
    }
    // The comment above the key's line, or above the `\tikzset{` line it is the first key under.
    let line = |r: &Record| r.get("line").and_then(Json::as_u64).map(|n| n as usize);
    let doc = call.as_ref().and_then(|call| {
        let text = crate::project::overlay::read_to_string(Path::new(call.get("path")?.as_str()?)).ok()?;
        let at = site.as_ref().and_then(line).unwrap_or(line(call)?);
        let opener = text
            .lines()
            .nth(at.checked_sub(2)?)
            .map(str::trim)
            .is_some_and(|l| l.starts_with('\\') && l.ends_with('{'));
        crate::knowledge::doccomment::above(&text, at, &analysis.settings.docs.comment_markers).or_else(|| {
            opener
                .then(|| crate::knowledge::doccomment::above(&text, at - 1, &analysis.settings.docs.comment_markers))
                .flatten()
        })
    });
    if let Some(doc) = doc.filter(|d| !d.text.is_empty()) {
        record.insert("comment".into(), json!(doc.text));
    }
    Some(record)
}

/// Where the call `call` places defines `key` with a handler (`key/.style`)
/// or a value (`key=`), within the braces the call opens on its line.
fn key_line(call: &Record, key: &str) -> Option<Record> {
    let first = call.get("line")?.as_u64()? as usize;
    let text = crate::project::overlay::read_to_string(Path::new(call.get("path")?.as_str()?)).ok()?;
    let mut depth = 0i64;
    for (i, line) in text.lines().enumerate().skip(first.checked_sub(1)?) {
        let found = line.match_indices(key).find(|(at, _)| {
            let rest = line[at + key.len()..].trim_start();
            let before = line[..*at].trim_end();
            (before.is_empty() || before.ends_with(['{', ',', '[', '/']))
                && (rest.starts_with("/.") || rest.starts_with('='))
        });
        if let Some((at, _)) = found {
            let mut site = call.clone();
            site.insert("line".into(), json!(i + 1));
            site.insert("col".into(), json!(line[..at].chars().count() + 1));
            return Some(site);
        }
        depth += line.matches('{').count() as i64 - line.matches('}').count() as i64;
        if depth <= 0 {
            return None;
        }
    }
    None
}

/// The keys stored under `families` in `dialect`, each with its family.
fn family_keys(analysis: &Analysis, dialect: KeyDialect<'_>, families: Vec<String>) -> Vec<Record> {
    let out: Vec<Record> = match dialect {
        KeyDialect::Pgf => {
            // `.search also` stores the paths it adds in the family's
            // `.unknown` handler; they follow the family's own keys.
            let mut families = families;
            let mut out = Vec::new();
            let mut rank = 0;
            // families followed, the handler's own included
            const FAMILY_RANK_CAP: usize = 8;
            while rank < families.len() && rank < FAMILY_RANK_CAP {
                let path = format!("{}/", families[rank]);
                let keys = stored_keys(analysis, Some(&path));
                // A choice's values are no keys of their own (`mode/fast`).
                let choices: Vec<String> = keys
                    .iter()
                    .filter(|r| r.get("kind").and_then(Json::as_str).is_some_and(|k| k.contains("choice")))
                    .filter_map(|r| Some(format!("{}/", r.get("key")?.as_str()?)))
                    .collect();
                for mut record in keys {
                    let key = record.get("key").and_then(Json::as_str).unwrap_or_default().to_string();
                    if key == format!("{path}.unknown") {
                        let code = record.get("value").and_then(Json::as_str).unwrap_or_default();
                        for path in search_paths(code) {
                            if !families.iter().any(|f| f == path) {
                                families.push(path.to_string());
                            }
                        }
                    }
                    // internals (`/tcb/@title code`) and handlers are no keys a list can set
                    if internal_key(analysis, &key[path.len()..])
                        || key[path.len()..].contains("/.")
                        || key[path.len()..].starts_with('.')
                        || key.ends_with("/unknown")
                        || choices.iter().any(|c| key.starts_with(c.as_str()))
                    {
                        continue;
                    }
                    record.insert("rank".into(), json!(rank));
                    record.insert("family".into(), json!(families[rank]));
                    record.insert(
                        "type".into(),
                        json!(crate::analysis::roles::Ty::Key(crate::analysis::roles::KeyKind::Pgf).to_string()),
                    );
                    out.push(record);
                }
                rank += 1;
            }
            return out;
        }
        KeyDialect::Keyval(prefix) => {
            let index = KeyIndex::default();
            families
                .iter()
                .flat_map(|family| {
                    // A setter named after its own prefix (`\enitkv@setkeys`) stores there; a wrapper of keyval's
                    // (`\kvsetkeys`, xkeyval's `\setkeys`) stores where `\define@key` does, under `KV@`.
                    let stores = [prefix, "KV@"].into_iter().map(|p| format!("{p}{family}@"));
                    let found = stores.map(|s| (keyval_keys(analysis, &s), s)).find(|(k, _)| !k.is_empty());
                    found.map_or_else(Vec::new, |(_, store)| keyval_rows(analysis, &index, &store, family))
                })
                .filter(|r| r.get("internal") != Some(&Json::Bool(true)))
                .collect()
        }
    };
    out
}

/// The rows of the keys stored under `store` for `family`, as pgfkeys rows carry them: the key's code,
/// its default, the words its code picks among (`choices`), and the [`key_facts`].
fn keyval_rows<'a>(analysis: &'a Analysis, index: &KeyIndex<'a>, store: &str, family: &str) -> Vec<Record> {
    keyval_keys(analysis, store)
        .into_iter()
        .map(|(key, def, default)| {
            let mut record = place(analysis, def.span);
            record.insert("family".into(), json!(family));
            record.insert("key".into(), json!(key));
            record.insert("store".into(), json!(store));
            record.insert("name".into(), json!(analysis.interner.cs(def.name)));
            record.insert(
                "type".into(),
                json!(crate::analysis::roles::Ty::Key(crate::analysis::roles::KeyKind::Option).to_string()),
            );
            // a stored default of a shape other than `\KV@⟨family⟩@⟨key⟩{⟨value⟩}` is unknown
            let default = default.map(|d| d.unwrap_or_else(|| "unknown".into()));
            // one internal word its code tells "no value" by (kvoptions' `@VOID@`) is no value: the key takes none
            let sentinel = default.as_deref().map(|d| d.trim().trim_start_matches('\\')).is_some_and(|n| {
                !n.is_empty()
                    && n.chars().all(|c| c.is_ascii_alphabetic() || c == '@')
                    && analysis.settings.conventions.is_internal(n)
            });
            let default = default.filter(|_| !sentinel);
            record.insert("default".into(), default.map_or(Json::Null, |d| json!(d)));
            let code = def.mac.as_ref().map(|m| analysis.spelled(&m.replacement_text));
            // the words its code selects the value among, as a pgf or l3keys choice lists its values
            let choices = code.as_deref().map(|c| handler_values(analysis, c)).unwrap_or_default();
            put_nonempty(&mut record, "choices", choices.into_iter().collect());
            record.insert("value".into(), code.map_or(Json::Null, |c| json!(c)));
            // the document writes the key alone: a family named `blx@opt@pre` does not hide `sorting`
            key_facts(analysis, index, &mut record, def.name, &key, "keyval");
            if sentinel {
                record.insert("argument".into(), json!("forbidden"));
            }
            record
        })
        .collect()
}

/// The field of a finding a project or document switched off.
pub const SUPPRESSED: &str = "suppressed";

pub fn suppressed(record: &Record) -> bool {
    record.contains_key(SUPPRESSED)
}

/// The keys a keyval-style family holds: every macro defined as
/// `⟨store⟩⟨key⟩` (keyval's `\define@key` convention, which xkeyval,
/// kvoptions and private copies share), with the default its
/// `⟨store⟩⟨key⟩@default` passes when one was given.
pub fn keyval_keys<'a>(
    analysis: &'a Analysis,
    store: &str,
) -> Vec<(String, &'a crate::analysis::facts::Definition, Option<Option<String>>)> {
    let mut keys: BTreeMap<&str, &crate::analysis::facts::Definition> = BTreeMap::new();
    let mut defaults: HashMap<&str, Option<String>> = HashMap::default();
    for def in &analysis.facts.defs {
        let Some(key) = analysis.interner.name(def.name).strip_prefix(store) else { continue };
        let Some(mac) = def.mac.as_ref().filter(|_| !key.is_empty()) else { continue };
        if let Some(base) = key.strip_suffix("@default") {
            defaults.insert(base, stored_default(analysis, &format!("{store}{base}"), &mac.replacement_text));
        } else if is_key(analysis, store, key) {
            keys.insert(key, def);
        }
    }
    keys.into_iter().map(|(key, def)| (key.to_string(), def, defaults.get(key).cloned())).collect()
}

/// The value keyval's `\⟨store⟩⟨key⟩@default` passes to the key: the group its stored meaning ends in when
/// that group is the argument of `\⟨store⟩⟨key⟩` itself (`\KV@fam@key{⟨default⟩}`, after any setup such as
/// KOMA's `\def\FamilyMemberOfKey{…}`). `None` when the meaning has another shape: the default is unknown.
fn stored_default(analysis: &Analysis, key: &str, text: &[Token]) -> Option<String> {
    let close = text.len().checked_sub(1).filter(|&i| matches!(text[i].tok, Tok::Chr(_, Catcode::End)))?;
    let open = (0..close)
        .rev()
        .find(|&i| matches!(text[i].tok, Tok::Chr(_, Catcode::Begin)) && group_end(text, i + 1) == Some(close))?;
    let call = matches!(text.get(open.checked_sub(1)?)?.tok, Tok::Cs(s) if analysis.interner.name(s) == key);
    call.then(|| analysis.spelled(&text[open + 1..close]))
}

/// Where the key stored as `sym` was declared: its first definition (a later `key=value` in the document
/// redefines an `.initial` value), at the first place outside the file of the key system's own `engine`
/// macro (`pgfkeys`, `keys_define:nn`): a token of the stored text, else the definition's site. A handler
/// (`.store in`, `.initial`, `.style`) defines and adds tokens in pgfkeys' own code, while the rest of the
/// stored text (`\kvtcb@title`, `5`, `thick`) comes from the line that declared the key.
fn declared_at(analysis: &Analysis, sym: Sym, engine: &str) -> Option<Span> {
    let def = analysis.facts.defs.iter().find(|d| d.name == sym)?;
    let home = analysis.interner.lookup(engine).and_then(|e| {
        let def = analysis.facts.defs.iter().find(|d| d.name == e).map(|d| d.span);
        def.or_else(|| analysis.kernel_sites.get(&e).copied()).map(|s| s.file)
    });
    let text = def.mac.as_ref().map(|m| m.replacement_text.clone());
    let tokens = text.iter().flat_map(|t| t.iter()).map(|t| t.span);
    let mut sites = tokens.chain(std::iter::once(def.span)).filter(|s| *s != Span::default());
    Some(sites.find(|s| Some(s.file) != home).unwrap_or(def.span))
}

/// Where a control sequence built by a library's own code was asked for: the
/// call read straight from a file that the definition happened inside, so a
/// key made by `\pgfkeys{…}` points at that `\pgfkeys` and not into
/// pgfkeys.code.tex.
pub fn defined_at(analysis: &Analysis, sym: Sym) -> Span {
    let Some(def) = analysis.facts.defs.iter().rev().find(|def| def.name == sym) else {
        return analysis.kernel_sites.get(&sym).copied().unwrap_or_default();
    };
    analysis
        .graph
        .maker(def.node)
        .and_then(|call| analysis.graph.vertices.get(call.index()))
        .map_or(def.span, |vertex| vertex.span)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names in force at a position and the uses of each by a look through the whole run, as each key had it.
    fn looked_through(analysis: &Analysis, (file, line, col): (FileId, u32, u32)) -> BTreeMap<Sym, usize> {
        let facts = &analysis.facts;
        let placed = |f: FileId| f == analysis.main_file || analysis.entry.get(f as usize).copied().flatten().is_some();
        let later = facts.expansions.iter().filter(|e| e.span.file == file && !e.span.before(line, col));
        let cut = later.filter_map(|e| e.node).min();
        let top = file_depths(analysis);
        let (mut latest, mut lasts) = (BTreeMap::new(), HashMap::<Sym, bool>::default());
        for (i, def) in facts.defs.iter().enumerate() {
            let visible = match placed(def.span.file) {
                true => analysis.visible_in(def.span, file, line, col),
                false => cut.is_none_or(|cut| def.node < cut),
            };
            let lasting = lasting(def, &top) || analysis.project_file(def.span.file);
            let had = lasts.get(&def.name).copied().unwrap_or(false);
            if visible && (lasting || (!had && !analysis.kernel_sites.contains_key(&def.name))) {
                latest.insert(def.name, i);
                lasts.insert(def.name, lasting || had);
            }
        }
        latest
    }

    /// Bug: each key read every definition and every call of the run, a third of its time, though a word fits few of
    /// them. At each position the names in force, the definition each shows and its uses are those a look through the
    /// run finds.
    #[test]
    fn a_position_finds_what_a_look_through_the_run_finds() {
        let dir = crate::util::TestDir::new("places");
        std::fs::write(dir.join("part.tex"), "\\def\\one{part}\\one{\\def\\inner{x}\\inner}\n\\def\\late{y}\\one\n")
            .unwrap();
        let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\def\\one{1}\\one\n{\\def\\one{2}\\gdef\\Two{3}\\one\\Two}\n\
            \\input part \\one\\late\n\\def\\one{4}\\one\\one \\let\\Two\\one\n\\Two\\relax\n";
        let mut cfg = crate::project::config::Config::default();
        cfg.load.format = false;
        let analysis = crate::analysis::machine::Machine::analyze(source, Some(&dir.join("main.tex")), &cfg);
        let part = (0..analysis.files.len() as FileId).find(|&f| analysis.file_name(f).ends_with("part.tex")).unwrap();
        for i in 0..analysis.interner.len() as u32 {
            let through = analysis.facts.defs.iter().enumerate().filter(|(_, d)| d.name == Sym(i)).map(|(i, _)| i);
            assert_eq!(*analysis.defs_of(Sym(i)), *through.collect::<Vec<_>>());
        }
        let (mut asked, mut shown) = (0, 0);
        for (file, lines) in [(analysis.main_file, 1..=6), (part, 1..=3)] {
            for at in lines.flat_map(|line| (1..60).map(move |col| (file, line, col))) {
                let found: BTreeMap<Sym, usize> = scope_unsorted(&analysis, Some(at), true, |_| true)
                    .into_iter()
                    .filter_map(|row| match row.of {
                        RowOf::Def(i) => Some((analysis.facts.defs[i].name, i)),
                        RowOf::Held(_) | RowOf::Format(_) => None,
                    })
                    .collect();
                assert_eq!(found, looked_through(&analysis, at), "{at:?}");
                for i in 0..analysis.interner.len() as u32 {
                    let sym = Sym(i);
                    let long = analysis.interner.name(sym).chars().count() as u32 + 1;
                    let uses = analysis.facts.expansions.iter().filter(|e| {
                        let typing = (e.span.file, e.span.line) == (at.0, at.1)
                            && (1..=long).contains(&at.2.wrapping_sub(e.span.col));
                        e.name == sym && e.within.is_none() && analysis.project_file(e.span.file) && !typing
                    });
                    assert_eq!(uses_beside(&analysis, sym, at), uses.count() as u32, "{at:?}");
                }
                (asked, shown) = (asked + 1, shown + found.len());
            }
        }
        assert!(shown > asked, "{shown} rows at {asked} places");
    }

    /// Bug: natively every run built the rows of all the format's names anew, and the first key behind it waited for
    /// them. Counts the shared rows, not time.
    #[test]
    fn an_edit_builds_the_rows_of_the_names_it_changed() {
        let mut cfg = crate::project::config::Config::default();
        cfg.load.format = false;
        let run = |word: &str| {
            let text = format!("\\def\\greet{{{word}}}\n\\greet\n");
            crate::analysis::machine::Machine::analyze(&text, None, &cfg)
        };
        let (before, after) = (run("hi"), run("ho"));
        scope_named(&before, None, true, |_| true);
        carry_scope(&before, &after);
        let (old, new) =
            (before.scope_rows.get().unwrap().get::<ScopeRows>(), after.scope_rows.get().unwrap().get::<ScopeRows>());
        let had: Vec<_> = old.rest.iter().map(|r| std::sync::Arc::as_ptr(&r.record)).collect();
        let built = new.rest.iter().filter(|r| !had.contains(&std::sync::Arc::as_ptr(&r.record))).count();
        assert!(built == 0 && new.rest.len() == old.rest.len() && !had.is_empty(), "{built} of {}", new.rest.len());
    }

    /// A name is written with or without its backslash in a filter: `name=twice` and `name~^twi` find
    /// `\twice`, as the table shows it. Pins an empty answer for the spelling without the backslash.
    #[test]
    fn a_name_filter_ignores_the_backslash() {
        let record: super::Record = [("name".to_string(), serde_json::json!("\\twice"))].into_iter().collect();
        for (text, hit) in [
            ("name=twice", true),
            ("name=\\twice", true),
            ("name~^twi", true),
            ("name!=twice", false),
            ("name=twi", false),
        ] {
            let filter = super::Filter::parse(text).unwrap();
            assert_eq!(filter.accepts(&record), hit, "{text}");
        }
    }

    /// A value with a parenthesis is read as a group: the error must say to quote it, not that the
    /// value is missing. Pins `name~(` answering "no value to compare against".
    #[test]
    fn an_unquoted_parenthesis_value_says_to_quote_it() {
        let e = super::Filter::parse("name~(a|b)").unwrap_err();
        assert!(e.contains("quote"), "{e}");
        assert!(super::Filter::parse("name~'^(a|b)'").is_ok());
    }

    /// `\sum -1`: a binary operator after a large one is ordinary (tex.web § 728).
    #[test]
    fn a_binary_operator_after_a_large_operator_is_ordinary() {
        let mut text = crate::analysis::facts::Text::default();
        "∑-1".chars().for_each(|c| text.chars.push(c));
        text.math = vec![(0, 0x1350), (1, 0x2200), (2, 0x7031)];
        assert_eq!(math_atoms(&text, &Default::default(), 0..3)[&1].0, '0');
    }

    /// A `|` or `}` outside of a choice is a character: it does not let any text pass as covered.
    #[test]
    fn only_a_choice_parts_the_computed_text() {
        for (computed, set, verdict) in [
            ("|x|", "something else", "DIFFERS"),
            ("a|⟨?⟩", "zzz", "DIFFERS"),
            ("a|⟨?⟩", "a|zzz", "covers"),
            ("a}⟨?⟩", "a}b", "covers"),
            ("{a|b}|c", "b|c", "covers"),
        ] {
            assert_eq!(typeset_verdict(computed, set), verdict, "{computed} for {set}");
        }
    }

    /// Unknown characters in a row are one unknown text, however many there are.
    #[test]
    fn unknown_characters_in_a_row_become_one() {
        for n in 1..=9 {
            assert_eq!(unmarked(&tidy(&note("⟨?⟩").repeat(n))), "⟨?⟩", "{n} unknown characters");
        }
    }

    /// A `-` with no place before it is the file name's own, which may lack its `.tex`.
    #[test]
    fn a_dash_in_a_file_name_is_no_range() {
        for (text, file, line, end) in [
            ("chapter-2:5", Some("chapter-2"), 5, None),
            ("chapter-2:5-7", Some("chapter-2"), 5, Some((7, u32::MAX))),
            ("5-7:3", None, 5, Some((7, 3))),
        ] {
            let at = At::parse(text, 1).expect(text);
            assert_eq!((at.file.as_deref(), at.line, at.col, at.end), (file, line, 1, end), "{text}");
        }
        assert!(At::parse("chapter-2", 1).is_err());
    }

    /// A quote never closed is a mistake: read as a value it selects nothing and says "none found".
    #[test]
    fn an_unclosed_quote_is_refused() {
        assert!(Filter::parse("name='greet and kind=macro").is_err());
        assert!(Filter::parse("name='greet' and message~don't").is_ok());
    }
}
