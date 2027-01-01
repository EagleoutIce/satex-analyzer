//! Executing commands, prefixes and definitions.

use super::*;
use crate::code::Code;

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
        // tex.web § 1105, tex.web § 1004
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
                | Primitive::Lua(crate::engine::builtins::LuaOp::Late | crate::engine::builtins::LuaOp::LateCall)
                | Primitive::Write
        ) && !self.immediate_whatsit(p)
            && !crate::engine::builtins::assignment(p)
            && !matches!(p, Primitive::Command(crate::engine::builtins::Syntax::Direction(_)))
            || matches!(p, Primitive::Mode(cmd) if cmd != crate::engine::builtins::ModeCmd::Par)
        {
            use crate::engine::builtins::PdfOp;
            *self.material |= match p {
                Primitive::Pdf(PdfOp::Object | PdfOp::Variable) => 0,
                Primitive::Command(
                    crate::engine::builtins::Syntax::PdfXForm | crate::engine::builtins::Syntax::PdfXImage,
                ) => 0,
                // tex.web § 785
                Primitive::Mode(crate::engine::builtins::ModeCmd::NoAlign) if self.between_rows() => 0,
                // tex.web § 1000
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
                // tex.web §§ 1075, 1100, tex.web § 1000
                Primitive::Mode(crate::engine::builtins::ModeCmd::ShipOut) => 0,
                // tex.web § 785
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
            // tex.web §§ 1105-1106: on the main vertical list only `\unskip` is silently ignored, the other removals
            // are errors.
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
        // tex.web § 679, tex.web § 1086
        if p == Primitive::DimenParameter {
            let which = self.env.identity(by);
            let (prevdepth, boxmaxdepth) = (self.intern("prevdepth"), self.intern("boxmaxdepth"));
            if (which == prevdepth || which == boxmaxdepth)
                && let Some(n) = &mut *self.natural
            {
                n.prior |= which == prevdepth;
                n.capped |= which == boxmaxdepth;
            }
            // tex.web § 1245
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
        // tex.web § 1269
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

    /// tex.web § 1214
    pub(crate) fn scoped(&mut self, p: Primitive, span: Span, run: impl FnOnce(&mut Self)) {
        let scope = crate::engine::builtins::assignment(p) && self.apply_global_defs();
        let mark = self.env.assignments;
        run(self);
        // tex.web § 1211: prefixes survive only `\relax`, further prefixes and expansion.
        if !matches!(p, Primitive::Relax | Primitive::Prefix(_)) && !crate::engine::builtins::expandable(p) {
            self.prefixes = Default::default();
        }
        if scope {
            self.diagnose(
                Code::UnknownGlobaldefs,
                span,
                "\\globaldefs is unknown: the assignment may be local or global".into(),
            );
            self.env.maybe_global(mark);
        }
    }

    /// tex.web § 1375
    pub(super) fn immediate_whatsit(&self, p: Primitive) -> bool {
        use crate::engine::builtins::Syntax;
        self.prefixes.immediate
            && matches!(p, Primitive::Write | Primitive::Command(Syntax::OpenOut | Syntax::CloseOut))
    }

    /// tex.web § 1212, tex.web § 1375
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
                self.diagnose(Code::MisusedCommand, span, text);
            }
            let immediate = self.prefixes.immediate && p == Some(P::Write);
            self.prefixes = crate::analysis::machine::Prefixes { immediate, ..Default::default() };
        } else if p.is_some_and(|p| {
            matches!(p, P::Relax | P::Prefix(Prefix::Global | Prefix::Long | Prefix::Outer | Prefix::Protected))
                || crate::engine::builtins::assignment(p)
        }) {
            self.prefixes.immediate = false;
            // tex.web § 1213
            if shape
                && !matches!(
                    p,
                    Some(P::Relax | P::Prefix(_) | P::Def { .. } | P::Lua(crate::engine::builtins::LuaOp::Def))
                )
            {
                let text = format!("You can't use `\\long' or `\\outer' or `\\protected' with {}", name(self));
                self.diagnose(Code::MisusedCommand, span, text);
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
            P::DontExpand => {}
            P::SkipCrossing { nested, to_fi } => self.skip_crossing(nested, to_fi, by, span),
            P::NoExpand => {
                // tex.web § 367, tex.web § 358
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
            // tex.web § 403, tex.web § 473
            P::Reinject => {
                let body = self.read_general_text();
                self.push_tokens(Rc::from(body));
            }
            P::ScanTokens { text: pseudo_text } => {
                let body = self.read_general_text();
                let body = self.printable(body, span);
                let body = self.as_written(&body);
                // tex.web § 59
                let escape = self.escape_char();
                let text = crate::engine::tex::detokenize_in(
                    &body,
                    &self.out.interner,
                    escape,
                    &self.catcodes,
                    crate::engine::tex::Selector::NewString,
                );
                self.sync_end_line();
                let units = self.out.plugins.engine.has_xetex();
                let newline = self.newline_char().filter(|c| !units || c.len_utf16() == 1);
                let mut lines = match newline {
                    Some(c) => text.split(c).map(crate::engine::tex::raw_line).collect::<Vec<_>>().join("\n"),
                    None => crate::engine::tex::raw_line(&text),
                };
                if pseudo_text {
                    lines.truncate(lines.trim_end_matches(' ').len());
                } else if !lines.is_empty() && !lines.ends_with('\n') {
                    lines.push('\n');
                }
                let eof: Rc<[Token]> = Rc::from(Vec::new());
                if !self.input_level_free(span) {
                    return;
                }
                self.bump_expanding(self.pseudo_file, 1);
                let mouth = Box::new(crate::engine::tex::Mouth::new(&lines, span.file));
                self.push_pseudo(mouth, span, eof, pseudo_text);
            }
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
                if let Some(sym) = self.last_named_cs {
                    self.unread(Token::new(Tok::Cs(sym), span));
                }
            }
            // tex.web § 1135
            P::Endcsname => self.diagnose(Code::ExtraEndcsname, span, "\\endcsname without \\csname".into()),

            P::If(crate::engine::builtins::Cond::Condition) => {}
            P::If(cond) => self.conditional(cond, by, span, false),
            P::Unless => {
                let Some(next) = self.next_token() else { return };
                match next.cs().or_else(|| self.active_cs(next)).map(|sym| (sym, self.env.meaning(sym))) {
                    Some((sym, meaning)) if matches!(meaning.prim(), Some(P::If(c)) if c != Cond::Case) => {
                        let Some(P::If(cond)) = meaning.prim() else { unreachable!("matched above") };
                        let cond = if cond == Cond::Condition { Cond::False } else { cond };
                        self.conditional(cond, sym, span, true);
                    }
                    Some((sym, Meaning::Unknown)) => {
                        let base = self.conds.len();
                        self.undecided(sym, span, base, None, None);
                    }
                    _ => {
                        let text = "You can't use `\\unless' before what is no conditional, or `\\ifcase'";
                        self.diagnose(Code::MisusedCommand, next.span, text.into());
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
            // tex.web § 326
            P::Defer(Deferred::Group) => self.defer_after_group(),
            // tex.web § 1269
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
            // tex.web § 1079
            P::Register(RegKind::Box) => {
                let n = self.scan_named(Names::Register, span);
                let dims = self.box_dims(n);
                let state = self.fetch_box(n, crate::engine::mode::Fetch::Take);
                let ends = std::mem::take(&mut self.scratch.box_ends);
                self.append_box(state, dims, ends);
            }
            P::Register(kind) => self.assign_numbered_register(kind, span),
            P::Arith(op) => self.arithmetic(op, span),
            P::IntegerParameter => {
                let by = self.env.identity(by);
                if !self.owner_is_here(by, span) {
                    return;
                }
                self.read_equals();
                let value = self.scan_number();
                let global = self.prefixes.global || crate::engine::builtins::always_global(self.name(by));
                let limit = self.limit_of(by);
                let stored = match limit {
                    Some(limit) => self.limited(by, by, limit, value, span),
                    None => Some(value.map_or(Value::Unknown, Value::Int)),
                };
                if let Some(stored) = stored {
                    self.note_assignment(by, stored, global, span);
                }
                if matches!(self.name(by), "localbrokenpenalty" | "localinterlinepenalty")
                    && self.mode.within(crate::engine::mode::Modes::ANY_HORIZONTAL)
                {
                    self.append_item(crate::engine::mode::Item::Node(crate::engine::mode::LOCAL_PAR));
                }
                // tex.web § 240
                if self.name(by) == "endlinechar" {
                    match value.and_then(|value| i32::try_from(value).ok()) {
                        Some(value) => self.set_end_line(value),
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
                self.show_assignment(by, span);
                self.env.set_value(by, value.map_or(Value::Unknown, Value::Dimen), global);
                // tex.web § 1243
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
            // tex.web § 362
            P::Endinput => self.end_input(span),

            // tex.web § 1054, latex.ltx § 1094, latex.ltx § 1054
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
                    // tex.web § 1165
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
            // tex.web § 1057, tex.web § 1060, tex.web § 1103
            P::Typeset(crate::engine::builtins::Typeset::Number) => self.append_penalty(span),
            P::Typeset(crate::engine::builtins::Typeset::Dimen) => {
                if self.name(self.env.identity(by)) == "mkern" {
                    let kern = self.scan_mu_dimen();
                    match kern.filter(|_| self.math_followed()) {
                        Some(k) => {
                            let width = self.mu_width(k, self.math_style());
                            self.append_item(crate::engine::mode::Item::Kern(width));
                            // tex.web § 424, tex.web § 717
                            self.set_tail(crate::engine::mode::Last::Kern(k));
                        }
                        None => self.append_item(crate::engine::mode::Item::Unknown),
                    }
                } else {
                    let kern = self.scan_dimen();
                    self.append_item(crate::engine::mode::Item::Kern(kern));
                }
            }
            // tex.web §§ 1060, 732
            P::Typeset(crate::engine::builtins::Typeset::Glue) => {
                let glue = self.scan_glue(true);
                match glue.filter(|_| self.math_followed()) {
                    Some(g) => {
                        let width = self.mu_width(g.width, self.math_style());
                        let rigid = g.stretch.amount == 0 && g.shrink.amount == 0;
                        let spec = width.filter(|_| rigid).map(|width| value::Glue { width, ..Default::default() });
                        self.append_item(crate::engine::mode::Item::glue(width, spec));
                        // tex.web § 424
                        if let Some(crate::engine::mode::Last::Glue(w, ..)) = self.natural.map(|n| n.tail[0]) {
                            self.set_tail(crate::engine::mode::Last::Glue(w, Some(value::GlueHull::exact(&g)), true));
                        }
                    }
                    None => self.append_item(crate::engine::mode::Item::Unknown),
                }
            }
            P::Pdf(op) => crate::analysis::observe::pdf(self, op, by, span),
            P::LastItem(_) | P::Expr(_) | P::Relax | P::Typeset(_) => {}
            // tex.web § 785
            P::AlignTab => {
                if !self.template_cell_end(Token::new(Tok::Cs(by), span), false) {
                    self.end_word();
                    self.next_entry(span);
                    self.align_cell(true);
                    self.template_next_cell(false, span);
                }
            }
            // tex.web § 1045
            P::AlignMark => {
                let text = "You can't use `macro parameter character #' here".into();
                self.diagnose(Code::MacroParameterCharacter, span, text);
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

    /// tex.web §§ 474, 476
    pub fn means_param(&self, sym: Sym) -> bool {
        self.env.is_param_char(sym)
    }

    /// tex.web § 479
    pub(super) fn check_parameters(&mut self, name: Sym, body: &[Token], arity: u8) {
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
                    self.diagnose(Code::IllegalParameterNumber, body[i].span, text);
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

    fn macro_after(&self, name: Option<Sym>, parameter_text: ParameterText, body: Vec<Token>) -> Meaning {
        let mut replacement = crate::engine::tex::parameterize(body, parameter_text.arity, |sym| self.means_param(sym));
        // tex.web § 476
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

    pub(crate) fn definition_site(&mut self, span: Span) -> Span {
        self.skip_spaces();
        let at = |s: Span| (s.file, s.line);
        let place = match self.peek() {
            Some(token) if token.span.line > 0 && (at(token.span) != at(span) || token.span.col < span.col) => {
                token.span
            }
            _ => span,
        };
        self.def_command = (place.file == span.file).then_some((place, span));
        place
    }

    pub(super) fn primitive_def(&mut self, by: Sym, span: Span, global: bool, expand: bool) {
        let span = self.definition_site(span);
        // tex.web § 1211
        let Some(name) = self.read_r_token() else {
            self.prefixes = Default::default();
            return;
        };
        let mut pattern = Vec::new();
        // tex.web § 473
        let outer = std::mem::replace(&mut self.scanner, crate::analysis::machine::Scanner::Defining);
        loop {
            if pattern.len() >= self.cfg.limits.expansion_tokens {
                self.unread_all(&pattern);
                self.diagnose(
                    Code::UnterminatedDefinition,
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
                // tex.web § 475
                Some(t) if t.is_cat(Catcode::End) => {
                    self.diagnose(Code::MissingLeftBrace, t.span, "Missing { inserted before }".into());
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
            self.diagnose(Code::MisnumberedParameter, at, text.into());
        }
        // tex.web § 477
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
        let mut held_from = None;
        let (source, held) = if future {
            // tex.web § 1221
            let a = self.next_token();
            held_from = self.last_file;
            let b = self.next_token();
            if let (Some(held), Some(more)) = (a, b)
                && let Some((class, false)) = self.typed_text_of(more)
                && self.split_rest(more, class)
            {
                self.unread_again(by, name, span, Some(held));
                return;
            }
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
            // tex.web § 1221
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
        if self.split_one_of(source) {
            self.unread_again(by, name, span, held);
            return;
        }
        let firsts = self.one_of_members(source).map(|texts| self.first_meanings(&texts));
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
        // tex.web § 1221
        let constant = match (source.tok, &meaning) {
            (Tok::Cs(src), Meaning::Register(RegKind::Char | RegKind::MathChar | RegKind::UMathChar, _)) => {
                Some(self.env.value(src))
            }
            _ => None,
        };
        let global = self.prefixes.global;
        // tex.web § 1221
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

    /// tex.web § 1221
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

    pub(super) fn let_may(&self, t: Token) -> Option<Rc<[Meaning]>> {
        let src = self.name_of(t)?;
        self.env.slot(src).and_then(|b| b.may.clone()).or_else(|| self.typed_meanings(src))
    }

    pub(super) fn first_meanings(&mut self, texts: &[Rc<[Token]>]) -> Option<Rc<[Meaning]>> {
        let mut out: Vec<Meaning> = Vec::new();
        for text in texts {
            let first = *text.first()?;
            let meanings = match self.one_of_nested(first) {
                crate::analysis::machine::explore::Nested::Open(nested) => self.first_meanings(&nested.texts)?.to_vec(),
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
