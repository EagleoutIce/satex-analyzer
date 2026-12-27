//! Math operands, scans and expansion into token lists.

use super::*;
use crate::analysis::facts::Code;

impl<'a> Machine<'a> {
    /// Run a token list to completion, then return.
    pub fn run_tokens(&mut self, toks: Rc<[Token]>) {
        if toks.is_empty() {
            return;
        }
        // Before or after a run (`\everyjob`, a query) nothing has put the stack under this one.
        if self.stack_base == 0 {
            return self.on_own_stack(|m| m.run_tokens(toks));
        }
        self.within_boundary(toks, |m, base| {
            m.drive(Unit::Command, |m| m.input.len() <= base);
        });
    }

    /// `f` with `toks` to read above a boundary, `base` being the input's depth then. What `f`
    /// leaves of them is dropped.
    #[inline]
    fn within_boundary<R>(&mut self, toks: Rc<[Token]>, f: impl FnOnce(&mut Self, usize) -> R) -> R {
        self.input.push(Frame::Boundary);
        let base = self.input.len();
        self.push_tokens(toks);
        let ran_out = self.scratch.ran_out;
        let out = f(self, base);
        self.scratch.ran_out = ran_out;
        while self.input.len() >= base {
            self.pop_frame();
        }
        out
    }

    /// Whether the command adds nothing to a math list, so a script after it is still the next atom:
    /// a whatsit, an assignment other than a math character, a prefix, a message or a deferred token.
    pub(super) fn script_transparent(&self, sym: Sym) -> bool {
        use crate::engine::builtins::{PdfOp, Primitive as P, Syntax};
        match self.env.meaning(sym) {
            Meaning::Primitive(
                P::Pdf(PdfOp::Literal | PdfOp::Special)
                | P::Command(Syntax::PdfColorStack | Syntax::Whatsit | Syntax::OpenOut | Syntax::CloseOut)
                | P::Prefix(_)
                | P::IgnoreSpaces
                | P::Write
                | P::Message { .. },
            ) => true,
            Meaning::Primitive(p) => crate::engine::builtins::assignment(p),
            Meaning::Register(kind, _) => {
                !matches!(kind, crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar)
            }
            _ => false,
        }
    }

    /// tex.web §§ 1151, 1158, 1163, 1165, 1176: a script, `\underline`, `\overline`, `\mathord` … `\mathinner`,
    /// `\radical` and `\mathaccent` take the next token as operand ([`Machine::math_operand`]), also a library macro's
    /// (`\sqrt`'s `\radical`), whose operand the document may give.
    pub(crate) fn await_math_operand(&mut self, at: Span) {
        if self.mode.meets(crate::engine::mode::Modes::ANY_MATH) && !self.reading_format() {
            self.math_operand = Some(at);
        }
    }

    /// tex.web § 1151 `scan_math`: after expansion, spaces and `\relax`, the operand is a character, a math character or `{`
    /// (explicit or implicit). Else "Missing { inserted" (§ 403): TeX reads the token again in the math group it opened.
    /// An undecided meaning or mode makes the error possible; the path reads on without the group, approximately.
    /// `true` when the group opened.
    pub(super) fn math_operand(&mut self, token: Token) -> bool {
        let Some(at) = self.math_operand else { return false };
        let fits = match token.tok {
            Tok::Cs(sym) if self.is_unknown_marker(sym) => Some(None),
            Tok::Cs(sym) => self.operand_meaning(sym),
            Tok::Chr(c, Catcode::Active) => {
                let sym = self.active_sym(c);
                self.operand_meaning(sym)
            }
            Tok::Chr(crate::engine::tex::UNKNOWN_ANY, _) => Some(None),
            Tok::Param(_) => None,
            Tok::Chr(c, _) => match self.category_of(token) {
                Some(Catcode::Space) => None,
                Some(Catcode::Begin) => Some(Some(true)),
                Some(Catcode::Letter | Catcode::Other) => self.math_char_operand(c),
                Some(_) => Some(Some(false)),
                None => Some(None),
            },
        };
        let Some(fits) = fits else { return false };
        let math = self.mode.within(crate::engine::mode::Modes::ANY_MATH);
        // The `{` put in is the operand, read next.
        self.math_operand = self.math_operand.filter(|_| fits == Some(false) && math);
        match fits {
            Some(true) => {
                if self.category_of(token) != Some(Catcode::Begin) && !self.implicit_begin(token) && self.degree_read()
                {
                    self.math_operand = Some(token.span);
                }
                false
            }
            Some(false) if math => {
                self.diagnose(Code::MissingLeftBrace, token.span, "missing { inserted".into());
                self.unread(token);
                self.unread(Token::new(Tok::Chr('{', Catcode::Begin), token.span));
                true
            }
            _ => {
                self.degree_read();
                self.possible_tex_error("Missing { inserted", at);
                self.diagnose(
                    Code::MathOperandUndecided,
                    at,
                    "the operand after this may be no character or `{`: TeX may insert a `{` here".into(),
                );
                false
            }
        }
    }

    fn implicit_begin(&self, token: Token) -> bool {
        token.cs().is_some_and(|sym| matches!(self.env.meaning(sym), Meaning::Char(_, Catcode::Begin)))
    }

    /// `sym`'s operand meaning for `scan_math` ([`Machine::math_operand`]): `None` when skipped or expanded on the way,
    /// else whether it is an operand; `Some(None)` when its meanings disagree.
    pub(super) fn operand_meaning(&mut self, sym: Sym) -> Option<Option<bool>> {
        use crate::engine::tex::RegKind;
        let of = |m: &mut Self, meaning: &Meaning| match meaning {
            Meaning::Undefined | Meaning::Primitive(Primitive::Relax) | Meaning::Char(_, Catcode::Space) => None,
            meaning if m.expandable_meaning(meaning) => None,
            Meaning::Char(_, Catcode::Begin)
            | Meaning::Register(RegKind::Char | RegKind::MathChar | RegKind::UMathChar, _) => Some(Some(true)),
            Meaning::Char(c, Catcode::Letter | Catcode::Other) => m.math_char_operand(*c),
            Meaning::Primitive(_) => {
                let name = m.name(m.env.identity(sym));
                Some(Some(matches!(
                    name,
                    "char" | "mathchar" | "delimiter" | "Umathchar" | "Umathcharnum" | "Udelimiter"
                )))
            }
            Meaning::Unknown => Some(None),
            _ => Some(Some(false)),
        };
        // A name with a meaning of its own is read with it ([`Machine::split_meaning`]).
        let meaning = self.env.meaning(sym);
        let may = self.env.slot(sym).and_then(|b| b.may.clone()).filter(|_| matches!(meaning, Meaning::Unknown));
        let Some(may) = may else { return of(self, &meaning) };
        let mut classes = may.iter().map(|m| of(self, m)).collect::<Vec<_>>();
        classes.sort();
        classes.dedup();
        match classes[..] {
            [one] => one,
            _ => Some(None),
        }
    }

    /// A letter or other character as operand (§ 1151): a math character, unless its `\mathcode` is active. Then the
    /// active character is read in its place and judged, as the main loop does in math. An unknown code, or an active
    /// one where the mode may not be math, is undecided.
    pub(super) fn math_char_operand(&mut self, c: char) -> Option<Option<bool>> {
        let engine = self.out.plugins.engine;
        let math = self.mode.within(crate::engine::mode::Modes::ANY_MATH);
        match self.char_code_known(crate::engine::builtins::CodeTable::Math, c) {
            Some(code) if crate::engine::builtins::math_code_is_active(code, engine) => (!math).then_some(None),
            Some(_) => Some(Some(true)),
            None => Some(None),
        }
    }

    /// A `\mathchardef` constant, `\mathchar` or `\delimiter`: one math
    /// character, which `math_code_char` sets (tex.web § 1151).
    pub(super) fn names_math_char(&self, sym: Sym) -> bool {
        matches!(self.env.meaning(sym), Meaning::Register(crate::engine::tex::RegKind::MathChar, _))
            || self.math_char_command(sym).is_some()
    }

    pub(super) fn adds_no_atom(&self, sym: Sym) -> bool {
        use crate::engine::builtins::Primitive as P;
        match self.env.meaning(sym) {
            Meaning::Primitive(P::Register(
                crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar,
            )) => false,
            // The same atom: `\mathchar` and `\delimiter` in inline math too.
            Meaning::Register(crate::engine::tex::RegKind::MathChar, _) => true,
            Meaning::Primitive(P::Command(crate::engine::builtins::Syntax::Number))
                if self.math_char_command(sym).is_some()
                    || matches!(self.name(self.env.identity(sym)), "mathaccent" | "radical") =>
            {
                true
            }
            Meaning::Primitive(
                P::Prefix(_)
                | P::BeginGroup
                | P::EndGroup
                | P::Relax
                | P::Message { .. }
                | P::Defer(_)
                | P::IgnoreSpaces
                | P::Write,
            ) => true,
            // tex.web §§ 1275, 1285-1288: `\openin`, `\closein` and a case
            // change act at once and leave no node.
            Meaning::Primitive(P::OpenIn | P::CloseIn | P::CaseShift(_)) => true,
            // A type for the next atom, limits on the last (tex.web §§ 1156, 1159), or a fraction of the list so far (§ 1181).
            Meaning::Primitive(P::Command(
                crate::engine::builtins::Syntax::MathComp(_)
                | crate::engine::builtins::Syntax::Limits
                | crate::engine::builtins::Syntax::Fraction { .. }
                | crate::engine::builtins::Syntax::UMath(_)
                | crate::engine::builtins::Syntax::Deferred
                | crate::engine::builtins::Syntax::MathOption
                // tex.web § 1112: `\/` in math is a kern of 0.
                | crate::engine::builtins::Syntax::ItalicCorrection,
            )) => true,
            // Glue, kerns, `\mskip` and `\mkern` are no atoms: `append_item` adds their width (tex.web §§ 732, 761).
            // A penalty has no width (§ 730). `\unskip`, `\unkern` and `\unpenalty` take an item away (or nothing),
            // which `remove_item` follows (tex.web § 1105).
            Meaning::Primitive(
                P::Typeset(
                    crate::engine::builtins::Typeset::Glue
                    | crate::engine::builtins::Typeset::Dimen
                    | crate::engine::builtins::Typeset::Number
                    | crate::engine::builtins::Typeset::Plain,
                )
                | P::Mode(crate::engine::builtins::ModeCmd::Horizontal(
                    crate::engine::builtins::Material::Glue | crate::engine::builtins::Material::Space,
                )),
            ) => true,
            // A whatsit is no atom and has no size (tex.web § 730).
            Meaning::Primitive(
                P::Pdf(
                    crate::engine::builtins::PdfOp::Literal
                    | crate::engine::builtins::PdfOp::Special
                    | crate::engine::builtins::PdfOp::Object,
                )
                | P::Command(
                    crate::engine::builtins::Syntax::PdfColorStack
                    | crate::engine::builtins::Syntax::PdfStartLink
                    | crate::engine::builtins::Syntax::Whatsit
                    | crate::engine::builtins::Syntax::NonScript
                    | crate::engine::builtins::Syntax::OpenOut
                    | crate::engine::builtins::Syntax::CloseOut,
                ),
            ) => true,
            // `\leavevmode`'s `\unhbox` of a void box adds nothing; any
            // other unpacking in math loses the size where it runs (§ 1110).
            Meaning::Primitive(P::Mode(crate::engine::builtins::ModeCmd::Horizontal(
                crate::engine::builtins::Material::Unpackage { .. },
            ))) => true,
            // An `\halign` in a display is no atom: `begin_align` asks what the list holds before it and
            // starts its own (tex.web §§ 774-776, 1130).
            Meaning::Primitive(P::Mode(crate::engine::builtins::ModeCmd::Vertical(
                crate::engine::builtins::Material::Align,
            ))) => true,
            // A rule's size, which `append_item` adds (tex.web § 730).
            Meaning::Primitive(P::Mode(crate::engine::builtins::ModeCmd::Horizontal(
                crate::engine::builtins::Material::Rule { .. } | crate::engine::builtins::Material::Boundary { .. },
            ))) => true,
            // A style node, and a choice of lists the style picks, which `mode_command` follows (tex.web §§ 731, 1171-1174);
            // an equation number is a formula of its own (§ 1142).
            Meaning::Primitive(P::Mode(
                crate::engine::builtins::ModeCmd::MathStyle(_)
                | crate::engine::builtins::ModeCmd::MathChoice
                | crate::engine::builtins::ModeCmd::EqNo
                | crate::engine::builtins::ModeCmd::LeftRight { .. },
            )) => true,
            // A box is an ordinary atom, whose size `append_item` adds, also raised, lowered or copied from a register (tex.web § 1076).
            Meaning::Primitive(P::Mode(
                crate::engine::builtins::ModeCmd::Box(
                    crate::engine::builtins::BoxCmd::HBox
                    | crate::engine::builtins::BoxCmd::Copy
                    | crate::engine::builtins::BoxCmd::VBox
                    | crate::engine::builtins::BoxCmd::VTop
                    | crate::engine::builtins::BoxCmd::VCenter,
                )
                | crate::engine::builtins::ModeCmd::Shift { vertical: true },
            )
            | P::Register(crate::engine::tex::RegKind::Box)) => true,
            // Nothing on any list: a font's settings (`\pdfnobuiltintounicode`, `\pdffontattr`, `\pdffontexpand`; pdfTeX manual).
            Meaning::Primitive(p) => {
                crate::engine::builtins::expandable(p)
                    || crate::engine::builtins::assignment(p)
                    || self.appends_nothing(p)
            }
            Meaning::Register(kind, _) => {
                !matches!(kind, crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar)
            }
            // tex.web § 370: an undefined name is an error and adds nothing.
            Meaning::Undefined => !self.may_be_defined(sym),
            // An implicit brace, `$` or space acts as the character it was `\let` to (§ 1063): `\bgroup` opens a math group as `{` does.
            Meaning::Char(_, Catcode::Begin | Catcode::End | Catcode::Math | Catcode::Space) => true,
            meaning => self.expandable_meaning(&meaning),
        }
    }

    /// Whether `sym` has one known meaning, and one that does not expand.
    pub(super) fn one_unexpandable(&self, sym: Sym) -> bool {
        self.env.slot(sym).is_some_and(|b| b.may.is_none() && self.unexpandable_meaning(&b.meaning))
    }

    pub fn expandable(&self, sym: Sym) -> bool {
        self.expandable_meaning(&self.env.meaning_to_move(sym))
    }

    /// The meaning of an active character (tex.web § 344). Active characters have their own region of the table of
    /// equivalents (tex.web § 222, `active_base`), apart from the control symbol of the same character: `~` and `\~`
    /// are two meanings, and `\csname ~\endcsname` is the control symbol.
    pub fn active_sym(&mut self, c: char) -> Sym {
        self.intern(&format!("{}{c}", crate::engine::tex::ACTIVE))
    }

    pub fn active_cs(&mut self, token: Token) -> Option<Sym> {
        match token.tok {
            Tok::Chr(c, Catcode::Active) => Some(self.active_sym(c)),
            _ => None,
        }
    }

    /// The name whose meaning `token` has. An active character met for the first time names none; it is not interned.
    pub(crate) fn name_of(&self, token: Token) -> Option<Sym> {
        match token.tok {
            Tok::Chr(c, Catcode::Active) => self.out.interner.lookup(&format!("{}{c}", crate::engine::tex::ACTIVE)),
            _ => token.cs(),
        }
    }

    /// The `\outer` macro `token` names.
    pub(crate) fn outer_name(&self, token: Token) -> Option<Sym> {
        self.name_of(token).filter(|&sym| self.env.is_outer(sym))
    }

    /// The same test on a meaning in hand. A name a join left with only non-expanding meanings (a font or `\relax`)
    /// reads as itself when expanded.
    pub(crate) fn joined_unexpandable(&self, sym: Sym) -> bool {
        self.env
            .slot(sym)
            .filter(|b| matches!(b.meaning, Meaning::Unknown))
            .and_then(|b| b.may.as_ref())
            .is_some_and(|may| may.iter().all(|m| self.unexpandable_meaning(m)))
    }

    /// tex.web § 358: behind `\noexpand`'s marker a token whose command is
    /// past `max_command` reads as `relax`: every expandable meaning and
    /// `undefined_cs` (`max_command + 1`).
    pub fn relax_when_noexpanded(&self, meaning: &Meaning) -> bool {
        matches!(meaning, Meaning::Undefined) || self.expandable_meaning(meaning)
    }

    /// Whether `token`, the last one read, stands for `sym` and reads as `\relax`. `\noexpand` is why it comes here unexpanded (tex.web § 358).
    pub(crate) fn reads_as_relax(&self, token: Token, sym: Sym) -> bool {
        self.read_noexpanded(token) && self.relax_when_noexpanded(&self.env.meaning(sym))
    }

    /// Whether `sym` is undefined for sure. Every expanding read takes such a name, says "Undefined control sequence"
    /// and reads on (tex.web §§ 366, 370).
    pub(crate) fn undefined_name(&self, sym: Sym) -> bool {
        !self.out.interner.own(sym)
            && self.env.slot(sym).is_none_or(|b| b.may.is_none() && matches!(b.meaning, Meaning::Undefined))
            && !self.may_be_defined(sym)
    }

    pub fn expandable_meaning(&self, meaning: &Meaning) -> bool {
        match meaning {
            Meaning::Macro(_) => true,
            Meaning::Primitive(p) => crate::engine::builtins::expandable(*p),
            _ => false,
        }
    }

    /// A known meaning that does not expand (a font, `\relax`, a character).
    pub fn unexpandable_meaning(&self, meaning: &Meaning) -> bool {
        !matches!(meaning, Meaning::Unknown | Meaning::Undefined) && !self.expandable_meaning(meaning)
    }

    /// tex.web § 477: `\edef`'s body is read fully expanded; unexpandable tokens stay, `\noexpand` passes the next token
    /// unchanged (§ 369), and e-TeX's `\protected` macros are copied, not expanded. tex.web § 478: appended tokens are
    /// stored without inspection, a `#` doubled so a later parameter scan reads it back as one character.
    pub(super) fn store_literally(&mut self, out: &mut Vec<Token>, tokens: Vec<Token>) {
        if self.def_body_depth != Some(self.edef_depth) {
            out.extend(tokens);
            return;
        }
        for t in tokens {
            if t.is_cat(Catcode::Param) {
                out.push(t);
            }
            out.push(t);
        }
    }

    pub fn expand_tokens(&mut self, toks: Rc<[Token]>) -> Vec<Token> {
        if toks.is_empty() {
            return Vec::new();
        }
        let gaps = self.gaps_raised;
        let at = toks[0].span;
        self.edef_depth += 1;
        let depth = self.edef_depth;
        let out = self.within_boundary(toks, |m, _| {
            let id = m.scan_begin();
            let mut out = m.reread_braced(|m| match m.cfg.arm_joins {
                true => m.scan_as_paths(Unit::Expand),
                false => {
                    let mut out = Vec::new();
                    while let Some(token) = m.read(false) {
                        if !m.expand_into(token, &mut out) {
                            break;
                        }
                        if m.text_full(out.len()) {
                            out = vec![m.unknown_text(Unk::Any, at)];
                            break;
                        }
                    }
                    out
                }
            });
            m.end_expanded(id, &mut out);
            out
        });
        self.edef_depth -= 1;
        if self.ran_into_gap(gaps, depth) {
            return vec![self.unknown_text(Unk::Any, at)];
        }
        out
    }

    /// Runs an expanding scan as paths: one token per run of [`Machine::drive`], with the made text on the path
    /// ([`Accum`]), so the arms of a choice join where they meet again.
    pub(super) fn scan_as_paths(&mut self, unit: Unit) -> Vec<Token> {
        let acc = self.scan_paths(unit, Accum::default());
        self.settle_paired(acc.to_vec(), &acc.paired)
    }

    /// Text of the expansions of names a join left paired (`Corr` in [`crate::engine::env`]). Each alone would pair
    /// arms no run has. If every arm gives the same text, with each name's inert text (it would expand no further)
    /// in its place, that text. Else each name stays its own one-of token.
    pub(crate) fn settle_paired(&mut self, text: Vec<Token>, links: &[(usize, Sym, Tok)]) -> Vec<Token> {
        let inert = |m: &Self, t: &Token| match t.tok {
            Tok::Cs(s) => !matches!(m.env.meaning(s), Meaning::Unknown | Meaning::Undefined) && !m.expandable(s),
            Tok::Chr(_, c) => c != Catcode::Active,
            _ => false,
        };
        // An arm's text, if inert and one the token made at `tok` holds:
        // a name written during the scan has other arms.
        let plain = |m: &Self, b: &Option<Binding>, tok: Tok| {
            let d = b.as_ref()?.meaning.as_macro()?;
            let Tok::Cs(made) = tok else { return None };
            let made = m.env.slot(made)?.may.as_ref()?;
            let held = made
                .iter()
                .any(|x| x.as_macro().is_some_and(|x| explore::same_text(&x.replacement_text, &d.replacement_text)));
            (held
                && d.parameter_text.items.is_empty()
                && !d.parameter_text.brace_end
                && d.replacement_text.iter().all(|t| inert(m, t)))
            .then(|| d.replacement_text.rc())
        };
        let cols: Vec<(usize, Vec<Rc<[Token]>>)> = links
            .iter()
            .filter(|&&(at, _, tok)| text.get(at).is_some_and(|t| t.tok == tok))
            .filter_map(|&(at, sym, tok)| {
                let arms = self.env.arms(sym).iter().map(|b| plain(self, b, tok)).collect::<Option<Vec<_>>>()?;
                (!arms.is_empty()).then_some((at, arms))
            })
            .collect();
        let body = |k: usize| -> Vec<Token> {
            let at = |i| cols.iter().find(|c| c.0 == i).map(|c| &c.1[k]);
            text.iter()
                .enumerate()
                .flat_map(|(i, t)| at(i).map_or(std::slice::from_ref(t), |a| &a[..]))
                .copied()
                .collect()
        };
        let rows = cols.first().map_or(0, |c| c.1.len());
        if rows == 0 {
            return text;
        }
        let first = body(0);
        if (1..rows).all(|k| explore::same_text(&body(k), &first)) { first } else { text }
    }

    /// Run `acc`'s scan as paths ([`Machine::scan_as_paths`]).
    pub(crate) fn scan_paths(&mut self, unit: Unit, acc: Accum) -> Accum {
        let depth = self.scans.len();
        let text = matches!(unit, Unit::Expand | Unit::Body { .. });
        let born = self.out.steps;
        let list = matches!(unit, Unit::Expand);
        let acc = Accum {
            base: self.text_levels(),
            conds: self.conds.len(),
            text,
            list,
            born,
            epoch: self.input.depth() + 1,
            ..acc
        };
        self.scans.push(acc);
        self.drive(unit, |m| m.scans.get(depth).is_none_or(|a| a.done));
        if self.scan_stop.is_some_and(|j| j >= depth) {
            self.scan_stop = None;
        }
        self.scans.truncate(depth + 1);
        if self.scans.len() > depth { self.scans.pop().unwrap_or_default() } else { Accum::default() }
    }

    /// One run of the scan on top of `scans` ([`Unit`]): one token, or, while the drive runs one path, tokens up to
    /// the first that makes a choice, so a scan that never branches is one run.
    pub(in crate::analysis) fn scan_step(&mut self, unit: Unit) -> bool {
        if matches!(unit, Unit::Number) {
            let value = self.scan_number();
            let abs = if value.is_none() { self.abs.take() } else { None };
            let spell = self.abs_spell.take().filter(|_| abs.is_some()).map(|(_, s)| s);
            if let Some(acc) = self.scans.last_mut() {
                (acc.number, acc.spell, acc.done) = (Some((value, abs)), spell, true);
            }
            return true;
        }
        loop {
            let done = self.scan_token(unit);
            if done || !self.lone || !self.choices.is_empty() || self.halted || self.out.exhausted {
                return true;
            }
        }
    }

    /// ⟨number⟩ scanned as paths ([`Unit::Number`]): arms of choices inside join where it ends, so a test on a bounded
    /// value leaves one path and the value's hull ([`Machine::abs`]), not a path per arm. With `arm_joins` off it is a
    /// plain [`Machine::scan_number`].
    pub(crate) fn scan_number_joined(&mut self) -> Option<i64> {
        if !self.cfg.arm_joins {
            return self.scan_number();
        }
        let acc = self.scan_paths(Unit::Number, Accum::default());
        let (value, abs) = acc.number.unwrap_or((None, None));
        self.abs_spell = acc.spell.map(|s| (0, s));
        self.abs = abs;
        self.abs_exact = None;
        value
    }

    /// One token of the scan on top of `scans`: whether the scan is over.
    pub(super) fn scan_token(&mut self, unit: Unit) -> bool {
        let Some(acc) = self.scans.last_mut() else { return true };
        if acc.done {
            return true;
        }
        if matches!(unit, Unit::Name) {
            let done = self.fast_scan(unit) || self.name_step();
            if let Some(acc) = self.scans.last_mut() {
                acc.done |= done;
            }
            return done;
        }
        // The tier reads on as far as it can. Past a gap each token is asked where it comes from.
        let gap = matches!(unit, Unit::Body { opened_in: None, gaps } if self.gaps_raised != gaps);
        if !gap && self.fast_scan(unit) {
            return true;
        }
        let Some(acc) = self.scans.last_mut() else { return true };
        let (mut out, mut depth, mut own) = (std::mem::take(&mut acc.tail), acc.depth, acc.own);
        let frozen = acc.len();
        let before = frozen + out.len();
        let base = acc.base;
        let done = 'step: {
            if self.text_full(frozen + out.len()) {
                let acc = self.scans.last_mut().expect("the scan is in flight");
                (acc.tail, acc.depth, acc.own) = (out, depth, own);
                self.end_full_scan();
                return true;
            }
            // Only a body counts its own braces: other scans skip the walk over the input.
            let mine = matches!(unit, Unit::Body { .. }) && self.text_levels() <= base;
            let Some(token) = self.read(false) else { break 'step true };
            let Unit::Body { opened_in, gaps } = unit else {
                break 'step !self.expand_into(token, &mut out);
            };
            if opened_in.is_none() && self.gaps_raised != gaps && self.reading_document_text(token) {
                self.unread(token);
                self.body_lost_its_end(token.span, &mut out);
                break 'step true;
            }
            match token.tok {
                Tok::Chr(_, Catcode::Begin) => (depth, own) = (depth + 1, own + usize::from(mine)),
                Tok::Chr(_, Catcode::End) if depth == 0 => break 'step true,
                Tok::Chr(_, Catcode::End) => (depth, own) = (depth - 1, own.saturating_sub(usize::from(mine))),
                _ => break 'step !self.expand_into(token, &mut out),
            }
            out.push(token);
            false
        };
        let acc = self.scans.last_mut().expect("the scan is in flight");
        acc.tail = out;
        (acc.depth, acc.own) = (depth, own);
        acc.done |= done;
        acc.freeze();
        if self.scan_stop == Some(self.scans.len() - 1) {
            self.end_text_scan(before);
            return true;
        }
        done
    }

    /// Counts an undecided choice, a replayed one (`scripted`) too, toward the outermost number scan in flight inside the
    /// innermost text scan. Past `limits.scan_forks` a new choice is refused and `true` returned. Inside a text scan that
    /// scan ends in unknown text ([`Machine::end_text_scan`]), and what took the number is text of it too. Else the
    /// expansion around it is cut ([`Machine::cut`]): what takes the number would run on text no arm made.
    pub(crate) fn scan_spent(&mut self, scripted: bool) -> bool {
        let limit = self.limits.scan_forks;
        let text = self.scans.iter().rposition(|a| a.text);
        let from = text.map_or(0, |t| t + 1);
        let Some(j) = (from..self.scans.len()).find(|&j| self.scans[j].name.is_none()) else { return false };
        if limit == 0 || self.budget.is_some() {
            return false;
        }
        let born = self.scans[j].born;
        let n = if self.guard.scan.0 == born { self.guard.scan.1 + 1 } else { 1 };
        self.guard.scan = (born, n);
        if n <= limit || scripted {
            return false;
        }
        self.end_number_scan(text);
        true
    }

    /// Gives up a number scan past `limits.scan_forks` undecided choices, `text` the text scan around it
    /// ([`Machine::scan_spent`]).
    pub(crate) fn end_number_scan(&mut self, text: Option<usize>) {
        let (span, limit) = (self.position_span(), self.limits.scan_forks);
        self.diagnose(Code::UndecidedNumber,
            span,
            format!("a number was scanned through more than {limit} undecided choices (limits.scan_forks): the expansion around it leaves unknown text, and what it assigned is unknown"),
        );
        match text {
            Some(t) => self.scan_stop = Some(t),
            None => self.cut(),
        }
    }

    /// Whether an expanding scan that made `len` tokens is past `limits.expansion_tokens`, which is then recorded. Its text
    /// is unknown: cut short, it would claim an end it does not have, and what is left would run as code.
    fn text_full(&mut self, len: usize) -> bool {
        if len < self.cfg.limits.expansion_tokens {
            return false;
        }
        let at = self.position_span();
        self.limit_reached("expansion_tokens", at);
        true
    }

    /// Ends the text scan on top of `scans`, full ([`Machine::text_full`]), in unknown text. Its own braces stay: the rest
    /// of that text closes them. So do a body's expansions' ones, whose closing braces [`Machine::keep_braces`] puts back.
    fn end_full_scan(&mut self) {
        let span = self.position_span();
        let unknown = self.unknown_text(Unk::Code, span);
        let acc = self.scans.last_mut().expect("the scan is in flight");
        self.scratch.dropped_text.extend(acc.to_vec());
        acc.truncate(0);
        acc.tail.push(unknown);
        let open = if matches!(self.unit, Unit::Body { .. }) { acc.depth } else { acc.own };
        acc.tail.extend((0..open).map(|_| Token::new(Tok::Chr('{', Catcode::Begin), span)));
        let kept = acc.len();
        self.end_text_scan(kept);
    }

    /// Ends the text scan on top of `scans` whose step met a choice past the choices it may make ([`Machine::scan_stop`]):
    /// the step's output goes, and the rest is one unknown token ([`Machine::read_unknown`]). Sound: an expanding scan
    /// assigns nothing, so the token stands for all the arms could have made.
    pub(super) fn end_text_scan(&mut self, before: usize) {
        self.scan_stop = None;
        // What the given-up text refuted or ended is not known.
        if !self.out.exhausted {
            (self.fate, self.halted) = (Fate::Open, false);
        }
        let span = self.position_span();
        let acc = self.scans.last_mut().expect("the scan is in flight");
        self.scratch.dropped_text.extend(acc.to_vec().drain(before.min(acc.len())..));
        acc.truncate(before);
        acc.hole = true;
        // Its expansions' text goes with the conditionals they opened, and the braces a body does not get back
        // ([`Machine::keep_braces`]).
        acc.done = false;
        if !matches!(self.unit, Unit::Body { .. }) {
            acc.depth = acc.own;
        }
        let (base, conds) = (acc.base, acc.conds);
        let mut dropped = Vec::new();
        while self.text_levels() > base && matches!(self.input.last(), Some(Frame::Tokens { .. } | Frame::Returned(_)))
        {
            self.drop_list(&mut dropped);
        }
        self.keep_braces(&dropped);
        self.scratch.dropped_text.extend(dropped);
        while self.conds.len() > conds {
            self.pop_conditional();
        }
        self.read_unknown(span);
        // Code on the path read past the scan's own text: what the scan
        // opened is closed, as its text was balanced.
        let acc = self.scans.last_mut().expect("the scan is in flight");
        let open = std::mem::take(&mut acc.depth);
        acc.tail.extend((0..open).map(|_| Token::new(Tok::Chr('}', Catcode::End), span)));
        acc.freeze();
    }

    /// Puts back the braces of `dropped`, lists a cut scan of a body leaves unread, that match none in them: a `}` closes a
    /// brace the scan holds or the body itself, and a token of the body put back behind an expansion (`\expandafter\a}`)
    /// lies in these lists too. The scan then ends where TeX ends it.
    pub(super) fn keep_braces(&mut self, dropped: &[Token]) {
        if !matches!(self.unit, Unit::Body { .. }) {
            return;
        }
        let mut kept: Vec<Token> = Vec::new();
        for &t in dropped {
            match t.tok {
                Tok::Chr(_, Catcode::End) if kept.last().is_some_and(|k| k.is_cat(Catcode::Begin)) => _ = kept.pop(),
                Tok::Chr(_, Catcode::Begin | Catcode::End) => kept.push(t),
                _ => {}
            }
        }
        self.unread_all(&kept);
    }

    /// Text a cut gave up, standing for one unknown token. In a scan of text the cut loop may read to its end: the scan
    /// holds the token, its text is read unexpanded to its end, and its `\fi`s beyond its own conditionals close what
    /// opened since it began.
    pub(crate) fn read_unknown(&mut self, span: Span) {
        self.read_unknown_from(span, false);
    }

    /// [`Machine::read_unknown`]. `fresh`: the cut dropped no expansion in flight, so the scan reads its own text next.
    /// The braces and characters before its first expandable token are kept as TeX copies them; the unknown token
    /// stands for the rest, so a cut keeps the bracket structure (`\expanded{{…}}` stays one group).
    pub(crate) fn read_unknown_from(&mut self, span: Span, fresh: bool) {
        let body = matches!(self.unit, Unit::Body { .. });
        let Some(acc) = self.scans.last().filter(|_| body || matches!(self.unit, Unit::Expand)) else {
            let unknown = self.unknown_text(Unk::Any, span);
            return self.push_tokens(Rc::from(vec![unknown]));
        };
        let (base, mut depth, mut own) = (acc.base, acc.depth, acc.own);
        let mut kept = Vec::new();
        while fresh && self.text_levels() <= base {
            let Some(t) = self.read(false) else { break };
            match t.tok {
                Tok::Chr(_, Catcode::Begin) if body => (depth, own) = (depth + 1, own + 1),
                Tok::Chr(_, Catcode::End) if body && depth > 0 => (depth, own) = (depth - 1, own.saturating_sub(1)),
                Tok::Chr(_, Catcode::Letter | Catcode::Other | Catcode::Space) => {}
                _ => {
                    self.unread(t);
                    break;
                }
            }
            kept.push(t);
        }
        let unknown = self.unknown_text(Unk::Code, span);
        let acc = self.scans.last_mut().expect("the scan is in flight");
        acc.tail.extend(kept);
        (acc.depth, acc.own) = (depth, own);
        acc.tail.push(unknown);
        let (base, own, mut depth) = (acc.base, acc.conds, acc.depth);
        let (mut pops, mut closers) = (0, Vec::new());
        let closed = self.skip_unknown_text(body, &mut depth, &mut pops, &mut closers, |m| m.text_levels() >= base);
        // Past the scan's own a `\fi` is the cut code's: what was open before stays.
        for _ in 0..pops.min(self.conds.len().saturating_sub(own)) {
            self.pop_conditional();
        }
        // A `}` closing a brace the scan made before the cut is its own:
        // kept, text after it unknown again.
        for closer in closers {
            let t = closer.unwrap_or_else(|| self.unknown_text(Unk::Code, span));
            self.scans.last_mut().expect("the scan is in flight").tail.push(t);
        }
        // Its `}` comes from code below the scan (`\if_false: { \fi: }`).
        if body && !closed && depth == 0 {
            self.close_from_below(span);
        }
        self.keep_dropped_text();
        let acc = self.scans.last_mut().expect("the scan is in flight");
        (acc.depth, acc.done) = (depth, true);
        acc.freeze();
    }

    /// Reads text unexpanded while `more`, to a `}` at `depth` 0 (counted only in a `body`): whether it met one.
    /// `pops` counts the conditionals its `\fi`s close beyond its own. `closers` gets the `}`s closing braces opened
    /// before it began; `None` for text read after one.
    pub(super) fn skip_unknown_text(
        &mut self,
        body: bool,
        depth: &mut usize,
        pops: &mut usize,
        closers: &mut Vec<Option<Token>>,
        more: impl Fn(&Self) -> bool,
    ) -> bool {
        let (mut fis, mut floor) = (0, *depth);
        while more(self)
            && let Some(t) = self.read(false)
        {
            self.scratch.dropped_text.push(t);
            match t.tok {
                Tok::Chr(_, Catcode::Begin) if body => *depth += 1,
                Tok::Chr(_, Catcode::End) if body && *depth == 0 => return true,
                Tok::Chr(_, Catcode::End) if body => {
                    *depth -= 1;
                    if *depth < floor {
                        floor = *depth;
                        closers.push(Some(t));
                        continue;
                    }
                }
                _ => fis += self.closing(&t, &mut Default::default()).0,
            }
            if fis > 0 {
                *pops += 1;
                fis = 0;
            }
            if matches!(closers.last(), Some(Some(_))) {
                closers.push(None);
            }
        }
        false
    }

    /// A cut body scan whose `}` its own text lacks: the code below emits it (`\if_false: { \fi: }`). Its lists are read
    /// on, unexpanded, to the first call whose text closes a group it never opened: its arguments are unknown, and its
    /// text after that `}` runs. Never reads source; with no such call, what it read goes back.
    pub(super) fn close_from_below(&mut self, span: Span) {
        let lists = |m: &Self| {
            matches!(m.input.iter().rev().find(|f| !read_out(f)), Some(Frame::Tokens { .. } | Frame::Returned(_)))
        };
        let (mut read, mut depth, mut fis, mut pops) = (Vec::new(), 0usize, 0, 0);
        while lists(self)
            && let Some(t) = self.read(false)
        {
            read.push(t);
            let call = match t.tok {
                Tok::Cs(s) if depth == 0 => self.env.meaning(s).as_macro().cloned(),
                _ => None,
            };
            let Some((m, at)) = call.and_then(|m| Some((m.clone(), self.emitted_close(&m.replacement_text)?))) else {
                match t.tok {
                    Tok::Chr(_, Catcode::Begin) => depth += 1,
                    // A `}` of its own ends the scan, as in TeX.
                    Tok::Chr(_, Catcode::End) if depth == 0 => return (0..pops).for_each(|_| self.pop_conditional()),
                    Tok::Chr(_, Catcode::End) => depth -= 1,
                    _ => fis += self.closing(&t, &mut Default::default()).0,
                }
                if fis > 0 {
                    (pops, fis) = (pops + 1, 0);
                }
                continue;
            };
            // Its arguments: through the last delimiter, then one per undelimited parameter after it.
            let items = &m.parameter_text.items;
            let last = items.iter().rposition(|i| matches!(i, ParamItem::Lit(_)));
            if let Some(&ParamItem::Lit(stop)) = last.map(|l| &items[l]) {
                let mut depth = 0usize;
                while lists(self)
                    && let Some(t) = self.read(false)
                {
                    match t.tok {
                        Tok::Chr(_, Catcode::Begin) => depth += 1,
                        Tok::Chr(_, Catcode::End) => depth = depth.saturating_sub(1),
                        tok if tok == stop && depth == 0 => break,
                        _ => {}
                    }
                }
            }
            for _ in items[last.map_or(0, |l| l + 1)..].iter() {
                if self.read(false).is_some_and(|t| matches!(t.tok, Tok::Chr(_, Catcode::Begin))) {
                    self.skip_unknown_text(true, &mut 0, &mut 0, &mut Vec::new(), lists);
                }
            }
            (0..pops).for_each(|_| self.pop_conditional());
            let unknown = self.unknown_text(Unk::Any, span);
            let rest: Vec<Token> = m.replacement_text[at + 1..]
                .iter()
                .map(|t| if matches!(t.tok, Tok::Param(_)) { unknown } else { *t })
                .collect();
            return self.push_tokens(Rc::from(rest));
        }
        if !read.is_empty() {
            self.push_tokens(Rc::from(read));
        }
    }

    /// Where `text` closes a group it never opened, `\iffalse` spans not counted (`\if_false: { \fi: }`): the `}`'s index.
    pub(super) fn emitted_close(&self, text: &[Token]) -> Option<usize> {
        use crate::engine::builtins::Cond;
        let (mut ifs, memo) = (0i64, &mut Default::default());
        for (i, t) in text.iter().enumerate() {
            let c = self.closing(t, memo).0;
            let prim = |p: Primitive| matches!(t.tok, Tok::Cs(s) if self.env.meaning(s).prim() == Some(p));
            if ifs > 0 {
                // `\else` at its own level ends the skipped span.
                ifs = if ifs == 1 && (prim(Primitive::Else) || prim(Primitive::Or)) { 0 } else { ifs - c };
                continue;
            }
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => return None,
                Tok::Chr(_, Catcode::End) => return Some(i),
                _ if prim(Primitive::If(Cond::False)) => ifs = 1,
                _ => {}
            }
        }
        None
    }

    /// Whether the expansion begun with `gaps`, running at `depth`, ran into one of its own. Only the innermost expansion
    /// gives up over a gap: taking the mark clears it, so callers keep the unknown text instead of widening again.
    /// A probe run is left alone: it measures satex against the engine.
    pub(super) fn ran_into_gap(&mut self, gaps: u64, depth: usize) -> bool {
        if self.probe.is_some() || self.gaps_raised == gaps {
            return false;
        }
        match self.gap_depth {
            Some(at) if at >= depth => {
                self.gap_depth = None;
                true
            }
            _ => false,
        }
    }

    /// One of several texts met in an expanding scan, where one holds a token that expands: each text expands on its own
    /// (tex.web § 477 expands what an expansion leaves), and one result goes to `out`, on this path. `false` where none
    /// expands: the token stands for the texts as they are. Where one's expansion reads past its end (`\noexpand`, a
    /// macro's arguments) it acts on what stands behind: a path per text. A text met again in its own expansion (a joined
    /// `\a` one of whose texts leads to `\a`) is unknown text.
    fn expand_members(&mut self, t: Token, out: &mut Vec<Token>) -> bool {
        let expands = |m: &Self, t: &Token| t.cs().is_some_and(|sym| m.expandable_meaning(&m.env.meaning(sym)));
        if !self.one_of_members(t).is_some_and(|texts| texts.iter().any(|x| x.iter().any(|t| expands(self, t)))) {
            return false;
        }
        let super::explore::Nested::Open(opened) = self.one_of_nested(t) else {
            self.approximated = true;
            out.push(self.unknown_text(Unk::Any, t.span));
            return true;
        };
        let expanded: Option<Vec<Rc<[Token]>>> =
            opened.texts.iter().map(|x| self.expand_member(x.clone()).map(Rc::from)).collect();
        drop(opened);
        let Some(mut expanded) = expanded else {
            if !self.split_one_of(t) {
                self.end_expansion(t.cs().unwrap_or(self.unknown), t.span, out);
            }
            return true;
        };
        expanded.dedup();
        match expanded.len() {
            1 => out.extend(expanded[0].iter().copied()),
            _ => out.push(self.one_of(expanded, t.span)),
        }
        true
    }

    /// `text` expanded on its own, on this path, as [`Machine::expand_tokens`] without
    /// parting paths: `None` where it reads past its end.
    fn expand_member(&mut self, text: Rc<[Token]>) -> Option<Vec<Token>> {
        let Some(at) = text.first().map(|t| t.span) else { return Some(Vec::new()) };
        let (gaps, ended, mut past) = (self.gaps_raised, self.scratch.lists_ended, false);
        let outer = std::mem::replace(&mut self.scratch.member, true);
        let out = self.within_boundary(text, |m, base| {
            let mut out = Vec::new();
            while m.input.len() >= base {
                let Some(token) = m.read(false) else { break };
                let ran_out = m.scratch.ran_out;
                let on = m.expand_into(token, &mut out);
                past |= m.scratch.ran_out != ran_out;
                if past || !on {
                    break;
                }
                if m.text_full(out.len()) {
                    out = vec![m.unknown_text(Unk::Any, at)];
                    break;
                }
            }
            out
        });
        self.scratch.member = outer;
        if past || self.scratch.lists_ended != ended {
            return None;
        }
        Some(if self.gaps_raised == gaps { out } else { vec![self.unknown_text(Unk::Any, at)] })
    }

    /// An expanding scan met a name of several meanings, or an unknown one, that may read on in what stands behind it,
    /// and no path may part. An expansion assigns nothing, so all the scan still makes is unknown text.
    #[cold]
    fn end_expansion(&mut self, sym: Sym, span: Span, out: &mut Vec<Token>) {
        self.approximated = true;
        if self.env.slot(sym).is_some_and(|b| b.may.is_some()) {
            let name = match self.out.interner.own(sym) {
                true => "one of several texts".to_string(),
                false => self.out.interner.cs(sym).to_string(),
            };
            let message = format!("{name} may take what stands behind it: the rest of this expansion is unknown text");
            self.note_gap_as(Severity::Imprecision, Code::UnexpandedName, sym, span, message);
        }
        out.push(self.unknown_text(Unk::Any, span));
        match self.scans.iter().rposition(|a| a.text) {
            Some(scan) if self.cfg.arm_joins => self.scan_stop = Some(scan),
            _ => self.widen_around(),
        }
    }

    /// Whether a name a join left several meanings stays as it is in an expanding scan with each of them
    /// (tex.web § 477, e-TeX's `\protected`).
    fn stays_in_scan(&self, sym: Sym) -> bool {
        let stays = |m: &Meaning| match m {
            Meaning::Macro(d) => d.protected && !self.pdf_string,
            m => self.unexpandable_meaning(m),
        };
        self.env.slot(sym).and_then(|b| b.may.as_deref()).is_some_and(|may| may.iter().all(stays))
    }

    /// Whether each meaning a join left `sym` expands to a text of its own in an expanding scan.
    pub(crate) fn texts_in_scan(&self, sym: Sym) -> bool {
        let expands = |m: &Meaning| m.as_macro().is_some_and(|d| !d.protected || self.pdf_string);
        self.joined_texts(sym).is_some()
            && self.env.slot(sym).and_then(|b| b.may.as_deref()).is_some_and(|may| may.iter().all(expands))
    }

    /// One token of an expanding scan (tex.web § 477): an expandable one is expanded, anything else is appended to `out`.
    /// `false` when the run cannot go on.
    pub(super) fn expand_into(&mut self, token: Token, out: &mut Vec<Token>) -> bool {
        let cs = match token.tok {
            Tok::Cs(sym) => Some(sym),
            _ => self.active_cs(token),
        };
        let Some(sym) = cs else {
            out.push(token);
            return true;
        };
        if self.read_noexpanded(token) {
            out.push(token);
            return true;
        }
        if self.copy_target == Some((sym, self.edef_depth))
            && self.def_body_depth == Some(self.edef_depth)
            && let Some(going) = self.copy_through(sym, token, out)
        {
            return going;
        }
        match self.env.meaning(sym) {
            // tex.web § 367: only a control sequence or active character is
            // marked. Any other token goes back unchanged.
            Meaning::Primitive(Primitive::NoExpand) => {
                // tex.web § 367: read with the scanner normal.
                let outer = std::mem::replace(&mut self.scanner, Scanner::Normal);
                let next = self.read(false);
                self.scanner = outer;
                if let Some(next) = next {
                    if next.cs().is_some() || self.active_cs(next).is_some() {
                        out.push(next);
                    } else {
                        self.unread(next);
                    }
                }
            }
            Meaning::Macro(m) if m.protected && !self.pdf_string => out.push(token),
            // A name of unknown meaning expands to unknown text. One a join left as one of several macros expands to one of their
            // texts. A token for one of several texts is those texts already: stored as `\expandafter` would leave it, not
            // widened to unknown text.
            Meaning::Unknown
                if self.one_of_members(token).is_some()
                    || (self.typed_shape(token).is_some() && !self.typed_text_expands(token)) =>
            {
                if !self.expand_members(token, out) {
                    out.push(token)
                }
            }
            Meaning::Unknown if self.stays_in_scan(sym) => out.push(token),
            Meaning::Unknown if self.is_unknown_marker(sym) => out.push(self.unknown_text(Unk::Any, token.span)),
            // One that takes arguments, a primitive or a `\protected` macro acts on what stands behind it.
            // Each path reads on here: given back, the token would let them meet and join at once.
            Meaning::Unknown if !self.texts_in_scan(sym) => match self.split_meaning(sym, token.span) {
                true => return self.expand_into(token, out),
                false => self.end_expansion(sym, token.span, out),
            },
            Meaning::Unknown => {
                self.approximated = true;
                let text = self.one_of_texts(sym, token.span);
                if self.expand_members(text, out) {
                    return true;
                }
                // Paired by a join: the scan settles it per arm at its end.
                if self.cfg.arm_joins
                    && !self.env.arms(sym).is_empty()
                    && let Some(acc) = self.scans.last_mut().filter(|a| a.name.is_none() && a.number.is_none())
                {
                    acc.paired.push((acc.len() + out.len(), sym, text.tok));
                }
                out.push(text);
            }
            Meaning::Undefined if self.may_be_defined(sym) => {
                if !self.may_be_real(sym) {
                    self.perhaps_undefined(sym, token.span);
                }
                self.end_expansion(sym, token.span, out)
            }
            // Kept, `\edef\x{\x}` would make `\x` its own text.
            Meaning::Undefined => self.undefined(sym, token.span, false),
            // `\unexpanded{…}` contributes its group unexpanded, which is what `\edef` stores (eTeX manual § 3.4).
            Meaning::Primitive(Primitive::Reinject) => {
                let body = self.read_general_text();
                self.store_literally(out, body);
            }
            // tex.web § 478: what `\the` yields is stored, not expanded
            // again.
            Meaning::Primitive(Primitive::Text(crate::engine::builtins::TextOf::The)) => {
                let tokens = self.the_tokens(token.span);
                let before =
                    out.len() + if self.cfg.arm_joins { self.scans.last().map_or(0, |acc| acc.len()) } else { 0 };
                if std::mem::take(&mut self.scratch.line_print)
                    && let Some((_, prints)) = self.scratch.line_prints.as_mut().filter(|p| p.0 == self.edef_depth)
                {
                    prints.push((before as u32, tokens.len() as u32));
                }
                // A count the recorded load knows as an expression over its leaves, printed
                // into the body being defined: a hole the definition may keep.
                let scanned = self.amb.take().filter(|a| {
                    self.own_edef_body()
                        && self.env.symbolic()
                        && a.value
                            .to_string()
                            .chars()
                            .map(|c| Tok::Chr(c, Catcode::Other))
                            .eq(tokens.iter().map(|t| t.tok))
                        && self.env.retract(a)
                });
                if let Some(a) = scanned {
                    let (at, len) = (out.len() as u32, tokens.len() as u32);
                    self.holes.push(crate::engine::env::Hole { at, len, src: crate::engine::env::Src::Dec(a.expr) });
                }
                self.store_literally(out, tokens);
            }
            meaning if self.expandable_meaning(&meaning) => {
                // An engine input's text printed into the body being defined is stored as is: its characters do nothing. A recorded
                // load tags them, and the definition keeps them as holes ([`Machine::ambient_text`]).
                if self.own_edef_body()
                    && let Some(sym) = self.ambient_source(&meaning)
                {
                    if sym == self.intern(CREATION_DATE) {
                        self.clock_read(token.span);
                    }
                    let text = self.ambient_text(self.out.interner.name(sym).to_string().as_str(), token.span);
                    if let Some(text) = text {
                        out.extend(text);
                        return true;
                    }
                }
                // Read again to be expanded: TeX reads it once (tex.web § 478), so one step stands.
                self.fast.many = true;
                return self.step_read(token);
            }
            _ => out.push(token),
        }
        true
    }

    /// `\edef\x{…\x…}` where `\x`'s text is a copied text ([`crate::engine::env::copied_text`]): the call runs as any
    /// does and its text is appended at once, as token-by-token reading would too, since none of its tokens act. Its
    /// meaning reads as [`ReadKind::Copy`](crate::engine::env::ReadKind::Copy). `None` when not a copied text or outside
    /// the limits; then it is read as usual.
    pub(super) fn copy_through(&mut self, sym: Sym, token: Token, out: &mut Vec<Token>) -> Option<bool> {
        if self.on_paths() {
            return None;
        }
        let text = self.env.slot(sym).and_then(|b| crate::engine::env::copied_text(&b.meaning)).cloned()?;
        let limits = &self.cfg.limits;
        let len = text.len() as i64;
        let room =
            (limits.expansion_tokens as i64 - len).min(limits.held_tokens as i64 - self.held_tokens as i64 - len);
        if out.len() + text.len() >= limits.expansion_tokens || room < 0 {
            return None;
        }
        let fresh = self.env.meaning_fresh(sym);
        self.env.set_copying(Some(sym));
        // TeX reads the name once (tex.web § 478), and each token of its text
        self.unread_uncounted(token);
        let going = self.step();
        self.env.set_copying(None);
        let pushed = matches!(
            self.input.last(),
            Some(Frame::Tokens { toks, pos: 0, expanding: Some(s), upper: false, .. })
                if *s == sym && toks.len() == text.len()
                    && toks.iter().zip(text.iter()).all(|(a, b)| a.tok == b.tok && a.span == b.span)
        );
        if !pushed {
            // Widened or abandoned: its tokens are read as they come.
            self.env.note_read(sym, crate::engine::env::ReadKind::Meaning);
            return Some(going);
        }
        self.pop_frame();
        self.out.steps += text.len() as u64;
        self.read += text.len() as u64;
        self.copies.push(CopyEvent { sym, at: out.len(), len: text.len(), room, fresh });
        out.extend(text.iter().copied());
        Some(going)
    }

    /// The ⟨balanced text⟩ after a `{` that `\expanded`, `\message` and their relatives read while expanding (tex.web
    /// § 473, `scan_toks` with `xpand`): a replacement text when `def`, whose `#`s from `\the` and `\unexpanded` stay
    /// characters. The text ends at the `}` balancing the braces expansion leaves (tex.web § 477), so `{\iffalse}\fi … }`
    /// spans what follows, which expl3's `\tex_edef:D … { \if_false: } \fi:` relies on.
    pub fn scan_expanded_body(&mut self, def: bool) -> Vec<Token> {
        let scanner = std::mem::replace(&mut self.scanner, if def { Scanner::Defining } else { Scanner::Absorbing });
        let id = self.scan_begin();
        let mut body = self.scan_expanded_body_in(def);
        self.end_expanded(id, &mut body);
        self.scanner = scanner;
        body
    }

    /// Ends the scan `id` of a text TeX expands: where a cut dropped its rest, `text` goes on with what that may be.
    fn end_expanded(&mut self, id: usize, text: &mut Vec<Token>) {
        if self.scan_end(id) {
            let at = self.position_span();
            text.push(self.unknown_text(Unk::Code, at));
            self.keep_dropped_text();
        }
    }

    /// Whether `token` is the document's own text rather than a macro's.
    ///
    /// [`Machine::last_file`] answers this for a token from the mouth, but a lookahead token loses that once it leaves the
    /// window satex keeps, which an argument scan that reads and unreads tokens will hit. A token on the line the file's
    /// mouth stands on is that file's text; a macro body's span is behind the mouth, except when defined and called on one line.
    pub(super) fn reading_document_text(&self, token: Token) -> bool {
        let Some(at) = self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } => Some(mouth.here()),
            _ => None,
        }) else {
            return false;
        };
        if !self.project_file(at.file) || at.file != token.span.file {
            return false;
        }
        self.last_file == Some(token.span.file) || at.line == token.span.line
    }

    /// A body that reached the document's own text though its `{` came from a macro, which a balanced replacement text
    /// never does (tex.web § 476): the `}` satex lost is inserted here. Cut only when a gap was raised while the scan ran
    /// and the document's text is about to go in. Satex knows it lost the `}`, and reading on would absorb the rest of the
    /// document into the body (as `\IfFileExists@` did after a lost argument, reported only as `file-ended`). A package's
    /// own text absorbed into its own definition stays a gap.
    ///
    /// tex.web § 336 inserts the missing `}` where the file ends; satex inserts it at the boundary, so text after it still
    /// reads as the document's own. What the body would have held past here is unknown: it ends in unknown text and the
    /// gap is recorded.
    pub(super) fn body_lost_its_end(&mut self, at: Span, out: &mut Vec<Token>) {
        let name = self.out.short_name(at.file).to_string();
        self.diagnose(
            Code::BodyCrossesFile,
            at,
            format!(
                "a definition body that began in a macro reached the text of {name} at line {}, after a gap: \
                 the `}}` it is missing is inserted here rather than at the end of the file, and what it \
                 would have held is unknown",
                at.line
            ),
        );
        out.push(self.unknown_text(Unk::Any, at));
    }

    pub(super) fn scan_expanded_body_in(&mut self, def: bool) -> Vec<Token> {
        let gaps = self.gaps_raised;
        let saved = if def { self.def_body_depth.replace(self.edef_depth + 1) } else { self.def_body_depth.take() };
        self.edef_depth += 1;
        let scanning = self.edef_depth;
        // Where the `{` came from, so a body that lost its `}` over a gap is not left to absorb the document (see `body_lost_its_end`).
        let opened_in = self.last_file;
        let out = match self.cfg.arm_joins {
            true => self.scan_as_paths(Unit::Body { opened_in, gaps }),
            false => self.scan_expanded_body_replaying(opened_in, gaps),
        };
        self.edef_depth -= 1;
        self.def_body_depth = saved;
        if self.ran_into_gap(gaps, scanning) {
            let at = out.first().map_or_else(Span::default, |t| t.span);
            return vec![self.unknown_text(Unk::Any, at)];
        }
        out
    }

    /// The body read token by token in one run; a choice inside re-runs the whole command (`arm_joins` off).
    pub(super) fn scan_expanded_body_replaying(&mut self, opened_in: Option<FileId>, gaps: u64) -> Vec<Token> {
        let mut out = Vec::new();
        // `own`: the braces of the body's own text, as in [`Machine::scan_token`].
        let (mut depth, mut own) = (0usize, 0usize);
        let (base, conds) = (self.text_levels(), self.conds.len());
        loop {
            if self.text_full(out.len()) {
                while self.text_levels() > base
                    && matches!(self.input.last(), Some(Frame::Tokens { .. } | Frame::Returned(_)))
                {
                    self.pop_frame();
                }
                while self.conds.len() > conds {
                    self.pop_conditional();
                }
                let at = self.position_span();
                out = vec![self.unknown_text(Unk::Code, at)];
                self.skip_unknown_text(true, &mut own, &mut 0, &mut Vec::new(), |m| m.text_levels() >= base);
                self.keep_dropped_text();
                break;
            }
            let mine = self.text_levels() <= base;
            let Some(token) = self.read(false) else { break };
            if opened_in.is_none() && self.gaps_raised != gaps && self.reading_document_text(token) {
                self.unread(token);
                self.body_lost_its_end(token.span, &mut out);
                break;
            }
            match token.tok {
                Tok::Chr(_, Catcode::Begin) => (depth, own) = (depth + 1, own + usize::from(mine)),
                Tok::Chr(_, Catcode::End) if depth == 0 => break,
                Tok::Chr(_, Catcode::End) => (depth, own) = (depth - 1, own.saturating_sub(usize::from(mine))),
                _ => {
                    if !self.expand_into(token, &mut out) {
                        break;
                    }
                    continue;
                }
            }
            out.push(token);
        }
        out
    }

    /// tex.web §§ 1046-1047 `insert_dollar_sign`: math material outside math, or `\par`, `\end` and vertical material inside
    /// it, puts the `$` TeX lacks before `token`, which is read again, in library text too (`\sec` in text is `\mathop`).
    /// A cell is restricted horizontal (§ 787) but for the `$` of its template.
    pub(super) fn insert_dollar(&mut self, token: Token, meaning: Option<&Meaning>) -> bool {
        use crate::engine::mode::Modes;
        // Neither arm can insert in no known mode: skip the name lookup.
        if self.mode.is_empty() {
            return false;
        }
        let math = match (token.tok, meaning) {
            (Tok::Chr(_, Catcode::Sup | Catcode::Sub), _) => true,
            (
                _,
                Some(Meaning::Register(
                    crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar,
                    _,
                )),
            ) => true,
            (Tok::Cs(sym), Some(Meaning::Primitive(p))) if crate::engine::builtins::math_kind(*p) => {
                match crate::engine::builtins::math_material(self.name(self.env.identity(sym))) {
                    Some(math) => math,
                    None => return false,
                }
            }
            _ => return false,
        };
        let insert = match math {
            true => !self.mode.meets(Modes::ANY_MATH),
            false => self.mode.within(Modes::ANY_MATH),
        };
        if !insert {
            return false;
        }
        // LuaTeX sets a math character in text as a character of its family's font (probed: `\mathchar"0141` in an
        // `\hbox`), and starts a paragraph for it.
        let character = || match (token.tok, meaning) {
            (_, Some(Meaning::Register(..))) => true,
            (Tok::Cs(sym), _) => {
                matches!(self.name(self.env.identity(sym)), "mathchar" | "Umathchar" | "Umathcharnum")
            }
            _ => false,
        };
        if math && self.out.plugins.engine.has_luatex() && character() {
            return self.horizontal_material(token);
        }
        if math && self.env.list_code() == Some(crate::engine::mode::group::ALIGN) && self.templates_lost() {
            let text = "the alignment's templates are not followed here: whether its cells are formulas is not known";
            let by = token.cs().unwrap_or(self.unknown);
            self.note_gap_with(Code::OpenAlignment, by, token.span, text.into());
            return false;
        }
        // the primitive's own name: `\par`, not expl3's `\tex_par:D` for it
        let what = match token.tok {
            Tok::Cs(sym) => format!("\\{}", self.name(self.env.identity(sym))),
            _ => "a script".into(),
        };
        let code = if math { Code::ScriptOutsideMath } else { Code::MissingDollar };
        self.diagnose_as(Severity::Warning, code, token.span, format!("missing $ inserted before {what}"));
        self.unread(token);
        self.unread(Token::new(Tok::Chr('$', Catcode::Math), token.span));
        true
    }

    /// Whether `span` stands after the file call in the call's own file:
    /// part of the text the call reads.
    pub(crate) fn after_file_call(&self, span: Span) -> bool {
        self.file_call.is_some_and(|(_, call)| call.file == span.file && (span.line, span.col) > (call.line, call.col))
    }
}
