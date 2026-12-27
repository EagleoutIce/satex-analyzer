//! Control sequences, expansion counting and macro calls.

use super::*;
use crate::analysis::facts::Conditional;

impl<'a> Machine<'a> {
    pub(crate) fn do_control_sequence(&mut self, sym: Sym, span: Span) {
        let head = std::mem::take(&mut self.head_call);
        if head {
            self.end_calls_at_look(sym, span);
        }
        let noted = self.take_noted(sym, span);
        if !noted {
            self.note_cs(sym, span);
        }
        // Text a join or a gap left: its next step is not known.
        // What it may do is done: the names it holds, or the macros a join left it one of (D11).
        // A name of no known shape is reported.
        // Read to expand: ambient characters move along ([`Env::meaning_to_move`]).
        let meaning = self.env.meaning_to_move(sym);
        let unknown = matches!(meaning, Meaning::Unknown);
        if unknown {
            self.approximated = true;
            let may = self.env.slot(sym).and_then(|b| b.may.clone());
            if self.may_be_code(sym) {
                self.cut_texts_run(span);
            }
            if let Some((_, _, named)) = self.typed_shape(Token::new(Tok::Cs(sym), span))
                && !named.is_empty()
            {
                self.may_run(sym, &named, &[], span);
            } else if let Some(may) = may {
                let bodies: Vec<Rc<[Token]>> = may
                    .iter()
                    .filter_map(|m| match m {
                        Meaning::Macro(m) => Some(m.replacement_text.rc()),
                        _ => None,
                    })
                    .collect();
                let texts: Vec<&[Token]> = bodies.iter().map(|b| &b[..]).collect();
                self.may_run(sym, &[], &texts, span);
            } else if !self.scratch.summarized.contains(&span) {
                // Text that may hold any name, and lists none, or a name.
                let what = match self.typed_shape(Token::new(Tok::Cs(sym), span)) {
                    Some((class, ..)) => class.meets(TextClass::CS).then(|| "unknown text".to_string()),
                    None => (sym != self.unknown && !self.is_unknown_marker(sym))
                        .then(|| format!("\\{} of unknown meaning", self.name(sym))),
                };
                if let Some(what) = what {
                    let message = format!("{what} runs here, assumed to change no state");
                    self.diagnose(Severity::Assumption, "unknown-text-run", span, message);
                }
            }
        }
        // What ran for an unknown meaning may have given it one.
        let meaning = if unknown { self.env.meaning(sym) } else { meaning };
        if self.insert_dollar(Token::new(Tok::Cs(sym), span), Some(&meaning)) {
            return;
        }
        match meaning {
            Meaning::Primitive(p) => {
                if !noted {
                    self.note_primitive(sym, span);
                }
                // tex.web § 1038: a command that is neither a character nor expands ends the word.
                // A boundary decides itself.
                if !crate::engine::builtins::expandable(p)
                    && !matches!(
                        p,
                        Primitive::Mode(crate::engine::builtins::ModeCmd::Horizontal(
                            crate::engine::builtins::Material::Char
                                | crate::engine::builtins::Material::NoBoundary
                                | crate::engine::builtins::Material::Boundary { .. },
                        ))
                    )
                {
                    self.end_word();
                }
                self.execute(p, sym, span);
                // A primitive reads everything it takes while it runs.
                self.finish_shape();
            }
            Meaning::Macro(m) => {
                self.head_call = head;
                self.expand_macro(sym, m, span)
            }
            Meaning::Undefined if self.may_be_real(sym) => self.widen_mode(true),
            Meaning::Undefined if self.may_be_defined(sym) => self.perhaps_undefined(sym, span),
            // the kernel's expl3 runs for real, so a name it never defined is undefined (`\prop_bogus:Nn`)
            Meaning::Undefined => self.undefined(sym, span, true),
            Meaning::Register(kind, _) => {
                let node = self.reference(sym, span);
                let named = if kind.is_constant() { MeaningKind::Char } else { MeaningKind::Register };
                // `\int_set:Nn \c_x_int` runs the constant where the register to set belongs
                if kind.is_constant() {
                    self.note_variable(sym, span);
                }
                self.count_expansion(sym, span, named, node, Vec::new());
                // A `\chardef` constant typesets its character (tex.web § 1038). Only a register takes
                // an assignment; `\newbox` makes a `\chardef` (plain.tex `\alloc@`).
                if matches!(kind, crate::engine::tex::RegKind::Char | crate::engine::tex::RegKind::Box) {
                    if !self.horizontal_material(Token::new(Tok::Cs(sym), span)) {
                        let code = self.env.value(sym).as_int();
                        let kanji = code.is_some_and(crate::engine::kanji::is_code);
                        match code.and_then(crate::engine::tex::char_of).map(u32::from) {
                            Some(c) => {
                                // A name code built around the text (`\T1\textquotedbl` from the encoding it
                                // chose) sets a character of the code's: it is set where the name was defined.
                                let at = match self.carried.foreign_names.contains(&(sym, span)) {
                                    true => {
                                        let made = self.env.link_defs(sym).first().map(|d| d.site.index());
                                        let made = made.and_then(|n| self.out.graph.vertices.get(n)).map(|v| v.span);
                                        made.or_else(|| self.out.kernel_sites.get(&sym).copied()).unwrap_or_default()
                                    }
                                    false => span,
                                };
                                self.note_char(c, at);
                                self.append_code(c, kanji)
                            }
                            None => self.append_item(crate::engine::mode::Item::Unknown),
                        }
                    }
                } else if kind == crate::engine::tex::RegKind::MathChar
                    && self.mode.within(crate::engine::mode::Modes::ANY_MATH)
                {
                    let code = self.env.value(sym).as_int();
                    if let Some(c) = code {
                        self.note_math(c, span);
                    }
                    if self.mode.within(crate::engine::mode::Modes::ANY_MATH) {
                        self.math_code_char(code);
                    }
                } else if matches!(kind, crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar)
                {
                    self.text_math_char(sym, kind, span);
                } else {
                    self.end_word();
                    let scope = self.apply_global_defs();
                    let mark = self.env.assignments;
                    self.assign_register(sym, kind, span);
                    if scope {
                        self.env.maybe_global(mark);
                    }
                    // tex.web § 1269: a register assignment is prefixed too, and hands back the
                    // `\afterassignment` token (`\@defaultunits`).
                    if let Some(token) = self.after_assignment.take() {
                        self.unread(token);
                    }
                }
            }
            other => {
                // tex.web § 1211: a prefix is spent by whatever command follows.
                self.prefixes = Default::default();
                let node = self.reference(sym, span);
                // tex.web § 232: only category 13 runs a meaning, bound to that character (§ 344).
                // A marker standing for a name has no such bound; `domains.md` records that as a limit.
                if let Some(c) = self.unknown_chars.get(&span).copied() {
                    self.force_reference(sym, span);
                    let bound = self.active_sym(c);
                    let runs = !matches!(self.env.meaning(bound), Meaning::Undefined | Meaning::Unknown);
                    if runs && self.branch(sym, 2, span) == Some(1) {
                        self.push_tokens(Rc::from(vec![Token::new(Tok::Cs(bound), span)]));
                        return;
                    }
                }
                let kind = match other {
                    Meaning::Char(..) => MeaningKind::Char,
                    _ => MeaningKind::Unknown,
                };
                // Unknown text no region's summary bounds: assumed to touch nothing.
                if sym == self.unknown && !self.scratch.summarized.contains(&span) {
                    self.diagnose(
                        Severity::Assumption,
                        "unknown-text-run",
                        span,
                        "unknown text runs here, assumed to change no state".into(),
                    );
                }
                self.count_expansion(sym, span, kind, node, Vec::new());
                // An implicit `{`, `}` or `$` acts like the character it was `\let` to
                // (tex.web § 1063): `\bgroup` opens a group.
                self.do_character(Token::new(Tok::Cs(sym), span));
            }
        }
    }

    /// tex.web § 370: expanding an undefined name is an error, and it expands to nothing. `raise`
    /// where the run's own path ends on it; a scan of text reads on.
    pub(crate) fn undefined(&mut self, sym: Sym, span: Span, raise: bool) {
        let node = self.reference(sym, span);
        self.note_unknown_command(sym, span);
        let kind = self.undefined_kind();
        self.count_expansion(sym, span, kind, node, Vec::new());
        self.record(Step::Undefined, sym, span);
        // TeX's error on its own path, one towards its hundredth (tex.web § 82). Met in library code it has no
        // place of the author's: raised where the document's run is, as TeX shows it.
        match kind == MeaningKind::Undefined {
            true if self.project_file(span.file) => self.count_error(self.raised_at(span)),
            true => self.tex_error(&format!("Undefined control sequence \\{}", self.name(sym)), span),
            false => {}
        }
        if raise {
            let text = format!("Undefined control sequence \\{}", self.name(sym));
            self.certain_error(&text, true, span);
        }
    }

    /// A name that is `\relax` in some runs, as a `\csname` made it or another one ([`Wild`]), is undefined in the
    /// others: said as on an undecided path, and no error of every run. Either way it does nothing.
    pub(super) fn perhaps_undefined(&mut self, sym: Sym, span: Span) {
        let node = self.reference(sym, span);
        let kind = match self.undefined_kind() {
            MeaningKind::Undefined => MeaningKind::UndefinedOnArm,
            kind => kind,
        };
        self.count_expansion(sym, span, kind, node, Vec::new());
    }

    /// An undefined name met here is [`MeaningKind::UndefinedApproximated`] on a path that approximated
    /// since the paths parted: a possible error ([`Machine::certain_error`]). On an arm no undecided
    /// conditional names (a joined value read apart) it is TeX's in some runs.
    pub(crate) fn undefined_kind(&mut self) -> MeaningKind {
        match (self.approximated || self.behind_cut(), self.cds.is_empty() && self.on_paths()) {
            (true, _) => MeaningKind::UndefinedApproximated,
            (false, true) => MeaningKind::UndefinedOnArm,
            (false, false) => MeaningKind::Undefined,
        }
    }

    pub(super) fn count_expansion(
        &mut self,
        name: Sym,
        span: Span,
        meaning: MeaningKind,
        node: Option<NodeId>,
        arguments: Vec<Box<[Token]>>,
    ) {
        let watch = self.watch_loops(None);
        let tokenized = self.input.ahead_tokenized();
        self.count_site(name, span, meaning, node, arguments, watch, tokenized);
    }

    /// [`Machine::count_expansion`] where the input has moved on: `tokenized` says whether tokens stood behind `name`.
    pub(super) fn count_expansion_before(
        &mut self,
        name: Sym,
        span: Span,
        meaning: MeaningKind,
        node: Option<NodeId>,
        tokenized: bool,
    ) {
        let watch = self.watch_loops(None);
        self.count_site(name, span, meaning, node, Vec::new(), watch, tokenized);
    }

    /// Whether the loop checks run at this call. A lone path that approximated nothing and took no arm
    /// of a split runs as TeX runs it (an arm may hold unknown values its test did not pin, so it is no
    /// run of TeX's). Checks may end a loop TeX never leaves (a cut, or `endless-loop`), so they wait
    /// until the source has stood still for `limits.loop_watch_after` steps. Then they watch in windows:
    /// the first `1 / 2^`[`WATCH_SHARE`] of each doubling of that stretch. A window spans more rounds of
    /// a loop each time, so a loop TeX never leaves ends with a watched run's report, at most a constant
    /// factor of steps later. A long finite computation pays the checks for that share only.
    /// [`Machine::charge`] bounds the line whatever they do. Paths apart, an approximation, a package
    /// being recorded, a pending loop cut or a call of `sym` open more than `recursion_depth` times (a
    /// nesting recursion meets `expansion_depth` long before the source stood still) watch at once. The
    /// sites then start over ([`LoopWatch::since`]): the rounds run unwatched never reached them.
    pub(super) fn watch_loops(&mut self, sym: Option<Sym>) -> bool {
        let (apart, files) = (self.on_paths(), self.file_calls.len());
        let (steps, w) = (self.out.steps, &mut self.loop_watch);
        if w.reread > files {
            w.reread = 0;
        }
        // A file opened again inside itself (`\input` in its own expansion) is read again, not on.
        if w.progress != self.source_progress {
            w.progress = self.source_progress;
            if w.reread == 0 {
                w.quiet_from = steps;
            }
        }
        let watch = apart
            || self.watched_at(steps)
            || sym.is_some_and(|s| self.expanding.get(s.0 as usize).is_some_and(|&n| n > self.limits.recursion_depth));
        let w = &mut self.loop_watch;
        if watch && w.off {
            w.since = steps;
        }
        w.off = !watch;
        watch
    }

    /// Whether the loop checks watch at step `steps` whatever is called, files and paths as they stand.
    pub(super) fn watched_at(&self, steps: u64) -> bool {
        let after = self.limits.loop_watch_after;
        !self.lone
            || self.approximated
            || self.package_capture.is_some()
            || self.loop_cut.is_some()
            || after == 0
            || window(steps.wrapping_sub(self.loop_watch.quiet_from), after)
    }

    /// The steps from `steps` on until a window opens, where the checks do not watch at `steps`.
    pub(super) fn unwatched_for(&self, steps: u64) -> u64 {
        let (quiet, after) = (steps.wrapping_sub(self.loop_watch.quiet_from), self.limits.loop_watch_after);
        match quiet < after {
            true => after - quiet,
            false => (after << ((quiet / after).ilog2() + 1)) - quiet,
        }
    }

    /// The fact of the expansion site `name` at `span`, where it has one. A site met lately is found without its
    /// table: most tokens a run expands stand in a few loops of package code.
    fn site_fact(&mut self, span: Span, name: Sym) -> Option<usize> {
        const MET: usize = 1 << 14;
        self.scratch.sites_met.resize(MET, u32::MAX);
        let at =
            u64::from(name.0) << 32 ^ u64::from(span.line) << 12 ^ u64::from(span.col) ^ u64::from(span.file) << 48;
        // shifted before it is narrowed: `usize` has 32 bits in the browser
        let at = (at.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - MET.trailing_zeros())) as usize;
        let known = self.scratch.sites_met[at] as usize;
        if self.out.facts.expansions.get(known).is_some_and(|e| (e.span, e.name) == (span, name)) {
            return Some(known);
        }
        let fact = self.expansion_sites.get(&(span, name))?.fact();
        self.scratch.sites_met[at] = fact as u32;
        Some(fact)
    }

    /// [`Machine::count_expansion`], giving the site as counted where the loop checks `watch`: no second lookup.
    #[allow(clippy::too_many_arguments)]
    fn count_site(
        &mut self,
        name: Sym,
        span: Span,
        meaning: MeaningKind,
        node: Option<NodeId>,
        arguments: Vec<Box<[Token]>>,
        watch: bool,
        tokenized: bool,
    ) -> Option<Site> {
        // A join left the name undefined on some arm (env.rs `join`): it runs with the meaning it has
        // elsewhere. Where it is undefined TeX stops here (tex.web § 370), as the conditionals decide.
        // A possible error, never a certain one. A site met again keeps its first fact.
        let fact_of = |m: &Self| match m.env.peek(name.0) {
            Some(b) if b.may.as_ref().is_some_and(|m| m.contains(&Meaning::Undefined)) && !meaning.undefined() => {
                let graph = &m.out.graph;
                let mut deps = m.cds.to_vec();
                deps.extend(b.defs.iter().filter_map(|d| graph.vertex(d.site)).flat_map(|v| v.cds.iter().copied()));
                deps.dedup();
                (if deps.is_empty() { MeaningKind::UndefinedOnArm } else { MeaningKind::Undefined }, deps)
            }
            _ => (meaning, m.cds.to_vec()),
        };
        let reached = self.note_site(span, name, self.mode, None);
        self.note_use(calls::Use::Expansion(span, name, self.mode), 1);
        // Unwatched, the loop checks' counters stand ([`Machine::watch_loops`]).
        let progress = if watch { self.site_progress() } else { 0 };
        // The macro whose text held the call, as its vertex was made: a list used up by the call's last
        // token has ended since (tex.web § 390). A site met again keeps its first fact.
        let within = |m: &Self| match node.and_then(|n| m.out.graph.vertex(n)) {
            Some(v) => v.within.and_then(|w| m.out.graph.vertex(w)).map(|w| w.name),
            None => m.within.last().map(|(sym, _)| *sym),
        };
        let fact = |m: &Self, count, arguments| {
            let (meaning, cds) = fact_of(m);
            let (package, within, mode, depth) = (m.package(), within(m), m.mode, m.env.group_level() as u16);
            let tokenized = tokenized || m.takes_parameters(name);
            Expansion { name, span, package, node, meaning, within, arguments, cds, count, mode, depth, tokenized }
        };
        // A site the run had before a package was cached: the package records the fact it would make,
        // for a run without the site.
        let earlier = self.package_capture.as_ref().filter(|_| reached).and_then(|capture| {
            let site = self.expansion_sites.get(&(span, name)).filter(|site| site.fact() < capture.expansions_start)?;
            let unmet = !capture.log.touched.contains_key(&(span, name));
            unmet.then(|| (fact(self, 0, arguments.clone()), self.out.facts.expansions[site.fact()].count))
        });
        if let (Some(capture), Some(earlier)) = (&mut self.package_capture, earlier) {
            capture.log.touched.insert((span, name), earlier);
        }
        if !watch && let Some(fact) = self.site_fact(span, name) {
            self.out.facts.expansions[fact].again(1, self.mode, &self.cds);
            return None;
        }
        let (active, written) = (self.open_depth(name) > 0, self.env.assignments);
        self.note_recent_site((span, name), progress);
        // Unwatched, the lookup above has just missed it.
        if watch && let Some(site) = self.expansion_sites.get_mut(&(span, name)) {
            site.save((span, name), &mut self.undo, self.undo_mark, false);
            // A loop re-expands one site while the source stands still (`\loop … \repeat`, expl3's mapping
            // functions). A helper called again from a later line made progress: its count starts over.
            // The per-site bound only bites a loop.
            site.repeats = if site.progress == progress { site.repeats.saturating_add(1) } else { 1 };
            // A recursion begins where no expansion of this name is open and the site starts a new run of
            // repeats, or where the site was forgotten ([`Site::fresh`]). A cut never widens what was
            // written before it was met again.
            if (!active || site.progress == u64::MAX) && site.repeats == 1 {
                site.recent = written;
            }
            site.progress = progress;
            let read = self.source_progress;
            site.unread = if site.source == read { site.unread.saturating_add(1) } else { 1 };
            site.source = read;
            self.out.facts.expansions[site.fact()].again(1, self.mode, &self.cds);
            return Some(site.clone());
        }
        let made = fact(self, 1, arguments);
        let fact = self.out.facts.expansions.len();
        // Unwatched, a site is met as if for the first time when the checks next watch it.
        let site = match watch {
            true => Site {
                repeats: 1,
                progress,
                source: self.source_progress,
                unread: 1,
                recent: self.env.assignments,
                ..Site::fresh(fact)
            },
            false => Site::fresh(fact),
        };
        let site = self.push_site((span, name), made, site);
        watch.then(|| site.clone())
    }

    /// Adds the fact `made` of a new expansion site, `site`.
    fn push_site(&mut self, key: (Span, Sym), made: Expansion, mut site: Site) -> &mut Site {
        site.saved = u32::try_from(self.undo.len()).unwrap_or(u32::MAX);
        if self.undo_mark != NO_UNDO {
            self.undo.push(Undo::Site(key, Site::fresh(site.fact())));
        }
        self.out.facts.expansions.push(made);
        self.expansion_sites.insert_get(key, site)
    }

    /// Whether `name` is a macro with parameters now.
    pub(super) fn takes_parameters(&self, name: Sym) -> bool {
        (self.env.peek(name.0)).is_some_and(|b| matches!(&b.meaning, Meaning::Macro(d) if d.parameter_text.arity > 0))
    }

    /// An expansion site a kept effect makes again ([`Machine::remake_sites`]): the fact
    /// [`Machine::count_site`] makes for a new site, with no use counted yet.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn remake_site(
        &mut self,
        name: Sym,
        span: Span,
        node: Option<NodeId>,
        meaning: MeaningKind,
        package: Option<Sym>,
        within: Option<Sym>,
        cds: Vec<ControlDep>,
        mode: crate::engine::mode::Modes,
        depth: u16,
        tokenized: bool,
    ) {
        let arguments = Vec::new();
        let made =
            Expansion { name, span, package, node, meaning, within, arguments, cds, count: 0, mode, depth, tokenized };
        let site = Site::fresh(self.out.facts.expansions.len());
        self.push_site((span, name), made, site);
    }

    /// A conditional at `at` was evaluated: `taken` is the arm its test selected, `None` when undecided.
    /// Package code is left out: a cached package's run would not see it.
    pub(crate) fn note_conditional(&mut self, name: Sym, at: Span, taken: Option<Option<u32>>) {
        if !self.packages.is_empty() {
            return;
        }
        self.on_conditional(name, at, |fact| match taken {
            Some(arm) if !fact.taken.contains(&arm) => fact.taken.push(arm),
            Some(_) => {}
            None => fact.undecided = true,
        });
    }

    /// `f` on the conditional at `at`, as the run knows it and as a recording met it. A replay adds what
    /// the recorded file met, not what was met before it.
    pub(super) fn on_conditional(&mut self, name: Sym, at: Span, f: impl Fn(&mut Conditional)) {
        let on = |facts: &mut Vec<Conditional>, sites: &mut crate::fixed::LookupMap<Span, usize>| {
            let index = *sites.entry(at).or_insert_with(|| {
                facts.push(Conditional::new(name, at));
                facts.len() - 1
            });
            f(&mut facts[index]);
        };
        on(&mut self.out.facts.conditionals, &mut self.cond_sites);
        if let Some(rec) = self.package_capture.as_mut() {
            on(&mut rec.log.conditionals.0, &mut rec.log.conditionals.1);
        }
    }

    /// Where the undecided test of the conditional at `at` ended: the top frame's next place, looked at
    /// without reading. A peek would give the token back as a frame of its own, which loop keys see.
    pub(crate) fn note_test_end(&mut self, at: Span) {
        if !self.packages.is_empty() {
            return;
        }
        let Some(&index) = self.cond_sites.get(&at) else { return };
        let end = match self.input.last() {
            Some(Frame::Tokens { toks, pos, .. }) => toks.get(*pos).map(|t| t.span),
            Some(Frame::Returned(back)) => back.last().map(|t| t.span),
            Some(Frame::File { mouth, .. }) => Some(mouth.here()),
            _ => None,
        };
        let name = self.out.facts.conditionals[index].name;
        self.on_conditional(name, at, |fact| {
            fact.test_end.get_or_insert(end.unwrap_or_default());
        });
    }

    /// The `\else`, `\or` or (`fi`) `\fi` at `mark` of the conditional at
    /// `at`. One in another file does not make the two one construct.
    pub(crate) fn note_cond_mark(&mut self, at: Span, mark: Span, fi: bool) {
        // As [`Machine::note_conditional`]: what package code meets, a replay of it would not.
        if !self.packages.is_empty() {
            return;
        }
        let Some(&index) = self.cond_sites.get(&at).filter(|_| mark.file == at.file) else { return };
        let name = self.out.facts.conditionals[index].name;
        self.on_conditional(name, at, |fact| match fi {
            true => fact.fi = Some(mark),
            false if !fact.arms.contains(&mark) => fact.arms.push(mark),
            false => {}
        });
    }

    /// `\pickup@font` over a font name with unknown parts (size, family or shape): the font has unknown
    /// metrics. Loading `<enc>/<family>/…` would search every file name the unknown text could spell, on
    /// every path.
    pub(super) fn unknown_font_pick(&mut self, sym: Sym, span: Span) -> bool {
        let (pick, name, load) = match self.font_watch.pick {
            Some(pair) => pair,
            None => {
                let pair = (self.intern("pickup@font"), self.intern("font@name"), self.intern("try@load@fontshape"));
                self.font_watch.pick = Some(pair);
                pair
            }
        };
        if sym != pick && sym != load {
            return false;
        }
        let of = |this: &Self, name: Sym| match &this.env.slot(name).map(|b| &b.meaning) {
            Some(Meaning::Macro(m)) => {
                this.has_unknown(&m.replacement_text)
                    || m.replacement_text.iter().any(|t| t.cs().is_some_and(|c| this.name(c).starts_with(ONE_OF_NAMES)))
            }
            Some(Meaning::Unknown) => true,
            _ => false,
        };
        let unknown = if sym == pick {
            of(self, name)
        } else {
            // the page color and the language, last, pick no font
            crate::engine::commands::NFSS[..crate::engine::commands::NFSS.len() - 2]
                .iter()
                .chain(&["f@encoding"])
                .any(|n| self.out.interner.lookup(n).is_some_and(|n| of(self, n)))
        };
        if !unknown {
            return false;
        }
        let font = self.intern("\u{4}font");
        self.env.set_value(font, crate::engine::value::Value::Unknown, false);
        self.diagnose(
            Severity::Imprecision,
            "unknown-font",
            span,
            "a font selected by an unknown size, family or shape: some font with unknown metrics".to_string(),
        );
        true
    }

    /// A hash of a call's arguments and of the input after them, the number of input levels that input
    /// stands on, and the same hash of its lowest `below` levels (if it has that many): what a call met
    /// a level deeper would hash to if the input under it were unchanged. A level is a list with tokens
    /// left, a file or a boundary; a used-up list holds nothing a later read could meet. A token list
    /// counts by its length and first [`SHAPE_TOKENS`] tokens. On an approximated path with rests of
    /// unknown text in the arguments, the shape is [`Machine::vague_hash`]'s: the call walks it.
    pub(super) fn call_shape_hash(
        &self,
        arguments: &[Vec<Token>],
        below: usize,
    ) -> (u64, usize, Option<u64>, Option<u64>) {
        use std::hash::{BuildHasher, Hash, Hasher};
        let mut h = crate::engine::tex::NameHash.build_hasher();
        let (vague, mut v, mut walks) = (self.approximated, crate::engine::tex::NameHash.build_hasher(), false);
        for a in arguments {
            a.len().hash(&mut h);
            a.iter().for_each(|t| h.write_u64(t.key_word()));
            walks |= vague && self.vague_hash(a, &mut v);
        }
        // Each level's hash chains onto the levels under it and is kept with its frame ([`Shapes`]): only
        // frames read or pushed since the last call are hashed. Loose hashes are kept the same way.
        let (mut shapes, mut loose) = self.input.shapes();
        for (i, frame) in self.input.iter().enumerate().skip(shapes.len()) {
            let (under, levels) = i.checked_sub(1).map_or((0, 0), |i| shapes[i]);
            if !shape_level(frame) {
                shapes.push((under, levels));
                continue;
            }
            let mut g = crate::engine::tex::NameHash.build_hasher();
            g.write_u64(under);
            match frame {
                Frame::Tokens { toks, pos, .. } => self.list_shape(toks, *pos, false).0.hash(&mut g),
                Frame::Returned(t) => t.iter().for_each(|t| g.write_u64(t.key_word())),
                Frame::File { mouth, .. } => (mouth.file, mouth.offset()).hash(&mut g),
                Frame::Pseudo { mouth, at, pos, .. } => (at, mouth.offset() + pos).hash(&mut g),
                Frame::Boundary => 0u8.hash(&mut g),
            }
            shapes.push((g.finish(), levels + 1));
        }
        if vague {
            // Each level hashed reads up to SHAPE_TOKENS tokens: paid like a walk.
            self.env.walked.add(self.input.len() - loose.len());
            for (i, frame) in self.input.iter().enumerate().skip(loose.len()) {
                let (under, held) = i.checked_sub(1).map_or((0, false), |i| loose[i]);
                if !shape_level(frame) {
                    loose.push((under, held));
                    continue;
                }
                let mut g = crate::engine::tex::NameHash.build_hasher();
                g.write_u64(under);
                let rests = match frame {
                    Frame::Tokens { toks, pos, .. } => {
                        let (hash, rests) = self.list_shape(toks, *pos, true);
                        hash.hash(&mut g);
                        rests
                    }
                    Frame::Returned(t) => self.vague_hash(t, &mut g),
                    Frame::File { mouth, .. } | Frame::Pseudo { mouth, .. } => {
                        (mouth.file, mouth.offset()).hash(&mut g);
                        false
                    }
                    Frame::Boundary => false,
                };
                loose.push((g.finish(), held || rests));
            }
            // Rests waiting in the input count as walked: a loop cutting a call over unknown text meets fresh
            // rests of the cut each round, though its arguments hold none.
            let (top, held) = loose.last().copied().unwrap_or_default();
            walks |= held;
            v.write_u64(top);
        }
        let (all, levels) = shapes.last().copied().unwrap_or((0, 0));
        // The arguments with the levels of hash `under`.
        let arguments = h.finish();
        let on = |under: u64| {
            let mut h = crate::engine::tex::NameHash.build_hasher();
            h.write_u64(arguments);
            h.write_u64(under);
            h.finish()
        };
        let lowest = |below| if below == 0 { 0 } else { shapes[shapes.partition_point(|s| s.1 < below)].0 };
        (on(all), levels, (levels > below).then(|| on(lowest(below))), walks.then(|| v.finish()))
    }

    /// The loop a call's rounds repeat with: the outermost expansion opened since the
    /// call's last round, whose assignment count was `since`.
    fn loop_carrier(&self, since: u64) -> Option<Sym> {
        self.input.iter().find_map(|f| match f {
            Frame::Tokens { expanding: Some(s), upper: false, at, .. } if at.2 > since => Some(*s),
            _ => None,
        })
    }

    /// The hash of what list `toks` holds from `pos` on: its length and first [`SHAPE_TOKENS`] tokens,
    /// or with `loose` the window [`Machine::vague_hash`] sees, without the length (a pile of rests in
    /// front grows every round). Memoized by list and position ([`Machine::shape_memo`]) and by content,
    /// never by address: the memo holds the list, so its address names this content. Also returns whether
    /// the loose hash came from rests.
    fn list_shape(&self, toks: &Rc<[Token]>, pos: usize, loose: bool) -> (u64, bool) {
        use std::hash::{BuildHasher, Hash, Hasher};
        let slot = ((toks.as_ptr() as usize / 8) ^ pos.wrapping_mul(0x9e37)) % SHAPE_MEMO;
        let mut memo = self.shape_memo.borrow_mut();
        let rest = &toks[pos..];
        let window = &rest[..rest.len().min(SHAPE_TOKENS)];
        let entry = match &mut memo[slot] {
            Some(e) if e.1 == pos && Rc::ptr_eq(&e.0, toks) => e,
            e => {
                let mut g = crate::engine::tex::NameHash.build_hasher();
                rest.len().hash(&mut g);
                window.iter().for_each(|t| g.write_u64(t.key_word()));
                e.insert((toks.clone(), pos, g.finish(), None))
            }
        };
        if !loose {
            return (entry.2, false);
        }
        let vague = *entry.3.get_or_insert_with(|| {
            let mut g = crate::engine::tex::NameHash.build_hasher();
            self.vague_hash(window, &mut g).then(|| g.finish())
        });
        (vague.unwrap_or(entry.2), vague.is_some())
    }

    /// Hashes `toks` into `v` as a loop over unknown text sees them: a rest by its class, never its serial
    /// (each round splits off a fresh one), and a run of rests of one class as one. Returns whether `toks`
    /// held a rest.
    pub(super) fn vague_hash(&self, toks: &[Token], v: &mut impl std::hash::Hasher) -> bool {
        let (mut last, mut any) = (None, false);
        for t in toks {
            let word = self.rest_word(t.tok);
            if word.is_none() || word != last {
                v.write_u64(word.unwrap_or_else(|| t.tok.word()));
            }
            any |= word.is_some();
            last = word;
        }
        any
    }

    /// A rest of unknown text ([`REST_SERIAL`]) as its name without the serial.
    pub(super) fn rest_word(&self, tok: Tok) -> Option<u64> {
        use std::hash::BuildHasher;
        let Tok::Cs(sym) = tok else { return None };
        if !self.out.interner.own(sym) {
            return None;
        }
        let (class, tail) = self.out.interner.name(sym).strip_prefix('\u{2}')?.split_once(REST_SERIAL)?;
        Some(crate::engine::tex::NameHash.hash_one((class, tail.trim_start_matches(|c: char| c.is_ascii_digit()))))
    }

    /// The one summary of a call: its expansion is unknown text, and what the rounds before it assigned
    /// may hold anything of its kind. tex.web § 366: the call is replaced by its expansion, so dropping it
    /// would claim it expanded to nothing.
    /// Whether the round since the last expansion at `key`, with the same arguments, input and nesting and
    /// no file read, wrote the names the round before it wrote, back to what they held then, and changed
    /// nothing else: TeX is in the state it was in, though it assigned (tex.web § 366). Notes this
    /// round's writes for the next.
    pub(super) fn rewrites_last_round(
        &mut self,
        key: (Span, Sym),
        site: &Site,
        shape: u64,
        nest: (usize, usize),
    ) -> bool {
        let innermost = site.rest.group == self.env.group_id();
        let repeat = site.rest.shape == shape && site.rest.nest == nest && innermost && site.unread > 1;
        if !repeat || site.rest.effective == self.env.effective {
            return false;
        }
        // The count first: the names are every write of the round, gathered for nothing otherwise.
        let counted = site.rest.other == self.env.effective - self.env.slot_changes;
        let Some(names) = counted.then(|| self.env.written_since(site.rest.assigned)).flatten() else {
            self.site_writes.remove(&key);
            return false;
        };
        // Each name is read: the cut hangs on all of them.
        names.iter().for_each(|&s| _ = self.env.slot(s));
        let surely = self.surely_run();
        let after = if surely { self.limits.count_rounds.max(1) } else { u32::from(self.limits.recursion_depth) };
        // A site met for the first time holds no round yet: never the same.
        let RoundWrites { at, rounds, names: then, categories: (count, table) } =
            self.site_writes.entry(key).or_default();
        // One pass: each name compared with the round before and noted for the next, in place.
        let mut same = *at == site.rest.assigned && then.len() == names.len();
        // Categories set in a group of the round are back as they were (tex.web § 283).
        if std::mem::replace(count, self.env.categories) != self.env.categories {
            same &= table.as_deref() == Some(&*self.catcodes);
            *table = Some(Box::new((*self.catcodes).clone()));
        }
        if then.len() != names.len() {
            *at = self.env.assignments;
            then.clear();
            then.extend(names.iter().map(|&s| (s, self.env.peek(s.0).cloned())));
            return false;
        }
        // Rounds that change only numbers, in a row: past `recursion_depth` of them, off TeX's own run, the
        // numbers widen (forced convergence). A loop counting past every bound it tests meets its state
        // again and ends as a cycle. TeX's own run counts exactly up to `limits.count_rounds`.
        let numbers = then.iter().zip(&names).all(|((a, x), &b)| {
            let now = self.env.peek(b.0);
            *a == b
                && (crate::engine::env::same_binding(x.as_ref(), now)
                    || x.as_ref().and_then(|x| x.value.num()).is_some())
        });
        *rounds = if same && numbers { *rounds + 1 } else { 0 };
        let (widen, rounds) = (*rounds > after, *rounds);
        for ((a, x), &b) in then.iter_mut().zip(&names) {
            let mut now = self.env.peek(b.0);
            if widen
                && !crate::engine::env::same_binding(x.as_ref(), now)
                && let Some(wide) = crate::engine::env::widen_number(x.as_ref(), now)
            {
                self.env.put_widened(b, wide);
                now = self.env.peek(b.0);
            }
            let kept = *a == b && crate::engine::env::same_binding(x.as_ref(), now);
            same &= kept;
            // an equal binding kept stands for this one: only `same_binding` reads it
            if !kept {
                *a = b;
                *x = now.cloned();
            }
        }
        *at = self.env.assignments;
        if surely && widen {
            let said = format!("\\{} changed only numbers in {rounds} rounds: possible endless loop", self.name(key.1));
            self.diagnose(Severity::Info, "endless-loop", key.0, said);
            self.approximated = true;
        }
        same
    }

    /// How often `sym` may be open at once before its call at `span` is cut: `limits.expansion_depth`, halved by each
    /// cut of a nesting that deep there (or `limits.recursion_depth` deep), down to `limits.widen_after`. A call that
    /// nests without end whenever it is met (a name that expands to itself past an approximation) pays for the depth
    /// once: N cuts there nest at most twice the bound and N times the floor, whatever state the rounds are in.
    pub(super) fn depth_bound(&self, span: Span, sym: Sym) -> u16 {
        let most = self.limits.expansion_depth;
        if self.scratch.deep_cuts.is_empty() {
            return most;
        }
        let Some(&cuts) = self.scratch.deep_cuts.get(&(span, sym)) else { return most };
        most.checked_shr(u32::from(cuts)).unwrap_or(0).max(self.limits.widen_after.max(1)).min(most)
    }

    pub(super) fn cut_call(&mut self, sym: Sym, span: Span, key: &'static str, nested: bool, reason: String) {
        self.record_with(Step::Widen, sym, span, || Some("recursion"));
        if self.cfg.verbose >= 4 {
            crate::util::progress::note!("satex: call \\{} at {span:?} cut: {reason}", self.name(sym));
            {
                // Print the open expansions, innermost first, with repeats counted.
                let mut chain: Vec<(Sym, usize)> = Vec::new();
                for f in &self.input {
                    if let Frame::Tokens { expanding: Some(s), .. } = f {
                        match chain.last_mut() {
                            Some((last, n)) if last == s => *n += 1,
                            _ => chain.push((*s, 1)),
                        }
                    }
                }
                // Both ends: a deep recursion hides where it was entered.
                let show = |c: &[(Sym, usize)]| -> String {
                    c.iter().rev().map(|(s, n)| format!("\\{}×{n}", self.name(*s))).collect::<Vec<_>>().join(" ")
                };
                let text = match chain.len() {
                    n if n > 80 => format!("{} … {}", show(&chain[n - 60..]), show(&chain[..20])),
                    _ => show(&chain),
                };
                crate::util::progress::note!("satex:   open, innermost first: {text}");
                if let Some(m) = self.env.meaning(sym).as_macro() {
                    let body = crate::engine::tex::detokenize(&m.replacement_text, &self.out.interner);
                    let body: String = body.chars().take(300).collect();
                    crate::util::progress::note!("satex:   its text: {body}");
                }
            }
        }
        self.diagnose(
            Severity::Imprecision,
            "recursion-widened",
            span,
            format!("\\{}: {reason}. What it would expand to and assign is not known", self.name(sym)),
        );
        // A nesting recursion is cut back to where it began, never past the current file: the text its
        // rounds stacked would run only after it returned, which it never does. Hitting `expansion_depth`
        // is also reported as a limit. A call site that repeats without nesting is summarized like a loop.
        if key == "expansion_depth" {
            self.limit_reached(key, span);
        }
        if nested && self.open_depth(sym) >= self.depth_bound(span, sym).min(self.limits.recursion_depth) {
            let cuts = self.scratch.deep_cuts.entry((span, sym)).or_default();
            *cuts = cuts.saturating_add(1);
        }
        if nested {
            let file = self.input.iter().rposition(|f| matches!(f, Frame::File { .. })).map_or(0, |i| i + 1);
            let first =
                self.input.iter().position(|f| matches!(f, Frame::Tokens { expanding: Some(s), .. } if *s == sym));
            if let Some(i) = first.map(|i| i.max(file)) {
                let places = self.input.iter().take(i).filter_map(explore::place).count();
                self.unwind((places, self.conds.len(), self.env.depth()), span);
            }
        }
        self.approximated = true;
        self.scratch.summarized.insert(span);
        // The skipped rounds would write the names the rounds that ran did, so widen only the names written
        // since the recursion began. Writes before it, or undone by a closed group, are not the call's.
        let mark = self.expansion_sites.get(&(span, sym)).map_or(0, |site| site.recent);
        self.widen_since(mark);
        let goes_on = !nested && self.ends_walk(sym);
        // What the call's text would have taken after it (`\use_ii:nn` its two arms) stands there unread. In a scan of
        // text that would expand on text no round made, to a `}` in the middle of it, so the scan ends as a whole in
        // unknown text, as at a refused choice ([`Machine::widen_conditional`]). It assigns nothing, so nothing is lost.
        // Not where a nested cut dropped the scan's own text with the rounds.
        let kept = |j: &usize| !nested || self.text_levels() >= self.scans[*j].base;
        let scan = self.scans.iter().rposition(|a| a.text).filter(kept);
        if !goes_on && scan.is_some() {
            self.scratch.dropped_text.push(Token::new(Tok::Cs(sym), span));
            self.scan_stop = scan;
            return;
        }
        self.taint_after_cut();
        let mut next = Vec::new();
        // An arm no round took may assign what none of them did.
        if !goes_on {
            self.may_run_call(sym, &[], span);
        }
        // What the skipped rounds give a number is part of it: the scan's value is unknown.
        match goes_on && self.scanning > 0 {
            true => self.scan_undecided = true,
            false => next.push(self.unknown_text(Unk::Any, span)),
        }
        next.extend(goes_on.then(|| Token::new(Tok::Cs(sym), span)));
        self.push_tokens(Rc::from(next));
    }

    pub(super) fn expand_macro(&mut self, sym: Sym, m: Rc<MacroDef>, span: Span) {
        let head = std::mem::take(&mut self.head_call);
        if self.out.timings.is_enabled() {
            self.out.timings.count_call(sym);
        }
        if self.join_hooks.contains(&sym)
            // The analysis's own look, not TeX's: no read is logged.
            || self.join_commands.iter().any(|&c| {
                self.env.peek(c.0).and_then(|b| b.meaning.as_macro()).is_some_and(|d| Rc::ptr_eq(d, &m))
            })
        {
            self.at_join = Some(JoinAt::Command);
        }
        let (node, definition) = self.note_call(sym, span);
        if self.unknown_font_pick(sym, span) {
            return;
        }
        if self.stubbed(sym, definition) {
            self.expand_stub(sym, node, span);
            return;
        }
        if self.message_output_only(sym, &m, span) {
            return;
        }
        if self.opened_toggle(sym, &m) {
            let meaning = MeaningKind::Macro(definition.unwrap_or(node));
            self.count_expansion(sym, span, meaning, Some(node), Vec::new());
            return self.undecided_toggle(sym, &m, span);
        }
        if self.unrecorded && self.cfg.fast && self.expand_concrete(sym, &m, span, node) {
            return;
        }

        self.end_calls_at_hop(sym, &m, span, head);
        // Decide on widening before reading the arguments: a cut tail-recursive loop would otherwise have
        // consumed the next round's tokens, and with them the rest of the file.
        self.end_used_up_lists();
        let bound = self.depth_bound(span, sym);
        let watch =
            self.watch_loops(Some(sym)) || (bound < self.limits.expansion_depth && self.open_depth(sym) >= bound);
        if watch {
            let depth = self.open_depth(sym);
            // A round that finds the input under the last round read on (popped, replaced or read further)
            // begins a new recursion: a cut widens only what was written since. The source line need not
            // have moved. The repeat count counts only while the source position stays put; otherwise a site
            // that tripped once stays tripped (it once stopped `\DeclareMathSymbol` after 32 calls).
            let progress = self.site_progress();
            let repeats = self.expansion_sites.get_mut(&(span, sym)).and_then(|site| {
                if site.rest.under.0 != u32::MAX
                    && site.rest.under.1 != input_at(&self.input, site.rest.under.0 as usize)
                {
                    site.save((span, sym), &mut self.undo, self.undo_mark, false);
                    (site.recent, site.rest.under.0) = (self.env.assignments, u32::MAX);
                }
                (site.progress == progress).then_some(site.repeats)
            });
            if repeats.is_some() {
                self.note_recent_site((span, sym), progress);
            }
            let site = repeats.unwrap_or(0);
            // On an approximated path, a call site open more than `recursion_depth` times at once is a
            // recursion over unknown values that nests instead of reading on; no round would end it. With
            // known values it runs as in TeX.
            let rounds = usize::from(self.limits.recursion_depth);
            if usize::from(depth) > rounds && self.approximated {
                let graph = &self.out.graph;
                let here = self
                    .file_calls()
                    .iter()
                    .filter(|(s, n)| *s == sym && graph.vertex(*n).is_some_and(|v| v.span == span));
                let nested = here.count();
                if nested > rounds {
                    self.cut_call(sym, span, "recursion_depth", true, format!("open {nested} times at this call"));
                    return;
                }
            }
            if depth >= bound || site > self.limits.site_expansions {
                let key = if depth >= bound { "expansion_depth" } else { "site_expansions" };
                let nested = depth >= bound;
                self.cut_call(
                    sym,
                    span,
                    key,
                    nested,
                    format!("re-entered {depth} times, expanded {site} times at this call"),
                );
                return;
            }
        }

        self.scan_abandoned = false;
        self.arm_assumed = false;
        self.call_in_library = !self.own_file(span.file);
        // The macro, by where its body was defined: call spans of library
        // code may all be the document command's.
        let at = m.replacement_text.first().map_or(span, |t| t.span);
        let site = self.scratch.arg_site.replace(at);
        let outer_reading = self.reading.replace(span);
        self.scratch.family_call = self.is_unknown_name(sym);
        let mut arguments = self.read_arguments(sym, &m);
        self.mark_one_choice(&m, &mut arguments);
        self.reading = outer_reading;
        self.scratch.arg_site = site;
        crate::analysis::observe::between_angles(self, &m.parameter_text, &arguments);
        let abandoned = self.scan_abandoned;
        if let Some(watch) = &mut self.probe {
            let text = &m.parameter_text;
            let delimited: Vec<bool> = (1..=arguments.len())
                .map(|n| {
                    let at = text.items.iter().position(|i| matches!(i, ParamItem::Param(k, _) if *k as usize == n));
                    at.is_some_and(|at| match text.items.get(at + 1) {
                        Some(ParamItem::Lit(_)) => true,
                        None => text.brace_end,
                        _ => false,
                    })
                })
                .collect();
            watch.bound(sym, &arguments, &delimited);
        }
        // A text run on its own ended in the arguments: no path of TeX's ends there, so none is refuted.
        if self.runaway == Runaway::Ended {
            (self.runaway, self.arm_assumed, self.approximated) = (Runaway::No, false, true);
            if !self.scratch.member {
                let message = format!(
                    "the arguments of \\{} go on past the end of a text run on its own. The call is dropped",
                    self.name(sym)
                );
                self.diagnose(Severity::Imprecision, "argument-ends-in-unknown", span, message);
            }
            return;
        }
        // tex.web §§ 395-396: a runaway after a scan that took unknown text to hold no delimiter refutes
        // that arm (satex's own split). The other arm ended the argument in that text.
        if self.runaway != Runaway::No && std::mem::take(&mut self.arm_assumed) && self.may_refute(span) {
            self.runaway = Runaway::No;
            self.refute();
            return;
        }
        if self.runaway != Runaway::No {
            let text = match self.runaway {
                Runaway::Mismatch => format!("Use of \\{} doesn't match its definition", self.name(sym)),
                _ => format!("Paragraph ended before \\{} was complete", self.name(sym)),
            };
            let unknown_arm = self.blind || self.took_unknown_arm();
            self.refute_if(unknown_arm, &text, span);
        }
        let runaway = std::mem::take(&mut self.runaway);
        if runaway != Runaway::No {
            self.ambient_pin(&arguments);
            if self.cfg.verbose >= 4 {
                let read: Vec<String> = arguments
                    .iter()
                    .map(|a| crate::engine::tex::detokenize(&a[..a.len().min(48)], &self.out.interner))
                    .collect();
                let pending = self.pending_lists();
                let ahead = crate::engine::tex::detokenize(&pending[..pending.len().min(48)], &self.out.interner);
                let unk = self.unknown;
                let from: Vec<String> = arguments
                    .iter()
                    .flatten()
                    .filter(|t| matches!(t.tok, Tok::Cs(c) if c == unk))
                    .map(|t| {
                        let f = self.out.file_name(t.span.file);
                        format!("{}:{}:{}", f.rsplit('/').next().unwrap_or(f), t.span.line, t.span.col)
                    })
                    .collect();
                crate::util::progress::note!(
                    "satex: runaway in \\{}: arguments {read:?}, unknown from {from:?}, ahead: {ahead}",
                    self.name(sym)
                );
            }
            // tex.web § 396: the call is dropped. Only a `\par` in a non-`\long`
            // macro reports it here; `\outer` was reported where it was met.
            if runaway == Runaway::Cut {
                // The delimiters of the arguments read before the last one.
                let last = u8::try_from(arguments.len()).unwrap_or(u8::MAX);
                let items =
                    m.parameter_text.items.iter().take_while(|i| !matches!(i, ParamItem::Param(k, _) if *k >= last));
                let delimiters: Vec<Tok> =
                    items.filter_map(|i| if let ParamItem::Lit(t) = i { Some(*t) } else { None }).collect();
                self.loosen_lost_closers(&arguments, &delimiters, span);
                self.may_run_call(sym, &arguments, span);
            }
            let name = self.name(sym).to_string();
            let message = match runaway {
                Runaway::Par => format!("Paragraph ended before \\{name} was complete. The call is abandoned"),
                Runaway::FileEnded => format!("File ended while scanning use of \\{name}: its argument never closes"),
                Runaway::Mismatch => format!("Use of \\{name} doesn't match its definition. The call is abandoned"),
                _ => return,
            };
            self.diagnose(Severity::Warning, "runaway-argument", span, message);
            return;
        }
        self.record_argument_values(sym, node, &arguments);
        let recorded = if self.cfg.record_arguments {
            self.ambient_pin(&arguments);
            arguments.iter().map(|a| a.clone().into_boxed_slice()).collect()
        } else {
            Vec::new()
        };
        let resolved = MeaningKind::Macro(definition.unwrap_or(node));
        // The site as the rest of this call finds it: nothing before the round's own update
        // below writes it.
        let tokenized = self.input.ahead_tokenized();
        let last = self.count_site(sym, span, resolved, Some(node), recorded, watch, tokenized);
        self.note_repeated_load(sym, &arguments);
        // Only the main loop's calls are summarized or recorded by it ([`Machine::summary_after`]).
        let call_key = match self.step_depth == 1 {
            true => self.call_key(definition.unwrap_or(node), &m, span, &arguments),
            false => (node, span, 0),
        };
        if head && self.replay_memo(&m, &arguments, (sym, node)) {
            return;
        }
        self.charge_to(node);
        if self.summarize_call(call_key, &arguments) {
            return;
        }
        let unknown_operands = arguments.iter().any(|a| self.has_unknown(a));
        // Unknown text the call walks is a loop key that may stop changing: watched either way.
        if watch || unknown_operands {
            let mut last = match last {
                Some(last) => last,
                None => self.expansion_sites.get(&(span, sym)).cloned().expect("the call was counted"),
            };
            // A rest from before the last unwatched rounds missed them: the site starts over.
            let stale = last.rest.stepped < self.loop_watch.since;
            if stale {
                last.rest = Rest::default();
            }
            let visits = last.repeats;

            let depth = self.open_depth(sym);
            // Compare the arguments with the last ones at this site. A recursion re-entering the site without
            // reading further terminates only if its arguments get smaller.
            let size: usize = arguments.iter().map(Vec::len).sum();
            // Names count by their length, where the count is used: TeX's own path runs as TeX does.
            let spelled = |t: &Token| t.cs().map_or(1, |s| self.name(s).len());
            let own = self.exact() && !self.approximated;
            let written = match !own && size >= last.rest.size {
                true => arguments.iter().flatten().map(spelled).sum(),
                false => 0,
            };
            let below = last.rest.levels;
            let (shape, levels, under, vague) = self.call_shape_hash(&arguments, below);
            let nest = (self.conds.len(), self.env.depth());
            let rewritten = self.rewrites_last_round((span, sym), &last, shape, nest);
            // after: a widening there is the round's own write
            let effective = self.env.effective;
            let below_mark = input_mark(&self.input);
            let (other, assigned) = (effective - self.env.slot_changes, self.env.assignments);
            let (shrinking, unread, deeper, cycled, vagued, since) = match self.expansion_sites.get_mut(&(span, sym)) {
                Some(site) => {
                    site.save((span, sym), &mut self.undo, self.undo_mark, true);
                    if stale {
                        site.rest = Rest::default();
                    }
                    let since = site.rest.assigned;
                    let rest = &mut *site.rest;
                    let outside = nest.0 >= rest.nest.0 && nest.1 >= rest.nest.1;
                    // Deeper on the input stack, with the last round's input still unread below what that round
                    // left on top and nothing written since: this round stacks the same again (tex.web § 366).
                    let stacked = under == Some(rest.shape) && levels > rest.levels && rest.effective == effective;
                    // At a shallower scan than the last round, nested scans are unwinding (l3fp's
                    // `\__fp_fixed_div_int_pack:Nw` closes one `\numexpr` each time) and end with the scans. The
                    // count is kept, so a recursion that dips between rounds still counts.
                    let unwinding = self.step_depth < rest.scans;
                    // Deeper in groups counts only inside the last round's innermost group: a sibling path met the
                    // site in groups of its own.
                    let inside = self.env.group_id_at(rest.nest.1) == rest.group;
                    let grew = outside && inside && !unwinding && (stacked || rest.shape == shape && nest != rest.nest);
                    rest.deeper = if grew {
                        rest.deeper + 1
                    } else if unwinding {
                        rest.deeper
                    } else {
                        0
                    };
                    rest.stacked = if grew && stacked { rest.stacked + 1 } else { 0 };
                    let raised = self.tex_errors > rest.erred.0;
                    rest.erred = (self.tex_errors, if raised { rest.erred.1 + 1 } else { 0 });
                    let same = rest.shape == shape
                        && nest == rest.nest
                        && (rest.effective == effective || rewritten)
                        && rest.scans == self.step_depth;
                    // Only fresh rests differ: the round split them off the text it walks.
                    let alike = vague.is_some_and(|v| v == rest.vague)
                        && shape != rest.shape
                        && nest == rest.nest
                        && rest.scans == self.step_depth;
                    rest.vagued = if alike { rest.vagued + 1 } else { 0 };
                    rest.vague = vague.unwrap_or(0);
                    rest.scans = self.step_depth;
                    rest.cycled = if same { rest.cycled + 1 } else { 0 };
                    (rest.shape, rest.levels, rest.nest, rest.effective) = (shape, levels, nest, effective);
                    rest.group = self.env.group_id();
                    let nothing_read = rest.under == below_mark && site.unread > 1;
                    (rest.other, rest.assigned, rest.under, rest.stepped) =
                        (other, assigned, below_mark, self.out.steps);
                    let shrank = size < std::mem::replace(&mut rest.size, size);
                    let longer = nothing_read && !shrank && written > rest.written;
                    (rest.written, rest.longer) = (written, if longer { rest.longer + 1 } else { 0 });
                    let deeper = (rest.deeper, rest.stacked, rest.erred.1, rest.longer);
                    (shrank, site.unread, deeper, rest.cycled, rest.vagued, since)
                }
                None => (true, 1, (0, 0, 0, 0), 0, 0, u64::MAX),
            };
            // The state of the last round again, through an arm `page_arm`
            // assumed: the next meeting of that choice takes the exit, no cut.
            let flipped = (cycled > 0 || vagued > 0) && self.flip_page_arm(last.rest.stepped);
            let carried = self.loop_cut.take_if(|(s, _)| !flipped && *s == sym).map(|(_, cycle)| cycle);
            if carried == Some(false) {
                let reason = "it carries a loop over unknown text that meets a state it was in before".into();
                return self.cut_call(sym, span, "widen_after", false, reason);
            }
            // A state seen before repeats forever (tex.web § 366). The path ends if
            // another one waits; otherwise it is summarized and the run continues.
            let after = u32::from(self.limits.cycle_after);
            let cycle = !flipped && after > 0 && cycled >= after;
            let alone = !self.on_paths() || self.waiting == 0;
            // A call in a loop's body (`\null` in `\@whilesw`) repeats with the loop, and cutting it alone
            // leaves the loop running. The loop is the outermost expansion opened since this call's last
            // round. A carrier not called again leaves the cut to the next round here.
            let carrier = self.loop_carrier(since).filter(|&c| cycle && alone && cycled == after && c != sym);
            if carried.is_none()
                && let Some(carrier) = carrier
            {
                self.loop_cut = Some((carrier, true));
            } else if cycle || carried.is_some() {
                // On TeX's own path it never returns. On an arm it may, and past an approximation satex may
                // have made the loop. A page it fills breaks, and the output routine may end it (tex.web § 1005).
                let certain = self.surely_run() && self.scratch.page_fed <= last.rest.stepped;
                let severity = match certain {
                    true => Severity::Warning,
                    false if self.approximated => Severity::Imprecision,
                    false => Severity::Info,
                };
                let ends = if certain { "an endless loop" } else { "possible endless loop" };
                let said = format!("\\{} meets the state it was in before: {ends}", self.name(sym));
                self.diagnose(severity, "endless-loop", span, said);
                if !alone && carried.is_none() {
                    return self.end_path();
                }
                return self.cut_call(sym, span, "cycle_after", false, "it meets the state it was in before".into());
            }
            // The state of the last round but for the rests of unknown text the call walks, `widen_after`
            // rounds in a row: a loop over unknown text that need not fork. Cut like a loop (forced
            // convergence), never an endless loop: TeX may end it.
            // At least one repeat: `widen_after: 0` must not cut calls that never recurred. A call in a loop's
            // body is cut through its loop: cut alone, it is cut again each pass and the loop never ends (an
            // `\ior_map_inline:Nn` over lines of unknown text).
            let after = u32::from(self.limits.widen_after).max(1);
            if !flipped && vagued >= after {
                match self.loop_carrier(since) {
                    Some(carrier) if carrier != sym && vagued == after => self.loop_cut = Some((carrier, false)),
                    _ => {
                        let reason = "re-entered in the state it was in but for which unknown text it walks".into();
                        return self.cut_call(sym, span, "widen_after", false, reason);
                    }
                }
            }
            // Same arguments and input, only deeper in conditionals or groups each
            // time: every round repeats the last, so none ends it.
            let (deeper, stacked, erring, longer) = deeper;
            let nesting = deeper > u32::from(self.limits.widen_after);
            // A re-entry with an abandoned scan and no shrinking argument looks in
            // the same place again, so widen at `recursion_depth`, not the site bound.
            let rounds = u32::from(self.limits.recursion_depth);
            // A quark (`\q_nil`) expands to itself: a fixed point, cut after `rounds`.
            let self_fixed_point = arguments.is_empty()
                && m.replacement_text.len() == 1
                && matches!(m.replacement_text[0].tok, Tok::Cs(s) if s == sym);
            // `abandoned` cuts even while the arguments shrink: the remainder of a
            // guessed split can shrink forever (a corrupted `array` column preamble).
            let stuck = nesting
                || (abandoned && visits > rounds && visits <= self.limits.site_expansions)
                || (self_fixed_point && !shrinking && visits > rounds && visits <= self.limits.site_expansions);
            // A recursion assigning in every round escapes `repeats`, so count rounds that read nothing new
            // too (tex.web § 366). The factor 16 was measured.
            let never_read = self.limits.site_expansions.saturating_mul(16);
            // Arguments longer each round have no measure running out either, and a round costs their length: they may
            // grow as often as a call may nest.
            let growing = !own && longer > u32::from(self.limits.expansion_depth);
            let spinning = self.approximated && unread > never_read || growing;
            if depth >= bound || visits > self.limits.site_expansions || stuck || spinning {
                // No counts in the message, so the same cut met again is one finding.
                let reason = if depth >= bound {
                    "re-entered past limits.expansion_depth".to_string()
                } else if spinning {
                    "expanded again and again without reading on, whatever it assigned".to_string()
                } else if nesting {
                    "re-entered with the same arguments and input, nested deeper each time".to_string()
                } else if self_fixed_point {
                    "expanded again and again into itself".to_string()
                } else if stuck {
                    "expanded again and again without finding the delimiter its argument ends at".to_string()
                } else {
                    "expanded past limits.site_expansions without reading on".to_string()
                };
                let key = match () {
                    _ if depth >= bound => "expansion_depth",
                    _ if stuck => "recursion_depth",
                    _ => "site_expansions",
                };
                // Every round the same, in the same state, each on the last one's input: on a path TeX takes,
                // this never returns and TeX's stacks overflow (tex.web § 94), a fatal error.
                if nesting && stacked > u32::from(self.limits.widen_after) {
                    // on TeX's own path, met with no approximation behind it, the run ends here as TeX's does
                    let certain = self.surely_run();
                    // An error every round: TeX stops at its hundredth (tex.web § 82)
                    // long before its stacks fill.
                    if erring >= stacked && certain {
                        self.hundredth_error(self.raised_at(span), ", and so does satex");
                    } else {
                        // uncertain: the warning stands wherever the code is, the possible error where it can name a place
                        if erring >= stacked {
                            self.possible_tex_error(HUNDREDTH, span);
                        }
                        let ends = if certain { ": TeX stops here, and so does satex" } else { "" };
                        let msg = format!("TeX capacity exceeded, sorry (\\{} never returns){ends}", self.name(sym));
                        self.diagnose(Severity::Warning, "capacity-exceeded", span, msg);
                    }
                    self.cut_call(sym, span, key, true, reason);
                    if certain {
                        // no scan goes on in unknown text: it would undo the halt
                        (self.scan_stop, self.halted) = (None, true);
                    }
                    return;
                }
                self.cut_call(sym, span, key, nesting || depth >= bound, reason);
                return;
            }
        }

        // The detail is what this exact definition inserts. Later definitions of the name must not replace it.
        let interner = &self.out.interner;
        let inserts = (self.cfg.trace)
            .then(|| substitute(&m, &arguments, 512).map(|b| crate::engine::tex::detokenize(&b, interner)))
            .flatten();
        let traced = self.out.trace.len();
        self.record_with(Step::Expand, sym, span, || inserts);
        if let Some(event) = self.out.trace.get_mut(traced) {
            let interner = &self.out.interner;
            let text = |t: &[Token]| crate::engine::tex::detokenize(t, interner).into();
            event.call = Some(Box::new(TracedCall {
                parameters: m.parameter_text.render(interner).into(),
                body: text(&m.replacement_text),
                arguments: arguments.iter().map(|a| text(a)).collect(),
            }));
        }
        // The budget bounds what an expansion adds. Its arguments are already in the input (a `filecontents`
        // line is one argument, however long), and each `#n` copies one. A text no longer than the budget
        // stays within it whatever its copies hold.
        let budget = self.cfg.limits.expansion_tokens;
        let limit = match m.replacement_text.len() <= budget {
            true => usize::MAX,
            false => {
                let handed: usize = arguments.iter().map(Vec::len).max().unwrap_or(0);
                let copies = m.replacement_text.iter().filter(|t| matches!(t.tok, Tok::Param(_))).count();
                budget.saturating_add(handed.saturating_mul(copies))
            }
        };
        let Some(body) = substitute_parts(&m, &arguments, limit) else {
            self.diagnose(
                Severity::Unsupported,
                "expansion-too-large",
                span,
                format!("\\{} would expand beyond the token limit", self.name(sym)),
            );
            self.limit_reached("expansion_tokens", span);
            self.may_run_call(sym, &arguments, span);
            let unknown = self.unknown_text(Unk::Any, span);
            self.push_tokens(Rc::from(vec![unknown]));
            return;
        };
        self.end_used_up_lists();
        self.open_call(sym, node);
        let before = self.input.len();
        self.record_call(call_key, &m, unknown_operands, &arguments, head);
        self.push_parts(body, sym);
        // An empty text ends the call at once.
        if self.input.len() == before {
            self.close_call(sym);
        }
        self.keep_spare(arguments);
    }

    pub(super) fn record_argument_values(&mut self, sym: Sym, node: NodeId, arguments: &[Vec<Token>]) {
        if let Some(at) = self.out.graph.vertex(node).map(|v| v.span) {
            self.note_project_call(sym, at, arguments.first().and_then(|a| a.first()).map(|t| t.span));
        }
        if self.cfg.record_arguments {
            // Only arguments the document wrote: library calls would fill `limits.vertices` before the
            // document is read.
            for argument in arguments.iter().filter(|a| !a.is_empty()) {
                let first = argument[0];
                if !self.own_file(first.span.file) {
                    continue;
                }
                let named = argument.iter().find_map(Token::cs).unwrap_or(sym);
                let value = self.out.graph.push(VertexTag::Value, named, first.span, Some(node), &self.cds);
                self.out.graph.edge(node, value, EdgeKind::ARGUMENT);
                // An argument depends on whatever its tokens name.
                for token in argument.iter() {
                    let Tok::Cs(referenced) = token.tok else { continue };
                    let defs = self.env.link_defs(referenced);
                    self.link_reads(value, referenced, &defs);
                }
            }
        }
    }

    /// Whether `sym` is a configured stub (`stubs:`): only while its definition is not the document's own.
    pub(super) fn stubbed(&mut self, sym: Sym, definition: Option<NodeId>) -> bool {
        if self.cfg.stubs.is_empty() || self.building_kernel {
            return false;
        }
        if self.stubs.is_none() {
            let stubs = self.cfg.stubs.clone();
            let table = stubs
                .into_iter()
                .map(|(name, stub)| (self.intern(crate::engine::tex::bare_name(&name)), stub))
                .collect();
            self.stubs = Some(Rc::new(table));
        }
        if !self.stubs.as_ref().is_some_and(|t| t.contains_key(&sym)) {
            return false;
        }
        // Only a stub looks at whether the name has definition sites.
        self.env.defs(sym);
        let Some(file) = definition.and_then(|d| self.out.graph.vertex(d)).map(|v| v.span.file) else {
            return true;
        };
        let files = &self.out.files;
        let own = |kind| matches!(kind, LoadKind::Input | LoadKind::Include | LoadKind::Conditional);
        let absolute = |p: &std::path::Path| {
            let p = if p.as_os_str().is_empty() { std::path::Path::new(".") } else { p };
            std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
        };
        let root = files.first().map(|f| std::path::Path::new(&f.path).parent().map(absolute));
        let info = files.get(file as usize);
        !info.is_some_and(|f| {
            own(f.kind)
                && root
                    .as_ref()
                    .is_some_and(|r| r.as_ref().is_none_or(|r| absolute(std::path::Path::new(&f.path)).starts_with(r)))
        })
    }

    /// A stub (`stubs:`) in place of the expansion: arguments are read and recorded, the result left, and
    /// `sets` unknown.
    pub(super) fn expand_stub(&mut self, sym: Sym, node: NodeId, span: Span) {
        use crate::engine::tex::ArgType;
        use crate::project::config::{StubKind, StubResult};
        let Some(stub) = self.stubs.as_ref().and_then(|t| t.get(&sym)).cloned() else { return };
        let outer = std::mem::replace(&mut self.long_argument, true);
        let arguments = match (&stub.until, &stub.args) {
            (Some(until), _) => {
                let mut delimiter = Vec::new();
                let mut rest = until.chars().peekable();
                while let Some(c) = rest.next() {
                    if c == '\\' {
                        let mut name = String::new();
                        while let Some(&l) = rest.peek().filter(|l| l.is_alphabetic() || matches!(l, '@' | '_' | ':')) {
                            name.push(l);
                            rest.next();
                        }
                        let sym = self.intern(&name);
                        delimiter.push(Tok::Cs(sym));
                    } else {
                        delimiter.push(Tok::Chr(c, if c.is_alphabetic() { Catcode::Letter } else { Catcode::Other }));
                    }
                }
                vec![self.read_delimited(&delimiter, true)]
            }
            (None, args) => {
                let items = args
                    .as_deref()
                    .unwrap_or("")
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .map(|c| match c {
                        's' => ArgType::Star,
                        'o' => ArgType::Optional(Default::default()),
                        _ => ArgType::Mandatory,
                    })
                    .collect();
                self.read_signature(&ArgSpec { items, raw: String::new() })
            }
        };
        self.long_argument = outer;
        self.record_argument_values(sym, node, &arguments);
        let recorded = if self.cfg.record_arguments {
            arguments.iter().map(|a| a.clone().into_boxed_slice()).collect()
        } else {
            Vec::new()
        };
        self.count_expansion(sym, span, MeaningKind::Macro(node), Some(node), recorded);
        let sets: Vec<(String, Option<crate::project::config::StubResult>)> = match &stub.sets {
            crate::project::config::StubSets::Names(names) => names.iter().map(|n| (n.clone(), None)).collect(),
            crate::project::config::StubSets::Typed(map) => map.iter().map(|(n, r)| (n.clone(), r.clone())).collect(),
        };
        for (name, typed) in sets {
            let target = self.intern(crate::engine::tex::bare_name(&name));
            let text = typed.as_ref().and_then(|r| self.stub_text(r, span));
            match (self.env.meaning(target), text) {
                // A register keeps its meaning, only what it holds is lost.
                (Meaning::Register(..), _) => {
                    let cell = self.storage(target);
                    let value = match typed {
                        Some(StubResult::Number { number: [lo, hi] }) => crate::engine::value::Value::interval(
                            crate::engine::value::Quantity::Int,
                            crate::engine::value::Num::range(lo, hi),
                        ),
                        _ => crate::engine::value::Value::Unknown,
                    };
                    self.env.set_value(cell, value, true);
                }
                (_, Some(body)) => {
                    let meaning = self.make_macro(crate::engine::tex::ParameterText::default(), body);
                    self.env.set(target, crate::engine::env::Binding::new(meaning, self.made(node)), true);
                }
                _ => self.env.set(target, crate::engine::env::Binding::new(Meaning::Unknown, self.made(node)), true),
            }
        }
        match &stub.result {
            StubResult::Plain(StubKind::Box) => {
                self.append_item(crate::engine::mode::Item::Unknown);
            }
            StubResult::Box { bounds } => {
                let dims = [&bounds.width, &bounds.height, &bounds.depth].map(|b| self.stub_dim(b));
                self.append_sized(dims);
            }
            result => {
                if let Some(text) = self.stub_text(result, span).filter(|t| !t.is_empty()) {
                    self.push_tokens(Rc::from(text));
                }
            }
        }
        if self.stub_said.insert(sym) {
            let name = self.name(sym).to_string();
            self.diagnose(
                Severity::Assumption,
                "stubbed",
                span,
                format!("\\{name} was stubbed: its internals were not followed (`stubs:` in satex.yaml)"),
            );
        }
    }

    /// The unknown text a stub result stands for, typed with the narrowest class the configuration names.
    /// `None` for a box.
    pub(super) fn stub_text(&mut self, result: &crate::project::config::StubResult, span: Span) -> Option<Vec<Token>> {
        use crate::project::config::{StubKind, StubResult};
        let dimension = TextClass::NUMBER.union(TextClass::LETTER);
        Some(match result {
            StubResult::Plain(StubKind::Nothing) => Vec::new(),
            StubResult::Plain(StubKind::Number) => self.digits_in(
                crate::engine::value::Num::range(-crate::engine::value::MAX_INT, crate::engine::value::MAX_INT),
                span,
            ),
            StubResult::Number { number: [lo, hi] } => self.digits_in(crate::engine::value::Num::range(*lo, *hi), span),
            StubResult::Plain(StubKind::Dimen) => vec![self.unknown_text(Unk::Class(dimension, true, None, &[]), span)],
            StubResult::Plain(StubKind::Text) => vec![self.unknown_text(Unk::Any, span)],
            StubResult::Text { text } => {
                let (class, one) = match text.as_str() {
                    "digits" => (TextClass::DIGIT, true),
                    "number" => (TextClass::NUMBER, true),
                    "dimension" => (dimension, true),
                    "cs-free" => (TextClass(TextClass::ANY.0 & !TextClass::CS.0), false),
                    _ => (TextClass::ANY, false),
                };
                vec![self.unknown_text(Unk::Class(class, one, None, &[]), span)]
            }
            StubResult::Plain(StubKind::Box) | StubResult::Box { .. } => return None,
        })
    }

    /// A box side's interval from its two bounds; unbounded when absent.
    pub(super) fn stub_dim(&mut self, bounds: &Option<[String; 2]>) -> crate::engine::mode::Dim {
        let Some([lo, hi]) = bounds else { return crate::engine::mode::Dim::ANY };
        let (lo, hi) = (self.stub_bound(lo, true), self.stub_bound(hi, false));
        crate::engine::mode::Dim::range(lo, hi)
    }

    /// One bound: a length register's current end, or a dimension in `pt`, `bp`, `in`, `cm`, `mm` or `sp`
    /// (a bare number is `pt`).
    pub(super) fn stub_bound(&mut self, text: &str, low: bool) -> i64 {
        let any = crate::engine::mode::Dim::ANY;
        let unbounded = if low { any.lo } else { any.hi };
        let text = text.trim();
        if let Some(name) = text.strip_prefix('\\') {
            let sym = self.intern(name);
            let cell = self.storage(sym);
            return self.env.num(cell).map_or(unbounded, |(_, num)| if low { num.lo } else { num.hi });
        }
        let split = text.find(|c: char| c.is_alphabetic()).unwrap_or(text.len());
        let (number, unit) = text.split_at(split);
        let unit_pt = crate::engine::value::UNIT as f64;
        let ratio = crate::engine::value::UNITS.iter().find(|(u, _, _)| *u == unit.trim() && *u != "mu");
        let per_pt = match (unit.trim(), ratio) {
            ("", _) => unit_pt,
            (_, Some(&(_, n, d))) => unit_pt * n as f64 / d as f64,
            _ => return unbounded,
        };
        match number.trim().parse::<f64>() {
            Ok(n) if low => (n * per_pt).floor() as i64,
            Ok(n) => (n * per_pt).ceil() as i64,
            Err(_) => unbounded,
        }
    }
}

/// Whether `frame` is a level of the input: a list with tokens left, a file or a boundary.
fn shape_level(frame: &Frame) -> bool {
    match frame {
        Frame::Tokens { toks, pos, .. } => *pos < toks.len(),
        Frame::Returned(t) => !t.is_empty(),
        _ => true,
    }
}

/// The topmost input level that holds anything (with [`input_at`]'s mark): what a call's arguments
/// were read from.
fn input_mark(input: &Input) -> (u32, u64) {
    let at = input.iter().rposition(shape_level);
    at.map_or((u32::MAX, 0), |i| (u32::try_from(i).unwrap_or(u32::MAX), input_at(input, i)))
}

/// Where input level `i` stands: its list and position. Changes when the level is read on, popped or
/// replaced.
fn input_at(input: &Input, i: usize) -> u64 {
    let (a, b) = match input.get(i) {
        Some(Frame::Tokens { toks, pos, .. }) => (toks.as_ptr() as usize, *pos),
        Some(Frame::Returned(t)) => (t.as_ptr() as usize, t.len()),
        Some(Frame::File { mouth, .. }) => (Rc::as_ptr(mouth) as usize, mouth.offset()),
        Some(Frame::Pseudo { mouth, pos, .. }) => (Rc::as_ptr(mouth) as usize, mouth.offset() + pos),
        Some(Frame::Boundary) => (1, 0),
        None => (0, 0),
    };
    a as u64 ^ (b as u64).rotate_left(48)
}

/// The share of a quiet stretch the loop checks watch, as a power of two ([`Machine::watch_loops`]).
const WATCH_SHARE: u32 = 3;

/// Whether `quiet` steps without source read fall in a watch window: from `after` on, the first
/// `1 / 2^WATCH_SHARE` of each band `[after * 2^k, after * 2^(k + 1))`.
fn window(quiet: u64, after: u64) -> bool {
    if quiet < after {
        return false;
    }
    let band = after << (quiet / after).ilog2();
    quiet - band <= band >> WATCH_SHARE
}
