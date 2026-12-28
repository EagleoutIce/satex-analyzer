//! PDF tagging as the run set it up (`\DocumentMetadata`, pdfmanagement, tagpdf), read through the kernel's own
//! accessors in a sandbox at the run's end, not from a table of names.

use crate::analysis::facts::Load;
use crate::analysis::machine::{Analysis, Machine};
use crate::analysis::probe::State;
use crate::engine::tex::{Catcode, Meaning, Tok};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase", tag = "kind", content = "text")]
pub enum Val {
    Empty,
    Text(String),
    OneOf(Vec<Val>),
    Unknown,
}

impl Val {
    pub fn text(&self) -> Option<&str> {
        match self {
            Val::Text(t) => Some(t),
            _ => None,
        }
    }

    /// `None` where the run does not know: a rule never takes that for a no.
    pub fn is(&self, text: &str) -> Option<bool> {
        self.all(|v| v.text().unwrap_or_default() == text)
    }

    pub fn empty(&self) -> Option<bool> {
        self.all(|v| *v == Val::Empty)
    }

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

#[derive(Clone, Debug, serde::Serialize)]
pub struct Tagging {
    pub tagging: Val,
    pub running: Val,
    pub modules: Vec<String>,
    /// tex.web § 14.6
    pub marked: Vec<(String, usize)>,
    pub standards: Vec<String>,
    pub lang: Val,
    pub lang_set: Val,
    pub title: Val,
    pub pdfversion: Val,
    pub statuses: Vec<Status>,
}

impl Tagging {
    pub fn active(&self) -> Option<bool> {
        match self.running {
            Val::Empty => self.tagging.is("active"),
            _ => self.running.is("1"),
        }
    }
    pub fn ua(&self) -> Option<&str> {
        self.standards.iter().map(String::as_str).find(|s| s.starts_with("UA-"))
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Status {
    pub file: String,
    pub load: usize,
    pub code: Option<u8>,
}

impl Status {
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
    pub fn incompatible(&self) -> bool {
        matches!(self.code, Some(1 | 2))
    }
    pub fn flagged(&self) -> bool {
        self.code.is_some_and(|c| c < 4)
    }
}

const STATUS_FILE: &str = "latex-tagging-status.ltx";

pub fn of(analysis: &Analysis) -> Option<&Tagging> {
    analysis.tagging.get_or_init(|| read(analysis).map(Box::new)).as_deref()
}

const PROPERTIES: [&str; 6] = [
    "document/tagging",
    "document/pdfstandard",
    "document/pdfstandard-UA",
    "document/pdfstandard-X",
    "document/lang",
    "hyperref/pdftitle",
];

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
    exprs.push("\\ifcsname tag_if_active:TF\\endcsname\\csname tag_if_active:TF\\endcsname{1}{0}\\fi".into());
    let unset = |v: &[Val]| v[..RUNNING].iter().all(|v| *v == Val::Empty) && v[RUNNING].text() != Some("1");
    if unset(&evaluate(analysis, State::End, None, ASK_LANG, &exprs)?) {
        return None;
    }
    exprs.push("\\ifcsname pdf_version:\\endcsname\\csname pdf_version:\\endcsname\\fi".into());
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
    let fixed = |i: usize| match at(i) {
        Val::Unknown => before(i).unwrap_or(Val::Unknown),
        v => v,
    };
    let (tagging, running) = (fixed(0), before(RUNNING).unwrap_or_else(|| at(RUNNING)));
    if tagging == Val::Empty && running.text() != Some("1") {
        return None;
    }
    let (a, ua, x) = (fixed(1), fixed(2), fixed(3));
    let mut standards: Vec<String> = Vec::new();
    standards.extend(a.text().map(str::to_string));
    standards.extend(ua.text().and_then(|t| t.trim_start_matches('{').split('}').next()).map(|n| format!("UA-{n}")));
    standards.extend(x.text().map(|t| t.trim_start_matches("PDF/").to_uppercase()));
    let named = |v: Val| {
        v.map(|t| match t.strip_prefix('(').and_then(|t| t.strip_suffix(')')).unwrap_or(&t).trim() {
            "" => Val::Empty,
            t => Val::Text(t.to_string()),
        })
    };
    let lang_set = named(before(LANG).unwrap_or(Val::Unknown));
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

pub fn idle_phases(analysis: &Analysis, names: &[&str]) -> Vec<bool> {
    let ask = |n: &&str| format!("\\GetDocumentProperties{{document/testphase/{n}}}");
    let exprs: Vec<String> = names.iter().map(ask).collect();
    let said = either(analysis, None, &exprs);
    (0..names.len()).map(|i| said.get(i) == Some(&Val::Empty)).collect()
}

const RUNNING: usize = PROPERTIES.len();

fn lookups(loads: &[(usize, String)]) -> Vec<String> {
    let mut out: Vec<String> = loads.iter().map(|(_, f)| status(f)).collect();
    out.push(format!("\\ifcsname ver@{STATUS_FILE}\\endcsname1\\fi"));
    out
}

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

pub fn loaded(analysis: &Analysis) -> Vec<Status> {
    if let Some(t) = of(analysis) {
        return t.statuses.clone();
    }
    let loads = files(analysis);
    let exprs = lookups(&loads);
    let codes = either(analysis, Some(STATUS_FILE), &exprs);
    judge(loads, &codes).0
}

/// tex.web § 14.6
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

/// tex.web § 7.2
fn tag_of(literal: &str) -> Option<&str> {
    let text = literal.trim();
    let opened = text.strip_suffix("BDC").or_else(|| text.strip_suffix("BMC"))?;
    let end = |c: char| c.is_whitespace() || "()<>[]{}/%".contains(c);
    opened.strip_prefix('/')?.split(end).next().filter(|tag| !tag.is_empty())
}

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

fn status(file: &str) -> String {
    format!("\\ifcsname t@status@{file}\\endcsname\\number\\csname t@status@{file}\\endcsname\\fi")
}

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
    let read = load.status == crate::analysis::facts::LoadStatus::Read;
    load.kind.file(&load.name).filter(|_| read)
}

fn either(analysis: &Analysis, prelude: Option<&str>, exprs: &[String]) -> Vec<Val> {
    evaluate(analysis, State::Preamble, prelude, "", exprs)
        .or_else(|| evaluate(analysis, State::End, prelude, "", exprs))
        .unwrap_or_default()
}

fn evaluate(
    analysis: &Analysis,
    state: State,
    prelude: Option<&str>,
    setup: &str,
    exprs: &[String],
) -> Option<Vec<Val>> {
    let mut cfg = analysis.settings.clone();
    (cfg.load.packages, cfg.load.classes, cfg.load.format) = (false, false, false);
    (cfg.record_arguments, cfg.verbose, cfg.trace, cfg.timings) = (false, 0, false, false);
    (cfg.limits.steps, cfg.limits.replay_steps) = (cfg.limits.probe_steps, cfg.limits.probe_steps);
    let mut m = Machine::sandbox(&cfg, analysis, state)?;
    let prelude = prelude.and_then(|name| m.input_bytes(name)).flatten();
    if let Some(bytes) = prelude {
        m.run_line(&String::from_utf8_lossy(&bytes));
    }
    if !setup.is_empty() {
        m.run_line(setup);
    }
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

fn value(m: &Machine, toks: &[crate::engine::tex::Token]) -> Val {
    if let [one] = toks
        && m.one_of_members(*one).is_some()
    {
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
