//! Lint rules: each carries its documentation and implementation.

pub mod apply;
pub mod assertions;
pub mod bibdb;
pub mod bibliography;
pub mod build;
pub mod chktex;
pub mod cite;
pub mod clones;
pub mod colors;
pub mod correctness;
pub mod dashes;
pub mod early;
pub mod expl3;
pub mod files;
pub mod fix;
pub mod ignored;
pub mod italics;
pub mod kept;
pub mod labels;
pub mod languages;
pub mod layout;
pub mod links;
pub mod lists;
pub mod mathtext;
pub mod numbering;
pub mod packages;
pub mod pdf;
pub mod performance;
pub mod precision;
pub mod quotes;
pub mod repair;
pub(crate) mod shared;
pub mod sourcetext;
pub mod spacing;
pub mod spelled;
pub mod style;
pub mod suppress;
pub mod tables;
pub mod tagging;
pub mod texlive;
pub mod text;
pub mod typography;
pub mod units;
pub mod verbatim;
pub mod xref;

use serde_json::json;

use crate::analysis::machine::Analysis;
use crate::engine::tex::{Span, Sym};
pub use crate::linter::kept::Kept;
use crate::linter::shared::Index;
use crate::queries::query::{Filter, Record};

pub fn all() -> impl Iterator<Item = &'static Rule> {
    correctness::RULES
        .iter()
        .chain(expl3::RULES)
        .chain(bibliography::RULES)
        .chain(bibdb::RULES)
        .chain(links::RULES)
        .chain(pdf::RULES)
        .chain(packages::RULES)
        .chain(tagging::RULES)
        .chain(style::RULES)
        .chain(dashes::RULES)
        .chain(quotes::RULES)
        .chain(spacing::RULES)
        .chain(mathtext::RULES)
        .chain(numbering::RULES)
        .chain(labels::RULES)
        .chain(italics::RULES)
        .chain(sourcetext::RULES)
        .chain(typography::RULES)
        .chain(units::RULES)
        .chain(performance::RULES)
        .chain(precision::RULES)
        .chain(assertions::RULES)
        .chain(build::RULES)
        .chain(files::RULES)
        .chain(ignored::RULES)
        .chain(suppress::RULES)
        .chain(colors::RULES)
        .chain(languages::RULES)
        .chain(tables::RULES)
        .chain(layout::RULES)
        .chain(lists::RULES)
        .chain(xref::RULES)
        .chain(clones::RULES)
        .chain(spelled::RULES)
        .chain(texlive::RULES)
}

/// Lint family of a [`Rule`]. `satex lint --filter category=…` selects by it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    Correctness,
    /// What the document lets the build do to the machine around it: running
    /// programs, writing files, reading paths outside the project.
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

/// Severity a [`Rule`] gives its finding: error, warning or info. Not [`crate::analysis::facts::Severity`],
/// which is the analysis's own certainty.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Severity {
    Error,
    Warning,
    Info,
    /// A confirmation, not a problem (an assertion that holds): shown without underlining.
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

/// A published source a rule follows, so readers check the rule against it, not against satex.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ref {
    pub source: Source,
    /// Which part of it: a chktex warning number, a section, an appendix.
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

    /// URL pinned to the paragraph for [`Source::TeXWeb`] (`at` is a WEB module number). Otherwise the file's own URL.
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
        let sha = include_str!("../../doc/src/tex-web-sha.txt").trim();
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
            const TSV: &str = include_str!("../../doc/src/tex-web-sections.tsv");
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

/// The works satex's rules follow.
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
    /// ISO 32000-1, the PDF specification.
    Pdf,
    /// The BIPM's SI brochure, which siunitx follows.
    SiBrochure,
    TexLive,
    MikTeX,
    Xcolor,
    Cleveref,
    Booktabs,
    LatexLab,
    TaggingProject,
    /// ISO 14289, read through the PDF Association's Matterhorn Protocol checkpoints.
    PdfUa,
    /// The W3C's Web Content Accessibility Guidelines, by success criterion.
    Wcag,
}

impl Source {
    /// The name a citation gives the work, and where to read it.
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

    /// Whether `at` is a plain number rather than a section.
    pub fn numbered(self) -> bool {
        self == Source::Chktex
    }

    pub fn url(self) -> &'static str {
        self.entry().1
    }
}

/// One lint rule: code, [`Category`], [`Severity`], the `--explain` text, the works it follows, and the
/// function run against a [`Report`].
pub struct Rule {
    pub code: &'static str,
    /// The satex release that first had the rule, `0.2.0`.
    pub since: &'static str,
    pub category: Category,
    pub severity: Severity,
    pub summary: &'static str,
    pub explanation: &'static str,
    /// What the rule is derived from, for `--explain` and the coverage
    /// tables the documentation generates.
    pub references: &'static [Ref],
    /// The quick-fix kinds its findings can carry; empty when none.
    pub fixes: &'static [fix::Applicability],
    /// The engines whose primitives or output the rule is about, empty for every engine.
    pub engines: &'static [crate::project::config::Engine],
    pub run: fn(&mut Report),
}

impl Rule {
    /// The rule's stable number, `C001` and on, from `numbers.txt`.
    pub fn number(&self) -> &'static str {
        number(self.code).unwrap_or_default()
    }
}

/// `numbers.txt`: every number given and its code, retired ones too.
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

/// The stable number of the rule `code`, `None` for no rule.
pub fn number(code: &str) -> Option<&'static str> {
    numbers().iter().find(|(_, c)| *c == code).map(|(n, _)| *n)
}

/// `C012 raised-error`: how output names a finding's rule.
pub fn label(code: &str) -> String {
    number(code).map_or_else(|| code.to_string(), |n| format!("{n} {code}"))
}

/// Where the rule `code` is documented, for an editor to link.
pub fn url(code: &str) -> String {
    format!("{}wiki/lints.html#{code}", env!("CARGO_PKG_HOMEPAGE"))
}

/// Marks, until [`lint_run`] pairs the findings, one that would be an error if the run were certain there.
/// It still explains TeX's error.
const POSSIBLE: &str = "possible";

/// A place in any file, run or not: where a finding stands, or another place it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub line: u32,
    pub col: u32,
    /// What the place is to the finding (`written here`), shown by the editors that link it.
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

/// Where a finding stands before it is stamped: its place record, origin, group and doubt.
struct Spot<'a> {
    record: Record,
    origin: &'static str,
    group: Option<String>,
    unsure: Option<&'a shared::Unsure>,
    related: Vec<Record>,
}

/// What a [`Rule`] sees and writes while it runs: the finished [`Analysis`] and the [`Record`]s so far via
/// [`Report::add`].
pub struct Report<'a> {
    analysis: &'a Analysis,
    sources: &'a fix::Sources,
    text: &'a text::View<'a>,
    index: &'a Index<'a>,
    rule: &'static Rule,
    /// [`cites`] for `rule`, built once instead of once per finding.
    reference: String,
    /// Only findings in the document's own files are wanted: [`lint_document`].
    document: bool,
    /// The places the next finding is about ([`Report::about`]).
    related: Vec<Record>,
    /// What the unread part may do that the findings say nothing does ([`Report::absent`]).
    absent: Option<&'static str>,
    out: Vec<Record>,
}

impl<'a> Report<'a> {
    fn new(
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

    /// Whether the editor asked: it waits for nothing slow.
    pub fn editor(&self) -> bool {
        self.document
    }

    /// Whether a finding at `span` is kept: the editor wants only the document's own.
    /// A rule asks before costly work on a finding.
    pub fn wanted(&self, span: Span) -> bool {
        !self.document || self.index.own(span.file)
    }

    pub fn add(&mut self, span: Span, name: &str, message: String, fix: Option<String>) {
        self.add_as(self.rule.severity, span, name, message, fix);
    }

    /// Runs the report's rule. A bug in it costs its later findings only, and what it could not check
    /// ([`crate::analysis::probe::Unchecked`]) is said: findings of the gap rule, so no unchecked part reads as
    /// checked and clean.
    fn check(&mut self) {
        let (bug, gaps) =
            crate::analysis::probe::collecting(|| crate::util::guard::caught(|| (self.rule.run)(self)).err());
        if bug.is_some() {
            // what it read is not known whole
            crate::util::seen::note(crate::util::seen::OPEN);
        }
        let code = self.rule.code;
        let mut said =
            bug.map(|bug| (Severity::Error, None, bug.message(&format!("in rule `{code}`")))).into_iter().collect();
        said_unchecked(&mut said, &format!("rule `{code}`"), gaps);
        self.add_gaps(said);
    }

    /// Findings of the gap rule, at the document's start where no place is given.
    fn add_gaps(&mut self, said: Vec<(Severity, Option<Span>, String)>) {
        if said.is_empty() {
            return;
        }
        let gap = explanation(GAP).expect("the gap rule");
        let own = (std::mem::replace(&mut self.rule, gap), std::mem::replace(&mut self.reference, cites(gap)));
        let start = Span { file: self.analysis.main_file, line: 1, col: 1 };
        for (severity, at, message) in said {
            self.add_as(severity, at.unwrap_or(start), GAP, message, None);
        }
        (self.rule, self.reference) = own;
    }

    /// Adds `draft` once the package augmentations ([`crate::plugins::augment`]) keep it.
    pub fn add_reviewed(&mut self, span: Span, name: &str, mut draft: crate::plugins::augment::Draft) {
        if crate::plugins::augment::review(self.analysis, &mut draft) {
            self.add(span, name, draft.message, draft.fix);
        }
    }

    /// The same finding at lower severity: a defect the run never reaches cannot break the build.
    pub fn add_as(&mut self, severity: Severity, span: Span, name: &str, message: String, fix: Option<String>) {
        self.push(severity, (span, span), name, message, fix, None);
    }

    /// [`Report::add_as`] at `span` for a fact that stands at `fact`, in a file `span` asks for. How sure the
    /// finding is, is the fact's: a gap's own report does not rest on the gap.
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

    /// A finding whose fix carries edits. [`Report::edits`] builds them.
    pub fn add_fix(&mut self, span: Span, name: &str, message: String, fix: fix::Fix) {
        self.add_fix_as(self.rule.severity, span, name, message, fix);
    }

    pub fn add_fix_as(&mut self, severity: Severity, span: Span, name: &str, message: String, fix: fix::Fix) {
        let edits = (!fix.edits.is_empty()).then_some((fix.applicability, fix.edits));
        self.push(severity, (span, span), name, message, Some(fix.description), edits);
    }

    /// [`Report::add_fix`] with other repairs: an editor offers each (`alternatives`); `--fix` applies the first only.
    pub fn add_fixes(&mut self, span: Span, name: &str, message: String, fixes: Vec<fix::Fix>) {
        self.add_fixes_as(self.rule.severity, span, name, message, fixes);
    }

    /// [`Report::add_fixes`] at `severity`.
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

    /// [`Report::add_fix`] for a finding also at `related`: the other places, linked by editors.
    pub fn add_fix_related(&mut self, span: Span, name: &str, message: String, fix: fix::Fix, related: &[Span]) {
        self.about(related.iter().map(|s| self.at(*s)).collect());
        self.add_fix(span, name, message, fix);
    }

    /// The next finding is also about `places`.
    pub fn about(&mut self, places: Vec<Place>) {
        self.related = places.iter().map(Place::record).collect();
    }

    /// The [`Place`] of a run span.
    pub fn at(&self, span: Span) -> Place {
        let file = self.analysis.file_name(span.file).to_string();
        Place { path: file, line: span.line, col: span.col, note: None }
    }

    /// A finding over characters `rewrite` covers; its fix writes the replacement there.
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

    /// The characters the document set, built once for every rule.
    pub fn text(&self) -> &'a text::View<'a> {
        self.sources.hang(&self.text.basis);
        self.text
    }

    /// The fact indexes shared by every rule of one run.
    pub fn index(&self) -> &'a Index<'a> {
        self.index
    }

    /// The `.bib` databases the document loads and its style's data model.
    pub fn bib(&self) -> &'a bibdb::Bib {
        self.index.bib.get_or_init(self.sources, || bibdb::Bib::of(self.analysis, self.sources))
    }

    pub fn edits(&self) -> fix::Edits<'a> {
        fix::Edits { analysis: self.analysis, sources: self.sources }
    }

    /// The fields every finding of the rule carries.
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
        // where the finding stands, and where the fact it reports does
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
        let unsure = self.index.unsure(fact).filter(|_| severity == Severity::Error);
        let record = crate::queries::query::place(self.analysis, span);
        let (origin, group) = (self.index.origin(span.file), self.index.group(span));
        self.finish(Spot { record, origin, group, unsure, related }, severity, name, message, fix, edits);
    }

    /// A finding in any file, not only one the run read as TeX (a `.bib` database): it stands where it
    /// is written, and `related` are the other places it is about. It is the document's own when it stands in a
    /// project file or is caused by a place there, wherever the file lives.
    pub fn add_at(
        &mut self,
        severity: Severity,
        at: &Place,
        related: &[Place],
        name: &str,
        message: String,
        fix: fix::Fix,
    ) {
        // the origin is who caused the finding: the document's own files, or the request (a `\cite`, a load) it makes
        let own = |p: &Place| self.sources.editable(self.analysis, &p.path);
        let origin = if own(at) || related.iter().any(own) { "document" } else { "library" };
        self.related.clear();
        if self.document && origin != "document" {
            return;
        }
        let related = related.iter().map(Place::record).collect();
        let spot = Spot { record: at.record(), origin, group: None, unsure: None, related };
        let edits = (!fix.edits.is_empty()).then_some((fix.applicability, fix.edits));
        self.finish(spot, severity, name, message, Some(fix.description), edits);
    }

    /// Each of a fix's `edits` as [`fix::parted`] writes it.
    fn parted(&self, edits: Vec<fix::Edit>) -> Vec<fix::Edit> {
        let lone = edits.len() == 1;
        let text = |e: &fix::Edit| self.sources.get(&e.path);
        edits.into_iter().map(|e| if let Some(t) = text(&e) { fix::parted(&t, e, lone) } else { e }).collect()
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
        // satex's own marks for what the run could not compute never reach the author
        let (name, message) = (&*crate::linter::shared::readable(name), crate::linter::shared::readable(&message));
        let fix = fix.map(|f| crate::linter::shared::readable(&f));
        // An error holds in every run. Where the facts there are unsure ([`Index::unsure`]), it is a possible
        // error and says why.
        let held = self.absent.and_then(|later| self.unread(later));
        if held.is_some() && !self.analysis.stopped.is_empty() {
            return; // as `Report::add_held`
        }
        let held = held.or_else(|| unsure.filter(|cause| self.echoes(cause)).map(shared::Unsure::note));
        let unsure = unsure.filter(|_| held.is_none());
        let (severity, message) = match (&held, unsure) {
            (Some(note), _) => (Severity::Info, format!("{message}{note}")),
            (None, Some(unsure)) => (unsure.severity(), format!("{message}{}", unsure.note())),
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
        // A fix only changes the user's own files: its edits land in files satex may change. A fix without
        // edits is advice, given where the finding is in the user's files.
        let edits = edits.filter(|(_, edits)| {
            !edits.is_empty() && edits.iter().all(|e| self.sources.editable(self.analysis, &e.path))
        });
        let advice = edits.is_some() || matches!(origin, "document" | "build");
        record.insert("fix".into(), json!(fix.filter(|_| advice)));
        if let Some((applicability, edits)) = edits {
            let edits = self.parted(edits);
            // A rule declares the best its fixes can be. A finding it doubts makes its fix weaker, never better.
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

    /// A message's place: file, line and column, so it names somewhere in any file.
    pub fn place(&self, span: Span) -> String {
        format!("{}:{}:{}", self.analysis.short_name(span.file), span.line, span.col)
    }

    /// The command whose braced argument begins at `span`, else `span`: a key recorded at its own text.
    fn command_of(&self, span: Span) -> Span {
        let edits = self.edits();
        let opens = edits.text(span.file).is_some_and(|(_, text)| {
            let line = text.columns(span.line);
            let at = |back: usize| (span.col as usize).checked_sub(back).and_then(|k| line.get(k).copied());
            // a command in another's argument (`\text{\ref{a}}`) stands at its own place
            at(2) == Some('{') && at(1) != Some('\\')
        });
        opens.then(|| edits.command_of(span)).flatten().unwrap_or(span)
    }

    /// Where a finding about an occurrence stands: the document's call it came from (named in the note), or its own place.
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

    /// Whether a finding that rests on `cause` is only noted: in a file whose preamble is unknown, what follows a
    /// command nobody defines is as often that command's doing as the author's.
    fn echoes(&self, cause: &shared::Unsure) -> bool {
        matches!(cause, shared::Unsure::After(crate::analysis::facts::Rest::Gap, _))
            && self.analysis.preamble_unknown().is_some()
    }

    /// [`Report::echoes`] for what the run did at the `index`th occurrence.
    pub fn echo(&self, index: usize) -> bool {
        self.analysis.preamble_unknown().is_some()
            && shared::doubt(self.analysis, index).is_some_and(|cause| self.echoes(&cause))
    }

    /// A possible finding for `cause`: never an error, names the cause, has no edits.
    pub fn add_doubted(&mut self, span: Span, name: &str, message: String, cause: &shared::Unsure) {
        if self.echoes(cause) {
            return self.add_imprecision(span, name, format!("{message}{}", cause.note()));
        }
        self.add_as(cause.severity(), span, name, format!("{message}{}", cause.note()), None);
    }

    /// A finding the analysis may cause rather than the document: a `precision` note, folded into a count in
    /// text output and hidden in editors.
    pub fn add_imprecision(&mut self, span: Span, name: &str, message: String) {
        self.add_as(Severity::Info, span, name, message, None);
        if let Some(record) = self.out.last_mut() {
            record.insert("category".into(), json!(Category::Precision.as_str()));
        }
    }

    /// A finding that the unread part may refute, with the `note` naming that part ([`Report::unread`]). Past TeX's
    /// fatal stop there is none: no run sets a document it could be about.
    pub fn add_held(&mut self, span: Span, name: &str, message: String, note: &str) {
        if self.analysis.stopped.is_empty() {
            self.add_imprecision(span, name, format!("{message}{note}"));
        }
    }

    /// The rule's findings from here on say that something is absent from the whole document. When a part of it was
    /// not read, which may hold it (`later`: "cited"), each is a `precision` note naming that part, with no fix.
    pub fn absent(&mut self, later: &'static str) {
        self.absent = Some(later);
    }

    /// One finding of absence in a rule whose others are none ([`Report::absent`]).
    pub fn add_absent(&mut self, later: &'static str, span: Span, name: &str, message: String, fix: Option<String>) {
        let before = self.absent.replace(later);
        self.add(span, name, message, fix);
        self.absent = before;
    }

    /// The note for a finding that something is absent: when the run left part of the document unread, that
    /// part may hold it. `None` when everything was read.
    pub fn unread(&self, later: &str) -> Option<String> {
        self.gap_note(self.analysis.coverage().first()?, later)
    }

    /// The note for a finding about where the run ended (a mode, a category code, an open graphics state) when
    /// the run stopped before the end: the unread part may close it. `None` when the run reached the end.
    pub fn unended(&self, later: &str) -> Option<String> {
        let coverage = self.analysis.coverage();
        (!coverage.ended()).then(|| coverage.first().and_then(|gap| self.gap_note(gap, later))).flatten()
    }

    /// The note for a finding that a package is not loaded: past an early stop, or in a preamble the run does not know,
    /// it may be.
    pub fn unloaded(&self, later: &str) -> Option<String> {
        self.unended(later).or_else(|| self.analysis.preamble_unknown().and_then(|_| self.unread(later)))
    }

    fn gap_note(&self, gap: crate::analysis::machine::Gap, later: &str) -> Option<String> {
        use crate::analysis::machine::Gap;
        Some(match gap {
            Gap::Fatal(at) => format!(" (TeX stops at {}: nothing after it is read)", self.place(at)),
            Gap::Skipped(d) if d.code == crate::analysis::facts::PREAMBLE => {
                format!(" (it may be {later} in the document that reads this file, which is not known)")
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

    /// A finding about where the run ended: a `precision` note if the run stopped early ([`Report::unended`]).
    pub fn add_at_end(&mut self, later: &str, span: Span, name: &str, message: String, fix: Option<String>) {
        match self.unended(later) {
            Some(note) => self.add_held(span, name, message, &note),
            None => self.add(span, name, message, fix),
        }
    }

    pub fn cs(&self, sym: Sym) -> String {
        self.analysis.interner.cs(sym)
    }

    /// A finding in a file the run did not read as TeX: a build
    /// configuration beside the document.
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

/// `gaps` left by `who`, one message per cause: what it left unchecked, the first three named.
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
        // the finding stays one short line
        const SHOWN: usize = 3;
        let more = match what.len() {
            n if n > SHOWN => format!(" and {} more", n - SHOWN),
            _ => String::new(),
        };
        let shown = what.iter().take(SHOWN).cloned().collect::<Vec<_>>().join(", ");
        // a limit stopped the check: more time checks it; else this analysis cannot
        let severity = if cut { Severity::Warning } else { Severity::Info };
        said.push((severity, at, format!("{who} did not check {shown}{more}: {why}")));
    }
}

/// [`lint`] for a caller that keeps only what `filter` accepts: the rules that cannot give or change such a finding
/// need not run.
fn lint_asked(analysis: &Analysis, filter: &Filter) -> Vec<Record> {
    let Some(rules) = deciding(filter) else { return lint_all(analysis) };
    // the findings of all rules, where they are kept
    if let Some(found) = keeping(analysis, "", || None) {
        return found;
    }
    let of = format!(" by {}", rules.iter().copied().collect::<Vec<_>>().join(" "));
    let run = || {
        let mut left = Kept::of(analysis);
        let run = || lint_kept(analysis, false, |rule| rules.contains(rule.code), None, &mut left);
        let records = crate::analysis::probe::within_run(analysis.started, run);
        // which finding a raised error goes to is decided among all rules
        (!left.beside_raised).then_some(records)
    };
    keeping(analysis, &of, run).unwrap_or_else(|| lint_all(analysis))
}

/// The rules whose findings `filter` may accept and those that decide on such a finding. `None`: all of them.
fn deciding(filter: &Filter) -> Option<std::collections::BTreeSet<&'static str>> {
    // The fields every finding carries: a filter on another is refused where none of all findings has it.
    const CARRIED: [&str; 8] = ["code", "number", "category", "severity", "name", "origin", "message", "fix"];
    if filter.fields().iter().any(|f| !CARRIED.contains(f)) {
        return None;
    }
    let takes = |rule: &&Rule| {
        // any rule may turn a finding into a precision note ([`Report::add_imprecision`])
        [rule.category, Category::Precision].iter().any(|category| {
            let mut known = Record::new();
            known.insert("code".into(), json!(rule.code));
            known.insert("number".into(), json!(rule.number()));
            known.insert("category".into(), json!(category.as_str()));
            filter.decided(&known) != Some(false)
        })
    };
    let mut codes: std::collections::BTreeSet<&'static str> = all().filter(takes).map(|r| r.code).collect();
    // Each rule reports its own gaps, and each may explain a raised error.
    if codes.contains(GAP) || codes.contains(RAISED) {
        return None;
    }
    codes.extend(COVERS.iter().filter(|(_, of)| codes.contains(of)).map(|(by, _)| *by).collect::<Vec<_>>());
    codes.insert(RAISED);
    Some(codes)
}

/// The gap rule: what was left unchecked.
const GAP: &str = "unread-document";
/// The rule that lists TeX's errors.
const RAISED: &str = "raised-error";
/// The rule of TeX's own "Undefined control sequence", which the run records as a use, not as a raised error.
const UNDEFINED: &str = "undefined-control-sequence";
/// The rules that pass on what TeX says: two messages at one place are two findings (`Missing { inserted`, then
/// `Missing } inserted`; a line from node to node whose two ends fail).
const TOLD: [&str; 2] = [RAISED, "ignored-request"];
/// One fact, one finding: where a finding of the first rule stands at a related place,
/// the second rule's finding there is part of it.
const COVERS: [(&str, &str); 1] = [("unreferenced-numbered-display", "unused-label")];

/// Who switched a security finding off: `document` by a comment, `project` by its `satex.yaml`. The user's own config
/// and command line are the user's word, and what they switch off is gone. So is what a folder the user trusts
/// switches off ([`crate::project::trust::trusted`]). One any other document or project switched off stays among
/// the findings with this field: no document hides what it does. `settings`: see [`kept_out`].
pub use crate::queries::query::{SUPPRESSED, suppressed};
/// The [`SUPPRESSED`] of [`kept_out`].
pub const SETTINGS: &str = "settings";

fn is_security(record: &Record) -> bool {
    record.get("category").and_then(|v| v.as_str()) == Some(Category::Security.as_str())
}

/// `records` without the [`suppressed`] ones.
fn standing(mut records: Vec<Record>) -> Vec<Record> {
    records.retain(|r| !suppressed(r));
    records
}

/// The findings of every rule.
pub fn lint(analysis: &Analysis) -> Vec<Record> {
    standing(lint_all(analysis))
}

/// [`lint`] with the [`suppressed`] security findings.
fn lint_all(analysis: &Analysis) -> Vec<Record> {
    let all = |_: &Rule| true;
    let lint = || lint_kept(analysis, false, all, None, &mut Kept::of(analysis));
    let run = || Some(crate::analysis::probe::within_run(analysis.started, lint));
    keeping(analysis, "", run).unwrap_or_default()
}

/// The findings `lint` gives, if any. Kept as those `of` it says beside the document cache's copy of the run
/// ([`Analysis::stored`]): a run served again is linted again from what was kept, while the files the lint read (the
/// project's and those its probes read) and the installation hold. A lint a limit cut short is not kept: more time
/// may check more.
fn keeping(analysis: &Analysis, of: &str, lint: impl FnOnce() -> Option<Vec<Record>>) -> Option<Vec<Record>> {
    use crate::caches::document::Kept;
    let Some(stored) = analysis.stored else { return lint().map(|records| served(analysis, records)) };
    // what the user switched off is no part of the settings in effect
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

/// The findings as they are handed out: a fix that deletes or rewrites text in a file another document reads
/// loses its edits ([`fix::Sources::changeable`]). Decided here, after the stored findings join the fresh ones,
/// since which documents read a file is no part of the key a lint is stored under.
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
    // the trust is a word of the user's, no part of the key either
    match records.iter().any(suppressed) && crate::project::trust::trusted(&analysis.settings, analysis.main_path()) {
        true => standing(records),
        false => records,
    }
}

/// [`lint`] with [`with_products`]: what `satex lint` reports. Of the findings `filter` does not accept, any may lack.
pub fn lint_products(analysis: &Analysis, source: &str, filter: &Filter) -> Vec<Record> {
    let lint = |analysis: &Analysis| lint_asked(analysis, filter);
    let mut found = with_products(analysis, source, lint(analysis), lint);
    found.extend(kept_out(analysis));
    found
}

/// The project's settings that kept a part of the document from this run, where the user neither set them nor trusts
/// the folder: no finding tells of what was never read. By what the run met, not by what the file says: a limit
/// no line reached or a package no line loads hides nothing.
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
    if analysis.facts.diagnostics.iter().any(|d| d.code == "stubbed" && !users_stub(&d.message)) {
        keys.insert("stubs".into());
    }
    // 0 lifts a limit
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
    let rule = explanation(GAP)?;
    let record = json!({
        "code": rule.code, "number": rule.number(), "category": rule.category.as_str(), "severity": "info",
        "name": SETTINGS, "reference": cites(rule), "origin": "build", SUPPRESSED: SETTINGS,
        "file": path.file_name().unwrap_or_default().to_string_lossy(), "path": path.display().to_string(),
        "line": 1, "col": 1,
        "message": format!("the project sets {}, so satex left a part of the document out", keys.join(", ")),
    });
    record.as_object().cloned()
}

/// `found`, the findings of `analysis`, and for a `.dtx` read as written what `lint` finds in each file
/// docstrip makes of it ([`crate::analysis::machine::Machine::products`]) that is a program of its own: a
/// package or class, which a document loads, or a document. A file only these read (a `.def`, a dvips header)
/// is checked where they read it. A finding two runs share is listed once. The command line and the editor
/// both report through it.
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
    // A product a run reads is checked there.
    let read = |name: &String| loaded.iter().any(|load| crate::project::literate::loads(load, name));
    others.retain(|name| !read(name));
    found.extend(unchecked_products(analysis, others));
    found
}

/// A note naming the files of a `.dtx` no run checks: no product reads them, and none is a program of its own.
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
    let gap = explanation(GAP).expect("the gap rule");
    let mut report = Report::new(analysis, (&sources, &text, &index), gap, false);
    report.add_gaps(said);
    report.out
}

/// The facts a [`Rule`] reads, cheapest first. A rule below `Run` runs early, on a sketch of the document
/// ([`early`]); its findings stand whatever later passes find.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Needs {
    /// The files' characters and the build files beside them.
    Text,
    /// The text, and the standard meaning of the few names `lints.early` lists: which files the
    /// document inputs and which bodies are verbatim.
    Names,
    /// Also the labels, citations, loads and graphics it names, by the same standard meanings. A later pass can
    /// still change these.
    Keys,
    /// The whole run.
    Run,
}

impl Needs {
    pub fn as_str(self) -> &'static str {
        match self {
            Needs::Text => "text",
            Needs::Names => "names",
            Needs::Keys => "keys",
            Needs::Run => "run",
        }
    }
}

/// The rules that need less than the run, under the assumption that no build file decides what is
/// verbatim or which files are read. Every other rule needs the run.
// No labels or citations: `label=` keys and macros make them, the text scan misses those.
const NEEDS: [(&str, Needs); 9] = [
    ("build-command-placeholders", Needs::Text),
    ("misspelled-magic-comment", Needs::Text),
    ("build-engine-options", Needs::Text),
    ("comment-marker", Needs::Names),
    ("user-pattern", Needs::Names),
    ("clones", Needs::Names),
    ("missing-graphic", Needs::Keys),
    ("unresolved-file", Needs::Keys),
    ("duplicate-package", Needs::Keys),
];

impl Rule {
    /// The facts the rule reads: [`NEEDS`].
    pub fn needs(&self) -> Needs {
        NEEDS.iter().find(|(code, _)| *code == self.code).map_or(Needs::Run, |(_, needs)| *needs)
    }
}

/// Whether a finding of `code` stands whatever the rest of the run finds out.
pub fn settled(code: &str) -> bool {
    NEEDS.iter().any(|(c, needs)| *c == code && *needs <= Needs::Names)
}

/// [`lint_document`] of the rules [`settled`] holds for: they may read an unfinished build.
pub fn lint_settled(analysis: &Analysis) -> Vec<Record> {
    let found = crate::analysis::probe::within_run(analysis.started, || {
        lint_run(analysis, true, |r| r.needs() <= Needs::Names)
    });
    served(analysis, found)
}

/// [`lint`]'s findings in the document's own files (`origin` `document`), the others never built.
pub fn lint_document(analysis: &Analysis) -> Vec<Record> {
    lint_document_keeping(analysis, None).0
}

/// [`lint_document`], keeping the findings the previous lint (`prior`) left where they stand ([`Kept`]), and
/// leaving what the next needs.
pub fn lint_document_keeping(analysis: &Analysis, prior: Option<(&Analysis, &Kept)>) -> (Vec<Record>, Kept) {
    let mut kept = Kept::noting(analysis);
    let lint = || lint_kept(analysis, true, |_| true, prior, &mut kept);
    let records = crate::analysis::probe::within_run(analysis.started, lint);
    (standing(served(analysis, records)), kept)
}

/// [`lint_document`] of a run's prefix ([`crate::analysis::machine::streaming`]), for the lines read so far.
/// Only what [`decided`] holds for is a finding. The files the rules read are not the run's: no checkpoint or
/// rerun depends on them ([`crate::project::overlay::aside`]). Of one handed on for an error only the rules
/// [`prefix_reads`] names run.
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

/// Whether [`lint_prefix`] runs `rule`: on a prefix handed on for an error the rules of errors alone, as all of them
/// take as long as the rest of a run resumed near the edit.
pub fn prefix_reads(prefix: &Analysis, rule: &Rule) -> bool {
    rule.severity == Severity::Error || !prefix.prefix_for_error()
}

/// Whether a prefix's record is final. Precision notes ([`Report::unread`]) and `performance` costs (shares of
/// a still-growing total) may change, so they stand only until the run ends.
pub fn decided(r: &Record) -> bool {
    let category = r.get("category").and_then(|v| v.as_str()).unwrap_or_default();
    ![Category::Precision.as_str(), Category::Performance.as_str()].contains(&category)
}

/// Warns once for each `lint_off` entry that names no rule (a misspelling would silence nothing).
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

/// When the rules of a run begun at `started` stop: with the run's own `limits.seconds`. A run that
/// spent them keeps a tenth for the rules, so that what it did find is still reported.
fn rules_deadline(started: Option<std::time::Instant>, now: std::time::Instant, seconds: u64) -> std::time::Instant {
    let budget = std::time::Duration::from_secs(seconds);
    (started.unwrap_or(now) + budget).max(now + budget / 10)
}

pub(crate) fn lint_run(analysis: &Analysis, document: bool, wanted: impl Fn(&Rule) -> bool) -> Vec<Record> {
    standing(lint_kept(analysis, document, wanted, None, &mut Kept::of(analysis)))
}

fn lint_kept(
    analysis: &Analysis,
    document: bool,
    wanted: impl Fn(&Rule) -> bool,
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
    // For a kernel satex does not read (ConTeXt) only the file text is known: not verbatim spans, special
    // characters or command meanings.
    let unread = analysis.plugins.kernel.is_experimental();
    let off = |rule: &Rule, by: &crate::project::config::Config| {
        by.lint_off.iter().any(|c| c == rule.code || c == rule.number())
    };
    let user = analysis.settings.users();
    // off by the project's word alone
    let hushed = |rule: &Rule| rule.category == Category::Security && off(rule, &analysis.settings) && !off(rule, user);
    let rules: Vec<&Rule> = all()
        .filter(|rule| !unread || rule.needs() <= Needs::Text)
        .filter(|rule| wanted(rule) && (hushed(rule) || !off(rule, &analysis.settings)))
        .collect();
    // The rules share the run's `limits.seconds`: those past it are not run, and said so.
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
        crate::util::progress::bar(crate::util::progress::Stage::Rules, share, rule.code, 0, &[], None);
        crate::util::progress::tell(crate::util::progress::Status {
            text: label,
            phase: "lint".into(),
            ..Default::default()
        });
        crate::util::progress::pause();
        let mut report = Report::new(analysis, (&sources, &text, &index), rule, document);
        let since = std::time::Instant::now();
        let stands = last.as_ref().and_then(|last| last.stands(rule.code));
        let basis = match stands {
            Some((found, basis)) => {
                report.out = found.clone();
                kept.stood.push(rule.code);
                analysis.timings.rule(rule.code, since.elapsed(), found.len());
                basis.clone()
            }
            None => {
                let made = sources.basis(|| report.check()).1;
                analysis.timings.rule(rule.code, since.elapsed(), report.out.len());
                kept.ran.push((rule.code, last.as_ref().map(|last| last.why(rule.code)).unwrap_or_default()));
                made
            }
        };
        // One finding per source site: a rule met again there (a macro body used several times) adds nothing.
        let mut sites = crate::fixed::HashSet::default();
        let told = TOLD.contains(&rule.code);
        report.out.retain(|r| match (r.get("path"), r.get("line").and_then(|v| v.as_u64())) {
            (Some(path), Some(line)) => {
                let message = r.get("message").filter(|_| told).cloned();
                sites.insert((path.clone(), line, r.get("col").and_then(|v| v.as_u64()), message))
            }
            _ => true,
        });
        // what a rule stopped as unwanted found is nobody's
        if kept.noting && !crate::analysis::probe::unwanted() {
            kept.keep(rule.code, &report.out, basis);
        }
        // How a file's own text is written is judged by its kind: a package's lines by the package's style
        // rules. What it uses (a package no one calls) is judged by the run, which knows the users.
        if rule.category == Category::Style {
            report.out.retain(|r| {
                !r.get("path").and_then(|v| v.as_str()).is_some_and(|path| {
                    analysis.settings.off_in_file(std::path::Path::new(path), rule.code, rule.number())
                })
            });
        }
        if hushed(rule) {
            report.out.iter_mut().for_each(|r| _ = r.insert(SUPPRESSED.into(), json!("project")));
        }
        let start = out.len();
        out.append(&mut report.out);
        if rule.code == RAISED {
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
    for (by, of) in COVERS {
        // by line: one rule may stand at the command, the other at its argument
        let at = |r: &Record| (r.get("path").cloned(), r.get("line").cloned());
        let code = |r: &Record| r.get("code").and_then(|c| c.as_str()).map(str::to_string);
        let covered: crate::fixed::HashSet<_> = (out.iter().filter(|r| code(r).as_deref() == Some(by)))
            .flat_map(|r| r.get("related").and_then(|v| v.as_array()).cloned().unwrap_or_default())
            .filter_map(|p| p.as_object().map(|p| (p.get("path").cloned(), p.get("line").cloned())))
            .collect();
        if !covered.is_empty() {
            out.retain(|r| code(r).as_deref() != Some(of) || !covered.contains(&at(r)));
        }
    }
    // Rules the clock left out are unchecked as a whole.
    if !skipped.is_empty() {
        let gap = explanation(GAP).expect("the gap rule");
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
    // A raised error another rule explains at the same place is its: that rule's error, or a correctness note
    // it follows from. Never a warning or style note (`\count` is plain TeX), which would hide TeX's error.
    // Such a finding hides one raised error there (the one its message quotes, else the only one), never a
    // surer one. An undefined use is TeX's error itself, which no raised error repeats: it hides only one that
    // names it. The line alone sieves out most places before any is built.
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
        // Spacing aside: a rule may print a name's trailing space twice.
        let text = |r: &Record| {
            let m = r.get("message").and_then(|v| v.as_str()).unwrap_or_default();
            m.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches('.').to_string()
        };
        let line = |r: &Record| r.get("line").and_then(|v| v.as_u64());
        // where the text of an error was written, if TeX stops elsewhere
        let written = |r: &Record| r.get("related").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let origins = raised.iter().flat_map(|i| written(&out[*i]));
        let origins: Vec<_> = origins.filter_map(|p| Some(p.as_object()?.get("line")?.as_u64())).collect();
        let lines: crate::fixed::HashSet<_> = raised.iter().map(|i| line(&out[*i])).chain(origins).collect();
        let mut order: Vec<usize> = raised.iter().copied().collect();
        order.sort_unstable();
        let mut keep = vec![true; out.len()];
        // A note that quotes a surer raised error takes its severity: one finding names both.
        let mut lift = Vec::new();
        // First the findings that name their raised error (quoted, or their command: `Command \rem undefined`),
        // then the others for the one error left there: with several, hiding one may hide another. This order
        // means rule order cannot leave an error twice.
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
                // a command stands bare or quoted (`Command '\x'`), any other name quoted (`` Undefined color `x' ``)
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
                    false if record.get("code").and_then(|v| v.as_str()) == Some(UNDEFINED) => None,
                    false => {
                        let mut there = order.iter().copied().filter(open);
                        there.next().filter(|_| there.next().is_none()).filter(weaker)
                    }
                };
                let Some(j) = found else { continue };
                let severity = out[j].get("severity").filter(|_| !weaker(&j)).cloned();
                // and the places the error is about, where it names none itself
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
    // A file the run writes holds what LaTeX, BibTeX or makeindex wrote: only an error in it, which still stops
    // the build, concerns the document.
    // A security finding there is kept unless the document's own text has it too: a document can write what it reads.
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
    // the globs alone: another repository in the project is no reason to hide what it does
    let [listed, users] = [&analysis.settings, user].map(|by| Frozen::new(&by.project, &[]));
    // A frozen file is not the author's to fix, but an error raised there still stops the build:
    // it stays, without edits (a template's title page given a missing image by the document).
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
    // Reports stop where TeX stopped: nothing past its fatal stop was read, and the run had no end.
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
        out.retain(|r| r.get("code").and_then(|v| v.as_str()) == Some(GAP));
    }
    laps.lap("sieve");
    let out = suppress::apply(analysis, out);
    laps.lap("suppress");
    out
}

/// Whether `analysis` stopped before the body: its undefined and unused findings are meaningless, so it
/// reports only the stop.
pub fn silent(analysis: &Analysis) -> bool {
    analysis.exhausted && analysis.document_depth.is_none() && analysis.plugins.kernel == crate::plugins::Kernel::Latex
}

/// Files a project takes as given, never its own to fix: those matching `project.frozen`, and with
/// `freeze_other_repositories` those in another repository than the `homes` directories (a submodule, a nested clone).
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
        // A name with no file behind it (stdin, an unsaved buffer) is the document's own.
        let dir = crate::project::paths::dir_of(&path);
        let foreign =
            dir.canonicalize().ok().and_then(|dir| repository(&dir)).is_some_and(|r| !self.homes.contains(&r));
        (!self.homes.is_empty() && foreign) || self.globs.iter().any(|g| g.is_match(&path))
    }
}

/// The repository a directory belongs to: it or its nearest ancestor holding
/// a `.git` (a directory, or the file a submodule checkout has).
pub(crate) fn repository(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    dir.ancestors().find(|d| crate::project::overlay::exists(&d.join(".git"))).map(|d| d.to_path_buf())
}

/// Whether `path` is a file the run, BibTeX or makeindex writes, not the
/// author: `.aux`, `.bbl`, `.toc` and the like.
pub fn written_by_run(path: &str) -> bool {
    std::path::Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e,
            "aux" | "bbl" | "toc" | "lof" | "lot" | "out" | "nav" | "snm" | "vrb" | "ind" | "gls" | "glo" | "acr"
        )
    })
}

/// Every rule, by category and then by number.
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

/// The rule's references as one citation string, empty when it has none.
pub fn cites(rule: &Rule) -> String {
    rule.references.iter().map(Ref::cite).collect::<Vec<_>>().join(", ")
}

/// Rules whose findings in the project's own files are so many they may be its style. One record each: the
/// count, the question an editor asks, the count per file, and the places (one per line) to judge by. Empty
/// when `prompt` is off.
pub fn style_candidates(records: &[Record], prompt: &crate::project::config::StylePrompt) -> Vec<Record> {
    if !prompt.enabled {
        return Vec::new();
    }
    let text = |r: &Record, key: &str| r.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    // per rule: the findings' names and places, in the order the run found them
    let mut by_rule: std::collections::BTreeMap<String, (Vec<String>, Vec<serde_json::Value>)> = Default::default();
    // Copied code is a finding to act on, whatever the project is used to: never its style.
    let asked = |code: &str| code != "clones" && !prompt.keep.iter().any(|k| k == code);
    for r in records.iter().filter(|r| text(r, "origin") == "document") {
        if prompt.categories.contains(&text(r, "category")) && asked(&text(r, "code")) {
            // the marked span: the finding's first edit when it stays on the line, else its column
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
            // the places to judge by before answering, one per line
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
            record.insert("question".into(), json!(style_question(&label(rule.code), &names)));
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

/// `Your project uses `\hskip` 12 times. Treat this as …?`, naming the
/// construct when most findings are about one.
fn style_question(rule: &str, names: &[String]) -> String {
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    // only a control sequence names a construct, other names are a finding's detail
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

/// A rule's card in Markdown, as an editor hover shows it. The site's card has the same parts in the same order.
pub fn rule_markdown(rule: &Rule) -> String {
    let shape = match rule.severity {
        Severity::Error => "◆",
        Severity::Warning => "▲",
        Severity::Info => "●",
        Severity::Hint => "✓",
    };
    let engines: Vec<&str> = rule.engines.iter().map(|e| e.as_str()).collect();
    let mut badges = vec![
        format!("`{}`", rule.number()),
        format!("{shape} default: {}", rule.severity.as_str()),
        rule.category.as_str().to_string(),
        format!("since {}", rule.since),
    ];
    badges.extend((!engines.is_empty()).then(|| format!("only {}", engines.join(", "))));
    badges.extend(rule.fixes.iter().map(|f| format!("{} fix", f.as_str())));
    let mut out = format!(
        "#### [{}]({})\n\n{}\n\n**{}**\n\n{}",
        rule.code,
        url(rule.code),
        badges.join(" · "),
        rule.summary,
        cite::linkify_citations(rule.explanation).trim()
    );
    if !rule.references.is_empty() {
        let refs: Vec<String> = rule.references.iter().map(|r| format!("[{}]({})", r.cite(), r.url())).collect();
        out.push_str(&format!("\n\nSee {}.", refs.join(", ")));
    }
    out
}

/// The rule named by its code or its number.
pub fn explanation(code: &str) -> Option<&'static Rule> {
    all().find(|rule| rule.code == code || rule.number().eq_ignore_ascii_case(code))
}

#[cfg(test)]
mod tests {

    /// Intuition: a bug in one rule must not cost the user every other finding. The rule's findings up to the
    /// panic stand, and one finding of the gap rule names the rule and the place of the bug.
    #[test]
    fn a_rule_s_bug_is_one_finding() {
        use super::*;
        fn buggy(report: &mut Report) {
            let start = Span { file: report.analysis.main_file, line: 1, col: 1 };
            report.add(start, "unused-label", "found before the bug".into(), None);
            panic!("a rule's bug");
        }
        let cfg = crate::project::config::Config {
            load: crate::project::config::Load {
                packages: false,
                classes: false,
                inputs: false,
                format: false,
                ..Default::default()
            },
            ..Default::default()
        };
        let analysis = crate::analysis::machine::Machine::analyze("a\\bye\n", None, &cfg);
        let sources = fix::Sources::default();
        let index = Index::of(&analysis, &sources);
        let text = text::View::of(&analysis, &sources);
        let rule: &'static Rule =
            Box::leak(Box::new(Rule { run: buggy, ..*explanation("unused-label").expect("a rule") }));
        let mut report = Report::new(&analysis, (&sources, &text, &index), rule, false);
        report.check();
        let said: Vec<(&str, &str)> = (report.out.iter())
            .map(|r| (r["code"].as_str().unwrap_or_default(), r["message"].as_str().unwrap_or_default()))
            .collect();
        assert_eq!(said.len(), 2, "{said:?}");
        assert_eq!(said[0], ("unused-label", "found before the bug"));
        assert_eq!(said[1].0, "unread-document");
        assert!(said[1].1.contains("in rule `unused-label`") && said[1].1.contains("a rule's bug"), "{said:?}");
        assert!(said[1].1.contains(file!()), "the bug's place is named: {said:?}");
    }

    /// Intuition: [`super::NEEDS`] is the early tier, so a typo there would silently put a rule
    /// back into the run's tier. Every code it names is a rule's.
    #[test]
    fn early_tier_names_rules() {
        for (code, _) in super::NEEDS {
            assert!(super::explanation(code).is_some(), "NEEDS names `{code}`, which is no rule");
        }
    }

    /// `numbers.txt` counts up from 001 per category letter with no gap, names each code once, and marks lines
    /// no rule has as retired. A number is never given twice. A `# released` mark pins the lines before it.
    #[test]
    fn rule_numbers_are_stable() {
        use super::Category::{self, *};
        let lines: Vec<&str> =
            include_str!("../data/lint-numbers.txt").lines().filter(|l| !l.starts_with('#')).collect();
        let mut codes = std::collections::HashSet::new();
        let mut counts: std::collections::HashMap<char, usize> = Default::default();
        let letters = [Correctness, Security, Style, Performance, Precision].map(Category::letter);
        for line in &lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            let letter = words[0].chars().next().unwrap_or_default();
            assert!(letters.contains(&letter), "numbers.txt: {line} starts with no category's letter");
            let count = counts.entry(letter).or_default();
            *count += 1;
            assert_eq!(words[0], format!("{letter}{:03}", count), "numbers.txt counts up by one per letter: {line}");
            assert!(codes.insert(words[1]), "numbers.txt names `{}` twice", words[1]);
            let retired = words.get(2) == Some(&"retired");
            assert_eq!(super::all().any(|r| r.code == words[1]), !retired, "a rule's line is not retired: {line}");
        }
        for rule in super::all() {
            assert!(codes.contains(rule.code), "`{}` needs a number: append it to src/lint/numbers.txt", rule.code);
        }
        // A release's mark holds the hash of the numbered lines before it: a released line never changes.
        let numbered = |n: usize| lines.iter().take(n).copied().collect::<Vec<_>>().join("\n");
        let fnv = |t: &str| {
            t.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
        };
        for mark in include_str!("../data/lint-numbers.txt").lines().filter_map(|l| l.strip_prefix("# released ")) {
            let count: usize = mark.split_whitespace().nth(2).and_then(|n| n.parse().ok()).expect("a count");
            let hash = mark.rsplit("fnv ").next().and_then(|h| h.strip_suffix(')')).expect("a hash");
            assert_eq!(format!("{:016x}", fnv(&numbered(count))), hash, "a released number changed: {mark}");
        }
    }

    /// Whether `literal` joins clauses with `;` or `—`, outside its code
    /// spans, HTML entities and indented code lines. A lone `—` is a
    /// table's empty cell, not prose.
    fn joins_clauses(literal: &str) -> bool {
        // a mark alone is code that looks for it
        if matches!(literal, "—" | ";") {
            return false;
        }
        let prose: Vec<&str> = literal.lines().filter(|l| !l.starts_with("    ")).collect();
        let prose = prose.join("\n");
        let mut text = String::new();
        for (i, part) in prose.split('`').enumerate() {
            if i % 2 == 0 {
                text.push_str(part);
            }
        }
        let entity = |at: usize| {
            let start = text[..at].rfind('&').unwrap_or(at);
            start < at && text[start + 1..at].chars().all(|c| c.is_ascii_alphanumeric() || c == '#')
        };
        text.contains('—')
            || text.match_indices(';').any(|(at, _)| {
                let rest = &text[at + 1..];
                !entity(at) && (rest.is_empty() || rest.starts_with([' ', '\n']) || rest.starts_with("\\n"))
            })
    }

    /// Every rule and query says the release that first had it, as
    /// `major.minor.patch`, and none is newer than the next release (the
    /// crate's version, or its next patch while that one is out).
    #[test]
    fn every_rule_and_query_has_a_valid_since() {
        let version = |v: &str| -> Option<(u32, u32, u32)> {
            let parts: Vec<u32> = v.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
            <[u32; 3]>::try_from(parts).ok().map(|[a, b, c]| (a, b, c))
        };
        let (major, minor, patch) = version(env!("CARGO_PKG_VERSION")).unwrap();
        let next = (major, minor, patch + 1);
        let rules = super::all().map(|r| (r.code, r.since));
        let queries = crate::queries::query::Query::ALL.iter().map(|(n, q)| (*n, q.since()));
        for (name, since) in rules.chain(queries) {
            let parsed = version(since).unwrap_or_else(|| panic!("`{name}` has no valid since: `{since}`"));
            assert!(parsed <= next, "`{name}` is since {since}, newer than the next release");
        }
    }

    /// What satex says is short sentences: no string literal outside
    /// tests joins clauses with `;` or `—`. A literal that is code, not
    /// prose, says so in a `// not prose` comment on its line or the one
    /// above.
    #[test]
    fn no_message_joins_clauses() {
        let src = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let files = walkdir::WalkDir::new(src).into_iter().filter_map(Result::ok);
        let mut joined = Vec::new();
        for path in files.map(|e| e.into_path()).filter(|p| p.extension().is_some_and(|e| e == "rs")) {
            let all = crate::project::overlay::read_to_string(&path).unwrap();
            let text = all.split("#[cfg(test)]").next().unwrap_or_default().as_bytes();
            let ident = |i: usize| i > 0 && (text[i - 1].is_ascii_alphanumeric() || text[i - 1] == b'_');
            let find = |from: usize, end: &[u8]| from + text[from..].windows(end.len()).position(|w| w == end).unwrap();
            let mut i = 0;
            while i < text.len() {
                i = match &text[i..] {
                    [b'/', b'/', ..] => find(i, b"\n"),
                    [b'\'', b'\\', ..] => find(i + 2, b"'") + 1,
                    [b'\'', _, b'\'', ..] => i + 3,
                    [b'r', b'#', b'"', ..] if !ident(i) => find(i + 3, b"\"#") + 2,
                    [b'r', b'"', ..] if !ident(i) => find(i + 2, b"\"") + 1,
                    [b'"', ..] => {
                        let mut end = i + 1;
                        while text[end] != b'"' {
                            end += if text[end] == b'\\' { 2 } else { 1 };
                        }
                        let literal = String::from_utf8_lossy(&text[i + 1..end]);
                        let before = String::from_utf8_lossy(&text[..i]);
                        let near = before.rsplitn(3, '\n').take(2).any(|l| l.contains("// not prose"));
                        let after = String::from_utf8_lossy(&text[end..]);
                        let marked = near || after.lines().next().is_some_and(|l| l.contains("// not prose"));
                        if !marked && joins_clauses(&literal) {
                            joined.push(format!("{}: {literal:?}", path.display()));
                        }
                        end + 1
                    }
                    _ => i + 1,
                };
            }
        }
        assert!(joined.is_empty(), "{joined:#?}");
    }
}

#[cfg(test)]
mod deadline_tests {
    use super::rules_deadline;
    use std::time::{Duration, Instant};

    /// Intuition: `limits.seconds` is what the user waits, not what each phase may take. The rules
    /// began a clock of their own, so a run cut at the limit could take it twice (a sweep with
    /// 60 s ran past an outer 120 s).
    #[test]
    fn the_rules_share_the_runs_seconds() {
        let started = Instant::now();
        let after = |s| started + Duration::from_secs(s);
        assert_eq!(rules_deadline(Some(started), after(20), 60), after(60), "what is left of the limit");
        assert_eq!(rules_deadline(Some(started), after(60), 60), after(66), "a tenth once it is spent");
        assert_eq!(rules_deadline(None, after(5), 60), after(65), "a stored run has no clock of its own");
    }
}
