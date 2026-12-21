//! What the run observed. `query.rs` renders it.

use std::rc::Rc;

use crate::analysis::graph::ControlDep;
use crate::engine::builtins::{DefMode, LoadKind, OccKind};
use crate::engine::env::NodeId;
use crate::engine::tex::{FileId, MacroDef, Span, Sym, Token};

/// A name an expl3 module function took as its variable, where the user's
/// file passed it.
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct VarUse {
    pub name: Sym,
    pub kind: crate::analysis::roles::VarKind,
    /// The module function that made or set it (`\tl_gset:Nn`).
    pub by: Sym,
    pub span: Span,
}

/// One `\def`-family definition or assignment the run observed: what name,
/// by which command, with what meaning. Part of [`Facts::defs`].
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
    /// The environments open when this definition was made, outermost
    /// first (`\@currenvir` at the time, generalized to the whole stack):
    /// empty outside any environment.  What `explain` groups a name's
    /// distinct meanings by, alongside `depth`/`global` for group nesting.
    #[serde(with = "crate::fixed::shared")]
    pub context: Rc<[Sym]>,
    /// The macro expanding right when this definition was made, innermost
    /// (`Machine::within`'s top), when there was one: `\list` for `\list`'s
    /// own `\def\@itemlabel{#1}`, re-run at the same source site by every
    /// environment built on it.  What `explain` derives "which environments
    /// reach this" from, generically, instead of the raw environment stack.
    pub via: Option<Sym>,
    /// The name is a token the document's own files hold (tex.web § 1215,
    /// `get_r_token`): written there, or built by a `\csname` written
    /// there.  A name package code builds for the document is not.
    pub spelled: bool,
    /// The definition is part of the text the file's current call reads: a
    /// statement on the file's own path, not a line of a macro body that
    /// runs per call.
    pub stated: bool,
    /// The site this fact is recorded under: the defining command's, also
    /// where `span` shows the name (`Machine::def_command`). A cache
    /// replays it under the same site, so cold and served runs agree.
    pub key: Span,
}

impl Definition {
    pub fn arity(&self) -> u8 {
        self.mac.as_ref().map_or(0, |m| m.arity())
    }

    /// A site's definition run again: certain only if every run was, its latest text.
    /// Writes only a change, so a chunk a checkpoint shares stays shared.
    pub fn rerun(defs: &mut crate::fixed::Chunked<Definition>, i: usize, certain: bool, mac: Option<Rc<MacroDef>>) {
        let same = |d: &Definition| match (&d.mac, &mac) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if defs.get(i).is_some_and(|d| d.certain <= certain && same(d)) {
            return;
        }
        let previous = &mut defs[i];
        previous.certain &= certain;
        previous.mac = mac;
    }
}

/// One `\errmessage`-family error a real call in the run raised, while
/// `name` was on the call stack (`Machine::within`): what `explain` shows
/// beside a probed error for a meaning that only misbehaves in some
/// contexts (`\item` outside a list, say), found by running the document,
/// not guessed from a table of names.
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
    pub(crate) fn same(&self, other: &Self) -> bool {
        self.name == other.name && self.text == other.text && self.context == other.context
    }
}

/// The kind of meaning an [`Expansion`] found at its control sequence:
/// primitive, macro, register, character, undefined, or merely known to
/// exist ([`crate::engine::tex::Meaning::Unknown`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum MeaningKind {
    Primitive,
    Macro(NodeId),
    Register,
    Char,
    Undefined,
    /// Undefined, met on a path the analysis approximated since the paths
    /// parted: TeX may never expand it there.
    UndefinedApproximated,
    /// Undefined, met on an arm no undecided conditional names (a joined
    /// value read apart): some runs expand it there.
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

/// One control sequence expanded or executed: its [`MeaningKind`], the
/// arguments it took, and how many times the site fired. Part of
/// [`Facts::expansions`].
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
    /// What the call read was tokens before it ran (its parameters, a list it stands in): a
    /// catcode change it makes, as `\url`'s, cannot reach it. Of the first use.
    #[serde(default)]
    pub tokenized: bool,
}

/// How a `\usepackage`-family [`Load`] turned out: read, skipped by
/// configuration, already loaded, or never found.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum LoadStatus {
    Read,
    NotFollowed,
    Skipped,
    AlreadyLoaded,
    TooDeep,
    NotFound,
    Unreadable,
    CaseMismatch { on_disk: Sym },
}

impl LoadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            LoadStatus::Read => "read",
            LoadStatus::NotFollowed => "not-followed",
            LoadStatus::Skipped => "skipped",
            LoadStatus::AlreadyLoaded => "already-loaded",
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
    /// The call in the user's own files the load happened under
    /// (`\usetikzlibrary{calc}` for `tikzlibrarycalc.code.tex`).
    pub call: Option<Span>,
}

/// Anything named that is not itself a control sequence: labels, citations,
/// environment delimiters, hook names, identification banners, messages.
/// Tagged by [`OccKind`]. Part of [`Facts::occurrences`].
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Occurrence {
    pub kind: OccKind,
    pub key: String,
    pub detail: Option<String>,
    /// Where it stands: the call the file made (a reference or an accent:
    /// the innermost command of that call's own text), or, for a key
    /// derived from a written line, the key's own text.
    pub span: Span,
    /// Where `span` was reached from: the call that expanded the full
    /// target, or the `\write` whose line declared the key.
    pub expanded: Option<Span>,
    /// The call read straight from a file that was running: the site a
    /// key built in a macro body belongs to.
    pub call: Option<(Sym, Span)>,
    /// The innermost command of `call`'s own text it came out of: a
    /// `\begin` inside the call's braced argument.
    pub site: Option<(Sym, Span)>,
    pub package: Option<Sym>,
    pub node: NodeId,
    /// The sectioning unit this stands in, or `None` before the first one.
    pub section: Option<Rc<str>>,
    /// Whether every run reaches it: not on one of several paths, and not
    /// after the mode was widened to several.
    pub certain: bool,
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

/// A color the run defined, read off the `\color@⟨name⟩` macro xcolor
/// stores it in (xcolor § 2.5): `\definecolor`, `\providecolor`,
/// `\colorlet` and `\definecolorset` all end in one of these, so the fact
/// is what the interpreter did and not a list of names.
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct ColorDef {
    pub name: String,
    /// The part of `name` the document's call wrote: `comments` for the
    /// `xlst@colors@lst@comments` a package's `\lstcolorlet{comments}` makes.
    pub shown: String,
    /// The definition `\let`s another color's control sequence: xcolor's
    /// `\colorlet` given a spec that is exactly a defined color's name.
    pub alias: bool,
    /// The color as xcolor stored it, always in one of its core models
    /// (`\XC@coremodel`).  `None` when satex could not read the macro.
    pub value: Option<crate::engine::value::Colors>,
    /// The model and the spec the document's own call wrote, before xcolor
    /// converted them.  `None` when no document call made the definition.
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

/// A color named by a `\csname\color@⟨name⟩\endcsname` the run formed:
/// xcolor reaches every color by that one control sequence, so a use, a
/// test and a `\colorlet` source all arrive here (xcolor § 2.5).
#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct ColorUse {
    pub name: String,
    /// What the name was formed for ([`CsnameRole::Use`] for `\color`).
    pub role: CsnameRole,
    /// Whether the color was defined when the run reached the name.
    pub defined: bool,
    /// Where the document's call stands.
    pub span: Span,
    /// Where the document's call that formed the name starts, as its other reads name it.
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

/// One `\pdfcolorstack` the run executed: which stack, what it did to it,
/// and where.  [`crate::linter::pdf`] balances the pushes against the pops
/// the way it balances `q` against `Q`.
#[derive(PartialEq, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct ColorStack {
    /// The stack number, `None` when the run could not decide it.
    pub stack: Option<i64>,
    pub op: StackOp,
    pub span: Span,
    pub certain: bool,
}

/// The font in force at a moment of the run, as LaTeX's font selection
/// holds it (fntguide § 2): the five macros `\selectfont` reads, and the
/// font the engine had actually loaded.  [`Facts`] keeps one row per
/// distinct state and [`Spot`] points at it.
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
    /// `\the\font`, 0 for none: what [`crate::analysis::machine::Analysis::fonts`]
    /// names the metrics of.  NFSS says what the document asked for, this
    /// says what the engine loaded, and a lint needs both.
    pub font: u16,
}

impl FontState {
    /// `OT1/cmr/m/it/10`, the shape as fntguide § 2 writes it.
    pub fn nfss(&self) -> String {
        format!("{}/{}/{}/{}/{}", self.encoding, self.family, self.series, self.shape, self.size)
    }
}

/// One character the run typeset outside package code, with where the
/// token that made it stood and the modes it was set in (tex.web § 211).
/// Recorded before TeX's ligature program runs, so `--` is still two
/// characters here.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Spot {
    pub span: Span,
    /// The font it was set in, as an index into
    /// [`crate::analysis::machine::Analysis::font_states`], 0 when the run did not
    /// know.  A `u16` keeps the struct at the 16 bytes it had without it.
    pub font_state: u16,
    pub modes: crate::engine::mode::Modes,
    /// Whether something that is not a character came right before it, so
    /// TeX starts a new word and no ligature joins it to the character
    /// before (tex.web § 1034).
    pub broken: bool,
    /// Whether a box began or ended, or a box's list was placed, since the
    /// character before it.  Characters are kept in the order TeX set them,
    /// so the two may not stand side by side on the page.
    pub apart: bool,
    /// Whether every run sets it: not on one of several paths through an
    /// undecided conditional, and not after the mode was widened.
    pub certain: bool,
}

/// What was too wide: a paragraph's line, an `\hbox to`, or a box or rule
/// set in a paragraph that is wider than its lines.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Wide {
    Line,
    Box,
    Content,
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
    /// How many visits there were: a place the rest of a run left alone has the same count in both
    /// runs' states, which is what lets a run that met the last one take this run's entry.
    pub visits: u32,
}

/// Every character the run typeset outside package code, in order: the
/// document as the reader sees it, with each character's source position.
/// [`Facts::text`] holds it, and the typographic lints read it.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Text {
    pub chars: String,
    /// One per character of `chars`, in the same order.
    pub at: Vec<Spot>,
    /// Characters a box holds that the run placed over something drawn: `start..end` of
    /// `chars` and the font state whose `color` filled a rule under them (`\colorbox`'s
    /// `\color@block`), `None` when a literal or special drew it in a color satex does not read.
    /// Innermost first: the first entry holding a character is its background.
    pub backgrounds: Vec<(u32, u32, Option<u16>)>,
    /// The output routine drew with a literal or special (a page background, a watermark): the
    /// page under the text may not be white.
    pub page_drawn: bool,
    /// Where a character's overhang cannot reach the next one: after a
    /// `\/` (tex.web § 1113) or at a paragraph's end, as the number of
    /// characters set before it, ascending.
    pub closed: Vec<u32>,
    /// Where `\par` ended a paragraph, as the number of characters set
    /// before it, ascending.
    pub pars: Vec<u32>,
    /// Where a paragraph began (tex.web § 1091): the number of characters set before it, and
    /// the command of the user's files that began it. A key read from there on is the paragraph's.
    pub par_starts: Vec<(u32, Span)>,
    /// The ends in `pars` a `\penalty` of at least 10000 follows before any
    /// further text: no page break may part the paragraph from what comes
    /// next, as after a heading (LaTeX's `\@xsect`, plain's `\beginsection`).
    pub kept: Vec<u32>,
    /// The ends in `pars` some path made and another may not have: there
    /// the paragraph may go on, ascending.
    pub open: Vec<u32>,
    /// For a character set under an undecided conditional: its index, the
    /// outermost conditional's node and the arm taken. One both arms set
    /// is listed once per arm.
    pub arms: Vec<(u32, crate::engine::env::NodeId, bool)>,
    /// Characters a loop set again, so any number of times, ascending.
    pub repeats: Vec<u32>,
    /// For a character that stands for a number `\the` spelled whose value is
    /// not one: its index and the values, ascending.
    #[serde(default)]
    pub numbers: Vec<(u32, crate::engine::value::Num)>,
    /// Characters a discretionary hyphen may precede (tex.web § 923), ascending.
    pub hyphens: Vec<u32>,
    /// How many characters [`crate::engine::hyph`] has looked at.
    pub hyphenated: u32,
    /// One per character: the place in the user's own files whose reading
    /// set it, the innermost such file being read (the call site, not the
    /// macro body).
    pub site: Vec<Span>,
    /// Character ranges (start, end) of boxes placed on a list or shipped,
    /// so their text reaches the page.
    pub placed: Vec<(u32, u32)>,
    /// Character ranges of boxes lost unused: a register overwritten or put back at a group's
    /// end (tex.web § 283) while nothing else held them. Never on the page unless also `placed`.
    pub dropped: Vec<(u32, u32)>,
    /// Character ranges set into a box register (`\\setbox`): on the page only where also
    /// `placed`. A box measured and never used, or held by a path a join left, is not.
    #[serde(default)]
    pub boxed: Vec<(u32, u32)>,
    /// Character ranges (start, end) set in an `\insert` (a footnote's text): the page
    /// places them at its foot, not where they were set.
    pub inserts: Vec<(u32, u32)>,
    /// Rules set between characters (tex.web § 463): the number of
    /// characters set before each, its kind, the user's line it was set from
    /// and the number of [`Text::align`] marks before it, which orders the
    /// two at one place (a `\bottomrule` before its alignment's end).
    pub rules: Vec<(u32, Rule, Span, u32)>,
    /// An alignment's (`\halign`, a `tabular`'s) parts, an `\hbox to` set
    /// in the line and leaders between characters: the number of characters
    /// set before each.
    pub align: Vec<(u32, Align)>,
    /// For a character set in math mode: its index and the math code
    /// (`\mathcode`: class, family and slot) it was set with, ascending.
    pub math: Vec<(u32, u16)>,
    /// For a character `\accent` set an accent over (tex.web § 1123): its index and the accent's
    /// slot in the font, ascending.
    pub accents: Vec<(u32, u16)>,
    /// Where an `\unskip` took glue set as a space off the list (§ 1105): the number of characters
    /// set before. Which spaces are gone: [`Text::taken`].
    pub unskips: Vec<u32>,
    /// For the first character of a paragraph: the width of `\parskip` (sp)
    /// the run had there, when it was exactly one value.
    pub skips: Vec<(u32, crate::engine::value::Scaled)>,
    /// For the first character of a paragraph: how its lines are aligned,
    /// from `\leftskip` and `\rightskip` as the run had them there.
    pub just: Vec<(u32, Just)>,
    /// For the first character of a paragraph: what stood before it and `\parindent` there.
    pub indents: Vec<(u32, Indent)>,
    /// Where `\shipout` sent a page out: the number of characters set
    /// before it, ascending, the place in the user's files read then, and
    /// whether every path ships it (`false`: only some may).
    pub pages: Vec<(u32, Span, bool)>,
    /// Where the page passed another `\vsize` while pages break only where forced
    /// (`analysis.assume_forced_page_breaks`): pdfTeX breaks a page before it, surely when the
    /// shortest the page can be has passed it (`true`), else when the page may have; then the
    /// number of pages shipped before it.
    pub fills: Vec<(u32, bool, u32)>,
    /// The pages, by how many were shipped before, whose length had no upper bound: any
    /// number of pages may have filled there.
    pub open_pages: Vec<u32>,
    /// Character ranges of boxes used in a box that has rules on its sides
    /// and no text of its own (`\fbox`): one framed box around them.
    pub frames: Vec<(u32, u32)>,
    /// Character ranges of boxes placed under a matrix `\pdfsetmatrix` set (`\rotatebox`, `\scalebox`):
    /// its `a b c d` in thousandths (pdfTeX manual § 8.9.9).
    #[serde(default)]
    pub poses: Vec<(u32, u32, [i32; 4])>,
    /// Where a paragraph's lines broke with all known (tex.web § 815): the
    /// characters set before and the parameters the breaker read there.
    #[serde(default)]
    pub breaks: Vec<(u32, crate::engine::linebreak::Params)>,
    /// Where the lines of paragraphs on no enclosing horizontal list end, as the run's
    /// breaker made them: the characters set before, and how ([`crate::plugins::typeset::lines`]).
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
    /// A line ends where the run did not follow the breaker: the paragraph's lines are not known.
    Unknown,
}

/// A paragraph's start: the width set before its first character (the indent box, \
/// void after `\noindent` or a heading's `\lastbox`) and `\parindent`, when one value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Indent {
    pub lead: crate::engine::mode::Dim,
    pub parindent: Option<crate::engine::value::Scaled>,
    /// How far the lines start right of the margin: `\parshape`'s indent (a list's) and `\leftskip`.
    /// Any length where `\hangindent` or an unknown value decides.
    pub margin: crate::engine::mode::Dim,
}

/// How a paragraph's lines sit between the margins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Just {
    Justified,
    Left,
    Right,
    Center,
    /// A skip the run could not decide.
    Unknown,
}

impl Just {
    pub fn name(self) -> &'static str {
        match self {
            Just::Justified => "justified",
            Just::Left => "left",
            Just::Right => "right",
            Just::Center => "center",
            Just::Unknown => "unknown",
        }
    }
}

/// Where an alignment begins, ends a cell (`&`) or a row (`\cr`), and
/// ends; where a box of a set width begins in the line and ends (a table of
/// contents' `\numberline`, its page number), and where leaders fill it.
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
    /// Glue in a line that stretches infinitely (`\hfil`, `\hfill`, `\hss`,
    /// `\hspace{\fill}`): where it stands in a box or cell sets how the rest sits in it.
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
            Align::BoxTo(width) => format!("box {:.2}", width as f64 / 65536.0),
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
pub struct Run<'a> {
    /// Their indexes in [`Text::at`].
    pub at: std::ops::Range<usize>,
    pub chars: &'a str,
    /// [`Spot::font_state`] of each.
    pub font_state: u16,
}

impl Text {
    /// What unknown character `i` stands for: the values of a number (`⟨2 or more⟩`), else `⟨?⟩`.
    pub fn unknown_at(&self, i: u32) -> String {
        use crate::engine::value::{WORD_MAX, WORD_MIN};
        let Some(&(_, n)) = self.numbers.iter().find(|(at, _)| *at == i) else { return "⟨?⟩".into() };
        match (n.lo, n.hi) {
            (WORD_MIN, WORD_MAX) => "⟨any number⟩".into(),
            (lo, WORD_MAX) => format!("⟨{lo} or more⟩"),
            (WORD_MIN, hi) => format!("⟨{hi} or less⟩"),
            (lo, hi) if hi == lo + 1 => format!("⟨{lo} or {hi}⟩"),
            (lo, hi) => format!("⟨{lo} to {hi}⟩"),
        }
    }

    /// The text in runs of one font state, in order. A page of prose is a few runs, so what only
    /// depends on the font or the color is asked once per run.
    pub fn runs(&self) -> impl Iterator<Item = Run<'_>> {
        let (mut start, mut rest) = (0, self.chars.as_str());
        self.at.chunk_by(|a, b| a.font_state == b.font_state).map(move |run| {
            let mut after = rest.chars();
            after.nth(run.len() - 1);
            let (chars, left) = rest.split_at(rest.len() - after.as_str().len());
            rest = left;
            let at = start..start + run.len();
            start = at.end;
            Run { at, chars, font_state: run[0].font_state }
        })
    }

    /// How many rows it holds besides its characters: a run that leaves the count alone set no mark.
    pub(crate) fn marks(&self) -> usize {
        self.backgrounds.len()
            + self.closed.len()
            + self.pars.len()
            + self.par_starts.len()
            + self.kept.len()
            + self.open.len()
            + self.placed.len()
            + self.dropped.len()
            + self.boxed.len()
            + self.inserts.len()
            + self.rules.len()
            + self.align.len()
            + self.skips.len()
            + self.just.len()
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
    }

    /// The spaces an `\unskip` took off their list. One set again right there (the kernel does so
    /// around an italic correction) is the space taken, at its own place.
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

/// How sure the interpreter is about what it saw. [`Diagnostic::severity`]
/// carries it, from a plain note up to an imprecision the analysis had to
/// make.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Severity {
    Info,
    Warning,
    /// The analysis had to widen here, and says so.  Widening and an
    /// undecided conditional are how satex stays sound, not places it failed.
    Imprecision,
    /// A construct satex cannot follow yet: an engine primitive it does not
    /// interpret, a scan that ran off its end, a budget it could not keep
    /// within.  These are the analysis's real limits: what follows may be
    /// wrong.
    Unsupported,
    /// A soundiness assumption the run made where it could not follow every
    /// run (a loop is taken to end, a file to close the groups it opened):
    /// the results are sound if it holds.
    Assumption,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Unsupported => "unsupported",
            Severity::Warning => "warning",
            Severity::Imprecision => "imprecision",
            Severity::Assumption => "assumption",
        }
    }
}

/// Assumption rows about the run's surroundings, which satex.yaml sets
/// (the clock, a stub, how pages break and fill, that library code
/// compiles): the findings are stated under them.
pub const PREMISES: [&str; 8] = [
    "clock-assumed",
    "stubbed",
    "forced-page-breaks",
    "page-one-arm",
    "position-assumed",
    "random-assumed",
    "assumed-compiles",
    "expected-load",
];

/// Assumption rows whose doubt a typed unknown value carries on: digits
/// read whole stay unknown digits, and say so wherever they are read. Only
/// their own command rests on them.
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

/// One thing the analysis wants the user to know: a message, a [`Severity`],
/// and the [`Span`] it concerns. [`Facts::diagnostics`] is what `satex
/// lint`'s correctness rules and `query diagnostics` read.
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
    /// The innermost place in the user's own files that led here: `span`
    /// itself when it is one, `None` when nothing on the input stack is.
    pub origin: Option<Span>,
    /// How many [`Occurrence`]s the run had recorded when it first raised
    /// this: its place in run order among them.
    pub after: usize,
}

/// Whether all the run does after a row of this severity and code rests on
/// it: no finding after it in run order is certain. The one place that says
/// which rows do: a gap, and an assumption that stands in for state the
/// run lost and that no value carries.
/// Codes of code the run did not follow: what it would have written there is unknown. A call
/// summarized by its effect runs no body, so it writes none of its output.
pub const SKIPS: &[&str] = &[
    "undecided-condition",
    "undecided-number",
    "paths-budget",
    "site-forks-widened",
    "recursion-widened",
    "region-skipped",
    "fault-contained",
    "call-summarized",
];

pub fn rest(severity: Severity, code: &str) -> Option<Rest> {
    match severity {
        Severity::Unsupported => Some(Rest::Gap),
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

/// A row that says where in the source it stands: each of its places, writable. Two runs that
/// differ by an edit hold such rows alike apart from the places on the edited lines
/// ([`crate::analysis::machine::Since`]).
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
        std::iter::once(&mut self.span).chain(&mut self.origin).for_each(f);
    }
}

impl Placed for Occurrence {
    fn places(&mut self, f: &mut dyn FnMut(&mut Span)) {
        let Occurrence { span, expanded, call, site, .. } = self;
        (std::iter::once(span).chain(expanded).chain(call.iter_mut().chain(site).map(|c| &mut c.1))).for_each(f);
    }
}

/// What a run observed: [`Definition`]s, [`Expansion`]s, [`Occurrence`]s and
/// [`Load`]s, which every query and lint reads.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
/// The long record lists are [`crate::fixed::Chunked`]: a checkpoint shares them.
pub struct Facts {
    #[serde(with = "crate::fixed::flat")]
    pub defs: crate::fixed::Chunked<Definition>,
    /// The files `\write` handed lines to, as `\openout` named them.
    pub written_files: std::collections::BTreeSet<String>,
    /// The files `\openin` or `\pdffilesize` looked for and did not find:
    /// what an installation that has them would read.
    pub absent: std::collections::BTreeSet<String>,
    /// The project's files the document names and a run that missed the document's end never read.
    /// One that reached it left them out as the document says (`\iffalse`, `comment`).
    #[serde(default)]
    pub unread: std::collections::BTreeSet<std::path::PathBuf>,
    /// The paths they found: the run takes another path without them, so a
    /// copy of the installation (the playground's) must hold them too.
    #[serde(default)]
    pub found: std::collections::BTreeSet<String>,
    /// The files whose bytes the run took past the mouth (`\read`, `\pdfmdfivesum file`): their
    /// comments reach the run, which no edit of a comment may leave standing.
    #[serde(default)]
    pub raw_read: std::collections::BTreeSet<String>,
    /// What each command was seen to read, as `{}` for a mandatory argument,
    /// `[]` for an optional one and `*` for a star: observed while it ran,
    /// not declared anywhere.
    pub shapes: crate::fixed::HashMap<Sym, String>,
    /// What TeX read each token of the user's files as, joined over the
    /// run ([`crate::analysis::roles::Ty`]): a scanner's quantity, a register an
    /// assignment named, a register's name a `\csname` formed.
    pub types: crate::fixed::LookupMap<Span, crate::analysis::roles::Ty>,
    /// The font states ([`crate::analysis::machine::Analysis::font_states`] rows) in force where a
    /// length was scanned at a span of the user's files: what its `em` and `ex` mean there.
    pub length_fonts: crate::fixed::LookupMap<Span, Vec<u16>>,
    /// Each expl3 variable a module function of the user's files made or
    /// set, with that function ([`crate::analysis::roles::VarKind::of_function`]):
    /// what the conventions lints check names against.
    pub vars: Vec<VarUse>,
    /// Where a non-alphabetic character became a letter or stopped being
    /// one, at the user's line that caused it (`\makeatletter`); a file's
    /// line 0 for the letters it opened with: what names can be typed where.
    pub letters: Vec<(crate::engine::tex::Span, char, bool)>,
    #[serde(with = "crate::fixed::flat")]
    pub expansions: crate::fixed::Chunked<Expansion>,
    pub loads: Vec<Load>,
    #[serde(with = "crate::fixed::flat")]
    pub occurrences: crate::fixed::Chunked<Occurrence>,
    /// Every `\pdfliteral` the run wrote, in order: what a picture draws.
    #[serde(with = "crate::fixed::flat")]
    pub literals: crate::fixed::Chunked<Literal>,
    pub diagnostics: Vec<Diagnostic>,
    /// Where code was not followed ([`SKIPS`]), each time: the count of occurrences then, in
    /// order. A row says only its first time ([`Diagnostic::after`]); a site skipped again later
    /// skips code there too.
    #[serde(default)]
    pub skips: Vec<usize>,
    /// What each `\csname` site formed its control sequence for, the first
    /// time it ran.
    pub csnames: crate::fixed::HashMap<Span, CsnameRole>,
    /// Per first character of text the user's files wrote into a
    /// `\csname` name, what the code put before it: the kind of name
    /// typed there (`pgf@sh@ns@` a node, `r@` a label). Completion offers
    /// the names defined with the same prefix.
    pub slots: crate::fixed::HashMap<Span, String>,
    /// `\begingroup … \endgroup` read straight from a user's file over several
    /// lines: where each opened and where it closed.
    pub groups: Vec<(Span, Span)>,
    /// Real `\errmessage`s the run reached, attributed to every name on the
    /// call stack at the time (`explain` filters by the one it was asked
    /// about). Deduplicated by name, text and context.
    pub raised: Vec<RaisedError>,
    /// The modes each space token was read in outside package code
    /// (tex.web § 1043: glue in horizontal mode, nothing otherwise).
    pub spaces: crate::fixed::HashMap<Span, crate::engine::mode::Modes>,
    /// The spaces whose glue a character, box or rule followed on its list,
    /// so it shows: neither a paragraph's end (tex.web § 816) nor
    /// `\unskip` (§ 1105) took it away.
    pub kept_spaces: crate::fixed::HashSet<Span>,
    /// The document's commands whose own code ran `\par` (tex.web § 1094):
    /// each ends a paragraph, as `\section` does through `\@startsection`.
    #[serde(default)]
    pub paragraph_enders: crate::fixed::HashSet<Sym>,
    /// What TeX packs wider than its target (tex.web §§ 664-666), by the
    /// user's call that ended it and its [`Overfull::kind`].
    #[serde(default)]
    pub overfull: crate::fixed::HashMap<(Span, Wide), Overfull>,
    /// Every conditional the run evaluated outside package code.
    pub conditionals: Vec<Conditional>,
    /// Numbers with letters set right after them, outside package code.
    pub quantities: Vec<Quantity>,
    /// The colors the run defined, in order.
    #[serde(with = "crate::fixed::flat")]
    pub colors: crate::fixed::Chunked<ColorDef>,
    /// Every `\item` of the document's files that stepped a list counter, in order.
    pub items: Vec<ListItem>,
    /// Each label where its `\newlabel` was written: its `\@currentcounter` for a kernel whose
    /// `\label` writes no anchor naming the counter (TeX Live 2022), else empty, and whether
    /// its counter's printer was redefined since `\begin{document}`, as `\appendix` does.
    #[serde(default)]
    pub label_counters: Vec<(String, String, bool)>,
    /// Every `\color@⟨name⟩` the run formed a control sequence for.
    #[serde(with = "crate::fixed::flat")]
    pub color_uses: crate::fixed::Chunked<ColorUse>,
    /// Every `\pdfcolorstack` the run executed, in order.
    pub color_stack: Vec<ColorStack>,
    /// Every character set outside package code, in order.
    pub text: Text,
    /// Each line of the user's files a mouth read to its end, merged over every read: the
    /// comment column all of them had, the spaces all of them skipped.
    pub lines: crate::fixed::HashMap<(crate::engine::tex::FileId, u32), crate::engine::tex::LineRead>,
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

    /// Adds what `met`, the same conditional met later, knows of it.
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
    /// Whether code the run did not follow ([`SKIPS`]) lies between the `from`th and the `to`th
    /// occurrence, any time it was skipped: what it wrote there is unknown.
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

/// The conditionals a name a user gives may mean, each with how it got
/// there, by LaTeX's naming conventions: `\\name` itself, the switch
/// `\\ifname` that `\\newif` makes for the stem `name`, and the switches the
/// option `name` sets: its handler `\\ds@name` calls `\\stemtrue` or
/// `\\stemfalse`. The handler is read from its definitions, as
/// `\\ProcessOptions` lets it to `\\relax`.
pub fn switches_named(
    interner: &crate::engine::tex::Interner,
    defs: &crate::fixed::Chunked<Definition>,
    wanted: &str,
) -> Vec<(String, String)> {
    let mut out = vec![
        (wanted.to_string(), String::new()),
        (format!("if{wanted}"), format!("the switch `\\newif` makes for `{wanted}`")),
    ];
    let Some(handler) = interner.lookup(&format!("ds@{wanted}")) else { return out };
    let bodies = defs.iter().filter(|d| d.name == handler).filter_map(|d| d.mac.as_deref());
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

/// A `\pdfliteral` the run wrote (pgf's driver draws through them): its
/// PDF content operators, where the document's call stands, and how many
/// characters were typeset before it, so text set between two literals is
/// placed where the drawing stands then.
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Literal {
    pub at: Span,
    pub text: String,
    pub chars: u32,
    /// Written by the output routine (a header's picture): where it ran is not where the document drew it.
    #[serde(default)]
    pub page: bool,
}
