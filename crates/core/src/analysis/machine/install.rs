//! Installing the run state: parameters, clock, output, kernel format, preloads.

use super::*;
use crate::analysis::facts::Code;

impl<'a> Machine<'a> {
    /// tex.web §§ 222-240: INITEX zeroes every parameter, glue and token list, then sets a few.
    pub(super) fn install_parameters(&mut self) {
        use crate::engine::builtins::Primitive as P;
        use crate::engine::value::Value;
        let engine = self.out.plugins.engine;
        let binary = self.resolver_mut().distribution().program(engine.as_str());
        let table = crate::engine::builtins::initial_meanings_of(&mut self.out.interner, engine, binary.as_deref());
        let assignable = self.assignable_math_modes();
        for (sym, meaning) in table {
            let zero = match meaning {
                // A range-checked parameter starts where the engine does, not always at zero.
                Meaning::Primitive(P::IntegerParameter) => {
                    let name = self.out.interner.name(sym);
                    Value::Int(
                        crate::engine::builtins::limit(name, engine, assignable)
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
                // LuaTeX manual, "Catcode tables": table 0 until one is selected.
                Meaning::Primitive(P::Lua(crate::engine::builtins::LuaOp::SelectCatcodes)) => Value::Int(0),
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
        self.set_engine(crate::engine::scan::MAG_SET, crate::engine::value::Value::Int(0), true);
        // The page builder's marks, as a page thrown out leaves them (`clear_engine`): else a package keyed on one
        // is read again only because the class before it threw out an empty page.
        for mark in ["page.built", "page.rule", "page.wait", "page.mark", "page.inserts"] {
            self.set_engine(mark, crate::engine::value::Value::Int(0), true);
        }
        if self.out.plugins.engine.has_luatex() {
            let version = self.release(crate::project::config::Engine::LuaTeX).version;
            let sym = self.intern("luatexversion");
            self.env.set_value(sym, crate::engine::value::Value::Int(version), true);
        }
    }

    /// LuaTeX's INITEX knows TeX's primitives and `\directlua`; the files of a format enable the rest (LuaTeX manual,
    /// "tex.enableprimitives"). Known from the start, latex.ltx enabled none, and the names luatexconfig.tex takes away
    /// after its use of them, `\outputmode` one, stayed away. Values stay with the names. With `lua.run`
    /// off nothing would enable them.
    fn hide_luatex_primitives(&mut self) {
        use crate::engine::builtins::{luatex_set, primitive_names};
        let names = primitive_names(self.out.plugins.engine).keys();
        for name in names.filter(|name| matches!(luatex_set(name), "etex" | "luatex")) {
            let sym = self.intern(name);
            if let Some(binding) = self.env.slot(sym).cloned() {
                self.env.set(sym, Binding { meaning: Meaning::Undefined, ..binding }, true);
            }
        }
    }

    /// tex.web § 241: `\year`, `\month`, `\day` and `\time` are set from the clock, which
    /// `\today` prints. `clock: unknown` leaves them unknown: a document may not rely on the
    /// date it is compiled at. Installed again once the format is in place: the kernel's clock
    /// reads are the kernel's, the document's first read is its own.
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
            Some(at) => self.text_tokens(&pdf_date(at), span),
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

    /// The parameters of an engine input's text ([`AMBIENT`]): each character's code, and the
    /// text's length and spaces. Installed once the format is in place, as the kernel cache is
    /// keyed on the names made before it ([`Machine::kernel_keys`]).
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
            let leaf = self.ambient_shape(name);
            self.env.set_value(
                leaf,
                shape.map_or(crate::engine::value::Value::Unknown, crate::engine::value::Value::Int),
                true,
            );
        }
    }

    /// The text of the engine input `name` ([`AMBIENT`]) at `span`, the meaning of a name no
    /// document spells. A recorded load tags each character with its place in the text
    /// ([`Span::TAG`]): a character is a parameter, read where the load looks at it
    /// ([`Machine::ambient_read`]) and filled in where it only stores it. Elsewhere the whole
    /// text is read.
    pub(crate) fn ambient_text(&mut self, name: &str, span: Span) -> Option<Vec<Token>> {
        let sym = self.intern(name);
        let source = AMBIENT.iter().position(|n| *n == name);
        let shape = self.ambient_shape(name);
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

    /// The parameter the shape of the ambient text `name` stands for.
    fn ambient_shape(&mut self, name: &str) -> Sym {
        self.intern(&format!("{name} shape"))
    }

    /// The parameter an ambient character's `tag` stands for: its code.
    pub(crate) fn ambient_leaf(&mut self, tag: u32) -> Sym {
        let i = tag as usize % AMBIENT_SPAN;
        self.intern(&format!("{} {i}", ambient_name(tag)))
    }

    /// An ambient character `t` is read. Moved along (a macro argument, a `\def` body, no
    /// delimiter of its category to meet), it depends only on the text's shape: its length and
    /// its spaces. Anything else looks at it. A call recorded around it keeps no effect: a replay
    /// would put another call's characters.
    pub(super) fn ambient_read(&mut self, t: Token) {
        let Some(tag) = t.span.tag() else { return };
        self.leak_call_recs();
        let moved = match (self.moving, t.tok) {
            (Some(cats), Tok::Chr(_, cat)) => cats & 1 << cat as u32 == 0 && self.env.symbolic(),
            _ => false,
        };
        let leaf = match moved {
            true => self.ambient_shape(ambient_name(tag)),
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

    /// The holes the ambient characters of `name`'s text make ([`Machine::keep_holes`]): an
    /// engine input's whole text is one hole of any length, else one hole per character.
    pub(crate) fn ambient_holes(&mut self, name: Sym) -> Vec<crate::engine::env::Hole> {
        use crate::engine::env::{Expr, Hole, Src};
        let Some(m) = self.env.peek(name.0).and_then(|b| b.meaning.as_macro()) else { return Vec::new() };
        let tags: Vec<(usize, u32)> =
            m.replacement_text.iter().enumerate().filter_map(|(i, t)| Some((i, t.span.tag()?))).collect();
        let mut holes = Vec::new();
        let mut k = 0;
        while let Some(&(at, tag)) = tags.get(k) {
            let source = ambient_name(tag);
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

    /// A read of the parameter `sym`. A clock read is noted ([`Machine::clock_read`]): a package
    /// cache keys it on the value, so a segment that read one date replays only at that date.
    pub(crate) fn note_clock(&mut self, sym: Sym, span: Span) {
        if CLOCK.iter().any(|(n, ..)| *n == self.out.interner.name(sym)) {
            self.clock_read(span);
        }
    }

    /// The clock was read: the document is analyzed as compiled now (or at the configured date),
    /// which [`Machine::say_clock`] says once.
    pub(crate) fn clock_read(&mut self, span: Span) {
        self.clock_read_at.get_or_insert(span);
    }

    /// The clock assumption, said once where the run ends, not while a kernel or package cache
    /// is built: those diagnostics are kept and replayed.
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
            Code::ClockAssumed,
            span,
            format!("the document is assumed to be compiled at {at} (`clock:` in satex.yaml sets or unsets the date)"),
        );
    }

    /// `\pdfcreationdate`: the date the job started at ([`Machine::install_clock`]). Assignments
    /// to `\year` and its like do not move it (pdfTeX manual).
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

    /// Whether `\creationdate` prints more than the date ([`Machine::xetex_date_overreads`]).
    pub(super) fn date_overreads(&mut self) -> bool {
        self.out.plugins.engine.includes(&crate::engine::engines::XETEX) && self.xetex_date_overreads()
    }

    /// When the file on disk at `path` was last written, kept with the caches as what the run read of the
    /// file. None where no time is known (a file under edit).
    pub(crate) fn file_time(&mut self, path: &std::path::Path) -> Option<time::OffsetDateTime> {
        self.note_dated(&path.display().to_string());
        crate::project::overlay::dated(path)
    }

    /// `\pdffilemoddate` of that file: its time in the zone the job runs in.
    pub(crate) fn file_date(&mut self, path: &std::path::Path) -> Option<String> {
        let at = self.file_time(path)?;
        Some(pdf_date(self.clock.map_or(at, |c| at.to_offset(c.offset()))))
    }

    /// A date of the form `\pdfcreationdate` gives, its digits unknown:
    /// fourteen digits, then one of the three zone forms.
    pub(crate) fn unknown_pdf_date(&mut self, span: Span) -> Vec<Token> {
        let unknown_digits = |n: usize| -> Vec<Token> {
            vec![Token::new(Tok::Chr(crate::engine::tex::UNKNOWN_DIGIT, Catcode::Other), span); n]
        };
        let mut out = self.text_tokens("D:", span);
        out.extend(unknown_digits("YYYYMMDDHHmmSS".len()));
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

    /// What the output target decides before the document is read: `\pdfoutput`, which every
    /// `\ifpdf` and driver test builds on.
    pub(super) fn install_output(&mut self) {
        let output = self.out.plugins.output;
        // INITEX starts at 0. A format's files, or the settings here, ask for PDF.
        let format = self.out.plugins.kernel != crate::plugins::Kernel::None;
        let value = crate::engine::value::Value::Int(if format { output.pdfoutput() } else { 0 });
        for name in ["pdfoutput", "outputmode"] {
            let sym = self.intern(name);
            if self.env.is_defined(sym) {
                self.env.set_value(sym, value.clone(), true);
            }
        }
    }

    /// Installs the kernel, from its cache or by reading it. `built`: the run before built and
    /// stored the kernel. Returns whether this one did: its names then hold the build's, which the
    /// A file found in the project's folder where every other project finds another of that name: a project may lie in
    /// a TeX tree (a package opened where it is installed).
    fn preferred(&self) -> Option<String> {
        let own = |(key, hit): (&(String, LoadKind), &Option<PathBuf>)| {
            let hit = hit.as_ref().filter(|hit| hit.starts_with(&self.base))?;
            let others = crate::caches::distribution::tex_file(&self.out.distribution.roots, &key.0);
            (others.as_ref() != Some(hit)).then(|| hit.display().to_string())
        };
        self.resolver.lookups().find_map(own)
    }

    /// cache left out in part ([`Format::compacted`]), so the caller starts over.
    pub(super) fn install_format(&mut self, built: Option<FormatInfo>, document: Option<&Path>) -> bool {
        // A ConTeXt run never reads a kernel file: its format builds on ConTeXt's own Lua layer,
        // which satex does not interpret. `none` asks for the same deliberately.
        let kernel = self.out.plugins.kernel;
        let Some(kernel_file) = kernel.source() else {
            if kernel == crate::plugins::Kernel::Context {
                self.unread_kernel();
                *self.catcodes = crate::engine::tex::CatcodeTable::context();
                self.diagnose(
                    Code::ContextKernel,
                    Span::default(),
                    "ConTeXt's kernel is not interpreted: what its commands do, what they store and set later, \
                     which characters are special and what the document defines are unknown here"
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
                // A format is dumped from the installation's file: a project's own `plain.tex` is a document, and TeX
                // never reads it for the format. Only without an installed one (the playground's files) the project's serves.
                let base = self.base.clone();
                let doc = document.and_then(|d| std::fs::canonicalize(d).ok());
                let installed = || crate::caches::distribution::tex_file(&self.out.distribution.roots, kernel_file);
                self.resolver.dev_file(kernel_file).or_else(installed).or_else(|| {
                    let local = self.resolver.resolve(kernel_file, LoadKind::Input, &base);
                    local.filter(|p| doc.is_none() || std::fs::canonicalize(p).ok() != doc)
                })
            })
            .flatten();
        let Some(source) = source else {
            self.run_without_format();
            return false;
        };
        let cache_dir = self.cache_dir();
        let roots = self.cache_roots();
        let engine = self.out.plugins.format_engine();
        let cache_file = |dir: &Path, key| crate::caches::format::cache_file(dir, &source, engine, key, &roots);

        // A missing or stale cache is rebuilt below. It is no finding about the document, only a
        // notice on stderr. One build at a time, across processes: runs that miss wait and read it.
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
            if cached.is_err() && self.cfg.cache.kernel_build {
                let target = cache_file(directory, keys[0]);
                building = crate::caches::format::building(&target);
                _building = Some(crate::util::lock(&building));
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
                    // Said at every verbosity: a rebuild costs minutes, so the run says why.
                    if self.cfg.cache.kernel_build {
                        let name = source.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                        crate::util::progress::step(&format!("building kernel cache from {name}"), &reason, "10–20 s");
                    }
                    rebuilt = Some(reason);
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
                        .collect::<HashMap<_, _>>()
                        .into();
                    self.wild = cached.wild().clone();
                    // What the kernel looked for and found: the run depends on it like on what it read, and the
                    // kernel's shipped files must ship these too (the playground's bundle).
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
                    self.out.format = Some(built.unwrap_or_else(|| FormatInfo {
                        source: source.display().to_string(),
                        definitions,
                        cached: true,
                        cache: Some(cache_file(directory, key).display().to_string()),
                        reached: 0,
                        lines: 0,
                        steps: 0,
                        fast: 0,
                        rebuilt: None,
                        definers,
                        catcodes: deltas,
                    }));
                    return false;
                }
            }
        }

        if !self.cfg.cache.kernel_build {
            // A cache that turns up later (a fetched bundle) is a change the run's own caches see.
            for file in cache_dir.iter().flat_map(|dir| keys.map(|key| cache_file(dir, key))) {
                crate::project::overlay::probed(&file);
            }
            self.without_kernel(&source, rebuilt.unwrap_or_default());
            return false;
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
        // The installation's own file for this engine's format reads the kernel. A bundle may lack it.
        let driver = (kernel.driver(self.out.plugins.engine))
            .and_then(|name| crate::caches::distribution::tex_file(&self.out.distribution.roots, name))
            .and_then(|path| {
                let bytes = crate::project::overlay::read_bytes(&path).ok()?;
                Some((path.display().to_string(), crate::engine::source::decode(&bytes)))
            });
        if driver.is_some() && self.cfg.lua.run && self.out.plugins.engine.has_luatex() {
            self.hide_luatex_primitives();
        }
        let below = self.input.len();
        let source_name = source.display().to_string();
        let (first, opening) = driver.as_ref().map_or((&source_name, &text), |(path, text)| (path, text));
        let id = self.register_file(first.clone(), LoadKind::Input);
        self.input.push(Frame::file(Mouth::file(opening, id)));
        // The kernel runs under its own configuration, the one its cache is keyed by. The preloaded
        // format below is the document's again.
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
        // The kernel's own frame stands on the driver's.
        self.format_progress = Some(self.input.len() - usize::from(driver.is_none()));
        let job_lists = self.lists_state();
        // The kernel's graph and call graphs are dropped below, cached or not: build only the vertices.
        self.building_kernel = true;
        self.record_nothing(true);
        self.run();
        self.building_kernel = false;
        self.record_nothing(false);
        (self.limits, self.cfg) = own;
        let read = self.out.plugins.take_asked();
        // A cut-short kernel leaves its files open: the format ends at the cut, and the document never
        // reads the rest of latex.ltx as its own text.
        while self.input.len() > below {
            self.pop_frame();
        }
        // tex.web § 1335: `\dump` ended the format's job, not the document's.
        let dumped = std::mem::take(&mut self.job_ended);
        let kernel_steps = self.out.steps;
        self.budget = None;
        // The kernel build has a clock of its own; the document's starts after it.
        self.started = std::time::Instant::now();
        self.format_progress = None;

        // Paths that end the job halt too (`end_with_the_job`): a dumped format is whole.
        let truncated = self.out.exhausted || self.halted && !dumped;
        // Stopped by anything but its own step budget (a newer text, time, memory): no job without
        // a loaded format (tex.web § 1337 `final_end`), else the document finds kernel names undefined.
        let stopped = truncated && kernel_steps < self.cfg.limits.format_steps;
        // A format that reached `\dump` was read to its end, also when it is a driver (`amstex.ini`) whose own lines
        // define nothing and only `\input` the files that do.
        let reached = match dumped {
            true => lines,
            false => {
                let id = self.out.files.iter().position(|f| f.path == source_name);
                self.out
                    .facts
                    .defs
                    .iter()
                    .filter(|def| Some(def.span.file as usize) == id)
                    .map(|def| def.span.line)
                    .max()
                    .unwrap_or(0)
            }
        };
        // latex.ltx's own loops set the codes it dumps: `^^@` 15, `^^L` and 1-31 active on
        // pdfTeX, the bytes 128-255 too, which utf8.def reads characters from. `load-unicode-data.tex`
        // sets the letters of an engine that reads Unicode: what differs from the table's own is few.
        let kernel = self.catcodes.diff(&plain);
        *self.catcodes = self.format_catcodes(&kernel);
        let preload_truncated = self.run_preload();
        let sites: Vec<(u32, u16, u32, u32)> = {
            let mut seen: HashMap<Sym, Span> = HashMap::default();
            for def in &self.out.facts.defs {
                seen.insert(def.name, def.span);
            }
            self.out.kernel_sites = seen.clone().into();
            // By name: a map's order follows the order of the definitions, which is no part of the kernel.
            let mut sites: Vec<_> = seen.into_iter().map(|(sym, at)| (sym.0, at.file, at.line, at.col)).collect();
            sites.sort_unstable();
            sites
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
            let mut message = format!("{} was not read to the end", source.display());
            if stopped {
                message += ": the document itself is not analyzed";
                crate::project::config::warn(format!("satex: warning: {message}"));
            }
            self.diagnose(Code::FormatTruncated, Span::default(), message);
        } else if !format.complete() {
            self.diagnose(
                Code::FormatIncomplete,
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
        // Nor lists: the job starts on the empty page a loaded format starts on.
        self.set_lists_state(job_lists);
        // The kernel stops at `\dump` inside its own `\input` call: leaving
        // it set would date `\everyjob`'s messages to latex.ltx.
        self.file_call = None;
        self.file_calls.clear();

        // LuaTeX dumps no Lua state: a job starts fresh, and `\everyjob` reruns `ltluatex`, luaotfload
        // and expl3's Lua (LuaTeX manual, "Lua general"). So the cache loses nothing.
        crate::plugins::lua::fresh(self);
        // A kernel the stack cut is this build's, not the kernel's.
        let cacheable = self.cfg.cache.enabled
            && !(truncated || preload_truncated || self.stack_cut || self.kernel_lacks)
            && complete;
        // Every file the kernel read, in order, minus the document: installing the cache hands out the
        // same file numbers its spans carry.
        let files: Vec<(String, LoadKind)> =
            self.out.files.iter().skip(1).map(|file| (file.path.clone(), file.kind)).collect();
        // a file that changed while the run read it: what the run built is no cache of either text
        let still = |f: &(String, LoadKind)| self.read_marks.get(&f.0).is_none_or(|then| then.stands(Path::new(&f.0)));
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
        let own = captured.as_ref().and_then(|c| match c.foreign().map(str::to_string).or_else(|| self.preferred()) {
            Some(file) => Some(format!("it read {file}, which other projects do not find")),
            None => self.unusual(&read).map(|name| format!("it was read under another {name}")),
        });
        if let Some(why) = own.as_ref().filter(|_| self.cfg.verbose >= 1) {
            crate::util::progress::note!("satex: only this project uses this kernel cache: {why}");
        }
        let preload_key = keys[usize::from(own.is_some() || captured.is_none())];
        if let (Some(format), Some(dir)) = (&mut self.out.format, &cache_dir) {
            format.cache = Some(cache_file(dir, preload_key).display().to_string());
        }
        // A run that built the kernel starts over from its cache, and one that keeps none goes on from
        // the captured format. A cache never changes an answer: cold, warm and uncached runs start the
        // document from the same state.
        if let Some(captured) = captured {
            if let (true, true, Some(directory)) = (cacheable, built.is_none(), &cache_dir)
                && let Some(small) = captured.compacted(named)
            {
                let (engine, bound) = (self.out.plugins.format_engine(), self.cfg.eviction());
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

    /// The keys a kernel cache is stored under, beside its source and engine: the shared one, or
    /// this project's own for a kernel that read a file outside the TeX trees. Both hold the
    /// configuration it was read under and the names made before it (a [`Sym`] must keep its name
    /// across the install). A stock kernel's shared key leaves out what only a document reads
    /// ([`crate::project::config::Config::kernel`]). A preloaded format keys both, so a document
    /// starting from its own format never shares a cache with the stock kernel.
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

    /// A setting of `analysis`, by name. The kernel build runs under the defaults but for the ones
    /// it asks for, which its cache names ([`Machine::unusual`]).
    #[inline]
    pub(crate) fn assumes<T>(&self, name: &'static str, of: fn(&crate::project::config::AnalysisConfig) -> T) -> T {
        if self.building_kernel {
            self.out.plugins.ask(name);
            return of(&self.base_cfg.analysis);
        }
        of(&self.cfg.analysis)
    }

    /// The first of the settings `asked` that is not the default here. A kernel whose build asked
    /// for none is this run's too.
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
        (self.out.calls, self.out.observed) = (CallGraph::over(calls).into(), Default::default());
        self.out.graph.callees_forgotten();
    }

    /// Whether a kernel cache says all its build looked up: LuaTeX's own file searches are not among it.
    fn checks_lookups(&self) -> bool {
        self.out.plugins.engine.props().lua.is_none()
    }

    /// The kernel cache this run may install and the key it has: one whose every file lookup
    /// finds here what it found where the kernel was read.
    pub(super) fn load_format(&mut self, dir: &Path, source: &Path, keys: [u64; 2]) -> Result<(Format, u64), String> {
        let (roots, base) = (self.cache_roots(), self.base.clone());
        let mut miss = None;
        for key in keys {
            let loaded = Format::load(dir, source, self.out.plugins.format_engine(), key, &roots);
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

    /// Interprets the preamble a project dumps into its own format (a `.fmt` built by
    /// `mylatexformat`), so its definitions are in place before the document is read. Returns
    /// whether it was cut short, leaving the format incomplete.
    /// The document that loads the package or class `named`, read from `path` (`load.alone`):
    /// what the file expects first, a package under a class, then an empty body. `None` where the
    /// setting is empty or the name finds no such file.
    pub(super) fn document_around(&mut self, named: &Path, path: &Path, kind: LoadKind) -> Option<String> {
        let class = self.cfg.load.alone.clone();
        let name = named.file_stem().filter(|_| kind.is_package() || kind == LoadKind::Class)?.to_str()?.to_string();
        let found = self.resolver.resolve(&name, kind, &self.base.clone()).filter(|_| !class.is_empty())?;
        if !crate::project::paths::same_file(&found, path) {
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

    /// The document around `code` where that is no document of its own (a chapter): what stands before it and after it,
    /// under the class `load.alone`. LaTeX says which commands belong above `\begin{document}` (`\@preamblecmds`): a file
    /// that uses one is a part of the preamble. `None` for a document, a file of plain TeX or another format, and one
    /// that is not named as TeX's text files are. Where the text does not say which files it reads, a run without that
    /// document does ([`Machine::reads_document`]).
    pub(super) fn body_around(
        &mut self,
        source: &str,
        code: &str,
        path: Option<&Path>,
        kind: LoadKind,
    ) -> Option<(String, String)> {
        use crate::plugins::{Kernel, code_words, discovery};
        let plugins = &self.out.plugins;
        let class = self.cfg.load.alone.clone();
        let named = path.map(|p| p.extension().is_none() || self.cfg.load.may_be_source(p))?;
        if !named
            || kind != LoadKind::Input
            || self.out.literate.is_some()
            || self.out.format.is_none()
            || plugins.kernel != Kernel::Latex
            || plugins.preload.is_some()
            || !self.cfg.load.classes
            || class.is_empty()
            || code.trim().is_empty()
            || discovery::opens_document(code)
        {
            return None;
        }
        let (named, built) = Kernel::look_up_job(code, &self.base);
        if named.is_some() || built && Self::reads_document(source, path, self.base_cfg) {
            return None;
        }
        self.resolver.resolve(&class, LoadKind::Class, &self.base.clone())?;
        let mut before = self.expected(LoadKind::Package);
        if !before.starts_with("\\documentclass") {
            before.insert_str(0, &format!("\\documentclass{{{class}}}\n"));
        }
        let words = code_words(code);
        let only = self.out.interner.lookup("@preamblecmds").and_then(|sym| self.env.slot(sym)?.meaning.as_macro());
        let only = only.is_some_and(|list| {
            let names = list.replacement_text.iter().filter_map(|t| t.cs()).map(|sym| self.name(sym));
            names.filter(|name| *name != "do").any(|name| words.iter().any(|(word, _)| *word == name))
        });
        let name = path?.file_name()?.to_string_lossy();
        let part = if only { "preamble" } else { "body" };
        let message = format!(
            "`{name}` has no `\\documentclass`, and no document that reads it was found: it is read in the {part} of a \
             document of class `{class}`, and what the real preamble loads and defines is not known"
        );
        let whole = Span::new(self.out.main_file, 1, 1);
        self.diagnose(Code::PreambleUnknown, whole, message);
        let (open, close) = ("\\begin{document}\n", "\\end{document}\n");
        Some(match only {
            true => (before, format!("{open}{close}")),
            false => (before + open, close.to_string()),
        })
    }

    /// What the file expects loaded first (`load.expect`), as a document writes it: a class by
    /// `\documentclass` where the file is no document, else `\RequirePackage`.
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
        self.input.push(Frame::file(Mouth::file(&text, id)));
    }

    pub(super) fn run_preload(&mut self) -> bool {
        let Some(source) = self.out.plugins.preload.as_ref().and_then(|p| p.source.clone()) else {
            return false;
        };
        let Ok(text) = crate::project::overlay::read_bytes(&source).map(|b| crate::engine::source::decode(&b)) else {
            self.diagnose(Code::PreloadUnreadable, Span::default(), format!("cannot read {}", source.display()));
            return false;
        };
        let text = crate::plugins::preload::dumped_part(&text).to_string();
        let id = self.register_file(source.display().to_string(), LoadKind::Input);
        // A run of its own: the preamble inherits neither the kernel's spent steps nor input-stack leftovers.
        self.rebase_steps(0);
        (self.out.load_steps, self.out.served_steps) = (0, 0);
        self.halted = false;
        self.input.push(Frame::Boundary);
        let base = self.input.len();
        self.input.push(Frame::file(Mouth::file(&text, id)));
        self.budget = Some(self.cfg.limits.format_steps);
        self.run();
        self.budget = None;
        while self.input.len() >= base {
            self.pop_frame();
        }
        if !self.halted {
            return false;
        }
        self.diagnose(Code::PreloadTruncated, Span::default(), format!("{} was not read to the end", source.display()));
        true
    }

    pub(super) fn cache_dir(&self) -> Option<PathBuf> {
        crate::caches::format::enabled_cache_dir(&self.cfg)
    }

    /// The table a LaTeX format hands a document. A package or class read as the main file has `@`
    /// a letter, as `\usepackage` gives it.
    pub(super) fn format_catcodes(&self, kernel: &[(char, u8)]) -> CatcodeTable {
        let mut table = CatcodeTable::latex();
        table.apply(kernel);
        let package = self.out.files.get(self.out.main_file as usize).is_some_and(|f| f.kind.is_package());
        table.at_letter(self.cfg.at_letter || package);
        table
    }

    /// A kernel satex does not read may define any name, so none is undefined, and choose any font.
    fn unread_kernel(&mut self) {
        self.wild = Wild::any();
        self.set_engine("font", crate::engine::value::Value::Unknown, true);
    }

    /// A kernel neither cached nor built (`cache.kernel_build` off): the run starts from the engine's
    /// primitives under the table a format hands on, and every other name may have any meaning, as
    /// the kernel may have defined it. No name is then undefined, so none is reported so.
    fn without_kernel(&mut self, source: &Path, why: String) {
        self.unread_kernel();
        *self.catcodes = self.format_catcodes(&[]);
        let name = source.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let message =
            format!("{name} is not cached here ({why}) and this run builds none: what its commands do is unknown");
        self.diagnose(Code::KernelNotCached, Span::default(), message);
    }

    /// No format: the run starts from the engine's primitives, as `initex` does. Only a requested
    /// format that is not found is reported.
    pub(super) fn run_without_format(&mut self) {
        if self.cfg.load.format {
            self.diagnose(
                Code::NoFormat,
                Span::default(),
                "no latex.ltx was found, only the engine's primitives are known".into(),
            );
        }
    }

    /// The kernel is not the user's code, so it contributes meanings but no
    /// findings.
    pub(super) fn forget_facts(&mut self) {
        // Definitions and uses belong to the kernel, but diagnostics about its reading do not. The
        // budget restarts for the document.
        self.halted = false;
        self.out.exhausted = false;
        self.rebase_steps(0);
        (self.out.load_steps, self.out.served_steps) = (0, 0);
        // A cached kernel brings no charged lines: the guard starts as it does there.
        self.guard = LineGuard {
            tally: std::mem::take(&mut self.guard.tally),
            choices: std::mem::take(&mut self.guard.choices),
            ..Default::default()
        };
        self.settle_guard();
        // Kernel steps are dropped, else a built kernel leaves the document's loops open to the stall
        // check that a cached kernel closes.
        self.region = Region::default();
        self.out.facts.defs.clear();
        self.out.facts.expansions.clear();
        self.color_specs = Default::default();
        self.out.facts.occurrences.clear();
        self.out.facts.loads.clear();
        self.out.facts.shapes.clear();
        self.call_shape = None;
        self.definition_sites = Default::default();
        self.site_one_ofs = Default::default();
        self.keep_site_rests();
        self.expansion_sites = Default::default();
        // These name vertices of the kernel's graph, which is dropped: a cached kernel brings none.
        self.site_writes = Default::default();
        (self.written_lines, self.name_reads, self.key_names) = Default::default();
        // Its marks count the kernel's steps: the document's start from 0 again.
        self.loop_watch = Default::default();
        self.out.facts.spaces = Default::default();
        self.out.facts.kept_spaces = Default::default();
        self.out.facts.overfull.clear();
        self.out.facts.text = Default::default();
        self.out.font_states.truncate(1);
        self.font_watch = FontWatch::default();
        self.out.facts.conditionals.clear();
        self.cond_sites.clear();
        // What a kernel build leaves that a cached kernel does not bring: visit counts, summaries,
        // counters and the typed-name table (kept: a built run forked 50x more than a cached one).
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

    /// A package read and the same package replayed from its cache must leave the same state. The
    /// cache carries meanings only, not termination tables or site counts, so both forget those
    /// here, as the document start does ([`Machine::forget_facts`]).
    pub(crate) fn end_cacheable_load(&mut self) {
        self.cacheable_load = None;
        (self.guard.lines, self.guard.forks) = std::mem::take(&mut self.guard.held);
        self.settle_guard();
        #[cfg(test)]
        package_cache::note_load_end(&self.carried, self.guard.lines.len(), (self.line_seq, self.digits_made));
        self.leave_load();
    }

    /// Called before the site table is written without the log (a load ends, a replay brings its
    /// sites). A site's first field save becomes a save of the whole site, with the rest it had
    /// then. So a rerun starts from every site as the command found it.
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

    /// What a cacheable load's end leaves alike after a read and a replay, also where a replayed
    /// segment spans a nested load's end.
    pub(crate) fn leave_load(&mut self) {
        self.drop_call_recs();
        self.forget_settled_calls();
        // When each definition was last made again stays: a run that rejoins the last one asks it of rows from before.
        let defs_made = std::mem::take(&mut self.scratch.defs_made);
        self.scratch = Scratch { defs_made, ..Scratch::default() };
        // The last-read places stand in the load's own call (its options), after a read and a replay
        // alike: a later row is raised at the call either way ([`Machine::raised_at`]).
        (self.project_site, self.project_call, self.typed_at, self.text_site, self.built_name) = Default::default();
        self.forget_site_rounds();
    }

    /// `\count5` and the rest: a register addressed by number keeps its value where a named one
    /// does, so a group undoes it alike.
    pub fn register_sym(&mut self, kind: crate::engine::tex::RegKind, index: i64) -> Sym {
        self.out.interner.register(REGISTER, kind.as_str(), index)
    }

    /// Where a register name's value lives: `\countdef\x=20` makes `\x` another name for `\count20`
    /// (tex.web § 1224), and an allocated register satex has no number for a slot its names share. A `\chardef`
    /// constant and any other unnumbered register keep their value on their own name.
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
            ) => match index {
                crate::engine::tex::UNNUMBERED => match self.register_cell(sym) {
                    Some(cell) => cell,
                    None => {
                        self.sync_shared(sym, kind);
                        sym
                    }
                },
                _ => self.register_sym(kind, i64::from(index)),
            },
            _ => sym,
        }
    }
}

/// pdfTeX manual: a date is `D:YYYYMMDDHHmmSS` followed by `Z` or `±HH'mm'`.
fn pdf_date(at: time::OffsetDateTime) -> String {
    let (h, m, _) = at.offset().as_hms();
    let zone = match (h, m) {
        (0, 0) => "Z".to_string(),
        _ => format!("{}{:02}'{:02}'", if h < 0 || m < 0 { '-' } else { '+' }, h.abs(), m.abs()),
    };
    let (date, time) = (at.date(), at.time());
    let (y, mo, d) = (date.year(), u8::from(date.month()), date.day());
    format!("D:{y:04}{mo:02}{d:02}{:02}{:02}{:02}{zone}", time.hour(), time.minute(), time.second())
}
