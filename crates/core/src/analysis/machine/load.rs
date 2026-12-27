//! Loading files, end of input and end of job.

use super::*;
use crate::analysis::facts::Code;
use crate::engine::source::{DEFAULT_ENCODING, Foreign};
use crate::engine::value::Value;
use crate::util::ends::Ends as _;

impl<'a> Machine<'a> {
    /// A file the run reads without loading it as TeX source (`\openin`, an image). It is still an analysis file.
    pub(crate) fn note_read_file(&mut self, path: &Path) {
        let path = path.display().to_string();
        self.note_opened(&path);
        self.register_file(path, LoadKind::Input);
    }

    /// The file of this run at `path`, compared by components (`a//b` is `a/b`).
    /// The index is used while it covers every file once.
    pub(crate) fn file_index(&self, path: &str) -> Option<usize> {
        if self.file_ids.len() == self.out.files.len() {
            return self.file_ids.get(Path::new(path)).copied();
        }
        self.out.files.iter().position(|f| Path::new(&f.path) == Path::new(path))
    }

    /// Takes the `readers` of a run into the state of the last one it goes on from.
    pub(super) fn read_by(&mut self, readers: &[(crate::engine::tex::Meaning, LoadKind)]) {
        for reader in readers {
            if !self.readers.contains(reader) {
                Rc::make_mut(&mut self.readers).push(reader.clone());
            }
        }
    }

    /// Whether a package's load is being recorded for its cache.
    pub(crate) fn capturing_package(&self) -> bool {
        self.package_capture.is_some()
    }

    /// Inside a build, a file the build writes takes its number in the file table where a run first
    /// looks for it, there or not. The run that finds a first `.aux` then numbers every later file as
    /// the run before, which did not, and its states compare with that run's ([`Machine::rejoin`]).
    pub(crate) fn number_sought(&mut self, path: &std::path::Path) {
        // Also one no list names, where the document's own lines look for it and it is named after a source of the
        // build: the run may write it. Not from a package's file: its load misses names by the hundred, and replayed
        // from its cache it looks for none, so a cold and a warm run would number apart and the cache be built again.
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

    /// Whether `file`, read now, is read for the first time: numbered only now (past `known` files), or
    /// where it was looked for.
    pub(crate) fn first_read(&mut self, file: FileId, known: usize) -> bool {
        let info = &mut self.out.files[usize::from(file)];
        std::mem::take(&mut info.sought) || usize::from(file) >= known
    }

    pub fn register_file(&mut self, path: String, kind: LoadKind) -> FileId {
        // One spelling per file, however its path was joined: cold and replayed runs name it alike.
        let path = if cfg!(windows) { path.replace('\\', "/") } else { path };
        let path = match path.contains("//") {
            true => std::path::Path::new(&path).components().collect::<PathBuf>().to_string_lossy().into_owned(),
            false => path,
        };
        // The document made for a package finds it by its whole path, where the run was asked for `p.sty`. The names
        // first: only one file's is looked up on the disk.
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
            // A file opened before its load (`\IfFileExists` uses `\openin` on older kernels) is the package or class.
            let known = &mut self.out.files[i].kind;
            if *known == LoadKind::Input && kind.is_package() {
                *known = kind;
            }
            return i as FileId;
        }
        if self.cfg.verbose >= 1 {
            crate::util::progress::note!("satex: reading {path}");
        }
        // Two files of one run with one name are indistinguishable, so both get their directory too.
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
        self.out.files.push(FileInfo { path, kind, short, built: false, sought: false, below: Default::default() });
        self.out.entry.push(None);
        (self.out.files.len() - 1) as FileId
    }

    /// Take back every file registered after the first `len`: a stored segment named them and then did not fit.
    /// Left there, the next read would record them as known before it.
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
        // Their numbers go to other files next, which digests name by their own paths.
        let (names, own) = self.hash_files.get_mut();
        names.truncate(len);
        own.truncate(len);
    }

    /// File `name` holds bytes that are no UTF-8. XeTeX reads other characters for them, as satex does, and logs it.
    /// LuaTeX stops with "String contains an invalid utf-8 sequence", which satex cannot follow.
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

    /// XeTeX reads the lines to come `how`, in every open file or in the innermost: what that changes is unknown there.
    pub(crate) fn read_foreign(&mut self, how: Foreign, every: bool, by: Sym, span: Span) {
        // No kept effect of a call says this again.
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

    /// How XeTeX reads a file opened now, by `\XeTeXdefaultencoding` and `\XeTeXinputnormalization`, which it names.
    fn opened_as(&mut self) -> Vec<(Foreign, &'static str)> {
        if !self.out.plugins.engine.has_xetex() {
            return Vec::new();
        }
        // The engine's own look: no read of the code that opens the file.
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

    /// The text of a stream's file as it is opened ([`Machine::opened_as`]).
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

    /// How diagnostics name a file: its path below the main file's folder (`sub/c.tex`, as an editor
    /// opens it), else its base name.
    fn own_name(&self, path: &str) -> String {
        let below = Path::new(path).strip_prefix(&self.base).ok().filter(|r| r.components().count() > 1);
        below.and_then(Path::to_str).unwrap_or_else(|| base_name(path)).to_string()
    }

    /// `\input` has named a file: read it next. latex.ltx loads packages and classes this way too,
    /// with `\@currname`, `\@currext` and `\opt@⟨name⟩.⟨ext⟩` (ltclass.dtx).
    pub fn load(&mut self, name: &str, kind: LoadKind, span: Span, options: Vec<String>, required: Option<String>) {
        let mut copy = self.rehearsable().then(|| Box::new(self.clone()));
        // The copy reads on by itself: what it notes is its own.
        if let Some(copy) = &mut copy {
            copy.env.watch_apart();
        }
        let asked = copy.is_some().then(|| (name.to_string(), kind, span, options.clone(), required.clone()));
        self.load_file(name, kind, span, options, required);
        if let (Some(copy), Some(asked)) = (copy, asked) {
            self.keep_rehearsal(copy, asked);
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
        // The name with the directory the kernel keeps in `\@currpath`: the only place `../template/` survives.
        let search = format!("{directory}{name}");
        // The load stands at the call from a file whose text names it. A file opened by another
        // call's code stands at the `\input` that opened it, by the format's at the library's call.
        let span = self.naming_place(name).or_else(|| self.asking_place(span)).unwrap_or(span);
        let follow = match kind {
            _ if self.building_kernel => true,
            LoadKind::Package | LoadKind::Inherited => self.cfg.load.packages,
            LoadKind::Class => self.cfg.load.classes,
            // `load.inputs: false` leaves the document's own files unread, never what library code
            // reads from the installation, as a class its size file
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
        // web2c's pipe input `\input |"cmd"` reads what a program prints: unknown text, as a file a program may have written
        let command = name.strip_prefix('|').filter(|_| kind == LoadKind::Input);
        if let Some(command) = command {
            self.program(command, "|", span);
        }
        let piped = status == LoadStatus::NotFound && command.is_some();
        let resolved = if status == LoadStatus::NotFound && !piped {
            let base = self.base.clone();
            self.early_tool_file(name);
            // The kernel a format's driver reads is the installation's, never a document of its name.
            let own = match self.building_kernel {
                true => self.out.plugins.kernel.source().filter(|k| *k == name || k.strip_suffix(".tex") == Some(name)),
                false => None,
            };
            let installed = |name: &str| crate::caches::distribution::tex_file(&self.out.distribution.roots, name);
            let mut found = own.and_then(|own| self.resolver.dev_file(own).or_else(|| installed(own)));
            found = found.or_else(|| self.resolver.resolve(&search, kind, &base));
            // The directory is only where the kernel looked: a name resolving without it is the same file.
            if found.is_none() && search != name {
                found = self.resolver.resolve(name, kind, &base);
            }
            // Nor is any other file of the format the document (`ptex.tex` beside a document of that name).
            let main = Path::new(self.out.file_name(self.out.main_file));
            if self.building_kernel && found.as_deref().is_some_and(|p| crate::project::paths::same_file(p, main)) {
                found = installed(&format!("{name}.tex")).or_else(|| installed(name));
            }
            found.filter(|path| !self.elsewhere(path))
        } else {
            None
        };
        // A file this run wrote is read as written (tex.web § 537). One a program may have
        // written holds text from outside the run: an unknown line, any lines.
        let written = match self.written_text(&search).filter(|_| status == LoadStatus::NotFound && !piped) {
            Some(None) if resolved.is_none() && self.engine_int(&format!("written.{name}")) != Some(1) => {
                self.read_outside = true;
                // the program's file, not the document's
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
        // Check if a case mismatch was detected when the resolve failed.
        if resolved.is_none() && status == LoadStatus::NotFound {
            if let Some(found_name) = self.resolver.case_mismatch(&search, kind, &self.base) {
                let on_disk = self.intern(&found_name);
                status = LoadStatus::CaseMismatch { on_disk };
            } else if self.engine_int(&format!("written.{name}")) == Some(1) {
                // Opened for writing in this run: there to read, which satex (writing nothing) lacks.
                status = LoadStatus::NotFollowed;
            }
        }

        // A file a batch run makes of the project's sources is read as that run wrote it.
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
                Err(_) => {
                    status = LoadStatus::Unreadable;
                    None
                }
            });
        let site = by.unwrap_or_else(|| self.intern(name));
        let mut ends_at = None;
        let source = source.or(written).map(|text| {
            // Each text is shorter than the file: no path reads past this mark.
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
        // First read after the run wrote it, or after a program that names no output may have:
        // the file is built, never the document's code.
        if let Some(f) = file.filter(|&f| self.first_read(f, known)).map(usize::from) {
            let tool = self.outputs.contains_key(ANY_OUTPUT) && !self.project_file(span.file);
            self.out.files[f].built = self.written_named(&search).is_some() || tool;
        }
        if let Some(invalid) = invalid {
            self.note_invalid(name, invalid, file, span);
        }
        // The file the run is about, loaded by the document made for it, with no package of its own.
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
        // Where this file's definitions become visible, in the main file's terms: the load site,
        // or whatever made the loading file visible.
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
        // The run's file stands where a main file does: what it loads is its own.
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
        // An `\endinput` still waiting on the opening line belongs to this file now (tex.web § 362),
        // so the file ends after its first line. The package cache replays whole files, so a
        // pending flag makes the file read itself.
        if kind.is_package() {
            self.watch_load(id);
        }
        let mut mouth = Mouth::file(&source, id);
        // A build file's lines come and go between the runs: each is named by what it sets, so the ones that stay
        // give the same tokens ([`Mouth::kept_lines`]).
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
        // Its statements stand at the top, as a main file's do, until the file ends.
        if let Some((_, outer)) = self.alone.as_mut().filter(|_| about.is_some()) {
            *outer = std::mem::take(&mut *self.within);
        }
        let calls = self.within.len();
        self.input.push(Frame::File { mouth: Rc::new(mouth), package, depth, conds, eof_seen: false, ends_at, calls });
    }

    /// A package or class file opens: what its load reads and writes is noted from here, apart
    /// from the load around it.
    fn watch_load(&mut self, file: FileId) {
        // A run cut off inside a load left its levels behind.
        if self.env.watching() != self.watched.len() {
            self.watched.clear();
            self.env.watch_reset();
        }
        self.watched.push((file, Default::default()));
        self.env.watch_begin();
    }

    /// What the innermost load read and wrote since the last call: kept with the load, and returned.
    pub(super) fn watch_flush(&mut self) -> crate::engine::env::Touched {
        let touched = self.env.watch_take();
        if let Some((_, all)) = self.watched.last_mut() {
            all.add(&touched);
        }
        touched
    }

    /// The file ended: what its own lines read and wrote becomes a fact. A file loaded inside has its own.
    pub(super) fn watch_end(&mut self, file: FileId) {
        // A path rewound out of a load left the load's level open: it ends with the file around it.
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

    /// Where each line of `product` stands in this run's files.
    pub(super) fn origins_of(&mut self, product: &crate::project::literate::Product) -> Rc<[Span]> {
        let files: Vec<FileId> = (product.sources.iter())
            .map(|source| self.register_file(source.display().to_string(), LoadKind::Input))
            .collect();
        product.origins.iter().map(|&(source, line, col)| Span { file: files[source], line, col }).collect()
    }

    /// A load whose file was not found. What it defines and holds is missing, so the run records the gap instead of
    /// assuming it held nothing.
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

    /// `\@missingfileerror` (latex.ltx) is raised only when `\@onefilewithoptions`'s `\IfFileExists`
    /// finds nothing. An optional file the document checks itself leaves no gap.
    pub(crate) fn note_missing_file_error(&mut self, text: &str, at: Span) {
        // `\include` goes on without its file (latex.ltx `\@input@`): what follows is as LaTeX runs it
        if let Some(file) = text.trim().strip_prefix("No file ").and_then(|t| t.strip_suffix('.'))
            && file.ends_with(".tex")
            && self.written_text(file).is_none()
        {
            let file = file.to_string();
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
        // The prompt is answered with Return, and the run goes on.
        self.missing_prompt = true;
        if self.building_kernel {
            self.kernel_lacks = true;
            crate::util::progress::note!("satex: the kernel reads `{file}`, which this TeX installation lacks");
            let message = format!("the kernel reads `{file}`, which was not found: what it defines is missing");
            self.diagnose(Code::KernelFileMissing, at, message);
        }
        // Return names the empty file `.tex` (in latex.ltx's tools bundle). Without it the kernel asks forever.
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
            true => self.note_missing_file(&file, "was not found", at),
            // only `\@missingfileerror`'s prompt names an extension: graphics says the same of an image
            false if text.contains("Default extension") => {
                self.note_missing_input(&file, "was not found", Severity::Unsupported, at)
            }
            false => return,
        }
        self.leave_lengths_open();
    }

    /// A file the run did not read may have selected a font and set any length: the current font and every
    /// length parameter hold anything until the next assignment. Read by type, never by name. Meanings, category
    /// codes and the other parameters stay as they were, an assumption the file's own gap states.
    fn leave_lengths_open(&mut self) {
        use crate::engine::builtins::Primitive::{DimenParameter, GlueParameter};
        self.set_engine("font", Value::Unknown, true);
        for sym in self.env.bound() {
            let meaning = self.env.peek(sym.0).map(|b| &b.meaning);
            if matches!(meaning, Some(Meaning::Primitive(DimenParameter | GlueParameter { .. }))) {
                self.env.set_value(sym, Value::Unknown, true);
            }
        }
    }

    /// The gap a file of the document's text leaves that was not found: it may define, cite or label anything.
    fn note_missing_input(&mut self, file: &str, reason: &str, severity: Severity, span: Span) {
        let sym = self.intern(file);
        let message = format!("input file `{file}` {reason}, so nothing it holds is in this analysis");
        self.note_gap_as(severity, Code::UnresolvedInput, sym, span, message);
    }

    /// The gap a class or package file that never loaded leaves behind.
    pub(super) fn note_missing_file(&mut self, file: &str, reason: &str, span: Span) {
        let (code, what) =
            if file.is_class_file() { (Code::UnresolvedClass, "class") } else { (Code::UnresolvedPackage, "package") };
        let sym = self.intern(file);
        let message = format!("{what} file `{file}` {reason}, so nothing it defines is in this analysis");
        self.note_gap_as(Severity::Unsupported, code, sym, span, message);
    }

    /// What latex.ltx reads through `\input`: the package or class `\@currname` and `\@currext` name,
    /// or the file itself. The directory returns beside the name, since `\@currpath` keeps it apart
    /// (`\documentclass{../template/x}` is class `x`, found in `../template/`).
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

    /// The package or class that asks for a load of `kind`, and how deep the load stands below the document. latex.ltx
    /// keeps the one that asks for a package on top of `\@currnamestack`. Its file may be over: `\RequirePackage{x}` on
    /// the last line looks for a `[` behind the file's end.
    fn requester(&self, kind: LoadKind) -> (Option<Sym>, u16) {
        let stack = self.out.interner.lookup("@currnamestack").filter(|_| kind.is_package());
        let stack = stack.and_then(|sym| self.env.slot(sym)?.meaning.as_macro());
        // `{⟨name⟩}{⟨extension⟩}{⟨category of @⟩}` per level
        let name = stack.and_then(|m| {
            let end = m.replacement_text.iter().position(|t| matches!(t.tok, Tok::Chr(_, Catcode::End)))?;
            Some(self.text_of(m.replacement_text.get(1..end)?))
        });
        let by = name.filter(|name| !name.is_empty()).and_then(|name| self.out.interner.lookup(&name));
        let by = by.or_else(|| self.package());
        let asks = |l: &&Load| l.kind.is_package() && by.is_some_and(|by| l.name == self.name(by));
        let above = self.out.facts.loads.iter().rev().find(asks).map_or(0, |l| l.depth.saturating_add(1));
        (by, self.file_depth.max(above))
    }

    /// The replacement text of the macro `cs`.
    fn macro_text(&self, cs: &str) -> Option<String> {
        let binding = self.env.slot(self.out.interner.lookup(cs)?)?;
        Some(self.text_of(&binding.meaning.as_macro()?.replacement_text))
    }

    /// The call or line that names the file `name`.
    fn naming_place(&self, name: &str) -> Option<Span> {
        match self.file_call {
            Some((sym, call)) if self.call_names_file(sym, call, name) => Some(call),
            _ => self.line_naming_file(name),
        }
    }

    /// The library's call a file is opened under by the format's own `\input` at `span` (expl3's `\file_input:n`).
    /// No load leads from the format's file back to the document.
    fn asking_place(&mut self, span: Span) -> Option<Span> {
        let (_, call) = self.file_call?;
        let read = |file: FileId| self.out.facts.loads.iter().any(|l| l.file == Some(file));
        let library = !read(span.file) && read(call.file);
        (library && !self.own_file(span.file) && !self.own_file(call.file)).then_some(call)
    }

    /// Whether the call `sym` at `call` names the file `name`, in its source text or in the body
    /// of the macro it calls (amsart.cls `\def`s `\@tempa` to `\RequirePackage{amsmath}`, called later).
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

    /// Whether `search` resolves to a file outside the project's directory.
    fn installed(&mut self, search: &str, kind: LoadKind) -> bool {
        let (base, main) =
            (self.base.clone(), self.out.file_path(self.out.main_file).map(crate::project::paths::dir_of));
        let main = main.unwrap_or_default();
        self.resolver.resolve(search, kind, &base).is_some_and(|p| !crate::project::paths::within(&main, &p))
    }

    /// The line the innermost file is reading, when its text so far names `name`: a call whose
    /// arguments a lookahead took from the file before it was read as a call.
    pub(super) fn line_naming_file(&self, name: &str) -> Option<Span> {
        let stem = std::path::Path::new(name.trim_matches('"')).file_stem()?.to_string_lossy();
        let stem = crate::engine::source::recode(&stem);
        // A request on a project file's last line: the `[date]` look-ahead read past it and ended the
        // input level, as TeX does, but the call's tokens still carry the naming line.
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
        // A request whose `[date]` look-ahead read the line's end stands at the next line's start.
        if line > 1 && mouth.text_since(line, 1).trim().is_empty() {
            line -= 1;
        }
        mouth.text_since(line, 1).contains(&*stem).then_some(Span { file: mouth.file, line, col: 1 })
    }

    /// Whether the file read now holds `name`'s text from the line of `at` on. A name built by
    /// `\csname` carries the span of its call, not file text. Unknown once the file is no longer read.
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

    /// Whether the source at `at` holds the control sequence or active character `name` itself.
    pub(super) fn stands_at(&self, at: Span, name: Sym) -> bool {
        let cs = self.out.interner.cs(name);
        self.input
            .iter()
            .rev()
            .find_map(|frame| match frame {
                Frame::File { mouth, .. } if mouth.file == at.file => {
                    // A name ending in a blank (`\foo `) is never read as one word.
                    Some(mouth.read_at(at.line, at.col, &cs) && !(cs.len() > 2 && cs.ends_with(' ')))
                }
                _ => None,
            })
            .unwrap_or(false)
    }

    /// A load request for a file the kernel already loaded: `\@onefilewithoptions` compares the
    /// options instead of reading it. The request is a load all the same.
    pub(super) fn note_repeated_load(&mut self, sym: Sym, arguments: &[Vec<Token>]) {
        let is = |args: &[Token], name: &str| matches!(args, [t] if t.cs().is_some_and(|s| self.out.interner.name(s) == name));
        match self.name(sym) {
            "@ifl@aded" if arguments.len() == 2 && is(&arguments[0], "@currext") => {
                let (Some(current), Some(ext)) = (self.macro_text("@currname"), self.macro_text("@currext")) else {
                    return;
                };
                // An older kernel (TeX Live 2019) passes the name itself.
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
                // Only a request made by file text counts: a hook's or package's request has no place in the document.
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
            // The options, compared with the first load's by
            // `\@expandtwoargs\@if@pti@ns{\@ptionlist{⟨name⟩.\@currext}}{⟨options⟩}`.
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
            // A package that declares keys is given the options instead: `\@nameuse{opt@handler@⟨name⟩.⟨ext⟩}`.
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

    /// Attach a `\Provides…` banner to the load it identifies.
    pub fn record_identification(&mut self, info: &str) {
        let Some(load) = self.identifying.take() else { return };
        let date = info.split_whitespace().next().unwrap_or_default();
        let provided = (!date.is_empty()).then(|| date.to_string());
        self.note_identification(load, provided.clone());
        if let Some(entry) = self.out.facts.loads.get_mut(load) {
            entry.provided = provided;
        }
    }

    /// `\endinput` does not unwind the input stack: tex.web § 362 sets `force_eof` only for the file
    /// being read, so the file ends when the reader returns to it. `\scantokens{\endinput}` ends the
    /// pseudo file, not the real one (etex.ch § 362).
    pub fn end_input(&mut self, span: Span) {
        match self.reading_mouth() {
            Some(mouth) => mouth.end_input(),
            // tex.web § 362 sets `force_eof` only where a file is read, so a terminal `\endinput`
            // waits for the next file. Nothing observable is left over, but the flag goes nowhere.
            None => self.diagnose(
                Code::EndinputWithoutFile,
                span,
                "\\endinput with no file being read. Nothing is ended".into(),
            ),
        }
    }

    /// The frame a new line would come from: the innermost file or pseudo file, whatever token lists
    /// run above it. A boundary stops reading, so nothing below it can end.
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

    /// Whether an `\endinput` has set the flag and no file has taken it yet.
    pub(crate) fn pending_eof(&self) -> bool {
        match self.reading_frame().map(|at| &self.input[at]) {
            Some(Frame::File { mouth, .. }) => mouth.pending_eof(),
            Some(Frame::Pseudo { mouth, .. }) => mouth.pending_eof(),
            _ => false,
        }
    }

    /// Take the flag `\endinput` set, if it has not fired yet. tex.web's `force_eof` is one global,
    /// so the next file asking for a line takes it, even one opened after the `\endinput` on that line.
    pub(super) fn take_pending_eof(&mut self) -> bool {
        match self.reading_mouth().filter(|mouth| mouth.pending_eof()) {
            Some(mouth) => {
                mouth.release_eof();
                true
            }
            None => false,
        }
    }

    /// tex.web § 1335: TeX notes the groups and conditionals still open at `\end`, and goes on: notes, no
    /// errors (an input that runs out instead aborts the job without them, § 360). Each group stands where the
    /// document was as it opened, as e-TeX lists them.
    fn note_open(&mut self) {
        // Behind a gap, or in groups and conditionals a cut widened, satex may have left them open.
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

    /// The engine's `\end`: nothing after it is read, whatever file or token list it stood in (tex.web § 1335).
    pub fn end_job(&mut self) {
        self.job_ended = true;
        self.note_open();
        self.drop_conditionals(0);
        // `\end{document}` ends the job inside the environment it names.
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

/// What a file with extension `ext` is loaded as, by the kernel's `text` of its two extensions.
fn kind_of_extension(ext: &str, text: impl Fn(&str) -> Option<String>) -> Option<LoadKind> {
    if text("@clsextension").as_deref() == Some(ext) {
        Some(LoadKind::Class)
    } else if text("@pkgextension").as_deref() == Some(ext) {
        Some(LoadKind::Package)
    } else {
        None
    }
}
