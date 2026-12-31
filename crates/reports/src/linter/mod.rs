//! Lint rules: each carries its documentation and implementation.

use crate::analysis::facts::Code;
pub mod apply;
pub mod assertions;
pub mod bibdb;
pub mod chktex;
pub mod cite;
pub mod clones;
pub mod correctness;
pub mod early;
pub mod files;
pub mod fix;
pub mod kept;
pub mod labels;
pub mod numbering;
pub mod repair;
pub mod shared;
pub mod suppress;
pub mod tagging;
pub mod texlive;
pub mod text;
pub mod verbatim;
pub mod xref;

use serde_json::json;

use crate::analysis::machine::Analysis;
use crate::engine::tex::{Span, Sym};
pub use crate::linter::kept::Kept;
pub use crate::linter::shared::Index;
use crate::queries::query::{Filter, Record};

#[derive(Clone, Copy)]
pub struct Rules {
    pub lists: &'static [&'static [Rule]],
}

static RULES: std::sync::OnceLock<Rules> = std::sync::OnceLock::new();

pub fn install(rules: Rules) {
    _ = RULES.set(rules);
}

fn given() -> Rules {
    *RULES.get().expect("no lint rules in this program: call `satex_rules::linter::install` first")
}

pub fn all() -> impl Iterator<Item = &'static Rule> {
    given().lists.iter().copied().flatten()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    Correctness,
    Security,
    Style,
    Performance,
    Precision,
}

impl Category {
    /// The first letter of its rules' numbers (`C012`). Security and style
    /// share an initial, so security takes `X`, and precision `A` (analysis).
    pub fn letter(self) -> char {
        match self {
            Category::Correctness => 'C',
            Category::Security => 'X',
            Category::Style => 'S',
            Category::Performance => 'P',
            Category::Precision => 'A',
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Category::Correctness => "correctness",
            Category::Security => "security",
            Category::Style => "style",
            Category::Performance => "performance",
            Category::Precision => "precision",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Severity {
    Error,
    Warning,
    Info,
    Hint,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
            Severity::Hint => "hint",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ref {
    pub source: Source,
    pub at: &'static str,
}

impl Ref {
    /// How a finding cites it: `chktex 8`, `tex.web § 1034`.
    pub fn cite(&self) -> String {
        match self.source.numbered() {
            _ if self.at.starts_with('§') => format!("{} {}", self.source.as_str(), self.at),
            _ if ["chapter ", "appendix ", "issue "].iter().any(|s| self.at.starts_with(s)) => {
                format!("{}, {}", self.source.as_str(), self.at)
            }
            true => format!("{} {}", self.source.as_str(), self.at),
            false => format!("{} § {}", self.source.as_str(), self.at),
        }
    }

    pub fn url(&self) -> String {
        if self.source == Source::TeXWeb
            && let Ok(section) = self.at.parse::<u32>()
            && let Some(line) = tex_web_section_line(section)
        {
            return format!("{}#L{line}", self.source.url());
        }
        self.source.url().to_string()
    }
}

/// tex.web's URL at the commit in `doc/src/tex-web-sha.txt`, written with `doc/src/tex-web-sections.tsv` by
/// `satex-doc --refresh-citations`. CI re-resolves both against upstream `trunk` (`--check-citations`) and fails on drift.
fn tex_web_base_url() -> &'static str {
    static URL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    URL.get_or_init(|| {
        let sha = include_str!(env!("SATEX_TEX_WEB_SHA")).trim();
        format!("https://github.com/TeX-Live/texlive-source/blob/{sha}/texk/web2c/tex.web")
    })
    .as_str()
}

/// The line `section` starts on in the pinned tex.web (`doc/src/tex-web-sections.tsv`), so `satex-doc` can
/// pin a `tex.web § N` citation in prose too.
pub fn tex_web_section_line(section: u32) -> Option<u32> {
    static SECTIONS: std::sync::OnceLock<crate::fixed::HashMap<u32, u32>> = std::sync::OnceLock::new();
    SECTIONS
        .get_or_init(|| {
            const TSV: &str = include_str!(env!("SATEX_TEX_WEB_SECTIONS"));
            TSV.lines()
                .filter_map(|line| {
                    let (n, l) = line.split_once('\t')?;
                    Some((n.parse().ok()?, l.parse().ok()?))
                })
                .collect()
        })
        .get(&section)
        .copied()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Chktex,
    Csquotes,
    TeXbook,
    TeXWeb,
    Source2e,
    Fntguide,
    Usrguide,
    Clsguide,
    Interface3,
    L2tabu,
    LatexNews,
    Companion,
    Siunitx,
    Microtype,
    Babel,
    Biblatex,
    Amsmath,
    Hyperref,
    Latexmk,
    Arara,
    Glossaries,
    Graphics,
    Bibtex,
    Lmodern,
    Pdftex,
    Luatex,
    Pdf,
    SiBrochure,
    TexLive,
    MikTeX,
    Xcolor,
    Cleveref,
    Booktabs,
    LatexLab,
    TaggingProject,
    PdfUa,
    Wcag,
}

impl Source {
    fn entry(self) -> (&'static str, &'static str) {
        match self {
            Source::Chktex => ("chktex", "https://www.nongnu.org/chktex/"),
            Source::Csquotes => ("csquotes", "https://ctan.org/pkg/csquotes"),
            Source::TeXbook => ("The TeXbook", "https://ctan.org/pkg/texbook"),
            Source::TeXWeb => ("tex.web", tex_web_base_url()),
            Source::Source2e => ("source2e", "https://ctan.org/pkg/source2e"),
            Source::Fntguide => ("fntguide", "https://ctan.org/pkg/fntguide"),
            Source::Usrguide => ("usrguide", "https://ctan.org/pkg/usrguide"),
            Source::Clsguide => ("clsguide", "https://ctan.org/pkg/clsguide"),
            Source::Interface3 => ("interface3", "https://ctan.org/pkg/l3kernel"),
            Source::LatexNews => ("LaTeX News", "https://www.latex-project.org/news/latex2e-news/"),
            Source::L2tabu => ("l2tabu", "https://ctan.org/pkg/l2tabu"),
            Source::Companion => ("The LaTeX Companion", "https://ctan.org/pkg/tlc3-examples"),
            Source::Siunitx => ("siunitx", "https://ctan.org/pkg/siunitx"),
            Source::Microtype => ("microtype", "https://ctan.org/pkg/microtype"),
            Source::Babel => ("babel", "https://ctan.org/pkg/babel"),
            Source::Biblatex => ("biblatex", "https://ctan.org/pkg/biblatex"),
            Source::Amsmath => ("amsmath", "https://ctan.org/pkg/amsmath"),
            Source::Hyperref => ("hyperref", "https://ctan.org/pkg/hyperref"),
            Source::Latexmk => ("latexmk", "https://ctan.org/pkg/latexmk"),
            Source::Arara => ("arara", "https://ctan.org/pkg/arara"),
            Source::Glossaries => ("glossaries", "https://ctan.org/pkg/glossaries"),
            Source::Graphics => ("graphics", "https://ctan.org/pkg/graphics"),
            Source::Bibtex => ("btxdoc", "https://ctan.org/pkg/bibtex"),
            Source::Lmodern => ("lmodern", "https://ctan.org/pkg/lm"),
            Source::Pdftex => ("pdftex", "https://ctan.org/pkg/pdftex"),
            Source::Luatex => ("luatex", "https://ctan.org/pkg/luatex"),
            Source::Pdf => {
                ("PDF 32000", "https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/PDF32000_2008.pdf")
            }
            Source::SiBrochure => ("SI brochure", "https://www.bipm.org/en/publications/si-brochure"),
            Source::TexLive => ("TeX Live manual", "https://tug.org/texlive/doc.html"),
            Source::MikTeX => ("MiKTeX manual", "https://docs.miktex.org/manual/"),
            Source::Xcolor => ("xcolor", "https://ctan.org/pkg/xcolor"),
            Source::Cleveref => ("cleveref", "https://ctan.org/pkg/cleveref"),
            Source::Booktabs => ("booktabs", "https://ctan.org/pkg/booktabs"),
            Source::LatexLab => ("latex-lab", "https://ctan.org/pkg/latex-lab"),
            Source::TaggingProject => ("LaTeX tagging project", "https://latex3.github.io/tagging-project/"),
            Source::PdfUa => ("Matterhorn Protocol", "https://pdfa.org/resource/the-matterhorn-protocol/"),
            Source::Wcag => ("WCAG 2.2", "https://www.w3.org/TR/WCAG22/"),
        }
    }

    pub fn as_str(self) -> &'static str {
        self.entry().0
    }

    pub fn numbered(self) -> bool {
        self == Source::Chktex
    }

    pub fn url(self) -> &'static str {
        self.entry().1
    }
}

pub struct Rule {
    pub code: Code,
    pub since: &'static str,
    pub category: Category,
    pub severity: Severity,
    pub summary: &'static str,
    pub explanation: &'static str,
    pub references: &'static [Ref],
    pub fixes: &'static [fix::Applicability],
    pub engines: &'static [crate::project::config::Engine],
    pub run: fn(&mut Report),
}

impl Rule {
    pub fn number(&self) -> &'static str {
        number(self.code.as_str()).unwrap_or_default()
    }
}

fn numbers() -> &'static [(&'static str, &'static str)] {
    static LIST: std::sync::OnceLock<Vec<(&str, &str)>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        include_str!("../data/lint-numbers.txt")
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_whitespace().next().zip(line.split_whitespace().nth(1)))
            .collect()
    })
}

pub fn number(code: &str) -> Option<&'static str> {
    numbers().iter().find(|(_, c)| *c == code).map(|(n, _)| *n)
}

pub fn label(code: &str) -> String {
    number(code).map_or_else(|| code.to_string(), |n| format!("{n} {code}"))
}

pub fn url(code: &str) -> String {
    format!("{}wiki/lints.html#{code}", env!("CARGO_PKG_HOMEPAGE"))
}

const POSSIBLE: &str = "possible";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub line: u32,
    pub col: u32,
    pub note: Option<String>,
}

impl Place {
    pub fn new(path: &str, line: u32, col: u32) -> Place {
        Place { path: path.to_string(), line, col, note: None }
    }

    pub fn noted(mut self, note: &str) -> Place {
        self.note = Some(note.to_string());
        self
    }

    fn record(&self) -> Record {
        let mut record = Record::new();
        let file = std::path::Path::new(&self.path).file_name().and_then(|n| n.to_str()).unwrap_or(&self.path);
        record.insert("file".into(), json!(file));
        record.insert("path".into(), json!(self.path));
        record.insert("line".into(), json!(self.line));
        record.insert("col".into(), json!(self.col));
        if let Some(note) = &self.note {
            record.insert("note".into(), json!(note));
        }
        record
    }
}

struct Spot<'a> {
    record: Record,
    origin: &'static str,
    group: Option<String>,
    unsure: Option<&'a shared::Unsure>,
    related: Vec<Record>,
}

pub struct Report<'a> {
    pub analysis: &'a Analysis,
    sources: &'a fix::Sources,
    text: &'a text::View<'a>,
    index: &'a Index<'a>,
    pub rule: &'static Rule,
    reference: String,
    document: bool,
    related: Vec<Record>,
    absent: Option<&'static str>,
    pub out: Vec<Record>,
}

impl<'a> Report<'a> {
    pub fn new(
        analysis: &'a Analysis,
        (sources, text, index): (&'a fix::Sources, &'a text::View<'a>, &'a Index<'a>),
        rule: &'static Rule,
        document: bool,
    ) -> Self {
        let (reference, related, out) = (cites(rule), Vec::new(), Vec::new());
        Report { analysis, sources, text, index, rule, reference, document, related, absent: None, out }
    }

    pub fn analysis(&self) -> &'a Analysis {
        self.analysis
    }

    pub fn editor(&self) -> bool {
        self.document
    }

    pub fn wanted(&self, span: Span) -> bool {
        !self.document || self.index.own(span.file)
    }

    pub fn add(&mut self, span: Span, name: &str, message: String, fix: Option<String>) {
        self.add_as(self.rule.severity, span, name, message, fix);
    }

    /// A bug in the rule costs only its later findings, and unchecked parts are reported as gaps.
    pub fn check(&mut self) {
        let (bug, gaps) =
            crate::analysis::probe::collecting(|| crate::util::guard::caught(|| (self.rule.run)(self)).err());
        if bug.is_some() {
            crate::util::seen::note(crate::util::seen::OPEN);
        }
        let code = self.rule.code;
        let mut said =
            bug.map(|bug| (Severity::Error, None, bug.message(&format!("in rule `{code}`")))).into_iter().collect();
        said_unchecked(&mut said, &format!("rule `{code}`"), gaps);
        self.add_gaps(said);
    }

    fn add_gaps(&mut self, said: Vec<(Severity, Option<Span>, String)>) {
        if said.is_empty() {
            return;
        }
        let gap = explanation(Code::UnreadDocument.as_str()).expect("the gap rule");
        let own = (std::mem::replace(&mut self.rule, gap), std::mem::replace(&mut self.reference, cites(gap)));
        let start = Span { file: self.analysis.main_file, line: 1, col: 1 };
        for (severity, at, message) in said {
            self.add_as(severity, at.unwrap_or(start), Code::UnreadDocument.as_str(), message, None);
        }
        (self.rule, self.reference) = own;
    }

    pub fn add_reviewed(&mut self, span: Span, name: &str, mut draft: crate::plugins::augment::Draft) {
        if crate::plugins::augment::review(self.analysis, &mut draft) {
            self.add(span, name, draft.message, draft.fix);
        }
    }

    pub fn add_as(&mut self, severity: Severity, span: Span, name: &str, message: String, fix: Option<String>) {
        self.push(severity, (span, span), name, message, fix, None);
    }

    /// The finding's certainty is that of the fact at `fact`.
    pub fn add_lifted(
        &mut self,
        fact: Span,
        severity: Severity,
        span: Span,
        name: &str,
        message: String,
        fix: Option<String>,
    ) {
        self.push(severity, (span, fact), name, message, fix, None);
    }

    pub fn add_fix(&mut self, span: Span, name: &str, message: String, fix: fix::Fix) {
        self.add_fix_as(self.rule.severity, span, name, message, fix);
    }

    pub fn add_fix_as(&mut self, severity: Severity, span: Span, name: &str, message: String, fix: fix::Fix) {
        let edits = (!fix.edits.is_empty()).then_some((fix.applicability, fix.edits));
        self.push(severity, (span, span), name, message, Some(fix.description), edits);
    }

    pub fn add_fixes(&mut self, span: Span, name: &str, message: String, fixes: Vec<fix::Fix>) {
        self.add_fixes_as(self.rule.severity, span, name, message, fixes);
    }

    pub fn add_fixes_as(&mut self, severity: Severity, span: Span, name: &str, message: String, fixes: Vec<fix::Fix>) {
        let mut fixes = fixes.into_iter();
        let Some(first) = fixes.next() else { return self.add_as(severity, span, name, message, None) };
        let before = self.out.len();
        self.add_fix_as(severity, span, name, message, first);
        let editable = |f: &fix::Fix| f.edits.iter().all(|e| self.sources.editable(self.analysis, &e.path));
        let others: Vec<serde_json::Value> = fixes
            .filter(|f| !f.edits.is_empty() && editable(f))
            .map(|f| json!({ "fix": f.description, "applicability": f.applicability.as_str(), "edits": self.parted(f.edits).iter().map(fix::Edit::to_json).collect::<Vec<_>>() }))
            .collect();
        if let Some(record) = self.out.get_mut(before).filter(|_| !others.is_empty()) {
            record.insert("alternatives".into(), others.into());
        }
    }

    pub fn add_fix_related(&mut self, span: Span, name: &str, message: String, fix: fix::Fix, related: &[Span]) {
        self.about(related.iter().map(|s| self.at(*s)).collect());
        self.add_fix(span, name, message, fix);
    }

    pub fn about(&mut self, places: Vec<Place>) {
        self.related = places.iter().map(Place::record).collect();
    }

    pub fn at(&self, span: Span) -> Place {
        let file = self.analysis.file_name(span.file).to_string();
        Place { path: file, line: span.line, col: span.col, note: None }
    }

    pub fn rewrite(&mut self, rewrite: text::Rewrite) {
        let view = self.text();
        let Some(span) = view.span(rewrite.range.start) else { return };
        let edits = rewrite.want.as_ref().and_then(|want| text::replace(&self.edits(), view, rewrite.range, want));
        let description = rewrite.fix.unwrap_or_else(|| format!("write `{}`", rewrite.want.unwrap_or_default()));
        let fix = fix::Fix::new(description, rewrite.applicability, edits);
        match rewrite.severity {
            Some(severity) => self.add_fix_as(severity, span, &rewrite.name, rewrite.message, fix),
            None => self.add_fix(span, &rewrite.name, rewrite.message, fix),
        }
    }

    pub fn text(&self) -> &'a text::View<'a> {
        self.sources.hang(&self.text.basis);
        self.text
    }

    pub fn index(&self) -> &'a Index<'a> {
        self.index
    }

    pub fn bib(&self) -> &'a bibdb::Bib {
        self.index.bib.get_or_init(self.sources, || bibdb::Bib::of(self.analysis, self.sources))
    }

    pub fn edits(&self) -> fix::Edits<'a> {
        fix::Edits { analysis: self.analysis, sources: self.sources }
    }

    fn stamp(&self, record: &mut Record, severity: Severity, name: &str) {
        record.insert("code".into(), json!(self.rule.code));
        record.insert("number".into(), json!(self.rule.number()));
        record.insert("category".into(), json!(self.rule.category.as_str()));
        record.insert("severity".into(), json!(severity.as_str()));
        record.insert("name".into(), json!(name));
        record.insert("reference".into(), json!(self.reference));
    }

    fn push(
        &mut self,
        severity: Severity,
        (span, fact): (Span, Span),
        name: &str,
        message: String,
        fix: Option<String>,
        edits: Option<(fix::Applicability, Vec<fix::Edit>)>,
    ) {
        let related = std::mem::take(&mut self.related);
        if !self.wanted(span) {
            return;
        }
        // An error is only possible behind a gap or in an arm nothing decides. Whatever else a correctness rule says
        // of such an arm is about a run that may not happen.
        let claims = self.rule.category == Category::Correctness;
        let unsure = (self.index.unsure(fact)).filter(|u| {
            severity == Severity::Error
                || claims && severity == Severity::Warning && matches!(u, shared::Unsure::Undecided)
        });
        let record = crate::queries::query::place(self.analysis, span);
        let (origin, group) = (self.index.origin(span.file), self.index.group(span));
        self.finish(Spot { record, origin, group, unsure, related }, severity, name, message, fix, edits);
    }

    /// The `.bib` field that text of the `.bbl` satex writes comes from.
    pub fn bib_field(&self, at: Span) -> Option<Place> {
        let path = self.analysis.file_path(at.file).filter(|p| p.extension().is_some_and(|e| e == "bbl"))?;
        let made = self.index.made_bbl.get_or_init(self.sources, || self.bib().made(self.analysis));
        let (own, fields) = made.as_ref()?;
        // multibib and `\input` read others: their lines are not this one's
        if std::path::absolute(own).ok() != std::path::absolute(path).ok() {
            return None;
        }
        let line = self.analysis.shown_line(at.file, at.line);
        fields[..fields.partition_point(|(from, _)| *from <= line)].last()?.1.clone()
    }

    pub fn add_at(
        &mut self,
        severity: Severity,
        at: &Place,
        related: &[Place],
        name: &str,
        message: String,
        fix: Option<fix::Fix>,
    ) {
        // a database the document names is the author's outside a TeX tree, whether or not a fix may change it
        let a = self.analysis;
        let own = |p: &Place| {
            self.sources.editable(a, &p.path)
                || match a.files.iter().position(|f| f.path == p.path) {
                    Some(f) => a.project_file(f as _),
                    None => !a.in_tex_tree(std::path::Path::new(&p.path)),
                }
        };
        let origin = if own(at) || related.iter().any(own) { "document" } else { "library" };
        self.related.clear();
        if self.document && origin != "document" {
            return;
        }
        let related = related.iter().map(Place::record).collect();
        let spot = Spot { record: at.record(), origin, group: None, unsure: None, related };
        let (fix, edits) = fix.map_or((None, None), |fix| {
            (Some(fix.description), (!fix.edits.is_empty()).then_some((fix.applicability, fix.edits)))
        });
        self.finish(spot, severity, name, message, fix, edits);
    }

    fn parted(&self, edits: Vec<fix::Edit>) -> Vec<fix::Edit> {
        let lone = edits.len() == 1;
        let text = |e: &fix::Edit| self.sources.get(&e.path);
        let held = |e: fix::Edit| {
            let Some(t) = text(&e) else { return e };
            let e = fix::parted(&t, e, lone);
            fix::Edit { was: t.slice(e.start, e.end).map(str::to_string), ..e }
        };
        edits.into_iter().map(held).collect()
    }

    fn finish(
        &mut self,
        spot: Spot<'a>,
        severity: Severity,
        name: &str,
        message: String,
        fix: Option<String>,
        edits: Option<(fix::Applicability, Vec<fix::Edit>)>,
    ) {
        let Spot { mut record, origin, group, unsure, related } = spot;
        let (name, message) = (&*crate::linter::shared::readable(name), crate::linter::shared::readable(&message));
        let fix = fix.map(|f| crate::linter::shared::readable(&f));
        let held = self.absent.and_then(|later| self.unread(later));
        if held.is_some() && !self.analysis.stopped.is_empty() {
            return;
        }
        let held = held.or_else(|| unsure.filter(|cause| self.echoes(cause)).map(shared::Unsure::note));
        let unsure = unsure.filter(|_| held.is_none());
        let (severity, message) = match (&held, unsure) {
            (Some(note), _) => (Severity::Info, format!("{message}{note}")),
            (None, Some(unsure)) => {
                let kept = if severity == Severity::Error { unsure.severity() } else { severity };
                (kept, format!("{message}{}", unsure.note()))
            }
            (None, None) => (severity, message),
        };
        let (fix, edits) = if held.is_some() { (None, None) } else { (fix, edits) };
        if unsure.is_some() {
            record.insert(POSSIBLE.into(), json!(true));
        }
        self.stamp(&mut record, severity, name);
        if held.is_some() {
            record.insert("category".into(), json!(Category::Precision.as_str()));
        }
        record.insert("origin".into(), json!(origin));
        record.insert("message".into(), json!(message));
        if let Some(group) = group {
            record.insert("group".into(), json!(group));
        }
        if !related.is_empty() {
            record.insert("related".into(), related.into_iter().map(serde_json::Value::Object).collect());
        }
        // A fix only edits files satex may change.
        let edits = edits.filter(|(_, edits)| {
            !edits.is_empty() && edits.iter().all(|e| self.sources.editable(self.analysis, &e.path))
        });
        let advice = edits.is_some() || matches!(origin, "document" | "build");
        record.insert("fix".into(), json!(fix.filter(|_| advice)));
        if let Some((applicability, edits)) = edits {
            let edits = self.parted(edits);
            // A doubted finding makes its fix weaker, never better.
            crate::invariant!(
                self.rule.fixes.iter().any(|&best| best <= applicability),
                "{} emits an undeclared {} fix",
                self.rule.code,
                applicability.as_str()
            );
            // A possible finding holds on some runs only: its fix is right
            // there alone, so `--fix` never applies it unasked.
            let applicability = match unsure {
                Some(_) => fix::Applicability::Unsafe,
                None => applicability,
            };
            record.insert("applicability".into(), json!(applicability.as_str()));
            record.insert("edits".into(), edits.iter().map(fix::Edit::to_json).collect());
        }
        self.out.push(record);
    }

    pub fn place(&self, span: Span) -> String {
        format!("{}:{}:{}", self.analysis.short_name(span.file), span.line, span.col)
    }

    fn command_of(&self, span: Span) -> Span {
        let edits = self.edits();
        let opens = edits.text(span.file).is_some_and(|(_, text)| {
            let line = text.columns(span.line);
            let at = |back: usize| (span.col as usize).checked_sub(back).and_then(|k| line.get(k).copied());
            at(2) == Some('{') && at(1) != Some('\\')
        });
        opens.then(|| edits.command_of(span)).flatten().unwrap_or(span)
    }

    pub fn site(&self, o: &crate::analysis::facts::Occurrence) -> (Span, Option<String>) {
        if let Some(at) = self.index().stored(o) {
            return (at, None);
        }
        let Some((sym, at)) = self.index().call(o) else { return (self.command_of(o.span), None) };
        let name = self.cs(sym);
        let defs = &self.analysis.facts.defs;
        let def = defs.iter().find(|d| d.name == sym && self.index().own(d.span.file));
        let note = match def {
            Some(d) => format!(" (via `{name}`, defined at {})", self.place(d.span)),
            None => format!(" (via `{name}`)"),
        };
        (at, Some(note))
    }

    fn echoes(&self, cause: &shared::Unsure) -> bool {
        matches!(cause, shared::Unsure::After(crate::analysis::facts::Rest::Gap, _))
    }

    pub fn echo(&self, index: usize) -> bool {
        self.analysis.preamble_unknown().is_some()
            && shared::doubt(self.analysis, index).is_some_and(|cause| self.echoes(&cause))
    }

    pub fn add_doubted(&mut self, span: Span, name: &str, message: String, cause: &shared::Unsure) {
        if self.echoes(cause) {
            return self.add_imprecision(span, name, format!("{message}{}", cause.note()));
        }
        self.add_as(cause.severity(), span, name, format!("{message}{}", cause.note()), None);
    }

    pub fn add_imprecision(&mut self, span: Span, name: &str, message: String) {
        self.add_as(Severity::Info, span, name, message, None);
        if let Some(record) = self.out.last_mut() {
            record.insert("category".into(), json!(Category::Precision.as_str()));
        }
    }

    /// Past TeX's fatal stop there is none.
    pub fn add_held(&mut self, span: Span, name: &str, message: String, note: &str) {
        if self.analysis.stopped.is_empty() {
            self.add_imprecision(span, name, format!("{message}{note}"));
        }
    }

    pub fn absent(&mut self, later: &'static str) {
        self.absent = Some(later);
    }

    pub fn add_absent(&mut self, later: &'static str, span: Span, name: &str, message: String, fix: Option<String>) {
        let before = self.absent.replace(later);
        self.add(span, name, message, fix);
        self.absent = before;
    }

    /// What the run did not read, or left out by its own widening, may hold what a finding misses.
    pub fn unread(&self, later: &str) -> Option<String> {
        use crate::analysis::facts::Reach;
        let skipped = |d: &&crate::analysis::facts::Diagnostic| {
            let meaning = d.code.meaning();
            meaning.reach == Reach::Skipped && meaning.widens
        };
        let widened =
            || self.analysis.facts.diagnostics.iter().find(skipped).map(crate::analysis::machine::Gap::Skipped);
        self.gap_note(self.analysis.coverage().first().or_else(widened)?, later)
    }

    pub fn unended(&self, later: &str) -> Option<String> {
        let coverage = self.analysis.coverage();
        (!coverage.ended()).then(|| coverage.first().and_then(|gap| self.gap_note(gap, later))).flatten()
    }

    pub fn unloaded(&self, later: &str) -> Option<String> {
        self.unended(later).or_else(|| self.analysis.preamble_unknown().and_then(|_| self.unread(later)))
    }

    fn gap_note(&self, gap: crate::analysis::machine::Gap, later: &str) -> Option<String> {
        use crate::analysis::machine::Gap;
        Some(match gap {
            Gap::Fatal(at) => format!(" (TeX stops at {}: nothing after it is read)", self.place(at)),
            Gap::Skipped(d) if d.code == Code::PreambleUnknown => {
                format!(" (it may be {later} in the document that reads this file, which is unknown)")
            }
            Gap::Skipped(d) => format!(" (it may be {later} later: at {}, {})", self.place(d.span), d.message),
            Gap::IncludeOnly => format!(" (it may be {later} in a part `\\includeonly` leaves out: its `.aux` stays)"),
            Gap::Budget(hit) if hit?.key == crate::analysis::machine::PREFIX => {
                format!(" (it may be {later} later: the run goes on from {})", self.place(hit?.at))
            }
            Gap::Budget(hit) => {
                let hit = hit?;
                format!(
                    " (it may be {later} later: limits.{} = {} stopped the run at {})",
                    hit.key,
                    hit.shown(),
                    self.place(hit.at)
                )
            }
        })
    }

    pub fn add_at_end(&mut self, later: &str, span: Span, name: &str, message: String, fix: Option<String>) {
        match self.unended(later) {
            Some(note) => self.add_held(span, name, message, &note),
            None => self.add(span, name, message, fix),
        }
    }

    pub fn cs(&self, sym: Sym) -> String {
        self.analysis.interner.cs(sym)
    }

    pub fn add_in(&mut self, path: &std::path::Path, line: u32, name: &str, message: String, fix: Option<String>) {
        let short = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let mut record = serde_json::Map::new();
        record.insert("file".into(), json!(short));
        record.insert("path".into(), json!(path.display().to_string()));
        record.insert("line".into(), json!(line));
        record.insert("col".into(), json!(1));
        let spot = Spot { record, origin: "build", group: None, unsure: None, related: Vec::new() };
        self.finish(spot, self.rule.severity, name, message, fix, None);
    }
}

fn said_unchecked(
    said: &mut Vec<(Severity, Option<Span>, String)>,
    who: &str,
    gaps: Vec<crate::analysis::probe::Unchecked>,
) {
    let mut causes: Vec<(String, bool, Option<Span>, Vec<String>)> = Vec::new();
    for gap in gaps {
        match causes.iter_mut().find(|c| c.0 == gap.why) {
            Some(c) if c.3.contains(&gap.what) => {}
            Some(c) => c.3.push(gap.what),
            None => causes.push((gap.why, gap.cut, gap.at, vec![gap.what])),
        }
    }
    for (why, cut, at, what) in causes {
        const SHOWN: usize = 3;
        let more = match what.len() {
            n if n > SHOWN => format!(" and {} more", n - SHOWN),
            _ => String::new(),
        };
        let shown = what.iter().take(SHOWN).cloned().collect::<Vec<_>>().join(", ");
        let severity = if cut { Severity::Warning } else { Severity::Info };
        said.push((severity, at, format!("{who} did not check {shown}{more}: {why}")));
    }
}

fn lint_asked(analysis: &Analysis, filter: &Filter) -> Vec<Record> {
    let Some(rules) = deciding(filter) else { return lint_all(analysis) };
    if let Some(found) = keeping(analysis, "", || None) {
        return found;
    }
    let of = format!(" by {}", rules.iter().map(|c| c.as_str()).collect::<Vec<_>>().join(" "));
    let run = || {
        let mut left = Kept::of(analysis);
        let run = || lint_kept(analysis, false, (|rule: &Rule| rules.contains(&rule.code), false), None, &mut left);
        let records = crate::analysis::probe::within_run(analysis.started, run);
        (!left.beside_raised).then_some(records)
    };
    keeping(analysis, &of, run).unwrap_or_else(|| lint_all(analysis))
}

fn deciding(filter: &Filter) -> Option<std::collections::BTreeSet<Code>> {
    const CARRIED: [&str; 8] = ["code", "number", "category", "severity", "name", "origin", "message", "fix"];
    if filter.fields().iter().any(|f| !CARRIED.contains(f)) {
        return None;
    }
    let takes = |rule: &&Rule| {
        [rule.category, Category::Precision].iter().any(|category| {
            let mut known = Record::new();
            known.insert("code".into(), json!(rule.code));
            known.insert("number".into(), json!(rule.number()));
            known.insert("category".into(), json!(category.as_str()));
            filter.decided(&known) != Some(false)
        })
    };
    let mut codes: std::collections::BTreeSet<Code> = all().filter(takes).map(|r| r.code).collect();
    if codes.contains(&Code::UnreadDocument) || codes.contains(&Code::RaisedError) {
        return None;
    }
    codes.extend(codes.clone().iter().filter_map(|c| c.meaning().covered_by));
    codes.insert(Code::RaisedError);
    Some(codes)
}

/// Who switched a security finding off: `document` (comment) or `project` (satex.yaml). Such findings stay listed
/// with this field. What the user or a trusted folder switches off is gone.
pub use crate::queries::query::{SUPPRESSED, suppressed};
pub const SETTINGS: &str = "settings";

pub const OUTSIDE: &str = "outside";

fn is_security(record: &Record) -> bool {
    record.get("category").and_then(|v| v.as_str()) == Some(Category::Security.as_str())
}

fn standing(mut records: Vec<Record>) -> Vec<Record> {
    records.retain(|r| !suppressed(r));
    records
}

pub fn lint(analysis: &Analysis) -> Vec<Record> {
    standing(lint_all(analysis))
}

fn lint_all(analysis: &Analysis) -> Vec<Record> {
    let all = |_: &Rule| true;
    let lint = || lint_kept(analysis, false, (all, false), None, &mut Kept::of(analysis));
    let run = || Some(crate::analysis::probe::within_run(analysis.started, lint));
    keeping(analysis, "", run).unwrap_or_default()
}

/// The findings `lint` gives, cached next to the run while the files it read are unchanged. Cut lints are not
/// cached.
fn keeping(analysis: &Analysis, of: &str, lint: impl FnOnce() -> Option<Vec<Record>>) -> Option<Vec<Record>> {
    use crate::caches::document::Kept;
    let Some(stored) = analysis.stored else { return lint().map(|records| served(analysis, records)) };
    let users = analysis.settings.user.as_ref().map(|u| (&u.lint_off, &u.project.frozen, &u.lints.links.commands));
    let key = format!("lint of {stored:016x}{of}{}", users.map_or_else(String::new, |u| format!(" but {u:?}")));
    let kept = match Kept::find::<String>(&key, &analysis.settings, None) {
        Ok((json, _)) => match serde_json::from_str(&json) {
            Ok(records) => {
                if analysis.settings.verbose >= 1 {
                    crate::util::progress::note!("satex: findings kept from the last lint of this run");
                }
                return Some(served(analysis, records));
            }
            Err(_) => None,
        },
        Err(kept) => kept,
    };
    crate::analysis::probe::clocked();
    let records = lint()?;
    if let Some(kept) = kept.filter(|_| !crate::analysis::probe::clocked() && !crate::analysis::probe::unwanted())
        && let Ok(json) = serde_json::to_string(&records)
    {
        kept.keep(analysis, &json);
    }
    Some(served(analysis, records))
}

/// Removes edits to files another document reads. Done when findings are handed out, as the cache key does not cover
/// which documents read a file.
pub fn served(analysis: &Analysis, mut records: Vec<Record>) -> Vec<Record> {
    let sources = fix::Sources::default();
    let changeable = |edits: Option<&serde_json::Value>| {
        let list = edits.and_then(|v| v.as_array());
        list.is_none_or(|list| list.iter().filter_map(fix::Edit::from_json).all(|e| sources.changeable(analysis, &e)))
    };
    for record in &mut records {
        if !changeable(record.get("edits")) {
            ["edits", "applicability", "alternatives"].iter().for_each(|k| _ = record.remove(*k));
        }
        if let Some(serde_json::Value::Array(others)) = record.get_mut("alternatives") {
            others.retain(|f| changeable(f.get("edits")));
        }
    }
    files::withhold(analysis, &mut records);
    match records.iter().any(suppressed) && crate::project::trust::trusted(&analysis.settings, analysis.main_path()) {
        true => standing(records),
        false => records,
    }
}

pub fn lint_products(analysis: &Analysis, source: &str, filter: &Filter) -> Vec<Record> {
    let lint = |analysis: &Analysis| lint_asked(analysis, filter);
    let mut found = with_products(analysis, source, lint(analysis), lint);
    found.extend(kept_out(analysis));
    found
}

/// The record that says findings were dropped for where they lie: in library files outside every TeX tree, which
/// someone here may well have written.
pub fn left_outside(analysis: &Analysis, found: &[Record]) -> Option<Record> {
    let text = |r: &Record, key: &str| r.get(key).and_then(|v| v.as_str()).map(str::to_string);
    let dropped = |r: &&Record| {
        text(r, "origin").as_deref() == Some("library")
            && !suppressed(r)
            && text(r, "path").is_some_and(|p| !analysis.in_tex_tree(std::path::Path::new(&p)))
    };
    let n = found.iter().filter(dropped).count();
    if n == 0 {
        return None;
    }
    let main = analysis.main_path();
    let rule = explanation(Code::UnreadDocument.as_str())?;
    let record = json!({
        "code": rule.code, "number": rule.number(), "category": rule.category.as_str(), "severity": "info",
        "name": OUTSIDE, "reference": cites(rule), "origin": "build", SUPPRESSED: OUTSIDE,
        "file": main.file_name().unwrap_or_default().to_string_lossy(), "path": main.display().to_string(),
        "line": 1, "col": 1,
        "message": format!("{n} finding{} in library files not shown (--all)", if n == 1 { "" } else { "s" }),
    });
    record.as_object().cloned()
}

/// Judged by what the run met, not by what the settings file says.
fn kept_out(analysis: &Analysis) -> Option<Record> {
    use crate::analysis::facts::LoadStatus;
    use crate::engine::builtins::LoadKind;
    let (all, users) = (&analysis.settings, analysis.settings.users());
    let mut keys = std::collections::BTreeSet::new();
    for load in &analysis.facts.loads {
        let (key, theirs, user) = match (load.status, load.kind) {
            (LoadStatus::Skipped, _) => ("load.skip", true, !users.load.skip.contains(&load.name)),
            (LoadStatus::NotFollowed, LoadKind::Package | LoadKind::Inherited) => {
                ("load.packages", !all.load.packages, users.load.packages)
            }
            (LoadStatus::NotFollowed, LoadKind::Class) => ("load.classes", !all.load.classes, users.load.classes),
            (LoadStatus::NotFollowed, _) => ("load.inputs", !all.load.inputs, users.load.inputs),
            _ => continue,
        };
        if theirs && user {
            keys.insert(key.to_string());
        }
    }
    let users_stub = |message: &str| {
        let is = |name: &String| message.starts_with(&format!("\\{} ", crate::engine::tex::bare_name(name)));
        users.stubs.keys().any(is)
    };
    if analysis.facts.diagnostics.iter().any(|d| d.code == Code::Stubbed && !users_stub(&d.message)) {
        keys.insert("stubs".into());
    }
    let lower = |hit: &crate::analysis::machine::LimitHit| {
        users.limits.value(hit.key).is_some_and(|own| hit.value != own && (own == 0 || hit.value < own))
    };
    keys.extend(analysis.limits.iter().filter(|hit| lower(hit)).map(|hit| format!("limits.{}", hit.key)));
    let main = analysis.main_path();
    if keys.is_empty() || crate::project::trust::trusted(all, main) {
        return None;
    }
    let keys: Vec<String> = keys.into_iter().map(|key| format!("`{key}`")).collect();
    let path = all.source.as_deref().unwrap_or(main);
    let rule = explanation(Code::UnreadDocument.as_str())?;
    let record = json!({
        "code": rule.code, "number": rule.number(), "category": rule.category.as_str(), "severity": "info",
        "name": SETTINGS, "reference": cites(rule), "origin": "build", SUPPRESSED: SETTINGS,
        "file": path.file_name().unwrap_or_default().to_string_lossy(), "path": path.display().to_string(),
        "line": 1, "col": 1,
        "message": format!("the project sets {}, so satex left a part of the document out", keys.join(", ")),
    });
    record.as_object().cloned()
}

pub fn with_products(
    analysis: &Analysis,
    source: &str,
    mut found: Vec<Record>,
    lint: impl Fn(&Analysis) -> Vec<Record>,
) -> Vec<Record> {
    use crate::project::config::Profile;
    let main = analysis.main_path();
    let dtx = analysis.literate == Some(crate::project::literate::Literate::Dtx);
    if !dtx || !analysis.settings.load.product.is_empty() {
        return found;
    }
    let mut others = vec![];
    let mut loaded: Vec<String> = analysis.facts.loads.iter().map(|l| l.name.clone()).collect();
    for (name, product) in crate::analysis::machine::Machine::products(main, source, &analysis.settings) {
        let profile = Profile::of_name(Some(std::path::Path::new(&name)));
        if !matches!(profile, Some(Profile::Package | Profile::Class))
            && !crate::plugins::discovery::is_document(&product.text)
        {
            others.push(name);
            continue;
        }
        let mut cfg = analysis.settings.clone();
        if let Some(Err(e)) = profile.map(|profile| cfg.apply_profile(profile)) {
            crate::project::config::warn(format!("satex: {name} not linted: {e}"));
            continue;
        }
        cfg.load.product = name;
        let (run, records) = crate::engine::source::with(crate::engine::source::encoding(), || {
            let run = crate::analysis::machine::Machine::analyze(source, Some(main), &cfg);
            let records = lint(&run);
            (run, records)
        });
        for record in records {
            if !found.contains(&record) {
                found.push(record);
            }
        }
        loaded.extend(run.facts.loads.iter().map(|l| l.name.clone()));
    }
    let read = |name: &String| loaded.iter().any(|load| crate::project::literate::loads(load, name));
    others.retain(|name| !read(name));
    found.extend(unchecked_products(analysis, others));
    found
}

fn unchecked_products(analysis: &Analysis, names: Vec<String>) -> Vec<Record> {
    if names.is_empty() {
        return Vec::new();
    }
    let why = "no file made of the source reads them, and none is a package, class or document".to_string();
    let what = |name| crate::analysis::probe::Unchecked {
        at: None,
        what: format!("`{name}`"),
        why: why.clone(),
        cut: false,
        clock: false,
    };
    let mut said = Vec::new();
    said_unchecked(&mut said, "the lint", names.into_iter().map(what).collect());
    let sources = fix::Sources::default();
    let index = Index::of(analysis, &sources);
    let text = text::View::of(analysis, &sources);
    let gap = explanation(Code::UnreadDocument.as_str()).expect("the gap rule");
    let mut report = Report::new(analysis, (&sources, &text, &index), gap, false);
    report.add_gaps(said);
    report.out
}

pub use crate::analysis::facts::Needs;

impl Rule {
    pub fn needs(&self) -> Needs {
        self.code.meaning().needs
    }
}

pub fn settled(code: Code) -> bool {
    code.meaning().needs <= Needs::Names
}

pub fn lint_settled(analysis: &Analysis) -> Vec<Record> {
    let found = crate::analysis::probe::within_run(analysis.started, || {
        lint_run(analysis, true, |r| r.needs() <= Needs::Names)
    });
    served(analysis, found)
}

pub fn lint_document(analysis: &Analysis) -> Vec<Record> {
    lint_document_keeping(analysis, None).0
}

pub fn lint_document_keeping(analysis: &Analysis, prior: Option<(&Analysis, &Kept)>) -> (Vec<Record>, Kept) {
    let mut kept = Kept::noting(analysis);
    let lint = || lint_kept(analysis, true, (|_: &Rule| true, false), prior, &mut kept);
    let records = crate::analysis::probe::within_run(analysis.started, lint);
    (standing(served(analysis, records)), kept)
}

/// The files the rules read here are not the run's, so no checkpoint depends on them.
pub fn lint_prefix(prefix: &Analysis) -> Vec<Record> {
    let read = |r: &Record| {
        let path = r.get("path").and_then(|v| v.as_str()).unwrap_or_default();
        let line = r.get("line").and_then(|v| v.as_u64()).unwrap_or_default();
        prefix.read_line(std::path::Path::new(path), line as u32)
    };
    let lint = || match prefix.prefix_for_error() {
        true => served(
            prefix,
            crate::analysis::probe::within_run(prefix.started, || lint_run(prefix, true, |r| prefix_reads(prefix, r))),
        ),
        false => lint_document(prefix),
    };
    crate::project::overlay::aside(|| lint().into_iter().filter(read).collect())
}

pub fn prefix_reads(prefix: &Analysis, rule: &Rule) -> bool {
    rule.severity == Severity::Error || !prefix.prefix_for_error()
}

/// `performance` shares and precision notes may still change until the run ends.
pub fn decided(r: &Record) -> bool {
    let category = r.get("category").and_then(|v| v.as_str()).unwrap_or_default();
    ![Category::Precision.as_str(), Category::Performance.as_str()].contains(&category)
}

fn warn_unknown_off(off: &[String]) {
    let codes: Vec<String> = all().map(|r| r.code.to_string()).collect();
    for name in off.iter().filter(|n| !codes.contains(n) && !numbers().iter().any(|(num, c)| num == n || c == n)) {
        let hint = match crate::util::nearest::closest(name, &codes) {
            Some(near) => format!("did you mean `{near}`?"),
            None => "see `satex lint --rules`".into(),
        };
        crate::project::config::warn(format!("satex: warning: `lint_off` names no rule: `{name}`, {hint}"));
    }
}

/// A run that spent `limits.seconds` keeps a tenth for the rules.
fn rules_deadline(started: Option<std::time::Instant>, now: std::time::Instant, seconds: u64) -> std::time::Instant {
    let budget = std::time::Duration::from_secs(seconds);
    (started.unwrap_or(now) + budget).max(now + budget / 10)
}

pub(crate) fn lint_run(analysis: &Analysis, document: bool, wanted: impl Fn(&Rule) -> bool) -> Vec<Record> {
    standing(lint_kept(analysis, document, (wanted, false), None, &mut Kept::of(analysis)))
}

pub(crate) fn lint_facts(analysis: &Analysis, codes: &[Code]) -> Vec<Record> {
    let wanted = |r: &Rule| codes.contains(&r.code);
    let lint = || lint_kept(analysis, false, (wanted, true), None, &mut Kept::of(analysis));
    crate::analysis::probe::within_run(analysis.started, lint)
}

fn lint_kept(
    analysis: &Analysis,
    document: bool,
    (wanted, every): (impl Fn(&Rule) -> bool, bool),
    prior: Option<(&Analysis, &Kept)>,
    kept: &mut Kept,
) -> Vec<Record> {
    let mut out = Vec::new();
    let mut laps = crate::util::progress::Laps::new(analysis.settings.verbose >= 2, "lint");
    let sources = fix::Sources::default();
    sources.noting.set(kept.noting);
    crate::util::seen::noting(kept.noting);
    crate::util::progress::bar(crate::util::progress::Stage::Rules, 0.0, "the text as set", 0, &[], None);
    let text = text::View::of(analysis, &sources);
    laps.lap("text view");
    crate::util::progress::phase("what the run defined and used");
    let (apart, last) = prior.map_or_else(Default::default, |prior| kept::Last::of(analysis, prior, &sources));
    laps.lap("apart");
    let index = Index::after(analysis, &sources, last.as_ref());
    laps.lap("index");
    let mut raised: crate::fixed::HashSet<usize> = crate::fixed::HashSet::default();
    warn_unknown_off(&analysis.settings.lint_off);
    let unread = analysis.plugins.kernel.is_experimental();
    let off = |rule: &Rule, by: &crate::project::config::Config| {
        by.lint_off.iter().any(|c| *c == rule.code || c == rule.number())
    };
    let user = analysis.settings.users();
    let hushed = |rule: &Rule| rule.category == Category::Security && off(rule, &analysis.settings) && !off(rule, user);
    let rules: Vec<&Rule> = all()
        .filter(|rule| !unread || rule.needs() <= Needs::Text)
        .filter(|rule| wanted(rule) && (every || hushed(rule) || !off(rule, &analysis.settings)))
        .collect();
    let seconds = analysis.settings.limits.seconds;
    let deadline = rules_deadline(analysis.started, std::time::Instant::now(), seconds);
    let mut skipped = Vec::new();
    for (i, &rule) in rules.iter().enumerate() {
        if seconds > 0 && std::time::Instant::now() > deadline {
            skipped.push(rule.code);
            continue;
        }
        let label = format!("lint {}", rule.code);
        let share = i as f64 / rules.len() as f64;
        crate::util::progress::bar(crate::util::progress::Stage::Rules, share, rule.code.as_str(), 0, &[], None);
        crate::util::progress::tell(crate::util::progress::Status {
            text: label,
            phase: "lint".into(),
            ..Default::default()
        });
        crate::util::progress::pause();
        let mut report = Report::new(analysis, (&sources, &text, &index), rule, document);
        let since = std::time::Instant::now();
        let stands = last.as_ref().and_then(|last| last.stands(rule.code.as_str()));
        let basis = match stands {
            Some((found, basis)) => {
                report.out = found.clone();
                kept.stood.push(rule.code.as_str());
                analysis.timings.rule(rule.code.as_str(), since.elapsed(), found.len());
                basis.clone()
            }
            None => {
                let made = sources.basis(|| report.check()).1;
                analysis.timings.rule(rule.code.as_str(), since.elapsed(), report.out.len());
                kept.ran.push((
                    rule.code.as_str(),
                    last.as_ref().map(|last| last.why(rule.code.as_str())).unwrap_or_default(),
                ));
                made
            }
        };
        let mut sites = crate::fixed::HashSet::default();
        let told = rule.code.meaning().told;
        report.out.retain(|r| match (r.get("path"), r.get("line").and_then(|v| v.as_u64())) {
            (Some(path), Some(line)) => {
                let message = r.get("message").filter(|_| told).cloned();
                sites.insert((path.clone(), line, r.get("col").and_then(|v| v.as_u64()), message))
            }
            _ => true,
        });
        if kept.noting && !crate::analysis::probe::unwanted() {
            kept.keep(rule.code.as_str(), &report.out, basis);
        }
        if rule.category == Category::Style {
            report.out.retain(|r| {
                !r.get("path").and_then(|v| v.as_str()).is_some_and(|path| {
                    analysis.settings.off_in_file(std::path::Path::new(path), rule.code.as_str(), rule.number())
                })
            });
        }
        if hushed(rule) {
            report.out.iter_mut().for_each(|r| _ = r.insert(SUPPRESSED.into(), json!("project")));
        }
        let start = out.len();
        out.append(&mut report.out);
        if rule.code == Code::RaisedError {
            raised.extend(start..out.len());
        }
    }
    crate::util::progress::clear();
    laps.lap("rules");
    if analysis.settings.verbose >= 2 {
        let slow: Vec<String> = (analysis.timings.rules().iter().take(5))
            .map(|(code, t, _)| format!("{code} {:.2}s", t.as_secs_f64()))
            .collect();
        crate::util::progress::note!("satex: slowest rules: {}", slow.join(", "));
        crate::util::progress::note!("satex: apart from the last run linted: {apart}");
        if last.is_some() {
            let why = kept.ran.iter().map(|(rule, why)| format!("{rule} ({why})"));
            crate::util::progress::note!("satex: rules run again: {}", why.collect::<Vec<_>>().join(", "));
        }
    }
    kept.apart = apart;
    if kept.noting && !crate::analysis::probe::unwanted() {
        kept.share(index.derived.take(), last.as_ref());
    }
    crate::project::overlay::logged_again(&sources.disk.take());
    crate::util::seen::noting(false);
    for (by, of) in Code::ALL.iter().filter_map(|&of| Some((of.meaning().covered_by?, of))) {
        let at = |r: &Record| (r.get("path").cloned(), r.get("line").cloned());
        let code = |r: &Record| r.get("code").and_then(|c| c.as_str()).map(str::to_string);
        let covered: crate::fixed::HashSet<_> = (out.iter().filter(|r| code(r).as_deref() == Some(by.as_str())))
            .flat_map(|r| r.get("related").and_then(|v| v.as_array()).cloned().unwrap_or_default())
            .filter_map(|p| p.as_object().map(|p| (p.get("path").cloned(), p.get("line").cloned())))
            .collect();
        if !covered.is_empty() {
            out.retain(|r| code(r).as_deref() != Some(of.as_str()) || !covered.contains(&at(r)));
        }
    }
    if !skipped.is_empty() {
        let gap = explanation(Code::UnreadDocument.as_str()).expect("the gap rule");
        let mut report = Report::new(analysis, (&sources, &text, &index), gap, document);
        let why = format!("limits.seconds = {seconds} stopped the lint before they ran");
        let ((), gaps) = crate::analysis::probe::collecting(|| {
            for code in skipped {
                let what = format!("rule `{code}`");
                let gap =
                    crate::analysis::probe::Unchecked { at: None, what, why: why.clone(), cut: true, clock: true };
                crate::analysis::probe::unchecked(gap);
            }
        });
        let mut said = Vec::new();
        said_unchecked(&mut said, "the lint", gaps);
        report.add_gaps(said);
        out.append(&mut report.out);
    }
    // A warning or style note never hides TeX's error, and one finding hides at most one raised error, never a surer
    // one.
    if !raised.is_empty() {
        fn place(r: &Record) -> (Option<&str>, Option<u64>, Option<u64>) {
            (
                r.get("path").and_then(|v| v.as_str()),
                r.get("line").and_then(|v| v.as_u64()),
                r.get("col").and_then(|v| v.as_u64()),
            )
        }
        let rank = |r: &Record| match r.get("severity").and_then(|v| v.as_str()) {
            Some("error") => 2,
            Some("warning") => 1,
            _ => 0,
        };
        let text = |r: &Record| {
            let m = r.get("message").and_then(|v| v.as_str()).unwrap_or_default();
            m.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches('.').to_string()
        };
        let line = |r: &Record| r.get("line").and_then(|v| v.as_u64());
        let written = |r: &Record| r.get("related").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let origins = raised.iter().flat_map(|i| written(&out[*i]));
        let origins: Vec<_> = origins.filter_map(|p| Some(p.as_object()?.get("line")?.as_u64())).collect();
        let lines: crate::fixed::HashSet<_> = raised.iter().map(|i| line(&out[*i])).chain(origins).collect();
        let mut order: Vec<usize> = raised.iter().copied().collect();
        order.sort_unstable();
        let mut keep = vec![true; out.len()];
        // `letter-outside-encoding` reports LaTeX's own errors at each place it lists.
        let spot = |p: &dyn Fn(&str) -> Option<serde_json::Value>| Some((p("path")?, p("line")?, p("col")?));
        let claimed: Vec<_> = (out.iter())
            .filter(|r| r.get("code").and_then(|c| c.as_str()) == Some(Code::LetterOutsideEncoding.as_str()))
            .flat_map(|r| {
                let others = r.get("related").and_then(|v| v.as_array()).into_iter().flatten();
                let others = others.filter_map(|p| spot(&|k| p.get(k).cloned()));
                spot(&|k| r.get(k).cloned()).into_iter().chain(others)
            })
            .collect();
        for &j in &order {
            let said = text(&out[j]);
            if (said.contains("unavailable in encoding") || said.contains("not set up for use with LaTeX"))
                && spot(&|k| out[j].get(k).cloned()).is_some_and(|at| claimed.contains(&at))
            {
                keep[j] = false;
            }
        }
        let mut lift = Vec::new();
        // Findings naming their error go first, so rule order cannot leave an error twice.
        let mut matched = vec![false; out.len()];
        for sure in [true, false] {
            for (i, record) in out.iter().enumerate() {
                let severity = record.get("severity").and_then(|v| v.as_str());
                let correctness = record.get("category").and_then(|v| v.as_str()) == Some("correctness")
                    && severity != Some("warning")
                    || severity == Some("error");
                let correctness = correctness || record.contains_key(POSSIBLE);
                if !correctness || matched[i] || raised.contains(&i) || !lines.contains(&line(record)) {
                    continue;
                }
                kept.beside_raised = true;
                let (at, said) = (place(record), text(record));
                let open = |j: &usize| keep[*j] && place(&out[*j]) == at;
                let weaker = |j: &usize| rank(&out[*j]) <= rank(record);
                let name = record.get("name").and_then(|v| v.as_str()).filter(|n| !n.is_empty());
                let word = |w: &str, n: &str| {
                    let quoted = w.starts_with(['`', '\'']) && w.trim_matches(['`', '\'', '.', ',']) == n;
                    quoted || n.starts_with('\\') && w == n
                };
                let names = |j: &usize| name.is_some_and(|n| text(&out[*j]).split_whitespace().any(|w| word(w, n)));
                let from = |j: &usize| {
                    let here = |p: &serde_json::Value| {
                        p.get("path").and_then(|v| v.as_str()) == at.0 && p.get("line").and_then(|v| v.as_u64()) == at.1
                    };
                    open(j) || keep[*j] && written(&out[*j]).iter().any(here)
                };
                let quoted = order.iter().copied().filter(open).find(|j| said.contains(text(&out[*j]).as_str()));
                let found = match sure {
                    true => quoted.or_else(|| order.iter().copied().filter(from).find(names).filter(weaker)),
                    false
                        if record.get("code").and_then(|v| v.as_str())
                            == Some(Code::UndefinedControlSequence.as_str()) =>
                    {
                        None
                    }
                    false => {
                        let mut there = order.iter().copied().filter(open);
                        there.next().filter(|_| there.next().is_none()).filter(weaker)
                    }
                };
                let Some(j) = found else { continue };
                let severity = out[j].get("severity").filter(|_| !weaker(&j)).cloned();
                let related = out[j].get("related").filter(|_| !record.contains_key("related")).cloned();
                lift.push((i, [("severity", severity), ("related", related)]));
                keep[j] = false;
                matched[i] = true;
            }
        }
        for (i, fields) in lift {
            for (field, value) in fields {
                value.into_iter().for_each(|v| _ = out[i].insert(field.into(), v));
            }
        }
        let mut at = 0;
        out.retain(|_| {
            at += 1;
            keep[at - 1]
        });
    }
    out.iter_mut().for_each(|r| _ = r.remove(POSSIBLE));
    // A security finding in a generated file is kept unless the document's own text has it, as a document can write
    // what it reads.
    let generated = |r: &Record| r.get("path").and_then(|v| v.as_str()).is_some_and(written_by_run);
    let fact = |r: &Record| (r.get("code").cloned(), r.get("name").cloned());
    let told: Vec<_> = out.iter().filter(|r| is_security(r) && !generated(r)).map(fact).collect();
    out.retain(|r| {
        r.get("severity").and_then(|v| v.as_str()) == Some("error")
            || !generated(r)
            || is_security(r) && !told.contains(&fact(r))
    });
    let main = analysis.main_path();
    let frozen = Frozen::new(&analysis.settings.project, &[crate::project::paths::dir_of(main)]);
    let [listed, users] = [&analysis.settings, user].map(|by| Frozen::new(&by.project, &[]));
    out.retain_mut(|r| {
        if r.get("path").and_then(|v| v.as_str()).is_none_or(|p| !frozen.holds(std::path::Path::new(p))) {
            return true;
        }
        ["edits", "applicability", "alternatives"].iter().for_each(|k| _ = r.remove(*k));
        if r.get("severity").and_then(|v| v.as_str()) == Some("error") {
            return true;
        }
        let by = |frozen: &Frozen| {
            r.get("path").and_then(|v| v.as_str()).is_some_and(|p| frozen.holds(std::path::Path::new(p)))
        };
        if !is_security(r) || by(&users) {
            return false;
        }
        if by(&listed) {
            r.insert(SUPPRESSED.into(), json!("project"));
        }
        true
    });
    if !analysis.stopped.is_empty() {
        out.retain(|r| match (r.get("path").and_then(|v| v.as_str()), r.get("line").and_then(|v| v.as_u64())) {
            (_, None | Some(0)) => false,
            (None, _) => true,
            (Some(p), Some(l)) => {
                analysis.stopped.iter().all(|s| analysis.file_name(s.file) != p || l <= u64::from(s.line))
            }
        });
    }
    if silent(analysis) {
        out.retain(|r| r.get("code").and_then(|v| v.as_str()) == Some(Code::UnreadDocument.as_str()));
    }
    laps.lap("sieve");
    let out = suppress::apply(analysis, out);
    laps.lap("suppress");
    out
}

pub fn silent(analysis: &Analysis) -> bool {
    analysis.exhausted && analysis.document_depth.is_none() && analysis.plugins.kernel == crate::plugins::Kernel::Latex
}

pub struct Frozen {
    globs: Vec<globset::GlobMatcher>,
    homes: Vec<std::path::PathBuf>,
}

impl Frozen {
    pub fn new(project: &crate::project::config::Project, homes: &[std::path::PathBuf]) -> Frozen {
        let globs =
            project.frozen.iter().filter_map(|g| globset::Glob::new(g).ok().map(|g| g.compile_matcher())).collect();
        let homes = homes
            .iter()
            .filter(|_| project.freeze_other_repositories)
            .filter_map(|home| repository(&home.canonicalize().unwrap_or_else(|_| home.clone())))
            .collect();
        Frozen { globs, homes }
    }

    pub fn holds(&self, path: &std::path::Path) -> bool {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let dir = crate::project::paths::dir_of(&path);
        let foreign =
            dir.canonicalize().ok().and_then(|dir| repository(&dir)).is_some_and(|r| !self.homes.contains(&r));
        (!self.homes.is_empty() && foreign) || self.globs.iter().any(|g| g.is_match(&path))
    }
}

pub fn repository(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    dir.ancestors().find(|d| crate::project::overlay::exists(&d.join(".git"))).map(|d| d.to_path_buf())
}

pub fn written_by_run(path: &str) -> bool {
    std::path::Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e,
            "aux" | "bbl" | "toc" | "lof" | "lot" | "out" | "nav" | "snm" | "vrb" | "ind" | "gls" | "glo" | "acr"
        )
    })
}

pub fn rules() -> Vec<Record> {
    let mut rules: Vec<&Rule> = all().collect();
    rules.sort_by_key(|rule| (rule.category as u8, rule.number()));
    rules
        .into_iter()
        .map(|rule| {
            let mut record = serde_json::Map::new();
            record.insert("number".into(), json!(rule.number()));
            record.insert("code".into(), json!(rule.code));
            record.insert("since".into(), json!(rule.since));
            record.insert("category".into(), json!(rule.category.as_str()));
            record.insert("severity".into(), json!(rule.severity.as_str()));
            record.insert("message".into(), json!(rule.summary));
            record.insert("reference".into(), json!(cites(rule)));
            record.insert("fixes".into(), json!(rule.fixes.iter().map(|a| a.as_str()).collect::<Vec<_>>()));
            record.insert("engines".into(), json!(rule.engines.iter().map(|e| e.as_str()).collect::<Vec<_>>()));
            record.insert("needs".into(), json!(rule.needs().as_str()));
            record
        })
        .collect()
}

pub fn cites(rule: &Rule) -> String {
    rule.references.iter().map(Ref::cite).collect::<Vec<_>>().join(", ")
}

pub fn style_candidates(records: &[Record], prompt: &crate::project::config::StylePrompt) -> Vec<Record> {
    if !prompt.enabled {
        return Vec::new();
    }
    let text = |r: &Record, key: &str| r.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let mut by_rule: std::collections::BTreeMap<String, (Vec<String>, Vec<serde_json::Value>)> = Default::default();
    let asked = |code: &str| code != Code::Clones && !prompt.keep.iter().any(|k| k == code);
    for r in records.iter().filter(|r| text(r, "origin") == "document") {
        if prompt.categories.contains(&text(r, "category")) && asked(&text(r, "code")) {
            let end = r
                .get("edits")
                .and_then(|e| e.get(0))
                .and_then(|e| e.get("end"))
                .filter(|e| e.get("line") == r.get("line"));
            let at = json!({ "path": r.get("path"), "line": r.get("line"), "col": r.get("col"), "end": end.and_then(|e| e.get("col")) });
            let entry = by_rule.entry(text(r, "code")).or_default();
            entry.0.push(text(r, "name"));
            entry.1.push(at);
        }
    }
    by_rule
        .into_iter()
        .filter(|(_, (names, _))| names.len() >= prompt.min_findings)
        .filter_map(|(code, (names, spots))| {
            let rule = explanation(&code)?;
            let mut files: Vec<(String, usize)> = Vec::new();
            for path in spots.iter().map(|s| s["path"].as_str().unwrap_or_default().to_string()) {
                match files.iter_mut().find(|(p, _)| *p == path) {
                    Some((_, n)) => *n += 1,
                    None => files.push((path, 1)),
                }
            }
            let mut examples: Vec<&serde_json::Value> = Vec::new();
            for s in &spots {
                if !examples.iter().any(|e| e["path"] == s["path"] && e["line"] == s["line"]) {
                    examples.push(s);
                }
            }
            let mut record = serde_json::Map::new();
            record.insert("number".into(), json!(rule.number()));
            record.insert("code".into(), json!(rule.code));
            record.insert("count".into(), json!(names.len()));
            record.insert("summary".into(), json!(rule.summary));
            record.insert("question".into(), json!(style_question(&label(rule.code.as_str()), &names)));
            record.insert("first".into(), spots[0].clone());
            record.insert("examples".into(), json!(examples));
            record.insert(
                "files".into(),
                json!(files.iter().map(|(path, count)| json!({ "path": path, "count": count })).collect::<Vec<_>>()),
            );
            Some(record)
        })
        .collect()
}

fn style_question(rule: &str, names: &[String]) -> String {
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for name in names.iter().filter(|n| n.starts_with('\\')) {
        *counts.entry(name).or_default() += 1;
    }
    let top = counts.into_iter().max_by_key(|(_, n)| *n).filter(|(_, n)| 2 * n > names.len());
    let uses = match top {
        Some((name, n)) => format!("Your project uses `{name}` {}.", crate::util::plural(n, "time")),
        None => format!("Your project has {} of `{rule}`.", crate::util::plural(names.len(), "finding")),
    };
    format!("{uses} Treat this as the project's style and turn off `{rule}`?")
}

/// A finding's rule in one line, for a hover.
pub fn rule_markdown(rule: &Rule) -> String {
    let shape = match rule.severity {
        Severity::Error => "◆",
        Severity::Warning => "▲",
        Severity::Info => "●",
        Severity::Hint => "✓",
    };
    format!("{shape} `{}` {} ([{}]({}))", rule.number(), rule.summary, rule.code, url(rule.code.as_str()))
}

pub fn explanation(code: &str) -> Option<&'static Rule> {
    all().find(|rule| code == rule.code || rule.number().eq_ignore_ascii_case(code))
}

#[cfg(test)]
mod deadline_tests {
    use super::rules_deadline;
    use std::time::{Duration, Instant};

    #[test]
    fn the_rules_share_the_runs_seconds() {
        let started = Instant::now();
        let after = |s| started + Duration::from_secs(s);
        assert_eq!(rules_deadline(Some(started), after(20), 60), after(60), "what is left of the limit");
        assert_eq!(rules_deadline(Some(started), after(60), 60), after(66), "a tenth once it is spent");
        assert_eq!(rules_deadline(None, after(5), 60), after(65), "a stored run has no clock of its own");
    }
}
