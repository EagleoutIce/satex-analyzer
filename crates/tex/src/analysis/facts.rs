//! What the run observed. `query.rs` renders it.

use std::rc::Rc;

use crate::analysis::graph::ControlDep;
use crate::engine::builtins::{DefMode, LoadKind, OccKind};
use crate::engine::env::NodeId;
use crate::engine::tex::{FileId, MacroDef, Span, Sym, Token};
use crate::util::seen::{self, Seen};

#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct VarUse {
    pub name: Sym,
    pub kind: crate::analysis::roles::VarKind,
    pub by: Sym,
    pub span: Span,
}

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
    #[serde(with = "crate::fixed::shared")]
    pub context: Rc<[Sym]>,
    pub via: Option<Sym>,
    /// The name is written in the document's files, as a token or a `\csname` (tex.web § 1215,
    /// `get_r_token`).
    pub spelled: bool,
    /// On the file's own path, not in a macro body that runs per call.
    pub stated: bool,
    /// The call that bound the document's name ran the document's text under it: a loop's variable.
    pub lent: bool,
    pub key: Span,
    pub call: Option<Span>,
    pub wrote: Wrote,
}

#[derive(PartialEq, Eq, Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum Wrote {
    Nothing,
    Text,
    Name,
}

impl Definition {
    pub fn arity(&self) -> u8 {
        self.mac.as_ref().map_or(0, |m| m.arity())
    }

    /// One place may define a name in a group and, run again, outside of it: the definition lasts as the longest one.
    pub fn outlast(defs: &mut crate::fixed::Chunked<Definition>, i: usize, depth: u16, global: bool) {
        if defs.get(i).is_some_and(|d| depth < d.depth || global && !d.global) {
            let site = &mut defs[i];
            site.depth = site.depth.min(depth);
            site.global |= global;
        }
    }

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

#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct RaisedError {
    pub name: Sym,
    pub text: String,
    pub span: Span,
    #[serde(with = "crate::fixed::shared")]
    pub context: Rc<[Sym]>,
    pub certain: bool,
}

impl RaisedError {
    pub fn same(&self, other: &Self) -> bool {
        self.name == other.name && self.text == other.text && self.context == other.context
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum MeaningKind {
    Primitive,
    Macro(NodeId),
    Register,
    Char,
    Undefined,
    UndefinedApproximated,
    UndefinedOnArm,
    Unknown,
}

impl MeaningKind {
    pub fn undefined(self) -> bool {
        matches!(self, MeaningKind::Undefined | MeaningKind::UndefinedApproximated | MeaningKind::UndefinedOnArm)
    }

    pub fn same_kind(self, other: MeaningKind) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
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
    pub mode: crate::engine::mode::Modes,
    /// The group level at the first use; 0 for one a package cache replays.
    pub depth: u16,
    #[serde(default)]
    pub tokenized: bool,
    /// The uses, of `count`, that the name had another kind of meaning at than `meaning`, each kind
    /// with its first. Definitions are not told apart: which came first depends on the cache.
    pub also: Also,
}

/// Boxed, as few rows have any and every row is moved about.
#[allow(clippy::box_collection)]
pub type Also = Option<Box<Vec<(MeaningKind, u32)>>>;

impl Expansion {
    pub fn was(&mut self, meaning: MeaningKind, n: u32) {
        if !meaning.same_kind(self.meaning) && n > 0 {
            let also = self.also.get_or_insert_default();
            match also.iter_mut().find(|a| a.0.same_kind(meaning)) {
                Some(a) => a.1 = a.1.saturating_add(n),
                None => also.push((meaning, n)),
            }
        }
    }

    pub fn also(&self) -> &[(MeaningKind, u32)] {
        self.also.as_deref().map_or(&[], Vec::as_slice)
    }

    pub fn also_count(&self, meaning: MeaningKind) -> u32 {
        self.also().iter().find(|a| a.0.same_kind(meaning)).map_or(0, |a| a.1)
    }

    pub fn again(&mut self, n: u32, mode: crate::engine::mode::Modes, cds: &[ControlDep]) {
        (self.count, self.mode) = (self.count.saturating_add(n), self.mode.union(mode));
        if !self.meaning.undefined() {
            keep_common(&mut self.cds, cds);
        }
    }
}

pub fn keep_common(cds: &mut Vec<ControlDep>, again: &[ControlDep]) {
    cds.retain(|c| again.contains(c));
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum LoadStatus {
    Read,
    NotFollowed,
    Skipped,
    AlreadyLoaded,
    Reconfigured,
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
            LoadStatus::AlreadyLoaded | LoadStatus::Reconfigured => "already-loaded",
            LoadStatus::TooDeep => "too-deep",
            LoadStatus::NotFound => "not-found",
            LoadStatus::Unreadable => "unreadable",
            LoadStatus::CaseMismatch { .. } => "case-mismatch",
        }
    }
}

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
    pub required: Option<String>,
    pub provided: Option<String>,
    pub depth: u16,
    pub certain: bool,
    pub call: Option<Span>,
}

pub type Typed = Box<[(u32, u32, Span)]>;

#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Occurrence {
    pub kind: OccKind,
    pub key: String,
    pub detail: Option<String>,
    pub span: Span,
    pub expanded: Option<Span>,
    pub call: Option<(Sym, Span)>,
    pub site: Option<(Sym, Span)>,
    pub package: Option<Sym>,
    pub node: NodeId,
    pub section: Option<Rc<str>>,
    pub certain: bool,
    pub written: Box<[Span]>,
    pub typed: Typed,
    #[serde(default)]
    pub arg: Option<(Span, Span)>,
    #[serde(default)]
    pub draws: bool,
    /// What `\the<level>` gave where a heading or caption starts its contents line with it.
    #[serde(default)]
    pub number: Option<String>,
    /// An error that may come of an approximation alone.
    #[serde(default)]
    pub possible: bool,
}

#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Quantity {
    pub number: String,
    pub unit: String,
    pub span: Span,
    pub number_end: Span,
    pub unit_span: Span,
    pub via: Option<Sym>,
    pub within: Rc<[FileId]>,
    pub certain: bool,
}

#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct ColorDef {
    pub name: String,
    pub shown: String,
    pub alias: bool,
    pub value: Option<crate::engine::value::Colors>,
    pub declared: Option<(crate::engine::value::Model, String)>,
    pub spec_span: Option<Span>,
    pub span: Span,
    pub via: Option<Sym>,
    pub package: Option<Sym>,
    pub certain: bool,
}

#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ListItem {
    pub span: Span,
    pub counter: String,
    pub value: Option<(i64, i64)>,
    pub label: String,
    pub certain: bool,
}

#[derive(PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub struct ColorUse {
    pub name: String,
    pub role: CsnameRole,
    pub defined: bool,
    pub span: Span,
    #[serde(default)]
    pub call: Option<Span>,
    pub via: Option<Sym>,
    pub package: Option<Sym>,
    pub certain: bool,
}

named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
    pub enum StackOp {
        Push => "push",
        Pop => "pop",
        Set => "set",
        Current => "current",
    }
}

#[derive(PartialEq, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct ColorStack {
    pub stack: Option<i64>,
    pub op: StackOp,
    pub span: Span,
    pub certain: bool,
}

#[derive(Clone, Default, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct FontState {
    pub encoding: Rc<str>,
    pub family: Rc<str>,
    pub series: Rc<str>,
    pub shape: Rc<str>,
    pub size: Rc<str>,
    pub color: Rc<str>,
    pub page: Rc<str>,
    pub language: Rc<str>,
    pub font: u16,
    pub french: bool,
}

impl FontState {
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
    pub broken: bool,
    pub apart: bool,
    pub certain: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Wide {
    Line,
    Box,
    Content,
    Part,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Overfull {
    pub count: u32,
    pub excess: crate::engine::value::Scaled,
    pub target: crate::engine::value::Scaled,
    pub unsure: bool,
    pub visits: u32,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Text {
    pub chars: crate::fixed::Letters,
    pub at: crate::fixed::Chunked<Spot>,
    /// Character ranges drawn over with a rule's color (`\colorbox`'s `\color@block`), with its font
    /// state, or `None` when a literal or special drew it. Innermost first.
    pub backgrounds: Vec<(u32, u32, Option<u16>)>,
    pub page_drawn: bool,
    pub closed: Vec<u32>,
    pub pars: Vec<u32>,
    pub par_starts: Vec<(u32, Span)>,
    /// Where each paragraph of characters begins ([`Text::at`]'s index, the typed token or the call).
    pub heads: Vec<(u32, Span)>,
    pub kept: Vec<u32>,
    #[serde(default)]
    pub rigid: Vec<u32>,
    pub open: Vec<u32>,
    /// For a character set under an undecided conditional: its index, the
    /// outermost conditional's node and the number of the arm. One several arms set
    /// is listed once per arm.
    pub arms: Vec<(u32, crate::engine::env::NodeId, u32)>,
    pub repeats: Vec<u32>,
    #[serde(default)]
    pub numbers: Vec<(u32, crate::engine::value::Num)>,
    pub hyphens: Vec<u32>,
    #[serde(default)]
    pub passed: Vec<u32>,
    pub hyphenated: u32,
    pub site: crate::fixed::Chunked<Span>,
    /// Character ranges (start, end) of boxes placed on a list or shipped,
    /// so their text reaches the page.
    pub placed: Vec<(u32, u32)>,
    /// Character ranges of boxes lost unused (tex.web § 283). Not on the page unless also `placed`.
    pub dropped: Vec<(u32, u32)>,
    /// Character ranges set into a box register. On the page only if also `placed`.
    #[serde(default)]
    pub boxed: Vec<(u32, u32)>,
    pub inserts: Vec<(u32, u32)>,
    pub rules: Vec<(u32, Rule, Span, u32)>,
    pub align: Vec<(u32, Align)>,
    #[serde(default)]
    pub lost: Vec<(u32, Span, u32, u16)>,
    pub math: Vec<(u32, u16)>,
    pub accents: Vec<(u32, u16)>,
    pub unskips: Vec<u32>,
    #[serde(default)]
    pub held: Vec<u32>,
    #[serde(default)]
    pub eaten: Vec<(u32, Span)>,
    pub skips: Vec<(u32, crate::engine::value::Scaled)>,
    pub shapes: Vec<(u32, Shape)>,
    pub indents: Vec<(u32, Indent)>,
    pub pages: Vec<(u32, Span, bool)>,
    pub fills: Vec<(u32, bool, u32)>,
    pub open_pages: Vec<u32>,
    /// The pages of which the output routine kept a part to ship later, such as a first column.
    #[serde(default)]
    pub parts: Vec<u32>,
    pub frames: Vec<(u32, u32)>,
    #[serde(default)]
    pub poses: Vec<(u32, u32, [i32; 4])>,
    #[serde(default)]
    pub breaks: Vec<(u32, crate::engine::linebreak::Params)>,
    #[serde(default)]
    pub lines: Vec<(u32, LineEnd)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LineEnd {
    Line,
    Hyphen,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Indent {
    pub lead: crate::engine::mode::Dim,
    pub parindent: Option<crate::engine::value::Scaled>,
    pub margin: crate::engine::mode::Dim,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Shape {
    pub width: Option<crate::engine::value::Scaled>,
    pub skips: [Option<crate::engine::value::Glue>; 3],
    pub passes: Option<[i64; 3]>,
}

impl Shape {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Align {
    Begin,
    Cell,
    Row,
    End,
    BoxTo(crate::engine::value::Scaled),
    BoxEnd,
    Leaders,
    Break,
    Fill(crate::engine::value::Glue),
    Glue(crate::engine::value::Glue, bool),
    ParSkip(crate::engine::value::Glue),
    Script(bool),
    ScriptEnd,
    EqNo(bool),
    Limits(bool),
    Par(crate::engine::value::Scaled),
    ParEnd,
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Rule {
    Vertical,
    Horizontal,
    Bar(crate::engine::value::Scaled, crate::engine::value::Scaled),
}

impl Rule {
    pub fn glyph(self) -> &'static str {
        match self {
            Rule::Vertical => "│",
            Rule::Horizontal => "―",
            Rule::Bar(..) => "▬",
        }
    }
}

pub struct Run {
    pub at: std::ops::Range<usize>,
    pub chars: String,
    pub font_state: u16,
}

impl Text {
    pub fn unknown_at(&self, i: u32) -> String {
        let number = self.numbers.iter().find(|(at, _)| *at == i);
        number.map_or("⟨?⟩".into(), |(_, n)| n.shown(false))
    }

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

    pub fn filled(&self) -> Vec<(u32, bool, u32)> {
        let mut out: Vec<(u32, bool, u32)> = Vec::new();
        for &(at, sure, page) in &self.fills {
            // What fills there may be a part only.
            let fill = (at, sure && !self.parts.contains(&page), page);
            if let Some(k) = out.iter().position(|f| fill.1 && !f.1 && f.2 == fill.2) {
                out.remove(k);
            }
            out.push(fill);
        }
        out
    }

    pub fn line_starts(&self) -> Vec<u32> {
        use Align::{Begin, Break, Cell, End, ParEnd, Row};
        let marks = self.align.iter().filter(|m| matches!(m.1, Begin | Cell | Row | End | Break | ParEnd));
        let mut out: Vec<u32> = self.pars.iter().copied().chain(marks.map(|m| m.0)).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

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

    pub fn marks(&self) -> usize {
        self.backgrounds.len()
            + self.closed.len()
            + self.pars.len()
            + self.par_starts.len()
            + self.heads.len()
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
            + self.parts.len()
            + self.frames.len()
            + self.poses.len()
            + self.breaks.len()
            + self.lines.len()
            + self.accents.len()
            + self.unskips.len()
            + self.held.len()
            + self.eaten.len()
    }

    pub fn taken(&self) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        let (mut chars, mut seen) = (self.chars.chars(), 0);
        for at in self.unskips.chunk_by(|a, b| a == b) {
            let to = at[0];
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

pub use crate::code::{Code, Fault, Meaning, Needs, Reach, Repeat, Severity, Trust};

/// Ends a message the analysis reached by approximating.
pub const APPROXIMATED: &str = " (approximated: may be spurious)";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Rest {
    Assumed,
    Gap,
}

#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: Code,
    pub message: String,
    pub span: Span,
    pub count: u32,
    pub origin: Option<Span>,
    #[serde(default)]
    pub opened: Option<Span>,
    pub after: usize,
    /// How many [`Facts::expansions`] rows there were then: a use met first at that index or behind it came later.
    pub uses: usize,
}

pub fn rest(severity: Severity, code: Code) -> Option<Rest> {
    match severity {
        Severity::Unsupported => Some(Rest::Gap),
        // the run follows TeX exactly under it, but the errors hold only if the document agrees
        Severity::Assumption if matches!(code.meaning().trust, Trust::Standin | Trust::Condition) => {
            Some(Rest::Assumed)
        }
        _ => None,
    }
}

pub fn approximates(severity: Severity, code: Code) -> bool {
    match severity {
        Severity::Imprecision | Severity::Unsupported => true,
        Severity::Assumption => matches!(code.meaning().trust, Trust::Standin | Trust::Carried),
        Severity::Info | Severity::Warning => false,
    }
}

impl Diagnostic {
    pub fn rest(&self) -> Option<Rest> {
        rest(self.severity, self.code)
    }

    pub fn approximates(&self) -> bool {
        approximates(self.severity, self.code)
    }
}

/// Two runs that differ by an edit hold such rows alike, apart from places on the edited lines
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

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Facts {
    #[serde(with = "crate::util::seen::flat")]
    pub defs: Seen<crate::fixed::Chunked<Definition>, { seen::DEFINITIONS }>,
    /// What each package or class file read and wrote while loading, in the order they ended
    /// ([`crate::analysis::footprint`]). A file loaded inside another comes first.
    #[serde(default)]
    pub touched: Seen<Vec<(crate::engine::tex::FileId, crate::engine::env::Touched)>, { seen::FOOTPRINTS }>,
    #[serde(default)]
    pub job_ended: bool,
    pub written_files: std::collections::BTreeSet<String>,
    pub absent: std::collections::BTreeSet<String>,
    /// The lines written at a shipout that may stand on another page than they say: how many of the pages shipped
    /// before may not come. It may be a later one too.
    #[serde(default)]
    pub later_lines: std::collections::BTreeSet<(String, u32)>,
    /// The project's files the document names that a run missing the end never read.
    /// A run reaching the end leaves out what the document says (`\iffalse`, `comment`).
    #[serde(default)]
    pub unread: std::collections::BTreeSet<std::path::PathBuf>,
    #[serde(default)]
    pub found: std::collections::BTreeSet<String>,
    /// Files whose bytes the run read raw (`\read`, `\pdfmdfivesum file`): their comments reach the run.
    #[serde(default)]
    pub raw_read: std::collections::BTreeSet<String>,
    pub shapes: crate::fixed::HashMap<Sym, String>,
    pub types: Seen<crate::fixed::LookupMap<Span, crate::analysis::roles::Ty>, { seen::TYPES }>,
    pub length_fonts: Seen<crate::fixed::LookupMap<Span, Vec<u16>>, { seen::FONTS_OF_LENGTHS }>,
    pub vars: Vec<VarUse>,
    pub letters: Seen<Vec<(crate::engine::tex::Span, char, bool)>, { seen::GROUPS }>,
    #[serde(with = "crate::util::seen::flat")]
    pub expansions: Seen<crate::fixed::Chunked<Expansion>, { seen::EXPANSIONS }>,
    pub loads: Vec<Load>,
    #[serde(with = "crate::util::seen::flat")]
    pub occurrences: Seen<crate::fixed::Chunked<Occurrence>, { seen::OCCURRENCES }>,
    #[serde(with = "crate::util::seen::flat")]
    pub literals: Seen<crate::fixed::Chunked<Literal>, { seen::LITERALS }>,
    pub diagnostics: Seen<Vec<Diagnostic>, { seen::DIAGNOSTICS }>,
    #[serde(default)]
    pub skips: Seen<Vec<usize>, { seen::DIAGNOSTICS }>,
    pub csnames: Seen<crate::fixed::HashMap<Span, CsnameRole>, { seen::CSNAMES }>,
    /// The names formed (`\csname`) from the characters read at a place of the project.
    pub slots: Seen<crate::fixed::HashMap<Span, Slots>, { seen::CSNAMES }>,
    pub groups: Seen<Vec<(Span, Span)>, { seen::GROUPS }>,
    #[serde(default)]
    pub ended: Seen<Vec<Ended>, { seen::GROUPS }>,
    pub raised: Seen<Vec<RaisedError>, { seen::DIAGNOSTICS }>,
    pub spaces: Seen<crate::fixed::HotMap<Span, crate::engine::mode::Modes>, { seen::SPACES }>,
    pub kept_spaces: Seen<crate::fixed::HotMap<Span, ()>, { seen::SPACES }>,
    #[serde(default)]
    pub paragraph_enders: Seen<crate::fixed::HashSet<Sym>, { seen::GROUPS }>,
    #[serde(default)]
    pub reads: Seen<Vec<(Sym, Span, Sym)>, { seen::READS }>,
    #[serde(default)]
    pub overfull: Seen<crate::fixed::HashMap<(Span, Wide), Overfull>, { seen::OVERFULL }>,
    pub conditionals: Seen<Vec<Conditional>, { seen::GROUPS }>,
    pub quantities: Seen<Vec<Quantity>, { seen::QUANTITIES }>,
    #[serde(with = "crate::fixed::flat")]
    pub colors: crate::fixed::Chunked<ColorDef>,
    pub items: Vec<ListItem>,
    #[serde(default)]
    pub label_counters: Vec<(String, String, bool)>,
    #[serde(with = "crate::fixed::flat")]
    pub color_uses: crate::fixed::Chunked<ColorUse>,
    pub color_stack: Vec<ColorStack>,
    pub text: Seen<Text, { seen::TEXT }>,
    /// Each line of the user's files a mouth read to its end, merged over every read: the
    /// comment column all of them had, the spaces all of them skipped.
    pub lines:
        Seen<crate::fixed::HashMap<(crate::engine::tex::FileId, u32), crate::engine::tex::LineRead>, { seen::LINES }>,
}

/// A group of the project's files that defined something, as places of the document.
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Ended {
    /// Where the document stood when the group opened, and when it had ended.
    pub open: Span,
    pub close: Span,
    /// The level of the group.
    pub depth: u16,
    /// Every path ends the group.
    pub certain: bool,
}

#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Conditional {
    pub name: Sym,
    pub at: Span,
    pub arms: Vec<Span>,
    pub fi: Option<Span>,
    pub taken: Vec<Option<u32>>,
    pub undecided: bool,
    pub test_end: Option<Span>,
}

impl Conditional {
    pub fn new(name: Sym, at: Span) -> Self {
        Self { name, at, arms: Vec::new(), fi: None, taken: Vec::new(), undecided: false, test_end: None }
    }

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

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum CsnameRole {
    Use,
    Define { global: bool, expand: bool },
    Let,
    LetTo,
    Test,
}

#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Slot {
    pub name: String,
    /// The characters of `name` before those read here.
    pub from: u32,
    /// The innermost file call wrote them, not a macro's body.
    pub written: bool,
}

#[derive(Clone, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Slots(pub Vec<Slot>);

impl Slots {
    /// One place forms few names. A loop's body can form any number.
    const MOST: usize = 64;

    pub fn add(&mut self, name: &str, from: u32, written: bool) {
        let known = |s: &Slot| s.from == from && s.written == written && s.name == name;
        if self.0.len() < Slots::MOST && !self.0.iter().any(known) {
            self.0.push(Slot { name: name.to_string(), from, written });
        }
    }
}

impl Facts {
    /// What the code put before the characters a call wrote at `at` to form a name.
    pub fn slot(&self, at: Span) -> Option<&str> {
        let slot = self.slots.get(&at)?.0.iter().find(|s| s.written && s.from > 0)?;
        let end = slot.name.char_indices().nth(slot.from as usize).map_or(slot.name.len(), |(i, _)| i);
        Some(&slot.name[..end])
    }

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

    pub fn skipped_between(&self, from: usize, to: usize) -> bool {
        let first = self.skips.partition_point(|&m| m < from);
        self.skips.get(first).is_some_and(|&m| m <= to)
            || self
                .diagnostics
                .iter()
                .any(|d| d.code.meaning().reach == Reach::Skipped && (from..=to).contains(&d.after))
    }

    /// A comment column holds only where every read had one (the last of them), a skipped space
    /// only where every read skipped it.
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

pub fn toggle_named(name: &str, wanted: &str) -> bool {
    !wanted.is_empty() && name.strip_suffix(wanted).is_some_and(|head| head.is_empty() || head.ends_with('@'))
}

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

#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Literal {
    pub at: Span,
    pub text: String,
    pub chars: u32,
    #[serde(default)]
    pub page: bool,
}
