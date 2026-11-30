//! The effect of every primitive in `builtins`.

use std::rc::Rc;

use crate::engine::builtins::{
    Arith, CodeTable, Cond, DefMode, Deferred, Limit, LoadKind, OccKind, Owned, Prefix, Primitive, Taken, TextOf,
};
use crate::engine::env::{Binding, GroupKind};

use crate::analysis::facts::Severity;
use crate::analysis::graph::ControlDep;
use crate::analysis::graph::EdgeKind;
use crate::analysis::machine::{Accum, CondFrame, CondLimit, Machine, Narrowed, Step, Unit, Unk};
use crate::engine::scan::glue_of;
use crate::engine::tex::TextClass;
use crate::engine::tex::{Catcode, MacroDef, Meaning, ParameterText, RegKind, Span, Sym, Tok, Token};

/// A `\csname` scan: the name or the text around its unknown part, where
/// it was written, the files it came from, and the names it is one of.
type CsnameScan =
    (Result<String, crate::analysis::machine::Gapped>, Span, Vec<crate::engine::tex::FileId>, Option<Vec<String>>);
use crate::engine::value::{self, Glue, Num, Quantity, Value};

/// What a test teaches each arm: modes where it holds/fails, the
/// register interval it read on either side, and for a switch a join left
/// undecided whether the test is negated (each arm learns which it is).
type Learn = (
    Option<(crate::engine::mode::Modes, crate::engine::mode::Modes)>,
    Option<(Sym, Option<Value>, Option<Value>)>,
    Option<bool>,
);

/// The operands of `\if` or `\ifcat` a token may stand for, one list of
/// (character, category) pairs per text, and the rest of a one-of text to
/// put back.
type Operands = (Vec<Vec<(u32, u8)>>, Option<Token>);
pub(crate) type Narrowing =
    (Sym, crate::engine::value::Quantity, crate::engine::value::Num, Option<Vec<i64>>, char, (i64, i64));
/// A constant spelled as known digits (their value, none for 0) and then
/// typed digits ([`Machine::abs_spell`]).
pub(crate) type Spell = (i64, Sym);
/// A number read as a register's value plus a constant ([`Machine::abs_from`]).
pub(crate) type From = (Sym, crate::engine::value::Quantity, i64);

/// tex.web § 1232: `"8000` is the largest math code.
const MATH_CODE_MAX: i64 = 0x8000;

/// e-TeX's `max_reg_num`: the largest `\count`, `\dimen`, `\skip`,
/// `\muskip`, `\toks` or `\box` number (etex.ch; tex.web § 433 is 255).
const MAX_REGISTER: i64 = 32767;

/// TeX Live's `max_in_open`: input files open at a time.
const MAX_IN_OPEN: usize = 15;

/// What `\if` and `\ifcat` compare for a token whose meaning is unknown.
const UNKNOWN_OPERAND: (u32, u8) = (u32::MAX, u8::MAX);

/// Keeps the per-character code tables out of the namespace control
/// sequences live in, the way the register names are kept out of it.
pub(crate) const CODE: char = '\u{3}';

impl Machine<'_> {
    pub fn execute(&mut self, p: Primitive, by: Sym, span: Span) {
        self.drop_prefixes(Some(p));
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
                | Primitive::Unmodeled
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
    fn immediate_whatsit(&self, p: Primitive) -> bool {
        use crate::engine::builtins::Syntax;
        self.prefixes.immediate
            && matches!(p, Primitive::Write | Primitive::Command(Syntax::OpenOut | Syntax::CloseOut))
    }

    /// tex.web § 1212: a prefix before a command that is no assignment is
    /// dropped ("You can't use a prefix with"). § 1375: `\immediate` looks
    /// at one command only. `None` is a character.
    pub(crate) fn drop_prefixes(&mut self, p: Option<Primitive>) {
        use Primitive as P;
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
            ),
        };
        if main {
            let immediate = self.prefixes.immediate && p == Some(P::Write);
            self.prefixes = crate::analysis::machine::Prefixes { immediate, ..Default::default() };
        } else if p.is_some_and(|p| {
            matches!(p, P::Relax | P::Prefix(Prefix::Global | Prefix::Long | Prefix::Outer | Prefix::Protected))
                || crate::engine::builtins::assignment(p)
        }) {
            self.prefixes.immediate = false;
        }
    }

    fn execute_command(&mut self, p: Primitive, by: Sym, span: Span) {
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
                // An open input file until its `\everyeof` is read (etex.ch). TeX Live
                // caps open files at `max_in_open`.
                let pseudo = self.pseudo_file;
                let open = self.expanding.get(pseudo.0 as usize).copied().unwrap_or(0) as usize;
                if open + usize::from(self.file_depth) >= MAX_IN_OPEN {
                    return self.halt_capacity("text input levels");
                }
                self.bump_expanding(pseudo, 1);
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

            P::If(cond) => self.conditional(cond, by, span, false),
            P::Unless => {
                let negated = self.next_token().and_then(|t| t.cs());
                match negated.map(|sym| (sym, self.env.meaning(sym))) {
                    Some((sym, meaning)) if matches!(meaning.prim(), Some(P::If(_))) => {
                        let Some(P::If(cond)) = meaning.prim() else { unreachable!("matched above") };
                        self.conditional(cond, sym, span, true);
                    }
                    // etex.ch: `\unless` before non-conditionals errors and
                    // does nothing. Before an unknown name it may still open
                    // one, so every arm is run.
                    Some((sym, Meaning::Unknown)) => {
                        let base = self.conds.len();
                        self.undecided(sym, span, base, None, None);
                    }
                    _ => {}
                }
            }
            P::Else | P::Or | P::Fi if self.testing.last() == Some(&self.conds.len()) => {
                self.insert_relax(by, span);
            }
            P::Else | P::Or => self.conditional_else(span),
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
                let stream = self.scan_stream(by, span);
                self.close_in(stream);
            }
            P::Read => self.read_line_into(by, span),
            // tex.web § 1079: `\box⟨n⟩` is `make_box`, appended to the current list.
            // Only `\setbox` assigns a box register.
            P::Register(RegKind::Box) => {
                let n = self.scan_number();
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
                    self.env.set_value(by, stored, global);
                    self.note_assignment(by, global, span);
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
            P::LuaCall { id, .. } => crate::plugins::lua::call(self, id, by, span),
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
                            let width = self.mu_width(k, self.math_size());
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
                        let width = self.mu_width(g.width, self.math_size());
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
            P::Unmodeled | P::AlignMark => {
                self.note_gap("unmodeled-primitive", by, span);
                self.widen_mode(true);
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
    fn check_parameters(&mut self, name: Sym, body: &[Token], arity: u8) {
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
            replacement_text: Rc::from(replacement),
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

    fn primitive_def(&mut self, by: Sym, span: Span, global: bool, expand: bool) {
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
                return;
            }
            match self.next_token() {
                None => {
                    self.unread_all(&pattern);
                    self.prefixes = Default::default();
                    return;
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
        let outer = std::mem::replace(&mut self.scanner, crate::analysis::machine::Scanner::Defining);
        // The name's own text met in its `\edef` body is copied through.
        let target = std::mem::replace(&mut self.copy_target, expand.then_some((name, self.edef_depth + 1)));
        let (mark, hole_mark) = (self.copies.len(), self.holes.len());
        let id = self.scan_begin();
        let mut bodies = match expand {
            true => vec![self.scan_expanded_body(true)],
            false => vec![self.read_group_body()],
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
            self.keep_holes(name, &holes, splice.is_none());
        }
    }

    fn primitive_let(&mut self, by: Sym, span: Span, global: bool, future: bool) {
        let span = self.definition_site(span);
        let Some(name) = self.read_r_token() else {
            self.prefixes = Default::default();
            return;
        };
        let (source, held) = if future {
            // tex.web § 1221: `\futurelet` reads with plain `get_token`, no
            // `scan_optional_equals`. An `=` after the name is the first lookahead.
            let a = self.next_token();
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
        let meaning = if firsts.is_some() { Meaning::Unknown } else { self.token_meaning(source) };
        if future {
            self.unread(source);
            if let Some(h) = held {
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
    fn token_meaning(&mut self, t: Token) -> Meaning {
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
    fn let_may(&self, t: Token) -> Option<Rc<[Meaning]>> {
        let src = t.cs()?;
        self.env.slot(src).and_then(|b| b.may.clone()).or_else(|| self.typed_meanings(src))
    }

    /// The meanings one token taken from one of `texts` may have: those of
    /// their first tokens. `None` where one is not known (an empty text,
    /// an unknown meaning).
    fn first_meanings(&mut self, texts: &[Rc<[Token]>]) -> Option<Rc<[Meaning]>> {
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

    /// One step of expansion, as `\expandafter` asks. An unexpandable token
    /// stays where it is (tex.web § 367).
    pub(crate) fn expand_once(&mut self) {
        let Some(token) = self.next_token() else { return };
        let cs = match token.tok {
            Tok::Cs(sym) => Some(sym),
            _ => self.active_cs(token),
        };
        match cs {
            Some(sym) if self.expandable(sym) && !self.read_noexpanded(token) => {
                self.unread(token);
                self.step();
            }
            // An unknown meaning may expand to anything, unless every meaning a
            // join left it with does not expand.
            Some(sym)
                if matches!(self.env.meaning(sym), Meaning::Unknown)
                    && !self.is_unknown_marker(sym)
                    && !self.read_noexpanded(token)
                    && !self.joined_unexpandable(sym) =>
            {
                // Meanings besides plain macros: a path per meaning.
                if self.joined_texts(sym).is_none() && self.split_meaning(sym, token.span) {
                    self.unread(token);
                    return self.expand_once();
                }
                let unknown = self.one_of_texts(sym, token.span);
                self.unread(unknown);
            }
            // One of several texts: what its first token expands to, on a
            // path per text.
            _ if !self.characters_in_a_paragraph(token) && self.split_one_of(token) => self.expand_once(),
            // Typed text that may hold a name that expands: its first token
            // may expand to anything, as in a full expansion.
            Some(sym)
                if self.is_unknown_marker(sym)
                    && self.typed_shape(token).is_some()
                    && self.typed_text_expands(token)
                    && !self.read_noexpanded(token) =>
            {
                let unknown = self.unknown_text(Unk::Any, token.span);
                self.unread(unknown);
            }
            Some(sym) if matches!(self.env.meaning(sym), Meaning::Undefined) && !self.may_be_defined(sym) => {
                self.undefined(sym, token.span, true)
            }
            _ => self.unread(token),
        }
    }

    /// What expanding an unknown name once gives. If a join left it one of
    /// several parameterless macros, a token holding their texts as its
    /// meanings. Otherwise unknown text.
    pub(crate) fn one_of_texts(&mut self, sym: Sym, span: Span) -> Token {
        match self.joined_texts(sym) {
            Some(texts) => {
                self.scratch.owning = Some((sym, self.env.stamp_of(sym)));
                let t = self.one_of(texts, span);
                self.scratch.owning = None;
                t
            }
            None => self.unknown_text(Unk::Any, span),
        }
    }

    /// The texts of the parameterless macros a join left `sym`; `None`
    /// where it may mean anything else.
    fn joined_texts(&self, sym: Sym) -> Option<Vec<Rc<[Token]>>> {
        let may = self.env.slot(sym)?.may.as_ref()?;
        may.iter()
            .map(|m| m.as_macro().filter(|m| m.parameter_text.items.is_empty() && !m.parameter_text.brace_end))
            .map(|m| m.map(|m| m.replacement_text.clone()))
            .collect()
    }

    /// Expand a gullet primitive and put its characters back. Swallowing them
    /// lets a delimited argument scan run past its delimiter.
    fn produce_text(&mut self, kind: TextOf, by: Sym, span: Span) {
        let mut at = span;
        let text = match kind {
            TextOf::JobName => {
                let text = self.ambient_text(crate::analysis::machine::JOB_NAME, span);
                text.map_or_else(
                    || self.job_name(),
                    |text| {
                        let chars = text.iter().filter_map(|t| match t.tok {
                            Tok::Chr(c, _) => Some(c),
                            _ => None,
                        });
                        chars.collect()
                    },
                )
            }
            // Arms of a test inside the scan join at its end.
            TextOf::Number | TextOf::Roman => match self.scan_number_joined() {
                Some(value) if kind == TextOf::Roman => roman(value),
                Some(value) => value.to_string(),
                None => {
                    // A bounded value prints as digits typed with its bound,
                    // a roman numeral as letters of category 12, perhaps none.
                    let spell = self.abs_spell.take();
                    let digits = match self.abs.take() {
                        // tex.web § 65 prints the digits read, leading zeros dropped.
                        Some(_)
                            if kind == TextOf::Number
                                && let Some((_, (lead, sym))) = spell =>
                        {
                            let mut text =
                                if lead > 0 { self.text_tokens(&lead.to_string(), span) } else { Vec::new() };
                            text.push(Token::new(Tok::Cs(sym), span));
                            text
                        }
                        Some(num) if kind == TextOf::Number => self.digits_in(num, span),
                        // A small interval is one of its numerals, so a name
                        // spelled from it splits per value (tex.web § 69).
                        Some(num)
                            if num.lo >= value::WORD_MIN
                                && num.hi <= value::WORD_MAX
                                && num.hi - num.lo < i64::from(self.limits.meaning_set) =>
                        {
                            let texts =
                                (num.lo..=num.hi).map(|v| Rc::from(self.text_tokens(&roman(v), span))).collect();
                            vec![self.one_of(texts, span)]
                        }
                        _ if kind == TextOf::Roman => {
                            vec![self.unknown_text(Unk::Class(TextClass::OTHER, false, None, &[]), span)]
                        }
                        // Any 32-bit value: a sign and at most 10 digits
                        // (tex.web § 65), as `\the` prints it.
                        _ => self.digits_in(Num::range(value::WORD_MIN, value::WORD_MAX), span),
                    };
                    return self.unread_all(&digits);
                }
            },
            TextOf::Detokenize => {
                let body = self.read_general_text();
                // Text with unknown parts: each known run is its characters,
                // each unknown token stays what it is, so what is known of
                // the text (a prefix such as `data:,`) is kept.
                if self.has_unknown(&body) {
                    let tokens = self.detokenize_known_runs(&body);
                    return self.unread_all(&tokens);
                }
                match self.text_known(&body) {
                    // Each character stands where it was written.
                    Some(text) if text.chars().count() == body.len() && body.iter().all(|t| t.cs().is_none()) => {
                        let tokens: Vec<Token> = text
                            .chars()
                            .zip(&body)
                            .map(|(c, t)| {
                                Token::new(Tok::Chr(c, if c == ' ' { Catcode::Space } else { Catcode::Other }), t.span)
                            })
                            .collect();
                        return self.unread_all(&tokens);
                    }
                    Some(text) => {
                        let tokens = self.spelled(&body, &text, at);
                        return self.unread_all(&tokens);
                    }
                    None => return self.unread_unknown(span),
                }
            }
            TextOf::String | TextOf::Meaning | TextOf::The => {
                // tex.web § 471: `\string` and `\meaning` read with the scanner
                // normal, so an `\outer` name is no error there.
                let outer = std::mem::replace(&mut self.scanner, crate::analysis::machine::Scanner::Normal);
                let token = self.next_token();
                self.scanner = outer;
                let Some(token) = token else { return };
                if self.split_one_of(token) {
                    return self.produce_text(kind, by, span);
                }
                // tex.web §§ 358, 227: an expandable token behind `\noexpand`'s
                // marker is `relax`, printed `\relax`.
                if kind == TextOf::Meaning
                    && self.read_noexpanded(token)
                    && let Some(sym) = self.active_cs(token).or(token.cs())
                    && self.relax_when_noexpanded(&self.env.meaning(sym))
                {
                    let text = format!("{}relax", self.escape_char().map(String::from).unwrap_or_default());
                    let tokens = self.text_tokens(&text, span);
                    return self.unread_all(&tokens);
                }
                // A name of one of several meanings prints each on its path,
                // a built name each name it may be, `\relax` if none
                // (tex.web § 372).
                if kind == TextOf::Meaning
                    && let Some(sym) = token.cs()
                    && (self.split_meaning(sym, token.span) || self.split_family(sym, token.span))
                {
                    self.unread(token);
                    return self.produce_text(kind, by, span);
                }
                // Unknown digits are category 12, which `\string` gives back as
                // they are (tex.web § 465); letters of unknown text come back
                // as category 12 too.
                if kind == TextOf::String && self.typed_shape(token).is_some() {
                    let typed =
                        token.cs().is_some_and(|sym| self.name(sym).starts_with(crate::engine::scan::TYPED_DIGITS));
                    let token = if typed { token } else { self.printed(token, true, span) };
                    return self.unread(token);
                }
                // Unknown text, or a name with an unknown escape, prints unknown.
                let unknown_meaning = match token.tok {
                    Tok::Cs(sym) => {
                        sym == self.unknown
                            || self.is_unknown_digits(sym)
                            || (kind != TextOf::Meaning && self.is_unknown_name(sym))
                            || (kind == TextOf::Meaning
                                && matches!(
                                    self.env.meaning(sym),
                                    Meaning::Unknown | Meaning::Char(crate::engine::tex::UNKNOWN_CHAR, _)
                                ))
                    }
                    Tok::Chr(c, Catcode::Active) if kind == TextOf::Meaning => {
                        let sym = self.active_sym(c);
                        matches!(self.env.meaning(sym), Meaning::Unknown)
                    }
                    _ => false,
                };
                let escaped = matches!(
                    (kind, token.tok),
                    (TextOf::String, Tok::Cs(_)) | (TextOf::Meaning, Tok::Cs(_) | Tok::Chr(_, Catcode::Active))
                );
                // `\string` and `\meaning` print characters of category 12
                // and spaces (tex.web § 464) whatever they print: typed text,
                // with what is known of a built name around it.
                if unknown_meaning || (escaped && self.escape_state().is_none()) {
                    // Unknown text is more than the one token printed.
                    let text = token.cs().is_some_and(|sym| sym == self.unknown || self.is_unknown_digits(sym));
                    if kind == TextOf::The || text {
                        return self.unread_unknown(span);
                    }
                    // A name printed under an unknown `\escapechar` is that
                    // name after at most one character (none when the code
                    // names none, tex.web § 63): what the name spells stays
                    // known, so a scan of the text for a character it cannot
                    // hold decides at once.
                    let escape = |m: &mut Self| match m.escape_state() {
                        Some(escape) => m.text_tokens(&escape.map(String::from).unwrap_or_default(), token.span),
                        None => vec![m.unknown_text(Unk::Class(TextClass::PRINTED, false, Some(1), &[]), token.span)],
                    };
                    if kind == TextOf::String
                        && !unknown_meaning
                        && let Tok::Cs(sym) = token.tok
                        && !self.name(sym).is_empty()
                    {
                        let name = crate::engine::tex::printed_name(self.name(sym)).to_string();
                        let mut tokens = escape(self);
                        tokens.extend(self.text_tokens(&name, token.span));
                        return self.unread_all(&tokens);
                    }
                    let mut tokens = Vec::new();
                    let known = match (kind, token.cs().and_then(|sym| self.name_pattern(sym))) {
                        (TextOf::String, Some(parts)) => Some(parts),
                        _ => None,
                    };
                    let one = known.is_none();
                    if let Some((prefix, _)) = &known {
                        tokens.extend(escape(self));
                        tokens.extend(self.text_tokens(prefix, token.span));
                    }
                    tokens.push(self.unknown_text(Unk::Class(TextClass::PRINTED, one, None, &[]), token.span));
                    if let Some((_, suffix)) = &known {
                        tokens.extend(self.text_tokens(suffix, token.span));
                    }
                    return self.unread_all(&tokens);
                }
                // The characters of a name stand where the name was written.
                if kind == TextOf::String {
                    at = token.span;
                }
                match (kind, token.tok) {
                    (TextOf::String, Tok::Cs(sym)) => {
                        // tex.web § 69: the escape is `\escapechar`, none if out of
                        // range. `\csstring` never prints one.
                        let bare = self.name(self.env.identity(by)) == "csstring";
                        let escape = if bare { None } else { self.escape_char() };
                        let name = crate::engine::tex::printed_name(self.name(sym)).to_string();
                        let mut text: String = escape.into_iter().collect();
                        // tex.web § 263: empty name prints as `\csname\endcsname`.
                        if name.is_empty() {
                            text.push_str("csname");
                            text.extend(escape);
                            text.push_str("endcsname");
                        }
                        text + &name
                    }
                    (TextOf::String, Tok::Chr(c, _)) => c.to_string(),
                    // A font name prints with a size clause satex may not know
                    // (xetex.web `font_name_code`).
                    (TextOf::Meaning, Tok::Cs(sym))
                        if let Meaning::Primitive(Primitive::FontIdent(font)) = self.env.meaning(sym)
                            && self.font_name_known(font).is_none() =>
                    {
                        let mut tokens = self.text_tokens("select font ", at);
                        tokens.push(self.unknown_text(Unk::Class(TextClass::PRINTED, false, None, &[]), at));
                        return self.unread_all(&tokens);
                    }
                    // A register named through a number satex could not pin
                    // down prints that number (tex.web § 1224).
                    (TextOf::Meaning, Tok::Cs(sym))
                        if matches!(self.env.meaning(sym), Meaning::Register(k, crate::engine::tex::UNNUMBERED)
                            if !matches!(k, RegKind::Char | RegKind::MathChar | RegKind::UMathChar)) =>
                    {
                        let text = self.meaning_text(sym);
                        let mut tokens = self.text_tokens(&text, at);
                        let number = self.register_number_sym(sym);
                        match self.env.slot(number).and_then(|b| b.value.num()) {
                            Some((_, num)) => tokens.extend(self.digits_in(num, at)),
                            None => tokens.push(self.unknown_digits_token(at)),
                        }
                        return self.unread_all(&tokens);
                    }
                    (TextOf::Meaning, Tok::Cs(_) | Tok::Chr(_, Catcode::Active)) => {
                        let sym = match token.tok {
                            Tok::Chr(c, _) => self.active_sym(c),
                            _ => token.cs().unwrap_or(self.unknown),
                        };
                        // Printing a meaning reads the definition (`\@onelevel@sanitize`).
                        self.reference(sym, token.span);
                        // Unknown text in a body prints as typed text, never
                        // as the name that stands for it (tex.web § 294).
                        if let Meaning::Macro(m) = self.env.meaning(sym)
                            && self.has_unknown(&m.replacement_text)
                        {
                            let escape = self.escape_char();
                            let head = self.macro_head(&m, escape);
                            let mut tokens = self.text_tokens(&head, at);
                            tokens.extend(self.detokenize_known_runs(&m.replacement_text));
                            return self.unread_all(&tokens);
                        }
                        // the body's characters stand where the body was written
                        if let Meaning::Macro(m) = self.env.meaning(sym)
                            && let Some(body) = self.text_known(&m.replacement_text)
                        {
                            let escape = self.escape_char();
                            let head = self.macro_head(&m, escape);
                            let mut tokens = self.text_tokens(&head, at);
                            tokens.extend(self.spelled(&m.replacement_text, &body, at));
                            return self.unread_all(&tokens);
                        }
                        self.meaning_text(sym)
                    }
                    (TextOf::Meaning, Tok::Chr(c, cat)) => char_meaning_text(c, cat),
                    (TextOf::The, _) => {
                        self.unread(token);
                        let tokens = self.the_tokens(span);
                        self.unread_all(&tokens);
                        return;
                    }
                    _ => String::new(),
                }
            }
        };
        let tokens = self.text_tokens(&text, at);
        self.unread_all(&tokens);
    }

    /// What `\the` yields (tex.web § 465): a token register gives back its
    /// tokens themselves, anything else the characters of its value.
    pub fn the_tokens(&mut self, span: Span) -> Vec<Token> {
        self.amb = None;
        // `the_toks` reads its operand with `get_x_token`, so
        // `\the\csname c@page\endcsname` reaches the register.
        let sym = loop {
            let Some(token) = self.next_token() else { return Vec::new() };
            let Some(sym) = token.cs().or_else(|| self.active_cs(token)) else {
                return Vec::new();
            };
            if !self.expandable(sym) {
                if let Some(p) = self.env.meaning(sym).prim()
                    && let Some(ident) = self.font_identifier(p, sym, span)
                {
                    return ident;
                }
                break sym;
            }
            self.unread(token);
            if !self.step() {
                return Vec::new();
            }
        };
        // A name of unknown meaning (a join's, `\chardef` to an unknown
        // number) prints some text, never nothing: the digits of the number
        // it holds while every meaning it may have is a number, any text
        // otherwise.
        if matches!(self.env.meaning(sym), Meaning::Unknown) {
            let binding = self.env.slot(sym);
            let may = binding.and_then(|b| b.may.clone());
            let held = binding.and_then(|b| b.value.num()).filter(|(q, _)| *q == value::Quantity::Int);
            let number = |m: &Meaning| self.internal_level(m) == Some(RegKind::Count);
            let numbers = may.as_deref().map(|ms| ms.iter().all(number));
            let any = Num::range(value::WORD_MIN, value::WORD_MAX);
            return match (held, numbers) {
                (Some((_, num)), None | Some(true)) => self.digits_in(num, span),
                (_, Some(true)) => self.digits_in(any, span),
                _ => vec![self.unknown_text(Unk::Any, span)],
            };
        }
        // Prepared before the slot is looked at, as a number scan does.
        self.amb_base = self.count_slot(sym).and_then(|slot| self.env.scanning(slot).map(|scanning| (slot, scanning)));
        let level = self.read_level(sym);
        // Only the interval this quantity leaves may type its digits.
        self.abs = None;
        let value = self.internal_quantity(sym, span);
        self.amb_base = None;
        self.amb = self.amb.take().filter(|a| matches!(value, Some(Value::Int(n)) if n == a.value));
        // Glue prints its `plus` and `minus` parts where they may be nonzero (tex.web § 178).
        let zero = Num::exact(0);
        let (parts, width) = match &value {
            Some(Value::GlueNum { hull, .. }) => ((hull.stretch != zero, hull.shrink != zero), Some(hull.width)),
            _ => ((true, true), None),
        };
        match value {
            Some(Value::Toks(toks)) => toks.to_vec(),
            // An unknown dimension prints as `⟨digits⟩.⟨digits⟩pt` (tex.web
            // § 103), which `\def\getpt#1pt{…}` splits at.
            Some(Value::Unknown | Value::GlueNum { .. }) | None
                if matches!(level, Some(RegKind::Dimen | RegKind::Skip | RegKind::MuSkip)) =>
            {
                let unit = if level == Some(RegKind::MuSkip) { "mu" } else { "pt" };
                let num = if level == Some(RegKind::Dimen) { self.abs.take() } else { width };
                let mut tokens = self.printed_dimen(num, span);
                tokens.extend(self.text_tokens(unit, span));
                if level != Some(RegKind::Dimen) && parts != (false, false) {
                    tokens.push(self.glue_tail(parts, unit, span));
                }
                tokens
            }
            Some(Value::OneOf(set)) if level == Some(RegKind::Toks) => self.toks_member(sym, set, span),
            Some(Value::Unknown) | None if level == Some(RegKind::Toks) => vec![self.unknown_text(Unk::Any, span)],
            // A bounded number (`\the\numexpr`, a register in an interval)
            // prints as digits typed with its bound.
            Some(Value::Unknown) | None if level == Some(RegKind::Count) => match self.abs.take() {
                Some(num) if matches!(self.env.meaning(sym), Meaning::Register(RegKind::Count, _)) => {
                    self.register_digits(sym, num, span)
                }
                Some(num) => self.digits_in(num, span),
                // No interval: any 32-bit value, as an unknown count
                // register prints (tex.web § 465 prints both alike).
                None => self.digits_in(Num::range(value::WORD_MIN, value::WORD_MAX), span),
            },
            Some(Value::Unknown) | None if level.is_some() => {
                self.digits_in(Num::range(value::WORD_MIN, value::WORD_MAX), span)
            }
            Some(value) => {
                let text = value.render();
                self.text_tokens(&text, span)
            }
            None => Vec::new(),
        }
    }

    /// The `plus` and `minus` parts `\the` prints after a glue's width, the
    /// ones that may be nonzero: one of the texts TeX may print, so a glue
    /// scan reads its keywords path by path (tex.web § 178).
    fn glue_tail(&mut self, (stretch, shrink): (bool, bool), unit: &str, span: Span) -> Token {
        let part = |me: &mut Self, keyword: &str| {
            let mut text = me.text_tokens(&format!(" {keyword} "), span);
            text.extend(me.printed_dimen(None, span));
            let units = [unit, "fil", "fill", "filll"].iter().map(|u| Rc::from(me.text_tokens(u, span))).collect();
            text.push(me.one_of(units, span));
            text
        };
        let plus = if stretch { part(self, "plus") } else { Vec::new() };
        let minus = if shrink { part(self, "minus") } else { Vec::new() };
        let both = [plus.as_slice(), minus.as_slice()].concat();
        let texts = [Vec::new(), plus, minus, both].into_iter().map(Rc::from).collect();
        self.one_of(texts, span)
    }

    /// A dimension in `num` (any when `None`) as `\the` prints it, up to
    /// its unit: typed digits of its integer part, a point, at most five
    /// digits (tex.web § 103). A negative value prints `-` first, also
    /// where its integer part is 0, so a straddling interval's typed
    /// integer part reaches below `-1` ([`Machine::digit_arms`]' `-` arm
    /// spells `-0`).
    /// tex.web § 1045: the next non-blank token after expansion is read as
    /// a command.
    pub(crate) fn ignore_spaces(&mut self) {
        while let Some(token) = self.next_x_token() {
            if !matches!(self.category_of(token), Some(Catcode::Space)) {
                // tex.web § 1045 goes on with the token as read: a
                // `\\noexpand`ed one stays `\\relax`.
                if self.read_noexpanded(token) {
                    self.unread_noexpanded(token)
                } else {
                    self.unread(token)
                }
                break;
            }
        }
    }

    pub(crate) fn printed_dimen(&mut self, num: Option<Num>, span: Span) -> Vec<Token> {
        let unit = crate::engine::value::UNIT;
        let n = num.unwrap_or(Num::range(-crate::engine::value::MAX_DIMEN, crate::engine::value::MAX_DIMEN));
        let mut tokens = match n.hi < 0 {
            true => {
                let mut t = self.text_tokens("-", span);
                t.extend(self.digits_in(Num::range(n.hi.saturating_neg() / unit, n.lo.saturating_neg() / unit), span));
                t
            }
            false => {
                let lo = n.lo.div_euclid(unit);
                self.digits_in(Num::range(lo, n.hi / unit), span)
            }
        };
        // A magnitude printed as one typed number: its fraction knows it.
        let whole = match tokens[..] {
            [.., t] if n.lo >= 0 || n.hi < 0 => t.cs().filter(|&sym| self.typed_digits_of(sym).is_some()),
            _ => None,
        };
        tokens.extend(self.text_tokens(".", span));
        let fraction = self.unknown_text(Unk::Class(TextClass::DIGIT, true, Some(5), &[]), span);
        tokens.push(match whole {
            Some(whole) => self.fraction_of(fraction, whole, if n.lo >= 0 { n } else { n.neg() }),
            None => fraction,
        });
        tokens
    }

    /// Unknown text in place of what an expandable primitive yields.
    fn unread_unknown(&mut self, span: Span) {
        let token = self.unknown_text(Unk::Any, span);
        self.unread(token);
    }

    /// `\detokenize` of a text with unknown tokens in it: the known runs
    /// as characters, the unknown tokens as they are. A run that cannot be
    /// spelled (a name under an unknown `\escapechar`) is unknown text.
    fn detokenize_known_runs(&mut self, body: &[Token]) -> Vec<Token> {
        let mut out = Vec::with_capacity(body.len());
        let mut run: Vec<Token> = Vec::new();
        let flush = |me: &mut Self, run: &mut Vec<Token>, out: &mut Vec<Token>| {
            if run.is_empty() {
                return;
            }
            let span = run[0].span;
            match me.text_known(run) {
                Some(text) => out.extend(me.spelled(run, &text, span)),
                None => out.push(me.unknown_text(Unk::Class(TextClass::PRINTED, false, None, &[]), span)),
            }
            run.clear();
        };
        for &t in body {
            if self.has_unknown(&[t]) {
                flush(self, &mut run, &mut out);
                // One of several texts prints as one of their spellings, each
                // spelled as far as it is known.
                // A text that holds itself, or nested too deep, prints as text of its class.
                if let crate::analysis::machine::explore::Nested::Open(inner) = self.one_of_nested(t) {
                    let texts = inner.texts.iter().map(|m| Rc::from(self.detokenize_known_runs(m))).collect();
                    out.push(self.one_of(texts, t.span));
                    continue;
                }
                // Typed digits are category 12 and print as they are (tex.web § 465).
                let typed = t.cs().is_some_and(|sym| self.name(sym).starts_with(crate::engine::scan::TYPED_DIGITS));
                out.push(if typed { t } else { self.printed(t, false, t.span) });
            } else {
                run.push(t);
            }
        }
        flush(self, &mut run, &mut out);
        out
    }

    /// `text`, the spelling of `body`, as characters: each at the token of the user's own
    /// files it spells, so a name built from the text stays theirs; else all at `at`.
    fn spelled(&mut self, body: &[Token], text: &str, at: Span) -> Vec<Token> {
        if body.iter().any(|t| self.own_file(t.span.file)) {
            let parts: Option<Vec<String>> = body.iter().map(|t| self.text_known(std::slice::from_ref(t))).collect();
            if let Some(parts) = parts.filter(|p| p.concat() == text) {
                return body.iter().zip(parts).flat_map(|(t, p)| self.text_tokens(&p, t.span)).collect();
            }
        }
        self.text_tokens(text, at)
    }

    /// `\escapechar` as a character. `Some(None)` names none, `None` is unknown.
    pub(crate) fn escape_state(&mut self) -> Option<Option<char>> {
        let sym = self.intern("escapechar");
        self.env.value(sym).as_int().map(|code| u8::try_from(code).ok().map(char::from))
    }

    /// The character `\escapechar` names, if it names one.
    fn escape_char(&mut self) -> Option<char> {
        let sym = self.intern("escapechar");
        match self.env.value(sym).as_int() {
            // tex.web § 63: only a code in 0..=255 names a character.
            Some(code) => u8::try_from(code).ok().map(char::from),
            None => Some('\\'),
        }
    }

    /// `\meaning` of a macro up to its replacement text:
    /// `⟨prefixes⟩macro:⟨parameter text⟩->` (tex.web §§ 294, 296).
    pub(crate) fn macro_head(&self, m: &crate::engine::tex::MacroDef, escape: Option<char>) -> String {
        let mut prefix = String::new();
        for (set, word) in [(m.protected, "protected"), (m.long, "long"), (m.outer, "outer")] {
            if set {
                prefix.extend(escape);
                prefix.push_str(word);
            }
        }
        if !prefix.is_empty() {
            prefix.push(' ');
        }
        // tex.web § 294: parameter text ending in `#{` shows only the `{`.
        let mut parameters = String::new();
        for item in &m.parameter_text.items {
            match item {
                crate::engine::tex::ParamItem::Param(n, _) => parameters.push_str(&format!("#{n}")),
                crate::engine::tex::ParamItem::Lit(tok) => parameters.push_str(&crate::engine::tex::detokenize_in(
                    &[Token::new(*tok, Span::default())],
                    &self.out.interner,
                    escape,
                    &self.catcodes,
                    crate::engine::tex::Selector::NewString,
                )),
            }
        }
        if m.parameter_text.brace_end {
            parameters.push('{');
        }
        format!("{prefix}macro:{parameters}->")
    }

    /// `\meaning` writes `macro:⟨parameter text⟩->⟨replacement text⟩` for a
    /// macro, and the primitive's own name otherwise (The TeXbook, ch. 20).
    pub(crate) fn meaning_text(&mut self, sym: Sym) -> String {
        let escape = self.escape_char();
        let esc: String = escape.into_iter().collect();
        match self.env.meaning(sym) {
            // tex.web § 296 (with e-TeX's `\protected`): prefixes print before
            // `macro`, in the order protected, long, outer.
            Meaning::Macro(m) => {
                let head = self.macro_head(&m, escape);
                head + &crate::engine::tex::detokenize_in(
                    &m.replacement_text,
                    &self.out.interner,
                    escape,
                    &self.catcodes,
                    crate::engine::tex::Selector::NewString,
                )
            }
            Meaning::Undefined => "undefined".into(),
            Meaning::Char(c, cat) => char_meaning_text(c, cat),
            // tex.web § 1224: a `\chardef` shows as `\char"⟨hex⟩`. Before the
            // unnumbered arm: code 65535 is a real character, not the marker.
            Meaning::Register(crate::engine::tex::RegKind::Char, index) => format!("{esc}char\"{index:X}"),
            // tex.web § 1224: a `\mathchardef` shows as `\mathchar"<hex>`.
            // LuaTeX pads to four digits (LuaTeX manual, "Math").
            Meaning::Register(crate::engine::tex::RegKind::MathChar, index) => {
                if self.out.plugins.engine.has_luatex() {
                    format!("{esc}mathchar\"{index:04X}")
                } else {
                    format!("{esc}mathchar\"{index:X}")
                }
            }
            // A `\Umathchardef` shows class, family and slot apart. `\ifx` tells
            // it from a `\mathchardef` (XeTeX reference; LuaTeX manual, "Math").
            Meaning::Register(crate::engine::tex::RegKind::UMathChar, _) => {
                let code = self.env.value(sym).as_int().unwrap_or(0);
                let engine = self.out.plugins.engine;
                let (class, family, slot) = crate::engine::builtins::split_math_code(code, engine);
                if engine.has_luatex() {
                    format!("{esc}Umathchar\"{class:X}\"{family:02X}\"{slot:06X}")
                } else {
                    format!("{esc}Umathchar\"{class:X}\"{family:X}\"{slot:X}")
                }
            }
            Meaning::Register(kind, crate::engine::tex::UNNUMBERED) => format!("{esc}{}", kind.as_str()),
            Meaning::Register(kind, index) => format!("{esc}{}{index}", kind.as_str()),
            // tex.web § 296: a primitive shows its own name, so
            // `\csname undefined\endcsname` reads back as `\relax`.
            Meaning::Primitive(Primitive::Relax) => format!("{esc}relax"),
            // tex.web § 296: a mark command shows a colon and the mark's text,
            // empty until a page is built.
            Meaning::Primitive(p @ Primitive::Convert(crate::engine::builtins::Convert::Mark(_))) => {
                let name = primitive_name(self.out.plugins.engine, p);
                let original = self.env.identity(sym);
                format!("{esc}{}:", name.as_deref().unwrap_or_else(|| self.name(original)))
            }
            // tex.web § 1261: a font identifier shows the font it selects
            // (expl3's `\__cctab_chk_if_valid_aux:NTF` looks for it).
            Meaning::Primitive(Primitive::FontIdent(font)) => {
                format!("select font {}", self.font_name_text(font))
            }
            // tex.web § 1222: a `\let` copy of a primitive still prints its own
            // name. pgfkeys tests `\meaning` of its `\expanded` copy for that.
            Meaning::Primitive(p) => {
                let name = primitive_name(self.out.plugins.engine, p);
                let original = self.env.identity(sym);
                format!("{esc}{}", name.as_deref().unwrap_or_else(|| self.name(original)))
            }
            _ => format!("{esc}{}", self.name(sym)),
        }
    }

    pub(crate) fn job_name(&self) -> String {
        let path = self.out.file_name(self.out.main_file).to_string();
        // tex.web § 532: a job read from no file is `texput`.
        if path == crate::analysis::machine::NO_FILE {
            return "texput".into();
        }
        std::path::Path::new(&path).file_stem().and_then(|stem| stem.to_str()).unwrap_or("texput").to_string()
    }

    /// Characters produced by the gullet are `other`, except the space.
    pub(crate) fn text_tokens(&mut self, text: &str, span: Span) -> Vec<Token> {
        text.chars()
            .map(|c| {
                let catcode = if c == ' ' { Catcode::Space } else { Catcode::Other };
                Token::new(Tok::Chr(c, catcode), span)
            })
            .collect()
    }

    /// `\csname` reads with `get_x_token`, so it stops at the `\endcsname`
    /// expansion produces (tex.web § 372). This keeps `\expandafter\endcsname`.
    fn build_csname(&mut self, span: Span) {
        let (name, at, files, spelled) = self.scan_csname_at(span);
        if let Some(names) = spelled {
            names.iter().for_each(|name| crate::analysis::observe::csname(self, name, span));
            let token = self.one_of_spelled(&names, &crate::analysis::machine::one_of_names_text(&names), at);
            return self.unread(token);
        }
        // A name built from unknown text is known by the text around it.
        let name = match name {
            Ok(name) => name,
            Err((prefix, suffix, class, number)) => {
                let token = self.unknown_name_token(&prefix, &suffix, class, number, at);
                return self.unread(token);
            }
        };
        // One unknown digit makes one of ten names, an unknown character
        // of a number one of its characters. The token holds one of their
        // meanings (an undefined one made `\relax`, tex.web § 372).
        if name.contains(|c| crate::engine::tex::unknown_number_chars(c).is_some()) {
            let token = self.one_of_names(&name, at);
            return self.unread(token);
        }
        let sym = self.intern(&name);
        self.last_named_cs = Some(sym);
        crate::analysis::observe::csname(self, &name, span);
        if let Some((from, at)) = self.name_slot.take() {
            crate::analysis::observe::slot(self, &name, from, at);
        }
        let before = self.env.read_parts(sym);
        let register = if let Meaning::Register(kind, _) = self.env.shape(sym) {
            crate::analysis::observe::arg_type(self, at, crate::analysis::roles::Ty::Named(kind));
            true
        } else {
            false
        };
        let relax = Meaning::Primitive(Primitive::Relax);
        if !self.env.is_defined(sym) {
            // A name of a family a loop may have defined (`\a5` after a
            // widened `\a\the\n`) is that definition or `\relax`.
            let binding = self.wild_binding(sym);
            self.env.set(sym, binding, false);
        } else if let Some(b) = self.env.slot(sym)
            && let Some(may) = b.may.as_ref().filter(|may| may.contains(&Meaning::Undefined))
        {
            // Defined on some paths only: on the others it is now `\relax`.
            let mut binding = b.clone();
            let mut meanings: Vec<Meaning> = may.iter().filter(|m| **m != Meaning::Undefined).cloned().collect();
            if !meanings.contains(&relax) {
                meanings.push(relax);
            }
            // Two meanings now, both defined: read as either, never as the
            // one the join kept.
            if meanings.len() > 1 {
                binding.meaning = Meaning::Unknown;
            }
            binding.may = Some(meanings.into());
            self.env.set(sym, binding, false);
        }
        // The token stands where the document wrote part of the name. Only a
        // name whose characters it all wrote is its own.
        if self.own_file(at.file) && !files.iter().all(|&f| self.own_file(f)) {
            self.carried.foreign_names.insert((sym, at));
        }
        self.built_name = Some((sym, at));
        // What it read only decided the `\relax` (or the observation of a register).
        if !register {
            self.env.moot_reads(sym, before);
        }
        self.unread(Token::new(Tok::Cs(sym), at));
    }

    /// An undefined name a family write may have reached
    /// ([`crate::analysis::machine::Wild`]): `\relax` or one of the family's meanings.
    fn wild_binding(&self, sym: Sym) -> Binding {
        let relax = Meaning::Primitive(Primitive::Relax);
        match self.wild.meanings(self.name(sym)) {
            Some(ms) if ms.is_empty() => Binding::builtin(relax),
            Some(mut ms) => {
                if !ms.contains(&relax) {
                    ms.insert(0, relax);
                }
                let mut b = Binding::builtin(Meaning::Unknown);
                b.may = Some(ms.into());
                b
            }
            None => Binding::builtin(Meaning::Unknown),
        }
    }

    /// Token for a `\csname` name with unknown digits: one of the names they
    /// make, each possibly made `\relax`.
    fn one_of_names(&mut self, name: &str, at: Span) -> Token {
        self.one_of_spelled(&number_spellings(name), name, at)
    }

    /// Token `name` for a `\csname` that is one of `candidates`: it holds
    /// one of their meanings, an undefined one made `\relax`.
    fn one_of_spelled(&mut self, candidates: &[String], name: &str, at: Span) -> Token {
        let mut meanings: Vec<Meaning> = Vec::new();
        let mut add = |m: &Meaning| {
            if !meanings.contains(m) {
                meanings.push(m.clone());
            }
        };
        for candidate in candidates {
            let sym = self.intern(candidate);
            let binding = match self.env.meaning(sym) {
                Meaning::Undefined if self.may_be_real(sym) => self.wild_binding(sym),
                // An unknown character makes the name a family: `\relax` or
                // a meaning of a name it may be (tex.web § 372).
                Meaning::Undefined
                    if let Some((prefix, rest)) = candidate.split_once(crate::engine::tex::is_unknown_char) =>
                {
                    let suffix = rest.rsplit_once(crate::engine::tex::is_unknown_char).map_or(rest, |(_, s)| s);
                    let letters = candidate
                        .chars()
                        .filter(|c| crate::engine::tex::is_unknown_char(*c))
                        .all(|c| c == crate::engine::tex::UNKNOWN_LETTER);
                    let gap = if letters { TextClass::LETTER } else { TextClass::ANY };
                    let mut b = Binding::builtin(Meaning::Unknown);
                    b.may = self.family_meanings(prefix, suffix, gap, None).map(|mut ms| {
                        ms.insert(0, Meaning::Primitive(Primitive::Relax));
                        ms.into()
                    });
                    b
                }
                Meaning::Undefined => {
                    if let Some((prefix, suffix)) =
                        name.split_once(|c| crate::engine::tex::unknown_number_chars(c).is_some())
                    {
                        self.wild.add(prefix.to_string(), suffix.to_string(), false, None);
                    }
                    Binding::builtin(Meaning::Primitive(Primitive::Relax))
                }
                m => self.env.slot(sym).cloned().unwrap_or_else(|| Binding::builtin(m)),
            };
            // Undefined on some paths: `\relax` there (tex.web § 372).
            for m in binding.may.as_deref().unwrap_or(std::slice::from_ref(&binding.meaning)) {
                add(if *m == Meaning::Undefined { &Meaning::Primitive(Primitive::Relax) } else { m });
            }
        }
        let sym = self.intern(name);
        let binding = if meanings.len() == 1 {
            Binding::builtin(meanings.pop().expect("one meaning"))
        } else {
            let mut b = Binding::builtin(Meaning::Unknown);
            // The set is exact, not a join. It is kept whole, up to ten meanings.
            if meanings.len() <= 10 && !meanings.contains(&Meaning::Unknown) {
                b.may = Some(meanings.into());
            }
            b
        };
        self.env.set(sym, binding, true);
        Token::new(Tok::Cs(sym), at)
    }

    /// The name `\csname` and `\ifcsname` build: every character token up to
    /// `\endcsname`, read with `get_x_token` (tex.web § 372, etex.ch). The first
    /// unexpandable control sequence ends it, and TeX inserts `\endcsname` there.
    fn scan_csname_text(&mut self, span: Span) -> Option<String> {
        self.scan_csname_at(span).0.ok()
    }

    /// The name, where its first character was written, the files its
    /// characters came from, and the names it is one of. An unknown part
    /// leaves only the text around it.
    fn scan_csname_at(&mut self, span: Span) -> CsnameScan {
        let depth = crate::engine::commands::enter_csname();
        let found = self.scan_csname_chars(span);
        crate::engine::commands::leave_csname(depth);
        found
    }

    fn scan_csname_chars(&mut self, span: Span) -> CsnameScan {
        let mut start = Accum::for_name();
        start.name.as_deref_mut().expect("a name scan").site = span;
        let mut acc = match self.cfg.arm_joins {
            true => self.scan_paths(Unit::Name, start),
            false => {
                let mut acc = start;
                self.scans.push(acc);
                loop {
                    let done = self.name_step();
                    if done || self.halted || self.out.exhausted {
                        break;
                    }
                }
                acc = self.scans.pop().unwrap_or_else(Accum::for_name);
                acc
            }
        };
        // A name that is one of several: a path per name, on which the
        // command goes on. Each replay runs the scan's own choices again,
        // so a site that parted `meaning_set` paths since source was read
        // keeps the name whole: the family the names share.
        let names = acc.name.as_deref().map_or(0, |n| n.names.len());
        let spelled = acc.spelled();
        if names > 1 && self.site_forked(span) >= u32::from(self.limits.meaning_set) {
            if spelled.is_none() {
                acc.name.as_deref_mut().expect("the name scan").collapse();
            }
        } else if names > 1 {
            let chosen = self.split(self.unknown, span, names, |m, arm| {
                let n = acc.name.as_deref_mut().expect("the name scan");
                // A replayed choice may count other arms: then any name.
                match n.keep(arm) {
                    Some(took) => took.iter().for_each(|(sym, kept)| match kept {
                        Narrowed::Texts(kept) => m.refine_may(*sym, kept),
                        Narrowed::Number(num) => {
                            m.refine_value(*sym, Value::from_num(Quantity::Int, *num));
                        }
                    }),
                    None => n.collapse(),
                }
                true
            });
            if !chosen && spelled.is_none() {
                acc.name.as_deref_mut().expect("the name scan").collapse();
            }
        }
        let built = acc.built();
        let n = acc.name.as_deref().cloned().unwrap_or_default();
        if !n.closed {
            let why = n.stopped.map_or_else(
                || "the input ends".to_string(),
                |sym| format!("\\{} ({}) cannot be expanded", self.name(sym), self.env.meaning(sym).kind()),
            );
            // tex.web § 373: `\endcsname` is inserted, the name is what
            // was built, and the token that stopped it is read again.
            self.diagnose(
                Severity::Warning,
                "missing-endcsname",
                span,
                format!("\\csname has no \\endcsname: {why} after `{}`", n.names[0].1),
            );
        }
        // the text the calling file wrote into the name, after what the code put before it
        self.name_slot = n.written_from.zip(n.at);
        (built, n.at.unwrap_or(span), n.files, acc.spelled())
    }

    /// One token of the name a `\csname` builds, on the scan on top of
    /// `scans`: whether the name is complete.
    pub(crate) fn name_step(&mut self) -> bool {
        let Some(t) = self.next_token() else { return true };
        let file_call = self.file_call;
        let acc = self.scans.last_mut().and_then(|a| a.name.as_deref_mut());
        let Some(n) = acc else { return true };
        let site = n.site;
        let cs = match t.tok {
            // A brace after an unknown part: the name is unknown whatever
            // TeX read into it, and what follows the brace is left where
            // it is rather than eaten into the name (containment). The
            // `\endcsname` is taken as inserted here.
            Tok::Chr(_, Catcode::Begin | Catcode::End) if n.names.iter().any(|(prefix, _)| prefix.is_some()) => {
                n.closed = true;
                self.unread(t);
                self.diagnose(
                    Severity::Assumption,
                    "unknown-name-brace",
                    t.span,
                    "a brace after an unknown part of a \\csname name: the name ends there and is unknown".into(),
                );
                return true;
            }
            Tok::Chr(c, cat) if cat != Catcode::Active => {
                n.push(c);
                if !n.files.contains(&t.span.file) {
                    n.files.push(t.span.file);
                }
                // A character the calling file wrote in this call names
                // the place.
                let written = file_call.is_some_and(|(_, call)| {
                    call.file == t.span.file && (t.span.line, t.span.col) >= (call.line, call.col)
                });
                if t.span.line > 0 && (n.at.is_none() || written && !n.at_written) {
                    n.at = Some(t.span);
                    n.at_written = written;
                    if written {
                        n.written_from = Some(n.names[0].1.chars().count() - 1);
                    }
                }
                return false;
            }
            Tok::Param(_) => return false,
            _ => t.cs().or_else(|| self.active_cs(t)),
        };
        let Some(sym) = cs else { return false };
        if matches!(self.env.meaning(sym).prim(), Some(Primitive::Endcsname)) {
            self.scans.last_mut().and_then(|a| a.name.as_deref_mut()).expect("the name scan").closed = true;
            return true;
        }
        // One of several texts, or a name of several meanings: a path
        // per one where the run may part. Read past `limits.loop_entries` times at
        // this `\csname` here, the token is an unknown part of the name: a
        // summary would join the arms into the token again.
        let one = self.one_of_members(t).is_some_and(|texts| texts.len() == 1);
        // Number text of several spellings is a gap of its class: the
        // names it spells are told apart by that class, not a path each.
        let number = {
            let syms = self.typed_syms();
            crate::engine::env::typed!(self, syms).one_of_class(&t).is_some_and(|(c, _)| TextClass::NUMBER.contains(c))
        };
        if (one || !number && !self.loop_capped(site, sym)) && self.split_one_of_at(t, site) {
            return false;
        }
        // Not split: texts of characters keep the name one of their names.
        if let Some(texts) = self.one_of_chars(t) {
            let n = self.scans.last_mut().and_then(|a| a.name.as_deref_mut()).expect("the name scan");
            if n.names.len() * texts.len() <= usize::from(self.limits.meaning_set) {
                n.spell(&texts);
                return false;
            }
        }
        // A path per meaning, each reading the name on with its own: read
        // again, the token would meet the joined meaning once more.
        if matches!(self.env.meaning(sym), Meaning::Unknown) {
            self.split_meaning(sym, t.span);
        }
        // tex.web § 372: the name is spelled from the number's digits. A
        // number in a small interval is each of its values on a path of its
        // own, so each path builds the one name TeX builds.
        if let Some(num) = self.typed_digits_of(sym)
            && num.hi.saturating_sub(num.lo) < i64::from(self.limits.meaning_set)
            && !self.loop_capped(site, sym)
        {
            let count = usize::try_from(num.hi - num.lo + 1).unwrap_or(0);
            if self.split(sym, t.span, count, |m, arm| {
                let v = num.lo + arm as i64;
                let live = m.refine_value(sym, Value::from_num(Quantity::Int, Num::exact(v)));
                m.note_took(sym, Narrowed::Number(Num::exact(v)));
                let digits = m.text_tokens(&v.to_string(), t.span);
                m.unread_all(&digits);
                live
            }) {
                return false;
            }
        }
        // One digit is one character: the name is one of ten.
        if let Some(num) = self.typed_digits_of(sym).filter(|n| n.lo >= 0 && n.hi <= 9) {
            let c = if num.lo > 0 { crate::engine::tex::UNKNOWN_NONZERO } else { crate::engine::tex::UNKNOWN_DIGIT };
            self.unread(Token::new(Tok::Chr(c, Catcode::Other), t.span));
            return false;
        }
        // Unknown text of characters only (typed, no control sequence) is
        // part of the name, as unknown digits are.
        if self.is_unknown_digits(sym)
            || matches!(self.env.meaning(sym), Meaning::Unknown)
            || self.typed_text_of(t).is_some()
        {
            let class = match self.is_unknown_digits(sym) {
                true => TextClass::DIGIT,
                // One of several texts: the class they share.
                false => {
                    let syms = self.typed_syms();
                    let typed = crate::engine::env::typed!(self, syms);
                    let one_of = typed.one_of_class(&t).filter(|(c, _)| !c.meets(TextClass::CS));
                    self.typed_text_of(t).or(one_of).map_or(TextClass::ANY, |(class, _)| class)
                }
            };
            let number = self.typed_digits_of(sym).map(|_| sym);
            self.scans
                .last_mut()
                .and_then(|a| a.name.as_deref_mut())
                .expect("the name scan")
                .unknown_part(class, number);
            return false;
        }
        // The name goes on after it.
        if matches!(self.env.meaning(sym), Meaning::Undefined) {
            self.undefined(sym, t.span, false);
            return false;
        }
        self.unread(t);
        if !self.expandable(sym) || !self.step() {
            self.scans.last_mut().and_then(|a| a.name.as_deref_mut()).expect("the name scan").stopped = Some(sym);
            return true;
        }
        false
    }

    /// A conditional is read one token at a time. `pass_text` skips the untaken
    /// arm and `\else`/`\fi` stay in the stream, so a macro delimited by `\fi`
    /// still sees it (tex.web §§ 489-500). An undecided one runs every arm.
    fn conditional(&mut self, cond: Cond, by: Sym, span: Span, negate: bool) {
        let now = (self.gaps_raised, self.scratch.approximations);
        let gaps = self.scratch.cond_gaps.entry((self.conds.len(), span)).or_insert(now);
        if *gaps != now {
            *gaps = crate::analysis::machine::UNSURE;
        }
        self.command_level = false;
        // `satex controls` asks what a switch governs, which only has an
        // answer if the switch is left undecided.
        let opaque = !self.building_kernel && self.cfg.opaque_conditionals.iter().any(|wanted| {
            crate::analysis::facts::switches_named(&self.out.interner, &self.out.facts.defs, wanted).iter().any(|(n, _)| n == self.name(by))
                // Only the document's own switches. The kernel's and packages' drive
                // code never meant to run both ways.
                || (wanted == crate::project::config::EVERY_SWITCH && self.carried.own_switches.contains(&by) && self.is_switch(by))
        });
        let kind = self.if_type(cond, by, negate);
        let cond = if opaque { Cond::Opaque } else { cond };
        if cond == Cond::Case {
            // tex.web § 498 (`save_cond_ptr`): where this conditional will sit,
            // below any the test itself opens.
            let base = self.conds.len();
            self.testing.push(base);
            self.testing_kind.push(kind);
            self.abs = None;
            self.abs_exact = None;
            self.abs_from = None;
            let selector = self.scan_number();
            let from = self.abs_from.take();
            // An unknown selector whose interval lies in one case range decides
            // it: all negative (`\else`, as -1 selects it) or one value.
            // Otherwise only the arms in its interval are split.
            let range = selector.map(Num::exact).or_else(|| self.abs.take());
            self.abs_exact = None;
            self.testing_kind.pop();
            self.testing.pop();
            let decided = match &range {
                Some(num) if num.hi < 0 => Some(-1),
                Some(num) if num.lo == num.hi => Some(num.lo),
                // All past the last `\or`: the `\else` (tex.web § 509), as `\@alph` of 27..29.
                Some(num) if num.lo > 0 && self.case_arms().is_some_and(|ors| num.lo > ors as i64) => Some(num.lo),
                _ => None,
            };
            return match selector.or(decided) {
                Some(n) => self.case_conditional(n, by, span, base, kind, None),
                None => self.undecided_case(by, span, base, kind, range, from),
            };
        }
        if cond == Cond::IfX {
            self.split_ifx();
        }
        let mut operands = vec![by];
        // tex.web § 498: the conditional is on the stack while its test is
        // read, below any the test starts.
        let base = self.conds.len();
        self.testing.push(base);
        self.testing_kind.push(kind);
        self.narrowing = None;
        let decided = self.eval_condition(cond, &mut operands);
        let narrowing = self.narrowing.take();
        self.testing_kind.pop();
        self.testing.pop();
        // A test read straight from a file depends on what it compares.
        if self.at_top_level() {
            let node = self.force_reference(by, span);
            for sym in operands {
                self.reads_definition_of(node, sym);
            }
        }
        let taken = match (decided, negate) {
            (Some(v), true) => Some(!v),
            (v, _) => v,
        };
        // A conditional left open on request (`satex controls`) needs only what
        // each arm does. A path per arm multiplies paths through every loop
        // testing it. A mode test splits the modes between its arms.
        let refine = self.mode_parts(cond).map(|(yes, no)| if negate { (no, yes) } else { (yes, no) });
        // What the test teaches each arm of the register it read.
        let narrow = narrowing.map(|n| self.narrowed(n, negate));
        match taken {
            Some(holds) => self.enter_arm(holds, by, span, base, kind, None),
            None => {
                let switch = (cond == Cond::Opaque && !opaque).then_some(negate);
                self.undecided(by, span, base, kind, Some((refine, narrow, switch)))
            }
        }
    }

    /// What an undecided test teaches each arm, holding and failing, of
    /// the register it read ([`Machine::narrowing`]).
    pub(crate) fn narrowed(&self, narrowing: Narrowing, negate: bool) -> (Sym, Option<Value>, Option<Value>) {
        let (sym, quantity, num, exact, relation, bound) = narrowing;
        // While a join left the register a set of values or intervals,
        // each arm keeps each member's part that still satisfies the
        // test, not just the hull's (the set lift narrows too).
        let members = self.members_of(sym, exact.as_deref(), num);
        let arm = |holds: bool| {
            let holds = holds != negate;
            let bound = if holds { bound.0 } else { bound.1 };
            if let Some(members) = &members {
                let kept: Vec<Value> = members
                    .iter()
                    .filter_map(|m| m.narrow(relation, bound, holds))
                    .map(|n| Value::from_num(quantity, n))
                    .collect();
                if !kept.is_empty() {
                    return match kept.len() {
                        1 => kept.into_iter().next(),
                        _ => Some(Value::OneOf(kept.into())),
                    };
                }
            }
            num.narrow(relation, bound, holds).map(|n| Value::from_num(quantity, n))
        };
        (sym, arm(true), arm(false))
    }

    /// Macros one text on every path: one definition, or the same tokens
    /// where all that is unknown is typed digits. Such a token is one number
    /// on a path: copies of it are equal, other unknown text need not be.
    fn one_text(&self, p: &Rc<MacroDef>, q: &Rc<MacroDef>) -> bool {
        let one_number = |t: &Token| {
            t.cs().is_none_or(|s| {
                !self.is_unknown_marker(s) || self.name(s).starts_with(crate::engine::scan::TYPED_DIGITS)
            })
        };
        Rc::ptr_eq(p, q) || (p == q && p.replacement_text.iter().all(one_number))
    }

    /// tex.web § 507 for one member meaning of each `\ifx` operand:
    /// `None` where unknown text leaves it open.
    fn ifx_pair(&self, x: &Meaning, y: &Meaning) -> Option<bool> {
        match (x, y) {
            (Meaning::Unknown, _) | (_, Meaning::Unknown) => None,
            // tex.web § 507: undefined equals undefined only.
            (Meaning::Undefined, _) | (_, Meaning::Undefined) => Some(x == y),
            (Meaning::Macro(p), Meaning::Macro(q)) => {
                if self.one_text(p, q) {
                    return Some(true);
                }
                if !self.has_unknown(&p.replacement_text) && !self.has_unknown(&q.replacement_text) {
                    return Some(x == y);
                }
                (!self.texts_may_equal(&p.replacement_text, &q.replacement_text)).then_some(false)
            }
            // A macro is never a character or a primitive.
            (Meaning::Macro(_), _) | (_, Meaning::Macro(_)) => Some(false),
            (Meaning::Char(c, k), Meaning::Char(d, l))
                if k == l && crate::engine::tex::may_equal_unknown_char(*c as u32, *d as u32) =>
            {
                None
            }
            _ => Some(x == y),
        }
    }

    /// `tokens` with typed digits a test narrowed to one number spelled
    /// out: that is the text TeX holds there.
    fn settled<'a>(&self, tokens: &'a [Token]) -> std::borrow::Cow<'a, [Token]> {
        let one = |t: &Token| -> Option<Vec<Token>> {
            if let crate::analysis::machine::explore::Nested::Open(inner) = self.one_of_nested(*t)
                && let [text] = &inner.texts[..]
            {
                return Some(self.settled(text).into_owned());
            }
            let sym = t.cs()?;
            let place = self.typed_slice(sym).is_none_or(|(_, _, i, j)| j == i + 1);
            let n = self.typed_digits_of(sym).filter(|n| place && n.lo == n.hi)?.lo;
            Some(n.to_string().chars().map(|c| Token::new(Tok::Chr(c, Catcode::Other), t.span)).collect())
        };
        if !tokens.iter().any(|t| one(t).is_some()) {
            return std::borrow::Cow::Borrowed(tokens);
        }
        std::borrow::Cow::Owned(tokens.iter().flat_map(|t| one(t).unwrap_or_else(|| vec![*t])).collect())
    }

    /// Whether two texts may be one: unknown parts stand for any text
    /// they allow.
    fn texts_may_equal(&self, p: &[Token], q: &[Token]) -> bool {
        if !self.has_unknown(p) && !self.has_unknown(q) {
            return p.iter().map(|t| t.tok).eq(q.iter().map(|t| t.tok));
        }
        let ((pmin, pmax), (qmin, qmax)) = (self.text_length(p), self.text_length(q));
        !(pmax.is_some_and(|m| m < qmin) || qmax.is_some_and(|m| m < pmin) || self.texts_differ(p, q))
    }

    /// What a test taught the path of `sym`: that it means `meaning`
    /// ([`crate::engine::env::Env::refine`]). The other names of the join the path
    /// came from keep the arms that may mean it.
    pub(crate) fn refine(&mut self, sym: Sym, meaning: Meaning) {
        self.refine_to(sym, &[meaning]);
    }

    /// [`Machine::refine`] to one of `members`.
    pub(crate) fn refine_to(&mut self, sym: Sym, members: &[Meaning]) {
        let keep = self.keep_arms(sym, members);
        self.env.refine_to(sym, members, &keep);
    }

    /// [`Machine::refine_to`], `members` kept as a set even when one
    /// ([`crate::engine::env::Env::refine_may`]).
    pub(crate) fn refine_may(&mut self, sym: Sym, members: &[Meaning]) {
        let keep = self.keep_arms(sym, members);
        self.env.refine_may(sym, members, &keep);
    }

    fn keep_arms(&self, sym: Sym, members: &[Meaning]) -> Vec<bool> {
        self.env.arms(sym).iter().map(|arm| members.iter().any(|m| self.may_mean(arm, m))).collect()
    }

    /// What reading `part` of `x+c` teaches `x`.
    fn refine_from(&mut self, from: Option<From>, part: Num) {
        if let Some((sym, quantity, c)) = from {
            let d = |v: i64| v.saturating_sub(c);
            self.refine_value(sym, Value::from_num(quantity, Num::range(d(part.lo), d(part.hi))));
        }
    }

    /// [`Machine::refine`] for a register's value. Digits `\the` printed
    /// of a count register not written since teach the register alike, so
    /// what a join paired with it follows ([`Machine::register_digits`]).
    /// `false` where the path already excludes `value` (⊥): it is dead.
    pub(crate) fn refine_value(&mut self, sym: Sym, value: Value) -> bool {
        // An interval meets the one the path holds, which may exclude 0.
        let now = self.env.slot(sym).and_then(|b| b.value.num());
        let value = match (&value, now) {
            (Value::Num { quantity, num }, Some((q, n))) if q == *quantity => match num.meet(&n) {
                Some(m) => Value::from_num(*quantity, m),
                None => return false,
            },
            _ => value,
        };
        let keep: Vec<bool> =
            self.env.arms(sym).iter().map(|arm| arm.as_ref().is_none_or(|b| self.may_be(&b.value, &value))).collect();
        self.env.refine_value(sym, value.clone(), &keep);
        if let Some(&(reg, stamp)) = self.scratch.digits_of_reg.get(&sym)
            && self.env.stamp_of(reg) == stamp
        {
            self.refine_value(reg, value.clone());
        }
        // The whole of a one-place number: what it is, the number is.
        if let Some((whole, 1, 0, 1)) = self.typed_slice(sym) {
            self.refine_value(whole, value);
        }
        true
    }

    /// Whether an arm's binding may mean `to`, as `\ifx` decides: no
    /// binding is undefined.
    fn may_mean(&self, arm: &Option<crate::engine::env::Binding>, to: &Meaning) -> bool {
        let Some(arm) = arm else { return !matches!(to, Meaning::Macro(_)) };
        let members = arm.may.as_deref().unwrap_or(std::slice::from_ref(&arm.meaning));
        members.iter().any(|m| self.ifx_pair(m, to) != Some(false))
    }

    /// Whether value `arm` may be `to`.
    fn may_be(&self, arm: &Value, to: &Value) -> bool {
        match (arm, to) {
            (Value::OneOf(ms), v) => ms.iter().any(|m| self.may_be(m, v)),
            (v, Value::OneOf(ts)) => ts.iter().any(|t| self.may_be(v, t)),
            (Value::Toks(x), Value::Toks(y)) => self.texts_may_equal(x, y),
            (Value::Int(x), Value::Int(y)) => x == y,
            (Value::Dimen(x), Value::Dimen(y)) => x == y,
            _ => true,
        }
    }

    /// The meanings the first token of typed unknown text `sym` may have,
    /// one per kind of token its class holds (tex.web § 507 compares one
    /// token): `\\ifx` against `\\bgroup` then knows letters are no brace.
    /// `None` for other names, text that may be empty or hold control
    /// sequences, and a class whose tokens have one meaning already.
    pub(crate) fn typed_meanings(&self, sym: Sym) -> Option<Rc<[Meaning]>> {
        use crate::engine::tex::{TextClass as C, UNKNOWN_DIGIT, UNKNOWN_LETTER, UNKNOWN_OTHER};
        let (class, one, cs) = crate::engine::env::Typed::parse_name(self.name(sym))?;
        if !one || !cs.is_empty() || class.meets(C::CS) || class.one_char().is_some() {
            return None;
        }
        let (letter, other) = match class.hex() {
            true => (crate::engine::tex::UNKNOWN_HEX_LETTER, crate::engine::tex::UNKNOWN_HEX_OTHER),
            false => (UNKNOWN_LETTER, UNKNOWN_OTHER),
        };
        let kinds: [(C, &[Meaning]); 6] = [
            (C::DIGIT, &[Meaning::Char(UNKNOWN_DIGIT, Catcode::Other)]),
            (
                C::SIGN,
                &[
                    Meaning::Char('+', Catcode::Other),
                    Meaning::Char('-', Catcode::Other),
                    Meaning::Char('.', Catcode::Other),
                    Meaning::Char(',', Catcode::Other),
                ],
            ),
            (C::LETTER, &[Meaning::Char(letter, Catcode::Letter)]),
            // Other categories too, active characters among them.
            (C::OTHER, &[Meaning::Char(other, Catcode::Other), Meaning::Unknown]),
            (C::SPACE, &[Meaning::Char(' ', Catcode::Space)]),
            (C::BRACE, &[Meaning::Char('{', Catcode::Begin), Meaning::Char('}', Catcode::End)]),
        ];
        Some(kinds.into_iter().filter(|(k, _)| class.meets(*k)).flat_map(|(_, ms)| ms.iter().cloned()).collect())
    }

    /// The meanings a name may have: its members, or its one meaning.
    /// Read untracked: the test records what of each meaning it reads.
    fn ifx_members(&mut self, t: Token) -> Vec<Meaning> {
        let sym = t.cs().or_else(|| self.active_cs(t));
        self.untracked(|m| match sym.and_then(|s| m.env.slot(s)?.may.clone().or_else(|| m.typed_meanings(s))) {
            Some(may) => may.to_vec(),
            None => vec![match (t.tok, sym) {
                (Tok::Chr(c, cat), None) if cat != Catcode::Active => Meaning::Char(c, cat),
                (_, Some(sym)) => m.env.meaning(sym),
                _ => Meaning::Unknown,
            }],
        })
    }

    /// Split `\ifx` on operands with multiple meanings, comparing each separately.
    fn split_ifx(&mut self) {
        let Some(a) = self.next_token() else { return };
        let marked = self.read_noexpanded(a);
        // One of several texts: the operand is that text's first token, on
        // a path per text.
        if !marked && self.split_one_of(a) {
            return self.split_ifx();
        }
        let b = self.next_token();
        let b_marked = b.is_some_and(|b| self.read_noexpanded(b));
        // A list library code tests against an empty macro: per body
        // ([`Machine::spread_joined_body`]), as LaTeX's list loops need. The
        // document's own test stays undecided, its text read per arm.
        if let Some(b) = b.filter(|b| !self.own_file(a.span.file) && !self.own_file(b.span.file)) {
            let empty = |m: &Self, t: Token| {
                t.cs().is_some_and(|s| {
                    m.env
                        .meaning(s)
                        .as_macro()
                        .is_some_and(|d| d.replacement_text.is_empty() && d.parameter_text.items.is_empty())
                })
            };
            // Only two macros can have a body to spread: what tells a
            // macro from the rest is all this reads of them.
            let macro_ = |m: &Self, t: Token| t.cs().is_some_and(|s| m.env.shape(s).as_macro().is_some());
            if macro_(self, a) && macro_(self, b) {
                if empty(self, b) {
                    self.spread_joined_body(a);
                } else if empty(self, a) {
                    self.spread_joined_body(b);
                }
            }
        }
        let split_b = b.is_some_and(|b| self.split_one_of(b));
        // A look-ahead TeX does not make: both operands go back as they
        // were read, behind their markers.
        let back = |m: &mut Self, t: Token, marked: bool| {
            if marked { m.unread_noexpanded(t) } else { m.unread(t) }
        };
        if let Some(b) = b
            && !split_b
        {
            back(self, b, b_marked);
        }
        back(self, a, marked);
        if split_b {
            return self.split_ifx();
        }
        // Members that all compare alike decide the test: no path each.
        if let Some(b) = b.filter(|_| !marked) {
            let (xs, ys) = (self.ifx_members(a), self.ifx_members(b));
            let answers: Option<Vec<bool>> =
                xs.iter().flat_map(|x| ys.iter().map(move |y| (x, y))).map(|(x, y)| self.ifx_pair(x, y)).collect();
            if (xs.len() > 1 || ys.len() > 1) && answers.and_then(|a| alike(a.into_iter())).is_some() {
                return;
            }
            // Several meanings against one: a path per answer, not per member.
            for (t, other) in [(a, &ys), (b, &xs)] {
                let sym = t.cs().or_else(|| self.active_cs(t));
                if let (Some(sym), [y]) = (sym, &other[..])
                    && self.split_meaning_by(sym, t.span, |m, x| m.ifx_pair(x, y))
                {
                    return;
                }
            }
        }
        for t in std::iter::once(a).chain(b) {
            if let Some(sym) = t.cs().or_else(|| self.active_cs(t)) {
                self.split_meaning(sym, t.span);
            }
        }
    }

    /// e-TeX's `\currentiftype` of a conditional (etex.ch: `cur_if + 1`,
    /// negated after `\unless`). `None` where satex models several alike.
    fn if_type(&mut self, cond: Cond, by: Sym, negate: bool) -> Option<i8> {
        let code = match cond {
            Cond::Chars => 1,
            Cond::Catcodes => 2,
            Cond::Num => 3,
            Cond::Dim => 4,
            Cond::Odd => 5,
            Cond::VMode => 6,
            Cond::HMode => 7,
            Cond::MathMode => 8,
            Cond::InnerMode => 9,
            Cond::Box => match self.name(self.env.identity(by)) {
                "ifvoid" => 10,
                "ifhbox" => 11,
                "ifvbox" => 12,
                _ => return None,
            },
            Cond::IfX => 13,
            Cond::Eof => 14,
            Cond::True => 15,
            Cond::False => 16,
            Cond::Case => 17,
            Cond::Defined => 18,
            Cond::Csname => 19,
            Cond::FontChar => 20,
            Cond::InCsname => 21,
            Cond::Primitive => 22,
            Cond::AbsNum => 23,
            Cond::AbsDim => 24,
            Cond::Opaque => return None,
        };
        Some(if negate { -code } else { code })
    }

    /// Undecided `\ifcase`: a path per selector in range. Negative values
    /// select `\else` (tex.web § 509).
    fn undecided_case(
        &mut self,
        by: Sym,
        span: Span,
        base: usize,
        kind: Option<i8>,
        range: Option<Num>,
        from: Option<From>,
    ) {
        let on = self.force_reference(by, span);
        self.record_with(Step::Condition, by, span, || Some("undecided"));
        self.note_conditional(by, span, None);
        self.note_test_end(span);
        let (lo, hi) = range.map_or((0, i64::MAX), |n| (n.lo.max(-1), n.hi));
        // A path per arm the selector may reach: the values past the last
        // `\or` (or below 0) all take the same one.
        let ors = self.case_arms();
        let selectors: Option<Vec<i64>> = ors.map(|ors| {
            let last = ors as i64;
            let mut values: Vec<i64> = (lo.max(0)..=hi.min(last)).collect();
            if lo < 0 || hi > last {
                values.push(if lo < 0 { -1 } else { last + 1 });
            }
            values
        });
        // Arms of one character each (`\alphalph`'s letters) are one path: the
        // arm is one token, one of the characters the selector may pick, and
        // the conditional stays open behind it until its `\fi`, as TeX leaves
        // it (l3int's `\exp_after:wN \exp_after:wN \if_case:w` expands the
        // closer next). Other arms (commands, an empty arm, several
        // characters) stay paths: a token for them would take one place where
        // TeX has none or several.
        let ors_of = |values: &[i64]| ors.map_or(i64::MAX, |o| o as i64).min(values.iter().copied().max().unwrap_or(0));
        let mut selectors = selectors;
        if let Some(values) = &selectors
            && let Some((read, arms)) = self.character_arms(values)
        {
            let (text, rest): (Vec<_>, Vec<_>) =
                arms.into_iter().partition(|(_, t)| t.as_ref().is_some_and(|t| t.len() == 1));
            if rest.is_empty() || text.len() > 1 {
                let joined = self.branch(by, 1 + rest.len(), span);
                match joined {
                    Some(0) => {
                        if let (Some(range), false) = (range, self.scratch.assumed_arm) {
                            // the hull of the values whose arm is text: past the
                            // last `\or` a value stands for all values there
                            let lo = text.iter().map(|(v, _)| *v).min().unwrap_or(range.lo);
                            let hi = text.iter().map(|(v, _)| *v).max().unwrap_or(range.hi);
                            let lo = if lo < 0 { range.lo } else { lo };
                            let hi = if hi > ors_of(values) { range.hi } else { hi };
                            self.refine_from(from, Num::range(lo.max(range.lo), hi.min(range.hi)));
                        }
                        let mut texts: Vec<Rc<[Token]>> = Vec::new();
                        for t in text.into_iter().filter_map(|(_, t)| t) {
                            if !texts.contains(&t) {
                                texts.push(t);
                            }
                        }
                        let token = self.one_of(texts, span);
                        let fi = *read.last().expect("read through `\\fi`");
                        let frame = CondFrame { limit: CondLimit::Fi, dep: false, at: span, kind, many: false };
                        let at = base.min(self.conds.len());
                        Rc::make_mut(&mut self.conds).insert(at, frame);
                        self.unread(fi);
                        return self.unread(token);
                    }
                    Some(_) | None => {
                        self.unread_all(&read);
                        if joined.is_none() {
                            return self.widen_conditional(by, span, base);
                        }
                    }
                }
                // a path for an arm of commands: its value alone
                let arm = joined.expect("taken") - 1;
                selectors = Some(vec![rest[arm].0]);
            } else {
                self.unread_all(&read);
            }
        }
        let arms = selectors.as_ref().map_or(usize::MAX, Vec::len);
        let Some(arm) = self.branch(by, arms, span) else {
            return self.widen_conditional(by, span, base);
        };
        let n = match &selectors {
            Some(values) => values.get(arm).copied(),
            None => lo.checked_add(arm as i64).filter(|&n| n <= hi),
        };
        // Each arm narrows the selector's register to the values it takes.
        if let (Some(n), Some(range), Some(last), false) = (n, range, ors.map(|o| o as i64), self.scratch.assumed_arm) {
            let part = match (n, lo < 0, hi > last) {
                (0.., _, _) if n <= last => Num::exact(n),
                (_, true, false) => Num::range(range.lo, -1),
                (_, false, true) => Num::range(last + 1, range.hi),
                _ => range,
            };
            self.refine_from(from, part);
        }
        match n {
            Some(n) => self.case_conditional(n, by, span, base, kind, Some(on)),
            None => self.no_arm(),
        }
    }

    /// How many `\or`s the `\ifcase` about to be read has at its own level
    /// (tex.web § 509), read without expansion and put back. `None` when a
    /// name of unknown meaning may be a conditional, or no `\fi` is found.
    fn case_arms(&mut self) -> Option<usize> {
        let mut read: Vec<Token> = Vec::new();
        let (mut nesting, mut ors) = (crate::analysis::machine::CondDepth::default(), 0usize);
        let found = loop {
            if read.len() >= self.cfg.limits.conditional_tokens {
                break false;
            }
            let Some(t) = self.next_token() else { break false };
            read.push(t);
            let Some(sym) = t.cs().or_else(|| self.active_cs(t)) else { continue };
            match self.env.meaning(sym) {
                Meaning::Unknown => break false,
                m => match nesting.feed(m.prim()) {
                    Some(Primitive::Fi) => break true,
                    Some(Primitive::Or) => ors += 1,
                    _ => {}
                },
            }
        };
        self.unread_all(&read);
        found.then_some(ors)
    }

    /// Per value of `values` the text of the `\ifcase` arm it selects (-1 or
    /// past the last `\or`: the `\else` arm, empty without one), `None` for
    /// an arm holding more than letters, other characters and spaces: an arm
    /// of text only can assign, define or test nothing, its whole effect is
    /// its text. Read through `\fi` and returned with the tokens read, which
    /// the caller puts back where it does not join. `None` when a name of
    /// unknown meaning (which may be a conditional) or no `\fi` is met.
    #[allow(clippy::type_complexity)]
    fn character_arms(&mut self, values: &[i64]) -> Option<(Vec<Token>, Vec<(i64, Option<Rc<[Token]>>)>)> {
        let (mut read, mut arms) = (Vec::new(), vec![Some(Vec::new())]);
        let (mut nesting, mut other) = (crate::analysis::machine::CondDepth::default(), None::<usize>);
        let found = loop {
            if read.len() >= self.cfg.limits.conditional_tokens {
                break false;
            }
            let Some(t) = self.next_token() else { break false };
            read.push(t);
            let arm = arms.last_mut().expect("one arm");
            let sym = match t.tok {
                Tok::Chr(_, Catcode::Letter | Catcode::Other | Catcode::Space) => {
                    if let Some(text) = arm {
                        text.push(t);
                    }
                    continue;
                }
                Tok::Cs(sym) => Some(sym),
                _ => self.active_cs(t),
            };
            let meaning = sym.map_or(Meaning::Unknown, |sym| self.env.meaning(sym));
            if sym.is_some() && matches!(meaning, Meaning::Unknown) {
                break false;
            }
            match nesting.feed(meaning.prim()) {
                Some(Primitive::Fi) => break true,
                Some(Primitive::Or) if other.is_none() => arms.push(Some(Vec::new())),
                Some(Primitive::Else) if other.is_none() => {
                    other = Some(arms.len());
                    arms.push(Some(Vec::new()));
                }
                Some(_) => break false,
                None => *arm = None,
            }
        };
        if !found {
            self.unread_all(&read);
            return None;
        }
        let ors = other.unwrap_or(arms.len());
        let texts = values
            .iter()
            .map(|&v| {
                let at = usize::try_from(v).ok().filter(|&v| v < ors).or(other);
                let text = match at {
                    Some(at) => arms[at].as_ref().map(|t| Rc::<[Token]>::from(t.as_slice())),
                    None => Some(Rc::from([])),
                };
                (v, text)
            })
            .collect();
        Some((read, texts))
    }

    /// When a skip crosses into another file (SEMANTICS.md § 14): one path
    /// ends the conditional, the other skips through nested levels to `\else`.
    fn skip_crossing(&mut self, nested: u8, to_fi: bool, by: Sym, span: Span) {
        self.command_level = false;
        self.split(by, span, 2, |m, arm| match arm {
            0 => true,
            1 => {
                let mut open = nested;
                while let Some((end, _)) = m.pass_text(to_fi, span, m.conds.len()) {
                    match end {
                        Primitive::Fi if open == 0 => break,
                        Primitive::Fi => open -= 1,
                        _ if open > 0 => {}
                        _ => {
                            let frame =
                                CondFrame { limit: CondLimit::Fi, dep: false, at: span, kind: None, many: false };
                            Rc::make_mut(&mut m.conds).push(frame);
                            break;
                        }
                    }
                }
                true
            }
            _ => false,
        });
    }

    /// Undecided condition: each arm is a path learning modes and intervals.
    pub fn undecided(&mut self, by: Sym, span: Span, base: usize, kind: Option<i8>, learn: Option<Learn>) {
        let on = self.force_reference(by, span);
        self.record_with(Step::Condition, by, span, || Some("undecided"));
        self.note_conditional(by, span, None);
        self.note_test_end(span);
        let blind = std::mem::take(&mut self.scratch.blind_box);
        let Some(arm) = self.branch(by, 2, span) else {
            return self.widen_conditional(by, span, base);
        };
        self.blind |= blind;
        let holds = arm == 0;
        if let Some((modes, narrow, switch)) = learn {
            // The switch is `\iftrue` where the test holds: names a join
            // paired with it follow ([`crate::engine::env::Corr`]).
            if let Some(negate) = switch {
                let cond = if holds != negate { Cond::True } else { Cond::False };
                self.refine_to(by, &[Meaning::Primitive(Primitive::If(cond))]);
            }
            if let Some((yes, no)) = modes {
                self.mode = if holds { yes } else { no };
            }
            // An arm taken by assumption learns no value from the test: no path took the other.
            if let Some((sym, yes, no)) = narrow.filter(|_| !self.scratch.assumed_arm)
                && let Some(value) = if holds { yes } else { no }
            {
                self.refine_value(sym, value);
            }
        }
        self.enter_arm(holds, by, span, base, kind, Some(on));
    }

    /// Enter the arm a condition selected (tex.web § 498). `base` is the
    /// stack depth when the test began (tex.web § 500).
    pub fn enter_arm(
        &mut self,
        holds: bool,
        by: Sym,
        span: Span,
        base: usize,
        kind: Option<i8>,
        on: Option<crate::engine::env::NodeId>,
    ) {
        let base = base.min(self.conds.len());
        let dep = on.is_some();
        let open = |m: &mut Self, limit: CondLimit, at: usize| {
            if let Some(on) = on {
                let dep = ControlDep { on, taken: holds };
                Rc::make_mut(&mut m.cds).push(dep);
                m.parted_by.get_or_insert(dep);
            }
            Rc::make_mut(&mut m.conds).insert(at, CondFrame { limit, dep, at: span, kind, many: false });
        };
        let compared = self.compared.take();
        let outcome =
            |taken: &str| Some(compared.as_ref().map_or_else(|| taken.to_string(), |c| format!("{c}: {taken}")));
        if holds {
            self.record_with(Step::Branch, by, span, || outcome("true"));
            self.note_conditional(by, span, Some(Some(0)));
            return open(self, CondLimit::Else, base);
        }
        self.record_with(Step::Branch, by, span, || outcome("false"));
        match self.pass_outer(false, span, base) {
            Some((Primitive::Else | Primitive::Or, mark)) => {
                self.note_conditional(by, span, Some(Some(1)));
                self.note_cond_mark(span, mark, false);
                let at = self.conds.len();
                open(self, CondLimit::Fi, at)
            }
            found => {
                self.note_conditional(by, span, Some(None));
                // No arm to open, yet the path parted here all the same:
                // text it sets is this arm's, as the other's is that one's.
                if let Some(on) = on {
                    self.parted_by.get_or_insert(ControlDep { on, taken: false });
                }
                if let Some((_, mark)) = found {
                    self.note_cond_mark(span, mark, true);
                }
                self.close_conditional(span)
            }
        }
    }

    /// Past the choices one command may make, an undecided conditional
    /// widens: both arms are skipped to its `\fi`, what their code may do
    /// is done ([`Machine::may_run`]), and it gives unknown text, so no
    /// path is dropped.
    fn widen_conditional(&mut self, by: Sym, span: Span, base: usize) {
        // Refused because its site was cut: the expansion goes as a whole.
        if self.cutting() || self.scan_stop.is_some() {
            return;
        }
        // In a scan of text the scan ends as a whole in unknown text: its arms
        // would run code past the `\fi` on text no arm made.
        if let Some(j) = self.scans.iter().rposition(|a| a.text) {
            let message = format!(
                "\\{} could not be decided past the choices one command may make. The expansion it is in is taken as unknown text",
                self.name(by)
            );
            self.diagnose(Severity::Assumption, "undecided-condition", span, message);
            self.record_with(Step::Branch, by, span, || Some("widened"));
            self.scan_stop = Some(j);
            return;
        }
        let message = format!(
            "\\{} could not be decided past the choices one command may make. It is taken as unknown text",
            self.name(by)
        );
        self.diagnose(Severity::Assumption, "undecided-condition", span, message);
        self.record_with(Step::Branch, by, span, || Some("widened"));
        let outer = self.skip_log.replace(Vec::new());
        self.pass_outer(true, span, base);
        let skipped = std::mem::replace(&mut self.skip_log, outer).unwrap_or_default();
        if let Some(log) = &mut self.skip_log {
            log.extend_from_slice(&skipped);
        }
        let mut skipped = skipped;
        let past = self.read_past_fi(&skipped);
        let arms: Vec<Vec<Token>> = self.arms(&skipped).into_iter().map(|arm| [arm, &past].concat()).collect();
        skipped.extend(past);
        self.may_run(by, &[], &[&skipped], span);
        // arms of plain characters (`\__int_to_Letter:n`'s) leave text of their class; code leaves any text
        let plain = arms.iter().flatten().all(|t| t.cs().is_none());
        if self.scanning > 0 {
            self.scan_undecided = true;
            // Code in an arm may end the number: what it leaves follows the scan.
            self.scratch.scan_left |= !plain;
        } else if plain {
            let texts: Vec<&[Token]> = arms.iter().map(Vec::as_slice).collect();
            let left = self.unknown_text(Unk::Of(&texts), span);
            self.unread(left);
        } else {
            self.unread_unknown(span);
        }
    }

    /// The arms of skipped conditional text: split at its own `\else` and
    /// `\or`, the closing `\fi` left out.
    fn arms<'t>(&self, skipped: &'t [Token]) -> Vec<&'t [Token]> {
        let Some((_, body)) = skipped.split_last() else { return Vec::new() };
        let mut arms = Vec::new();
        let (mut depth, mut start) = (crate::analysis::machine::CondDepth::default(), 0);
        for (i, &t) in body.iter().enumerate() {
            if depth.feed(self.cond_prim(t)).is_some() {
                arms.push(&body[start..i]);
                start = i + 1;
            }
        }
        arms.push(&body[start..]);
        arms
    }

    /// The tokens past a widened conditional's `\fi` its arms read as
    /// arguments (`\expandafter\@firstoftwo\else…\fi{A}{B}`,
    /// `\@gobbletwo\fi{…}\fi`): read here, so none of them runs as code.
    /// Nothing when an arm's reach is not known or the arms would leave
    /// different conditionals or groups open.
    fn read_past_fi(&mut self, skipped: &[Token]) -> Vec<Token> {
        let Some(&fi) = skipped.last() else { return Vec::new() };
        let arms = self.arms(skipped);
        let mut ahead = Vec::new();
        let mut reaches = Vec::new();
        let last = arms.len() - 1;
        for (k, arm) in arms.into_iter().enumerate() {
            match self.arm_reach(arm, k == last, fi, &mut ahead) {
                Some(n) => reaches.push(n),
                None => {
                    self.unread_all(&ahead);
                    return Vec::new();
                }
            }
        }
        let (lo, hi) = (reaches.iter().min().copied().unwrap_or(0), reaches.iter().max().copied().unwrap_or(0));
        if !self.balanced(&ahead[lo..hi]) {
            self.unread_all(&ahead);
            return Vec::new();
        }
        let rest = ahead.split_off(hi);
        self.unread_all(&rest);
        ahead
    }

    /// How many tokens past the `\fi` the macro ending `arm` reads, read
    /// into `ahead` as far as needed. With no `\expandafter` before it, the
    /// macro of the `last` arm reads the `\fi` too, and the next `\fi`
    /// ends the conditional. One ending an earlier arm reads the `\else`:
    /// not known.
    fn arm_reach(&mut self, arm: &[Token], last: bool, fi: Token, ahead: &mut Vec<Token>) -> Option<usize> {
        let Some(Meaning::Macro(m)) = arm.last().and_then(Token::cs).map(|cs| self.env.meaning(cs)) else {
            return Some(0);
        };
        if m.arity() == 0 || m.arg_spec.is_some() {
            return Some(0);
        }
        let params = m.parameter_text.clone();
        let expanded = arm.len() >= 2 && self.is_expandafter(arm[arm.len() - 2]);
        if params.brace_end || !expanded && !last {
            return None;
        }
        let (unknown, limit) = (self.unknown, self.cfg.limits.held_tokens);
        let mut get = |i: usize| -> Option<Token> {
            let i = match (expanded, i) {
                (false, 0) => return Some(fi),
                (false, i) => i - 1,
                (true, i) => i,
            };
            while ahead.len() <= i && ahead.len() < limit {
                ahead.push(self.next_token()?);
            }
            let t = *ahead.get(i)?;
            let opaque =
                t.tok == Tok::Cs(unknown) || matches!(t.tok, Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c));
            (!opaque).then_some(t)
        };
        let read = reach(&params, &mut get)?;
        if expanded {
            return Some(read);
        }
        let next = get(read)?;
        (self.cond_prim(next) == Some(Primitive::Fi)).then_some(read)
    }

    fn is_expandafter(&self, t: Token) -> bool {
        t.cs().is_some_and(|cs| matches!(self.env.meaning(cs).prim(), Some(Primitive::ExpandAfter)))
    }

    /// Whether `text` leaves conditionals and groups as it found them, on
    /// every text a token of it stands for: a one-of token with a member
    /// that closes a conditional (`\fi` read with a rest that may be empty)
    /// is no data to read past.
    fn balanced(&self, text: &[Token]) -> bool {
        use crate::analysis::machine::explore::Nested;
        let (mut conds, mut braces) = (crate::analysis::machine::CondDepth::default(), 0i64);
        for &t in text {
            let whole = match self.one_of_nested(t) {
                Nested::No | Nested::Again => true,
                Nested::Deep => false,
                Nested::Open(inner) => inner.texts.iter().all(|m| self.balanced(m)),
            };
            if !whole || conds.feed(self.cond_prim(t)).is_some() {
                return false;
            }
            braces += i64::from(t.is_cat(Catcode::Begin)) - i64::from(t.is_cat(Catcode::End));
            if braces < 0 {
                return false;
            }
        }
        conds.0 == 0 && braces == 0
    }

    /// `\ifcase`: skip to the selected arm, or run them all when the number
    /// is not known (tex.web § 509).
    fn case_conditional(
        &mut self,
        n: i64,
        by: Sym,
        span: Span,
        base: usize,
        kind: Option<i8>,
        on: Option<crate::engine::env::NodeId>,
    ) {
        self.record_with(Step::Branch, by, span, || Some(format!("case {n}")));
        let mut remaining = if n < 0 { i64::MAX } else { n };
        let base = base.min(self.conds.len());
        let mut marks = Vec::new();
        let limit = loop {
            if remaining == 0 {
                break Some(CondLimit::Or);
            }
            // tex.web § 509: the selector's own test may leave a conditional open.
            match self.pass_outer(false, span, base) {
                Some((Primitive::Or, mark)) => {
                    remaining -= 1;
                    marks.push((mark, false));
                }
                // Past the last arm every selector is the same path.
                Some(_) | None if on.is_some() && remaining > 1 && n >= 0 => return self.no_arm(),
                Some((Primitive::Else, mark)) => {
                    marks.push((mark, false));
                    break Some(CondLimit::Fi);
                }
                found => {
                    marks.extend(found.map(|(_, mark)| (mark, true)));
                    break None;
                }
            }
        };
        let arms = marks.iter().filter(|(_, fi)| !fi).count() as u32;
        self.note_conditional(by, span, Some(limit.map(|_| arms)));
        for (mark, fi) in marks {
            self.note_cond_mark(span, mark, fi);
        }
        let Some(limit) = limit else { return };
        // tex.web § 509 ends with `change_if_limit(or_code, save_cond_ptr)`:
        // the frame belongs below the ones the test left open.
        if let Some(on) = on {
            crate::push_shared(&mut self.cds, ControlDep { on, taken: n == 0 });
        }
        Rc::make_mut(&mut self.conds).insert(base, CondFrame { limit, dep: on.is_some(), at: span, kind, many: false });
    }

    /// tex.web § 510: an `\else`, `\or` or `\fi` met while its own test is read
    /// (`\ifnum…>20\else`) waits. An unredefinable `\relax` ends the test first.
    fn insert_relax(&mut self, by: Sym, span: Span) {
        let relax = self.intern(&format!("{}relax", crate::engine::tex::FROZEN));
        self.env.set(relax, Binding::builtin(Meaning::Primitive(Primitive::Relax)), true);
        self.unread(Token::new(Tok::Cs(by), span));
        self.unread(Token::new(Tok::Cs(relax), span));
    }

    /// tex.web § 1100: an output routine of a document that compiles
    /// closes only the conditionals it opened. Library code that would
    /// close one opened before it runs on approximated values: the path
    /// is no run of the document.
    fn closes_before_output(&mut self, span: Span) -> bool {
        let Some(opened) =
            self.env.nests().flatten().find(|n| n.code == Some(crate::engine::mode::group::OUTPUT)).map(|n| n.conds)
        else {
            return false;
        };
        if self.conds.len() > opened as usize
            || self.own_file(span.file)
            || !self.cfg.compiles()
            || self.probe.is_some()
        {
            return false;
        }
        self.dropping = Some("the output routine closes a conditional opened before it".into());
        self.dropping_possible = false;
        true
    }

    /// `\else` and `\or`: the taken arm is over.
    fn conditional_else(&mut self, span: Span) {
        self.unfold_conditional(span);
        if self.closes_before_output(span) {
            return;
        }
        if let Some(frame) = self.conds.last() {
            self.note_cond_mark(frame.at, span, false);
        }
        match Rc::make_mut(&mut self.conds).last_mut() {
            None => {
                // tex.web § 510: "Extra \else", ignored.
                self.diagnose(Severity::Warning, "extra-else", span, "\\else or \\or outside a conditional".into())
            }
            Some(frame) => {
                let at = frame.at;
                if let Some((_, fi)) = self.pass_text(true, at, self.conds.len() - 1) {
                    self.note_cond_mark(at, fi, true);
                }
                self.pop_conditional();
            }
        }
    }

    /// The innermost conditional stands for any number of them and a
    /// closer meets it: a path where it is one of them, and one where there
    /// are none. Where no more paths may part, the one below joins it when
    /// alike, so one path covers both.
    fn unfold_conditional(&mut self, span: Span) {
        if !self.conds.last().is_some_and(|c| c.many) {
            return;
        }
        let by = self.unknown;
        let unfold = |m: &mut Self, arm: usize| {
            let conds = Rc::make_mut(&mut m.conds);
            match arm {
                0 => conds.push(CondFrame { many: false, dep: false, ..conds.last().expect("checked").clone() }),
                _ => {
                    if conds.pop().is_some_and(|c| c.dep) {
                        Rc::make_mut(&mut m.cds).pop();
                    }
                }
            }
            true
        };
        if self.split(by, span, 2, unfold) {
            return;
        }
        let n = self.conds.len();
        let alike = n >= 2 && {
            let (a, b) = (&self.conds[n - 2], &self.conds[n - 1]);
            (a.limit, a.at, a.kind) == (b.limit, b.at, b.kind)
        };
        if alike {
            unfold(self, 1);
            Rc::make_mut(&mut self.conds).last_mut().expect("alike").many = true;
        } else {
            self.diagnose(
                Severity::Assumption,
                "unbalanced-path",
                span,
                "a closer met any number of open conditionals and no more paths could part. It is assumed to be one of them"
                    .into(),
            );
        }
        unfold(self, 0);
    }

    /// `\fi` ends the level.
    pub(crate) fn conditional_fi(&mut self, span: Span) {
        self.unfold_conditional(span);
        if self.closes_before_output(span) {
            return;
        }
        if self.conds.is_empty() {
            // tex.web § 510: "Extra \fi", ignored.
            self.diagnose(Severity::Warning, "extra-fi", span, "\\fi outside a conditional".into());
            return;
        }
        if let Some(frame) = self.conds.last() {
            self.note_cond_mark(frame.at, span, true);
        }
        self.pop_conditional();
    }

    pub(crate) fn pop_conditional(&mut self) {
        if let Some(frame) = Rc::make_mut(&mut self.conds).pop() {
            self.close_conditional(frame.at);
            if frame.dep {
                Rc::make_mut(&mut self.cds).pop();
            }
        }
    }

    /// A conditional over several lines of a file is one construct, from
    /// the `\if…` to its `\fi`.
    fn close_conditional(&mut self, at: Span) {
        self.scratch.cond_gaps.remove(&(self.conds.len(), at));
        self.fi_mark = Some((at, self.conds.len(), false));
        if let Some(line) = self.source_extent(at) {
            self.out.graph.note_extent(at, line);
        }
    }

    /// One operand of `\if` or `\ifcat`: the next token, expanded, as a
    /// (character, category) pair. A control sequence is no character
    /// (tex.web § 506). `\ifcat\noexpand~\noexpand#1` tests for active.
    fn if_operand(&mut self) -> Option<Operands> {
        use crate::analysis::machine::classes::CONTROL_SEQUENCE;
        let one = |o: (u32, u8)| Some((vec![vec![o]], None));
        // tex.web § 506: a token behind a `\noexpand` marker is taken as it
        // stands, an active character as that character, a name by each
        // meaning it may have.
        let unexpanded = |m: &mut Self, token: Token| match token.tok {
            Tok::Chr(c, cat) => one((c as u32, cat as u8)),
            Tok::Cs(inner) => Some((vec![m.meaning_operands(inner, true)], None)),
            _ => one(CONTROL_SEQUENCE),
        };
        loop {
            let token = self.next_token()?;
            let noexpanded = self.read_noexpanded(token);
            if self.split_empty_pending(token, noexpanded) {
                continue;
            }
            if let Some(operands) = self.abstract_operands(token, noexpanded) {
                return Some(operands);
            }
            if noexpanded {
                return unexpanded(self, token);
            }
            // tex.web § 506: an active character that is not behind a
            // `\noexpand` is taken by its meaning, as a control sequence is.
            let Some(sym) = token.cs().or_else(|| self.active_cs(token)) else {
                return one(match token.tok {
                    Tok::Chr(c, cat) => (c as u32, cat as u8),
                    _ => CONTROL_SEQUENCE,
                });
            };
            match self.env.meaning(sym) {
                // One of several meanings: the operands they give, when
                // none expands.
                Meaning::Unknown => return Some((vec![self.meaning_operands(sym, false)], None)),
                Meaning::Primitive(Primitive::NoExpand) => {
                    let next = self.noexpanded_next()?;
                    if let Some(operands) = self.abstract_operands(next, true) {
                        return Some(operands);
                    }
                    return unexpanded(self, next);
                }
                // `\let\bgroup={` makes the control sequence that character.
                Meaning::Char(c, cat) => return one((c as u32, cat as u8)),
                meaning if self.expandable_meaning(&meaning) => {
                    self.unread(token);
                    if !self.step() {
                        return None;
                    }
                }
                _ => return one(CONTROL_SEQUENCE),
            }
        }
    }

    /// The `\if` operands of `sym`, one per meaning a join left it: unknown
    /// where a meaning is not known, or expands and no `\noexpand` makes
    /// it `\relax` (tex.web § 506).
    fn meaning_operands(&mut self, sym: Sym, noexpanded: bool) -> Vec<(u32, u8)> {
        use crate::analysis::machine::classes::CONTROL_SEQUENCE;
        let operand = |m: &Self, x: &Meaning| match x {
            Meaning::Char(c, cat) => Some((*c as u32, *cat as u8)),
            Meaning::Unknown => None,
            x if !noexpanded && (*x == Meaning::Undefined || m.expandable_meaning(x)) => None,
            _ => Some(CONTROL_SEQUENCE),
        };
        let all = match self.env.meaning(sym) {
            Meaning::Unknown => {
                self.approximated = true;
                let may = self.env.slot(sym).and_then(|b| b.may.clone());
                may.and_then(|may| may.iter().map(|x| operand(self, x)).collect())
            }
            x => operand(self, &x).map(|o| vec![o]),
        };
        all.unwrap_or(vec![UNKNOWN_OPERAND])
    }

    /// The operands of an abstract token `t` ([`Machine::token_class`]):
    /// what its first token may be, the rest of a one-of text put back.
    /// `None` for a concrete token; an unknown operand where its first
    /// token is not known without expanding it.
    fn abstract_operands(&mut self, t: Token, noexpanded: bool) -> Option<Operands> {
        let sym = t.cs()?;
        let one_of = self.one_of_members(t);
        if one_of.is_none() && !self.is_unknown_marker(sym) {
            return None;
        }
        self.approximated = true;
        let unknown = Some((vec![vec![UNKNOWN_OPERAND]], None));
        let Some(texts) = one_of else {
            return self.class_operands(t, noexpanded).map(|o| (vec![o], Some(t))).or(unknown);
        };

        // Per text, from its first token.
        let members: Option<Vec<Vec<(u32, u8)>>> =
            texts.iter().map(|x| self.class_operands(*x.first()?, noexpanded)).collect();
        let Some(members) = members else { return unknown };
        self.unread_rests(&texts, t.span);
        Some((members, Some(t)))
    }

    /// What a test of typed digits `t` against the character `c` teaches
    /// its arms: digits begin with `0` only where the number is 0, with
    /// `-` where it is negative, and one digit is the number itself.
    fn digit_narrowing(&self, t: Token, c: char) -> Option<Narrowing> {
        let sym = t.cs()?;
        let num = self.typed_digits_of(sym)?;
        // A slice past a number's first place may start with any digit.
        let first = self.typed_slice(sym).is_none_or(|(.., i, _)| i == 0);
        let digit = num.lo >= 0 && num.hi <= 9;
        let (relation, bound) = match c {
            '0' if first || digit => ('=', 0),
            '-' if first => ('<', 0),
            '1'..='9' if digit => ('=', i64::from(c as u8 - b'0')),
            _ => return None,
        };
        Some((sym, crate::engine::value::Quantity::Int, num, None, relation, (bound, bound)))
    }

    /// A path per answer of a test that `t`'s texts decide apart: `true`
    /// on the first. `None` when no more paths may part here.
    fn split_answer(&mut self, t: Token) -> Option<bool> {
        let mut first = false;
        self.split(t.cs()?, t.span, 2, |_, arm| {
            first = arm == 0;
            true
        })
        .then_some(first)
    }

    /// A one-of token `t` with an empty text, read where one token is
    /// taken: two paths, one where it is empty, one where it is one of
    /// the other texts, put back. `false` for any other token, or when
    /// no more paths may part.
    fn split_empty(&mut self, t: Token) -> bool {
        if let Some((class, false)) = self.typed_text_of(t) {
            return self.split_rest(t, class);
        }
        let Some(texts) = self.one_of_members(t) else { return false };
        if !texts.iter().any(|x| x.is_empty()) {
            return false;
        }
        let groups: Vec<Vec<usize>> =
            [true, false].map(|empty| (0..texts.len()).filter(|&i| texts[i].is_empty() == empty).collect()).into();
        let full: Vec<Rc<[Token]>> = texts.into_iter().filter(|x| !x.is_empty()).collect();
        self.split_one_of_groups(t, t.span, &groups, |m, arm| {
            let text: Rc<[Token]> = match (arm, &full[..]) {
                (0, _) | (_, []) => Rc::from([]),
                (_, [one]) => one.clone(),
                (_, texts) => Rc::from([m.one_of(texts.to_vec(), t.span)]),
            };
            m.narrow_one_of_copies(t, &text);
            m.unread_all(&text);
            true
        })
    }

    /// A typed rest `t` that may be empty, read where one token is taken:
    /// a path where it is empty and one where it is not, its copies still
    /// to be read narrowed alike (condition refinement).
    pub(crate) fn split_rest(&mut self, t: Token, class: crate::engine::tex::TextClass) -> bool {
        let Some(sym) = t.cs() else { return false };
        let full = self.unknown_text(Unk::Class(class, true, self.text_len(t), &[]), t.span);
        self.split(sym, t.span, 2, |m, arm| {
            let to = (arm == 1).then_some(full);
            m.narrow_pending(t, to.as_slice(), false);
            if let Some(full) = to {
                m.unread(full);
            }
            true
        })
    }

    /// [`Machine::split_empty`] for an `\if` operand read with expansion.
    fn split_empty_pending(&mut self, t: Token, noexpanded: bool) -> bool {
        !noexpanded && self.split_empty(t)
    }

    /// The rests of one-of texts whose first token was read: the rest
    /// they share, or one token for either rest.
    fn unread_rests(&mut self, texts: &[Rc<[Token]>], span: Span) {
        let rests: Vec<Rc<[Token]>> = texts.iter().map(|x| Rc::from(&x[1.min(x.len())..])).collect();
        let first = &rests[0];
        if rests.iter().all(|r| r.iter().map(|t| t.tok).eq(first.iter().map(|t| t.tok))) {
            let first = first.clone();
            self.unread_all(&first);
        } else {
            let token = self.one_of(rests, span);
            self.unread(token);
        }
    }

    /// One operand of `\ifx`: the token, and for a one-of token
    /// ([`Machine::one_of`]) the first token of each text, the rests
    /// put back. An empty text's first token is the one after it.
    fn ifx_operand(&mut self) -> Option<(Token, Option<Vec<Token>>)> {
        let mut t = self.next_token()?;
        if self.split_empty(t) {
            t = self.next_token()?;
        }
        let Some(mut texts) = self.one_of_members(t) else { return Some((t, None)) };
        if texts.iter().any(|x| x.is_empty()) {
            let Some(n) = self.next_token() else { return Some((t, None)) };
            texts = texts.iter().map(|x| x.iter().copied().chain([n]).collect()).collect();
        }
        let firsts = texts.iter().map(|x| x[0]).collect();
        self.unread_rests(&texts, t.span);
        Some((t, Some(firsts)))
    }

    /// `operands` collects the names the test compares.  tex.web § 495
    /// pushes the conditional before its test is read, so
    /// `\currentiflevel` counts it while the test runs.
    pub fn eval_condition(&mut self, cond: Cond, operands: &mut Vec<Sym>) -> Option<bool> {
        let depth = crate::engine::commands::enter_test();
        let result = self.eval_test(cond, operands);
        crate::engine::commands::leave_test(depth);
        result
    }

    fn eval_test(&mut self, cond: Cond, operands: &mut Vec<Sym>) -> Option<bool> {
        match cond {
            Cond::True => Some(true),
            Cond::False => Some(false),
            Cond::Eof => {
                let stream = four_bit(self.scan_number()?);
                if self.stream_at_end(stream).is_none() {
                    let by = self.intern("ifeof");
                    self.pin_stream(Some(stream), by, None);
                }
                self.stream_at_end(stream)
            }
            // tex.web § 505: a register no `\setbox` has filled is void.
            Cond::Box => {
                let n = self.scan_box_number()?;
                let state = self.box_state(n);
                if state == crate::engine::mode::BoxState::Unknown {
                    self.scratch.blind_box = true;
                    return None;
                }
                Some(match self.name(self.env.identity(operands[0])) {
                    "ifvoid" => state == crate::engine::mode::BoxState::Void,
                    "ifhbox" => state == crate::engine::mode::BoxState::HBox,
                    _ => state == crate::engine::mode::BoxState::VBox,
                })
            }
            Cond::FontChar | Cond::InCsname | Cond::Primitive => self.eval_extra_condition(cond),
            // tex.web § 501; see [`crate::engine::mode`].
            Cond::VMode | Cond::HMode | Cond::InnerMode | Cond::MathMode => self.mode_test(cond),
            Cond::Opaque => None,
            Cond::Dim | Cond::AbsDim => {
                self.abs_from = None;
                let a = self.scan_dimen();
                let xs = a.map(Num::exact).or_else(|| self.abs.take());
                self.abs_exact = None;
                let from = self.abs_from.take();
                let relation = self.scan_relation();
                let b = self.scan_dimen();
                let ys = b.map(Num::exact).or_else(|| self.abs.take());
                self.abs_exact = None;
                let from_b = self.abs_from.take();
                let ((xs, _, a, from), (ys, _, b, from_b)) =
                    absolute(cond == Cond::AbsDim, [(xs, None, a, from), (ys, None, b, from_b)]);
                self.decide_numbers(xs, None, relation, ys, None, (a, b), (from, from_b))
            }
            // A number read from a register a join left one of a few
            // values is compared member by member: the test is decided
            // when every member decides it alike.
            Cond::Num | Cond::Odd | Cond::AbsNum => {
                self.abs_from = None;
                self.abs_odd = None;
                let a = self.scan_number();
                // A side the recorded load knows as an expression over its leaves: the test's
                // outcome is kept as a guard on them, not their exact values.
                let scanned = |m: &mut Self, n: Option<i64>| {
                    n.filter(|_| cond == Cond::Num).and_then(|n| m.scanned_kept(RegKind::Count, &Value::Int(n)))
                };
                let kept_a = scanned(self, a);
                let odd = self.abs_odd.take();
                let xs = a.map(Num::exact).or_else(|| self.abs.take());
                let from = self.abs_from.take();
                // A register (or sub-expression) a join left one of a few
                // exact values keeps them, the set lift for the decision
                // below.
                let xs_exact = a.map(|n| vec![n]).or_else(|| self.abs_exact.take());
                if cond == Cond::Odd {
                    let exact = xs_exact.as_ref().and_then(|xs| {
                        let mut odds = xs.iter().map(|n| n % 2 != 0);
                        let first = odds.next()?;
                        odds.all(|o| o == first).then_some(first)
                    });
                    return exact.or_else(|| xs?.odd()).or(odd);
                }
                let relation = self.scan_relation();
                let b = self.scan_number();
                let ys = b.map(Num::exact).or_else(|| self.abs.take());
                let from_b = self.abs_from.take();
                let ys_exact = b.map(|n| vec![n]).or_else(|| self.abs_exact.take());
                if self.cfg.trace {
                    let shown = |n: Option<i64>, set: &Option<Num>| {
                        n.map_or_else(|| set.map_or("?".into(), |x| format!("{}..{}", x.lo, x.hi)), |n| n.to_string())
                    };
                    self.compared = Some(format!("{} {} {}", shown(a, &xs), relation.unwrap_or('?'), shown(b, &ys)));
                }
                let kept_b = scanned(self, b);
                let ((xs, xs_exact, a, from), (ys, ys_exact, b, from_b)) =
                    absolute(cond == Cond::AbsNum, [(xs, xs_exact, a, from), (ys, ys_exact, b, from_b)]);
                let decided = self.decide_numbers(xs, xs_exact, relation, ys, ys_exact, (a, b), (from, from_b));
                if kept_a.is_some() || kept_b.is_some() {
                    use crate::engine::env::Expr;
                    let side = |kept: Option<crate::engine::env::Scanned>, n: Option<i64>| {
                        kept.map(|k| k.expr).or_else(|| n.map(|n| Rc::new(Expr::Const(n))))
                    };
                    let exprs = [kept_a.as_ref().map(|k| k.expr.clone()), kept_b.as_ref().map(|k| k.expr.clone())];
                    match (side(kept_a, a), relation, side(kept_b, b), decided) {
                        (Some(x), Some(relation), Some(y), Some(out)) if self.env.symbolic() => {
                            self.env.guard((x, relation, y, out));
                        }
                        _ => {
                            for e in exprs.into_iter().flatten() {
                                self.env.settle_amb(&crate::engine::env::Amb::Int(e));
                            }
                        }
                    }
                }
                decided
            }
            Cond::IfX => {
                // Read untracked: what of each meaning counts as read is
                // decided below. An operand that stands for one of several
                // texts is that text on a path per text (tex.web § 507
                // compares one token), so the test is decided per member.
                let (a, firsts_a) = self.ifx_operand()?;
                let ma = self.untracked(|m| m.ifx_meaning(a));
                let (b, firsts_b) = self.ifx_operand()?;
                let mb = self.untracked(|m| m.ifx_meaning(b));
                // One name compared with itself, both expandable or both not:
                // one meaning, whatever it is.
                if a.tok == b.tok
                    && firsts_a.is_none()
                    && firsts_b.is_none()
                    && matches!(ma, Meaning::Primitive(Primitive::DontExpand))
                        == matches!(mb, Meaning::Primitive(Primitive::DontExpand))
                    && a.cs().or_else(|| self.active_cs(a)).is_some_and(|s| !self.is_unknown_marker(s))
                {
                    return Some(true);
                }
                // A macro compared with anything else differs whatever its
                // text: only that it is a macro is read.
                if let Some(watch) = &mut self.probe {
                    watch.compared(a, &mb);
                    watch.compared(b, &ma);
                }
                let one_macro = ma.as_macro().is_some() != mb.as_macro().is_some();
                let kind =
                    if one_macro { crate::engine::env::ReadKind::Shape } else { crate::engine::env::ReadKind::Meaning };
                for t in [a, b] {
                    let sym = t.cs().or_else(|| self.active_cs(t));
                    if let Some(sym) = sym {
                        self.env.note_read(sym, kind);
                    }
                    operands.extend(sym);
                }
                // A macro with unknown text in it may equal another macro.
                let vague = |m: &Meaning, me: &Self| {
                    !one_macro && m.as_macro().is_some_and(|m| me.has_unknown(&m.replacement_text))
                };
                let same_macro = matches!((&ma, &mb), (Meaning::Macro(x), Meaning::Macro(y)) if self.one_text(x, y));
                // Macros whose texts cannot be as long as each other, or begin
                // alike, differ whatever their unknown parts stand for.
                let bodies_differ = match (&ma, &mb) {
                    (Meaning::Macro(x), Meaning::Macro(y)) => {
                        let ((xmin, xmax), (ymin, ymax)) =
                            (self.text_length(&x.replacement_text), self.text_length(&y.replacement_text));
                        xmax.is_some_and(|m| m < ymin)
                            || ymax.is_some_and(|m| m < xmin)
                            || self.texts_differ(&x.replacement_text, &y.replacement_text)
                    }
                    _ => false,
                };
                let null = Meaning::Primitive(Primitive::FontIdent(0));
                let font_open = (self.font_may_be_null(&ma) && (mb == null || self.font_may_be_null(&mb)))
                    || (self.font_may_be_null(&mb) && ma == null);
                let (sa, sb) = (a.cs().or_else(|| self.active_cs(a)), b.cs().or_else(|| self.active_cs(b)));
                // A character whose code is unknown equals a character of its
                // category only perhaps, and nothing else.
                // Digits typed with their interval begin with a digit the
                // interval allows, and never with `-`.
                let typed_differ = |t: Token, m: &Meaning, me: &Self| -> bool {
                    let Some(num) = t.cs().and_then(|sym| me.typed_digits_of(sym)) else { return false };
                    // Typed digits are other characters, a digit or `-` first.
                    match m {
                        Meaning::Char(c, Catcode::Other) if *c == '-' || c.is_ascii_digit() => {
                            (*c == '-' && num.lo >= 0)
                                || (c.is_ascii_digit()
                                    && num.lo >= 0
                                    && !crate::engine::scan::first_digits(num).contains(c))
                        }
                        Meaning::Char(c, _) => !crate::engine::tex::is_unknown_char(*c),
                        _ => false,
                    }
                };
                let char_open = matches!((&ma, &mb), (Meaning::Char(x, k), Meaning::Char(y, l))
                    if k == l && crate::engine::tex::may_equal_unknown_char(*x as u32, *y as u32))
                    && !typed_differ(a, &mb, self)
                    && !typed_differ(b, &ma, self);
                // Typed digits against `0` or `-`: the arms learn the number
                // is zero or not, negative or not.
                if char_open {
                    let typed = |t: Token, m: &Meaning| Some((t.cs()?, self.typed_digits_of(t.cs()?)?, m.clone()));
                    // One digit known exactly is that character.
                    let same = |t: Token, m: &Meaning| {
                        typed(t, m).is_some_and(|(_, n, m)| {
                            n.lo == n.hi
                                && (0..=9).contains(&n.lo)
                                && m == Meaning::Char(char::from(b'0' + n.lo as u8), Catcode::Other)
                        })
                    };
                    if same(a, &mb) || same(b, &ma) {
                        return Some(true);
                    }
                    let digit = |t: Token, m: &Meaning, me: &Self| match m {
                        Meaning::Char(c, Catcode::Other) => me.digit_narrowing(t, *c),
                        _ => None,
                    };
                    self.narrowing = digit(a, &mb, self).or_else(|| digit(b, &ma, self));
                }
                // A name that holds one of several meanings is compared
                // member by member: decided when they all agree.
                let members = |m: &Meaning, sym: Option<Sym>, me: &Self| -> Vec<Meaning> {
                    match (m, sym.and_then(|s| me.env.slot(s)?.may.clone().or_else(|| me.typed_meanings(s)))) {
                        // Also a name with a meaning that may be undefined.
                        (_, Some(may)) => may.to_vec(),
                        // An undefined name a family write may have made
                        // `\relax` or given a meaning.
                        (Meaning::Undefined, None) if sym.is_some_and(|s| me.may_be_defined(s)) => {
                            let b = me.wild_binding(sym.expect("a name"));
                            let mut all = vec![Meaning::Undefined];
                            all.extend(b.may.as_deref().map_or(vec![b.meaning.clone()], <[Meaning]>::to_vec));
                            all
                        }
                        _ => vec![m.clone()],
                    }
                };
                // A one-of token is the first tokens of its texts.
                let firsts = |me: &mut Self, firsts: Option<Vec<Token>>, m: &Meaning, sym: Option<Sym>| match firsts {
                    Some(ts) => {
                        let mut out: Vec<Meaning> = Vec::new();
                        for t in ts {
                            let m = me.meaning_of(t);
                            if !out.contains(&m) {
                                out.push(m);
                            }
                        }
                        out
                    }
                    None => members(m, sym, me),
                };
                let (texts_a, texts_b) = (firsts_a.is_some(), firsts_b.is_some());
                let texts = texts_a || texts_b;
                let (xs, ys) = (firsts(self, firsts_a, &ma, sa), firsts(self, firsts_b, &mb, sb));
                if texts || xs.len() > 1 || ys.len() > 1 {
                    let pair = |x: &Meaning, y: &Meaning, me: &Self| me.ifx_pair(x, y);
                    let answers: Option<Vec<bool>> =
                        xs.iter().flat_map(|x| ys.iter().map(move |y| (x, y))).map(|(x, y)| pair(x, y, self)).collect();
                    if let Some(answer) = answers.and_then(|a| alike(a.into_iter())) {
                        return Some(answer);
                    }
                    // Texts that each decide it, some one way and some the
                    // other: a path per answer.
                    let decides = |xs: &[Meaning], ys: &[Meaning], me: &Self| {
                        xs.iter().all(|x| {
                            ys.iter()
                                .map(|y| pair(x, y, me))
                                .collect::<Option<Vec<bool>>>()
                                .and_then(|a| alike(a.into_iter()))
                                .is_some()
                        })
                    };
                    let parts = [(texts_a, a, decides(&xs, &ys, self)), (texts_b, b, decides(&ys, &xs, self))];
                    return parts.into_iter().find(|p| p.0 && p.2).and_then(|(_, t, _)| self.split_answer(t));
                }
                if matches!(ma, Meaning::Unknown)
                    || matches!(mb, Meaning::Unknown)
                    || font_open
                    || char_open
                    || (!same_macro && !bodies_differ && (vague(&ma, self) || vague(&mb, self)))
                {
                    None
                } else if let (Meaning::Primitive(p), true) = (&ma, ma == mb)
                    && *p != Primitive::DontExpand
                    && primitive_name(self.out.plugins.engine, *p).is_none()
                {
                    // Primitives satex models alike are still different
                    // primitives (tex.web § 507 compares `chr` codes).
                    let p = *p;
                    let engine = self.out.plugins.engine;
                    let original = |m: &mut Self, t: Token| {
                        t.cs()
                            .or_else(|| m.active_cs(t))
                            .map(|sym| m.env.identity(sym))
                            .filter(|&sym| is_primitive_named(engine, m.name(sym), p))
                    };
                    match (original(self, a), original(self, b)) {
                        (Some(x), Some(y)) => Some(x == y),
                        _ => Some(true),
                    }
                } else {
                    Some(ma == mb)
                }
            }
            Cond::Defined => {
                let t = self.next_token()?;
                let sym = t.cs().or_else(|| self.active_cs(t));
                operands.extend(sym);
                if sym == Some(self.unknown) {
                    return None;
                }
                // A name `\csname` built from unknown text is defined while
                // the meaning it gave the name holds: `\relax` where it can
                // spell no defined name (tex.web § 372), or one assigned since.
                if let Some(sym) = sym.filter(|&s| self.is_unknown_name(s)) {
                    let built = self.name(sym).contains(crate::analysis::machine::is_gap);
                    return self.env.slot(sym).filter(|b| built && b.may.is_none()).and_then(|b| match b.meaning {
                        Meaning::Unknown | Meaning::Undefined => None,
                        _ => Some(true),
                    });
                }
                self.decide_defined(sym?, t.span)
            }
            Cond::Csname => {
                let at = self.peek().map(|t| t.span).unwrap_or_default();
                let name = self.scan_csname_text(at)?;
                crate::analysis::observe::read_name(self, &name);
                let sym = self.intern(&name);
                self.last_named_cs = Some(sym);
                operands.push(sym);
                self.decide_defined(sym, at)
            }
            Cond::Chars | Cond::Catcodes => {
                // Operands that may be several tokens are decided pair by
                // pair: true when all agree, false when none can.
                let (a, ta) = self.if_operand()?;
                let (b, tb) = self.if_operand()?;
                let by_code = cond == Cond::Chars;
                let (fa, fb) = (a.concat(), b.concat());
                let digit = |t: Option<Token>, other: &[(u32, u8)], m: &Self| match other {
                    [(c, 12)] => m.digit_narrowing(t?, char::from_u32(*c)?),
                    _ => None,
                };
                self.narrowing = digit(ta, &fb, self).or_else(|| digit(tb, &fa, self));
                if fa.contains(&UNKNOWN_OPERAND) || fb.contains(&UNKNOWN_OPERAND) {
                    return None;
                }
                if let Some(answer) = crate::analysis::machine::decide(&fa, &fb, by_code) {
                    return Some(answer);
                }
                // Texts that each decide it, some one way and some the
                // other: a path per answer.
                let decides = |xs: &[Vec<(u32, u8)>], ys: &[(u32, u8)]| {
                    xs.iter().all(|x| crate::analysis::machine::decide(x, ys, by_code).is_some())
                };
                let parts = [(ta, decides(&a, &fb)), (tb, decides(&b, &fa))];
                parts.into_iter().find_map(|(t, d)| t.filter(|_| d)).and_then(|t| self.split_answer(t))
            }
            Cond::Case => None,
        }
    }

    /// Whether `sym` is defined, for `\ifdefined` and `\ifcsname`: a name
    /// a join left one of several meanings is defined when every one of
    /// them is, undefined when none is; where that differs, a path each
    /// with the name narrowed to its answer; `None` where no path may part.
    fn decide_defined(&mut self, sym: Sym, span: Span) -> Option<bool> {
        if let Some(may) = self.env.slot(sym).and_then(|b| b.may.clone()) {
            self.env.note_read(sym, crate::engine::env::ReadKind::Defined);
            let defined = alike(may.iter().map(|m| !matches!(m, Meaning::Undefined)));
            let defined = defined.or_else(|| {
                let split = !self.may_be_defined(sym)
                    && self.split_meaning_by(sym, span, |_, m| Some(!matches!(m, Meaning::Undefined)));
                split.then(|| self.env.is_defined(sym))
            });
            return defined.filter(|defined| *defined || !self.may_be_defined(sym));
        }
        Some(self.env.is_defined(sym)).filter(|defined| *defined || !self.may_be_defined(sym))
    }

    /// The meaning `\ifx` compares: tex.web § 358 reads a token behind a
    /// `\noexpand` marker as `relax` with `no_expand_flag` when it is
    /// expandable, a meaning no other token has.
    fn ifx_meaning(&mut self, token: Token) -> Meaning {
        let meaning = match self.meaning_of(token) {
            Meaning::Macro(m) => match self.settled(&m.replacement_text) {
                std::borrow::Cow::Owned(text) => Meaning::Macro(Rc::new(crate::engine::tex::MacroDef {
                    replacement_text: text.into(),
                    ..(*m).clone()
                })),
                std::borrow::Cow::Borrowed(_) => Meaning::Macro(m),
            },
            meaning => meaning,
        };
        if self.read_noexpanded(token) && self.relax_when_noexpanded(&meaning) {
            return Meaning::Primitive(Primitive::DontExpand);
        }
        meaning
    }

    fn meaning_of(&mut self, token: Token) -> Meaning {
        if let [Token { tok: Tok::Chr(c, cat), .. }] = self.settled(&[token])[..] {
            return Meaning::Char(c, cat);
        }
        match token.tok {
            Tok::Cs(sym) => self.env.meaning(sym),
            Tok::Chr(c, Catcode::Active) => {
                let sym = self.active_sym(c);
                self.env.meaning(sym)
            }
            Tok::Chr(c, cat) => Meaning::Char(c, cat),
            Tok::Param(_) => Meaning::Unknown,
        }
    }

    /// tex.web § 503: the relation is read with `get_x_token`, so
    /// `\ifnum\ifcase1 \or1 \fi>0` reaches the `>` past the `\fi`. A missing
    /// one is `=`. Unfollowed text may be any of the three, leaving it undecided.
    fn scan_relation(&mut self) -> Option<char> {
        if let Some(relation) = self.scan_relation_x() {
            return Some(relation);
        }
        let unknown = self.peek().and_then(|t| t.cs()).is_some_and(|sym| self.is_unknown_marker(sym));
        (!unknown).then_some('=')
    }

    /// ⟨number⟩ (tex.web § 440); see [`crate::engine::scan`].
    pub fn scan_number(&mut self) -> Option<i64> {
        self.scanning_value(Self::scan_int)
    }

    /// A box register's number (tex.web § 1079).
    pub(crate) fn scan_box_number(&mut self) -> Option<i64> {
        self.scratch.box_number = true;
        let n = self.scan_number();
        self.scratch.box_number = false;
        n
    }

    /// Run a value scan; a condition it could not decide leaves the value
    /// unknown (see [`Machine::scanning`]).
    pub(crate) fn scanning_value<T>(&mut self, scan: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let outer = std::mem::take(&mut self.scan_undecided);
        let outer_left = std::mem::take(&mut self.scratch.scan_left);
        self.scanning += 1;
        let value = scan(self);
        self.scanning -= 1;
        let (undecided, left) = (self.scan_undecided, std::mem::replace(&mut self.scratch.scan_left, outer_left));
        // The enclosing scan learns of it; past the outermost, the value said it.
        self.scan_undecided = (outer || undecided) && self.scanning > 0;
        if undecided {
            // What a register read under an undecided condition held is
            // not the only thing the value may be.
            self.abs = None;
            self.abs_exact = None;
            if left {
                self.unread_unknown(self.position_span());
            }
            None
        } else {
            value
        }
    }

    /// ⟨glue⟩ or ⟨muglue⟩ (tex.web § 461); see [`crate::engine::scan`].
    pub fn scan_glue(&mut self, mu: bool) -> Option<Glue> {
        self.scan_glue_hull(mu).glue()
    }

    /// ⟨glue⟩ as one interval per component, any where not followed.
    pub fn scan_glue_hull(&mut self, mu: bool) -> crate::engine::value::GlueHull {
        self.scanning_value(|m| m.scan_glue_spec(mu)).unwrap_or_else(crate::engine::value::GlueHull::full)
    }

    /// ⟨dimen⟩ in scaled points (tex.web § 448); see [`crate::engine::scan`].
    pub fn scan_dimen(&mut self) -> Option<i64> {
        self.scanning_value(Self::scan_dimension)
    }

    /// tex.web § 1243 (`alter_aux`): `\spacefactor` and `\prevdepth` may be
    /// set only where their list is.  In another mode the engine reports an
    /// illegal case and scans nothing, so the `=⟨value⟩` is left in the
    /// input and becomes material.  `false` says the assignment does not
    /// happen and its operand is not read.
    fn owner_is_here(&mut self, named: Sym, span: Span) -> bool {
        let Some(Owned::List { modes, .. }) = crate::engine::builtins::owned(self.name(named)) else {
            return true;
        };
        match self.mode.test(modes) {
            Some(true) => true,
            Some(false) => {
                let name = self.name(named).to_string();
                let modes = modes.names().join(" or ");
                self.diagnose(
                    Severity::Warning,
                    "wrong-mode",
                    span,
                    format!("\\{name} can only be set in {modes} mode. This assignment does nothing"),
                );
                false
            }
            // Unknown mode: the engine may have taken the value or left it to
            // start a paragraph. Read the operand to stay in step and widen the
            // mode. Reads go through [`Machine::owned_value`], unknown meanwhile.
            None => {
                self.widen_mode(true);
                true
            }
        }
    }

    /// What a quantity the list or page builder owns reads as, which is not
    /// what was assigned. `None` leaves it unknown.
    fn owned_value(&mut self, owned: Owned, named: Sym) -> Option<Value> {
        use crate::engine::mode::Modes;
        match owned {
            Owned::List { modes, .. } => match self.mode.test(modes) {
                // tex.web § 418: "Improper \spacefactor" and "Improper
                // \prevdepth" read as zero, and as an integer under `\the`.
                Some(false) => {
                    let (message, span) = (format!("Improper \\{}", self.name(named)), self.position_span());
                    self.diagnose(Severity::Warning, "wrong-mode", span, message);
                    Some(Value::Int(0))
                }
                // The horizontal list carries its own space factor as it
                // sets characters.
                Some(true) if modes == Modes::ANY_HORIZONTAL => {
                    self.natural.and_then(|n| n.space_factor).map(Value::Int)
                }
                // `\prevdepth`: the list's own, as its last box set it (tex.web § 679), else as
                // held under the parameter's own name, which `ignore_depth` makes fresh per list
                Some(true) => match self.natural.map(|n| n.prev_depth) {
                    Some(Some(d)) => Some(d.value()),
                    Some(None) => Some(Value::Dimen(crate::engine::builtins::IGNORE_DEPTH)),
                    None => Some(self.env.value(named)),
                },
                None => None,
            },
            // tex.web § 986: while the page is empty the page builder has
            // not frozen its dimensions, so the read is the empty page's
            // whatever was assigned.
            Owned::PageSoFar { empty } if self.page_empty() => Some(Value::Dimen(empty)),
            // § 987: then the goal is `\vsize`, less what inserts took
            // (§ 1009), and the total no more than what reached the list
            // since the last page.
            Owned::PageSoFar { .. } => {
                use crate::engine::mode::Dim;
                // §§ 421, 1245: an assignment reads back until the page
                // builder moves material (§ 1004).
                if let Some(v) = self.page_assigned(named).filter(|v| !matches!(v, Value::Int(_))) {
                    return (v != Value::Unknown).then_some(v);
                }
                let v = self.dimen_parameter("vsize").known()?;
                let built = self.engine_slot_int("page", "page.built") == Some(1);
                let inserts = self.engine_slot_int("page", "page.inserts") != Some(0);
                match self.name(named) {
                    // An unknown flag reads as not built and as inserted:
                    // each only widens the goal toward what it may be.
                    "pagegoal" => Some(
                        Dim::range(
                            if inserts { -crate::engine::value::MAX_DIMEN } else { v },
                            if built { v } else { crate::engine::value::MAX_DIMEN },
                        )
                        .value(),
                    ),
                    // The length moved to the page (§§ 1003-1004): without
                    // the last depth, the glue the page discarded and the
                    // glue and kerns that wait; with the `\topskip` glue
                    // (§ 1001), unless its first box was not followed.
                    "pagetotal" => {
                        let l = self.page_length();
                        // Paths that disagree on what waits: no more than the length.
                        let l = self.page_wait().map_or(Dim::exact(0).join(l), |w| w.unwrap_or(l));
                        let first = self.natural.and_then(|n| n.first);
                        let top = if first.is_some() { 0 } else { self.glue_parameter("topskip")?.width.max(0) };
                        (!l.is_any()).then(|| l.extended_by(Dim::range(0, top)).value())
                    }
                    _ => None,
                }
            }
        }
    }

    /// A read of an abstract number leaves its interval, and, while a join
    /// left it one of a few exact values, those (the set lift), to the test
    /// that reads it, as a register does.
    fn read_abstract(&mut self, value: Value) -> Option<Value> {
        if !matches!(value, Value::Num { .. } | Value::OneOf(_)) {
            return Some(value);
        }
        self.abs = value.num().map(|(_, n)| n);
        self.abs_exact = value.exact_ints();
        self.abs_parts = value.member_nums().filter(|_| self.abs_exact.is_none());
        self.abs_from = None;
        Some(Value::Unknown)
    }

    pub(crate) fn internal_quantity(&mut self, sym: Sym, span: Span) -> Option<Value> {
        // A quantity that scans a quantity (`\numexpr` in `\numexpr`) nests on
        // the Rust stack without a step: past the bound of nested steps its
        // value is unknown.
        if self.nested_out(self.quantity_depth) {
            return Some(Value::Unknown);
        }
        self.amb = None;
        self.quantity_depth += 1;
        let value = self.internal_quantity_read(sym, span);
        self.quantity_depth -= 1;
        // Only a count register or integer parameter read as such is the expression its
        // read left: any other quantity only used one on its way.
        // (Looked at without a read: the expression's reads must stay the last ones.)
        if self.amb.is_some()
            && !self.env.peek(sym.0).is_some_and(|b| match &b.meaning {
                Meaning::Register(RegKind::Count, _) => true,
                meaning => {
                    matches!(meaning.prim(), Some(Primitive::IntegerParameter | Primitive::Register(RegKind::Count)))
                }
            })
        {
            self.amb = None;
        }
        value
    }

    fn internal_quantity_read(&mut self, sym: Sym, span: Span) -> Option<Value> {
        if let Some(p) = self.env.meaning(sym).prim()
            && Machine::extra_level(p).is_some()
        {
            // A quantity known by its bound leaves the bound to the scan,
            // as a register in an interval does.
            return match self.extra_quantity(p, sym) {
                Some(value @ Value::Num { .. }) => {
                    self.abs = value.num().map(|(_, n)| n);
                    self.abs_exact = None;
                    self.abs_from = None;
                    Some(Value::Unknown)
                }
                // An operand's bound is not the quantity's.
                value => {
                    (self.abs, self.abs_exact, self.abs_from) = (None, None, None);
                    value
                }
            };
        }
        // tex.web §§ 418, 986: a quantity the current list or the page
        // builder owns does not read back what was assigned to it.
        if matches!(self.env.meaning(sym).prim(), Some(Primitive::IntegerParameter | Primitive::DimenParameter)) {
            let named = self.env.identity(sym);
            if let Some(owned) = crate::engine::builtins::owned(self.name(named)) {
                return self.owned_value(owned, named).and_then(|v| self.read_abstract(v));
            }
            self.note_clock(named, span);
        }
        match self.env.meaning(sym).prim() {
            // An expression of unknown value leaves its interval, and, while
            // a join left it one of a few exact values, those (the set
            // lift), to the test that reads it, as a register does.
            Some(Primitive::Expr(kind)) => {
                let value = self.scan_expr(kind, span);
                let from = self.abs_from.take();
                let read = self.read_abstract(value);
                self.abs_from = from.filter(|_| self.abs.is_some());
                read
            }
            // `\the\catcode⟨number⟩` is the category code in force (The TeXbook,
            // ch. 24). expl3 saves and restores its catcodes with it.
            Some(Primitive::CatcodeAssign) => {
                let code = self.scan_number()?;
                let character = u32::try_from(code).ok().and_then(char::from_u32)?;
                let cats = self.catcodes.cats(character);
                let sets = self.env.sets;
                let value = (0..16).filter(|k| cats & 1 << k != 0).map(Value::Int).reduce(|a, b| a.join(&b, sets));
                self.read_abstract(value.unwrap_or(Value::Unknown))
            }
            Some(Primitive::CharCode(table)) => {
                let code = self.scan_number()?;
                let character = u32::try_from(code).ok().and_then(char::from_u32)?;
                let engine = self.out.plugins.engine;
                let value = self.code_value(table, character);
                let Some(value) = value.as_int() else {
                    // Read as stored where every member is.
                    let stored = value.num().is_some_and(|(_, n)| match table {
                        CodeTable::Math => !engine.has_unicode_math() && n.hi <= MATH_CODE_MAX,
                        CodeTable::Delimiter => n.hi < 1 << 30,
                        _ => true,
                    });
                    return self.read_abstract(if stored { value } else { Value::Unknown });
                };
                // XeTeX and LuaTeX keep one packed math code per character.
                if table == CodeTable::Math && engine.has_unicode_math() {
                    return Some(Value::Int(crate::engine::builtins::read_math_code(value, engine)));
                }
                // "Extended mathchar used as mathchar", and its delimiter
                // counterpart, read as 0.
                let extended = match table {
                    CodeTable::Math => value > MATH_CODE_MAX,
                    CodeTable::Delimiter => value >= 1 << 30,
                    _ => false,
                };
                Some(Value::Int(if extended { 0 } else { value }))
            }
            Some(Primitive::Register(kind)) => {
                let index = self.scan_number();
                self.abs = None;
                self.abs_exact = None;
                self.abs_from = None;
                self.amb = None;
                // An unpinned number names any register. It reads whatever any may hold.
                let Some(sym) = index.and_then(|n| self.one_register(kind, n)) else {
                    return Some(self.any_register_value(kind));
                };
                self.reference(sym, span);
                // tex.web § 232: every register starts at zero, so one that
                // was never assigned reads as zero and not as an unknown.
                match self.env.get(sym) {
                    Some(_) => Some(self.register_value(sym, kind)),
                    None => Some(self.unseen_register(kind, sym)),
                }
            }
            // A parameter reads as its value, as `\ifnum\pdfoutput>0` asks.
            Some(p @ (Primitive::IntegerParameter | Primitive::DimenParameter)) => {
                let sym = self.env.identity(sym);
                let kind = if p == Primitive::DimenParameter { RegKind::Dimen } else { RegKind::Count };
                Some(self.register_value(sym, kind))
            }
            Some(Primitive::Lua(crate::engine::builtins::LuaOp::SelectCatcodes)) => {
                Some(Value::Int(crate::plugins::lua::current_table(self)))
            }
            _ => match self.env.meaning(sym) {
                Meaning::Register(kind, _) => {
                    self.reference(sym, span);
                    let storage = self.storage(sym);
                    if storage != sym {
                        self.reference(storage, span);
                    }
                    match self.env.get(storage) {
                        Some(_) => Some(self.register_value(storage, kind)),
                        None => Some(self.unseen_register(kind, storage)),
                    }
                }
                _ => None,
            },
        }
    }

    /// The largest register number: 32767 (etex.ch `max_reg_num`), 65535
    /// under LuaTeX (LuaTeX manual § 2.4, "the register ranges").
    fn max_register(&self) -> i64 {
        if self.out.plugins.engine.has_luatex() { 65535 } else { MAX_REGISTER }
    }

    /// tex.web § 433 (`scan_register_num`): an out-of-range number is "Bad
    /// register code" and names register zero.
    fn register_indices(&self, index: i64) -> Vec<i64> {
        if (0..=self.max_register()).contains(&index) { vec![index] } else { vec![0] }
    }

    /// The one register a scanned number names, when it names only one.
    fn one_register(&mut self, kind: RegKind, index: i64) -> Option<Sym> {
        (0..=self.max_register()).contains(&index).then(|| self.register_sym(kind, index))
    }

    /// The name for every register of `kind` satex has not seen written.
    /// `i64::MIN` is past what `scan_int` gives (tex.web § 445 stops at 2^31-1).
    fn any_register_sym(&mut self, kind: RegKind) -> Sym {
        self.register_sym(kind, i64::MIN)
    }

    /// The number of register slot `sym` of `kind`, `None` for a name of its own.
    pub(crate) fn register_index(&mut self, kind: RegKind, sym: Sym) -> Option<i64> {
        let zero = self.register_sym(kind, 0);
        let prefix = self.name(zero).strip_suffix('0').map(str::to_string)?;
        self.name(sym).strip_prefix(prefix.as_str())?.parse().ok()
    }

    /// Whether an unpinned write may have reached register `index` of
    /// `kind` (`None`: some register).
    pub(crate) fn any_register_written(&mut self, kind: RegKind, index: Option<i64>) -> bool {
        let sym = self.any_register_sym(kind);
        self.family_reaches(sym, index)
    }

    /// An unpinned write reached the family `any` stands for: its slot holds
    /// the hull of the indices it may have named, unknown for any index.
    /// Joins and loop widening act on that hull like on any number.
    pub(crate) fn reach_family(&mut self, any: Sym, index: Option<&Num>, value: &Value, global: bool) {
        let written = self.written_sym(any);
        let joined = match self.env.slot(written) {
            Some(b) => b.value.clone().join(value, self.env.sets),
            None => value.clone(),
        };
        self.env.set_value(written, joined, global);
        // Bound once on every path to the empty hull, so a path that never
        // reached the family joins as reaching nothing.
        if self.env.slot(any).is_none() {
            let empty = Value::Num { quantity: Quantity::Int, num: Num { lo: i64::MAX, hi: i64::MIN, nz: false } };
            self.env.constant(
                any,
                crate::engine::env::Binding {
                    value: empty,
                    ..crate::engine::env::Binding::builtin(Meaning::Undefined)
                },
            );
        }
        let hull = match (self.env.get(any).map(|b| b.value.num()), index) {
            (None, Some(n)) => Some(*n),
            (Some(Some((_, num))), Some(n)) => Some(num.join(n)),
            _ => None,
        };
        let value = hull.map_or(Value::Unknown, |num| Value::Num { quantity: Quantity::Int, num });
        self.env.set_value(any, value, global);
    }

    /// The slot the values written through family `any` are joined in.
    fn written_sym(&mut self, any: Sym) -> Sym {
        let name = format!("{}=", self.name(any));
        self.intern(&name)
    }

    /// What an entry of family `any` at `index` holds given its own value
    /// `own`: that, or anything an unpinned write that may have named it stored.
    pub(crate) fn family_value(&mut self, any: Sym, index: Option<i64>, own: Value) -> Value {
        if !self.family_reaches(any, index) {
            return own;
        }
        let written = self.written_sym(any);
        match self.env.slot(written) {
            Some(b) => own.join(&b.value.clone(), self.env.sets),
            None => Value::Unknown,
        }
    }

    /// Whether such a write may have named `index` (`None`: some index).
    pub(crate) fn family_reaches(&mut self, any: Sym, index: Option<i64>) -> bool {
        match (self.env.get(any).map(|b| b.value.num()), index) {
            (None, _) => false,
            (Some(Some((_, num))), Some(k)) => num.lo <= k && k <= num.hi,
            _ => true,
        }
    }

    /// Value of any register when the index is unpinned.
    fn any_register_value(&mut self, kind: RegKind) -> Value {
        self.abs = register_top(kind);
        self.abs_exact = None;
        // Nothing to narrow: the read names no one slot.
        self.abs_from = None;
        Value::Unknown
    }

    /// What an unassigned register holds: zero (tex.web § 232), or anything
    /// of its kind if an unpinned write may have reached it.
    fn unseen_register(&mut self, kind: RegKind, sym: Sym) -> Value {
        let index = self.register_index(kind, sym);
        let any = self.any_register_sym(kind);
        let value = self.family_value(any, index, zero_of(kind));
        if matches!(value, Value::Unknown) {
            return self.any_register_value(kind);
        }
        self.abs = value.num().map(|(_, n)| n);
        self.abs_exact = value.exact_ints();
        self.abs_from = None;
        value
    }

    /// What a register numbered by an interval (`\newcount` while the counter is one) holds:
    /// it is one of the registers in that interval, so the join of what they hold. Unseen ones
    /// hold zero unless an unpinned write may have reached them (tex.web § 232).
    fn interval_register_value(&mut self, kind: RegKind, num: Num) -> Value {
        let sets = self.env.sets;
        let any = self.any_register_sym(kind);
        let mut joined = zero_of(kind);
        let reached = match self.env.get(any).map(|b| b.value.num()) {
            None => false,
            Some(Some((_, r))) => r.lo <= num.hi && num.lo <= r.hi,
            Some(None) => true,
        };
        if reached {
            let written = self.written_sym(any);
            joined = match self.env.slot(written) {
                Some(b) => joined.join(&b.value.clone(), sets),
                None => return Value::Unknown,
            };
        }
        let zero = self.register_sym(kind, 0);
        let name = self.name(zero).to_string();
        let prefix = name[..name.len() - 1].to_string();
        for sym in self.bound_shaped(&prefix, "") {
            let at = self.name(sym).strip_prefix(&prefix).and_then(|n| n.parse::<i64>().ok());
            if sym != any && at.is_some_and(|n| num.lo <= n && n <= num.hi) {
                joined = joined.join(&self.env.value(sym), sets);
            }
        }
        joined
    }

    /// The registers a scanned index may name, if its interval is narrow
    /// enough to list. `None` means every register of the kind.
    fn index_targets(&mut self, kind: RegKind, index: Option<&Num>) -> Option<Vec<Sym>> {
        let limit = self.env.sets.values.max(1) as i64;
        let num = index?;
        let width = num.hi.checked_sub(num.lo)?;
        if !(0..limit).contains(&width) {
            return None;
        }
        let mut out: Vec<Sym> = Vec::new();
        let indices: Vec<i64> = (num.lo..=num.hi).flat_map(|n| self.register_indices(n)).collect();
        for n in indices {
            let sym = self.register_sym(kind, n);
            if !out.contains(&sym) {
                out.push(sym);
            }
        }
        Some(out)
    }

    /// A write through an unpinned register number, which may lie in any of
    /// `index`'s intervals (any register at all for `None`): each is
    /// weakened in turn.
    pub(crate) fn weaken_registers(&mut self, kind: RegKind, index: Option<&[Num]>, value: Value, global: bool) {
        match index {
            Some(parts) => {
                parts.iter().for_each(|part| self.weaken_register_range(kind, Some(part), value.clone(), global))
            }
            None => self.weaken_register_range(kind, None, value, global),
        }
    }

    /// A write through a register number in `index`. Every register it may
    /// name is joined with the value, and unseen ones are no longer known to
    /// be zero (tex.web §§ 232, 1224).
    fn weaken_register_range(&mut self, kind: RegKind, index: Option<&Num>, value: Value, global: bool) {
        let members = self.env.sets;
        let weaken = |m: &mut Self, sym: Sym, base: Value| {
            let bound = m.env.slot(sym).is_some();
            let old = m.env.slot(sym).map_or(base, |b| b.value.clone());
            let joined = old.clone().join(&value, members);
            // A slot the join does not move is left alone, so a repeat sweep is free.
            let same = joined == old || matches!((&joined, &old), (Value::Unknown, Value::Unknown));
            if !same || !bound {
                m.env.set_value(sym, joined, global);
            }
        };
        if let Some(targets) = self.index_targets(kind, index) {
            for sym in targets {
                weaken(self, sym, zero_of(kind));
            }
            return;
        }
        let all = self.any_register_sym(kind);
        self.reach_family(all, index, &value, global);
        // Seen registers in reach keep their slots, so a later known-number
        // write is precise again.
        let prefix = {
            let zero = self.register_sym(kind, 0);
            let name = self.name(zero).to_string();
            name[..name.len() - 1].to_string()
        };
        for sym in self.bound_shaped(&prefix, "") {
            let at = self.name(sym).strip_prefix(&prefix).and_then(|n| n.parse::<i64>().ok());
            if sym != all && at.is_some_and(|n| index.is_none_or(|r| r.lo <= n && n <= r.hi)) {
                weaken(self, sym, zero_of(kind));
            }
        }
    }

    /// A register's value. Sets [`Machine::abs`] for interval reads, and,
    /// while a join left it one of a few exact values, [`Machine::abs_exact`]
    /// for those (the set lift).
    fn register_value(&mut self, sym: Sym, kind: RegKind) -> Value {
        let scanning = match self.amb_base.take() {
            Some((slot, scanning)) if slot == sym => Some(scanning),
            _ => (kind == RegKind::Count).then(|| self.env.scanning(sym)).flatten(),
        };
        let value = self.register_value_read(sym, kind);
        self.amb = scanning.zip(value.as_int()).map(|(scanning, n)| self.env.scanned(scanning, sym, n));
        value
    }

    fn register_value_read(&mut self, sym: Sym, kind: RegKind) -> Value {
        let raw = self.env.get(sym).map(|b| &b.value);
        // A join's token lists stay what they are: `\the` reads them one by one.
        if kind == RegKind::Toks
            && let Some(set @ Value::OneOf(_)) = raw
        {
            (self.abs, self.abs_exact, self.abs_from) = (None, None, None);
            return set.clone();
        }
        let value = self.env.value(sym);
        (self.abs, self.abs_exact, self.abs_from) = match (&value, self.env.num(sym), kind) {
            (Value::Unknown, Some((quantity, num)), _) => {
                (Some(num), raw.and_then(Value::exact_ints), Some((sym, quantity, 0)))
            }
            (Value::Unknown, None, RegKind::Count | RegKind::Dimen) => {
                let quantity = if kind == RegKind::Dimen { Quantity::Dimen } else { Quantity::Int };
                (register_top(kind), None, Some((sym, quantity, 0)))
            }
            _ => (None, None, None),
        };
        value
    }

    /// What a count or dimension scan left when it read no known number: the
    /// interval of the register it read, or, while a join left it one of a
    /// few exact values, those (the set lift), or unknown.
    pub(crate) fn scanned_abs(&mut self, dimen: bool) -> Value {
        self.abs_from = None;
        let quantity = if dimen { Quantity::Dimen } else { Quantity::Int };
        let exact = self.abs_exact.take();
        match (self.abs.take(), exact) {
            (_, Some(members)) if !members.is_empty() => match members[..] {
                [n] => Value::from_num(quantity, Num::exact(n)),
                _ => Value::OneOf(members.into_iter().map(|n| Value::from_num(quantity, Num::exact(n))).collect()),
            },
            (Some(num), _) => Value::from_num(quantity, num),
            (None, _) => Value::Unknown,
        }
    }

    /// The index a number scan read without pinning it, as the intervals it
    /// may lie in: its exact members while a join left few, the parts an
    /// expression left ([`Machine::abs_parts`]), else its one interval.
    /// `None` when it may be any number. What the scan left is cleared.
    pub(crate) fn take_index(&mut self) -> Option<Vec<Num>> {
        let (abs, exact, parts) = (self.abs.take(), self.abs_exact.take(), self.abs_parts.take());
        self.abs_from = None;
        let abs = abs?;
        Some(match (exact, parts) {
            (Some(xs), _) if !xs.is_empty() => xs.into_iter().map(Num::exact).collect(),
            (_, Some(parts)) if hull(&parts) == Some(abs) => parts,
            _ => vec![abs],
        })
    }

    fn allocate(&mut self, by: Sym, span: Span, kind: RegKind) {
        let Some(name) = self.read_cs() else { return };
        // A package cache replays an allocation by allocating again. The
        // counters it advances are its effect, not something the package read.
        let index = self.untracked(|m| m.allocation_number(kind));
        self.define(name, Meaning::Register(kind, index), by, DefMode::New, span);
        let storage = self.storage(name);
        self.untracked(|m| m.env.set_value(storage, zero_of(kind), true));
        // `\newbox`, `\newread` and `\newwrite` are `\chardef`s of the number
        // they allocate (The TeXbook, appendix B).
        if matches!(kind, RegKind::Box | RegKind::Read | RegKind::Write) && index != crate::engine::tex::UNNUMBERED {
            self.env.set_value(name, Value::Int(i64::from(index)), true);
        }
    }

    /// Where the number of an unnumbered register `name` is kept, as the interval its
    /// `\countdef` scanned: a name of its own, so the register's contents stay in `name`.
    pub(crate) fn register_number_sym(&mut self, name: Sym) -> Sym {
        let text = format!("\u{2}register number:{}", self.name(name));
        self.intern(&text)
    }

    /// The number `\newcount` and relatives hand out: one past the last, kept
    /// per kind in `\count10` to `\count17` (The TeXbook, appendix B,
    /// `\alloc@`). An unknown counter leaves the register unnumbered.
    pub(crate) fn allocation_number(&mut self, kind: RegKind) -> u16 {
        /// plain.tex: `\count10=22`, and 9 for other kinds, so the scratch
        /// registers below are never handed out.
        const FIRST_COUNT_FLOOR: i64 = 22;
        const FIRST_OTHER_FLOOR: i64 = 9;
        /// `\count10` allocates counts, `\count11` dimens, and so on.
        const ALLOCATION_COUNTERS: i64 = 10;
        let (offset, floor) = match kind {
            RegKind::Count => (0, FIRST_COUNT_FLOOR),
            RegKind::Dimen => (1, FIRST_OTHER_FLOOR),
            RegKind::Skip => (2, FIRST_OTHER_FLOOR),
            RegKind::MuSkip => (3, FIRST_OTHER_FLOOR),
            RegKind::Box => (4, FIRST_OTHER_FLOOR),
            RegKind::Toks => (5, FIRST_OTHER_FLOOR),
            RegKind::Read | RegKind::Write | RegKind::Char | RegKind::MathChar | RegKind::UMathChar => {
                return crate::engine::tex::UNNUMBERED;
            }
        };
        let counter = self.register_sym(RegKind::Count, ALLOCATION_COUNTERS + offset);
        let Some(last) = self.env.value(counter).as_int() else { return crate::engine::tex::UNNUMBERED };
        let next = last.max(floor) + 1;
        let Ok(index) = u16::try_from(next) else { return crate::engine::tex::UNNUMBERED };
        if index == crate::engine::tex::UNNUMBERED {
            return index;
        }
        self.env.set_value(counter, Value::Int(next), true);
        index
    }

    /// The largest number a `\countdef` and relatives accept, and its name.
    /// A unicode engine takes a character code past 255.
    fn register_def_bound(&self, kind: RegKind) -> (i64, &'static str) {
        let unicode = self.out.plugins.engine.has_unicode_math() || self.out.plugins.engine.has_luatex();
        match kind {
            // xetex.web, luatex: `biggest_usv` = 0x10FFFF.
            RegKind::Char if unicode => (0x10FFFF, "character code"),
            RegKind::Char => (255, "character code"),
            RegKind::MathChar => (0x7fff, "mathchar"),
            RegKind::UMathChar => (crate::engine::value::WORD_MAX, "Umathchar"),
            _ => (self.max_register(), "register code"),
        }
    }

    /// The number a `\countdef` and relatives accept. tex.web § 433
    /// `scan_eight_bit_int`, § 434 `scan_char_num` and § 1224's
    /// `scan_fifteen_bit_int` report a bad number and go on with zero.
    fn register_def_number(&mut self, kind: RegKind, index: i64, span: Span) -> i64 {
        let (most, what) = self.register_def_bound(kind);
        if (0..=most).contains(&index) {
            return index;
        }
        self.diagnose(
            Severity::Warning,
            "bad-register-code",
            span,
            format!("bad {what} ({index}), which must be between 0 and {most}. 0 is used"),
        );
        0
    }

    fn register_def(&mut self, by: Sym, span: Span, kind: RegKind) {
        // `\newcount\x` reaches `\countdef` inside the kernel's `\alloc@`. The
        // definition is placed where the file wrote the name.
        let span = self.definition_site(span);
        let Some(name) = self.read_r_token() else { return };
        // tex.web § 1224: the name means \relax while the number is scanned.
        // Only a macro or an undefined name reads differently; an unknown
        // meaning already covers \relax.
        self.redefines_hint = Some((name, self.redefines(name)));
        if matches!(self.env.meaning(name), Meaning::Macro(_) | Meaning::Undefined) {
            let relax = crate::engine::env::Binding::builtin(Meaning::Primitive(Primitive::Relax));
            self.env.set(name, relax, self.prefixes.global);
        }
        self.read_equals();
        // An unknown number names a register all the same: one satex
        // cannot reach by number, with its own storage, as an allocation
        // whose counter is unknown hands out ([`Machine::allocation_number`]).
        // A `\chardef` of an unknown number is a name of unknown meaning.
        let Some(index) = self.scan_number() else {
            let range = self.abs.take();
            let constant = matches!(kind, RegKind::Char | RegKind::MathChar | RegKind::UMathChar);
            let meaning =
                if constant { Meaning::Unknown } else { Meaning::Register(kind, crate::engine::tex::UNNUMBERED) };
            self.define(name, meaning, by, DefMode::Declare, span);
            // A constant holds its number, which `\the` prints (tex.web § 1224 allows 0..=most).
            if constant {
                let most = Num::range(0, self.register_def_bound(kind).0);
                let num = range.and_then(|n| n.meet(&most)).unwrap_or(most);
                self.env.set_value_in_place(name, Value::Num { quantity: crate::engine::value::Quantity::Int, num });
            }
            // The register holds what the registers it may be hold; `define` saved the binding.
            if !matches!(kind, RegKind::Char | RegKind::MathChar | RegKind::UMathChar)
                && let Some(num) = range
            {
                let value = self.interval_register_value(kind, num);
                self.env.set_value_in_place(name, value);
            }
            // the interval the number lies in, for `\meaning` (tex.web § 1224 prints it)
            let at = self.register_number_sym(name);
            let value =
                range.map_or(Value::Unknown, |num| Value::Num { quantity: crate::engine::value::Quantity::Int, num });
            self.env.set_value(at, value, self.prefixes.global);
            return;
        };
        let index = self.register_def_number(kind, index, span);
        let global = self.prefixes.global;
        self.define(name, Meaning::Register(kind, index as u16), by, DefMode::Declare, span);
        if matches!(kind, RegKind::Char | RegKind::MathChar | RegKind::UMathChar) {
            // Part of the same assignment, at the level `define` wrote: a
            // kept effect replays it as one.
            self.env.set_value(name, Value::Int(index), global);
        }
    }

    /// `\m@ne=-1`: a register control sequence followed by `=` is an
    /// assignment. Anything else uses its value.
    pub fn assign_register(&mut self, name: Sym, kind: RegKind, span: Span) {
        // tex.web § 1224: a register in the stomach is always assigned. The
        // `=` is optional (§ 405).
        crate::analysis::observe::arg_type(self, span, crate::analysis::roles::Ty::Reg(kind));
        self.read_equals();
        let value = self.scan_register_value(kind);
        let kept = self.scanned_kept(kind, &value);
        let global = self.take_global();
        let target = self.storage(name);
        self.assign_through(name, target, value, global, span);
        self.keep_expr(kept.map(|a| (a.expr, a.value)), target);
    }

    /// The count just scanned as an expression over the recorded load's leaves, its exact
    /// reads taken back: the caller keeps it with the value ([`Machine::keep_expr`]).
    fn scanned_kept(&mut self, kind: RegKind, value: &Value) -> Option<crate::engine::env::Scanned> {
        let scanned = self.amb.take()?;
        (kind == RegKind::Count && value.as_int() == Some(scanned.value) && self.env.retract(&scanned))
            .then_some(scanned)
    }

    /// `target` was just assigned `value`, which is `expr` over the recorded load's leaves:
    /// its slot keeps the expression. Where the write did not leave that value there, the
    /// leaves are read exactly after all.
    fn keep_expr(&mut self, kept: Option<(Rc<crate::engine::env::Expr>, i64)>, target: Sym) {
        let Some((expr, value)) = kept else { return };
        let amb = crate::engine::env::Amb::Int(expr);
        let holds = self.env.peek(target.0).is_some_and(|b| b.value.as_int() == Some(value));
        self.env.set_amb(target, amb, holds);
    }

    /// The value a register of `kind` is set to, read after its optional `=`.
    fn scan_register_value(&mut self, kind: RegKind) -> Value {
        let value = match kind {
            RegKind::Dimen => self.scan_dimen().map_or_else(|| self.scanned_abs(true), Value::Dimen),
            RegKind::Skip | RegKind::MuSkip => {
                self.scan_glue_hull(kind == RegKind::MuSkip).value(kind == RegKind::MuSkip)
            }
            RegKind::Toks => Value::Toks(Rc::from(self.read_general_text())),
            _ => self.scan_number().map_or_else(|| self.scanned_abs(false), Value::Int),
        };
        value::trap_zero_glue(value)
    }

    /// tex.web § 477: a ⟨general text⟩ is a braced list reached through filler.
    /// tex.web § 403 `scan_left_brace`: the next non-blank non-`\relax` token
    /// expansion leaves must be a `{`, which is consumed.
    pub fn scan_left_brace(&mut self) -> bool {
        loop {
            let Some(token) = self.next_x_token() else { return false };
            match token.tok {
                Tok::Chr(_, Catcode::Space) => {}
                Tok::Chr(_, Catcode::Begin) => return true,
                Tok::Cs(sym) if matches!(self.env.meaning(sym), Meaning::Primitive(Primitive::Relax)) => {}
                Tok::Cs(sym) if matches!(self.env.meaning(sym), Meaning::Char(_, Catcode::Begin)) => return true,
                _ => {
                    self.unread(token);
                    return false;
                }
            }
        }
    }

    pub fn read_general_text(&mut self) -> Vec<Token> {
        let outer = std::mem::replace(&mut self.scanner, crate::analysis::machine::Scanner::Absorbing);
        let id = self.scan_begin();
        let mut text = self.read_general_text_absorbing();
        if self.scan_end(id) {
            text.push(self.unknown_text(Unk::Any, self.position_span()));
        }
        self.scanner = outer;
        text
    }

    fn read_general_text_absorbing(&mut self) -> Vec<Token> {
        loop {
            let Some(token) = self.next_token() else { return Vec::new() };
            match token.tok {
                Tok::Chr(_, Catcode::Space) => continue,
                Tok::Chr(_, Catcode::Begin) => {
                    self.unread(token);
                    let body = self.read_undelimited();
                    // Token list overflow ends run (tex.web § 120).
                    if body.len() >= self.cfg.limits.held_tokens {
                        self.halt_capacity("main memory");
                    }
                    return body;
                }
                Tok::Cs(sym) => match self.env.meaning(sym) {
                    Meaning::Primitive(Primitive::Relax) => continue,
                    // tex.web §§ 473, 403: `scan_left_brace` takes an implicit `{`.
                    Meaning::Char(c, Catcode::Begin) => {
                        self.unread(Token::new(Tok::Chr(c, Catcode::Begin), token.span));
                        continue;
                    }
                    // `\toks1=\toks0` copies the other register, by number or `\toksdef` name.
                    Meaning::Primitive(Primitive::Register(RegKind::Toks)) => {
                        // An unpinned number names any token register. It holds unknown, not
                        // nothing.
                        let Some(index) = self.scan_number() else {
                            return vec![self.unknown_text(Unk::Any, token.span)];
                        };
                        let source = self.register_sym(RegKind::Toks, index);
                        return self.toks_of(source, token.span);
                    }
                    Meaning::Register(RegKind::Toks, _) => {
                        let storage = self.storage(sym);
                        return self.toks_of(storage, token.span);
                    }
                    meaning if self.expandable_meaning(&meaning) => {
                        self.unread(token);
                        if !self.step() {
                            return Vec::new();
                        }
                    }
                    _ => {
                        self.unread(token);
                        return Vec::new();
                    }
                },
                _ => {
                    self.unread(token);
                    return Vec::new();
                }
            }
        }
    }

    /// One of the lists a join left a token register: a path for each
    /// when `sym` names the register, so later reads agree, else one
    /// token standing for them all ([`Machine::one_of`]), still exact.
    fn toks_member(&mut self, sym: Sym, set: Rc<[Value]>, span: Span) -> Vec<Token> {
        let Some(lists) = Value::OneOf(set.clone()).token_lists() else {
            return vec![self.unknown_text(Unk::Any, span)];
        };
        let storage = self.storage(sym);
        let named = self.env.slot(storage).is_some_and(|b| matches!(&b.value, Value::OneOf(s) if Rc::ptr_eq(s, &set)));
        let mut chosen = None;
        if named
            && self.split(storage, span, lists.len(), |m, arm| {
                m.refine_value(storage, Value::Toks(lists[arm].clone()));
                chosen = Some(lists[arm].to_vec());
                true
            })
            && let Some(list) = chosen
        {
            return list;
        }
        vec![self.one_of(lists, span)]
    }

    /// The tokens a token register holds. One never assigned holds none
    /// (tex.web § 232), as `\the` reads it.
    fn toks_of(&mut self, sym: Sym, span: Span) -> Vec<Token> {
        let value = match self.env.get(sym) {
            Some(b) if matches!(b.value, Value::OneOf(_)) => b.value.clone(),
            Some(_) => self.env.value(sym),
            None => self.unseen_register(RegKind::Toks, sym),
        };
        match value {
            Value::Toks(toks) => toks.to_vec(),
            Value::OneOf(set) => self.toks_member(sym, set, span),
            _ => vec![self.unknown_text(Unk::Any, span)],
        }
    }

    /// `\count0=1`, `\toks@{…}`: a register named by number (tex.web § 1224).
    fn assign_numbered_register(&mut self, kind: RegKind, span: Span) {
        let index = self.scan_number();
        // An unpinned number names any register. The value is still read before
        // it is spread over them.
        let spread = index.is_none().then(|| self.take_index());
        self.abs = None;
        self.abs_exact = None;
        self.abs_from = None;
        let target = match index {
            Some(n) if self.one_register(kind, n).is_none() => {
                // tex.web § 433: "Bad register code", register zero is used.
                let most = self.max_register();
                self.diagnose(
                    Severity::Warning,
                    "bad-register-code",
                    span,
                    format!("bad register code ({n}), which must be between 0 and {most}. 0 is used"),
                );
                Some(self.register_sym(kind, 0))
            }
            Some(n) => self.one_register(kind, n),
            None => None,
        };
        let spread = spread.flatten();
        self.read_equals();
        let value = self.scan_register_value(kind);
        let kept = self.scanned_kept(kind, &value).map(|a| (a.expr, a.value));
        let global = self.take_global();
        // Kept only by the one register the number names.
        if let (None, Some((expr, _))) = (target, &kept) {
            self.env.settle_amb(&crate::engine::env::Amb::Int(expr.clone()));
        }
        match target {
            Some(target) => {
                self.assign(target, value, global, span);
                self.keep_expr(kept, target);
            }
            // A cut dropped the number: the write is part of the skipped rest.
            None if self.cutting() => {}
            None => self.weaken_registers(kind, spread.as_deref(), value, global),
        }
    }

    fn arithmetic(&mut self, op: Arith, span: Span) {
        let Some((via, target, kind, spread)) = self.read_register() else { return };
        // `\advance\count\x` with unknown `\x` may reach any register it names.
        // None keeps a value satex can name.
        let Some((via, target)) = via.zip(target) else {
            self.scan_keyword("by");
            match kind {
                RegKind::Toks => {}
                RegKind::Skip | RegKind::MuSkip if matches!(op, Arith::Advance) => {
                    self.scan_glue(kind == RegKind::MuSkip);
                }
                RegKind::Dimen if matches!(op, Arith::Advance) => {
                    self.scan_dimen();
                }
                _ => {
                    self.scan_number();
                }
            }
            let global = self.take_global();
            // A cut dropped the number: the write is part of the skipped rest.
            if self.cutting() {
                return;
            }
            return self.weaken_registers(kind, spread.as_deref(), Value::Unknown, global);
        };
        // tex.web § 1236: the `by` is an optional keyword.
        self.scan_keyword("by");
        // A count the recorded load holds as an expression over its leaves is read as that.
        let old = match self.env.amb(target).filter(|_| kind == RegKind::Count && self.env.symbolic()) {
            Some(crate::engine::env::Amb::Int(expr)) => Some(expr),
            _ => None,
        };
        self.env.quiet(old.is_some());
        // Unassigned register holds zero (tex.web § 222).
        let current = match self.env.get(target) {
            Some(_) => self.env.value(target),
            None => self.unseen_register(kind, target),
        };
        let mut kept = None;
        let value = match kind {
            // tex.web § 1240: `\advance` on glue takes a ⟨glue⟩. `\multiply` and
            // `\divide` take an integer and scale all three components.
            RegKind::Skip | RegKind::MuSkip => {
                let mu = kind == RegKind::MuSkip;
                let result = match op {
                    // Glue known within a hull advances within one (the sum of two exact
                    // glues is exact).
                    Arith::Advance => {
                        let by = self.scan_glue_hull(mu);
                        let hull = match &current {
                            Value::Glue(g) | Value::MuGlue(g) => Some(value::GlueHull::exact(g)),
                            Value::GlueNum { hull, .. } => Some(**hull),
                            _ => None,
                        };
                        match (glue_of(&current), by.glue()) {
                            (Some(a), Some(b)) => Some(add_glue(a, b)),
                            _ => {
                                let value = hull.map_or(Value::Unknown, |h| h.add(&by).value(mu));
                                let global = self.take_global();
                                return self.assign_from_old(via, target, value::trap_zero_glue(value), global, span);
                            }
                        }
                    }
                    _ => match (glue_of(&current), self.scan_number()) {
                        (Some(a), Some(n)) => scale_glue(a, n, op).or(Some(a)),
                        _ => None,
                    },
                };
                match result {
                    Some(g) if mu => Value::MuGlue(g),
                    Some(g) => Value::Glue(g),
                    None => Value::Unknown,
                }
            }
            RegKind::Dimen => {
                let (cur, cur_x) = self.current_abs(target, &current);
                let n = match op {
                    Arith::Advance => self.scan_dimen(),
                    _ => self.scan_number(),
                };
                let (operand, operand_x) = self.scanned_abs_num(n);
                self.abs_arith(Quantity::Dimen, cur, cur_x, operand, operand_x, op, span)
            }
            _ => {
                let (cur, cur_x) = self.current_abs(target, &current);
                self.env.quiet(false);
                let n = self.scan_number();
                let by = n.and_then(|n| self.scanned_kept(kind, &Value::Int(n)));
                let (operand, operand_x) = self.scanned_abs_num(n);
                let value = self.abs_arith(Quantity::Int, cur, cur_x, operand, operand_x, op, span);
                // The result as an expression, where either side is one and all is known.
                if old.is_some() || by.is_some() {
                    use crate::engine::env::Expr;
                    let side = |e: Option<Rc<Expr>>, n: Option<i64>| e.or_else(|| n.map(|n| Rc::new(Expr::Const(n))));
                    let sides = side(old.clone(), current.as_int()).zip(side(by.as_ref().map(|a| a.expr.clone()), n));
                    kept = match (sides, value.as_int()) {
                        (Some((a, b)), Some(v)) => Some((Rc::new(Expr::Op(op, a, b)), v)),
                        // Unknown after all: what either side was is read exactly.
                        _ => {
                            for e in old.iter().chain(by.as_ref().map(|a| &a.expr)) {
                                self.env.settle_amb(&crate::engine::env::Amb::Int(e.clone()));
                            }
                            None
                        }
                    };
                }
                value
            }
        };
        self.env.quiet(false);
        let value = value::trap_zero_glue(value);
        let global = self.take_global();
        self.assign_from_old(via, target, value, global, span);
        self.keep_expr(kept, target);
    }

    /// The abstract number a register named `target` holds before
    /// `\advance`/`\multiply`/`\divide` overwrites it: the interval, and,
    /// while a join left it few exact values, those (the set lift, for
    /// [`Machine::abs_arith`] to apply the operation member by member).
    /// Never assigned holds zero; unknown is any number of its kind.
    fn current_abs(&mut self, target: Sym, current: &Value) -> (Option<Num>, Option<Vec<i64>>) {
        let (num, exact) = match self.env.get(target) {
            Some(_) => (self.env.num(target).map(|(_, n)| n), self.env.get(target).and_then(|b| b.value.exact_ints())),
            None => (current.num().map(|(_, n)| n), current.exact_ints()),
        };
        let num =
            num.or_else(|| matches!(current, Value::Unknown).then(|| Num::range(value::WORD_MIN, value::WORD_MAX)));
        (num, exact)
    }

    /// A scanned `\advance`/`\multiply`/`\divide` operand: a literal number
    /// exactly, or the interval (and, while it is a register a join left
    /// few exact values, those) [`Machine::scanned_abs`] read.
    fn scanned_abs_num(&mut self, n: Option<i64>) -> (Option<Num>, Option<Vec<i64>>) {
        match n {
            Some(n) => (Some(Num::exact(n)), Some(vec![n])),
            None => (self.abs.take(), self.abs_exact.take()),
        }
    }

    /// The register an arithmetic command names: the source's name, the
    /// storage it stands for, and its kind.
    #[allow(clippy::type_complexity)]
    fn read_register(&mut self) -> Option<(Option<Sym>, Option<Sym>, RegKind, Option<Vec<Num>>)> {
        // tex.web § 1237 reads the register with `get_x_token`, so
        // `\advance\csname c@page\endcsname` reaches the register.
        let token = loop {
            self.skip_spaces();
            let token = self.peek()?;
            match token.cs().or_else(|| self.active_cs(token)) {
                Some(sym) if self.expandable(sym) => {
                    if !self.step() {
                        return None;
                    }
                }
                _ => break token,
            }
        };
        if let Tok::Cs(sym) = token.tok
            && let Some(Primitive::Register(kind)) = self.env.meaning(sym).prim()
        {
            self.next_token();
            let index = self.scan_number();
            let spread = index.is_none().then(|| self.take_index()).flatten();
            self.abs = None;
            self.abs_exact = None;
            self.abs_from = None;
            let target = index.and_then(|n| self.one_register(kind, n));
            let spread = match index {
                Some(n) if target.is_none() => Some(vec![Num::range(n.min(0), n.max(0))]),
                _ => spread,
            };
            return Some((target, target, kind, spread));
        }
        let sym = self.read_cs()?;
        // `\advance\tex_escapechar:D` changes `\escapechar` itself.
        let sym = self.env.identity(sym);
        let kind = match self.env.meaning(sym) {
            Meaning::Register(kind, _) => return Some((Some(sym), Some(self.storage(sym)), kind, None)),
            _ => match self.env.value(sym) {
                Value::Dimen(_) => RegKind::Dimen,
                Value::Glue(_) => RegKind::Skip,
                Value::MuGlue(_) => RegKind::MuSkip,
                _ => RegKind::Count,
            },
        };
        Some((Some(sym), Some(sym), kind, None))
    }

    /// A parameter or code the engine range-checks (tex.web §§ 1232, 1244;
    /// LuaTeX manual, "Math"): what to store, or `None` when refused and the old
    /// value stays. `named` is the source's primitive, `target` its storage.
    pub(crate) fn limited(
        &mut self,
        named: Sym,
        target: Sym,
        limit: Limit,
        value: Option<i64>,
        span: Span,
    ) -> Option<Value> {
        let Some(value) = value else {
            // A read-only parameter takes no value, so even an unknown one changes
            // nothing.
            if matches!(limit, Limit::Fixed(_)) {
                return None;
            }
            // Either the old value stayed or the engine took one: both.
            let old = match self.env.get(target) {
                Some(_) => {
                    self.env.num(target).map(|(_, n)| n).unwrap_or_else(|| Num::range(value::WORD_MIN, value::WORD_MAX))
                }
                None => Num::exact(limit.start().unwrap_or(0)),
            };
            let (lo, hi) = limit.reach();
            let num = old.join(&Num::range(lo, hi));
            return Some(if num.lo == num.hi {
                Value::Int(num.lo)
            } else {
                Value::Num { quantity: Quantity::Int, num }
            });
        };
        let taken = limit.take(value);
        match taken {
            Taken::Yes => return Some(Value::Int(value)),
            // Taken, so no error, but not stored as written.
            Taken::Recomposed(stored) => return Some(Value::Int(stored)),
            _ => {}
        }
        let name = self.name(named).to_string();
        let (severity, code) = match limit {
            Limit::Fixed(_) => (Severity::Info, "read-only-parameter"),
            _ => (Severity::Warning, "invalid-code"),
        };
        self.diagnose(severity, code, span, limit.refusal(&name, value));
        match taken {
            Taken::Instead(stored) => Some(Value::Int(stored)),
            _ => None,
        }
    }

    /// The codes tex.web § 1232 takes, and whether a negative is one. Anything
    /// else is "Invalid code" and stores 0. Only `\delcode` takes `-1`. A
    /// Unicode engine takes a case code up to 0x10FFFF (XeTeX reference
    /// guide, "Character codes"; LuaTeX manual § 2.2, "Unicode text").
    fn code_limit(&self, table: CodeTable) -> (i64, bool) {
        let unicode = self.out.plugins.engine.has_unicode_math();
        match table {
            CodeTable::Lower | CodeTable::Upper if unicode => (0x10_ffff, false),
            CodeTable::Lower | CodeTable::Upper => (255, false),
            CodeTable::Space => (0x7fff, false),
            CodeTable::Math => (MATH_CODE_MAX, false),
            CodeTable::Delimiter => (0xff_ffff, true),
        }
    }

    fn assign_char_code(&mut self, table: CodeTable, span: Span) {
        self.abs = None;
        self.abs_exact = None;
        let code = self.scan_number();
        let parts = self.take_index();
        let abs = parts.as_deref().and_then(hull);
        let chars = self.scanned_chars(code, abs);
        self.read_equals();
        self.abs = None;
        self.abs_exact = None;
        let value = self.scan_number().map_or_else(|| self.scanned_abs(false), Value::Int);
        // tex.web § 1232: an out-of-range code is "Invalid code" and the engine
        // goes on with 0.
        let (most, signed) = self.code_limit(table);
        let value = match value {
            // A set or interval of codes stays one while every member is valid
            // and stored as read.
            Value::OneOf(_) | Value::Num { .. }
                if table == CodeTable::Math
                    || value.num().is_none_or(|(_, n)| n.hi > most || (n.lo < 0 && !signed)) =>
            {
                Value::Unknown
            }
            Value::Int(n) if n > most || (n < 0 && !signed) => {
                self.diagnose(
                    Severity::Warning,
                    "invalid-code",
                    span,
                    format!("invalid code ({n}) for \\{}, which takes at most {most}. 0 is used", table.as_str()),
                );
                Value::Int(0)
            }
            value => value,
        };
        // Where the engine packs math codes, a TeX82 code is packed on the way in.
        let value = match (table, &value) {
            (CodeTable::Math, Value::Int(n)) => {
                Value::Int(crate::engine::builtins::pack_math_code(*n, self.out.plugins.engine))
            }
            _ => value,
        };
        self.abs = None;
        self.abs_exact = None;
        let global = self.take_global();
        let Some(chars) = chars else {
            // Any character in the intervals may be the one assigned, each
            // interval apart. With no interval, any at all, and no entry is
            // known.
            let (mut widened, mut reach) = (Vec::new(), Vec::new());
            for part in parts.iter().flatten() {
                match Self::interval_chars(Some(*part)) {
                    Some(chars) => widened.extend(chars),
                    None => reach.push(*part),
                }
            }
            for character in widened {
                self.join_code(table, character, &value, global, span);
            }
            match parts {
                Some(_) => reach.iter().for_each(|part| self.weaken_code_table(table, Some(part), &value, global)),
                None => self.weaken_code_table(table, None, &value, global),
            }
            let what = match parts.is_none() || !reach.is_empty() {
                true => "each entry it may name holds its old code or the new",
                false => "every code it may name is unknown",
            };
            return self.diagnose(
                Severity::Imprecision,
                "unknown-char-code",
                span,
                format!("\\{} of a character satex could not pin down: {what}", table.as_str()),
            );
        };
        // Any may be the one assigned, so each holds its old code or the new.
        if let [character] = chars[..] {
            let target = self.char_code_sym(table, character);
            self.env.set_value(target, value, global);
            return self.record(Step::Assign, target, span);
        }
        for character in chars {
            self.join_code(table, character, &value, global, span);
        }
    }

    /// An assignment that may have named `c`'s entry: it holds its old code or `value`.
    pub(crate) fn join_code(&mut self, table: CodeTable, c: char, value: &Value, global: bool, span: Span) {
        let target = self.char_code_sym(table, c);
        let joined = self.code_value(table, c).join(value, self.env.sets);
        self.env.set_value(target, joined, global);
        self.record(Step::Assign, target, span);
    }

    /// Every character a scanned interval covers, to widen each. `None` when
    /// too wide to name them.
    fn interval_chars(abs: Option<crate::engine::value::Num>) -> Option<Vec<char>> {
        /// Past this, widening per entry costs more than it keeps, and the whole
        /// table goes at once.
        const MOST: i64 = 4096;
        let num = abs?;
        let (lo, hi) = (num.lo.max(0), num.hi.min(i64::from(char::MAX as u32)));
        (hi - lo < MOST).then(|| (lo..=hi).filter_map(|n| u32::try_from(n).ok().and_then(char::from_u32)).collect())
    }

    /// The characters a scanned number may name: the one it is, or the few its
    /// interval lists. `None` when too many to widen each.
    fn scanned_chars(&self, scanned: Option<i64>, abs: Option<crate::engine::value::Num>) -> Option<Vec<char>> {
        let limit = usize::from(self.limits.value_set).max(1) as i64;
        let members: Vec<i64> = match scanned {
            Some(n) => vec![n],
            None => {
                let num = abs?;
                let width = num.hi.checked_sub(num.lo)?;
                if width >= limit {
                    return None;
                }
                (num.lo..=num.hi).collect()
            }
        };
        (members.len() as i64 <= limit)
            .then(|| members.iter().filter_map(|n| u32::try_from(*n).ok().and_then(char::from_u32)).collect())
    }

    pub(crate) fn char_code_sym(&mut self, table: CodeTable, c: char) -> Sym {
        let t = table.as_str();
        self.intern_keyed((crate::engine::tex::KeyKind::Code, crate::engine::tex::StaticText(t), c.into()), |s| {
            *s = format!("{CODE}{t}{c}")
        })
    }

    /// The slot for every character of a table. Real entries are one
    /// character long, so `{CODE}any` is none of them.
    fn any_code_sym(&mut self, table: CodeTable) -> Sym {
        let t = table.as_str();
        self.intern_keyed((crate::engine::tex::KeyKind::AnyCode, crate::engine::tex::StaticText(t), 0), |s| {
            *s = format!("{CODE}{t}{CODE}any")
        })
    }

    /// A write through an unpinned character number may reach any entry
    /// `index` spans (all for `None`): each holds its old code or `value`.
    pub(crate) fn weaken_code_table(&mut self, table: CodeTable, index: Option<&Num>, value: &Value, global: bool) {
        let any = self.any_code_sym(table);
        self.reach_family(any, index, value, global);
    }

    /// A character's initial code in the table's form. Math codes are packed
    /// where the engine packs them.
    fn code_default(&self, table: CodeTable, c: char) -> i64 {
        let value = table.default_for(c);
        match table {
            CodeTable::Math => crate::engine::builtins::pack_math_code(value, self.out.plugins.engine),
            _ => value,
        }
    }

    /// What `c`'s entry holds: its code, one of a few, or unknown. Unpinned
    /// writes that may have named it add what they stored.
    fn code_value(&mut self, table: CodeTable, c: char) -> Value {
        let sym = self.char_code_sym(table, c);
        let own = match self.env.get(sym).map(|b| b.value.clone()) {
            Some(own) => {
                let _ = self.env.value(sym);
                own
            }
            None => Value::Int(self.code_default(table, c)),
        };
        let any = self.any_code_sym(table);
        self.family_value(any, Some(i64::from(c as u32)), own)
    }

    /// [`Machine::char_code`], `None` where it is not one known code.
    pub(crate) fn char_code_known(&mut self, table: CodeTable, c: char) -> Option<i64> {
        self.code_value(table, c).as_int()
    }

    /// tex.web § 1288 (`case_shift`): each character with a non-zero
    /// `\lccode`/`\uccode` becomes that character, keeping its category.
    /// Control sequences pass through. The result goes back into the input.
    fn case_shift(&mut self, table: CodeTable) {
        let body = self.read_general_text();
        let shift =
            |c: char, code: i64| u32::try_from(code).ok().and_then(char::from_u32).filter(|s| *s != '\0').unwrap_or(c);
        let mut shifted = Vec::with_capacity(body.len());
        for t in body.iter() {
            let Tok::Chr(c, cat) = t.tok else {
                shifted.push(*t);
                continue;
            };
            let value = self.code_value(table, c);
            let most = usize::from(self.limits.value_set);
            let codes = match value {
                Value::Int(code) => vec![code],
                Value::Num { num, .. } if num.hi.saturating_sub(num.lo) < most as i64 => (num.lo..=num.hi).collect(),
                _ => value.exact_ints().filter(|v| v.len() <= most).unwrap_or_default(),
            };
            let token = |code: i64| Token::new(Tok::Chr(shift(c, code), cat), t.span);
            // A code a join left one of a few: a path for each where the
            // category shapes what reads it, else one of the characters.
            let mut taken = None;
            shifted.push(match codes[..] {
                [code] => token(code),
                [] if matches!(cat, Catcode::Letter | Catcode::Other) => self.unknown_text(Unk::Any, t.span),
                [] => Token::new(Tok::Chr(crate::engine::tex::UNKNOWN_ANY, cat), t.span),
                _ if !matches!(cat, Catcode::Letter | Catcode::Other)
                    && self.split(self.unknown, t.span, codes.len(), |_, arm| {
                        taken = Some(codes[arm]);
                        true
                    }) =>
                {
                    token(taken.unwrap_or(c as i64))
                }
                _ => {
                    let texts = codes.iter().map(|&code| Rc::from([token(code)])).collect();
                    self.one_of(texts, t.span)
                }
            });
        }
        self.push_tokens(Rc::from(shifted));
    }

    /// tex.web § 434 `scan_char_num`: a character code past the engine's
    /// last is "Bad character code" and reads as 0.
    pub(crate) fn char_num(&mut self, code: Option<i64>, span: Span) -> Option<i64> {
        let most = if self.out.plugins.engine.has_unicode_math() { 0x10_ffff } else { 255 };
        match code {
            Some(c) if !(0..=most).contains(&c) => {
                self.diagnose(Severity::Warning, "invalid-code", span, format!("Bad character code ({c})"));
                Some(0)
            }
            code => code,
        }
    }

    fn assign_catcode(&mut self, span: Span) {
        self.abs = None;
        self.abs_exact = None;
        let id = self.scan_begin();
        let code = self.scan_number();
        let code = self.char_num(code, span);
        let parts = self.take_index();
        let abs = parts.as_deref().and_then(hull);
        let chars = self.scanned_chars(code, abs);
        self.read_equals();
        self.abs = None;
        self.abs_exact = None;
        let cat = self.scan_number();
        let cat_abs = self.abs.take();
        self.abs_exact = None;
        let catcode = cat.and_then(|n| Catcode::from_u8(n as u8));
        // A cut dropped the text the operands stood in: the assignment is the
        // skipped region's, whose category changes are assumed put back.
        if (self.scan_end(id) || self.cutting()) && (chars.is_none() || catcode.is_none()) {
            return self.diagnose(
                Severity::Assumption,
                "region-catcodes",
                span,
                "a \\catcode in a skipped expansion lost its operands to the cut. Categories are assumed unchanged"
                    .into(),
            );
        }
        if chars.as_ref().is_some_and(Vec::is_empty) {
            return;
        }
        // The categories the value may be, one bit each.
        let cats: u16 = match (catcode, cat_abs) {
            (Some(c), _) => 1 << c as u8,
            (None, Some(n)) if n.lo <= 15 && n.hi >= 0 => (n.lo.max(0)..=n.hi.min(15)).fold(0, |m, k| m | 1 << k),
            _ => u16::MAX,
        };
        let (Some(ch), Some(catcode)) = (chars.as_ref().filter(|c| c.len() == 1).map(|c| c[0]), catcode) else {
            // Each character it may name keeps its category or takes one of
            // `cats`, each interval of them apart.
            let parts: Vec<Option<Num>> = match (&chars, parts) {
                (None, Some(parts)) => parts.into_iter().map(Some).collect(),
                _ => vec![abs],
            };
            let lone = parts.len() == 1;
            for part in parts {
                match chars.clone().or_else(|| Self::interval_chars(part)) {
                    // One character takes one of `cats`, each of several keeps
                    // its own or takes one.
                    Some(chars) => {
                        let one = lone && chars.len() == 1;
                        for ch in chars {
                            let old = if one { 0 } else { self.catcodes.cats(ch) };
                            self.set_catcode_may(ch, old | cats);
                        }
                    }
                    None => self.set_catcodes_reach(part, cats, span),
                }
            }
            return self.diagnose(
                Severity::Imprecision,
                "unknown-catcode",
                span,
                "\\catcode of a character or with a value satex could not pin down. Each category it may name is its old one or the one assigned".into(),
            );
        };
        self.set_catcode(ch, catcode);
        // `\ExplSyntaxOn` changes catcodes from inside the kernel. The change
        // belongs to the file line that asked for it.
        let at = self.raised_at(span);
        self.occurrence(OccKind::Catcode, ch.to_string(), Some((catcode as u8).to_string()), at);
    }

    /// `\input⟨file name⟩` (tex.web § 537): the file is read next.
    fn load_command(&mut self, span: Span, kind: LoadKind) {
        let name = self.read_file_name();
        self.load(&name, kind, span, Vec::new(), None);
    }

    /// `\write⟨number⟩{…}` (tex.web § 1350): text is expanded when written, at
    /// once after `\immediate` (tex.web § 1375), else at shipout (§ 1370),
    /// a whatsit till then. Stream 18 is the shell, run only with shell escape.
    fn write_stream(&mut self, span: Span) {
        let immediate = std::mem::take(&mut self.prefixes.immediate);
        let stream = self.scan_number();
        let text = self.read_general_text();
        if !immediate {
            // What the call records: its text as a shipout now would expand it.
            let shown = crate::analysis::observe::shipped_later(self, &text);
            self.write_facts(stream, &shown, false, span);
            return self.defer(crate::analysis::machine::Whatsit::Write { stream, text: text.into(), span });
        }
        let text = self.expand_tokens(Rc::from(text));
        self.write_text(stream, text, true, span);
    }

    /// An expanded `\write` text written now, recorded when `immediate`. One
    /// of several texts: now, a path per text, so the file holds it exactly;
    /// at shipout, a write per text, the files joined.
    pub(crate) fn write_text(&mut self, number: Option<i64>, mut text: Vec<Token>, immediate: bool, span: Span) {
        if let Some((i, texts)) =
            text.iter().enumerate().find_map(|(i, t)| self.one_of_members(*t).filter(|m| m.len() > 1).map(|m| (i, m)))
        {
            if !immediate {
                // Past `limits.meaning_set` squared texts, each is unknown text of its class.
                let bound = usize::from(self.cfg.limits.meaning_set).pow(2);
                let n = text
                    .iter()
                    .filter_map(|t| self.one_of_members(*t))
                    .fold(1usize, |n, m| n.saturating_mul(m.len().max(1)));
                if n <= bound {
                    let texts: Vec<Vec<Token>> =
                        texts.iter().map(|m| [&text[..i], &m[..], &text[i + 1..]].concat()).collect();
                    return self.apart(texts, |m, t| m.write_text(number, t, false, span));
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
                    return self.write_text(number, text, true, span);
                }
            }
        }
        // tex.web § 1370: printed to the file, broken at `\newlinechar` (§ 59).
        let newlinechar = self.intern("newlinechar");
        let newline = self.env.value(newlinechar).as_int().and_then(|c| u32::try_from(c).ok()).and_then(char::from_u32);
        let to = crate::engine::tex::Selector::File { newline };
        let escape = self.escape_char();
        let file = self.as_written(&text);
        let line = crate::engine::tex::detokenize_in(&file, &self.out.interner, escape, &self.catcodes, to);
        self.write_output(number, &line);
        if number == Some(18) {
            self.run_shell(&line);
        }
        if immediate {
            self.write_facts(number, &text, true, span);
        }
    }

    /// `text` as a file or a `\scantokens` pseudo file holds it: unknown
    /// text is one character that reads back as unknown text of its class
    /// ([`crate::engine::tex::Mouth::next_with`]).
    fn as_written(&mut self, text: &[Token]) -> Vec<Token> {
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
    fn write_facts(&mut self, number: Option<i64>, text: &[Token], immediate: bool, span: Span) {
        crate::analysis::observe::write(self, text, number.unwrap_or(-1));
        let text = self.text_of(text);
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
        let open = (0..16).contains(&stream) && self.write_open(stream) != Some(false);
        if immediate && stream != 18 && !open {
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
    fn font_def(&mut self, by: Sym, span: Span) {
        self.load_font(by, span);
    }

    /// `\openin⟨number⟩=⟨file name⟩` (tex.web § 1275). The name resolves as the
    /// engine would, so `\ifeof` answers for real.
    fn open_in(&mut self, by: Sym, span: Span) {
        let stream = self.scan_stream(by, span);
        self.read_equals();
        let name = self.read_file_name();
        let base = self.base().to_path_buf();
        self.early_tool_file(&name);
        // A file this run wrote is read as written (tex.web § 537), as `\input` does.
        let path = match self.written_text(&name).flatten() {
            Some(_) => Some(base.join(name.trim())),
            None => self.resolver_mut().resolve(&name, LoadKind::Input, &base),
        };
        if let Some(path) = &path {
            self.note_read_file(path);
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
        let text = bytes.map(|b| self.pick_text(by, span, crate::engine::source::decode(&b)));
        let lines = text.map(|t| t.lines().map(str::to_string).collect::<Vec<_>>());
        self.set_stream(stream, lines);
    }

    /// `\read⟨number⟩to⟨cs⟩` (tex.web § 1225): one line becomes the replacement
    /// text.
    fn read_line_into(&mut self, by: Sym, span: Span) {
        self.env.effective += 1;
        self.side_effects += 1;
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

    /// File name and whether it has a `"` quoted part (for XeTeX `\font`).
    pub(crate) fn read_file_name_quoted(&mut self) -> (String, bool) {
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
                    {
                        self.unread(t);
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
    fn message(&mut self, by: Sym, span: Span) {
        let name = self.name(by).to_string();
        let raw = self.read_undelimited();
        let expanded = self.expand_tokens(Rc::from(raw.clone()));
        // tex.web § 1280: shown as `show_token_list` shows it, `\Join ` with its space.
        let escape = self.escape_char();
        let text = crate::engine::tex::detokenize_in(
            &expanded,
            &self.out.interner,
            escape,
            &self.catcodes,
            crate::engine::tex::Selector::NewString,
        );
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
            if self
                .out
                .facts
                .raised
                .iter()
                .any(|r| r.name == name && r.text == text && r.context.as_ref() == context.as_ref())
            {
                continue;
            }
            self.out.facts.raised.push(crate::analysis::facts::RaisedError {
                name,
                text: text.to_string(),
                span: at,
                context: context.clone(),
                certain,
            });
        }
    }
}

/// tex.web § 298 (`print_cmd_chr`): a character meaning is named by one fixed
/// phrase per command code, never by the category's number.
fn char_meaning_text(c: char, cat: Catcode) -> String {
    let phrase = match cat {
        Catcode::Begin => "begin-group character",
        Catcode::End => "end-group character",
        Catcode::Math => "math shift character",
        Catcode::Tab => "alignment tab character",
        Catcode::Param => "macro parameter character",
        Catcode::Sup => "superscript character",
        Catcode::Sub => "subscript character",
        Catcode::Space => "blank space",
        Catcode::Letter => "the letter",
        _ => "the character",
    };
    format!("{phrase} {c}")
}

/// tex.web §§ 1238-1240: `\advance` is 32-bit addition, which wraps.
/// `\multiply` uses `mult_integers` (count) or `nx_plus_y` (dimension, up to
/// `\maxdimen`), `\divide` uses `x_over_n`. `None` is "Arithmetic overflow".
pub(crate) fn int_arith(a: i64, b: i64, op: Arith, dimen: bool) -> Option<i64> {
    match op {
        Arith::Advance => Some(value::wrap(a + b)),
        Arith::Multiply => value::mult_and_add(a, b, 0, if dimen { value::MAX_DIMEN } else { value::MAX_INT }),
        Arith::Divide => value::x_over_n(a, b),
    }
}

/// [`int_arith`] on unbounded integers, for interval corners ([`Num::lift`]).
/// `None` for a zero divisor or past `i64`: an overflowing corner.
fn ideal_arith(a: i64, b: i64, op: Arith) -> Option<i64> {
    match op {
        Arith::Advance => a.checked_add(b),
        Arith::Multiply => a.checked_mul(b),
        Arith::Divide => a.checked_div(b),
    }
}

/// tex.web § 1239: glues add componentwise. A higher order of infinity
/// replaces a lower one instead of adding.
fn add_glue(a: Glue, b: Glue) -> Glue {
    let combine = |mut x: value::Stretch, y: value::Stretch| {
        if x.amount == 0 {
            x.order = 0;
        }
        if x.order == y.order {
            x.amount = i64::from((x.amount as i32).wrapping_add(y.amount as i32));
        } else if x.order < y.order && y.amount != 0 {
            x = y;
        }
        x
    };
    Glue {
        width: i64::from((a.width as i32).wrapping_add(b.width as i32)),
        stretch: combine(a.stretch, b.stretch),
        shrink: combine(a.shrink, b.shrink),
    }
}

/// tex.web § 1240: scale glue width and components, keep infinity orders.
fn scale_glue(g: Glue, n: i64, op: Arith) -> Option<Glue> {
    let scale = |x: i64| -> Option<i64> { int_arith(x, n, op, true).filter(|_| op != Arith::Advance) };
    Some(Glue {
        width: scale(g.width)?,
        stretch: value::Stretch { amount: scale(g.stretch.amount)?, order: g.stretch.order },
        shrink: value::Stretch { amount: scale(g.shrink.amount)?, order: g.shrink.order },
    })
}

/// All a count or dimension register may hold. A count holds any 32-bit
/// word, since `\advance` wraps (tex.web § 1238). An unfollowed dimension is
/// within `\maxdimen`: assignments pass `attach_sign` (tex.web § 460), and
/// `\advance` past it leaves its own interval.
/// The interval spanning every part.
fn hull(parts: &[Num]) -> Option<Num> {
    parts.iter().copied().reduce(|a, b| a.join(&b))
}

fn register_top(kind: RegKind) -> Option<Num> {
    match kind {
        RegKind::Count => Some(Num::range(value::WORD_MIN, value::WORD_MAX)),
        RegKind::Dimen => Some(Num::full(true)),
        _ => None,
    }
}

/// tex.web § 435 (`scan_four_bit_int`): stream numbers are 0..15. "Bad
/// number" names stream 0 (probed: `\closein99` closes stream 0).
impl Machine<'_> {
    /// A stream's ⟨4-bit number⟩ (tex.web § 435: outside 0..=15 it is "Bad
    /// number" and 0). One read in an interval parts the path per stream it
    /// may name, the register it came from narrowed to match, so a later
    /// read of that register names the same stream. `None`: any stream.
    fn scan_stream(&mut self, by: Sym, span: Span) -> Option<i64> {
        self.abs_from = None;
        if let Some(n) = self.scan_number() {
            return Some(four_bit(n));
        }
        let from = self.abs_from.take();
        let mut arms: Vec<(i64, Num)> = Vec::new();
        for p in self.take_index()? {
            arms.extend((p.lo.max(0)..=p.hi.min(15)).map(|s| (s, Num::exact(s))));
            if p.lo < 0 {
                arms.push((0, Num::range(p.lo, p.hi.min(-1))));
            }
            if p.hi > 15 {
                arms.push((0, Num::range(p.lo.max(16), p.hi)));
            }
        }
        if let [(s, _), rest @ ..] = &arms[..]
            && rest.iter().all(|(t, _)| t == s)
        {
            return Some(*s);
        }
        let mut stream = None;
        self.split(by, span, arms.len(), |m, arm| {
            let (s, part) = arms[arm];
            m.refine_from(from, part);
            stream = Some(s);
            true
        });
        stream
    }
}

fn four_bit(n: i64) -> i64 {
    if (0..16).contains(&n) { n } else { 0 }
}

fn zero_of(kind: RegKind) -> Value {
    match kind {
        RegKind::Dimen => Value::Dimen(0),
        RegKind::Skip => Value::Glue(Glue::default()),
        RegKind::MuSkip => Value::MuGlue(Glue::default()),
        RegKind::Toks => Value::Toks(Rc::from(Vec::new())),
        _ => Value::Int(0),
    }
}

/// Lower-case roman numerals, as `\romannumeral` writes them.
fn roman(value: i64) -> String {
    const NUMERALS: [(i64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    if value <= 0 {
        return String::new();
    }
    let mut left = value;
    let mut out = String::new();
    for (amount, numeral) in NUMERALS {
        while left >= amount {
            out.push_str(numeral);
            left -= amount;
        }
    }
    out
}

impl Machine<'_> {
    /// `\advance`, `\multiply`, `\divide` (tex.web §§ 1238–1240). `\multiply`
    /// and `\divide` keep the register on error. `\advance` wraps, so a sum
    /// leaving 32 bits may be anything. An unknown operand is any value.
    /// While a join left the register and the operand few enough exact
    /// values, the set lift applies the operation member by member
    /// (`current_x`, `operand_x`); otherwise the interval version below.
    #[allow(clippy::too_many_arguments)]
    fn abs_arith(
        &mut self,
        quantity: Quantity,
        current: Option<Num>,
        current_x: Option<Vec<i64>>,
        operand: Option<Num>,
        operand_x: Option<Vec<i64>>,
        op: Arith,
        span: Span,
    ) -> Value {
        self.abs_from = None;
        let dimen = quantity == Quantity::Dimen;
        let Some(current) = current else { return Value::Unknown };
        if let (Some(xs), Some(ys)) = (&current_x, &operand_x)
            && xs.len() * ys.len() <= 64
        {
            // Kept on error, the way `\multiply`/`\divide` keep the register
            // (`\advance`'s `int_arith` always wraps, never errs): every
            // member that erred for some operand joins in the whole of
            // `current` (its abstract value before the operation), the way
            // the interval fallback below joins in the whole interval.
            let mut out: Vec<i64> = Vec::new();
            let mut any_err = false;
            for &x in xs {
                for &y in ys {
                    match int_arith(x, y, op, dimen) {
                        Some(v) if !out.contains(&v) => out.push(v),
                        Some(_) => {}
                        None => any_err = true,
                    }
                }
            }
            if any_err {
                // Every member erred: TeX's error on every run.
                if out.is_empty() {
                    self.diagnose(Severity::Warning, "arithmetic-overflow", span, "Arithmetic overflow".into());
                } else {
                    self.possible_tex_error("Arithmetic overflow", span);
                }
                for &x in xs {
                    if !out.contains(&x) {
                        out.push(x);
                    }
                }
            }
            if out.len() <= self.env.sets.values {
                out.sort_unstable();
                return match out[..] {
                    [n] => Value::from_num(quantity, Num::exact(n)),
                    _ => Value::OneOf(out.into_iter().map(|n| Value::from_num(quantity, Num::exact(n))).collect()),
                };
            }
        }
        let advance = matches!(op, Arith::Advance);
        let operand = operand.unwrap_or_else(|| {
            if dimen && advance { Num::full(true) } else { Num::range(value::WORD_MIN, value::WORD_MAX) }
        });
        // `\multiply` errs past its `max_answer`. `\advance` and `\divide` wrap
        // (x_over_n of -2^31 by -1).
        let range = match op {
            Arith::Multiply if dimen => (-value::MAX_DIMEN, value::MAX_DIMEN),
            Arith::Multiply => (-value::MAX_INT, value::MAX_INT),
            _ => (value::WORD_MIN, value::WORD_MAX),
        };
        let (num, err) = Num::lift(
            &[&current, &operand],
            range,
            op != Arith::Multiply,
            |v| int_arith(v[0], v[1], op, dimen),
            |v| ideal_arith(v[0], v[1], op),
        );
        // `mult_and_add` and `x_over_n` of -2^31 on 32 bits (`negate` wraps) may
        // give -2^31 … 0 where unbounded integers do not.
        let exact = current.lo == current.hi && operand.lo == operand.hi;
        let num = if op != Arith::Advance && !exact && (current.lo == value::WORD_MIN || operand.lo == value::WORD_MIN)
        {
            num.map(|n| n.join(&Num::range(value::WORD_MIN, 0)))
        } else {
            num
        };
        let num = match num {
            Some(num) if err => {
                self.possible_tex_error("Arithmetic overflow", span);
                num.join(&current)
            }
            Some(num) => num,
            None => {
                self.diagnose(Severity::Warning, "arithmetic-overflow", span, "Arithmetic overflow".into());
                current
            }
        };
        Value::from_num(quantity, num)
    }

    /// The members a register's set holds as intervals: its exact values,
    /// or the intervals a join left ([`Value::member_nums`]).
    /// Only when their hull is `whole`, the operand the test read.
    fn members_of(&self, sym: Sym, exact: Option<&[i64]>, whole: Num) -> Option<Vec<Num>> {
        let members = match exact {
            Some(exact) => exact.iter().map(|&n| Num::exact(n)).collect(),
            None => self.env.get(sym).and_then(|b| b.value.member_nums())?,
        };
        (members.iter().copied().reduce(|a, b| a.join(&b)) == Some(whole)).then_some(members)
    }

    /// `\ifnum`/`\ifdim` on abstract numbers, decided when the intervals decide.
    /// An undecided test of a register against a known value is remembered so
    /// each arm learns its implication ([`Machine::narrowing`]).
    #[allow(clippy::type_complexity)]
    #[allow(clippy::too_many_arguments)]
    fn decide_numbers(
        &mut self,
        xs: Option<Num>,
        xs_exact: Option<Vec<i64>>,
        relation: Option<char>,
        ys: Option<Num>,
        ys_exact: Option<Vec<i64>>,
        (a, b): (Option<i64>, Option<i64>),
        (from_a, from_b): (Option<From>, Option<From>),
    ) -> Option<bool> {
        self.narrowing = None;
        let relation = relation?;
        // Both sides read the same register or typed number, each plus a constant.
        // That source holds one value on this path, so the constants decide.
        if let (Some((x, kx, cx)), Some((y, ky, cy))) = (from_a, from_b)
            && (x, kx) == (y, ky)
        {
            return Num::exact(cx).compare(relation, &Num::exact(cy));
        }
        // A register a join left a set of values or intervals is decided
        // member by member: every pair of members gives the same answer.
        let members = |exact: &Option<Vec<i64>>, from: Option<From>, whole: Option<Num>| {
            let from = from.filter(|f| f.2 == 0);
            whole.and_then(|w| from.and_then(|(sym, ..)| self.members_of(sym, exact.as_deref(), w)).or(Some(vec![w])))
        };
        if let (Some(xm), Some(ym)) = (members(&xs_exact, from_a, xs), members(&ys_exact, from_b, ys))
            && let Some(Some(answer)) =
                alike_option(xm.iter().flat_map(|x| ym.iter().map(move |y| x.compare(relation, y))))
        {
            return Some(answer);
        }
        let decided = match (&xs, &ys) {
            (Some(x), Some(y)) => x.compare(relation, y),
            _ => None,
        };
        if decided.is_some() {
            return decided;
        }
        // A register on either side against a known number. On the right, the
        // relation reads the other way round.
        let flipped = match relation {
            '<' => '>',
            '>' => '<',
            r => r,
        };
        // Against an interval, each arm takes the end that keeps every
        // member: `x<y` gives `x<y.hi`, its failure `x>=y.lo`.
        let bounds = |relation: char, exact: Option<i64>, other: Option<Num>| match (exact, other, relation) {
            (Some(n), ..) => Some((n, n)),
            (None, Some(o), '<') => Some((o.hi, o.lo)),
            (None, Some(o), '>') => Some((o.lo, o.hi)),
            _ => None,
        };
        // `x+c` against a bound is `x` against the bound less `c`.
        let less = |c: i64, n: Num, exact: Option<Vec<i64>>, (p, q): (i64, i64)| {
            let d = |v: i64| v.saturating_sub(c);
            (Num::range(d(n.lo), d(n.hi)), exact.map(|e| e.into_iter().map(d).collect()), (d(p), d(q)))
        };
        self.narrowing = match (from_a, xs, bounds(relation, b, ys), from_b, ys, bounds(flipped, a, xs)) {
            (Some((sym, dimen, c)), Some(x), Some(bound), ..) => {
                let (x, exact, bound) = less(c, x, xs_exact, bound);
                Some((sym, dimen, x, exact, relation, bound))
            }
            (_, _, _, Some((sym, dimen, c)), Some(y), Some(bound)) => {
                let (y, exact, bound) = less(c, y, ys_exact, bound);
                Some((sym, dimen, y, exact, flipped, bound))
            }
            _ => None,
        };
        None
    }
}

/// An operand of a comparison: its interval, exact members, value and register.
type Operand = (Option<Num>, Option<Vec<i64>>, Option<i64>, Option<From>);

/// pdfTeX's `\ifpdfabsnum`/`\ifpdfabsdim`: both operands as absolute
/// values; the register is dropped, so no arm narrows it.
fn absolute(abs: bool, [x, y]: [Operand; 2]) -> (Operand, Operand) {
    if !abs {
        return (x, y);
    }
    let f = |(n, e, v, _): Operand| -> Operand {
        (n.map(|n| n.abs()), e.map(|e| e.into_iter().map(i64::abs).collect()), v.map(i64::abs), None)
    };
    (f(x), f(y))
}

/// The common answer when every member gives one and all agree.
fn alike_option(answers: impl Iterator<Item = Option<bool>>) -> Option<Option<bool>> {
    let answers: Option<Vec<bool>> = answers.collect();
    answers.map(|a| alike(a.into_iter()))
}

/// Common answer if all members agree, else `None`.
fn alike(mut answers: impl Iterator<Item = bool>) -> Option<bool> {
    let first = answers.next()?;
    answers.all(|x| x == first).then_some(first)
}

/// An engine's startup primitives: the one name of each, `None` when several
/// share the modeled meaning, and the primitive each name means.
#[derive(Default)]
struct Primitives {
    names: crate::fixed::HashMap<Primitive, Option<String>>,
    by_name: crate::fixed::HashMap<String, Primitive>,
}

/// `f` of `engine`'s [`Primitives`], built once per thread and engine.
fn with_primitives<R>(engine: crate::project::config::Engine, f: impl FnOnce(&Primitives) -> R) -> R {
    thread_local! {
        static CACHE: std::cell::RefCell<Vec<(crate::project::config::Engine, Primitives)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let at = cache.iter().position(|(e, _)| *e == engine).unwrap_or_else(|| {
            let mut interner = crate::engine::tex::Interner::default();
            let mut all = Primitives::default();
            for (sym, meaning) in crate::engine::builtins::initial_meanings(&mut interner, engine) {
                let Meaning::Primitive(q) = meaning else { continue };
                let name = interner.name(sym).to_string();
                all.by_name.insert(name.clone(), q);
                // tex.web § 226: primitives are control words of letters and a few
                // control symbols. Other entries model macros, such as expl3's `\use:e`.
                if name.chars().all(|c| c.is_ascii_alphabetic()) || name.chars().count() == 1 {
                    all.names
                        .entry(q)
                        .and_modify(|seen| {
                            if seen.as_deref() != Some(name.as_str()) {
                                *seen = None;
                            }
                        })
                        .or_insert(Some(name));
                }
            }
            cache.push((engine, all));
            cache.len() - 1
        });
        f(&cache[at].1)
    })
}

/// The engine's one name for a primitive, or `None` when several share the
/// modeled meaning.
fn primitive_name(engine: crate::project::config::Engine, p: Primitive) -> Option<String> {
    with_primitives(engine, |all| all.names.get(&p).cloned().flatten())
}

/// Whether `name` is an engine primitive meaning `p` at startup.
/// `\aftergroup` is. The `\relax` `\csname` gives an unknown name is not.
fn is_primitive_named(engine: crate::project::config::Engine, name: &str, p: Primitive) -> bool {
    with_primitives(engine, |all| all.by_name.get(name) == Some(&p))
}

/// How many tokens of a call's input `params` match (tex.web §§ 392-399),
/// `get` giving them one by one. `None` where the input runs out, is
/// opaque or does not match.
fn reach(params: &ParameterText, get: &mut impl FnMut(usize) -> Option<Token>) -> Option<usize> {
    use crate::engine::tex::ParamItem;
    let (items, mut i, mut k) = (&params.items, 0, 0);
    while k < items.len() {
        if let ParamItem::Lit(tok) = items[k] {
            if get(i)?.tok != tok {
                return None;
            }
            (i, k) = (i + 1, k + 1);
            continue;
        }
        let delimiter: Vec<Tok> = items[k + 1..]
            .iter()
            .map_while(|item| match item {
                ParamItem::Lit(t) => Some(*t),
                ParamItem::Param(..) => None,
            })
            .collect();
        if delimiter.is_empty() {
            while get(i)?.is_space() {
                i += 1;
            }
        }
        let mut depth = 0usize;
        loop {
            let t = get(i)?;
            if depth == 0 && !delimiter.is_empty() {
                let mut found = true;
                for (j, d) in delimiter.iter().enumerate() {
                    if get(i + j)?.tok != *d {
                        found = false;
                        break;
                    }
                }
                if found {
                    i += delimiter.len();
                    break;
                }
            }
            i += 1;
            if t.is_cat(Catcode::Begin) {
                depth += 1;
            } else if t.is_cat(Catcode::End) {
                depth = depth.checked_sub(1)?;
            }
            if depth == 0 && delimiter.is_empty() {
                break;
            }
        }
        k += 1 + delimiter.len();
    }
    Some(i)
}

/// The names a name with unknown number characters may be: each such
/// character one it may equal ([`crate::engine::tex::unknown_number_chars`]).
/// A `\csname` over it looks them up, a definition through it reaches them.
pub(crate) fn number_spellings(name: &str) -> Vec<String> {
    let mut candidates = vec![String::new()];
    for c in name.chars() {
        let options: Vec<char> = crate::engine::tex::unknown_number_chars(c).map_or(vec![c], |cs| cs.chars().collect());
        candidates =
            candidates.iter().flat_map(|p| options.iter().map(move |o| format!("{p}{o}"))).take(10_000).collect();
    }
    candidates
}
