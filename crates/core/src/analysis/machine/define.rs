//! Definitions and their sites.

use super::*;
use crate::analysis::facts::Code;

impl<'a> Machine<'a> {
    pub fn define(&mut self, name: Sym, meaning: Meaning, by: Sym, mode: DefMode, span: Span) -> NodeId {
        self.finish_shape();
        // tex.web §§ 489-510. Library code of a compiling document never redefines `\fi`, `\else`
        // or `\or`, so an approximation that does is no run of it.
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
        // A name made `\relax` reads as undefined (`\@ifundefined`), as hyperref's `\NR@@setref`
        // leaves a missing label's `\r@⟨key⟩`.
        if !meaning.is_relax() {
            crate::analysis::observe::defined_name(self, name);
        }
        let spelled = self.out.interner.name(name).to_string();
        crate::analysis::observe::version_record(self, &spelled, &meaning);
        crate::analysis::observe::color_def(self, &spelled, &meaning, by, span);
        crate::analysis::observe::options_kept(self, &spelled, &meaning);
        crate::analysis::observe::numbered(self, &spelled, &meaning);
        if let Some(line) = self.source_extent(span) {
            self.out.graph.note_extent(span, line);
        }
        let prefixes = self.take_prefixes();
        let global = prefixes.global;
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
            for token in replacement.iter() {
                let Tok::Cs(callee) = token.tok else { continue };
                let defs = self.env.link_defs(callee);
                self.link_mentions(body, callee, &defs);
            }
        }

        let certain = self.def_certain(mac.as_deref());
        let environment = (&*spelled == "@currenvir").then(|| {
            let group = self.env.group_kind() == Some(GroupKind::SemiSimple);
            let fresh = group && !crate::analysis::observe::environment_set(self);
            (if fresh { None } else { crate::analysis::observe::current_environment(self) }, fresh)
        });
        let token = Token::new(Tok::Cs(name), span);
        let typed = self.typed_shape(token).map(|(_, _, cs)| cs).unwrap_or_default();
        let mut names: Vec<String> = Vec::new();
        if let Some(spelled) = spelled_names(&spelled) {
            names.extend(spelled.map(str::to_string));
        }
        names.extend(typed.iter().map(|&cs| self.name(cs).to_string()));
        if !spelled.is_ascii() && spelled.contains(|c| crate::engine::tex::unknown_number_chars(c).is_some()) {
            match crate::engine::exec::number_spellings(&spelled, usize::from(self.limits.name_spellings)) {
                Some(spellings) => names.extend(spellings),
                None => {
                    let (prefix, suffix) = crate::engine::exec::around_unknown(&spelled).unwrap_or_default();
                    self.may_reach(prefix, suffix, crate::engine::tex::TextClass::ANY, (0, None), &meaning, global);
                    self.wild.add(
                        prefix.to_string(),
                        suffix.to_string(),
                        false,
                        Some(meaning.clone()),
                        self.env.sets.meanings,
                    );
                    self.widen_wild();
                }
            }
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
            let len = self.text_length(&[token]);
            let class = self.typed_shape(token).filter(|_| len.1.is_some()).map(|shape| shape.0);
            let reached = class.is_some_and(|class| self.may_reach("", "", class, len, &meaning, global));
            // Assumption: a fresh name redefines no name that has a meaning, unless reached above.
            let said = match reached {
                true => "names with a meaning it may spell may mean it now, any other is assumed new",
                false => "it is assumed to be a new name",
            };
            self.diagnose(
                Code::UnknownNameDefinesFresh,
                span,
                format!("a name built from unknown text was defined. {said}"),
            );
        } else if let Some((prefix, suffix)) = pattern {
            let digits = self.name_gap_is_digits(name);
            if !self.may_reach(&prefix, &suffix, self.name_gap_class(name), (0, None), &meaning, global) {
                let said = "past limits.text_names names it may spell, it is assumed to redefine none of them";
                self.diagnose(Code::UnknownNameDefinesFresh, span, said.into());
            }
            self.numbered_may_be(name, &meaning, |p, s| {
                (p.starts_with(prefix.as_str()) || prefix.starts_with(p))
                    && (s.ends_with(suffix.as_str()) || suffix.ends_with(s))
            });
            if self.name(name).contains(NAME_NUMBER) {
                let mut binding = Binding::new(meaning.clone(), self.made(node));
                binding.certain = false;
                self.env.set(name, binding, global);
                self.scratch.numbered.add(name, (prefix.clone(), suffix.clone()));
            }
            self.wild.add(prefix, suffix, digits, Some(meaning.clone()), self.env.sets.meanings);
            self.widen_wild();
            self.diagnose(
                Code::UnknownName,
                span,
                "a name built from unknown text was defined. Which one is unknown".into(),
            );
        } else if !self.pinned.contains(&name) {
            self.numbered_may_be(name, &meaning, |p, s| {
                spelled.len() >= p.len() + s.len() && spelled.starts_with(p) && spelled.ends_with(s)
            });
            let mut binding = Binding::new(meaning, self.made(node));
            // An engine parameter's value lives on its primitive's name: latex.ltx makes
            // `\everypar` a `\newtoks` and sets the primitive through `\tex_everypar:D`, so
            // `\let\everypar\everypar` (wrapfig) must not drop it.
            let home = |m: &Self| {
                crate::engine::builtins::primitive_names(m.out.plugins.engine).get(spelled.as_str()).is_some_and(|&p| {
                    p.is_parameter() || p == Primitive::Lua(crate::engine::builtins::LuaOp::SelectCatcodes)
                })
            };
            if home(self)
                && let Some(old) = self.env.slot(name)
                && !matches!(old.value, crate::engine::value::Value::Unknown)
            {
                binding.value = old.value.clone();
            }
            binding.certain = certain;
            binding.defs = self.def_sites(name, node);
            self.env.set(name, binding, global);
        }
        if let Some((outer, fresh)) = environment {
            crate::analysis::observe::environment_opened(self, outer, fresh, span);
        }
        if let (true, Some(caller)) = (global, within) {
            self.out.graph.edge(node, caller, EdgeKind::SIDE_EFFECT_ON_CALL);
        }
        if let Some(call) = self.out.graph.reader {
            self.out.graph.made_by(node, call);
            if self.out.graph.vertex(call).is_some_and(|v| v.span.file == span.file && v.span != span) {
                self.out.graph.edge(node, call, EdgeKind::SIDE_EFFECT_ON_CALL);
            }
        }

        let shown = self.cfg.trace.then(|| self.meaning_text(name));
        self.record_with(Step::Define, name, span, || shown);
        // The site is the defining command's, so one command defining names handed from many places
        // stays one site.
        let command = self.def_command.take().filter(|&(place, _)| place == span).map(|(_, command)| command);
        let site = command.unwrap_or(span);
        let def_site = (site, name, self.package(), self.nest());
        let existing = self.definition_sites.get(&def_site).copied();
        self.note_use(calls::Use::Definition(def_site), 1);
        // A package being cached records its fact even if this run has one, since a replay may not.
        if existing.is_none() || self.package_capture.is_some() {
            {
                let name_token = name_token.filter(|t| match t.tok {
                    Tok::Cs(sym) => sym == name,
                    Tok::Chr(c, Catcode::Active) => self.active_sym(c) == name,
                    _ => false,
                });
                let written = |at| crate::analysis::machine::written_by(self.file_call, at);
                let own_command = command.is_some_and(written);
                let wrote = match name_token {
                    Some(t) if written(t.span) => {
                        if own_command || self.stands_at(t.span, name) {
                            Wrote::Name
                        } else {
                            Wrote::Text
                        }
                    }
                    _ => Wrote::Nothing,
                };
                let own_name = name_token.is_some_and(|t| {
                    self.own_file(t.span.file)
                        && !self.carried.foreign_names.contains(&(name, t.span))
                        && self.written_since(t.span, name)
                });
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
                    // clsguide § 4.5.
                    _ if mac.is_some() && spelled.starts_with("ds@") && spelled.len() > 3 => {
                        ("option", Some(self.intern(&spelled[3..])))
                    }
                    _ => (self.env.meaning(by).prim().map_or("macro", category), None),
                };
                let (tag, subject) = match self.environment_half(&spelled, span) {
                    Some(base) if matches!(tag, "macro" | "alias") => ("environment", Some(base)),
                    _ => (tag, subject),
                };
                let by = match self.file_call {
                    Some((call, at))
                        if call != name && at.file == span.file && self.env.meaning(call).as_macro().is_some() =>
                    {
                        call
                    }
                    _ => by,
                };
                let borrowed = !own_command && self.in_group_of_call();
                let fact = Definition {
                    key: site,
                    call: self.file_call.map(|(_, at)| at),
                    wrote,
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
                    context: Rc::from(&self.env_stack[..]),
                    via: self.within.last().map(|(sym, _)| *sym),
                    spelled: own_name,
                    stated: (self.file_call.is_some_and(|(_, at)| at == span) || self.after_file_call(span))
                        && !borrowed,
                    lent: false,
                };
                if let Some(capture) = &mut self.package_capture {
                    capture.log.define(fact.clone(), relative);
                }
                let switch = match &fact.mac {
                    None => self.name(name).len() > 2 && self.name(name).starts_with("if"),
                    Some(m) => m.is_toggle(),
                };
                if switch && !fact.redefines && self.project_file(span.file) {
                    self.carried.own_switches.insert(name);
                }
                if existing.is_none() {
                    if self.on_paths() {
                        let key = mac.as_deref().map_or(0, site_key);
                        let runs = SiteRuns { runs: vec![(self.path_id, mac.clone(), key)], ..SiteRuns::default() };
                        self.scratch.site_texts.insert(self.out.facts.defs.len(), runs);
                    }
                    self.definition_sites.insert_mut(def_site, self.out.facts.defs.len());
                    // A name handed to someone else's defining command may be bound for a body.
                    if own_name && !own_command && !global && fact.package.is_none() && fact.stated {
                        self.lent.push((self.out.facts.defs.len(), span));
                    }
                    self.out.facts.defs.push(fact);
                }
            }
        }
        if let Some(i) = existing {
            Definition::outlast(&mut self.out.facts.defs, i, self.env.group_level() as u16, global);
            self.site_rerun(i, span, certain, mac);
        }
        if self.budget.is_none() {
            let copied = matches!(self.env.meaning(by).prim(), Some(Primitive::Let { .. }));
            self.record_metadata(name, copied);
        }
        node
    }

    /// Whether the innermost group is machinery of the running call: opened since it began, by no
    /// token of the document's own files.
    fn in_group_of_call(&mut self) -> bool {
        self.env.innermost_group().is_some_and(|(opened, site)| {
            !self.own_file(opened.file)
                && self
                    .file_call
                    .is_some_and(|(_, at)| site.file == at.file && (site.line, site.col) >= (at.line, at.col))
        })
    }

    /// A path running the definition again replaces its own text; another path's text is an
    /// alternative.
    pub(super) fn site_rerun(&mut self, i: usize, span: Span, certain: bool, mac: Option<Rc<MacroDef>>) {
        let (id, had) = (self.path_id, self.out.facts.defs[i].mac.clone());
        let mac = match self.on_paths() {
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
                // One copy per text, so the join compares addresses.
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
                let stands = was.is_some_and(|was| match (&was, &mac) {
                    (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                    (a, b) => a.is_none() && b.is_none(),
                });
                self.site_text(i, span, stands)
            }
        };
        self.definition_again(i, certain, mac, Rc::clone(&self.cds));
    }

    pub(super) fn definition_again(
        &mut self,
        i: usize,
        certain: bool,
        mac: Option<Rc<MacroDef>>,
        cds: Rc<Vec<crate::analysis::graph::ControlDep>>,
    ) {
        crate::analysis::facts::Definition::rerun(&mut self.out.facts.defs, i, certain, mac, &cds);
        let made = &mut self.scratch.defs_made;
        if made.len() <= i {
            made.resize(i + 1, 0);
        }
        made[i] = self.env.touched.now();
    }

    pub(super) fn def_certain(&self, mac: Option<&MacroDef>) -> bool {
        self.cds.is_empty()
            && !self.on_paths()
            && !self.after_maybe_end()
            && !mac.is_some_and(|m| self.has_unknown(&m.replacement_text))
    }

    pub(super) fn site_text(&mut self, i: usize, span: Span, stands: bool) -> Option<Rc<MacroDef>> {
        let site = self.scratch.site_texts.get_mut(&i).expect("recorded");
        if let Some(mac) = site.result.clone().filter(|_| stands) {
            return mac;
        }
        let same = same_text_def;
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

    pub(super) fn site_members(&self, mac: Option<Rc<MacroDef>>) -> Vec<Option<Rc<MacroDef>>> {
        let one_of = |d: &MacroDef| match &d.replacement_text[..] {
            [t] => self.site_one_ofs.get(&t.cs()?).cloned(),
            _ => None,
        };
        match mac.as_deref().and_then(|d| Some((d, one_of(d)?))) {
            Some((joined, defs)) => (defs.iter())
                .map(|d| Some(Rc::new(MacroDef { replacement_text: d.replacement_text.clone(), ..joined.clone() })))
                .collect(),
            None => vec![mac],
        }
    }

    /// The one-of token stays apart from the run's bindings, or a run's one-of of the same texts
    /// would take it.
    pub(super) fn join_site_texts(&mut self, defs: &[Rc<MacroDef>], every: bool, span: Span) -> Option<Rc<MacroDef>> {
        let last = match defs.len() {
            0 => return None,
            1 if every => return defs.last().cloned(),
            _ => defs.last().cloned().expect("not empty"),
        };
        let alike = every && defs.iter().all(|d| d.parameter_text == last.parameter_text);
        let sym = match alike && defs.len() <= usize::from(self.limits.meaning_set) {
            true => {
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

    pub(super) fn link_cross_references(&mut self) {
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

    pub(crate) fn record_nothing(&mut self, on: bool) {
        (self.unrecorded, self.out.graph.vertices_only) = (on, on);
    }

    pub(super) fn observe_call(&mut self, sym: Sym, span: Span) {
        let Some(source) = self.within.last().map(|&(s, _)| s).filter(|_| span != Span::default() && !self.unrecorded)
        else {
            return;
        };
        if self.out.observed.has(source, sym) {
            return;
        }
        let Some(Meaning::Macro(m)) = self.env.peek(source.0).map(|b| &b.meaning) else { return };
        let asked = &mut self.scratch.unwritten;
        if asked.is_empty() {
            asked.resize(UNWRITTEN, None);
        }
        let at = (Rc::as_ptr(m) as u64 >> 4) ^ u64::from(sym.0) << 7 ^ u64::from(span.line) << 3 ^ u64::from(span.col);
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

    /// Added at the run's end, once names are interned, and only for names it left defined, so no
    /// name is made.
    pub(super) fn link_csname_calls(&mut self) {
        let prim = |m: &Self, t: &Token| t.cs().and_then(|cs| m.env.meaning(cs).prim());
        let mut edges = Vec::new();
        let calls = &self.out.calls;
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
        // Without clearing, a reused scratch name (`\reserved@a`, `\@gtempa`) keeps every old
        // callee and reports recursions that are not there.
        let callees = body.iter().filter_map(|t| match t.tok {
            Tok::Cs(callee) => Some(callee),
            _ => None,
        });
        self.out.calls.define(name, callees);
        self.out.graph.callees_forgotten();
        self.out.observed.clear(name);
    }

    pub(crate) fn asked_installation(&self) -> bool {
        self.asked_installation || self.resolver.lookups().next().is_some()
    }

    pub fn sandbox(cfg: &'a Config, analysis: &Analysis, at: crate::analysis::probe::State) -> Option<Self> {
        let (env, catcodes) = at.bindings(analysis).map(|(env, codes)| (env.snapshot(), codes.clone()))?;
        *crate::util::lock(&analysis.sandboxes.count) += 1;
        let mut m = crate::util::seen::own(|| Machine::new(cfg, Self::base_of(Some(analysis.main_path()))));
        m.resolver.within(&analysis.distribution);
        if let Some(started) = crate::analysis::probe::run_started() {
            m.started = started;
        }
        m.out.interner = analysis.interner.clone();
        m.out.files = analysis.files.clone();
        m.out.entry = analysis.entry.clone();
        m.out.document_depth = analysis.document_depth;
        m.out.lua = analysis.lua.clone();
        m.lua.sandboxed = true;
        (m.env, m.out.graph) = (env, analysis.graph.beside());
        *m.catcodes = catcodes;
        m.typed_syms = analysis.interner.typed.clone();
        m.typed_syms();
        m.kind_constants = Default::default();
        m.sync_par();
        m.halted = false;
        m.rebase_steps(0);
        // A terminal read must not end the run.
        let mode = m.intern("interactionmode");
        m.env.set_value(mode, crate::engine::value::Value::Unknown, true);
        m.env.fit(m.out.interner.len());
        [&mut m.out.calls, &mut m.out.observed].into_iter().for_each(|calls| calls.fit(m.out.interner.len()));
        m.asked_installation = false;
        Some(m)
    }
}
