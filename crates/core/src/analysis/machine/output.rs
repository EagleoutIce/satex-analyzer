//! Output files, streams, \write and shell escape.

use super::*;
use crate::analysis::facts::Code;
use crate::engine::value::Value;

impl<'a> Machine<'a> {
    pub fn output_name(name: &str) -> String {
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        let file = name.rsplit('/').next().unwrap_or(name);
        if file.contains('.') { name.to_string() } else { format!("{name}.tex") }
    }

    pub(super) fn output_anew(&mut self, name: String, text: Option<String>) {
        *self.output_uses.opened.entry(name.clone()).or_default() += 1;
        Rc::make_mut(&mut self.outputs).insert(name, text);
    }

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

    pub(crate) fn program(&mut self, command: &str, channel: &str, span: Span) -> bool {
        let command = command.trim().trim_matches('"');
        self.occurrence(OccKind::ShellEscape, command.to_string(), Some(channel.to_string()), span);
        self.run_shell(command)
    }

    pub(crate) fn lua_wrote(&mut self, name: &str) {
        self.side_effects += 1;
        let name = name.strip_prefix("./").unwrap_or(name).to_string();
        self.output_anew(name, None);
    }

    pub(crate) fn change_directory(&mut self, by: Sym, span: Span) {
        self.side_effects += 1;
        let outputs = Rc::make_mut(&mut self.outputs);
        outputs.insert(MOVED.to_string(), None);
        outputs.insert(ANY_OUTPUT.to_string(), None);
        let message =
            "`lfs.chdir` changes the directory of the run: the document's files read from here on are unknown";
        self.note_gap_with(Code::LuaDirectory, by, span, message.into());
    }

    pub(crate) fn elsewhere(&self, path: &std::path::Path) -> bool {
        self.outputs.contains_key(MOVED) && !self.out.distribution.roots.iter().any(|root| path.starts_with(root))
    }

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

    pub(crate) fn produced_page(&mut self, name: &str) -> Option<Option<(i64, i64)>> {
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        if self.written_text(name)?.is_some() {
            return None;
        }
        self.note_outputs();
        if self.stream_files.values().any(|n| Self::output_name(n) == Self::output_name(name)) {
            return Some(None);
        }
        let w = self.engine_int(&format!("produced.{name}.w"));
        let h = self.engine_int(&format!("produced.{name}.h"));
        Some(w.zip(h))
    }

    pub(crate) fn write_output(&mut self, stream: Option<i64>, text: &str) {
        self.side_effects += 1;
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

    pub(crate) fn defer(&mut self, what: Whatsit) {
        self.side_effects += 1;
        let pending = Rc::make_mut(&mut self.pending);
        if pending.is_empty() {
            pending.push(rpds::Vector::new());
        }
        pending.iter_mut().for_each(|alt| alt.push_back_mut(what.clone()));
    }

    /// A box opened here owns the `\write`s deferred after it.
    pub(crate) fn pending_count(&self) -> u32 {
        self.pending.first().map_or(0, |alt| alt.len() as u32)
    }

    /// Moves the held `\write`s from the `from`th on that `f` gives a new place. Whether any had one.
    fn move_writes(&mut self, from: u32, f: impl Fn(WriteAt) -> Option<WriteAt>) -> bool {
        let moves = |w: &Whatsit| if let Whatsit::Write { at, .. } = w { f(*at) } else { None };
        let from = from as usize;
        if !self.pending.iter().any(|alt| (from..alt.len()).any(|i| moves(&alt[i]).is_some())) {
            return false;
        }
        self.side_effects += 1;
        self.note_held_writes();
        for alt in Rc::make_mut(&mut self.pending) {
            for i in from..alt.len() {
                if let Some(to) = moves(&alt[i]) {
                    let mut w = alt[i].clone();
                    if let Whatsit::Write { at, .. } = &mut w {
                        *at = to;
                    }
                    alt.set_mut(i, w);
                }
            }
        }
        true
    }

    /// The `\write`s of a box that ends now, `[stream, text, …]`. They leave with the box. Where paths hold them apart,
    /// they stay for the next shipout.
    pub(crate) fn box_writes(&mut self, from: u32) -> Value {
        let page = self.pages_made();
        let to_box = |at| match at {
            WriteAt::List => Some(WriteAt::Box(None)),
            WriteAt::Here => Some(WriteAt::Box(Some(page))),
            _ => None,
        };
        if self.pending.len() > 1 || !self.move_writes(from, to_box) {
            return Value::Int(0);
        }
        let held: Vec<Value> = (self.pending[0].iter().skip(from as usize))
            .filter_map(|w| match w {
                Whatsit::Write { stream, text, at: WriteAt::Box(_), .. } => {
                    Some([Value::Int(stream.unwrap_or(ANY_STREAM)), Value::Toks(text.clone())])
                }
                _ => None,
            })
            .flatten()
            .collect();
        Value::Facts(held.into())
    }

    pub(crate) fn box_write_waits(&self) -> bool {
        self.pending.iter().flat_map(|alt| alt.iter()).any(|w| matches!(w, Whatsit::Write { at: WriteAt::Box(_), .. }))
    }

    /// Pages shipped so far.
    pub(crate) fn pages_made(&self) -> u32 {
        self.out.facts.text.pages.len() as u32
    }

    /// A list ends in the list around it, and its `\write`s with it.
    pub(crate) fn writes_land(&mut self, from: u32) {
        if self.on_main_list() {
            let to = WriteAt::Page(self.write_height());
            self.move_writes(from, |at| match at {
                WriteAt::List => Some(to),
                WriteAt::Out(h) => Some(WriteAt::Page(h)),
                _ => None,
            });
        }
    }

    pub(crate) fn writes_lose_height(&mut self) {
        self.move_writes(0, |at| matches!(at, WriteAt::Page(Some(_))).then_some(WriteAt::Page(None)));
    }

    /// Within a paragraph the lines below the `\write` may come before it.
    fn write_height(&mut self) -> Option<crate::engine::value::Scaled> {
        let followed = self.fixed_engine_int("page.later") == Some(0);
        if followed && self.mode == crate::engine::mode::Modes::VERTICAL {
            self.height_so_far().map(|(h, _)| h)
        } else {
            None
        }
    }

    pub(crate) fn defer_write(&mut self, stream: Option<i64>, text: Rc<[Token]>, span: Span) {
        let at = if self.on_main_list() { WriteAt::Page(self.write_height()) } else { WriteAt::List };
        self.defer(Whatsit::Write { stream, text, span, at, copy: false });
    }

    /// The box is used here: its `\write`s join the current list. Each later copy writes again (tex.web § 1374).
    pub(crate) fn box_writes_used(&mut self, writes: &Value, copy: bool) {
        let Value::Facts(writes) = writes else {
            if *writes != Value::Int(0) && copy {
                self.box_writes_copied();
            } else if *writes != Value::Int(0) {
                self.move_writes(0, |at| matches!(at, WriteAt::Box(_)).then_some(WriteAt::Loose));
            }
            return;
        };
        let here = self.file_call.map_or_else(Span::default, |(_, at)| at);
        let (pairs, rest) = writes.as_chunks::<2>();
        if !rest.is_empty() {
            self.write_output(None, "");
        }
        self.note_held_writes();
        let assumed = self.output_active() && self.fixed_engine_int("page.assumed") != Some(0);
        let place = match self.on_main_list() {
            _ if assumed => WriteAt::Out(None),
            // `\shipout\box`: the box is a page of its own.
            true if self.scratch.box_ships => WriteAt::Here,
            true => WriteAt::Page(self.write_height()),
            false => WriteAt::List,
        };
        let placed = (self.output_active() && !assumed).then(|| self.pages_made());
        for pair in pairs {
            let [Value::Int(stream), Value::Toks(text)] = pair else { continue };
            let stream = Some(*stream).filter(|s| *s != ANY_STREAM);
            let same = |w: &Whatsit, loose: bool| {
                matches!(w, Whatsit::Write { stream: s, text: t, at, .. }
                    if (matches!(at, WriteAt::Box(_)) || loose && *at == WriteAt::Loose) && *s == stream && t == text)
            };
            if self.pending.iter().any(|alt| alt.iter().any(|w| same(w, true))) {
                self.side_effects += 1;
                for alt in Rc::make_mut(&mut self.pending) {
                    let Some(i) = alt.iter().position(|w| same(w, false)) else { continue };
                    let mut moved = alt[i].clone();
                    if let Whatsit::Write { at, .. } = &mut moved {
                        *at = if placed.is_some() && *at == WriteAt::Box(placed) { WriteAt::Here } else { place };
                    }
                    let gone = Whatsit::Write {
                        stream,
                        text: Rc::from([]),
                        span: Span::default(),
                        at: WriteAt::Taken,
                        copy: false,
                    };
                    alt.set_mut(i, gone);
                    alt.push_back_mut(moved);
                }
                continue;
            }
            // Only a copy that ships writes, so what it says is taken there.
            self.defer(Whatsit::Write { stream, text: text.clone(), span: here, at: place, copy: true });
        }
    }

    /// A copy of a box whose `\write`s are not known: those held for a box may be in it, and stay for the box too.
    fn box_writes_copied(&mut self) {
        let in_box = |w: &Whatsit| matches!(w, Whatsit::Write { at: WriteAt::Box(_), .. });
        if !self.box_write_waits() {
            return;
        }
        self.side_effects += 1;
        self.note_held_writes();
        let mut copied = self.pending.clone();
        for alt in Rc::make_mut(&mut copied) {
            for mut w in alt.iter().filter(|w| in_box(w)).cloned().collect::<Vec<_>>() {
                if let Whatsit::Write { at, copy, .. } = &mut w {
                    (*at, *copy) = (WriteAt::Loose, true);
                }
                alt.push_back_mut(w);
            }
        }
        self.pending = super::join_pending(&copied, &self.pending, usize::from(self.cfg.limits.meaning_set));
    }

    /// tex.web § 1374: a `\write` on the current page waits for the page, not for another box shipped before it.
    pub(crate) fn ship_box(&mut self) {
        let page_waits = !self.output_active();
        self.ship_held(page_waits);
    }

    /// `\write`s down to the height `at` are on the current page, and all others perhaps on a later one
    /// (`page.later`), as the page may have broken there by itself ([`Machine::may_have_broken`]).
    pub(crate) fn page_broke_at(&mut self, at: i64) {
        self.move_writes(0, |w| match w {
            // The output routine gave that part back.
            WriteAt::Page(Some(h)) | WriteAt::Out(Some(h)) if h <= at => Some(WriteAt::Here),
            WriteAt::Page(Some(_)) => Some(WriteAt::Page(None)),
            _ => None,
        });
        self.set_engine("page.later", Value::Int(1), true);
    }

    /// tex.web § 1017: the page's `\write`s are in `\box255` now.
    pub(crate) fn page_writes_taken(&mut self) {
        let assumed = self.fixed_engine_int("page.assumed") != Some(0);
        if assumed {
            let at = self.fixed_engine_int("page.assumed").map_or(0, |at| at - 1);
            if self.fixed_engine_int("page.later") == Some(0) {
                self.page_broke_at(at);
            }
            self.clear_engine("page.assumed");
        }
        let first = self.fixed_engine_int("page.later") == Some(0);
        // The output routine tries a float that waits now on this page, which is not full.
        let tried = (first && self.page_length().known().is_some()).then(|| self.pages_made());
        self.move_writes(0, |at| match at {
            WriteAt::Box(Some(_)) if assumed => Some(WriteAt::Box(None)),
            WriteAt::Box(None) => tried.map(|page| WriteAt::Box(Some(page))),
            WriteAt::Page(h) => Some(WriteAt::Out(h)),
            _ => None,
        });
    }

    /// The output routine ships here only by a choice assumed: one in a group, such as that of `multicols`, asks
    /// whether its page is full, and a page of what was held back, such as floats, depends on what fit before.
    pub(crate) fn may_not_ship(&mut self) -> bool {
        let mut set = |k| self.fixed_engine_int(k) != Some(0);
        let (assumed, later, held) = (set("page.assumed"), set("page.later"), set("page.held"));
        self.set_engine("page.held", Value::Int(1), true);
        let floats = held && (assumed || later);
        let made = self.pages_made();
        let open = &mut self.out.facts.text.open_pages;
        // How many floats still wait is as unsure, and each may take a page.
        if floats && open.last() != Some(&made) {
            open.push(made);
        }
        floats || assumed && self.local_output()
    }

    /// The output routine shipped nothing and gave nothing back: it holds a part of the page, such as a first column.
    /// `output.box` is the only register it set, `page.part` the one of the last part.
    pub(crate) fn page_part_kept(&mut self) {
        if self.package().is_some() || self.reading_format() {
            return;
        }
        let shipped = self.pages_made();
        self.out.facts.text.parts.push(shipped);
        let held = self.fixed_engine_int("output.box").unwrap_or(-1);
        self.set_engine("page.part", Value::Int(held), true);
    }

    /// LaTeX holds the page while it places a float, then gives it back.
    pub(crate) fn page_part_back(&mut self) {
        use crate::engine::mode::BoxState;
        let held = self.fixed_engine_int("page.part").filter(|n| *n > 0);
        if held.is_some_and(|n| self.box_state(n - 1) == BoxState::Void) && self.keeps_part() {
            self.out.facts.text.parts.pop();
            self.set_engine("page.part", Value::Int(0), true);
        }
    }

    pub(crate) fn keeps_part(&self) -> bool {
        self.out.facts.text.parts.last() == Some(&self.pages_made())
    }

    /// The document changed `\output` within a group.
    pub(crate) fn local_output(&mut self) -> bool {
        let output = self.intern("output");
        self.env.level_of(output.0) > 0
    }

    /// tex.web §§ 1370, 1374: deferred whatsits run in order, in the environment at shipout.
    pub(crate) fn ship_pending(&mut self) {
        self.ship_held(false);
    }

    /// `page_waits`: those on the current page stay.
    fn ship_held(&mut self, page_waits: bool) {
        self.page_heights_unmet();
        let dead = self.intern("deadcycles");
        self.env.set_value(dead, crate::engine::value::Value::Int(0), true);
        self.note_held_writes();
        let alts = std::mem::take(&mut self.pending);
        let maybe = alts.len() > 1;
        let stays = |w: &Whatsit| match w {
            Whatsit::Write { at: WriteAt::Page(_), .. } => page_waits,
            Whatsit::Write { at, .. } => matches!(at, WriteAt::Box(_)),
            _ => false,
        };
        let taken = |w: &Whatsit| matches!(w, Whatsit::Write { at: WriteAt::Taken, .. });
        self.apart(alts.iter(), |m, alt| {
            let running = !m.halted;
            for w in alt.iter().filter(|w| !stays(w) && !taken(w)) {
                m.run_whatsit(w, maybe);
                if running && m.halted {
                    break;
                }
            }
        });
        if self.fixed_engine_int("page.assumed") != Some(0) {
            self.set_engine("page.later", Value::Int(1), true);
            self.clear_engine("page.assumed");
        }
        // Which page holds a `\latelua` is not followed, so it waits for each shipout.
        let mut late: Vec<Whatsit> = Vec::new();
        for w in alts.iter().flat_map(|alt| alt.iter()) {
            let within = if let Whatsit::Lost(held) = w { &held[..] } else { std::slice::from_ref(w) };
            for w in within.iter().filter(|w| matches!(w, Whatsit::Lua { .. })) {
                if !late.contains(w) {
                    late.push(w.clone());
                }
            }
        }
        // What stays differs by path as before.
        let mut waits: Vec<rpds::Vector<Whatsit>> = Vec::new();
        for alt in alts.iter() {
            let left = alt.iter().filter(|w| stays(w)).chain(&late).cloned().collect();
            if !waits.contains(&left) {
                waits.push(left);
            }
        }
        if waits.iter().any(|alt| !alt.is_empty()) {
            self.pending = Rc::new(waits);
        }
    }

    pub(super) fn run_whatsit(&mut self, what: &Whatsit, maybe: bool) {
        match what {
            Whatsit::Write { stream, text, span, at, copy } => {
                // The file grows in state no slot holds, so two equal writes in a row are no loop.
                self.env.effective += 1;
                let running = !self.halted;
                let mut set = |k| self.fixed_engine_int(k) != Some(0);
                self.scratch.ships_later = match at {
                    WriteAt::List | WriteAt::Loose | WriteAt::Out(None) => set("page.later") || set("page.assumed"),
                    WriteAt::Out(_) => set("page.later"),
                    _ => false,
                };
                self.scratch.shipping = text.iter().map(|t| t.span).find(|s| self.own_file(s.file));
                let text = crate::analysis::observe::shipped(self, text, *at != WriteAt::Loose);
                if *copy {
                    self.write_facts(*stream, &text, false, *span);
                }
                self.scratch.shipping = None;
                if !(running && self.halted) {
                    self.write_text(*stream, text, None, *span);
                }
                self.scratch.ships_later = false;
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

    pub(crate) fn stream_file(&self, stream: i64) -> Option<&String> {
        if stream >= 0 {
            self.note_outputs();
        }
        self.stream_files.get(&stream)
    }

    /// The job's log is open from the start (tex.web § 534), its text unknown.
    pub(crate) fn written_text(&self, name: &str) -> Option<Option<String>> {
        self.written_named(name)
            .or_else(|| (Self::may_have_made(&self.outputs, name) && !name.trim().is_empty()).then_some(None))
    }

    pub(super) fn may_have_made(outputs: &Outputs, name: &str) -> bool {
        let one = |n: &str| outputs.contains_key(&format!("{MAY_OUTPUT}{n}"));
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        !outputs.is_empty() && (outputs.contains_key(ANY_OUTPUT) || one(name) || one(&Self::output_name(name)))
    }

    pub(crate) fn written_named(&self, name: &str) -> Option<Option<String>> {
        self.written_entry(name).map(|(_, text)| text)
    }

    pub(crate) fn written_entry(&self, name: &str) -> Option<(String, Option<String>)> {
        self.note_written(name);
        let found = self.entry_in(&self.outputs, name);
        if let Some((name, _)) = &found {
            self.output_read(name);
        }
        found
    }

    pub(super) fn output_read(&self, name: &str) {
        let mut read = self.output_uses.read.borrow_mut();
        match read.get_mut(name) {
            Some(n) => *n += 1,
            None => _ = read.insert(name.to_string(), 1),
        }
    }

    /// `None` where `t`'s run looked at the held writes since (a shipout runs them), or paths hold
    /// them apart.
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

    /// `None` where one of the two wrote another file, `t`'s run read a text held otherwise since,
    /// or what it added is not known alone.
    pub(super) fn written_on(&self, c: &Machine, t: &Machine) -> Option<(Outputs, OutputUses)> {
        if !self.outputs.keys().eq(c.outputs.keys()) {
            return None;
        }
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

    pub(super) fn entry_in(&self, outputs: &Outputs, name: &str) -> Option<(String, Option<String>)> {
        let name = name.trim();
        let name = name.strip_prefix("./").unwrap_or(name);
        [Self::output_name(name), name.to_string()]
            .into_iter()
            .find_map(|n| outputs.get(&n).cloned().map(|text| (n, text)))
            .or_else(|| (name.strip_suffix(".log") == Some(&self.job_name())).then(|| (name.to_string(), None)))
    }

    pub(super) fn use_streams(&self) {
        self.read_stream(STREAM_SLOTS - 1);
    }

    fn read_stream(&self, slot: usize) {
        let n = self.streams_used.get() + 1;
        self.streams_used.set(n);
        self.streams_read[slot].set(n);
    }

    pub(super) fn use_stream(&self, n: i64) {
        let own = self.package_capture.as_ref().map(|c| c.stream_writes_from);
        if own.is_none_or(|from| self.streams_written.get(&n).is_none_or(|&at| at <= from)) {
            self.read_stream(stream_slot(n));
        }
    }

    pub(super) fn wrote_stream(&mut self, n: i64) {
        self.stream_writes += 1;
        Rc::make_mut(&mut self.streams_written).insert(n, self.stream_writes);
    }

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
            // tex.web § 1275: a missing file leaves the stream closed, which `\ifeof` reads as
            // true.
            None => self.mark_closed(stream),
        }
    }

    pub fn unknown_stream(&mut self, stream: Option<i64>) {
        self.use_streams();
        self.side_effects += 1;
        let Some(stream) = stream else { return self.forget_streams() };
        let streams = Rc::make_mut(&mut self.streams);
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

    pub fn forget_streams(&mut self) {
        self.use_streams();
        let streams = Rc::make_mut(&mut self.streams);
        streams.clear();
        streams.insert(ANY_STREAM, Rc::new(Vec::new()));
    }

    /// An open stream is at end only once a read found no line left (tex.web § 485), so the last
    /// line is read with `\ifeof` false.
    pub fn stream_at_end(&self, stream: i64) -> Option<bool> {
        self.use_stream(stream);
        if let Some(texts) = self.streams.get(&stream) {
            let mut ends = texts.iter().flat_map(|t| t.places().map(|p| p.lo == CLOSED).collect::<Vec<_>>());
            let first = ends.next()?;
            return ends.all(|e| e == first).then_some(first);
        }
        if self.streams.contains_key(&ANY_STREAM) {
            return None;
        }
        Some(true)
    }

    pub(crate) fn stream_open(&mut self, stream: Option<i64>) -> Option<bool> {
        let n = stream?;
        if !(0..STREAMS).contains(&n) {
            return Some(false);
        }
        self.stream_at_end(n).map(|at_end| !at_end)
    }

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
                m.joined_arm();
                Rc::make_mut(&mut m.streams).insert(n, Rc::new(vec![places[arm].clone()]));
                true
            });
        if !pinned {
            self.unknown_stream(stream);
        }
    }

    pub(crate) fn load_stream(&mut self, stream: Option<i64>, by: Sym, span: Span) {
        let Some(n) = stream else { return };
        let file = self.streams.get(&n).and_then(|t| match &t[..] {
            [at] => deferred_file(at).map(std::path::PathBuf::from),
            _ => None,
        });
        let Some(path) = file else { return };
        self.out.facts.raw_read.insert(path.display().to_string());
        let (known, file) = (self.out.files.len(), self.register_file(path.display().to_string(), LoadKind::Input));
        self.first_read(file, known);
        // A file that cannot be read holds unknown lines, not none.
        let Ok(bytes) = crate::project::overlay::read_held(&path) else {
            crate::project::overlay::noted(&path);
            return self.unknown_stream(stream);
        };
        let text = crate::project::overlay::decode(&path, &bytes).0;
        // A text with every line known is read line by line. A join of runs is read whole.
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
        // Only the position moves, so a snapshot costs nothing.
        let texts = Rc::make_mut(&mut self.streams).get_mut(&stream)?;
        let [At { lines, lo: next, hi, file }] = &mut Rc::make_mut(texts)[..] else { return None };
        if next != hi {
            return None;
        }
        let Some(line) = lines.get(*next).cloned() else {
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
        if is_unknown_line(&line) {
            *next -= 1;
            *hi = if *next + 2 >= lines.len() { CLOSED } else { *next + 2 };
        }
        self.carried.stream_read = Some((stream, *next, lines.len(), self.out.steps));
        // A loop over a data file progresses per line.
        self.source_progress += 1;
        self.lines_read += 1;
        self.env.clear_recent();
        self.read_on(self.region.span, true);
        // tex.web § 31 `input_ln`.
        Some(line.trim_end_matches(' ').to_string())
    }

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

    /// Several possible lines read as `\ifcase` over an unknown number, so the arms join at its
    /// `\\fi`.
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
