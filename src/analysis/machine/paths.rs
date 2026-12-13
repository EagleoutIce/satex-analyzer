//! Path restore and splits of one-of values.

use super::*;
use crate::engine::value::Value;

impl<'a> Machine<'a> {
    // A path's state, and the same written over a start saved before
    // (`save_into`): what it still shares with the running state is kept, so
    // a command that makes no choice pays no reference count or free for it.
    path_fields! {
        trail input: input;
        table catcodes: catcodes;
        copy end_line: end_line;
        copy prefixes: prefixes;
        copy after_assignment: after_assignment;
        copy long_argument: long_argument;
        copy runaway: runaway;
        stack cds: cds;
        copy parted_by: parted_by;
        stack conds: conds;
        stack within: within;
        share env_stack: env_stack;
        share packages: packages;
        copy align_state: align_state;
        copy cell_base: cell_base;
        share section: section;
        share call_shape: call_shape;
        share summary_of: scratch.summary_of;
        share loop_bounds: scratch.loop_bounds;
        copy edef_depth: edef_depth;
        copy pdf_string: pdf_string;
        copy last_file: last_file;
        copy file_call: file_call;
        copy source_progress: source_progress;
        copy pages: pages;
        copy doc_mark: doc_mark;
        copy lines_read: lines_read;
        copy file_depth: file_depth;
        copy halted: halted;
        share streams: streams;
        share outputs: outputs;
        share pending: pending;
        share loaded: loaded;
        copy mode: mode;
        copy list: list;
        copy material: material;
        copy page_touched: page_touched;
        copy page_grew: page_grew;
        share natural: natural;
        copy main_tail: main_tail;
        copy main_depth: main_depth;
        share wild: wild;
        own quantity: quantity;
        copy noexpanded: noexpanded;
        copy last_named_cs: last_named_cs;
        copy identifying: identifying;
        own recent_file_spans: recent_file_spans;
        own file_calls: file_calls;
        copy reader: out.graph.reader;
        pool scans: scans;
        copy at_join: at_join;
        copy fi_mark: fi_mark;
        copy mode_split: mode_split;
        copy approximated: approximated;
        copy blind: blind;
        copy arm: arm;
        copy read_outside: read_outside;
        copy cut_taint: cut_taint;
        stack call_recs: call_recs;
        copy learn_forks: learn_forks;
        copy guard_seen: guard_seen;
        copy job_ended: job_ended;
        copy ran_off: ran_off;
        copy path_id: path_id;
        own scan_starts: scan_starts;
        copy script_pending: script_pending;
        copy math_operand: math_operand;
        own script_groups: script_groups;
    }

    /// The state a command starts from, for its reruns ([`Machine::explore`]),
    /// written over the last unused one.
    pub(super) fn save_start(&mut self) -> Box<PathState> {
        let mut start = match self.spare_start.0.pop() {
            Some(mut start) => {
                self.save_into(&mut start);
                start
            }
            None => Box::new(self.save_path()),
        };
        // The input is the trail's ([`Input::begin`]): a stale one would share the live readers.
        if !start.input.is_empty() {
            start.input = Input::default();
        }
        start
    }

    pub(super) fn restore_path(&mut self, state: PathState) {
        self.loop_cut = None;
        // How often a name is being expanded is the number of its levels on
        // the input stack, so it follows the input instead of being copied.
        let pseudo = self.pseudo_file;
        let level = |frame: &Frame| match frame {
            Frame::Tokens { expanding: Some(sym), upper: false, .. } => Some(*sym),
            Frame::Pseudo { .. } => Some(pseudo),
            _ => None,
        };
        let (gone, back): (Vec<Sym>, Vec<Sym>) =
            (self.input.iter().filter_map(level).collect(), state.input.iter().filter_map(level).collect());
        gone.into_iter().for_each(|sym| self.bump_expanding(sym, -1));
        back.into_iter().for_each(|sym| self.bump_expanding(sym, 1));
        self.input.replace(state.input);
        *self.catcodes = state.catcodes;
        self.end_line = state.end_line;
        self.prefixes = state.prefixes;
        self.after_assignment = state.after_assignment;
        self.long_argument = state.long_argument;
        self.runaway = state.runaway;
        *self.cds = state.cds;
        self.parted_by = state.parted_by;
        *self.conds = state.conds;
        *self.within = state.within;
        // A joined list ([`Machine::widen_input`]) is no call any more.
        let calls =
            self.input.iter().filter(|f| matches!(f, Frame::Tokens { expanding: Some(_), upper: false, .. })).count();
        if self.within.len() > calls {
            Rc::make_mut(&mut self.within).truncate(calls);
        }
        self.env_stack = state.env_stack;
        self.packages = state.packages;
        *self.quantity = state.quantity;
        self.noexpanded = state.noexpanded;
        self.last_named_cs = state.last_named_cs;
        self.identifying = state.identifying;
        *self.recent_file_spans = state.recent_file_spans;
        *self.file_calls = state.file_calls;
        self.out.graph.set_reader(state.reader);
        self.scans.set(state.scans);
        self.at_join = state.at_join;
        self.fi_mark = state.fi_mark;
        self.mode_split = state.mode_split;
        self.approximated = state.approximated;
        self.blind = state.blind;
        self.arm = state.arm;
        self.read_outside = state.read_outside;
        (self.dropping, self.dropping_possible, self.dropping_breaks, self.dropping_nested) = state.dropping;
        self.cut_taint = state.cut_taint;
        *self.call_recs = state.call_recs;
        let floor = self.call_recs.iter().rev().find_map(|r| r.memo_mark());
        self.set_memo_floor(floor);
        self.learn_forks = state.learn_forks;
        self.guard_seen = state.guard_seen;
        self.job_ended = state.job_ended;
        self.ran_off = state.ran_off;
        self.path_id = state.path_id;
        *self.scan_starts = state.scan_starts;
        (self.script_pending, self.math_operand) = (state.script_pending, state.math_operand);
        *self.script_groups = state.script_groups;
        self.scan_cut = self.scan_starts.iter().any(|s| s.1);
        if self.call_recs.is_empty() {
            self.env.log_reads(false);
        }
        // Joined lists hold what they hold now ([`Machine::widen_input`]).
        self.held_tokens = (self.input.iter())
            .map(|f| match f {
                Frame::Returned(tokens) => tokens.len(),
                Frame::Tokens { held, .. } => *held,
                _ => 0,
            })
            .sum();
        self.align_state = state.align_state;
        self.cell_base = state.cell_base;
        self.section = state.section;
        self.call_shape = state.call_shape;
        self.scratch.summary_of = state.summary_of;
        self.scratch.loop_bounds = state.loop_bounds;
        self.edef_depth = state.edef_depth;
        self.pdf_string = state.pdf_string;
        self.last_file = state.last_file;
        self.file_call = state.file_call;
        (self.source_progress, self.lines_read) = (state.source_progress, state.lines_read);
        (self.doc_mark, self.pages) = (state.doc_mark, state.pages);
        self.file_depth = state.file_depth;
        self.halted = state.halted;
        self.streams = state.streams;
        self.outputs = state.outputs;
        self.pending = state.pending;
        self.loaded = state.loaded;
        self.mode = state.mode;
        self.list = state.list;
        self.material = state.material;
        self.page_touched = state.page_touched;
        self.page_grew = state.page_grew;
        self.natural.adopt(&state.natural);
        self.main_tail = state.main_tail;
        self.main_depth = state.main_depth;
        self.wild = state.wild;
    }

    /// Drop the conditionals above `depth`, with the control dependencies
    /// they pushed.
    pub(crate) fn drop_conditionals(&mut self, depth: usize) {
        while self.conds.len() > depth {
            if Rc::make_mut(&mut self.conds).pop().is_some_and(|frame| frame.dep) {
                Rc::make_mut(&mut self.cds).pop();
            }
        }
    }

    /// An undecided choice of `arms` ways (`usize::MAX` when not known):
    /// each is a path of its own ([`Machine::branch`]). `enter` puts the path
    /// at the start of arm `i`. Returns `false`, having done nothing, when no
    /// arm is entered or no more choices may be made here.
    pub fn split(&mut self, by: Sym, span: Span, arms: usize, enter: impl FnOnce(&mut Self, usize) -> bool) -> bool {
        let arm = match self.scratch.fork_needed {
            true => self.branch_needed(by, arms, span),
            false => self.branch(by, arms, span),
        };
        let Some(arm) = arm else { return false };
        if self.parted_by.is_none() {
            let on = self.force_reference(by, span);
            self.parted_by = Some(ControlDep { on, taken: arm == 0 });
        }
        // A replay that meets fewer arms than its script names: that arm
        // is gone, and its siblings cover the ones left. An arm that cannot
        // be entered is refuted alone.
        if arm >= arms {
            self.no_arm();
        } else if !enter(self, arm) {
            self.refute();
        }
        true
    }

    /// `f` with splits needed where `on` ([`Scratch::fork_needed`]).
    pub(crate) fn needed<R>(&mut self, on: bool, f: impl FnOnce(&mut Self) -> R) -> R {
        let outer = std::mem::replace(&mut self.scratch.fork_needed, on);
        let r = f(self);
        self.scratch.fork_needed = outer;
        r
    }

    /// One of the texts a file the build wrote may hold ([`texts_of`]), a
    /// path for each; where no more paths may part, their join.
    pub(crate) fn pick_text(&mut self, by: Sym, span: Span, file: String) -> String {
        let texts: Vec<String> = texts_of(&file).into_iter().map(str::to_string).collect();
        if texts.len() < 2 {
            return file;
        }
        let mut pick = None;
        if self.split(by, span, texts.len(), |_, arm| {
            pick = Some(arm);
            true
        }) && let Some(i) = pick
        {
            return texts[i].clone();
        }
        either_text(&file, "", 1)
    }

    /// A name that holds one of several meanings (a join left it so), about
    /// to be executed or compared: a path for each meaning, on which the
    /// name has that one.  Each path goes on with the command, so the paths
    /// part where the meanings act differently.
    pub fn split_meaning(&mut self, sym: Sym, span: Span) -> bool {
        self.split_meaning_by(sym, span, |_, _| None)
    }

    /// [`Machine::split_meaning`], a path per class of meanings `class`
    /// puts alike (an `\\ifx` answer): the name holds that class on it.
    /// Unclassed meanings (`None`) each part on their own.
    pub(crate) fn split_meaning_by(
        &mut self,
        sym: Sym,
        span: Span,
        class: impl Fn(&Self, &Meaning) -> Option<bool>,
    ) -> bool {
        // A name with a meaning of its own may only be undefined besides:
        // it is read with that meaning ([`crate::engine::env`]'s one-sided join),
        // unless a test (`\ifx`, `\ifdefined`) answers it apart from the undefined one.
        let Some((own, may)) =
            self.env.slot(sym).and_then(|b| Some((!matches!(b.meaning, Meaning::Unknown), b.may.clone()?)))
        else {
            return false;
        };
        // A one-of token keeps its meanings: refined, `text*` would call
        // itself forever.
        let one_of = self.name(sym).strip_prefix(UNKNOWN_NAME).is_some_and(|n| n.starts_with(explore::ONE_OF));
        let mut classes: Vec<(Option<bool>, Vec<Meaning>)> = Vec::new();
        for m in may.iter() {
            let c = class(self, m);
            match classes.iter_mut().find(|(k, _)| c.is_some() && *k == c) {
                Some((_, ms)) => ms.push(m.clone()),
                None => classes.push((c, vec![m.clone()])),
            }
        }
        let answered = classes.len() > 1 && classes.iter().all(|(c, _)| c.is_some());
        !one_of
            && (!own || answered)
            && self.may_split_meaning()
            && self.split(sym, span, classes.len(), |m, arm| {
                m.joined_arm();
                m.refine_to(sym, &classes[arm].1);
                // A name scan that joins its arms splits per name at its end: each name's
                // path takes this meaning again, so the text read after the name (an
                // `\\xdef` body over the same macro) agrees with the name built.
                m.note_took(sym, Narrowed::Texts(classes[arm].1.clone().into()));
                true
            })
    }

    /// A name built from partly unknown text (`\\csname h⟨digits⟩\\endcsname`),
    /// run: a path per meaning of the names of its family it may spell or
    /// names of unknown text were given, and one where it was never defined
    /// and is `\\relax` (tex.web § 372), which does nothing here. `false`
    /// when it is no such name or the family has any meaning or more than
    /// `limits.meaning_set`; it then runs as unknown text.
    /// The name keeps that meaning on its path, so each later read of the
    /// same token agrees with it; the caller goes on with it in the same
    /// step, as given back its paths would meet at once and join.
    pub(crate) fn split_family(&mut self, sym: Sym, span: Span) -> bool {
        if !matches!(self.env.meaning(sym), Meaning::Unknown) || self.env.slot(sym).is_some_and(|b| b.may.is_some()) {
            return false;
        }
        let Some((prefix, suffix)) = self.name_pattern(sym) else { return false };
        let Some(members) = self.family_meanings(&prefix, &suffix, self.name_gap_class(sym), self.name_number(sym))
        else {
            return false;
        };
        self.split(sym, span, members.len() + 1, |m, arm| {
            let meaning = members.get(arm).map_or(Meaning::Primitive(Primitive::Relax), Meaning::clone);
            m.refine(sym, meaning);
            true
        })
    }

    /// The meanings besides `\relax` of the names `prefix`, a gap of `gap`
    /// and `suffix` spell: those given to names of unknown text and those
    /// of the names bound that fit. `None` when any meaning was given or
    /// past `limits.meaning_set`.
    pub(crate) fn family_meanings(
        &self,
        prefix: &str,
        suffix: &str,
        gap: TextClass,
        num: Option<crate::engine::value::Num>,
    ) -> Option<Vec<Meaning>> {
        let limit = usize::from(self.limits.meaning_set);
        let mut members = self.wild.overlap_meanings(prefix, suffix)?;
        if members.len() > limit {
            return None;
        }
        for s in self.bound_names(prefix, suffix) {
            let name = self.out.interner.name(s);
            if self.is_unknown_name(s) || !gap_fits(&name[prefix.len()..name.len() - suffix.len()], gap, num) {
                continue;
            }
            let meaning = self.env.meaning(s);
            if matches!(meaning, Meaning::Undefined) || members.contains(&meaning) {
                continue;
            }
            if members.len() == limit {
                return None;
            }
            members.push(meaning);
        }
        Some(members)
    }

    /// A token for one of several texts of characters only, met in a
    /// paragraph: each text only adds its characters, so it is typeset as
    /// text of unknown width on one path instead of a path per text
    /// (`\alphalph`'s letters). In a vertical mode a letter starts a
    /// paragraph and an empty text does not, so there it still parts.
    pub(crate) fn characters_in_a_paragraph(&self, t: Token) -> bool {
        self.mode.within(crate::engine::mode::Modes::ANY_HORIZONTAL)
            && self.one_of_members(t).is_some_and(|texts| {
                texts
                    .iter()
                    .flat_map(|text| text.iter())
                    .all(|t| matches!(t.tok, Tok::Chr(_, Catcode::Letter | Catcode::Other | Catcode::Space)))
            })
    }

    /// A token for one of several texts ([`Machine::one_of`]), met where a
    /// read takes one token as it stands: a path per text, with that text
    /// in the token's place, so the read sees what TeX would. Bounded by
    /// `limits.choices` alone: it parts on text, not on a meaning. `false`
    /// when `t` is no such token or this command may part no further; the
    /// caller then reads it as unknown text.
    pub(crate) fn split_one_of(&mut self, t: Token) -> bool {
        self.split_one_of_at(t, t.span)
    }

    /// [`Machine::split_one_of`], the choice made at `site`: the code that
    /// reads the token, not where its texts were joined, so reads of one
    /// value at several places are no passes of one loop.
    pub(crate) fn split_one_of_at(&mut self, t: Token, site: Span) -> bool {
        let Some(texts) = self.one_of_members(t) else { return false };
        let groups: Vec<Vec<usize>> = (0..texts.len()).map(|i| vec![i]).collect();
        self.split_one_of_groups(t, site, &groups, |m, arm| {
            m.joined_arm();
            m.narrow_one_of_copies(t, &texts[arm]);
            m.unread_all(&texts[arm]);
            true
        })
    }

    /// A path per group of the texts `t` stands for ([`Machine::one_of`]),
    /// on which `t` holds that group alone: every later read of it on the
    /// path, wherever its copies went, agrees. One group parts nothing.
    pub(crate) fn split_one_of_groups(
        &mut self,
        t: Token,
        site: Span,
        groups: &[Vec<usize>],
        enter: impl FnOnce(&mut Self, usize) -> bool,
    ) -> bool {
        let (Some(sym), Some(texts)) = (t.cs(), self.one_of_members(t)) else { return false };
        let took = |m: &mut Self, arm: usize| {
            let kept: Vec<Rc<[Token]>> = groups[arm].iter().map(|&i| texts[i].clone()).collect();
            m.narrow_owner(sym, &kept);
        };
        if self.carried.made.get(&sym) != Some(&(self.carried.passes_joined, false)) {
            return self.split(sym, site, groups.len(), |m, arm| {
                took(m, arm);
                enter(m, arm)
            });
        }
        self.split(sym, site, groups.len(), |m, arm| {
            if groups[arm].is_empty() {
                return enter(m, arm);
            }
            took(m, arm);
            let kept: Vec<Meaning> = groups[arm].iter().map(|&i| explore::text_meaning(texts[i].clone())).collect();
            m.refine_may(sym, &kept);
            m.note_took(sym, Narrowed::Texts(kept.into()));
            enter(m, arm)
        })
    }

    /// The name one-of token `sym` was read from, if every make of it read
    /// that name and the name is unchanged since: each copy is its value.
    pub(crate) fn one_of_owner(&self, sym: Sym) -> Option<Sym> {
        let (owner, stamp) = (*self.carried.owners.get(&sym)?)?;
        (self.env.stamp_of(owner) == stamp).then_some(owner)
    }

    /// Whether `texts` differ in the control sequences they run, not only in
    /// data: a list's form (flat or linked), not a number's digits. Only
    /// then does a path keep apart what it took, as loop heads keep apart
    /// paths that differ in code ([`explore`]'s `data_apart`).
    pub(super) fn code_apart(&self, texts: &[Rc<[Token]>]) -> bool {
        let code = |t: &Rc<[Token]>| -> Vec<Sym> {
            t.iter().filter_map(|x| x.cs()).filter(|&s| !self.is_unknown_marker(s)).collect()
        };
        texts.split_first().is_some_and(|(first, rest)| rest.iter().any(|t| code(t) != code(first)))
    }

    /// A path took `texts` of one-of token `sym`: the name it was read
    /// from holds the meanings with those texts, so a later read of the
    /// name agrees (TeX reads one value twice).
    pub(super) fn narrow_owner(&mut self, sym: Sym, texts: &[Rc<[Token]>]) {
        let Some(owner) = self.one_of_owner(sym) else { return };
        // a token register a join left several lists
        if let Some(lists) = self.env.slot(owner).and_then(|b| b.value.token_lists()).filter(|l| l.len() > 1) {
            let kept: Vec<Value> = (lists.iter().filter(|l| texts.iter().any(|t| explore::same_text(t, l))))
                .map(|l| Value::Toks(l.clone()))
                .collect();
            if !kept.is_empty() && kept.len() < lists.len() && self.code_apart(&lists) {
                let one = kept.len() == 1;
                self.refine_value(owner, if one { kept[0].clone() } else { Value::OneOf(kept.into()) });
            }
            return;
        }
        let Some(may) = self.env.slot(owner).and_then(|b| b.may.clone()) else { return };
        let all: Vec<Rc<[Token]>> = may.iter().filter_map(|m| Some(m.as_macro()?.replacement_text.clone())).collect();
        if !self.code_apart(&all) {
            return;
        }
        let has = |m: &Meaning| {
            m.as_macro().is_some_and(|d| texts.iter().any(|t| explore::same_text(t, &d.replacement_text)))
        };
        let kept: Vec<Meaning> = may.iter().filter(|m| has(m)).cloned().collect();
        if !kept.is_empty() && kept.len() < may.len() {
            self.refine_to(owner, &kept);
        }
    }

    /// The open name scans built on with `sym` narrowed so.
    pub(crate) fn note_took(&mut self, sym: Sym, narrowed: Narrowed) {
        for n in self.scans.iter_mut().filter_map(|a| a.name.as_deref_mut()) {
            for took in &mut n.took {
                took.retain(|(s, _)| *s != sym);
                took.push((sym, narrowed.clone()));
            }
        }
    }

    /// [`Machine::split_one_of`] for a token a parameterless macro's whole
    /// text is, read just now from its expansion: each path also takes the
    /// macro to hold its text alone, as a name a join left several
    /// meanings does ([`Machine::split_meaning`]), so what a use of the
    /// value refines sticks to the macro.
    pub(crate) fn split_one_of_refining(&mut self, t: Token) -> bool {
        let owner = match self.input.last() {
            Some(Frame::Tokens { toks, pos, expanding: Some(sym), .. })
                if *pos == toks.len() && matches!(&toks[..], [only] if only.tok == t.tok) =>
            {
                Some(*sym)
            }
            _ => None,
        };
        let owned = owner.and_then(|sym| match self.env.meaning(sym) {
            Meaning::Macro(m)
                if m.parameter_text.items.is_empty()
                    && matches!(&m.replacement_text[..], [only] if only.tok == t.tok) =>
            {
                Some((sym, m))
            }
            _ => None,
        });
        let Some((owner, def)) = owned else { return self.split_one_of(t) };
        let Some(texts) = self.one_of_members(t) else { return false };
        let groups: Vec<Vec<usize>> = (0..texts.len()).map(|i| vec![i]).collect();
        self.split_one_of_groups(t, t.span, &groups, |m, arm| {
            let text = MacroDef { replacement_text: texts[arm].clone(), ..(*def).clone() };
            m.refine(owner, Meaning::Macro(Rc::new(text)));
            m.unread_all(&texts[arm]);
            true
        })
    }

    /// The texts a one-of token stands for, where each is characters a
    /// `\csname` name takes as they are.
    pub(crate) fn one_of_chars(&self, t: Token) -> Option<Vec<String>> {
        let texts = self.one_of_members(t)?;
        let chars = |text: &[Token]| -> Option<String> {
            text.iter()
                .map(|x| match x.tok {
                    Tok::Chr(c, cat) if !matches!(cat, Catcode::Active | Catcode::Begin | Catcode::End) => Some(c),
                    _ => None,
                })
                .collect()
        };
        texts.iter().map(|x| chars(x)).collect()
    }

    /// The undelimited argument of each text one-of token `t` stands for
    /// and the rest after it, each side one text or a one-of token. `None`
    /// where a text has no argument of its own: empty, spaces only, or
    /// beginning with `}` or an unmatched `{`.
    pub(super) fn one_of_first(&mut self, t: Token) -> Option<(Vec<Token>, Vec<Token>)> {
        let texts = self.one_of_members(t)?;
        let mut heads: Vec<Rc<[Token]>> = Vec::new();
        let mut rests: Vec<Rc<[Token]>> = Vec::new();
        for text in &texts {
            let start = text.iter().position(|x| !x.is_cat(Catcode::Space))?;
            let end = match text[start] {
                x if x.is_cat(Catcode::End) => return None,
                x if x.is_cat(Catcode::Begin) => {
                    let mut depth = 0i32;
                    start
                        + text[start..].iter().position(|x| {
                            depth += i32::from(x.is_cat(Catcode::Begin)) - i32::from(x.is_cat(Catcode::End));
                            depth == 0
                        })?
                }
                _ => start,
            };
            let braced = text[start].is_cat(Catcode::Begin);
            let head = &text[start + usize::from(braced)..end + usize::from(!braced)];
            for (side, part) in [(&mut heads, head), (&mut rests, &text[end + 1..])] {
                if !side.iter().any(|x| explore::same_text(x, part)) {
                    side.push(part.into());
                }
            }
        }
        let one = |m: &mut Self, side: Vec<Rc<[Token]>>| match &side[..] {
            [only] => only.to_vec(),
            _ => vec![m.one_of(side, t.span)],
        };
        let head = one(self, heads);
        Some((head, one(self, rests)))
    }

    /// One-of `t` where a text holds no token: on it TeX's undelimited
    /// argument is the next one (tex.web § 392), so that argument's text,
    /// braces kept, goes after every text, and no path parts. `None` where
    /// no text is empty, or a `}`, a `\par` or a runaway comes next.
    pub(super) fn one_of_then_next(&mut self, t: Token) -> Option<Token> {
        let texts = self.one_of_members(t)?;
        if !texts.iter().any(|x| x.iter().all(|y| y.is_cat(Catcode::Space))) {
            return None;
        }
        let (_, next) = self.next_argument()?;
        let texts = texts.iter().map(|x| Rc::from([&x[..], &next[..]].concat())).collect();
        Some(self.one_of(texts, t.span))
    }

    /// The next undelimited argument, and its text with its braces. `None`
    /// before a `}`, a `\par` or a runaway.
    pub(super) fn next_argument(&mut self) -> Option<(Vec<Token>, Vec<Token>)> {
        self.skip_spaces();
        let open = self.next_token()?;
        self.unread(open);
        let par = !self.long_argument && open.cs() == Some(self.par);
        if open.is_cat(Catcode::End) || par {
            return None;
        }
        let read = self.read_undelimited();
        if self.runaway != Runaway::No || read.is_empty() && !open.is_cat(Catcode::Begin) {
            return None;
        }
        let text = match open.is_cat(Catcode::Begin) {
            true => [&[open][..], &read, &[Token::new(Tok::Chr('}', Catcode::End), open.span)]].concat(),
            false => read.clone(),
        };
        Some((read, text))
    }

    /// Whether a token for one of several texts may not stand for one
    /// undelimited argument: a text that is not one plain token.
    pub(super) fn one_of_matters(&self, t: Token) -> bool {
        self.one_of_members(t).is_some_and(|texts| {
            texts.iter().any(|x| match &**x {
                [one] => {
                    matches!(one.tok, Tok::Chr(_, Catcode::Begin | Catcode::End | Catcode::Space))
                        || one.cs().is_some_and(|sym| self.is_unknown_marker(sym))
                }
                _ => true,
            })
        })
    }

    /// Whether a name that holds one of several meanings may split the run
    /// here. Past `meaning_splits` choices in one command it is read as a
    /// name of unknown meaning instead.
    pub(crate) fn may_split_meaning(&self) -> bool {
        self.choices.len() < usize::from(self.limits.meaning_splits)
    }
}
