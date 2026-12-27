//! The fast tier: the gullet run in a loop of its own over the token lists on top, for as long as
//! each token is concrete and has a meaning it handles.
//!
//! Its guard is the meaning: each token's binding is looked up when met, so a name redefined since
//! (`\let\relax=…`, a group end) is taken as it is now. A meaning the tier does not handle hands the
//! token to the full machine. A handler commits only when all it needs is concrete, so hand-overs
//! happen at a token boundary and nothing is rolled back. Steps are counted as the full machine
//! counts them. `fast: false` turns it off.

use super::calls::Worth;
use super::gullet::matched;
use super::{Frame, Machine, NAME_ROOM, Runaway, SHARED_ARGUMENT};
use crate::engine::builtins::{Cond, FontParam, Primitive as P, TextOf};
use crate::engine::tex::RegKind;
use crate::engine::tex::{Catcode, MacroDef, Meaning, ParamItem, Span, Tok, Token};
use std::rc::Rc;

/// A list the tier reads: one of the machine's, shared, or one it built.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
enum Toks {
    Shared(Rc<[Token]>),
    Own(Vec<Token>),
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct List {
    toks: Toks,
    pos: usize,
    /// What ends the list: a call the tier opened, or a machine input frame.
    ends: End,
}

/// What a list's end closes.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum End {
    Nothing,
    /// A call the tier made to the macro: its text is used up.
    Call(crate::engine::tex::Sym),
    /// An input frame of the machine's, popped when the run commits.
    Frame,
}

impl List {
    fn of(toks: Toks) -> Self {
        List { toks, pos: 0, ends: End::Nothing }
    }

    #[inline(always)]
    fn all(&self) -> &[Token] {
        match &self.toks {
            Toks::Shared(t) => t,
            Toks::Own(t) => t,
        }
    }

    /// Whether the token read last from it is `t`.
    fn gave_last(&self, t: &Token) -> bool {
        self.pos.checked_sub(1).is_some_and(|i| self.all()[i].tok == t.tok && self.all()[i].span == t.span)
    }
}

/// The last bodies expanded with nothing read, and how often in a row one came round again: a cycle of calls (`\a` calls `\b` calls `\a`).
#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct LoopRing {
    ring: [(usize, u64); 4],
    rounds: u32,
}

impl LoopRing {
    /// Notes a call of `body` that read `read` tokens at `progress`: the rounds in a row so far.
    pub(crate) fn round(&mut self, body: usize, progress: u64, read: usize) -> u32 {
        if read == 0 && self.ring.contains(&(body, progress)) {
            self.rounds += 1;
        } else if read > 0 || self.ring.iter().all(|r| r.1 != progress) {
            self.rounds = 0;
        }
        self.ring.rotate_right(1);
        self.ring[0] = (body, progress);
        self.rounds
    }
}

/// The tier's state between runs: the list stack and buffers it reuses.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Lists {
    stack: Vec<List>,
    pre: Vec<Token>,
    pool: Vec<Vec<Token>>,
    /// Where arguments that lie across lists are copied to be matched.
    #[serde(skip)]
    flat: Vec<Token>,
    /// Set where a scan hands over its next expandable token: the tier may run past it while it only expands.
    pub(crate) many: bool,
    /// The run is asked for by [`Machine::fast_lone`].
    #[serde(skip)]
    lone: bool,
    /// The tier was asked for the command at the head and refused it.
    #[serde(skip)]
    refused: bool,
    /// Operands of `\ifnum` or `\ifodd` being read: TeX has pushed their conditional (tex.web § 498), so an `\else` or `\fi` met then is the full machine's.
    testing: u32,
    /// An operation gave itself back, perhaps after expanding what followed: the run commits what it has and reports no step.
    gave_back: bool,
    /// How many operations are open, each in a scan of the one before.
    #[serde(skip)]
    nested: u32,
    /// How many lists at the bottom of `stack` are still the machine's own input frames.
    base: usize,
    /// The bodies expanded last with nothing read.
    ring: LoopRing,
    /// `align_state`'s change from the braces the run read (tex.web §§ 347, 357): applied when it commits.
    align: i64,
    /// The tokens the tier read so far.
    pub(crate) read: u64,
    /// What the run expanded, in the full machine's order, recorded at commit ([`Machine::fast_record`]). A given-back operation takes its own out.
    #[serde(skip)]
    events: Vec<Event>,
    /// Whether the run owes records: outside the kernel's build, whose records nobody reads.
    #[serde(skip)]
    record: bool,
    /// Whether the loop checks watch, as of the step the run begins at: its records count by that step too.
    #[serde(skip)]
    watched: bool,
    /// The steps the run may take: the checks watch from there on.
    #[serde(skip)]
    room: u64,
    /// Operations given back whose records are owed, by their place in `events`.
    #[serde(skip)]
    noted: Vec<(usize, crate::engine::tex::Sym, Span)>,
    /// What the `\expandafter`s being expanded hold back, as [`Machine::held`] has it.
    #[serde(skip)]
    held: Vec<(Token, Option<Token>)>,
    /// A name formed gets its meaning only once the run commits: the run reads none before.
    #[serde(skip)]
    assigns: bool,
    /// The next operation is read at a command's head, where nothing gives it back first.
    #[serde(skip)]
    command: bool,
    /// The lists [`Lists::retire`] ended: the event's index, the list, how it ended.
    #[serde(skip)]
    retired: Vec<(usize, usize, End)>,
}

/// A record the run owes: each is what the full machine records at the same point.
#[derive(Clone)]
enum Event {
    /// A primitive expanded at the token, and whether the lists held more behind it ([`Lists::more`]).
    Primitive(Token, bool),
    /// A macro called at the token, its first argument's first token, the text it was read from, and whether the
    /// lists held more behind it.
    Call(Token, Option<Span>, bool),
    /// The call's text is pushed: calls in it are made within it.
    Open(crate::engine::tex::Sym),
    /// A list ran out: the call it was the text of ends, or an input frame of the machine's goes.
    Ended(End),
    /// A name read for its value.
    Reference(crate::engine::tex::Sym, Span),
    /// A test read the name's meaning ([`Machine::note_tested`]).
    Tested(crate::engine::tex::Sym),
    /// The token begins a quantity of the kind.
    Scans(Token, &'static str),
    /// A `\csname` formed a name.
    Formed(Box<Formed>),
}

/// What [`Machine::finish_csname`] takes, and the tokens each `\expandafter` in flight held back.
#[derive(Clone)]
struct Formed {
    name: String,
    at: Option<Span>,
    files: Vec<crate::engine::tex::FileId>,
    written_from: Option<usize>,
    span: Span,
    /// The token after it, which says what `\ifx` forms the name for.
    next: Option<Token>,
    held: Vec<(Token, Option<Token>)>,
}

/// Where a scan stood: the lists, [`Lists::base`], the braces read, whether the run assigns, and how
/// many events, lists ended and operations given back it owed.
type Mark = (Vec<List>, usize, i64, bool, [usize; 3]);

impl Lists {
    fn mark(&self) -> Mark {
        let owed = [self.events.len(), self.retired.len(), self.noted.len()];
        (self.stack.clone(), self.base, self.align, self.assigns, owed)
    }

    /// Nothing read or expanded since `mark` happened.
    fn rewind(&mut self, mark: Mark) {
        let [events, retired, noted] = mark.4;
        (self.stack, self.base, self.align, self.assigns) = (mark.0, mark.1, mark.2, mark.3);
        self.events.truncate(events);
        self.retired.truncate(retired);
        self.noted.truncate(noted);
    }

    /// Everything before `end` is read: lists read out go, as before TeX pushes a list (tex.web § 325).
    fn cut(&mut self, end: Cur) {
        // Mostly the list read is the one on top.
        while self.stack.len() > end.f + 1 {
            self.drop_top();
        }
        self.base = self.base.min(self.stack.len());
        self.stack[end.f].pos = end.i;
        // TeX pops a list read out when it reads on or pushes another: its call is still open.
        if !self.record {
            self.pop_used_up();
        }
    }

    /// Pushes `list`, after the lists read out go (tex.web § 325).
    fn push(&mut self, list: List) {
        self.pop_used_up();
        self.stack.push(list);
    }

    /// Lists read out on top go, as TeX pops them before it reads on (tex.web § 325).
    fn pop_used_up(&mut self) {
        while self.stack.len() > 1 && self.stack.last().is_some_and(|f| f.pos >= f.all().len()) {
            self.drop_top();
            self.base = self.base.min(self.stack.len());
        }
        // The last list stays to be read from, but the frame or call it stands for ends.
        let record = self.record;
        if let Some(last) = self.stack.last_mut().filter(|l| record && l.pos >= l.all().len()) {
            match std::mem::replace(&mut last.ends, End::Nothing) {
                End::Nothing => {}
                ends => self.end(ends),
            }
        }
    }

    /// The list on top goes, its buffer back to the pool.
    fn drop_top(&mut self) {
        let Some(List { toks, ends, .. }) = self.stack.pop() else { return };
        if ends != End::Nothing && self.record {
            self.end(ends);
        }
        if let Toks::Own(buffer) = toks {
            self.recycle(buffer);
        }
    }

    /// An empty buffer, one used before if there is one: most operations need one for a few tokens.
    fn buffer(&mut self) -> Vec<Token> {
        self.pool.pop().unwrap_or_default()
    }

    fn recycle(&mut self, mut buffer: Vec<Token>) {
        buffer.clear();
        if self.pool.len() < 64 {
            self.pool.push(buffer);
        }
    }

    fn taken(&mut self) -> Taken {
        Taken { toks: self.buffer(), again: 0 }
    }

    /// Pushes the text of a call to `sym`: its end ends the call. An empty one ends it at once.
    fn open(&mut self, sym: crate::engine::tex::Sym, toks: Toks) {
        self.pop_used_up();
        let empty = match &toks {
            Toks::Shared(t) => t.is_empty(),
            Toks::Own(t) => t.is_empty(),
        };
        if self.record {
            self.events.push(Event::Open(sym));
            if empty {
                self.events.push(Event::Ended(End::Call(sym)));
            }
        }
        if !empty {
            let ends = if self.record { End::Call(sym) } else { End::Nothing };
            self.stack.push(List { toks, pos: 0, ends });
        }
    }

    /// A list's end is owed its record.
    fn end(&mut self, ends: End) {
        self.events.push(Event::Ended(ends));
    }

    /// Whether the lists hold tokens past the next `read` at `cur`.
    fn more(&self, cur: Cur, read: usize) -> bool {
        let at = |f: usize| if f == cur.f { cur.i } else { self.stack[f].pos };
        let mut left = (0..=cur.f).rev().map(|f| self.stack[f].all().len().saturating_sub(at(f)));
        let mut seen = 0;
        left.any(|n| {
            seen += n;
            seen > read
        })
    }

    /// Owes the record of an expansion at `t`, whose text lies at `cur`. [`Lists::undo`] takes it out if the
    /// expansion is not done after all.
    fn owe(&mut self, t: Token, cur: Cur) -> usize {
        let at = self.events.len();
        if self.record {
            let more = self.more(cur, 0);
            self.events.push(Event::Primitive(t, more));
        }
        at
    }

    /// The lists a read that expands next leaves used up, down to the token's own list: the full machine pops them before it expands the token ([`Machine::unread`]). They end now and go when read past.
    fn retire(&mut self, cur: Cur) {
        if !self.record {
            return;
        }
        for f in (0..self.stack.len()).rev() {
            let at = if f == cur.f { cur.i } else { self.stack[f].pos };
            if f < cur.f + 1 && at < self.stack[f].all().len() {
                break;
            }
            let ends = std::mem::replace(&mut self.stack[f].ends, End::Nothing);
            if ends != End::Nothing {
                self.retired.push((self.events.len(), f, ends));
                self.end(ends);
            }
        }
    }

    /// The operation at `at` was not done: its records go, and the lists it retired end again where read past.
    fn undo(&mut self, at: usize) {
        self.events.truncate(at);
        while let Some(&(_, f, ends)) = self.retired.last().filter(|r| r.0 >= at) {
            self.retired.pop();
            if let Some(list) = self.stack.get_mut(f) {
                list.ends = ends;
            }
        }
    }

    /// Pushes a copy of `toks`, if any, from the pool.
    fn push_own(&mut self, toks: &[Token]) {
        if !toks.is_empty() {
            let mut out = self.buffer();
            out.extend_from_slice(toks);
            self.push(List::of(Toks::Own(out)));
        }
    }

    /// Pushes what an operation made, behind what `\expandafter` put in front of it.
    fn push_made(&mut self, pre: &[Token], made: &[Token]) {
        let mut out = self.buffer();
        out.extend_from_slice(pre);
        out.extend_from_slice(made);
        match out.is_empty() {
            true => self.recycle(out),
            false => self.push(List::of(Toks::Own(out))),
        }
    }

    /// A use of `sym` at `span`, wired to its definitions ([`Machine::reference`]).
    fn refer(&mut self, sym: crate::engine::tex::Sym, span: Span) {
        if self.record {
            self.events.push(Event::Reference(sym, span));
        }
    }
}

/// What an operation's scan read: its tokens, and how many were given back to read again.
#[derive(Default)]
struct Taken {
    toks: Vec<Token>,
    again: u64,
}

/// A place in the stack: list and position in it.
#[derive(Clone, Copy)]
struct Cur {
    f: usize,
    i: usize,
}

/// What a token is to the tier.
enum Kind {
    Macro(Rc<MacroDef>),
    After,
    Cond(P),
    /// `\number`, `\romannumeral`, `\string`, `\detokenize`.
    Text(TextOf),
    /// `\csname`.
    Csname,
    /// `\the`.
    The,
    /// `\noexpand` or `\unexpanded`: an expanding scan's own ([`Machine::expand_into`]).
    Stores(P),
    /// Concrete and not expandable: where an expansion run stops.
    Plain,
    /// Unknown, or a meaning the tier leaves to the full machine.
    No,
}

/// What a skip passes over (tex.web § 494): to `\fi` (`\or`s too after a case's arm), to the
/// `\else` or `\fi` of a false test, or to the arm a case's number picks.
#[derive(Clone, Copy)]
enum Skip {
    Fi { ors: bool },
    Else,
    Case(i64),
}

/// Where a skip stopped.
#[derive(PartialEq)]
enum Found {
    Fi,
    Else,
    Or,
}

/// Lists past this many tokens of steps or depth end a run: the full machine's budgets check there.
const RUN_STEPS: u64 = 4096;
const RUN_DEPTH: usize = 2048;
/// Input frames past which a run outside the kernel's build is the full machine's: its recursion
/// checks see what expands in each frame.
const FULL_DEPTH: usize = 64;
/// The largest ⟨number⟩ TeX takes (tex.web § 445).
const WORD: i64 = (1 << 31) - 1;
/// Recursion past this is the full machine's: it bounds the Rust stack.
const NESTING: u32 = 64;
/// Input frames a run reads through at most.
const BASE_FRAMES: usize = 8;

/// What reading `t` does to `align_state`; putting it back undoes it (tex.web § 325).
fn brace(t: &Token) -> i64 {
    match t.tok {
        Tok::Chr(_, Catcode::Begin) => 1,
        Tok::Chr(_, Catcode::End) => -1,
        _ => 0,
    }
}

/// The token at `cur` and the place behind it, through list ends. Written in parts: reading a token taken out of an `Option` whole stalls.
#[inline(always)]
fn get(stack: &[List], mut cur: Cur) -> Option<(&Token, Cur)> {
    loop {
        if let Some(t) = stack[cur.f].all().get(cur.i) {
            return Some((t, Cur { f: cur.f, i: cur.i + 1 }));
        }
        if cur.f == 0 {
            return None;
        }
        cur = Cur { f: cur.f - 1, i: stack[cur.f - 1].pos };
    }
}

impl Machine<'_> {
    /// The name a token stands for: a control sequence, or an active character whose name the full machine made (only it makes names, keeping the interner's order).
    fn fast_sym(&self, t: Token) -> Option<crate::engine::tex::Sym> {
        match t.tok {
            Tok::Cs(s) => Some(s),
            Tok::Chr(c, Catcode::Active) => self.out.interner.lookup(&format!("{}{c}", crate::engine::tex::ACTIVE)),
            _ => None,
        }
    }

    fn fast_kind(&self, t: Token) -> Kind {
        // An engine input's character: its read is a fact of the full machine's ([`Machine::ambient_read`]).
        if t.span.tag().is_some() && !self.building_kernel {
            return Kind::No;
        }
        let s = match t.tok {
            Tok::Chr(c, cat) if cat != Catcode::Active && !crate::engine::tex::is_unknown_char(c) => {
                return Kind::Plain;
            }
            _ => match self.fast_sym(t) {
                Some(s) => s,
                None => return Kind::No,
            },
        };
        let Some(b) = self.env.peek(s.0) else { return Kind::No };
        if !b.certain || b.may.is_some() || self.out.interner.own(s) {
            return Kind::No;
        }
        // In a document, engine input text and ambient names are read as source. What a name is tested for, and a case's arms, are facts of the full machine ([`crate::analysis::observe`]).
        if !self.unrecorded
            && (self.env.tagged(s)
                || matches!(b.meaning, Meaning::Primitive(P::If(Cond::Csname | Cond::Defined | Cond::Case))))
        {
            return Kind::No;
        }
        match &b.meaning {
            // tex.web § 336: an `\outer` macro met while a definition is read is an error, the full machine's.
            Meaning::Macro(m) if m.outer && self.scanner != crate::analysis::machine::Scanner::Normal => Kind::No,
            Meaning::Macro(m) => Kind::Macro(m.clone()),
            Meaning::Primitive(P::ExpandAfter) => Kind::After,
            // Left undecided on request: its paths are the full machine's.
            Meaning::Primitive(P::If(cond)) if self.opened(s, *cond, t.span) => Kind::No,
            Meaning::Primitive(
                p @ (P::Fi
                | P::Else
                | P::If(
                    Cond::True
                    | Cond::False
                    | Cond::IfX
                    | Cond::Num
                    | Cond::Odd
                    | Cond::Chars
                    | Cond::Catcodes
                    | Cond::Defined
                    | Cond::Csname
                    | Cond::Case,
                )
                | P::Or),
            ) => Kind::Cond(*p),
            Meaning::Primitive(P::Text(k @ (TextOf::Number | TextOf::Roman | TextOf::String | TextOf::Detokenize))) => {
                Kind::Text(*k)
            }
            Meaning::Primitive(P::Csname) => Kind::Csname,
            Meaning::Primitive(P::Text(TextOf::The)) => Kind::The,
            Meaning::Primitive(p @ (P::NoExpand | P::Reinject)) => Kind::Stores(*p),
            Meaning::Primitive(p) if !crate::engine::builtins::expandable(*p) => Kind::Plain,
            Meaning::Register(..) | Meaning::Char(..) => Kind::Plain,
            _ => Kind::No,
        }
    }

    /// Whether the tier may run now, at a command's `head` or inside one.
    fn fast_ready(&mut self, head: bool) -> bool {
        if !self.cfg.fast {
            return false;
        }
        // In a document the tier records what the full machine records ([`Machine::fast_record`]). Stubs, deep calls and given-back operations are the full machine's ([`Machine::take_noted`]).
        if !self.building_kernel
            && (!self.cfg.stubs.is_empty()
                || self.input.len() >= FULL_DEPTH
                // Paths apart join where one steps onto another's place ([`Machine::meet`]): each step is the full machine's.
                || !self.lone
                || !self.noted.is_empty())
        {
            return false;
        }
        // What a kernel's build does is no part of what the document's run shows.
        let shown = self.cfg.trace || self.cfg.record_arguments || self.out.timings.is_enabled();
        let observed = self.probe.is_some() || (shown && !self.building_kernel);
        let cut_now =
            self.halted || self.scan_stop.is_some() || self.scan_cut || self.guard_seen.cut || self.loop_cut.is_some();
        !(observed
            || cut_now
            || !matches!(
                self.scanner,
                crate::analysis::machine::Scanner::Normal
                    | crate::analysis::machine::Scanner::Defining
                    | crate::analysis::machine::Scanner::Absorbing
            )
            || self.approximated
            || self.runaway != Runaway::No
            || self.cell_base.is_some()
            || !self.cds.is_empty()
            // A command that is no character may read a list first ([`Machine::inter_char`]).
            || (head && (self.recorder_looks() || self.in_char_run())))
    }

    /// Whether a package recorder may act between two commands here, or a load may resume: only where its file is read on ([`Machine::maybe_checkpoint`]).
    fn recorder_looks(&self) -> bool {
        (self.package_capture.is_some() || !self.suspended.is_empty())
            && !matches!(self.input.last(), Some(Frame::Tokens { toks, pos, .. }) if *pos < toks.len())
    }

    /// The token a run reads next, through the lists read out on top ([`Lists::pop_used_up`]), and whether a call record ends first. `None`: another kind of frame.
    fn fast_next(&self) -> Option<(Token, bool)> {
        let live = self.live_levels();
        let t = match self.input.get(live.checked_sub(1)?)? {
            Frame::Tokens { toks, pos, .. } => toks.get(*pos).copied(),
            Frame::Returned(back) => back.last().copied(),
            _ => None,
        };
        Some((t?, self.call_recs.last().is_some_and(|r| live <= r.base)))
    }

    /// The lists a run reads: token lists and given-back tokens on top of the input, down to the first other frame. A token given back into a file is that file's again ([`Machine::note_given_back`]). The `\noexpand` and cell-end markers go with the read that meets them ([`Machine::read`]).
    fn fast_open(&mut self) -> (Lists, usize) {
        let mut lists = std::mem::take(&mut self.fast);
        lists.stack.clear();
        lists.align = 0;
        let n = self.input.len();
        let (pseudo, output, in_output) = (self.pseudo_file, self.output_sym, self.output_active());
        // A kept call's record ends with its text: what is read past it is read after it ended.
        let floor = self.call_recs.last().map_or(0, |r| r.base);
        let reads = |f: &Frame| match f {
            Frame::Tokens { expanding, upper, .. } => {
                *expanding != Some(pseudo) && !(*expanding == Some(output) && !*upper && in_output)
            }
            Frame::Returned(back) => !back.iter().any(|t| {
                t.tok == Tok::Cs(self.dont_expand)
                    || t.tok == Tok::Cs(self.end_template)
                    || self.recent_file_spans.contains(&t.span)
            }),
            _ => false,
        };
        let real = (floor..n).rev().take(BASE_FRAMES).take_while(|&i| reads(&self.input[i])).count();
        for frame in self.input.iter().skip(n - real) {
            let (toks, pos) = match frame {
                Frame::Tokens { toks, pos, .. } => (Toks::Shared(toks.clone()), *pos),
                Frame::Returned(back) => {
                    let mut toks = lists.pool.pop().unwrap_or_default();
                    toks.extend(back.iter().rev());
                    (Toks::Own(toks), 0)
                }
                _ => break,
            };
            lists.stack.push(List { toks, pos, ends: End::Frame });
        }
        if real == 0 {
            lists.stack.push(List::of(Toks::Own(Vec::new())));
        }
        lists.base = real.max(1);
        lists.record = !self.unrecorded;
        lists.watched = self.on_paths() || self.watched_at(self.out.steps);
        lists.room = match lists.record && !lists.watched {
            true => self.unwatched_for(self.out.steps).clamp(1, RUN_STEPS),
            false => RUN_STEPS,
        };
        lists.events.clear();
        lists.noted.clear();
        lists.retired.clear();
        lists.held.clear();
        lists.assigns = false;
        (lists, real)
    }

    /// Leaves what a run read: the frames it used up go, the lowest one read stands further on,
    /// the lists it pushed go on the input stack. `at`: the last token it took, `expanded`: not as it stood.
    fn fast_close(&mut self, mut lists: Lists, real: usize, steps: u64, at: Span, expanded: bool) {
        self.align_state += std::mem::take(&mut lists.align);
        // A frame ended by a read that gave it back first is gone already, though its list stays.
        let keep = lists.stack[..lists.base.min(real)].iter().take_while(|l| l.ends == End::Frame).count();
        let record = lists.record;
        match record {
            true => {
                let calls = lists.events.iter().any(|e| matches!(e, Event::Call(..)));
                self.fast_record(&mut lists.events, real);
                if calls && !self.call_recs.is_empty() {
                    self.drop_long_records();
                }
                lists.noted.sort_by_key(|n| n.0);
                self.noted = lists.noted.drain(..).map(|(_, s, at)| (s, at)).collect();
            }
            false => (keep..real).for_each(|_| self.pop_frame()),
        }
        if keep > 0 {
            let read = lists.stack[keep - 1].pos;
            match self.input.last_mut() {
                Some(Frame::Tokens { pos, .. }) => *pos = read,
                Some(Frame::Returned(back)) => {
                    back.truncate(back.len() - read);
                    self.held_tokens = self.held_tokens.saturating_sub(read);
                }
                _ => {}
            }
        }
        // A token taken as it stood leaves its list, read out or not, until the next read.
        if expanded {
            self.end_used_up_lists();
        }
        let placed = (self.conds.len(), self.env.group_id(), self.env.assignments);
        // A machine frame a read gave back into is gone, though tokens may be left in its list.
        let from = if record { keep } else { lists.base };
        for list in lists.stack.drain(from..) {
            // A call still open keeps its frame, empty or not: its end closes the call.
            let expanding = match list.ends {
                End::Call(sym) => Some(sym),
                _ => None,
            };
            if list.pos >= list.all().len() && expanding.is_none() {
                continue;
            }
            let (toks, pos) = match list.toks {
                Toks::Shared(t) => (t, list.pos),
                Toks::Own(v) => (Rc::from(&v[list.pos..]), 0),
            };
            self.push_frame(Frame::Tokens { toks, pos, expanding, held: 0, upper: false, at: placed });
        }
        self.fast = lists;
        self.fast.read += steps;
        self.out.steps += steps;
        self.read += steps;
        (self.read_at, self.last_file, self.noexpanded) = (at, None, None);
        if expanded {
            (self.scan_abandoned, self.arm_assumed) = (false, false);
        }
    }

    /// Runs the call typed in a file that [`Machine::certain_head`] found certain, when no call memo or lesson wants its record ([`Machine::memo_skips`]). `false`: nothing was done.
    pub(super) fn typed_call(&mut self) -> bool {
        let Some(l) = self.looked.get() else { return false };
        let Some(Meaning::Macro(m)) = self.env.peek(l.sym.0).map(|b| &b.meaning) else { return false };
        let m = m.clone();
        let text = &m.parameter_text;
        // Once a file is read on no loop check watches, but where a file is read again in itself.
        if m.arg_spec.is_some()
            || m.replacement_text.len() > self.cfg.limits.expansion_tokens
            || self.loop_watch.reread > 0
            || self.limits.loop_watch_after == 0
            || self.expanding.get(l.sym.0 as usize).is_some_and(|&n| n > self.limits.recursion_depth)
            || self.mode.meets(crate::engine::mode::Modes::ANY_MATH)
            || crate::engine::tex::directives_seen()
            || !self.noted.is_empty()
            || !self.uncounted.is_empty()
            || self.scratch.repeat_cut.is_some()
            || self.call_hooked(l.sym, &m)
            || self.over_budget()
        {
            return false;
        }
        self.fast.lone = true;
        let ready = self.fast_ready(true);
        self.fast.lone = false;
        if !ready {
            return false;
        }
        // The calls whose text is read out end first, as in [`Machine::fast_run`].
        if self.input.last().is_some_and(super::read_out) || self.call_rec_ends() {
            self.end_read_out();
        }
        let Some(worth) = self.memo_skips(&m) else { return false };
        let begun = self.out.steps;
        self.command_level = false;
        self.scratch.approximations_at_command = self.scratch.approximations;
        (self.step_depth, self.reading_command) = (self.step_depth + 1, true);
        let read = self.read(true);
        self.reading_command = false;
        let Some(t) = read else {
            self.step_depth -= 1;
            return false;
        };
        let (sym, span) = (l.sym, t.span);
        self.restore_settings();
        self.heat_step(span);
        self.leave_reader(span);
        self.note_cs(sym, span);
        self.env.read_meaning(sym);
        let (call, definition) = self.note_call(sym, span);
        (self.scan_abandoned, self.arm_assumed) = (false, false);
        self.call_in_library = !self.own_file(span.file);
        let arguments = match text.arity {
            0 => Vec::new(),
            _ => {
                let at = m.replacement_text.first().map_or(span, |t| t.span);
                let (site, outer) = (self.scratch.arg_site.replace(at), self.reading.replace(span));
                let arguments = self.read_arguments(sym, &m);
                (self.reading, self.scratch.arg_site) = (outer, site);
                arguments
            }
        };
        self.record_argument_values(sym, call, &arguments);
        let meaning = crate::analysis::facts::MeaningKind::Macro(definition.unwrap_or(call));
        self.count_expansion(sym, span, meaning, Some(call), Vec::new());
        if worth == Worth::Refused {
            self.memo_refused(&m);
        }
        self.open_call(sym, call);
        match text.arity {
            _ if m.replacement_text.is_empty() => self.close_call(sym),
            0 => {
                let at = (self.conds.len(), self.env.group_id(), self.env.assignments);
                let toks = m.replacement_text.rc();
                self.push_frame(Frame::Tokens { toks, pos: 0, expanding: Some(sym), held: 0, upper: false, at });
            }
            _ => {
                let before = self.input.len();
                if let Some(parts) = super::substitute_parts(&m, &arguments, usize::MAX) {
                    self.push_parts(parts, sym);
                }
                if self.input.len() == before {
                    self.close_call(sym);
                }
            }
        }
        self.keep_spare(arguments);
        self.step_depth -= 1;
        self.fast.read += self.out.steps - begun;
        true
    }

    /// [`Machine::fast_run`] for the only path at a command's head: a given-back operation changes nothing, and the full machine runs it whole. What the tier refuses here is not asked again.
    pub(super) fn fast_lone(&mut self) -> bool {
        self.command_level = true;
        self.scratch.approximations_at_command = self.scratch.approximations;
        self.fast.lone = true;
        let ran = self.fast_run();
        (self.fast.lone, self.fast.refused) = (false, !ran);
        ran
    }

    /// Runs expansions of the tokens on top in a loop of its own. `false`: nothing was read.
    pub(super) fn fast_run(&mut self) -> bool {
        let lone = self.fast.lone;
        if !lone && std::mem::take(&mut self.fast.refused) && self.step_depth == 0 {
            return false;
        }
        let many = std::mem::take(&mut self.fast.many);
        let head = self.step_depth == 0;
        if (head && !self.command_level && !self.building_kernel) || (!head && !self.fast_ready(head)) {
            return false;
        }
        let Some((t, ends)) = self.fast_next() else { return false };
        // Each token's kind is looked up once: the run hands it on to what expands it.
        let mut kind = self.fast_kind(t);
        if matches!(kind, Kind::Plain | Kind::Stores(_) | Kind::No) || (head && self.forms_at_head(&kind)) {
            return false;
        }
        // The calls whose text is read out end before the command, as in the main loop's read.
        if ends {
            if !head || !self.fast_ready(head) || self.over_budget() {
                return false;
            }
            self.end_read_out();
        }
        let mut worth = match &kind {
            Kind::Macro(m) if head => self.memo_skips(m),
            _ => None,
        };
        // A call at a command's head whose effect may be kept or replayed is the call memo's.
        if head && matches!(kind, Kind::Macro(_)) && worth.is_none() {
            return false;
        }
        // Most commands at the head are none of the tier's: the state is looked at for the others.
        if (head && !self.fast_ready(head)) || self.read_noexpanded(t) || self.uncounted.len() > 1 || self.over_budget()
        {
            return false;
        }
        let (mut lists, real) = self.fast_open();
        let (mut ops, mut steps) = (0u64, 0u64);
        loop {
            lists.pop_used_up();
            let top = lists.stack.len() - 1;
            let Some(&t) = lists.stack[top].all().get(lists.stack[top].pos) else { break };
            let cur = Cur { f: top, i: lists.stack[top].pos + 1 };
            let mut before = None;
            if ops > 0 {
                if !(many || head) {
                    break;
                }
                kind = self.fast_kind(t);
                worth = match &kind {
                    Kind::Macro(m) if head => self.memo_skips(m),
                    _ => None,
                };
                match &kind {
                    Kind::Macro(_) if head && worth.is_none() => break,
                    kind if head && self.forms_at_head(kind) => break,
                    Kind::Macro(m) if head || !m.protected => {}
                    // `\the` read straight from an `\edef` body leaves its text unexpanded (tex.web
                    // § 478): the body's scan takes it, so a run goes on only up to it.
                    Kind::After | Kind::Cond(_) | Kind::Text(_) | Kind::Csname => {}
                    _ => break,
                }
                if head && self.may_give_back(&lists, &kind, cur) {
                    if !lone {
                        break;
                    }
                    before = Some((lists.stack.clone(), lists.base, lists.events.len(), lists.align, steps));
                }
            }
            let call = match &kind {
                Kind::Macro(m) if worth == Some(Worth::Refused) => Some(m.clone()),
                _ => None,
            };
            if !self.fast_op(&mut lists, std::mem::replace(&mut kind, Kind::No), t, cur, &mut steps, head) {
                // The run ends in front of it, as the full machine meets it.
                if let Some((stack, base, events, align, read)) = before {
                    (lists.stack, lists.base, lists.align, steps) = (stack, base, align, read);
                    lists.events.truncate(events);
                    lists.noted.clear();
                    (lists.gave_back, lists.assigns) = (false, false);
                }
                break;
            }
            if let Some(m) = call {
                self.memo_refused(&m);
            }
            ops += 1;
            if self.fast_full(&lists, steps) {
                break;
            }
        }
        if ops == 0 && (lone || !lists.gave_back) {
            // Only the ends of lists read out may be owed: the full machine ends them as it reads on.
            crate::invariant!(
                lone || lists.events.iter().all(|e| matches!(e, Event::Ended(_))),
                "owed by a run that did nothing"
            );
            (lists.gave_back, lists.align) = (false, 0);
            self.fast = lists;
            return false;
        }
        // A token given back uncounted was read already ([`Machine::reread_given`]).
        if ops > 0
            && let Some(again) = self.uncounted.pop()
            && again.tok == t.tok
            && again.span == t.span
        {
            self.reread = true;
            steps = steps.saturating_sub(1);
        }
        self.fast_close(lists, real, steps, t.span, true);
        // An operation only given back is not expanded: the caller's step does it in full
        // (`\expandafter` counts on one expansion), and it is still the command read next.
        if std::mem::take(&mut self.fast.gave_back) && ops == 0 {
            return false;
        }
        if head {
            (self.command_level, self.head_call) = (false, false);
        }
        true
    }

    /// Whether the operation forms a name at a command's head, the full machine's in a document.
    fn forms_at_head(&self, kind: &Kind) -> bool {
        !self.unrecorded && matches!(kind, Kind::Csname)
    }

    /// Whether operation `kind` at `cur` may read operands and give them back ([`Machine::fast_give_back`]), into a list of their own. At a command's head a lone run goes back in front of the command, so it begins where its token stood, as the full machine has it ([`Machine::loop_head`]).
    fn may_give_back(&self, lists: &Lists, kind: &Kind, cur: Cur) -> bool {
        match kind {
            Kind::Text(_) | Kind::Csname | Kind::The => true,
            Kind::Cond(P::If(cond)) => !matches!(cond, Cond::True | Cond::False | Cond::IfX),
            Kind::After => get(&lists.stack, cur)
                .and_then(|(_, c)| get(&lists.stack, c))
                .is_some_and(|(b, c)| self.may_give_back(lists, &self.fast_kind(*b), c)),
            _ => false,
        }
    }

    /// One operation of a run: [`Machine::fast_expand`] with nothing in front.
    fn fast_op(&mut self, lists: &mut Lists, kind: Kind, t: Token, cur: Cur, steps: &mut u64, head: bool) -> bool {
        let mut pre = std::mem::take(&mut lists.pre);
        pre.clear();
        lists.command = head;
        let done = self.fast_expand(lists, &kind, t, cur, &mut pre, steps, 0);
        lists.pre = pre;
        done
    }

    /// Whether a run has read or stacked enough: the full machine's budgets check between runs.
    fn fast_full(&self, lists: &Lists, steps: u64) -> bool {
        steps >= lists.room
            || lists.assigns
            || match lists.record {
                false => lists.stack.len() >= RUN_DEPTH,
                true => self.input.len() + lists.stack.len() >= FULL_DEPTH,
            }
    }

    /// The lists a scan that reads the next token may read in the tier.
    fn fast_scan_open(&mut self) -> Option<(Lists, usize)> {
        let (next, ends) = self.fast_next().filter(|_| self.uncounted.is_empty())?;
        if ends || self.read_noexpanded(next) || !self.fast_ready(false) || self.over_budget() {
            return None;
        }
        Some(self.fast_open())
    }

    /// Reads on in the expanding scan on top of `scans` ([`Machine::scan_token`], tex.web § 477): plain tokens go to the scan, expansions are expanded, up to the first token the tier leaves. A name takes characters only ([`Machine::name_step`], § 372). `true`: the closing `}` or `\endcsname` was read.
    pub(super) fn fast_scan(&mut self, unit: super::Unit) -> bool {
        let body = matches!(unit, super::Unit::Body { .. });
        let Some((mut lists, real)) = self.fast_scan_open() else { return false };
        let acc = self.scans.last_mut().expect("the scan is in flight");
        let (mut out, frozen, mut depth, mut own) = (std::mem::take(&mut acc.tail), acc.frozen(), acc.depth, acc.own);
        let (base, mut name) = (acc.base, acc.name.take());
        // The levels under the lists read, for the braces the body's own text opens.
        let mut under = None;
        // A read in a scan checks each name for `\outer` (tex.web § 336).
        let scanning = lists.record && self.scanner != crate::analysis::machine::Scanner::Normal;
        let (mut steps, mut done, mut at, mut expanded) = (0u64, false, None, false);
        while frozen + out.len() < self.cfg.limits.expansion_tokens {
            lists.pop_used_up();
            let top = lists.stack.len() - 1;
            let Some(&t) = lists.stack[top].all().get(lists.stack[top].pos) else { break };
            // Characters that only go to the scan, all at once.
            let plain = |t: &&Token| {
                matches!(t.tok, Tok::Chr(c, cat) if !matches!(cat, Catcode::Active | Catcode::Begin | Catcode::End)
                    && !crate::engine::tex::is_unknown_char(c))
                    && (t.span.tag().is_none() || !lists.record)
            };
            let room = (lists.room - steps).min((self.cfg.limits.expansion_tokens - frozen - out.len()) as u64);
            let run = &lists.stack[top].all()[lists.stack[top].pos..];
            let n = run.iter().take(room as usize).take_while(plain).count();
            if n > 0 {
                (at, expanded) = (Some(run[n - 1].span), false);
                match &mut name {
                    Some(name) => run[..n].iter().for_each(|t| {
                        if let Tok::Chr(c, _) = t.tok {
                            name.take_char(c, t.span, self.file_call);
                        }
                    }),
                    None => out.extend_from_slice(&run[..n]),
                }
                lists.stack[top].pos += n;
                if !lists.record {
                    lists.pop_used_up();
                }
                steps += n as u64;
                if self.fast_full(&lists, steps) {
                    break;
                }
                continue;
            }
            let cur = Cur { f: top, i: lists.stack[top].pos + 1 };
            // A copied text is the scan's own ([`Machine::copy_through`]).
            if self.copy_target.is_some_and(|(s, _)| t.cs() == Some(s)) {
                break;
            }
            let kind = self.fast_kind(t);
            let stored = match &kind {
                Kind::Plain => true,
                Kind::Macro(m) => m.protected && !self.pdf_string && name.is_none(),
                _ => false,
            };
            if stored {
                match t.tok {
                    Tok::Chr(_, Catcode::Begin | Catcode::End) if body => {
                        let under = *under.get_or_insert_with(|| self.levels_under(real));
                        let mine = under + lists.stack.iter().filter(|l| l.pos < l.all().len()).count() <= base;
                        match brace(&t) {
                            1 => (depth, own) = (depth + 1, own + usize::from(mine)),
                            _ if depth == 0 => done = true,
                            _ => (depth, own) = (depth - 1, own.saturating_sub(usize::from(mine))),
                        }
                    }
                    Tok::Chr(c, cat) if cat != Catcode::Active => {
                        if let Some(name) = &mut name {
                            name.take_char(c, t.span, self.file_call);
                        }
                    }
                    _ => {
                        let Some(sym) = self.fast_sym(t) else { break };
                        if let Some(name) = &mut name {
                            done = matches!(
                                self.env.peek(sym.0).map(|b| &b.meaning),
                                Some(Meaning::Primitive(P::Endcsname))
                            );
                            if !done {
                                break;
                            }
                            name.closed = true;
                        }
                        if lists.record {
                            if scanning && t.cs().is_some() {
                                self.env.is_outer(sym);
                            }
                            self.env.read_meaning(sym);
                        }
                    }
                }
                lists.align += brace(&t);
                lists.cut(cur);
                steps += 1;
                (at, expanded) = (Some(t.span), false);
                if done {
                    break;
                }
                if name.is_none() {
                    out.push(t);
                }
            } else {
                if scanning && let Some(sym) = t.cs() {
                    self.env.is_outer(sym);
                }
                let run = match kind {
                    Kind::No | Kind::Plain => false,
                    Kind::Stores(_) if name.is_some() => false,
                    Kind::The | Kind::Stores(_) if name.is_none() => {
                        let literal = self.fast_literal(&mut lists, kind, t, cur, &mut steps);
                        let stored = literal.is_some();
                        self.store_literally(&mut out, literal.unwrap_or_default());
                        stored
                    }
                    kind => self.fast_op(&mut lists, kind, t, cur, &mut steps, false),
                };
                if !run {
                    break;
                }
                (at, expanded) = (Some(t.span), true);
            }
            if self.fast_full(&lists, steps) {
                break;
            }
        }
        let acc = self.scans.last_mut().expect("the scan is in flight");
        (acc.tail, acc.depth, acc.own, acc.name) = (out, depth, own, name);
        acc.done |= done;
        acc.freeze();
        self.fast_leave(lists, real, steps, at, expanded);
        done
    }

    /// What `\the`, `\unexpanded` or `\noexpand` at `t` adds to an expanding scan's text, as it
    /// stands (tex.web § 478, e-TeX § 3.4). `None`: given back whole, or nothing changed.
    fn fast_literal(
        &mut self,
        lists: &mut Lists,
        kind: Kind,
        t: Token,
        cur: Cur,
        steps: &mut u64,
    ) -> Option<Vec<Token>> {
        if matches!(kind, Kind::The) && self.env.symbolic() {
            return None;
        }
        if matches!(kind, Kind::Stores(P::NoExpand)) {
            // tex.web § 367: a character goes back unchanged, the full machine's.
            let (&x, end) = get(&lists.stack, cur)?;
            let sym = self.fast_sym(x).filter(|&s| !self.out.interner.own(s) && x.span.tag().is_none())?;
            if matches!(self.env.peek(sym.0).map(|b| &b.meaning), Some(Meaning::Macro(m)) if m.outer) {
                return None;
            }
            if let Some(by) = t.cs().filter(|_| lists.record) {
                self.env.read_meaning(by);
            }
            lists.cut(end);
            *steps += 2;
            return Some(vec![x]);
        }
        if let Some(by) = t.cs().filter(|_| lists.record) {
            self.env.read_meaning(by);
        }
        lists.cut(cur);
        *steps += 1;
        let mut taken = lists.taken();
        let made = match kind {
            Kind::The => self.fast_the_text(lists, t, steps, &mut taken),
            _ => self.fast_general_text(lists, steps, &mut taken).map(|(body, _)| body),
        };
        if made.is_none() {
            self.fast_give_back(lists, t, taken, steps);
        }
        made
    }

    /// Ends a scan's run: nothing is left of one that read nothing.
    fn fast_leave(&mut self, lists: Lists, real: usize, steps: u64, at: Option<Span>, expanded: bool) {
        match at {
            None if !lists.gave_back && steps == 0 => self.fast = lists,
            _ => {
                let gave_back = lists.gave_back;
                self.fast_close(lists, real, steps, at.unwrap_or(self.read_at), expanded || gave_back);
            }
        }
        self.fast.gave_back = false;
    }

    /// A ⟨number⟩ read whole by the tier (tex.web § 440). `None`: nothing but expansions was done.
    pub(crate) fn fast_number(&mut self) -> Option<i64> {
        // Digits, a constant or a register's name are read at once by the scan itself.
        let next = self.input.iter().rev().find(|f| !super::read_out(f)).and_then(|f| match f {
            Frame::Tokens { toks, pos, .. } => toks.get(*pos),
            Frame::Returned(back) => back.last(),
            _ => None,
        });
        let reads_on = |m: &Meaning| {
            !matches!(m, Meaning::Char(..) | Meaning::Register(..) | Meaning::Primitive(P::IntegerParameter))
        };
        let plain = next.is_some_and(|t| match t.tok {
            Tok::Cs(s) => !self.env.peek(s.0).is_some_and(|b| reads_on(&b.meaning)),
            _ => true,
        });
        if plain || self.env.symbolic() {
            return None;
        }
        let (mut lists, real) = self.fast_scan_open()?;
        let (mut steps, mut taken) = (0u64, Taken::default());
        let n = self.fast_int(&mut lists, &mut steps, &mut taken);
        let at = taken.toks.last().map(|t| t.span);
        if n.is_none() {
            // The digits read go back, what the scan expanded stays expanded.
            steps -= taken.toks.len() as u64 + taken.again;
            lists.align -= taken.toks.iter().map(brace).sum::<i64>();
            if !taken.toks.is_empty() {
                lists.push(List::of(Toks::Own(taken.toks)));
                lists.gave_back = true;
            }
        }
        self.fast_leave(lists, real, steps, at, false);
        n
    }

    /// The expansions left to read under the top `real` frames ([`Machine::text_levels`]).
    fn levels_under(&self, real: usize) -> usize {
        let levels = self.text_levels();
        let top = self.input.iter().rev().take(real).filter(|f| !super::read_out(f)).count();
        levels.saturating_sub(top)
    }

    /// Whether the full machine acts on a call to `sym` by name ([`Machine::expand_macro`]): a join
    /// point, a font pick it watches, a message it assumes writes only.
    pub(super) fn call_hooked(&self, sym: crate::engine::tex::Sym, m: &Rc<MacroDef>) -> bool {
        self.join_hooks.contains(&sym)
            || self.opened_toggle(sym, m)
            || self
                .join_commands
                .iter()
                .any(|&c| self.env.peek(c.0).and_then(|b| b.meaning.as_macro()).is_some_and(|d| Rc::ptr_eq(d, m)))
            || self.font_watch.pick.is_none_or(|(pick, _, load)| sym == pick || sym == load)
            || (m.parameter_text.arity == 0
                && self.name(sym) == super::calls::WRAP.0
                && self.assumes("assume_messages_output_only", |a| a.assume_messages_output_only))
    }

    /// Makes the records a run owes, in the full machine's order, through the same recorder ([`super::recorder`]), so facts and graph match whichever tier ran. Input frames used up go here in turn.
    /// The top `real` frames are the run's, and stand yet where it began.
    fn fast_record(&mut self, events: &mut Vec<Event>, real: usize) {
        let below = self.input.tokenized_under(real);
        let mut node = None;
        for event in events.drain(..) {
            let (t, more) = match event {
                Event::Primitive(t, more) | Event::Call(t, _, more) => (t, more || below),
                Event::Open(sym) => {
                    if let Some(node) = node.take() {
                        self.open_call(sym, node);
                    }
                    continue;
                }
                Event::Ended(End::Call(sym)) => {
                    self.close_call(sym);
                    continue;
                }
                Event::Ended(_) => {
                    self.pop_frame();
                    continue;
                }
                Event::Reference(sym, span) => {
                    self.reference(sym, span);
                    continue;
                }
                Event::Tested(sym) => {
                    self.note_tested(sym);
                    continue;
                }
                Event::Scans(t, what) => {
                    self.probe_scans(t, what);
                    continue;
                }
                Event::Formed(formed) => {
                    let Formed { name, at, files, written_from, span, next, held } = *formed;
                    let below = self.held.len();
                    self.held.extend(held);
                    self.name_slot = written_from.zip(at);
                    self.finish_csname(Ok(name), at.unwrap_or(span), files, None, span, next);
                    self.held.truncate(below);
                    continue;
                }
            };
            let Some(sym) = self.fast_sym(t) else { continue };
            // What a read from a list leaves ([`Machine::read`]).
            self.last_file = None;
            self.note_cs(sym, t.span);
            self.env.read_meaning(sym);
            match event {
                Event::Call(_, first, _) => {
                    let (call, definition) = self.note_call(sym, t.span);
                    self.call_in_library = !self.own_file(t.span.file);
                    if let Some(at) = self.out.graph.vertex(call).map(|v| v.span) {
                        self.note_project_call(sym, at, first);
                    }
                    let meaning = crate::analysis::facts::MeaningKind::Macro(definition.unwrap_or(call));
                    self.count_expansion_before(sym, t.span, meaning, Some(call), more);
                    node = Some(call);
                }
                _ => {
                    self.note_primitive_before(sym, t.span, more);
                    self.finish_shape();
                }
            }
        }
    }

    /// Expands `t`, whose text lies at `cur`. `pre` goes before what it leaves. `false`: nothing changed.
    #[allow(clippy::too_many_arguments)]
    fn fast_expand(
        &mut self,
        lists: &mut Lists,
        kind: &Kind,
        t: Token,
        cur: Cur,
        pre: &mut Vec<Token>,
        steps: &mut u64,
        level: u32,
    ) -> bool {
        // Each scan in a scan is a nested step of the full machine, which cuts at `limits.nesting`.
        if self.step_depth + lists.nested + 1 >= self.cfg.limits.nesting {
            return false;
        }
        // Read at a command's head the token expands as read; read to be expanded, it is given
        // back first, which ends the lists it used up.
        let at = lists.events.len();
        if !std::mem::take(&mut lists.command) {
            lists.retire(cur);
        }
        // A macro call owes its records where it commits ([`Machine::fast_call`]); anything else
        // owes them now, before what it expands.
        let macro_call = matches!(kind, Kind::Macro(_));
        let owed = if macro_call { at } else { lists.owe(t, cur) };
        lists.nested += 1;
        let done = self.fast_expand_op(lists, kind, t, cur, pre, steps, level);
        lists.nested -= 1;
        // Given back, the full machine runs it next, after what its scan expanded: its record
        // stays in its place, and the full machine makes none ([`Machine::take_noted`]).
        match (done, lists.gave_back && lists.record) {
            (true, _) => {}
            (false, true) if !macro_call => lists.noted.extend(self.fast_sym(t).map(|s| (owed, s, t.span))),
            (false, true) => {}
            (false, false) => lists.undo(at),
        }
        done
    }

    #[allow(clippy::too_many_arguments)]
    fn fast_expand_op(
        &mut self,
        lists: &mut Lists,
        kind: &Kind,
        t: Token,
        cur: Cur,
        pre: &mut Vec<Token>,
        steps: &mut u64,
        level: u32,
    ) -> bool {
        match kind {
            Kind::After => {
                if level >= NESTING {
                    return false;
                }
                let Some((&a, c1)) = get(&lists.stack, cur) else { return false };
                let Some((&b, c2)) = get(&lists.stack, c1) else { return false };
                // An argument's brace count or an `\outer` name is the full machine's to see.
                if matches!(self.fast_kind(a), Kind::No)
                    && !matches!(a.tok, Tok::Chr(_, Catcode::Active))
                    && a.cs().is_none()
                {
                    return false;
                }
                match self.fast_kind(b) {
                    // tex.web § 368: `b` is read, then put back for its read to come.
                    Kind::Plain => {
                        *steps += 3;
                        lists.retire(c2);
                        pre.push(a);
                        self.fast_commit(lists, c1, pre);
                        true
                    }
                    Kind::No | Kind::Stores(_) => false,
                    kind => {
                        pre.push(a);
                        lists.held.push((a, Some(b)));
                        let done = self.fast_expand(lists, &kind, b, c2, pre, steps, level + 1);
                        lists.held.pop();
                        if done {
                            *steps += 2;
                            // `a` goes back in front of what `b` gave.
                            let top = lists.stack.len() - 1;
                            lists.retire(Cur { f: top, i: lists.stack[top].pos });
                        } else {
                            pre.pop();
                            // What gave itself back read past this `\expandafter`: it goes back in front.
                            if lists.gave_back {
                                lists.push(List::of(Toks::Own(vec![t, a])));
                            }
                        }
                        done
                    }
                }
            }
            Kind::Text(k) => self.fast_text(lists, *k, t, cur, pre, steps),
            Kind::Csname => self.fast_csname(lists, t, cur, pre, steps),
            Kind::The => self.fast_the(lists, t, cur, pre, steps),
            // It changes the open conditionals at once, which a scan around it could not take back.
            Kind::Cond(_) if lists.lone && lists.nested > level + 1 => false,
            Kind::Cond(p) => self.fast_conditional(lists, *p, t, cur, pre, steps),
            Kind::Macro(m) => {
                let mut flat = std::mem::take(&mut lists.flat);
                flat.clear();
                let done = self.fast_call(lists, m, t, cur, pre, steps, &mut flat);
                lists.flat = flat;
                done
            }
            Kind::Plain | Kind::Stores(_) | Kind::No => false,
        }
    }

    fn fast_conditional(
        &mut self,
        lists: &mut Lists,
        p: P,
        t: Token,
        cur: Cur,
        pre: &[Token],
        steps: &mut u64,
    ) -> bool {
        use crate::analysis::machine::{CondFrame, CondLimit, CondSite};
        // The conditional is read from a list ([`Machine::read`]): one that closes reaches into no file.
        self.last_file = None;
        let output = crate::engine::mode::group::OUTPUT;
        if self.env.nests().flatten().any(|n| n.code == Some(output))
            || self.conds.last().is_some_and(|c| c.many || c.dep)
        {
            return false;
        }
        // tex.web § 510: an `\else` or `\fi` met while a test reads its operands is the full
        // machine's (it inserts `\relax` there).
        if matches!(p, P::Fi | P::Else | P::Or) && self.testing.last() == Some(&self.conds.len()) {
            return false;
        }
        match p {
            P::Fi => {
                if self.conds.is_empty() {
                    return false;
                }
                *steps += 1;
                self.conditional_fi(t.span);
                self.fast_commit(lists, cur, pre);
                true
            }
            // An `\else` after a test's true arm, or an `\else` or `\or` after a case's arm: the rest
            // up to `\fi` is passed (§ 500).
            P::Else | P::Or => {
                self.note_conds(true);
                let ors = match self.conds.last().map(|c| c.limit) {
                    Some(CondLimit::Else) if p == P::Else => false,
                    Some(CondLimit::Or) => true,
                    _ => return false,
                };
                let Some((_, end, n, fi, align)) = self.fast_skip(&lists.stack, cur, Skip::Fi { ors }, lists.record)
                else {
                    return false;
                };
                *steps += n + 1;
                lists.align += align;
                // As [`Machine::conditional_else`] notes them.
                if let Some(at) = self.conds.last().map(|c| c.at).filter(|_| lists.record) {
                    self.note_cond_mark(at, t.span, false);
                    self.note_cond_mark(at, fi, true);
                }
                self.pop_conditional();
                self.fast_commit(lists, end, pre);
                true
            }
            P::If(Cond::Case) => self.fast_case(lists, t, cur, pre, steps),
            P::If(cond) => {
                let (holds, after, kind, read) = match cond {
                    Cond::True => (true, cur, 15, 0),
                    Cond::False => (false, cur, 16, 0),
                    Cond::Num | Cond::Odd | Cond::Chars | Cond::Catcodes | Cond::Defined | Cond::Csname => {
                        let Some(holds) = self.fast_operand_test(lists, cond, t, cur, steps) else { return false };
                        let top = lists.stack.len() - 1;
                        let kind = match cond {
                            Cond::Defined => 18,
                            Cond::Csname => 19,
                            Cond::Chars => 1,
                            Cond::Catcodes => 2,
                            Cond::Num => 3,
                            _ => 5,
                        };
                        (holds, Cur { f: top, i: lists.stack[top].pos }, kind, 0)
                    }
                    _ => {
                        let Some((&a, c1)) = get(&lists.stack, cur) else { return false };
                        let Some((&b, c2)) = get(&lists.stack, c1) else { return false };
                        if lists.record && (a.span.tag().is_some() || b.span.tag().is_some()) {
                            return false;
                        }
                        for x in [a, b] {
                            match x.tok {
                                Tok::Cs(s)
                                    if !self.out.interner.own(s)
                                        && !self.env.peek(s.0).is_some_and(|b| !b.certain || b.may.is_some()) => {}
                                Tok::Chr(c, cat)
                                    if cat != Catcode::Active && !crate::engine::tex::is_unknown_char(c) => {}
                                _ => return false,
                            }
                        }
                        let noexpanded = self.noexpanded.take();
                        // What of each meaning a package reads here is noted as the full machine notes it.
                        let (ma, mb) = self.untracked(|m| (m.ifx_meaning(a), m.ifx_meaning(b)));
                        // A font that may not exist is perhaps `\nullfont`: the full machine asks and leaves the test open.
                        let font = |m: &Meaning| matches!(m, Meaning::Primitive(P::FontIdent(f)) if *f > 0);
                        let same = (a.tok == b.tok).then_some(true).or_else(|| self.ifx_pair(&ma, &mb));
                        let Some(same) = same.filter(|_| !(font(&ma) || font(&mb))) else {
                            self.noexpanded = noexpanded;
                            return false;
                        };
                        if a.tok != b.tok {
                            self.note_compared([a, b], [&ma, &mb]);
                            if lists.record {
                                lists.events.extend([a, b].iter().filter_map(|x| x.cs()).map(Event::Tested));
                            }
                        }
                        lists.align += brace(&a) + brace(&b);
                        (same, c2, 13, 2)
                    }
                };
                let site = CondSite(self.stood_at(t.span));
                let frame = |limit| CondFrame { limit, dep: false, at: t.span, kind: Some(kind), many: false, site };
                let by = self.fast_sym(t).filter(|_| lists.record);
                if holds {
                    *steps += read + 1;
                    if let Some(by) = by {
                        self.note_conditional(by, t.span, Some(Some(0)));
                    }
                    self.note_test_gaps(t.span);
                    Rc::make_mut(&mut self.conds).push(frame(CondLimit::Else));
                    self.fast_commit(lists, after, pre);
                    return true;
                }
                let Some((found, end, n, mark, align)) = self.fast_skip(&lists.stack, after, Skip::Else, lists.record)
                else {
                    return false;
                };
                *steps += read + n + 1;
                lists.align += align;
                // As [`Machine::enter_arm`] notes a test's arm.
                if let Some(by) = by {
                    let fi = found != Found::Else;
                    self.note_conditional(by, t.span, Some((!fi).then_some(1)));
                    self.note_cond_mark(t.span, mark, fi);
                }
                if found == Found::Else {
                    self.note_test_gaps(t.span);
                    Rc::make_mut(&mut self.conds).push(frame(CondLimit::Fi));
                } else {
                    self.close_conditional(t.span);
                }
                self.fast_commit(lists, end, pre);
                true
            }
            _ => false,
        }
    }

    /// Appends to `flat` the tokens from `(f, i)` on, down the lists, until it holds `room`:
    /// where the copy stopped, and whether nothing is left.
    fn fast_flatten(
        stack: &[List],
        (mut f, mut i): (usize, usize),
        room: usize,
        flat: &mut Vec<Token>,
    ) -> (usize, usize, bool) {
        loop {
            let part = &stack[f].all()[i..];
            let n = part.len().min(room.saturating_sub(flat.len()));
            flat.extend_from_slice(&part[..n]);
            i += n;
            if n < part.len() || f == 0 {
                return (f, i, n == part.len());
            }
            (f, i) = (f - 1, stack[f - 1].pos);
        }
    }

    /// A call the full machine's recursion and loop checks ([`Machine::expand_macro`]) must see: one open here or in this run, or its site met again while source and assignments stand. Otherwise only one open deeper than any is left unwatched.
    fn fast_recursion(&self, lists: &Lists, sym: crate::engine::tex::Sym, span: Span) -> bool {
        let open = self.expanding.get(sym.0 as usize).map_or(0, |&n| usize::from(n))
            + lists.stack.iter().filter(|l| matches!(l.ends, End::Call(s) if s == sym)).count();
        if !lists.watched {
            return open > usize::from(self.limits.recursion_depth);
        }
        let progress = self.site_progress();
        let met = |e: &Event| matches!(e, Event::Call(t, ..) if t.span == span && t.cs() == Some(sym));
        open > 0
            || lists.events.iter().any(met)
            || self.expansion_sites.get(&(span, sym)).is_some_and(|site| site.progress == progress)
    }

    #[allow(clippy::too_many_arguments)]
    fn fast_call(
        &mut self,
        lists: &mut Lists,
        m: &Rc<MacroDef>,
        t: Token,
        cur: Cur,
        pre: &[Token],
        steps: &mut u64,
        flat: &mut Vec<Token>,
    ) -> bool {
        let Some(sym) = self.fast_sym(t) else { return false };
        let text = &m.parameter_text;
        if m.arg_spec.is_some()
            || text.brace_end
            || (lists.record && (self.call_hooked(sym, m) || self.fast_recursion(lists, sym, t.span)))
        {
            return false;
        }
        // `\@ifl@aded` and `\@expandtwoargs` are noted by name, an argument between `<` and `>` is typed.
        let angle = |i: &ParamItem| matches!(i, ParamItem::Lit(Tok::Chr('<', Catcode::Other)));
        if !text.items.is_empty()
            && (text.items.iter().any(angle) || matches!(self.name(sym), "@ifl@aded" | "@expandtwoargs" | "@nameuse"))
        {
            return false;
        }
        // The arguments: in the list at `cur`, else in a copy of the lists from there on.
        let mut cur = cur;
        while cur.i >= lists.stack[cur.f].all().len() && cur.f > 0 {
            cur = Cur { f: cur.f - 1, i: lists.stack[cur.f - 1].pos };
        }
        // Most arguments end soon: a short copy first, a long one where that does not hold them.
        const FLAT: [usize; 2] = [64, 1024];
        let direct = matched(text.items.as_slice(), &lists.stack[cur.f].all()[cur.i..]);
        let flattened = direct.is_none();
        let (arguments, read) = if flattened {
            drop(direct);
            if cur.f == 0 {
                return false;
            }
            // A match that ends at the copy's end may go on in what was not copied.
            let (mut from, mut rooms) = ((cur.f, cur.i), FLAT.into_iter());
            loop {
                let Some(room) = rooms.next() else { return false };
                let (f, i, all) = Self::fast_flatten(&lists.stack, from, room, flat);
                from = (f, i);
                match matched(text.items.as_slice(), flat) {
                    Some((arguments, read)) if read < flat.len() || all => break (arguments, read),
                    _ if all => return false,
                    _ => {}
                }
            }
        } else {
            direct.expect("matched")
        };
        let rest: &[Token] = if flattened { flat } else { &lists.stack[cur.f].all()[cur.i..] };
        // tex.web §§ 336, 392: an `\outer` macro and, in a call that is not `\long`, `\par` end the scan.
        // The read of each name checks it for `\outer`, a read of its kind ([`Env::is_outer`]).
        let record = lists.record;
        let concrete = |t: &Token| match t.tok {
            _ if record && t.span.tag().is_some() => false,
            Tok::Cs(s) => {
                let outer = match record {
                    true => self.env.is_outer(s),
                    false => matches!(self.env.peek(s.0).map(|b| &b.meaning), Some(Meaning::Macro(d)) if d.outer),
                };
                !self.out.interner.own(s) && !outer && (m.long || s != self.par)
            }
            Tok::Chr(c, _) => !crate::engine::tex::is_unknown_char(c),
            Tok::Param(_) => true,
        };
        // With them what the braces do to `align_state`, one pass over the tokens read.
        let mut align = 0;
        if !text.items.is_empty() && !rest[..read].iter().all(|t| (align += brace(t), concrete(t)).1) {
            return false;
        }
        let shared = arguments.iter().any(|a| a.len() >= SHARED_ARGUMENT);
        // The parameters in the text and how long it is with the arguments in their place.
        let (mut params, mut len) = (0, m.replacement_text.len());
        if !text.items.is_empty() {
            for t in m.replacement_text.iter() {
                if let Tok::Param(n) = t.tok {
                    params += 1;
                    len = len + arguments.get(n as usize - 1).map_or(1, |a| a.len()) - 1;
                }
            }
        }
        let handed = arguments.iter().map(|a| a.len()).max().unwrap_or(0);
        if shared || len > self.cfg.limits.expansion_tokens.saturating_add(handed.saturating_mul(params)) {
            return false;
        }
        // The same few bodies again with nothing read: TeX would go on forever. The full machine cuts it.
        let progress = self.loop_progress();
        if lists.ring.round(m.replacement_text.place(), progress, read) > self.limits.site_expansions {
            return false;
        }
        *steps += read as u64 + 1;
        lists.align += align;
        if lists.record {
            let first = arguments.first().and_then(|a| a.first()).map(|t| t.span);
            let more = lists.more(cur, read);
            lists.events.push(Event::Call(t, first, more));
        }
        let end = if flattened {
            let (mut f, mut i, mut left) = (cur.f, cur.i, read);
            loop {
                let here = lists.stack[f].all().len() - i;
                if left <= here || f == 0 {
                    break Cur { f, i: i + left };
                }
                left -= here;
                (f, i) = (f - 1, lists.stack[f - 1].pos);
            }
        } else {
            Cur { f: cur.f, i: cur.i + read }
        };
        // In a document what `\expandafter` put in front is no part of the call's text: the call
        // ends with its own text ([`Machine::push_parts`]).
        let (pre, before) = if lists.record { (&[][..], pre) } else { (pre, &[][..]) };
        if params == 0 && pre.is_empty() {
            drop(arguments);
            lists.cut(end);
            let body = Toks::Shared(m.replacement_text.rc());
            lists.open(sym, body);
            lists.push_own(before);
            return true;
        }
        let mut out = lists.pool.pop().unwrap_or_default();
        out.reserve(pre.len() + len);
        out.extend_from_slice(pre);
        // The text between two parameters is copied as one piece.
        let (body, mut from) = (&m.replacement_text[..], 0);
        for (i, t) in body.iter().enumerate().filter(|_| params > 0) {
            if let Tok::Param(n) = t.tok
                && (n as usize) <= arguments.len()
            {
                out.extend_from_slice(&body[from..i]);
                out.extend_from_slice(arguments[n as usize - 1]);
                from = i + 1;
            }
        }
        out.extend_from_slice(&body[from..]);
        drop(arguments);
        lists.cut(end);
        lists.open(sym, Toks::Own(out));
        lists.push_own(before);
        true
    }

    /// The text skipped from `cur` to this level's `\fi` (tex.web § 494), or to its `\else` unless `fi_only`: whether it was an `\else`, the place behind it, and the tokens passed. `log`: each name passed is read as skipped text reads it ([`Env::skip_prim`]).
    fn fast_skip(&self, stack: &[List], mut cur: Cur, mode: Skip, log: bool) -> Option<(Found, Cur, u64, Span, i64)> {
        let (mut depth, mut n, mut align) = (0u32, 0u64, 0i64);
        let mut ors = match mode {
            Skip::Case(k) => k,
            _ => 0,
        };
        let mut list = stack[cur.f].all();
        loop {
            let Some(&t) = list.get(cur.i) else {
                cur = Cur { f: cur.f.checked_sub(1)?, i: 0 };
                (cur.i, list) = (stack[cur.f].pos, stack[cur.f].all());
                continue;
            };
            (cur.i, n) = (cur.i + 1, n + 1);
            if log && t.span.tag().is_some() {
                return None;
            }
            match t.tok {
                Tok::Cs(s) => {
                    if self.out.interner.own(s) {
                        return None;
                    }
                    // It looks for `\outer` too, the same read ([`Env::is_outer`]).
                    if log {
                        self.env.skip_prim(s);
                    }
                    let Some(b) = self.env.peek(s.0) else {
                        if self.kind_open(t, s) {
                            return None;
                        }
                        continue;
                    };
                    if !b.certain || b.may.is_some() {
                        return None;
                    }
                    match &b.meaning {
                        Meaning::Primitive(P::If(_)) => depth += 1,
                        Meaning::Primitive(P::Fi) if depth == 0 => return Some((Found::Fi, cur, n, t.span, align)),
                        Meaning::Primitive(P::Fi) => depth -= 1,
                        Meaning::Primitive(P::Else) if depth == 0 && !matches!(mode, Skip::Fi { .. }) => {
                            return Some((Found::Else, cur, n, t.span, align));
                        }
                        // § 509: the case's arms are counted by `\or`; after an arm is taken they are passed.
                        Meaning::Primitive(P::Or) if depth == 0 => match mode {
                            Skip::Case(_) if ors > 1 => ors -= 1,
                            Skip::Case(_) => return Some((Found::Or, cur, n, t.span, align)),
                            Skip::Fi { ors: true } => {}
                            _ => return None,
                        },
                        Meaning::Primitive(P::SkipCrossing { .. }) | Meaning::Unknown => return None,
                        Meaning::Macro(m) if m.outer => return None,
                        _ => {}
                    }
                }
                Tok::Chr(c, cat) if cat != Catcode::Active && !crate::engine::tex::is_unknown_char(c) => {
                    align += brace(&t);
                }
                Tok::Param(_) => {}
                _ => return None,
            }
        }
    }

    /// Everything before `end` is read; `pre` is what stands there now.
    fn fast_commit(&mut self, lists: &mut Lists, end: Cur, pre: &[Token]) {
        lists.cut(end);
        lists.push_own(pre);
    }

    /// `\number` or `\romannumeral` at `t`: their digits, as the full machine spells them (tex.web § 470).
    fn fast_text(&mut self, lists: &mut Lists, k: TextOf, t: Token, cur: Cur, pre: &[Token], steps: &mut u64) -> bool {
        match k {
            TextOf::String => return self.fast_string(lists, t, cur, pre, steps),
            TextOf::Detokenize => return self.fast_detokenize(lists, t, cur, pre, steps),
            _ => {}
        }
        self.fast_replace(lists, t, cur, pre, steps, |m, lists, steps, taken| {
            let n = m.fast_int(lists, steps, taken)?;
            let text = if k == TextOf::Roman { crate::engine::exec::roman(n) } else { n.to_string() };
            Some(m.text_tokens(&text, t.span))
        })
    }

    /// Replaces `t` and what `read` reads after it with the tokens it makes; `None` gives it all back.
    #[inline]
    fn fast_replace(
        &mut self,
        lists: &mut Lists,
        t: Token,
        cur: Cur,
        pre: &[Token],
        steps: &mut u64,
        read: impl FnOnce(&mut Self, &mut Lists, &mut u64, &mut Taken) -> Option<Vec<Token>>,
    ) -> bool {
        lists.cut(cur);
        *steps += 1;
        let mut taken = lists.taken();
        let Some(made) = read(self, lists, steps, &mut taken) else {
            return self.fast_give_back(lists, t, taken, steps);
        };
        lists.recycle(taken.toks);
        lists.push_made(pre, &made);
        true
    }

    /// `\string` at `t` (tex.web § 472): the characters of the next token, read unexpanded. A name
    /// of satex's own, an unknown `\escapechar` and `\csstring` are the full machine's.
    fn fast_string(&mut self, lists: &mut Lists, t: Token, cur: Cur, pre: &[Token], steps: &mut u64) -> bool {
        let Some((&x, end)) = get(&lists.stack, cur) else { return false };
        let Some(by) = self.fast_sym(t) else { return false };
        let text = match x.tok {
            Tok::Cs(sym) if !self.out.interner.own(sym) && self.name(self.env.identity(by)) != "csstring" => {
                let Some(escape) = self.escape_state() else { return false };
                let name = crate::engine::tex::printed_name(self.name(sym));
                // tex.web § 263: the empty name prints as `\csname\endcsname`, the full machine's.
                if name.is_empty() {
                    return false;
                }
                escape.into_iter().chain(name.chars()).collect()
            }
            Tok::Chr(c, _) if !crate::engine::tex::is_unknown_char(c) => c.to_string(),
            _ => return false,
        };
        *steps += 2;
        lists.align += brace(&x);
        let made = self.text_tokens(&text, x.span);
        lists.cut(end);
        lists.push_made(pre, &made);
        true
    }

    /// `\detokenize` at `t` (tex.web § 1370): the characters of a braced text.
    fn fast_detokenize(&mut self, lists: &mut Lists, t: Token, cur: Cur, pre: &[Token], steps: &mut u64) -> bool {
        self.fast_replace(lists, t, cur, pre, steps, |m, lists, steps, taken| {
            let (body, close) = m.fast_general_text(lists, steps, taken)?;
            let tokens = m.detokenized(&body, t.span);
            if tokens.is_none() {
                taken.toks.extend(body);
                taken.toks.push(close);
            }
            tokens
        })
    }

    /// A ⟨general text⟩: after filler read with expansion (tex.web § 403), the braced text, which
    /// lies whole and concrete in the lists, and its `}`. Read for good, not in `taken`.
    fn fast_general_text(
        &mut self,
        lists: &mut Lists,
        steps: &mut u64,
        taken: &mut Taken,
    ) -> Option<(Vec<Token>, Token)> {
        loop {
            match self.fast_read(lists, steps, taken)? {
                Token { tok: Tok::Chr(_, Catcode::Space), .. } => {}
                Token { tok: Tok::Chr(c, Catcode::Begin), .. } if !crate::engine::tex::is_unknown_char(c) => break,
                x if matches!(self.fast_meaning(x), Some(Meaning::Primitive(P::Relax))) => {}
                _ => return None,
            }
        }
        let top = lists.stack.len() - 1;
        let (mut at, mut depth, mut body) = (Cur { f: top, i: lists.stack[top].pos }, 0usize, Vec::new());
        let (close, end) = loop {
            let (&x, next) = get(&lists.stack, at)?;
            let plain = match x.tok {
                _ if lists.record && x.span.tag().is_some() => false,
                Tok::Chr(c, _) => !crate::engine::tex::is_unknown_char(c),
                // tex.web § 336: an `\outer` macro in a text being absorbed is an error.
                Tok::Cs(s) => {
                    let outer = match self.unrecorded {
                        true => matches!(self.env.peek(s.0).map(|b| &b.meaning), Some(Meaning::Macro(d)) if d.outer),
                        false => self.env.is_outer(s),
                    };
                    !self.out.interner.own(s) && !outer
                }
                Tok::Param(_) => false,
            };
            if !plain || body.len() + 1 >= self.cfg.limits.held_tokens {
                return None;
            }
            match x.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) if depth == 0 => break (x, next),
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ => {}
            }
            body.push(x);
            at = next;
        };
        // The text's braces balance: only its closing one is left to count.
        *steps += body.len() as u64 + 1;
        lists.align -= 1;
        lists.cut(end);
        Some((body, close))
    }

    /// `\csname` at `t` (tex.web § 372): characters up to `\endcsname`, read with expansion; what it
    /// leaves is the full machine's ([`Machine::finish_csname`]).
    fn fast_csname(&mut self, lists: &mut Lists, t: Token, cur: Cur, pre: &[Token], steps: &mut u64) -> bool {
        lists.cut(cur);
        *steps += 1;
        let mut taken = lists.taken();
        let Some((name, at, files, written_from)) = self.fast_name(lists, steps, &mut taken) else {
            return self.fast_give_back(lists, t, taken, steps);
        };
        let made = if lists.record {
            // Behind `\ifx` the token after it says what the name is for: perhaps the full machine's to read.
            let top = lists.stack.len() - 1;
            let next = get(&lists.stack, Cur { f: top, i: lists.stack[top].pos }).map(|(t, _)| *t);
            let held = lists.held.last().or(self.held.last()).map(|h| h.0);
            if next.is_none() && held.is_some_and(|h| matches!(self.fast_kind(h), Kind::Cond(P::If(Cond::IfX)))) {
                return self.fast_give_back(lists, t, taken, steps);
            }
            // Its notes wait for their place among the records, what it assigns with them. Given back here
            // it would belong to no call: its last token may end the text of the call that writes it.
            let sym = self.intern(&name);
            lists.assigns |= !self.surely_bound(sym);
            let formed = Formed { name, at, files, written_from, span: t.span, next, held: lists.held.clone() };
            lists.events.push(Event::Formed(Box::new(formed)));
            Token::new(Tok::Cs(sym), at.unwrap_or(t.span))
        } else {
            self.name_slot = written_from.zip(at);
            self.finish_csname(Ok(name), at.unwrap_or(t.span), files, None, t.span, None)
                .expect("a whole name leaves its token")
        };
        lists.recycle(taken.toks);
        lists.push_made(pre, &[made]);
        true
    }

    /// Whether `sym` surely has one meaning, so that a `\csname` which forms it assigns nothing.
    fn surely_bound(&self, sym: crate::engine::tex::Sym) -> bool {
        let open = |m: &Meaning| matches!(m, Meaning::Undefined | Meaning::Unknown);
        self.env.peek(sym.0).is_some_and(|b| b.certain && b.may.is_none() && !open(&b.meaning))
    }

    /// A test that reads operands at `t`: `\ifnum`, `\ifodd`, `\if`, `\ifcat`. `None`: given back whole.
    fn fast_operand_test(
        &mut self,
        lists: &mut Lists,
        cond: Cond,
        t: Token,
        cur: Cur,
        steps: &mut u64,
    ) -> Option<bool> {
        lists.cut(cur);
        *steps += 1;
        let mut taken = lists.taken();
        lists.testing += 1;
        let mut tested = None;
        // The name one side of a number test was, and the test it decided.
        let (mut named, mut test) = (None, None);
        let holds = (|| {
            match cond {
                // e-TeX: the next token unexpanded, defined unless its meaning is undefined.
                Cond::Defined => {
                    let top = lists.stack.len() - 1;
                    let (&x, at) = get(&lists.stack, Cur { f: top, i: lists.stack[top].pos })?;
                    let sym = self.fast_sym(x)?;
                    if sym == self.unknown || self.is_unknown_name(sym) {
                        return None;
                    }
                    lists.cut(at);
                    *steps += 1;
                    taken.toks.push(x);
                    tested = Some(sym);
                    return self.defined_unsplit(sym);
                }
                // e-TeX: a name read as `\csname` reads it, looked up (the full machine interns it too).
                Cond::Csname => {
                    let (name, ..) = self.fast_name(lists, steps, &mut taken)?;
                    crate::analysis::observe::tested(self, &name, Span::default());
                    let sym = self.intern(&name);
                    self.note_named(sym);
                    tested = Some(sym);
                    return self.defined_unsplit(sym);
                }
                _ => {}
            }
            if matches!(cond, Cond::Chars | Cond::Catcodes) {
                // § 506: each operand a character (code, category), or a control sequence: `\let` to a
                // character is that character, any other is (256, relax).
                let mut operand = || -> Option<(u32, u8)> {
                    let x = match self.fast_read(lists, steps, &mut taken) {
                        Some(x) => x,
                        None => self.fast_bare(lists, steps, &mut taken)?,
                    };
                    match x.tok {
                        Tok::Chr(c, cat) if cat != Catcode::Active => Some((u32::from(c), cat as u8)),
                        Tok::Cs(_) => match self.fast_meaning(x)? {
                            Meaning::Char(c, cat) if *cat != Catcode::Active => Some((u32::from(*c), *cat as u8)),
                            Meaning::Char(..) => None,
                            _ => Some((256, u8::MAX)),
                        },
                        _ => None,
                    }
                };
                let (a, b) = (operand()?, operand()?);
                return Some(if cond == Cond::Chars { a.0 == b.0 } else { a.1 == b.1 });
            }
            // A side that is one name's digits: its reads are the test's ([`Env::tested`]).
            let left = (cond == Cond::Num).then(|| self.fast_named_side(lists, false)).flatten();
            self.env.testing.set(left.map(|(s, _)| s.0));
            named = left.map(|(s, _)| s);
            let a = self.fast_int(lists, steps, &mut taken);
            self.env.testing.set(None);
            let a = a?;
            if cond == Cond::Odd {
                self.note_numbers(t.span, a, 0);
                return Some(a % 2 != 0);
            }
            // tex.web § 503: the relation after spaces.
            let rel = match self.fast_nonspace(lists, steps, &mut taken)?.tok {
                Tok::Chr(c @ ('<' | '=' | '>'), Catcode::Other) => c,
                _ => return None,
            };
            let right = (cond == Cond::Num && left.is_none()).then(|| self.fast_named_side(lists, true)).flatten();
            self.env.testing.set(right.map(|(s, _)| s.0));
            named = named.or(right.map(|(s, _)| s));
            let b = self.fast_int(lists, steps, &mut taken);
            self.env.testing.set(None);
            let b = b?;
            self.note_numbers(t.span, a, b);
            let holds = match rel {
                '<' => a < b,
                '=' => a == b,
                _ => a > b,
            };
            test = match (left, right) {
                (Some((_, n)), _) if n == a => Some((rel, b, true, holds)),
                (None, Some((_, n))) if n == b => Some((rel, a, false, holds)),
                _ => None,
            };
            Some(holds)
        })();
        lists.testing -= 1;
        // A false test skips its text: what the tier cannot skip leaves the whole test to the full
        // machine, operands and all (they are read already).
        let top = lists.stack.len() - 1;
        let holds = holds.filter(|&h| {
            h || self.fast_skip(&lists.stack, Cur { f: top, i: lists.stack[top].pos }, Skip::Else, false).is_some()
        });
        if let Some(sym) = named {
            self.env.tested_as(sym, test.filter(|_| holds.is_some()));
        }
        match holds {
            None => _ = self.fast_give_back(lists, t, taken, steps),
            // the test's own step is the caller's, as for `\iftrue`
            Some(_) => {
                *steps -= 1;
                lists.recycle(taken.toks);
                lists.events.extend(tested.filter(|_| lists.record).map(Event::Tested));
            }
        }
        holds
    }

    /// The token after a `\noexpand` read next, as it stands (tex.web §§ 367, 506). `None`: anything else is next.
    fn fast_bare(&mut self, lists: &mut Lists, steps: &mut u64, taken: &mut Taken) -> Option<Token> {
        let top = lists.stack.len() - 1;
        let (&op, at) = get(&lists.stack, Cur { f: top, i: lists.stack[top].pos })?;
        let Meaning::Primitive(P::NoExpand) = self.fast_meaning(op)? else { return None };
        let (&x, end) = get(&lists.stack, at)?;
        let plain = match x.tok {
            Tok::Chr(c, cat) => cat != Catcode::Active && !crate::engine::tex::is_unknown_char(c),
            Tok::Cs(s) => !self.out.interner.own(s),
            _ => false,
        };
        if !plain || x.span.tag().is_some() {
            return None;
        }
        lists.cut(end);
        *steps += 2;
        lists.align += brace(&x);
        taken.toks.extend([op, x]);
        Some(x)
    }

    /// Puts `op` and what its scan read back in front, and takes back their steps: the full machine
    /// reads them again. What the scan expanded stays expanded, as TeX had it.
    fn fast_give_back(&mut self, lists: &mut Lists, op: Token, taken: Taken, steps: &mut u64) -> bool {
        let Taken { toks: mut taken, again } = taken;
        *steps -= 1 + taken.len() as u64 + again;
        lists.align -= taken.iter().map(brace).sum::<i64>();
        taken.insert(0, op);
        lists.push(List::of(Toks::Own(taken)));
        lists.gave_back = true;
        false
    }

    /// The next token [`Machine::fast_read`] gives that is no space.
    fn fast_nonspace(&mut self, lists: &mut Lists, steps: &mut u64, taken: &mut Taken) -> Option<Token> {
        loop {
            match self.fast_read(lists, steps, taken)? {
                t if self.is_spacer(t) => continue,
                t => return Some(t),
            }
        }
    }

    /// The next token as `get_x_token` reads it: the tier expands what it handles, and gives up
    /// (`None`) at anything else that expands or is unknown. The token is taken.
    fn fast_read(&mut self, lists: &mut Lists, steps: &mut u64, taken: &mut Taken) -> Option<Token> {
        let (t, cur) = self.fast_reach(lists, steps)?;
        // A name that does not expand is read for its meaning, as `get_x_token` reads it:
        // what ends a number may lie in text a false test then skips.
        if lists.record
            && matches!(self.fast_kind(t), Kind::Plain)
            && let Some(s) = self.fast_sym(t)
        {
            self.env.read_meaning(s);
        }
        lists.cut(cur);
        *steps += 1;
        lists.align += brace(&t);
        taken.toks.push(t);
        Some(t)
    }

    /// [`Machine::named_side`] of the tokens ahead in the tier's lists. Nothing is read.
    fn fast_named_side(&self, lists: &Lists, last: bool) -> Option<(crate::engine::tex::Sym, i64)> {
        let top = lists.stack.len() - 1;
        let mut at = Cur { f: top, i: lists.stack[top].pos };
        let ahead = std::iter::from_fn(|| {
            let (&t, next) = get(&lists.stack, at)?;
            at = next;
            Some(t)
        });
        self.named_side(ahead, last)
    }

    /// [`Machine::named_side`] of the tokens ahead in the list on top of the input.
    pub(crate) fn named_side_ahead(&self, last: bool) -> Option<(crate::engine::tex::Sym, i64)> {
        let Some(Frame::Tokens { toks, pos, .. }) = self.input.last() else { return None };
        self.named_side(toks.get(*pos..).unwrap_or_default().iter().copied(), last)
    }

    /// The name and number where the side of a number test that `ahead` begins is one macro of digits and nothing
    /// else ([`crate::engine::env::Env::digits_of`]), `\numexpr` before it or not: the relation follows it, or
    /// `\relax` (the `last` side: only that).
    fn named_side(&self, mut ahead: impl Iterator<Item = Token>, last: bool) -> Option<(crate::engine::tex::Sym, i64)> {
        let meaning = |t: Token| self.env.peek(t.cs()?.0).filter(|b| b.certain && b.may.is_none()).map(|b| &b.meaning);
        let first = ahead.next()?;
        let wrapped = matches!(meaning(first), Some(Meaning::Primitive(P::Expr(RegKind::Count))));
        let sym = if wrapped { ahead.next()? } else { first }.cs()?;
        let n = self.env.digits_of(sym)?;
        let end = ahead.next()?;
        let relax = matches!(meaning(end), Some(Meaning::Primitive(P::Relax)));
        let relation = matches!(end.tok, Tok::Chr('<' | '=' | '>', Catcode::Other));
        (if last { relax } else { relation || wrapped && relax }).then_some((sym, n))
    }

    /// [`Machine::fast_read`] with the token left in its list, and the place behind it.
    fn fast_reach(&mut self, lists: &mut Lists, steps: &mut u64) -> Option<(Token, Cur)> {
        while !lists.assigns {
            let top = lists.stack.len() - 1;
            let (&t, cur) = get(&lists.stack, Cur { f: top, i: lists.stack[top].pos })?;
            match self.fast_kind(t) {
                Kind::Plain => return Some((t, cur)),
                // TeX pushed the test's conditional before its operands (§ 498): one opened or closed
                // while they are read is the full machine's to place.
                Kind::Cond(_) if lists.testing > 0 => return None,
                // `\numexpr` is read where a number is: the caller looks at it.
                Kind::No if matches!(self.fast_meaning(t), Some(Meaning::Primitive(P::Expr(RegKind::Count)))) => {
                    return Some((t, cur));
                }
                Kind::No | Kind::Stores(_) => return None,
                kind => {
                    let mut pre = Vec::new();
                    if !self.fast_expand(lists, &kind, t, cur, &mut pre, steps, 0) {
                        return None;
                    }
                }
            }
        }
        None
    }

    /// The meaning of `t` as TeX code reads it: in a document the read is logged ([`Env::read_meaning`]).
    fn fast_meaning(&self, t: Token) -> Option<&Meaning> {
        let s = self.fast_sym(t)?;
        let b = if self.unrecorded { self.env.peek(s.0) } else { self.env.read_meaning(s) };
        b.filter(|b| b.certain && b.may.is_none()).map(|b| &b.meaning)
    }

    /// Whether a read of the register `storage` is an expression over the leaves of the load being
    /// recorded, the full machine's to keep ([`Env::scanning`]).
    fn kept_symbolic(&self, storage: crate::engine::tex::Sym) -> bool {
        let constant = |m: &Meaning| matches!(m, Meaning::Register(k, _) if k.is_constant());
        self.env.symbolic() && !self.env.peek(storage.0).is_some_and(|b| constant(&b.meaning))
    }

    /// The register `storage`'s binding as TeX code reads its value, logged in a document ([`Env::read_value`]).
    fn fast_value(&self, storage: crate::engine::tex::Sym) -> Option<&crate::engine::env::Binding> {
        let b = if self.unrecorded { self.env.peek(storage.0) } else { self.env.read_value(storage) };
        b.filter(|b| b.certain && b.may.is_none())
    }

    /// Gives the token just read back: it is read again, so its step stands, as the full machine counts
    /// it. A scan given back whole takes it back ([`Taken`]).
    fn fast_unread(&mut self, lists: &mut Lists, t: Token, taken: &mut Taken) {
        taken.toks.pop();
        taken.again += 1;
        lists.align -= brace(&t);
        // In a kernel build, where nobody sees the lists, the list on top steps back over the token
        // it gave last (or one just like it): no list of its own for what ends each number.
        match lists.stack.last_mut() {
            Some(top) if !lists.record && top.gave_last(&t) => top.pos -= 1,
            _ => lists.push_own(&[t]),
        }
    }

    /// ⟨number⟩ (tex.web §§ 440-445): signs, then decimal digits, a `` ` `` character code, a count
    /// register, a `\chardef` constant or `\numexpr`. `None` where any part is something else.
    fn fast_int(&mut self, lists: &mut Lists, steps: &mut u64, taken: &mut Taken) -> Option<i64> {
        let mut negative = false;
        let t = loop {
            match self.fast_read(lists, steps, taken)? {
                t if self.is_spacer(t) => continue,
                Token { tok: Tok::Chr('+', Catcode::Other), .. } => continue,
                Token { tok: Tok::Chr('-', Catcode::Other), .. } => negative = !negative,
                t => break t,
            }
        };
        // What the number's first token is read as ([`Machine::scan_int`]).
        if lists.record {
            lists.events.push(Event::Scans(t, "number"));
        }
        // § 442: `'` octal, `"` hexadecimal digits (`A`-`F` of category 11 or 12).
        let radix = match t.tok {
            Tok::Chr('\'', Catcode::Other) => Some(8),
            Tok::Chr('"', Catcode::Other) => Some(16),
            _ => None,
        };
        if let Some(radix) = radix {
            let digit = |x: &Token| match x.tok {
                Tok::Chr(d, Catcode::Other) if d.is_ascii_digit() => d.to_digit(10).filter(|&v| v < radix),
                Tok::Chr(d @ 'A'..='F', Catcode::Other | Catcode::Letter) if radix == 16 => d.to_digit(16),
                _ => None,
            };
            let mut n: Option<i64> = None;
            loop {
                let x = self.fast_read(lists, steps, taken)?;
                match digit(&x) {
                    Some(v) => {
                        let m = n.unwrap_or(0) * i64::from(radix) + i64::from(v);
                        if m > WORD {
                            return None;
                        }
                        n = Some(m);
                    }
                    // § 443: one space after the digits is theirs; no digit at all is "Missing number".
                    None if n.is_some() && self.is_spacer(x) => break,
                    None if n.is_some() => {
                        self.fast_unread(lists, x, taken);
                        break;
                    }
                    None => return None,
                }
            }
            let n = n?;
            return Some(if negative { -n } else { n });
        }
        let n = match t.tok {
            Tok::Chr(d @ '0'..='9', Catcode::Other) => {
                let mut n = i64::from(d as u8 - b'0');
                loop {
                    match self.fast_read(lists, steps, taken)? {
                        Token { tok: Tok::Chr(d @ '0'..='9', Catcode::Other), .. } => {
                            n = n * 10 + i64::from(d as u8 - b'0');
                            if n > WORD {
                                return None;
                            }
                        }
                        // § 443: one space after the digits is theirs.
                        x if self.is_spacer(x) => break,
                        x => {
                            self.fast_unread(lists, x, taken);
                            break;
                        }
                    }
                }
                n
            }
            Tok::Chr('`', Catcode::Other) => {
                // § 442: the next token unexpanded, then one optional space.
                let top = lists.stack.len() - 1;
                let (&c, cur) = get(&lists.stack, Cur { f: top, i: lists.stack[top].pos })?;
                let code = match c.tok {
                    // § 442: a brace here leaves `align_state` as it was (read, then compensated)
                    // any character token gives its code, an active one too (§ 442)
                    Tok::Chr(ch, cat) if !cat.is_kanji() && !crate::engine::tex::is_unknown_char(ch) => ch,
                    Tok::Cs(s) if !self.out.interner.own(s) => {
                        let name = crate::engine::tex::printed_name(self.out.interner.name(s));
                        let mut chars = name.chars();
                        match (chars.next(), chars.next()) {
                            (Some(ch), None) if ch <= '\u{FF}' || !crate::engine::source::reads_kanji() => ch,
                            _ => return None,
                        }
                    }
                    _ => return None,
                };
                lists.cut(cur);
                *steps += 1;
                taken.toks.push(c);
                match self.fast_read(lists, steps, taken)? {
                    x if self.is_spacer(x) => {}
                    x => self.fast_unread(lists, x, taken),
                }
                i64::from(u32::from(code))
            }
            _ if self.fast_sym(t).is_some() => match self.fast_meaning(t)?.clone() {
                Meaning::Register(RegKind::Count | RegKind::Char | RegKind::MathChar, _) => {
                    let storage = self.fast_register(lists, t, t.span)?;
                    self.fast_value(storage)?.value.as_int()?
                }
                Meaning::Primitive(P::Expr(RegKind::Count)) => self.fast_numexpr(lists, steps, taken)?,
                // `\count` and a ⟨number⟩ (tex.web § 413): a register that already has a name.
                Meaning::Primitive(P::Register(RegKind::Count)) if !self.building_kernel => {
                    self.fast_count(lists, t.span, steps, taken)?
                }
                // `\fontdimen`, a ⟨number⟩ and a font's identifier (§ 578), where it was assigned.
                Meaning::Primitive(P::FontParam(FontParam::Dimen)) if !self.building_kernel => {
                    let k = self.fast_int(lists, steps, taken)?;
                    let font = self.fast_nonspace(lists, steps, taken)?;
                    let &Meaning::Primitive(P::FontIdent(font)) = self.fast_meaning(font)? else { return None };
                    self.assigned_font_dimen(font, u32::try_from(k).ok()?)?.as_int()?
                }
                _ => return None,
            },
            _ => return None,
        };
        Some(if negative { -n } else { n })
    }

    /// Where a register name's value lives, its read as the full machine refers to it: the name,
    /// and the numbered register it stands for.
    /// `at`: where the read stands, the operand's place in a number, `\the`'s for `\the`.
    fn fast_register(&mut self, lists: &mut Lists, t: Token, at: Span) -> Option<crate::engine::tex::Sym> {
        let sym = self.fast_sym(t)?;
        let storage = self.storage(sym);
        if self.kept_symbolic(storage) {
            return None;
        }
        lists.refer(sym, at);
        if storage != sym {
            lists.refer(storage, at);
        }
        Some(storage)
    }

    /// The count register a ⟨number⟩ after `\count` at `at` names (tex.web § 413): one that has a name already.
    fn fast_count(&mut self, lists: &mut Lists, at: Span, steps: &mut u64, taken: &mut Taken) -> Option<i64> {
        let index = self.fast_int(lists, steps, taken)?;
        if !(0..=32767).contains(&index) || !self.out.interner.registered(RegKind::Count.as_str(), index) {
            return None;
        }
        let storage = self.register_sym(RegKind::Count, index);
        if self.kept_symbolic(storage) {
            return None;
        }
        lists.refer(storage, at);
        self.fast_value(storage)?.value.as_int()
    }

    /// `\numexpr` (e-TeX § 3.5): terms of factors, `*` and `/` rounding, ended by an optional `\relax`.
    fn fast_numexpr(&mut self, lists: &mut Lists, steps: &mut u64, taken: &mut Taken) -> Option<i64> {
        let (n, end) = self.fast_expr(lists, steps, taken, 0)?;
        if !matches!(self.fast_meaning(end), Some(Meaning::Primitive(P::Relax))) {
            self.fast_unread(lists, end, taken);
        }
        Some(n)
    }

    /// An expression and the token that ends it, read once as e-TeX reads it.
    fn fast_expr(&mut self, lists: &mut Lists, steps: &mut u64, taken: &mut Taken, depth: u32) -> Option<(i64, Token)> {
        if depth > NESTING {
            return None;
        }
        let mut sum: i128 = 0;
        let mut add = 1i128;
        loop {
            // A term: factors joined by `*` and `/`, each step within a word.
            let mut term = i128::from(self.fast_factor(lists, steps, taken, depth)?);
            let op = loop {
                let op = self.fast_nonspace(lists, steps, taken)?;
                match op.tok {
                    Tok::Chr('*', Catcode::Other) => term *= i128::from(self.fast_factor(lists, steps, taken, depth)?),
                    Tok::Chr('/', Catcode::Other) => {
                        let d = i128::from(self.fast_factor(lists, steps, taken, depth)?);
                        if d == 0 {
                            return None;
                        }
                        // rounded, halves away from zero
                        let q = (2 * term.abs() + d.abs()) / (2 * d.abs());
                        term = if (term < 0) != (d < 0) { -q } else { q };
                    }
                    _ => break op,
                }
                if term.abs() > i128::from(WORD) {
                    return None;
                }
            };
            sum += add * term;
            if sum.abs() > i128::from(WORD) {
                return None;
            }
            match op.tok {
                Tok::Chr('+', Catcode::Other) => add = 1,
                Tok::Chr('-', Catcode::Other) => add = -1,
                _ => return Some((sum as i64, op)),
            }
        }
    }

    /// A factor: a number, or an expression in parentheses (signs before either).
    fn fast_factor(&mut self, lists: &mut Lists, steps: &mut u64, taken: &mut Taken, depth: u32) -> Option<i64> {
        let (mut negative, mut signed) = (false, false);
        loop {
            let t = self.fast_read(lists, steps, taken)?;
            match t.tok {
                _ if self.is_spacer(t) => {}
                Tok::Chr('-', Catcode::Other) => (negative, signed) = (!negative, true),
                Tok::Chr('+', Catcode::Other) => signed = true,
                // e-TeX: a sign belongs to a number, so `-(` is "Missing number", the full machine's.
                Tok::Chr('(', Catcode::Other) if signed => return None,
                Tok::Chr('(', Catcode::Other) => {
                    let (n, end) = self.fast_expr(lists, steps, taken, depth + 1)?;
                    if !matches!(end.tok, Tok::Chr(')', Catcode::Other)) {
                        return None;
                    }
                    return Some(if negative { -n } else { n });
                }
                _ => {
                    self.fast_unread(lists, t, taken);
                    let n = self.fast_int(lists, steps, taken)?;
                    return Some(if negative { -n } else { n });
                }
            }
        }
    }

    /// `\the` at `t` (tex.web § 465): the digits of a count register, a `\chardef` constant or
    /// `\numexpr`, or a token register's tokens. Anything else is the full machine's.
    fn fast_the(&mut self, lists: &mut Lists, t: Token, cur: Cur, pre: &[Token], steps: &mut u64) -> bool {
        self.fast_replace(lists, t, cur, pre, steps, |m, lists, steps, taken| m.fast_the_text(lists, t, steps, taken))
    }

    /// Whether [`Machine::fast_the_text`] may print the quantity `t` names: a register's value is known.
    fn fast_prints(&mut self, t: Token) -> bool {
        use crate::engine::value::Value;
        let Some(sym) = self.fast_sym(t) else { return false };
        let kind = match self.env.peek(sym.0).map(|b| &b.meaning) {
            Some(Meaning::Register(kind, _)) => *kind,
            Some(Meaning::Primitive(p)) => return matches!(p, P::Expr(RegKind::Count) | P::Register(RegKind::Count)),
            _ => return false,
        };
        let storage = self.storage(sym);
        !self.kept_symbolic(storage)
            && self.env.peek(storage.0).is_some_and(|b| {
                let printed = match kind {
                    RegKind::Count | RegKind::Char | RegKind::MathChar => b.value.as_int().is_some(),
                    RegKind::Toks => matches!(b.value, Value::Toks(_)),
                    _ => false,
                };
                printed && b.certain && b.may.is_none()
            })
    }

    /// What `\the` at `t` yields, its operand read.
    fn fast_the_text(&mut self, lists: &mut Lists, t: Token, steps: &mut u64, taken: &mut Taken) -> Option<Vec<Token>> {
        // One it cannot print stays in its list: put back with `\the`, its use would belong to no call.
        let (operand, _) = self.fast_reach(lists, steps)?;
        if !self.fast_prints(operand) {
            return None;
        }
        self.fast_read(lists, steps, taken)?;
        match self.fast_meaning(operand)?.clone() {
            Meaning::Register(RegKind::Count | RegKind::Char | RegKind::MathChar, _) => {
                let storage = self.fast_register(lists, operand, t.span)?;
                let n = self.fast_value(storage)?.value.as_int()?;
                Some(self.text_tokens(&n.to_string(), t.span))
            }
            Meaning::Register(RegKind::Toks, _) => {
                let storage = self.fast_register(lists, operand, t.span)?;
                match &self.fast_value(storage)?.value {
                    crate::engine::value::Value::Toks(toks) => Some(toks.to_vec()),
                    _ => None,
                }
            }
            Meaning::Primitive(P::Expr(RegKind::Count)) => {
                let n = self.fast_numexpr(lists, steps, taken)?;
                Some(self.text_tokens(&n.to_string(), t.span))
            }
            Meaning::Primitive(P::Register(RegKind::Count)) if !self.building_kernel => {
                let n = self.fast_count(lists, t.span, steps, taken)?;
                Some(self.text_tokens(&n.to_string(), t.span))
            }
            _ => None,
        }
    }

    /// The characters up to `\endcsname`, read with expansion (tex.web § 372): the name, where its
    /// first character was written (one the calling file wrote preferred), the files they came
    /// from, and where the calling file's part began. `None`: something else came first.
    #[allow(clippy::type_complexity)]
    fn fast_name(
        &mut self,
        lists: &mut Lists,
        steps: &mut u64,
        taken: &mut Taken,
    ) -> Option<(String, Option<Span>, Vec<crate::engine::tex::FileId>, Option<usize>)> {
        let (mut name, mut files, mut at, mut at_written, mut written_from) =
            (String::with_capacity(NAME_ROOM), Vec::new(), None, false, None);
        let depth = crate::engine::commands::enter(&crate::engine::commands::IN_CSNAME);
        let mut before: Option<(Mark, Rc<Vec<crate::analysis::machine::CondFrame>>, u64, usize, u64)> = None;
        let ended = loop {
            let top = lists.stack.len() - 1;
            if lists.record
                && before.is_none()
                && let Some((&x, _)) = get(&lists.stack, Cur { f: top, i: lists.stack[top].pos })
                && !matches!(x.tok, Tok::Chr(_, cat) if cat != Catcode::Active)
                && !matches!(self.fast_kind(x), Kind::Plain)
            {
                before = Some((lists.mark(), Rc::clone(&self.conds), *steps, taken.toks.len(), taken.again));
            }
            let Some(x) = self.fast_read(lists, steps, taken) else { break false };
            match x.tok {
                Tok::Chr(c, cat) if cat != Catcode::Active && !crate::engine::tex::is_unknown_text(c) => {
                    name.push(crate::engine::tex::named_char(c));
                    if !files.contains(&x.span.file) {
                        files.push(x.span.file);
                    }
                    // A character the calling file wrote in this call names the place.
                    let written = crate::analysis::machine::written_by(self.file_call, x.span);
                    if x.span.line > 0 && (at.is_none() || written && !at_written) {
                        (at, at_written) = (Some(x.span), written);
                        if written {
                            written_from = Some(name.chars().count() - 1);
                        }
                    }
                }
                Tok::Cs(_) if matches!(self.fast_meaning(x), Some(Meaning::Primitive(P::Endcsname))) => break true,
                _ => break false,
            }
        };
        drop(depth);
        // The full machine reads a name with unknown text once per spelling: it counts the calls as they stand.
        if !ended && let Some((mark, conds, read, len, again)) = before {
            lists.rewind(mark);
            *self.conds = conds;
            (*steps, taken.again) = (read, again);
            taken.toks.truncate(len);
        }
        ended.then_some((name, at, files, written_from))
    }

    /// `\ifcase` at `t` (tex.web § 509): the number, then the arm it picks among those `\or`
    /// separates, the `\else` arm, or none. Given back whole where the tier cannot read or skip.
    fn fast_case(&mut self, lists: &mut Lists, t: Token, cur: Cur, pre: &[Token], steps: &mut u64) -> bool {
        use crate::analysis::machine::{CondFrame, CondLimit, CondSite};
        lists.cut(cur);
        *steps += 1;
        let mut taken = lists.taken();
        lists.testing += 1;
        let n = self.fast_int(lists, steps, &mut taken);
        lists.testing -= 1;
        let top = lists.stack.len() - 1;
        let after = Cur { f: top, i: lists.stack[top].pos };
        let skipped = match n {
            Some(0) => Some((Found::Or, after, 0, t.span, 0)),
            Some(k) => self.fast_skip(&lists.stack, after, Skip::Case(if k < 0 { i64::MAX } else { k }), false),
            None => None,
        };
        let Some((found, end, passed, _, align)) = skipped else { return self.fast_give_back(lists, t, taken, steps) };
        *steps += passed;
        self.note_numbers(t.span, n.unwrap_or_default(), 0);
        lists.align += align;
        let site = CondSite(self.stood_at(t.span));
        let frame = |limit| CondFrame { limit, dep: false, at: t.span, kind: Some(17), many: false, site };
        if found != Found::Fi {
            self.note_test_gaps(t.span);
        }
        match found {
            Found::Or => Rc::make_mut(&mut self.conds).push(frame(CondLimit::Or)),
            Found::Else => Rc::make_mut(&mut self.conds).push(frame(CondLimit::Fi)),
            Found::Fi => self.close_conditional(t.span),
        }
        lists.recycle(taken.toks);
        self.fast_commit(lists, end, pre);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::Config;
    use super::Machine;

    /// Bug: the tier counted a body met again, with no argument or assignment, as a loop round after the source was
    /// read on, so past `limits.site_expansions` it left every later call to the full machine.
    #[test]
    fn calls_the_source_reads_on_between_stay_the_tiers() {
        let mut cfg = Config::default();
        (cfg.load.format, cfg.texmf.kpsewhich) = (false, false);
        (cfg.limits.site_expansions, cfg.limits.call_memo_steps) = (16, 0);
        // A call of `\r` runs six `\m` and six `\n`.
        let (lines, calls) = (60, 12);
        let defs = "\\catcode`\\{=1 \\catcode`\\}=2 \\def\\m{\\n}\\def\\n{}\\def\\r{\\m\\m\\m\\m\\m\\m}\n";
        let (mut m, _) = Machine::begin(&format!("{defs}{}", "\\r\n".repeat(lines)), None, &cfg);
        m.run_guarded();
        // The first lines teach the definitions in the full machine.
        let (read, of) = (m.fast.read, (lines * calls) as u64);
        assert!(read > of / 10 * 8, "the tier read {read} of the {of} calls in the bodies");
    }

    /// Pins that the recorder's short way takes them.
    #[test]
    fn calls_typed_in_a_file_are_the_tiers() {
        let mut cfg = Config::default();
        (cfg.load.format, cfg.texmf.kpsewhich) = (false, false);
        cfg.limits.call_memo_steps = 0;
        let lines = 60;
        let defs = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\def\\z{}\\def\\o#1{}\\def\\p{\\relax}\n";
        let (mut m, _) = Machine::begin(&format!("{defs}{}", "\\z\\o{ab}\\p\\z\\o x\n".repeat(lines)), None, &cfg);
        m.run_guarded();
        // Nine tokens of calls a line, the `\relax` not counted.
        let (read, of) = (m.fast.read, (lines * 9) as u64);
        assert!(read > of / 10 * 8, "the tier read {read} of the {of} tokens of the calls");
    }
}
