//! Call summaries. A call site with unknown operands, met again, applies the
//! join of its first runs' effects instead of running again (after
//! `limits.call_summary_after` runs; 0 turns this off). Parsers that walk
//! unknown text one token at a time converge this way.
//!
//! A definition can also learn its effect from `limits.call_learn_after`
//! runs on different arguments. A later run that keeps forking
//! (`limits.call_learn_forks`) stops and applies that effect instead, with
//! each value widened to its type (`analysis.assume_call_learned_effect`).
//! A value the runs left is kept only where what they read is what the call reads.

use crate::analysis::facts::Code;
use std::rc::Rc;

use super::Machine;
use crate::analysis::facts::Typed;
use crate::analysis::graph::DependencyGraph;
use crate::analysis::graph::charges::CallEdges;
use crate::engine::env::{Binding, Defs, Made, NodeId};
use crate::engine::tex::{FileId, Meaning, Span, Sym, Tok, Token};

/// Identifies a call: the macro's definition, the call site, and a hash of
/// the control sequences in its arguments (a call may write the names it is given).
pub(crate) type CallKey = (NodeId, Span, u64);

/// A call being recorded. It ends when the main loop reads below input depth `base`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct CallRec {
    key: CallKey,
    pub(super) base: usize,
    /// Where its part of the read log begins, where it needs one.
    reads: Option<crate::engine::env::ReadMark>,
    /// [`crate::engine::env::Env::assignments`] at the start.
    assigned: u64,
    groups: usize,
    conds: usize,
    mode: crate::engine::mode::Modes,
    /// The list being built: a run that adds to it typesets, which a summary cannot replay.
    /// Shared, as it is kilobytes and every call begins a record ([`crate::engine::mode::Looked::shared`]).
    natural: Rc<Option<crate::engine::mode::Natural>>,
    material: u16,
    /// [`Machine::file_writes`] at the start: a run that wrote a file cannot be replayed.
    side: u64,
    leaky: bool,
    /// A loop summary cut code inside the run, so the run over-approximates: it may
    /// teach the definition, not a site summary.
    soft: bool,
    /// Whether its arguments hold unknown text.
    unknown: bool,
    args: Rc<[Vec<Token>]>,
    /// Position of the input frame below the call's text. A run ends cleanly
    /// only if that frame is still where the call left it.
    below: Option<FrameMark>,
    /// Set where it records a run for this call site, not only for the definition.
    site: Option<Under>,
    /// Group depth at the start (a group standing for many counts once).
    depth: usize,
    /// [`Machine::learn_forks`] at the start of the run.
    pub(super) forks_at: u64,
    /// The definition it runs. Learning is keyed by the code, not the name.
    code: Rc<crate::engine::tex::MacroDef>,
    /// Where its effect may be kept from ([`Memo`]).
    memo: Option<Rc<MemoStart>>,
}

/// What a kept effect needs to stand as it stood: lists, `\\aftergroup` tokens,
/// conditionals, categories, pending prefixes. A run leaves them as it met
/// them, so a replay changes none.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Stand {
    mode: (crate::engine::mode::Modes, crate::engine::mode::Modes, u16),
    page: (bool, bool),
    /// The list being built, `None` in a kept effect whose run never looked at it ([`crate::engine::mode::Looked`]).
    natural: Option<Rc<Option<crate::engine::mode::Natural>>>,
    /// Whether a word is being set: every command asks, to end it ([`Machine::end_word`]), without a look.
    word: bool,
    tail: (crate::engine::mode::Last, crate::engine::mode::Dim),
    after: usize,
    conds: (usize, Option<Span>),
    /// Shared by the stands taken under one table: most compare by address.
    #[serde(with = "crate::fixed::shared")]
    catcodes: Rc<crate::engine::tex::CatcodeTable>,
    pending: (Option<crate::engine::tex::Tok>, [bool; 5], i64),
    /// Whether what it defines is certain ([`Machine::exact`], no choice open).
    certain: (bool, bool),
    /// [`Machine::cell_base`]: `pending`'s brace count is read against it, and only in a cell.
    cell: Option<i64>,
}

impl Stand {
    /// Whether a run begun in `self` runs alike in `now`: what it can read of the
    /// state is the same. Open conditionals are exempt, as `\currentiflevel` reads
    /// them as a side effect. The group's `\aftergroup` tokens are exempt too, but
    /// a run that `closes` the group reads them.
    /// With `end`, such a run looked at the list's end alone.
    fn fits(&self, now: &Stand, closes: bool, end: bool) -> bool {
        // Wrapping: the base is `i64::MIN` while a `u` part is read (§ 791), and equal bases give equal counts.
        let braces = |s: &Stand| s.cell.map(|base| s.pending.2.wrapping_sub(base));
        (self.mode == now.mode && self.page == now.page && self.tail == now.tail)
            && (self.word == now.word && (self.natural.is_none() || self.same_list(now, end)))
            && (self.catcodes == now.catcodes && self.certain == now.certain)
            && (self.pending.0 == now.pending.0 && self.pending.1 == now.pending.1 && braces(self) == braces(now))
            && (!closes || self.after == now.after)
    }

    fn same_list(&self, now: &Stand, end: bool) -> bool {
        match (self.natural.as_deref(), now.natural.as_deref()) {
            (Some(Some(a)), Some(Some(b))) if end => a.ends_alike(b),
            (a, b) => a == b,
        }
    }

    /// What a command on the list moves but the list itself, whose looks tell.
    fn on_list(&self, other: &Stand) -> bool {
        (self.mode, self.page, self.tail, self.word) == (other.mode, other.page, other.tail, other.word)
    }
}

/// A command that takes no operand and works on the list being built, as a replay does it again:
/// the word ends (`None`), an item is taken off, the paragraph ends.
type ListCommand = Option<(crate::engine::builtins::Primitive, Sym, Span)>;

/// The state around a [`ListOp`]: its stand but the list, what counted, the looks at the list and at its
/// end, and the logs ([`crate::engine::env::Env::memo_at`]).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Around {
    stand: Stand,
    counts: Counts,
    looks: [u64; 2],
    logs: [usize; 3],
}

/// A [`ListCommand`] a recorded run did. Between two of them the run left the list
/// alone or kept none, so a replay runs them in turn on the list it stands in: what
/// they add to the page, the breaker and the text's marks is that list's.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct ListOp {
    command: ListCommand,
    around: [Around; 2],
    /// Where its findings stand, and its group level.
    raise: Raise,
    level: usize,
    /// Whether it did nothing but that: no tokens given back, no paths, no finding.
    plain: bool,
}

/// What [`Machine::list_ops`] found: the commands, whether the run looked at all of the list
/// or at its end, and the names the commands alone read and wrote.
#[derive(Default)]
struct OnList {
    ops: Vec<ListCommand>,
    looked: bool,
    end: bool,
    reads: Vec<u32>,
    writes: Vec<u32>,
}

/// What a run may have done besides assignments: reports, files, outputs,
/// choices, slot changes no assignment replays, reads of the clock or the
/// input line. Equal before and after means it did none.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Counts {
    said: [usize; 9],
    side: u64,
    odd: u64,
    forks: (u64, u64, u64, u64),
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct MemoStart {
    mark: crate::engine::env::MemoMark,
    assignments: u64,
    /// TeX's steps at the start ([`super::Analysis::tex_steps`]). A run counts what
    /// the replays inside it stood for, so a replay stands for all it takes.
    steps: u64,
    /// [`super::Analysis::step_epoch`] at the start: a run across a rebase has no step count.
    epoch: u64,
    counts: Counts,
    stand: Stand,
    /// [`Machine::natural`]'s looks at the start.
    looks: std::cell::Cell<u64>,
    /// The looks at the list's end alone, and [`Machine::memo_ops`]'s length, at the start.
    ends: u64,
    ops: usize,
    /// [`Machine::text_breaks`] at the start.
    breaks: [u64; 3],
    facts: [usize; 12],
    /// [`Machine::memo_said`]'s length at the start.
    said: usize,
    /// Where the graph's log stood at the start ([`Memo::edges`]). A stored record knows no graph.
    #[serde(skip)]
    edges: crate::analysis::graph::charges::LogMark,
    /// [`Machine::memo_uses`]'s length at the start.
    uses: usize,
    /// [`Machine::nest`] at the start.
    nest: u32,
    /// [`Machine::memo_uses_count`] at the start.
    count: usize,
    /// [`Machine::mints`] at the start.
    mints: u64,
    /// The conditionals around the call, the group level, the call's vertex, and whether tokens read already
    /// follow it ([`Machine::sites_again`]).
    #[serde(skip)]
    context: (Vec<crate::analysis::graph::ControlDep>, usize, Option<NodeId>, bool),
    /// The call its own was made in.
    outer: Option<NodeId>,
    /// How many calls were open, its own the last, and [`crate::analysis::graph::CallGraph::turn`] ([`Use::Call`]).
    open: u32,
    turn: u32,
    /// Where the document's call stands ([`Machine::call_site`]). A color use there is the replay's.
    place: Option<Span>,
    /// Where a register assigned for a macro is defined ([`Machine::file_call`]).
    made_at: Span,
    /// Where an occurrence made now stands ([`Machine::occurrences_move`]): the raise, the place
    /// it raises at, the file call's command and the package.
    #[allow(clippy::type_complexity)]
    occ: (Raise, Option<Span>, Option<(Sym, Span)>, Option<Sym>),
}

impl MemoStart {
    /// The steps run since the start at `clock` ([`Machine::step_clock`]); none when they were set
    /// anew in between (another run, a replayed load): the run is not one.
    fn ran(&self, (now, epoch): (u64, u64)) -> Option<u64> {
        (epoch == self.epoch).then(|| now - self.steps)
    }
}

/// A site whose fact a run met, which a replay needs: it adds to an expansion's count, and a
/// definition's fact stands as the run left it only where the site has one already.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) enum Use {
    /// With the mode it was met in: a run may change it on the way (a box, a paragraph's end).
    Expansion(Span, Sym, crate::engine::mode::Modes),
    /// In the environments it was made in: the call's own are the replay's there ([`Use::under`]).
    Definition(super::DefSite),
    /// What TeX read a token of the user's files as: an argument's token stands at the replay's.
    Type(Span, crate::analysis::roles::Ty),
    /// A `\csname` formed a name from the user's text there, after this prefix
    /// ([`crate::analysis::observe::slot`]): an argument's token stands at the replay's.
    Slot(Span, Sym),
    /// This name (`None`: the document) called that one, and whether its own text named it
    /// ([`super::Analysis::observed`]). Last, in the log: one more than the calls open, where that was past the
    /// innermost recording's call, else 0. In a kept effect: 1 where past its own, so that the caller is the replay's.
    Call(Option<Sym>, Sym, bool, u32),
}

/// The package and the environments ([`super::nest_id`]) a call is in: part of the site of what it defines.
type Home = (Option<Sym>, u32);

impl Use {
    /// This use, met by a call at home in `was`, as a call at home in `now` meets it. `None` where it was made in
    /// another package or environment and the two differ: which one it is made in there is not known. `moved_to`: where
    /// its tokens stand there, as a name handed over is defined where it stands.
    fn under(self, was: Home, now: Home, moved_to: impl Fn(Span) -> Span) -> Option<Use> {
        fn moved<T: PartialEq>(at: T, was: T, now: T) -> Option<T> {
            if was == now { Some(at) } else { (at == was).then_some(now) }
        }
        match self {
            Use::Definition((at, name, package, nest)) => {
                Some(Use::Definition((moved_to(at), name, moved(package, was.0, now.0)?, moved(nest, was.1, now.1)?)))
            }
            u => Some(u),
        }
    }

    /// A cheap mix of its place and name: its high bits are a table's index.
    fn mix(&self) -> u64 {
        let (at, n) = match *self {
            Use::Expansion(at, name, ..) => (at, name.0),
            Use::Definition((at, name, ..)) => (at, !name.0),
            Use::Type(at, _) => (at, u32::MAX),
            Use::Slot(at, prefix) => (at, !prefix.0 ^ 1),
            Use::Call(by, name, ..) => (Span { line: by.map_or(0, |s| s.0), ..Span::default() }, name.0),
        };
        let h = (u64::from(at.line) << 32 | u64::from(at.col)) ^ u64::from(at.file) << 48 ^ u64::from(n);
        h.wrapping_mul(FIBONACCI)
    }

    /// Its slot in [`Machine::memo_use_recent`].
    fn slot(&self) -> usize {
        (self.mix() >> (u64::BITS - RECENT.trailing_zeros())) as usize
    }
}

/// A vertex by its site: its place, name and tag ([`crate::analysis::graph::DependencyGraph::find`]).
type VertexKey = (Span, Sym, crate::analysis::graph::VertexTag);

/// An expansion site a run made at a token of its arguments, as a replay makes it again
/// ([`Machine::sites_again`]).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct SiteAgain {
    name: Sym,
    at: Span,
    /// Of its vertex: a primitive with a definition is a use, not a call.
    tag: crate::analysis::graph::VertexTag,
    meaning: Option<crate::analysis::facts::MeaningKind>,
    within: Option<VertexKey>,
    held: Option<Sym>,
    cds: Vec<(VertexKey, u32)>,
    depth: usize,
    mode: crate::engine::mode::Modes,
    package: Option<Sym>,
    /// [`crate::analysis::facts::Expansion::tokenized`], and whether what followed the call had no part in it.
    tokenized: (bool, bool),
}

/// A definition site a run met, by its place in [`Memo::uses`], and the text it left the site's fact with.
type DefText = (u32, Option<Rc<crate::engine::tex::MacroDef>>);

/// What a run ended early left: the `\\endgroup` that ended it, if one did, the tokens, and the calls whose text
/// they are ([`Memo::rest`]).
type Rest = (Option<Token>, Rc<[Token]>, Rc<[LeftOpen]>);

/// A call a run left open, innermost first: how many of the rest's tokens are read before its text ends, its name,
/// and its vertex (`None`: the run's own call).
type LeftOpen = (u32, Sym, Option<VertexKey>);

/// What decides where a run's occurrences stand ([`Machine::raised_at`]).
type Raise = (Option<(Sym, Span)>, Option<Span>, Option<Span>);

/// What a run said, as a replay says it again ([`Memo::said`]).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
enum SaidAgain {
    /// An occurrence with its kind, text, detail and place: `None` for the place its call
    /// raised at, which a replay takes from its own call.
    Occurrence(crate::engine::builtins::OccKind, String, Option<String>, Typed, Option<Span>),
    /// What was done there, the vertex it was made within, and the user's command it stood for
    /// ([`Machine::raised_at`]), each `None` where it is the call's own.
    Did(Deed, Option<VertexKey>, Option<Span>),
}

impl SaidAgain {
    fn same(&self, other: &SaidAgain) -> bool {
        match (self, other) {
            (Self::Occurrence(a, b, c, t, d), Self::Occurrence(e, f, g, u, h)) => (a, b, c, t, d) == (e, f, g, u, h),
            (Self::Did(Deed::Name(a), v, p), Self::Did(Deed::Name(b), w, q)) => (a, v, p) == (b, w, q),
            (Self::Did(Deed::Color(a, s), v, p), Self::Did(Deed::Color(b, t), w, q)) => (a, s, v, p) == (b, t, w, q),
            (Self::Did(Deed::Stack(a, b, s), v, p), Self::Did(Deed::Stack(c, d, t), w, q)) => {
                (a, b, s, v, p) == (c, d, t, w, q)
            }
            (Self::Did(Deed::Write(a), v, p), Self::Did(Deed::Write(b), w, q)) => {
                (v, p, a.stream, &a.line, &a.lines, a.span) == (w, q, b.stream, &b.line, &b.lines, b.span)
                    && same_tokens(&a.text, &b.text)
                    && same_tokens(a.later.as_deref().unwrap_or_default(), b.later.as_deref().unwrap_or_default())
            }
            _ => false,
        }
    }
}

/// What a run does that is more than an assignment, and that a replay does again at its own call.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum Deed {
    Write(WriteText),
    /// A definition of a name `\csname` built: a key, where the user's call gave part of it
    /// ([`crate::analysis::observe::key_name`]).
    Name(Sym),
    /// The literal of a color change, and what one does to its stack, each at its command.
    Color(Rc<str>, Span),
    Stack(Option<i64>, crate::analysis::facts::StackOp, Span),
}

/// A `\write` with its text expanded, all it does a function of this and of the call it stands in.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct WriteText {
    pub stream: Option<i64>,
    /// Its text: what is recorded of it.
    pub text: Rc<[Token]>,
    /// What an `\immediate` one prints.
    pub line: Option<Rc<str>>,
    /// The text one not `\immediate` leaves to the next shipout.
    pub later: Option<Rc<[Token]>>,
    /// Where `\the\inputlineno` printed the line (a warning's `on input line 7`): its first token
    /// and their number in `text`, and its first byte in `line`. Nothing else read those digits,
    /// so a replay prints its own line there.
    pub lines: Rc<[(u32, u32, u32)]>,
    pub span: Span,
}

impl WriteText {
    /// This write on input line `line`.
    fn on_line(self, line: u32) -> WriteText {
        let digits = line.to_string();
        let (Some(printed), false) = (&self.line, self.lines.is_empty()) else { return self };
        let (mut text, mut print, mut lines) = (Vec::new(), String::new(), Vec::new());
        let (mut at, mut byte) = (0, 0);
        for &(from, len, start) in self.lines.iter() {
            let (from, start) = (from as usize, start as usize);
            text.extend_from_slice(&self.text[at..from]);
            print.push_str(&printed[byte..start]);
            lines.push((text.len() as u32, digits.len() as u32, print.len() as u32));
            let like = self.text[from];
            let digit = |c| Token { tok: crate::engine::tex::Tok::Chr(c, crate::engine::tex::Catcode::Other), ..like };
            text.extend(digits.chars().map(digit));
            print.push_str(&digits);
            (at, byte) = (from + len as usize, start + len as usize);
        }
        text.extend_from_slice(&self.text[at..]);
        print.push_str(&printed[byte..]);
        WriteText { text: text.into(), line: Some(print.into()), lines: lines.into(), ..self }
    }
}

/// What open recordings hold of what was said ([`Machine::memo_said`]).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum Again {
    Said(crate::engine::builtins::OccKind, String, Option<String>, Typed, Span),
    Did(Box<Did>),
}

/// What a recorded run did: where it stood, and what it counted.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Did {
    deed: Deed,
    raise: Raise,
    site: Option<(Sym, Span)>,
    package: Option<Sym>,
    certain: bool,
    conds: usize,
    within: Option<NodeId>,
    /// The occurrences it made.
    rows: std::ops::Range<usize>,
    /// How much it added to each of [`WROTE`] and to [`Machine::side_effects`].
    counted: ([usize; 3], u64),
}

/// What a write adds to in [`Counts::said`]: occurrences, files written, lines written.
const WROTE: [usize; 3] = [1, 3, 5];

/// Slots of [`Machine::memo_use_recent`], a power of two.
pub(super) const RECENT: usize = 256;

/// 2^64 over the golden ratio: multiplying by it spreads a key over the top bits, which pick a slot.
const FIBONACCI: u64 = 0x9E37_79B9_7F4A_7C15;

/// What a run did besides assignments: what it said, and the `\aftergroup` tokens it gave the
/// caller's group. Most runs hold neither.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Told {
    said: Vec<SaidAgain>,
    after: Vec<Token>,
}

/// A call's kept effect: called again on the same arguments while every
/// name its run read holds what it held then, the call makes the run's
/// assignments, each local or global as the run left it. Exact.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Memo {
    #[serde(with = "crate::fixed::shared")]
    args: Rc<[Vec<Token>]>,
    stand: Stand,
    /// Whether the run looked at the list's end alone.
    #[serde(default)]
    end: bool,
    /// What it did to the list, in order ([`ListOp`]).
    #[serde(default)]
    ops: Rc<[ListCommand]>,
    /// Each name read, whether more than its meaning, and what it held.
    reads: Vec<(u32, bool, Option<Part>)>,
    /// More values one read (by index) may hold, each with its run's steps: runs that differed only there made the
    /// same effect, so it stands for each ([`merged`]). One read at most: a second would admit pairs no run met.
    more: Vec<(u32, Option<Part>, u64)>,
    /// Its heat: replays since kept, plus the heat of the variant it displaced (frequency with
    /// dynamic aging). The hottest stay, and a newcomer competes with them ([`Memos::hold`]).
    #[serde(skip)]
    hits: std::cell::Cell<u32>,
    /// Each name read for its kind alone ([`crate::engine::env::Env::kind`]), and that kind.
    kinds: Vec<(u32, crate::engine::env::Kind)>,
    /// The names the run gave the read log of enclosing records
    /// ([`crate::engine::env::Env::reads_since`]), a subset of `reads`: a replay logs these, no more.
    logged: Vec<Sym>,
    /// Occurrences the run made or said again and its writes, in order: a replay makes or says
    /// them again. One with a place of its own was said before it, and must still be where it replays.
    told: Option<Rc<Told>>,
    /// The sites the run met, each with how often: a replay needs them and counts them too,
    /// so uses do not depend on which calls were replayed. A loop meets few sites many times.
    #[serde(with = "crate::fixed::shared")]
    uses: Rc<[(Use, u32)]>,
    /// Names the run read at a call in the user's files ([`crate::analysis::observe::read_name`]),
    /// matched to the labels once the run ended: a replay reads them at its own call.
    names: Rc<[Sym]>,
    /// What it assigned, and whether globally: the writes outside every group it left open, then
    /// each such group's ([`Memo::opens`]).
    writes: Vec<(Sym, Binding, bool)>,
    /// The groups it opened and left open, outermost first: the index in `writes` of the first
    /// assignment made in each, its kind and where it was opened. A replay opens it there.
    #[serde(default)]
    opens: Rc<[(u32, crate::engine::env::GroupKind, Span)]>,
    /// The box registers among `writes`, by index. They held no text and got none
    /// ([`Machine::set_box_chars`]); where one holds text, a replay empties it.
    #[serde(default)]
    boxes: Rc<[(u32, i64)]>,
    /// How it broke the text ([`crate::analysis::observe::breaks_since`]).
    #[serde(default)]
    breaks: u8,
    /// The text each definition site the run met was left with: a replay gives the site's
    /// fact that text, as the run did ([`Machine::site_rerun`]).
    texts: Rc<[DefText]>,
    /// Each name it defined, with all it was left calling, and those its own text names: a replay leaves it so.
    #[serde(default)]
    calling: Rc<[Calling]>,
    home: Home,
    /// What its arguments, its own text and the texts it read (by read, none left out) count as ([`Machine::sides`]).
    sides: (u64, Rc<[(u32, u64)]>),
    /// The expl3 variables it passed in the user's files ([`crate::analysis::facts::Facts::vars`]):
    /// rows a run adds every time, so a replay adds them again.
    vars: Rc<[crate::analysis::facts::VarUse]>,
    /// A run that closed its caller's group: its `\\endgroup`, and the tokens its text had left
    /// to read. A call that reads past its text leaves that call's token ([`Machine::end_calls_at_hop`]).
    /// A replay closes the group, if any, and reads them.
    rest: Option<Rest>,
    /// The steps the run stands for ([`Machine::memo_steps`]), which a replay counts again ([`Memo::stood`]).
    #[serde(default)]
    steps: u64,
    approximated: bool,
    /// Whether the run named an unknown value ([`Machine::mints`]): a replay counts as one
    /// naming too, for the runs around it.
    minted: bool,
    /// Whether the run was one of the build run before, not yet made this run's ([`Machine::moved_memo`]).
    carried: bool,
    /// Whether its places still name files by the run before's numbers ([`Machine::translated`]).
    foreign: bool,
    /// The colors it used, tested or aliased at the document's call, in order
    /// ([`crate::analysis::facts::ColorUse`]). A replay uses them again at its own call
    /// ([`Machine::color_uses_moved`]).
    colors: Rc<[(String, crate::analysis::facts::CsnameRole)]>,
    /// What its run added to the graph.
    edges: CallEdges,
    /// The places of the user's tokens it wrote, and the reads (by index) that held them: a
    /// replay writes each where its own arguments and reads hold it ([`Memo::places`]).
    #[serde(default)]
    carried_spans: Rc<[Span]>,
    #[serde(default)]
    pinned: Rc<[u32]>,
    /// Those of them its own text holds, which stay where they are.
    #[serde(default)]
    fixed: Rc<[Span]>,
    /// The expansion sites it made at its arguments' tokens: a replay makes each again at its own
    /// ([`Machine::remake_sites`]).
    #[serde(default)]
    sites: Rc<[SiteAgain]>,
    #[serde(skip)]
    met: Met,
    /// When its reads were last found to hold: only names changed since are compared again.
    #[serde(skip)]
    held: std::cell::Cell<crate::engine::env::Moment>,
}

/// A name, what it calls, and what its own text was seen to call ([`Memo::calling`]).
type Calling = (Sym, Box<[Sym]>, Box<[Sym]>);

/// The facts of a kept effect's expansion sites as last found, one per use: a fact names its
/// site, so it is read again instead of looked up ([`Machine::met_fact`]). And [`Memo::wrote`],
/// once asked (0: not yet). A copy starts anew.
#[derive(Debug, Default)]
struct Met(std::cell::OnceCell<Box<[std::cell::Cell<u32>]>>, std::cell::Cell<u64>, std::cell::OnceCell<Spots>);

impl Clone for Met {
    fn clone(&self) -> Self {
        Met::default()
    }
}

/// A set of places, sorted: a bit per line turns most questions away unsearched.
#[derive(Debug, Default)]
struct Spots {
    lines: u64,
    at: Vec<Span>,
}

impl Spots {
    fn of(spans: impl IntoIterator<Item = Span>) -> Spots {
        let mut at: Vec<Span> = spans.into_iter().collect();
        at.sort_unstable_by_key(|s| span_key(*s));
        at.dedup();
        Spots { lines: at.iter().fold(0, |l, s| l | 1 << (s.line % 64)), at }
    }

    fn has(&self, at: &Span) -> bool {
        self.lines >> (at.line % 64) & 1 == 1 && self.at.binary_search_by_key(&span_key(*at), |s| span_key(*s)).is_ok()
    }

    /// Those of `spans` it has: a long text is sorted no further than that.
    fn among(&self, spans: impl Iterator<Item = Span>) -> Spots {
        Spots::of(spans.filter(|s| self.has(s)))
    }
}

/// Whether the main loop sets `t` as a letter, another character or a space.
pub(super) fn is_text(t: &Token) -> bool {
    use crate::engine::tex::{Catcode, Tok};
    matches!(t.tok, Tok::Chr(_, Catcode::Letter | Catcode::Other | Catcode::Space))
}

/// An order on places.
fn span_key(s: Span) -> (FileId, u32, u32) {
    (s.file, s.line, s.col)
}

/// Where a kept effect's run had its arguments' tokens, and where a call now has them.
struct Moved {
    was: Vec<Span>,
    now: Vec<Span>,
    /// A bit per line of `was`: most places asked about are no argument's.
    lines: u64,
}

impl Moved {
    fn of(was: &[Vec<Token>], now: &[Vec<Token>]) -> Moved {
        let spans = |a: &'_ [Vec<Token>]| a.iter().flatten().map(|t| t.span).collect::<Vec<_>>();
        if stay(was, now) {
            return Moved { was: Vec::new(), now: Vec::new(), lines: 0 };
        }
        let (was, now) = (spans(was), spans(now));
        let lines = was.iter().fold(0, |l, s| l | 1 << (s.line % 64));
        Moved { was, now, lines }
    }

    /// The places a read has moved count too.
    fn read(&mut self, places: &Places) {
        for (&was, &now) in places {
            if was != now && !self.was.contains(&was) {
                self.was.push(was);
                self.now.push(now);
                self.lines |= 1 << (was.line % 64);
            }
        }
    }

    fn at(&self, at: Span) -> Span {
        match self.lines >> (at.line % 64) & 1 {
            0 => at,
            _ => self.was.iter().position(|&w| w == at).map_or(at, |i| self.now[i]),
        }
    }
}

/// Whether equal arguments stand at one place: the same text, not only an equal one.
fn stay(was: &[Vec<Token>], now: &[Vec<Token>]) -> bool {
    was.iter().flatten().zip(now.iter().flatten()).all(|(a, b)| a.span == b.span)
}

/// Where a replay has each token of the user's that its run wrote; empty where all stand as the run had them.
type Places = crate::fixed::HashMap<Span, Span>;

impl Memo {
    /// A print of all it assigned ([`read_print`]): equal wherever [`merged`] finds the same
    /// assignments, so a variant that wrote otherwise is passed over uncompared.
    fn wrote(&self) -> u64 {
        use std::hash::{BuildHasher, Hash, Hasher};
        let known = &self.met.1;
        if known.get() == 0 {
            let mut h = crate::engine::tex::NameHash.build_hasher();
            self.writes.iter().for_each(|(sym, b, global)| (sym, global, read_print(true, Some(b))).hash(&mut h));
            known.set(h.finish() | 1);
        }
        known.get()
    }

    fn said(&self) -> &[SaidAgain] {
        self.told.as_ref().map_or(&[], |t| &t.said)
    }

    fn after(&self) -> &[Token] {
        self.told.as_ref().map_or(&[], |t| &t.after)
    }

    /// The steps of the run that met what `env` holds: a loop to a bound takes as many as the bound says, whatever
    /// it leaves.
    fn stood(&self, env: &crate::engine::env::Env) -> u64 {
        let Some(&(i, ..)) = self.more.first() else { return self.steps };
        let (sym, value, own) = &self.reads[i as usize];
        let now = env.peek(*sym);
        let other = || self.more.iter().find(|m| Part::read_alike(now, m.1.as_ref(), *value));
        if Part::read_alike(now, own.as_ref(), *value) { self.steps } else { other().map_or(self.steps, |m| m.2) }
    }

    /// Where a call of `code` on `args` in `env` has the tokens its run met or wrote; empty where all stand as they did.
    fn places(
        &self,
        env: &crate::engine::env::Env,
        args: &[Vec<Token>],
        code: &crate::engine::tex::MacroDef,
    ) -> Option<Places> {
        let mut places = self.wrote_at(env, args)?;
        self.met_at(env, args, code, &mut places).then_some(places)
    }

    /// Adds where a call has the tokens its run met or wrote, that an argument or a read holds from another place now:
    /// one text a package gives two names stands at two places. `false` where two places hold one of them.
    fn met_at(
        &self,
        env: &crate::engine::env::Env,
        args: &[Vec<Token>],
        code: &crate::engine::tex::MacroDef,
        places: &mut Places,
    ) -> bool {
        let texts = || {
            self.reads.iter().enumerate().filter_map(|(i, (sym, value, own))| {
                let (own, now) = (own.as_deref()?, env.peek(*sym)?);
                let more = self.more.iter().filter(move |m| m.0 as usize == i).filter_map(|m| m.1.as_deref());
                let was = std::iter::once(own).chain(more);
                Some((was, now, *value))
            })
        };
        let spans = || self.args.iter().flatten().zip(args.iter().flatten()).map(|(a, b)| (a.span, b.span));
        let mut moved: Vec<(Span, Span)> = spans().filter(|(a, b)| a != b).collect();
        for (mut was, now, value) in texts() {
            if was.clone().any(|b| one_text(b, now)) {
                continue;
            }
            let Some(was) = was.find(|b| crate::engine::env::same_part(Some(now), Some(b), value)) else { continue };
            stands_at(was, now, value, &mut |a, b| {
                if a != b {
                    moved.push((a, b));
                }
                true
            });
        }
        if !moved.is_empty() {
            let met = self.met.2.get_or_init(|| self.met_or_wrote());
            moved.retain(|(a, _)| met.has(a) && !places.contains_key(a));
        }
        if moved.is_empty() {
            return true;
        }
        let from = Spots::of(moved.iter().map(|m| m.0));
        let mut put = |was: Span, now: Span| !from.has(&was) || *places.entry(was).or_insert(now) == now;
        moved.into_iter().all(|(a, b)| put(a, b))
            && code.replacement_text.iter().all(|t| put(t.span, t.span))
            && spans().all(|(a, b)| put(a, b))
            && texts().all(|(mut was, now, value)| {
                let Some(was) = was.find(|b| crate::engine::env::same_part(Some(now), Some(b), value)) else {
                    return true;
                };
                stands_at(was, now, value, &mut put)
            })
            // Said at its own place, a thing was said by the run's call and not by another.
            && !self.said().iter().any(|s| matches!(s, SaidAgain::Occurrence(.., Some(at)) if from.has(at)))
    }

    /// Where the tokens stand that its run met, wrote or left to read.
    fn met_or_wrote(&self) -> Spots {
        let mut at: Vec<Span> = Vec::new();
        at.extend(self.uses.iter().filter_map(|(u, _)| match *u {
            Use::Expansion(at, ..) | Use::Type(at, _) | Use::Slot(at, _) | Use::Definition((at, ..)) => Some(at),
            Use::Call(..) => None,
        }));
        self.writes.iter().for_each(|w| at.extend(spans_of(&w.1)));
        at.extend(self.rest.iter().flat_map(|r| r.1.iter()).chain(self.after()).map(|t| t.span));
        Spots::of(at)
    }

    /// Where a call on `args` in `env` has the user's tokens the run wrote ([`Memo::carried_spans`]).
    /// An argument or read with the run's text holds its tokens. `None` where two places hold one
    /// text: no run here would say which one it wrote.
    fn wrote_at(&self, env: &crate::engine::env::Env, args: &[Vec<Token>]) -> Option<Places> {
        let mut places = Places::default();
        if self.carried_spans.is_empty()
            || stay(&self.args, args)
                && self.pinned.iter().all(|&i| {
                    let (sym, _, b) = &self.reads[i as usize];
                    b.as_deref().zip(env.peek(*sym)).is_some_and(|(b, now)| one_text(b, now))
                })
        {
            return Some(places);
        }
        let mut put = |was: Span, now: Span| {
            self.carried_spans.binary_search_by_key(&span_key(was), |s| span_key(*s)).is_err()
                || *places.entry(was).or_insert(now) == now
        };
        let fixed = self.fixed.iter().all(|&s| put(s, s));
        let moved = self.args.iter().flatten().zip(args.iter().flatten()).all(|(a, b)| put(a.span, b.span));
        let read = self.pinned.iter().all(|&i| {
            let (sym, value, b) = &self.reads[i as usize];
            let now = env.peek(*sym);
            let held = std::iter::once(b).chain(self.more.iter().filter(|m| m.0 == i).map(|m| &m.1));
            let mut held = held.filter(|b| crate::engine::env::same_part(now, b.as_deref(), *value));
            let (Some(Some(was)), Some(now)) = (held.next(), now) else { return false };
            let (was, now) = (spans_of(was), spans_of(now));
            was.len() == now.len() && was.into_iter().zip(now).all(|(a, b)| put(a, b))
        });
        if !(fixed && moved && read) {
            return None;
        }
        if places.iter().all(|(a, b)| a == b) {
            places.clear();
        }
        // Said at its own place, a thing was said by the run's call and not by another.
        let stays = |s: &SaidAgain| matches!(s, SaidAgain::Occurrence(.., Some(_)));
        (places.is_empty() || !self.said().iter().any(stays)).then_some(places)
    }

    /// About what it holds of its own: its rows and tokens, not the texts it shares with the run.
    pub(crate) fn bytes(&self) -> usize {
        use std::mem::size_of_val;
        let tokens = |t: &[Token]| size_of_val(t) + 2 * size_of::<usize>();
        // The list and categories count by value, as before they were shared, so the cap admits the same memos.
        type List = Option<crate::engine::mode::Natural>;
        type Cats = crate::engine::tex::CatcodeTable;
        size_of::<Memo>() + size_of::<Option<List>>() - size_of::<Option<Rc<List>>>() + size_of::<Cats>()
            - size_of::<Rc<Cats>>()
            + self.args.iter().map(|a| tokens(a)).sum::<usize>()
            + (self.reads.len() + self.more.len()) * size_of::<(u32, bool, Option<Binding>)>()
            + size_of_val(&self.kinds[..])
            + size_of_val(&self.logged[..])
            + size_of_val(&self.uses[..])
            + size_of_val(&self.names[..])
            + size_of_val(&self.writes[..])
            + size_of_val(&self.opens[..])
            + size_of_val(&self.texts[..])
            + size_of_val(&self.vars[..])
            + self.rest.as_ref().map_or(0, |r| tokens(&r.1))
            + tokens(self.after())
            + self.colors.iter().map(|c| size_of_val(c) + c.0.len()).sum::<usize>()
            + (self.said().iter())
                .map(|s| match s {
                    SaidAgain::Occurrence(_, key, ..) => size_of_val(s) + key.len(),
                    SaidAgain::Did(Deed::Write(w), ..) => size_of_val(s) + size_of_val(&w.text[..]),
                    SaidAgain::Did(..) => size_of_val(s),
                })
                .sum::<usize>()
            + size_of_val(&self.ops[..])
            + size_of_val(&self.carried_spans[..])
            + size_of_val(&self.fixed[..])
            + self.edges.bytes()
    }
}

/// The kept effects by [`memo_key`], each key's in the order last used, and the keys in
/// that order: past `limits.call_memo_bytes` the least recently used key goes first.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(from = "KeptMemos", into = "KeptMemos")]
pub(crate) struct Memos {
    map: crate::fixed::LookupMap<u64, Vec<Rc<Memo>>>,
    /// Bytes held ([`Memo::bytes`]).
    pub(crate) bytes: usize,
    /// Each key's last use, and the keys by it.
    used: crate::fixed::LookupMap<u64, u64>,
    order: std::collections::BTreeMap<u64, u64>,
    tick: u64,
    /// Keys with several variants, as looked up since ([`Sieve`]). Kept in step with `map`.
    sieves: crate::fixed::LookupMap<u64, Sieve>,
    /// Instead of `map` in a saved state a later one follows ([`Memos::lend`]).
    lent: Vec<(u64, Vec<std::rc::Weak<Memo>>)>,
}

/// [`Memos`] as stored.
#[derive(serde::Serialize, serde::Deserialize)]
struct KeptMemos {
    #[serde(with = "crate::fixed::shared::lists")]
    map: crate::fixed::LookupMap<u64, Vec<Rc<Memo>>>,
    bytes: usize,
    used: crate::fixed::LookupMap<u64, u64>,
    order: std::collections::BTreeMap<u64, u64>,
    tick: u64,
}

impl From<KeptMemos> for Memos {
    fn from(KeptMemos { map, bytes, used, order, tick }: KeptMemos) -> Self {
        Memos { map, bytes, used, order, tick, ..Memos::default() }
    }
}

impl From<Memos> for KeptMemos {
    fn from(Memos { map, bytes, used, order, tick, .. }: Memos) -> Self {
        KeptMemos { map, bytes, used, order, tick }
    }
}

/// A copy holds what is still there of what it lent. Its sieves are built as it looks up.
impl Clone for Memos {
    fn clone(&self) -> Self {
        let (map, bytes) = (self.map.clone(), self.bytes);
        let mut copy = Memos {
            map,
            bytes,
            used: self.used.clone(),
            order: self.order.clone(),
            tick: self.tick,
            ..Memos::default()
        };
        if !self.lent.is_empty() {
            let there = |(key, kept): &(u64, Vec<std::rc::Weak<Memo>>)| {
                let kept: Vec<_> = kept.iter().filter_map(std::rc::Weak::upgrade).collect();
                (!kept.is_empty()).then_some((*key, kept))
            };
            copy.map = self.lent.iter().filter_map(there).collect();
            copy.bytes = copy.map.values().flatten().map(|m| m.bytes()).sum();
            copy.used.retain(|key, _| copy.map.contains_key(key));
            copy.order.retain(|_, key| copy.map.contains_key(key));
        }
        copy
    }
}

impl Memos {
    /// Leaves the effects to the states after this one: each stays here only while one of them holds it. A saved state
    /// held every effect the run let go since, past `limits.call_memo_bytes` once per state.
    pub(crate) fn lend(&mut self) {
        let lent = std::mem::take(&mut self.map).into_iter();
        self.lent.extend(lent.map(|(key, kept)| (key, kept.iter().map(Rc::downgrade).collect())));
        self.sieves = Default::default();
    }

    fn touch(&mut self, key: u64) {
        self.tick += 1;
        if let Some(old) = self.used.insert(key, self.tick) {
            self.order.remove(&old);
        }
        self.order.insert(self.tick, key);
    }

    /// Keeps `memo` for `key`: merged into a variant of the same effect where one read alone
    /// tells them apart ([`merged`], up to `values` values), else as a variant of its own.
    /// Past `variants` the coldest one gives way ([`Memo::hits`], the least recently used
    /// among equals), past `cap` bytes the least recently used keys. One larger than `cap`
    /// is kept alone.
    fn hold(
        &mut self,
        key: u64,
        memo: Memo,
        (variants, values, cap): (usize, usize, usize),
        graph: &DependencyGraph,
    ) -> (Rc<Memo>, Held) {
        while self.bytes + memo.bytes() > cap {
            let Some((_, old)) = self.order.pop_first() else { break };
            self.used.remove(&old);
            self.sieves.remove(&old);
            let gone: usize = self.map.remove(&old).unwrap_or_default().iter().map(|m| m.bytes()).sum();
            self.bytes = self.bytes.saturating_sub(gone);
        }
        let kept = self.map.entry(key).or_default();
        let mut sieve = self.sieves.remove(&key);
        let mut held = Held::New;
        let mut age = 0;
        let memo = match kept.iter().enumerate().find_map(|(i, e)| Some((i, merged(e, &memo, values, graph)?))) {
            Some((i, m)) => {
                let old = kept.remove(i);
                sieve.iter_mut().for_each(|s| s.remove(&old));
                self.bytes = self.bytes.saturating_sub(old.bytes());
                m.hits.set(old.hits.get());
                held = Held::Merged;
                m
            }
            None => memo,
        };
        while kept.len() >= variants.max(1) {
            let cold = (0..kept.len()).min_by_key(|&i| kept[i].hits.get()).unwrap_or(0);
            let old = kept.remove(cold);
            age = age.max(old.hits.get());
            sieve.iter_mut().for_each(|s| s.remove(&old));
            self.bytes = self.bytes.saturating_sub(old.bytes());
            held = Held::Evicted;
        }
        if held == Held::Evicted {
            memo.hits.set(age);
        }
        let bytes = memo.bytes();
        let memo = Rc::new(memo);
        kept.push(memo.clone());
        if let Some(mut sieve) = sieve.filter(|s| s.gone <= kept.len()) {
            sieve.insert(&memo);
            self.sieves.insert(key, sieve);
        }
        self.bytes += bytes;
        self.touch(key);
        (memo, held)
    }

    /// `key`'s variant `at` made `new`, or dropped: a carried effect made this run's ([`Machine::moved_memo`]).
    fn replace(&mut self, key: u64, at: usize, new: Option<Memo>) -> Option<Rc<Memo>> {
        let kept = self.map.get_mut(&key)?;
        let old = kept.remove(at);
        self.bytes = self.bytes.saturating_sub(old.bytes());
        let sieve = self.sieves.get_mut(&key);
        let new = new.map(Rc::new);
        if let Some(sieve) = sieve {
            sieve.remove(&old);
            new.iter().for_each(|m| sieve.insert(m));
        }
        if let Some(m) = &new {
            self.bytes += m.bytes();
            kept.insert(at, m.clone());
        }
        new
    }

    /// A replay of `key`'s variant `at`: it and its key are used last.
    fn use_variant(&mut self, key: u64, at: usize) {
        if let Some(kept) = self.map.get_mut(&key) {
            let m = kept.remove(at);
            m.hits.set(m.hits.get().saturating_add(1));
            kept.push(m);
        }
        self.touch(key);
    }
}

/// What [`Memos::hold`] did with a new effect.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    New,
    Merged,
    Evicted,
}

/// The same tokens at the same places.
fn same_tokens(a: &[Token], b: &[Token]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.tok == y.tok && x.span == y.span)
}

/// Whether `e` meets the same sites as `n` where `n` ran ([`Use::under`]).
fn uses_alike(e: &Memo, n: &Memo) -> bool {
    let there = |u: Use| u.under(e.home, n.home, |at| at);
    e.uses.iter().zip(n.uses.iter()).all(|(a, b)| a.1 == b.1 && there(a.0) == Some(b.0))
}

/// `e` widened to stand for `n` too, where both made the same effect and read the same names
/// alike but for one, which `e` may already hold several values of: its guard is then exactly
/// the two guards' union. `None` where they differ otherwise, or that read would hold more
/// than `values` values. A guard over two differing reads would admit pairs neither run met.
fn merged(e: &Memo, n: &Memo, values: usize, graph: &DependencyGraph) -> Option<Memo> {
    use crate::engine::env::same_part;
    // Every part of an effect is compared below or named here: one left out was replayed for a run that had another.
    #[rustfmt::skip]
    let Memo {
        args: _, stand: _, end: _, ops: _, kinds: _, logged: _, told: _, uses: _, names: _, writes: _, opens: _,
        boxes: _, breaks: _, texts: _, calling: _, home: _, sides: _, vars: _, rest: _, approximated: _, minted: _, carried: _,
        foreign: _, colors: _, edges: _, carried_spans: _, pinned: _, fixed: _, sites: _,
        // Widened: which run's value a read holds tells its steps ([`Memo::stood`]).
        reads: _, more: _, steps: _,
        // Its use here, no part of the effect.
        hits: _, met: _, held: _,
    } = e;
    // The prints first: a key's variants mostly write and read the same names, and comparing
    // equal texts costs their length.
    let part = |a: &Option<Part>, b: &Option<Part>, value| {
        a.as_ref().is_some_and(|p| p.0.made) == b.as_ref().is_some_and(|p| p.0.made)
            && a.as_ref().map(|p| p.print(value)) == b.as_ref().map(|p| p.print(value))
            && same_part(a.as_deref(), b.as_deref(), value)
    };
    // Cheap checks first: they tell most variants apart.
    let rest = |m: &Memo| {
        m.rest.as_ref().map(|(c, r, open)| {
            (c.is_some(), c.iter().chain(&r[..]).map(|t| (t.tok, t.span)).collect::<Vec<_>>(), open.clone())
        })
    };
    let size = |m: &Memo| (m.args.len(), m.reads.len(), m.writes.len(), m.uses.len(), m.names.len(), m.kinds.len());
    if size(e) != size(n) || e.wrote() != n.wrote() || e.stand != n.stand || (e.end, &e.ops) != (n.end, &n.ops) {
        return None;
    }
    let same_writes = e.writes.iter().zip(&n.writes).all(|((s, b, g), (t, c, h))| {
        s == t
            && g == h
            && same_part(Some(b), Some(c), true)
            && stands_at(b, c, true, &mut |x, y| x == y)
            && (b.global, &b.defs, &b.may) == (c.global, &c.defs, &c.may)
    });
    if !same_writes {
        return None;
    }
    let mut differ = None;
    for (i, ((s, v, a), (t, w, b))) in e.reads.iter().zip(&n.reads).enumerate() {
        if (s, v) != (t, w) {
            return None;
        }
        let held = part(a, b, *v) || e.more.iter().any(|(j, m, _)| *j as usize == i && part(m, b, *v));
        if !held {
            if differ.is_some() {
                return None;
            }
            differ = Some(i);
        }
    }
    let same_effect = (e.approximated, e.minted, e.carried, e.foreign)
        == (n.approximated, n.minted, n.carried, n.foreign)
        && n.more.is_empty()
        && e.kinds == n.kinds
        && e.logged == n.logged
        && e.names == n.names
        && e.sides == n.sides
        && e.breaks == n.breaks
        && e.args.iter().zip(n.args.iter()).all(|(a, b)| same_tokens(a, b))
        && uses_alike(e, n)
        && e.vars == n.vars
        && e.said().len() == n.said().len()
        && e.said().iter().zip(n.said()).all(|(a, b)| a.same(b))
        && e.colors == n.colors
        && (&e.pinned, &e.carried_spans, &e.fixed) == (&n.pinned, &n.carried_spans, &n.fixed)
        && e.sites == n.sites
        && (&e.opens, &e.boxes) == (&n.opens, &n.boxes)
        && e.calling == n.calling
        && e.texts.len() == n.texts.len()
        && e.texts.iter().zip(n.texts.iter()).all(|(a, b)| {
            a.0 == b.0
                && match (&a.1, &b.1) {
                    (Some(x), Some(y)) => super::identical_text(x, y),
                    (x, y) => x.is_none() && y.is_none(),
                }
        })
        && same_tokens(e.after(), n.after())
        && rest(e) == rest(n)
        && e.edges.alike(&n.edges, graph);
    if !same_effect {
        return None;
    }
    let mut m = e.clone();
    match differ {
        Some(i) if e.more.iter().any(|(j, ..)| *j as usize != i) || e.more.len() + 2 > values => return None,
        Some(i) => m.more.push((i as u32, n.reads[i].2.clone(), n.steps)),
        // The same reads and other steps: what told the runs apart is in neither's guard, the later one is nearer.
        None if e.more.is_empty() => m.steps = n.steps,
        None => {}
    }
    Some(m)
}

/// An empty [`Machine::memo_use_recent`].
pub(super) fn recent_uses() -> Box<[usize; RECENT]> {
    Box::new([0; RECENT])
}

/// `now` as one shared table, the last one handed out where equal: kept effects taken
/// under one table share it, and [`Stand::fits`] compares them by address, not 256 bytes.
fn shared_catcodes(now: &crate::engine::tex::CatcodeTable) -> Rc<crate::engine::tex::CatcodeTable> {
    thread_local!(static LAST: std::cell::RefCell<Option<Rc<crate::engine::tex::CatcodeTable>>> = Default::default());
    LAST.with_borrow_mut(|last| match last {
        Some(t) if **t == *now => t.clone(),
        _ => last.insert(Rc::new(now.clone())).clone(),
    })
}

impl crate::fixed::shared::Counted for Use {}

/// `uses` once each with how often, in the order first met. Every kept effect asks: the table
/// is marked by pass, never cleared, as [`crate::engine::env::Distinct`]'s.
fn counted(uses: &[&[(Use, u32)]]) -> Rc<[(Use, u32)]> {
    thread_local!(static MET: std::cell::RefCell<(u32, Vec<(u32, u32)>)> = Default::default());
    let len: usize = uses.iter().map(|u| u.len()).sum();
    let mut out: Vec<(Use, u32)> = Vec::with_capacity(len.min(64));
    MET.with_borrow_mut(|(pass, met)| {
        let size = (2 * len).next_power_of_two().max(1 << 8);
        if met.len() < size || *pass == u32::MAX {
            (*pass, *met) = (0, vec![(0, 0); size]);
        }
        *pass += 1;
        let (mask, shift) = (met.len() - 1, 64 - met.len().trailing_zeros());
        for &(u, n) in uses.iter().copied().flatten() {
            let mut at = (u.mix() >> shift) as usize;
            // Half the table stays free: the probe ends.
            while met[at].0 == *pass && out[met[at].1 as usize].0 != u {
                at = (at + 1) & mask;
            }
            match met[at].0 == *pass {
                true => out[met[at].1 as usize].1 = out[met[at].1 as usize].1.saturating_add(n),
                false => {
                    met[at] = (*pass, out.len() as u32);
                    out.push((u, n));
                }
            }
        }
        // A table one long log grew is dropped, not held by the thread.
        if met.len() > 1 << 16 {
            (*pass, *met) = Default::default();
        }
    });
    out.into()
}

/// What a kept effect holds of a name it read ([`crate::engine::env::same_part`]), shared.
#[derive(Debug, Clone)]
pub(crate) struct Part(Rc<Printed>);

/// A binding, with its [`read_print`]s, for its meaning alone and with its value (0: not asked yet), and the files its
/// tokens stand in, once asked.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct Printed {
    b: Binding,
    /// Whether it had a definition: only then does a read make edges, which a replay makes again.
    made: bool,
    #[serde(skip)]
    prints: [std::cell::Cell<u64>; 2],
    #[serde(skip)]
    files: std::cell::OnceCell<Box<[FileId]>>,
}

impl Part {
    /// `b` as `kept` of it.
    fn new(b: &Binding, kept: &dyn Fn(&Binding) -> Binding) -> Part {
        Part(Rc::new(Printed {
            b: kept(b),
            made: !b.defs.is_empty(),
            prints: Default::default(),
            files: Default::default(),
        }))
    }

    /// Whether a read of `now` finds what one of `kept` found.
    fn read_alike(now: Option<&Binding>, kept: Option<&Part>, value: bool) -> bool {
        now.is_some_and(|b| !b.defs.is_empty()) == kept.is_some_and(|p| p.0.made)
            && crate::engine::env::same_part(now, kept.map(|p| &**p), value)
    }

    /// [`read_print`] of it.
    fn print(&self, value: bool) -> u64 {
        let known = &self.0.prints[usize::from(value)];
        if known.get() == 0 {
            known.set(read_print(value, Some(self)));
        }
        known.get()
    }

    /// The files its tokens stand in: mostly one, a package's.
    fn files(&self) -> &[FileId] {
        self.0.files.get_or_init(|| {
            let mut files = Vec::new();
            carries_where(self, &mut |s| {
                if s.line > 0 && !files.contains(&s.file) {
                    files.push(s.file);
                }
                false
            });
            files.into()
        })
    }
}

impl std::ops::Deref for Part {
    type Target = Binding;
    fn deref(&self) -> &Binding {
        &self.0.b
    }
}

impl serde::Serialize for Part {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        crate::fixed::shared::serialize(&self.0, s)
    }
}

impl<'de> serde::Deserialize<'de> for Part {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        crate::fixed::shared::deserialize(d).map(Part)
    }
}

/// `b` as a kept effect holds it. A name still bound as the run found it (`current`) is
/// looked up by its assignment: another kept effect that read the same copy shares it.
/// A found copy is used only where it is the same part. The copy of a slot that did not
/// change since the last record that read it is found by its name alone.
fn part_of(
    env: &crate::engine::env::Env,
    sym: u32,
    b: &Binding,
    current: bool,
    part: &dyn Fn(&Binding) -> Binding,
) -> Part {
    type Parts = std::collections::HashMap<(u32, (u64, u64)), Part, crate::engine::tex::NameHash>;
    type Last = Vec<(crate::engine::env::Moment, Option<Part>)>;
    thread_local! {
        static PARTS: std::cell::RefCell<Parts> = Default::default();
        static LAST: std::cell::RefCell<Last> = Default::default();
    }
    if !current {
        return Part::new(b, part);
    }
    let (at, i) = (env.last_change(sym), sym as usize);
    let last = LAST.with_borrow(|l| l.get(i).filter(|e| e.0 == at).and_then(|e| e.1.clone()));
    if let Some(p) = last {
        return p;
    }
    // a write of this run's history: another run's (a kernel built before) is not shared
    let key = (sym, env.write_of(Sym(sym)));
    let p = PARTS.with_borrow_mut(|parts| {
        if let Some(p) = parts.get(&key).filter(|p| p.global == b.global && Part::read_alike(Some(b), Some(p), true)) {
            return p.clone();
        }
        // Bounds the thread's memory: a dropped part is built again.
        if parts.len() >= 1 << 16 {
            parts.clear();
        }
        let p = Part::new(b, part);
        parts.insert(key, p.clone());
        p
    });
    LAST.with_borrow_mut(|l| {
        if i >= l.len() {
            l.resize((i + 1).next_power_of_two(), Default::default());
        }
        l[i] = (at, Some(p.clone()));
    });
    p
}

/// What a replay compares of one name a run read ([`Machine::stands`]), hashed: equal
/// wherever that comparison holds, so a variant that read otherwise is passed over unread.
/// Texts hash by length and three tokens: a cheap filter, the comparison decides.
fn read_print(value: bool, b: Option<&Binding>) -> u64 {
    use crate::engine::value::Value;
    use std::hash::{BuildHasher, Hash, Hasher};
    let mut h = crate::engine::tex::NameHash.build_hasher();
    let text = |h: &mut _, t: &[Token]| {
        t.len().hash(h);
        [t.first(), t.get(t.len() / 2), t.last()].map(|t| t.map(|t| t.tok)).hash(h);
    };
    {
        let Some(b) = b else {
            return 0;
        };
        (b.certain, b.may.as_ref().map(|m| m.len())).hash(&mut h);
        std::mem::discriminant(&b.meaning).hash(&mut h);
        match &b.meaning {
            Meaning::Primitive(p) => p.hash(&mut h),
            Meaning::Char(c, cat) => (c, cat).hash(&mut h),
            Meaning::Register(k, n) => (k, n).hash(&mut h),
            Meaning::Macro(d) => {
                (d.long, d.outer, d.protected).hash(&mut h);
                text(&mut h, &d.replacement_text);
            }
            Meaning::Undefined | Meaning::Unknown => {}
        }
        if value {
            std::mem::discriminant(&b.value).hash(&mut h);
            match &b.value {
                Value::Int(n) | Value::Dimen(n) => n.hash(&mut h),
                Value::Glue(g) | Value::MuGlue(g) => g.width.hash(&mut h),
                Value::Toks(t) => text(&mut h, t),
                _ => {}
            }
        }
    }
    h.finish()
}

/// A key's variants as a tree of their reads: an edge is a name read and the
/// [`read_print`] of what it held. A lookup peeks a name where variants part, and once on the
/// paths the state agrees with, not once per variant. A filter only: [`Machine::stands`] decides.
#[derive(Debug, Clone)]
struct Sieve {
    /// Per node: its first edge ([`Sieve::NONE`] for none) and the variants whose reads end there.
    nodes: Vec<(u32, Vec<Rc<Memo>>)>,
    /// Every node's edges in one list, each linking to its node's next: a variant's chain of
    /// reads lies in a row, so a lookup walks it without a jump per node.
    edges: Vec<Edge>,
    /// Variants taken out: past the ones left the tree is built anew.
    gone: usize,
}

/// A [`Sieve`] edge: a name, read for more than its meaning or not, the print of what it held.
#[derive(Debug, Clone, Copy)]
struct Edge {
    sym: u32,
    child: u32,
    next: u32,
    value: bool,
    print: u64,
}

impl Sieve {
    const NONE: u32 = u32::MAX;

    fn of(kept: &[Rc<Memo>]) -> Sieve {
        let mut sieve = Sieve { nodes: vec![(Self::NONE, Vec::new())], edges: Vec::new(), gone: 0 };
        kept.iter().for_each(|m| sieve.insert(m));
        sieve
    }

    /// The node `m`'s reads end at, made where missing.
    fn end(&mut self, m: &Memo) -> usize {
        let mut at = 0;
        // A read of several values ends the path: the variant is a candidate past its prefix.
        let upto = m.more.iter().map(|(i, ..)| *i as usize).min().unwrap_or(m.reads.len());
        for (sym, value, b) in &m.reads[..upto] {
            let (sym, value, print) = (*sym, *value, b.as_ref().map_or(0, |b| b.print(*value)));
            let (mut e, mut last) = (self.nodes[at].0, Self::NONE);
            while let Some(x) = self.edges.get(e as usize)
                && (x.sym, x.value, x.print) != (sym, value, print)
            {
                (last, e) = (e, x.next);
            }
            at = match self.edges.get(e as usize) {
                Some(x) => x.child as usize,
                None => {
                    let (child, edge) = (self.nodes.len() as u32, self.edges.len() as u32);
                    self.nodes.push((Self::NONE, Vec::new()));
                    self.edges.push(Edge { sym, child, next: Self::NONE, value, print });
                    match last {
                        Self::NONE => self.nodes[at].0 = edge,
                        last => self.edges[last as usize].next = edge,
                    }
                    child as usize
                }
            };
        }
        at
    }

    fn insert(&mut self, m: &Rc<Memo>) {
        let at = self.end(m);
        self.nodes[at].1.push(m.clone());
    }

    fn remove(&mut self, m: &Rc<Memo>) {
        let at = self.end(m);
        self.nodes[at].1.retain(|n| !Rc::ptr_eq(n, m));
        self.gone += 1;
    }

    /// The variants whose reads print as `now` prints those names, wherever variants part: what
    /// all of them read alike is no choice, and the comparison that follows asks it.
    fn candidates(&self, now: impl Fn(u32, bool) -> u64) -> Vec<*const Memo> {
        let (mut found, mut todo) = (Vec::new(), vec![0]);
        while let Some(at) = todo.pop() {
            let (first, ends) = &self.nodes[at];
            let mut e = *first;
            found.extend(ends.iter().map(Rc::as_ptr));
            if let Some(only) = self.edges.get(e as usize).filter(|x| x.next == Self::NONE) {
                todo.push(only.child as usize);
                continue;
            }
            let mut last: Option<(u32, bool, u64)> = None;
            while let Some(&Edge { sym, child, next, value, print }) = self.edges.get(e as usize) {
                let p = match last {
                    Some((s, v, p)) if (s, v) == (sym, value) => p,
                    _ => now(sym, value),
                };
                last = Some((sym, value, p));
                if p == print {
                    todo.push(child as usize);
                }
                e = next;
            }
        }
        found
    }
}

impl CallRec {
    /// This record as it compares across an edit before it. Assignment counts and read-log
    /// length move by the edit's size (the log's bound is the splice's, [`crate::engine::env::Env::read_log_peak`]),
    /// and under the lax page model the list being built is the page's and may differ.
    pub(crate) fn alike_view(&self, lax: bool) -> CallRec {
        let natural = if lax { Rc::new(None) } else { self.natural.clone() };
        // The memo's start holds absolute counts too: only whether one is kept compares.
        CallRec { assigned: 0, reads: None, forks_at: 0, natural, memo: None, ..self.clone() }
    }

    /// [`CallRec::alike_view`] of a record read to its end, with the list being built `now`. The
    /// next read looks only at whether the list is the one it began with ([`Machine::end_calls`]), so only that compares.
    pub(crate) fn ending_view(self, now: Option<crate::engine::mode::Natural>, depth: usize) -> CallRec {
        let other = [None, Some(Default::default())].into_iter().find(|n| *n != now).flatten();
        let natural = if depth <= self.base && *self.natural != now { Rc::new(other) } else { self.natural };
        CallRec { natural, ..self }
    }

    /// Whether it began between paragraphs.
    pub(super) fn began_between(&self) -> bool {
        self.mode == crate::engine::mode::Modes::VERTICAL
    }

    pub(crate) fn memo_mark(&self) -> Option<crate::engine::env::MemoMark> {
        self.memo.as_ref().map(|m| m.mark)
    }
}

/// What a call of a definition is to the kept effects ([`Machine::memo_worth`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Worth {
    /// Recorded and looked up.
    Kept,
    /// Its definition's probes ran out: counted until it is probed again.
    Refused,
    /// No effect is kept where the input stands.
    Elsewhere,
}

/// Whether a definition's calls are still recorded for kept effects. Also kept per call on given
/// arguments ([`memo_key`]), for `dry` and the probing alone: one definition may stand on some and never on others.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct MemoCode {
    misses: u16,
    kept: u32,
    /// Calls not recorded since its probes ran out, and how often they ran
    /// out: past `probes << rounds` such calls it is probed again.
    refused: u64,
    rounds: u8,
    /// Lookups that found no kept effect since the last that found one.
    dry: u32,
    /// A recorded run met an undecided choice.
    forked: bool,
}

/// Where [`Machine::sides`] stands in a row of tokens: the tokens taken, the last one's file and whether it is
/// the user's, and the sides so far.
struct Side {
    at: usize,
    file: FileId,
    own: bool,
    out: u64,
}

impl Default for Side {
    fn default() -> Self {
        Self { at: 0, file: FileId::MAX, own: false, out: 0 }
    }
}

/// The places of the tokens `b` holds ([`carries_where`]), in order.
fn spans_of(b: &Binding) -> Vec<Span> {
    let mut out = Vec::new();
    carries_where(b, &mut |s| {
        out.push(s);
        false
    });
    out
}

/// Asks `at` where each token of `was` stands and where `now`, the same part of a binding, has it: whether all agree.
fn stands_at(was: &Binding, now: &Binding, value: bool, at: &mut impl FnMut(Span, Span) -> bool) -> bool {
    use crate::engine::value::Value;
    fn tokens(a: &[Token], b: &[Token], at: &mut impl FnMut(Span, Span) -> bool) -> bool {
        a.iter().zip(b).all(|(a, b)| at(a.span, b.span))
    }
    fn held(a: &Value, b: &Value, at: &mut impl FnMut(Span, Span) -> bool) -> bool {
        match (a, b) {
            (Value::Toks(a), Value::Toks(b)) => tokens(a, b, at),
            (Value::OneOf(a), Value::OneOf(b)) => a.iter().zip(b.iter()).all(|(a, b)| held(a, b, at)),
            _ => true,
        }
    }
    let mut text = |a: &Meaning, b: &Meaning| match (a.as_macro(), b.as_macro()) {
        (Some(a), Some(b)) => tokens(&a.replacement_text, &b.replacement_text, at),
        _ => true,
    };
    // The meanings a name may have stand in no order.
    let may = || was.may.iter().flat_map(|m| m.iter());
    let same = |m: &Meaning| now.may.iter().flat_map(|q| q.iter()).find(|q| *q == m);
    text(&was.meaning, &now.meaning)
        && may().all(|m| same(m).is_none_or(|q| text(m, q)))
        && (!value || held(&was.value, &now.value, at))
}

/// Whether `a` and `b` hold one text, by allocation, and no other.
fn one_text(a: &Binding, b: &Binding) -> bool {
    use crate::engine::value::Value;
    let value = match (&a.value, &b.value) {
        (Value::Toks(a), Value::Toks(b)) => Rc::ptr_eq(a, b),
        (Value::Toks(_) | Value::OneOf(_), _) | (_, Value::Toks(_) | Value::OneOf(_)) => false,
        _ => true,
    };
    let meaning = match (&a.meaning, &b.meaning) {
        (Meaning::Macro(a), Meaning::Macro(b)) => Rc::ptr_eq(a, b),
        (Meaning::Macro(_), _) | (_, Meaning::Macro(_)) => false,
        _ => true,
    };
    value && meaning && a.may.is_none() && b.may.is_none()
}

/// `b` with its tokens moved as `places` says, or `None` where it holds none of them.
fn moved_binding(b: &Binding, places: &Places) -> Option<Binding> {
    fn value(v: &crate::engine::value::Value, places: &Places) -> crate::engine::value::Value {
        use crate::engine::value::Value;
        match v {
            Value::Toks(t) => Value::Toks(moved_tokens(t, places)),
            Value::OneOf(vs) => Value::OneOf(vs.iter().map(|v| value(v, places)).collect()),
            v => v.clone(),
        }
    }
    if !carries_where(b, &mut |s| places.contains_key(&s)) {
        return None;
    }
    let meaning = |m: &Meaning| match m {
        Meaning::Macro(d) => Meaning::Macro(moved_text(d, places)),
        m => m.clone(),
    };
    Some(Binding {
        meaning: meaning(&b.meaning),
        may: b.may.as_ref().map(|m| m.iter().map(meaning).collect()),
        value: value(&b.value, places),
        ..b.clone()
    })
}

fn moved_tokens(text: &[Token], places: &Places) -> Rc<[Token]> {
    text.iter().map(|t| Token { span: places.get(&t.span).copied().unwrap_or(t.span), ..*t }).collect()
}

fn moved_text(d: &Rc<crate::engine::tex::MacroDef>, places: &Places) -> Rc<crate::engine::tex::MacroDef> {
    match d.replacement_text.iter().any(|t| places.contains_key(&t.span)) {
        true => Rc::new(crate::engine::tex::MacroDef {
            replacement_text: moved_tokens(&d.replacement_text, places).into(),
            ..(**d).clone()
        }),
        false => d.clone(),
    }
}

/// Whether `b` holds a token at one of `spans`.
fn carries(b: &Binding, spans: &[Span]) -> bool {
    carries_where(b, &mut |s| spans.contains(&s))
}

/// Whether a token `b` holds (in its meaning, its possible meanings or its value) stands where `at` says.
fn carries_where(b: &Binding, at: &mut impl FnMut(Span) -> bool) -> bool {
    fn value(v: &crate::engine::value::Value, at: &mut impl FnMut(Span) -> bool) -> bool {
        use crate::engine::value::Value;
        match v {
            Value::Toks(t) => t.iter().any(|t| at(t.span)),
            Value::OneOf(vs) => vs.iter().any(|v| value(v, at)),
            _ => false,
        }
    }
    let mut text = |m: &Meaning| m.as_macro().is_some_and(|d| d.replacement_text.iter().any(|t| at(t.span)));
    text(&b.meaning) || b.may.iter().flat_map(|m| m.iter()).any(&mut text) || value(&b.value, at)
}

/// A definition by its text and where that text stands, not by its allocation: a package read
/// by a run and one replayed hold equal definitions in different allocations (shared by `\let`
/// in one, apart in the other), and must keep and replay alike. A place is its file's path,
/// line and column, never the file's number: runs number files in the order read, and a rerun
/// reads its `.aux` first, so only the path keys one code alike in every run
/// ([`Machine::moved_memo`]). The hash is kept per allocation; the entry holds the definition,
/// so its address names no other while it stands. `files` is the run's table.
pub(crate) fn code_id(code: &Rc<crate::engine::tex::MacroDef>, files: &[super::FileInfo]) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    /// Entries of `LAST`, a power of two.
    const SLOTS: usize = 1 << 10;
    thread_local! {
        static IDS: std::cell::RefCell<crate::fixed::LookupMap<usize, (Rc<crate::engine::tex::MacroDef>, u64)>> =
            Default::default();
        /// The entries asked for last, by a mix of their address: one call asks several times.
        static LAST: [std::cell::Cell<(usize, u64)>; SLOTS] =
            const { [const { std::cell::Cell::new((0, 0)) }; SLOTS] };
    }
    let at = Rc::as_ptr(code) as usize;
    let slot = ((at as u64).wrapping_mul(FIBONACCI) >> (u64::BITS - SLOTS.trailing_zeros())) as usize;
    let last = LAST.with(|l| l[slot].get());
    if last.0 == at {
        return last.1;
    }
    if let Some(id) = IDS.with_borrow(|ids| ids.get(&at).map(|e| e.1)) {
        LAST.with(|l| l[slot].set((at, id)));
        return id;
    }
    let mut h = crate::engine::tex::NameHash.build_hasher();
    (code.arity(), code.parameter_text.items.len(), code.parameter_text.brace_end).hash(&mut h);
    (code.long, code.outer, code.protected, code.arg_spec.is_some()).hash(&mut h);
    let mut paths: Vec<(FileId, u64)> = Vec::new();
    for t in code.replacement_text.iter() {
        let f = t.span.file;
        let path = match paths.iter().find(|p| p.0 == f) {
            Some(p) => p.1,
            None => {
                let mut k = crate::engine::tex::NameHash.build_hasher();
                files.get(usize::from(f)).map(|i| i.path.as_str()).hash(&mut k);
                paths.push((f, k.finish()));
                k.finish()
            }
        };
        (t.tok, path, t.span.line, t.span.col).hash(&mut h);
    }
    let id = h.finish();
    IDS.with_borrow_mut(|ids| {
        // Bounds the definitions held here: a dropped id is hashed again.
        if ids.len() >= 1 << 14 {
            ids.clear();
            LAST.with(|l| l.iter().for_each(|e| e.set((0, 0))));
        }
        ids.insert(at, (code.clone(), id));
    });
    LAST.with(|l| l[slot].set((at, id)));
    id
}

fn memo_key(code: &Rc<crate::engine::tex::MacroDef>, args: &[Vec<Token>], files: &[super::FileInfo]) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    let mut h = crate::engine::tex::NameHash.build_hasher();
    code_id(code, files).hash(&mut h);
    for a in args {
        a.len().hash(&mut h);
        a.iter().for_each(|t| t.tok.hash(&mut h));
    }
    h.finish()
}

/// One recorded run: the names it wrote with their final values, and the names it read.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Run {
    writes: Vec<(Sym, Option<Binding>)>,
    /// Those with a write that may have been global: the last one, or a path's, may not be.
    global: Vec<Sym>,
    reads: Vec<Sym>,
    /// Values of names it read but did not write, `None` one not set. A later call that sees other values may behave
    /// differently.
    read_values: Vec<(Sym, Option<Binding>)>,
    /// Where it ran, as its body reads it past the names. Kept for a site's runs only.
    met: Option<Under>,
    /// The names it wrote after reading them (a stack pop, a counter step), `None` where the
    /// read log overflowed. A stack's text joined over runs says nothing of what it held below.
    updated: Option<Vec<Sym>>,
    args: Rc<[Vec<Token>]>,
    /// Whether it closed the group around its call (an `\\endgroup` for a
    /// `\\begingroup` its caller opened).
    closes: bool,
    /// Whether it ended in `\\ignorespaces`.
    peeks: bool,
    /// List bits a soft run may have added (the unknown text after a cut is
    /// typeset): a learned effect adds them and forgets the list's size.
    typeset: Option<u16>,
    /// It forked or a summary cut code inside it: an approximation may have
    /// written more names, so a lesson takes the union and widens what disagrees.
    loose: bool,
    /// Names it wrote before it read them: outputs, whose value at the call
    /// did not matter to the run (scratch like `\toks0`), unlike state it
    /// read as it met it. Kept for loose runs only.
    outputs: Vec<Sym>,
}

/// The mode, the list's modes and the categories a call ran under: a test (`\\ifinner`) or a text (`\\the\\catcode`)
/// of its body may differ under others.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Under {
    mode: (crate::engine::mode::Modes, crate::engine::mode::Modes),
    #[serde(with = "crate::fixed::shared")]
    catcodes: Rc<crate::engine::tex::CatcodeTable>,
}

/// The position of an input frame: a token list and offset (the `Rc` is held
/// so its address is not reused), tokens put back, or a place in a file.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
enum FrameMark {
    Tokens(#[serde(with = "crate::fixed::shared")] Rc<[Token]>, usize),
    Returned(Vec<Token>),
    At(Span),
    Other,
}

impl PartialEq for FrameMark {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Tokens(a, p), Self::Tokens(b, q)) => Rc::ptr_eq(a, b) && p == q,
            (Self::Returned(a), Self::Returned(b)) => {
                a.iter().map(|t| (t.tok, t.span)).eq(b.iter().map(|t| (t.tok, t.span)))
            }
            (Self::At(a), Self::At(b)) => a == b,
            (Self::Other, Self::Other) => true,
            _ => false,
        }
    }
}

fn frame_mark(frame: &super::Frame) -> FrameMark {
    use super::Frame;
    match frame {
        Frame::Tokens { toks, pos, .. } => FrameMark::Tokens(toks.clone(), *pos),
        Frame::Returned(tokens) => FrameMark::Returned(tokens.clone()),
        Frame::File { mouth, .. } => FrameMark::At(mouth.here()),
        Frame::Pseudo { pos, at, .. } => FrameMark::At(Span::new(at.file, at.line, *pos as u32)),
        Frame::Boundary => FrameMark::Other,
    }
}

impl Run {
    /// The names it wrote, in order.
    fn names(&self) -> Vec<Sym> {
        self.writes.iter().map(|w| w.0).collect()
    }
}

/// What the recorded runs of one call did.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct CallRuns {
    runs: Vec<Run>,
    /// Never summarized: a run read past its own text, changed catcodes, or
    /// left groups, conditionals or the mode changed.
    leaky: bool,
    reported: bool,
    /// Number of runs when the shape checks last passed. The checks compare
    /// whole texts, so they are not repeated for the same runs.
    shaped: Option<usize>,
    /// Number of runs being recorded right now.
    active: usize,
    /// The code whose address keys a learned entry. Held so the address is not reused.
    #[serde(with = "crate::fixed::shared::opt")]
    code: Option<Rc<crate::engine::tex::MacroDef>>,
    /// A clean run on known arguments that read only precise values: its arguments' key and
    /// what it read, with stamps. While none is written, a call on the same arguments runs the
    /// same way and keeps no run, so it opens no record.
    #[allow(clippy::type_complexity)]
    precise: Option<(u64, Box<[(Sym, u64)]>)>,
}

/// Whether a meaning is `\iftrue` or `\iffalse`, the two values of a flag.
fn flag(m: &Meaning) -> bool {
    use crate::engine::builtins::{Cond, Primitive as P};
    matches!(m, Meaning::Primitive(P::If(Cond::True | Cond::False)))
}

/// What a learned effect leaves in a name.
enum Written {
    Number,
    Register,
    Flag,
    Same,
    /// Runs that approximated disagree: anything of its kind.
    Any,
}

/// The name a learned run wrote that it was handed as argument `i`, spelled `HANDED` and `i`:
/// numbered at every machine's start (`start::FIRST_NAMES`).
const HANDED: &str = "\u{2}handed argument:";

/// The key under which a definition's learned runs are stored.
fn learned_key(code: &Rc<crate::engine::tex::MacroDef>, files: &[super::FileInfo]) -> CallKey {
    (NodeId::default(), Span::default(), code_id(code, files))
}

impl CallRuns {
    /// Never summarized from here on.
    fn give_up(&mut self) {
        self.leaky = true;
        self.runs.clear();
    }
}

impl Machine<'_> {
    /// The mutable run record of `key`, created when new.
    fn runs_entry(&mut self, key: CallKey) -> &mut CallRuns {
        Rc::make_mut(self.call_runs.get_or_insert_with(&key, Default::default))
    }

    /// The mutable run record of `key`, which recording made.
    fn runs_of(&mut self, key: CallKey) -> &mut CallRuns {
        Rc::make_mut(self.call_runs.get_mut(&key).expect("recorded"))
    }

    /// Drops the records of calls that are not being recorded right now.
    pub(super) fn forget_settled_calls(&mut self) {
        self.call_runs =
            self.call_runs.iter().filter(|(_, runs)| runs.active > 0).map(|(k, v)| (*k, v.clone())).collect();
    }

    /// The key of a call of `code` (defined at `def`) at `span` with
    /// `arguments`. The body counts too: a name redefined at one place
    /// (`\use:x`'s scratch macro) runs other code each time.
    pub(crate) fn call_key(
        &self,
        def: NodeId,
        code: &crate::engine::tex::MacroDef,
        span: Span,
        arguments: &[Vec<Token>],
    ) -> CallKey {
        use std::hash::{BuildHasher, Hash, Hasher};
        let mut h = crate::engine::tex::NameHash.build_hasher();
        // The body hash is cached per list, in a slot no level uses.
        let text = &code.replacement_text;
        let slot = ((text.as_ptr() as usize / 8) ^ usize::MAX.wrapping_mul(0x9e37)) % super::SHAPE_MEMO;
        let hash = || {
            let mut g = crate::engine::tex::NameHash.build_hasher();
            // Unknown values count as one: a summary joins over them.
            text.iter().for_each(|t| match t.tok {
                crate::engine::tex::Tok::Cs(sym) if self.is_unknown_marker(sym) => {}
                _ => g.write_u64(t.key_word()),
            });
            g.finish()
        };
        let body = match (text.whole(), &mut self.shape_memo.borrow_mut()[slot]) {
            (None, _) => hash(),
            (Some(list), Some(e)) if e.1 == usize::MAX && Rc::ptr_eq(&e.0, list) => e.2,
            (Some(list), e) => e.insert((list.clone(), usize::MAX, hash(), None)).2,
        };
        h.write_u64(body);
        for a in arguments {
            for t in a {
                if let crate::engine::tex::Tok::Cs(sym) = t.tok
                    && !self.is_unknown_marker(sym)
                {
                    sym.hash(&mut h);
                }
            }
            0u32.hash(&mut h);
        }
        (def, span, h.finish())
    }

    /// `limits.call_summary_after` for a call the main loop expands. 0 for a call a scan
    /// expands: the run would end inside the scanning command, which a summary would skip.
    fn summary_after(&self) -> usize {
        if self.step_depth == 1 { usize::from(self.limits.call_summary_after) } else { 0 }
    }

    /// A run past `limits.call_memo_longest` steps or `limits.call_memo_uses` uses keeps
    /// nothing: what it said, read and met grows with it, and its log costs every read.
    pub(super) fn drop_long_records(&mut self) {
        let (now, longest) = (self.step_clock(), self.limits.call_memo_longest);
        let (end, most) = (self.memo_uses_count.0, self.limits.call_memo_uses as usize);
        let over = |m: &MemoStart| m.ran(now).is_none_or(|s| s > longest) || end - m.count > most;
        if self.forget_memos(|r| r.memo.as_deref().is_some_and(over)) {
            self.refloor();
        }
    }

    /// Every open recording `pick` picks keeps nothing; whether there was one.
    fn forget_memos(&mut self, pick: impl Fn(&CallRec) -> bool) -> bool {
        let any = self.call_recs.iter().any(|r| pick(r));
        if any {
            for rec in Rc::make_mut(&mut self.call_recs) {
                if pick(rec) {
                    Rc::make_mut(rec).memo = None;
                }
            }
        }
        any
    }

    /// [`Self::set_memo_floor`] at the innermost open recording's mark.
    pub(super) fn refloor(&mut self) {
        let floor = self.call_recs.iter().rev().find_map(|r| r.memo_mark());
        self.set_memo_floor(floor);
    }

    /// Called when a call's body is pushed. Records the run while the site has
    /// too few runs, and every run of a definition that may still learn or use its effect.
    pub(crate) fn record_call(
        &mut self,
        key: CallKey,
        code: &Rc<crate::engine::tex::MacroDef>,
        unknown: bool,
        args: &[Vec<Token>],
        head: bool,
    ) {
        let needed = self.summary_after();
        // A loop round past the second, read out of the round before, runs on in the first two
        // records: the first may be only noted ([`Self::memo_seen`]), so the second keeps the rest.
        // A record per round would fill the stack.
        let n = self.call_recs.len();
        let round = n >= 2 && self.call_rec_ends() && {
            let (a, b) = (&self.call_recs[n - 2], &self.call_recs[n - 1]);
            a.base == b.base && Rc::ptr_eq(&a.code, code) && Rc::ptr_eq(&b.code, code)
        };
        let learn = !round && self.step_depth == 1 && self.teaches(code);
        // A definition with its lessons needs the record to be cut, and no log.
        let lessons = usize::from(self.limits.call_learn_after);
        let learning =
            learn && self.call_runs.get(&learned_key(code, &self.out.files)).is_none_or(|r| r.runs.len() < lessons);
        let worth = if head && self.step_depth == 1 { self.memo_worth(code) } else { Worth::Elsewhere };
        if worth == Worth::Refused {
            self.memo_refused(code);
        }
        let memo = worth == Worth::Kept && !round && self.memo_seen(code, args);
        // No entry where none can be recorded: a missing one reads as empty. A decided site
        // (its runs, or leaky) is a lookup, no write.
        let decided = |r: &CallRuns| {
            !unknown
                && r.precise.as_ref().is_some_and(|(k, read)| {
                    read.iter().all(|&(s, t)| self.env.stamp_of(s) == t) && *k == memo_key(code, args, &self.out.files)
                })
        };
        let site = needed > 0
            && self.call_runs.get(&key).is_none_or(|r| !r.leaky && r.runs.len() + r.active < needed && !decided(r))
            && {
                self.runs_entry(key).active += 1;
                true
            };
        let logs = learning || site;
        self.drop_long_records();
        // Nested recordings are capped: every call pays for the length of this stack.
        if (site || learn || memo) && self.call_recs.len() < usize::from(self.limits.call_rec_depth) {
            if !logs {
            } else if self.call_recs.iter().all(|r| r.reads.is_none()) {
                self.env.log_reads(false);
                self.env.log_reads(true);
            } else if self.env.read_log_len() > crate::engine::env::READ_LOG {
                self.leak_call_recs();
                self.env.log_reads(false);
            }
            // A log that ran over is held by no open record: they keep nothing and it restarts.
            if memo && self.env.memo_full() {
                self.drop_memos();
            }
            let rec = CallRec {
                key,
                base: self.input.len(),
                reads: logs.then(|| self.env.read_mark()),
                assigned: self.env.assignments,
                groups: self.env.group_level(),
                conds: self.conds.len(),
                mode: self.mode,
                natural: self.natural.shared(),
                material: *self.material.peek(),
                side: self.file_writes,
                leaky: false,
                soft: false,
                unknown,
                args: args.into(),
                below: self.input.last().map(frame_mark),
                site: site.then(|| self.met()),
                depth: self.env.depth(),
                forks_at: self.learn_forks,
                code: code.clone(),
                memo: memo.then(|| {
                    Rc::new(MemoStart {
                        mark: self.env.memo_open(),
                        assignments: self.env.assignments,
                        steps: self.out.tex_steps(),
                        epoch: self.out.step_epoch,
                        counts: self.memo_counts(),
                        stand: self.stand(),
                        looks: self.natural.looks().into(),
                        ends: self.natural.ends(),
                        ops: self.memo_ops.len(),
                        breaks: self.text_breaks,
                        facts: self.fact_lens(),
                        said: self.memo_said.len(),
                        edges: self.out.graph.calls.open(),
                        uses: self.memo_uses_base + self.memo_uses.len(),
                        nest: self.nest(),
                        count: self.memo_uses_count.0,
                        mints: self.mints,
                        context: (
                            self.cds.to_vec(),
                            self.env.group_level(),
                            self.within.last().map(|w| w.1),
                            self.input.ahead_tokenized(),
                        ),
                        outer: self.within.iter().nth_back(1).map(|w| w.1),
                        open: self.within.len() as u32,
                        turn: self.out.calls.turn(),
                        place: Some(self.call_site(Span::default())).filter(|s| *s != Span::default()),
                        made_at: self.file_call.map_or(Span::default(), |c| c.1),
                        occ: (self.raise(), self.raised(Span::default()), self.text_site, self.package()),
                    })
                }),
            };
            if memo {
                self.memo_uses_open = self.memo_uses_base + self.memo_uses.len();
                self.memo_uses_count.1 = None;
            }
            crate::push_shared(&mut self.call_recs, Rc::new(rec));
        }
    }

    /// For a repeated call with unknown operands, applies the join of its
    /// recorded runs instead of running it. Returns `true` when it did.
    pub(crate) fn summarize_call(&mut self, key: CallKey, arguments: &[Vec<Token>]) -> bool {
        let needed = self.summary_after();
        // Nested in a scan no call is summarized: no lookup.
        if needed == 0 {
            return false;
        }
        let Some(runs) = self.call_runs.get(&key) else { return false };
        if runs.leaky || runs.runs.len() < needed {
            return false;
        }
        // Runs that wrote different names chose them from data, so a third
        // run may write yet another name. A call refused here, or by the shape
        // checks, is never summarized.
        let checked = runs.shaped == Some(runs.runs.len());
        let same = checked || runs.runs.windows(2).all(|w| w[0].names() == w[1].names());
        if !same
            || !checked
                && (runs.runs.iter().any(|r| self.rewrote(r))
                    || runs
                        .runs
                        .windows(2)
                        .any(|w| accumulates(&w[0], &w[1]) || updates(&w[0], &w[1]) || self.folds_code(&w[0], &w[1])))
        {
            self.runs_of(key).give_up();
            return false;
        }
        let len = runs.runs.len();
        self.runs_of(key).shaped = Some(len);
        let runs = self.call_runs.get(&key).expect("recorded");
        // Summarize only if an operand is unknown: an argument, or a name the runs read.
        let unknown = arguments.iter().any(|a| self.has_unknown(a))
            || runs
                .runs
                .iter()
                .flat_map(|r| &r.reads)
                .any(|&sym| self.env.slot(sym).is_some_and(|b| self.imprecise(b)));
        // The join holds where the call reads what one of the runs read: in names and in the known
        // tokens of its arguments, which the key ignores where they are characters (`\ifx#1c`).
        let met = self.met();
        if !unknown || !runs.runs.iter().any(|r| self.reads_alike_at(r, &met) && self.args_alike(&r.args, arguments)) {
            return false;
        }
        self.apply_summary(key, key.1, arguments)
    }

    /// Whether a run rewrote what it read in a way a summary cannot stand in for: a macro or
    /// token list (a stack: its join keeps no rest), or a precise register (the real run is
    /// exact and cheap). An unknown register joined over runs widens to its range.
    fn rewrote(&self, run: &Run) -> bool {
        run.updated.as_ref().is_none_or(|names| {
            names.iter().any(|&sym| {
                self.env.slot(sym).is_none_or(|b| {
                    !self.imprecise(b)
                        || matches!(b.meaning, Meaning::Macro(_))
                        || matches!(b.value, crate::engine::value::Value::Toks(_))
                })
            })
        })
    }

    /// The names a run read but did not write, with their precise values.
    fn read_values(&self, reads: &[Sym], writes: &[(Sym, Option<Binding>)]) -> Vec<(Sym, Option<Binding>)> {
        let held = |&sym: &Sym| {
            Some((sym, self.env.slot_recorded(sym.0))).filter(|(_, b)| b.as_ref().is_none_or(|b| !self.imprecise(b)))
        };
        reads.iter().filter(|&&sym| !writes.iter().any(|w| w.0 == sym)).filter_map(held).collect()
    }

    /// Whether a call here reads what `run` read: no name it read holds another precise value, and the mode and the
    /// categories are the run's. Else the call may decide differently (like a note column reading the page).
    fn reads_alike_at(&self, run: &Run, met: &Under) -> bool {
        run.met.as_ref() == Some(met) && self.read_otherwise(run).next().is_none()
    }

    fn met(&self) -> Under {
        Under { mode: (self.mode, self.list), catcodes: shared_catcodes(&self.catcodes) }
    }

    /// The names `run` read that now hold another precise value.
    fn read_otherwise<'r>(&'r self, run: &'r Run) -> impl Iterator<Item = Sym> + 'r {
        let differs = |(sym, b): &&(Sym, Option<Binding>)| {
            let now = self.env.slot_at(sym.0);
            now.as_ref().is_none_or(|n| !self.imprecise(n)) && !crate::engine::env::same_slot(&now, b)
        };
        run.read_values.iter().filter(differs).map(|v| v.0)
    }

    /// Whether a run on the arguments `run` describes a call on `now`: the same tokens, and for each
    /// unknown one an unknown one that stands for at least as much.
    fn args_alike(&self, run: &[Vec<Token>], now: &[Vec<Token>]) -> bool {
        let stands = |x: &Token, y: &Token| {
            let (Some(x), Some(y)) = (x.cs(), y.cs()) else { return false };
            let digits = |s| self.is_unknown_digits(s);
            match (self.typed_digits_of(x), self.typed_digits_of(y)) {
                _ if x == self.unknown => self.is_unknown_marker(y),
                (Some(a), Some(b)) => a.lo <= b.lo && b.hi <= a.hi,
                (Some(_), None) => false,
                (None, _) if digits(x) || digits(y) => digits(x) && digits(y),
                // The name of a marker says what it stands for, then which one it is.
                _ => {
                    let kind = |s| self.name(s).split(['#', '@']).next();
                    self.is_unknown_marker(x) && self.is_unknown_marker(y) && kind(x) == kind(y)
                }
            }
        };
        let same = |x: &Token, y: &Token| x.tok == y.tok || stands(x, y);
        run.len() == now.len()
            && run.iter().zip(now).all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, y)))
    }

    /// `b`, what runs before left `sym` with, as this call writes it: all but what `sym` has already is its own.
    fn made_here(&self, sym: Sym, mut b: Binding) -> Binding {
        let has = self.env.link_defs(sym);
        b.defs.iter_mut().filter(|d| !has.contains(&**d)).for_each(|d| *d = self.made(d.site));
        b.defs.sort_unstable();
        b.defs.dedup();
        b
    }

    /// Applies the joined effect of the recorded runs. Returns `false` when a run
    /// wrote a typed number from its own arguments that this call's arguments
    /// do not hold, since that number does not belong to this call.
    fn apply_summary(&mut self, key: CallKey, span: Span, arguments: &[Vec<Token>]) -> bool {
        let all = std::mem::take(&mut self.runs_of(key).runs);
        // The runs that read what the call reads now: their writes, not every run's.
        let met = self.met();
        let runs: Vec<Run> = all.iter().filter(|r| self.reads_alike_at(r, &met)).cloned().collect();
        let syms = Self::learned_names(&runs);
        let typed_syms = self.typed_syms();
        let typed = crate::engine::env::typed!(self, typed_syms);
        let mut writes = Vec::with_capacity(syms.len());
        // The typed numbers in a call's arguments, in order.
        let numbers = |args: &[Vec<Token>]| -> Vec<Option<Sym>> {
            (args.iter().flat_map(|a| self.whole_numbers(a)))
                .map(|t| t.cs().filter(|&s| self.typed_digits_of(s).is_some()))
                .collect()
        };
        let here = numbers(arguments);
        let to = |r: &Run| -> Option<Vec<(Sym, Sym)>> {
            let theirs = numbers(&r.args);
            let alike = theirs.len() == here.len() && theirs.iter().zip(&here).all(|(a, b)| a.is_some() == b.is_some());
            alike.then(|| theirs.iter().zip(&here).filter_map(|(a, b)| Some(((*a)?, (*b)?))).collect())
        };
        let maps: Option<Vec<Vec<(Sym, Sym)>>> = runs.iter().map(to).collect();
        // Whether a write holds tokens of its run's arguments while this call's differ: `\def\x{#1}`
        // at `1+u` does not describe a call at `max(u,9)`.
        let own = |r: &Run, b: &Binding| {
            let alike = self.args_alike(&r.args, arguments);
            let spans: Vec<Span> = r.args.iter().flatten().map(|t| t.span).filter(|s| *s != Span::default()).collect();
            !alike && carries(b, &spans)
        };
        // Whether a write mentions a typed number from its run's arguments that this call's arguments do not have.
        let foreign = |r: &Run, b: &Option<Binding>| {
            let theirs = numbers(&r.args);
            let Some(b) = b else { return false };
            let toks = match &b.value {
                crate::engine::value::Value::Toks(t) => &t[..],
                _ => &[],
            };
            let macros = std::iter::once(&b.meaning).chain(b.may.iter().flat_map(|m| m.iter()));
            (macros.filter_map(|m| m.as_macro()).flat_map(|d| d.replacement_text.iter()).chain(toks))
                .filter_map(|t| t.cs())
                .map(|s| self.typed_slice(s).map_or(s, |c| c.0))
                .any(|s| theirs.contains(&Some(s)) && !here.contains(&Some(s)))
                || own(r, b)
        };
        let mut refused = false;
        let index: Vec<std::collections::HashMap<Sym, &Option<Binding>>> =
            runs.iter().map(|r| r.writes.iter().map(|(s, b)| (*s, b)).collect()).collect();
        let at = |r: &Run| runs.iter().position(|q| std::ptr::eq(q, r)).expect("a run of these");
        for &sym in &syms {
            let now = self.env.slot_at(sym.0);
            let of = |r: &Run| index[at(r)].get(&sym).map_or_else(|| now.clone(), |&b| b.clone());
            // Every run wrote the same text in terms of its own arguments'
            // numbers, so this call writes that text with its own numbers.
            if let Some(maps) = &maps
                && maps.iter().all(|m| m.iter().any(|(a, b)| a != b))
            {
                let mine: Option<Vec<_>> = runs.iter().zip(maps).map(|(r, m)| self.relate(&of(r), m)).collect();
                if let Some(mine) = mine
                    && mine.windows(2).all(|w| crate::engine::env::same_slot(&w[0], &w[1]))
                    && !crate::engine::env::same_slot(&mine[0], &of(&runs[0]))
                {
                    if let Some(mut b) = mine.into_iter().next().flatten() {
                        b.certain = false;
                        writes.push((sym, b));
                    }
                    continue;
                }
            }
            if runs.iter().any(|r| foreign(r, &of(r))) {
                refused = true;
                break;
            }
            if let Some(mut b) = self.join_runs(runs.iter().map(of), &typed) {
                b.certain = false;
                writes.push((sym, b));
            }
        }
        if refused {
            self.runs_of(key).runs = all;
            return false;
        }
        self.mint();
        for (sym, b) in writes {
            let b = self.made_here(sym, b);
            self.env.set_summed(sym, b, runs.iter().any(|r| r.global.contains(&sym)));
        }
        let reported = std::mem::replace(&mut self.runs_of(key).reported, true);
        self.mark_skip();
        self.runs_of(key).runs = all;
        self.approximated = true;
        if self.cfg.verbose >= 4 {
            let names: Vec<&str> = syms.iter().map(|s| self.name(*s)).collect();
            let file = self.out.short_name(span.file);
            crate::util::progress::note!("satex: call at {file}:{}:{} summarized: {names:?}", span.line, span.col);
        }
        if !reported {
            self.diagnose(
                Code::CallSummarized,
                span,
                "a call with unknown operands met again here: what it does is the join of its first runs".to_string(),
            );
        }
        true
    }

    /// Called before a read from frame `self.input.len() - 1`. Ends every
    /// call recording that started above that frame.
    pub(crate) fn end_call_recs(&mut self) {
        self.end_calls(false);
    }

    /// Whether the innermost recording ends before the next read: checked per token.
    #[inline]
    pub(crate) fn call_rec_ends(&self) -> bool {
        self.call_rec_ends_above(0)
    }

    /// [`Machine::call_rec_ends`] with `extra` frames pushed on the input.
    pub(crate) fn call_rec_ends_above(&self, extra: usize) -> bool {
        self.call_recs.last().is_some_and(|rec| self.input.len() + extra <= rec.base)
    }

    /// Called before `\\ignorespaces` reads on. A call that ends in it is
    /// over, and the lookahead must be repeated after a summary.
    pub(crate) fn peek_ends_calls(&mut self) {
        if !self.call_recs.is_empty() {
            self.end_used_up_lists();
            self.end_calls(true);
        }
    }

    fn end_calls(&mut self, peeks: bool) {
        let needed = usize::from(self.limits.call_summary_after);
        let open = self.call_recs.len();
        while let Some(rec) = self.call_recs.last()
            && self.input.len() <= rec.base
        {
            let rec = Rc::make_mut(&mut self.call_recs).pop().expect("one");
            let main = (peeks || self.reading_command) && self.step_depth == 1;
            // The run is complete only if nothing below the call's text was
            // read or put back. A lookahead past its end leaves it unfinished.
            let intact = self.input.len() == rec.base && self.input.last().map(frame_mark) == rec.below;
            let ended = main
                && intact
                && !rec.leaky
                && self.env.logged_since(rec.assigned)
                && self.conds.len() == rec.conds
                && self.mode == rec.mode
                && self.file_writes == rec.side;
            let same = self.natural.shares(&rec.natural) || *self.natural.peek() == *rec.natural;
            let material = *self.material.peek();
            let listed = same && material == rec.material;
            let whole = ended && listed;
            // After a cut the unknown rest is typeset: a lesson keeps that it may have been.
            let typeset = (rec.soft && !listed).then_some(material & !rec.material);
            let closes = self.env.group_level() + 1 == rec.groups;
            let balanced = self.env.group_level() == rec.groups;
            if let Some(start) = &rec.memo {
                let clean = main
                    && intact
                    && !peeks
                    && (balanced || self.env.group_level() > rec.groups)
                    && self.env.logged_since(rec.assigned)
                    && self.learn_forks == rec.forks_at;
                self.end_memo_run(&rec, start, clean);
                self.refloor();
            }
            self.learn_run(&rec, ended && (listed || rec.soft) && (balanced || closes), closes, peeks, typeset);
            if rec.site.is_none() {
                continue;
            }
            let clean = whole && balanced && !peeks && !rec.soft;
            let entry = self.runs_entry(rec.key);
            entry.active = entry.active.saturating_sub(1);
            if !clean {
                entry.give_up();
                continue;
            }
            if entry.runs.len() >= needed {
                continue;
            }
            // The top record: no open one began past it, so its part of the log folds.
            let fold = self.call_recs.iter().all(|r| r.reads <= rec.reads);
            let Some(reads) = rec.reads.and_then(|from| self.env.reads_since(from, fold)) else {
                self.runs_of(rec.key).leaky = true;
                continue;
            };
            self.out.call_memo[3] += reads.len() as u64;
            // Only runs over unknown operands are recorded: what a run on known values wrote
            // holds only for those values. The names are read already, so looking again reads nothing new.
            if !rec.unknown && !reads.iter().any(|&sym| self.env.peek(sym.0).is_some_and(|b| self.imprecise(b))) {
                let read = reads.iter().map(|&s| (s, self.env.stamp_of(s))).collect();
                self.runs_of(rec.key).precise = Some((memo_key(&rec.code, &rec.args, &self.out.files), read));
                continue;
            }
            let writes: Vec<_> = self
                .env
                .recent_since(rec.assigned)
                .into_iter()
                .map(|sym| (sym, self.env.slot_recorded(sym.0)))
                .collect();
            // A run that wrote nothing acted only through the tokens it left
            // or consumed, which a summary cannot replay.
            if writes.is_empty() {
                self.runs_of(rec.key).give_up();
                continue;
            }
            let read_values = self.read_values(&reads, &writes);
            // An input it rewrote after reading it (a pop), read while it held what the call met.
            let mut written: Vec<Sym> = writes.iter().map(|w| w.0).collect();
            written.sort_unstable();
            let updated = rec.reads.and_then(|from| self.env.read_before(from, rec.assigned, &written));
            let run = Run {
                writes,
                global: self.env.recent_within(rec.assigned, 0),
                reads,
                read_values,
                met: rec.site.clone(),
                updated,
                args: rec.args.clone(),
                closes: false,
                peeks: false,
                typeset: None,
                loose: false,
                outputs: Vec::new(),
            };
            self.runs_of(rec.key).runs.push(run);
        }
        if self.call_recs.len() < open {
            self.end_logs();
        }
    }

    /// The read log ends with the last record that needs it.
    pub(super) fn end_logs(&mut self) {
        if self.env.logging() && self.call_recs.iter().all(|r| r.reads.is_none()) {
            self.env.log_reads(false);
        }
    }

    /// A run of `rec`'s definition ended. Records it as a lesson about the
    /// definition unless it forked. A run that did more than a learned effect
    /// can express, or runs that disagree, stop learning for the definition.
    fn learn_run(&mut self, rec: &CallRec, whole: bool, closes: bool, peeks: bool, typeset: Option<u16>) {
        let key = learned_key(&rec.code, &self.out.files);
        if !self.learns() {
            return;
        }
        let k = usize::from(self.limits.call_learn_after);
        let forked = self.learn_forks > rec.forks_at;
        let entry = self.runs_entry(key);
        entry.code.get_or_insert_with(|| rec.code.clone());
        if entry.leaky || entry.runs.len() >= k {
            return;
        }
        let same_args = |a: &[Vec<Token>], b: &[Vec<Token>]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.iter().map(|t| t.tok).eq(y.iter().map(|t| t.tok)))
        };
        if whole && !forked && entry.runs.iter().any(|r| same_args(&r.args, &rec.args)) {
            return;
        }
        // A partial run teaches nothing. Decide before collecting writes, which costs as much as the run.
        let writes: Vec<_> = match whole {
            true => (self.env.recent_within(rec.assigned, self.env.depth() as u32).into_iter())
                .map(|sym| (sym, self.env.slot_recorded(sym.0)))
                .collect(),
            false => Vec::new(),
        };
        // A name it was handed as a whole argument (`\edef#1`) is that argument:
        // the next call writes the name it is handed. One handed otherwise is refused.
        let arg = |sym: Sym| rec.args.iter().position(|a| matches!(a[..], [t] if t.cs() == Some(sym)));
        let writes: Vec<_> = (writes.into_iter())
            .map(|(sym, b)| (arg(sym).map_or(sym, |i| self.intern(&format!("{HANDED}{i}"))), b))
            .collect();
        let global = (self.env.recent_within(rec.assigned, 0).into_iter())
            .map(|sym| arg(sym).map_or(sym, |i| self.intern(&format!("{HANDED}{i}"))))
            .collect();
        let handed = writes.iter().any(|w| rec.args.iter().flatten().any(|t| t.cs() == Some(w.0)));
        if !whole || handed || writes.is_empty() {
            self.runs_of(key).give_up();
            return;
        }
        // Names it read as it met them are state; the rest it wrote first.
        let loose = forked || rec.soft;
        let mut syms: Vec<Sym> = writes.iter().map(|w| w.0).collect();
        syms.sort_unstable();
        let met = rec.reads.and_then(|from| self.env.read_before(from, rec.assigned, &syms));
        let outputs = match &met {
            Some(met) if loose => syms.iter().copied().filter(|s| met.binary_search(s).is_err()).collect(),
            _ => Vec::new(),
        };
        // What it read and left: a call that reads other values may leave other ones ([`Self::apply_learned`]).
        let reads = rec.reads.and_then(|from| self.env.reads_since(from, false));
        let read_values = reads.map(|reads| self.read_values(&reads, &writes));
        let read_values_known = read_values.is_some();
        let entry = self.runs_of(key);
        entry.runs.push(Run {
            writes,
            global,
            reads: Vec::new(),
            read_values: read_values.unwrap_or_default(),
            met: None,
            updated: met.filter(|_| read_values_known),
            args: rec.args.clone(),
            closes,
            peeks,
            typeset,
            loose,
            outputs,
        });
        if entry.runs.len() == k {
            let runs = std::mem::take(&mut entry.runs);
            let loose = runs.iter().any(|r| r.loose);
            let alike = runs.windows(2).all(|w| {
                (loose || w[0].names() == w[1].names()) && (w[0].closes, w[0].peeks) == (w[1].closes, w[1].peeks)
            }) && self.typed_effect(&runs);
            let entry = self.runs_of(key);
            entry.leaky = !alike;
            if alike {
                entry.runs = runs;
                entry.shaped = None;
            }
        }
    }

    /// Whether runs are learned from. Never while the kernel is built, since its cache keeps no runs.
    fn learns(&self) -> bool {
        self.budget.is_none()
            && self.limits.call_learn_after > 0
            && self.assumes("assume_call_learned_effect", |a| a.assume_call_learned_effect)
    }

    /// Called before an undecided choice. Finds the outermost running call
    /// that forked `limits.call_learn_forks` times and whose definition has a
    /// learned effect. Where that effect loses a text the call adds to ([`Self::loses_text`]), the
    /// outermost learned call in it that loses none ends instead, or none does: the rest of the call runs.
    /// Returns `true` if there is one: the run then unwinds to
    /// the main loop, which applies the effect ([`Machine::end_learned_call`]).
    pub(crate) fn learned_cut(&mut self) -> bool {
        if self.call_recs.is_empty() || !self.learns() {
            return false;
        }
        self.learn_forks += 1;
        let k = usize::from(self.limits.call_learn_after);
        let after = self.limits.call_learn_forks;
        let runs = |rec: &CallRec| {
            let learned = self.call_runs.get(&learned_key(&rec.code, &self.out.files))?;
            (!rec.leaky
                && !learned.leaky
                && learned.runs.len() >= k
                && !self.input.iter().skip(rec.base).any(|f| matches!(f, super::Frame::Boundary)))
            .then_some(&learned.runs)
        };
        let recs = &self.call_recs;
        let forked = |rec: &CallRec| self.learn_forks - rec.forks_at >= u64::from(after);
        let at = recs.iter().position(|rec| forked(rec) && runs(rec).is_some()).and_then(|at| {
            let whole = |i: &usize| runs(&recs[*i]).is_some_and(|r| !self.loses_text(r));
            (at..recs.len()).find(whole)
        });
        self.guard_seen.call_cut = at;
        self.guard_seen.cut |= at.is_some();
        at.is_some()
    }

    /// Called by the main loop after [`Machine::learned_cut`]. Drops the
    /// call's text, closes what it opened, and applies the learned effect.
    /// Returns `false` when a load dropped the learned runs in the meantime.
    pub(super) fn end_learned_call(&mut self, at: usize) -> bool {
        let Some(rec) = self.call_recs.get(at).cloned() else { return false };
        let key = learned_key(&rec.code, &self.out.files);
        if !self.call_runs.get(&key).is_some_and(|r| !r.runs.is_empty()) {
            return false;
        }
        (self.guard_seen.cut, self.guard_seen.scan) = (false, None);
        let span = self.position_span();
        Rc::make_mut(&mut self.call_recs).truncate(at);
        // The token a pending `\afterassignment` holds comes with the assignment dropped.
        let mut dropped = std::mem::take(&mut self.scratch.cut_calls);
        dropped.extend(self.after_assignment.take());
        while self.input.len() > rec.base {
            self.drop_list(&mut dropped);
        }
        self.mark_cut_scans();
        let runs = std::mem::take(&mut self.runs_of(key).runs);
        let keep = rec.depth.saturating_sub(usize::from(runs[0].closes));
        let (groups, _) = self.close_since((rec.conds, self.env.group_id_at(keep), u64::MAX), false);
        (self.mode, *self.natural, *self.material) = (rec.mode, *rec.natural, rec.material);
        let peeks = runs[0].peeks;
        // The callers' runs now hold that approximation: lessons only.
        if let Some(bits) = runs.iter().filter_map(|r| r.typeset).reduce(|a, b| a | b) {
            *self.material |= bits;
            *self.natural = None;
            self.soften_call_recs();
        }
        // Names handed as arguments are this call's.
        let handed = |sym: Sym, m: &Self| {
            let i = m.name(sym).strip_prefix(HANDED)?.parse::<usize>().ok()?;
            match rec.args.get(i).map(|a| &a[..]) {
                Some([t]) => t.cs(),
                _ => None,
            }
        };
        let mut mine = runs.clone();
        for r in &mut mine {
            for sym in r.writes.iter_mut().map(|w| &mut w.0).chain(&mut r.global) {
                *sym = handed(*sym, self).unwrap_or(*sym);
            }
        }
        // Two runs say nothing of what the text left does on another state. What they wrote the lesson says.
        self.may_run_dropped(&dropped, groups, &Self::learned_names(&mine), span);
        self.apply_learned(&mine, &rec.args, span);
        let entry = self.runs_of(key);
        entry.runs = runs;
        let reported = std::mem::replace(&mut entry.reported, true);
        self.approximated = true;
        if !reported {
            self.diagnose(Code::CallLearnedEffect,
                span,
                "a call whose run forks on unknown values is assumed to leave what its runs on other values left: each value of its type (`analysis.assume_call_learned_effect`)".to_string(),
            );
        }
        if peeks {
            self.ignore_spaces();
        }
        true
    }

    /// The type that every run in `runs` left `sym` with.
    fn written_type(&self, runs: &[Run], sym: Sym) -> Option<Written> {
        fn of(r: &Run, sym: Sym) -> Option<&Binding> {
            r.writes.iter().find(|w| w.0 == sym).and_then(|w| w.1.as_ref())
        }
        let all = |test: &dyn Fn(&Binding) -> bool| {
            runs.iter().all(|r| of(r, sym).is_some_and(|b| b.may.is_none() && test(b)))
        };
        if all(&|b| self.holds_number(b)) {
            Some(Written::Number)
        } else if all(&|b| b.value.num().is_some())
            && runs
                .iter()
                .any(|r| of(r, sym).is_some_and(|b| matches!(b.value, crate::engine::value::Value::Num { .. })))
        {
            // Exact in some run: an arm of a test pins what it compares.
            Some(Written::Register)
        } else if runs.windows(2).all(|w| crate::engine::env::same_binding(of(&w[0], sym), of(&w[1], sym))) {
            Some(Written::Same)
        } else if all(&|b| flag(&b.meaning)) {
            Some(Written::Flag)
        } else {
            // Vague only through an approximation, or an output every writer wrote first. Precise
            // state texts that differ were chosen from data, as a third run may do.
            let vague = runs.iter().any(|r| of(r, sym).is_some_and(|b| !b.certain || self.imprecise(b)));
            let output = runs.iter().all(|r| of(r, sym).is_none() || r.outputs.contains(&sym));
            // A name some runs left alone is state another run's data reached: the join with what it holds now.
            let partial = runs.iter().any(|r| of(r, sym).is_none());
            ((vague || output || partial) && runs.iter().any(|r| r.loose)).then_some(Written::Any)
        }
    }

    /// Whether the learned effect of `runs` makes a text any text because the call adds to what it
    /// holds (pgf's path buffers): it holds something else here than after a run.
    fn loses_text(&self, runs: &[Run]) -> bool {
        Self::learned_names(runs).into_iter().any(|sym| {
            let text = |r: &Run| {
                let left = r.writes.iter().find(|w| w.0 == sym).and_then(|w| w.1.as_ref());
                left.is_some_and(|b| b.may.is_some() || matches!(b.meaning, Meaning::Macro(_)))
            };
            runs.iter().any(text)
                && matches!(self.written_type(runs, sym), Some(Written::Same | Written::Any))
                && !runs.iter().all(|r| self.run_at_rest(r, sym))
        })
    }

    /// Whether `sym`, if `r` updated it from its own value, holds what `r` left it with.
    fn run_at_rest(&self, r: &Run, sym: Sym) -> bool {
        let left = r.writes.iter().find(|w| w.0 == sym).map(|w| &w.1);
        r.updated.as_ref().is_some_and(|u| {
            !u.contains(&sym) || left.is_none_or(|l| crate::engine::env::same_slot(&self.env.slot_at(sym.0), l))
        })
    }

    /// The names any of `runs` wrote, each once.
    fn learned_names(runs: &[Run]) -> Vec<Sym> {
        let mut syms: Vec<Sym> = runs.iter().flat_map(|r| r.writes.iter().map(|w| w.0)).collect();
        syms.sort_unstable();
        syms.dedup();
        syms
    }

    /// Runs can be learned only if every name they wrote has a type to widen
    /// to (or is the same in all runs), and at least one holds a number.
    fn typed_effect(&self, runs: &[Run]) -> bool {
        let names = Self::learned_names(runs);
        let types: Option<Vec<_>> = names.iter().map(|&s| self.written_type(runs, s)).collect();
        // A number some run left in a name that the others left vague counts too.
        let number = |&s: &Sym| {
            runs.iter().flat_map(|r| &r.writes).any(|w| w.0 == s && w.1.as_ref().is_some_and(|b| self.holds_number(b)))
        };
        types.is_some_and(|t| {
            t.iter().zip(&names).any(|(t, s)| match t {
                Written::Number | Written::Register => true,
                Written::Any => number(s),
                _ => false,
            })
        })
    }

    /// The join of what runs left in a name, widened past the set limits.
    fn join_runs(
        &self,
        mut slots: impl Iterator<Item = Option<Binding>>,
        typed: &crate::engine::env::Typed,
    ) -> Option<Binding> {
        let mut acc = slots.next()?;
        for next in slots {
            let joined = crate::engine::env::join_slot(acc.clone(), next, self.env.sets);
            acc = crate::engine::env::widen_slot(&acc, joined, self.env.sets, typed, crate::engine::env::Reach::Havoc);
        }
        acc
    }

    /// Sets each name the runs wrote to its type: number text becomes an
    /// unknown printed number, a register any value, a flag either meaning.
    ///
    /// A value the runs left (what they agree on, their join widened where they differ) is this call's only as
    /// far as they showed it not to depend on what differs now: each argument and each name they read is as
    /// they had it, or one they varied, and a name they updated holds what they left. Else it is anything of
    /// its kind: `\LT@save@row` of an 11-column table is not the next table's row.
    fn apply_learned(&mut self, runs: &[Run], args: &[Vec<Token>], span: Span) {
        use crate::engine::builtins::{Cond, Primitive as P};
        let typed_syms = self.typed_syms();
        let toks = |a: &[Token], b: &[Token]| a.iter().map(|t| t.tok).eq(b.iter().map(|t| t.tok));
        let sized = runs.iter().all(|r| r.args.len() == args.len());
        fn read(r: &Run, sym: Sym) -> Option<&Option<Binding>> {
            r.read_values.iter().find(|v| v.0 == sym).map(|v| &v.1)
        }
        // What the runs varied and still agreed on: an argument, a name not all of them read with one value.
        let varied = |i: usize| runs.windows(2).any(|w| !toks(&w[0].args[i], &w[1].args[i]));
        let varied_read = |sym: Sym| {
            runs.windows(2).any(|w| match (read(&w[0], sym), read(&w[1], sym)) {
                (Some(a), Some(b)) => !crate::engine::env::same_slot(a, b),
                _ => true,
            })
        };
        let constant = sized
            && (0..args.len()).all(|i| varied(i) || toks(&runs[0].args[i], &args[i]))
            && runs.iter().all(|r| self.read_otherwise(r).all(varied_read));
        for sym in Self::learned_names(runs) {
            let first = runs.iter().flat_map(|r| &r.writes).find(|w| w.0 == sym && w.1.is_some());
            let Some(first) = first.and_then(|w| w.1.clone()) else { continue };
            let kind = self.written_type(runs, sym);
            let mut b = match kind {
                Some(Written::Number) => {
                    let text = self.printed_dimen(None, span);
                    let Meaning::Macro(d) = &first.meaning else { continue };
                    let d = crate::engine::tex::MacroDef { replacement_text: text.into(), ..(**d).clone() };
                    Binding { meaning: Meaning::Macro(Rc::new(d)), ..first.clone() }
                }
                Some(Written::Flag) => {
                    let [t, f] = [Cond::True, Cond::False]
                        .map(|c| Binding { meaning: Meaning::Primitive(P::If(c)), ..first.clone() });
                    let Some(b) = crate::engine::env::join_slot(Some(t), Some(f), self.env.sets) else { continue };
                    b
                }
                // A run that did not write the name left it as it is now.
                Some(Written::Any) => {
                    let typed = crate::engine::env::typed!(self, typed_syms);
                    let now = self.env.slot_at(sym.0);
                    let of =
                        |r: &Run| r.writes.iter().find(|w| w.0 == sym).map_or_else(|| now.clone(), |w| w.1.clone());
                    let Some(b) = self.join_runs(runs.iter().map(of), &typed) else { continue };
                    b
                }
                _ => first,
            };
            // Updated from its own value, it is a run's only where it holds that value already.
            let sampled = matches!(kind, Some(Written::Same | Written::Any));
            let kept = !matches!(kind, Some(Written::Register))
                && (!sampled || constant && runs.iter().all(|r| self.run_at_rest(r, sym)));
            b.certain = false;
            self.mint();
            let b = self.made_here(sym, b);
            self.env.set_summed(sym, b, runs.iter().any(|r| r.global.contains(&sym)));
            if !kept {
                let typed = crate::engine::env::typed!(self, typed_syms);
                self.env.widen(&[sym], None, u64::MAX, &typed);
            }
            if self.cfg.verbose >= 4 {
                let (file, how) = (self.out.short_name(span.file), if kept { "kept" } else { "any" });
                crate::util::progress::note!(
                    "satex: call at {file}:{}:{} learned: {} {how}",
                    span.line,
                    span.col,
                    self.name(sym)
                );
            }
        }
        self.mint();
    }

    /// A parameterless macro whose text spells a number.
    fn holds_number(&self, b: &Binding) -> bool {
        matches!(&b.meaning, Meaning::Macro(d) if d.parameter_text.arity == 0 && self.spells_number(&d.replacement_text))
    }

    /// Text that spells a number: digits, a sign, a point, typed digits.
    fn spells_number(&self, text: &[Token]) -> bool {
        !text.is_empty()
            && text.iter().all(|t| match t.tok {
                crate::engine::tex::Tok::Chr(c, _) => c.is_ascii_digit() || c == '.' || c == '-',
                crate::engine::tex::Tok::Cs(s) => {
                    self.is_unknown_digits(s)
                        || self
                            .typed_text_of(*t)
                            .is_some_and(|(class, _)| class == crate::engine::tex::TextClass::DIGIT)
                }
                crate::engine::tex::Tok::Param(_) => false,
            })
    }

    /// Whether a binding holds unknown text that a parser would walk token by
    /// token. An inexact number does not count: it is computed with, not walked.
    fn imprecise(&self, b: &Binding) -> bool {
        b.may.is_some() || matches!(&b.meaning, Meaning::Macro(d) if !self.plainly_known(d))
    }

    /// Whether `d`'s text holds nothing unknown: no name of satex's own, as such names alone
    /// stand for unknown text. Remembered by definition, which is held so its address names no other.
    fn plainly_known(&self, d: &Rc<crate::engine::tex::MacroDef>) -> bool {
        const KNOWN: usize = 1 << 12;
        type Known = Vec<Option<Rc<crate::engine::tex::MacroDef>>>;
        thread_local!(static PLAIN: std::cell::RefCell<Known> = vec![None; KNOWN].into());
        let at = ((Rc::as_ptr(d) as u64).wrapping_mul(FIBONACCI) >> (u64::BITS - KNOWN.trailing_zeros())) as usize;
        if PLAIN.with_borrow(|k| k[at].as_ref().is_some_and(|k| Rc::ptr_eq(k, d))) {
            return true;
        }
        let own = |t: &Token| matches!(t.tok, Tok::Cs(s) if self.out.interner.own(s) || self.is_unknown_marker(s));
        if d.replacement_text.iter().any(own) {
            return !self.has_unknown(&d.replacement_text);
        }
        PLAIN.with_borrow_mut(|k| k[at] = Some(d.clone()));
        true
    }

    /// Every open recording keeps nothing, and its logs go.
    pub(crate) fn drop_memos(&mut self) {
        self.forget_memos(|r| r.memo.is_some());
        self.set_memo_floor(None);
    }

    /// Where the open recordings' logs begin ([`crate::engine::env::Env::memo_floor`]).
    /// The uses before the oldest open recording began go, and with none open
    /// what they said goes too: the logs hold only what open recordings may
    /// keep, so they never outgrow them.
    pub(crate) fn set_memo_floor(&mut self, floor: Option<crate::engine::env::MemoMark>) {
        // A recording a resumed path holds whose uses were dropped keeps nothing.
        let base = self.memo_uses_base;
        self.forget_memos(|r| r.memo.as_ref().is_some_and(|m| m.uses < base));
        let inner = floor.and_then(|_| self.call_recs.iter().rev().find_map(|r| r.memo.as_ref()));
        if let Some(inner) = inner {
            self.out.graph.calls.back_to(inner.edges);
        }
        let floor = inner.map(|m| m.mark);
        let end = self.memo_uses_base + self.memo_uses.len();
        let oldest = self.call_recs.iter().filter_map(|r| r.memo.as_ref().map(|m| m.uses)).min().unwrap_or(end);
        let drop = oldest.saturating_sub(self.memo_uses_base).min(self.memo_uses.len());
        if drop > 0 {
            self.memo_uses.drain(..drop);
            self.memo_uses_base += drop;
        }
        if floor.is_none() {
            self.memo_said.clear();
            self.memo_ops.clear();
            self.out.graph.calls.close();
            // One more, so that a record of a path set aside knows that its part is gone.
            self.memo_uses_base += self.memo_uses.len() + 1;
            self.memo_uses.clear();
        }
        if self.memo_uses.is_empty() {
            self.memo_uses_count.1 = None;
        }
        while let Some(e) = self.memo_use_parts.first_entry()
            && *e.key() < self.memo_uses_base
        {
            e.remove();
        }
        self.env.memo_floor(floor);
    }

    /// Drops every open call recording at the start or end of a cacheable
    /// load. A replayed load runs none of these calls, so a read load must
    /// keep nothing from them either, or cold and warm runs differ.
    pub(crate) fn drop_call_recs(&mut self) {
        self.set_memo_floor(None);
        for rec in std::mem::take(Rc::make_mut(&mut self.call_recs)) {
            if rec.site.is_some()
                && let Some(entry) = self.call_runs.get_mut(&rec.key)
            {
                let entry = Rc::make_mut(entry);
                entry.active = entry.active.saturating_sub(1);
            }
        }
        self.env.log_reads(false);
    }

    /// Paths join: a record keeps a lesson or kept effect only as far as both paths agree,
    /// and one the other path lacks is unusable.
    pub(super) fn join_call_recs(x: &mut Rc<Vec<Rc<CallRec>>>, y: &Rc<Vec<Rc<CallRec>>>) {
        if Rc::ptr_eq(x, y) {
            return;
        }
        let same = |a: &CallRec, b: &CallRec| a.key == b.key && a.base == b.base;
        let differ = |(i, a): (usize, &Rc<CallRec>)| {
            y.get(i).is_none_or(|b| {
                !Rc::ptr_eq(a, b)
                    && (!same(a, b) || b.leaky && !a.leaky || b.soft && !a.soft || b.memo.is_none() && a.memo.is_some())
            })
        };
        if !x.iter().enumerate().any(differ) {
            return;
        }
        for (i, rec) in Rc::make_mut(x).iter_mut().enumerate() {
            let rec = Rc::make_mut(rec);
            match y.get(i).filter(|b| same(rec, b)) {
                Some(b) => {
                    rec.leaky |= b.leaky;
                    rec.soft |= b.soft;
                    if b.memo.is_none() {
                        rec.memo = None;
                    }
                }
                None => {
                    rec.leaky = true;
                    rec.memo = None;
                }
            }
        }
    }

    /// A loop summary cut code: records whose text the cut dropped are
    /// unusable. Records still running over-approximate their run, so they
    /// stay lessons for their definitions ([`CallRec::soft`]).
    pub(crate) fn soften_call_recs(&mut self) {
        let len = self.input.len();
        self.edit_recs(
            |rec| !rec.leaky && (!rec.soft || rec.base >= len) || rec.memo.is_some(),
            |rec| {
                rec.soft = true;
                rec.leaky |= rec.base >= len;
                rec.memo = None;
            },
        );
    }

    /// Edits every open record, where `needed` holds of one: else the shared list stays uncopied.
    fn edit_recs(&mut self, needed: impl Fn(&CallRec) -> bool, edit: impl Fn(&mut CallRec)) {
        if self.call_recs.iter().any(|rec| needed(rec)) {
            for rec in Rc::make_mut(&mut self.call_recs) {
                edit(Rc::make_mut(rec));
            }
        }
    }

    /// Marks all running call recordings unusable: they read text that is not theirs, or
    /// changed state a summary cannot replay.
    pub(crate) fn leak_call_recs(&mut self) {
        self.edit_recs(|rec| !rec.leaky || rec.memo.is_some(), |rec| (rec.leaky, rec.memo) = (true, None));
    }

    /// The call records of `end`, the last run's later state, as this run would hold them there.
    /// `at` is the last run's state here, where both runs meet. A record holds what its run
    /// read and wrote, as it stood then. Before the meeting point the runs may have bound
    /// names otherwise (a build file read anew), so a record from then is this run's own. A
    /// record the rest made of a call open here holds the last run's part from before: it goes.
    /// Records of calls inside the rest hold none of those names, which the rest never used.
    /// `apart`: the runs numbered rows and vertices apart, so a record opened since (its start
    /// counts the last run's) keeps nothing either.
    pub(super) fn records_onto(&self, at: &Machine, end: &mut Machine, apart: bool) {
        let mark = |r: &CallRec| (r.key, r.assigned, r.reads);
        let open = (at.call_recs.iter().zip(end.call_recs.iter())).take_while(|(a, e)| mark(a) == mark(e)).count();
        // Still open at the end: what they log came partly from the last run, so they keep nothing.
        let kept = if apart { end.call_recs.len() } else { open };
        if kept > 0 {
            for rec in &mut Rc::make_mut(&mut end.call_recs)[..kept] {
                let rec = Rc::make_mut(rec);
                (rec.leaky, rec.memo) = (true, None);
            }
            end.refloor();
        }
        let ended: Vec<CallKey> =
            at.call_recs[open..].iter().flat_map(|r| [r.key, learned_key(&r.code, &self.out.files)]).collect();
        let same = |a: Option<&Rc<CallRuns>>, b: Option<&Rc<CallRuns>>| match (a, b) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b) || super::provisional::same(&**a, &**b),
            (a, b) => a.is_none() && b.is_none(),
        };
        let keys: crate::fixed::HashSet<CallKey> =
            end.call_runs.iter().chain(self.call_runs.iter()).map(|(k, _)| *k).collect();
        for key in keys {
            let (mine, was, then) = (self.call_runs.get(&key), at.call_runs.get(&key), end.call_runs.get(&key));
            let untouched = match (was, then) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            };
            let runs = match untouched {
                true => mine.cloned().unwrap_or_default(),
                false if !ended.contains(&key) && same(mine, was) => continue,
                false => {
                    let mut runs = then.map(|r| (**r).clone()).unwrap_or_default();
                    (runs.runs, runs.shaped) = (Vec::new(), None);
                    Rc::new(runs)
                }
            };
            end.call_runs.insert_mut(key, runs);
        }
    }

    /// Running recordings read where they stand (the group level): their
    /// summaries would not hold for other calls. Kept effects compare that
    /// state themselves.
    pub(crate) fn leak_call_summaries(&mut self) {
        self.edit_recs(|rec| !rec.leaky, |rec| rec.leaky = true);
    }

    /// A category changes. Records keep their effect only where a group of
    /// their own restores it before they end.
    pub(crate) fn leak_catcode_recs(&mut self) {
        let depth = self.env.group_level();
        self.edit_recs(
            |rec| !rec.leaky || rec.memo.is_some() && rec.groups >= depth,
            |rec| {
                rec.leaky = true;
                if rec.groups >= depth {
                    rec.memo = None;
                }
            },
        );
    }

    /// `\\endgroup` closed the group at `level`: a recorded run begun inside it ends there.
    /// It keeps its effect if the group held no `\\aftergroup` tokens or box and what its text
    /// has left is tokens. Only its global writes outlive the group.
    pub(crate) fn note_group_closed(&mut self, level: usize, token: Token, plain: bool) {
        let open = super::Calls::clone(&self.within);
        self.end_early(|r| r.groups == level, Some(token), None, &open, plain);
    }

    /// The main loop (`head`) expands `sym`, which means `m`, read at `span`, the last token of its
    /// text: a run that text ends ends at this hop, as `m`'s parameters read past it ([`Memo::rest`]).
    /// The text is a list or tokens put back: which of them `\expandafter` leaves hangs on the fast tier.
    pub(crate) fn end_calls_at_hop(&mut self, sym: Sym, m: &crate::engine::tex::MacroDef, span: Span, head: bool) {
        if head
            && !m.plain()
            && !self.call_recs.is_empty()
            && match self.input.last() {
                Some(super::Frame::Tokens { toks, pos, .. }) => {
                    *pos == toks.len() && toks.last().is_some_and(|t| t.span == span)
                }
                Some(super::Frame::Returned(back)) => back.is_empty(),
                _ => false,
            }
        {
            // The calls its text ends are open while it is read.
            let (token, open) = (self.command_token(sym, span), super::Calls::clone(&self.within));
            self.end_used_up_lists();
            let (len, level) = (self.input.len(), self.env.group_level());
            self.end_early(|r| r.base == len && r.groups <= level, None, Some(token), &open, true);
        }
    }

    /// The main loop is about to run `sym`, a look at what follows (`\futurelet`, `\ignorespaces`).
    /// A run whose text ends before the look ends in front of it ([`Memo::rest`]), so only the look
    /// runs again. Ending early is always sound; the look only decides what is kept. Not on split
    /// paths, where records of whole runs cut and join.
    pub(crate) fn end_calls_at_look(&mut self, sym: Sym, span: Span) {
        use crate::engine::builtins::Primitive as P;
        if self.call_recs.is_empty() || !self.exact() {
            return;
        }
        // The tokens it reads before the one it looks at (tex.web §§ 1045, 1221).
        let own = match self.env.peek(sym.0).and_then(|b| b.meaning.prim()) {
            Some(P::IgnoreSpaces) => 0,
            Some(P::Let { future: true, .. }) => 2,
            _ => return,
        };
        // The input frames it reads out before the look.
        let (from, token) = (self.frames_of(own, |_| true), self.command_token(sym, span));
        let open = super::Calls::clone(&self.within);
        self.end_early(|r| r.base >= from, None, Some(token), &open, true);
    }

    /// The main loop is about to set `token`, a character or space: a run whose text has only such
    /// tokens left ends in front of it ([`Memo::rest`]). What it computed is kept, and a replay
    /// sets the characters itself, in the font, list and mode it stands in. Asked per character,
    /// so only where a run long enough to keep is open, and over no more tokens than such a run takes.
    pub(crate) fn end_calls_at_text(&mut self, token: Token) {
        let least = u64::from(self.limits.call_memo_steps);
        let Some(first) = self.call_recs.iter().find_map(|r| r.memo.clone()) else { return };
        if self.memo_steps(&first, true).is_none_or(|s| s < least) || !self.exact() {
            return;
        }
        let from = self.frames_of(least as usize, is_text);
        if self.call_recs.last().is_some_and(|r| r.base >= from) {
            let open = super::Calls::clone(&self.within);
            self.end_early(|r| r.base >= from, None, Some(token), &open, true);
        }
    }

    /// The depth of the lowest input frame down to which at most `most` tokens are left to read,
    /// all of them `plain`.
    fn frames_of(&self, mut most: usize, plain: impl Fn(&Token) -> bool) -> usize {
        let mut from = self.input.len();
        for frame in self.input.iter().rev() {
            let left = match frame {
                super::Frame::Tokens { toks, pos, .. } => toks.get(*pos..).unwrap_or_default(),
                super::Frame::Returned(tokens) => &tokens[..],
                _ => break,
            };
            // Most texts end in a command: the last token says so.
            if left.len() > most || left.last().is_some_and(|t| !plain(t)) || !left.iter().all(&plain) {
                break;
            }
            (most, from) = (most - left.len(), from - 1);
        }
        from
    }

    /// The token the command `sym` was read as: an active character, or a control sequence.
    fn command_token(&self, sym: Sym, span: Span) -> Token {
        use crate::engine::tex::{ACTIVE, Catcode, Tok};
        let active = self.name(sym).strip_prefix(ACTIVE).and_then(|c| c.chars().next());
        Token::new(active.map_or(Tok::Cs(sym), |c| Tok::Chr(c, Catcode::Active)), span)
    }

    /// The recorded runs `ends` picks end early, kept when nothing below their text was read and
    /// it has only tokens left, `hop` first, read while `open` were. Their later part is the caller's.
    /// One is kept, the outermost that can be: a replay of it stands for those within it.
    fn end_early(
        &mut self,
        ends: impl Fn(&CallRec) -> bool,
        closer: Option<Token>,
        hop: Option<Token>,
        open: &super::Calls,
        plain: bool,
    ) {
        let picked: Vec<usize> = (0..self.call_recs.len())
            .filter(|&i| self.call_recs[i].memo.is_some() && ends(&self.call_recs[i]))
            .collect();
        if picked.is_empty() {
            return;
        }
        picked.into_iter().any(|at| self.end_early_at(at, closer, hop, open, plain));
        self.forget_memos(|r| r.memo.is_some() && ends(r));
        self.refloor();
    }

    /// Whether the run recorded at `at` is kept, ended here ([`Self::end_early`]).
    fn end_early_at(
        &mut self,
        at: usize,
        closer: Option<Token>,
        hop: Option<Token>,
        open: &super::Calls,
        plain: bool,
    ) -> bool {
        let rec = self.call_recs[at].clone();
        let start = rec.memo.clone().expect("memo");
        let below = rec.base.checked_sub(1).and_then(|i| self.input.get(i)).map(frame_mark);
        let steps = self.memo_steps(&start, closer.is_none());
        let mut rest: Option<Vec<Token>> = (plain
            && steps.is_some_and(|s| s >= u64::from(self.limits.call_memo_steps))
            && self.step_depth == 1
            && below == rec.below
            && self.env.logged_since(rec.assigned)
            && self.learn_forks == rec.forks_at)
            .then(|| hop.into_iter().collect());
        // The calls whose text is left stay open past the run, the ones `hop` ended with it.
        let mut calls = open.iter().rev();
        let popped = calls.by_ref().take(open.len().saturating_sub(self.within.len()));
        let mut left: Vec<_> = popped.map(|&call| (u32::from(hop.is_some()), call)).collect();
        for frame in self.input.iter().skip(rec.base).rev() {
            let Some(out) = rest.as_mut() else { break };
            match frame {
                super::Frame::Tokens { toks, pos, expanding, upper, .. } => {
                    out.extend_from_slice(toks.get(*pos..).unwrap_or_default());
                    // Its last list ends a call. The output routine's and a pseudo file's end more than that.
                    let Some(sym) = expanding.filter(|_| !upper) else { continue };
                    match calls.next().filter(|c| c.0 == sym && ![self.output_sym, self.pseudo_file].contains(&sym)) {
                        Some(&call) => left.push((out.len() as u32, call)),
                        None => rest = None,
                    }
                }
                super::Frame::Returned(tokens) => out.extend(tokens.iter().rev()),
                _ => rest = None,
            }
        }
        let graph = &self.out.graph;
        let site = |(read, (sym, node)): (u32, (Sym, NodeId))| {
            if Some(node) == start.context.2 {
                return Some((read, sym, None));
            }
            let v = graph.vertex(node)?;
            let key = (v.span, v.name, v.tag);
            (graph.find(key.0, key.1, key.2) == Some(node)).then_some((read, sym, Some(key)))
        };
        let left: Option<Rc<[LeftOpen]>> = left.into_iter().map(site).collect();
        // Tokens put back were counted as they were read; a replay reads them from its rest, and counts them.
        let ahead = rest.iter().flat_map(|r| r.iter().skip(usize::from(hop.is_some())));
        let back = self.uncounted.iter().rev().zip(ahead);
        let twice = back.take_while(|(a, b)| a.tok == b.tok && a.span == b.span).count() as u64;
        let steps = steps.map(|s| s.saturating_sub(twice));
        let rest = rest.zip(left).map(|(rest, left)| (closer, rest.into(), left));
        let kept = rest.zip(steps).is_some_and(|(rest, steps)| self.keep_memo(&rec, &start, steps, Some(rest)));
        self.memo_verdict(&rec.code, kept, self.learn_forks != rec.forks_at);
        kept
    }

    /// Whether a call of `code` is recorded for a kept effect: from the
    /// main loop in the document's body (LaTeX's own test, so plain TeX is
    /// all body), and while its runs were not all short or unclean. The
    /// preamble's facts go into package caches, which a replay must not tell
    /// apart from a read.
    fn memo_records(&mut self, code: &Rc<crate::engine::tex::MacroDef>) -> bool {
        self.step_depth == 1 && self.memo_worth(code) == Worth::Kept
    }

    /// Whether the fast tier may take a command that calls `code`: it leaves no record of the call.
    /// Missed is one the call memo would keep an effect from, and one its definition would learn
    /// from, which cuts a run that meets undecided choices ([`Machine::learned_cut`]).
    /// Gives what the call counts as where the tier takes it.
    pub(super) fn memo_skips(&mut self, code: &Rc<crate::engine::tex::MacroDef>) -> Option<Worth> {
        if self.unrecorded {
            return Some(Worth::Elsewhere);
        }
        // Asked of every call at a command's head: first what most are, then the rarer tests.
        let worth = self.memo_worth(code);
        let forked = |s: &Self| s.memo_codes.get(&code_id(code, &s.out.files)).is_some_and(|c| c.forked);
        (worth != Worth::Kept && !forked(self) && !self.teaches(code)).then_some(worth)
    }

    /// Whether a run of `code` may still teach its definition, or be cut by what it taught.
    fn teaches(&self, code: &Rc<crate::engine::tex::MacroDef>) -> bool {
        self.learns() && !self.call_runs.get(&learned_key(code, &self.out.files)).is_some_and(|r| r.leaky)
    }

    /// Whether calls are recorded for kept effects where the input stands.
    fn memo_place(&mut self) -> bool {
        self.package_capture.is_none()
            && !self.in_preamble()
            && self.limits.call_memo_steps > 0
            && self.budget.is_none()
            && self.cacheable_load.is_none()
            && !self.cfg.trace
    }

    /// [`Machine::memo_records`] wherever the call is read.
    fn memo_worth(&mut self, code: &Rc<crate::engine::tex::MacroDef>) -> Worth {
        if !self.memo_place() {
            return Worth::Elsewhere;
        }
        let probes = self.limits.call_memo_probes;
        let Some(c) = self.memo_codes.get(&code_id(code, &self.out.files)) else { return Worth::Kept };
        // Kept effects that are never replayed cost their record and every lookup.
        let dry = self.limits.call_memo_dry;
        match probes == 0 || (c.kept > 0 || c.misses < probes) && (dry == 0 || c.dry < dry) {
            true => Worth::Kept,
            false => Worth::Refused,
        }
    }

    /// A call of `code` read as a command runs unrecorded, its probes used up ([`Worth::Refused`]).
    /// Misses in one place (hooks at `\\begin{document}`) say little of calls in another: it is
    /// probed again after geometrically more calls. Counted once per call, by the full machine or
    /// the fast tier, whichever runs it: so what is kept does not hang on the tier.
    pub(super) fn memo_refused(&mut self, code: &Rc<crate::engine::tex::MacroDef>) {
        self.memo_refused_at(code_id(code, &self.out.files), 0);
    }

    /// [`Self::memo_refused`] for a definition, or for its calls on given arguments ([`MemoCode`]),
    /// which are probed again with `dry` lookups counted as found nothing.
    fn memo_refused_at(&mut self, id: u64, dry: u32) {
        let probes = u64::from(self.limits.call_memo_probes);
        let Some(c) = self.memo_codes.get_mut(&id) else { return };
        c.refused += 1;
        // Capped so the shift drops no bit of `probes`, a `u16`.
        if c.refused >= probes << c.rounds.min(40) {
            (c.refused, c.misses, c.dry, c.rounds) = (0, 0, dry, c.rounds.saturating_add(1));
        }
    }

    /// Whether the kept effects of a call on given arguments ([`memo_key`]) stood for none of its last
    /// `limits.call_memo_dry` lookups: each further one would cost a record, a kept effect and a
    /// lookup, where another state is met every time (a counter, a row, a growing list).
    fn memo_dry(&self, key: u64) -> bool {
        let (dry, probes) = (self.limits.call_memo_dry, self.limits.call_memo_probes);
        dry > 0 && probes > 0 && self.memo_codes.get(&key).is_some_and(|c| c.dry >= dry)
    }

    /// Whether a call of `code` on `args` was met before: only a repeated
    /// call is recorded, so a call met once costs a hash, not a record.
    fn memo_seen(&mut self, code: &Rc<crate::engine::tex::MacroDef>, args: &[Vec<Token>]) -> bool {
        let key = memo_key(code, args, &self.out.files);
        if self.memos.map.contains_key(&key) {
            // Not where its lookups ran dry: [`Self::replay_memo`] counts those calls and probes again.
            return !self.memo_dry(key);
        }
        // `limits.call_memo_carry` 2: a build's first run keeps calls met once for its rerun.
        if self.limits.call_memo_carry >= 2 && self.memo_carry.is_none() && super::IN_BUILD.get() {
            return true;
        }
        if self.memo_seen.len() >= self.limits.call_memo_entries as usize {
            self.memo_seen.clear();
        }
        !self.memo_seen.insert(key)
    }

    fn home(&self) -> Home {
        (self.package(), self.nest())
    }

    fn stand(&self) -> Stand {
        Stand { natural: Some(self.natural.shared()), ..self.stand_but_list() }
    }

    /// [`Machine::stand`] without the list, a large copy where it moved since the last.
    fn stand_but_list(&self) -> Stand {
        let p = &self.prefixes;
        Stand {
            mode: (self.mode, self.list, *self.material.peek()),
            page: (self.page_touched, self.page_grew),
            natural: None,
            word: self.natural.peek().is_some_and(|n| n.pending.is_some()),
            tail: (*self.main_tail.peek(), *self.main_depth.peek()),
            after: self.env.after_len(),
            conds: (self.conds.len(), self.conds.last().map(|c| c.at)),
            catcodes: shared_catcodes(&self.catcodes),
            certain: (self.exact(), self.cds.is_empty()),
            cell: self.cell_base,
            pending: (
                self.after_assignment.map(|t| t.tok),
                [p.global, p.long, p.outer, p.protected, p.immediate],
                self.align_state,
            ),
        }
    }

    fn memo_counts(&self) -> Counts {
        let f = &self.out.facts;
        Counts {
            said: [
                f.diagnostics.len(),
                f.occurrences.len(),
                f.loads.len(),
                f.written_files.len() + f.absent.len() + f.found.len(),
                self.out.written.len(),
                self.written_lines.len(),
                self.out.package_caches.len(),
                f.text.at.len() + f.text.marks(),
                self.gaps.len(),
            ],
            side: self.side_effects,
            odd: self.env.memo_odds(),
            forks: (self.out.forks, self.out.output_forks, self.learn_forks, self.env.switches),
        }
    }

    fn fact_lens(&self) -> [usize; 12] {
        let f = &self.out.facts;
        [
            f.defs.len(),
            f.expansions.len(),
            f.vars.len(),
            f.literals.len(),
            f.letters.len(),
            f.items.len(),
            f.quantities.len(),
            f.colors.len(),
            f.color_uses.len(),
            f.groups.len(),
            f.label_counters.len(),
            self.name_reads.list.len(),
        ]
    }

    /// Whether a fact since `from` lies in the user's files: a kept effect
    /// does not say it again at another call's place. Variables and occurrences are kept rows
    /// ([`Memo::vars`], [`Memo::said`]).
    /// Every table a run's hooks fill is here: a replay runs no hook ([`crate::analysis::observe`]),
    /// so a fact the call made in the user's files would be lost where it replays.
    /// The color uses a run since `start` made in the user's files, each one a replay makes
    /// again at its own call, or `None` where one is not. A use is a function of the name, its
    /// role, the call place, the file call, the package, certainty and whether `\color@⟨name⟩`
    /// is defined ([`crate::analysis::facts::ColorUse`]). A use at the call's place under the
    /// call's file call and package, as certain as the call ([`Stand::certain`]), takes all but
    /// the last from the call. Whether the color is defined is asked after the run's writes, and
    /// must match the run's answer at the use (a run that defined it in between is refused).
    fn color_uses_moved(&mut self, start: &MemoStart) -> Option<Rc<[(String, crate::analysis::facts::CsnameRole)]>> {
        let from = start.facts[8];
        let rows: Vec<_> = self.out.facts.color_uses.iter_from(from).cloned().collect();
        let mut out = Vec::new();
        for c in rows {
            if !self.own_file(c.span.file) {
                continue;
            }
            let via = start.occ.0.0.map(|(sym, _)| sym);
            let now = crate::analysis::observe::color_defined(self, &c.name);
            if Some(c.span) != start.place
                || (c.via, c.package, c.certain, c.defined) != (via, start.occ.3, start.stand.certain.0, now)
            {
                return None;
            }
            out.push((c.name, c.role));
        }
        Some(out.into())
    }

    /// The places of the user's tokens a write, a written text or the rest holds, sorted ([`Self::memo_effect`]).
    fn own_spans(
        &mut self,
        writes: &[(Sym, Binding, bool)],
        said: &[SaidAgain],
        after: &[Token],
        rest: Option<&Rest>,
    ) -> Vec<Span> {
        let mut out: Vec<Span> = Vec::new();
        // Most tokens are a package's, many in a row of one file.
        let mut last = (FileId::MAX, false);
        let mut note = |s: Span| {
            if s.file != last.0 {
                last = (s.file, self.own_file(s.file));
            }
            if last.1 && s.line > 0 {
                out.push(s);
            }
            false
        };
        for (_, b, _) in writes {
            carries_where(b, &mut note);
        }
        let texts = said.iter().filter_map(|s| match s {
            SaidAgain::Did(Deed::Write(w), _, at) => {
                Some((at.unwrap_or(w.span), w.span, w.text.iter().chain(w.later.as_deref().unwrap_or_default())))
            }
            SaidAgain::Did(Deed::Color(_, span) | Deed::Stack(.., span), _, at) => {
                Some((at.unwrap_or(*span), *span, [].iter().chain(&[])))
            }
            SaidAgain::Occurrence(..) | SaidAgain::Did(..) => None,
        });
        for (site, at, text) in texts {
            note(site);
            note(at);
            text.for_each(|t| _ = note(t.span));
        }
        rest.iter().flat_map(|r| r.1.iter()).chain(after).for_each(|t| {
            note(t.span);
        });
        rest.iter().flat_map(|r| r.2.iter()).filter_map(|c| c.2).for_each(|k| _ = note(k.0));
        out.sort_unstable_by_key(|s| span_key(*s));
        out.dedup();
        out
    }

    /// The expansion sites a run since `start` made in the user's files, each at a token of its
    /// arguments, or `None` where one is not. Each keeps what decides its fact and vertex beyond
    /// the call's context: the vertex it was made within (`None`: the call's own), the
    /// conditionals within the call it hung on, its group level past the call's, its meaning
    /// (`None`: the name's macro, read now), the macro whose text held it.
    fn sites_again(&mut self, rec: &CallRec, start: &MemoStart) -> Option<Rc<[SiteAgain]>> {
        let (cds, level, call, ahead) = &start.context;
        let rows: Vec<crate::analysis::facts::Expansion> =
            self.out.facts.expansions.iter_from(start.facts[1]).cloned().collect();
        let key = |graph: &crate::analysis::graph::DependencyGraph, id: NodeId| {
            let v = graph.vertex(id)?;
            (graph.find(v.span, v.name, v.tag) == Some(id)).then_some((v.span, v.name, v.tag))
        };
        let mut out = Vec::new();
        for e in rows {
            if !self.own_file(e.span.file) {
                continue;
            }
            let graph = &self.out.graph;
            let v = graph.vertex(e.node?)?;
            let within = match v.within {
                w if w == *call => None,
                Some(w) => Some(key(graph, w)?),
                None => return None,
            };
            let inner = v.cds.strip_prefix(&cds[..])?;
            let inner = inner.iter().map(|c| Some((key(graph, c.on)?, c.arm))).collect::<Option<Vec<_>>>()?;
            if !e.arguments.is_empty()
                || (v.span, v.name) != (e.span, e.name)
                || !rec.args.iter().flatten().any(|t| t.span == e.span)
            {
                return None;
            }
            out.push(SiteAgain {
                name: e.name,
                at: e.span,
                tag: v.tag,
                meaning: (!matches!(e.meaning, crate::analysis::facts::MeaningKind::Macro(_))).then_some(e.meaning),
                within,
                held: e.within,
                cds: inner,
                depth: usize::from(e.depth).checked_sub(*level)?,
                mode: e.mode,
                package: e.package,
                tokenized: (e.tokenized, !ahead || self.takes_parameters(e.name)),
            });
        }
        Some(out.into())
    }

    /// Whether every vertex `s` names stands here, the package is the run's, and what follows the call leaves its
    /// name read as the run did ([`SiteAgain`]).
    fn site_ready(&self, s: &SiteAgain) -> bool {
        let found = |k: &VertexKey| self.out.graph.find(k.0, k.1, k.2).is_some();
        let (tokenized, alone) = s.tokenized;
        s.within.as_ref().is_none_or(found)
            && s.cds.iter().all(|(k, _)| found(k))
            && s.package == self.package()
            && (!tokenized || alone || self.input.ahead_tokenized())
    }

    /// Makes the sites a replayed run made at its arguments' tokens again, at `moved` places.
    /// Each vertex is made within `call` or the run's own vertex, under the replay's conditionals
    /// and those the run met within it. Each fact with no uses yet is counted ([`Use::Expansion`]);
    /// a site already there is only counted. A site's fact and vertex are functions of its name,
    /// place, definitions, enclosing vertex, conditionals, group level, mode and package. The
    /// replay's own context fixes the parts that differ, and the run fixes the rest.
    fn remake_sites(&mut self, sites: &[SiteAgain], moved: &impl Fn(Span) -> Span, call: (Sym, NodeId)) {
        let level = self.env.group_level();
        for s in sites {
            let at = moved(s.at);
            if self.expansion_sites.get(&(at, s.name)).is_some() {
                continue;
            }
            let find = |m: &Self, k: &VertexKey| m.out.graph.find(k.0, k.1, k.2);
            let within = match &s.within {
                None => Some(call),
                Some(k) => find(self, k).map(|id| (k.1, id)),
            };
            let inner: Option<Vec<_>> = s
                .cds
                .iter()
                .map(|(k, arm)| find(self, k).map(|on| crate::analysis::graph::ControlDep { on, arm: *arm }))
                .collect();
            // Checked by `site_ready` before the replay began.
            let (Some(within), Some(inner)) = (within, inner) else { continue };
            let cds: Vec<_> = self.cds.iter().copied().chain(inner).collect();
            let (node, def) = self.remake_call(s.tag, s.name, at, within, cds.clone());
            let meaning =
                s.meaning.unwrap_or(crate::analysis::facts::MeaningKind::Macro(def.or(node).unwrap_or(call.1)));
            let depth = u16::try_from(level + s.depth).unwrap_or(u16::MAX);
            let tokenized = s.tokenized.0 || self.input.ahead_tokenized();
            self.remake_site(s.name, at, node, meaning, s.package, s.held, cds, s.mode, depth, tokenized);
        }
    }

    fn facts_mine(&mut self, start: &MemoStart) -> bool {
        let from = start.facts;
        // The literals of its color changes a replay makes again, at its own call.
        let colors = self.did_since(start).filter(|d| matches!(d.deed, Deed::Color(..))).count();
        let f = &self.out.facts;
        let drawn = if f.literals.len() - from[3] == colors { f.literals.len() } else { from[3] };
        // a counter named for labels has no place: any is the user's
        if f.label_counters.len() > from[10] {
            return true;
        }
        let mut files: Vec<_> = (f.defs.iter_from(from[0]).map(|d| d.span.file))
            .chain(f.literals.iter_from(drawn).map(|l| l.at.file))
            .chain(f.letters[from[4]..].iter().map(|l| l.0.file))
            .chain(f.items[from[5]..].iter().map(|i| i.span.file))
            .chain(f.quantities[from[6]..].iter().map(|q| q.span.file))
            .chain(f.colors.iter_from(from[7]).map(|c| c.span.file))
            .chain(f.groups[from[9]..].iter().map(|g| g.0.file))
            .collect();
        files.sort_unstable();
        files.dedup();
        files.into_iter().any(|file| self.own_file(file))
    }

    /// A run of `rec` ended; `clean` when it ended whole and balanced. Its
    /// effect is kept when it ran `limits.call_memo_steps`, did nothing but
    /// assignments, and left everything else as it found it.
    fn end_memo_run(&mut self, rec: &CallRec, start: &MemoStart, clean: bool) {
        let steps = self.memo_steps(start, true).filter(|&s| clean && s >= u64::from(self.limits.call_memo_steps));
        let kept = steps.is_some_and(|steps| self.keep_memo(rec, start, steps, None));
        self.memo_verdict(&rec.code, kept, self.learn_forks != rec.forks_at);
    }

    /// The steps a run since `start` stands for: all it counted but its last read where the
    /// replay reads that token again (`again`): the caller's token past its text, or the hop of
    /// its rest. A group's closer is not read again: the replay closes the group. So TeX's steps
    /// ([`super::Analysis::tex_steps`]) are the same whichever calls replayed.
    fn memo_steps(&self, start: &MemoStart, again: bool) -> Option<u64> {
        start.ran(self.step_clock()).map(|s| s.saturating_sub(u64::from(again)))
    }

    /// TeX's steps and their epoch ([`MemoStart::ran`]).
    fn step_clock(&self) -> (u64, u64) {
        (self.out.tex_steps(), self.out.step_epoch)
    }

    /// Sets TeX's steps rather than counting on ([`super::Analysis::step_epoch`]).
    pub(super) fn rebase_steps(&mut self, steps: u64) {
        self.out.steps = steps;
        self.out.step_epoch += 1;
    }

    /// Counts a recorded run of `code` as kept or missed ([`Self::memo_records`]).
    fn memo_verdict(&mut self, code: &Rc<crate::engine::tex::MacroDef>, kept: bool, forked: bool) {
        let entry = self.memo_codes.entry(code_id(code, &self.out.files)).or_default();
        entry.forked |= forked;
        match kept {
            true => entry.kept += 1,
            false => entry.misses = entry.misses.saturating_add(1),
        }
    }

    /// A `\setbox` box ended. The enclosing list was put aside at `looks` looks and is back
    /// as it was: the box had a list of its own (tex.web § 1083). A recorded run that had not
    /// looked at the enclosing list by then still has not, and holds on any.
    pub(crate) fn box_set_aside(&mut self, looks: crate::engine::mode::Looks) {
        let now = self.natural.looks();
        for start in self.call_recs.iter().filter_map(|r| r.memo.as_ref()).filter(|m| m.looks.get() == looks.0) {
            start.looks.set(now);
        }
        self.list_set_aside(looks.1);
    }

    fn keep_memo(&mut self, rec: &CallRec, start: &MemoStart, steps: u64, rest: Option<Rest>) -> bool {
        let Some(memo) = self.memo_effect(rec, start, steps, rest) else { return false };
        self.memo_stats[MemoStat::KeptSteps as usize] += memo.steps;
        self.out.call_memo[3] += (memo.reads.len() + memo.logged.len()) as u64;
        self.hold_memo(memo_key(&rec.code, &rec.args, &self.out.files), memo);
        self.out.call_memo[0] += 1;
        true
    }

    fn hold_memo(&mut self, key: u64, memo: Memo) -> Rc<Memo> {
        let l = &self.limits;
        let bounds = (
            usize::from(l.call_memo_variants),
            usize::from(l.call_memo_values),
            usize::try_from(l.call_memo_bytes.as_u64()).unwrap_or(usize::MAX),
        );
        let (memo, held) = self.memos.hold(key, memo, bounds, &self.out.graph);
        match held {
            Held::Merged => self.memo_stats[MemoStat::Merged as usize] += 1,
            Held::Evicted => self.memo_stats[MemoStat::Evicted as usize] += 1,
            Held::New => {}
        }
        memo
    }

    /// The variant kept for `key` that stands for a call on `args`, used last now. Only one
    /// whose reads print as the state's now where the variants part is compared ([`Sieve`]); the
    /// one used last is compared outright: the comparison stops at the first read that differs.
    /// `stand` is taken when first needed. Also where the call has the tokens it wrote.
    fn native_memo(
        &mut self,
        key: u64,
        code: &crate::engine::tex::MacroDef,
        args: &[Vec<Token>],
        call: NodeId,
    ) -> Option<(Rc<Memo>, Places)> {
        let stand = &std::cell::OnceCell::new();
        let places = &Default::default();
        let reader = self.out.graph.reader.unwrap_or(call);
        let one = [reader == call, self.within.last().is_some_and(|w| w.1 == reader)];
        // The run before's effects name places by its file numbers: each is read in this run's
        // first, before its places are compared ([`Self::translated`]).
        if let Some(carry) = self.memo_carry.clone()
            && self.memos.map.get(&key)?.iter().any(|m| m.foreign)
        {
            for at in (0..self.memos.map.get(&key)?.len()).rev() {
                let m = self.memos.map.get(&key)?[at].clone();
                if m.foreign {
                    let here = self.translated(&carry, &m);
                    self.memos.replace(key, at, here);
                }
            }
        }
        let kept = self.memos.map.get(&key)?;
        self.memo_stats[MemoStat::Lookups as usize] += 1;
        self.memo_stats[MemoStat::Variants as usize] += kept.len() as u64;
        let (last, rest) = kept.split_last()?;
        let at = if self.stands(last, code, args, stand, one, places) {
            rest.len()
        } else if rest.is_empty() {
            return None;
        } else {
            let env = &self.env;
            let sieve = self.memos.sieves.entry(key).or_insert_with(|| Sieve::of(kept));
            let fits = sieve.candidates(|sym, value| read_print(value, env.peek(sym)));
            // Variants that read alike and differ in the list alone: the list is compared first.
            // No look: where it says no, the call runs and looks itself.
            let alike = |m: &Rc<Memo>| {
                let closes = m.rest.as_ref().is_some_and(|r| r.0.is_some());
                m.stand.fits(stand.get_or_init(|| self.stand()), closes, m.end)
            };
            rest.iter().rposition(|m| {
                fits.contains(&Rc::as_ptr(m)) && alike(m) && self.stands(m, code, args, stand, one, places)
            })?
        };
        let mut memo = kept[at].clone();
        if memo.carried {
            let carry = self.memo_carry.clone()?;
            let moved = self.moved_memo(&carry, &memo);
            memo = self.memos.replace(key, at, moved)?;
            self.out.call_memo_carried[1] += 1;
            self.out.call_memo_carried[2] += memo.steps;
        }
        self.memo_stats[MemoStat::Hits as usize] += 1;
        self.memos.use_variant(key, at);
        Some((memo, places.take()))
    }

    /// Which of the tokens at `spans` are the user's, and which the file's call wrote: what TeX read each as and the
    /// name it is part of are noted at those alone. 0 where none is either.
    fn sides(&self, spans: impl IntoIterator<Item = Span>) -> u64 {
        let mut side = Side::default();
        spans.into_iter().for_each(|s| self.side(&mut side, s));
        side.out
    }

    /// [`Self::sides`] of the tokens `b` holds ([`carries_where`]), listed nowhere.
    fn sides_of(&self, b: &Binding) -> u64 {
        let mut side = Side::default();
        carries_where(b, &mut |s| {
            self.side(&mut side, s);
            false
        });
        side.out
    }

    /// [`Self::sides_of`] of a kept read: 0 where no file its tokens stand in is the user's or makes the call.
    fn sides_of_part(&self, part: &Part) -> u64 {
        let calling = self.file_call.map(|c| c.1.file);
        match part.files().iter().any(|&f| Some(f) == calling || self.holds_own_text(f)) {
            true => self.sides_of(part),
            false => 0,
        }
    }

    /// [`Machine::own_file`] for a shared borrow: an answer not yet kept is asked again.
    fn holds_own_text(&self, file: FileId) -> bool {
        match self.own_files.get(usize::from(file)) {
            Some(&known @ 1..) => known == 2,
            _ => self.project_file(file),
        }
    }

    /// Takes the next token's place into `side`.
    fn side(&self, side: &mut Side, s: Span) {
        use std::hash::BuildHasher;
        let i = side.at;
        side.at += 1;
        if s.line == 0 {
            return;
        }
        if side.file != s.file {
            side.file = s.file;
            side.own = self.holds_own_text(s.file);
        }
        let written = crate::analysis::machine::written_by(self.file_call, s);
        if side.own || written {
            side.out = crate::engine::tex::NameHash.hash_one((side.out, i, side.own, written)) | 1;
        }
    }

    /// Whether a call of `code` on `args` has the tokens `m`'s run had count as they did there ([`Self::sides`]).
    fn sides_stand(&self, m: &Memo, code: &crate::engine::tex::MacroDef, args: &[Vec<Token>]) -> bool {
        if m.sides.0 != self.sides(args.iter().flatten().chain(code.replacement_text.iter()).map(|t| t.span)) {
            return false;
        }
        let mut sides = m.sides.1.iter().peekable();
        (0..).zip(m.reads.iter()).all(|(i, (sym, _, was))| {
            let had = sides.next_if(|s| s.0 == i).map_or(0, |s| s.1);
            let (Some(was), Some(now)) = (was.as_deref(), self.env.peek(*sym)) else { return true };
            // One text the call did not write is not written by a later one.
            had == 0 && one_text(was, now) || had == self.sides_of(now)
        })
    }

    /// Whether a run that read `b` met something it could not know.
    fn vague(&self, sym: Sym, value: bool, b: &Binding) -> bool {
        use crate::engine::value::Value;
        let register = || self.name(sym).starts_with(['\u{2}', '\u{4}']);
        self.imprecise(b)
            || value
                && match &b.value {
                    Value::Num { num, .. } => num.lo != num.hi,
                    Value::OneOf(_) => true,
                    Value::Unknown => register(),
                    _ => false,
                }
    }

    /// Before a write: what counts then, where a recording is open ([`Self::memo_wrote`]). Its edges
    /// are not the run's: a replay's write makes its own.
    pub(crate) fn memo_write_opens(&mut self) -> Option<(Counts, usize)> {
        self.env.memo_recording().then(|| {
            self.out.graph.calls.pause(true);
            (self.memo_counts(), self.memo_said.len())
        })
    }

    /// The write `write` was made, begun at `open`. The recordings around it hold the write, not
    /// what it said: a replay makes it again, at its own call. One that did more than write to one
    /// stream is not held, and what it counted keeps the runs around it from being kept.
    pub(crate) fn memo_wrote(&mut self, open: Option<(Counts, usize)>, write: WriteText) {
        let Some((was, from)) = open else { return };
        self.out.graph.calls.pause(false);
        self.memo_said.truncate(from);
        let now = self.memo_counts();
        let mut rest = now.clone();
        WROTE.iter().for_each(|&i| rest.said[i] = was.said[i]);
        rest.side = was.side;
        if rest != was || write.stream.is_none_or(|n| n == 18) {
            return;
        }
        // Each line its own text printed was one read of it, made before `open`.
        let side = now.side - was.side + write.lines.len() as u64;
        let counted = (WROTE.map(|i| now.said[i] - was.said[i]), side);
        self.memo_did(Deed::Write(write), was.said[1]..now.said[1], counted);
    }

    /// `deed` was done here: each open recording holds it.
    pub(crate) fn memo_did(&mut self, deed: Deed, rows: std::ops::Range<usize>, counted: ([usize; 3], u64)) {
        self.memo_said.push(Again::Did(Box::new(Did {
            deed,
            raise: self.raise(),
            site: self.text_site,
            package: self.package(),
            certain: self.exact(),
            conds: self.cds.len(),
            within: self.within.last().map(|w| w.1),
            rows,
            counted,
        })));
    }

    /// What a run did since `start`.
    fn did_since(&self, start: &MemoStart) -> impl Iterator<Item = &Did> {
        self.memo_said.get(start.said..).unwrap_or_default().iter().filter_map(|s| match s {
            Again::Did(w) => Some(&**w),
            Again::Said(..) => None,
        })
    }

    /// What a run since `start` said, as a replay says it again, or `None` where one cannot. A write
    /// is a function of its [`WriteText`], its files and streams, the call it stands in, how far
    /// that file is read, and its place ([`Did`]). Its text and streams are the replay's own; the
    /// rest is as at the call's start, except the vertex, which its site keeps. The line its text
    /// printed is the replay's, so a read of it the run used otherwise keeps the run from being kept.
    fn said_again(&self, start: &MemoStart) -> Option<Vec<SaidAgain>> {
        let Some(told) = self.memo_said.get(start.said..).filter(|t| !t.is_empty()) else { return Some(Vec::new()) };
        let graph = &self.out.graph;
        let (cds, _, vertex, _) = &start.context;
        let moves = self.raise() == start.occ.0;
        let again = |s: &Again| match s {
            // A catcode one's place, where the call raised, is the replay's own, unless the run raised elsewhere too.
            Again::Said(k, key, detail, typed, at) => {
                let own = moves && *k == crate::engine::builtins::OccKind::Catcode && Some(*at) == start.occ.1;
                Some(SaidAgain::Occurrence(*k, key.clone(), detail.clone(), typed.clone(), (!own).then_some(*at)))
            }
            Again::Did(w) => {
                let (call, command, typed) = start.occ.0;
                let alike = (w.raise.0, w.raise.2) == (call, typed)
                    && (w.raise.1.is_some() || command.is_none())
                    && call.is_some()
                    && (w.site, w.package, w.certain, w.conds)
                        == (start.occ.2, start.occ.3, start.stand.certain.0, cds.len());
                let within = match w.within {
                    w if w == *vertex => None,
                    w => {
                        let v = graph.vertex(w?)?;
                        Some((v.span, v.name, v.tag)).filter(|k| graph.find(k.0, k.1, k.2) == w)
                    }
                };
                let at = w.raise.1.filter(|_| w.raise.1 != command);
                (alike && (within.is_some() || w.within == *vertex)).then(|| SaidAgain::Did(w.deed.clone(), within, at))
            }
        };
        // A name defined again tells nothing new ([`crate::analysis::observe::relate`] takes the first).
        let mut named = crate::fixed::HashSet::default();
        let new = |s: &&Again| match s {
            Again::Did(d) => !matches!(d.deed, Deed::Name(n) if !named.insert(n)),
            Again::Said(..) => true,
        };
        told.iter().filter(new).map(again).collect()
    }

    /// Does what a kept run did at the replay's call.
    fn do_again(&mut self, deed: &Deed, within: Option<(Sym, NodeId)>, site: Option<Span>, places: &Places) {
        let pushed = within.is_some();
        if let Some(within) = within {
            crate::push_shared(&mut self.within, within);
        }
        let command = self.project_site;
        let at = |s: &Span| places.get(s).copied().unwrap_or(*s);
        self.project_site = site.as_ref().map(at).or(command);
        match deed {
            Deed::Write(w) => self.write_again(w, places),
            Deed::Name(name) => crate::analysis::observe::key_name(self, *name),
            Deed::Color(text, span) => crate::analysis::observe::color_set(self, text.clone(), at(span)),
            Deed::Stack(stack, op, span) => crate::analysis::observe::color_stack(self, *stack, *op, at(span)),
        }
        self.project_site = command;
        if pushed {
            Rc::make_mut(&mut self.within).pop();
        }
    }

    fn write_again(&mut self, w: &WriteText, places: &Places) {
        let text = |t: &Rc<[Token]>| if places.is_empty() { t.clone() } else { moved_tokens(t, places) };
        let span = places.get(&w.span).copied().unwrap_or(w.span);
        let w = WriteText { text: text(&w.text), later: w.later.as_ref().map(text), span, ..w.clone() };
        // What a read of the line does, at each ([`Machine::last_item`]).
        let w = w.on_line(self.input_line().unwrap_or_default());
        if !w.lines.is_empty() {
            self.leak_call_summaries();
            self.side_effects += w.lines.len() as u64;
        }
        self.written(w);
    }

    /// Whether every occurrence a run since `start` made is a write's or a catcode one, made where its call
    /// stood: a replay makes it again where it stands ([`Memo::said`]). Any other is made by a
    /// command that does more than a replay makes ([`Self::occurrence`]'s callers). Its vertex
    /// lies within the replay's call: the calls the run made inside it, a replay does not make.
    fn occurrences_move(&self, start: &MemoStart) -> bool {
        let ((call, expanded, _), raised, site, package) = start.occ;
        let section = &self.section;
        let writes: Vec<_> = self.did_since(start).map(|w| &w.rows).filter(|r| !r.is_empty()).collect();
        let own = |i: usize| writes.iter().any(|w| w.contains(&i));
        self.raise() == start.occ.0
            && self.out.facts.occurrences.iter_from(start.counts.said[1]).enumerate().all(|(i, o)| {
                own(start.counts.said[1] + i)
                    || o.kind == crate::engine::builtins::OccKind::Catcode
                        && Some(o.span) == raised
                        && (o.call, o.package, &o.section, o.certain) == (call, package, section, start.stand.certain.0)
                        && o.expanded == expanded.filter(|e| *e != o.span)
                        && o.site == site
            })
    }

    fn raise(&self) -> Raise {
        (self.file_call, self.project_site, self.typed_at)
    }

    /// Runs `command` as one step of its own for the records around it ([`ListOp`]).
    pub(crate) fn list_op(&mut self, command: ListCommand) {
        let run = |m: &mut Self| match command {
            Some((p, by, span)) => m.obey(p, by, span),
            None => m.word_ended(),
        };
        if !self.env.memo_recording() {
            return run(self);
        }
        let around = |m: &Self| Around {
            stand: m.stand_but_list(),
            counts: m.memo_counts(),
            looks: [m.natural.looks(), m.natural.ends()],
            logs: m.env.memo_at(),
        };
        let input = |m: &Self| (m.input.len(), m.input.last().map(frame_mark), m.env.group_level());
        let (from, before, read, quiet) = (self.memo_ops.len(), around(self), input(self), self.adds_no_tokens());
        run(self);
        // The word it ended itself is part of it.
        self.memo_ops.truncate(from);
        let after = around(self);
        let (mut was, now) = (before.counts.clone(), &after.counts);
        (was.said[7], was.side) = (now.said[7], now.side);
        let plain = quiet && was == *now && input(self) == read && self.exact();
        self.memo_ops.push(ListOp { command, around: [before, after], raise: self.raise(), level: read.2, plain });
    }

    /// Whether the paragraph being set brings no `\vadjust` breaks, which its end gives back as tokens.
    fn adds_no_tokens(&self) -> bool {
        self.natural.peek().is_none_or(|n| n.forced.is_empty())
    }

    /// How a run since `start` used the list: `want` is where a run that left all as it was stands.
    /// `None` where it changed more than its [`ListOp`]s did. The commands run after the run's
    /// writes, so none may read or write what the run wrote, nor may the run read what they wrote.
    /// A look at the list's end after one ended the paragraph is a look at all of the list.
    fn list_ops(&self, start: &MemoStart, mut counts: Counts, now: Stand, want: Stand) -> Option<OnList> {
        let looks = [self.natural.looks(), self.natural.ends()];
        let from = [start.looks.get(), start.ends];
        if counts == start.counts && now == want {
            return Some(OnList { looked: looks[0] != from[0], end: looks[1] != from[1], ..OnList::default() });
        }
        let ops = self.memo_ops.get(start.ops..).filter(|o| !o.is_empty())?;
        let mut found = OnList::default();
        let (mut at, mut seen, mut own) = (&start.stand, from, start.mark.at());
        let (mut ended, mut run_reads, mut run_writes, mut shown) = (false, Vec::new(), Vec::new(), 0);
        for op in ops {
            let [before, after] = &op.around;
            // A look between two of them may have changed the list: no command did that.
            let alone = seen[0] == before.looks[0] && at.on_list(&before.stand);
            if !op.plain || op.level != start.context.1 || op.raise != start.occ.0 || !alone {
                return None;
            }
            found.looked |= ended && seen[1] != before.looks[1];
            found.end |= seen[1] != before.looks[1];
            // What the run saw of the list hangs on what the commands before that look read.
            shown = if seen != before.looks { found.reads.len() } else { shown };
            ended |= !matches!(op.command, None | Some((crate::engine::builtins::Primitive::Typeset(_), ..)));
            let [reads, writes] = self.env.memo_between([own, before.logs])?;
            run_reads.extend(reads);
            run_writes.extend(writes);
            let [reads, writes] = self.env.memo_between([before.logs, after.logs])?;
            found.reads.extend(reads);
            found.writes.extend(writes);
            // Wrapping: a paragraph's end may take a mark away.
            let less = |now: u64, after: u64, before: u64| now.wrapping_sub(after.wrapping_sub(before));
            counts.said[7] =
                less(counts.said[7] as u64, after.counts.said[7] as u64, before.counts.said[7] as u64) as usize;
            counts.side = less(counts.side, after.counts.side, before.counts.side);
            (at, seen, own) = (&after.stand, after.looks, after.logs);
            found.ops.push(op.command);
        }
        if seen[0] != looks[0] {
            return None;
        }
        found.looked |= (ended || ops.len() > crate::engine::mode::TAIL) && seen[1] != looks[1];
        found.end |= seen[1] != looks[1];
        shown = if seen != looks { found.reads.len() } else { shown };
        let mut shown: Vec<u32> = found.reads[..shown].to_vec();
        shown.sort_unstable();
        let [reads, writes] = self.env.memo_between([own, self.env.memo_at()])?;
        run_reads.extend(reads);
        run_writes.extend(writes);
        for v in [&mut run_reads, &mut run_writes, &mut found.reads, &mut found.writes] {
            v.sort_unstable();
            v.dedup();
        }
        let apart = |a: &[u32], b: &[u32]| a.iter().all(|s| b.binary_search(s).is_err());
        let rest = Stand {
            mode: now.mode,
            page: now.page,
            natural: now.natural.clone(),
            word: now.word,
            tail: now.tail,
            ..want
        };
        let alone = counts == start.counts
            && at.on_list(&now)
            && now == rest
            && apart(&found.reads, &run_writes)
            && apart(&found.writes, &run_writes)
            && apart(&found.writes, &run_reads);
        // A name the run read too, or what it saw hangs on, stays one of its reads.
        found.reads.retain(|s| run_reads.binary_search(s).is_err() && shown.binary_search(s).is_err());
        alone.then_some(found)
    }

    /// The effect a run of `rec` keeps: its assignments, what it read, and the state it stood in.
    /// A run that read what it could not know keeps nothing.
    fn memo_effect(&mut self, rec: &CallRec, start: &MemoStart, steps: u64, rest: Option<Rest>) -> Option<Memo> {
        let mut now = self.memo_counts();
        for w in self.did_since(start) {
            WROTE.iter().zip(w.counted.0).for_each(|(&i, n)| now.said[i] -= n);
            now.side -= w.counted.1;
        }
        if now.said[1] != start.counts.said[1] && self.occurrences_move(start) {
            now.said[1] = start.counts.said[1];
        }
        let counts = now;
        let said = self.said_again(start)?;
        // Where the caller's group is now: the run may have left groups open in it.
        let closed = matches!(rest, Some((Some(_), ..)));
        let depth = if closed { self.env.depth() } else { rec.depth };
        // Closing the caller's group put back its categories and `\\aftergroup` list, as a replay's close does.
        let now = Stand { after: self.env.after_len_at(depth), ..self.stand() };
        let want = match rest {
            Some((Some(_), ..)) => Stand { catcodes: now.catcodes.clone(), after: now.after, ..start.stand.clone() },
            // A group's `\aftergroup` list only grows, and only its end reads it.
            _ => Stand { after: now.after.max(start.stand.after), ..start.stand.clone() },
        };
        let after = if closed { Vec::new() } else { self.env.after_from(depth, start.stand.after).to_vec() };
        let opens = self.env.opened_since(depth)?;
        // A replay opens groups, not the environments they are: only a close it does itself ends one.
        if self.nest() != start.nest && !(closed && opens.groups.is_empty()) {
            return None;
        }
        let list = self.list_ops(start, counts, now, want)?;
        // A replay would do the commands inside the groups it opens, and its other deeds before them.
        let deeds = said.iter().any(|s| matches!(s, SaidAgain::Did(..)));
        if !list.ops.is_empty() && (deeds || !opens.groups.is_empty()) {
            return None;
        }
        // A replay gives them to the group it stands in, before it opens any.
        if !after.is_empty() && !opens.groups.is_empty() {
            return None;
        }
        let colors = self.color_uses_moved(start)?;
        let sites = self.sites_again(rec, start)?;
        if !self.env.logged_since(start.assignments) || self.facts_mine(start) {
            return None;
        }
        let (mut reads, mut kinds, logged, pre, [globals, locals]) = self.env.memo_since(start.mark)?;
        // What its list commands wrote they write again, and what they read they read again.
        reads.retain(|r| list.reads.binary_search(&r.0).is_err());
        kinds.retain(|r| list.reads.binary_search(r).is_err());
        // What it assigned outside the groups it left open, then in each.
        let mut writes = vec![Vec::new(); opens.groups.len() + 1];
        for sym in self.env.recent_since(rec.assigned) {
            if list.writes.binary_search(&sym.0).is_ok() {
                continue;
            }
            // Saved by a group it left open: each group's value stands in the save stack, with the
            // level and time it was set at (tex.web § 276), down to the first from before the run.
            if let Some(saved) = opens.saved.get(&sym.0) {
                let now = (self.env.peek(sym.0).cloned(), self.env.level_of(sym.0), self.env.stamp_of(sym));
                let (global, local) = (globals.binary_search(&sym.0).is_ok(), locals.binary_search(&sym.0).is_ok());
                for (b, level, stamp) in std::iter::once(now).chain(saved.iter().rev().cloned()) {
                    if stamp <= start.assignments {
                        break;
                    }
                    let within = (level as usize).saturating_sub(rec.depth);
                    // Both ways outside the groups: which came last there is not looked up.
                    if within == 0 && global && local && (level > 0 || rec.depth == 0) {
                        return None;
                    }
                    writes[within].push((sym, b?, level == 0 && global));
                    if within == 0 {
                        break;
                    }
                }
                continue;
            }
            // Unbound again, or written both globally and locally: no one
            // assignment says that at another group level.
            let now = self.env.peek(sym.0).cloned()?;
            let (global, local) = (globals.binary_search(&sym.0).is_ok(), locals.binary_search(&sym.0).is_ok());
            // Written both ways, the global write last: it holds at every level (tex.web
            // § 283), whatever the local one saved. A local one after it saved the global
            // value: both replay, in that order.
            let last_global = self.env.level_of(sym.0) == 0;
            // Outside every group both are made at that level: which came last, and what a replay
            // in a group leaves after it, is not told.
            if global && local && rec.depth == 0 {
                return None;
            }
            if global && local && !last_global {
                let (saved, _) = self.env.saved_global(sym.0).filter(|_| opens.groups.is_empty())?;
                writes[0].push((sym, saved, true));
            } else if !global && !local {
                return None;
            }
            writes[0].push((sym, now, global && (last_global || !local)));
        }
        let mut from = writes[0].len();
        let opened: Vec<_> = (opens.groups.iter().zip(&writes[1..]))
            .map(|(&(kind, at), w)| {
                from += w.len();
                ((from - w.len()) as u32, kind, at)
            })
            .collect();
        let mut writes = writes.concat();
        // A call read from a file is its own reader, which the token after it has left.
        let mine = [self.out.graph.reader, start.context.2];
        let kept = |defs: &mut Defs| {
            defs.iter_mut().for_each(|d| *d = d.kept(mine));
            defs.dedup();
        };
        writes.iter_mut().for_each(|w| kept(&mut w.1.defs));
        // Whether a written heading is one hangs on its level's mark being defined
        // ([`crate::analysis::observe`]): asked where the replay stands, before its assignments.
        let levels = |line: &WriteText, level: &str| self.text_of(&line.text).contains(level);
        let marks = |w: &(Sym, Binding, bool)| self.name(w.0).strip_suffix("mark").filter(|l| !l.is_empty());
        if said.iter().any(|s| match s {
            SaidAgain::Did(Deed::Write(w), ..) => writes.iter().filter_map(marks).any(|l| levels(w, l)),
            SaidAgain::Occurrence(..) | SaidAgain::Did(..) => false,
        }) {
            return None;
        }
        let own = |sym: u32| pre.binary_search_by_key(&sym, |p| p.0).ok();
        let held = |sym: u32| own(sym).map_or_else(|| self.env.peek(sym), |i| pre[i].1.as_ref());
        // An unknown value stands for several: the run holds for each (it met no choice, see
        // `Counts`), so its writes do. An unknown it named itself is that run's own value, which a
        // replay must not give another call.
        if self.mints != start.mints
            && reads.iter().any(|&(sym, value)| held(sym).is_some_and(|b| self.vague(Sym(sym), value, b)))
        {
            return None;
        }
        // What a replay compares ([`crate::engine::env::same_part`]): not where it was defined.
        let part = |b: &Binding| Binding {
            defs: Default::default(),
            meaning: b.meaning.clone(),
            value: b.value.clone(),
            may: b.may.clone(),
            ..*b
        };
        // A name read for its kind and written since: what it held before had that kind.
        let kind = crate::engine::env::kind_of;
        let kinds = kinds.into_iter().map(|sym| Some((sym, kind(held(sym))?))).collect::<Option<Vec<_>>>()?;
        // One copy per name and assignment, shared by every kept effect that read it so.
        let reads: Vec<_> = reads
            .into_iter()
            .map(|(sym, value)| {
                let (own, now) = (own(sym), self.env.peek(sym));
                let b = own.map_or(now, |i| pre[i].1.as_ref());
                (sym, value, b.map(|b| part_of(&self.env, sym, b, own.is_none(), &part)))
            })
            .collect();
        let sides = (self.sides(rec.args.iter().flatten().chain(rec.code.replacement_text.iter()).map(|t| t.span)), {
            let read = (0..).zip(&reads).filter_map(|(i, r)| Some((i, r.2.as_ref()?)));
            read.map(|(i, part)| (i, self.sides_of_part(part))).filter(|r| r.1 != 0).collect()
        });
        // The user's tokens it wrote: a replay writes them where they stand there ([`Memo::places`]),
        // so each came from an argument, its own text, which its key names ([`memo_key`]), or
        // a read. A run that wrote one from elsewhere is not kept.
        let vars: Rc<[_]> = self.out.facts.vars.get(start.facts[2]..).unwrap_or_default().into();
        let mut carried = self.own_spans(&writes, &said, &after, rest.as_ref());
        // A group the user's text opened stands at no place a replay knows, but for its own text's.
        if opened.iter().any(|o| self.own_file(o.2.file) && !rec.code.replacement_text.iter().any(|t| t.span == o.2)) {
            return None;
        }
        // The commands it did on the list stand there too.
        carried.extend(list.ops.iter().flatten().map(|c| c.2).filter(|s| s.line > 0 && self.own_file(s.file)));
        carried.sort_unstable_by_key(|s| span_key(*s));
        carried.dedup();
        let code = || rec.code.replacement_text.iter().map(|t| t.span);
        let args = || rec.args.iter().flatten().map(|t| t.span);
        let wrote = Spots::of(carried.iter().copied());
        let given = wrote.among(args().chain(code()));
        let mut stale: Vec<Span> = carried.iter().filter(|s| !given.has(s)).copied().collect();
        let mut held = Vec::new();
        // Every read that holds one, so that the places they have are compared.
        let mut pinned = Vec::new();
        for (i, r) in reads.iter().enumerate() {
            let wrote_one = |b: &&Part| {
                wrote.lines != 0
                    && b.files().iter().any(|&f| self.holds_own_text(f))
                    && carries_where(b, &mut |s| wrote.has(&s))
            };
            let Some(b) = r.2.as_ref().filter(wrote_one) else {
                continue;
            };
            held.extend(spans_of(b));
            pinned.push(i as u32);
        }
        let held = Spots::of(held);
        stale.retain(|s| !held.has(s));
        if !stale.is_empty() {
            return None;
        }
        let pinned: Rc<[u32]> = pinned.into();
        // Its variables at its arguments move with them.
        carried.extend(Spots::of(vars.iter().map(|v| v.span)).among(args()).at);
        let uses = self.uses_since(start.uses);
        let texts = (0..).zip(uses.iter()).filter_map(|(k, &(u, _))| match u {
            Use::Definition(site) => {
                let i = *self.definition_sites.get(&site)?;
                // On paths the site holds a join: this path's own text is the one it gave.
                let runs = self.scratch.site_texts.get(&i).map(|s| &s.runs);
                let own = runs.and_then(|r| r.iter().find(|r| r.0 == self.path_id)).map(|r| r.1.clone());
                Some((k, own.unwrap_or_else(|| self.out.facts.defs[i].mac.clone())))
            }
            _ => None,
        });
        let texts = texts.collect();
        let defined = |name| self.out.calls.anew_since(name, start.turn);
        let calling = uses.iter().filter_map(|&(u, _)| match u {
            Use::Definition((_, name, ..)) => Some((name, defined(name)?, self.out.observed.callees(name))),
            _ => None,
        });
        let mut calling: Vec<Calling> = calling.collect();
        calling.sort_unstable_by_key(|c| c.0);
        calling.dedup_by_key(|c| c.0);
        let past = |at: u32| (1..=start.open).contains(&at);
        // One it defined, and called from outside its own call: which calls are a replay's is not known.
        if uses.iter().any(|&(u, _)| matches!(u, Use::Call(Some(by), .., at) if past(at) && defined(by).is_some())) {
            return None;
        }
        let uses: Rc<[(Use, u32)]> = match uses.iter().any(|(u, _)| matches!(u, Use::Call(.., 1..))) {
            true => (uses.iter())
                .map(|&(u, n)| match u {
                    Use::Call(by, name, seen, at) => (Use::Call(by, name, seen, past(at).into()), n),
                    u => (u, n),
                })
                .collect(),
            false => uses,
        };
        let reader = self.out.graph.reader;
        let calls = [start.context.2, start.outer];
        let edges = self.out.graph.calls.since(start.edges, reader, start.assignments, calls, start.made_at);
        let edges = edges?;
        let boxes = writes.iter().enumerate().filter_map(|(i, (sym, ..))| {
            let (kind, n) = super::package_cache::storage_register(self.name(*sym))?;
            (kind == crate::engine::tex::RegKind::Box).then_some((i as u32, n))
        });
        let boxes = boxes.collect();
        // What it met at a token a pinned read holds is met where that token stands.
        carried.extend(uses.iter().filter_map(|(u, _)| match *u {
            Use::Type(at, _) | Use::Slot(at, _) | Use::Expansion(at, ..) => held.has(&at).then_some(at),
            Use::Definition(..) | Use::Call(..) => None,
        }));
        let carried = Spots::of(carried);
        let fixed = carried.among(code()).at.into();
        Some(Memo {
            edges,
            met: Met::default(),
            opens: opened.into(),
            held: start.mark.began.into(),
            boxes,
            breaks: crate::analysis::observe::breaks_since(self, start.breaks),
            told: (!said.is_empty() || !after.is_empty()).then(|| Rc::new(Told { said, after })),
            texts,
            calling: calling.into(),
            home: (start.occ.3, start.nest),
            sides,
            uses,
            logged,
            args: rec.args.clone(),
            // A run that never looked at the list holds on any.
            stand: Stand {
                natural: start.stand.natural.clone().filter(|_| list.looked || list.end),
                ..start.stand.clone()
            },
            end: !list.looked,
            ops: list.ops.into(),
            names: self.name_reads.list.iter_from(start.facts[11]).map(|r| r.name).collect(),
            reads,
            more: Vec::new(),
            hits: Default::default(),
            kinds,
            writes,
            vars,
            rest,
            steps,
            approximated: self.approximated,
            minted: self.mints != start.mints,
            carried: false,
            foreign: false,
            colors,
            carried_spans: carried.at.into(),
            pinned,
            fixed,
            sites,
        })
    }

    /// A call of `code` on `args` that a kept effect stands for: makes its
    /// assignments instead of running it. `true` when it did.
    pub(crate) fn replay_memo(
        &mut self,
        code: &Rc<crate::engine::tex::MacroDef>,
        args: &[Vec<Token>],
        call: (Sym, NodeId),
    ) -> bool {
        if self.memos.map.is_empty() || !self.memo_records(code) {
            return false;
        }
        let key = memo_key(code, args, &self.out.files);
        if !self.memos.map.contains_key(&key) {
            return false;
        }
        // A kept effect compares arguments by their characters: none for ambient ones.
        if args.iter().flatten().chain(code.replacement_text.iter()).any(|t| t.span.tag().is_some()) {
            return false;
        }
        // Half the lookups that ran these arguments dry are forgotten at a probe: a state that
        // comes back shows in few calls, and one that never does costs a kept effect per lookup.
        if self.memo_dry(key) {
            self.memo_refused_at(key, self.limits.call_memo_dry / 2);
            return false;
        }
        let memo = self.native_memo(key, code, args, call.1);
        // A lookup that stands is what the records are for: the probing starts over. Counted for the
        // definition and for these arguments, the latter from their first miss on, while there is room.
        let room = self.memo_codes.len() < self.limits.call_memo_entries as usize;
        for (id, new) in [(code_id(code, &self.out.files), false), (key, memo.is_none() && room)] {
            let c = if new { Some(self.memo_codes.entry(id).or_default()) } else { self.memo_codes.get_mut(&id) };
            if let Some(c) = c {
                (c.dry, c.rounds) = if memo.is_some() { (0, 0) } else { (c.dry.saturating_add(1), c.rounds) };
            }
        }
        let Some((memo, places)) = memo else { return false };
        // Its color uses stand at the document's call: a replay with none makes the call.
        if !memo.colors.is_empty() && self.call_site(Span::default()) == Span::default() {
            return false;
        }
        // The run began with its caller's lists that were read out gone, and their calls ended.
        self.end_used_up_lists();
        let steps = memo.stood(&self.env);
        // Records around this call read what its run read.
        let kinds: Vec<u32> = memo.kinds.iter().map(|k| k.0).collect();
        let reads = memo.reads.iter().map(|(sym, value, _)| (*sym, *value));
        self.env.replay_reads(reads, &kinds, &memo.logged);
        let mut moved = Moved::of(&memo.args, args);
        moved.read(&places);
        self.charge_to(call.1);
        for said in memo.said() {
            match said {
                SaidAgain::Occurrence(kind, key, detail, typed, at) => {
                    let at = at.unwrap_or_else(|| self.raised_at(Span::default()));
                    self.occurrence_written(*kind, key.clone(), detail.clone(), at, Box::default(), typed.clone());
                }
                SaidAgain::Did(deed, within, site) => {
                    // Found by `stands`.
                    let inner = |k: &VertexKey| self.out.graph.find(moved.at(k.0), k.1, k.2).map(|id| (k.1, id));
                    let within = within.as_ref().map_or(Some(call), inner);
                    self.do_again(deed, within, *site, &places);
                }
            }
        }
        self.remake_sites(&memo.sites, &|at| moved.at(at), call);
        // Its uses at its arguments' tokens and in its environments are the replay's: so the records around it meet them.
        let home = self.home();
        let uses: Rc<[(Use, u32)]> = match moved.lines {
            0 if home == memo.home && !memo.uses.iter().any(|(u, _)| matches!(u, Use::Call(.., 1))) => {
                memo.uses.clone()
            }
            _ => (memo.uses.iter())
                .map(|&(u, n)| {
                    let here = match u {
                        Use::Expansion(at, name, mode) => Use::Expansion(moved.at(at), name, mode),
                        Use::Type(at, ty) => Use::Type(moved.at(at), ty),
                        Use::Slot(at, p) => Use::Slot(moved.at(at), p),
                        Use::Call(_, name, seen, 1) => self.callee(name, seen),
                        // Found by `stands`.
                        u => u.under(memo.home, home, |at| moved.at(at)).unwrap_or(u),
                    };
                    (here, n)
                })
                .collect(),
        };
        for (i, &(key, n)) in uses.iter().enumerate() {
            let (at, name, mode) = match key {
                Use::Expansion(at, name, mode) => (at, name, mode),
                Use::Type(at, ty) => {
                    // [`Self::note_uses`] counts it below too. Noting it here as well would double the count.
                    crate::analysis::observe::typed(self, at, ty);
                    continue;
                }
                // The slot is the run's prefix at its token, moved with the argument. Inserted as the
                // run does: first prefix kept, within the user's files.
                Use::Slot(at, prefix) => {
                    if self.own_file(at.file) && self.out.facts.slots.len() < self.cfg.limits.facts {
                        let prefix = self.out.interner.name(prefix).to_string();
                        self.out.facts.slots.entry(at).or_insert(prefix);
                    }
                    continue;
                }
                Use::Call(by, name, seen, _) => {
                    if let Some(by) = by {
                        self.out.calls.add(by, name);
                        if seen {
                            self.out.observed.add(by, name);
                        }
                    }
                    continue;
                }
                Use::Definition(..) => continue,
            };
            let Some(fact) = self.met_fact(&memo, i, at, name) else { continue };
            self.out.facts.expansions[fact].again(n, mode, &self.cds);
        }
        for (name, calls, seen) in memo.calling.iter() {
            self.out.calls.define(*name, calls.iter().copied());
            self.out.observed.clear(*name);
            seen.iter().for_each(|&s| self.out.observed.add(*name, s));
            self.out.graph.callees_forgotten();
        }
        self.note_uses(&uses);
        let place = self.file_call.map_or(Span::default(), |c| c.1);
        let env = &self.env;
        let at = |at| moved.at(at);
        let was = if moved.lines == 0 { &[][..] } else { &moved.was[..] };
        let outer = self.within.last().map_or(call.1, |w| w.1);
        let arrived = crate::analysis::graph::charges::Arrived { outer, place, was, at: &at };
        let defs = |name: Sym| (env.peek(name.0).map_or(&[][..], |b| &b.defs[..]), env.stamp_of(name));
        self.out.graph.charge_again(&memo.edges, call.1, &self.cds, arrived, defs);
        for &name in memo.names.iter() {
            crate::analysis::observe::read_sym(self, name);
        }
        // Each group it left open opens in front of the assignments made in it.
        // What its names have now, where the run left it.
        let held = memo.writes.iter().filter(|w| w.1.defs.contains(&Made::HELD));
        let held: Vec<(Sym, Defs)> = held.map(|w| (w.0, self.env.link_defs(w.0))).collect();
        let mut opens = memo.opens.iter().peekable();
        let mut boxes = memo.boxes.iter().peekable();
        for i in 0..=memo.writes.len() {
            while let Some(&(_, kind, at)) = opens.next_if(|o| o.0 as usize == i) {
                let site = self.stood_at(at);
                self.env.push_group_at(kind, at, site);
            }
            let Some((sym, b, global)) = memo.writes.get(i) else { break };
            let mut b = moved_binding(b, &places).unwrap_or_else(|| b.clone());
            let mut there = |d: Made| self.out.graph.def_there(&memo.edges, d, call.1, &self.cds, arrived);
            match b.defs.contains(&Made::HELD) {
                true => {
                    let own: Defs = b.defs.iter().copied().filter(|d| *d != Made::HELD).map(there).collect();
                    let had = held.iter().find(|h| h.0 == *sym).map(|h| h.1.clone()).unwrap_or_default();
                    b.defs = own.into_iter().fold(had, |defs, made| self.defs_with(defs, made));
                }
                false => b.defs.iter_mut().for_each(|d| *d = there(*d)),
            }
            self.env.set(*sym, b, *global);
            if let Some(&(_, n)) = boxes.next_if(|b| b.0 as usize == i) {
                self.set_box_chars(Some(n), Vec::new(), *global);
            }
        }
        crate::analysis::observe::break_again(self, memo.breaks);
        // After the writes: a color the run defined before it used it is defined here too.
        for (name, role) in memo.colors.iter() {
            crate::analysis::observe::color_use_named(self, name, *role, Span::default());
        }
        for &(k, ref mac) in memo.texts.iter() {
            if let Use::Definition(site) = uses[k as usize].0
                && let Some(&at) = self.definition_sites.get(&site)
            {
                let certain = self.def_certain(mac.as_deref());
                let mac = mac.as_ref().map(|mac| moved_text(mac, &places));
                self.site_rerun(at, self.out.facts.defs[at].span, certain, mac);
            }
        }
        for &op in memo.ops.iter() {
            match op {
                Some((p, by, span)) => self.execute(p, by, places.get(&span).copied().unwrap_or(span)),
                None => self.end_word(),
            }
        }
        let room = self.cfg.limits.facts.saturating_sub(self.out.facts.vars.len());
        let var = |v: &crate::analysis::facts::VarUse| crate::analysis::facts::VarUse {
            span: places.get(&v.span).copied().unwrap_or(v.span),
            ..v.clone()
        };
        self.out.facts.vars.extend(memo.vars.iter().take(room).map(var));
        for t in memo.after() {
            self.env.save_after(Token { span: places.get(&t.span).copied().unwrap_or(t.span), ..*t });
        }
        // All the run did stands before its group closes: a recorded run around this one that ends at that close
        // keeps what this one added ([`Self::note_group_closed`]). So its rest too, as it was left to read there.
        self.approximated |= memo.approximated;
        self.mints += u64::from(memo.minted);
        self.out.call_memo[1] += 1;
        self.out.call_memo[2] += steps;
        if let Some((token, rest, left)) = &memo.rest {
            let rest = if places.is_empty() { rest.clone() } else { moved_tokens(rest, &places) };
            self.push_left(rest, left, &places, call.1);
            if let Some(token) = token {
                self.close_group(crate::engine::env::GroupKind::SemiSimple, *token);
            }
        }
        // Only a write moves it (a close above did so already). Asked always, it would read the records around.
        let end_line = self.intern_static("endlinechar");
        if memo.writes.iter().any(|w| w.0 == end_line) {
            self.sync_end_line();
        }
        true
    }

    /// The tokens a run ended early left, read as in the run while the calls it left open are ([`LeftOpen`]).
    /// `own` is the replayed call's vertex.
    fn push_left(&mut self, rest: Rc<[Token]>, left: &[LeftOpen], places: &Places, own: NodeId) {
        if left.is_empty() || self.held_tokens + rest.len() > self.cfg.limits.held_tokens {
            return self.push_tokens(rest);
        }
        let part = |from: u32, to: usize| {
            if (from, to) == (0, rest.len()) { rest.clone() } else { rest[from as usize..to].into() }
        };
        let mut end = left.last().map_or(0, |c| c.0);
        self.push_tokens(part(end, rest.len()));
        for (i, (read, sym, key)) in left.iter().enumerate().rev() {
            // Found by `stands`.
            let node = key.as_ref().map_or(Some(own), |k| self.left_open(k, places)).unwrap_or(own);
            self.open_call(*sym, node);
            let from = i.checked_sub(1).map_or(0, |i| left[i].0);
            let (toks, held) = (part(from, end as usize), (read - from) as usize);
            let at = (self.conds.len(), self.env.group_id(), self.env.assignments);
            self.held_tokens += held;
            self.push_frame(super::Frame::Tokens { toks, pos: 0, expanding: Some(*sym), held, upper: false, at });
            end = from;
        }
    }

    /// The vertex a replay has for a call its run left open.
    fn left_open(&self, k: &VertexKey, places: &Places) -> Option<NodeId> {
        self.out.graph.find(places.get(&k.0).copied().unwrap_or(k.0), k.1, k.2)
    }

    /// A recorded run read the token at `span` as `ty` ([`Use::Type`]).
    pub(crate) fn memo_type(&mut self, span: Span, ty: crate::analysis::roles::Ty) {
        self.note_use(Use::Type(span, ty), 1);
    }

    /// A recorded run formed a name from the user's text at `span` after `prefix` ([`Use::Slot`]).
    pub(crate) fn memo_slot(&mut self, span: Span, prefix: &str) {
        if self.env.memo_recording() {
            let prefix = self.intern(prefix);
            self.note_use(Use::Slot(span, prefix), 1);
        }
    }

    /// The innermost open call calls `name` ([`Use::Call`]).
    pub(super) fn note_callee(&mut self, name: Sym) {
        if self.env.memo_recording() && !self.unrecorded {
            let seen = self.within.last().is_some_and(|w| self.out.observed.links(w.0, name));
            self.note_use(self.callee(name, seen), 1);
        }
    }

    /// The log's entry of [`Machine::note_callee`].
    fn callee(&self, name: Sym, seen: bool) -> Use {
        let (by, open) = (self.within.last().map(|w| w.0), self.within.len() as u32);
        let own = self.call_recs.iter().rev().find_map(|r| r.memo.as_ref()).is_none_or(|m| open >= m.open);
        Use::Call(by, name, seen, if own { 0 } else { open + 1 })
    }

    /// A recorded run met `u` `n` times: adds to an entry of `u` that every open recording
    /// holds and no part ([`Self::uses_since`]), so a loop's log grows by its distinct sites.
    /// [`counted`] reads that alike: same sums, same first entries.
    pub(crate) fn note_use(&mut self, u: Use, n: u32) {
        if !self.env.memo_recording() {
            return;
        }
        let count = &mut self.memo_uses_count;
        if count.1 != Some(u) && !matches!(u, Use::Call(..)) {
            *count = (count.0 + 1, Some(u));
        }
        let (base, slot) = (self.memo_uses_base, &mut self.memo_use_recent[u.slot()]);
        if *slot >= self.memo_uses_open.max(base)
            && let Some(e) = self.memo_uses.get_mut(*slot - base)
            && e.0 == u
        {
            e.1 = e.1.saturating_add(n);
            return;
        }
        *slot = base + self.memo_uses.len();
        self.memo_uses.push((u, n));
    }

    /// A replay met `uses` (counted once each): one part of the log, not an entry per use.
    /// It takes one place of the log, which no recording begun after it covers, and counts
    /// toward `limits.call_memo_uses` as [`Self::note_use`] counts them one by one.
    fn note_uses(&mut self, uses: &Rc<[(Use, u32)]>) {
        let (Some(first), Some(last)) = (uses.first(), uses.last()) else { return };
        if !self.env.memo_recording() {
            return;
        }
        let count = &mut self.memo_uses_count;
        *count = (count.0 + uses.len() - usize::from(count.1 == Some(first.0)), Some(last.0));
        let at = self.memo_uses_base + self.memo_uses.len();
        // The place holder: the part stands in its place, so no reader takes it.
        self.memo_uses.push((first.0, 0));
        self.memo_use_parts.insert(at, (at + 1, uses.clone()));
    }

    /// The uses since `from` once each ([`counted`]), kept as a part of the log: a recording
    /// around this one counts it, not its entries again. The log's entries stay as they are.
    fn uses_since(&mut self, from: usize) -> Rc<[(Use, u32)]> {
        let (base, end) = (self.memo_uses_base, self.memo_uses_base + self.memo_uses.len());
        let from = from.max(base);
        let mut pieces: Vec<&[(Use, u32)]> = Vec::new();
        let mut at = from;
        for (&start, (stop, uses)) in self.memo_use_parts.range(from..) {
            if start < at || *stop > end {
                continue;
            }
            pieces.extend([&self.memo_uses[at - base..start - base], &uses[..]]);
            at = *stop;
        }
        pieces.push(&self.memo_uses[at - base..]);
        let uses = counted(&pieces);
        drop(self.memo_use_parts.split_off(&from));
        self.memo_use_parts.insert(from, (end, uses.clone()));
        // A part's entries take no more uses.
        self.memo_uses_open = self.memo_uses_open.max(end);
        uses
    }

    /// The fact of the `i`th use of `m`, the expansion site `name` at `at`, where it has one.
    fn met_fact(&self, m: &Memo, i: usize, at: Span, name: Sym) -> Option<usize> {
        let met = &m.met.0.get_or_init(|| vec![std::cell::Cell::new(u32::MAX); m.uses.len()].into())[i];
        let known = met.get() as usize;
        if self.out.facts.expansions.get(known).is_some_and(|e| (e.span, e.name) == (at, name)) {
            return Some(known);
        }
        let fact = self.expansion_sites.get(&(at, name))?.fact();
        met.set(fact as u32);
        Some(fact)
    }

    /// Whether `m` stands for a call on `args` in `stand`; if so, `places` is [`Memo::places`].
    fn stands(
        &self,
        m: &Memo,
        code: &crate::engine::tex::MacroDef,
        args: &[Vec<Token>],
        stand: &std::cell::OnceCell<Stand>,
        one: [bool; 2],
        places: &std::cell::RefCell<Places>,
    ) -> bool {
        let env = &self.env;
        let closes = m.rest.as_ref().is_some_and(|r| r.0.is_some());
        let same = |a: &Token, b: &Token| a.tok == b.tok;
        let holds: [&dyn Fn() -> bool; 8] = [
            &|| {
                m.edges.fits(one)
                    && m.args.len() == args.len()
                    && m.args
                        .iter()
                        .zip(args)
                        .all(|(x, y)| x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b)))
            },
            &|| {
                let changed = env.changed_since(m.held.get());
                let held = m.reads.iter().enumerate().all(|(i, (sym, value, b))| {
                    let alike = || {
                        let now = env.peek(*sym);
                        Part::read_alike(now, b.as_ref(), *value)
                            || m.more
                                .iter()
                                .any(|(j, b, _)| *j as usize == i && Part::read_alike(now, b.as_ref(), *value))
                    };
                    crate::invariant!(changed(*sym) || alike(), "a name said unchanged holds another value");
                    !changed(*sym) || alike()
                }) && m.kinds.iter().all(|(sym, kind)| !changed(*sym) || env.kind(*sym) == Some(*kind));
                if held {
                    m.held.set(env.moment());
                }
                held
            },
            // Comparing the list looks at it, so the caller's run hangs on it too. Last of the cheap checks.
            &|| {
                let stand = stand.get_or_init(|| self.stand());
                match m.stand.natural.is_some() {
                    true if m.end => _ = self.natural.end(),
                    true => self.natural.touch(),
                    false => {}
                }
                m.stand.fits(stand, closes, m.end) && (m.ops.is_empty() || self.exact() && self.adds_no_tokens())
            },
            &|| self.sides_stand(m, code, args),
            &|| m.places(env, args, code).map(|p| places.replace(p)).is_some(),
            &|| !closes || env.group_kind() == Some(crate::engine::env::GroupKind::SemiSimple) && env.nest().is_none(),
            &|| {
                let (mut moved, home) = (Moved::of(&m.args, args), self.home());
                moved.read(&places.borrow());
                m.sites.iter().all(|s| self.site_ready(s))
                    && m.rest.iter().flat_map(|r| r.2.iter()).filter_map(|c| c.2.as_ref()).all(|k| {
                        self.left_open(k, &places.borrow()).is_some()
                            || m.sites.iter().any(|s| (s.at, s.name, s.tag) == *k)
                    })
                    && m.uses.iter().enumerate().all(|(i, (u, _))| match *u {
                        Use::Expansion(at, name, ..) => {
                            self.met_fact(m, i, moved.at(at), name).is_some()
                                || m.sites.iter().any(|s| (s.at, s.name) == (at, name))
                        }
                        Use::Definition(_) => match u.under(m.home, home, |at| moved.at(at)) {
                            Some(Use::Definition(site)) => self.definition_sites.get(&site).is_some(),
                            _ => false,
                        },
                        Use::Type(..) | Use::Slot(..) | Use::Call(..) => true,
                    })
            },
            &|| {
                m.said().iter().all(|s| match s {
                    SaidAgain::Occurrence(k, key, .., Some(at)) => self.said_before(*k, key, *at).is_some(),
                    SaidAgain::Occurrence(.., None) => self.raised(Span::default()).is_some(),
                    SaidAgain::Did(_, None, _) => self.file_call.is_some(),
                    SaidAgain::Did(_, Some(k), _) => {
                        let mut moved = Moved::of(&m.args, args);
                        moved.read(&places.borrow());
                        let at = moved.at(k.0);
                        self.file_call.is_some() && self.out.graph.find(at, k.1, k.2).is_some()
                    }
                })
            },
        ];
        holds.iter().all(|h| h())
    }

    /// Hands this run's kept effects and once-met calls to the build's rerun. A run that took the
    /// run before's hands those on as they are, so reruns that meet the same state decide alike.
    pub(crate) fn export_memos(&self) -> Rc<MemoCarry> {
        if let Some(carry) = &self.memo_carry {
            return carry.clone();
        }
        Rc::new(MemoCarry {
            memos: self.memos.map.clone(),
            seen: self.memo_seen.clone(),
            paths: self.out.files.iter().map(|f| Rc::from(f.path.as_str())).collect(),
            vertices: (*self.out.graph.vertices).clone(),
        })
    }

    /// Takes the kept effects of the run before, which numbered names and lists as this run:
    /// kept as this run's own, each made this run's where it first stands ([`Self::moved_memo`]).
    pub(crate) fn import_memos(&mut self, carry: Rc<MemoCarry>) {
        self.memo_seen.extend(carry.seen.iter().copied());
        for (&key, kept) in carry.memos.iter() {
            for m in kept {
                self.hold_memo(key, Memo { carried: true, foreign: true, ..(**m).clone() });
                self.out.call_memo_carried[0] += 1;
            }
        }
        self.memo_carry = Some(carry);
    }

    /// The number this run gives file `f` of the run before: the one of its path. `None` for
    /// a file this run has not read (yet).
    fn file_here(&self, carry: &MemoCarry, f: FileId) -> Option<FileId> {
        let path = carry.paths.get(usize::from(f))?;
        self.file_index(path).map(|i| i as FileId)
    }

    /// `m`, kept by the run before, with every place in this run's file numbers: a file is
    /// its path, so the effect means here what it meant there. Names and lists are numbered
    /// alike already ([`super::Checkpoints::analyze`]). `None` where it names a file this run
    /// has not read: a call there runs.
    fn translated(&self, carry: &MemoCarry, m: &Memo) -> Option<Memo> {
        use crate::engine::tex::codec::{self, Mode};
        let mode = Mode::Encode {
            syms: Default::default(),
            sym_order: Vec::new(),
            files: Default::default(),
            file_order: Vec::new(),
        };
        let (bytes, mode) = codec::with(mode, || crate::fixed::shared::with(|| postcard::to_allocvec(m)));
        let Mode::Encode { sym_order, file_order, .. } = mode else { return None };
        let files: Vec<_> = file_order.iter().map(|&f| self.file_here(carry, f)).collect::<Option<_>>()?;
        let mut here = match files.iter().zip(&file_order).all(|(a, b)| a == b) {
            true => m.clone(),
            false => {
                let syms = sym_order.into_iter().map(crate::engine::tex::Sym).collect();
                let mode = Mode::Decode { syms, files, moved: Default::default() };
                let bytes = bytes.ok()?;
                codec::with(mode, || crate::fixed::shared::with(|| postcard::from_bytes::<Memo>(&bytes))).0.ok()?
            }
        };
        here.foreign = false;
        Some(here)
    }

    /// `m`, its places this run's ([`Self::translated`]), with each definition site it holds
    /// moved into this run's graph. `None` where one is not.
    fn moved_memo(&mut self, carry: &MemoCarry, m: &Memo) -> Option<Memo> {
        let mut moved = crate::fixed::HashMap::default();
        let mut writes = m.writes.clone();
        for (_, b, _) in &mut writes {
            for def in b.defs.iter_mut() {
                *def = def.moved(|v| self.vertex_here(carry, v, &mut moved))?;
            }
        }
        let edges = m.edges.moved(|v| self.vertex_here(carry, v, &mut moved))?;
        Some(Memo { writes, edges, carried: false, ..m.clone() })
    }

    /// Vertex `old` of the run before in this run's graph: found at its site (its file by
    /// path), else made with its row moved alike. `None` where its file is not read here.
    fn vertex_here(
        &mut self,
        carry: &MemoCarry,
        old: NodeId,
        moved: &mut crate::fixed::HashMap<NodeId, NodeId>,
    ) -> Option<NodeId> {
        if let Some(&id) = moved.get(&old) {
            return Some(id);
        }
        let v = carry.vertices.get(old.index())?;
        let span = crate::engine::tex::Span { file: self.file_here(carry, v.span.file)?, ..v.span };
        let v = &crate::analysis::graph::Vertex { span, ..v.clone() };
        let id = match self.out.graph.find(v.span, v.name, v.tag) {
            Some(id) => id,
            None => {
                // A row names only earlier vertices, so the walk ends. Not by number: a seeded
                // rerun makes the last run's vertices out of order.
                let mut older =
                    |s: &mut Self, at: NodeId| (at != old).then(|| s.vertex_here(carry, at, moved)).flatten();
                let within = match v.within {
                    Some(w) => Some(older(self, w)?),
                    None => None,
                };
                let mut cds = Vec::with_capacity(v.cds.len());
                for cd in &v.cds {
                    cds.push(crate::analysis::graph::ControlDep { on: older(self, cd.on)?, ..*cd });
                }
                if self.out.graph.full() {
                    return None;
                }
                self.out.graph.push_vertex(crate::analysis::graph::Vertex { cds, within, ..v.clone() })
            }
        };
        moved.insert(old, id);
        Some(id)
    }
}

/// Counters of the kept effects, printed with `-vv` ([`Machine::memo_stats`]).
#[derive(Clone, Copy)]
pub(crate) enum MemoStat {
    /// Lookups of a key that holds variants, and the variants they met in all.
    Lookups,
    Variants,
    Hits,
    /// New effects merged into a variant, and variants that gave way to one.
    Merged,
    Evicted,
    /// Steps of the runs kept.
    KeptSteps,
}

pub(crate) const MEMO_STATS: [&str; 6] = ["lookups", "variants met", "hits", "merged", "evicted", "kept steps"];

/// A build run's kept effects, handed to its rerun ([`Machine::export_memos`]). Names and
/// lists mean the same in both runs (the rerun numbers them like the run before), files and
/// vertices are looked up by path and site where an effect is taken ([`Machine::moved_memo`]).
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct MemoCarry {
    #[serde(with = "crate::fixed::shared::lists")]
    memos: crate::fixed::LookupMap<u64, Vec<Rc<Memo>>>,
    seen: crate::fixed::LookupSet<u64>,
    /// The run's files by number and its graph's vertices: what the effects' numbers meant.
    paths: Vec<Rc<str>>,
    vertices: crate::fixed::Chunked<crate::analysis::graph::Vertex>,
}

/// expl3's message wrapping: the macro that breaks the token list into lines,
/// run inside the group `\iow_wrap:nnnN` opens.
pub(super) const WRAP: (&str, &str) = ("__iow_wrap_do:", "l__iow_wrap_tl");

impl Machine<'_> {
    /// `analysis.assume_messages_output_only`: wrapping a message with unknown
    /// text changes nothing but that text. The wrap runs in the group of
    /// `\iow_wrap:nnnN`, which drops everything it sets except the text. So
    /// the text becomes unknown string text on one path, instead of forking on
    /// each unknown chunk. Returns `true` when it applied.
    pub(crate) fn message_output_only(&mut self, sym: Sym, m: &crate::engine::tex::MacroDef, span: Span) -> bool {
        if m.parameter_text.arity != 0
            || self.name(sym) != WRAP.0
            || self.env.group_level() == 0
            || !self.assumes("assume_messages_output_only", |a| a.assume_messages_output_only)
        {
            return false;
        }
        let tl = self.intern(WRAP.1);
        let Some(b) = self.env.slot(tl).cloned() else { return false };
        let Meaning::Macro(d) = &b.meaning else { return false };
        if b.may.is_none() && !self.has_unknown(&d.replacement_text) {
            return false;
        }
        let text = self.unknown_text(super::Unk::Class(crate::engine::tex::TextClass::WIDE, false, None, &[]), span);
        let d = crate::engine::tex::MacroDef { replacement_text: vec![text].into(), ..(**d).clone() };
        let b = Binding { meaning: Meaning::Macro(Rc::new(d)), may: None, ..b };
        self.env.set(tl, b, false);
        self.approximated = true;
        self.diagnose(Code::MessageOutputOnly,
            span,
            "a message over unknown text is assumed to change nothing but the text it writes: its wrapped text is unknown"
                .to_string(),
        );
        true
    }

    /// Whether two runs left a name different in more than data (code, braces,
    /// a stack, a meaning). Joining those would give text that may run as
    /// anything, so they are not joined. Data is a number, or text of letters,
    /// other characters and spaces with the same parameter text.
    fn folds_code<'a>(&self, a: &'a Run, b: &'a Run) -> bool {
        let data = |t: &[Token]| {
            t.iter().all(|t| match t.tok {
                crate::engine::tex::Tok::Chr(_, c) => {
                    matches!(
                        c,
                        crate::engine::tex::Catcode::Letter
                            | crate::engine::tex::Catcode::Other
                            | crate::engine::tex::Catcode::Space
                    )
                }
                crate::engine::tex::Tok::Cs(s) => self.is_unknown_marker(s),
                crate::engine::tex::Tok::Param(_) => false,
            })
        };
        let numeric = |v: &crate::engine::value::Value| {
            !matches!(v, crate::engine::value::Value::Toks(_) | crate::engine::value::Value::Unknown)
        };
        let index = |r: &'a Run| r.writes.iter().map(|(s, b)| (*s, b)).collect::<std::collections::HashMap<_, _>>();
        let (ia, ib) = (index(a), index(b));
        let of = |i: &std::collections::HashMap<Sym, &Option<Binding>>, sym: Sym| {
            i.get(&sym).map_or_else(|| self.env.slot_at(sym.0), |&b| b.clone())
        };
        a.writes.iter().chain(&b.writes).any(|&(sym, _)| {
            let (x, y) = (of(&ia, sym), of(&ib, sym));
            if crate::engine::env::same_slot(&x, &y) {
                return false;
            }
            let (Some(p), Some(q)) = (&x, &y) else { return true };
            if p.may.is_some() || q.may.is_some() {
                return true;
            }
            match (&p.meaning, &q.meaning) {
                (Meaning::Macro(d), Meaning::Macro(e)) => {
                    d.parameter_text != e.parameter_text || !data(&d.replacement_text) || !data(&e.replacement_text)
                }
                _ => match (&p.value, &q.value) {
                    (crate::engine::value::Value::Toks(s), crate::engine::value::Value::Toks(t)) => {
                        p.meaning != q.meaning || !data(s) || !data(t)
                    }
                    (v, w) => p.meaning != q.meaning || !numeric(v) || !numeric(w),
                },
            }
        })
    }
}

/// The text a macro or token list holds.
fn text(b: &Option<Binding>) -> Option<std::rc::Rc<[Token]>> {
    match b.as_ref().map(|b| (&b.meaning, &b.value)) {
        Some((Meaning::Macro(d), _)) => Some(d.replacement_text.rc()),
        Some((_, crate::engine::value::Value::Toks(t))) => Some(t.clone()),
        _ => None,
    }
}

/// Whether the second run left a name holding the first run's text plus more.
/// That is an accumulator, and joining would lose its entries.
fn accumulates(a: &Run, b: &Run) -> bool {
    a.writes.iter().zip(&b.writes).any(|(x, y)| match (text(&x.1), text(&y.1)) {
        (Some(x), Some(y)) if x.len() < y.len() => {
            let same = |p: &[Token], q: &[Token]| p.iter().zip(q).all(|(s, t)| s.tok == t.tok);
            same(&x, &y) || same(&x, &y[y.len() - x.len()..])
        }
        _ => false,
    })
}

/// Whether a name the runs read was left different by them. Each run computed
/// its write from what it read (a stack push, for example), so the join does
/// not describe a later run.
fn updates(a: &Run, b: &Run) -> bool {
    a.writes.iter().zip(&b.writes).any(|(x, y)| a.reads.contains(&x.0) && !crate::engine::env::same_slot(&x.1, &y.1))
}

impl Machine<'_> {
    /// `text` with each complete sequence of slices of one typed number
    /// replaced by that number.
    fn whole_numbers(&self, text: &[Token]) -> Vec<Token> {
        let mut out: Vec<Token> = Vec::with_capacity(text.len());
        let mut n = 0;
        while n < text.len() {
            let cut = |t: &Token| t.cs().and_then(|s| self.typed_slice(s));
            if let Some((whole, mut k, 0, mut j)) = cut(&text[n]) {
                use crate::engine::scan::{complete, continues};
                let mut m = n + 1;
                while !complete(k, j)
                    && let Some((w, l, i, e)) = text.get(m).and_then(cut)
                    && w == whole
                    && continues((k, j), (l, i))
                {
                    (k, j, m) = (k.max(l), e, m + 1);
                }
                if complete(k, j) {
                    out.push(Token::new(crate::engine::tex::Tok::Cs(whole), text[n].span));
                    n = m;
                    continue;
                }
            }
            out.push(text[n]);
            n += 1;
        }
        out
    }

    /// `b` with its typed numbers made whole and renamed by `map`. `None` when
    /// a partial slice of a renamed number remains, since it cannot be renamed.
    fn relate(&self, b: &Option<Binding>, map: &[(Sym, Sym)]) -> Option<Option<Binding>> {
        let stale = std::cell::Cell::new(false);
        let swap = |t: &[Token]| -> Rc<[Token]> {
            (self.whole_numbers(t).into_iter())
                .map(|t| match t.cs().and_then(|s| map.iter().find(|m| m.0 == s)) {
                    Some(&(_, to)) => Token::new(crate::engine::tex::Tok::Cs(to), t.span),
                    None => {
                        let cut = t.cs().and_then(|s| self.typed_slice(s));
                        stale.set(stale.get() || cut.is_some_and(|c| map.iter().any(|m| m.0 == c.0)));
                        t
                    }
                })
                .collect()
        };
        let meaning = |m: &Meaning| match m {
            Meaning::Macro(d) => Meaning::Macro(Rc::new(crate::engine::tex::MacroDef {
                replacement_text: swap(&d.replacement_text).into(),
                ..(**d).clone()
            })),
            m => m.clone(),
        };
        let Some(b) = b else { return Some(None) };
        let b = Binding {
            meaning: meaning(&b.meaning),
            value: match &b.value {
                crate::engine::value::Value::Toks(t) => crate::engine::value::Value::Toks(swap(t)),
                // A form names typed numbers too. One it cannot rename is dropped: the interval stays.
                &crate::engine::value::Value::Num { quantity, num, form: Some(f) } => {
                    let to = |x: Sym| map.iter().find(|m| m.0 == x).map_or(x, |m| m.1);
                    let cut = |x: Sym| self.typed_slice(x).is_some_and(|c| map.iter().any(|m| m.0 == c.0));
                    let form = f.rename(to).filter(|_| !f.terms().any(|(x, _)| cut(x)));
                    crate::engine::value::Value::Num { quantity, num, form }
                }
                v => v.clone(),
            },
            may: b.may.as_ref().map(|may| may.iter().map(meaning).collect()),
            ..b.clone()
        };
        (!stale.get()).then_some(Some(b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tex::{Catcode, CatcodeTable};

    /// A saved state a later one follows holds a kept effect only while something else does. Bug pinned: 64 states
    /// each held the effects the run had let go by then, up to `limits.call_memo_bytes` a state.
    #[test]
    fn an_earlier_state_keeps_no_effect_alive() {
        let cfg = super::super::bare_config();
        let mut m = Machine::new(&cfg, Default::default());
        let memo = Memo {
            args: Rc::from([]),
            stand: m.stand(),
            home: m.home(),
            end: false,
            approximated: false,
            minted: false,
            carried: false,
            foreign: false,
            ops: Rc::from([]),
            told: None,
            rest: None,
            uses: Rc::from([]),
            names: Rc::from([]),
            opens: Rc::from([]),
            boxes: Rc::from([]),
            texts: Rc::from([]),
            calling: Rc::from([]),
            vars: Rc::from([]),
            colors: Rc::from([]),
            carried_spans: Rc::from([]),
            fixed: Rc::from([]),
            pinned: Rc::from([]),
            sites: Rc::from([]),
            sides: (0, Rc::from([])),
            reads: Vec::new(),
            more: Vec::new(),
            kinds: Vec::new(),
            logged: Vec::new(),
            writes: Vec::new(),
            hits: Default::default(),
            edges: Default::default(),
            met: Default::default(),
            held: Default::default(),
            breaks: 0,
            steps: 200,
        };
        (1..=3).for_each(|key| _ = m.hold_memo(key, memo.clone()));
        let kept = |memos: &Memos| memos.map.values().flatten().count();
        let all = kept(&m.memos);
        assert_eq!(all, 3);
        let mut state = m.memos.clone();
        state.lend();
        assert_eq!((kept(&state), kept(&state.clone())), (0, all), "lent, and there again in a copy");
        assert_eq!(state.clone().bytes, m.memos.bytes);
        let effects: Vec<_> = m.memos.map.values().flatten().map(Rc::downgrade).collect();
        m.memos = Memos::default();
        assert!(effects.iter().all(|e| e.upgrade().is_none()), "the run let them go: the state holds none");
        assert_eq!((kept(&state.clone()), state.clone().bytes), (0, 0));
    }

    /// Kept effects under one category table share it, so [`Stand::fits`] compares them by address.
    /// The table handed out last is handed out again while the live one equals it. A changed table
    /// gets a copy that the older holders do not see change. Bug class pinned: sharing a live table
    /// by pointer (a later `\catcode` change rewrote every kept effect's table), or never sharing
    /// (256 bytes compared per variant per call).
    #[test]
    fn equal_category_tables_are_shared_and_a_changed_one_is_a_copy() {
        let mut live = CatcodeTable::default();
        let first = shared_catcodes(&live);
        assert!(Rc::ptr_eq(&first, &shared_catcodes(&live)), "equal tables share one");
        live.set('@', Catcode::Letter);
        let changed = shared_catcodes(&live);
        assert!(!Rc::ptr_eq(&first, &changed), "a changed table is a copy");
        assert_ne!(first.get('@'), Catcode::Letter, "the earlier holders keep what they had");
        assert_eq!(changed.get('@'), Catcode::Letter);
    }

    /// `counted` sums the uses of one site over a log with repeats and keeps the order sites
    /// were first met; `Use::slot` is a stable cell of the 256 the recent-use index has, equal
    /// for equal uses. Pins the merge a replay's part and a recording's entries meet in.
    #[test]
    fn uses_count_once_per_site_in_the_order_first_met() {
        let at = |line| Span { line, ..Span::default() };
        let mode = crate::engine::mode::Modes::HORIZONTAL;
        let (a, b) = (Use::Expansion(at(1), Sym(7), mode), Use::Expansion(at(2), Sym(7), mode));
        let log = [(a, 2), (b, 1), (a, 3), (b, u32::MAX)];
        let counted = counted(&[&log[..1], &log[1..]]);
        assert_eq!(&counted[..], [(a, 5), (b, u32::MAX)], "sums per site, saturating, first met first");
        assert!(a.slot() < super::RECENT && b.slot() < super::RECENT);
        assert_eq!(a.slot(), Use::Expansion(at(1), Sym(7), mode).slot());
    }
}
