//! Files and terminal: `\write`, `\read`, `\openin`, `\message`.

use super::*;
use crate::analysis::facts::Typed;
use crate::analysis::machine::WriteText;
use crate::code::Code;

const SHELL_ESCAPE_STREAM: i64 = 18;

impl Machine<'_> {
    /// tex.web § 537
    pub(super) fn load_command(&mut self, span: Span, kind: LoadKind) {
        let name = self.read_file_name();
        self.load(&name, kind, span, Vec::new(), None);
    }

    /// tex.web § 1350, tex.web § 1375, tex.web § 1370
    pub(super) fn write_stream(&mut self, span: Span) {
        let immediate = std::mem::take(&mut self.prefixes.immediate);
        let stream = self.scan_number();
        let text = self.read_general_text();
        if !immediate {
            let shown = crate::analysis::observe::shipped_later(self, &text);
            return self.written(WriteText {
                stream,
                text: shown.into(),
                line: None,
                later: Some(text.into()),
                lines: Rc::from([]),
                span,
            });
        }
        self.scratch.line_prints = Some((self.edef_depth + 1, Vec::new()));
        let text = self.expand_write(&text, span);
        let prints = self.scratch.line_prints.take().map(|p| p.1).unwrap_or_default();
        let Some(text) = text.filter(|_| !self.halted) else { return };
        self.write_text(stream, text, Some(prints), span);
    }

    /// tex.web § 1370, tex.web § 1371
    pub(crate) fn expand_write(&mut self, text: &[Token], span: Span) -> Option<Vec<Token>> {
        use crate::engine::mode::{Last, Modes, Natural, TAIL};
        // `\pagetotal` is not of the list set aside, which is no read of it yet.
        let (along, first) = self.main_length(*self.natural.peek());
        let mut empty = Natural { tail: [Last::Empty; TAIL], first, ..Natural::default() };
        empty.para.along = along;
        let mode = std::mem::replace(&mut self.mode, Modes::NONE);
        let list = self.natural.set_aside(Some(empty));
        let end = Token::new(Tok::Chr('}', Catcode::End), span);
        let mut out = self.expand_tokens(text.iter().copied().chain([end]).collect());
        self.mode = mode;
        self.natural.set_aside(list);
        if self.halted || self.out.exhausted {
            return Some(out);
        }
        match crate::engine::tex::group_end(&out, 0) {
            Some(at) if at + 1 == out.len() => _ = out.pop(),
            _ if out
                .iter()
                .any(|t| t.cs().is_some_and(|s| self.name(s).starts_with(crate::engine::tex::UNKNOWN_PREFIX))) => {}
            found => {
                let text = "Unbalanced write command";
                self.diagnose(Code::UnbalancedWrite, span, text.into());
                self.halted |= found.is_none() && self.surely_run();
                out.truncate(found?);
            }
        }
        Some(out)
    }

    pub(crate) fn write_text(
        &mut self,
        number: Option<i64>,
        mut text: Vec<Token>,
        immediate: Option<Vec<(u32, u32)>>,
        span: Span,
    ) {
        if let Some((i, texts)) =
            text.iter().enumerate().find_map(|(i, t)| self.one_of_members(*t).filter(|m| m.len() > 1).map(|m| (i, m)))
        {
            if immediate.is_none() {
                let bound = usize::from(self.cfg.limits.meaning_set).pow(2);
                let n = text
                    .iter()
                    .filter_map(|t| self.one_of_members(*t))
                    .fold(1usize, |n, m| n.saturating_mul(m.len().max(1)));
                if n <= bound {
                    let texts: Vec<Vec<Token>> =
                        texts.iter().map(|m| [&text[..i], &m[..], &text[i + 1..]].concat()).collect();
                    return self.apart(texts, |m, t| m.write_text(number, t, None, span));
                }
            } else {
                let mut pick = None;
                let groups: Vec<Vec<usize>> = (0..texts.len()).map(|i| vec![i]).collect();
                self.split_one_of_groups(text[i], span, &groups, |_, arm| {
                    pick = Some(arm);
                    true
                });
                if let Some(arm) = pick {
                    text.splice(i..=i, texts[arm].iter().copied());
                    return self.write_text(number, text, Some(Vec::new()), span);
                }
            }
        }
        let text = self.printable(text, span);
        let to = self.file_selector();
        let escape = self.escape_char();
        let file = self.as_written(&text);
        let line = crate::engine::tex::detokenize_in(&file, &self.out.interner, escape, &self.catcodes, to);
        let Some(prints) = immediate else { return self.write_line(number, &line) };
        let place = |&(at, len): &(u32, u32)| {
            let (from, end) = (at as usize, (at + len) as usize);
            let before =
                crate::engine::tex::detokenize_in(file.get(..from)?, &self.out.interner, escape, &self.catcodes, to);
            let digits = text.get(from..end)?.iter().filter_map(|t| match t.tok {
                Tok::Chr(c, _) => Some(c),
                _ => None,
            });
            let digits: String = digits.collect();
            let same = file.len() == text.len() && line.get(before.len()..)?.starts_with(&digits);
            (same && Some(digits) == self.input_line().map(|l| l.to_string())).then_some((at, len, before.len() as u32))
        };
        let lines = prints.iter().map(place).collect::<Option<Vec<_>>>().unwrap_or_default();
        let (line, lines) = (Some(line.into()), lines.into());
        self.written(WriteText { stream: number, text: text.into(), line, later: None, lines, span });
    }

    /// tex.web §§ 59, 63, 262
    pub(super) fn printable(&mut self, text: Vec<Token>, span: Span) -> Vec<Token> {
        let unknown = |m: &Self| vec![Token::new(Tok::Cs(m.unknown), span)];
        if !self.settle_letters(&text, span) {
            return unknown(self);
        }
        let named = |m: &Self| text.iter().any(|t| t.cs().is_some_and(|s| !m.is_unknown_marker(s)));
        if self.escape_state().is_none() && named(self) {
            let sym = self.intern("escapechar");
            self.split_values(sym, span);
            if self.escape_state().is_none() {
                return unknown(self);
            }
        }
        if self.int_parameter("newlinechar").is_none() {
            let sym = self.intern("newlinechar");
            let values = self.env.num(sym).map(|n| n.1);
            let escape = self.escape_char();
            let to = crate::engine::tex::Selector::NewString;
            let shown = crate::engine::tex::detokenize_in(&text, &self.out.interner, escape, &self.catcodes, to);
            if shown.chars().any(|c| values.is_none_or(|n| (n.lo..=n.hi).contains(&i64::from(u32::from(c))))) {
                self.split_values(sym, span);
                if self.int_parameter("newlinechar").is_none() {
                    return unknown(self);
                }
            }
        }
        text
    }

    /// tex.web § 262
    pub(super) fn settle_letters(&mut self, text: &[Token], span: Span) -> bool {
        if self.catcodes.all_known() {
            return true;
        }
        for sym in text.iter().filter_map(|t| t.cs()) {
            if let Some(c) = self.undecided_letter(sym) {
                self.split_catcode(c, span);
                if self.undecided_letter(sym).is_some() {
                    return false;
                }
            }
        }
        true
    }

    pub(crate) fn undecided_letter(&self, sym: Sym) -> Option<char> {
        let name = crate::engine::tex::printed_name(self.name(sym));
        let mut chars = name.chars();
        let c = chars.next().filter(|_| chars.next().is_none())?;
        let cats = self.catcodes.may(c);
        (cats & 1 << Catcode::Letter as u8 != 0).then_some(c)
    }

    pub(crate) fn newline_char(&mut self) -> Option<char> {
        self.int_parameter("newlinechar").and_then(crate::engine::tex::char_of)
    }

    /// tex.web §§ 59, 1370
    fn file_selector(&mut self) -> crate::engine::tex::Selector {
        let newline = self.newline_char();
        let shows =
            crate::engine::source::shown_by(self.out.plugins.engine, self.building_kernel || self.out.format.is_some());
        crate::engine::tex::Selector::File { newline, shows }
    }

    fn terminal_text(&mut self, text: &[Token], span: Span) -> String {
        let text = self.printable(text.to_vec(), span);
        let (to, escape) = (self.file_selector(), self.escape_char());
        crate::engine::tex::detokenize_in(&text, &self.out.interner, escape, &self.catcodes, to)
    }

    fn write_line(&mut self, number: Option<i64>, line: &str) {
        // The page shipped now is noted already.
        let pages = self.out.facts.text.pages.split_last().map_or(&[][..], |(_, before)| before);
        let unsure = pages.iter().filter(|p| !p.2).count() as u32;
        if self.scratch.ships_later || unsure > 0 {
            self.out.facts.later_lines.insert((line.trim().to_string(), unsure));
        }
        self.write_output(number, line);
        if number == Some(SHELL_ESCAPE_STREAM) {
            self.run_shell(line);
        }
    }

    pub(crate) fn written(&mut self, w: WriteText) {
        let open = self.memo_write_opens();
        if let Some(line) = &w.line {
            self.write_line(w.stream, line);
            self.note_origins(&w);
        }
        self.write_facts(w.stream, &w.text, w.line.is_some(), w.span);
        if let Some(text) = w.later.clone() {
            self.defer_write(w.stream, text, w.span);
        }
        self.memo_wrote(open, w);
    }

    /// tex.web § 58
    fn note_origins(&mut self, w: &WriteText) {
        let Some(name) = w.stream.and_then(|s| self.stream_file(s)).map(|n| Self::output_name(n)) else { return };
        if self.out.origins.is_none() || w.stream.is_some_and(|s| self.write_open(s) != Some(true)) {
            return;
        }
        let newline = self.newline_char();
        let read = self.carried.stream_read.and_then(|read| self.stream_place(read.0));
        let mut lines = Vec::new();
        let (mut first, mut copied, mut before) = (None, None, 0u32);
        for t in w.text.iter() {
            match t.tok {
                Tok::Chr(c, _) if Some(c) == newline => {
                    lines.push(copied.take().or(read).or(first.take()).unwrap_or(t.span));
                    (first, before) = (None, 0);
                    continue;
                }
                _ if copied.is_none() && self.out.facts.raw_read.contains(self.out.file_name(t.span.file)) => {
                    copied = Some(Span { col: t.span.col.saturating_sub(before).max(1), ..t.span });
                }
                _ => _ = first.get_or_insert(t.span),
            }
            before += 1;
        }
        lines.push(copied.or(read).or(first).unwrap_or(w.span));
        if let Some(origins) = &mut self.out.origins {
            origins.entry(name).or_default().extend(lines);
        }
    }

    fn stream_place(&mut self, stream: i64) -> Option<Span> {
        let (_, line, ..) = self.carried.stream_read.filter(|read| read.0 == stream)?;
        self.stream_open(Some(stream)).filter(|&open| open)?;
        let path = self.carried.stream_paths.get(&stream)?.clone();
        let file = self.register_file(path, LoadKind::Input);
        Some(Span { file, line: line as u32, col: 1 })
    }

    pub(super) fn as_written(&mut self, text: &[Token]) -> Vec<Token> {
        let syms = self.typed_syms();
        let typed = crate::engine::env::typed!(self, syms);
        let number = |t: &Token| {
            let sym = t.cs()?;
            let name = self.name(sym).strip_prefix(crate::engine::scan::TYPED_DIGITS)?;
            (!name.contains('@')).then(|| self.typed_digits_of(sym)).flatten()
        };
        text.iter()
            .flat_map(|t| match t.cs().is_some_and(|s| self.name(s).starts_with(crate::engine::tex::UNKNOWN_PREFIX)) {
                true if let Some(num) = number(t) => (crate::engine::tex::written_number(num.lo, num.hi).chars())
                    .map(|c| Token::new(Tok::Chr(c, Catcode::Other), t.span))
                    .collect(),
                true => {
                    let c = typed
                        .classify(t)
                        .or_else(|| typed.one_of_class(t))
                        .map_or(crate::engine::tex::UNKNOWN_ANY, |(c, one)| {
                            crate::engine::tex::written_unknown(c, one)
                        });
                    vec![Token::new(Tok::Chr(c, Catcode::Other), t.span)]
                }
                false => vec![*t],
            })
            .collect()
    }

    pub(crate) fn write_facts(&mut self, number: Option<i64>, text: &[Token], immediate: bool, span: Span) {
        crate::analysis::observe::write(self, text, number.unwrap_or(-1));
        let (tokens, text) = (text, self.text_of(text));
        // An unpinned stream may be the shell or an open file: both are recorded.
        // The log case writes nothing read back.
        let Some(stream) = number else {
            self.diagnose(
                Code::UnknownWriteStream,
                span,
                "\\write to an unknown stream: the shell and every open file may get it".into(),
            );
            let label = Some("an unknown stream".to_string());
            self.occurrence(OccKind::Write, text.clone(), label.clone(), span);
            // Only a run that draws stream 18 reaches the shell.
            let context = crate::analysis::observe::OccContext { certain: false, ..self.occurrence_context() };
            self.occurrence_in(OccKind::ShellEscape, text, label, span, &context);
            return;
        };
        // tex.web § 1370
        let open = (0..128).contains(&stream) && self.write_open(stream) != Some(false);
        if immediate && stream != 18 && !open {
            let text = self.terminal_text(tokens, span);
            let at = self.raised_at(span);
            crate::analysis::observe::warned(self, &text, at);
            if self.probe.is_none() {
                self.note_missing_file_error(&text, at);
            }
            let text = crate::analysis::machine::without_serials(&text).into_owned();
            let typed = self.typed_runs(tokens, &text);
            self.occurrence_written(
                OccKind::Message,
                text,
                Some(format!("stream {stream}")),
                at,
                Box::default(),
                typed,
            );
            return;
        }
        let kind = if stream == SHELL_ESCAPE_STREAM { OccKind::ShellEscape } else { OccKind::Write };
        self.occurrence(kind, text, Some(format!("stream {stream}")), span);
    }

    /// tex.web § 1256
    pub(super) fn font_def(&mut self, by: Sym, span: Span) {
        self.load_font(by, span);
    }

    /// tex.web § 1275
    pub(super) fn open_in(&mut self, by: Sym, span: Span) {
        let stream = self.scan_stream(by, Names::Stream, span);
        self.read_equals();
        let name = self.read_file_name();
        if let Some(command) = name.strip_prefix('|') {
            return match self.program(command, "|", span) {
                true => self.unknown_stream(stream),
                false => self.set_stream(stream, None),
            };
        }
        let base = self.base().to_path_buf();
        self.early_tool_file(&name);
        // tex.web § 537
        let path = match self.written_text(&name).flatten() {
            Some(_) => Some(base.join(name.trim())),
            None => {
                let found = self.resolver_mut().resolve(&name, LoadKind::Input, &base);
                found.filter(|path| !self.elsewhere(path))
            }
        };
        // The file takes its table number where its text is first read, so a build file missing at the first run's
        // `\openin` is numbered alike in every run.
        if let Some(path) = &path {
            self.note_opened(&path.display().to_string());
            if let Some(stream) = stream {
                self.carried.stream_paths.insert(stream, path.display().to_string());
            }
        }
        // tex.web § 1275
        if let Some(path) = path.as_ref().filter(|_| self.written_text(&name).is_none()) {
            self.note_found(path);
            crate::project::overlay::probed(path);
            return self.set_stream(stream, Some(vec![crate::analysis::machine::deferred_line(path)]));
        }
        let Some(bytes) = self.input_bytes(&name) else {
            return match self.written_named(&name) {
                Some(None) => self.set_stream(stream, Some(vec![crate::engine::tex::UNKNOWN_ANY.to_string()])),
                _ => self.unknown_stream(stream),
            };
        };
        if let Some(path) = path.as_ref().filter(|_| bytes.is_some()) {
            self.register_file(path.display().to_string(), LoadKind::Input);
        }
        let own = self.written_text(&name).flatten();
        let text = own.or_else(|| Some(crate::engine::source::decode(&bytes?))).map(|t| {
            let text = self.pick_text(by, span, t);
            self.opened_text(text, span)
        });
        let lines = text.map(|t| t.lines().map(str::to_string).collect::<Vec<_>>());
        self.set_stream(stream, lines);
    }

    /// tex.web § 1225
    pub(super) fn read_line_into(&mut self, by: Sym, span: Span) {
        self.env.effective += 1;
        self.side_effects += 1;
        // tex.web § 1213
        (self.prefixes.long, self.prefixes.outer, self.prefixes.protected) = (false, false, false);
        let stream = self.scan_number();
        // tex.web § 1225
        self.scan_keyword("to");
        let Some(name) = self.read_r_token() else { return };
        self.pin_stream(stream, by, Some(span));
        self.load_stream(stream, by, span);
        let open = self.stream_open(stream);
        // tex.web § 484
        let mode = self.intern("interactionmode");
        let typed = (open == Some(false) && !self.cfg.answer.is_empty())
            .then(|| self.env.value(mode).as_int().filter(|&mode| mode > 1))
            .flatten()
            .map(|_| crate::engine::source::recode(&self.cfg.answer).into_owned());
        if open != Some(true) && typed.is_none() {
            if open == Some(false) && std::mem::take(&mut self.missing_prompt) {
                let meaning = self.make_macro(ParameterText::default(), Vec::new());
                self.define(name, meaning, by, DefMode::Declare, span);
                return;
            }
            if open == Some(false) && self.terminal_read_is_fatal(span) {
                return;
            }
            if open == Some(false) && self.probe.is_some() {
                self.probe_waits();
                return;
            }
            let what = if open == Some(false) { "the terminal" } else { "an unknown stream" };
            self.diagnose(
                Code::TerminalRead,
                span,
                format!("\\{} reads from {what}, so what it gives is unknown", self.name(by)),
            );
            self.define(name, Meaning::Unknown, by, DefMode::Declare, span);
            return;
        }
        let stream = stream.expect("an open stream has a number");
        // tex.web § 483, tex.web § 486
        let mut body = Vec::new();
        let mut depth = 0i64;
        loop {
            let line = typed.clone().unwrap_or_else(|| self.take_stream_line(stream).unwrap_or_default());
            let kept = self.out.origins.is_some() && typed.is_none();
            let from = kept.then(|| self.stream_place(stream)).flatten();
            for t in self.tokenize_line(&line, from.unwrap_or(span), from.is_some()) {
                // tex.web § 336
                let outer = self.outer_name(t);
                let parted = outer.is_some_and(|s| self.part_kind(s, t.span, crate::engine::env::outer_macro));
                if let Some(outer) = if parted { self.outer_name(t) } else { outer } {
                    let text = format!(
                        "Forbidden control sequence found while scanning definition of \\{}: \\{} is \\outer",
                        self.name(name),
                        self.name(outer)
                    );
                    self.diagnose(Code::ForbiddenOuter, span, text);
                    body.push(Token::new(Tok::Chr(' ', Catcode::Space), t.span));
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    body.push(Token::new(Tok::Chr('}', Catcode::End), t.span));
                    continue;
                }
                match t.tok {
                    Tok::Chr(_, Catcode::Begin) => depth += 1,
                    // tex.web § 483
                    Tok::Chr(_, Catcode::End) if depth == 0 => break,
                    Tok::Chr(_, Catcode::End) => depth -= 1,
                    _ => {}
                }
                body.push(t);
            }
            if depth == 0 || typed.is_some() || self.stream_at_end(stream) != Some(false) {
                break;
            }
        }
        let meaning = self.make_macro(ParameterText::default(), body);
        self.define(name, meaning, by, DefMode::Declare, span);
    }

    /// tex.web § 484
    pub(crate) fn terminal_read_is_fatal(&mut self, span: Span) -> bool {
        let mode = self.intern("interactionmode");
        let Some(level) = self.env.value(mode).as_int() else { return false };
        if level > 1 {
            return false;
        }
        self.fatal_error(Code::TerminalReadFatal, crate::analysis::machine::TERMINAL_READ.into(), span);
        true
    }

    /// tex.web § 93
    pub(crate) fn fatal_error(&mut self, code: Code, message: String, span: Span) {
        let severity = if self.took_unknown_arm() { Severity::Imprecision } else { Severity::Warning };
        self.diagnose_as(severity, code, span, message);
        self.halted = true;
    }

    pub(crate) fn read_file_name(&mut self) -> String {
        self.read_file_name_quoted().0
    }

    pub(crate) fn read_file_name_quoted(&mut self) -> (String, bool) {
        let (name, quoted) = self.scan_file_name();
        (crate::engine::source::file_name(&name).into_owned(), quoted)
    }

    fn scan_file_name(&mut self) -> (String, bool) {
        while let Some(t) = self.next_x_token() {
            if !self.is_spacer(t) && !self.is_relax(t) {
                self.unread_uncounted(t);
                break;
            }
        }
        match self.peek() {
            Some(t) if t.is_cat(Catcode::Begin) => {
                let raw = self.read_undelimited();
                let expanded = self.expand_tokens(Rc::from(raw));
                (self.text_of(&expanded), false)
            }
            _ => {
                // tex.web § 526
                let mut name = String::new();
                let (mut quoted, mut any_quote) = (false, false);
                while let Some(t) = self.next_token() {
                    if let Some(sym) = t.cs()
                        && self.expandable(sym)
                        && !self.read_noexpanded(t)
                    {
                        self.unread_uncounted(t);
                        if !self.step() {
                            break;
                        }
                        continue;
                    }
                    // tex.web § 526, tex.web § 516
                    let ch = match t.tok {
                        Tok::Chr(c, cat) => Some((c, cat)),
                        Tok::Cs(sym) => match self.env.meaning(sym) {
                            Meaning::Char(c, cat) => Some((c, cat)),
                            _ => None,
                        },
                        Tok::Param(_) => None,
                    };
                    match ch {
                        Some(('"', Catcode::Letter | Catcode::Other)) => {
                            quoted = !quoted;
                            any_quote = true;
                        }
                        Some((' ', _)) if quoted => name.push(' '),
                        Some((' ', _)) if name == "|" => {}
                        Some((' ', _)) => break,
                        Some((
                            c,
                            Catcode::Letter
                            | Catcode::Other
                            | Catcode::Space
                            | Catcode::Begin
                            | Catcode::End
                            | Catcode::Math
                            | Catcode::Tab
                            | Catcode::Param
                            | Catcode::Sup
                            | Catcode::Sub,
                        )) => name.push(c),
                        _ => {
                            self.unread(t);
                            break;
                        }
                    }
                }
                (name, any_quote)
            }
        }
    }

    pub(crate) fn is_switch(&self, sym: Sym) -> bool {
        if !matches!(self.env.meaning(sym).prim(), Some(Primitive::If(Cond::True | Cond::False))) {
            return false;
        }
        let Some(rest) = self.name(sym).strip_prefix("if").filter(|r| !r.is_empty()) else { return false };
        self.out.interner.lookup(&format!("{rest}true")).is_some_and(|t| self.env.is_defined(t))
    }

    /// tex.web § 1279
    pub(super) fn message(&mut self, by: Sym, span: Span) {
        let name = self.name(by).to_string();
        let Some((raw, expanded)) = self.read_expanded_text() else { return };
        // tex.web § 1280
        let text = self.terminal_text(&expanded, span);
        let mut at = self.raised_at(span);
        let mut written = self.written_runs(&expanded).into_vec();
        let error = matches!(self.env.meaning(by).prim(), Some(Primitive::Message { error: true }));
        if error && let Some(read) = written.iter().find(|w| w.file == at.file && w.line > at.line) {
            at = *read;
        }
        if error {
            written.extend(self.lasting_paragraph().or_else(|| self.stored_text()));
        }
        crate::analysis::observe::warned(self, &text, at);
        let unread = error && self.probe_read() == Some(0);
        if let Some(watch) = self.probe.as_mut().filter(|_| error) {
            watch.early |= watch.error.is_none() && unread && watch.taken == 0;
            if watch.error.is_none() {
                (watch.error, watch.taken_then) = (Some(text.clone()), watch.taken);
            }
            watch.errors += 1;
        }
        if self.probe.is_none() && error {
            self.note_raised(&text, at);
            self.certain_error(&text, false, span);
            // tex.web § 1283
            self.count_error(at);
        }
        if self.probe.is_none() {
            self.note_missing_file_error(&text, at);
        }
        let possible = error && !self.error_is_sure(&text, false);
        let text = crate::analysis::machine::without_serials(&text).into_owned();
        let typed = self.typed_runs(&expanded, &text);
        if let Some(node) = self.occurrence_written(OccKind::Message, text, Some(name), at, written.into(), typed) {
            self.reads_value(node, &raw);
            self.note_possible(node, possible);
        }
    }

    /// tex.web § 1094
    fn lasting_paragraph(&self) -> Option<Span> {
        use crate::engine::mode::Modes;
        let lasts = self.par_inserted.is_some_and(|(_, again)| again > 0);
        let on_page = self.mode == Modes::HORIZONTAL && self.list == Modes::VERTICAL;
        self.out.facts.text.par_starts.last().filter(|_| lasts && on_page).map(|p| p.1)
    }

    fn typed_runs(&mut self, text: &[Token], shown: &str) -> Typed {
        if !text.iter().any(|t| self.project_file(t.span.file)) {
            return Typed::default();
        }
        let (to, escape) = (self.file_selector(), self.escape_char());
        let mut rest = Some(shown);
        let pieces: Vec<(usize, Span)> = (text.iter())
            .map(|t| {
                let piece = crate::engine::tex::detokenize_in(&[*t], &self.out.interner, escape, &self.catcodes, to);
                let piece = crate::analysis::machine::without_serials(&piece);
                rest = rest.and_then(|rest| rest.strip_prefix(&*piece));
                (piece.len(), t.span)
            })
            .collect();
        rest.map(|_| self.typed_in(pieces)).unwrap_or_default()
    }

    pub(crate) fn typed_in(&self, pieces: impl IntoIterator<Item = (usize, Span)>) -> Typed {
        let (mut runs, mut at): (Vec<(u32, u32, Span)>, u32) = (Vec::new(), 0);
        for (bytes, span) in pieces {
            let from = at;
            at += bytes as u32;
            match runs.last_mut().filter(|r| r.1 == from && r.2.file == span.file) {
                Some(run) => run.1 = at,
                None if self.project_file(span.file) => runs.push((from, at, span)),
                None => {}
            }
        }
        runs.into()
    }

    fn written_runs(&self, text: &[Token]) -> Box<[Span]> {
        const RUNS: usize = 4;
        let mut runs: Vec<Span> = Vec::new();
        let mut inside = false;
        for t in text {
            let mine = self.project_file(t.span.file);
            if mine && !inside && !runs.iter().any(|r| (r.file, r.line) == (t.span.file, t.span.line)) {
                runs.push(t.span);
            }
            inside = mine;
        }
        runs.truncate(RUNS);
        runs.into()
    }

    pub(crate) fn note_raised(&mut self, text: &str, at: Span) {
        let context: Rc<[Sym]> = Rc::from(self.env_stack.as_slice());
        let certain = self.exact();
        let mut names: crate::fixed::HashSet<Sym> = self.call_stack().collect();
        if let Some((sym, _)) = self.file_call {
            names.insert(sym);
        }
        for name in names {
            self.raise_once(crate::analysis::facts::RaisedError {
                name,
                text: text.to_string(),
                span: at,
                context: context.clone(),
                certain,
            });
        }
    }
}
