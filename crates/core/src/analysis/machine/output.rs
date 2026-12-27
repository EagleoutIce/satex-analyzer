//! Output files, streams, \write and shell escape.

use super::*;
use crate::analysis::facts::Code;
use crate::engine::value::Value;

impl<'a> Machine<'a> {
    /// The name `\openout` writes: `.tex` added if none (tex.web § 1374).
    pub fn output_name(name: &str) -> String {
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        let file = name.rsplit('/').next().unwrap_or(name);
        if file.contains('.') { name.to_string() } else { format!("{name}.tex") }
    }

    /// The file `name` holds `text` from here on, whatever it held before.
    pub(super) fn output_anew(&mut self, name: String, text: Option<String>) {
        *self.output_uses.opened.entry(name.clone()).or_default() += 1;
        Rc::make_mut(&mut self.outputs).insert(name, text);
    }

    /// `\immediate\openout`: the file exists, empty, from here on. Unknown text if the stream is unpinned.
    pub(crate) fn open_output(&mut self, name: &str, known: bool) {
        self.side_effects += 1;
        let name = Self::output_name(name);
        for k in ["w", "h"] {
            let sym = self.engine_sym_fmt(format_args!("produced.{name}.{k}"));
            if self.env.get(sym).is_some() {
                self.set_engine(&format!("produced.{name}.{k}"), crate::engine::value::Value::Unknown, true);
            }
        }
        if let Some(origins) = &mut self.out.origins {
            origins.remove(&name);
        }
        self.output_anew(name, known.then(String::new));
    }

    /// The document hands `command` to the shell by `channel`: `|` (web2c's pipe files), or the Lua function that runs
    /// it. Whether this build may run it.
    pub(crate) fn program(&mut self, command: &str, channel: &str, span: Span) -> bool {
        let command = command.trim().trim_matches('"');
        self.occurrence(OccKind::ShellEscape, command.to_string(), Some(channel.to_string()), span);
        self.run_shell(command)
    }

    /// Lua wrote, moved or removed the file `name`: what it holds is unknown from here on.
    pub(crate) fn lua_wrote(&mut self, name: &str) {
        self.side_effects += 1;
        let name = name.strip_prefix("./").unwrap_or(name).to_string();
        self.output_anew(name, None);
    }

    /// Lua may have changed the directory of the run: what it finds and makes from here on is not known.
    pub(crate) fn change_directory(&mut self, by: Sym, span: Span) {
        self.side_effects += 1;
        let outputs = Rc::make_mut(&mut self.outputs);
        outputs.insert(MOVED.to_string(), None);
        outputs.insert(ANY_OUTPUT.to_string(), None);
        let message =
            "`lfs.chdir` changes the directory of the run: the document's files read from here on are not known";
        self.note_gap_with(Code::LuaDirectory, by, span, message.into());
    }

    /// Whether TeX may find another file than `path`, or none ([`Machine::change_directory`]).
    pub(crate) fn elsewhere(&self, path: &std::path::Path) -> bool {
        self.outputs.contains_key(MOVED) && !self.out.distribution.roots.iter().any(|root| path.starts_with(root))
    }

    /// `\immediate\write18{command}`: a program may make the files its `--outfile=` or `-o` options name, with unknown
    /// content, if every other argument names a file there (`repstopdf` given its input). Under `-shell-restricted`
    /// only TeX Live's `shell_escape_commands` run. Whether it may run.
    pub(crate) fn run_shell(&mut self, command: &str) -> bool {
        self.side_effects += 1;
        use crate::project::config::ShellEscape;
        const RESTRICTED: &str = "bibtex bibtex8 extractbb gregorio kpsewhich l3sys-query latexminted makeindex \
            memoize-extract.pl memoize-extract.py repstopdf r-mpost texosquery-jre8";
        let command = &*crate::engine::source::file_name(command);
        let mut words = command.split_whitespace().map(|w| w.trim_matches(|c| c == '"' || c == '\''));
        let Some(program) = words.next() else { return false };
        let runs = match self.shell_escape() {
            ShellEscape::None => false,
            ShellEscape::Restricted => RESTRICTED.split_whitespace().any(|p| p == program),
            ShellEscape::Full => true,
        };
        if !runs {
            return false;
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
        // A command line naming no output may write any file (latexminted's config): any file may now hold unknown text.
        if outputs.is_empty() || command.chars().any(crate::engine::tex::is_unknown_char) {
            Rc::make_mut(&mut self.outputs).insert(ANY_OUTPUT.to_string(), None);
        }
        if command.chars().any(crate::engine::tex::is_unknown_char) {
            return true;
        }
        let bytes: Vec<_> = inputs.iter().map(|name| self.input_bytes(name)).collect();
        if bytes.contains(&Some(None)) {
            return true;
        }
        // epstopdf's page is the EPS bounding box (`Self::produced_page`). `repstopdf` writes only where `openout_any=p` lets it.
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
            self.output_anew(name, None);
        }
        true
    }

    /// The page size of PDF `name` made by `\write18` (`Self::run_shell`): `Some(None)` if its size is unknown, `None` if not made so.
    pub(crate) fn produced_page(&mut self, name: &str) -> Option<Option<(i64, i64)>> {
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        if self.written_text(name)?.is_some() {
            return None;
        }
        // A stream still open on it may have written since.
        self.note_outputs();
        if self.stream_files.values().any(|n| Self::output_name(n) == Self::output_name(name)) {
            return Some(None);
        }
        let w = self.engine_int(&format!("produced.{name}.w"));
        let h = self.engine_int(&format!("produced.{name}.h"));
        Some(w.zip(h))
    }

    /// A `\write` of `text` to `stream`. A `deferred` one waits for the next shipout. An unpinned stream may be any file.
    pub(crate) fn write_output(&mut self, stream: Option<i64>, text: &str) {
        self.side_effects += 1;
        // Any stream: each open file may get a line of unknown text.
        let Some(stream) = stream else {
            self.note_outputs();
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
        let Some(name) = self.stream_file(stream).map(|n| Self::output_name(n)) else { return };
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

    /// A deferred `\openout`, `\write` or `\closeout`: a whatsit on every alternative (tex.web § 1341).
    pub(crate) fn defer(&mut self, what: Whatsit) {
        self.side_effects += 1;
        let pending = Rc::make_mut(&mut self.pending);
        if pending.is_empty() {
            pending.push(rpds::Vector::new());
        }
        pending.iter_mut().for_each(|alt| alt.push_back_mut(what.clone()));
    }

    /// How many whatsits wait for the next shipout: where a box opened, so that the `\write`s
    /// deferred since are the box's own ([`Machine::box_writes`]).
    pub(crate) fn pending_count(&self) -> u32 {
        self.pending.first().map_or(0, |alt| alt.len() as u32)
    }

    /// The `\write`s deferred since `from` ([`Machine::pending_count`]), which a box made then
    /// holds: `[spent, stream, text, …]`, unspent, as the build already deferred them once. Each
    /// later use of the box puts them on the list again ([`Machine::box_writes_again`]).
    pub(crate) fn box_writes(&self, from: u32) -> Option<Value> {
        if self.pending.len() > 1 {
            self.note_held_writes();
        }
        let [alt] = self.pending.as_slice() else { return None };
        // by index: a long wait for the shipout is not walked again at each box
        let held: Vec<Value> = (from as usize..alt.len())
            .filter_map(|i| match alt.get(i)? {
                Whatsit::Write { stream, text, .. } => {
                    Some([Value::Int(stream.unwrap_or(ANY_STREAM)), Value::Toks(text.clone())])
                }
                _ => None,
            })
            .flatten()
            .collect();
        (!held.is_empty()).then(|| Value::Facts(std::iter::once(Value::Int(0)).chain(held).collect()))
    }

    /// A box holding `writes` ([`Machine::box_writes`]) is used: the first use is the one its build
    /// deferred, each later one writes again (tex.web § 1374 ships every copy's whatsits), at the
    /// document's call that used it. Returns the writes marked spent.
    pub(crate) fn box_writes_again(&mut self, writes: &[Value]) -> Option<Value> {
        if writes.first() == Some(&Value::Int(0)) {
            return Some(Value::Facts(std::iter::once(Value::Int(1)).chain(writes[1..].iter().cloned()).collect()));
        }
        let span = self.file_call.map_or_else(Span::default, |(_, at)| at);
        let (pairs, rest) = writes[1..].as_chunks::<2>();
        if !rest.is_empty() {
            // Paths left different ones in the box: any file may get any lines.
            self.write_output(None, "");
        }
        for pair in pairs {
            let [Value::Int(stream), Value::Toks(text)] = pair else { continue };
            let shown = crate::analysis::observe::shipped_later(self, text);
            self.written(WriteText {
                stream: Some(*stream).filter(|s| *s != ANY_STREAM),
                text: shown.into(),
                line: None,
                later: Some(text.clone()),
                lines: Rc::from([]),
                span,
            });
        }
        None
    }

    /// tex.web § 1374: a shipout runs its deferred whatsits in order, in the environment then (§ 1370). Alternatives run apart.
    pub(crate) fn ship_pending(&mut self) {
        // tex.web § 638: a shipped page leaves no output dead.
        let dead = self.intern("deadcycles");
        self.env.set_value(dead, crate::engine::value::Value::Int(0), true);
        self.note_held_writes();
        let alts = std::mem::take(&mut self.pending);
        let maybe = alts.len() > 1;
        self.apart(alts.iter(), |m, alt| {
            let running = !m.halted;
            for w in alt.iter() {
                m.run_whatsit(w, maybe);
                // tex.web § 93: nothing is shipped after a fatal stop.
                if running && m.halted {
                    break;
                }
            }
        });
        // Which page or box holds a `\latelua` is not followed, and a box may ship again: it waits for each shipout.
        let mut late = rpds::Vector::new();
        for w in alts.iter().flat_map(|alt| alt.iter()) {
            let within = if let Whatsit::Lost(held) = w { &held[..] } else { std::slice::from_ref(w) };
            for w in within.iter().filter(|w| matches!(w, Whatsit::Lua { .. })) {
                if !late.iter().any(|other| other == w) {
                    late.push_back_mut(w.clone());
                }
            }
        }
        if !late.is_empty() {
            self.pending = Rc::new(vec![late]);
        }
    }

    /// One whatsit at shipout. `maybe`: an open or close may not happen.
    pub(super) fn run_whatsit(&mut self, what: &Whatsit, maybe: bool) {
        match what {
            Whatsit::Write { stream, text, span } => {
                // The written file grows, a state no slot holds. Two equal writes in a row are no loop.
                self.env.effective += 1;
                let running = !self.halted;
                self.scratch.shipping = text.iter().map(|t| t.span).find(|s| self.own_file(s.file));
                let text = crate::analysis::observe::shipped(self, text);
                self.scratch.shipping = None;
                // A fatal stop leaves the text it was expanding unwritten.
                if !(running && self.halted) {
                    self.write_text(*stream, text, None, *span);
                }
            }
            Whatsit::Open(stream, name) => self.open_or_close(stream.filter(|_| !maybe), Some(name)),
            Whatsit::Close(stream) => self.open_or_close(stream.filter(|_| !maybe), None),
            Whatsit::Fatal(message, span) if !maybe => self.fatal_error(Code::IllegalInMode, message.clone(), *span),
            Whatsit::Fatal(..) => {}
            Whatsit::Lua { code, by, span } => code.shipped(self, *by, *span),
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

    /// The file `stream` was opened on, if any. No stream has a negative number (tex.web § 1370).
    pub(crate) fn stream_file(&self, stream: i64) -> Option<&String> {
        if stream >= 0 {
            self.note_outputs();
        }
        self.stream_files.get(&stream)
    }

    /// What this run wrote to the file `\input` or `\openin` names: `None` if none, `Some(None)` if its text is unknown.
    /// The job's log is open from the first line on (tex.web § 534), its text unknown.
    pub(crate) fn written_text(&self, name: &str) -> Option<Option<String>> {
        self.written_named(name)
            .or_else(|| (Self::may_have_made(&self.outputs, name) && !name.trim().is_empty()).then_some(None))
    }

    /// Whether the run may have made the file `name`, and may not: some path wrote it, or a program any file.
    pub(super) fn may_have_made(outputs: &Outputs, name: &str) -> bool {
        let one = |n: &str| outputs.contains_key(&format!("{MAY_OUTPUT}{n}"));
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        !outputs.is_empty() && (outputs.contains_key(ANY_OUTPUT) || one(name) || one(&Self::output_name(name)))
    }

    /// [`Machine::written_text`] of a file the run surely made, not one a command writing any file may have made.
    pub(crate) fn written_named(&self, name: &str) -> Option<Option<String>> {
        self.written_entry(name).map(|(_, text)| text)
    }

    /// [`Machine::written_named`] with the file's whole name: `\\input{a}` reads `a.tex`.
    pub(crate) fn written_entry(&self, name: &str) -> Option<(String, Option<String>)> {
        self.note_written(name);
        let found = self.entry_in(&self.outputs, name);
        if let Some((name, _)) = &found {
            self.output_read(name);
        }
        found
    }

    /// Counts a read of the text written to `name` ([`OutputUses`]).
    pub(super) fn output_read(&self, name: &str) {
        let mut read = self.output_uses.read.borrow_mut();
        match read.get_mut(name) {
            Some(n) => *n += 1,
            None => _ = read.insert(name.to_string(), 1),
        }
    }

    /// The writes held at `t`, had the run it is a later state of held this run's at `c`, where both meet: those it
    /// deferred since follow this run's. `None` where that run looked at the held ones since
    /// ([`Machine::note_held_writes`]: a shipout runs them), or where paths hold them apart.
    pub(super) fn held_on(&self, c: &Machine, t: &Machine) -> Option<super::Pending> {
        if self.pending == c.pending {
            return Some(t.pending.clone());
        }
        if t.state_used.pending != c.state_used.pending {
            return None;
        }
        let one = |m: &Machine| match m.pending.as_slice() {
            [] => Some(rpds::Vector::new()),
            [alt] => Some(alt.clone()),
            _ => None,
        };
        let (mut end, met, then) = (one(self)?, one(c)?, one(t)?);
        if then.len() < met.len() || !met.iter().zip(then.iter()).all(|(a, b)| a == b) {
            return None;
        }
        then.iter().skip(met.len()).for_each(|w| end.push_back_mut(w.clone()));
        Some(Rc::new(vec![end]))
    }

    /// The files written at `t`, had the run it is a later state of held this run's at `c`, where both meet: what
    /// it added since follows this run's text. With the uses counted on. `None` where one of the two wrote another
    /// file, where that run read a text held otherwise since, or where what it added is not known alone.
    pub(super) fn written_on(&self, c: &Machine, t: &Machine) -> Option<(Outputs, OutputUses)> {
        if !self.outputs.keys().eq(c.outputs.keys()) {
            return None;
        }
        // Of several texts, or after a line of unknown text, what a `\write` adds hangs on the text before it.
        let plain =
            |t: &str| !t.contains(crate::engine::tex::TEXT_OR) && !t.lines().next_back().is_some_and(is_unknown_line);
        let mut end = t.outputs.clone();
        for (name, mine) in self.outputs.iter() {
            let (met, then) = (&c.outputs[name], t.outputs.get(name));
            let since = |of: &std::collections::BTreeMap<_, u64>, at: &std::collections::BTreeMap<_, u64>| {
                of.get(name) != at.get(name)
            };
            if mine == met {
                continue;
            }
            if since(&t.output_uses.read.borrow(), &c.output_uses.read.borrow()) {
                return None;
            }
            if since(&t.output_uses.opened, &c.output_uses.opened) {
                continue;
            }
            let text = match (mine, met, then?) {
                (mine, met, then) if met == then => mine.clone(),
                (Some(mine), Some(met), Some(then)) if [mine, met, then].iter().all(|t| plain(t)) => {
                    Some(format!("{mine}{}", then.strip_prefix(met.as_str())?))
                }
                _ => return None,
            };
            Rc::make_mut(&mut end).insert(name.clone(), text);
        }
        let on = |mine: &std::collections::BTreeMap<String, u64>,
                  met: &std::collections::BTreeMap<_, u64>,
                  then: &std::collections::BTreeMap<_, u64>| {
            let mut sum = mine.clone();
            for (name, n) in then {
                *sum.entry(String::clone(name)).or_default() += n - met.get(name).copied().unwrap_or(0);
            }
            sum
        };
        let [a, b, d] = [self, c, t].map(|m| &m.output_uses);
        let read = on(&a.read.borrow(), &b.read.borrow(), &d.read.borrow());
        Some((end, OutputUses { opened: on(&a.opened, &b.opened, &d.opened), read: read.into() }))
    }

    /// [`Machine::written_entry`] in `outputs`.
    pub(super) fn entry_in(&self, outputs: &Outputs, name: &str) -> Option<(String, Option<String>)> {
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        [Self::output_name(name), name.to_string()]
            .into_iter()
            .find_map(|n| outputs.get(&n).cloned().map(|text| (n, text)))
            .or_else(|| (name.strip_suffix(".log") == Some(&self.job_name())).then(|| (name.to_string(), None)))
    }

    /// Counts a read or write of the `\read` streams. A package cache recorded without one serves every stream state ([`Machine::streams_used`]).
    pub(super) fn use_streams(&self) {
        self.read_stream(STREAM_SLOTS - 1);
    }

    /// Counts a read of the streams of `slot` ([`Machine::streams_read`]).
    fn read_stream(&self, slot: usize) {
        let n = self.streams_used.get() + 1;
        self.streams_used.set(n);
        self.streams_read[slot].set(n);
    }

    /// Reads stream `n`'s state: a use, unless the recording load set the stream itself before.
    pub(super) fn use_stream(&self, n: i64) {
        let own = self.package_capture.as_ref().map(|c| c.stream_writes_from);
        if own.is_none_or(|from| self.streams_written.get(&n).is_none_or(|&at| at <= from)) {
            self.read_stream(stream_slot(n));
        }
    }

    /// Stream `n` is set (opened, closed, moved on). A recording stores its state as it ends.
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
            // tex.web § 1275: a missing file leaves the stream closed, which `\ifeof` reads as true.
            None => self.mark_closed(stream),
        }
    }

    /// What stream `stream` reads is not known; the others stay as known.
    pub fn unknown_stream(&mut self, stream: Option<i64>) {
        self.use_streams();
        self.side_effects += 1;
        let Some(stream) = stream else { return self.forget_streams() };
        let streams = Rc::make_mut(&mut self.streams);
        // Widened, an absent stream is unknown, a closed one says so.
        if !streams.contains_key(&ANY_STREAM) {
            for s in 0..STREAMS {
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

    /// A stream is closed. After a widening the table must say so outright, else dropping the entry suffices.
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

    /// `\openin` or `\closein` through an unpinned number may reach any stream, so no stream state is known (tex.web § 1275).
    pub fn forget_streams(&mut self) {
        self.use_streams();
        let streams = Rc::make_mut(&mut self.streams);
        streams.clear();
        streams.insert(ANY_STREAM, Rc::new(Vec::new()));
    }

    /// A stream never opened, or whose file was missing, is at end. An open one is at end only once a read found no line
    /// left (tex.web § 485), so the last line is read with `\ifeof` false.
    /// `None` once an unpinned number opened or closed a stream.
    pub fn stream_at_end(&self, stream: i64) -> Option<bool> {
        self.use_stream(stream);
        // The table holds what was learned after the last widening.
        if let Some(texts) = self.streams.get(&stream) {
            // Only a `\read` past the last line closes it (tex.web § 486). A read of an unknown line counts the closed place
            // among its places ([`Machine::take_stream_line`]).
            let mut ends = texts.iter().flat_map(|t| t.places().map(|p| p.lo == CLOSED).collect::<Vec<_>>());
            let first = ends.next()?;
            return ends.all(|e| e == first).then_some(first);
        }
        if self.streams.contains_key(&ANY_STREAM) {
            return None;
        }
        Some(true)
    }

    /// Whether `\read` and `\readline` take a line from the stream, not the terminal (tex.web § 484). `None` if unknown.
    pub(crate) fn stream_open(&mut self, stream: Option<i64>) -> Option<bool> {
        let n = stream?;
        if !(0..STREAMS).contains(&n) {
            return Some(false);
        }
        self.stream_at_end(n).map(|at_end| !at_end)
    }

    /// A stream at several possible places: a path per place, exact on it. Past the paths a choice may part into, it is unknown.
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
                // Places left by a join or an unknown line: the arm holds only where the other facts fit.
                m.joined_arm();
                Rc::make_mut(&mut m.streams).insert(n, Rc::new(vec![places[arm].clone()]));
                true
            });
        if !pinned {
            self.unknown_stream(stream);
        }
    }

    /// A pinned stream left unread by `\openin` takes its file's text at its first `\read` (tex.web § 483).
    pub(crate) fn load_stream(&mut self, stream: Option<i64>, by: Sym, span: Span) {
        let Some(n) = stream else { return };
        let file = self.streams.get(&n).and_then(|t| match &t[..] {
            [at] => deferred_file(at).map(std::path::PathBuf::from),
            _ => None,
        });
        let Some(path) = file else { return };
        self.out.facts.raw_read.insert(path.display().to_string());
        // The first `\read` takes the text ([`Machine::open_in`]).
        let (known, file) = (self.out.files.len(), self.register_file(path.display().to_string(), LoadKind::Input));
        self.first_read(file, known);
        let bytes = crate::project::overlay::read_held(&path).unwrap_or_default();
        let text = crate::project::overlay::decode(&path, &bytes).0;
        // One text with every line known is read line by line: the run sees the lines it takes
        // and no more. A join of runs (a choice of texts or lines, an unknown line) is read whole.
        let file = match text.chars().any(crate::engine::tex::written_join) {
            true => {
                crate::project::overlay::noted(&path);
                None
            }
            false => Some(Rc::from(path.display().to_string())),
        };
        let text = self.pick_text(by, span, text);
        let lines = text.lines().map(str::to_string).collect();
        Rc::make_mut(&mut self.streams).insert(n, Rc::new(vec![At { file, ..At::exact(Rc::new(lines), 0) }]));
    }

    pub fn take_stream_line(&mut self, stream: i64) -> Option<String> {
        self.choose_stream_line(stream);
        self.use_stream(stream);
        // Lines stay shared, only the position moves, so a snapshot costs nothing however long the file is.
        let texts = Rc::make_mut(&mut self.streams).get_mut(&stream)?;
        let [At { lines, lo: next, hi, file }] = &mut Rc::make_mut(texts)[..] else { return None };
        if next != hi {
            return None;
        }
        let Some(line) = lines.get(*next).cloned() else {
            // A read past the last line saw how many lines the file has: all of it.
            if let Some(file) = file {
                crate::project::overlay::noted(std::path::Path::new(&**file));
            }
            self.close_in(Some(stream));
            return None;
        };
        *next += 1;
        *hi = *next;
        if let Some(file) = file {
            crate::project::overlay::took_lines(std::path::Path::new(&**file), &lines[..*next]);
        }
        // An unknown line stands for any number of lines, none too: the stream may stand on it, after it, or past the end ([`unknown_line`]).
        if is_unknown_line(&line) {
            *next -= 1;
            *hi = if *next + 2 >= lines.len() { CLOSED } else { *next + 2 };
        }
        self.carried.stream_read = Some((stream, *next, lines.len(), self.out.steps));
        // A line read from a file is input read, like one the mouth reads: a loop over a data file (`\ior_map_variable:NNn`) progresses per line.
        self.source_progress += 1;
        self.lines_read += 1;
        self.env.clear_recent();
        self.read_on(self.region.span, true);
        // tex.web § 31 `input_ln` drops trailing spaces.
        Some(line.trim_end_matches(' ').to_string())
    }

    /// The line at the stream's place, if a join left several ([`crate::engine::tex::LINE_OR`]): a path per line, on which
    /// the stream holds it. Where no more paths may part, it is an unknown line: any lines, none too.
    pub(super) fn choose_stream_line(&mut self, stream: i64) {
        loop {
            let Some([At { lines, lo, hi, .. }]) = self.streams.get(&stream).map(|t| &t[..]) else { return };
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
            let [At { lines, lo, hi, .. }] = &mut Rc::make_mut(texts)[..] else { return };
            if chosen.is_empty() {
                (*lo, *hi) = (at + 1, at + 1);
                self.source_progress += 1;
                continue;
            }
            Rc::make_mut(lines)[at] = chosen;
            return;
        }
    }

    /// A line of a file the mouth reads, if a join left several ([`crate::engine::tex::LINE_OR`]): read as `\\ifcase` over
    /// an unknown number with an arm per line (an empty one for no line), so the arms join at its `\\fi` like any undecided
    /// conditional. The line reads as an empty comment, so line numbers stay. A line holding a conditional, or read where
    /// `%` is no comment, is unknown text.
    pub(super) fn choose_line(&mut self, choices: &[String]) {
        let Some(Frame::File { mouth, .. }) = self.input.last() else { return };
        let span = mouth.here();
        let comment = self.catcodes.cat('%') == Some(Catcode::Comment);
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
