//! Files and terminal: \write, \read, \openin, \message.

use super::*;
use crate::analysis::machine::WriteText;
use crate::engine::tex::Shows;
use crate::project::config::Engine;

impl Machine<'_> {
    /// `\input⟨file name⟩` (tex.web § 537): the file is read next.
    pub(super) fn load_command(&mut self, span: Span, kind: LoadKind) {
        let name = self.read_file_name();
        self.load(&name, kind, span, Vec::new(), None);
    }

    /// `\write⟨number⟩{…}` (tex.web § 1350): text is expanded when written, at
    /// once after `\immediate` (tex.web § 1375), else at shipout (§ 1370),
    /// a whatsit till then. Stream 18 is the shell, run only with shell escape.
    pub(super) fn write_stream(&mut self, span: Span) {
        let immediate = std::mem::take(&mut self.prefixes.immediate);
        let stream = self.scan_number();
        let text = self.read_general_text();
        if !immediate {
            // What the call records: its text as a shipout now would expand it.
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
        let Some(text) = text else { return };
        self.write_text(stream, text, Some(prints), span);
    }

    /// The text of a `\write` expanded as it is written (tex.web § 1370): in no mode, on no
    /// list, and up to the `}` after it. One that expansion took or made before it is the
    /// "Unbalanced write command", which writes what stands before it (§ 1371).
    pub(crate) fn expand_write(&mut self, text: &[Token], span: Span) -> Option<Vec<Token>> {
        use crate::engine::mode::{Last, Modes, Natural, TAIL};
        let empty = Natural { tail: [Last::Empty; TAIL], ..Natural::default() };
        let mode = std::mem::replace(&mut self.mode, Modes::NONE);
        let list = self.natural.set_aside(Some(empty));
        let end = Token::new(Tok::Chr('}', Catcode::End), span);
        // The `{` TeX puts before the text counts too, so the alignment around sees no brace.
        let braces = self.align_state;
        self.align_state += 1;
        let mut out = self.expand_tokens(text.iter().copied().chain([end]).collect());
        (self.mode, self.align_state) = (mode, braces);
        self.natural.set_aside(list);
        // A run that stopped (a prefix handed on, a limit) reads no more, so no brace is missing.
        if self.halted || self.out.exhausted {
            return Some(out);
        }
        match crate::engine::tex::group_end(&out, 0) {
            Some(at) if at + 1 == out.len() => _ = out.pop(),
            // Text satex does not know may hold the brace.
            _ if out
                .iter()
                .any(|t| t.cs().is_some_and(|s| self.name(s).starts_with(crate::engine::tex::UNKNOWN_PREFIX))) => {}
            found => {
                let text = "Unbalanced write command";
                self.diagnose(Severity::Warning, "unbalanced-write", span, text.into());
                // The `}` was taken, so the scan ran into `\endwrite`: a fatal error.
                self.halted |= found.is_none() && self.surely_run();
                out.truncate(found?);
            }
        }
        Some(out)
    }

    /// An expanded `\write` text written now, recorded when `immediate`, with where the
    /// input line is printed in it. One
    /// of several texts: now, a path per text, so the file holds it exactly;
    /// at shipout, a write per text, the files joined.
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
                // Past `limits.meaning_set` squared texts, each is unknown text of its class.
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
        let to = self.file_selector();
        let escape = self.escape_char();
        let file = self.as_written(&text);
        let line = crate::engine::tex::detokenize_in(&file, &self.out.interner, escape, &self.catcodes, to);
        let Some(prints) = immediate else { return self.write_line(number, &line) };
        // Where the line stands in what is printed: TeX prints from left to right.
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

    /// How the engine prints to a file, the log and the terminal: broken at `\newlinechar`
    /// (tex.web §§ 59, 1370).
    fn file_selector(&mut self) -> crate::engine::tex::Selector {
        let newlinechar = self.intern("newlinechar");
        let newline = self.env.value(newlinechar).as_int().and_then(|c| u32::try_from(c).ok()).and_then(char::from_u32);
        let shows = match self.out.plugins.engine {
            Engine::LuaTeX => Shows::All,
            Engine::XeTeX => Shows::Unicode,
            _ if self.building_kernel || self.out.format.is_some() => Shows::Bytes,
            _ => Shows::Ascii,
        };
        crate::engine::tex::Selector::File { newline, shows }
    }

    /// `text` as the terminal shows it.
    fn terminal_text(&mut self, text: &[Token]) -> String {
        let (to, escape) = (self.file_selector(), self.escape_char());
        crate::engine::tex::detokenize_in(text, &self.out.interner, escape, &self.catcodes, to)
    }

    fn write_line(&mut self, number: Option<i64>, line: &str) {
        self.write_output(number, line);
        if number == Some(18) {
            self.run_shell(line);
        }
    }

    /// Makes the write `w` whose text is expanded: a run of `\write`, or a replay of one
    /// ([`Machine::write_again`]).
    pub(crate) fn written(&mut self, w: WriteText) {
        let open = self.memo_write_opens();
        if let Some(line) = &w.line {
            self.write_line(w.stream, line);
        }
        self.write_facts(w.stream, &w.text, w.line.is_some(), w.span);
        if let Some(text) = w.later.clone() {
            self.defer(crate::analysis::machine::Whatsit::Write { stream: w.stream, text, span: w.span });
        }
        self.memo_wrote(open, w);
    }

    /// `text` as a file or a `\scantokens` pseudo file holds it: unknown
    /// text is one character that reads back as unknown text of its class
    /// ([`crate::engine::tex::Mouth::next_with`]).
    pub(super) fn as_written(&mut self, text: &[Token]) -> Vec<Token> {
        let syms = self.typed_syms();
        let typed = crate::engine::env::typed!(self, syms);
        // A whole number of typed digits (no slice of one): its interval, so a
        // rerun reads the number it may be, not any digits.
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
                    // One of several texts: the class they share.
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

    /// What a `\write` call records: its line, and the text as an occurrence.
    pub(super) fn write_facts(&mut self, number: Option<i64>, text: &[Token], immediate: bool, span: Span) {
        crate::analysis::observe::write(self, text, number.unwrap_or(-1));
        let (tokens, text) = (text, self.text_of(text));
        // An unpinned stream may be the shell or a file the run opened, so both
        // are recorded. The log case writes nothing read back.
        let Some(stream) = number else {
            self.diagnose(
                Severity::Imprecision,
                "unknown-write-stream",
                span,
                "\\write to a stream satex could not pin down. The shell and every open file may get it".into(),
            );
            let label = Some("an unknown stream".to_string());
            self.occurrence(OccKind::Write, text.clone(), label.clone(), span);
            // Only a run that draws stream 18 reaches the shell.
            let context = crate::analysis::observe::OccContext { certain: false, ..self.occurrence_context() };
            self.occurrence_in(OccKind::ShellEscape, text, label, span, &context);
            return;
        };
        // tex.web § 1370: a stream not open writes to terminal and log. That is a
        // message.
        let open = (0..128).contains(&stream) && self.write_open(stream) != Some(false);
        if immediate && stream != 18 && !open {
            let text = self.terminal_text(tokens);
            let at = self.raised_at(span);
            crate::analysis::observe::warned(self, &text, at);
            if self.probe.is_none() {
                self.note_missing_file_error(&text, at);
            }
            self.occurrence(OccKind::Message, text, Some(format!("stream {stream}")), at);
            return;
        }
        let kind = if stream == 18 { OccKind::ShellEscape } else { OccKind::Write };
        self.occurrence(kind, text, Some(format!("stream {stream}")), span);
    }

    /// `\font\name=⟨file⟩ at ⟨size⟩` (tex.web § 1256): the name becomes a font
    /// identifier, which NFSS's `\ifx\font@name\relax` tests for.
    pub(super) fn font_def(&mut self, by: Sym, span: Span) {
        self.load_font(by, span);
    }

    /// `\openin⟨number⟩=⟨file name⟩` (tex.web § 1275). The name resolves as the
    /// engine would, so `\ifeof` answers for real.
    pub(super) fn open_in(&mut self, by: Sym, span: Span) {
        let stream = self.scan_stream(by, Names::Stream, span);
        self.read_equals();
        let name = self.read_file_name();
        let base = self.base().to_path_buf();
        self.early_tool_file(&name);
        // A file this run wrote is read as written (tex.web § 537), as `\input` does.
        let path = match self.written_text(&name).flatten() {
            Some(_) => Some(base.join(name.trim())),
            None => self.resolver_mut().resolve(&name, LoadKind::Input, &base),
        };
        // The file takes its number in the run's table where its text is first read, not here:
        // a build file missing at the first run's `\openin` numbers alike in every run.
        if let Some(path) = &path {
            self.note_opened(&path.display().to_string());
            if let Some(stream) = stream {
                self.carried.stream_paths.insert(stream, path.display().to_string());
            }
        }
        // tex.web § 1275 only opens the file: its first `\read` takes the text
        // ([`Machine::load_stream`]), so `\ifeof` after `\openin` reads none.
        if let Some(path) = path.as_ref().filter(|_| self.written_text(&name).is_none()) {
            if self.out.facts.found.len() < self.cfg.limits.facts {
                self.out.facts.found.insert(path.display().to_string());
            }
            crate::project::overlay::probed(path);
            return self.set_stream(stream, Some(vec![crate::analysis::machine::deferred_line(path)]));
        }
        // A file this run surely wrote is open on unknown lines; one it may have written leaves the stream unknown.
        let Some(bytes) = self.input_bytes(&name) else {
            return match self.written_named(&name) {
                Some(None) => self.set_stream(stream, Some(vec![crate::engine::tex::UNKNOWN_ANY.to_string()])),
                _ => self.unknown_stream(stream),
            };
        };
        if let Some(path) = path.as_ref().filter(|_| bytes.is_some()) {
            self.register_file(path.display().to_string(), LoadKind::Input);
        }
        let text = bytes.map(|b| self.pick_text(by, span, crate::engine::source::decode(&b)));
        let lines = text.map(|t| t.lines().map(str::to_string).collect::<Vec<_>>());
        self.set_stream(stream, lines);
    }

    /// `\read⟨number⟩to⟨cs⟩` (tex.web § 1225): one line becomes the replacement
    /// text.
    pub(super) fn read_line_into(&mut self, by: Sym, span: Span) {
        self.env.effective += 1;
        self.side_effects += 1;
        // tex.web § 1213: only `\def` and its kin take `\long`, `\outer` and `\protected`.
        (self.prefixes.long, self.prefixes.outer, self.prefixes.protected) = (false, false, false);
        let stream = self.scan_number();
        // tex.web § 1225: a missing `to` is inserted.
        self.scan_keyword("to");
        let Some(name) = self.read_r_token() else { return };
        self.pin_stream(stream, by, Some(span));
        self.load_stream(stream, by, span);
        let open = self.stream_open(stream);
        if open != Some(true) {
            // tex.web § 484: a stream not open reads the terminal, giving whatever
            // the user types. An unpinned number may name an open stream, so it
            // never ends the job.
            // a missing file's prompt: go on without it, as Return does
            if open == Some(false) && std::mem::take(&mut self.missing_prompt) {
                let meaning = self.make_macro(ParameterText::default(), Vec::new());
                self.define(name, meaning, by, DefMode::Declare, span);
                return;
            }
            if open == Some(false) && self.terminal_read_is_fatal(span) {
                return;
            }
            // A probe asks what a command reads: what follows a prompt is
            // the user's answer, so the run ends at it (a missing file's
            // `\typein` would otherwise ask again until the budget is spent).
            if open == Some(false) && self.probe.is_some() {
                self.probe_waits();
                return;
            }
            let what = if open == Some(false) { "the terminal" } else { "a stream satex could not pin down" };
            self.diagnose(
                Severity::Imprecision,
                "terminal-read",
                span,
                format!("\\{} reads from {what}, so what it gives is unknown", self.name(by)),
            );
            self.define(name, Meaning::Unknown, by, DefMode::Declare, span);
            return;
        }
        let stream = stream.expect("an open stream has a number");
        // tex.web § 483: each line gets `\endlinechar`, read until braces
        // balance. Past the file's end the line is empty, making `\par` (§ 486).
        let mut body = Vec::new();
        let mut depth = 0i64;
        loop {
            let line = self.take_stream_line(stream).unwrap_or_default();
            for t in self.tokenize_line_at(&line, span) {
                // tex.web § 336: an `\outer` macro ends the definition being read: a space stands
                // for it, and a `}` is inserted.
                if let Some(outer) = self.outer_name(t) {
                    let text = format!(
                        "Forbidden control sequence found while scanning definition of \\{}: \\{} is \\outer",
                        self.name(name),
                        self.name(outer)
                    );
                    self.diagnose(Severity::Warning, "forbidden-outer", span, text);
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
                    // tex.web § 483: an unmatched `}` aborts the line.
                    Tok::Chr(_, Catcode::End) if depth == 0 => break,
                    Tok::Chr(_, Catcode::End) => depth -= 1,
                    _ => {}
                }
                body.push(t);
            }
            if depth == 0 || self.stream_at_end(stream) != Some(false) {
                break;
            }
        }
        let meaning = self.make_macro(ParameterText::default(), body);
        self.define(name, meaning, by, DefMode::Declare, span);
    }

    /// tex.web § 484: in `\batchmode` and `\nonstopmode` a terminal read is
    /// fatal. With the mode unknown the read may happen and the caller goes on.
    pub(crate) fn terminal_read_is_fatal(&mut self, span: Span) -> bool {
        let mode = self.intern("interactionmode");
        let Some(level) = self.env.value(mode).as_int() else { return false };
        if level > 1 {
            return false;
        }
        // On an arm a join left (a stream place, a flag) the stream may be
        // closed only where the flag does not fit: not TeX's for certain.
        let severity = if self.took_unknown_arm() { Severity::Imprecision } else { Severity::Warning };
        self.diagnose(
            severity,
            "terminal-read-fatal",
            span,
            "*** (cannot \\read from terminal in nonstop modes)".into(),
        );
        self.halted = true;
        true
    }

    pub(crate) fn read_file_name(&mut self) -> String {
        self.read_file_name_quoted().0
    }

    /// File name, as the file's own text spells it, and whether it has a `"` quoted part (for XeTeX `\font`).
    pub(crate) fn read_file_name_quoted(&mut self) -> (String, bool) {
        let (name, quoted) = self.scan_file_name();
        (crate::engine::source::file_name(&name).into_owned(), quoted)
    }

    fn scan_file_name(&mut self) -> (String, bool) {
        self.skip_spaces();
        match self.peek() {
            // web2c's `scan_file_name_braced` (tex.ch): a braced name expands as `\edef`
            // does, primitives too (`\openout\w{\jobname.mmz}`, memoize.sty).
            Some(t) if t.is_cat(Catcode::Begin) => {
                let raw = self.read_undelimited();
                let expanded = self.expand_tokens(Rc::from(raw));
                (self.text_of(&expanded), false)
            }
            _ => {
                // tex.web § 526: scanned with `get_x_token`, so `\@@input\jobname.aux`
                // names the job. What the gullet cannot remove ends the name and stays.
                // web2c's `more_name`: `"` opens or closes a quoted part and is not part
                // of the name. A space inside quotes is (`\@@input\@filef@und`).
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
                    // tex.web § 526: a character of any category up to 12,
                    // explicit or implicit, is part of the name (`_`, `^`,
                    // braces too: `pgfplotsoldpgfsupp_loader.code.tex`).
                    // `more_name` ends it at code 32, whatever the category
                    // (§ 516), and the space is consumed.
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

    /// `\newif`: `\if⟨name⟩` with `\⟨name⟩true` defined (latex.ltx).
    /// Primitive copies like expl3's `\if_false:` are not switches.
    pub(crate) fn is_switch(&self, sym: Sym) -> bool {
        if !matches!(self.env.meaning(sym).prim(), Some(Primitive::If(Cond::True | Cond::False))) {
            return false;
        }
        let Some(rest) = self.name(sym).strip_prefix("if").filter(|r| !r.is_empty()) else { return false };
        self.out.interner.lookup(&format!("{rest}true")).is_some_and(|t| self.env.is_defined(t))
    }

    /// `\message` and `\errmessage` (tex.web § 1279): expand text like `\edef`.
    pub(super) fn message(&mut self, by: Sym, span: Span) {
        let name = self.name(by).to_string();
        let Some((raw, expanded)) = self.read_expanded_text() else { return };
        // tex.web § 1280: shown as `show_token_list` shows it, `\Join ` with its space.
        let text = self.terminal_text(&expanded);
        // The message belongs to the command the file called, wherever the
        // raising code was defined.
        let at = self.raised_at(span);
        crate::analysis::observe::warned(self, &text, at);
        if let (Some(watch), Some(Primitive::Message { error: true })) = (&mut self.probe, self.env.meaning(by).prim())
        {
            watch.error.get_or_insert_with(|| text.clone());
            watch.errors += 1;
        }
        if self.probe.is_none() && matches!(self.env.meaning(by).prim(), Some(Primitive::Message { error: true })) {
            self.note_raised(&text, at);
            self.certain_error(&text, false, span);
            // tex.web § 1283: `\errmessage` is one of the engine's errors.
            self.count_error(at);
        }
        if self.probe.is_none() {
            self.note_missing_file_error(&text, at);
        }
        if let Some(node) = self.occurrence(OccKind::Message, text, Some(name), at) {
            self.reads_value(node, &raw);
        }
    }

    /// Attribute `text` to every name whose doing it still is: the macro call
    /// stack, plus the command the file called (`self.file_call`). `\item` has
    /// left the stack when `\makelabel` raises "Lonely \item", yet owns it.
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
