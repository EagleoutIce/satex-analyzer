//! What the run observed. `query.rs` renders it.

use std::rc::Rc;

use crate::analysis::graph::ControlDep;
use crate::engine::builtins::{DefMode, LoadKind, OccKind};
use crate::engine::env::NodeId;
use crate::engine::tex::{FileId, MacroDef, Span, Sym, Token};
use crate::util::seen::{self, Seen};

/// A name an expl3 module function took as its variable, passed by the user's file.
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct VarUse {
    pub name: Sym,
    pub kind: crate::analysis::roles::VarKind,
    /// The module function that made or set it (`\tl_gset:Nn`).
    pub by: Sym,
    pub span: Span,
}

/// A `\def`-family definition or assignment the run observed. Part of [`Facts::defs`].
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Definition {
    pub name: Sym,
    pub by: Sym,
    #[serde(with = "crate::fixed::leaked")]
    pub tag: crate::fixed::Str,
    pub subject: Option<Sym>,
    pub mode: DefMode,
    pub span: Span,
    pub package: Option<Sym>,
    pub node: NodeId,
    #[serde(with = "crate::fixed::shared::opt")]
    pub mac: Option<Rc<MacroDef>>,
    pub depth: u16,
    pub global: bool,
    pub redefines: bool,
    pub certain: bool,
    pub cds: Vec<ControlDep>,
    /// The environments open at the definition, outermost first (`\@currenvir`, generalized to the whole stack).
    /// What `explain` groups a name's meanings by.
    #[serde(with = "crate::fixed::shared")]
    pub context: Rc<[Sym]>,
    /// The macro expanding at the definition, innermost (`Machine::within`'s top): `\list` for its own
    /// `\def\@itemlabel{#1}`, re-run by every environment built on it. What `explain` derives
    /// "which environments reach this" from.
    pub via: Option<Sym>,
    /// The name is a token the document's files hold (tex.web § 1215, `get_r_token`): written there,
    /// or built by a `\csname` written there. Not one package code builds.
    pub spelled: bool,
    /// On the file's own path, not in a macro body that runs per call.
    pub stated: bool,
    /// The defining command's site (`Machine::def_command`), which a cache replays so cold and
    /// served runs agree.
    pub key: Span,
    /// The call read from a file that made it: one `\newif` makes three of these.
    pub call: Option<Span>,
    pub wrote: Wrote,
}

/// What of a definition's name stands in the arguments of its [`Definition::call`].
#[derive(PartialEq, Eq, Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum Wrote {
    Nothing,
    /// Text the name is built from (`\newcounter{x}`: `\c@x`).
    Text,
    /// The control sequence itself (`\newif\ifdraft`).
    Name,
}

impl Definition {
    pub fn arity(&self) -> u8 {
        self.mac.as_ref().map_or(0, |m| m.arity())
    }

    /// A site's definition run again: certain only if every run was. Writes only a change, so a
    /// shared chunk stays shared.
    pub fn rerun(
        defs: &mut crate::fixed::Chunked<Definition>,
        i: usize,
        certain: bool,
        mac: Option<Rc<MacroDef>>,
        cds: &[ControlDep],
    ) {
        let same = |d: &Definition| match (&d.mac, &mac) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if defs.get(i).is_some_and(|d| d.certain <= certain && same(d) && d.cds.iter().all(|c| cds.contains(c))) {
            return;
        }
        let previous = &mut defs[i];
        previous.certain &= certain;
        previous.mac = mac;
        keep_common(&mut previous.cds, cds);
    }
}

/// A `\errmessage`-family error a real call raised while `name` was on the call stack
/// (`Machine::within`). `explain` shows it beside a probed error, for a meaning that misbehaves
/// only in some contexts (`\item` outside a list).
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct RaisedError {
    pub name: Sym,
    pub text: String,
    pub span: Span,
    /// The environment stack in force where the error was reached.
    #[serde(with = "crate::fixed::shared")]
    pub context: Rc<[Sym]>,
    pub certain: bool,
}

impl RaisedError {
    /// The same error of the same command in the same environments: said once.
    pub fn same(&self, other: &Self) -> bool {
        self.name == other.name && self.text == other.text && self.context == other.context
    }
}

/// The meaning an [`Expansion`] found at its control sequence.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum MeaningKind {
    Primitive,
    Macro(NodeId),
    Register,
    Char,
    Undefined,
    /// Undefined on a path the analysis approximated: TeX may never expand it there.
    UndefinedApproximated,
    /// Undefined on an arm no undecided conditional names: some runs expand it.
    UndefinedOnArm,
    Unknown,
}

impl MeaningKind {
    /// Undefined in some run or in every run.
    pub fn undefined(self) -> bool {
        matches!(self, MeaningKind::Undefined | MeaningKind::UndefinedApproximated | MeaningKind::UndefinedOnArm)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            MeaningKind::Primitive => "primitive",
            MeaningKind::Macro(_) => "macro",
            MeaningKind::Register => "register",
            MeaningKind::Char => "char",
            MeaningKind::Undefined => "undefined",
            MeaningKind::UndefinedApproximated => "undefined-approximated",
            MeaningKind::UndefinedOnArm => "undefined-on-arm",
            MeaningKind::Unknown => "unknown",
        }
    }
}

/// A control sequence expanded or executed. Part of [`Facts::expansions`].
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Expansion {
    pub name: Sym,
    pub span: Span,
    pub package: Option<Sym>,
    pub node: Option<NodeId>,
    pub meaning: MeaningKind,
    pub within: Option<Sym>,
    pub arguments: Vec<Box<[Token]>>,
    pub cds: Vec<ControlDep>,
    pub count: u32,
    /// The modes the run was in at the uses (tex.web § 211).
    pub mode: crate::engine::mode::Modes,
    /// The group level at the first use; 0 for one a package cache replays.
    pub depth: u16,
    /// The call read tokens before it ran, so a catcode change it makes (as `\url`'s) cannot reach it.
    #[serde(default)]
    pub tokenized: bool,
}

impl Expansion {
    /// The use met `n` times more, in `mode` under `cds`.
    pub fn again(&mut self, n: u32, mode: crate::engine::mode::Modes, cds: &[ControlDep]) {
        (self.count, self.mode) = (self.count.saturating_add(n), self.mode.union(mode));
        // The conditions an undefined name was met under tell a possible error from a certain one.
        if !self.meaning.undefined() {
            keep_common(&mut self.cds, cds);
        }
    }
}

/// A site met again depends on what governs every run of it, as its vertex does.
pub fn keep_common(cds: &mut Vec<ControlDep>, again: &[ControlDep]) {
    cds.retain(|c| again.contains(c));
}

/// How a `\usepackage`-family [`Load`] turned out: read, skipped by
/// configuration, already loaded, or never found.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum LoadStatus {
    Read,
    NotFollowed,
    Skipped,
    AlreadyLoaded,
    /// Already loaded, and the package's own key handler ran on the request's options (`\ProcessKeyOptions`).
    Reconfigured,
    TooDeep,
    NotFound,
    Unreadable,
    CaseMismatch {
        on_disk: Sym,
    },
}

impl LoadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            LoadStatus::Read => "read",
            LoadStatus::NotFollowed => "not-followed",
            LoadStatus::Skipped => "skipped",
            LoadStatus::AlreadyLoaded | LoadStatus::Reconfigured => "already-loaded",
            LoadStatus::TooDeep => "too-deep",
            LoadStatus::NotFound => "not-found",
            LoadStatus::Unreadable => "unreadable",
            LoadStatus::CaseMismatch { .. } => "case-mismatch",
        }
    }
}

/// `\usepackage`, `\documentclass`, `\input`, `\include`, `\RequirePackage`.
/// [`Facts::loads`] holds one per site, with its [`LoadStatus`].
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Load {
    pub name: String,
    pub kind: LoadKind,
    pub options: Vec<String>,
    pub span: Span,
    pub by: Option<Sym>,
    pub file: Option<FileId>,
    pub path: Option<String>,
    pub status: LoadStatus,
    /// `\usepackage{p}[2020/01/01]`: the oldest release that will do.
    pub required: Option<String>,
    /// `\ProvidesPackage{p}[2019/01/01 v1.0 …]`: what the file says it is.
    pub provided: Option<String>,
    /// Nesting depth of the load, for the dependency tree.
    pub depth: u16,
    /// Made on every path: no undecided conditional encloses it.
    pub certain: bool,
    /// The user's call the load happened under (`\usetikzlibrary{calc}` for `tikzlibrarycalc.code.tex`).
    pub call: Option<Span>,
}

/// The parts of a message's text or a link's target that a project file spells: where each begins and ends, and its first token.
/// The rest is a library's or unknown.
pub type Typed = Box<[(u32, u32, Span)]>;

/// Anything named that is not itself a control sequence: labels, citations,
/// environment delimiters, hook names, identification banners, messages.
/// Tagged by [`OccKind`]. Part of [`Facts::occurrences`].
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Occurrence {
    pub kind: OccKind,
    pub key: String,
    pub detail: Option<String>,
    /// Where it stands: the file's call (a reference or an accent: its innermost command),
    /// or the key's own text for a key from a written line.
    pub span: Span,
    /// Where `span` was reached from: the call that expanded the target, or the `\write` that declared the key.
    pub expanded: Option<Span>,
    /// The call read straight from a running file: the site a key built in a macro body belongs to.
    pub call: Option<(Sym, Span)>,
    /// The innermost command of `call`'s text it came from: a `\begin` in the call's braced argument.
    pub site: Option<(Sym, Span)>,
    pub package: Option<Sym>,
    pub node: NodeId,
    /// The sectioning unit this stands in, or `None` before the first one.
    pub section: Option<Rc<str>>,
    /// Whether every run reaches it: not on one of several paths, nor after a mode widening.
    pub certain: bool,
    /// Where a message's text was written: the start of each run of its tokens read from a project file, one
    /// per line. An error that tokens stored earlier raise later (a key list `\pgfkeys` runs at the group's
    /// end) points back there.
    pub written: Box<[Span]>,
    pub typed: Typed,
    /// Where the call's own text spells the key, at or after `span`: its first character and the delimiter
    /// closing the argument the run read it from. `None` for a key the text does not spell (built in a macro body).
    #[serde(default)]
    pub arg: Option<(Span, Span)>,
}

/// A number and the letters set right after it, as the run typeset them
/// (tex.web § 1034: both are characters of one word).
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Quantity {
    pub number: String,
    pub unit: String,
    /// The first digit.
    pub span: Span,
    /// The last digit.
    pub number_end: Span,
    /// The first character of the unit.
    pub unit_span: Span,
    /// The control sequence the file called where the unit was set.
    pub via: Option<Sym>,
    /// The files the macro bodies running at the number live in.
    pub within: Rc<[FileId]>,
    /// Set on every run: no undecided conditional or split path around it.
    pub certain: bool,
}

/// A color the run defined, read off the `\color@⟨name⟩` macro xcolor stores it in (xcolor § 2.5).
/// `\definecolor`, `\providecolor`, `\colorlet` and `\definecolorset` all end there.
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct ColorDef {
    pub name: String,
    /// The part of `name` the document wrote: `comments` for `xlst@colors@lst@comments` from `\lstcolorlet{comments}`.
    pub shown: String,
    /// The definition `\let`s another color: `\colorlet` given exactly a defined color's name.
    pub alias: bool,
    /// The color as xcolor stored it, in a core model (`\XC@coremodel`). `None` when satex could not read the macro.
    pub value: Option<crate::engine::value::Colors>,
    /// The model and spec the document's call wrote, before xcolor converted them. `None` when no document call made it.
    pub declared: Option<(crate::engine::value::Model, String)>,
    /// Where the declared spec stands, for a finding that names it.
    pub spec_span: Option<Span>,
    /// Where the document's call stands, or the definition itself when a
    /// package made it.
    pub span: Span,
    /// The control sequence the file called: `\definecolor`, `\colorlet`.
    pub via: Option<Sym>,
    pub package: Option<Sym>,
    /// Whether every run reaches the definition.
    pub certain: bool,
}

/// An `\item` the document wrote that stepped its list's counter: the
/// `\@currentlabel` its `\refstepcounter` made, which `\ref` prints.
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ListItem {
    /// The `\item` call.
    pub span: Span,
    /// The counter `\@listctr` names: `enumi`.
    pub counter: String,
    /// Its value after the step: `[lo, hi]`, `None` when not a number.
    pub value: Option<(i64, i64)>,
    /// What `\ref` prints: the counter's representation expanded, `2`, `(b)`, `Step~2`.
    pub label: String,
    /// Whether every run made it.
    pub certain: bool,
}

/// A color named by a `\csname\color@⟨name⟩\endcsname` the run formed. xcolor reaches every color through it (xcolor § 2.5).
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct ColorUse {
    pub name: String,
    /// What the name was formed for ([`CsnameRole::Use`] for `\color`).
    pub role: CsnameRole,
    /// Whether the color was defined when the run reached the name.
    pub defined: bool,
    /// Where the document's call stands.
    pub span: Span,
    /// Where the document's call that formed the name starts.
    #[serde(default)]
    pub call: Option<Span>,
    pub via: Option<Sym>,
    pub package: Option<Sym>,
    pub certain: bool,
}

named_enum! {
    /// What a `\pdfcolorstack` does to its stack (pdfTeX manual, § 4.19).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
    pub enum StackOp {
        Push => "push",
        Pop => "pop",
        Set => "set",
        Current => "current",
    }
}

/// One `\pdfcolorstack` the run executed. [`crate::linter::pdf`] balances pushes against pops, as it does `q` against `Q`.
#[derive(PartialEq, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct ColorStack {
    /// The stack number, `None` when the run could not decide it.
    pub stack: Option<i64>,
    pub op: StackOp,
    pub span: Span,
    pub certain: bool,
}

/// The font in force at a moment of the run (fntguide § 2): the macros `\selectfont` reads and the
/// loaded font. [`Facts`] keeps one row per distinct state; [`Spot`] points at it.
#[derive(Clone, Default, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct FontState {
    /// `\cf@encoding`.
    pub encoding: Rc<str>,
    /// `\f@family`.
    pub family: Rc<str>,
    /// `\f@series`.
    pub series: Rc<str>,
    /// `\f@shape`.
    pub shape: Rc<str>,
    /// `\f@size`.
    pub size: Rc<str>,
    /// `\current@color`: the driver code the run's color selection set.
    pub color: Rc<str>,
    /// `\current@page@color`: the driver code `\pagecolor` set (pdftex.def), empty before.
    pub page: Rc<str>,
    /// `\languagename`: whose conventions (quotation marks) the text follows, empty without babel.
    pub language: Rc<str>,
    /// `\the\font`, 0 for none, `u16::MAX` where the run does not know it: the metrics [`crate::analysis::machine::Analysis::fonts`] names.
    /// NFSS says what the document asked for, this what the engine loaded.
    pub font: u16,
    /// A period adds no sentence space (tex.web § 1044: its `\sfcode` is known and below 2000). `\frenchspacing`
    /// sets 1000, amsgen's one 1006.
    pub french: bool,
}

impl FontState {
    /// `OT1/cmr/m/it/10`, the shape as fntguide § 2 writes it.
    pub fn nfss(&self) -> String {
        format!("{}/{}/{}/{}/{}", self.encoding, self.family, self.series, self.shape, self.size)
    }
}

/// A character the run typeset outside package code, with its token's place and modes (tex.web § 211).
/// Recorded before the ligature program, so `--` is still two characters.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Spot {
    pub span: Span,
    /// Index into [`crate::analysis::machine::Analysis::font_states`], 0 when unknown. A `u16` keeps the struct at 16 bytes.
    pub font_state: u16,
    pub modes: crate::engine::mode::Modes,
    /// Whether a non-character came right before it, so no ligature joins it (tex.web § 1034).
    pub broken: bool,
    /// Whether a box began, ended or was placed since the character before it. Characters stay in
    /// TeX's set order, so they may not sit side by side on the page.
    pub apart: bool,
    /// Whether every run sets it: no undecided conditional or mode widening around it.
    pub certain: bool,
}

/// What was too wide: a paragraph's line, an `\hbox to`, a box or rule
/// set in a paragraph that is wider than its lines, or a part of a paragraph
/// without a breakpoint, by at least the excess, where the lines are not followed.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Wide {
    Line,
    Box,
    Content,
    Part,
}

/// The visits to one place, merged: the most that an exact visit with all
/// widths known packed too wide, `unsure` once some visit was not known.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Overfull {
    /// How many lines or boxes one visit made too wide.
    pub count: u32,
    /// By how much the widest is too wide.
    pub excess: crate::engine::value::Scaled,
    /// The width it had to fit.
    pub target: crate::engine::value::Scaled,
    /// Some visit was not surely overfull.
    pub unsure: bool,
    /// How many visits there were. A run that left the place alone keeps the same count, so a later run can reuse its entry.
    pub visits: u32,
}

/// Every character the run typeset outside package code, in order, with its source position.
/// The typographic lints read it.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Text {
    pub chars: crate::fixed::Letters,
    /// One per character of `chars`, in the same order.
    pub at: crate::fixed::Chunked<Spot>,
    /// Character ranges drawn over with a rule's color (`\colorbox`'s `\color@block`), with its font
    /// state, or `None` when a literal or special drew it. Innermost first.
    pub backgrounds: Vec<(u32, u32, Option<u16>)>,
    /// The output routine drew a page background or watermark: the page under the text may not be white.
    pub page_drawn: bool,
    /// Where a character's overhang stops: after `\/` (tex.web § 1113) or at a paragraph's end, as the characters before, ascending.
    pub closed: Vec<u32>,
    /// Where `\par` ended a paragraph, as the number of characters set
    /// before it, ascending.
    pub pars: Vec<u32>,
    /// Where a paragraph began (tex.web § 1091): the characters before it, and the user's command that began it.
    /// Keys read later belong to the paragraph.
    pub par_starts: Vec<(u32, Span)>,
    /// The `pars` ends a `\penalty` of at least 10000 follows: no page break may part the paragraph from what comes next.
    pub kept: Vec<u32>,
    /// The `pars` ends of a paragraph set between rigid `\leftskip` and `\rightskip`, ascending ([`Text::justified`]).
    #[serde(default)]
    pub rigid: Vec<u32>,
    /// The `pars` ends that only some path made: there the paragraph may go on.
    pub open: Vec<u32>,
    /// For a character set under an undecided conditional: its index, the
    /// outermost conditional's node and the number of the arm. One several arms set
    /// is listed once per arm.
    pub arms: Vec<(u32, crate::engine::env::NodeId, u32)>,
    /// Characters a loop set again, so any number of times, ascending.
    pub repeats: Vec<u32>,
    /// For a character that stands for a number `\the` spelled whose value is
    /// not one: its index and the values, ascending.
    #[serde(default)]
    pub numbers: Vec<(u32, crate::engine::value::Num)>,
    /// Characters a discretionary hyphen may precede (tex.web § 923), ascending.
    pub hyphens: Vec<u32>,
    /// Of `hyphens`, those of a paragraph whose lines are known where no line ends, ascending.
    #[serde(default)]
    pub passed: Vec<u32>,
    /// How many characters [`crate::engine::hyph`] has looked at.
    pub hyphenated: u32,
    /// One per character: the innermost place in the user's files that read it (the call site, not the macro body).
    pub site: crate::fixed::Chunked<Span>,
    /// Character ranges (start, end) of boxes placed on a list or shipped,
    /// so their text reaches the page.
    pub placed: Vec<(u32, u32)>,
    /// Character ranges of boxes lost unused (tex.web § 283). Not on the page unless also `placed`.
    pub dropped: Vec<(u32, u32)>,
    /// Character ranges set into a box register. On the page only if also `placed`.
    #[serde(default)]
    pub boxed: Vec<(u32, u32)>,
    /// Character ranges (start, end) set in an `\insert` (a footnote's text): the page
    /// places them at its foot, not where they were set.
    pub inserts: Vec<(u32, u32)>,
    /// Rules set between characters (tex.web § 463): the characters before each, its kind, where the document
    /// asks for it (the rule's own token typed there, else the call in its file that led to it),
    /// and the [`Text::align`] marks before it (orders a `\bottomrule` before its alignment's end).
    pub rules: Vec<(u32, Rule, Span, u32)>,
    /// Alignment parts (`\halign`, a `tabular`), `\hbox to` boxes and leaders in the line, as the characters before each.
    pub align: Vec<(u32, Align)>,
    /// Characters the current font has no glyph for (tex.web § 1036): the characters before, where the
    /// document wrote it, its code and the [`Spot::font_state`]. Nothing is set for them, so they have no
    /// entry in [`Text::chars`].
    #[serde(default)]
    pub lost: Vec<(u32, Span, u32, u16)>,
    /// For a character set in math mode: its index and the math code
    /// (`\mathcode`: class, family and slot) it was set with, ascending.
    pub math: Vec<(u32, u16)>,
    /// For a character `\accent` set an accent over (tex.web § 1123): its index and the accent's
    /// slot in the font, ascending.
    pub accents: Vec<(u32, u16)>,
    /// Where an `\unskip` took a space off the list (§ 1105), as the characters before. See [`Text::taken`].
    pub unskips: Vec<u32>,
    /// The spaces that stayed a word space although a period stands before them and its `\sfcode` asks for more: a
    /// capital came before the period (tex.web § 1034), typed or from a macro.
    #[serde(default)]
    pub held: Vec<u32>,
    /// The space tokens of the document a macro skipped on the way to an undelimited argument
    /// (tex.web § 393), so none was set: the characters before each, and where it stands.
    #[serde(default)]
    pub eaten: Vec<(u32, Span)>,
    /// For a paragraph's first character: the `\parskip` width (sp), when one value.
    pub skips: Vec<(u32, crate::engine::value::Scaled)>,
    /// For a paragraph's first character: how lines are set there.
    pub shapes: Vec<(u32, Shape)>,
    /// For a paragraph's first character: what stood before it, and `\parindent`.
    pub indents: Vec<(u32, Indent)>,
    /// Where `\shipout` sent a page: the characters before it, ascending, its place in the user's files,
    /// and whether every path ships it.
    pub pages: Vec<(u32, Span, bool)>,
    /// Where a page passed another `\vsize` while pages break only where forced (`analysis.assume_forced_page_breaks`):
    /// `true` when the shortest page surely has passed it, else it may have. Then the pages shipped before it.
    /// Only added to: a sure one stands for the first such row that may have been ([`Text::filled`]).
    pub fills: Vec<(u32, bool, u32)>,
    /// Pages, by pages shipped before, with no upper bound on their length.
    pub open_pages: Vec<u32>,
    /// Character ranges of boxes framed by rules on a box with no text of its own (`\fbox`).
    pub frames: Vec<(u32, u32)>,
    /// Character ranges of boxes placed under a matrix `\pdfsetmatrix` set (`\rotatebox`, `\scalebox`):
    /// its `a b c d` in thousandths (pdfTeX manual § 8.9.9).
    #[serde(default)]
    pub poses: Vec<(u32, u32, [i32; 4])>,
    /// Where a paragraph's lines broke with all parameters known (tex.web § 815), and the parameters read.
    #[serde(default)]
    pub breaks: Vec<(u32, crate::engine::linebreak::Params)>,
    /// Where lines of paragraphs outside any horizontal list end, as the run's breaker made them ([`crate::plugins::typeset::lines`]).
    #[serde(default)]
    pub lines: Vec<(u32, LineEnd)>,
}

/// A record of [`Text::lines`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LineEnd {
    /// A line ends, at glue, a penalty or the paragraph's end.
    Line,
    /// A line ends at a discretionary hyphen (§ 1035 `pre_break`).
    Hyphen,
    /// The run did not follow the breaker here: the lines are not known.
    Unknown,
}

/// A paragraph's start: the width before its first character, and `\parindent` when one value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Indent {
    pub lead: crate::engine::mode::Dim,
    pub parindent: Option<crate::engine::value::Scaled>,
    /// How far lines start right of the margin: `\parshape`, `\leftskip`. Any length where `\hangindent` or an unknown value decides.
    pub margin: crate::engine::mode::Dim,
}

/// How a paragraph's lines are set: their width and the glue at their ends (tex.web § 881). `None`: not known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Shape {
    pub width: Option<crate::engine::value::Scaled>,
    /// `\leftskip`, `\rightskip`, `\parfillskip`.
    pub skips: [Option<crate::engine::value::Glue>; 3],
    /// `\pretolerance`, `\tolerance`, `\emergencystretch`: the passes its lines break in (tex.web § 863).
    pub passes: Option<[i64; 3]>,
}

impl Shape {
    /// How the lines sit between the margins, from which side may stretch.
    pub fn just(&self) -> &'static str {
        match self.skips.map(|g| g.map(|g| g.stretch.amount > 0)) {
            [Some(true), Some(true), _] => "center",
            [Some(false), Some(true), _] => "left",
            [Some(true), Some(false), _] => "right",
            [Some(false), Some(false), _] => "justified",
            _ => "unknown",
        }
    }
}

/// Alignment begin, cell, row and end; a set-width box in a line (a TOC's `\numberline`); and leaders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Align {
    Begin,
    Cell,
    Row,
    End,
    /// An `\hbox to` this width (sp).
    BoxTo(crate::engine::value::Scaled),
    BoxEnd,
    Leaders,
    /// A forced line break in a paragraph (`\\`, `\newline`: a penalty of -10000).
    Break,
    /// Infinitely stretching glue (`\hfil`, `\hss`, `\hspace{\fill}`): it sets how the rest of a box or cell sits.
    Fill(crate::engine::value::Glue),
    /// Other glue that may stretch or shrink: in a line (`false`, an `\hskip`) or
    /// between lines (`true`, `\vfill`, a `\vskip` with `plus`).
    Glue(crate::engine::value::Glue, bool),
    /// `\parskip` before a paragraph, when it may stretch or shrink.
    ParSkip(crate::engine::value::Glue),
    /// A math script begins (`^`: true, `_`: false), and ends.
    Script(bool),
    ScriptEnd,
    /// `\eqno` (`false`) or `\leqno` (`true`): the equation's number follows, set at the margin.
    EqNo(bool),
    /// `\limits` (`true`) or `\nolimits` (`false`) after an operator (tex.web § 1159).
    Limits(bool),
    /// A paragraph of this line width (sp) in an alignment's cell (a `p` column's), and its end.
    Par(crate::engine::value::Scaled),
    ParEnd,
}

/// A glue's spec as TeX shows it: `0.0pt plus 1.0fill`.
fn spec(g: crate::engine::value::Glue) -> String {
    crate::engine::value::Value::Glue(g).render()
}

impl Align {
    pub fn name(self) -> String {
        match self {
            Align::Begin => "begin".into(),
            Align::Cell => "cell".into(),
            Align::Row => "row".into(),
            Align::End => "end".into(),
            Align::BoxTo(width) => format!("box {:.2}", width as f64 / crate::engine::value::UNIT as f64),
            Align::BoxEnd => "boxend".into(),
            Align::Leaders => "leaders".into(),
            Align::Break => "break".into(),
            Align::Fill(g) => format!("fill {}", spec(g)),
            Align::Glue(g, vertical) => format!("{} {}", if vertical { "vskip" } else { "hskip" }, spec(g)),
            Align::ParSkip(g) => format!("parskip {}", spec(g)),
            Align::Script(sup) => (if sup { "sup" } else { "sub" }).into(),
            Align::ScriptEnd => "scriptend".into(),
            Align::EqNo(left) => (if left { "leqno" } else { "eqno" }).into(),
            Align::Limits(on) => (if on { "limits" } else { "nolimits" }).into(),
            Align::Par(width) => format!("par {:.2}", width as f64 / 65536.0),
            Align::ParEnd => "parend".into(),
        }
    }
}

/// A rule [`Text::rules`] keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Rule {
    /// A thin `\vrule`: a table's `|`.
    Vertical,
    /// An `\hrule`: `\hline`, a line across.
    Horizontal,
    /// A `\vrule` wider than 1pt: a bar in the line (`\rule{1cm}{2pt}`),
    /// its width and its height plus depth (sp), 0 where the run did not know it.
    Bar(crate::engine::value::Scaled, crate::engine::value::Scaled),
}

impl Rule {
    /// How the typeset text shows it.
    pub fn glyph(self) -> &'static str {
        match self {
            Rule::Vertical => "│",
            Rule::Horizontal => "―",
            Rule::Bar(..) => "▬",
        }
    }
}

/// Characters set one after the other in one font state, so in one font and color.
pub struct Run {
    /// Their indexes in [`Text::at`].
    pub at: std::ops::Range<usize>,
    pub chars: String,
    /// [`Spot::font_state`] of each.
    pub font_state: u16,
}

impl Text {
    /// What unknown character `i` stands for: the values of a number (`⟨2 or more⟩`), else `⟨?⟩`.
    pub fn unknown_at(&self, i: u32) -> String {
        let number = self.numbers.iter().find(|(at, _)| *at == i);
        number.map_or("⟨?⟩".into(), |(_, n)| n.shown(false))
    }

    /// The text in runs of one font state, in order, so font-only queries run once per run.
    pub fn runs(&self) -> impl Iterator<Item = Run> {
        let mut start = 0;
        std::iter::from_fn(move || {
            let font_state = self.at.get(start)?.font_state;
            let n = self.at.iter_from(start).take_while(|s| s.font_state == font_state).count();
            let at = start..start + n;
            start = at.end;
            Some(Run { chars: self.chars.chars().skip(at.start).take(n).collect(), at, font_state })
        })
    }

    /// The [`Text::fills`] there are: one that may have been moves to where it surely was.
    pub fn filled(&self) -> Vec<(u32, bool, u32)> {
        let mut out: Vec<(u32, bool, u32)> = Vec::new();
        for &fill in &self.fills {
            if let Some(k) = out.iter().position(|f| fill.1 && !f.1 && f.2 == fill.2) {
                out.remove(k);
            }
            out.push(fill);
        }
        out
    }

    /// The characters before each end of a paragraph, an alignment's cell or a line broken by force, ascending: what
    /// follows stands on a line or in a cell of its own.
    pub fn line_starts(&self) -> Vec<u32> {
        use Align::{Begin, Break, Cell, End, ParEnd, Row};
        let marks = self.align.iter().filter(|m| matches!(m.1, Begin | Cell | Row | End | Break | ParEnd));
        let mut out: Vec<u32> = self.pars.iter().copied().chain(marks.map(|m| m.0)).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// How many characters `counts` takes the body sets in justified paragraphs, a footnote or box in one as part of it.
    pub fn justified(&self, counts: impl Fn(usize) -> bool) -> usize {
        let from = |end: u32| match self.pars.partition_point(|&p| p < end) {
            0 => 0,
            k => self.pars[k - 1],
        };
        let set = |end: u32| {
            (from(end) as usize..).zip(self.at.iter_from(from(end) as usize).take((end - from(end)) as usize))
        };
        let horizontal = |(i, s): &(usize, &Spot)| s.modes == crate::engine::mode::Modes::HORIZONTAL && counts(*i);
        self.rigid.iter().map(|&end| set(end).filter(horizontal).count()).sum()
    }

    /// How many rows it holds besides its characters.
    pub fn marks(&self) -> usize {
        self.backgrounds.len()
            + self.closed.len()
            + self.pars.len()
            + self.par_starts.len()
            + self.kept.len()
            + self.rigid.len()
            + self.open.len()
            + self.placed.len()
            + self.dropped.len()
            + self.boxed.len()
            + self.inserts.len()
            + self.rules.len()
            + self.align.len()
            + self.skips.len()
            + self.shapes.len()
            + self.indents.len()
            + self.pages.len()
            + self.fills.len()
            + self.open_pages.len()
            + self.frames.len()
            + self.poses.len()
            + self.breaks.len()
            + self.lines.len()
            + self.accents.len()
            + self.unskips.len()
            + self.held.len()
            + self.eaten.len()
    }

    /// The spaces an `\unskip` took. A space set again right there (the kernel does so around an italic correction) is the one taken.
    pub fn taken(&self) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        let (mut chars, mut seen) = (self.chars.chars(), 0);
        for at in self.unskips.chunk_by(|a, b| a == b) {
            let to = at[0];
            // the spaces right before it, the last first
            let before: Vec<char> = chars.by_ref().take((to - seen) as usize).collect();
            seen = to;
            let spaces = before.iter().rev().take_while(|c| **c == ' ').count() as u32;
            let from = to - spaces.min(at.len() as u32);
            let again = from < to && chars.clone().next() == Some(' ');
            out.extend(from + u32::from(again)..to + u32::from(again));
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    pub fn len(&self) -> usize {
        self.at.len()
    }
}

named_enum! {
    /// How sure the interpreter is about what it saw, carried by [`Diagnostic::severity`].
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
    pub enum Severity {
        Info => "info",
        Warning => "warning",
        /// The analysis widened here. Widening and undecided conditionals keep satex sound; they are not failures.
        Imprecision => "imprecision",
        /// A construct satex cannot follow yet (an unknown primitive, a scan past its end, a missed budget).
        /// What follows may be wrong.
        Unsupported => "unsupported",
        /// An assumption the run made where it could not follow every run (a loop ends, a file closes its groups).
        /// Sound if it holds.
        Assumption => "assumption",
    }
}

/// Assumption rows about the run's surroundings, set in satex.yaml. Findings are stated under them.
pub const PREMISES: [&str; 10] = [
    "kernel-assumed",
    PREAMBLE,
    "clock-assumed",
    "stubbed",
    "forced-page-breaks",
    "page-one-arm",
    "position-assumed",
    "random-assumed",
    "assumed-compiles",
    "expected-load",
];

/// Assumption rows whose doubt a typed unknown value carries on: digits read whole stay unknown wherever read.
pub const CARRIED: [&str; 1] = ["digits-read-as-one-token"];

/// Why what the run did after a row may not be what TeX does
/// ([`Diagnostic::rest`]), the weaker reason first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Rest {
    /// The run assumed state it could not follow: sound if that holds.
    Assumed,
    /// The run could not follow TeX: what follows may be the gap's echo.
    Gap,
}

/// One message for the user, with its [`Severity`] and [`Span`]. Read by `satex lint` and `query diagnostics`.
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    #[serde(with = "crate::fixed::leaked")]
    pub code: crate::fixed::Str,
    pub message: String,
    pub span: Span,
    /// How many times the run raised it: identical diagnostics at one place
    /// are one row.
    pub count: u32,
    /// The innermost place in the user's files that led here: `span` itself if it is one. An error of the engine
    /// stands where the document was.
    pub origin: Option<Span>,
    /// Where the group or formula that an error closes began.
    #[serde(default)]
    pub opened: Option<Span>,
    /// How many [`Occurrence`]s the run had recorded when it first raised
    /// this: its place in run order among them.
    pub after: usize,
    /// How many [`Facts::expansions`] rows there were then: a use met first at that index or behind it came later.
    pub uses: usize,
}

/// Codes of code the run did not follow: what it would have written there is unknown. A call
/// summarized by its effect runs no body, so writes none of its output.
pub const SKIPS: &[&str] = &[
    "undecided-condition",
    "undecided-number",
    "undecided-kind",
    "paths-budget",
    "site-forks-widened",
    "recursion-widened",
    "region-skipped",
    "fault-contained",
    "call-summarized",
    "call-learned-effect",
    "joined-code-may-define",
];

/// Codes of code TeX runs and the run knew none of: with such a row it did not follow all of the document.
pub const NOT_RUN: [&str; 2] = ["unknown-text-run", "unknown-token-list"];

/// The preamble of a file that is no document of its own, read by no document found ([`LACKS`]).
pub const PREAMBLE: &str = "preamble-unknown";

/// A command or environment nobody defines in a file whose preamble is unknown ([`PREAMBLE`]): the preamble may, so what
/// it does, and any error behind it, is unknown.
pub const UNKNOWN_COMMAND: &str = "command-unknown";

/// Codes of a part of the document the run lacks: a file it did not read, or did not find.
pub const LACKS: [&str; 5] = ["file-not-read", "unresolved-input", "unresolved-package", "unresolved-class", PREAMBLE];

/// Whether all the run does after a row rests on it: no later finding is certain.
/// Gaps, and assumptions standing in for state no value carries.
pub fn rest(severity: Severity, code: &str) -> Option<Rest> {
    match severity {
        Severity::Unsupported => Some(Rest::Gap),
        // the run follows TeX exactly under it, but the errors hold only if the document agrees
        Severity::Assumption if code == PREAMBLE => Some(Rest::Assumed),
        Severity::Assumption if !PREMISES.contains(&code) && !CARRIED.contains(&code) => Some(Rest::Assumed),
        _ => None,
    }
}

/// Whether a row of this severity and code marks its path as approximated:
/// what the path raises until it is the only one again is not certain.
pub fn approximates(severity: Severity, code: &str) -> bool {
    match severity {
        Severity::Imprecision | Severity::Unsupported => true,
        Severity::Assumption => !PREMISES.contains(&code),
        Severity::Info | Severity::Warning => false,
    }
}

impl Diagnostic {
    /// [`rest`] of this row.
    pub fn rest(&self) -> Option<Rest> {
        rest(self.severity, self.code)
    }
}

/// A row with source places, each writable. Two runs that differ by an edit hold such rows alike,
/// apart from places on the edited lines ([`crate::analysis::machine::Since`]).
pub trait Placed {
    fn places(&mut self, f: &mut dyn FnMut(&mut Span));
}

impl Placed for Expansion {
    fn places(&mut self, f: &mut dyn FnMut(&mut Span)) {
        f(&mut self.span);
    }
}

impl Placed for Definition {
    fn places(&mut self, f: &mut dyn FnMut(&mut Span)) {
        f(&mut self.span);
    }
}

impl Placed for Load {
    fn places(&mut self, f: &mut dyn FnMut(&mut Span)) {
        std::iter::once(&mut self.span).chain(&mut self.call).for_each(f);
    }
}

impl Placed for Diagnostic {
    fn places(&mut self, f: &mut dyn FnMut(&mut Span)) {
        std::iter::once(&mut self.span).chain(&mut self.origin).chain(&mut self.opened).for_each(f);
    }
}

impl Placed for Occurrence {
    fn places(&mut self, f: &mut dyn FnMut(&mut Span)) {
        let Occurrence { span, expanded, call, site, written, arg, .. } = self;
        (std::iter::once(span)
            .chain(expanded)
            .chain(written.iter_mut())
            .chain(call.iter_mut().chain(site).map(|c| &mut c.1)))
        .for_each(&mut *f);
        arg.iter_mut().flat_map(|(a, b)| [a, b]).for_each(f);
    }
}

/// What a run observed: [`Definition`]s, [`Expansion`]s, [`Occurrence`]s and
/// [`Load`]s, which every query and lint reads.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
/// The long record lists are [`crate::fixed::Chunked`]: a checkpoint shares them.
pub struct Facts {
    #[serde(with = "crate::util::seen::flat")]
    pub defs: Seen<crate::fixed::Chunked<Definition>, { seen::DEFINITIONS }>,
    /// What each package or class file read and wrote while it was loaded, in the order they ended
    /// ([`crate::analysis::footprint`]). A file loaded inside another has its own row, before it.
    #[serde(default)]
    pub touched: Seen<Vec<(crate::engine::tex::FileId, crate::engine::env::Touched)>, { seen::FOOTPRINTS }>,
    /// The run's last path ran `\end` (tex.web § 1054), not off the end of its input.
    #[serde(default)]
    pub job_ended: bool,
    /// The files `\write` handed lines to, as `\openout` named them.
    pub written_files: std::collections::BTreeSet<String>,
    /// The files `\openin` or `\pdffilesize` looked for and did not find: what an installation that has them would read.
    pub absent: std::collections::BTreeSet<String>,
    /// The project's files the document names that a run missing the end never read.
    /// A run reaching the end leaves out what the document says (`\iffalse`, `comment`).
    #[serde(default)]
    pub unread: std::collections::BTreeSet<std::path::PathBuf>,
    /// The paths found: a copy of the installation (the playground's) must hold them too.
    #[serde(default)]
    pub found: std::collections::BTreeSet<String>,
    /// Files whose bytes the run read raw (`\read`, `\pdfmdfivesum file`): their comments reach the run.
    #[serde(default)]
    pub raw_read: std::collections::BTreeSet<String>,
    /// What each command was seen to read: `{}` mandatory, `[]` optional, `*` star. Observed, not declared.
    pub shapes: crate::fixed::HashMap<Sym, String>,
    /// What TeX read each token of the user's files as, joined over the run ([`crate::analysis::roles::Ty`]).
    pub types: Seen<crate::fixed::LookupMap<Span, crate::analysis::roles::Ty>, { seen::TYPES }>,
    /// The font states where a length was scanned: what its `em` and `ex` mean there.
    pub length_fonts: Seen<crate::fixed::LookupMap<Span, Vec<u16>>, { seen::FONTS_OF_LENGTHS }>,
    /// Each expl3 variable a module function of the user's files made or set ([`crate::analysis::roles::VarKind::of_function`]).
    /// The conventions lints check names against it.
    pub vars: Vec<VarUse>,
    /// Where a non-letter became a letter or stopped being one (`\makeatletter`). Line 0 holds the letters a file opened with.
    pub letters: Seen<Vec<(crate::engine::tex::Span, char, bool)>, { seen::GROUPS }>,
    #[serde(with = "crate::util::seen::flat")]
    pub expansions: Seen<crate::fixed::Chunked<Expansion>, { seen::EXPANSIONS }>,
    pub loads: Vec<Load>,
    #[serde(with = "crate::util::seen::flat")]
    pub occurrences: Seen<crate::fixed::Chunked<Occurrence>, { seen::OCCURRENCES }>,
    /// Every `\pdfliteral` the run wrote, in order: what a picture draws.
    #[serde(with = "crate::util::seen::flat")]
    pub literals: Seen<crate::fixed::Chunked<Literal>, { seen::LITERALS }>,
    pub diagnostics: Seen<Vec<Diagnostic>, { seen::DIAGNOSTICS }>,
    /// Where code was not followed ([`SKIPS`]), each time: the count of occurrences then, in
    /// order. A row says only its first time ([`Diagnostic::after`]); a site skipped again later
    /// skips code there too.
    #[serde(default)]
    pub skips: Seen<Vec<usize>, { seen::DIAGNOSTICS }>,
    /// What each `\csname` site formed its control sequence for, at its first run.
    pub csnames: Seen<crate::fixed::HashMap<Span, CsnameRole>, { seen::CSNAMES }>,
    /// Per first character the user typed into a `\csname` name, the prefix the code put before it
    /// (`pgf@sh@ns@` for a node, `r@` for a label). Completion offers names with that prefix.
    pub slots: Seen<crate::fixed::HashMap<Span, String>, { seen::CSNAMES }>,
    /// `\begingroup … \endgroup` read from a user's file over several lines: where each opened and closed.
    pub groups: Seen<Vec<(Span, Span)>, { seen::GROUPS }>,
    /// Real `\errmessage`s the run reached, attributed to every name on the call stack (`explain` filters by name).
    /// Deduplicated by name, text and context.
    pub raised: Seen<Vec<RaisedError>, { seen::DIAGNOSTICS }>,
    /// The modes each space token was read in outside package code
    /// (tex.web § 1043: glue in horizontal mode, nothing otherwise).
    pub spaces: Seen<crate::fixed::HotMap<Span, crate::engine::mode::Modes>, { seen::SPACES }>,
    /// Spaces whose glue a character, box or rule followed, so it shows (not taken by § 816 or § 1105).
    pub kept_spaces: Seen<crate::fixed::HotMap<Span, ()>, { seen::SPACES }>,
    /// The document's commands whose code ran `\par` (tex.web § 1094), e.g. `\section` via `\@startsection`.
    #[serde(default)]
    pub paragraph_enders: Seen<crate::fixed::HashSet<Sym>, { seen::GROUPS }>,
    /// Per document call (its name and place), each macro taking arguments it formed with `\csname` and read
    /// whose name holds a key the call's text gives: the keys a setter looked up (`\hypersetup{colorlinks}`
    /// reads `\KV@Hyp@colorlinks`). Made when the run ends.
    #[serde(default)]
    pub reads: Seen<Vec<(Sym, Span, Sym)>, { seen::READS }>,
    /// What TeX packs wider than its target (tex.web §§ 664-666), keyed by the user's call that ended it and the [`Wide`] kind.
    #[serde(default)]
    pub overfull: Seen<crate::fixed::HashMap<(Span, Wide), Overfull>, { seen::OVERFULL }>,
    /// Every conditional the run evaluated outside package code.
    pub conditionals: Seen<Vec<Conditional>, { seen::GROUPS }>,
    /// Numbers with letters set right after them, outside package code.
    pub quantities: Seen<Vec<Quantity>, { seen::QUANTITIES }>,
    /// The colors the run defined, in order.
    #[serde(with = "crate::fixed::flat")]
    pub colors: crate::fixed::Chunked<ColorDef>,
    /// Every `\item` of the document's files that stepped a list counter, in order.
    pub items: Vec<ListItem>,
    /// Per label where its `\newlabel` was written: the counter its number was made of (`\@currentcounter`, empty
    /// where other code set the number or the kernel names none), and whether that counter's printer was
    /// redefined since `\begin{document}` (as `\appendix` does).
    #[serde(default)]
    pub label_counters: Vec<(String, String, bool)>,
    /// Every `\color@⟨name⟩` the run formed a control sequence for.
    #[serde(with = "crate::fixed::flat")]
    pub color_uses: crate::fixed::Chunked<ColorUse>,
    /// Every `\pdfcolorstack` the run executed, in order.
    pub color_stack: Vec<ColorStack>,
    /// Every character set outside package code, in order.
    pub text: Seen<Text, { seen::TEXT }>,
    /// Each line of the user's files a mouth read to its end, merged over every read: the
    /// comment column all of them had, the spaces all of them skipped.
    pub lines:
        Seen<crate::fixed::HashMap<(crate::engine::tex::FileId, u32), crate::engine::tex::LineRead>, { seen::LINES }>,
}

/// A conditional the run evaluated (tex.web §§ 487-510), merged over every
/// time it ran.
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Conditional {
    pub name: Sym,
    /// The `\if…`.
    pub at: Span,
    /// The `\else`s and `\or`s met.
    pub arms: Vec<Span>,
    /// The `\fi`, once met.
    pub fi: Option<Span>,
    /// The arms a decided test selected (0 the first, `None` none).
    pub taken: Vec<Option<u32>>,
    /// Whether some test was undecided, so that every arm ran.
    pub undecided: bool,
    /// Where the first undecided test ended: the first token after it.
    pub test_end: Option<Span>,
}

impl Conditional {
    pub fn new(name: Sym, at: Span) -> Self {
        Self { name, at, arms: Vec::new(), fi: None, taken: Vec::new(), undecided: false, test_end: None }
    }

    /// Adds what the later meeting `met` knows.
    pub fn merge(&mut self, met: &Self) {
        let arms: Vec<Span> = met.arms.iter().filter(|at| !self.arms.contains(at)).copied().collect();
        self.arms.extend(arms);
        let taken: Vec<Option<u32>> = met.taken.iter().filter(|arm| !self.taken.contains(arm)).copied().collect();
        self.taken.extend(taken);
        self.fi = met.fi.or(self.fi);
        self.undecided |= met.undecided;
        self.test_end = self.test_end.or(met.test_end);
    }
}

/// What a `\csname…\endcsname` was formed for, read off the command an
/// `\expandafter` held back while the name was formed (tex.web § 368).
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum CsnameRole {
    /// On its own: the control sequence is expanded or executed.
    Use,
    /// `\expandafter\def\csname…`: it is defined.
    Define { global: bool, expand: bool },
    /// `\expandafter\let\csname…`: it is made an alias of what follows.
    Let,
    /// `\expandafter\let\expandafter\x\csname…`: an alias is made of it.
    LetTo,
    /// `\expandafter\ifx\csname…\endcsname\relax`: it is tested for being
    /// undefined.
    Test,
}

impl Facts {
    /// The [`Spot::font_state`]s characters are set in. Who asks reads no more of the text than that.
    pub fn fonts_set(&self) -> crate::fixed::HashSet<u16> {
        seen::note(seen::FONTS_SET);
        let (mut states, mut last) = (crate::fixed::HashSet::default(), None);
        for state in self.text.unnoted().at.iter().map(|spot| spot.font_state) {
            if last.replace(state) != Some(state) {
                states.insert(state);
            }
        }
        states
    }

    /// Whether code the run did not follow ([`SKIPS`]) lies between occurrences `from` and `to`.
    pub fn skipped_between(&self, from: usize, to: usize) -> bool {
        let first = self.skips.partition_point(|&m| m < from);
        self.skips.get(first).is_some_and(|&m| m <= to)
            || self.diagnostics.iter().any(|d| SKIPS.contains(&d.code) && (from..=to).contains(&d.after))
    }

    /// Merges reads of lines: a comment column only where every read had
    /// one (the last of them), a skipped space only where every read skipped it.
    pub fn note_reads(&mut self, file: crate::engine::tex::FileId, reads: Vec<crate::engine::tex::LineRead>) {
        for read in reads {
            self.lines
                .entry((file, read.line))
                .and_modify(|r| {
                    r.comment = r.comment.zip(read.comment).map(|(a, b)| a.max(b));
                    r.skipped &= read.skipped;
                })
                .or_insert(read);
        }
    }

    /// The non-alphabetic characters that are letters at `file:line:col`.
    pub fn letters_at(&self, file: crate::engine::tex::FileId, line: u32, col: u32) -> Vec<char> {
        let mut out: Vec<char> = Vec::new();
        for (_, c, letter) in self.letters.iter().filter(|(s, ..)| s.file == file && (s.line, s.col) < (line, col)) {
            out.retain(|x| x != c);
            if *letter {
                out.push(*c);
            }
        }
        out
    }
}

/// Whether `name` holds the toggle `wanted`: its name behind the store's prefix (etoolbox's `etb@tgl@⟨name⟩`).
pub fn toggle_named(name: &str, wanted: &str) -> bool {
    !wanted.is_empty() && name.strip_suffix(wanted).is_some_and(|head| head.is_empty() || head.ends_with('@'))
}

/// The conditionals a user-given name may mean, by LaTeX's conventions: the name, the `\\newif` switch
/// `\\ifname`, and the switches the option `name` sets via its handler `\\ds@name` (read from its
/// definitions, as `\\ProcessOptions` lets it to `\\relax`).
pub fn switches_named<'a>(
    interner: &crate::engine::tex::Interner,
    defs: impl Iterator<Item = &'a Definition>,
    wanted: &str,
) -> Vec<(String, String)> {
    let mut out = vec![
        (wanted.to_string(), String::new()),
        (format!("if{wanted}"), format!("the switch `\\newif` makes for `{wanted}`")),
    ];
    let Some(handler) = interner.lookup(&format!("ds@{wanted}")) else { return out };
    let bodies = defs.filter(|d| d.name == handler).filter_map(|d| d.mac.as_deref());
    for t in bodies.flat_map(|m| m.replacement_text.iter()) {
        let Some(name) = t.cs().map(|s| interner.name(s)) else { continue };
        let stem = name.strip_suffix("true").or_else(|| name.strip_suffix("false"));
        if let Some(stem) = stem.filter(|s| !s.is_empty()) {
            let switch = format!("if{stem}");
            if !out.iter().any(|(n, _)| *n == switch) {
                out.push((switch, format!("the switch the option `{wanted}` sets")));
            }
        }
    }
    out
}

/// A `\pdfliteral` the run wrote (pgf draws through them): its operators, the document's call, and the characters typeset before it.
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Literal {
    pub at: Span,
    pub text: String,
    pub chars: u32,
    /// Written by the output routine (a header's picture), so not where the document drew it.
    #[serde(default)]
    pub page: bool,
}
