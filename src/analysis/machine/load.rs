//! Loading files, end of input and end of job.

use super::*;

impl<'a> Machine<'a> {
    /// A file the run reads without loading it as TeX source (`\openin`, an
    /// image): it is one of the analysis's files all the same.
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

    /// Whether a package's load is being recorded for its cache.
    pub(crate) fn capturing_package(&self) -> bool {
        self.package_capture.is_some()
    }

    pub fn register_file(&mut self, path: String, kind: LoadKind) -> FileId {
        // One spelling per file, however its path was joined (Windows takes `/`,
        // and `dir//file` is `dir/file`): cold and replayed runs name it alike.
        let path = if cfg!(windows) { path.replace('\\', "/") } else { path };
        let path = match path.contains("//") {
            true => std::path::Path::new(&path).components().collect::<PathBuf>().to_string_lossy().into_owned(),
            false => path,
        };
        if self.file_ids.len() != self.out.files.len() {
            self.file_ids.clear();
            for (i, f) in self.out.files.iter().enumerate() {
                self.file_ids.entry(PathBuf::from(&f.path)).or_insert(i);
            }
        }
        if let Some(i) = self.file_index(&path) {
            // A file opened before it is loaded (`\IfFileExists` reads it with `\openin` on older
            // kernels) is the package or class its load makes it.
            let known = &mut self.out.files[i].kind;
            if *known == LoadKind::Input && kind.is_package() {
                *known = kind;
            }
            return i as FileId;
        }
        if self.cfg.verbose >= 1 {
            crate::util::progress::note!("satex: reading {path}");
        }
        // Two files of one run with the same name are indistinguishable in
        // every diagnostic that names one, so both are named by their
        // directory as well.
        let mut short = self.own_name(&path);
        let named = |f: &FileInfo| f.short == short;
        if self.out.files.iter().any(named) {
            for other in self.out.files.iter_mut().filter(|f| named(f)) {
                other.short = qualified_name(&other.path);
            }
            short = qualified_name(&path);
        }
        self.file_ids.insert(PathBuf::from(&path), self.out.files.len());
        self.read_stamps.entry(path.clone()).or_insert_with(|| crate::caches::format::stamp(Path::new(&path)));
        self.out.files.push(FileInfo { path, kind, short, built: false });
        self.out.entry.push(None);
        (self.out.files.len() - 1) as FileId
    }

    /// Take back every file registered after the first `len`: a stored segment named them and
    /// then did not fit. Left there, the read after it would record them as known before it.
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

    /// How diagnostics name a file: by its path from the main file's folder below that
    /// folder (an editor opens `sub/c.tex`, not `c.tex`), else by its base name.
    fn own_name(&self, path: &str) -> String {
        let below = Path::new(path).strip_prefix(&self.base).ok().filter(|r| r.components().count() > 1);
        below.and_then(Path::to_str).unwrap_or_else(|| base_name(path)).to_string()
    }

    /// `\input` has named a file: read it next. latex.ltx reads packages and
    /// classes this way too, in `\@onefilewithoptions`, with `\@currname` and
    /// `\@currext` naming the file and `\opt@⟨name⟩.⟨ext⟩` holding its options
    /// (ltclass.dtx).
    pub fn load(&mut self, name: &str, kind: LoadKind, span: Span, options: Vec<String>, required: Option<String>) {
        let copy = self.rehearsable().then(|| Box::new(self.clone()));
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
        // What the search looks for: the name with the directory the kernel
        // keeps in `\@currpath`, which is the only place a relative path
        // like `../template/` survives.
        let search = format!("{directory}{name}");
        // The load stands at the call from a file whose own text names the
        // file. A file the code of some other call opens stands at the
        // `\input` that opened it.
        let span = match self.file_call {
            Some((sym, call)) if self.call_names_file(sym, call, name) => call,
            _ => self.line_naming_file(name).unwrap_or(span),
        };
        let follow = match kind {
            _ if self.building_kernel => true,
            LoadKind::Package | LoadKind::Inherited => self.cfg.load.packages,
            LoadKind::Class => self.cfg.load.classes,
            _ => self.cfg.load.inputs || self.reading_format(),
        };
        let by = self.package();
        // `\input docstrip` reads the program whose batch-file commands
        // satex models. Its own code reads the `.dtx` and writes the files,
        // which an interpreter that does neither cannot follow.
        let modeled = self.docstrip && matches!(name, "docstrip" | "docstrip.tex");
        let mut status = if !follow || modeled {
            LoadStatus::NotFollowed
        } else if self.cfg.load.skip.iter().any(|p| p == name) {
            LoadStatus::Skipped
        } else if self.file_depth >= self.cfg.limits.file_depth {
            self.limit_reached("file_depth", span);
            LoadStatus::TooDeep
        } else {
            LoadStatus::NotFound
        };
        let resolved = if status == LoadStatus::NotFound {
            let base = self.base.clone();
            self.early_tool_file(name);
            let mut found = self.resolver.resolve(&search, kind, &base);
            // The directory is only where the kernel itself looked, so a
            // name that resolves without it names the same file.
            if found.is_none() && search != name {
                found = self.resolver.resolve(name, kind, &base);
            }
            found
        } else {
            None
        };
        // A file this run wrote is read as written (tex.web § 537).
        // One a program may have written holds text from outside the run: an unknown line, any lines.
        let written = match self.written_text(&search).filter(|_| status == LoadStatus::NotFound) {
            Some(None) if resolved.is_none() && self.engine_int(&format!("written.{name}")) != Some(1) => {
                self.read_outside = true;
                // the program's file, not the document's
                Rc::make_mut(&mut self.outputs).insert(Self::output_name(&search), None);
                Some(format!("{}\n", crate::engine::tex::UNKNOWN_ANY))
            }
            text => text.flatten(),
        };
        let resolved = match (&written, resolved) {
            (Some(_), None) => Some(self.base.join(&search)),
            (_, found) => found,
        };
        // Check if a case mismatch was detected when the resolve failed.
        if resolved.is_none()
            && status == LoadStatus::NotFound
            && let Some(found_name) = self.resolver.case_mismatch(&search, kind, &self.base)
        {
            let on_disk = self.intern(&found_name);
            status = LoadStatus::CaseMismatch { on_disk };
        }
        // A file this run has opened for writing is there to read, with what
        // satex, which writes nothing, does not have.
        if resolved.is_none()
            && status == LoadStatus::NotFound
            && self.engine_int(&format!("written.{name}")) == Some(1)
        {
            status = LoadStatus::NotFollowed;
        }

        // how many bytes are no UTF-8, and where the first stands
        let mut invalid = None;
        let source =
            resolved.as_ref().filter(|_| written.is_none()).and_then(|path| match crate::project::overlay::read_bytes(
                path,
            ) {
                Ok(bytes) => {
                    let (text, bad) = crate::engine::source::decode_counted(&bytes);
                    if bad > 0 {
                        let good = std::str::from_utf8(&bytes).map_or_else(|e| e.valid_up_to(), str::len);
                        let before = String::from_utf8_lossy(&bytes[..good]);
                        let line = before.rsplit('\n').next().unwrap_or_default();
                        invalid = Some((bad, before.matches('\n').count() as u32 + 1, line.chars().count() as u32 + 1));
                    }
                    // A `.dtx` read as an input is read the way docstrip reads it.
                    Some(match crate::project::literate::Literate::of(path) {
                        Some(crate::project::literate::Literate::Dtx) => {
                            crate::project::literate::code_view(&text, &self.resolver.guards(name, kind))
                        }
                        _ => text,
                    })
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
        self.note_unresolved(name, kind, status, None, span);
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
        // First read after the run wrote it, or after a program of the run that names no output may
        // have, by a name no project file gives: the file is built, never the document's code.
        if let Some(f) = file.map(usize::from).filter(|&f| f >= known) {
            let tool = self.outputs.contains_key(ANY_OUTPUT) && !self.project_file(span.file);
            self.out.files[f].built = self.written_named(&search).is_some() || tool;
        }
        // XeTeX reads a replacement character there and says so in the log, which satex does too;
        // LuaTeX stops with "String contains an invalid utf-8 sequence",
        // which satex cannot follow.
        if let Some((bytes, line, col)) = invalid {
            let (severity, then) = match self.out.plugins.engine {
                crate::project::config::Engine::LuaTeX => {
                    (Severity::Unsupported, "which luatex stops on. Read as XeTeX reads them")
                }
                _ => (Severity::Warning, "which xetex replaces by U+FFFD"),
            };
            let at = file.filter(|&f| self.own_file(f)).map_or(span, |file| Span { file, line, col });
            self.diagnose(
                severity,
                "invalid-utf8",
                at,
                format!("{name} holds bytes that are no UTF-8 ({bytes}), {then}"),
            );
        }
        // The file the run is about, loaded by the document made for it: the text it was
        // given, and no package to its own definitions.
        let about = self.alone.as_ref().map(|(text, _)| text.clone()).filter(|_| file == Some(self.out.main_file));
        let source = about.as_ref().map(|text| text.to_string()).or(source);
        let call = self.file_call.map(|(_, at)| at).filter(|at| self.own_file(at.file));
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
            depth: self.file_depth,
            certain: self.exact(),
            call,
        });
        let load = self.out.facts.loads.len() - 1;
        let (Some(source), Some(id)) = (source, file) else { return };
        if about.is_none() && !self.input_level_free(span) {
            return;
        }
        // Where this file's definitions become visible, expressed in the main
        // file: the load site, or whatever made the loading file visible.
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
        // The file the run is about stands where a main file does: what it loads is its own.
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
        // An `\endinput` still waiting on the line that opened this file
        // belongs to this file now (tex.web § 362), so the file ends after
        // its first line.  The package cache replays a file whole and would
        // record a truncated one, so a pending flag reads the file itself.
        let mut mouth = match self.pending_eof() || about.is_some() {
            true => Mouth::file(&source, id),
            false => self.open_package(&source, id, name, kind, span),
        };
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

    /// A `\documentclass`, `\usepackage` or `\RequirePackage` whose file the
    /// search did not find.  Everything the file would have defined is
    /// missing, so the run records the gap instead of carrying on as if the
    /// file defined nothing.
    pub(super) fn note_unresolved(
        &mut self,
        name: &str,
        kind: LoadKind,
        status: LoadStatus,
        _on_disk: Option<&str>,
        span: Span,
    ) {
        if !kind.is_package() {
            return;
        }
        let reason = match status {
            LoadStatus::NotFound => "was not found".to_string(),
            LoadStatus::CaseMismatch { on_disk } => {
                let disk_name = self.out.interner.name(on_disk);
                format!("is spelled `{disk_name}` on disk")
            }
            _ => return,
        };
        let Some(file) = crate::plugins::packages::file_of(name, kind) else { return };
        self.note_missing_file(&file, &reason, span);
    }

    /// `\@missingfileerror` (latex.ltx): the kernel raises it when the
    /// `\IfFileExists` of `\@onefilewithoptions` found nothing, and only
    /// then.  An `\IfFileExists` or `\InputIfFileExists` of the document's
    /// own raises nothing, so an optional file that is absent on purpose
    /// leaves no gap.
    pub(crate) fn note_missing_file_error(&mut self, text: &str, at: Span) {
        const MARKER: &str = "LaTeX Error: File `";
        let Some((_, rest)) = text.split_once(MARKER) else { return };
        let Some((file, _)) = rest.split_once("' not found") else { return };
        // Whatever the file, the prompt is answered with Return: the run goes on.
        self.missing_prompt = true;
        if self.building_kernel {
            self.kernel_lacks = true;
            crate::util::progress::note!("satex: the kernel reads `{file}`, which this TeX installation lacks");
            let message = format!("the kernel reads `{file}`, which was not found: what it defines is missing");
            self.diagnose(Severity::Unsupported, "kernel-file-missing", at, message);
        }
        // Return names the empty file `.tex` (latex.ltx's tools bundle has it). Without it the
        // kernel asks again for ever: what is left of the asking goes, as after the empty file.
        if file == ".tex" {
            self.missing_prompt = false;
            let message = "a prompt for a missing file never ends: Return reads `.tex`, which was not found either. \
                           The run goes on after the command that asked";
            self.diagnose(Severity::Unsupported, "missing-file-prompt", at, message.into());
            self.end_kernel();
            self.give_up_lists(false, true, true);
            return;
        }
        if !file.ends_with(".cls") && !file.ends_with(".sty") {
            return;
        }
        let file = file.to_string();
        self.note_missing_file(&file, "was not found", at);
    }

    /// The gap a class or package file that never loaded leaves behind.
    pub(super) fn note_missing_file(&mut self, file: &str, reason: &str, span: Span) {
        let (code, what) =
            if file.ends_with(".cls") { ("unresolved-class", "class") } else { ("unresolved-package", "package") };
        let sym = self.intern(file);
        let message = format!("{what} file `{file}` {reason}, so nothing it defines is in this analysis");
        self.note_gap_with(code, sym, span, Severity::Unsupported, message);
    }

    /// What latex.ltx is reading through `\input`: the package or class
    /// `\@currname` and `\@currext` name, with the options
    /// `\opt@⟨name⟩.⟨ext⟩` holds, when the file is theirs, else the file
    /// itself. `\@pkgextension`/`\@clsextension` say which extension is which.
    /// The directory comes back beside the name because the kernel keeps it
    /// apart in `\@currpath`: `\documentclass{../template/x}` is the class
    /// `x` read from `../template/`, so the name identifies the class and the
    /// directory only says where to look for it.
    pub(super) fn kernel_file(
        &self,
        name: &str,
        kind: LoadKind,
        options: Vec<String>,
    ) -> (String, String, LoadKind, Vec<String>) {
        let text = |cs: &str| -> Option<String> {
            let sym = self.out.interner.lookup(cs)?;
            let binding = self.env.slot(sym)?;
            let m = binding.meaning.as_macro()?;
            Some(crate::engine::source::as_written(&self.text_of(&m.replacement_text)).into_owned())
        };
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
        let kind = if text("@clsextension").as_deref() == Some(ext.as_str()) {
            LoadKind::Class
        } else if text("@pkgextension").as_deref() == Some(ext.as_str()) {
            LoadKind::Package
        } else {
            return plain();
        };
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or(String::new(), |parent| format!("{}/", parent.display()));
        let options = text(&crate::engine::source::recode(&format!("opt@{current}.{ext}")))
            .map(|list| crate::engine::tex::comma_split(&list))
            .unwrap_or_default();
        (current, directory, kind, options)
    }

    /// Whether the source text of the call `sym` at `call`, up to where its
    /// file is read now, names the file `name`, or the body of the macro it
    /// calls does: amsart.cls `\def`s `\@tempa` to `\RequirePackage{amsmath}`
    /// and calls `\@tempa` lines later.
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

    /// The line the innermost file is reading, when its text so far names
    /// the file `name`: a call whose arguments a lookahead took from the
    /// file before it was read as a call.
    pub(super) fn line_naming_file(&self, name: &str) -> Option<Span> {
        let stem = std::path::Path::new(name.trim_matches('"')).file_stem()?.to_string_lossy();
        let stem = crate::engine::source::recode(&stem);
        // A request on a project file's last line: the look for `[date]` after
        // `\RequirePackage{x}` read past it and ended the file's input level, as TeX does, but the
        // tokens the call still holds carry the line that names the file.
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
        // A request whose look for `[date]` read the line's end stands at the
        // start of the next line: it is the line before's.
        if line > 1 && mouth.text_since(line, 1).trim().is_empty() {
            line -= 1;
        }
        mouth.text_since(line, 1).contains(&*stem).then_some(Span { file: mouth.file, line, col: 1 })
    }

    /// Whether the file read now holds `name`'s text from the line of `at`
    /// on: a name package code builds by `\csname` carries the span of the
    /// call that made it, not text of the file. Unknown when the file is no
    /// longer read.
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

    /// A load request for a file the kernel has already loaded: latex.ltx's
    /// `\@onefilewithoptions` asks `\@ifl@aded\@currext\@currname` and, for
    /// a file it has, compares the options instead of reading it. The request
    /// is a load all the same.
    pub(super) fn note_repeated_load(&mut self, sym: Sym, arguments: &[Vec<Token>]) {
        let is = |args: &[Token], name: &str| matches!(args, [t] if t.cs().is_some_and(|s| self.out.interner.name(s) == name));
        match self.name(sym) {
            "@ifl@aded" if arguments.len() == 2 && is(&arguments[0], "@currext") => {
                let text = |m: &Self, cs: &str| {
                    let sym = m.out.interner.lookup(cs)?;
                    let macro_ = m.env.slot(sym)?.meaning.as_macro()?;
                    Some(m.text_of(&macro_.replacement_text))
                };
                let (Some(current), Some(ext)) = (text(self, "@currname"), text(self, "@currext")) else { return };
                // An older kernel (TeX Live 2019) passes the name itself: `\@ifl@aded\@currext{#1}`.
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
                let kind = if text(self, "@clsextension").as_deref() == Some(ext.as_str()) {
                    LoadKind::Class
                } else if text(self, "@pkgextension").as_deref() == Some(ext.as_str()) {
                    LoadKind::Package
                } else {
                    return;
                };
                // Only a request some file's text makes: one the code of a
                // hook or a package makes has no place in the document.
                let span = match self.file_call {
                    Some((sym, call)) if self.call_names_file(sym, call, &current) => Some(call),
                    _ => self.line_naming_file(&current),
                };
                let Some(span) = span else { return };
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
            // The request's options, compared with the first load's by
            // `\@expandtwoargs\@if@pti@ns{\@ptionlist{⟨name⟩.\@currext}}{⟨options⟩}`
            // (`\@ifpackagewith` asks with `\@pkgextension`).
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

    /// `\endinput` does not unwind the input stack: tex.web § 362 only sets
    /// `force_eof` for the file being read, so a running token list or
    /// argument scan finishes first, and the file ends when the reader comes
    /// back to it. A pseudo file is read by the same code in eTeX, so
    /// `\scantokens{\endinput}` ends the pseudo file, not the real one
    /// (etex.ch § 362).
    pub fn end_input(&mut self, span: Span) {
        match self.reading_mouth() {
            Some(mouth) => mouth.end_input(),
            // tex.web § 362 asks `force_eof` only where a file is read, so
            // a terminal `\endinput` waits for the next file to open.  satex
            // reads its input as a file, so nothing observable is left over,
            // but the run says the flag went nowhere.
            None => self.diagnose(
                Severity::Unsupported,
                "endinput-without-file",
                span,
                "\\endinput with no file being read. Nothing is ended".into(),
            ),
        }
    }

    /// The frame a new line would come from: the innermost file or pseudo
    /// file, whatever token lists are running above it.  A boundary is where
    /// reading stops, so nothing below it can end.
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

    /// Take the flag `\endinput` set, if it has not fired yet.  tex.web's
    /// `force_eof` is a single global, so the next file to ask for a line
    /// takes it, even one opened after the `\endinput` on the same line.
    pub(super) fn take_pending_eof(&mut self) -> bool {
        match self.reading_mouth().filter(|mouth| mouth.pending_eof()) {
            Some(mouth) => {
                mouth.release_eof();
                true
            }
            None => false,
        }
    }

    /// The engine's `\end`: nothing after it is read, whatever file or
    /// token list it stood in (tex.web § 1335).
    pub fn end_job(&mut self) {
        self.job_ended = true;
        // tex.web § 1335: TeX notes the groups still open, at the innermost's opener
        let open = self.env.open_group_spans();
        if let Some(&(_, opened)) = open.last() {
            let said = format!("(\\end occurred inside a group at level {})", open.len());
            self.diagnose(Severity::Warning, "mismatched-group", opened, said);
        }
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
