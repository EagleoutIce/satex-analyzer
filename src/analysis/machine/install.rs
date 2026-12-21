//! Installing the run state: parameters, clock, output, kernel format, preloads.

use super::*;

impl<'a> Machine<'a> {
    /// A `.ins` batch file is written in docstrip's commands.  satex models
    /// them and keeps its models pinned: `\input docstrip` reads a program
    /// whose own definitions write files.
    pub(super) fn install_docstrip(&mut self) {
        self.docstrip = true;
        for (sym, meaning) in crate::engine::builtins::docstrip_meanings(&mut self.out.interner) {
            self.pinned.insert(sym);
            self.env.set(sym, Binding::builtin(meaning), true);
        }
    }

    /// tex.web §§ 222-240: INITEX starts every parameter at zero, glue at
    /// zero glue and token lists empty, and then sets the few that are not.
    pub(super) fn install_parameters(&mut self) {
        use crate::engine::builtins::Primitive as P;
        use crate::engine::value::Value;
        let engine = self.out.plugins.engine;
        let table = initial_meanings(&mut self.out.interner, engine);
        for (sym, meaning) in table {
            let zero = match meaning {
                // A parameter the engine range-checks starts where the
                // engine starts it, which is not always zero.
                Meaning::Primitive(P::IntegerParameter) => {
                    let name = self.out.interner.name(sym);
                    Value::Int(
                        crate::engine::builtins::limit(name, engine)
                            .and_then(|l| l.start())
                            .or_else(|| crate::engine::builtins::initial(name, engine))
                            .unwrap_or(0),
                    )
                }
                // tex.web § 215: the main vertical list also starts with
                // `\prevdepth` at `ignore_depth`.
                Meaning::Primitive(P::DimenParameter) => {
                    let name = self.out.interner.name(sym);
                    Value::Dimen(match crate::engine::builtins::owned(name) {
                        Some(crate::engine::builtins::Owned::List { fresh, .. }) => fresh,
                        _ => crate::engine::builtins::initial(name, engine).unwrap_or(0),
                    })
                }
                Meaning::Primitive(P::GlueParameter { mu: false }) => Value::Glue(Default::default()),
                Meaning::Primitive(P::GlueParameter { mu: true }) => Value::MuGlue(Default::default()),
                Meaning::Primitive(P::TokensParameter) => Value::Toks(Rc::from(Vec::new())),
                _ => continue,
            };
            if matches!(self.env.value(sym), Value::Unknown) {
                self.env.set_value(sym, zero, true);
            }
        }
        for (name, value) in [
            ("escapechar", i64::from(b'\\')),
            ("endlinechar", 13),
            ("tolerance", 10_000),
            ("hangafter", 1),
            ("maxdeadcycles", 25),
            ("mag", 1000),
        ] {
            let sym = self.intern(name);
            self.env.set_value(sym, crate::engine::value::Value::Int(value), true);
        }
        if self.out.plugins.engine.has_luatex() {
            let version = crate::plugins::lua::engine_version(&self.cfg);
            let sym = self.intern("luatexversion");
            self.env.set_value(sym, crate::engine::value::Value::Int(version), true);
        }
    }

    /// tex.web § 241: a job starts with `\year`, `\month`, `\day` and
    /// `\time` set from the clock, which is what `\today` prints.
    /// `clock: unknown` leaves them unknown: a document may never rely on
    /// the date it is compiled at. Installed again once the format is in
    /// place: what the kernel build read of the clock is the kernel's, the
    /// document's first read is its own.
    pub(in crate::analysis) fn install_clock(&mut self) {
        let clock = self.cfg.clock.resolve();
        self.clock = clock;
        self.clock_read_at = None;
        for (name, part, lo, hi) in CLOCK {
            let value = clock.map_or_else(|| clock_unknown(lo, hi), |at| crate::engine::value::Value::Int(part(&at)));
            let sym = self.intern(name);
            self.env.set_value(sym, value, true);
        }
        // pdfTeX manual: `\pdfcreationdate` is `D:YYYYMMDDHHmmSS` followed by `Z` or `±HH'mm'`.
        let span = Span { file: self.out.main_file, ..Span::default() };
        let date = match clock {
            Some(at) => {
                let (h, m, _) = at.offset().as_hms();
                let zone = if (h, m) == (0, 0) {
                    "Z".to_string()
                } else {
                    format!("{}{:02}'{:02}'", if h < 0 || m < 0 { '-' } else { '+' }, h.abs(), m.abs())
                };
                let (date, time) = (at.date(), at.time());
                let (y, mo, d) = (date.year(), u8::from(date.month()), date.day());
                let text =
                    format!("D:{y:04}{mo:02}{d:02}{:02}{:02}{:02}{zone}", time.hour(), time.minute(), time.second());
                self.text_tokens(&text, span)
            }
            None => self.unknown_pdf_date(span),
        };
        let job = self.job_name_text();
        let job = self.text_tokens(&job, span);
        for (name, text) in [(CREATION_DATE, date), (JOB_NAME, job)] {
            let meaning = self.make_macro(Default::default(), text);
            let sym = self.intern(name);
            self.env.set(sym, Binding { global: true, ..Binding::builtin(meaning) }, true);
        }
    }

    /// The parameters of the engine inputs' texts ([`AMBIENT`]): each character's code, and
    /// the text's length and spaces. Installed once the format is in place: the names a
    /// kernel cache is keyed on are the ones made before it ([`Machine::kernel_keys`]).
    pub(in crate::analysis) fn install_ambient(&mut self) {
        for name in AMBIENT {
            let sym = self.intern(name);
            let text = self.env.peek(sym.0).and_then(|b| b.meaning.as_macro()).map(|m| m.replacement_text.rc());
            let text = text.unwrap_or_default();
            let mut shape = (text.len() <= AMBIENT_SPAN).then_some(text.len() as i64);
            for (i, t) in text.iter().enumerate() {
                let (Some(h), Tok::Chr(c, cat)) = (shape, t.tok) else {
                    shape = None;
                    break;
                };
                let leaf = self.intern(&format!("{name} {i}"));
                self.env.set_value(leaf, crate::engine::value::Value::Int(i64::from(u32::from(c))), true);
                shape = Some(h.wrapping_mul(31).wrapping_add(cat as i64));
            }
            let leaf = self.intern(&format!("{name} shape"));
            self.env.set_value(
                leaf,
                shape.map_or(crate::engine::value::Value::Unknown, crate::engine::value::Value::Int),
                true,
            );
        }
    }

    /// The text of the engine input `name` ([`AMBIENT`]) at `span`, the meaning of a name no
    /// document spells. A recorded load gets each character tagged with its place in the
    /// text ([`Span::TAG`]): the characters are parameters, read one by one where the load
    /// looks at them ([`Machine::ambient_read`]) and filled in where it only stores them.
    /// Elsewhere the whole text is read.
    pub(crate) fn ambient_text(&mut self, name: &str, span: Span) -> Option<Vec<Token>> {
        let sym = self.intern(name);
        let source = AMBIENT.iter().position(|n| *n == name);
        let shape = self.intern(&format!("{name} shape"));
        if let Some(source) = source
            && self.package_capture.is_some()
            && self.env.symbolic()
            && self.env.peek(shape.0).is_some_and(|b| b.value.as_int().is_some())
        {
            let text = self.env.peek(sym.0)?.meaning.as_macro()?.replacement_text.rc();
            let tag = |i: usize| Span::TAG | (source * AMBIENT_SPAN + i) as u32;
            return Some(
                text.iter().enumerate().map(|(i, t)| Token::new(t.tok, Span { col: tag(i), ..span })).collect(),
            );
        }
        let text = self.env.meaning(sym).as_macro()?.replacement_text.rc();
        Some(text.iter().map(|t| Token::new(t.tok, span)).collect())
    }

    /// The parameter an ambient character's `tag` stands for: its code.
    pub(crate) fn ambient_leaf(&mut self, tag: u32) -> Sym {
        let (source, i) = (tag as usize / AMBIENT_SPAN, tag as usize % AMBIENT_SPAN);
        self.intern(&format!("{} {i}", AMBIENT[source.min(AMBIENT.len() - 1)]))
    }

    /// An ambient character `t` is read. Moved along (a macro argument, a `\def` body, no
    /// delimiter of its category to meet) it depends on the text's shape only: its length and
    /// where its spaces are. Anything else looks at it: the load depends on that character. A call
    /// recorded around it keeps no effect: a replay would put another call's characters.
    pub(super) fn ambient_read(&mut self, t: Token) {
        let Some(tag) = t.span.tag() else { return };
        self.leak_call_recs();
        let moved = match (self.moving, t.tok) {
            (Some(cats), Tok::Chr(_, cat)) => cats & 1 << cat as u32 == 0 && self.env.symbolic(),
            _ => false,
        };
        let leaf = match moved {
            true => {
                let name = AMBIENT[(tag as usize / AMBIENT_SPAN).min(AMBIENT.len() - 1)];
                self.intern(&format!("{name} shape"))
            }
            false => self.ambient_leaf(tag),
        };
        self.env.note_read(leaf, crate::engine::env::ReadKind::Value);
    }

    /// Something looks at `tokens` as a whole: each ambient character among them is read.
    pub(crate) fn ambient_pin(&mut self, tokens: &[Vec<Token>]) {
        for tag in tokens.iter().flatten().filter_map(|t| t.span.tag()) {
            let leaf = self.ambient_leaf(tag);
            self.env.note_read(leaf, crate::engine::env::ReadKind::Value);
        }
    }

    /// The holes the ambient characters in `name`'s text make ([`Machine::keep_holes`]): an
    /// engine input's whole text, in order, is one hole of any length, else a hole per character.
    pub(crate) fn ambient_holes(&mut self, name: Sym) -> Vec<crate::engine::env::Hole> {
        use crate::engine::env::{Expr, Hole, Src};
        let Some(m) = self.env.peek(name.0).and_then(|b| b.meaning.as_macro()) else { return Vec::new() };
        let tags: Vec<(usize, u32)> =
            m.replacement_text.iter().enumerate().filter_map(|(i, t)| Some((i, t.span.tag()?))).collect();
        let mut holes = Vec::new();
        let mut k = 0;
        while let Some(&(at, tag)) = tags.get(k) {
            let source = AMBIENT[(tag as usize / AMBIENT_SPAN).min(AMBIENT.len() - 1)];
            let sym = self.intern(source);
            let len = self.env.peek(sym.0).and_then(|b| b.meaning.as_macro()).map_or(0, |m| m.replacement_text.len());
            let whole = (tag as usize).is_multiple_of(AMBIENT_SPAN)
                && len > 0
                && (0..len).all(|i| tags.get(k + i) == Some(&(at + i, tag + i as u32)));
            if whole {
                holes.push(Hole { at: at as u32, len: len as u32, src: Src::TextOf(sym) });
                k += len;
                continue;
            }
            let leaf = Rc::new(Expr::Leaf(self.ambient_leaf(tag)));
            holes.push(Hole { at: at as u32, len: 1, src: Src::Chr(leaf) });
            k += 1;
        }
        holes
    }

    /// The name whose text an expandable primitive of meaning `meaning` prints, if it
    /// prints an engine input ([`Machine::ambient_text`]).
    pub(super) fn ambient_source(&mut self, meaning: &Meaning) -> Option<Sym> {
        use crate::engine::builtins::{Convert, TextOf};
        let name = match meaning.prim()? {
            Primitive::Text(TextOf::JobName) => JOB_NAME,
            // an older XeTeX's date is no copy of the input ([`Machine::creation_date`])
            Primitive::Convert(Convert::CreationDate) if !self.date_overreads() => CREATION_DATE,
            _ => return None,
        };
        Some(self.intern(name))
    }

    /// Whether the token being expanded stands in the body of the `\edef` being defined,
    /// not in a scan inside it.
    pub(super) fn own_edef_body(&self) -> bool {
        self.def_body_depth == Some(self.edef_depth)
            && self.copy_target.is_some_and(|(_, depth)| depth == self.edef_depth)
    }

    /// A read of the parameter `sym`: a clock parameter's read is noted ([`Machine::clock_read`]).
    /// A package reads the job's clock like the document: its cache keys the read on the value,
    /// so a segment that read one date replays only at that date.
    pub(crate) fn note_clock(&mut self, sym: Sym, span: Span) {
        if CLOCK.iter().any(|(n, ..)| *n == self.out.interner.name(sym)) {
            self.clock_read(span);
        }
    }

    /// The clock was read: the document is analyzed as if compiled now (or
    /// at the configured date), which [`Machine::say_clock`] says once.
    pub(crate) fn clock_read(&mut self, span: Span) {
        self.clock_read_at.get_or_insert(span);
    }

    /// The clock assumption, once, where the run ends: not while the kernel
    /// or a package cache is built, whose diagnostics are kept and replayed.
    pub(super) fn say_clock(&mut self) {
        let Some(span) = self.clock_read_at.take() else { return };
        let at = match self.cfg.clock {
            crate::project::config::Clock::At(at) => crate::project::config::Clock::At(at).to_string(),
            _ => self.clock.map(|at| crate::project::config::Clock::At(at).to_string()).unwrap_or_default(),
        };
        if at.is_empty() {
            return;
        }
        self.diagnose(
            Severity::Assumption,
            "clock-assumed",
            span,
            format!("the document is assumed to be compiled at {at} (`clock:` in satex.yaml sets or unsets the date)"),
        );
    }

    /// `\pdfcreationdate`: the date the job started at ([`Machine::install_clock`]), which
    /// assignments to `\year` and its like do not move (pdfTeX manual).
    pub(crate) fn creation_date(&mut self, span: Span) -> Vec<Token> {
        self.clock_read(span);
        let mut text = match self.ambient_text(CREATION_DATE, span) {
            Some(text) => text,
            None => self.unknown_pdf_date(span),
        };
        // an older XeTeX's date runs on into the string pool: printed characters, perhaps none
        if self.date_overreads() {
            let printed = crate::engine::tex::TextClass::PRINTED;
            text.push(self.unknown_text(Unk::Class(printed, false, None, &[]), span));
        }
        text
    }

    /// Whether `\creationdate` prints more than the date ([`crate::engine::commands::xetex_date_overreads`]).
    pub(super) fn date_overreads(&self) -> bool {
        self.out.plugins.engine == crate::project::config::Engine::XeTeX
            && crate::engine::commands::xetex_date_overreads()
    }

    /// A date of the form `\pdfcreationdate` gives, its digits unknown:
    /// fourteen digits, then one of the three zone forms.
    pub(crate) fn unknown_pdf_date(&mut self, span: Span) -> Vec<Token> {
        let unknown_digits = |n: usize| -> Vec<Token> {
            vec![Token::new(Tok::Chr(crate::engine::tex::UNKNOWN_DIGIT, Catcode::Other), span); n]
        };
        let mut out = self.text_tokens("D:", span);
        out.extend(unknown_digits(14));
        let mut plus = self.text_tokens("+", span);
        plus.extend(unknown_digits(2));
        plus.extend(self.text_tokens("'", span));
        plus.extend(unknown_digits(2));
        plus.extend(self.text_tokens("'", span));
        let mut minus = plus.clone();
        minus[0] = Token::new(Tok::Chr('-', Catcode::Other), span);
        let zone = self.text_tokens("Z", span);
        let zone = self.one_of(vec![Rc::from(zone), Rc::from(plus), Rc::from(minus)], span);
        out.push(zone);
        out
    }

    /// What the output target decides before the document is read: the value
    /// of `\pdfoutput`, which every `\ifpdf` and driver test is built on.
    pub(super) fn install_output(&mut self) {
        let output = self.out.plugins.output;
        let value = crate::engine::value::Value::Int(output.pdfoutput());
        for name in ["pdfoutput", "outputmode"] {
            let sym = self.intern(name);
            if self.env.is_defined(sym) {
                self.env.set_value(sym, value.clone(), true);
            }
        }
    }

    /// Installs the kernel, from its cache or by reading it.
    /// `built`: the run before this one built and stored the kernel, which this one reads. Answers
    /// whether this one did: what it holds then names the build's names, which the cache left out
    /// in part ([`Format::compacted`]), so the caller starts over.
    pub(super) fn install_format(&mut self, built: Option<FormatInfo>, document: Option<&Path>) -> bool {
        // A ConTeXt run never reads a kernel file: its format is built from
        // `cont-en` on top of ConTeXt's own Lua layer, which satex does not
        // interpret.  `none` asks for the same thing deliberately.
        let kernel = self.out.plugins.kernel;
        let Some(kernel_file) = kernel.source() else {
            if kernel == crate::plugins::Kernel::Context {
                self.diagnose(
                    Severity::Unsupported,
                    "context-kernel",
                    Span::default(),
                    "ConTeXt's kernel is not interpreted: what its commands do, which characters are \
                     special and what the document defines are unknown here"
                        .into(),
                );
                return false;
            }
            self.run_without_format();
            return false;
        };
        let source = self
            .cfg
            .load
            .format
            .then(|| {
                // the document under analysis is never its own kernel (a user's `plain.tex`): pdfTeX
                // reads the format, and a document is no format's source
                let base = self.base.clone();
                let doc = document.and_then(|d| std::fs::canonicalize(d).ok());
                self.resolver
                    .resolve(kernel_file, LoadKind::Input, &base)
                    .filter(|p| doc.is_none() || std::fs::canonicalize(p).ok() != doc)
                    .or_else(|| crate::caches::distribution::tex_file(&self.out.distribution.roots, kernel_file))
            })
            .flatten();
        let Some(source) = source else {
            self.run_without_format();
            return false;
        };
        let cache_dir = self.cache_dir();
        let roots = self.cache_roots();

        // A missing or stale cache is rebuilt below. It says nothing about
        // the document, so it is no finding, only a notice on stderr.
        // One build at a time, in this process and across processes: runs
        // that miss together wait for it and read what it stored.
        let building;
        let (mut _building, mut _across) = (None, None);
        let mut rebuilt: Option<String> = if cache_dir.is_none() {
            Some("cache disabled".into())
        } else {
            (self.cfg.cache.rebuild && built.is_none()).then(|| "asked for (cache.rebuild)".into())
        };
        let keys = self.kernel_keys();
        let named = self.out.interner.len();
        if let (Some(directory), None) = (&cache_dir, &rebuilt) {
            crate::util::progress::phase("loading the kernel");
            let mut cached = self.load_format(directory, &source, keys);
            if cached.is_err() {
                let target = crate::caches::format::cache_file(
                    directory,
                    &source,
                    self.out.plugins.engine.as_str(),
                    keys[0],
                    &roots,
                );
                building = crate::caches::format::building(&target);
                _building = Some(building.lock().unwrap_or_else(|e| e.into_inner()));
                // The background builder takes none: no run waits on it.
                _across = (!self.cfg.cache.index.background)
                    .then(|| {
                        crate::caches::format::build_lock(
                            &target,
                            std::time::Duration::from_secs(self.cfg.limits.lock_seconds),
                        )
                    })
                    .flatten();
                cached = self.load_format(directory, &source, keys);
            }
            match cached {
                Err(reason) => {
                    // The reason is said at every verbosity: a rebuild costs
                    // minutes, so a run that asks for one says why.
                    let name = source.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                    rebuilt = Some(reason.clone());
                    crate::util::progress::step(&format!("building kernel cache from {name}"), &reason, "10 to 20 s");
                }
                Ok((cached, key)) => {
                    let definitions = cached.definitions();
                    self.cached_lines += cached.lines();
                    for (path, kind) in cached.files().to_vec() {
                        self.register_file(path, kind);
                    }
                    self.out.kernel_sites = cached
                        .sites()
                        .iter()
                        .map(|&(sym, file, line, col)| (Sym(sym), Span::new(file, line, col)))
                        .collect();
                    self.wild = cached.wild().clone();
                    // What the kernel looked for and found: the run depends on it as on what it read,
                    // and whoever ships the kernel's files ships these (the playground's bundle).
                    let found = cached.lookups(&roots).filter_map(|(_, _, hit)| hit);
                    self.out.facts.found.extend(found.map(|p| p.display().to_string()));
                    // The cache carries what the kernel build diagnosed.
                    self.restore_format_diagnostics(&cached);
                    let definers = cached.definers().to_vec();
                    self.lua.dumped = Rc::new(cached.lua().to_vec());
                    self.start_calls(cached.calls());
                    cached.names_files(super::package_cache::kernel_paths(self, cached.files().len()));
                    let deltas = cached.install(&mut self.out.interner, &mut self.env);
                    self.typed_syms = self.out.interner.typed.clone();
                    *self.catcodes = self.format_catcodes(&deltas);
                    self.out.format = Some(built.unwrap_or_else(|| {
                        FormatInfo {
                            source: source.display().to_string(),
                            definitions,
                            cached: true,
                            cache: Some(
                                crate::caches::format::cache_file(
                                    directory,
                                    &source,
                                    self.out.plugins.engine.as_str(),
                                    key,
                                    &roots,
                                )
                                .display()
                                .to_string(),
                            ),
                            reached: 0,
                            lines: 0,
                            steps: 0,
                            fast: 0,
                            rebuilt: None,
                            definers,
                            catcodes: deltas,
                        }
                    }));
                    return false;
                }
            }
        }

        let Ok(text) = crate::project::overlay::read_bytes(&source).map(|b| crate::engine::source::decode(&b)) else {
            self.run_without_format();
            return false;
        };
        // What the run looked up before is the document's, not the kernel's.
        let asked: HashSet<(String, LoadKind)> = self.resolver.lookups().map(|(key, _)| key.clone()).collect();
        let plain = CatcodeTable::latex();
        // The kernel is read under the table it hands on (see below).
        *self.catcodes = plain.clone();
        self.catcodes.at_letter(true);
        let id = self.register_file(source.display().to_string(), LoadKind::Input);
        let below = self.input.len();
        self.input.push(Frame::File {
            mouth: Rc::new(Mouth::file(&text, id)),
            package: None,
            depth: 0,
            conds: 0,
            eof_seen: false,
            ends_at: None,
            calls: 0,
        });
        // The kernel runs under its own configuration, the one its cache is keyed by, so what that
        // leaves out cannot change it. The preloaded format below is the document's again.
        let cfg = self.cfg.as_ref().clone().kernel(self.checks_lookups());
        self.out.plugins.take_asked();
        let limits = std::mem::replace(&mut self.limits, cfg.limits.clone());
        let own = (limits, std::mem::replace(&mut self.cfg, std::borrow::Cow::Owned(cfg)));
        // Its clock too: a document's own is installed over it (an unknown one makes thousands of names).
        self.install_clock();
        // A format is dumped by a job of its own, named after the program (tex.web § 1337), not
        // by the document: `hyphen.cfg` asks for `babel-\jobname.cfg`.
        let job = self.text_tokens(self.out.plugins.engine.program(), Span::default());
        let (job, name) = (self.make_macro(Default::default(), job), self.intern(JOB_NAME));
        self.env.set(name, Binding { global: true, ..Binding::builtin(job) }, true);
        self.budget = Some(self.cfg.limits.format_steps);
        let lines = text.lines().count() as u32;
        self.format_progress = Some(self.input.len() - 1);
        let job_lists = self.lists_state();
        // The kernel's graph and call graphs are dropped below, cached or not: build only the vertices.
        self.building_kernel = true;
        self.record_nothing(true);
        self.run();
        self.building_kernel = false;
        self.record_nothing(false);
        (self.limits, self.cfg) = own;
        let read = self.out.plugins.take_asked();
        // A kernel cut short leaves its files open: the format ends where the cut was, and the
        // document never reads the rest of latex.ltx as its own text.
        while self.input.len() > below {
            self.pop_frame();
        }
        // tex.web § 1335: `\dump` ended the format's job, not the document's.
        self.job_ended = false;
        let kernel_steps = self.out.steps;
        self.budget = None;
        // The kernel build has a clock of its own; the document's starts after it.
        self.started = std::time::Instant::now();
        self.format_progress = None;

        let truncated = self.halted || self.out.exhausted;
        // Stopped by anything but its own step budget (a newer text, time, memory): no job without
        // a loaded format (tex.web § 1337 `final_end`), else the document finds kernel names undefined.
        let stopped = truncated && kernel_steps < self.cfg.limits.format_steps;
        let reached =
            self.out.facts.defs.iter().filter(|def| def.span.file == id).map(|def| def.span.line).max().unwrap_or(0);
        // latex.ltx's own loops set the codes it dumps: `^^@` 15, `^^L` and 1-31 active on
        // pdfTeX, the bytes 128-255 too, which utf8.def reads characters from.
        let bytes = !crate::engine::source::reads_unicode();
        let own = |c: char| c.is_ascii() || bytes && u32::from(c) <= 0xFF;
        let kernel: Vec<(char, u8)> = self.catcodes.diff(&plain).into_iter().filter(|(c, _)| own(*c)).collect();
        *self.catcodes = self.format_catcodes(&kernel);
        let preload_truncated = self.run_preload();
        let sites: Vec<(u32, u16, u32, u32)> = {
            let mut seen: HashMap<Sym, Span> = HashMap::default();
            for def in &self.out.facts.defs {
                seen.insert(def.name, def.span);
            }
            self.out.kernel_sites = seen.clone();
            seen.into_iter().map(|(sym, span)| (sym.0, span.file, span.line, span.col)).collect()
        };
        let definers = {
            let files = &self.out.files;
            crate::caches::exports::written(&self.out.facts.defs, &self.out.interner, |f| {
                files.get(usize::from(f)).map(|f| f.path.clone())
            })
        };
        let heaviest = self.guard.peak;
        self.forget_facts();
        (self.halted, self.out.exhausted) = (stopped, stopped);
        if self.cfg.verbose >= 2 {
            crate::util::progress::note!(
                "satex: kernel built in {kernel_steps} steps, {} by the fast tier, its heaviest line {heaviest}",
                self.fast.read
            );
        }
        let format = FormatInfo {
            source: source.display().to_string(),
            definitions: self.env.meaning_count(),
            cached: false,
            cache: None,
            reached,
            lines,
            steps: kernel_steps,
            fast: self.fast.read,
            rebuilt,
            definers: definers.clone(),
            catcodes: kernel.clone(),
        };
        if truncated {
            self.diagnose(
                Severity::Unsupported,
                "format-truncated",
                Span::default(),
                format!("{} was not read to the end", source.display()),
            );
        } else if !format.complete() {
            self.diagnose(
                Severity::Unsupported,
                "format-incomplete",
                Span::default(),
                format!(
                    "{} was interpreted to line {reached} of {lines}. Names defined after that \
will look undefined",
                    source.display()
                ),
            );
        }
        // A kernel read only partly is not kept: a later run, perhaps of a
        // build that reads it to the end, would install it as the format.
        let complete = format.complete();
        self.out.format = Some(format);
        self.pinned.clear();
        // A format carries no open files or streams (tex.web § 1299): the run
        // that built it goes on as one that loads it, else cold and warm
        // runs key their package caches apart.
        self.streams = Rc::default();
        self.outputs = Rc::default();
        self.pending = Rc::default();
        self.carried.stream_paths.clear();
        self.carried.stream_read = None;
        self.stream_files.clear();
        self.section = None;
        self.docstrip_dir = None;
        // Nor lists: the job starts on the empty page a loaded format starts on.
        self.set_lists_state(job_lists);
        // The kernel stops at `\dump` inside its own `\input` call: leaving
        // it set would date `\everyjob`'s messages to latex.ltx.
        self.file_call = None;
        self.file_calls.clear();

        // LuaTeX dumps no Lua state: a job starts with a fresh one, and `\everyjob`
        // runs `ltluatex`, luaotfload and expl3's Lua again (LuaTeX manual, "Lua
        // general"). So the cache, which carries no Lua state, loses nothing.
        crate::plugins::lua::fresh(self);
        // A kernel the stack cut is this build's, not the kernel's.
        let cacheable = self.cfg.cache.enabled
            && !(truncated || preload_truncated || self.stack_cut || self.kernel_lacks)
            && complete;
        // Every file the kernel was read from, in order, minus the document itself,
        // so installing this cache hands out the same file numbers the cached spans carry.
        let files: Vec<(String, LoadKind)> =
            self.out.files.iter().skip(1).map(|file| (file.path.clone(), file.kind)).collect();
        // a file that changed while the run read it: what the run built is no cache of either text
        let still = |f: &(String, LoadKind)| {
            self.read_stamps.get(&f.0).is_none_or(|&then| then == crate::caches::format::stamp(Path::new(&f.0)))
        };
        let cacheable = cacheable && files.iter().all(still);
        let typed = self.typed_syms();
        let captured =
            Format::capture(&source, &self.out.interner, &self.env, files, sites, &self.wild, &roots).map(|format| {
                format
                    .diagnosed(&self.out.facts.diagnostics, &self.gaps)
                    .with_definers(definers)
                    .with_lua(self.lua.dumped.to_vec())
                    .with_catcodes(kernel.clone())
                    .with_typed(&typed)
                    .with_digests(
                        super::package_cache::kernel_paths(self, self.out.files.len() - 1),
                        &self.out.interner.names(),
                        &super::package_cache::hash_names(self).0,
                    )
                    .with_asked(read.clone())
                    .with_lookups(self.resolver.lookups().filter(|(key, _)| !asked.contains(*key)), &roots)
            });
        // What the kernel looked for and found, as a cached kernel has it ([`Format::lookups`]).
        let found: Vec<String> = (self.resolver.lookups())
            .filter(|(key, _)| !asked.contains(*key))
            .filter_map(|(_, hit)| Some(hit.as_ref()?.display().to_string()))
            .collect();
        self.out.facts.found.extend(found);
        // A kernel that read a file outside the TeX trees, or asked for a setting that is not the
        // default here, is this project's own.
        let shared = captured.as_ref().is_some_and(Format::shared) && self.unusual(&read).is_none();
        let preload_key = keys[usize::from(!shared)];
        if let (Some(format), Some(dir)) = (&mut self.out.format, &cache_dir) {
            let engine = self.out.plugins.engine.as_str();
            format.cache = Some(
                crate::caches::format::cache_file(dir, &source, engine, preload_key, &roots).display().to_string(),
            );
        }
        // A run that built the kernel starts over from its cache, and one that keeps none goes on
        // from the captured format as if it had read it: a cache never changes an answer, and cold,
        // warm and uncached runs start the document from the same state.
        if let Some(captured) = captured {
            if let (true, true, Some(directory)) = (cacheable, built.is_none(), &cache_dir)
                && let Some(small) = captured.compacted(named)
            {
                let (engine, bound) = (self.out.plugins.engine.as_str(), self.cfg.eviction_bound());
                match small.store(directory, &source, engine, preload_key, bound, &roots) {
                    Ok(()) => return true,
                    Err(e) if self.cfg.verbose >= 1 => {
                        crate::util::progress::note!("satex: the kernel cache could not be written: {e}");
                    }
                    Err(_) => {}
                }
            }
            self.start_calls(captured.calls());
            captured.install(&mut self.out.interner, &mut self.env);
            self.typed_syms = self.out.interner.typed.clone();
            // the installed bindings name no vertex of the kernel's graph
            self.out.graph = self.out.graph.cleared();
        } else {
            self.start_calls(crate::analysis::graph::Calls::of(self.env.macros()).into());
        }
        if self.cfg.verbose >= 1 && self.cfg.cache.enabled && !cacheable {
            crate::util::progress::note!(
                "satex: the kernel is not cached: {}",
                if truncated {
                    "latex.ltx was not read to the end"
                } else if preload_truncated {
                    "the preloaded format was cut short"
                } else {
                    "latex.ltx was interpreted only in part"
                }
            );
        }
        false
    }

    /// The keys a kernel cache is stored under beside its source and engine: the one every
    /// project shares, and this project's own for a kernel that read a file outside the TeX
    /// trees. Both hold the configuration it was interpreted under and the names the run had
    /// before it (a [`Sym`] made earlier must stay the same name after the install). The shared
    /// one of a stock kernel leaves out what only a document's run reads
    /// ([`crate::project::config::Config::kernel`]). A preloaded format keys both: a document
    /// starting from its own format cannot share a cache with one starting from the stock kernel.
    pub(super) fn kernel_keys(&self) -> [u64; 2] {
        use crate::caches::format::digest;
        let roots = self.cache_roots();
        let local = |p: &PathBuf| PathBuf::from(roots.canonical(&p.display().to_string()));
        let settings = self.cfg.interpretation(&local, self.out.plugins.shell_escape());
        let of = |c: &crate::project::config::Config| digest(serde_json::to_string(c).unwrap_or_default().as_bytes());
        let names = (0..self.out.interner.len())
            .fold(0, |h: u64, i| h.rotate_left(5) ^ digest(self.out.interner.name(Sym(i as u32)).as_bytes()));
        let mut own = of(&settings) ^ names;
        let shared = match self.out.plugins.preload.as_ref().and_then(|p| p.source.as_ref()) {
            Some(source) => {
                own ^= digest(roots.encode(&source.display().to_string()).as_bytes());
                if let Some(content) = crate::caches::format::content_hash(source) {
                    own ^= digest(&content.to_le_bytes());
                }
                own
            }
            None => of(&settings.kernel(self.checks_lookups())) ^ names,
        };
        [shared, own ^ digest(self.base.display().to_string().as_bytes()).rotate_left(1)]
    }

    /// A setting of `analysis`, by its name. The kernel's build runs under the defaults but for
    /// the ones it asks for here, which its cache names ([`Machine::unusual`]).
    #[inline]
    pub(crate) fn assumes<T>(&self, name: &'static str, of: fn(&crate::project::config::AnalysisConfig) -> T) -> T {
        if self.building_kernel {
            self.out.plugins.ask(name);
            return of(&self.base_cfg.analysis);
        }
        of(&self.cfg.analysis)
    }

    /// The first of the settings `asked` that is not the default here: a kernel whose build asked
    /// for no such setting is this run's too.
    fn unusual<'n>(&self, asked: &'n [String]) -> Option<&'n str> {
        let of = |c: &crate::project::config::AnalysisConfig| serde_json::to_value(c).unwrap_or_default();
        let (here, default) = (of(&self.base_cfg.analysis), of(&Default::default()));
        let usual = |name: &str| match name {
            crate::plugins::SHELL_ESCAPE => self.out.plugins.shell_escape() == Default::default(),
            _ => here.get(name).is_some_and(|value| default.get(name) == Some(value)),
        };
        asked.iter().map(String::as_str).find(|name| !usual(name))
    }

    /// The call graphs as a format hands them to the document: nothing ran yet.
    fn start_calls(&mut self, calls: Rc<crate::analysis::graph::Calls>) {
        (self.out.calls, self.out.observed) = (CallGraph::over(calls), CallGraph::default());
        self.out.graph.callees_forgotten();
    }

    /// Whether a kernel cache says all its build looked up: LuaTeX's own file searches are not among it.
    fn checks_lookups(&self) -> bool {
        self.out.plugins.engine != crate::project::config::Engine::LuaTeX
    }

    /// The kernel cache this run may install and the key it has: one whose every file lookup
    /// finds here what it found where the kernel was read.
    pub(super) fn load_format(&mut self, dir: &Path, source: &Path, keys: [u64; 2]) -> Result<(Format, u64), String> {
        let (roots, base) = (self.cache_roots(), self.base.clone());
        let mut miss = None;
        for key in keys {
            let loaded = Format::load(dir, source, self.out.plugins.engine.as_str(), key, &roots);
            // The project's own is keyed by every setting.
            let asked = loaded.as_ref().ok().filter(|_| key == keys[0]).and_then(|f| self.unusual(f.asked()));
            if let Some(name) = asked {
                miss = Some(format!("the cached kernel was read under another {name}"));
                continue;
            }
            let other = loaded.as_ref().ok().and_then(|format| {
                let mut all = format.lookups(&roots);
                all.find_map(|(name, kind, found)| {
                    let here = self.resolver.resolve(name, kind, &base);
                    let shown = |p: Option<PathBuf>| p.map_or("none".into(), |p| p.display().to_string());
                    (here != found).then(|| format!("{name} is {} here, {} in the cache", shown(here), shown(found)))
                })
            });
            match (loaded, other) {
                (Ok(format), None) => return Ok((format, key)),
                (Ok(_), Some(why)) => miss = Some(why),
                (Err(reason), _) => miss = miss.or(Some(reason)),
            }
        }
        Err(miss.unwrap_or_default())
    }

    /// Interpret the preamble a project dumps into its own format (what a `.fmt`
    /// built by `mylatexformat` holds), so its definitions are in place before the
    /// document is read. Returns whether it was cut short, leaving the format incomplete.
    /// The document that loads the package or class at `path` as any document does
    /// (`load.alone`): what the file expects first, a package under a class, then an empty
    /// body. `None` where the setting is empty, or the name does not find this very file.
    pub(super) fn document_around(&mut self, path: &Path, kind: LoadKind) -> Option<String> {
        let class = self.cfg.load.alone.clone();
        let name = path.file_stem().filter(|_| kind.is_package() || kind == LoadKind::Class)?.to_str()?.to_string();
        let found = self.resolver.resolve(&name, kind, &self.base.clone()).filter(|_| !class.is_empty())?;
        let same = |a: &Path, b: &Path| a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(a, b)| a == b);
        if !same(&found, path) {
            return None;
        }
        let mut text = self.expected(kind);
        if kind == LoadKind::Class {
            text.push_str(&format!("\\documentclass{{{name}}}\n"));
        } else {
            if !text.starts_with("\\documentclass") {
                text.insert_str(0, &format!("\\documentclass{{{class}}}\n"));
            }
            text.push_str(&format!("\\usepackage{{{name}}}\n"));
        }
        Some(text + "\\begin{document}\n\\end{document}\n")
    }

    /// What the file expects loaded before it (`load.expect`), as a document
    /// would write it: a class by `\documentclass` where the file is no
    /// document itself, the rest by `\RequirePackage`.
    pub(super) fn expected(&mut self, kind: LoadKind) -> String {
        let expect = self.cfg.load.expect.clone();
        let base = self.base.clone();
        let mut text = String::new();
        for name in &expect {
            let class = kind != LoadKind::Input
                && text.is_empty()
                && self.resolver.resolve(name, LoadKind::Class, &base).is_some();
            let command = if class { "documentclass" } else { "RequirePackage" };
            text.push_str(&format!("\\{command}{{{name}}}\n"));
        }
        text
    }

    /// [`Machine::expected`], read first.
    pub(super) fn push_expected(&mut self, kind: LoadKind) {
        let text = self.expected(kind);
        if text.is_empty() {
            return;
        }
        let id = self.register_file("<load.expect>".to_string(), LoadKind::Input);
        self.input.push(Frame::File {
            mouth: Rc::new(Mouth::file(&text, id)),
            package: None,
            depth: 0,
            conds: 0,
            eof_seen: false,
            ends_at: None,
            calls: 0,
        });
    }

    pub(super) fn run_preload(&mut self) -> bool {
        let Some(source) = self.out.plugins.preload.as_ref().and_then(|p| p.source.clone()) else {
            return false;
        };
        let Ok(text) = crate::project::overlay::read_bytes(&source).map(|b| crate::engine::source::decode(&b)) else {
            self.diagnose(
                Severity::Warning,
                "preload-unreadable",
                Span::default(),
                format!("cannot read {}", source.display()),
            );
            return false;
        };
        let text = crate::plugins::preload::dumped_part(&text).to_string();
        let id = self.register_file(source.display().to_string(), LoadKind::Input);
        // A run of its own: the preamble neither inherits the kernel's spent steps
        // nor leaves anything on the input stack for the document to read as its own.
        (self.out.steps, self.out.load_steps, self.out.served_steps) = (0, 0, 0);
        self.halted = false;
        self.input.push(Frame::Boundary);
        let base = self.input.len();
        self.input.push(Frame::File {
            mouth: Rc::new(Mouth::file(&text, id)),
            package: None,
            depth: 0,
            conds: 0,
            eof_seen: false,
            ends_at: None,
            calls: 0,
        });
        self.budget = Some(self.cfg.limits.format_steps);
        self.run();
        self.budget = None;
        while self.input.len() >= base {
            self.pop_frame();
        }
        if !self.halted {
            return false;
        }
        self.diagnose(
            Severity::Unsupported,
            "preload-truncated",
            Span::default(),
            format!("{} was not read to the end", source.display()),
        );
        true
    }

    pub(super) fn cache_dir(&self) -> Option<PathBuf> {
        if !self.cfg.cache.enabled {
            return None;
        }
        self.cfg.cache.dir.clone().or_else(format::default_cache_dir)
    }

    /// The table a LaTeX format hands to a document. A package or class
    /// read as the main file has `@` a letter, as `\usepackage` gives it.
    pub(super) fn format_catcodes(&self, kernel: &[(char, u8)]) -> CatcodeTable {
        let mut table = CatcodeTable::latex();
        table.apply(kernel);
        let package = self.out.files.get(self.out.main_file as usize).is_some_and(|f| f.kind.is_package());
        table.at_letter(self.cfg.at_letter || package);
        table
    }

    /// No format: the run starts from the engine's primitives, as `initex`
    /// does.  Only a format that was asked for and not found is reported.
    pub(super) fn run_without_format(&mut self) {
        if self.cfg.load.format {
            self.diagnose(
                Severity::Warning,
                "no-format",
                Span::default(),
                "no latex.ltx was found, only the engine's primitives are known".into(),
            );
        }
    }

    /// The kernel is not the user's code, so it contributes meanings but no
    /// findings.
    pub(super) fn forget_facts(&mut self) {
        // Definitions and uses belong to the kernel, not the document. Diagnostics
        // about how well it was read do not. The budget starts again for the document.
        self.halted = false;
        // A run that installs the kernel from its cache has not learnt the
        // counter namespace yet either. Both learn it the same way.
        self.counter_namespace = None;
        self.out.exhausted = false;
        (self.out.steps, self.out.load_steps, self.out.served_steps) = (0, 0, 0);
        // A cached kernel brings no charged lines: the guard starts as it does there.
        self.guard = LineGuard {
            tally: std::mem::take(&mut self.guard.tally),
            choices: std::mem::take(&mut self.guard.choices),
            ..Default::default()
        };
        self.settle_guard();
        // Steps of the kernel's: a build would otherwise leave the document's
        // loops open to the stall check a cached kernel leaves them closed to.
        self.region = Region::default();
        self.out.facts.defs.clear();
        self.out.facts.expansions.clear();
        self.color_specs = Default::default();
        self.out.facts.occurrences.clear();
        self.out.facts.loads.clear();
        self.out.facts.shapes.clear();
        self.call_shape = None;
        self.definition_sites = Default::default();
        self.recent_defs = Default::default();
        self.site_one_ofs = Default::default();
        self.keep_site_rests();
        self.expansion_sites = Default::default();
        // These name vertices of the kernel's graph, which is dropped: a cached kernel brings none.
        self.site_writes = Default::default();
        (self.written_lines, self.name_reads, self.key_names) = Default::default();
        // Its marks count the kernel's steps: the document's start from 0 again.
        self.loop_watch = Default::default();
        self.out.facts.spaces.clear();
        self.out.facts.kept_spaces.clear();
        self.out.facts.overfull.clear();
        self.out.facts.text = crate::analysis::facts::Text::default();
        self.out.font_states.truncate(1);
        self.font_watch = FontWatch::default();
        self.out.facts.conditionals.clear();
        self.cond_sites.clear();
        // What the kernel run left that a cached kernel does not bring:
        // visit counts, summaries, counters and the typed-name table (kept,
        // a built run forked 50x more than a cached one on the same document).
        self.call_runs = Default::default();
        (self.memos, self.memo_codes, self.memo_seen) = Default::default();
        *self.call_recs = Rc::default();
        self.set_memo_floor(None);
        self.scratch = Scratch::default();
        self.carried = Carried::default();
        self.unknown_chars.clear();
        (self.source_progress, self.lines_read) = (0, 0);
        // The counters names are made of, as a cached kernel leaves them.
        (self.digits_made, self.line_seq) = Default::default();
        self.own_files.clear();
        *self.hash_files.get_mut() = Default::default();
        self.last_file = None;
        self.join_commands.clear();
        self.join_hooks.clear();
        // Bound before any path parts, so every path has them.
        self.typed_syms = None;
        self.typed_syms();
        self.kind_constants = Default::default();
    }

    /// A package read and the same package replayed from its cache must
    /// leave the same state. The cache carries meanings, not the
    /// termination tables or site counts, so both forget those here, as
    /// the document start does for the kernel's ([`Machine::forget_facts`]).
    pub(crate) fn end_cacheable_load(&mut self) {
        self.cacheable_load = None;
        (self.guard.lines, self.guard.forks) = std::mem::take(&mut self.guard.held);
        self.settle_guard();
        #[cfg(test)]
        package_cache::note_load_end(&self.carried, self.guard.lines.len(), (self.line_seq, self.digits_made));
        self.leave_load();
    }

    /// Called before the site table is written without the log (a load ends, a replay
    /// brings its sites): a save of a site's first fields becomes one of the whole site,
    /// with the rest it had then, which is the one of its next whole save, else the one
    /// it has now. So a rerun still starts from every site as the command found it.
    pub(crate) fn keep_site_rests(&mut self) {
        let mut heads: LookupMap<(Span, Sym), Vec<usize>> = LookupMap::default();
        let whole = |undo: &mut Vec<Undo>, at: usize, rest: &Site| {
            if let Undo::Head(key, head) = undo[at] {
                undo[at] = Undo::Site(key, rest.with_head(head));
            }
        };
        for i in self.undo_kept.min(self.undo.len())..self.undo.len() {
            match &self.undo[i] {
                &Undo::Head(key, _) => heads.entry(key).or_default().push(i),
                Undo::Site(key, rest) => {
                    let (key, rest) = (*key, rest.clone());
                    for at in heads.remove(&key).unwrap_or_default() {
                        whole(&mut self.undo, at, &rest);
                    }
                }
                Undo::Count(..) => {}
            }
        }
        for (key, places) in heads {
            for at in places {
                let rest = self.expansion_sites.get(&key).cloned().unwrap_or(Site::fresh(0));
                whole(&mut self.undo, at, &rest);
            }
        }
        self.undo_kept = self.undo.len();
    }

    /// Every site as a first expansion finds it.
    pub(in crate::analysis) fn forget_site_rounds(&mut self) {
        self.keep_site_rests();
        self.expansion_sites.renew(|s| *s = Site::fresh(s.fact()));
    }

    /// What the end of a cacheable load leaves alike after a read and after a replay: also
    /// where a replayed segment spans a nested load's end.
    pub(crate) fn leave_load(&mut self) {
        self.drop_call_recs();
        self.forget_settled_calls();
        self.scratch = Scratch::default();
        // The places the run keeps of what it read last stand in the load's own call (its
        // options) after a read, and where they were after a replay: a later row is raised
        // at the call either way ([`Machine::raised_at`]).
        (self.project_site, self.project_call, self.typed_at, self.text_site, self.built_name) = Default::default();
        self.forget_site_rounds();
    }

    /// `\count5` and the rest: a register addressed by number keeps its value
    /// where a named one does, so a group undoes it the same way.
    pub fn register_sym(&mut self, kind: crate::engine::tex::RegKind, index: i64) -> Sym {
        self.out.interner.register(REGISTER, kind.as_str(), index)
    }

    /// Where a register name's value lives: `\countdef\x=20` makes `\x` another name
    /// for `\count20` (tex.web § 1224), so both read and write the same register.
    /// A `\chardef` constant and anything satex could not number keep their value on their own name.
    pub fn storage(&mut self, sym: Sym) -> Sym {
        match self.env.meaning(sym) {
            Meaning::Register(
                kind @ (crate::engine::tex::RegKind::Count
                | crate::engine::tex::RegKind::Dimen
                | crate::engine::tex::RegKind::Skip
                | crate::engine::tex::RegKind::MuSkip
                | crate::engine::tex::RegKind::Toks
                | crate::engine::tex::RegKind::Attribute),
                index,
            ) if index != crate::engine::tex::UNNUMBERED => self.register_sym(kind, i64::from(index)),
            _ => sym,
        }
    }
}
