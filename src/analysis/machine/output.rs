//! Output files, streams, \write and shell escape.

use super::*;

impl<'a> Machine<'a> {
    /// The name `\openout` writes: `.tex` added when it has none (tex.web
    /// § 1374).
    pub(super) fn output_name(name: &str) -> String {
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        let file = name.rsplit('/').next().unwrap_or(name);
        if file.contains('.') { name.to_string() } else { format!("{name}.tex") }
    }

    /// `\immediate\openout`: the file is there, empty, from here on. With
    /// the stream unpinned, what it gets is unknown.
    pub(crate) fn open_output(&mut self, name: &str, known: bool) {
        self.side_effects += 1;
        let name = Self::output_name(name);
        for k in ["w", "h"] {
            let sym = self.engine_sym_fmt(format_args!("produced.{name}.{k}"));
            if self.env.get(sym).is_some() {
                self.set_engine(&format!("produced.{name}.{k}"), crate::engine::value::Value::Unknown, true);
            }
        }
        Rc::make_mut(&mut self.outputs).insert(name, known.then(String::new));
    }

    /// `\immediate\write18{command}`: a program the engine may run makes the
    /// files its `--outfile=` or `-o` options name, with content unknown,
    /// when every other argument names a file there (a converter such as
    /// `repstopdf` given its input). Under `-shell-restricted` only the
    /// programs of TeX Live's `shell_escape_commands` run.
    pub(crate) fn run_shell(&mut self, command: &str) {
        self.side_effects += 1;
        use crate::project::config::ShellEscape;
        const RESTRICTED: &str = "bibtex bibtex8 extractbb gregorio kpsewhich l3sys-query latexminted makeindex \
            memoize-extract.pl memoize-extract.py repstopdf r-mpost texosquery-jre8";
        let command = &*crate::engine::source::file_name(command);
        let mut words = command.split_whitespace().map(|w| w.trim_matches(|c| c == '"' || c == '\''));
        let Some(program) = words.next() else { return };
        let runs = match self.out.plugins.shell_escape() {
            ShellEscape::None => false,
            ShellEscape::Restricted => RESTRICTED.split_whitespace().any(|p| p == program),
            ShellEscape::Full => true,
        };
        if !runs {
            return;
        }
        let (mut outputs, mut inputs, mut options) = (Vec::new(), Vec::new(), false);
        while let Some(word) = words.next() {
            match word.split_once('=') {
                Some(("--outfile" | "-outfile", file)) => outputs.push(file.to_string()),
                _ if word == "-o" => outputs.extend(words.next().map(str::to_string)),
                _ if word.starts_with('-') => options = true,
                _ => inputs.push(word.to_string()),
            }
        }
        // A command line that names no output may write any file (latexminted's
        // config): from now on any file may be there, with unknown text.
        if outputs.is_empty() || command.chars().any(crate::engine::tex::is_unknown_char) {
            Rc::make_mut(&mut self.outputs).insert(ANY_OUTPUT.to_string(), None);
        }
        if command.chars().any(crate::engine::tex::is_unknown_char) {
            return;
        }
        let bytes: Vec<_> = inputs.iter().map(|name| self.input_bytes(name)).collect();
        if bytes.contains(&Some(None)) {
            return;
        }
        // epstopdf's page is the EPS bounding box (`Self::produced_page`);
        // `repstopdf` writes only where kpathsea's `openout_any=p` lets it.
        let page = match (&bytes[..], &outputs[..]) {
            ([Some(Some(eps))], [out]) if !options && matches!(program, "epstopdf" | "repstopdf") => {
                let safe = program == "epstopdf" || !(out.starts_with('/') || out.split('/').any(|c| c == ".."));
                crate::engine::pdfbox::eps_page_size(eps).filter(|_| safe)
            }
            _ => None,
        };
        for name in outputs {
            let name = name.strip_prefix("./").unwrap_or(&name).to_string();
            for (k, sp) in [("w", page.map(|p| p.0)), ("h", page.map(|p| p.1))] {
                self.set_engine(
                    &format!("produced.{name}.{k}"),
                    sp.map_or(crate::engine::value::Value::Unknown, crate::engine::value::Value::Int),
                    true,
                );
            }
            Rc::make_mut(&mut self.outputs).insert(name, None);
        }
    }

    /// The page size of the PDF file `name` this run made through
    /// `\write18` (`Self::run_shell`), where it is known: `Some(None)` when
    /// the run made that file with its size unknown, `None` when the run
    /// did not make it that way.
    pub(crate) fn produced_page(&mut self, name: &str) -> Option<Option<(i64, i64)>> {
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        if self.written_text(name)?.is_some() {
            return None;
        }
        // A stream still open on it may have written there since.
        if self.stream_files.values().any(|n| Self::output_name(n) == Self::output_name(name)) {
            return Some(None);
        }
        let w = self.engine_int(&format!("produced.{name}.w"));
        let h = self.engine_int(&format!("produced.{name}.h"));
        Some(w.zip(h))
    }

    /// A `\write` of `text` to `stream`: a `deferred` one waits for the
    /// next shipout. An unpinned stream may be any file.
    pub(crate) fn write_output(&mut self, stream: Option<i64>, text: &str) {
        self.side_effects += 1;
        // Any stream: each file open may get a line of unknown text.
        let Some(stream) = stream else {
            let open: Vec<String> = self.stream_files.values().map(|n| Self::output_name(n)).collect();
            self.file_writes += u64::from(!open.is_empty());
            let outputs = Rc::make_mut(&mut self.outputs);
            for name in &open {
                if let Some(slot) = outputs.get_mut(name) {
                    unknown_line(slot);
                }
            }
            return;
        };
        let Some(name) = self.stream_files.get(&stream).map(|n| Self::output_name(n)) else { return };
        let open = self.engine_int(&format!("write_open.{stream}"));
        if let Some(slot) = Rc::make_mut(&mut self.outputs).get_mut(&name) {
            self.file_writes += 1;
            match (open, slot.as_mut()) {
                (Some(0), _) => {}
                (Some(1), Some(file)) => each_text(file, |t| {
                    t.push_str(text);
                    t.push('\n');
                }),
                _ => unknown_line(slot),
            }
        }
    }

    /// A deferred `\openout`, `\write` or `\closeout`: a whatsit on every
    /// alternative (tex.web § 1341).
    pub(crate) fn defer(&mut self, what: Whatsit) {
        self.side_effects += 1;
        let pending = Rc::make_mut(&mut self.pending);
        if pending.is_empty() {
            pending.push(rpds::Vector::new());
        }
        pending.iter_mut().for_each(|alt| alt.push_back_mut(what.clone()));
    }

    /// tex.web § 1374: a shipout runs the whatsits deferred to it, in order,
    /// in the environment then (§ 1370). Alternatives run apart.
    pub(crate) fn ship_pending(&mut self) {
        // tex.web § 638: a page shipped, no output is dead.
        let dead = self.intern("deadcycles");
        self.env.set_value(dead, crate::engine::value::Value::Int(0), true);
        let alts = std::mem::take(&mut self.pending);
        let maybe = alts.len() > 1;
        self.apart(alts.iter(), |m, alt| alt.iter().for_each(|w| m.run_whatsit(w, maybe)));
    }

    /// One whatsit at shipout; `maybe`: an open or close may not happen.
    pub(super) fn run_whatsit(&mut self, what: &Whatsit, maybe: bool) {
        match what {
            Whatsit::Write { stream, text, span } => {
                // The written file grows: state no slot holds. Two writes of
                // one text in a row are not a loop that met its state again.
                self.env.effective += 1;
                let text = crate::analysis::observe::shipped(self, text);
                self.write_text(*stream, text, None, *span);
            }
            Whatsit::Open(stream, name) => self.open_or_close(stream.filter(|_| !maybe), Some(name)),
            Whatsit::Close(stream) => self.open_or_close(stream.filter(|_| !maybe), None),
            Whatsit::Lost(held) => {
                held.iter().for_each(|w| self.run_whatsit(w, true));
                self.write_output(None, "");
            }
        }
    }

    /// `f` for each item, each from the same files, which then join.
    pub(crate) fn apart<T>(&mut self, items: impl IntoIterator<Item = T>, mut f: impl FnMut(&mut Self, T)) {
        let bound = usize::from(self.cfg.limits.meaning_set);
        let start = self.outputs.clone();
        let mut joined: Option<Outputs> = None;
        for item in items {
            self.outputs = start.clone();
            f(self, item);
            joined = Some(joined.map_or_else(|| self.outputs.clone(), |j| join_outputs(&j, &self.outputs, bound)));
        }
        if let Some(joined) = joined {
            self.outputs = joined;
        }
    }

    /// What this run wrote to the file `\input` or `\openin` names: `None`
    /// when it wrote no such file, `Some(None)` when what it holds is unknown.
    /// The job's log is open from the first line on (tex.web § 534), its text unknown.
    pub(crate) fn written_text(&self, name: &str) -> Option<Option<String>> {
        self.written_named(name).or_else(|| self.outputs.get(ANY_OUTPUT).cloned().filter(|_| !name.trim().is_empty()))
    }

    /// [`Machine::written_text`] of a file the run surely made: not one a command that
    /// may write any file may have made.
    pub(crate) fn written_named(&self, name: &str) -> Option<Option<String>> {
        self.written_entry(name).map(|(_, text)| text)
    }

    /// [`Machine::written_named`] with the file's whole name: `\\input{a}` reads `a.tex`.
    pub(crate) fn written_entry(&self, name: &str) -> Option<(String, Option<String>)> {
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        [Self::output_name(name), name.to_string()]
            .into_iter()
            .find_map(|n| self.outputs.get(&n).cloned().map(|text| (n, text)))
            .or_else(|| (name.strip_suffix(".log") == Some(&self.job_name())).then(|| (name.to_string(), None)))
    }

    /// Counts a read or write of the `\read` streams: a package cache
    /// recorded without one serves every stream state ([`Machine::streams_used`]).
    pub(super) fn use_streams(&self) {
        self.read_stream(STREAM_SLOTS - 1);
    }

    /// Counts a read of the streams of `slot` ([`Machine::streams_read`]).
    fn read_stream(&self, slot: usize) {
        let n = self.streams_used.get() + 1;
        self.streams_used.set(n);
        self.streams_read[slot].set(n);
    }

    /// Reads stream `n`'s state: a use, unless the recording load set the stream itself
    /// before, so what it reads is its own doing whatever stream it began with.
    pub(super) fn use_stream(&self, n: i64) {
        let own = self.package_capture.as_ref().map(|c| c.stream_writes_from);
        if own.is_none_or(|from| self.streams_written.get(&n).is_none_or(|&at| at <= from)) {
            self.read_stream(stream_slot(n));
        }
    }

    /// Stream `n` is set (opened, closed, moved on): a recording stores its state as it ends.
    pub(super) fn wrote_stream(&mut self, n: i64) {
        self.stream_writes += 1;
        Rc::make_mut(&mut self.streams_written).insert(n, self.stream_writes);
    }

    /// The streams set since write `from` ([`Machine::wrote_stream`]).
    pub(in crate::analysis) fn streams_written_since(&self, from: u64) -> impl Iterator<Item = i64> + '_ {
        self.streams_written.iter().filter(move |&(_, &at)| at > from).map(|(&n, _)| n)
    }

    pub fn set_stream(&mut self, stream: Option<i64>, lines: Option<Vec<String>>) {
        self.side_effects += 1;
        let Some(stream) = stream else { return self.forget_streams() };
        self.wrote_stream(stream);
        match lines {
            Some(lines) => {
                Rc::make_mut(&mut self.streams).insert(stream, Rc::new(vec![At::exact(Rc::new(lines), 0)]));
            }
            // tex.web § 1275: a file that is not there leaves the stream
            // closed, which `\ifeof` reads as true.
            None => self.mark_closed(stream),
        }
    }

    /// What stream `stream` reads is not known; the others stay as known.
    pub fn unknown_stream(&mut self, stream: Option<i64>) {
        self.use_streams();
        self.side_effects += 1;
        let Some(stream) = stream else { return self.forget_streams() };
        let streams = Rc::make_mut(&mut self.streams);
        // Widened, an absent stream is unknown: a closed one says so.
        if !streams.contains_key(&ANY_STREAM) {
            for s in 0..16 {
                streams.entry(s).or_insert_with(|| Rc::new(vec![At::closed()]));
            }
            streams.insert(ANY_STREAM, Rc::new(Vec::new()));
        }
        streams.remove(&stream);
    }

    pub fn close_in(&mut self, stream: Option<i64>) {
        self.side_effects += 1;
        let Some(stream) = stream else { return self.forget_streams() };
        self.mark_closed(stream);
    }

    /// A stream is closed. Dropping it says so, except after a widening, where the
    /// table has to say it outright, keeping it unchanged when no widening happened.
    pub(super) fn mark_closed(&mut self, stream: i64) {
        self.side_effects += 1;
        self.wrote_stream(stream);
        let widened = self.streams.contains_key(&ANY_STREAM);
        if widened {
            self.use_streams();
        }
        let streams = Rc::make_mut(&mut self.streams);
        match widened {
            true => {
                streams.insert(stream, Rc::new(vec![At::closed()]));
            }
            false => {
                streams.remove(&stream);
            }
        }
    }

    /// `\openin` or `\closein` through a number satex could not pin down: it may have
    /// reached any stream, so no stream's state is known from here on (tex.web § 1275).
    pub fn forget_streams(&mut self) {
        self.use_streams();
        let streams = Rc::make_mut(&mut self.streams);
        streams.clear();
        streams.insert(ANY_STREAM, Rc::new(Vec::new()));
    }

    /// A stream that was never opened, or whose file was not found, is at
    /// end. An open one is at end only once a read has found no line left
    /// (tex.web § 485 closes it then), so the last line is read with
    /// `\ifeof` false.
    /// `None` once a number satex could not pin down opened or closed one.
    pub fn stream_at_end(&self, stream: i64) -> Option<bool> {
        self.use_stream(stream);
        // What the table holds was learned after the last widening.
        if let Some(texts) = self.streams.get(&stream) {
            // Only a `\read` past the last line closes it (tex.web § 486): a read of an
            // unknown line counts the closed place among its places ([`Machine::take_stream_line`]).
            let mut ends = texts.iter().flat_map(|t| t.places().map(|p| p.lo == CLOSED).collect::<Vec<_>>());
            let first = ends.next()?;
            return ends.all(|e| e == first).then_some(first);
        }
        if self.streams.contains_key(&ANY_STREAM) {
            return None;
        }
        Some(true)
    }

    /// Whether `\read` and `\readline` take a line from the stream rather
    /// than from the terminal (tex.web § 484). `None` where the number or
    /// the stream's state is not known.
    pub(crate) fn stream_open(&mut self, stream: Option<i64>) -> Option<bool> {
        let n = stream?;
        if !(0..16).contains(&n) {
            return Some(false);
        }
        self.stream_at_end(n).map(|at_end| !at_end)
    }

    /// A stream that may stand at several places, read or tested: a path
    /// for each place (a text and a line of it), exact on it. Past the
    /// paths a choice may part into, it is unknown.
    pub(crate) fn pin_stream(&mut self, stream: Option<i64>, by: Sym, span: Option<Span>) {
        match stream {
            Some(n) => self.use_stream(n),
            None => self.use_streams(),
        }
        let span = span.unwrap_or(self.region.span);
        let Some(texts) = stream.and_then(|n| self.streams.get(&n)).cloned() else { return };
        let mut places: Vec<At> = Vec::new();
        for p in texts.iter().flat_map(At::places) {
            if !places.contains(&p) {
                places.push(p);
            }
        }
        if places.len() < 2 {
            return;
        }
        let n = stream.expect("a stream the table holds has a number");
        let pinned = places.len() <= usize::from(self.cfg.limits.value_set)
            && self.split(by, span, places.len(), |m, arm| {
                // Places a join or an unknown line left: the arm holds only
                // where the other facts fit this place.
                m.joined_arm();
                Rc::make_mut(&mut m.streams).insert(n, Rc::new(vec![places[arm].clone()]));
                true
            });
        if !pinned {
            self.unknown_stream(stream);
        }
    }

    /// A pinned stream `\openin` left unread takes its file's text now, at its first
    /// `\read` (tex.web § 483): the run depends on what the file holds from here on.
    pub(crate) fn load_stream(&mut self, stream: Option<i64>, by: Sym, span: Span) {
        let Some(n) = stream else { return };
        let file = self.streams.get(&n).and_then(|t| match &t[..] {
            [at] => deferred_file(at).map(std::path::PathBuf::from),
            _ => None,
        });
        let Some(path) = file else { return };
        self.out.facts.raw_read.insert(path.display().to_string());
        // The first `\read` takes the text: the file is one the run read from here ([`Machine::open_in`]).
        self.register_file(path.display().to_string(), LoadKind::Input);
        let bytes = crate::project::overlay::read_bytes(&path).unwrap_or_default();
        let text = self.pick_text(by, span, crate::engine::source::decode(&bytes));
        let lines = text.lines().map(str::to_string).collect();
        Rc::make_mut(&mut self.streams).insert(n, Rc::new(vec![At::exact(Rc::new(lines), 0)]));
    }

    pub fn take_stream_line(&mut self, stream: i64) -> Option<String> {
        self.choose_stream_line(stream);
        self.use_stream(stream);
        // The lines stay shared. Only the position moves, so a snapshot of
        // the streams costs nothing however long the file is.
        let texts = Rc::make_mut(&mut self.streams).get_mut(&stream)?;
        let [At { lines, lo: next, hi }] = &mut Rc::make_mut(texts)[..] else { return None };
        if next != hi {
            return None;
        }
        let Some(line) = lines.get(*next).cloned() else {
            self.close_in(Some(stream));
            return None;
        };
        *next += 1;
        *hi = *next;
        // An unknown line stands for any number of lines, none too: past it
        // the stream stands on it, after it, or a line further, closed past
        // the end ([`unknown_line`]).
        if is_unknown_line(&line) {
            *next -= 1;
            *hi = if *next + 2 >= lines.len() { CLOSED } else { *next + 2 };
        }
        self.carried.stream_read = Some((stream, *next, lines.len(), self.out.steps));
        // A line read from a file is input read, as one the mouth reads is:
        // a loop over a data file (expl3's `\ior_map_variable:NNn` over
        // UnicodeData.txt) makes progress with every line.
        self.source_progress += 1;
        self.lines_read += 1;
        self.env.clear_recent();
        self.read_on(self.region.span, true);
        // tex.web § 31 `input_ln`: trailing spaces are dropped.
        Some(line.trim_end_matches(' ').to_string())
    }

    /// The line at the stream's place, when a join of build runs left it one of
    /// several ([`crate::engine::tex::LINE_OR`]): a path per line, on which the
    /// stream holds it. No line moves the stream past it, to the next. Where no
    /// more paths may part, it is an unknown line: any lines, none too.
    pub(super) fn choose_stream_line(&mut self, stream: i64) {
        loop {
            let Some([At { lines, lo, hi }]) = self.streams.get(&stream).map(|t| &t[..]) else { return };
            let Some(line) = (lo == hi).then(|| lines.get(*lo)).flatten() else { return };
            if !line.contains(crate::engine::tex::LINE_OR) {
                return;
            }
            let choices: Vec<String> = line.split(crate::engine::tex::LINE_OR).map(str::to_string).collect();
            let at = *lo;
            let span = self.region.span;
            let mut taken = None;
            let parted = self.split(self.unknown, span, choices.len(), |_, arm| {
                taken = Some(arm);
                true
            });
            let chosen = match taken.filter(|_| parted) {
                Some(i) => choices[i].clone(),
                None => crate::engine::tex::UNKNOWN_ANY.to_string(),
            };
            let Some(texts) = Rc::make_mut(&mut self.streams).get_mut(&stream) else { return };
            let [At { lines, lo, hi }] = &mut Rc::make_mut(texts)[..] else { return };
            if chosen.is_empty() {
                (*lo, *hi) = (at + 1, at + 1);
                self.source_progress += 1;
                continue;
            }
            Rc::make_mut(lines)[at] = chosen;
            return;
        }
    }

    /// A line of a file the mouth reads, when a join of build runs left it one
    /// of several ([`crate::engine::tex::LINE_OR`]): read as `\\ifcase` over an
    /// unknown number with an arm per line (an empty one for no line), so the arms
    /// part and join at its `\\fi` like any undecided conditional, inside the
    /// command that reads the file too. The line itself reads as an empty comment,
    /// so the lines keep their numbers. A line holding a conditional, or read where
    /// `%` is no comment, is a line of unknown text.
    pub(super) fn choose_line(&mut self, choices: &[String]) {
        let Some(Frame::File { mouth, .. }) = self.input.last() else { return };
        let span = mouth.here();
        let comment = self.catcodes.get('%') == Catcode::Comment;
        let arms: Vec<Vec<Token>> = choices.iter().map(|c| self.tokenize_written(c, span)).collect();
        let conditional = |m: &Self, t: &Token| {
            t.cs().is_some_and(|s| {
                matches!(
                    m.env.meaning(s).prim(),
                    Some(Primitive::If(_) | Primitive::Fi | Primitive::Else | Primitive::Or)
                )
            })
        };
        let plain = comment && !arms.iter().flatten().any(|t| conditional(self, t));
        let text = if plain { "%".to_string() } else { crate::engine::tex::UNKNOWN_ANY.to_string() };
        if let Some(Frame::File { mouth, .. }) = self.input.last_mut() {
            Rc::make_mut(mouth).put_line(&text);
        }
        if !plain {
            return;
        }
        let prim = |m: &mut Self, name: &str, p: Primitive| {
            let sym = m.intern(&format!("\u{2}line choice:{name}"));
            if m.env.slot(sym).is_none() {
                m.env.constant(sym, crate::engine::env::Binding::builtin(Meaning::Primitive(p)));
            }
            Token::new(Tok::Cs(sym), span)
        };
        let num = crate::engine::value::Num::range(0, arms.len() as i64 - 1);
        let mut toks = vec![prim(self, "ifcase", Primitive::If(crate::engine::builtins::Cond::Case))];
        toks.extend(self.digits_in(num, span));
        toks.push(Token::new(Tok::Chr(' ', Catcode::Space), span));
        for (i, arm) in arms.into_iter().enumerate() {
            if i > 0 {
                toks.push(prim(self, "or", Primitive::Or));
            }
            toks.extend(arm);
        }
        toks.push(prim(self, "fi", Primitive::Fi));
        self.push_tokens(toks.into());
    }
}
