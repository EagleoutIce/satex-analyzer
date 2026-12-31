//! Loading files, end of input and end of job.

use super::*;
use crate::analysis::facts::Code;
use crate::engine::source::{DEFAULT_ENCODING, Foreign};
use crate::engine::value::Value;
use crate::util::ends::Ends as _;

impl<'a> Machine<'a> {
    pub(crate) fn note_read_file(&mut self, path: &Path) {
        let path = path.display().to_string();
        self.note_opened(&path);
        self.register_file(path, LoadKind::Input);
    }

    pub(crate) fn file_index(&self, path: &str) -> Option<usize> {
        if self.file_ids.len() == self.out.files.len() {
            return self.file_ids.get(Path::new(path)).copied();
        }
        self.out.files.iter().position(|f| Path::new(&f.path) == Path::new(path))
    }

    pub(super) fn read_by(&mut self, readers: &[(crate::engine::tex::Meaning, LoadKind)]) {
        for reader in readers {
            if !self.readers.contains(reader) {
                Rc::make_mut(&mut self.readers).push(reader.clone());
            }
        }
    }

    pub(crate) fn capturing_package(&self) -> bool {
        self.package_capture.is_some()
    }

    /// A file the build writes is numbered where a run first looks for it, there or not. Otherwise
    /// the run that finds the first `.aux` numbers later files unlike the run before, and their
    /// states do not compare.
    pub(crate) fn number_sought(&mut self, path: &std::path::Path) {
        // Not from a package's file, whose load misses names by the hundred: replayed from cache it
        // looks for none, and cold and warm runs would number apart.
        let own = self.package().is_none() && self.cfg.load.named_after_source(path);
        if !super::IN_BUILD.get() || !(self.cfg.load.is_build_file(path) || own) {
            return;
        }
        let known = self.out.files.len();
        let file = usize::from(self.register_file(path.display().to_string(), LoadKind::Input));
        if file >= known {
            self.out.files[file].sought = true;
        }
    }

    pub(crate) fn first_read(&mut self, file: FileId, known: usize) -> bool {
        let info = &mut self.out.files[usize::from(file)];
        std::mem::take(&mut info.sought) || usize::from(file) >= known
    }

    pub fn register_file(&mut self, path: String, kind: LoadKind) -> FileId {
        let path = if cfg!(windows) { path.replace('\\', "/") } else { path };
        let path = match path.contains("//") {
            true => std::path::Path::new(&path).components().collect::<PathBuf>().to_string_lossy().into_owned(),
            false => path,
        };
        let same = |a: &Path, b: &Path| a.file_name() == b.file_name() && crate::project::paths::same_file(a, b);
        let path = match self.out.files.get(usize::from(self.out.main_file)) {
            Some(main) if self.alone.is_some() && same(Path::new(&main.path), Path::new(&path)) => main.path.clone(),
            _ => path,
        };
        if self.file_ids.len() != self.out.files.len() {
            self.file_ids.clear();
            for (i, f) in self.out.files.iter().enumerate() {
                self.file_ids.entry(PathBuf::from(&f.path)).or_insert(i);
            }
        }
        if let Some(i) = self.file_index(&path) {
            // `\IfFileExists` uses `\openin` on older kernels, so the file may be open before its
            // load.
            let known = &mut self.out.files[i].kind;
            if *known == LoadKind::Input && kind.is_package() {
                *known = kind;
                self.out.files[i].authored = false;
            }
            return i as FileId;
        }
        // A name starting with U+0002 is a text of satex's own, not a file.
        if self.cfg.verbose >= 1 && !path.starts_with('\u{2}') {
            crate::util::progress::note!("satex: reading {path}");
        }
        let mut short = self.own_name(&path);
        let named = |f: &FileInfo| f.short == short;
        if self.out.files.iter().any(named) {
            for other in self.out.files.iter_mut().filter(|f| named(f)) {
                other.short = qualified_name(&other.path);
            }
            short = qualified_name(&path);
        }
        self.file_ids.insert(PathBuf::from(&path), self.out.files.len());
        self.read_marks.entry(path.clone()).or_insert_with(|| crate::caches::distribution::Mark::of(Path::new(&path)));
        self.out.files.push(FileInfo {
            path,
            kind,
            short,
            built: false,
            sought: false,
            authored: false,
            below: Default::default(),
        });
        self.out.entry.push(None);
        (self.out.files.len() - 1) as FileId
    }

    /// Left registered, the next read would record them as known before it.
    pub(super) fn forget_files(&mut self, len: usize) {
        for file in self.out.files.split_off(len) {
            self.file_ids.remove(Path::new(&file.path));
            let short = self.own_name(&file.path);
            let mut alike = self.out.files.iter().enumerate().filter(|(_, f)| self.own_name(&f.path) == short);
            if let (Some((i, _)), None) = (alike.next(), alike.next()) {
                self.out.files[i].short = short;
            }
        }
        self.out.entry.truncate(len);
        let (names, own) = self.hash_files.get_mut();
        names.truncate(len);
        own.truncate(len);
    }

    /// XeTeX reads other characters for bytes that are no UTF-8, LuaTeX stops with "String contains
    /// an invalid utf-8 sequence".
    pub(super) fn note_invalid(
        &mut self,
        name: &str,
        crate::engine::source::Invalid { bytes, line, col }: crate::engine::source::Invalid,
        file: Option<FileId>,
        call: Span,
    ) {
        let (severity, then) = match self.out.plugins.engine.has_luatex() {
            true => (Severity::Unsupported, "which luatex stops on. Read as XeTeX reads them"),
            false => (Severity::Warning, "which xetex replaces by U+FFFD"),
        };
        let at = file.filter(|&f| self.own_file(f)).map_or(call, |file| Span { file, line, col });
        let message = format!("{name} holds bytes that are not UTF-8 ({bytes}), {then}");
        self.diagnose_as(severity, Code::InvalidUtf8, at, message);
    }

    pub(crate) fn read_foreign(&mut self, how: Foreign, every: bool, by: Sym, span: Span) {
        self.env.effective += 1;
        self.side_effects += 1;
        let mut changed = false;
        for frame in self.input.iter_mut().rev() {
            if let Frame::File { mouth, .. } = frame {
                changed |= Rc::make_mut(mouth).read_as(how);
                if !every {
                    break;
                }
            }
        }
        if changed {
            self.note_gap(Code::ForeignInput, by, span);
        }
    }

    fn opened_as(&mut self) -> Vec<(Foreign, &'static str)> {
        if !self.out.plugins.engine.has_xetex() {
            return Vec::new();
        }
        let quiet = self.env.watch_quiet(true);
        let encoding = match self.engine_value(DEFAULT_ENCODING) {
            Value::Int(0) => None,
            Value::Unknown if !self.engine_value_set(DEFAULT_ENCODING) => None,
            Value::Int(1) => Some(Foreign::Bytes),
            _ => Some(Foreign::Any),
        };
        let how = [(encoding, "XeTeXdefaultencoding"), (self.normalization(), "XeTeXinputnormalization")];
        self.env.watch_quiet(quiet);
        how.into_iter().filter_map(|(how, by)| Some((how?, by))).collect()
    }

    pub(crate) fn opened_text(&mut self, mut text: String, span: Span) -> String {
        for (how, by) in self.opened_as() {
            if let Some(blurred) = how.blur(&text.chars().collect::<Vec<_>>()) {
                text = blurred.into_iter().collect();
                let by = self.intern(by);
                self.note_gap(Code::ForeignInput, by, span);
            }
        }
        text
    }

    pub(crate) fn normalization(&mut self) -> Option<Foreign> {
        match self.int_parameter("XeTeXinputnormalization") {
            Some(0) => None,
            Some(1) => Some(Foreign::Composed),
            _ => Some(Foreign::Normalized),
        }
    }

    fn own_name(&self, path: &str) -> String {
        let below = Path::new(path).strip_prefix(&self.base).ok().filter(|r| r.components().count() > 1);
        below.and_then(Path::to_str).unwrap_or_else(|| base_name(path)).to_string()
    }

    /// latex.ltx loads packages and classes through `\input` too (ltclass.dtx).
    pub fn load(&mut self, name: &str, kind: LoadKind, span: Span, options: Vec<String>, required: Option<String>) {
        let copied = self.rehearsable();
        // Read next, it stands on one path, where it may be cached or served. A run with Lua is then
        // taken over by its copy, as the Lua it runs is not cheap enough to run twice.
        if (copied && self.lua.live() || self.beside_paths()) && self.at_command() {
            self.asked_load = Some(Box::new((name.to_string(), kind, span, options, required)));
            return;
        }
        let copy = copied.then(|| self.copied());
        let asked = copy.is_some().then(|| (name.to_string(), kind, span, options.clone(), required.clone()));
        self.load_file(name, kind, span, options, required);
        if let (Some(copy), Some(asked)) = (copy, asked) {
            self.keep_rehearsal(copy, asked, false);
        }
    }

    pub(super) fn load_file(
        &mut self,
        name: &str,
        kind: LoadKind,
        span: Span,
        options: Vec<String>,
        required: Option<String>,
    ) {
        let (name, directory, kind, options) = self.kernel_file(name.trim(), kind, options);
        let name = name.as_str();
        let search = format!("{directory}{name}");
        let span = self.naming_place(name).or_else(|| self.asking_place(span)).unwrap_or(span);
        let follow = match kind {
            _ if self.building_kernel => true,
            LoadKind::Package | LoadKind::Inherited => self.cfg.load.packages,
            LoadKind::Class => self.cfg.load.classes,
            // `load.inputs: false` leaves the document's files unread, never what library code
            // reads from the installation.
            _ => self.cfg.load.inputs || self.reading_format() || self.installed(&search, kind),
        };
        let (by, depth) = self.requester(kind);
        let mut status = if !follow {
            LoadStatus::NotFollowed
        } else if self.cfg.load.skip.iter().any(|p| p == name) {
            LoadStatus::Skipped
        } else if self.file_depth >= self.cfg.limits.file_depth {
            self.limit_reached("file_depth", span);
            LoadStatus::TooDeep
        } else {
            LoadStatus::NotFound
        };
        // web2c's `\input |"cmd"` reads what a program prints, which is unknown.
        let command = name.strip_prefix('|').filter(|_| kind == LoadKind::Input);
        if let Some(command) = command {
            self.program(command, "|", span);
        }
        let piped = status == LoadStatus::NotFound && command.is_some();
        let resolved = if status == LoadStatus::NotFound && !piped {
            let base = self.base.clone();
            self.early_tool_file(name);
            let own = match self.building_kernel {
                true => self.out.plugins.kernel.source().filter(|k| *k == name || k.strip_suffix(".tex") == Some(name)),
                false => None,
            };
            let installed = |name: &str| crate::caches::distribution::tex_file(&self.out.distribution.roots, name);
            let mut found = own.and_then(|own| self.resolver.dev_file(own).or_else(|| installed(own)));
            found = found.or_else(|| self.resolver.resolve(&search, kind, &base));
            if found.is_none() && search != name {
                found = self.resolver.resolve(name, kind, &base);
            }
            let main = Path::new(self.out.file_name(self.out.main_file));
            if self.building_kernel && found.as_deref().is_some_and(|p| crate::project::paths::same_file(p, main)) {
                found = installed(&format!("{name}.tex")).or_else(|| installed(name));
            }
            found.filter(|path| !self.elsewhere(path))
        } else {
            None
        };
        // tex.web § 537.
        let written = match self.written_text(&search).filter(|_| status == LoadStatus::NotFound && !piped) {
            Some(None) if resolved.is_none() && self.engine_int(&format!("written.{name}")) != Some(1) => {
                self.read_outside = true;
                self.output_anew(Self::output_name(&search), None);
                Some(format!("{}\n", crate::engine::tex::UNKNOWN_ANY))
            }
            text => text.flatten(),
        };
        let written = match piped {
            true => {
                self.read_outside = true;
                Some(format!("{}\n", crate::engine::tex::UNKNOWN_ANY))
            }
            false => written,
        };
        if written.is_some()
            && let Some((file, _)) = self.entry_in(&self.outputs, &search)
        {
            crate::analysis::observe::read_back(self, &file);
        }
        let resolved = match (&written, resolved) {
            (Some(_), None) => Some(self.base.join(&search)),
            (_, found) => found,
        };
        if resolved.is_none() && status == LoadStatus::NotFound {
            if let Some(found_name) = self.resolver.case_mismatch(&search, kind, &self.base) {
                let on_disk = self.intern(&found_name);
                status = LoadStatus::CaseMismatch { on_disk };
            } else if self.engine_int(&format!("written.{name}")) == Some(1) {
                status = LoadStatus::NotFollowed;
            }
        }

        let product = (resolved.as_ref().filter(|_| written.is_none()))
            .and_then(|path| self.resolver.product(&search, kind, path).cloned());
        let written = written.or_else(|| product.as_ref().map(|p| p.text.clone()));
        let mut invalid = None;
        let source =
            resolved.as_ref().filter(|_| written.is_none()).and_then(|path| match crate::project::overlay::read_bytes(
                path,
            ) {
                Ok(bytes) => {
                    let (text, bad) = crate::project::overlay::decode(path, &bytes);
                    invalid = bad;
                    Some(text)
                }
                Err(why) => {
                    status = LoadStatus::Unreadable;
                    // Said here, not at the end: what errs after this load may follow from it, class or package too.
                    let text =
                        format!("{name} exists but is not read ({why}): what it defines and typesets is missing");
                    self.diagnose(Code::FileNotRead, span, text);
                    None
                }
            });
        let site = by.unwrap_or_else(|| self.intern(name));
        let mut ends_at = None;
        let source = source.or(written).map(|text| {
            if texts_of(&text).len() > 1 {
                ends_at = Some(self.source_progress + text.chars().count() as u64 + 1);
            }
            self.pick_text(site, span, text)
        });
        if source.is_some() {
            status = LoadStatus::Read;
        }
        self.note_unresolved(name, kind, status, span);
        if kind.is_package() {
            Rc::make_mut(&mut self.loaded).push(name.to_string());
            for option in &options {
                let key = option.split('=').next().unwrap_or(option).trim().to_string();
                self.occurrence(OccKind::PassedOption, key, Some(name.to_string()), span);
            }
        }
        let known = self.out.files.len();
        let file = resolved.as_ref().map(|path| {
            let display = path.display().to_string();
            self.register_file(display, kind)
        });
        if let Some(f) = file.filter(|&f| self.first_read(f, known)).map(usize::from) {
            let tool = self.outputs.contains_key(ANY_OUTPUT) && !self.project_file(span.file);
            self.out.files[f].built = self.written_named(&search).is_some() || tool;
        }
        if let Some(f) = file.map(usize::from)
            && matches!(kind, LoadKind::Input | LoadKind::Include)
            && !self.out.files[f].kind.is_package()
            && !self.out.files[f].authored
            && self.project_file(span.file)
        {
            self.out.files[f].authored = !self.out.in_tex_tree(Path::new(&self.out.files[f].path));
        }
        if let Some(invalid) = invalid {
            self.note_invalid(name, invalid, file, span);
        }
        let about = self.alone.as_ref().map(|(text, _)| text.clone()).filter(|_| file == Some(self.out.main_file));
        let source = about.as_ref().map(|text| text.to_string()).or(source);
        let call = self.file_call.map(|(_, at)| at).filter(|at| self.own_file(at.file));
        if let Some((sym, _)) = self.file_call.filter(|_| call.is_some())
            && matches!(kind, LoadKind::Input | LoadKind::Include)
        {
            let reader = (self.env.meaning(sym), kind);
            if !self.readers.contains(&reader) {
                Rc::make_mut(&mut self.readers).push(reader);
            }
        }
        self.out.facts.loads.push(Load {
            name: name.to_string(),
            kind,
            options: options.clone(),
            span,
            by,
            file,
            path: resolved.as_ref().map(|p| p.display().to_string()),
            status,
            required,
            provided: None,
            depth,
            certain: self.exact(),
            call,
        });
        let load = self.out.facts.loads.len() - 1;
        let (Some(source), Some(id)) = (source, file) else { return self.leave_lengths_open() };
        if about.is_none() && !self.input_level_free(span) {
            return;
        }
        let entry = if span.file == self.out.main_file {
            Some(span)
        } else {
            self.out.entry.get(span.file as usize).copied().flatten()
        };
        if let Some(slot) = self.out.entry.get_mut(id as usize) {
            *slot = entry;
        }
        if kind == LoadKind::Class && self.class_options.is_empty() {
            self.class_options = options.clone();
        }
        let package = (kind.is_package() && about.is_none()).then(|| self.intern(name));
        if let Some(sym) = package {
            if self.packages.is_empty() {
                self.load_start.get_or_insert(self.out.steps);
            }
            Rc::make_mut(&mut self.packages).push((sym, options));
        }
        self.identifying = Some(load);
        self.file_depth += u16::from(about.is_none());
        self.out.timings.enter_file(id);
        if self.own_file(id) {
            let opened = Span { file: id, line: 0, col: 0 };
            let letters = self.letters();
            self.out.facts.letters.extend(letters.into_iter().map(|c| (opened, c, true)));
        }
        let file = self.cfg.trace.then(|| self.out.file_name(id).to_string());
        self.record_with(Step::OpenFile, package.unwrap_or(Sym(0)), span, || file);
        let depth = self.env.depth();
        let conds = self.conds.len();
        if let Some(path) = resolved.as_ref() {
            self.note_opened(&path.display().to_string());
        }
        if self.file_calls.iter().any(|&(f, ..)| f == id) {
            let w = &mut self.loop_watch;
            w.reread = if w.reread == 0 { self.file_calls.len() + 1 } else { w.reread.min(self.file_calls.len() + 1) };
        }
        self.file_calls.push((id, self.file_call, self.out.facts.occurrences.len()));
        // tex.web § 362: a waiting `\endinput` ends the file after its first line. The package
        // cache replays whole files, so the file is read instead.
        if kind.is_package() {
            self.watch_load(id);
        }
        let mut mouth = Mouth::file(&source, id);
        // A build file's lines come and go between runs, so each is named by what it sets
        // ([`Mouth::kept_lines`]).
        if self.out.build_file(Path::new(&self.out.files[usize::from(id)].path)) {
            mouth = mouth.kept_lines();
        }
        for (how, by) in self.opened_as() {
            if mouth.read_as(how) {
                let by = self.intern(by);
                self.note_gap(Code::ForeignInput, by, span);
            }
        }
        if !(self.pending_eof() || about.is_some() || product.is_some()) {
            mouth = self.open_package(mouth, source.lines().count() as u64, name, kind, span);
        }
        if let Some(product) = &product {
            mouth = mouth.from_origins(self.origins_of(product));
        }
        if self.take_pending_eof() {
            mouth.inherit_eof(false);
        }
        if let Some((_, outer)) = self.alone.as_mut().filter(|_| about.is_some()) {
            *outer = std::mem::take(&mut *self.within);
        }
        let calls = self.within.len();
        self.input.push(Frame::File { mouth: Rc::new(mouth), package, depth, conds, eof_seen: false, ends_at, calls });
    }

    fn watch_load(&mut self, file: FileId) {
        if self.env.watching() != self.watched.len() {
            self.watched.clear();
            self.env.watch_reset();
        }
        self.watched.push((file, Default::default()));
        self.env.watch_begin();
    }

    pub(super) fn watch_flush(&mut self) -> crate::engine::env::Touched {
        let touched = self.env.watch_take();
        if let Some((_, all)) = self.watched.last_mut() {
            all.add(&touched);
        }
        touched
    }

    pub(super) fn watch_end(&mut self, file: FileId) {
        let Some(at) = self.watched.iter().rposition(|(f, _)| *f == file) else { return };
        if self.env.watching() != self.watched.len() {
            return;
        }
        while self.watched.len() > at + 1 {
            self.env.watch_end();
            self.watched.pop();
        }
        self.watch_flush();
        self.env.watch_end();
        let Some((_, touched)) = self.watched.pop() else { return };
        self.out.facts.touched.push((file, touched));
    }

    pub(super) fn origins_of(&mut self, product: &crate::project::literate::Product) -> Rc<[Span]> {
        let files: Vec<FileId> = (product.sources.iter())
            .map(|source| self.register_file(source.display().to_string(), LoadKind::Input))
            .collect();
        product.origins.iter().map(|&(source, line, col)| Span { file: files[source], line, col }).collect()
    }

    pub(super) fn note_unresolved(&mut self, name: &str, kind: LoadKind, status: LoadStatus, span: Span) {
        let reason = match status {
            LoadStatus::NotFound => "was not found".to_string(),
            LoadStatus::CaseMismatch { on_disk } => {
                let disk_name = self.out.interner.name(on_disk);
                format!("is spelled `{disk_name}` on disk")
            }
            _ => return,
        };
        if matches!(kind, LoadKind::Input | LoadKind::Include) {
            self.note_missing_input(name, &reason, Severity::Unsupported, span);
        } else if let Some(file) = crate::plugins::packages::file_of(name, kind) {
            self.note_missing_file(&file, &reason, span);
        }
    }

    /// latex.ltx raises this only when `\IfFileExists` found nothing, so an optional file the
    /// document checks itself leaves no gap.
    pub(crate) fn note_missing_file_error(&mut self, text: &str, at: Span) {
        let text = &*crate::engine::source::as_written(text);
        if let Some(file) = text.trim().strip_prefix("No file ").and_then(|t| t.strip_suffix('.'))
            && file.ends_with(".tex")
            && self.written_text(file).is_none()
        {
            let file = file.to_string();
            self.record_missing(&file, LoadKind::Input, at);
            return self.note_missing_input(&file, "was not found", Severity::Info, at);
        }
        let unknown = text.split_once("LaTeX Error: Environment ").and_then(|(_, rest)| rest.split_once(" undefined"));
        if let Some((name, _)) = unknown {
            let name = self.intern(name);
            return self.note_unknown_command(name, at);
        }
        const MARKER: &str = "LaTeX Error: File `";
        let Some((_, rest)) = text.split_once(MARKER) else { return };
        let Some((file, _)) = rest.split_once("' not found") else { return };
        self.missing_prompt = true;
        if self.building_kernel {
            self.kernel_lacks = true;
            crate::util::progress::note!("satex: the kernel reads `{file}`, which this TeX installation lacks");
            let message = format!("the kernel reads `{file}`, which was not found: what it defines is missing");
            self.diagnose(Code::KernelFileMissing, at, message);
        }
        if file == ".tex" {
            self.missing_prompt = false;
            let message = "a prompt for a missing file never ends: Return reads `.tex`, which was not found either. \
                           The run goes on after the command that asked";
            self.diagnose(Code::MissingFilePrompt, at, message.into());
            self.end_kernel();
            self.give_up_lists(false, true, true);
            return;
        }
        let file = file.to_string();
        match file.is_load_file() {
            true => {
                let (name, ext) = file.rsplit_once('.').expect("a package or class file has an ending");
                let kind = kind_of_extension(ext, |cs| self.macro_text(cs)).unwrap_or(LoadKind::Input);
                self.record_missing(if kind.is_package() { name } else { &file }, kind, at);
                self.note_missing_file(&file, "was not found", at)
            }
            false if text.contains("Default extension") => {
                self.record_missing(&file, LoadKind::Input, at);
                self.note_missing_input(&file, "was not found", Severity::Unsupported, at)
            }
            false => return,
        }
        self.leave_lengths_open();
    }

    /// A load that ended before `\\input`, as the kernel's own test found no file.
    fn record_missing(&mut self, name: &str, kind: LoadKind, at: Span) {
        let (by, depth) = self.requester(kind);
        let certain = self.exact();
        let span = self.naming_place(name).unwrap_or(at);
        let call = self.file_call.map(|(_, at)| at).filter(|at| self.own_file(at.file));
        self.out.facts.loads.push(Load {
            name: name.to_string(),
            kind,
            options: Vec::new(),
            span,
            by,
            file: None,
            path: None,
            status: LoadStatus::NotFound,
            required: None,
            provided: None,
            depth,
            certain,
            call,
        });
    }

    /// Without the class, the current font and every length parameter may be anything. A package or input that is not
    /// there is assumed to change nothing: TeX stops at it, and the run is said to be incomplete.
    fn leave_lengths_open(&mut self) {
        use crate::engine::builtins::Primitive::{DimenParameter, GlueParameter};
        if self.out.facts.loads.iter().any(|l| l.kind == LoadKind::Class && l.status == LoadStatus::Read) {
            return;
        }
        self.set_engine("font", Value::Unknown, true);
        for sym in self.env.bound() {
            let meaning = self.env.peek(sym.0).map(|b| &b.meaning);
            if matches!(meaning, Some(Meaning::Primitive(DimenParameter | GlueParameter { .. }))) {
                self.env.set_value(sym, Value::Unknown, true);
            }
        }
    }

    fn note_missing_input(&mut self, file: &str, reason: &str, severity: Severity, span: Span) {
        let sym = self.intern(file);
        let message = format!("input file `{file}` {reason}, so nothing it holds is in this analysis");
        self.note_gap_as(severity, Code::UnresolvedInput, sym, span, message);
    }

    pub(super) fn note_missing_file(&mut self, file: &str, reason: &str, span: Span) {
        let (code, what) =
            if file.is_class_file() { (Code::UnresolvedClass, "class") } else { (Code::UnresolvedPackage, "package") };
        let sym = self.intern(file);
        let message = format!("{what} file `{file}` {reason}, so nothing it defines is in this analysis");
        self.note_gap_as(Severity::Unsupported, code, sym, span, message);
    }

    /// The directory returns beside the name, since `\@currpath` keeps it apart.
    pub(super) fn kernel_file(
        &self,
        name: &str,
        kind: LoadKind,
        options: Vec<String>,
    ) -> (String, String, LoadKind, Vec<String>) {
        let text = |cs: &str| Some(crate::engine::source::as_written(&self.macro_text(cs)?).into_owned());
        let file = name.trim_matches('"');
        let plain = || (file.to_string(), String::new(), kind, options.clone());
        let (Some(current), Some(ext)) = (text("@currname"), text("@currext")) else {
            return plain();
        };
        let path = std::path::Path::new(file);
        let leaf = path.file_name().map_or(file.to_string(), |f| f.to_string_lossy().into_owned());
        if current.is_empty() || leaf != format!("{current}.{ext}") {
            return plain();
        }
        let Some(kind) = kind_of_extension(&ext, text) else { return plain() };
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or(String::new(), |parent| format!("{}/", parent.display()));
        let options = text(&crate::engine::source::recode(&format!("opt@{current}.{ext}")))
            .map(|list| crate::engine::tex::comma_split(&list))
            .unwrap_or_default();
        (current, directory, kind, options)
    }

    /// latex.ltx keeps the package that asks on top of `\@currnamestack`; its file may already be
    /// over (`\RequirePackage{x}` on its last line).
    fn requester(&self, kind: LoadKind) -> (Option<Sym>, u16) {
        let stack = self.out.interner.lookup("@currnamestack").filter(|_| kind.is_package());
        let stack = stack.and_then(|sym| self.env.slot(sym)?.meaning.as_macro());
        let name = stack.and_then(|m| {
            let end = m.replacement_text.iter().position(|t| matches!(t.tok, Tok::Chr(_, Catcode::End)))?;
            Some(self.text_of(m.replacement_text.get(1..end)?))
        });
        let by = name.filter(|name| !name.is_empty()).and_then(|name| self.out.interner.lookup(&name));
        let by = by.or_else(|| self.package()).or_else(|| self.hooked_package());
        let asks = |l: &&Load| l.kind.is_package() && by.is_some_and(|by| l.name == self.name(by));
        let above = self.out.facts.loads.iter().rev().find(asks).map_or(0, |l| l.depth.saturating_add(1));
        (by, self.file_depth.max(above))
    }

    /// The package that wrote the code a kernel command runs for it, as `\\begin{document}` runs its hooks.
    fn hooked_package(&self) -> Option<Sym> {
        let (command, _) = self.file_call?;
        let defs = self.env.defs(command);
        if defs.iter().any(|def| self.out.graph.vertex(def.site).is_some_and(|v| self.owner(v.span.file).is_some())) {
            return None;
        }
        let len = self.input.len();
        let above = (0..len).rev().take_while(|&i| !matches!(self.input[i], Frame::File { .. })).count();
        (len - above..len).find_map(|i| {
            let Frame::Tokens { toks, pos, .. } = &self.input[i] else { return None };
            let mut read = &toks[..*pos];
            // A look-ahead may have read on into the code of another package.
            if i + 1 < len
                && let Frame::Returned(back) = &self.input[i + 1]
                && read.iter().rev().take(back.len()).eq(back)
            {
                read = &read[..read.len() - back.len()];
            }
            self.owner(read.last()?.span.file)
        })
    }

    fn owner(&self, file: FileId) -> Option<Sym> {
        let load = self.out.facts.loads.iter().find(|l| l.file == Some(file))?;
        if load.kind.is_package() { self.out.interner.lookup(&load.name) } else { load.by }
    }

    fn macro_text(&self, cs: &str) -> Option<String> {
        let binding = self.env.slot(self.out.interner.lookup(cs)?)?;
        Some(self.text_of(&binding.meaning.as_macro()?.replacement_text))
    }

    fn naming_place(&self, name: &str) -> Option<Span> {
        match self.file_call {
            Some((sym, call)) if self.call_names_file(sym, call, name) => Some(call),
            _ => self.line_naming_file(name),
        }
    }

    fn asking_place(&mut self, span: Span) -> Option<Span> {
        let (_, call) = self.file_call?;
        let read = |file: FileId| self.out.facts.loads.iter().any(|l| l.file == Some(file));
        let library = !read(span.file) && read(call.file);
        (library && !self.own_file(span.file) && !self.own_file(call.file)).then_some(call)
    }

    pub(super) fn call_names_file(&self, sym: Sym, call: Span, name: &str) -> bool {
        let base = std::path::Path::new(name.trim_matches('"'));
        let Some(stem) = base.file_stem().map(|s| s.to_string_lossy()) else { return false };
        let stem = crate::engine::source::recode(&stem);
        let body = self.env.meaning(sym).as_macro().map(|m| self.text_of(&m.replacement_text));
        if body.is_some_and(|body| body.contains(&*stem)) {
            return true;
        }
        let text = self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } if mouth.file == call.file => Some(mouth.text_since(call.line, call.col)),
            _ => None,
        });
        text.is_some_and(|text| text.contains(&*stem))
    }

    fn installed(&mut self, search: &str, kind: LoadKind) -> bool {
        let (base, main) =
            (self.base.clone(), self.out.file_path(self.out.main_file).map(crate::project::paths::dir_of));
        let main = main.unwrap_or_default();
        self.resolver.resolve(search, kind, &base).is_some_and(|p| !crate::project::paths::within(&main, &p))
    }

    /// For a call whose arguments a lookahead took from the file before it was read.
    pub(super) fn line_naming_file(&self, name: &str) -> Option<Span> {
        let stem = std::path::Path::new(name.trim_matches('"')).file_stem()?.to_string_lossy();
        let stem = crate::engine::source::recode(&stem);
        // On a project file's last line the `[date]` look-ahead has already ended the input level,
        // as in TeX.
        let ended = self.input.iter().rev().take_while(|f| !matches!(f, Frame::File { .. })).find_map(|frame| {
            let Frame::Tokens { toks, .. } = frame else { return None };
            let t = toks.iter().find(|t| self.project_file(t.span.file) && self.reading(t.span.file).is_none())?;
            let body = crate::project::overlay::read_to_string(self.out.file_path(t.span.file)?).ok()?;
            let line = body.lines().nth(usize::try_from(t.span.line).ok()?.checked_sub(1)?)?;
            crate::engine::source::recode(line).contains(&*stem).then_some(Span {
                file: t.span.file,
                line: t.span.line,
                col: 1,
            })
        });
        if ended.is_some() {
            return ended;
        }
        let mouth = self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } => Some(mouth),
            _ => None,
        })?;
        let (mut line, _) = mouth.position();
        if line > 1 && mouth.text_since(line, 1).trim().is_empty() {
            line -= 1;
        }
        mouth.text_since(line, 1).contains(&*stem).then_some(Span { file: mouth.file, line, col: 1 })
    }

    pub(super) fn written_since(&self, at: Span, name: Sym) -> bool {
        let text = self.out.interner.name(name);
        self.input
            .iter()
            .rev()
            .find_map(|frame| match frame {
                Frame::File { mouth, .. } if mouth.file == at.file => Some(mouth.read_since_holds(at.line, 1, text)),
                _ => None,
            })
            .unwrap_or(true)
    }

    pub(super) fn stands_at(&self, at: Span, name: Sym) -> bool {
        let cs = self.out.interner.cs(name);
        self.input
            .iter()
            .rev()
            .find_map(|frame| match frame {
                Frame::File { mouth, .. } if mouth.file == at.file => {
                    Some(mouth.read_at(at.line, at.col, &cs) && !(cs.len() > 2 && cs.ends_with(' ')))
                }
                _ => None,
            })
            .unwrap_or(false)
    }

    /// For a file already loaded `\@onefilewithoptions` only compares options, but the request is a
    /// load all the same.
    pub(super) fn note_repeated_load(&mut self, sym: Sym, arguments: &[Vec<Token>]) {
        let is = |args: &[Token], name: &str| matches!(args, [t] if t.cs().is_some_and(|s| self.out.interner.name(s) == name));
        match self.name(sym) {
            "@ifl@aded" if arguments.len() == 2 && is(&arguments[0], "@currext") => {
                let (Some(current), Some(ext)) = (self.macro_text("@currname"), self.macro_text("@currext")) else {
                    return;
                };
                if !is(&arguments[1], "@currname") && self.text_of(&arguments[1]) != current {
                    return;
                }
                let loaded = self.out.interner.lookup(&format!("ver@{current}.{ext}")).is_some_and(|v| {
                    let meaning = self.env.meaning(v);
                    meaning != Meaning::Undefined && !meaning.is_relax()
                });
                if !loaded {
                    return;
                }
                let Some(kind) = kind_of_extension(&ext, |cs| self.macro_text(cs)) else { return };
                let Some(span) = self.naming_place(&current) else { return };
                let by = self.package();
                self.out.facts.loads.push(Load {
                    name: current,
                    kind,
                    options: Vec::new(),
                    span,
                    by,
                    file: None,
                    path: None,
                    status: LoadStatus::AlreadyLoaded,
                    required: None,
                    provided: None,
                    depth: self.file_depth,
                    certain: self.exact(),
                    call: None,
                });
            }
            "@expandtwoargs"
                if arguments.len() == 3
                    && is(&arguments[0], "@if@pti@ns")
                    && arguments[1].iter().any(|t| t.cs().is_some_and(|s| self.out.interner.name(s) == "@currext")) =>
            {
                let options = crate::engine::tex::comma_split(&self.text_of(&arguments[2]));
                if let Some(load) = self.out.facts.loads.last_mut()
                    && load.status == LoadStatus::AlreadyLoaded
                {
                    load.options = options;
                }
            }
            "@nameuse" if matches!(arguments, [a] if self.text_of(a).starts_with("opt@handler@")) => {
                let Some((name, ext)) = self.macro_text("@currname").zip(self.macro_text("@currext")) else { return };
                let options = self.macro_text(&format!("opt@{name}.{ext}")).unwrap_or_default();
                if let Some(load) = self.out.facts.loads.last_mut()
                    && load.status == LoadStatus::AlreadyLoaded
                    && load.name == name
                {
                    load.options = crate::engine::tex::comma_split(&options);
                    load.status = LoadStatus::Reconfigured;
                }
            }
            _ => {}
        }
    }

    pub fn record_identification(&mut self, info: &str) {
        let Some(load) = self.identifying.take() else { return };
        let date = info.split_whitespace().next().unwrap_or_default();
        let provided = (!date.is_empty()).then(|| date.to_string());
        self.note_identification(load, provided.clone());
        if let Some(entry) = self.out.facts.loads.get_mut(load) {
            entry.provided = provided;
        }
    }

    /// tex.web § 362: `\endinput` ends the file being read when the reader returns to it. etex.ch §
    /// 362: in `\scantokens` it ends the pseudo file.
    pub fn end_input(&mut self, span: Span) {
        match self.reading_mouth() {
            Some(mouth) => mouth.end_input(),
            // tex.web § 362 sets `force_eof` only where a file is read.
            None => self.diagnose(
                Code::EndinputWithoutFile,
                span,
                "\\endinput with no file being read. Nothing is ended".into(),
            ),
        }
    }

    pub(super) fn reading_frame(&self) -> Option<usize> {
        let mut at = self.input.len();
        while at > 0 {
            at -= 1;
            match self.input[at] {
                Frame::Boundary => return None,
                Frame::File { .. } | Frame::Pseudo { .. } => return Some(at),
                _ => {}
            }
        }
        None
    }

    pub(super) fn reading_mouth(&mut self) -> Option<&mut Mouth> {
        let at = self.reading_frame()?;
        match &mut self.input[at] {
            Frame::File { mouth, .. } | Frame::Pseudo { mouth, .. } => Some(Rc::make_mut(mouth)),
            _ => None,
        }
    }

    pub(crate) fn pending_eof(&self) -> bool {
        match self.reading_frame().map(|at| &self.input[at]) {
            Some(Frame::File { mouth, .. }) => mouth.pending_eof(),
            Some(Frame::Pseudo { mouth, .. }) => mouth.pending_eof(),
            _ => false,
        }
    }

    /// `force_eof` is global, so the next file asking for a line takes it, even one opened after
    /// the `\endinput`.
    pub(super) fn take_pending_eof(&mut self) -> bool {
        match self.reading_mouth().filter(|mouth| mouth.pending_eof()) {
            Some(mouth) => {
                mouth.release_eof();
                true
            }
            None => false,
        }
    }

    /// tex.web §§ 360, 1335: notes, not errors.
    fn note_open(&mut self) {
        let cut = self.env.many_groups()
            || self.conds.iter().any(|c| c.many)
            || self.out.facts.diagnostics.iter().any(|d| d.rest() == Some(crate::analysis::facts::Rest::Gap));
        let severity = if cut { Severity::Imprecision } else { Severity::Warning };
        let open: Vec<_> = self.env.open_group_spans().into_iter().zip(self.env.open_group_sites()).collect();
        for (level, ((kind, opened), site)) in open.into_iter().enumerate() {
            let mut said = format!("(\\end occurred inside a group at level {}", level + 1);
            if opened != site && self.own_file(opened.file) {
                said +=
                    &format!(", opened by {} at {}:{}", opened_by(kind), self.out.short_name(opened.file), opened.line);
            }
            self.diagnose_as(severity, Code::OpenAtEnd, site, said + ")");
        }
        for (opened, site) in self.conds.iter().map(|c| (c.at, c.site.0)).collect::<Vec<_>>() {
            let file = self.out.short_name(opened.file);
            let said = format!("(\\end occurred when a conditional begun at {file}:{} was incomplete)", opened.line);
            self.diagnose_as(severity, Code::OpenAtEnd, site, said);
        }
    }

    /// tex.web § 1335.
    pub fn end_job(&mut self) {
        self.job_ended = true;
        self.note_open();
        self.drop_conditionals(0);
        if let Some((_, at)) = self.file_call
            && let Some(name) = crate::analysis::observe::current_environment(self).filter(|n| !n.is_empty())
        {
            self.occurrence(OccKind::EndEnvironment, name.to_string(), None, at);
        }
        while !self.input.is_empty() {
            self.pop_frame();
        }
    }
}

fn kind_of_extension(ext: &str, text: impl Fn(&str) -> Option<String>) -> Option<LoadKind> {
    if text("@clsextension").as_deref() == Some(ext) {
        Some(LoadKind::Class)
    } else if text("@pkgextension").as_deref() == Some(ext) {
        Some(LoadKind::Package)
    } else {
        None
    }
}
