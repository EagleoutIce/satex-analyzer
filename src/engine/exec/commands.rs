//! Executing commands, prefixes and definitions.

use super::*;

impl Machine<'_> {
    pub fn execute(&mut self, p: Primitive, by: Sym, span: Span) {
        use crate::engine::builtins::{ModeCmd, Typeset};
        // Commands without operands whose work is all on the list: a kept effect does them again.
        match p {
            Primitive::Mode(ModeCmd::Par) | Primitive::Typeset(Typeset::Plain) => self.list_op(Some((p, by, span))),
            _ => self.obey(p, by, span),
        }
    }

    pub(crate) fn obey(&mut self, p: Primitive, by: Sym, span: Span) {
        self.drop_prefixes(Some((p, by)), span);
        self.forget_main_tail(p);
        self.align_peek(p, by);
        // What may put a node on the current list.
        if matches!(
            p,
            // `\unskip`, `\unkern`, `\unpenalty` only take an item away.
            Primitive::Typeset(
                crate::engine::builtins::Typeset::Number
                    | crate::engine::builtins::Typeset::Dimen
                    | crate::engine::builtins::Typeset::Glue
                    | crate::engine::builtins::Typeset::Delimiter
            ) | Primitive::Accent
                | Primitive::Pdf(_)
                | Primitive::Command(_)
                | Primitive::AlignMark
                | Primitive::AlignTab
                | Primitive::Lua(_)
                | Primitive::Write
        ) && !self.immediate_whatsit(p)
            && !crate::engine::builtins::assignment(p)
            || matches!(p, Primitive::Mode(cmd) if cmd != crate::engine::builtins::ModeCmd::Par)
        {
            use crate::engine::builtins::PdfOp;
            self.material |= match p {
                // `\pdfobj` makes an object, `\pdfrefobj` its node (pdfTeX manual); settings add none.
                Primitive::Pdf(PdfOp::Object | PdfOp::Resources | PdfOp::Variable) => 0,
                // Glue, kerns and penalties are no box (§ 1000): appending
                // the item says what it is ([`Machine::append_item`]). A
                // `\write` or `\special` is a whatsit, which the page
                // builder does not count either.
                Primitive::Typeset(_)
                | Primitive::Write
                | Primitive::Pdf(PdfOp::Literal | PdfOp::Special)
                // What a box brings along it says itself.
                | Primitive::Mode(
                    crate::engine::builtins::ModeCmd::Vertical(crate::engine::builtins::Material::Unpackage { .. })
                    | crate::engine::builtins::ModeCmd::Horizontal(crate::engine::builtins::Material::Unpackage {
                        ..
                    }),
                ) => crate::engine::mode::MATERIAL,
                // tex.web §§ 1075, 1100: `\shipout` puts nothing on the list,
                // and an insertion is no box the page builder counts (§ 1000).
                Primitive::Mode(crate::engine::builtins::ModeCmd::ShipOut) => 0,
                Primitive::Mode(crate::engine::builtins::ModeCmd::Insert { .. }) => crate::engine::mode::MATERIAL,
                _ => crate::engine::mode::MATERIAL | crate::engine::mode::BOXED,
            };
            self.natural_before(p, by, span);
        }
        if p == Primitive::Typeset(crate::engine::builtins::Typeset::Plain) {
            let removed = match self.name(self.env.identity(by)) {
                "unskip" => crate::engine::mode::Removed::Glue,
                "unkern" => crate::engine::mode::Removed::Kern,
                _ => crate::engine::mode::Removed::Penalty,
            };
            self.remove_item(removed);
        }
        self.scoped(p, span, |m| m.execute_command(p, by, span));
        if p == Primitive::IntegerParameter && self.env.identity(by) == self.intern("spacefactor") {
            let sf = self.env.value(self.env.identity(by)).as_int();
            if let Some(n) = &mut *self.natural {
                n.space_factor = sf;
            }
        }
        // tex.web § 679: `\prevdepth` decides interline glue before the next
        // box, so an empty list may now take some. tex.web § 1086 reads
        // `\boxmaxdepth` before the group ends, past where `group_closed`
        // can see it.
        if p == Primitive::DimenParameter {
            let which = self.env.identity(by);
            let (prevdepth, boxmaxdepth) = (self.intern("prevdepth"), self.intern("boxmaxdepth"));
            if let Some(n) = &mut *self.natural {
                n.prior |= which == prevdepth;
                n.capped |= which == boxmaxdepth;
            }
            // tex.web § 1245: `page_so_far` is no table entry, so global.
            if let Some(crate::engine::builtins::Owned::PageSoFar { .. }) =
                crate::engine::builtins::owned(self.name(which))
            {
                let key = format!("page.set.{}", self.name(which));
                let value = self.env.value(which);
                self.set_engine(&key, value, true);
                self.set_engine("page.set", Value::Int(1), true);
            }
        }
        // tex.web § 1269: the `\afterassignment` token is put back only
        // once the assignment it followed is done.
        if crate::engine::builtins::assignment(p)
            && !matches!(p, Primitive::Command(crate::engine::builtins::Syntax::CombineToks(_)))
            && let Some(token) = self.after_assignment.take()
        {
            self.unread(token);
        }
    }

    /// tex.web § 1214: `\globaldefs` decides an assignment's scope. An
    /// unknown one leaves it open: assign globally, then widen to either.
    pub(crate) fn scoped(&mut self, p: Primitive, span: Span, run: impl FnOnce(&mut Self)) {
        let scope = crate::engine::builtins::assignment(p) && self.apply_global_defs();
        let recent = scope.then(|| {
            let recent = self.env.recent();
            self.env.clear_recent();
            recent
        });
        run(self);
        // tex.web § 1211: the prefixes belong to this command alone, whether it read them or not.
        if !matches!(p, Primitive::Relax | Primitive::Prefix(_)) && !crate::engine::builtins::expandable(p) {
            self.prefixes = Default::default();
        }
        if let Some(recent) = recent {
            self.diagnose(
                Severity::Imprecision,
                "unknown-globaldefs",
                span,
                "\\globaldefs holds a number satex does not know, so what the assignment left is unknown".into(),
            );
            self.widen_recent();
            self.env.set_recent(recent);
        }
    }

    /// tex.web § 1375: `\immediate` before `\write`, `\openout` or
    /// `\closeout` does it at once and leaves no whatsit on the list.
    pub(super) fn immediate_whatsit(&self, p: Primitive) -> bool {
        use crate::engine::builtins::Syntax;
        self.prefixes.immediate
            && matches!(p, Primitive::Write | Primitive::Command(Syntax::OpenOut | Syntax::CloseOut))
    }

    /// tex.web § 1212: a prefix before a command that is no assignment is
    /// dropped ("You can't use a prefix with"). § 1375: `\immediate` looks
    /// at one command only. `None` is a character.
    pub(crate) fn drop_prefixes(&mut self, command: Option<(Primitive, Sym)>, span: Span) {
        use Primitive as P;
        let p = command.map(|(p, _)| p);
        let (global, shape) =
            (self.prefixes.global, self.prefixes.long || self.prefixes.outer || self.prefixes.protected);
        let name = |m: &Self| command.map_or_else(|| "a character".into(), |(_, by)| format!("`\\{}'", m.name(by)));
        let main = match p {
            None => true,
            Some(p) => matches!(
                p,
                P::Mode(_)
                    | P::Typeset(_)
                    | P::Accent
                    | P::Message { .. }
                    | P::Write
                    | P::BeginGroup
                    | P::EndGroup
                    | P::End
                    | P::AlignMark
                    | P::AlignTab
                    | P::IgnoreSpaces
                    | P::Defer(_)
                    | P::OpenIn
                    | P::CloseIn
                    | P::Command(crate::engine::builtins::Syntax::CombineToks(_))
                    | P::Prefix(Prefix::Immediate)
            ),
        };
        if main {
            if global || shape {
                let text = format!("You can't use a prefix with {}", name(self));
                self.diagnose(Severity::Warning, "misused-command", span, text);
            }
            let immediate = self.prefixes.immediate && p == Some(P::Write);
            self.prefixes = crate::analysis::machine::Prefixes { immediate, ..Default::default() };
        } else if p.is_some_and(|p| {
            matches!(p, P::Relax | P::Prefix(Prefix::Global | Prefix::Long | Prefix::Outer | Prefix::Protected))
                || crate::engine::builtins::assignment(p)
        }) {
            self.prefixes.immediate = false;
            // tex.web § 1213: these say how a macro is made, and nothing else is one.
            if shape
                && !matches!(
                    p,
                    Some(P::Relax | P::Prefix(_) | P::Def { .. } | P::Lua(crate::engine::builtins::LuaOp::Def))
                )
            {
                let text = format!("You can't use `\\long' or `\\outer' or `\\protected' with {}", name(self));
                self.diagnose(Severity::Warning, "misused-command", span, text);
            }
        }
    }

    pub(super) fn execute_command(&mut self, p: Primitive, by: Sym, span: Span) {
        use Primitive as P;
        match p {
            P::Prefix(k) => match k {
                Prefix::Global => self.prefixes.global = true,
                Prefix::Long => self.prefixes.long = true,
                Prefix::Outer => self.prefixes.outer = true,
                Prefix::Protected => self.prefixes.protected = true,
                Prefix::Immediate => self.prefixes.immediate = true,
            },

            P::Def { global, expand } => self.primitive_def(by, span, global, expand),
            P::Let { global, future } => self.primitive_let(by, span, global, future),

            P::ExpandAfter => {
                if let Some(held) = self.next_token() {
                    let target = self.peek();
                    self.held.push((held, target));
                    self.expand_once();
                    self.held.pop();
                    self.unread(held);
                }
            }
            // Only `\ifx` sees this meaning. No control sequence has it.
            P::DontExpand => {}
            P::SkipCrossing { nested, to_fi } => self.skip_crossing(nested, to_fi, by, span),
            P::NoExpand => {
                // tex.web § 367: the following token goes back behind a
                // `dont_expand` marker, making its next read act as `\relax`
                // (§ 358). Read with the scanner normal, so a file may end
                // before it (the `\everyeof{\noexpand}` idiom).
                let outer = std::mem::replace(&mut self.scanner, crate::analysis::machine::Scanner::Normal);
                let next = self.next_token();
                self.scanner = outer;
                match next {
                    Some(token) if token.cs().is_some() || self.active_cs(token).is_some() => {
                        self.unread_noexpanded(token)
                    }
                    Some(token) => self.unread(token),
                    None => {}
                }
            }
            P::Text(kind) => self.produce_text(kind, by, span),
            // e-TeX's `\unexpanded`/`\scantokens` and pdfTeX's `\expanded` read a
            // ⟨general text⟩. `scan_left_brace` expands until the `{` (tex.web § 403, § 473).
            P::Reinject => {
                let body = self.read_general_text();
                self.push_tokens(Rc::from(body));
            }
            // e-TeX manual, `\scantokens`: text is written to a pseudo file
            // (split at `\newlinechar`) and read back like a file, each line
            // ending in `\endlinechar`, `\everyeof` inserted at its end
            // (expl3's `\tl_set_rescan:Nnn` relies on that end marker).
            P::ScanTokens { text: pseudo_text } => {
                // Unknown text in it is read back as from a file the run wrote.
                let body = self.read_general_text();
                let body = self.as_written(&body);
                // etex.ch `pseudo_start`: printed to a string (tex.web § 59).
                let escape = self.escape_char();
                let text = crate::engine::tex::detokenize_in(
                    &body,
                    &self.out.interner,
                    escape,
                    &self.catcodes,
                    crate::engine::tex::Selector::NewString,
                );
                self.sync_end_line();
                let newline_sym = self.intern("newlinechar");
                let newline =
                    self.env.value(newline_sym).as_int().and_then(|c| u32::try_from(c).ok()).and_then(char::from_u32);
                // `\scantextokens` has no pseudo file, so its end is no end of file.
                // A definition or argument can go past it.
                if pseudo_text {
                    let lines: Vec<&str> = match newline {
                        Some(c) => text.split(c).collect(),
                        None => vec![text.as_str()],
                    };
                    let mut tokens = Vec::new();
                    let last = lines.len().saturating_sub(1);
                    for (i, line) in lines.into_iter().enumerate() {
                        if i == last {
                            let end_line = std::mem::replace(&mut self.end_line, crate::engine::tex::EndLineChar(-1));
                            tokens.extend(self.tokenize_line_at(line, span));
                            self.end_line = end_line;
                        } else {
                            tokens.extend(self.tokenize_line_at(line, span));
                        }
                    }
                    self.push_tokens(Rc::from(tokens));
                    return;
                }
                // Lines end at `\newlinechar`. The last one ends too, but
                // `pseudo_start` makes no line of nothing (etex.ch).
                let mut lines: String = match newline {
                    Some(c) if c != '\n' => text.replace(c, "\n"),
                    _ => text,
                };
                if !lines.is_empty() && !lines.ends_with('\n') {
                    lines.push('\n');
                }
                let eof: Rc<[Token]> = Rc::from(Vec::new());
                // An open input file until its `\everyeof` is read (etex.ch).
                if !self.input_level_free(span) {
                    return;
                }
                self.bump_expanding(self.pseudo_file, 1);
                let mouth = Box::new(crate::engine::tex::Mouth::new(&lines, span.file));
                self.push_pseudo(mouth, span, eof);
            }
            // pdfTeX's `\expanded` scans while expanding, like `\edef`, so
            // `\expanded{{#1\iffalse}}\fi …}` reaches past the `}` its test
            // skips (expl3's key paths).
            P::Expanded => {
                if self.scan_left_brace() {
                    let result = self.scan_expanded_body(false);
                    self.push_tokens(Rc::from(result));
                }
            }
            P::Use(arguments) => {
                let Some(read) = self.read_call_arguments(by, usize::from(arguments), span) else { return };
                let kept: Vec<Token> = read.into_iter().flatten().collect();
                self.push_tokens(Rc::from(kept));
            }
            P::Csname => self.build_csname(span),
            // LuaTeX manual, `\begincsname`: name built like `\csname`, but
            // an undefined one stays undefined, nothing left in the input.
            P::BeginCsname => {
                let Some(name) = self.scan_csname_text(span) else {
                    return self.unread_unknown(span);
                };
                let sym = self.intern(&name);
                self.last_named_cs = Some(sym);
                if self.env.is_defined(sym) {
                    self.unread(Token::new(Tok::Cs(sym), span));
                }
            }
            P::LastNamedCs => {
                let sym = match self.last_named_cs {
                    Some(sym) => sym,
                    None => {
                        let relax = self.intern(&format!("{}relax", crate::engine::tex::FROZEN));
                        self.env.set(relax, Binding::builtin(Meaning::Primitive(Primitive::Relax)), true);
                        relax
                    }
                };
                self.unread(Token::new(Tok::Cs(sym), span));
            }
            // tex.web § 1135: "Extra \endcsname", ignored.
            P::Endcsname => {
                self.diagnose(Severity::Warning, "extra-endcsname", span, "\\endcsname without \\csname".into())
            }

            P::If(crate::engine::builtins::Cond::Condition) => {}
            P::If(cond) => self.conditional(cond, by, span, false),
            P::Unless => {
                let Some(next) = self.next_token() else { return };
                match next.cs().or_else(|| self.active_cs(next)).map(|sym| (sym, self.env.meaning(sym))) {
                    Some((sym, meaning)) if matches!(meaning.prim(), Some(P::If(c)) if c != Cond::Case) => {
                        let Some(P::If(cond)) = meaning.prim() else { unreachable!("matched above") };
                        self.conditional(cond, sym, span, true);
                    }
                    // etex.ch: before anything else, `\ifcase` too, `\unless` is an
                    // error and does nothing: the token is read again. Before an unknown name it may still open
                    // one, so every arm is run.
                    Some((sym, Meaning::Unknown)) => {
                        let base = self.conds.len();
                        self.undecided(sym, span, base, None, None);
                    }
                    _ => {
                        let text = "You can't use `\\unless' before what is no conditional, or `\\ifcase'";
                        self.diagnose(Severity::Warning, "misused-command", next.span, text.into());
                        self.unread(next);
                    }
                }
            }
            P::Else | P::Or | P::Fi if self.testing.last() == Some(&self.conds.len()) => {
                self.insert_relax(by, span);
            }
            P::Else | P::Or => self.conditional_else(span, p == P::Or),
            P::Fi => self.conditional_fi(span),
            P::BeginGroup => self.open_group(GroupKind::SemiSimple, span),
            P::EndGroup => self.close_group(GroupKind::SemiSimple, Token::new(Tok::Cs(by), span)),
            // tex.web § 326: `\aftergroup` saves the token and the group
            // gives it back when it ends.
            P::Defer(Deferred::Group) => self.defer_after_group(),
            // tex.web § 1269: `\afterassignment` holds one token until the
            // next assignment is done.
            P::Defer(Deferred::Assignment) => {
                let Some(token) = self.next_token() else { return };
                self.after_assignment = Some(token);
            }

            P::Allocate(kind) => self.allocate(by, span, kind),
            P::RegisterDef(kind) => self.register_def(by, span, kind),
            P::FontDef => self.font_def(by, span),
            P::Write => self.write_stream(span),
            P::Expr(kind) => {
                let value = self.scan_expr(kind, span);
                let tokens =
                    match value {
                        Value::Num { quantity: crate::engine::value::Quantity::Int, num } => self.digits_in(num, span),
                        Value::Num { .. } => vec![self.unknown_text(
                            Unk::Class(TextClass::NUMBER.union(TextClass::LETTER), true, None, &[]),
                            span,
                        )],
                        Value::Unknown => vec![self.unknown_text(Unk::Any, span)],
                        value => self.text_tokens(&value.render(), span),
                    };
                self.unread_all(&tokens);
            }
            P::OpenIn => self.open_in(by, span),
            P::CloseIn => {
                let stream = self.scan_stream(by, Names::Stream, span);
                self.close_in(stream);
            }
            P::Read => self.read_line_into(by, span),
            // tex.web § 1079: `\box⟨n⟩` is `make_box`, appended to the current list.
            // Only `\setbox` assigns a box register.
            P::Register(RegKind::Box) => {
                let n = self.scan_named(Names::Register, span);
                let dims = self.box_dims(n);
                let state = self.fetch_box(n, true);
                self.append_box(state, dims);
            }
            P::Register(kind) => self.assign_numbered_register(kind, span),
            P::Arith(op) => self.arithmetic(op, span),
            P::IntegerParameter => {
                // A copy such as `\tex_endlinechar:D` sets the parameter itself.
                let by = self.env.identity(by);
                if !self.owner_is_here(by, span) {
                    return;
                }
                self.read_equals();
                let value = self.scan_number();
                let global = self.prefixes.global || crate::engine::builtins::always_global(self.name(by));
                let limit = crate::engine::builtins::limit(self.name(by), self.out.plugins.engine);
                let stored = match limit {
                    Some(limit) => self.limited(by, by, limit, value, span),
                    None => Some(value.map_or(Value::Unknown, Value::Int)),
                };
                if let Some(stored) = stored {
                    self.note_assignment(by, stored, global, span);
                }
                // `\endlinechar` is what the mouth appends to every line
                // (tex.web § 240). expl3 sets it to an ignorable space,
                // which ends a parameter text there.
                if self.name(by) == "endlinechar" {
                    match value.and_then(|value| i32::try_from(value).ok()) {
                        Some(value) => self.set_end_line(value),
                        // A value satex cannot follow leaves the mouth at the
                        // top of the lattice, never at the old character.
                        None => self.set_end_line(crate::engine::tex::EndLineChar::UNKNOWN.0),
                    }
                }
            }
            P::DimenParameter => {
                let by = self.env.identity(by);
                if !self.owner_is_here(by, span) {
                    return;
                }
                self.read_equals();
                let value = self.scan_dimen();
                let global = self.prefixes.global || crate::engine::builtins::always_global(self.name(by));
                self.env.set_value(by, value.map_or(Value::Unknown, Value::Dimen), global);
                // tex.web § 1243: the vertical list's own, for its next box.
                if self.name(by) == "prevdepth"
                    && let Some(n) = &mut *self.natural
                {
                    n.prev_depth = match value {
                        Some(d) if d <= crate::engine::builtins::IGNORE_DEPTH => None,
                        d => Some(d.map_or(crate::engine::mode::Dim::ANY, crate::engine::mode::Dim::exact)),
                    };
                }
            }
            P::CatcodeAssign => self.assign_catcode(span),
            P::CharCode(table) => self.assign_char_code(table, span),
            P::CaseShift(table) => self.case_shift(table),

            P::Load(kind) => self.load_command(span, kind),
            // Each path ends its own file (tex.web § 362).
            P::Endinput => self.end_input(span),

            // The engine's `\end` (tex.web § 1054). latex.ltx keeps it as `\@@end`
            // and defines its own `\end{…}`.
            // § 1094: in horizontal mode it heads for vertical mode first.
            // § 1054: `its_all_over` is `privileged`, so a list of its own
            // reports the illegal case and goes on.
            P::End => {
                let token = Token::new(Tok::Cs(by), span);
                let horizontal = self.mode.within(crate::engine::mode::Modes::ANY_HORIZONTAL);
                if horizontal && !self.mode.is_empty() && self.vertical_material(token) {
                    return;
                }
                match self.mode.within(crate::engine::mode::Modes::INTERNAL_VERTICAL) && !self.mode.is_empty() {
                    true => self.certain_error("You can't use `\\end' in internal vertical mode", true, span),
                    false => self.end_job(),
                }
            }

            P::Message { .. } => self.message(by, span),
            P::Lua(op) => crate::plugins::lua::primitive(self, op, by, span),
            P::LuaCall { id, .. } => crate::plugins::lua::call(self, Some(id.into()), false, by, span),
            P::Docstrip(op) => crate::project::literate::docstrip(self, op, span),
            P::Accent => {
                if !self.horizontal_material(Token::new(Tok::Cs(by), span)) {
                    let code = crate::analysis::observe::accent(self, span);
                    self.make_accent(code);
                }
            }
            P::Mode(cmd) => self.mode_command(cmd, by, span),
            P::IgnoreSpaces => {
                self.peek_ends_calls();
                self.ignore_spaces();
            }
            // The value a penalty, kern or glue item scans (tex.web § 1057,
            // § 1060, § 1103); `\mkern` and `\mskip` in math units.
            P::Typeset(crate::engine::builtins::Typeset::Number) => {
                let penalty = self.scan_number();
                if self.mode == crate::engine::mode::Modes::HORIZONTAL && penalty.is_some_and(|p| p <= -10000) {
                    crate::analysis::observe::align(self, crate::analysis::facts::Align::Break);
                }
                // The item before it, where the list's tail is followed.
                let before =
                    self.natural.map_or([crate::engine::mode::Last::UNKNOWN; crate::engine::mode::TAIL], |n| n.tail);
                self.append_item(crate::engine::mode::Item::Penalty(penalty));
                // tex.web §§ 1005, 1012: a forced break on the main vertical
                // list ejects the page, which is then empty.
                // § 1103: a penalty on the main vertical list builds the page.
                if self.mode == crate::engine::mode::Modes::VERTICAL {
                    self.take_contributions();
                    match penalty.filter(|p| *p <= -10000) {
                        Some(p) => self.fire_up(p, before, span),
                        None => self.build_page(span),
                    }
                }
            }
            P::Typeset(crate::engine::builtins::Typeset::Dimen) => {
                if self.name(self.env.identity(by)) == "mkern" {
                    let kern = self.scan_mu_dimen();
                    match kern.filter(|_| self.math_followed()) {
                        Some(k) => {
                            let width = self.mu_width(k, self.math_style());
                            self.append_item(crate::engine::mode::Item::Kern(width));
                            // tex.web § 424: `\lastkern` reads a math kern
                            // in mu, before § 717 converts it.
                            self.set_tail(crate::engine::mode::Last::Kern(k));
                        }
                        None => self.append_item(crate::engine::mode::Item::Unknown),
                    }
                } else {
                    let kern = self.scan_dimen();
                    self.append_item(crate::engine::mode::Item::Kern(kern));
                }
            }
            // tex.web §§ 1060, 732: `\mskip`'s glue is in math units, its
            // width known in followed inline math (text style).
            P::Typeset(crate::engine::builtins::Typeset::Glue) => {
                let glue = self.scan_glue(true);
                match glue.filter(|_| self.math_followed()) {
                    Some(g) => {
                        let width = self.mu_width(g.width, self.math_style());
                        // Glue that neither stretches nor shrinks keeps its
                        // formula one rigid box to the line breaker.
                        let rigid = g.stretch.amount == 0 && g.shrink.amount == 0;
                        let spec = width.filter(|_| rigid).map(|width| value::Glue { width, ..Default::default() });
                        self.append_item(crate::engine::mode::Item::glue(width, spec));
                        // tex.web § 424: `\lastskip` reads it as muglue.
                        if let Some(crate::engine::mode::Last::Glue(w, ..)) = self.natural.map(|n| n.tail[0]) {
                            self.set_tail(crate::engine::mode::Last::Glue(w, Some(value::GlueHull::exact(&g)), true));
                        }
                    }
                    None => self.append_item(crate::engine::mode::Item::Unknown),
                }
            }
            P::Pdf(op) => crate::analysis::observe::pdf(self, op, by, span),
            P::Relax | P::Typeset(_) => {}
            // An engine primitive satex doesn't interpret. Does nothing, but
            // records the gap so unmodeled effects are on record.
            // LuaTeX's `\aligntab` is an `&` (§ 785).
            P::AlignTab => {
                if !self.template_cell_end(Token::new(Tok::Cs(by), span), false) {
                    self.end_word();
                    self.align_cell(true);
                    self.template_next_cell(false, span);
                }
            }
            // LuaTeX's `\alignmark` is a `#`, which no mode takes (§ 1045).
            P::AlignMark => {
                let text = "You can't use `macro parameter character #' here".into();
                self.diagnose(Severity::Warning, "macro-parameter-character", span, text);
            }
            P::GlueParameter { .. }
            | P::TokensParameter
            | P::LastItem(_)
            | P::Special(_)
            | P::FontParam(_)
            | P::FontIdent(_)
            | P::Command(_)
            | P::Convert(_) => self.execute_extra(p, by, span),
        }
    }

    /// Whether a definition's scan reads `sym` as `#`: LuaTeX does so for
    /// a token meaning `\alignmark`, `\let` alias and all.
    pub fn means_align_mark(&self, sym: Sym) -> bool {
        self.out.plugins.engine.has_luatex()
            && matches!(self.env.meaning(sym), Meaning::Primitive(Primitive::AlignMark))
    }

    /// tex.web § 479: a `#` in a definition's body must be followed by `#` or by the number of
    /// one of its parameters; else TeX says so and keeps the `#` as a character.
    pub(super) fn check_parameters(&mut self, name: Sym, body: &[Token], arity: u8) {
        let param = |m: &Self, t: &Token| t.is_cat(Catcode::Param) || t.cs().is_some_and(|s| m.means_align_mark(s));
        let mut i = 0;
        while i < body.len() {
            if param(self, &body[i]) {
                let ok = body
                    .get(i + 1)
                    .is_some_and(|next| param(self, next) || crate::engine::tex::param_ref(next, arity).is_some());
                if !ok {
                    let text = format!("Illegal parameter number in definition of \\{}", self.name(name));
                    self.diagnose(Severity::Warning, "illegal-parameter-number", body[i].span, text);
                } else {
                    i += 1;
                }
            }
            i += 1;
        }
    }

    pub fn make_macro(&self, parameter_text: ParameterText, body: Vec<Token>) -> Meaning {
        let mut replacement =
            crate::engine::tex::parameterize(body, parameter_text.arity, |sym| self.means_align_mark(sym));
        // `\def\a#1#{…}`: the `{` that ended the parameter text belongs to the
        // replacement text as well (tex.web § 476).
        if parameter_text.brace_end {
            let span = replacement.last().map(|t| t.span).unwrap_or_default();
            replacement.push(Token::new(Tok::Chr('{', Catcode::Begin), span));
        }
        Meaning::Macro(Rc::new(MacroDef {
            parameter_text,
            arg_spec: None,
            replacement_text: replacement.into(),
            long: self.prefixes.long,
            outer: self.prefixes.outer,
            protected: self.prefixes.protected,
        }))
    }

    /// Where a definition is placed: at the name's own place when a macro
    /// does the defining for a name it was handed (expl3's `\cs_new:Npn`
    /// reaches `\tex_gdef:D` in `expl3-code.tex`, `\DeclareRobustCommand`
    /// the `\edef#1` of `\declare@robustcommand@auxiii` in the same file),
    /// else at the defining command, whose name follows it on its line.
    /// Moved within its file, the fact stays keyed on the command
    /// ([`Machine::def_command`]): xcolor's `\aftergroupdef` is one site
    /// for every name its callers hand it.
    pub(crate) fn definition_site(&mut self, span: Span) -> Span {
        self.skip_spaces();
        let at = |s: Span| (s.file, s.line);
        let place = match self.peek() {
            Some(token) if token.span.line > 0 && (at(token.span) != at(span) || token.span.col < span.col) => {
                token.span
            }
            _ => span,
        };
        self.def_command = (place != span && place.file == span.file).then_some((place, span));
        place
    }

    pub(super) fn primitive_def(&mut self, by: Sym, span: Span, global: bool, expand: bool) {
        let span = self.definition_site(span);
        // A prefix belongs to the command that follows it, so it is spent even
        // when that command finds nothing to define (tex.web § 1211).
        let Some(name) = self.read_r_token() else {
            self.prefixes = Default::default();
            return;
        };
        // The parameter text ends at the `{` opening the replacement text.
        // No `{` means the catcodes are not what the file assumed. Reading on
        // would consume the rest of it.
        let mut pattern = Vec::new();
        // tex.web § 473: `scanner_status` is `defining` from here on.
        let outer = std::mem::replace(&mut self.scanner, crate::analysis::machine::Scanner::Defining);
        loop {
            if pattern.len() >= self.cfg.limits.expansion_tokens {
                self.unread_all(&pattern);
                self.diagnose(
                    Severity::Unsupported,
                    "unterminated-definition",
                    span,
                    format!("\\{} has no replacement text", self.name(name)),
                );
                self.prefixes = Default::default();
                self.scanner = outer;
                return;
            }
            match self.next_token() {
                None => {
                    self.unread_all(&pattern);
                    self.prefixes = Default::default();
                    self.scanner = outer;
                    return;
                }
                // tex.web § 475: "Missing { inserted", and the body is empty.
                Some(t) if t.is_cat(Catcode::End) => {
                    self.diagnose(
                        Severity::Warning,
                        "missing-left-brace",
                        t.span,
                        "Missing { inserted before }".into(),
                    );
                    self.unread(t);
                    break;
                }
                Some(t) if t.is_cat(Catcode::Begin) => break,
                Some(t) => pattern.push(t),
            }
        }
        let (parameter_text, misnumbered) = ParameterText::parse(&pattern, |sym| self.means_align_mark(sym));
        if let Some(at) = misnumbered {
            let text = if parameter_text.arity < 9 {
                "Parameters must be numbered consecutively"
            } else {
                "You already have nine parameters"
            };
            self.diagnose(Severity::Warning, "misnumbered-parameter", at, text.into());
        }
        // tex.web § 477: an `\edef` body is scanned while expanded, ending at
        // the `}` balancing what expansion leaves. A conditional satex can't
        // decide takes its true arm, as in any expanded text.
        // The name's own text met in its `\edef` body is copied through.
        let target = std::mem::replace(&mut self.copy_target, expand.then_some((name, self.edef_depth + 1)));
        let (mark, hole_mark) = (self.copies.len(), self.holes.len());
        let id = self.scan_begin();
        let mut bodies = match expand {
            true => vec![self.scan_expanded_body(true)],
            false => {
                let moving = self.moving.replace(0);
                let body = self.read_group_body();
                self.moving = moving;
                vec![body]
            }
        };
        if self.scan_end(id) {
            let unknown = self.unknown_text(Unk::Any, self.position_span());
            bodies.iter_mut().for_each(|b| b.push(unknown));
        }
        self.copy_target = target;
        let copies = self.copies.split_off(mark.min(self.copies.len()));
        let holes = self.holes.split_off(hole_mark.min(self.holes.len()));
        self.scanner = outer;
        if global && self.global_defs() >= 0 {
            self.prefixes.global = true;
        }
        let global = self.prefixes.global;
        for body in bodies.into_iter().rev() {
            self.check_parameters(name, &body, parameter_text.arity);
            let meaning = self.make_macro(parameter_text.clone(), body);
            let splice = self.resolve_copies(name, &meaning, &copies, global);
            self.prefixes.global = global;
            self.define(name, meaning, by, DefMode::Declare, span);
            if let Some((at, len)) = splice {
                self.note_copied(name, at, len);
            }
            let mut holes = holes.clone();
            holes.extend(self.ambient_holes(name));
            holes.sort_by_key(|h| h.at);
            self.keep_holes(name, &holes, splice.is_none());
        }
    }

    pub(crate) fn primitive_let(&mut self, by: Sym, span: Span, global: bool, future: bool) {
        let span = self.definition_site(span);
        let Some(name) = self.read_r_token() else {
            self.prefixes = Default::default();
            return;
        };
        // Where the held token came from: a macro's body, while the one looked at is the file's.
        let mut held_from = None;
        let (source, held) = if future {
            // tex.web § 1221: `\futurelet` reads with plain `get_token`, no
            // `scan_optional_equals`. An `=` after the name is the first lookahead.
            let a = self.next_token();
            held_from = self.last_file;
            let b = self.next_token();
            // A rest of unknown text, perhaps none: a path where it is empty
            // and one where it is not, both re-reading `\futurelet`.
            if let (Some(held), Some(more)) = (a, b)
                && let Some((class, false)) = self.typed_text_of(more)
                && self.split_rest(more, class)
            {
                self.unread_all(&[Token::new(Tok::Cs(by), span), Token::new(Tok::Cs(name), span), held]);
                return;
            }
            // Bounded typed digits that may begin with `-` part here: a path
            // for `-` and their magnitude, one for digits alone. Those stay
            // whole: their meaning is a digit, and the read after it splits
            // them by length. No more paths: it stands for a digit or `-`.
            if let (Some(held), Some(more)) = (a, b)
                && let Some(num) = more.cs().and_then(|sym| self.typed_digits_of(sym))
                && num.lo < 0
                && !crate::engine::scan::unbounded_digits(num)
                && self.part_sign(more, num)
            {
                self.unread_all(&[Token::new(Tok::Cs(by), span), Token::new(Tok::Cs(name), span), held]);
                return;
            }
            let b = b.map(|t| match t.cs().and_then(|sym| self.typed_digits_of(sym)) {
                Some(num) if !crate::engine::scan::unbounded_digits(num) => t,
                _ => self.one_token(t, false).unwrap_or(t),
            });
            (b, a)
        } else {
            // tex.web § 1221: optional spaces, optional `=`, then at most one
            // space. `\let\@sptoken= ` makes a space the meaning. Only an
            // `=` of category 12 (`other_token+"="`): an active `=` is the source.
            self.skip_spaces();
            let mut token = self.next_token();
            if token.is_some_and(|t| t.tok == Tok::Chr('=', Catcode::Other)) {
                token = self.next_token();
                if token.is_some_and(|t| t.is_space()) {
                    token = self.next_token();
                }
            }
            (token, None)
        };
        let Some(source) = source else { return };
        // One of several texts: `\let` copies its first token, on a path per text.
        if self.split_one_of(source) {
            let again: Vec<Token> = [Some(Token::new(Tok::Cs(by), span)), Some(Token::new(Tok::Cs(name), span)), held]
                .into_iter()
                .flatten()
                .collect();
            self.unread_all(&again);
            return;
        }
        // Past the split, one of its texts' first tokens: one of their meanings.
        let firsts = self.one_of_members(source).map(|texts| self.first_meanings(&texts));
        // A text of ambient characters is copied whole: the copy holds them as holes too.
        let meaning = match source.cs().filter(|&s| self.env.tagged(s)) {
            _ if firsts.is_some() => Meaning::Unknown,
            Some(src) => self.env.meaning_to_move(src),
            None => self.token_meaning(source),
        };
        if future {
            self.unread(source);
            if let Some(h) = held {
                self.last_file = held_from;
                self.unread(h);
            }
        }
        if global && self.global_defs() >= 0 {
            self.prefixes.global = true;
        }
        // A `\chardef` constant's number is its value, copied with the
        // meaning (tex.web § 1221 copies the whole `eqtb` entry).
        let constant = match (source.tok, &meaning) {
            (Tok::Cs(src), Meaning::Register(RegKind::Char | RegKind::MathChar | RegKind::UMathChar, _)) => {
                Some(self.env.value(src))
            }
            _ => None,
        };
        let global = self.prefixes.global;
        // tex.web § 1221 copies the primitive's `chr` code too. satex
        // remembers which primitive it is, since it models some alike.
        let original = match source.tok {
            Tok::Cs(src) => Some(src),
            Tok::Chr(c, Catcode::Active) => Some(self.active_sym(c)),
            _ => None,
        };
        let copied = match (original, &meaning) {
            (Some(src), Meaning::Primitive(_)) => Some(self.env.identity(src)).filter(|&id| id != name),
            _ => None,
        };
        if let Some(watch) = &mut self.probe {
            watch.peek(name, source);
        }
        // `\let` copies the whole meaning. A name a join left one of several
        // meanings stays one of them.
        let may = match source.tok {
            Tok::Cs(_) if let Some(firsts) = firsts => firsts,
            _ => self.let_may(source),
        };
        let node = self.define(name, meaning, by, DefMode::Declare, span);
        let holes = self.ambient_holes(name);
        self.keep_holes(name, &holes, true);
        if let Some(may) = may.filter(|_| !self.unknown_text_name(name))
            && let Some(mut binding) = self.env.slot(name).cloned()
        {
            binding.may = Some(may);
            let global = binding.global;
            self.env.set(name, binding, global);
        }
        match copied {
            Some(id) => self.env.aliases.insert(name, id),
            None => self.env.aliases.remove(&name),
        };
        if let Some(value) = constant {
            self.env.set_value(name, value, global);
        }
        if let Tok::Cs(src) = source.tok
            && let Some(reference) = self.reference(src, source.span)
        {
            self.out.graph.edge(node, reference, EdgeKind::DEFINED_BY);
        }
    }

    /// What `\let` copies of `t` (tex.web § 1221): an active character is an
    /// `eqtb` entry like a control sequence, so its current meaning.
    pub(super) fn token_meaning(&mut self, t: Token) -> Meaning {
        match t.tok {
            Tok::Cs(src) => self.env.meaning(src),
            Tok::Chr(c, Catcode::Active) => {
                let src = self.active_sym(c);
                self.env.meaning(src)
            }
            Tok::Chr(c, cat) => Meaning::Char(c, cat),
            Tok::Param(_) => Meaning::Unknown,
        }
    }

    /// The meanings a join, or a typed name, left the name `t`.
    pub(super) fn let_may(&self, t: Token) -> Option<Rc<[Meaning]>> {
        let src = t.cs()?;
        self.env.slot(src).and_then(|b| b.may.clone()).or_else(|| self.typed_meanings(src))
    }

    /// The meanings one token taken from one of `texts` may have: those of
    /// their first tokens. `None` where one is not known (an empty text,
    /// an unknown meaning).
    pub(super) fn first_meanings(&mut self, texts: &[Rc<[Token]>]) -> Option<Rc<[Meaning]>> {
        let mut out: Vec<Meaning> = Vec::new();
        for text in texts {
            let first = *text.first()?;
            let meanings = match self.one_of_nested(first) {
                crate::analysis::machine::explore::Nested::Open(nested) => self.first_meanings(&nested.texts)?.to_vec(),
                // A text that begins with its own token: the firsts of its other texts.
                crate::analysis::machine::explore::Nested::Again => continue,
                crate::analysis::machine::explore::Nested::Deep => return None,
                crate::analysis::machine::explore::Nested::No => match self.let_may(first) {
                    Some(may) => may.to_vec(),
                    None if first.cs().is_some_and(|s| self.is_unknown_marker(s)) => return None,
                    None => vec![self.token_meaning(first)],
                },
            };
            for m in meanings {
                if m == Meaning::Unknown {
                    return None;
                }
                if !out.contains(&m) {
                    out.push(m);
                }
            }
        }
        Some(out.into())
    }
}
