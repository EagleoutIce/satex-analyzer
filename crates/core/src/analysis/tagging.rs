//! PDF tagging as the run set it up: `\DocumentMetadata` (latex-lab), pdfmanagement and tagpdf.
//! No table of the tagging code's names: the facts are what the kernel's own accessors return
//! in a sandbox at the run's end. `\GetDocumentProperties` gives what `\DocumentMetadata` and
//! hyperref recorded, `\tag_if_active:TF` whether the tagging code tags, `\pdf_version:` the
//! PDF version. The marked content comes from the run. The installation's
//! `latex-tagging-status.ltx`, run as TeX, gives each loaded file's status (as
//! `check-tagging-status` prints).

use crate::analysis::facts::Load;
use crate::analysis::machine::{Analysis, Machine};
use crate::analysis::probe::State;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::{Catcode, Meaning, Tok};

/// What an accessor returned: `Empty` and each text, below a set of them, below `Unknown`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase", tag = "kind", content = "text")]
pub enum Val {
    /// Nothing: the property was never set.
    Empty,
    /// Characters only.
    Text(String),
    /// Two or more of the above, one per path that set the property apart.
    OneOf(Vec<Val>),
    /// Text the run did not know, or commands that survived expansion.
    Unknown,
}

impl Val {
    /// The one text it is on every path.
    pub fn text(&self) -> Option<&str> {
        match self {
            Val::Text(t) => Some(t),
            _ => None,
        }
    }

    /// Whether it is `text`, `None` where the run does not know: a rule never takes that for a no.
    pub fn is(&self, text: &str) -> Option<bool> {
        self.all(|v| v.text().unwrap_or_default() == text)
    }

    /// Whether it is nothing, `None` where the run does not know.
    pub fn empty(&self) -> Option<bool> {
        self.all(|v| *v == Val::Empty)
    }

    /// Whether `test` holds of each value it may have, `None` where of some or unknown.
    fn all(&self, test: impl Fn(&Val) -> bool) -> Option<bool> {
        match self {
            Val::Unknown => None,
            Val::OneOf(vals) => {
                let holds = vals.iter().filter(|v| test(v)).count();
                (holds == 0 || holds == vals.len()).then_some(holds > 0)
            }
            v => Some(test(v)),
        }
    }

    /// The least value above both: the set of what either may be, `Unknown` past `limits.value_set`.
    pub fn join(self, other: Val, most: usize) -> Val {
        let members = |v| match v {
            Val::OneOf(vals) => vals,
            v => vec![v],
        };
        let mut all = members(self);
        all.extend(members(other));
        all.sort_unstable();
        all.dedup();
        match all.len() {
            _ if all.contains(&Val::Unknown) => Val::Unknown,
            1 => all.remove(0),
            n if n > most => Val::Unknown,
            _ => Val::OneOf(all),
        }
    }

    /// Each value it may have through `f`.
    fn map(self, f: impl Fn(String) -> Val + Copy) -> Val {
        match self {
            Val::Text(t) => f(t),
            Val::OneOf(vals) => {
                let most = vals.len();
                vals.into_iter().map(|v| v.map(f)).reduce(|a, b| a.join(b, most)).unwrap_or(Val::Unknown)
            }
            v => v,
        }
    }
}

/// The tagging state of a run that called `\DocumentMetadata`.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Tagging {
    /// `document/tagging`: `active` or `inactive`, as `\DocumentMetadata` declared it.
    pub tagging: Val,
    /// `\tag_if_active:TF` at `\begin{document}`, `1` or `0`: what the tagging code asks before
    /// it tags (`\tagpdfsetup` after the class may differ).
    pub running: Val,
    /// The tagging code's own files the run read (status 8): the modules `testphase` chose.
    pub modules: Vec<String>,
    /// The marked-content sequences the run wrote, by tag with their number (ISO 32000-2
    /// § 14.6: `/Figure … BDC`, `/Artifact BMC`). pdfTeX only: LuaTeX marks by attribute.
    pub marked: Vec<(String, usize)>,
    /// The standards claimed, as pdfmanagement names them: `A-4F`, `UA-2`, `X-4`.
    pub standards: Vec<String>,
    /// The `/Lang` of the catalog, whoever added it (`\DocumentMetadata`, `\pdfmanagement_add:nnn`).
    pub lang: Val,
    /// `lang` at `\begin{document}`: what the document set, before LaTeX guesses one
    /// from babel (warning `meta/lang-missing`).
    pub lang_set: Val,
    /// `hyperref/pdftitle`: what the XMP `dc:title` is made of.
    pub title: Val,
    /// `\pdf_version:`: the version the backend writes.
    pub pdfversion: Val,
    /// Each loaded package and class with its tagging status, by `latex-tagging-status.ltx`.
    pub statuses: Vec<Status>,
}

impl Tagging {
    /// Whether the document is tagged: the tagging code's own answer, else the declaration. `None` where the run
    /// does not know.
    pub fn active(&self) -> Option<bool> {
        match self.running {
            Val::Empty => self.tagging.is("active"),
            _ => self.running.is("1"),
        }
    }
    /// Whether a PDF/UA standard is claimed: what makes a missing title or language an error.
    pub fn ua(&self) -> Option<&str> {
        self.standards.iter().map(String::as_str).find(|s| s.starts_with("UA-"))
    }
}

/// A loaded file's status: the code `latex-tagging-status.ltx` gives it.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Status {
    /// `hyperref.sty`.
    pub file: String,
    /// The index of its load in [`crate::analysis::facts::Facts::loads`].
    pub load: usize,
    /// `None`: the status file has no entry for it.
    pub code: Option<u8>,
}

impl Status {
    /// The status file's own words for a code (its header).
    pub fn meaning(&self) -> &'static str {
        match self.code {
            Some(4) => "compatible",
            Some(3) => "partially compatible",
            Some(2) => "currently incompatible",
            Some(1) => "not supported",
            Some(_) => "unchecked",
            None => "unlisted",
        }
    }
    /// Incompatible now (2) or for good (1).
    pub fn incompatible(&self) -> bool {
        matches!(self.code, Some(1 | 2))
    }
    /// Listed with a caveat: anything below compatible.
    pub fn flagged(&self) -> bool {
        self.code.is_some_and(|c| c < 4)
    }
}

/// The installation's tagging-status data (latex-tagging-status bundle).
const STATUS_FILE: &str = "latex-tagging-status.ltx";

/// The run's tagging state, or `None` when the run never called `\DocumentMetadata`
/// (`document/tagging` is set by every call). Computed once per analysis.
pub fn of(analysis: &Analysis) -> Option<&Tagging> {
    analysis.tagging.get_or_init(|| read(analysis).map(Box::new)).as_deref()
}

/// The properties `\DocumentMetadata`, pdfmanagement and hyperref recorded, read with
/// `\GetDocumentProperties` (pdfmanagement's documented accessor).
const PROPERTIES: [&str; 6] = [
    "document/tagging",
    "document/pdfstandard",
    "document/pdfstandard-UA",
    "document/pdfstandard-X",
    "document/lang",
    "hyperref/pdftitle",
];

/// Asks pdfmanagement for the catalog's `/Lang`, which is what LaTeX looks at before it guesses one: `[LANG]` is it
/// then. A LaTeX without that accessor gives the property.
const ASK_LANG: &str = "\\let\\satexlang\\empty\\ifcsname pdfmanagement_get:nnN\\endcsname\
\\csname pdfmanagement_get:nnN\\endcsname{Catalog}{Lang}\\satexlang\
\\expandafter\\ifx\\csname q_no_value\\endcsname\\satexlang\\let\\satexlang\\empty\\fi\
\\else\\edef\\satexlang{\\GetDocumentProperties{document/lang}}\\fi";
const LANG: usize = 4;

fn read(analysis: &Analysis) -> Option<Tagging> {
    if !analysis.defined("GetDocumentProperties") {
        return None;
    }
    let mut exprs: Vec<String> = PROPERTIES.iter().map(|p| format!("\\GetDocumentProperties{{{p}}}")).collect();
    exprs[LANG] = "\\satexlang".into();
    // the kernel's predicate, which tagpdf redefines: no name of its switches is read here
    exprs.push("\\ifcsname tag_if_active:TF\\endcsname\\csname tag_if_active:TF\\endcsname{1}{0}\\fi".into());
    // Nothing set and nothing tagging: no lookup, and the status file is costly.
    let unset = |v: &[Val]| v[..RUNNING].iter().all(|v| *v == Val::Empty) && v[RUNNING].text() != Some("1");
    if unset(&evaluate(analysis, State::End, None, ASK_LANG, &exprs)?) {
        return None;
    }
    exprs.push("\\ifcsname pdf_version:\\endcsname\\csname pdf_version:\\endcsname\\fi".into());
    // State at `\begin{document}` (what `\DocumentMetadata` and the preamble set, before the
    // kernel guesses a language, and the loads to look up) and at the end (what the PDF gets).
    // A run without `\begin{document}` has only the end.
    let loads: Vec<(usize, String)> = files(analysis);
    let mut with_status = exprs.clone();
    with_status.extend(lookups(&loads));
    let pre = evaluate(analysis, State::Preamble, Some(STATUS_FILE), ASK_LANG, &with_status);
    let end = match &pre {
        Some(_) => evaluate(analysis, State::End, None, ASK_LANG, &exprs)?,
        None => evaluate(analysis, State::End, Some(STATUS_FILE), ASK_LANG, &with_status)?,
    };
    let codes = pre.as_ref().unwrap_or(&end).clone();
    let at = |i: usize| end.get(i).cloned().unwrap_or(Val::Unknown);
    let before = |i: usize| pre.as_ref().and_then(|p| p.get(i).cloned());
    // `\DocumentMetadata`'s own facts hold from the preamble on: unknown at the end (a path the
    // run lost), the preamble's value stands
    let fixed = |i: usize| match at(i) {
        Val::Unknown => before(i).unwrap_or(Val::Unknown),
        v => v,
    };
    // in force for the body: a draft's last page switches the tree off again
    let (tagging, running) = (fixed(0), before(RUNNING).unwrap_or_else(|| at(RUNNING)));
    if tagging == Val::Empty && running.text() != Some("1") {
        return None;
    }
    let (a, ua, x) = (fixed(1), fixed(2), fixed(3));
    let mut standards: Vec<String> = Vec::new();
    standards.extend(a.text().map(str::to_string));
    // `{2}{2024}`: the part, then the year
    standards.extend(ua.text().and_then(|t| t.trim_start_matches('{').split('}').next()).map(|n| format!("UA-{n}")));
    standards.extend(x.text().map(|t| t.trim_start_matches("PDF/").to_uppercase()));
    // a PDF string, `(de)`
    let named = |v: Val| {
        v.map(|t| match t.strip_prefix('(').and_then(|t| t.strip_suffix(')')).unwrap_or(&t).trim() {
            "" => Val::Empty,
            t => Val::Text(t.to_string()),
        })
    };
    let lang_set = named(before(LANG).unwrap_or(Val::Unknown));
    // a language the document set stays: LaTeX only adds one where none is
    let lang = match (named(at(LANG)), &lang_set) {
        (Val::Unknown, Val::Text(_)) => lang_set.clone(),
        (v, _) => v,
    };
    let (title, pdfversion) = (at(5), fixed(RUNNING + 1));
    let (statuses, modules) = judge(loads, codes.get(exprs.len()..).unwrap_or_default());
    Some(Tagging {
        tagging,
        running,
        modules,
        marked: marked(analysis),
        standards,
        lang,
        lang_set,
        title,
        pdfversion,
        statuses,
    })
}

/// Which of the `testphase` values `names` the run's LaTeX takes without loading anything for them:
/// a module it loads, or misses, is recorded as `document/testphase/⟨name⟩`.
pub fn idle_phases(analysis: &Analysis, names: &[&str]) -> Vec<bool> {
    let ask = |n: &&str| format!("\\GetDocumentProperties{{document/testphase/{n}}}");
    let exprs: Vec<String> = names.iter().map(ask).collect();
    let said = either(analysis, None, &exprs);
    (0..names.len()).map(|i| said.get(i) == Some(&Val::Empty)).collect()
}

/// Where [`read`]'s expressions hold `\tag_if_active:TF`: after the properties.
const RUNNING: usize = PROPERTIES.len();

/// The expressions for the status of each of `loads`, then one that is `1` where the status
/// file was read: without it no file is listed, and none is called unlisted.
fn lookups(loads: &[(usize, String)]) -> Vec<String> {
    let mut out: Vec<String> = loads.iter().map(|(_, f)| status(f)).collect();
    // `\ProvidesFile` records every file it names
    out.push(format!("\\ifcsname ver@{STATUS_FILE}\\endcsname1\\fi"));
    out
}

/// `loads` with what [`lookups`] gave: the files to judge, and the tagging code's own (8).
/// A part its package's entry covers (100) is neither.
fn judge(loads: Vec<(usize, String)>, codes: &[Val]) -> (Vec<Status>, Vec<String>) {
    let (mut statuses, mut modules) = (Vec::new(), Vec::new());
    if codes.get(loads.len()).and_then(Val::text) != Some("1") {
        return (statuses, modules);
    }
    for (i, (load, file)) in loads.into_iter().enumerate() {
        match codes[i].text().map(str::parse::<u8>) {
            Some(Ok(8)) => modules.push(file),
            Some(Ok(code)) if code <= 4 => statuses.push(Status { file, load, code: Some(code) }),
            None if codes[i] == Val::Empty => statuses.push(Status { file, load, code: None }),
            _ => {}
        }
    }
    (statuses, modules)
}

/// Each loaded file's status: the run's own under `\DocumentMetadata`, else looked up the same
/// way, to judge a document before it turns tagging on.
pub fn loaded(analysis: &Analysis) -> Vec<Status> {
    if let Some(t) = of(analysis) {
        return t.statuses.clone();
    }
    let loads = files(analysis);
    let exprs = lookups(&loads);
    let codes = either(analysis, Some(STATUS_FILE), &exprs);
    judge(loads, &codes).0
}

/// The marked-content sequences among the run's literals, by tag: `/tag … BDC` and `/tag BMC`
/// open one (ISO 32000-2 § 14.6).
fn marked(analysis: &Analysis) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for l in analysis.facts.literals.iter() {
        let Some(tag) = tag_of(&l.text) else { continue };
        match out.iter_mut().find(|(t, _)| t == tag) {
            Some(entry) => entry.1 += 1,
            None => out.push((tag.to_string(), 1)),
        }
    }
    out
}

/// The tag of a literal that opens marked content. A PDF name ends at white space or a delimiter
/// (ISO 32000-2 § 7.2), so `/Span<<…>>BDC` is a `Span`.
fn tag_of(literal: &str) -> Option<&str> {
    let text = literal.trim();
    let opened = text.strip_suffix("BDC").or_else(|| text.strip_suffix("BMC"))?;
    let end = |c: char| c.is_whitespace() || "()<>[]{}/%".contains(c);
    opened.strip_prefix('/')?.split(end).next().filter(|tag| !tag.is_empty())
}

/// The status codes of `files` (`geometry.sty`), loaded or not, by the installation's status
/// file: what loading one would bring. A loaded file's is the run's; `None` where unlisted,
/// a part its package's entry covers, or no sandbox could be made.
pub fn statuses(analysis: &Analysis, files: &[String]) -> Vec<Option<u8>> {
    let known = of(analysis).map(|t| t.statuses.as_slice()).unwrap_or_default();
    let exprs: Vec<String> = files.iter().map(|f| status(f)).collect();
    let codes = either(analysis, Some(STATUS_FILE), &exprs);
    files
        .iter()
        .enumerate()
        .map(|(i, f)| match known.iter().find(|s| s.file == *f) {
            Some(s) => s.code,
            None => codes.get(i)?.text()?.parse().ok().filter(|c| *c <= 4),
        })
        .collect()
}

/// The expression that expands to a file's status code, empty where the status file lists none.
fn status(file: &str) -> String {
    format!("\\ifcsname t@status@{file}\\endcsname\\number\\csname t@status@{file}\\endcsname\\fi")
}

/// The packages and classes the run read, as `\@filelist` names them, once each.
fn files(analysis: &Analysis) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for (i, load) in analysis.facts.loads.iter().enumerate() {
        let Some(file) = file_name(load) else { continue };
        if !out.iter().any(|(_, f)| *f == file) {
            out.push((i, file));
        }
    }
    out
}

fn file_name(load: &Load) -> Option<String> {
    let ext = match load.kind {
        LoadKind::Class => "cls",
        LoadKind::Package => "sty",
        _ => return None,
    };
    (load.status == crate::analysis::facts::LoadStatus::Read).then(|| format!("{}.{ext}", load.name))
}

/// [`evaluate`] in the preamble, else at the end of the run; empty when neither could be made.
fn either(analysis: &Analysis, prelude: Option<&str>, exprs: &[String]) -> Vec<Val> {
    evaluate(analysis, State::Preamble, prelude, "", exprs)
        .or_else(|| evaluate(analysis, State::End, prelude, "", exprs))
        .unwrap_or_default()
}

/// Each of `exprs` expanded (`\edef`) in the run's `state`, after `prelude` (a file the
/// installation has) and the line `setup` ran there; `None` when no sandbox can be made.
fn evaluate(
    analysis: &Analysis,
    state: State,
    prelude: Option<&str>,
    setup: &str,
    exprs: &[String],
) -> Option<Vec<Val>> {
    // A sandbox that loads only the prelude, with the probes' step budget per line. The cache
    // stays on: with nothing loaded it serves only the installation's roots, which a fresh
    // `kpsewhich` probe takes 0.3 s for.
    let mut cfg = analysis.settings.clone();
    (cfg.load.packages, cfg.load.classes, cfg.load.format) = (false, false, false);
    (cfg.record_arguments, cfg.verbose, cfg.trace, cfg.timings) = (false, 0, false, false);
    (cfg.limits.steps, cfg.limits.replay_steps) = (cfg.limits.probe_steps, cfg.limits.probe_steps);
    let mut m = Machine::sandbox(&cfg, analysis, state)?;
    let prelude = prelude.and_then(|name| m.input_bytes(name)).flatten();
    if let Some(bytes) = prelude {
        // the file's own `\makeatletter` and `\catcode` restore are part of it
        m.run_line(&String::from_utf8_lossy(&bytes));
    }
    if !setup.is_empty() {
        m.run_line(setup);
    }
    // letters only: a digit would end the name
    let name = |i: usize| {
        let mut n = String::from("satex@tagging@");
        let mut i = i;
        loop {
            n.push(char::from(b'a' + (i % 26) as u8));
            i /= 26;
            if i == 0 {
                break n;
            }
        }
    };
    let line: String = exprs.iter().enumerate().map(|(i, e)| format!("\\edef\\{}{{{e}}}", name(i))).collect();
    m.run_line(&line);
    let vals = (0..exprs.len()).map(|i| {
        let sym = m.out.interner.lookup(&name(i));
        match sym.map(|s| m.env.meaning(s)) {
            Some(Meaning::Macro(mac)) => value(&m, &mac.replacement_text),
            _ => Val::Unknown,
        }
    });
    Some(vals.collect())
}

/// The characters of an expansion, braces kept; a command or unknown text in it makes it
/// unknown. Text a join left one of several (paths that set the property apart) is the join of its members.
fn value(m: &Machine, toks: &[crate::engine::tex::Token]) -> Val {
    if let [one] = toks
        && m.one_of_members(*one).is_some()
    {
        // A text that holds itself, or nested too deep: unknown.
        let crate::analysis::machine::explore::Nested::Open(inner) = m.one_of_nested(*one) else { return Val::Unknown };
        let most = usize::from(m.cfg.limits.value_set);
        let vals = inner.texts.iter().map(|t| value(m, t));
        return vals.reduce(|a, b| a.join(b, most)).unwrap_or(Val::Unknown);
    }
    let mut out = String::new();
    for t in toks {
        match t.tok {
            Tok::Chr(_, Catcode::Begin) => out.push('{'),
            Tok::Chr(_, Catcode::End) => out.push('}'),
            Tok::Chr(c, _) => out.push(c),
            Tok::Cs(_) | Tok::Param(_) => return Val::Unknown,
        }
    }
    match out.trim() {
        "" => Val::Empty,
        t => Val::Text(t.to_string()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tag_ends_at_a_delimiter() {
        let tag = super::tag_of;
        assert_eq!(tag("/Span<</MCID 3>>BDC"), Some("Span"));
        assert_eq!(tag("/P <</MCID 0>> BDC"), Some("P"));
        assert_eq!(tag("/Artifact BMC"), Some("Artifact"));
        assert_eq!(tag("/OC/layer BDC"), Some("OC"));
        assert_eq!(tag("/Span<</MCID 3>>"), None);
        assert_eq!(tag("q BMC"), None);
        assert_eq!(tag("/ BMC"), None);
    }
}
