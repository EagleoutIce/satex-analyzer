//! The fast tier: TeX's gullet run in a loop of its own over the token lists on top, while every
//! token it meets is concrete and has a meaning it handles.
//!
//! Its guard is the meaning itself: each token's binding is looked up when it is met, so a name
//! redefined since (`\let\relax=…`, a group end restoring an old meaning) is simply taken as what it
//! is now, and a meaning the tier does not handle hands the token to the full machine. A handler
//! peeks at what it needs and commits only when all of it is concrete, so every hand-over is at a
//! token boundary and nothing is rolled back. Steps are counted read for read as the full machine
//! counts them. `fast: false` turns it off.

use super::gullet::matched;
use super::{Frame, Machine, Runaway, SHARED_ARGUMENT};
use crate::engine::builtins::{Cond, Primitive as P};
use crate::engine::tex::{Catcode, MacroDef, Meaning, ParamItem, Span, Tok, Token};
use std::rc::Rc;

/// A list the tier reads: one of the machine's, shared, or one it built.
#[derive(Clone)]
enum Toks {
    Shared(Rc<[Token]>),
    Own(Vec<Token>),
}

#[derive(Clone)]
struct List {
    toks: Toks,
    pos: usize,
}

impl List {
    fn all(&self) -> &[Token] {
        match &self.toks {
            Toks::Shared(t) => t,
            Toks::Own(t) => t,
        }
    }
}

/// The tier's state between runs: the list stack and buffers it reuses.
#[derive(Clone, Default)]
pub(crate) struct Lists {
    stack: Vec<List>,
    pre: Vec<Token>,
    pool: Vec<Vec<Token>>,
    /// Set where a scan hands its next expandable token over: the tier may then run on
    /// past it, as long as it only expands.
    pub(crate) many: bool,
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
    /// Concrete and not expandable: where an expansion run stops.
    Plain,
    /// Unknown, or a meaning the tier leaves to the full machine.
    No,
}

/// Lists past this many tokens of steps or depth end a run: the full machine's budgets check there.
const RUN_STEPS: u64 = 4096;
const RUN_DEPTH: usize = 2048;

/// The token at `cur` and the place behind it, through the ends of lists.
fn get(stack: &[List], mut cur: Cur) -> Option<(Token, Cur)> {
    loop {
        if let Some(t) = stack[cur.f].all().get(cur.i) {
            return Some((*t, Cur { f: cur.f, i: cur.i + 1 }));
        }
        if cur.f == 0 {
            return None;
        }
        cur = Cur { f: cur.f - 1, i: stack[cur.f - 1].pos };
    }
}

/// Everything before `end` is read: lists read out go, as before TeX pushes a list (tex.web § 325).
fn cut(stack: &mut Vec<List>, end: Cur) {
    stack.truncate(end.f + 1);
    stack[end.f].pos = end.i;
    while stack.len() > 1 && stack.last().is_some_and(|f| f.pos >= f.all().len()) {
        stack.pop();
    }
}

impl Machine<'_> {
    fn fast_kind(&self, t: Token) -> Kind {
        let s = match t.tok {
            Tok::Cs(s) => s,
            Tok::Chr(c, cat) if cat != Catcode::Active && !crate::engine::tex::is_unknown_char(c) => {
                return Kind::Plain;
            }
            _ => return Kind::No,
        };
        let Some(b) = self.env.peek(s.0) else { return Kind::No };
        if !b.certain || b.may.is_some() || self.out.interner.own(s) {
            return Kind::No;
        }
        match &b.meaning {
            Meaning::Macro(m) => Kind::Macro(m.clone()),
            Meaning::Primitive(P::ExpandAfter) => Kind::After,
            Meaning::Primitive(p @ (P::Fi | P::Else | P::If(Cond::True | Cond::False | Cond::IfX))) => Kind::Cond(*p),
            Meaning::Primitive(p) if !crate::engine::builtins::expandable(*p) => Kind::Plain,
            Meaning::Register(..) | Meaning::Char(..) => Kind::Plain,
            _ => Kind::No,
        }
    }

    /// Runs expansions of the tokens on top in a loop of its own. `false`: nothing was read.
    pub(super) fn fast_run(&mut self) -> bool {
        let many = std::mem::take(&mut self.fast.many);
        if !(self.building_kernel && self.cfg.fast) {
            return false;
        }
        let head = self.step_depth == 0;
        if head && !self.command_level {
            return false;
        }
        let observed =
            self.cfg.trace || self.cfg.record_arguments || self.probe.is_some() || self.out.timings.is_enabled();
        let cut_now =
            self.halted || self.scan_stop.is_some() || self.scan_cut || self.guard_seen.cut || self.loop_cut.is_some();
        if observed
            || cut_now
            || self.approximated
            || self.runaway != Runaway::No
            || self.cell_base.is_some()
            || !self.cds.is_empty()
            || self.package_capture.is_some()
            || (head && !self.suspended.is_empty())
        {
            return false;
        }
        let n = self.input.len();
        let (t, returned) = match self.input.last() {
            Some(Frame::Tokens { toks, pos, .. }) => match toks.get(*pos) {
                Some(t) => (*t, false),
                None => return false,
            },
            Some(Frame::Returned(back)) if back.len() == 1 => (back[0], true),
            _ => return false,
        };
        if matches!(self.fast_kind(t), Kind::Plain | Kind::No) {
            return false;
        }
        if self.read_noexpanded(t)
            || (returned && self.recent_file_spans.contains(&t.span))
            || self.call_rec_ends()
            || self.over_budget()
        {
            return false;
        }
        let mut lists = std::mem::take(&mut self.fast);
        lists.stack.clear();
        let base = if returned { n.checked_sub(2) } else { Some(n - 1) };
        let base_real = match base.and_then(|i| self.input.get(i)) {
            Some(Frame::Tokens { toks, pos, .. }) => {
                lists.stack.push(List { toks: Toks::Shared(toks.clone()), pos: *pos });
                true
            }
            _ => {
                lists.stack.push(List { toks: Toks::Own(Vec::new()), pos: 0 });
                false
            }
        };
        let (mut ops, mut steps) = (0u64, 0u64);
        let mut first = returned.then_some(t);
        loop {
            while lists.stack.len() > 1 && lists.stack.last().is_some_and(|f| f.pos >= f.all().len()) {
                if let Some(List { toks: Toks::Own(mut v), .. }) = lists.stack.pop() {
                    v.clear();
                    if lists.pool.len() < 64 {
                        lists.pool.push(v);
                    }
                }
            }
            let top = lists.stack.len() - 1;
            let (t, cur) = match first.take() {
                Some(t) => (t, Cur { f: top, i: lists.stack[top].pos }),
                None => match lists.stack[top].all().get(lists.stack[top].pos) {
                    Some(t) => (*t, Cur { f: top, i: lists.stack[top].pos + 1 }),
                    None => break,
                },
            };
            if ops > 0 {
                if !(many || head) {
                    break;
                }
                match self.fast_kind(t) {
                    Kind::Macro(m) if head || !m.protected => {}
                    Kind::After | Kind::Cond(_) => {}
                    _ => break,
                }
            }
            let mut pre = std::mem::take(&mut lists.pre);
            pre.clear();
            let done = self.fast_expand(&mut lists, t, cur, &mut pre, &mut steps, 0);
            lists.pre = pre;
            if !done {
                break;
            }
            ops += 1;
            if steps >= RUN_STEPS || lists.stack.len() >= RUN_DEPTH {
                break;
            }
        }
        if ops == 0 {
            self.fast = lists;
            return false;
        }
        // What the reads leave: the token given back is taken, the base list stands further on,
        // the lists pushed since go on the input stack.
        if returned {
            if let Some(Frame::Returned(back)) = self.input.last_mut() {
                back.pop();
            }
            self.held_tokens = self.held_tokens.saturating_sub(1);
            self.pop_frame();
        }
        if base_real && let Some(Frame::Tokens { pos, .. }) = self.input.last_mut() {
            *pos = lists.stack[0].pos;
        }
        self.end_used_up_lists();
        let at = (self.conds.len(), self.env.group_id(), self.env.assignments);
        for list in lists.stack.drain(1..) {
            if list.pos >= list.all().len() {
                continue;
            }
            let (toks, pos) = match list.toks {
                Toks::Shared(t) => (t, list.pos),
                Toks::Own(v) => (Rc::from(&v[list.pos..]), 0),
            };
            self.push_frame(Frame::Tokens { toks, pos, expanding: None, held: 0, upper: false, at });
        }
        self.fast = lists;
        self.out.steps += steps;
        self.read += steps;
        (self.read_at, self.last_file, self.noexpanded) = (t.span, None, None);
        (self.scan_abandoned, self.arm_assumed) = (false, false);
        if head {
            (self.command_level, self.head_call) = (false, false);
        }
        true
    }

    /// Expands `t`, whose text lies at `cur`. `pre` goes before what it leaves. `false`: nothing changed.
    fn fast_expand(
        &mut self,
        lists: &mut Lists,
        t: Token,
        cur: Cur,
        pre: &mut Vec<Token>,
        steps: &mut u64,
        level: u32,
    ) -> bool {
        match self.fast_kind(t) {
            Kind::After => {
                if level >= 64 {
                    return false;
                }
                let Some((a, c1)) = get(&lists.stack, cur) else { return false };
                let Some((b, c2)) = get(&lists.stack, c1) else { return false };
                // An argument's brace count or an `\outer` name is the full machine's to see.
                if matches!(self.fast_kind(a), Kind::No)
                    && !matches!(a.tok, Tok::Chr(_, Catcode::Active))
                    && a.cs().is_none()
                {
                    return false;
                }
                match self.fast_kind(b) {
                    Kind::Plain => {
                        *steps += 2;
                        pre.push(a);
                        self.fast_commit(lists, c1, pre);
                        true
                    }
                    Kind::Macro(_) | Kind::After | Kind::Cond(_) => {
                        pre.push(a);
                        let done = self.fast_expand(lists, b, c2, pre, steps, level + 1);
                        if done {
                            *steps += 2;
                        } else {
                            pre.pop();
                        }
                        done
                    }
                    Kind::No => false,
                }
            }
            Kind::Cond(p) => self.fast_conditional(lists, p, t, cur, pre, steps),
            Kind::Macro(m) => self.fast_macro(lists, &m, t, cur, pre, steps),
            Kind::Plain | Kind::No => false,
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
        use crate::analysis::machine::{CondFrame, CondLimit};
        let output = crate::engine::mode::group::OUTPUT;
        if self.env.nests().flatten().any(|n| n.code == Some(output))
            || self.conds.last().is_some_and(|c| c.many || c.dep)
        {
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
            P::Else => {
                if !self.conds.last().is_some_and(|c| c.limit == CondLimit::Else) {
                    return false;
                }
                let Some((_, end, n, _)) = self.fast_skip(&lists.stack, cur, true) else { return false };
                *steps += n + 1;
                self.pop_conditional();
                self.fast_commit(lists, end, pre);
                true
            }
            P::If(cond) => {
                let (holds, after, kind, read) = match cond {
                    Cond::True => (true, cur, 15, 0),
                    Cond::False => (false, cur, 16, 0),
                    _ => {
                        let Some((a, c1)) = get(&lists.stack, cur) else { return false };
                        let Some((b, c2)) = get(&lists.stack, c1) else { return false };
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
                        self.noexpanded = None;
                        let (ma, mb) = (self.ifx_meaning(a), self.ifx_meaning(b));
                        if matches!(ma, Meaning::Unknown) || matches!(mb, Meaning::Unknown) {
                            return false;
                        }
                        (a.tok == b.tok || ma == mb, c2, 13, 2)
                    }
                };
                let frame = |limit| CondFrame { limit, dep: false, at: t.span, kind: Some(kind), many: false };
                if holds {
                    *steps += read + 1;
                    Rc::make_mut(&mut self.conds).push(frame(CondLimit::Else));
                    self.fast_commit(lists, after, pre);
                    return true;
                }
                let Some((found_else, end, n, _)) = self.fast_skip(&lists.stack, after, false) else { return false };
                *steps += read + n + 1;
                if found_else {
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

    fn fast_macro(
        &mut self,
        lists: &mut Lists,
        m: &Rc<MacroDef>,
        t: Token,
        cur: Cur,
        pre: &[Token],
        steps: &mut u64,
    ) -> bool {
        let Tok::Cs(sym) = t.tok else { return false };
        let text = &m.parameter_text;
        if m.arg_spec.is_some() || text.brace_end {
            return false;
        }
        // `\@ifl@aded` and `\@expandtwoargs` are noted by name, an argument between `<` and `>` is typed.
        let angle = |i: &ParamItem| matches!(i, ParamItem::Lit(Tok::Chr('<', Catcode::Other)));
        if !text.items.is_empty()
            && (text.items.iter().any(angle) || matches!(self.name(sym), "@ifl@aded" | "@expandtwoargs"))
        {
            return false;
        }
        // The arguments: in the list at `cur`, else in a copy of the lists from there on.
        let mut cur = cur;
        while cur.i >= lists.stack[cur.f].all().len() && cur.f > 0 {
            cur = Cur { f: cur.f - 1, i: lists.stack[cur.f - 1].pos };
        }
        const FLAT: usize = 1024;
        let mut flat: Vec<Token> = Vec::new();
        let (arguments, read, flattened) = match matched(text.items.as_slice(), &lists.stack[cur.f].all()[cur.i..]) {
            Some((arguments, read)) => (arguments, read, false),
            None if cur.f == 0 => return false,
            None => {
                let (mut f, mut i) = (cur.f, cur.i);
                loop {
                    let part = &lists.stack[f].all()[i..];
                    flat.extend_from_slice(&part[..part.len().min(FLAT.saturating_sub(flat.len()))]);
                    if f == 0 || flat.len() >= FLAT {
                        break;
                    }
                    (f, i) = (f - 1, lists.stack[f - 1].pos);
                }
                match matched(text.items.as_slice(), &flat) {
                    // A match that ends at the copy's end may go on in what was not copied.
                    Some((arguments, read)) if read < flat.len() || flat.len() < FLAT => (arguments, read, true),
                    _ => return false,
                }
            }
        };
        let rest: &[Token] = if flattened { &flat } else { &lists.stack[cur.f].all()[cur.i..] };
        // tex.web §§ 336, 392: an `\outer` macro and, in a call that is not `\long`, `\par` end the scan.
        let concrete = |t: &Token| match t.tok {
            Tok::Cs(s) => {
                let outer = matches!(self.env.peek(s.0).map(|b| &b.meaning), Some(Meaning::Macro(d)) if d.outer);
                !self.out.interner.own(s) && !outer && (m.long || s != self.par)
            }
            Tok::Chr(c, _) => !crate::engine::tex::is_unknown_char(c),
            Tok::Param(_) => true,
        };
        if !text.items.is_empty() && !rest[..read].iter().all(concrete) {
            return false;
        }
        let shared = arguments.iter().any(|a| a.len() >= SHARED_ARGUMENT);
        let piece = |t: &Token| match t.tok {
            Tok::Param(n) => arguments.get(n as usize - 1).map_or(1, |a| a.len()),
            _ => 1,
        };
        let params = if text.items.is_empty() {
            0
        } else {
            m.replacement_text.iter().filter(|t| matches!(t.tok, Tok::Param(_))).count()
        };
        let len: usize =
            if params == 0 { m.replacement_text.len() } else { m.replacement_text.iter().map(piece).sum() };
        let handed = arguments.iter().map(|a| a.len()).max().unwrap_or(0);
        if shared || len > self.cfg.limits.expansion_tokens.saturating_add(handed.saturating_mul(params)) {
            return false;
        }
        // The same body with nothing read and nothing assigned, again and again: TeX would go on
        // for ever. The full machine takes it and cuts it.
        let round = (Rc::as_ptr(&m.replacement_text).cast::<u8>() as usize, self.env.assignments);
        self.fast_loop = match self.fast_loop {
            (body, at, rounds) if (body, at) == round && read == 0 => (body, at, rounds + 1),
            _ => (round.0, round.1, 0),
        };
        if self.fast_loop.2 > self.limits.site_expansions {
            return false;
        }
        *steps += read as u64 + 1;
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
        if params == 0 && pre.is_empty() {
            drop(arguments);
            cut(&mut lists.stack, end);
            if !m.replacement_text.is_empty() {
                lists.stack.push(List { toks: Toks::Shared(m.replacement_text.clone()), pos: 0 });
            }
            return true;
        }
        let mut out = lists.pool.pop().unwrap_or_default();
        out.reserve(pre.len() + len);
        out.extend_from_slice(pre);
        for t in m.replacement_text.iter() {
            match t.tok {
                Tok::Param(n) if params > 0 && (n as usize) <= arguments.len() => {
                    out.extend_from_slice(arguments[n as usize - 1])
                }
                _ => out.push(*t),
            }
        }
        drop(arguments);
        cut(&mut lists.stack, end);
        if !out.is_empty() {
            lists.stack.push(List { toks: Toks::Own(out), pos: 0 });
        }
        true
    }

    /// The text skipped from `cur` to the `\fi` of this level (tex.web § 494), or to its `\else`
    /// unless `fi_only`: whether it was an `\else`, the place behind it, the tokens passed, where it stood.
    fn fast_skip(&self, stack: &[List], mut cur: Cur, fi_only: bool) -> Option<(bool, Cur, u64, Span)> {
        let (mut depth, mut n) = (0u32, 0u64);
        loop {
            let (t, next) = get(stack, cur)?;
            (cur, n) = (next, n + 1);
            match t.tok {
                Tok::Cs(s) => {
                    if self.out.interner.own(s) {
                        return None;
                    }
                    let Some(b) = self.env.peek(s.0) else { continue };
                    if !b.certain || b.may.is_some() {
                        return None;
                    }
                    match &b.meaning {
                        Meaning::Primitive(P::If(_)) => depth += 1,
                        Meaning::Primitive(P::Fi) if depth == 0 => return Some((false, cur, n, t.span)),
                        Meaning::Primitive(P::Fi) => depth -= 1,
                        Meaning::Primitive(P::Else) if depth == 0 && !fi_only => return Some((true, cur, n, t.span)),
                        Meaning::Primitive(P::Or) if depth == 0 => return None,
                        Meaning::Primitive(P::SkipCrossing { .. }) | Meaning::Unknown => return None,
                        Meaning::Macro(m) if m.outer => return None,
                        _ => {}
                    }
                }
                Tok::Chr(c, cat) if cat != Catcode::Active && !crate::engine::tex::is_unknown_char(c) => {}
                Tok::Param(_) => {}
                _ => return None,
            }
        }
    }

    /// Everything before `end` is read; `pre` is what stands there now.
    fn fast_commit(&mut self, lists: &mut Lists, end: Cur, pre: &[Token]) {
        cut(&mut lists.stack, end);
        if !pre.is_empty() {
            let mut out = lists.pool.pop().unwrap_or_default();
            out.extend_from_slice(pre);
            lists.stack.push(List { toks: Toks::Own(out), pos: 0 });
        }
    }
}
