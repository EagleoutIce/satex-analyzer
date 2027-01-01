//! Control sequences, expansion counting and macro calls.

use super::*;
use crate::analysis::facts::Code;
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
        // The next step of such text is unknown, so what it may do is done (D11).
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
                let what = match self.typed_shape(Token::new(Tok::Cs(sym), span)) {
                    Some((class, ..)) => class.meets(TextClass::CS).then(|| "unknown text".to_string()),
                    None => (sym != self.unknown && !self.is_unknown_marker(sym))
                        .then(|| format!("\\{} of unknown meaning", self.name(sym))),
                };
                if let Some(what) = what {
                    let message = format!("{what} runs here, assumed to change no state");
                    self.diagnose(Code::UnknownTextRun, span, message);
                }
            }
        }
        let meaning = if unknown { self.env.meaning(sym) } else { meaning };
        if self.insert_dollar(Token::new(Tok::Cs(sym), span), Some(&meaning)) {
            return;
        }
        match meaning {
            Meaning::Primitive(p) => {
                if !noted {
                    self.note_primitive(sym, span);
                }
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
                self.finish_shape();
            }
            Meaning::Macro(m) => {
                self.head_call = head;
                self.expand_macro(sym, m, span)
            }
            Meaning::Undefined if self.may_be_real(sym) => self.widen_mode(true),
            Meaning::Undefined if self.may_be_defined(sym) => self.perhaps_undefined(sym, span),
            Meaning::Undefined => self.undefined(sym, span, true),
            Meaning::Register(kind, _) => {
                let node = self.reference(sym, span);
                let named = if kind.is_constant() { MeaningKind::Char } else { MeaningKind::Register };
                if kind.is_constant() {
                    self.note_variable(sym, span);
                }
                self.count_expansion(sym, span, named, node, Vec::new());
                // A `\chardef` constant typesets its character (tex.web § 1038), and `\newbox`
                // makes one (plain.tex `\alloc@`).
                if matches!(kind, crate::engine::tex::RegKind::Char | crate::engine::tex::RegKind::Box) {
                    if !self.horizontal_material(Token::new(Tok::Cs(sym), span)) {
                        let code = self.env.value(sym).as_int();
                        let kanji = code.is_some_and(crate::engine::kanji::is_code);
                        match code.and_then(crate::engine::tex::char_of).map(u32::from) {
                            Some(c) => {
                                // A name code built around the text (`\T1\textquotedbl`) sets the
                                // character where the name was defined.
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
                } else if kind == crate::engine::tex::RegKind::UMathChar
                    && self.mode.within(crate::engine::mode::Modes::ANY_MATH)
                {
                    self.umath_char(self.env.value(sym).as_int());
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
                    if let Some(token) = self.after_assignment.take() {
                        self.unread(token);
                    }
                }
            }
            other => {
                self.prefixes = Default::default();
                let node = self.reference(sym, span);
                // tex.web §§ 232, 344.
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
                if sym == self.unknown && !self.scratch.summarized.contains(&span) {
                    self.diagnose(
                        Code::UnknownTextRun,
                        span,
                        "unknown text runs here, assumed to change no state".into(),
                    );
                }
                self.count_expansion(sym, span, kind, node, Vec::new());
                // tex.web § 1063: `\bgroup` opens a group.
                self.do_character(Token::new(Tok::Cs(sym), span));
            }
        }
    }

    /// tex.web § 370. `raise` where the run's own path ends on it, while a scan of text reads on.
    pub(crate) fn undefined(&mut self, sym: Sym, span: Span, raise: bool) {
        let node = self.reference(sym, span);
        self.note_unknown_command(sym, span);
        let kind = self.undefined_kind();
        self.count_expansion(sym, span, kind, node, Vec::new());
        self.record(Step::Undefined, sym, span);
        let text = match self.name(sym).strip_prefix(crate::engine::tex::ACTIVE) {
            Some(active) => format!("Undefined control sequence {active}"),
            None => format!("Undefined control sequence \\{}", self.name(sym)),
        };
        match kind == MeaningKind::Undefined {
            true if self.project_file(span.file) => self.count_error(self.raised_at(span)),
            true => self.tex_error(&text, span),
            false => {}
        }
        if raise {
            self.certain_error(&text, true, span);
        }
    }

    /// A name that is `\relax` in some runs, as a `\csname` made it, is undefined in the others:
    /// possible, never an error of every run.
    pub(super) fn perhaps_undefined(&mut self, sym: Sym, span: Span) {
        let node = self.reference(sym, span);
        let kind = match self.undefined_kind() {
            MeaningKind::Undefined => MeaningKind::UndefinedOnArm,
            kind => kind,
        };
        self.count_expansion(sym, span, kind, node, Vec::new());
    }

    /// A possible error only, since the path approximated since the paths parted.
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

    /// Checks that may end a loop TeX never leaves must not end a long finite one. So on an exact
    /// lone path they wait for `limits.loop_watch_after` steps without new source, then watch only
    /// windows, ever longer ones.
    pub(super) fn watch_loops(&mut self, sym: Option<Sym>) -> bool {
        let (apart, files) = (self.on_paths(), self.file_calls.len());
        let (steps, w) = (self.out.steps, &mut self.loop_watch);
        if w.reread > files {
            w.reread = 0;
        }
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

    pub(super) fn watched_at(&self, steps: u64) -> bool {
        let after = self.limits.loop_watch_after;
        !self.lone
            || self.approximated
            || self.package_capture.is_some()
            || self.loop_cut.is_some()
            || after == 0
            || window(steps.wrapping_sub(self.loop_watch.quiet_from), after)
    }

    pub(super) fn unwatched_for(&self, steps: u64) -> u64 {
        let (quiet, after) = (steps.wrapping_sub(self.loop_watch.quiet_from), self.limits.loop_watch_after);
        match quiet < after {
            true => after - quiet,
            false => (after << ((quiet / after).ilog2() + 1)) - quiet,
        }
    }

    fn site_fact(&mut self, span: Span, name: Sym) -> Option<usize> {
        const MET: usize = 1 << 14;
        self.scratch.sites_met.resize(MET, u32::MAX);
        let at =
            u64::from(name.0) << 32 ^ u64::from(span.line) << 12 ^ u64::from(span.col) ^ u64::from(span.file) << 48;
        // `usize` has 32 bits in the browser.
        let at = (at.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - MET.trailing_zeros())) as usize;
        let known = self.scratch.sites_met[at] as usize;
        if self.out.facts.expansions.get(known).is_some_and(|e| (e.span, e.name) == (span, name)) {
            return Some(known);
        }
        let fact = self.expansion_sites.get(&(span, name))?.fact();
        self.scratch.sites_met[at] = fact as u32;
        Some(fact)
    }

    /// The row counts a use whose meaning may not be its own (`\nfss@catcodes`, later `\relax`).
    #[cold]
    fn count_other(&mut self, fact: usize, span: Span, name: Sym, meaning: MeaningKind) {
        self.note_use(calls::Use::Was(span, name, meaning), 1);
        self.out.facts.expansions[fact].was(meaning, 1);
    }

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
        // A join left the name undefined on some arm, where TeX would stop (tex.web § 370):
        // possible, never certain.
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
        let progress = if watch { self.site_progress() } else { 0 };
        // A list used up by the call's last token has ended since (tex.web § 390).
        let within = |m: &Self| match node.and_then(|n| m.out.graph.vertex(n)) {
            Some(v) => v.within.and_then(|w| m.out.graph.vertex(w)).map(|w| w.name),
            None => m.within.last().map(|(sym, _)| *sym),
        };
        let fact = |m: &Self, count, arguments| {
            let (meaning, cds) = fact_of(m);
            let (package, within, mode, depth) = (m.package(), within(m), m.mode, m.env.group_level() as u16);
            let tokenized = tokenized || m.takes_parameters(name);
            let also = None;
            Expansion {
                name,
                span,
                package,
                node,
                meaning,
                within,
                arguments,
                cds,
                count,
                mode,
                depth,
                tokenized,
                also,
            }
        };
        let earlier = self.package_capture.as_ref().filter(|_| reached).and_then(|capture| {
            let site = self.expansion_sites.get(&(span, name)).filter(|site| site.fact() < capture.expansions_start)?;
            let unmet = !capture.log.touched.contains_key(&(span, name));
            unmet.then(|| (fact(self, 0, arguments.clone()), self.out.facts.expansions[site.fact()].count))
        });
        if let (Some(capture), Some(earlier)) = (&mut self.package_capture, earlier) {
            capture.log.touched.insert((span, name), earlier);
        }
        if !watch && let Some(fact) = self.site_fact(span, name) {
            let row = &mut self.out.facts.expansions[fact];
            row.again(1, self.mode, &self.cds);
            if !row.meaning.same_kind(meaning) {
                self.count_other(fact, span, name, fact_of(self).0);
            }
            return None;
        }
        let (active, written) = (self.open_depth(name) > 0, self.env.assignments);
        self.note_recent_site((span, name), progress);
        if watch && let Some(site) = self.expansion_sites.get_mut(&(span, name)) {
            site.save((span, name), &mut self.undo, self.undo_mark, false);
            // The count starts over after progress in the source, so the per-site bound only bites
            // a loop.
            site.repeats = if site.progress == progress { site.repeats.saturating_add(1) } else { 1 };
            if (!active || site.progress == u64::MAX) && site.repeats == 1 {
                site.recent = written;
            }
            site.progress = progress;
            let read = self.source_progress;
            site.unread = if site.source == read { site.unread.saturating_add(1) } else { 1 };
            site.source = read;
            let site = site.clone();
            let row = &mut self.out.facts.expansions[site.fact()];
            row.again(1, self.mode, &self.cds);
            if !row.meaning.same_kind(meaning) {
                self.count_other(site.fact(), span, name, fact_of(self).0);
            }
            return Some(site);
        }
        let made = fact(self, 1, arguments);
        let fact = self.out.facts.expansions.len();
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

    fn push_site(&mut self, key: (Span, Sym), made: Expansion, mut site: Site) -> &mut Site {
        site.saved = u32::try_from(self.undo.len()).unwrap_or(u32::MAX);
        if self.undo_mark != NO_UNDO {
            self.undo.push(Undo::Site(key, Site::fresh(site.fact())));
        }
        self.out.facts.expansions.push(made);
        self.expansion_sites.insert_get(key, site)
    }

    pub(super) fn takes_parameters(&self, name: Sym) -> bool {
        (self.env.peek(name.0)).is_some_and(|b| matches!(&b.meaning, Meaning::Macro(d) if d.parameter_text.arity > 0))
    }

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
        let made = Expansion {
            name,
            span,
            package,
            node,
            meaning,
            within,
            arguments,
            cds,
            count: 0,
            mode,
            depth,
            tokenized,
            also: None,
        };
        let site = Site::fresh(self.out.facts.expansions.len());
        self.push_site((span, name), made, site);
    }

    /// Package code is left out, since a cached package's run would not see it.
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

    /// Looked at without reading: a peek would leave a frame of its own, which loop keys see.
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

    pub(crate) fn note_cond_mark(&mut self, at: Span, mark: Span, fi: bool) {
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

    /// Loading `<enc>/<family>/…` for unknown name parts would search every file name they could
    /// spell, on every path.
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
            Code::UnknownFont,
            span,
            "a font selected by an unknown size, family or shape: some font with unknown metrics".to_string(),
        );
        true
    }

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
        // Each level's hash chains onto those below and is kept with its frame, so only new or read
        // frames are hashed.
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
            // Rests in the input count as walked: a loop cutting a call over unknown text meets
            // fresh rests each round, though its arguments hold none.
            let (top, held) = loose.last().copied().unwrap_or_default();
            walks |= held;
            v.write_u64(top);
        }
        let (all, levels) = shapes.last().copied().unwrap_or((0, 0));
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

    fn loop_carrier(&self, since: u64) -> Option<Sym> {
        self.input.iter().find_map(|f| match f {
            Frame::Tokens { expanding: Some(s), upper: false, at, .. } if at.2 > since => Some(*s),
            _ => None,
        })
    }

    /// Memoized by content, never by address. With `loose`, without the length, since a pile of
    /// rests in front grows every round.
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

    /// A rest hashes by its class, never its serial, which each round renews.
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

    pub(super) fn rest_word(&self, tok: Tok) -> Option<u64> {
        use std::hash::BuildHasher;
        let Tok::Cs(sym) = tok else { return None };
        if !self.out.interner.own(sym) {
            return None;
        }
        let (class, tail) = self.out.interner.name(sym).strip_prefix('\u{2}')?.split_once(REST_SERIAL)?;
        Some(crate::engine::tex::NameHash.hash_one((class, tail.trim_start_matches(|c: char| c.is_ascii_digit()))))
    }

    /// Whether a round that repeats the last one's input left every name it wrote as that one did
    /// (tex.web § 366). Rounds that change only numbers have them widened.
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
        let counted = site.rest.other == self.env.effective - self.env.slot_changes;
        let Some(names) = counted.then(|| self.env.written_since(site.rest.assigned)).flatten() else {
            self.site_writes.remove(&key);
            return false;
        };
        // Each name is read because the cut depends on all of them.
        names.iter().for_each(|&s| _ = self.env.slot(s));
        let surely = self.surely_run();
        let after = if surely { self.limits.count_rounds.max(1) } else { u32::from(self.limits.recursion_depth) };
        let RoundWrites { at, rounds, names: then, categories: (count, table) } =
            self.site_writes.entry(key).or_default();
        let mut same = *at == site.rest.assigned && then.len() == names.len();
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
        // Past `recursion_depth` rounds that change only numbers, off TeX's own run, the numbers
        // widen. TeX's own run counts exactly up to `limits.count_rounds`.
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
            if !kept {
                *a = b;
                *x = now.cloned();
            }
        }
        *at = self.env.assignments;
        if surely && widen {
            let said = format!("\\{} changed only numbers in {rounds} rounds: possible endless loop", self.name(key.1));
            self.diagnose(Code::EndlessLoop, key.0, said);
            self.approximated = true;
        }
        same
    }

    /// Halved by each cut of a nesting that deep, so a call site that nests endlessly pays for the
    /// full depth only once.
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
                let mut chain: Vec<(Sym, usize)> = Vec::new();
                for f in &self.input {
                    if let Frame::Tokens { expanding: Some(s), .. } = f {
                        match chain.last_mut() {
                            Some((last, n)) if last == s => *n += 1,
                            _ => chain.push((*s, 1)),
                        }
                    }
                }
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
            Code::RecursionWidened,
            span,
            format!("\\{}: {reason}. What it would expand to and assign is unknown", self.name(sym)),
        );
        // A nesting recursion is cut back to where it began, never past the current file: the text
        // its rounds stacked would run only after it returned.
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
        // Widen only what was written since the recursion began: the skipped rounds write the names
        // the run rounds did.
        let mark = self.expansion_sites.get(&(span, sym)).map_or(0, |site| site.recent);
        self.widen_since(mark);
        let goes_on = !nested && self.ends_walk(sym);
        // What the call's text would have taken stays unread, and a scan would expand on it, so the
        // scan ends as a whole in unknown text ([`Machine::widen_conditional`]).
        let kept = |j: &usize| !nested || self.text_levels() >= self.scans[*j].base;
        let scan = self.scans.iter().rposition(|a| a.text).filter(kept);
        if !goes_on && scan.is_some() {
            self.scratch.dropped_text.push(Token::new(Tok::Cs(sym), span));
            self.scan_stop = scan;
            return;
        }
        self.taint_after_cut();
        let mut next = Vec::new();
        if !goes_on {
            self.may_run_call(sym, &[], span);
        }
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
        // Widening is decided before the arguments are read, or a cut tail recursion has taken the
        // next round's tokens and with them the rest of the file.
        self.end_used_up_lists();
        let bound = self.depth_bound(span, sym);
        let watch =
            self.watch_loops(Some(sym)) || (bound < self.limits.expansion_depth && self.open_depth(sym) >= bound);
        if watch {
            let depth = self.open_depth(sym);
            // A round that found the input under the last one read on begins a new recursion. The
            // repeat count resets only when the source moved, or a site that tripped once would not
            // stay tripped.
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
            // Over unknown values no round would end this nesting.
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
        // The macro is told by where its body was defined, since call spans in library code may all
        // be the document command's.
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
        if self.probe.is_some() {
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
            let own = |t: &Token| if self.of_probe(t) { *t } else { Token { span: Span::default(), ..*t } };
            let read: Vec<Vec<Token>> = arguments.iter().map(|text| text.iter().map(own).collect()).collect();
            self.probe.iter_mut().for_each(|watch| watch.bound(sym, &read, &delimited));
        }
        if self.runaway == Runaway::Ended {
            (self.runaway, self.arm_assumed, self.approximated) = (Runaway::No, false, true);
            if !self.scratch.member {
                let message = format!(
                    "the arguments of \\{} go on past the end of a text run on its own. The call is dropped",
                    self.name(sym)
                );
                self.diagnose(Code::ArgumentEndsInUnknown, span, message);
            }
            return;
        }
        // tex.web §§ 395-396. The split that found no delimiter was satex's own, and the other arm
        // ended the argument there.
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
            // tex.web § 396.
            if runaway == Runaway::Cut {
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
            self.diagnose(Code::RunawayArgument, span, message);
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
        let tokenized = self.input.ahead_tokenized();
        let last = self.count_site(sym, span, resolved, Some(node), recorded, watch, tokenized);
        self.note_repeated_load(sym, &arguments);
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
        if watch || unknown_operands {
            let mut last = match last {
                Some(last) => last,
                None => self.expansion_sites.get(&(span, sym)).cloned().expect("the call was counted"),
            };
            let stale = last.rest.stepped < self.loop_watch.since;
            if stale {
                last.rest = Rest::default();
            }
            let visits = last.repeats;

            let depth = self.open_depth(sym);
            // A recursion that reads no further terminates only if its arguments get smaller.
            let size: usize = arguments.iter().map(Vec::len).sum();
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
                    let stacked = under == Some(rest.shape) && levels > rest.levels && rest.effective == effective;
                    // Nested scans unwinding (l3fp's `\__fp_fixed_div_int_pack:Nw`) end with the
                    // scans, so the count is kept.
                    let unwinding = self.step_depth < rest.scans;
                    // A sibling path met the site in groups of its own.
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
            let turned = (cycled > 0 || vagued > 0) && self.turn_page_arms(last.rest.stepped);
            let carried = self.loop_cut.take_if(|(s, _)| !turned && *s == sym).map(|(_, cycle)| cycle);
            if carried == Some(false) {
                let reason = "its loop over unknown text repeats a state".into();
                return self.cut_call(sym, span, "widen_after", false, reason);
            }
            // tex.web § 366: a state seen before repeats forever.
            let after = u32::from(self.limits.cycle_after);
            let cycle = !turned && after > 0 && cycled >= after;
            let alone = !self.on_paths() || self.waiting == 0;
            // Cutting only a call in a loop's body (`\null` in `\@whilesw`) leaves the loop
            // running, so the loop is the outermost expansion opened since the last round.
            let carrier = self.loop_carrier(since).filter(|&c| cycle && alone && cycled == after && c != sym);
            if carried.is_none()
                && let Some(carrier) = carrier
            {
                self.loop_cut = Some((carrier, true));
            } else if cycle || carried.is_some() {
                // On TeX's own path it never returns, but on an arm or past an approximation it may
                // (tex.web § 1005).
                let round = last.rest.stepped;
                let certain =
                    self.surely_run() && self.scratch.page_fed <= round && !self.assumed_page_arm_since(round);
                let severity = match certain {
                    true => Severity::Warning,
                    false if self.approximated => Severity::Imprecision,
                    false => Severity::Info,
                };
                let ends = if certain { "an endless loop" } else { "possible endless loop" };
                let said = format!("\\{} meets the state it was in before: {ends}", self.name(sym));
                self.diagnose_as(severity, Code::EndlessLoop, span, said);
                if !alone && carried.is_none() {
                    return self.end_path();
                }
                return self.cut_call(sym, span, "cycle_after", false, "it meets the state it was in before".into());
            }
            // A loop over unknown text that need not fork. Cut as a loop, not as endless: TeX may
            // end it. A call in a loop's body is cut through its loop, or it is cut again each
            // pass.
            let after = u32::from(self.limits.widen_after).max(1);
            if !turned && vagued >= after {
                match self.loop_carrier(since) {
                    Some(carrier) if carrier != sym && vagued == after => self.loop_cut = Some((carrier, false)),
                    _ => {
                        let reason = "it repeats its state over different unknown text".into();
                        return self.cut_call(sym, span, "widen_after", false, reason);
                    }
                }
            }
            let (deeper, stacked, erring, longer) = deeper;
            let nesting = deeper > u32::from(self.limits.widen_after);
            // An abandoned scan that did not shrink looks in the same place again.
            let rounds = u32::from(self.limits.recursion_depth);
            let self_fixed_point = arguments.is_empty()
                && m.replacement_text.len() == 1
                && matches!(m.replacement_text[0].tok, Tok::Cs(s) if s == sym);
            // `abandoned` cuts even while arguments shrink, since the rest of a guessed split can
            // shrink forever.
            let stuck = nesting
                || (abandoned && visits > rounds && visits <= self.limits.site_expansions)
                || (self_fixed_point && !shrinking && visits > rounds && visits <= self.limits.site_expansions);
            // A recursion that assigns every round escapes `repeats` (tex.web § 366). The factor 16
            // was measured.
            let never_read = self.limits.site_expansions.saturating_mul(16);
            // Arguments that grow each round have no measure running out either, so they may grow
            // only as often as a call may nest.
            let growing = !own && longer > u32::from(self.limits.expansion_depth);
            let spinning = self.approximated && unread > never_read || growing;
            if depth >= bound || visits > self.limits.site_expansions || stuck || spinning {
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
                // On a path TeX takes this never returns and overflows TeX's stacks (tex.web § 94),
                // a fatal error.
                if nesting && stacked > u32::from(self.limits.widen_after) {
                    let certain = self.surely_run();
                    // TeX stops at its hundredth error (tex.web § 82) long before its stacks fill.
                    if erring >= stacked && certain {
                        self.hundredth_error(self.raised_at(span), ", and the analysis stops here");
                    } else {
                        if erring >= stacked {
                            self.possible_tex_error(HUNDREDTH, span);
                        }
                        let ends = if certain { ": TeX and the analysis stop here" } else { "" };
                        let msg = format!("TeX capacity exceeded, sorry (\\{} never returns){ends}", self.name(sym));
                        self.diagnose(Code::CapacityExceeded, span, msg);
                    }
                    self.cut_call(sym, span, key, true, reason);
                    if certain {
                        (self.scan_stop, self.halted) = (None, true);
                    }
                    return;
                }
                self.cut_call(sym, span, key, nesting || depth >= bound, reason);
                return;
            }
        }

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
        // The budget bounds what expansion adds; the arguments are already in the input.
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
                Code::ExpansionTooLarge,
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
            // Library calls would fill `limits.vertices` before the document is read.
            for argument in arguments.iter().filter(|a| !a.is_empty()) {
                let first = argument[0];
                if !self.own_file(first.span.file) {
                    continue;
                }
                let named = argument.iter().find_map(Token::cs).unwrap_or(sym);
                let value = self.out.graph.push(VertexTag::Value, named, first.span, Some(node), &self.cds);
                self.out.graph.edge(node, value, EdgeKind::ARGUMENT);
                for token in argument.iter() {
                    let Tok::Cs(referenced) = token.tok else { continue };
                    let defs = self.env.link_defs(referenced);
                    self.link_reads(value, referenced, &defs);
                }
            }
        }
    }

    /// A stub applies only while the definition is not the document's own.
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
                Code::Stubbed,
                span,
                format!("\\{name} was stubbed: its internals were not followed (`stubs:` in satex.yaml)"),
            );
        }
    }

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

    pub(super) fn stub_dim(&mut self, bounds: &Option<[String; 2]>) -> crate::engine::mode::Dim {
        let Some([lo, hi]) = bounds else { return crate::engine::mode::Dim::ANY };
        let (lo, hi) = (self.stub_bound(lo, true), self.stub_bound(hi, false));
        crate::engine::mode::Dim::range(lo, hi)
    }

    /// A bare number is `pt`.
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

fn shape_level(frame: &Frame) -> bool {
    match frame {
        Frame::Tokens { toks, pos, .. } => *pos < toks.len(),
        Frame::Returned(t) => !t.is_empty(),
        _ => true,
    }
}

fn input_mark(input: &Input) -> (u32, u64) {
    let at = input.iter().rposition(shape_level);
    at.map_or((u32::MAX, 0), |i| (u32::try_from(i).unwrap_or(u32::MAX), input_at(input, i)))
}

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

const WATCH_SHARE: u32 = 3;

fn window(quiet: u64, after: u64) -> bool {
    if quiet < after {
        return false;
    }
    let band = after << (quiet / after).ilog2();
    quiet - band <= band >> WATCH_SHARE
}
