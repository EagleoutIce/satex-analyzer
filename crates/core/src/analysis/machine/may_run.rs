//! What code may do that no path runs: code a join made unknown ([`Machine::may_run`]) and text a cut drops

use super::explore::Closing;
use super::*;
use crate::engine::builtins::{CodeTable, Cond, Deferred, Prefix, Primitive, Special, Syntax, TextOf, expandable};
use crate::engine::env::{Binding, join_slot};
use crate::engine::tex::{ParamItem, RegKind};
use crate::engine::value::Value;
use std::borrow::Cow;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) enum LuaKey {
    Name(String),
    Number(i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LuaSet {
    Register(RegKind, Option<LuaKey>),
    Parameter(String),
    Codes(Option<CodeTable>),
}

type CodeSet = (Option<CodeTable>, (Option<char>, Option<i64>));
type Body = (Option<Sym>, Vec<Tok>);

#[derive(Default)]
struct Effects {
    fresh: Vec<Sym>,
    /// A command before one may define it.
    handed: Vec<Sym>,
    run: Vec<Sym>,
    redefined: Vec<(Sym, Option<Sym>, bool)>,
    regs: Vec<(Sym, RegKind)>,
    kinds: Vec<RegKind>,
    boxes: Vec<Option<i64>>,
    fonts: Vec<Sym>,
    params: Vec<(Sym, bool)>,
    codes: Vec<CodeSet>,
    lets: Vec<(Sym, Sym)>,
    called: HashSet<Sym>,
    rebound: usize,
    seen: HashMap<Body, (usize, i64, i64)>,
    ahead: HashMap<(Sym, bool), bool>,
    waits: HashMap<(Sym, Tok), bool>,
    /// Expanded before it runs, so no `\noexpand` is left, and an undecided test may have ended the
    /// scan, so each arm counts.
    expanded: bool,
    raises: bool,
    deeper: bool,
    left: usize,
}

impl Effects {
    fn met(&self, body: &Body, grouped: i64) -> Option<i64> {
        let &(rebound, before, after) = self.seen.get(body)?;
        (rebound == self.rebound && before <= grouped).then(|| after + (grouped - before))
    }

    fn register(&mut self, m: &mut Machine, kind: RegKind, n: Option<i64>) {
        match (kind, n) {
            (RegKind::Box, n) => self.boxes.push(n),
            (_, Some(n)) => self.regs.push((m.register_sym(kind, n), kind)),
            (_, None) => self.kinds.push(kind),
        }
    }
}

struct Code {
    text: Rc<[Token]>,
    level: u8,
    grouped: i64,
    begins: bool,
}

fn assignable(kind: RegKind) -> bool {
    matches!(kind, RegKind::Count | RegKind::Dimen | RegKind::Skip | RegKind::MuSkip | RegKind::Toks)
}

/// `\advance` leaves no number in the word unreached (tex.web § 1238).
fn top(kind: RegKind) -> Value {
    use crate::engine::value::{Num, Quantity, WORD_MAX, WORD_MIN};
    let num = Num::range(WORD_MIN, WORD_MAX);
    match kind {
        RegKind::Count => Value::interval(Quantity::Int, num),
        RegKind::Dimen => Value::interval(Quantity::Dimen, num),
        _ => Value::Unknown,
    }
}

impl<'a> Machine<'a> {
    fn prim_at(&self, t: Option<&Token>) -> Option<Primitive> {
        t.and_then(|t| t.cs()).and_then(|cs| self.env.meaning(cs).prim())
    }

    fn defines_next(&self, sym: Sym) -> bool {
        matches!(
            self.env.meaning(sym).prim(),
            Some(
                Primitive::Def { .. }
                    | Primitive::Let { .. }
                    | Primitive::RegisterDef(_)
                    | Primitive::Allocate(_)
                    | Primitive::FontDef
            )
        )
    }

    /// Over-approximates what unknown code may do: names it may define, or redefine, and anything
    /// it may set then hold any value of their kind. Past the depth followed that is an assumption.
    /// `texts` is code known in order, `named` names in no order.
    pub(crate) fn may_run(&mut self, by: Sym, named: &[Sym], texts: &[&[Token]], span: Span) {
        let texts = texts.iter().map(|t| Code { text: Rc::from(*t), level: 0, grouped: 0, begins: true }).collect();
        let mut effects = self.effects_of(named, texts, (false, false), span);
        effects.handed.clear();
        self.join_effects(effects, by, "code a join made unknown", span);
    }

    /// Every cut comes here, or it would claim that the dropped text assigns nothing.
    pub(super) fn may_run_dropped(&mut self, text: &[Token], groups: usize, but: &[Sym], span: Span) {
        if text.is_empty() || self.halted {
            return;
        }
        // An expansion assigns nothing: what it dropped also runs where its text does.
        let end = self.expanded_to(text);
        if end > 0 {
            self.scratch.dropped_text.extend_from_slice(&text[..end]);
            self.dropped_runs(&text[..end], groups, but, true, span);
        }
        let rest = text.get(end + usize::from(end > 0 || self.scans.iter().any(|s| s.text))..).unwrap_or_default();
        if !rest.is_empty() {
            self.dropped_runs(rest, groups, but, false, span);
        }
    }

    fn expanded_to(&self, text: &[Token]) -> usize {
        let mut open = 0;
        for scan in self.scans.iter().filter(|s| s.text) {
            if scan.list {
                return text.len();
            }
            open += scan.depth + 1;
        }
        if open == 0 {
            return 0;
        }
        for (i, t) in text.iter().enumerate() {
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => open += 1,
                Tok::Chr(_, Catcode::End) if open == 1 => return i,
                Tok::Chr(_, Catcode::End) => open -= 1,
                _ => {}
            }
        }
        text.len()
    }

    pub(super) fn keep_dropped_text(&mut self) {
        let text = std::mem::take(&mut self.scratch.dropped_text);
        self.may_stand_for(vec![text]);
    }

    /// Kept in state (the slot [`Machine::cut_texts`]), so joins, kept calls and package caches
    /// treat it as state.
    pub(crate) fn may_stand_for(&mut self, texts: Vec<Vec<Token>>) {
        let code = |text: &Vec<Token>| text.iter().any(|t| t.cs().is_some());
        let texts: Vec<_> = texts.into_iter().filter(code).collect();
        if texts.is_empty() {
            return;
        }
        let mut known = self.cut_texts();
        let before = known.len();
        for text in texts {
            if !known.iter().any(|t| super::explore::same_text(t, &text)) {
                known.push(text);
            }
        }
        if known.len() > before {
            let end = Token::new(Tok::Cs(self.cut_texts), Span::default());
            let all: Vec<Token> = known.into_iter().flat_map(|text| text.into_iter().chain([end])).collect();
            let binding = Binding::builtin(super::explore::text_meaning(Rc::from(all)));
            self.env.set(self.cut_texts, binding, true);
        }
    }

    pub(crate) fn cut_texts(&self) -> Vec<Vec<Token>> {
        let meaning = self.env.observed_meaning(self.cut_texts);
        let may = self.env.slot(self.cut_texts).and_then(|b| b.may.clone());
        let mut texts: Vec<Vec<Token>> = Vec::new();
        for m in may.as_deref().unwrap_or(std::slice::from_ref(&meaning)).iter().filter_map(Meaning::as_macro) {
            for text in m.replacement_text.split(|t| t.tok == Tok::Cs(self.cut_texts)) {
                if !text.is_empty() && !texts.iter().any(|t| super::explore::same_text(t, text)) {
                    texts.push(text.to_vec());
                }
            }
        }
        texts
    }

    pub(crate) fn may_be_code(&self, sym: Sym) -> bool {
        self.typed_shape(Token::new(Tok::Cs(sym), Span::default()))
            .map_or(self.env.slot(sym).is_none_or(|b| b.may.is_none()), |(class, ..)| {
                class.meets(crate::engine::tex::TextClass::CS)
            })
    }

    pub(crate) fn unknown_of(&mut self, texts: &[&[Token]], span: Span) -> Token {
        let own = |t: &Token| t.cs().filter(|&cs| self.out.interner.own(cs));
        let direct = |t: &Token| own(t).is_some_and(|cs| self.may_be_code(cs));
        let code = texts.iter().flat_map(|text| text.iter()).any(|t| {
            direct(t) || self.one_of_members(*t).is_some_and(|m| m.iter().any(|text| text.iter().any(direct)))
        });
        self.unknown_text(if code { Unk::Code } else { Unk::Any }, span)
    }

    fn unknown_effects(
        &mut self,
        (cs, rest): (Sym, &[Token]),
        (level, grouped): (u8, i64),
        dropped: bool,
        fx: &mut Effects,
        span: Span,
    ) -> i64 {
        let mut left = grouped;
        if self.may_be_code(cs) {
            left = self.cut_text_effects((level, grouped), dropped, fx, span);
        }
        let may = self.env.slot(cs).and_then(|b| b.may.clone());
        for m in may.iter().flat_map(|may| may.iter()).filter_map(Meaning::as_macro) {
            let filled = arguments_in(m, rest).and_then(|(args, _)| substitute(m, &args, fx.left));
            left = left.min(self.text_effects(
                filled.unwrap_or_else(|| m.replacement_text.rc()),
                (level, grouped),
                dropped,
                fx,
                span,
            ));
        }
        left
    }

    /// All unknown text shares the cut texts, so they are read once as one macro, not at each
    /// unknown token of a text that is itself one of them.
    fn cut_text_effects(&mut self, (level, grouped): (u8, i64), dropped: bool, fx: &mut Effects, span: Span) -> i64 {
        let slot: Body = (Some(self.cut_texts), Vec::new());
        if let Some(after) = fx.met(&slot, grouped) {
            return after;
        }
        if level >= self.limits.may_run_depth {
            fx.deeper |= !fx.seen.contains_key(&slot) && !self.cut_texts().is_empty();
            return grouped;
        }
        let rebound = fx.rebound;
        fx.seen.insert(slot.clone(), (rebound, grouped, grouped));
        let was = std::mem::replace(&mut fx.expanded, true);
        let mut left = grouped;
        for text in self.cut_texts() {
            left = left.min(self.text_effects(Rc::from(text), (level, grouped), dropped, fx, span));
        }
        fx.expanded = was;
        fx.seen.insert(slot, (rebound, grouped, left));
        left
    }

    fn text_effects(
        &mut self,
        text: Rc<[Token]>,
        (level, grouped): (u8, i64),
        dropped: bool,
        fx: &mut Effects,
        span: Span,
    ) -> i64 {
        let body = (None, text.iter().map(|t| t.tok).collect());
        if level >= self.limits.may_run_depth {
            fx.deeper |= !fx.seen.contains_key(&body);
            return grouped;
        }
        self.follow(body, text, (level + 1, grouped), dropped, fx, span)
    }

    pub(crate) fn lua_may_have_set(&mut self, sets: &[LuaSet], by: Sym, span: Span) {
        if sets.is_empty() {
            return;
        }
        let mut fx = Effects { left: 1, ..Effects::default() };
        for set in sets {
            match set {
                LuaSet::Register(kind, None) => fx.register(self, *kind, None),
                LuaSet::Register(kind, Some(LuaKey::Number(n))) => fx.register(self, *kind, Some(*n)),
                LuaSet::Register(kind, Some(LuaKey::Name(name))) => {
                    let sym = self.intern_named(name);
                    match self.env.meaning(sym) {
                        Meaning::Register(k, _) if k == *kind => {
                            let reg = self.storage(sym);
                            fx.regs.push((reg, k));
                        }
                        Meaning::Register(RegKind::Char, n) if *kind == RegKind::Box => {
                            fx.boxes.push(Some(i64::from(n)));
                        }
                        Meaning::Unknown => fx.register(self, *kind, None),
                        _ => {}
                    }
                }
                LuaSet::Parameter(name) => {
                    let sym = self.intern_named(name);
                    if self.env.meaning(sym).prim().is_some_and(Primitive::is_parameter) {
                        fx.params.push((sym, true));
                    }
                }
                LuaSet::Codes(table) => fx.codes.push((*table, (None, None))),
            }
        }
        self.join_effects(fx, by, "Lua that did not run to its end", span);
    }

    pub(super) fn cut_texts_run(&mut self, span: Span) {
        for text in self.cut_texts() {
            self.dropped_runs(&text, 0, &[], true, span);
        }
    }

    fn dropped_runs(&mut self, text: &[Token], groups: usize, but: &[Sym], expanded: bool, span: Span) {
        let grouped = i64::try_from(groups).unwrap_or(i64::MAX);
        let mut texts = Vec::new();
        let mut named = Vec::new();
        for &t in text {
            named.extend(self.typed_shape(t).map(|(_, _, names)| names).unwrap_or_default());
            let members = self.one_of_members(t).unwrap_or_default();
            texts.extend(members.into_iter().map(|text| Code { text, level: 0, grouped, begins: false }));
        }
        texts.push(Code { text: Rc::from(text), level: 0, grouped, begins: false });
        let mut effects = self.effects_of(&named, texts, (true, expanded), span);
        let kept = |s: &Sym| !but.contains(s);
        effects.fresh.retain(kept);
        effects.handed.retain(kept);
        effects.redefined.retain(|r| kept(&r.0));
        effects.regs.retain(|r| kept(&r.0));
        self.join_effects(effects, self.unknown, "text a cut dropped", span);
    }

    pub(super) fn may_run_call(&mut self, sym: Sym, arguments: &[Vec<Token>], span: Span) {
        if self.guard_seen.call_cut.is_some() {
            let brace = |c, cat| Token::new(Tok::Chr(c, cat), span);
            let call = &mut self.scratch.cut_calls;
            call.push(Token::new(Tok::Cs(sym), span));
            for argument in arguments {
                call.push(brace('{', Catcode::Begin));
                call.extend_from_slice(argument);
                call.push(brace('}', Catcode::End));
            }
            return;
        }
        let texts: Vec<&[Token]> = arguments.iter().map(Vec::as_slice).collect();
        self.may_run(sym, &[sym], &texts, span);
    }

    pub(super) fn drop_list(&mut self, dropped: &mut Vec<Token>) {
        match self.input.last() {
            Some(Frame::Tokens { toks, pos, .. }) => dropped.extend_from_slice(toks.get(*pos..).unwrap_or_default()),
            Some(Frame::Returned(back)) => dropped.extend(back.iter().rev()),
            _ => {}
        }
        self.pop_frame();
    }

    fn effects_of(
        &mut self,
        named: &[Sym],
        texts: Vec<Code>,
        (dropped, expanded): (bool, bool),
        span: Span,
    ) -> Effects {
        let mut fx = Effects { left: self.cfg.limits.expansion_tokens, expanded, ..Effects::default() };
        let defines = named.iter().any(|&cs| self.defines_next(cs));
        for &cs in named {
            match self.env.meaning(cs) {
                Meaning::Undefined if defines => fx.fresh.push(cs),
                Meaning::Register(kind, _) if assignable(kind) => {
                    let reg = self.storage(cs);
                    fx.regs.push((reg, kind));
                }
                Meaning::Macro(m) => {
                    self.follow((Some(cs), Vec::new()), m.replacement_text.rc(), (1, 0), dropped, &mut fx, span);
                }
                _ => {}
            }
        }
        for code in texts {
            self.code_effects(code, dropped, &mut fx, span);
        }
        fx.raises |= fx.run.iter().any(|name| !fx.fresh.contains(name));
        fx
    }

    /// A text is read once per number of groups open around it, and again after a `\let` of a name
    /// read as a call before.
    fn follow(
        &mut self,
        body: Body,
        text: Rc<[Token]>,
        (level, grouped): (u8, i64),
        dropped: bool,
        fx: &mut Effects,
        span: Span,
    ) -> i64 {
        let rebound = fx.rebound;
        if let Some(after) = fx.met(&body, grouped) {
            return after;
        }
        fx.seen.insert(body.clone(), (rebound, grouped, grouped));
        let after = self.code_effects(Code { text, level, grouped, begins: true }, dropped, fx, span).min(grouped);
        fx.seen.insert(body, (rebound, grouped, after));
        after
    }

    fn call_effects(
        &mut self,
        (cs, m): (Sym, &MacroDef),
        rest: &[Token],
        (level, grouped): (u8, i64),
        dropped: bool,
        fx: &mut Effects,
        span: Span,
    ) -> (i64, usize) {
        let given = arguments_in(m, rest);
        let taken = given.as_ref().map_or(0, |g| g.1);
        if level >= self.limits.may_run_depth {
            fx.deeper |= !fx.seen.contains_key(&(Some(cs), Vec::new()));
            let memo = &mut Closing::default();
            let closes: i64 = m.replacement_text.iter().map(|t| self.closing(t, memo).1).sum();
            return (grouped - closes.max(0), taken);
        }
        let filled = (given.as_ref())
            .filter(|(args, _)| args.iter().any(|a| !a.is_empty()))
            .and_then(|(args, _)| substitute(m, args, fx.left));
        let (body, text) = match filled {
            Some(text) => ((None, text.iter().map(|t| t.tok).collect()), text),
            None => ((Some(cs), Vec::new()), m.replacement_text.rc()),
        };
        (self.follow(body, text, (level + 1, grouped), dropped, fx, span), taken)
    }

    fn code_effects(&mut self, code: Code, dropped: bool, fx: &mut Effects, span: Span) -> i64 {
        let Code { text, level, mut grouped, begins } = code;
        self.env.walked.add(text.len());
        let text = self.named_csnames(&text, span);
        let (mut defines, mut numbered) = (false, None::<(RegKind, Option<i64>, bool)>);
        // tex.web § 281: a local definition in a closed group is gone.
        let (mut global, mut definer) = (false, None::<Primitive>);
        // An argument's or definition's text may run later or never, so the groups it closes count
        // and those it opens do not.
        let mut braces: Vec<Option<i64>> = Vec::new();
        let (mut expanded, mut expands) = (Vec::<usize>::new(), false);
        let mut conds: Vec<(i64, i64)> = Vec::new();
        // A quantity here is read, not assigned, so the names in it are no targets.
        let (mut operand, mut test) = (false, false);
        let mut delimiters: Vec<(Tok, usize, usize)> = Vec::new();
        let mut caller = None::<Sym>;
        let (mut compared, mut source_at) = ((0u8, 0u8), None::<usize>);
        let mut reading = false;
        let mut past = 0;
        let mut header = 0;
        // In dropped text any name before `args` may be taken by the call the cut ended.
        let (mut args, mut taken) = (0, dropped);
        for (i, t) in text.iter().enumerate() {
            if fx.left == 0 {
                break;
            }
            fx.left -= 1;
            if i < past {
                continue;
            }
            let meaning = t.cs().map(|cs| self.env.meaning(cs));
            let prim = meaning.as_ref().and_then(|m| m.prim());
            if prim == Some(Primitive::ExpandAfter) {
                continue;
            }
            // tex.web § 367: in expanded text it hands the next token on, so
            // `\edef\x{\def\noexpand\y{}}` names `\y`.
            if prim == Some(Primitive::NoExpand) && (fx.expanded || !expanded.is_empty()) {
                continue;
            }
            if let Some((kind, n, write)) = numbered {
                let mut kept = || write && (grouped <= 0 || std::mem::take(&mut global));
                match (t.tok, n) {
                    (Tok::Chr(c, Catcode::Other), _) if c.is_ascii_digit() => {
                        let n = n.unwrap_or(0).saturating_mul(10) + i64::from(c as u8 - b'0');
                        numbered = Some((kind, Some(n), write));
                        continue;
                    }
                    (Tok::Chr(' ', _), None) => continue,
                    (_, Some(n)) => {
                        if kept() {
                            fx.register(self, kind, Some(n));
                        }
                    }
                    (_, None) => {
                        match (kept(), &meaning) {
                            (true, Some(Meaning::Register(RegKind::Char, n))) => {
                                fx.register(self, kind, Some(i64::from(*n)))
                            }
                            (true, _) => fx.register(self, kind, None),
                            _ => {}
                        }
                        numbered = None;
                        operand = write;
                        if matches!(meaning, Some(Meaning::Register(..))) {
                            continue;
                        }
                    }
                }
                numbered = None;
                operand = write;
            }
            let before = text[..i].iter().rev().find(|t| !t.is_space());
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => {
                    let group = match before {
                        None => begins,
                        Some(Token { tok: Tok::Chr(_, Catcode::Begin), .. }) => braces.last() == Some(&None),
                        _ => self.prim_at(before).is_some_and(|p| {
                            !expandable(p) && !matches!(p, Primitive::Def { .. } | Primitive::Let { .. })
                        }),
                    };
                    if std::mem::take(&mut expands) {
                        expanded.push(braces.len());
                    }
                    braces.push((!group).then_some(grouped));
                    grouped += i64::from(group);
                }
                Tok::Chr(_, Catcode::End) => {
                    match braces.pop() {
                        Some(Some(before)) => grouped = grouped.min(before),
                        _ => grouped -= 1,
                    }
                    expands = false;
                    expanded.pop_if(|at| *at == braces.len());
                }
                _ => {}
            }
            match t.tok {
                Tok::Chr(' ', _) | Tok::Chr('+' | '-', Catcode::Other) => {}
                Tok::Chr('=' | '<' | '>', Catcode::Other) => operand |= test,
                Tok::Chr(c, Catcode::Other) if c.is_ascii_digit() => operand = false,
                Tok::Chr(..) => (operand, test) = (false, false),
                _ => {}
            }
            let (Some(cs), Some(meaning)) = (t.cs(), meaning) else {
                if !t.is_space() {
                    fx.deeper |= definer.take().is_some() && matches!(t.tok, Tok::Param(_));
                    if !matches!(t.tok, Tok::Chr(_, Catcode::End)) {
                        compared = (compared.0.saturating_sub(1), compared.1.saturating_sub(1));
                    }
                }
                continue;
            };
            if let Some(n) = delimiters.iter().rposition(|&(tok, at, _)| tok == t.tok && at >= braces.len()) {
                let ended = delimiters.split_off(n);
                delimiters.extend(ended.iter().filter(|d| d.2 != ended[0].2));
                (definer, caller) = (None, None);
                continue;
            }
            if definer.is_none()
                && self.defines_next(cs)
                && let Some(by) = caller
                && *fx.waits.entry((by, t.tok)).or_insert_with(|| self.waits_for(by, t.tok, &mut fx.left))
            {
                fx.deeper = true;
                caller = None;
                continue;
            }
            expands |= source_at != Some(i)
                && matches!(
                    prim,
                    Some(
                        Primitive::Def { expand: true, .. }
                            | Primitive::Write
                            | Primitive::Message { .. }
                            | Primitive::Expanded
                    )
                );
            match prim {
                Some(Primitive::BeginGroup) => grouped += 1,
                Some(Primitive::EndGroup) => grouped -= 1,
                Some(Primitive::If(_)) => conds.push((grouped, grouped)),
                Some(Primitive::Else | Primitive::Or) => match conds.last_mut() {
                    Some((before, least)) => {
                        *least = (*least).min(grouped);
                        grouped = *before;
                    }
                    None => match (self.arm_end(&text[i + 1..]))
                        .filter(|_| dropped && !fx.expanded && level == 0 && braces.is_empty())
                    {
                        Some(n) => past = i + 1 + n,
                        None => conds.push((grouped, grouped)),
                    },
                },
                Some(Primitive::Fi) => {
                    if let Some((_, least)) = conds.pop() {
                        grouped = grouped.min(least);
                    }
                }
                _ => {}
            }
            if reading && matches!(before, Some(Token { tok: Tok::Chr('o', _), .. })) {
                (reading, defines, definer) = (false, true, Some(Primitive::Read));
            }
            let mut called = compared.1 == 0 && source_at != Some(i) && i >= header;
            if let Some(how) = definer.take() {
                called = false;
                let out = matches!(how, Primitive::Def { global: true, .. } | Primitive::Let { global: true, .. })
                    || std::mem::take(&mut global);
                let rest = &text[i + 1..];
                if let Primitive::Def { .. } = how {
                    let body = rest.iter().position(|t| matches!(t.tok, Tok::Chr(_, Catcode::Begin)));
                    header = i + 1 + body.unwrap_or(rest.len());
                }
                if let Primitive::Let { future, .. } = how {
                    let at = rest.iter().position(|t| !matches!(t.tok, Tok::Chr('=' | ' ', _)));
                    let put_off = i > 0 && self.prim_at(text.get(i - 1)) == Some(Primitive::ExpandAfter);
                    source_at = at.map(|n| i + 1 + n).filter(|_| !future && !put_off);
                    if let Some(source) = source_at.and_then(|at| text[at].cs())
                        && !fx.lets.contains(&(cs, source))
                    {
                        fx.lets.push((cs, source));
                        fx.rebound += usize::from(fx.called.contains(&cs));
                    }
                }
                if how == Primitive::FontDef {
                    fx.fonts.push(cs);
                }
                if !matches!(meaning, Meaning::Undefined) && (grouped <= 0 || out) {
                    let source = source_at.filter(|_| matches!(how, Primitive::Let { .. }));
                    fx.redefined.push((cs, source.and_then(|at| text[at].cs()), out));
                }
            } else if (matches!(prim, Some(Primitive::FontIdent(_))) && called && !operand || fx.fonts.contains(&cs))
                && (grouped <= 0 || global)
            {
                let font = self.intern("\u{4}font");
                fx.params.push((font, std::mem::take(&mut global)));
            }
            if matches!(prim, Some(Primitive::Prefix(Prefix::Global))) {
                global = true;
            }
            let kept = |global: &mut bool| grouped <= 0 || std::mem::take(global);
            let sized = prim == Some(Primitive::Special(Special::BoxDimen));
            let quantity = sized
                || matches!(meaning, Meaning::Register(..))
                || matches!(prim, Some(Primitive::Register(_)))
                || prim.is_some_and(Primitive::is_parameter);
            let read = quantity && operand;
            if let (true, Some(Primitive::Register(kind))) = (read, prim) {
                numbered = Some((kind, None, false));
            }
            (operand, test) = match prim {
                _ if quantity => (!read, test),
                Some(Primitive::If(_)) => (true, true),
                Some(Primitive::Text(TextOf::The | TextOf::Number | TextOf::Roman) | Primitive::Expr(_)) => {
                    (true, false)
                }
                _ => (false, false),
            };
            let after = self.prim_at(before) == Some(Primitive::Defer(Deferred::Group));
            let inside = grouped - i64::from(after);
            let mut left = grouped;
            if called {
                fx.called.insert(cs);
            }
            let copies = fx.lets.iter().filter(|l| called && l.0 == cs).map(|l| l.1);
            for source in copies.collect::<Vec<_>>() {
                match self.env.meaning(source) {
                    Meaning::Macro(m) => {
                        let rest = &text[i + 1..];
                        left = left.min(self.call_effects((source, &*m), rest, (level, inside), dropped, fx, span).0);
                    }
                    Meaning::Primitive(Primitive::EndGroup) => left = left.min(grouped - 1),
                    _ => {}
                }
                taken = true;
            }
            taken |= called && matches!(meaning, Meaning::Unknown);
            match meaning {
                Meaning::Undefined if defines => fx.fresh.push(cs),
                Meaning::Undefined if level == 0 && compared.0 == 0 && called => {
                    fx.handed.push(cs);
                    if !taken && i >= args && braces.iter().all(Option::is_none) {
                        fx.run.push(cs);
                    }
                    taken = true;
                }
                Meaning::Macro(ref m) if called => {
                    let lits = m.parameter_text.items.iter().rev().filter_map(|p| match p {
                        ParamItem::Lit(tok @ Tok::Cs(_)) => Some((*tok, braces.len(), i)),
                        _ => None,
                    });
                    delimiters.extend(lits);
                    caller = Some(cs);
                    let (after, read) =
                        self.call_effects((cs, &**m), &text[i + 1..], (level, inside), dropped, fx, span);
                    left = left.min(after);
                    args = args.max(i + 1 + read);
                    taken |= read == 0 && !m.plain() || self.call_reads_on(m);
                    if let Some(target) = self.name_ahead(&text[i + 1 + read..])
                        && *fx
                            .ahead
                            .entry((cs, read > 0))
                            .or_insert_with(|| self.defines_ahead(cs, read > 0, &mut fx.left))
                    {
                        match self.env.meaning(target) {
                            Meaning::Undefined => fx.fresh.push(target),
                            _ => fx.redefined.push((target, None, false)),
                        }
                    }
                }
                Meaning::Unknown if called => {
                    left = left.min(self.unknown_effects((cs, &text[i + 1..]), (level, inside), dropped, fx, span));
                }
                Meaning::Register(kind, _) if !read && assignable(kind) && kept(&mut global) => {
                    let reg = self.storage(cs);
                    fx.regs.push((reg, kind));
                }
                Meaning::Primitive(p) => match p {
                    Primitive::Command(Syntax::SetBox) => numbered = Some((RegKind::Box, None, true)),
                    _ if sized && !read => numbered = Some((RegKind::Box, None, true)),
                    Primitive::Register(kind) if !read && assignable(kind) => numbered = Some((kind, None, true)),
                    _ if p.is_parameter() && !read => {
                        let out = global;
                        if kept(&mut global) {
                            fx.params.push((self.env.identity(cs), out));
                        }
                    }
                    Primitive::CatcodeAssign if kept(&mut global) => {
                        fx.codes.push((None, self.code_target(&text[i + 1..])))
                    }
                    Primitive::CharCode(table) if kept(&mut global) => {
                        fx.codes.push((Some(table), self.code_target(&text[i + 1..])))
                    }
                    Primitive::Endinput => {
                        if let Some(file) = self.innermost_file() {
                            self.may_have_ended.insert(file);
                        }
                    }
                    Primitive::Message { error: true } => fx.raises |= level == 0,
                    Primitive::Read | Primitive::Command(Syntax::ReadLine) => reading = true,
                    _ => {}
                },
                _ => {}
            }
            grouped = left;
            let put_off = i > 0 && self.prim_at(text.get(i - 1)) == Some(Primitive::ExpandAfter);
            compared = match prim {
                Some(Primitive::If(Cond::Defined)) => (1, u8::from(!put_off)),
                Some(Primitive::If(Cond::IfX)) => (2, if put_off { 0 } else { 2 }),
                Some(Primitive::If(_)) => (2, 0),
                _ => (compared.0.saturating_sub(1), compared.1.saturating_sub(1)),
            };
            defines = self.defines_next(cs);
            // After `\expandafter` the token past it expands first
            // (`\expandafter\__int_sep:\int_value:w`), so it is no target.
            let deferred = i > 0
                && self.prim_at(text.get(i - 1)) == Some(Primitive::ExpandAfter)
                && self.prim_at(text.get(i + 1)) != Some(Primitive::ExpandAfter)
                && text.get(i + 1).and_then(|t| t.cs()).is_some_and(|n| self.expandable(n));
            if defines && !deferred {
                definer = prim;
            }
        }
        grouped
    }

    /// A value counts only where no digit can follow it, since `=1\x` may go on.
    fn code_target(&self, text: &[Token]) -> (Option<char>, Option<i64>) {
        let toks: Vec<Tok> = text.iter().map(|t| t.tok).take(24).collect();
        let spaces = |at: &mut usize| *at += toks[*at..].iter().take_while(|t| matches!(t, Tok::Chr(' ', _))).count();
        let digits = |at: &mut usize| {
            let mut n: Option<i64> = None;
            while let Some(Tok::Chr(c, Catcode::Other)) = toks.get(*at)
                && c.is_ascii_digit()
            {
                n = Some(n.unwrap_or(0).saturating_mul(10) + i64::from(*c as u8 - b'0'));
                *at += 1;
            }
            let goes_on = match toks.get(*at) {
                Some(Tok::Cs(sym)) => self.expandable(*sym) || matches!(self.env.meaning(*sym), Meaning::Unknown),
                Some(Tok::Param(_)) => true,
                _ => false,
            };
            n.filter(|_| !goes_on)
        };
        let mut at = 0;
        spaces(&mut at);
        let named =
            matches!(toks.get(at), Some(Tok::Cs(sym)) if matches!(self.env.meaning(*sym), Meaning::Register(..)));
        let ch = match (toks.get(at), toks.get(at + 1)) {
            (Some(Tok::Chr('`', Catcode::Other)), next) => {
                at = (at + 2).min(toks.len());
                match next {
                    Some(Tok::Chr(c, _)) => Some(*c),
                    Some(Tok::Cs(sym)) => {
                        let name = crate::engine::tex::printed_name(self.out.interner.name(*sym));
                        let mut chars = name.chars();
                        chars.next().filter(|_| chars.next().is_none())
                    }
                    _ => None,
                }
            }
            _ if named => {
                at += 1;
                None
            }
            _ => digits(&mut at).and_then(crate::engine::tex::char_of),
        };
        spaces(&mut at);
        if matches!(toks.get(at), Some(Tok::Chr('=', Catcode::Other))) {
            at += 1;
            spaces(&mut at);
        }
        let value = if ch.is_some() || named { digits(&mut at) } else { None };
        (ch, value)
    }

    fn call_reads_on(&self, m: &MacroDef) -> bool {
        let calls = |t: &Token| match t.cs() {
            Some(cs) => matches!(self.env.meaning(cs), Meaning::Macro(_) | Meaning::Unknown),
            None => false,
        };
        matches!(m.replacement_text.last(), Some(Token { tok: Tok::Param(_), .. }))
            || m.replacement_text.iter().any(calls)
    }

    fn arm_end(&self, text: &[Token]) -> Option<usize> {
        let mut depth = 0usize;
        for (n, &t) in text.iter().enumerate() {
            match self.sure_prim(t)? {
                Some(Primitive::If(_)) => depth += 1,
                Some(Primitive::Fi) if depth == 0 => return Some(n),
                Some(Primitive::Fi) => depth -= 1,
                _ => {}
            }
        }
        None
    }

    fn name_ahead(&self, text: &[Token]) -> Option<Sym> {
        let mut rest = text.iter().filter(|t| !t.is_space()).skip_while(|t| t.tok == Tok::Chr('*', Catcode::Other));
        let first = rest.next()?;
        let name = match first.tok {
            Tok::Chr(_, Catcode::Begin) => {
                let name = rest.next()?;
                rest.next().filter(|t| matches!(t.tok, Tok::Chr(_, Catcode::End))).map(|_| name)?
            }
            _ => first,
        };
        name.cs().filter(|&s| !matches!(self.env.meaning(s), Meaning::Primitive(_)))
    }

    /// What the token an `\expandafter` chain expands first gives stays inside the braces open
    /// there. With none open, nothing past it is known.
    fn read_by_call<'t>(&self, text: &'t [Token], at: usize) -> Cow<'t, [Token]> {
        let puts_off = |i: usize| self.prim_at(text.get(i)) == Some(Primitive::ExpandAfter);
        if at == 0 || !puts_off(at - 1) {
            return Cow::Borrowed(&text[at + 1..]);
        }
        let (mut out, mut i) = (Vec::<Token>::new(), at + 1);
        while puts_off(i) {
            while puts_off(i) {
                i += 1;
            }
            out.extend(text.get(i).copied());
            i += 1;
        }
        let open = |cat: Catcode| out.iter().filter(|t| matches!(t.tok, Tok::Chr(_, c) if c == cat)).count();
        if open(Catcode::Begin) > open(Catcode::End) {
            out.extend_from_slice(text.get(i..).unwrap_or_default());
        }
        Cow::Owned(out)
    }

    fn waits_for(&self, sym: Sym, delimiter: Tok, left: &mut usize) -> bool {
        let mut seen = HashSet::from_iter([sym]);
        let mut queue = std::collections::VecDeque::from([(sym, 0u8)]);
        while let Some((sym, depth)) = queue.pop_front() {
            let Meaning::Macro(m) = self.env.meaning(sym) else { continue };
            if m.parameter_text.items.iter().any(|p| matches!(p, ParamItem::Lit(tok) if *tok == delimiter)) {
                return true;
            }
            let text: &[Token] = &m.replacement_text;
            if depth == self.limits.may_run_depth || text.len() > *left {
                continue;
            }
            *left -= text.len();
            self.env.walked.add(text.len());
            let called = text.iter().filter_map(|t| t.cs()).filter(|&cs| seen.insert(cs));
            queue.extend(called.map(|cs| (cs, depth + 1)));
        }
        false
    }

    /// `\renewcommand*\x` defines `\x` through a `\futurelet` and `\def#1`, though no argument
    /// shows it. Nearly every macro reaches both somewhere in an error message, so the depth is
    /// bounded by `limits.may_run_depth`.
    fn defines_ahead(&self, sym: Sym, shown: bool, left: &mut usize) -> bool {
        const ANY: u16 = u16::MAX;
        let near = self.limits.may_run_depth;
        let (mut looks, mut takes) = (false, false);
        let first = (sym, if shown { 0 } else { ANY });
        let mut seen: HashSet<(Sym, u16)> = HashSet::default();
        seen.insert(first);
        let mut queue = std::collections::VecDeque::from([(first, 0u8)]);
        while let Some(((sym, behind), depth)) = queue.pop_front() {
            let far = if looks { near.saturating_mul(2) } else { near };
            if depth > far {
                return false;
            }
            let Meaning::Macro(m) = self.env.meaning(sym) else { continue };
            let from_behind = |t: &Token| matches!(t.tok, Tok::Param(n) if behind & (1u16 << n.min(15)) != 0);
            let mut definer = None::<bool>;
            let text: &[Token] = &m.replacement_text;
            self.env.walked.add(text.len());
            for (i, t) in text.iter().enumerate() {
                if *left == 0 {
                    return true;
                }
                *left -= 1;
                let Some(cs) = t.cs() else {
                    takes |=
                        matches!(t.tok, Tok::Param(_)) && definer.is_some_and(|expanded| expanded || from_behind(t));
                    definer = definer.filter(|_| t.is_space());
                    continue;
                };
                match self.env.meaning(cs) {
                    Meaning::Primitive(Primitive::ExpandAfter) => definer = definer.map(|_| false),
                    Meaning::Primitive(Primitive::Let { future: true, .. }) => looks = true,
                    Meaning::Macro(called) => {
                        definer = None;
                        let passed = match arguments_in(&called, &self.read_by_call(text, i)) {
                            _ if called.parameter_text.arity == 0 => 0,
                            Some((args, _)) => (args.iter().zip(1u16..))
                                .filter(|(arg, _)| arg.iter().any(from_behind))
                                .fold(0, |bits, (_, n)| bits | (1u16 << n)),
                            None => ANY,
                        };
                        if seen.insert((cs, passed)) {
                            queue.push_back(((cs, passed), depth.saturating_add(1)));
                        }
                    }
                    _ => {
                        let put_off = i > 0 && self.prim_at(text.get(i - 1)) == Some(Primitive::ExpandAfter);
                        definer = self.defines_next(cs).then_some(put_off);
                    }
                }
            }
            if looks && takes {
                return true;
            }
        }
        false
    }

    fn join_effects(&mut self, mut fx: Effects, by: Sym, what: &str, span: Span) {
        fx.fresh.sort_unstable();
        fx.fresh.dedup();
        fx.fresh.retain(|&name| matches!(self.env.meaning(name), Meaning::Undefined));
        fx.handed.sort_unstable();
        fx.handed.dedup();
        fx.handed.retain(|name| !fx.fresh.contains(name));
        let written: HashSet<Sym> = (fx.redefined.iter().map(|r| r.0)).chain(fx.fresh.iter().copied()).collect();
        let mut redefined: Vec<(Sym, Meaning, bool)> = Vec::new();
        for &(name, source, global) in &fx.redefined {
            let new = source.filter(|s| !written.contains(s)).map_or(Meaning::Unknown, |s| self.env.meaning(s));
            let new = (name, new, global);
            if self.env.meaning(name) != new.1 && !redefined.contains(&new) {
                redefined.push(new);
            }
        }
        fx.regs.sort_unstable_by_key(|&(reg, _)| reg);
        fx.regs.dedup_by_key(|&mut (reg, _)| reg);
        for &name in &fx.fresh {
            self.prefixes.global = true;
            self.define(name, Meaning::Unknown, by, DefMode::Declare, span);
        }
        for &name in &fx.handed {
            self.env.may_define(name);
        }
        for (name, new, global) in &redefined {
            // Joined where it stands, so a group's end puts back what the group saved.
            let new = Binding::builtin(new.clone());
            let mark = self.env.assignments;
            let joined = join_slot(self.env.slot_at(name.0), Some(new), self.env.sets);
            let Some(joined) = joined.map(|b| Binding { certain: false, ..b }) else { continue };
            self.env.put_widened(*name, joined);
            if *global {
                self.env.maybe_global(mark);
            }
        }
        for &(reg, kind) in &fx.regs {
            self.env.set_value(reg, top(kind), true);
        }
        fx.kinds.sort_unstable_by_key(|k| *k as u8);
        fx.kinds.dedup();
        for &kind in &fx.kinds {
            self.weaken_registers(kind, None, top(kind), true);
        }
        fx.boxes.sort_unstable();
        fx.boxes.dedup();
        for &n in &fx.boxes {
            match n {
                Some(n) => self.weaken_boxes_within([(n, n); 2], true),
                None => self.weaken_boxes(true),
            }
        }
        fx.params.sort_unstable();
        fx.params.dedup();
        for &(param, global) in &fx.params {
            self.env.set_value(param, Value::Unknown, global);
        }
        for &(table, (ch, value)) in &fx.codes {
            let cats = value.filter(|v| (0..16).contains(v)).map_or(crate::engine::tex::ANY_CAT, |v| 1 << v);
            let value = value.map_or(Value::Unknown, Value::Int);
            match (table, ch) {
                (None, Some(ch)) => self.set_catcode_may(ch, self.catcodes.cats(ch) | cats, None),
                (None, None) => self.set_catcodes_reach(None, cats, span),
                (Some(table), Some(ch)) => self.join_code(table, ch, &value, false, span),
                (Some(table), None) => self.weaken_code_table(table, None, &value, false),
            }
        }
        let quantities = fx.regs.len() + fx.kinds.len() + fx.boxes.len() + fx.params.len() + fx.codes.len();
        let mut names = [fx.fresh, fx.handed].concat();
        names.extend(redefined.iter().map(|r| r.0));
        let past = fx.left == 0 || fx.deeper;
        if names.is_empty() && quantities == 0 && !past && !fx.raises {
            return;
        }
        names.sort_unstable();
        names.dedup();
        let names: Vec<String> = names.iter().map(|&n| format!("\\{}", self.name(n))).collect();
        let raises = if fx.raises { ". It may raise an error" } else { "" };
        let more = match (fx.left == 0, fx.deeper) {
            (true, _) => ". It reached more code than was read",
            (false, true) => ". It reached macros deeper than limits.may_run_depth, whose writes are not followed",
            _ => "",
        };
        let severity = match (fx.raises, past) {
            (true, _) => Severity::Unsupported,
            (false, true) => Severity::Assumption,
            _ => Severity::Imprecision,
        };
        self.diagnose_as(
            severity,
            crate::analysis::facts::Code::JoinedCodeMayDefine,
            span,
            format!(
                "{what} may have run: {} may be defined and {quantities} registers, parameters or codes may hold any value{raises}{more}",
                if names.is_empty() { "no name".to_string() } else { names.join(", ") },
            ),
        );
    }

    fn named_csnames(&mut self, text: &Rc<[Token]>, span: Span) -> Rc<[Token]> {
        let prim = |m: &Self, t: &Token| t.cs().and_then(|cs| m.env.meaning(cs).prim());
        if !text.iter().any(|t| prim(self, t) == Some(Primitive::Csname)) {
            return text.clone();
        }
        let mut out: Vec<Token> = Vec::with_capacity(text.len());
        let mut i = 0;
        while i < text.len() {
            let t = text[i];
            let end = (prim(self, &t) == Some(Primitive::Csname))
                .then(|| text[i + 1..].iter().position(|u| prim(self, u) == Some(Primitive::Endcsname)))
                .flatten();
            let Some(end) = end else {
                out.push(t);
                i += 1;
                continue;
            };
            let inner = &text[i + 1..i + 1 + end];
            let chr = |u: &Token| if let Tok::Chr(c, _) = u.tok { Some(c) } else { None };
            let chars: Option<String> = inner.iter().map(chr).collect();
            let defined = out
                .iter()
                .rev()
                .find(|u| prim(self, u) != Some(Primitive::ExpandAfter))
                .is_some_and(|u| matches!(prim(self, u), Some(Primitive::Def { .. } | Primitive::Let { .. })));
            if defined || chars.is_some() {
                let mut at = out.len();
                while at > 0 {
                    at -= 1;
                    let from = out[..at].iter().rposition(|u| prim(self, u) != Some(Primitive::ExpandAfter));
                    let from = from.map_or(0, |n| n + 1);
                    if from == at {
                        break;
                    }
                    out.drain(from..at);
                    at = from;
                }
            }
            match chars {
                Some(name) => out.push(Token::new(Tok::Cs(self.intern(&name)), t.span)),
                None if defined => {
                    let prefix: String = inner.iter().map_while(chr).collect();
                    let reversed: String = inner.iter().rev().map_while(chr).collect();
                    let suffix: String = reversed.chars().rev().collect();
                    out.push(self.unknown_name_token(&prefix, &suffix, TextClass::ANY, None, span));
                }
                None => {
                    out.extend_from_slice(&text[i..=i + 1 + end]);
                }
            }
            i += end + 2;
        }
        Rc::from(out)
    }
}

fn arguments_in(m: &MacroDef, text: &[Token]) -> Option<(Vec<Vec<Token>>, usize)> {
    if m.arg_spec.is_some() || m.parameter_text.brace_end || m.parameter_text.arity == 0 {
        return None;
    }
    let items = &m.parameter_text.items;
    let (mut args, mut at) = (Vec::new(), 0);
    for (i, item) in items.iter().enumerate() {
        if let ParamItem::Lit(lit) = item {
            if text.get(at)?.tok != *lit {
                return None;
            }
            at += 1;
            continue;
        }
        let ends: Vec<Tok> =
            items[i + 1..].iter().map_while(|p| if let ParamItem::Lit(t) = p { Some(*t) } else { None }).collect();
        if ends.is_empty() {
            at += text[at..].iter().take_while(|t| t.is_space()).count();
        }
        let (from, mut depth) = (at, 0usize);
        let mut one = true;
        loop {
            let ended = match ends.is_empty() {
                true => at > from,
                false => ends.iter().enumerate().all(|(k, e)| text.get(at + k).is_some_and(|t| t.tok == *e)),
            };
            if depth == 0 && ended {
                break;
            }
            one &= depth > 0 || at == from;
            match text.get(at)?.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) => depth = depth.checked_sub(1)?,
                _ => {}
            }
            at += 1;
        }
        let arg = &text[from..at];
        let braced = one && matches!(arg.first(), Some(Token { tok: Tok::Chr(_, Catcode::Begin), .. }));
        args.push(if braced { arg[1..arg.len() - 1].to_vec() } else { arg.to_vec() });
    }
    Some((args, at))
}
