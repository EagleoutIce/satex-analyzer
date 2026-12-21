//! Definitions and their sites.

use super::*;

impl<'a> Machine<'a> {
    pub fn define(&mut self, name: Sym, meaning: Meaning, by: Sym, mode: DefMode, span: Span) -> NodeId {
        // A command that has defined something has read its arguments.
        self.finish_shape();
        // tex.web §§ 489-510: `\fi`, `\else` and `\or` close conditionals;
        // library code of a document that compiles never makes them
        // anything else. Here an approximation fed it the name: the path
        // is no run of the document.
        // The names themselves: a name `\let` to one may be redefined.
        if matches!(self.name(name), "fi" | "else" | "or")
            && !self.own_file(span.file)
            && self.assumes("assume_compiles", |a| a.assume_compiles)
            && self.probe.is_none()
        {
            self.dropping = Some(format!("library code redefines \\{}", self.name(name)));
            self.dropping_possible = false;
        }
        if let Meaning::Register(kind, index) = &meaning {
            self.note_register_origin(*kind, *index);
        }
        // A name made `\relax` reads as undefined (`\@ifundefined`): a
        // reference to a missing label leaves its `\r@⟨key⟩` so (hyperref's
        // `\NR@@setref`), which declares no key.
        if !meaning.is_relax() {
            crate::analysis::observe::defined_name(self, name);
        }
        let spelled = self.out.interner.name(name).to_string();
        crate::analysis::observe::version_record(self, &spelled, &meaning);
        crate::analysis::observe::color_def(self, &spelled, &meaning, by, span);
        crate::analysis::observe::numbered(self, &spelled, &meaning);
        if let Some(line) = self.source_extent(span) {
            self.out.graph.note_extent(span, line);
        }
        let prefixes = self.take_prefixes();
        let global = prefixes.global;
        // Whether the document spelled the name: asked only when a fact is made.
        let name_token = self.name_token.take();
        let (redefines, relative) = match self.redefines_hint.take() {
            Some((hinted, before)) if hinted == name => before,
            _ => self.redefines(name),
        };
        let register = match &meaning {
            Meaning::Register(kind, _) => Some(*kind),
            _ => None,
        };
        let within = self.within.last().map(|(_, n)| *n);
        let node = self.out.graph.push(VertexTag::VariableDefinition, name, span, within, &self.cds);

        let switch = self.switch_of(&meaning, &spelled);
        let mac = meaning.as_macro().cloned();
        if let Some(m) = &mac {
            let body = self.out.graph.push(VertexTag::MacroDefinition, name, span, within, &self.cds);
            self.out.graph.edge(node, body, EdgeKind::DEFINED_BY);
            let replacement = m.replacement_text.rc();
            self.record_calls(name, &replacement);
            // What the body names, it depends on, whether or not it is ever
            // expanded.
            for token in replacement.iter() {
                let Tok::Cs(callee) = token.tok else { continue };
                let defs = self.env.link_defs(callee);
                self.link_mentions(body, callee, &defs);
            }
        }

        // `\renewcommand` and friends test that the name is already there
        // (latex.ltx, `\@ifundefined`), so they read the definition they
        // replace. `\def` and `\newcommand` do not.
        if mode == DefMode::Renew {
            let defs = self.env.link_defs(name);
            self.link_reads(node, name, &defs);
        }

        let certain = self.def_certain(mac.as_deref());
        let environment = (&*spelled == "@currenvir").then(|| crate::analysis::observe::current_environment(self));
        // One of several names was defined: each may now mean it. So may
        // each name typed text lists: its first token is one of them.
        let token = Token::new(Tok::Cs(name), span);
        let typed = self.typed_shape(token).map(|(_, _, cs)| cs).unwrap_or_default();
        let mut names: Vec<String> = Vec::new();
        if let Some(spelled) = spelled_names(&spelled) {
            names.extend(spelled.map(str::to_string));
        }
        names.extend(typed.iter().map(|&cs| self.name(cs).to_string()));
        // A name over unknown digits stands for the names they spell: a lookup reads those.
        if !spelled.is_ascii() && spelled.contains(|c| crate::engine::tex::unknown_number_chars(c).is_some()) {
            names.extend(crate::engine::exec::number_spellings(&spelled));
        }
        for n in names {
            let sym = self.intern(&n);
            let b = self.env.slot(sym).cloned().unwrap_or_else(|| Binding::builtin(Meaning::Undefined));
            self.may_also(sym, b, &meaning, global);
        }
        let pattern = if name == self.unknown
            || name == self.unknown_digits
            || self.is_more_digits(name)
            || self.unknown_text_name(name)
        {
            Some((String::new(), String::new()))
        } else {
            self.name_pattern(name)
        };
        if pattern.as_ref().is_some_and(|(p, s)| p.is_empty() && s.is_empty()) {
            // Typed text of bounded length may spell names that have a
            // meaning: each may now mean this one too.
            let len = self.text_length(&[token]);
            let class = self.typed_shape(token).filter(|_| len.1.is_some()).map(|shape| shape.0);
            let reached = class.is_some_and(|class| self.may_reach("", "", class, len, &meaning, global));
            // Assumption: the name is a fresh one. It redefines no name
            // spelled out elsewhere and, unless reached above, none that has
            // a meaning; a lookup of unknown text stays unknown.
            let said = match reached {
                true => "names with a meaning it may spell may mean it now, any other is assumed new",
                false => "it is assumed to be a new name",
            };
            self.diagnose(
                Severity::Assumption,
                "unknown-name-defines-fresh",
                span,
                format!("a name built from unknown text was defined. {said}"),
            );
        } else if let Some((prefix, suffix)) = pattern {
            let digits = self.name_gap_is_digits(name);
            // Assumption past the bound: it redefines no name with a meaning.
            if !self.may_reach(&prefix, &suffix, self.name_gap_class(name), (0, None), &meaning, global) {
                let said = "past limits.text_names names it may spell, it is assumed to redefine none of them";
                self.diagnose(Severity::Assumption, "unknown-name-defines-fresh", span, said.into());
            }
            self.numbered_may_be(name, &meaning, |p, s| {
                (p.starts_with(prefix.as_str()) || prefix.starts_with(p))
                    && (s.ends_with(suffix.as_str()) || suffix.ends_with(s))
            });
            if self.name(name).contains(NAME_NUMBER) {
                let mut binding = Binding::new(meaning.clone(), node);
                binding.certain = false;
                self.env.set(name, binding, global);
                self.scratch.numbered.add(name, (prefix.clone(), suffix.clone()));
            }
            self.wild.add(prefix, suffix, digits, Some(meaning.clone()));
            self.widen_wild();
            self.diagnose(
                Severity::Imprecision,
                "unknown-name",
                span,
                "a name built from unknown text was defined. Which one is not known".into(),
            );
        } else if !self.pinned.contains(&name) {
            self.numbered_may_be(name, &meaning, |p, s| {
                spelled.len() >= p.len() + s.len() && spelled.starts_with(p) && spelled.ends_with(s)
            });
            let mut binding = Binding::new(meaning, node);
            // An engine parameter's value lives on its primitive's name, whatever
            // the name means now: latex.ltx makes `\everypar` a `\newtoks` and
            // sets the primitive through `\tex_everypar:D`, and a later
            // `\let\everypar\everypar` (wrapfig) must not drop what it holds.
            let home = |m: &Self| {
                crate::engine::builtins::primitive_names(m.out.plugins.engine)
                    .get(spelled.as_str())
                    .is_some_and(|p| p.is_parameter())
            };
            if let Some(old) = self.env.slot_kind(name)
                && !matches!(old.value, crate::engine::value::Value::Unknown)
                && home(self)
            {
                binding.value = old.value.clone();
            }
            binding.certain = certain;
            binding.defs = self.def_sites(name, node);
            self.env.set(name, binding, global);
        }
        if let Some(outer) = environment {
            crate::analysis::observe::environment_opened(self, outer, span);
        }
        // A global definition made while expanding outlives the expansion,
        // which is the effect worth tracking.
        if let (true, Some(caller)) = (global, within) {
            self.out.graph.edge(node, caller, EdgeKind::SIDE_EFFECT_ON_CALL);
        }
        if let Some(call) = self.out.graph.reader {
            self.out.graph.made_by(node, call);
            // Placed at the file's call (see `register_def`), the definition
            // is that call's effect.
            if self.out.graph.vertex(call).is_some_and(|v| v.span.file == span.file && v.span != span) {
                self.out.graph.edge(node, call, EdgeKind::SIDE_EFFECT_ON_CALL);
            }
        }

        let shown = self.cfg.trace.then(|| self.meaning_text(name));
        self.record_with(Step::Define, name, span, || shown);
        // The fact's site is the defining command's even where it is shown
        // at the name: one command defining names handed from many places
        // stays one site, as the run's joins of its texts expect.
        let site = match self.def_command.take() {
            Some((place, command)) if place == span => command,
            _ => span,
        };
        let existing = self.definition_sites.get(&(site, name, self.package())).copied();
        self.note_use(calls::Use::Definition(site, name, self.package()), 1);
        // Kernel code re-run in a new environment (`\list`'s own `\def\@itemlabel{#1}`,
        // once per `\begin{itemize}`/`\begin{enumerate}`) hits the same site every time.
        // Without this, the first context seen there would be the only one `explain`
        // ever finds, so a context not already on record gets its own fact.
        let current_context = self.env_stack.clone();
        let context_is_new =
            existing.is_some_and(|i| self.context_is_new(i, name, span, self.package(), &current_context));
        // A package being cached records the fact it would have made even
        // where this run already has one for the site: a run that replays
        // it may not.
        if existing.is_none() || self.package_capture.is_some() || context_is_new {
            {
                let own_name = name_token.is_some_and(|t| {
                    let named = match t.tok {
                        Tok::Cs(sym) => sym == name,
                        Tok::Chr(c, Catcode::Active) => self.active_sym(c) == name,
                        _ => false,
                    };
                    named
                        && self.own_file(t.span.file)
                        && !self.carried.foreign_names.contains(&(name, t.span))
                        && self.written_since(t.span, name)
                });
                // What LaTeX calls a counter is a count register in the
                // namespace `\value` reads (ltcounts), and a length is a
                // skip register (`\newlength` is `\newskip`).
                let counter = match register {
                    Some(crate::engine::tex::RegKind::Count) => {
                        let prefix = self.counter_namespace();
                        prefix.and_then(|p| self.name(name).strip_prefix(p.as_str()).map(str::to_string))
                    }
                    _ => None,
                };
                let (tag, subject) = match (register, counter) {
                    (_, Some(rest)) => ("counter", Some(self.intern(&rest))),
                    _ if switch.is_some() => ("switch", switch),
                    (Some(crate::engine::tex::RegKind::Skip), None) => ("length", None),
                    // clsguide § 4.5: `\DeclareOption{⟨option⟩}` stores the
                    // option's code as `\ds@⟨option⟩`, which `\ProcessOptions`
                    // runs.
                    _ if mac.is_some() && spelled.starts_with("ds@") && spelled.len() > 3 => {
                        ("option", Some(self.intern(&spelled[3..])))
                    }
                    _ => (self.env.meaning(by).prim().map_or("macro", category), None),
                };
                let (tag, subject) = match self.environment_half(&spelled, span) {
                    Some(base) if matches!(tag, "macro" | "alias") => ("environment", Some(base)),
                    _ => (tag, subject),
                };
                // Made by the command the file called: `\newcommand` runs
                // `\def` and `\newbool` runs `\newif`.
                let by = match self.file_call {
                    Some((call, at))
                        if call != name && at.file == span.file && self.env.meaning(call).as_macro().is_some() =>
                    {
                        call
                    }
                    _ => by,
                };
                let fact = Definition {
                    key: site,
                    name,
                    by,
                    tag,
                    subject,
                    mode,
                    span,
                    package: self.package(),
                    node,
                    mac: mac.clone(),
                    depth: self.env.group_level() as u16,
                    global,
                    redefines,
                    certain,
                    cds: self.cds.to_vec(),
                    context: Rc::from(current_context.as_slice()),
                    via: self.within.last().map(|(sym, _)| *sym),
                    spelled: own_name,
                    // A macro body stands before the call that runs it.
                    stated: self.file_call.is_some_and(|(_, at)| at == span) || self.after_file_call(span),
                };
                if let Some(capture) = &mut self.package_capture {
                    capture.log.define(fact.clone(), relative);
                }
                let declared = self.name(by);
                if fact.mac.is_none()
                    && self.name(name).len() > 2
                    && self.name(name).starts_with("if")
                    && (declared.starts_with("new") || declared.starts_with("provide"))
                    && self.project_file(span.file)
                {
                    self.carried.own_switches.insert(name);
                }
                if existing.is_none() {
                    // A site without a record holds one text for every path.
                    if self.on_paths() {
                        let key = mac.as_deref().map_or(0, site_key);
                        let runs = SiteRuns { runs: vec![(self.path_id, mac.clone(), key)], ..SiteRuns::default() };
                        self.scratch.site_texts.insert(self.out.facts.defs.len(), runs);
                    }
                    self.definition_sites.insert_mut((site, name, fact.package), self.out.facts.defs.len());
                    self.out.facts.defs.push(fact);
                } else if context_is_new {
                    self.out.facts.defs.push(fact);
                }
            }
        }
        // A new context got its own fact above. Else the site's fact holds the text each path last gave it.
        if let Some(i) = existing
            && !context_is_new
        {
            self.site_rerun(i, span, certain, mac);
        }
        // The kernel's own run defines nothing a document reports.
        if self.budget.is_none() {
            let copied = matches!(self.env.meaning(by).prim(), Some(Primitive::Let { .. }));
            self.record_metadata(name, copied);
        }
        node
    }

    /// Site `i`'s fact met its definition again, with `mac`: it holds the text each path last
    /// gave it. A path running it again replaces its own, another path's is an alternative
    /// (`one of`). A replayed call's definitions meet it so too ([`super::calls`]).
    pub(super) fn site_rerun(&mut self, i: usize, span: Span, certain: bool, mac: Option<Rc<MacroDef>>) {
        let (id, had) = (self.path_id, self.out.facts.defs[i].mac.clone());
        let mac = match self.on_paths() {
            // Every run takes this path: its text replaces what the paths before gave.
            false => {
                self.scratch.site_texts.remove(&i);
                mac
            }
            true => {
                let key = mac.as_deref().map_or(0, site_key);
                if !self.scratch.site_texts.contains_key(&i) {
                    let runs = (self.site_members(had).into_iter())
                        .map(|d| (BEFORE_PATHS, d.clone(), d.as_deref().map_or(0, site_key)))
                        .collect();
                    self.scratch.site_texts.insert(i, SiteRuns { runs, ..SiteRuns::default() });
                }
                let site = self.scratch.site_texts.get_mut(&i).expect("recorded");
                // One copy per text, spans and all: paths that ran the same code hold the same
                // one, so the join below compares addresses, not texts, however many paths passed.
                let held = |d: &Rc<MacroDef>| {
                    let known = site.runs.iter().filter(|r| r.2 == key).filter_map(|r| r.1.as_ref());
                    known.into_iter().find(|k| identical_text(k, d)).cloned()
                };
                let mac = mac.map(|d| held(&d).unwrap_or(d));
                let was = match site.runs.iter_mut().find(|r| r.0 == id) {
                    Some(run) => Some(std::mem::replace(run, (id, mac.clone(), key)).1),
                    None => {
                        site.runs.push((id, mac.clone(), key));
                        None
                    }
                };
                // The path's text is the one it gave last: the join stands.
                let stands = was.is_some_and(|was| match (&was, &mac) {
                    (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                    (a, b) => a.is_none() && b.is_none(),
                });
                self.site_text(i, span, stands)
            }
        };
        self.definition_again(i, certain, mac);
    }

    /// Fact `i` made again at its site, now.
    pub(super) fn definition_again(&mut self, i: usize, certain: bool, mac: Option<Rc<MacroDef>>) {
        crate::analysis::facts::Definition::rerun(&mut self.out.facts.defs, i, certain, mac);
        let made = &mut self.scratch.defs_made;
        if made.len() <= i {
            made.resize(i + 1, 0);
        }
        made[i] = self.env.touched.now();
    }

    /// Whether a definition of `mac` made now is certain: not one of many, as one with unknown
    /// text in it is, or one made on a path before it has met the others again.
    pub(super) fn def_certain(&self, mac: Option<&MacroDef>) -> bool {
        self.cds.is_empty()
            && !self.on_paths()
            && !self.after_maybe_end()
            && !mac.is_some_and(|m| self.has_unknown(&m.replacement_text))
    }

    /// The texts paths gave one definition site, as one: the text they
    /// share, else a one-of token of them, past `limits.meaning_set` or for
    /// differing parameters unknown text. Made with no effect on the run.
    /// `stands`: no path's text changed since the last join.
    pub(super) fn site_text(&mut self, i: usize, span: Span, stands: bool) -> Option<Rc<MacroDef>> {
        let site = self.scratch.site_texts.get_mut(&i).expect("recorded");
        if let Some(mac) = site.result.clone().filter(|_| stands) {
            return mac;
        }
        let same = same_text_def;
        // Many paths hold few distinct texts: compare in full only texts whose keys are alike.
        let mut defs: Vec<Rc<MacroDef>> = Vec::new();
        let mut seen: crate::fixed::LookupMap<u64, Vec<usize>> = Default::default();
        for (_, d, key) in &site.runs {
            let Some(d) = d else { continue };
            let alike = seen.entry(*key).or_default();
            if !alike.iter().any(|&i| Rc::ptr_eq(&defs[i], d) || same(&defs[i], d)) {
                alike.push(defs.len());
                defs.push(d.clone());
            }
        }
        let every = site.runs.iter().all(|r| r.1.is_some());
        // The same distinct texts as last time, spans and all, join to the same text.
        let again = site.every == every
            && site.joined.len() == defs.len()
            && site.joined.iter().zip(&defs).all(|(a, b)| Rc::ptr_eq(a, b) || identical_text(a, b));
        match (again, &site.result) {
            (true, Some(result)) => result.clone(),
            _ => {
                let result = self.join_site_texts(&defs, every, span);
                let site = self.scratch.site_texts.get_mut(&i).expect("recorded");
                (site.joined, site.every, site.result) = (defs, every, Some(result.clone()));
                result
            }
        }
    }

    /// The texts a site's fact stands for: each of its one-of token's
    /// ([`Self::join_site_texts`]), else its own. A site whose record a load's end
    /// dropped starts from them.
    pub(super) fn site_members(&self, mac: Option<Rc<MacroDef>>) -> Vec<Option<Rc<MacroDef>>> {
        let one_of = |d: &MacroDef| match &d.replacement_text[..] {
            [t] => self.site_one_ofs.get(&t.cs()?).cloned(),
            _ => None,
        };
        match mac.as_deref().and_then(|d| Some((d, one_of(d)?))) {
            // With this site's parameters: another site may have named the same texts.
            Some((joined, defs)) => (defs.iter())
                .map(|d| Some(Rc::new(MacroDef { replacement_text: d.replacement_text.clone(), ..joined.clone() })))
                .collect(),
            None => vec![mac],
        }
    }

    /// [`Self::site_text`]'s join of the distinct texts. The one-of token it
    /// names is kept apart from the run's bindings ([`Machine::site_one_ofs`]):
    /// bound now, a run's own one-of of the same texts would take its texts.
    pub(super) fn join_site_texts(&mut self, defs: &[Rc<MacroDef>], every: bool, span: Span) -> Option<Rc<MacroDef>> {
        let last = match defs.len() {
            0 => return None,
            1 if every => return defs.last().cloned(),
            _ => defs.last().cloned().expect("not empty"),
        };
        let alike = every && defs.iter().all(|d| d.parameter_text == last.parameter_text);
        let sym = match alike && defs.len() <= usize::from(self.limits.meaning_set) {
            true => {
                // Named by its texts alone, without the class a run's one-of name
                // ends with ([`Self::one_of_sym`]): read from no state, met by no path.
                let mut ids: Vec<u128> =
                    defs.iter().map(|d| explore::text_hash(&d.replacement_text, |s| self.name(s).to_owned())).collect();
                ids.sort_unstable();
                let sym = self.intern(&format!("{UNKNOWN_NAME}{}{ids:x?}", explore::ONE_OF));
                if self.site_one_ofs.get(&sym).is_none() {
                    self.site_one_ofs.insert_mut(sym, Rc::from(defs));
                }
                sym
            }
            false => self.unknown,
        };
        let mac = MacroDef { replacement_text: vec![Token::new(Tok::Cs(sym), span)].into(), ..(*last).clone() };
        Some(Rc::new(mac))
    }

    /// `\ref{k}` depends on `\label{k}`, wherever it is.
    pub(super) fn link_cross_references(&mut self) {
        // `\cite{k}` depends on the `\bibitem{k}` that declares it.
        let declares = |kind| match kind {
            OccKind::Ref => Some(OccKind::Label),
            OccKind::Cite => Some(OccKind::BibItem),
            _ => None,
        };
        let mut labels: HashMap<(OccKind, &str), NodeId> = HashMap::default();
        for occurrence in &self.out.facts.occurrences {
            if matches!(occurrence.kind, OccKind::Label | OccKind::BibItem) {
                labels.entry((occurrence.kind, &occurrence.key)).or_insert(occurrence.node);
            }
        }
        let links: Vec<(NodeId, NodeId)> = self
            .out
            .facts
            .occurrences
            .iter()
            .filter_map(|o| {
                let target = labels.get(&(declares(o.kind)?, o.key.as_str()))?;
                Some((o.node, *target))
            })
            .collect();
        for (from, to) in links {
            self.out.graph.edge(from, to, EdgeKind::READS);
        }
    }

    /// From here on nothing is recorded that only a report reads, or it is again ([`Machine::unrecorded`]).
    pub(crate) fn record_nothing(&mut self, on: bool) {
        (self.unrecorded, self.out.graph.vertices_only) = (on, on);
    }

    /// Whether the expansion was written in the source macro's replacement
    /// text, not handed to it as an argument: its expansion reached this one.
    pub(super) fn observe_call(&mut self, sym: Sym, span: Span) {
        // The call open innermost is the one whose text the name is read from.
        let Some(source) = self.within.last().map(|&(s, _)| s).filter(|_| span != Span::default() && !self.unrecorded)
        else {
            return;
        };
        if self.out.observed.has(source, sym) {
            return;
        }
        // Looked up unlogged: what the analysis notes is no read of the run's.
        let Some(Meaning::Macro(m)) = self.env.peek(source.0).map(|b| &b.meaning) else { return };
        // A name handed to the caller is asked about at each call: the last answers are kept.
        let asked = &mut self.scratch.unwritten;
        if asked.is_empty() {
            asked.resize(UNWRITTEN, None);
        }
        let at = (Rc::as_ptr(m) as u64 >> 4) ^ u64::from(sym.0) << 7 ^ u64::from(span.line) << 3 ^ u64::from(span.col);
        // shifted before it is narrowed: `usize` has 32 bits in the browser
        let at = at.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - UNWRITTEN.trailing_zeros());
        let slot = &mut asked[at as usize];
        if slot.as_ref().is_some_and(|(body, s, at)| Rc::ptr_eq(body, m) && (*s, *at) == (sym, span)) {
            return;
        }
        if m.replacement_text.iter().any(|t| t.span == span && t.cs() == Some(sym)) {
            self.out.observed.add(source, sym);
        } else {
            *slot = Some((Rc::clone(m), sym, span));
        }
    }

    /// Calls a body makes through `\csname…\endcsname` of characters
    /// (`\csname lstlisting@\endcsname`), added at the run's end when every
    /// name is interned: only names the run left defined, so no name is made.
    /// A name the body defines (`\expandafter\def\csname…`) is no call.
    pub(super) fn link_csname_calls(&mut self) {
        let prim = |m: &Self, t: &Token| t.cs().and_then(|cs| m.env.meaning(cs).prim());
        let mut edges = Vec::new();
        let calls = &self.out.calls;
        // A format's text is read only where the calls kept beside it name a `\csname`.
        let base = calls.base();
        let named: Vec<bool> =
            base.names().iter().map(|&s| self.env.meaning(s).prim() == Some(Primitive::Csname)).collect();
        for name in calls.names() {
            let Some(m) = self.env.meaning(name).as_macro().cloned() else { continue };
            let body = &m.replacement_text;
            let kept = body.named().and_then(|name| base.called_by(name));
            if kept.is_some_and(|callees| !callees.iter().any(|&c| named[c as usize])) {
                continue;
            }
            for (i, token) in body.iter().enumerate() {
                if prim(self, token) != Some(Primitive::Csname) {
                    continue;
                }
                let defines = body[..i]
                    .iter()
                    .rev()
                    .find(|u| prim(self, u) != Some(Primitive::ExpandAfter))
                    .is_some_and(|u| matches!(prim(self, u), Some(Primitive::Def { .. } | Primitive::Let { .. })));
                let chars: Option<String> = body[i + 1..]
                    .iter()
                    .take_while(|u| prim(self, u) != Some(Primitive::Endcsname))
                    .map(|u| match u.tok {
                        Tok::Chr(c, _) => Some(c),
                        _ => None,
                    })
                    .collect();
                // A name with a meaning: one only numbered (by an earlier run's text) calls nothing.
                let callee = chars.filter(|_| !defines).and_then(|c| self.out.interner.lookup(&c));
                if let Some(callee) = callee.filter(|&c| self.env.is_defined(c)) {
                    edges.push((name, callee));
                }
            }
        }
        for (name, callee) in edges {
            self.out.calls.add(name, callee);
        }
    }

    pub(super) fn record_calls(&mut self, name: Sym, body: &[Token]) {
        if self.unrecorded {
            return;
        }
        // A redefinition replaces what the name calls. Without clearing, a
        // scratch name the kernel reuses (`\reserved@a`, `\@gtempa`, ...)
        // would keep every callee any of its bodies ever had, inventing
        // cycles that `unguarded-recursion` and `recursion` report as real.
        let callees = body.iter().filter_map(|t| match t.tok {
            Tok::Cs(callee) => Some(callee),
            _ => None,
        });
        self.out.calls.define(name, callees);
        self.out.graph.callees_forgotten();
        // What an earlier definition was seen to reach is not this one's.
        self.out.observed.clear(name);
    }

    /// A machine that starts where `analysis` ended, or at its
    /// `\begin{document}` with `preamble`, to run [`crate::analysis::probe`]s in:
    /// what it finds is not recorded anywhere, and `cfg` bounds it.
    pub fn sandbox(cfg: &'a Config, analysis: &Analysis, at: crate::analysis::probe::State) -> Option<Self> {
        use crate::analysis::probe::State;
        let (env, catcodes) = match (at, &analysis.preamble, &analysis.kernel) {
            (State::Preamble, Some(state), _) => (state.0.snapshot(), state.1.clone()),
            (State::Start, Some(state), Some(kernel)) => (kernel.snapshot(), state.1.clone()),
            (State::Preamble | State::Start, ..) => return None,
            (State::End, ..) => (analysis.env.snapshot(), analysis.catcodes.clone()),
        };
        let mut m = Machine::new(cfg, PathBuf::new());
        if let Some(started) = crate::analysis::probe::run_started() {
            m.started = started;
        }
        m.out.interner = analysis.interner.clone();
        m.out.files = analysis.files.clone();
        m.out.entry = analysis.entry.clone();
        m.out.document_depth = analysis.document_depth;
        (m.env, m.out.graph) = (env, analysis.graph.beside());
        *m.catcodes = catcodes;
        m.dont_expand = m.out.interner.intern("\u{2}notexpanded:");
        m.end_template = m.out.interner.intern(END_TEMPLATE);
        m.unknown = m.out.interner.intern(crate::engine::tex::UNKNOWN_CS);
        m.unknown_digits = m.out.interner.intern("\u{2}unknown digits:");
        m.unknown_more = m.out.interner.intern("\u{2}unknown more digits:");
        m.typed_syms = analysis.interner.typed.clone();
        m.typed_syms();
        m.kind_constants = Default::default();
        m.pseudo_file = m.out.interner.intern("\u{2}pseudo file:");
        m.output_sym = m.out.interner.intern("output");
        m.sync_par();
        m.halted = false;
        m.out.steps = 0;
        // Nobody is there to answer, but a read from the terminal (a file
        // the probe named that does not exist) must not end the run.
        let mode = m.intern("interactionmode");
        m.env.set_value(mode, crate::engine::value::Value::Unknown, true);
        Some(m)
    }
}
