//! What code may do that no path runs: code a join made unknown ([`Machine::may_run`]) and text a cut drops
//! ([`Machine::may_run_dropped`]).

use super::explore::Closing;
use super::*;
use crate::engine::builtins::{CodeTable, Cond, Deferred, Prefix, Primitive, Special, Syntax, TextOf, expandable};
use crate::engine::env::{Binding, join_slot};
use crate::engine::tex::{ParamItem, RegKind};
use crate::engine::value::Value;

/// A code table, `None` where not known, and the character and value set there.
type CodeSet = (Option<CodeTable>, (Option<char>, Option<i64>));
/// Bodies already followed, and whether inside a group.
type Bodies = HashSet<(Vec<Tok>, bool)>;

/// What code may do.
#[derive(Default)]
struct Effects {
    /// Undefined names it defines.
    fresh: Vec<Sym>,
    /// Undefined names in the text itself, no target there: a command before one may define it.
    handed: Vec<Sym>,
    /// Those no command before them takes: TeX stops there with an error, unless the text defines them.
    run: Vec<Sym>,
    /// Names it gives a new meaning, whose meaning that is (`\let`), and whether it outlives the group.
    redefined: Vec<(Sym, Option<Sym>, bool)>,
    regs: Vec<(Sym, RegKind)>,
    /// Registers of a kind whose number is not known.
    kinds: Vec<RegKind>,
    boxes: Vec<Option<i64>>,
    /// Names of fonts it loads.
    fonts: Vec<Sym>,
    params: Vec<(Sym, bool)>,
    codes: Vec<CodeSet>,
    /// It raises an error.
    raises: bool,
    /// Macros past the depth followed, or a target not known.
    deeper: bool,
    /// Tokens still read.
    left: usize,
}

impl Effects {
    /// A write of register `n` of `kind`, `None` where the number is not known.
    fn register(&mut self, m: &mut Machine, kind: RegKind, n: Option<i64>) {
        match (kind, n) {
            (RegKind::Box, n) => self.boxes.push(n),
            (_, Some(n)) => self.regs.push((m.register_sym(kind, n), kind)),
            (_, None) => self.kinds.push(kind),
        }
    }
}

/// A text to read: how many macros deep it stands, and how many groups its code opened around it.
struct Code {
    text: Rc<[Token]>,
    level: u8,
    grouped: usize,
    /// Its first `{` begins a group, not an argument.
    begins: bool,
}

fn assignable(kind: RegKind) -> bool {
    matches!(kind, RegKind::Count | RegKind::Dimen | RegKind::Skip | RegKind::MuSkip | RegKind::Toks)
}

/// Any value of its kind: `\advance` leaves no number in the word unreached (tex.web § 1238).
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

    /// Whether the next name after `sym` is its target.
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

    /// Unknown text that may hold code runs: what that code may do is done, over-approximated. A
    /// name it, or a macro it reaches, may define that has no meaning yet may now have one: a
    /// fresh name, as for a `\def` of an unknown name. One with a meaning may have the new one too. A
    /// register, box, parameter, font, catcode or code it may touch may now hold any value of its
    /// kind. Past the depth followed that is an assumption, and an error the text itself raises is a gap.
    /// `texts` is code known in order, `named` names known in no order.
    pub(crate) fn may_run(&mut self, by: Sym, named: &[Sym], texts: &[&[Token]], span: Span) {
        let texts = texts.iter().map(|t| Code { text: Rc::from(*t), level: 0, grouped: 0, begins: true }).collect();
        let mut effects = self.effects_of(named, texts, false, span);
        effects.handed.clear();
        self.join_effects(effects, by, "code a join made unknown", span);
    }

    /// A cut drops `text`, code TeX reads on in: what it may do is done, as if it ran ([`Machine::may_run`]). Every
    /// cut comes here: in silence it would claim that the text assigns nothing. `groups`: how many the cut closed that
    /// the text itself would have closed, so its local assignments up to there are gone with them. A name in `but` is
    /// left to the caller.
    pub(super) fn may_run_dropped(&mut self, text: &[Token], groups: usize, but: &[Sym], span: Span) {
        if text.is_empty() || self.halted {
            return;
        }
        let mut texts = vec![Code { text: Rc::from(text), level: 0, grouped: groups, begins: false }];
        let mut named = Vec::new();
        for &t in text {
            named.extend(self.typed_shape(t).map(|(_, _, names)| names).unwrap_or_default());
            let members = self.one_of_members(t).unwrap_or_default();
            texts.extend(members.into_iter().map(|text| Code { text, level: 0, grouped: groups, begins: false }));
        }
        let mut effects = self.effects_of(&named, texts, true, span);
        let kept = |s: &Sym| !but.contains(s);
        effects.fresh.retain(kept);
        effects.handed.retain(kept);
        effects.redefined.retain(|r| kept(&r.0));
        effects.regs.retain(|r| kept(&r.0));
        self.join_effects(effects, self.unknown, "text a cut dropped", span);
    }

    /// A cut drops the call of `sym` with the arguments it read ([`Machine::may_run_dropped`]).
    pub(super) fn may_run_call(&mut self, sym: Sym, arguments: &[Vec<Token>], span: Span) {
        let texts: Vec<&[Token]> = arguments.iter().map(Vec::as_slice).collect();
        self.may_run(sym, &[sym], &texts, span);
    }

    /// Pops the list on top and adds what it had left to read to `dropped`, in reading order.
    pub(super) fn drop_list(&mut self, dropped: &mut Vec<Token>) {
        match self.input.last() {
            Some(Frame::Tokens { toks, pos, .. }) => dropped.extend_from_slice(toks.get(*pos..).unwrap_or_default()),
            Some(Frame::Returned(back)) => dropped.extend(back.iter().rev()),
            _ => {}
        }
        self.pop_frame();
    }

    fn effects_of(&mut self, named: &[Sym], mut texts: Vec<Code>, dropped: bool, span: Span) -> Effects {
        // The code reached is read up to this many tokens.
        let mut fx = Effects { left: self.cfg.limits.expansion_tokens, ..Effects::default() };
        let mut seen: HashSet<(Sym, bool)> = HashSet::default();
        let mut bodies: HashSet<(Vec<Tok>, bool)> = HashSet::default();
        // The text's own names come in no order: with a defining command
        // among them, each may be what it defines.
        let defines = named.iter().any(|&cs| self.defines_next(cs));
        for &cs in named {
            match self.env.meaning(cs) {
                Meaning::Undefined if defines => fx.fresh.push(cs),
                Meaning::Register(kind, _) if assignable(kind) => {
                    let reg = self.storage(cs);
                    fx.regs.push((reg, kind));
                }
                Meaning::Macro(m) if seen.insert((cs, false)) => {
                    texts.push(Code { text: m.replacement_text.rc(), level: 1, grouped: 0, begins: true })
                }
                _ => {}
            }
        }
        while let Some(code) = texts.pop() {
            self.env.walked.add(code.text.len());
            self.code_effects(code, dropped, &mut fx, &mut texts, (&mut seen, &mut bodies), span);
            if fx.left == 0 {
                break;
            }
        }
        fx.raises |= fx.run.iter().any(|name| !fx.fresh.contains(name));
        fx
    }

    /// Adds to `fx` what `code` may do, and to `texts` the macros it calls, each once: by name, or by its text with
    /// the arguments put in.
    fn code_effects(
        &mut self,
        code: Code,
        dropped: bool,
        fx: &mut Effects,
        texts: &mut Vec<Code>,
        (seen, bodies): (&mut HashSet<(Sym, bool)>, &mut Bodies),
        span: Span,
    ) {
        let Code { text, level, mut grouped, begins } = code;
        let text = self.named_csnames(&text, span);
        // A register numbered in the text, and whether it is written.
        let (mut defines, mut numbered) = (false, None::<(RegKind, Option<i64>, bool)>);
        // A definition inside a group the text opens and closes is gone when it ends; a `\global`
        // one is not.
        let (mut global, mut definer) = (false, None::<Primitive>);
        // The open braces: a group's as `None`. An argument's or a definition's text may run later or never, so the
        // groups it closes count and those it opens do not: the count at its `{`.
        let mut braces: Vec<Option<usize>> = Vec::new();
        // The braces of texts TeX expands and does not run (tex.web § 477): the body of an `\edef`, the text of a
        // `\write`. `expands`: such a command waits for its `{`.
        let (mut expanded, mut expands) = (Vec::<usize>::new(), false);
        // The open conditionals: the groups open before, and the fewest an arm left open.
        let mut conds: Vec<(usize, usize)> = Vec::new();
        // A quantity here is read, not assigned: the value after a target (`\escapechar\m@ne`), the
        // operand of `\the`, a test or an expression, and after a test's relation.
        let (mut operand, mut test) = (false, false);
        // The delimiters a macro called here reads up to: never code.
        let mut delimiters: Vec<(Tok, usize)> = Vec::new();
        // How many tokens a test still compares, and where a `\let`'s source stands: names there do not run.
        let (mut compared, mut source_at) = (0u8, None::<usize>);
        // `\read⟨number⟩to` waits for its target.
        let mut reading = false;
        let memo = &mut Closing::default();
        // An arm TeX skips ends here.
        let mut past = 0;
        for (i, t) in text.iter().enumerate() {
            fx.left = fx.left.saturating_sub(1);
            if i < past {
                continue;
            }
            let meaning = t.cs().map(|cs| self.env.meaning(cs));
            let prim = meaning.as_ref().and_then(|m| m.prim());
            // It only puts its token off: a definer before it still takes the next name.
            if prim == Some(Primitive::ExpandAfter) {
                continue;
            }
            // In expanded text it hands the next token on as it is (§ 367): `\edef\x{\def\noexpand\y{}}` names `\y`.
            // In text that runs, the definer before it gives `\noexpand` itself a meaning.
            if prim == Some(Primitive::NoExpand) && !expanded.is_empty() {
                continue;
            }
            if let Some((kind, n, write)) = numbered {
                let mut kept = || write && (grouped == 0 || std::mem::take(&mut global));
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
                    // `\count\z@`: a `\chardef` constant names one; else any.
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
                        // A register naming the number is read.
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
                        // A command that takes no argument (`\hbox{`).
                        _ => self.prim_at(before).is_some_and(|p| {
                            !expandable(p) && !matches!(p, Primitive::Def { .. } | Primitive::Let { .. })
                        }),
                    };
                    if std::mem::take(&mut expands) {
                        expanded.push(braces.len());
                    }
                    braces.push((!group).then_some(grouped));
                    grouped += usize::from(group);
                }
                Tok::Chr(_, Catcode::End) => {
                    match braces.pop() {
                        Some(Some(before)) => grouped = grouped.min(before),
                        _ => grouped = grouped.saturating_sub(1),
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
            // A definer's target is the next token, spaces aside: a character there names
            // no known name, a parameter one the call hands over.
            let (Some(cs), Some(meaning)) = (t.cs(), meaning) else {
                if !t.is_space() {
                    fx.deeper |= definer.take().is_some() && matches!(t.tok, Tok::Param(_));
                    if !matches!(t.tok, Tok::Chr(_, Catcode::End)) {
                        compared = compared.saturating_sub(1);
                    }
                }
                continue;
            };
            if delimiters.last() == Some(&(t.tok, braces.len())) {
                delimiters.pop();
                definer = None;
                continue;
            }
            // A `\let`'s source is copied, not obeyed.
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
                Some(Primitive::EndGroup) => grouped = grouped.saturating_sub(1),
                Some(Primitive::If(_)) => conds.push((grouped, usize::MAX)),
                Some(Primitive::Else | Primitive::Or) => match conds.last_mut() {
                    Some((before, least)) => {
                        *least = (*least).min(grouped);
                        grouped = *before;
                    }
                    // The arm the dropped text stands in ends here: TeX skips the others.
                    None => match self.arm_end(&text[i + 1..]).filter(|_| dropped && level == 0 && braces.is_empty()) {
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
            // `\read⟨number⟩to⟨name⟩`: the name after the `o`.
            if reading && matches!(before, Some(Token { tok: Tok::Chr('o', _), .. })) {
                (reading, defines, definer) = (false, true, Some(Primitive::Read));
            }
            if let Some(how) = definer.take() {
                // `\gdef`, `\xdef`, `\global\let` outlive the group.
                let out = matches!(how, Primitive::Def { global: true, .. } | Primitive::Let { global: true, .. })
                    || std::mem::take(&mut global);
                if matches!(how, Primitive::Let { .. }) {
                    let next = text[i + 1..].iter().position(|t| !matches!(t.tok, Tok::Chr('=' | ' ', _)));
                    source_at = next.map(|n| i + 1 + n);
                }
                if how == Primitive::FontDef {
                    fx.fonts.push(cs);
                }
                if !matches!(meaning, Meaning::Undefined) && (grouped == 0 || out) {
                    let source = source_at.filter(|_| matches!(how, Primitive::Let { future: false, .. }));
                    fx.redefined.push((cs, source.and_then(|at| text[at].cs()), out));
                }
            } else if (matches!(prim, Some(Primitive::FontIdent(_))) && source_at != Some(i) && !operand
                || fx.fonts.contains(&cs))
                && (grouped == 0 || global)
            {
                let font = self.intern("\u{4}font");
                fx.params.push((font, std::mem::take(&mut global)));
            }
            if matches!(prim, Some(Primitive::Prefix(Prefix::Global))) {
                global = true;
            }
            // A parameter or code set in a group the code opens is put back.
            let kept = |global: &mut bool| grouped == 0 || std::mem::take(global);
            let sized = prim == Some(Primitive::Special(Special::BoxDimen));
            let quantity = sized
                || matches!(meaning, Meaning::Register(..))
                || matches!(prim, Some(Primitive::Register(_)))
                || prim.is_some_and(Primitive::is_parameter);
            let read = quantity && operand;
            if let (true, Some(Primitive::Register(kind))) = (read, prim) {
                numbered = Some((kind, None, false));
            }
            // A target's value follows it; a read operand ends one.
            (operand, test) = match prim {
                _ if quantity => (!read, test),
                Some(Primitive::If(_)) => (true, true),
                Some(Primitive::Text(TextOf::The | TextOf::Number | TextOf::Roman) | Primitive::Expr(_)) => {
                    (true, false)
                }
                _ => (false, false),
            };
            match meaning {
                Meaning::Undefined if defines => fx.fresh.push(cs),
                Meaning::Undefined if level == 0 && compared == 0 && source_at != Some(i) => {
                    fx.handed.push(cs);
                    let brace = matches!(before, Some(Token { tok: Tok::Chr(_, Catcode::Begin), .. }));
                    let taken = before.and_then(|t| t.cs()).is_some_and(|s| self.env.meaning(s).as_macro().is_some());
                    if !brace && !taken {
                        fx.run.push(cs);
                    }
                }
                Meaning::Macro(ref m) => {
                    let lits = m.parameter_text.items.iter().rev().filter_map(|p| match p {
                        ParamItem::Lit(tok @ Tok::Cs(_)) => Some((*tok, braces.len())),
                        _ => None,
                    });
                    delimiters.extend(lits);
                    // `\aftergroup` puts its token behind the group.
                    let after = self.prim_at(before) == Some(Primitive::Defer(Deferred::Group));
                    let inside = if after { 0 } else { grouped };
                    let given = arguments_in(m, &text[i + 1..]);
                    if level >= self.limits.may_run_depth {
                        fx.deeper |= !seen.contains(&(cs, false));
                    } else {
                        let filled = (given.as_ref())
                            .filter(|(args, _)| args.iter().any(|a| !a.is_empty()))
                            .and_then(|(args, _)| substitute(m, args, fx.left));
                        let body = match filled {
                            Some(body) => {
                                let new = bodies.insert((body.iter().map(|t| t.tok).collect(), inside > 0));
                                new.then_some(body)
                            }
                            None => {
                                let new =
                                    seen.insert((cs, inside > 0)) && (inside == 0 || !seen.contains(&(cs, false)));
                                new.then(|| m.replacement_text.rc())
                            }
                        };
                        texts.extend(body.map(|text| Code { text, level: level + 1, grouped: inside, begins: true }));
                    }
                    // The groups it closes count, not those it opens: a call may not get that far.
                    let closes: i64 = m.replacement_text.iter().map(|t| self.closing(t, memo).1).sum();
                    grouped = grouped.saturating_sub(usize::try_from(closes).unwrap_or(0));
                    let n = given.map_or(0, |g| g.1);
                    if let Some(target) = self.name_ahead(&text[i + 1 + n..])
                        && self.defines_ahead(cs, &mut fx.left)
                    {
                        match self.env.meaning(target) {
                            Meaning::Undefined => fx.fresh.push(target),
                            _ => fx.redefined.push((target, None, false)),
                        }
                    }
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
                        fx.codes.push((None, code_target(&text[i + 1..], &self.out.interner)))
                    }
                    Primitive::CharCode(table) if kept(&mut global) => {
                        fx.codes.push((Some(table), code_target(&text[i + 1..], &self.out.interner)))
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
            compared = match prim {
                Some(Primitive::If(Cond::Defined)) => 1,
                Some(Primitive::If(_)) => 2,
                _ => compared.saturating_sub(1),
            };
            defines = self.defines_next(cs);
            // After `\expandafter` the token past it expands first (`\expandafter\__int_sep:\int_value:w`,
            // a separator that is `\let`): that token is no target. In a chain (`\expandafter\def\expandafter\x`) it is.
            let deferred = i > 0
                && self.prim_at(text.get(i - 1)) == Some(Primitive::ExpandAfter)
                && self.prim_at(text.get(i + 1)) != Some(Primitive::ExpandAfter)
                && text.get(i + 1).and_then(|t| t.cs()).is_some_and(|n| self.expandable(n));
            if defines && !deferred {
                definer = prim;
            }
        }
    }

    /// How many tokens of `text` stand before the `\fi` of the conditional it stands in.
    fn arm_end(&self, text: &[Token]) -> Option<usize> {
        let mut depth = 0usize;
        for (n, &t) in text.iter().enumerate() {
            match self.cond_prim(t) {
                Some(Primitive::If(_)) => depth += 1,
                Some(Primitive::Fi) if depth == 0 => return Some(n),
                Some(Primitive::Fi) => depth -= 1,
                _ => {}
            }
        }
        None
    }

    /// The name a command that looks ahead may take from `text`: alone or in braces, a star before it aside.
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

    /// Whether `sym` reaches a look at the next token (`\futurelet`) and a definition of a name it is given
    /// (`\def#1`): the name behind such a call (`\renewcommand*\x`) may be the one, though no argument shows it.
    fn defines_ahead(&self, sym: Sym, left: &mut usize) -> bool {
        let (mut looks, mut takes) = (false, false);
        let mut seen: HashSet<Sym> = HashSet::default();
        seen.insert(sym);
        let mut queue = vec![sym];
        while let Some(sym) = queue.pop() {
            let Meaning::Macro(m) = self.env.meaning(sym) else { continue };
            let mut definer = false;
            self.env.walked.add(m.replacement_text.len());
            for t in m.replacement_text.iter() {
                if *left == 0 {
                    return true;
                }
                *left -= 1;
                let Some(cs) = t.cs() else {
                    takes |= definer && matches!(t.tok, Tok::Param(_));
                    definer &= t.is_space();
                    continue;
                };
                match self.env.meaning(cs) {
                    Meaning::Primitive(Primitive::ExpandAfter) => {}
                    Meaning::Primitive(Primitive::Let { future: true, .. }) => looks = true,
                    Meaning::Macro(_) => {
                        definer = false;
                        if seen.insert(cs) {
                            queue.push(cs);
                        }
                    }
                    _ => definer = self.defines_next(cs),
                }
            }
            if looks && takes {
                return true;
            }
        }
        false
    }

    /// Joins what code may do into the state, and says so.
    fn join_effects(&mut self, mut fx: Effects, by: Sym, what: &str, span: Span) {
        fx.fresh.sort_unstable();
        fx.fresh.dedup();
        fx.fresh.retain(|&name| matches!(self.env.meaning(name), Meaning::Undefined));
        fx.handed.sort_unstable();
        fx.handed.dedup();
        fx.handed.retain(|name| !fx.fresh.contains(name));
        // The code may give a `\let`'s source a new meaning too: then the copy's is not known.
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
            // Joined where it stands: a group's end puts back what the group saved. A global one reaches past the
            // groups, whose saved meanings the join does not hold.
            let past = *global && self.env.level_of(name.0) > 0;
            let new = Binding::builtin(if past { Meaning::Unknown } else { new.clone() });
            let Some(mut joined) = join_slot(self.env.slot_at(name.0), Some(new), self.env.sets) else { continue };
            joined.certain = false;
            match past {
                true => self.env.set(*name, joined, true),
                false => self.env.put_widened(*name, joined),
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
            let cats = value.filter(|v| (0..16).contains(v)).map_or(u16::MAX, |v| 1 << v);
            let value = value.map_or(Value::Unknown, Value::Int);
            match (table, ch) {
                (None, Some(ch)) => self.set_catcode_may(ch, self.catcodes.cats(ch) | cats, None),
                (None, None) => self.set_catcodes_reach(None, u16::MAX, span),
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
        self.diagnose(
            severity,
            "joined-code-may-define",
            span,
            format!(
                "{what} may have run: {} may be defined and {quantities} registers, parameters or codes may hold any value{raises}{more}",
                if names.is_empty() { "no name".to_string() } else { names.join(", ") },
            ),
        );
    }

    /// `text` with each `\csname…\endcsname` of characters as the name it builds, for
    /// [`Machine::may_run`]. One a definition names that holds more is a name of unknown text
    /// around the known characters.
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
            // `\expandafter\def\csname…`: the name built is the target.
            if defined {
                while out.last().is_some_and(|u| prim(self, u) == Some(Primitive::ExpandAfter)) {
                    out.pop();
                }
                let at = out.len() - 1;
                let mut k = at;
                while k > 0 && prim(self, &out[k - 1]) == Some(Primitive::ExpandAfter) {
                    k -= 1;
                }
                out.drain(k..at);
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

/// The arguments a call of `m` takes from `text`, where they stand there whole, and how many tokens they are.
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
        // Whether the argument is one group, whose braces go (tex.web § 393).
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

/// The character and value `\catcode`/`\lccode`… set in `text`, which follows the command:
/// `` `\x `` or `` `x `` or digits, `=`, digits.
fn code_target(text: &[Token], interner: &Interner) -> (Option<char>, Option<i64>) {
    let toks: Vec<Tok> = text.iter().map(|t| t.tok).filter(|t| !matches!(t, Tok::Chr(' ', _))).take(16).collect();
    let digits = |at: &mut usize| {
        let mut n: Option<i64> = None;
        while let Some(Tok::Chr(c, Catcode::Other)) = toks.get(*at)
            && c.is_ascii_digit()
        {
            n = Some(n.unwrap_or(0).saturating_mul(10) + i64::from(*c as u8 - b'0'));
            *at += 1;
        }
        n
    };
    let mut at = 0;
    let ch = match toks.first() {
        Some(Tok::Chr('`', Catcode::Other)) => {
            at = 2;
            match toks.get(1) {
                Some(Tok::Chr(c, _)) => Some(*c),
                Some(Tok::Cs(sym)) => {
                    let mut chars = interner.name(*sym).chars();
                    chars.next().filter(|_| chars.next().is_none())
                }
                _ => None,
            }
        }
        _ => digits(&mut at).and_then(|n| u32::try_from(n).ok()).and_then(char::from_u32),
    };
    if matches!(toks.get(at), Some(Tok::Chr('=', Catcode::Other))) {
        at += 1;
    }
    (ch, ch.and(digits(&mut at)))
}
