//! Executing commands, prefixes and definitions.

use super::*;

impl Machine<'_> {
    pub fn execute(&mut self, p: Primitive, by: Sym, span: Span) {
        use crate::engine::builtins::{ModeCmd, Typeset};
        // Their work is all on the list, so a kept effect would redo it.
        match p {
            Primitive::Mode(ModeCmd::Par) | Primitive::Typeset(Typeset::Plain) => self.list_op(Some((p, by, span))),
            _ => self.obey(p, by, span),
        }
    }

    pub(crate) fn obey(&mut self, p: Primitive, by: Sym, span: Span) {
        self.drop_prefixes(Some((p, by)), span);
        let unlist = matches!(p, Primitive::Typeset(crate::engine::builtins::Typeset::Plain));
        let taken = unlist && self.page_took_all();
        // § 1105: `\unskip` takes waiting glue back before the page builder sees it (§ 1004).
        if unlist && self.mode == crate::engine::mode::Modes::VERTICAL && self.name(self.env.identity(by)) == "unskip" {
            self.uncount_shrink("page.shrink", *self.main_tail);
        }
        self.forget_main_tail(p);
        self.align_peek(p, by);
        if let Some(legal) = crate::engine::builtins::legal_modes(p)
            && self.illegal_case(Token::new(Tok::Cs(by), span), by, legal)
        {
            return;
        }
        if self.refused_in_dvi(p, by, span) {
            self.prefixes = Default::default();
            return;
        }
        if matches!(
            p,
            // `\unskip`, `\unkern`, `\unpenalty` only remove an item.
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
                // Lua run at once tells itself what it adds.
                | Primitive::Lua(crate::engine::builtins::LuaOp::Late | crate::engine::builtins::LuaOp::LateCall)
                | Primitive::Write
        ) && !self.immediate_whatsit(p)
            && !crate::engine::builtins::assignment(p)
            || matches!(p, Primitive::Mode(cmd) if cmd != crate::engine::builtins::ModeCmd::Par)
        {
            use crate::engine::builtins::PdfOp;
            *self.material |= match p {
                // Objects and settings add no node (pdfTeX manual).
                Primitive::Pdf(PdfOp::Object | PdfOp::Variable) => 0,
                Primitive::Command(
                    crate::engine::builtins::Syntax::PdfXForm | crate::engine::builtins::Syntax::PdfXImage,
                ) => 0,
                // Between two rows its list tells what it brings (§ 785).
                Primitive::Mode(crate::engine::builtins::ModeCmd::NoAlign) if self.between_rows() => 0,
                // Glue, kerns and penalties are no box (§ 1000). Whatsits are not counted either.
                Primitive::Typeset(_)
                | Primitive::Write
                | Primitive::Pdf(PdfOp::Literal | PdfOp::Special)
                | Primitive::Mode(
                    crate::engine::builtins::ModeCmd::Vertical(
                        crate::engine::builtins::Material::Unpackage { .. }
                        | crate::engine::builtins::Material::Glue
                        | crate::engine::builtins::Material::Fil(_),
                    )
                    | crate::engine::builtins::ModeCmd::Horizontal(crate::engine::builtins::Material::Unpackage {
                        ..
                    }),
                ) => crate::engine::mode::MATERIAL,
                // tex.web §§ 1075, 1100: `\shipout` adds nothing, and an insertion is no box (§ 1000).
                Primitive::Mode(crate::engine::builtins::ModeCmd::ShipOut) => 0,
                // What a `\noalign` holds counts itself (§ 785).
                Primitive::Mode(
                    crate::engine::builtins::ModeCmd::Insert { .. } | crate::engine::builtins::ModeCmd::NoAlign,
                ) => crate::engine::mode::MATERIAL,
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
            // § 1105: `\unskip` is an error only past glue, which is not followed.
            if removed != crate::engine::mode::Removed::Glue && taken {
                return self.you_cant(by, span);
            }
            self.remove_item(removed);
        }
        self.scoped(p, span, |m| m.execute_command(p, by, span));
        if p == Primitive::IntegerParameter && self.env.identity(by) == self.intern("spacefactor") {
            let sf = self.env.value(self.env.identity(by)).as_int();
            if let Some(n) = &mut *self.natural {
                n.space_factor = sf;
            }
        }
        if p == Primitive::IntegerParameter
            && self.out.plugins.engine.has_xetex()
            && self.env.identity(by) == self.intern("XeTeXinputnormalization")
            && let Some(how) = self.normalization()
        {
            self.read_foreign(how, true, by, span);
        }
        // tex.web § 679: `\prevdepth` decides interline glue, so an empty list may take some.
        // tex.web § 1086: `\boxmaxdepth` is read before the group ends.
        if p == Primitive::DimenParameter {
            let which = self.env.identity(by);
            let (prevdepth, boxmaxdepth) = (self.intern("prevdepth"), self.intern("boxmaxdepth"));
            if (which == prevdepth || which == boxmaxdepth)
                && let Some(n) = &mut *self.natural
            {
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
                if key == "page.set.pagegoal" {
                    self.set_engine("page.lowered", Value::Dimen(0), true);
                }
            }
        }
        // tex.web § 1269: the `\afterassignment` token returns after the assignment.
        // LuaTeX's `\toksapp` and `\boxdir` end without it.
        let waits = matches!(
            p,
            Primitive::Command(crate::engine::builtins::Syntax::CombineToks(_))
                | Primitive::Special(crate::engine::builtins::Special::BoxDirection { .. })
        );
        if crate::engine::builtins::assignment(p)
            && !waits
            && let Some(token) = self.after_assignment.take()
        {
            self.unread(token);
        }
    }

    /// tex.web § 1214: `\globaldefs` decides an assignment's scope. An
    /// unknown one leaves it open: the value is the assigned one, and the open groups may keep it or not.
    pub(crate) fn scoped(&mut self, p: Primitive, span: Span, run: impl FnOnce(&mut Self)) {
        let scope = crate::engine::builtins::assignment(p) && self.apply_global_defs();
        let mark = self.env.assignments;
        run(self);
        // tex.web § 1211: prefixes apply to this command alone, read or not.
        if !matches!(p, Primitive::Relax | Primitive::Prefix(_)) && !crate::engine::builtins::expandable(p) {
            self.prefixes = Default::default();
        }
        if scope {
            self.diagnose(
                Severity::Imprecision,
                "unknown-globaldefs",
                span,
                "\\globaldefs holds a number satex does not know, so the assignment is local or global".into(),
            );
            self.env.maybe_global(mark);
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
            // tex.web § 1213: these make a macro, and nothing else is one.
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
                // tex.web § 367: the next token goes back behind a `dont_expand`
                // marker, which reads as `\relax` (§ 358). The scanner is normal
                // here, so a file may end before it (the `\everyeof{\noexpand}` idiom).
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
            // A ⟨general text⟩: `scan_left_brace` expands until the `{` (tex.web § 403, § 473).
            P::Reinject => {
                let body = self.read_general_text();
                self.push_tokens(Rc::from(body));
            }
            // e-TeX `\scantokens`: a pseudo file split at `\newlinechar`, each line
            // ending in `\endlinechar`. `\everyeof` ends it (expl3's `\tl_set_rescan:Nnn` relies on that).
            P::ScanTokens { text: pseudo_text } => {
                // Unknown text in it is read back as from a file the run wrote.
                let body = self.read_general_text();
                let body = self.printable(body, span);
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
                // XeTeX looks for it among UTF-16 units, so one past U+FFFF parts nothing.
                let units = self.out.plugins.engine.has_xetex();
                let newline = self.newline_char().filter(|c| !units || c.len_utf16() == 1);
                // `\scantextokens` has no pseudo file: its end is no end of file, so a
                // definition or argument may go past it.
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
                // The last line ends too, but `pseudo_start` makes no empty line (etex.ch).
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
            // pdfTeX's `\expanded` scans while expanding, so `\expanded{{#1\iffalse}}\fi …}`
            // passes the `}` a test skips (expl3's key paths).
            P::Expanded => {
                if self.open_text() {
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
            // LuaTeX `\begincsname`: like `\csname`, but an undefined name stays undefined and leaves nothing in the input.
            P::BeginCsname => {
                let Some(name) = self.scan_csname_text(span) else {
                    return self.unread_unknown(span);
                };
                let sym = self.intern(&name);
                self.note_named(sym);
                if self.env.is_defined(sym) {
                    self.unread(Token::new(Tok::Cs(sym), span));
                }
            }
            P::LastNamedCs => {
                // Before the first name it leaves nothing.
                if let Some(sym) = self.last_named_cs {
                    self.unread(Token::new(Tok::Cs(sym), span));
                }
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
                        // LuaTeX's `\ifcondition`, nothing alone, is a false test here (probed).
                        let cond = if cond == Cond::Condition { Cond::False } else { cond };
                        self.conditional(cond, sym, span, true);
                    }
                    // etex.ch: `\unless` before `\ifcase` or a non-conditional is an error, and the
                    // token is read again. Before an unknown name it may open a conditional, so every arm runs.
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
            // tex.web § 326: `\aftergroup`'s token is given back when the group ends.
            P::Defer(Deferred::Group) => self.defer_after_group(),
            // tex.web § 1269: holds one token until the next assignment.
            P::Defer(Deferred::Assignment) => {
                let Some(token) = self.next_token() else { return };
                self.after_assignment = Some(token);
            }

            P::Allocate(kind) => self.allocate(by, span, kind),
            P::RegisterDef(kind) => self.register_def(by, span, kind),
            P::FontDef => self.font_def(by, span),
            P::Write => self.write_stream(span),
            P::OpenIn => self.open_in(by, span),
            P::CloseIn => {
                let stream = self.scan_stream(by, Names::Stream, span);
                self.close_in(stream);
            }
            P::Read => self.read_line_into(by, span),
            // tex.web § 1079: `\box⟨n⟩` is `make_box`, appended to the list. Only `\setbox` assigns.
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
                // LuaTeX puts a node with them where a paragraph may be: no kern or ligature goes past it.
                if matches!(self.name(by), "localbrokenpenalty" | "localinterlinepenalty")
                    && self.mode.within(crate::engine::mode::Modes::ANY_HORIZONTAL)
                {
                    self.append_item(crate::engine::mode::Item::Node(crate::engine::mode::LOCAL_PAR));
                }
                // The mouth appends `\endlinechar` to every line (tex.web § 240). expl3 sets an
                // ignorable space, which ends a parameter text.
                if self.name(by) == "endlinechar" {
                    match value.and_then(|value| i32::try_from(value).ok()) {
                        Some(value) => self.set_end_line(value),
                        // Unknown value: the mouth goes to the lattice top, not the old character.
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
                        Some(crate::engine::builtins::IGNORE_DEPTH) => None,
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

            // tex.web § 1054: latex.ltx keeps the engine's `\end` as `\@@end`.
            // § 1094: horizontal mode goes to vertical mode first.
            // § 1054: `its_all_over` is privileged, so an own list reports the illegal case and goes on.
            P::End => {
                let token = Token::new(Tok::Cs(by), span);
                let horizontal = self.mode.within(crate::engine::mode::Modes::ANY_HORIZONTAL);
                if horizontal && !self.mode.is_empty() && self.vertical_material(token) {
                    return;
                }
                match self.mode.within(crate::engine::mode::Modes::INTERNAL_VERTICAL) && !self.mode.is_empty() {
                    true => self.you_cant(by, span),
                    false if self.page_flushed(token) => {}
                    false => self.end_job(),
                }
            }

            P::Message { .. } => self.message(by, span),
            P::Lua(op) => crate::plugins::lua::primitive(self, op, by, span),
            P::LuaCall { id, .. } => _ = crate::plugins::lua::call(self, Some(id.into()), false, by, span),
            P::Accent => {
                if !self.mode.is_empty() && self.mode.within(crate::engine::mode::Modes::ANY_MATH) {
                    // tex.web § 1165: read as `\mathaccent`.
                    self.mode_error(span, "Please use \\mathaccent for accents in math mode".into());
                    self.accent_or_radical(true, span);
                } else if !self.horizontal_material(Token::new(Tok::Cs(by), span)) {
                    let code = crate::analysis::observe::accent(self, span);
                    self.make_accent(code);
                }
            }
            P::Mode(cmd) => self.mode_command(cmd, by, span),
            P::IgnoreSpaces => {
                self.peek_ends_calls();
                self.ignore_spaces();
            }
            // Scans a penalty, kern or glue item (tex.web § 1057, § 1060, § 1103); `\mkern` and `\mskip` in math units.
            P::Typeset(crate::engine::builtins::Typeset::Number) => self.append_penalty(span),
            P::Typeset(crate::engine::builtins::Typeset::Dimen) => {
                if self.name(self.env.identity(by)) == "mkern" {
                    let kern = self.scan_mu_dimen();
                    match kern.filter(|_| self.math_followed()) {
                        Some(k) => {
                            let width = self.mu_width(k, self.math_style());
                            self.append_item(crate::engine::mode::Item::Kern(width));
                            // tex.web § 424: `\lastkern` reads a math kern in mu, before § 717 converts it.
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
                        // Glue that neither stretches nor shrinks is one rigid box to the line breaker.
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
            // The first two are illegal in every mode ([`crate::engine::builtins::legal_modes`]).
            P::LastItem(_) | P::Expr(_) | P::Relax | P::Typeset(_) => {}
            // LuaTeX's `\aligntab` is an `&` (§ 785).
            P::AlignTab => {
                if !self.template_cell_end(Token::new(Tok::Cs(by), span), false) {
                    self.end_word();
                    self.next_entry(span);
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
            | P::Special(_)
            | P::FontParam(_)
            | P::FontIdent(_)
            | P::Command(_)
            | P::Convert(_) => self.execute_extra(p, by, span),
        }
    }

    /// Whether a definition's scan reads `sym` as `#` (tex.web §§ 474, 476: it tests the command code, not
    /// the token): a name `\let` to a parameter character (miniltx's `\@hash@`), and in LuaTeX `\alignmark`.
    pub fn means_param(&self, sym: Sym) -> bool {
        self.env.is_param_char(sym)
            || (self.out.plugins.engine.has_luatex()
                && matches!(self.env.meaning(sym), Meaning::Primitive(Primitive::AlignMark)))
    }

    /// tex.web § 479: a `#` in a body must be followed by `#` or a parameter number.
    /// Otherwise TeX says so and keeps the `#` as a character.
    pub(super) fn check_parameters(&mut self, name: Sym, body: &[Token], arity: u8) {
        // A name that is a parameter character on some paths only: a path each.
        let param = |m: &mut Self, t: &Token| {
            t.is_cat(Catcode::Param)
                || t.cs().is_some_and(|s| {
                    m.means_param(s) && !(m.part_kind(s, t.span, crate::engine::env::param_char) && !m.means_param(s))
                })
        };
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
        self.macro_after(None, parameter_text, body)
    }

    /// [`Machine::make_macro`] for a new text of `name` ([`Body::after`]).
    fn macro_after(&self, name: Option<Sym>, parameter_text: ParameterText, body: Vec<Token>) -> Meaning {
        let mut replacement = crate::engine::tex::parameterize(body, parameter_text.arity, |sym| self.means_param(sym));
        // `\def\a#1#{…}`: the `{` that ended the parameter text belongs to the
        // replacement text as well (tex.web § 476).
        if parameter_text.brace_end {
            let span = replacement.last().map(|t| t.span).unwrap_or_default();
            replacement.push(Token::new(Tok::Chr('{', Catcode::Begin), span));
        }
        let former = name.and_then(|name| self.env.peek(name.0)).and_then(|b| b.meaning.as_macro());
        Meaning::Macro(Rc::new(MacroDef {
            parameter_text,
            arg_spec: None,
            replacement_text: Body::after(former.map(|m| &m.replacement_text), replacement),
            long: self.prefixes.long,
            outer: self.prefixes.outer,
            protected: self.prefixes.protected,
        }))
    }

    /// Where a definition is placed: at the name's own place when a macro does the
    /// defining for a name it was handed (expl3's `\cs_new:Npn`, `\DeclareRobustCommand`),
    /// else at the defining command, whose name follows it on its line. Moved within its file, the fact
    /// stays keyed on that command
    /// ([`Machine::def_command`]): xcolor's `\aftergroupdef` is one site for all its names.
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
        // A prefix belongs to the command after it, so it is spent even when nothing is defined (tex.web § 1211).
        let Some(name) = self.read_r_token() else {
            self.prefixes = Default::default();
            return;
        };
        // The parameter text ends at the `{`. Without one, the catcodes are not what the
        // file assumed, and reading on would eat the rest of it.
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
        let (parameter_text, misnumbered) = loop {
            let apart = std::cell::Cell::new(None);
            let parsed = ParameterText::parse(&pattern, |sym| {
                let param = self.means_param(sym);
                if param && self.env.apart(sym, crate::engine::env::param_char) {
                    apart.set(Some(sym));
                }
                param
            });
            // Parted, the name has one kind here, and the text is read again.
            match apart.get() {
                Some(sym) if self.part_kind(sym, span, crate::engine::env::param_char) => {}
                _ => break parsed,
            }
        };
        if let Some(at) = misnumbered {
            let text = if parameter_text.arity < 9 {
                "Parameters must be numbered consecutively"
            } else {
                "You already have nine parameters"
            };
            self.diagnose(Severity::Warning, "misnumbered-parameter", at, text.into());
        }
        // tex.web § 477: an `\edef` body is expanded up to its balancing `}`. A conditional
        // satex cannot decide takes its true arm. The name's own text in the body is copied through.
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
        if global && self.scope(true) == Some(true) {
            self.prefixes.global = true;
        }
        let global = self.prefixes.global;
        for body in bodies.into_iter().rev() {
            self.check_parameters(name, &body, parameter_text.arity);
            let meaning = self.macro_after(Some(name), parameter_text.clone(), body);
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

    /// Puts `\⟨by⟩⟨name⟩` and the token held back, to be read again.
    fn unread_again(&mut self, by: Sym, name: Sym, span: Span, held: Option<Token>) {
        let (by, name) = (Token::new(Tok::Cs(by), span), Token::new(Tok::Cs(name), span));
        match held {
            Some(held) => self.unread_all(&[by, name, held]),
            None => self.unread_all(&[by, name]),
        }
    }

    pub(crate) fn primitive_let(&mut self, by: Sym, span: Span, global: bool, future: bool) {
        let span = self.definition_site(span);
        let Some(name) = self.read_r_token() else {
            self.prefixes = Default::default();
            return;
        };
        // Where the held token came from: a macro body, or the file.
        let mut held_from = None;
        let (source, held) = if future {
            // tex.web § 1221: `\futurelet` reads with plain `get_token`. An `=` after the name is the first lookahead.
            let a = self.next_token();
            held_from = self.last_file;
            let b = self.next_token();
            // Unknown rest, maybe empty: both paths re-read `\futurelet`.
            if let (Some(held), Some(more)) = (a, b)
                && let Some((class, false)) = self.typed_text_of(more)
                && self.split_rest(more, class)
            {
                self.unread_again(by, name, span, Some(held));
                return;
            }
            // Bounded digits that may start with `-` split: a path for `-` and its magnitude,
            // one for digits alone. The read after splits them by length.
            if let (Some(held), Some(more)) = (a, b)
                && let Some(num) = more.cs().and_then(|sym| self.typed_digits_of(sym))
                && num.lo < 0
                && !crate::engine::scan::unbounded_digits(num)
                && self.part_sign(more, num)
            {
                self.unread_again(by, name, span, Some(held));
                return;
            }
            let b = b.map(|t| match t.cs().and_then(|sym| self.typed_digits_of(sym)) {
                Some(num) if !crate::engine::scan::unbounded_digits(num) => t,
                _ => self.one_token(t, false).unwrap_or(t),
            });
            (b, a)
        } else {
            // tex.web § 1221: optional spaces, an optional `=` of category 12, then at most one
            // space. `\let\@sptoken= ` makes a space the meaning. An active `=` is the source.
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
            self.unread_again(by, name, span, held);
            return;
        }
        // Past the split: a meaning of one of the texts' first tokens.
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
        if global && self.scope(true) == Some(true) {
            self.prefixes.global = true;
        }
        // A `\chardef` constant's value is copied with the meaning (tex.web § 1221).
        let constant = match (source.tok, &meaning) {
            (Tok::Cs(src), Meaning::Register(RegKind::Char | RegKind::MathChar | RegKind::UMathChar, _)) => {
                Some(self.env.value(src))
            }
            _ => None,
        };
        let global = self.prefixes.global;
        // tex.web § 1221 copies the `chr` code too: satex keeps the primitive, as it models some alike.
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
        let unnumbered = matches!(meaning, Meaning::Register(k, crate::engine::tex::UNNUMBERED) if !k.is_constant());
        // A name a join left with several meanings keeps them.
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
        if let Some(src) = original.filter(|&src| unnumbered && src != name) {
            self.copy_unnumbered(name, src, global);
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
        let src = self.name_of(t)?;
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
                // Text starting with its own token: the other texts' firsts.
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
