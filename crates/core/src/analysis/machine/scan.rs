//! Math operands, scans and expansion into token lists.

use super::*;
use crate::analysis::facts::Code;

impl<'a> Machine<'a> {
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

    /// tex.web §§ 1151, 1158, 1163, 1165, 1176. Library macros too (`\sqrt`'s `\radical`), since
    /// the document may give the operand.
    pub(crate) fn await_math_operand(&mut self, at: Span) {
        if self.mode.meets(crate::engine::mode::Modes::ANY_MATH) && !self.reading_format() {
            self.math_operand = Some(at);
        }
    }

    /// tex.web §§ 403, 1151 `scan_math`. Returns whether the group opened.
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

    pub(super) fn math_char_operand(&mut self, c: char) -> Option<Option<bool>> {
        let engine = self.out.plugins.engine;
        let math = self.mode.within(crate::engine::mode::Modes::ANY_MATH);
        match self.char_code_known(crate::engine::builtins::CodeTable::Math, c) {
            Some(code) if crate::engine::builtins::math_code_is_active(code, engine) => (!math).then_some(None),
            Some(_) => Some(Some(true)),
            None => Some(None),
        }
    }

    pub(super) fn names_math_char(&self, sym: Sym) -> bool {
        matches!(
            self.env.meaning(sym),
            Meaning::Register(crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar, _)
                | Meaning::Char(_, Catcode::Letter | Catcode::Other)
        ) || self.math_char_command(sym).is_some()
    }

    pub(super) fn adds_no_atom(&self, sym: Sym) -> bool {
        use crate::engine::builtins::Primitive as P;
        match self.env.meaning(sym) {
            Meaning::Primitive(P::Register(
                crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar,
            )) => false,
            // tex.web §§ 1151, 1154
            Meaning::Register(crate::engine::tex::RegKind::MathChar | crate::engine::tex::RegKind::UMathChar, _)
            | Meaning::Char(_, Catcode::Letter | Catcode::Other) => true,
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
            Meaning::Primitive(P::OpenIn | P::CloseIn | P::CaseShift(_)) => true,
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
            // `\unskip`, `\unkern` and `\unpenalty` take an item away (tex.web § 1105).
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
            Meaning::Primitive(P::Mode(crate::engine::builtins::ModeCmd::Horizontal(
                crate::engine::builtins::Material::Unpackage { .. },
            ))) => true,
            // tex.web §§ 774-776, 1130.
            Meaning::Primitive(P::Mode(crate::engine::builtins::ModeCmd::Vertical(
                crate::engine::builtins::Material::Align,
            ))) => true,
            Meaning::Primitive(P::Mode(crate::engine::builtins::ModeCmd::Horizontal(
                crate::engine::builtins::Material::Rule { .. } | crate::engine::builtins::Material::Boundary { .. },
            ))) => true,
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
            Meaning::Undefined => !self.may_be_defined(sym),
            Meaning::Char(_, Catcode::Begin | Catcode::End | Catcode::Math | Catcode::Space) => true,
            meaning => self.expandable_meaning(&meaning),
        }
    }

    pub(super) fn one_unexpandable(&self, sym: Sym) -> bool {
        self.env.slot(sym).is_some_and(|b| b.may.is_none() && self.unexpandable_meaning(&b.meaning))
    }

    pub fn expandable(&self, sym: Sym) -> bool {
        self.expandable_meaning(&self.env.meaning_to_move(sym))
    }

    /// tex.web §§ 222, 344: `~` and `\~` are two meanings, and `\csname ~\endcsname` is the control
    /// symbol.
    pub fn active_sym(&mut self, c: char) -> Sym {
        self.intern(&format!("{}{c}", crate::engine::tex::ACTIVE))
    }

    pub fn active_cs(&mut self, token: Token) -> Option<Sym> {
        match token.tok {
            Tok::Chr(c, Catcode::Active) => Some(self.active_sym(c)),
            _ => None,
        }
    }

    pub(crate) fn name_of(&self, token: Token) -> Option<Sym> {
        match token.tok {
            Tok::Chr(c, Catcode::Active) => self.out.interner.lookup(&format!("{}{c}", crate::engine::tex::ACTIVE)),
            _ => token.cs(),
        }
    }

    pub(crate) fn outer_name(&self, token: Token) -> Option<Sym> {
        self.name_of(token).filter(|&sym| self.env.is_outer(sym))
    }

    /// A name a join left with only non-expanding meanings reads as itself when expanded.
    pub(crate) fn joined_unexpandable(&self, sym: Sym) -> bool {
        self.env
            .slot(sym)
            .filter(|b| matches!(b.meaning, Meaning::Unknown))
            .and_then(|b| b.may.as_ref())
            .is_some_and(|may| may.iter().all(|m| self.unexpandable_meaning(m)))
    }

    /// tex.web § 358.
    pub fn relax_when_noexpanded(&self, meaning: &Meaning) -> bool {
        matches!(meaning, Meaning::Undefined) || self.expandable_meaning(meaning)
    }

    pub(crate) fn reads_as_relax(&self, token: Token, sym: Sym) -> bool {
        self.read_noexpanded(token) && self.relax_when_noexpanded(&self.env.meaning(sym))
    }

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

    pub fn unexpandable_meaning(&self, meaning: &Meaning) -> bool {
        !matches!(meaning, Meaning::Unknown | Meaning::Undefined) && !self.expandable_meaning(meaning)
    }

    /// tex.web §§ 369, 477, 478.
    pub(super) fn store_literally(&mut self, out: &mut Vec<Token>, tokens: Vec<Token>) {
        if self.def_body_depth != Some(self.edef_depth) {
            out.extend(tokens);
            return;
        }
        for t in tokens {
            if t.is_cat(Catcode::Param) || t.cs().is_some_and(|sym| self.means_param(sym)) {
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

    pub(super) fn scan_as_paths(&mut self, unit: Unit) -> Vec<Token> {
        let acc = self.scan_paths(unit, Accum::default());
        self.settle_paired(acc.to_vec(), &acc.paired)
    }

    /// Each text alone would pair arms no run has.
    pub(crate) fn settle_paired(&mut self, text: Vec<Token>, links: &[(usize, Sym, Tok)]) -> Vec<Token> {
        let inert = |m: &Self, t: &Token| match t.tok {
            Tok::Cs(s) => !matches!(m.env.meaning(s), Meaning::Unknown | Meaning::Undefined) && !m.expandable(s),
            Tok::Chr(_, c) => c != Catcode::Active,
            _ => false,
        };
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

    /// Arms of choices inside join where the number ends, so a test on a bounded value leaves one
    /// path, not one per arm.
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

    /// Past `limits.scan_forks` a new choice is refused. The text scan then ends in unknown text,
    /// else the expansion is cut, or what takes the number would run on text no arm made.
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
            format!("a number took more than {limit} undecided choices (limits.scan_forks): the text and assignments of the expansion around it are unknown"),
        );
        match text {
            Some(t) => self.scan_stop = Some(t),
            None => self.cut(),
        }
    }

    /// A too long scan's text is unknown: cut short it would claim an end it does not have, and the
    /// rest would run as code.
    fn text_full(&mut self, len: usize) -> bool {
        if len < self.cfg.limits.expansion_tokens {
            return false;
        }
        let at = self.position_span();
        self.limit_reached("expansion_tokens", at);
        true
    }

    /// The scan's own braces stay, since the rest of its text closes them.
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

    /// Sound because an expanding scan assigns nothing, so one unknown token stands for all the
    /// arms could have made.
    pub(super) fn end_text_scan(&mut self, before: usize) {
        self.scan_stop = None;
        if !self.out.exhausted {
            (self.fate, self.halted) = (Fate::Open, false);
        }
        let span = self.position_span();
        let acc = self.scans.last_mut().expect("the scan is in flight");
        self.scratch.dropped_text.extend(acc.to_vec().drain(before.min(acc.len())..));
        acc.truncate(before);
        acc.hole = true;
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
        let acc = self.scans.last_mut().expect("the scan is in flight");
        let open = std::mem::take(&mut acc.depth);
        acc.tail.extend((0..open).map(|_| Token::new(Tok::Chr('}', Catcode::End), span)));
        acc.freeze();
    }

    /// Braces in the dropped lists that match none there are put back, so the scan of a body ends
    /// where TeX ends it.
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

    pub(crate) fn read_unknown(&mut self, span: Span) {
        self.read_unknown_from(span, false);
    }

    /// With `fresh` the cut dropped no expansion in flight. The braces before the first expandable
    /// token are kept, so `\expanded{{…}}` stays one group.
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
        for _ in 0..pops.min(self.conds.len().saturating_sub(own)) {
            self.pop_conditional();
        }
        for closer in closers {
            let t = closer.unwrap_or_else(|| self.unknown_text(Unk::Code, span));
            self.scans.last_mut().expect("the scan is in flight").tail.push(t);
        }
        if body && !closed && depth == 0 {
            self.close_from_below(span);
        }
        self.keep_dropped_text();
        let acc = self.scans.last_mut().expect("the scan is in flight");
        (acc.depth, acc.done) = (depth, true);
        acc.freeze();
    }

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

    /// The code below emits this body's `}` (`\if_false: { \fi: }`).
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
                    Tok::Chr(_, Catcode::End) if depth == 0 => return (0..pops).for_each(|_| self.pop_conditional()),
                    Tok::Chr(_, Catcode::End) => depth -= 1,
                    _ => fis += self.closing(&t, &mut Default::default()).0,
                }
                if fis > 0 {
                    (pops, fis) = (pops + 1, 0);
                }
                continue;
            };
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

    pub(super) fn emitted_close(&self, text: &[Token]) -> Option<usize> {
        use crate::engine::builtins::Cond;
        let (mut ifs, memo) = (0i64, &mut Default::default());
        for (i, t) in text.iter().enumerate() {
            let c = self.closing(t, memo).0;
            let prim = |p: Primitive| matches!(t.tok, Tok::Cs(s) if self.env.meaning(s).prim() == Some(p));
            if ifs > 0 {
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

    /// Only the innermost expansion gives up over a gap. A probe run is left alone, as it measures
    /// satex against the engine.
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

    /// tex.web § 477. A text met again in its own expansion (a joined `\a` leading to `\a`) is
    /// unknown text.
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
        // A text library code fails on is not the one that stands here, unless it fails on each.
        let expanded = self.expand_each(&opened.texts, true);
        let expanded = match expanded.as_deref() {
            Some([]) => self.expand_each(&opened.texts, false),
            _ => expanded,
        };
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

    fn expand_each(&mut self, texts: &[Rc<[Token]>], refutable: bool) -> Option<Vec<Rc<[Token]>>> {
        let mut expanded = Vec::with_capacity(texts.len());
        for text in texts {
            if !refutable || self.dropping.is_some() {
                expanded.push(self.expand_member(text.clone())?.into());
                continue;
            }
            self.raise_run(true);
            let (from, errors) = (self.raised_mark(), self.tex_errors);
            let outer = std::mem::replace(&mut self.enclosing_unknown_arm, true);
            let out = self.expand_member(text.clone());
            self.enclosing_unknown_arm = outer;
            let refuted = self.dropping.take().is_some();
            (self.dropping_possible, self.dropping_breaks) = (false, false);
            if refuted {
                let raised = self.raised_rows(from..self.raised_mark());
                self.retract(&raised);
                self.tex_errors = errors;
            }
            self.raise_run(false);
            if !refuted {
                expanded.push(out?.into());
            }
        }
        Some(expanded)
    }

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

    // An expansion assigns nothing, so all that the scan still makes can be unknown text.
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

    fn stays_in_scan(&self, sym: Sym) -> bool {
        let stays = |m: &Meaning| match m {
            Meaning::Macro(d) => d.protected && !self.pdf_string,
            m => self.unexpandable_meaning(m),
        };
        self.env.slot(sym).and_then(|b| b.may.as_deref()).is_some_and(|may| may.iter().all(stays))
    }

    pub(crate) fn texts_in_scan(&self, sym: Sym) -> bool {
        let expands = |m: &Meaning| m.as_macro().is_some_and(|d| !d.protected || self.pdf_string);
        self.joined_texts(sym).is_some()
            && self.env.slot(sym).and_then(|b| b.may.as_deref()).is_some_and(|may| may.iter().all(expands))
    }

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
            // tex.web § 367.
            Meaning::Primitive(Primitive::NoExpand) => {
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
            Meaning::Macro(m) if m.protected && !self.pdf_string => {
                self.note_met(sym, token.span);
                out.push(token)
            }
            // A one-of token is stored as `\expandafter` would leave it, not widened to unknown
            // text.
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
            // Each path reads on here: given back, the token would let them join again at once.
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
            // eTeX manual § 3.4.
            Meaning::Primitive(Primitive::Reinject) => {
                let body = self.read_general_text();
                self.store_literally(out, body);
            }
            // tex.web § 478.
            Meaning::Primitive(Primitive::Text(crate::engine::builtins::TextOf::The)) => {
                let tokens = self.the_tokens(token.span);
                let before =
                    out.len() + if self.cfg.arm_joins { self.scans.last().map_or(0, |acc| acc.len()) } else { 0 };
                if std::mem::take(&mut self.scratch.line_print)
                    && let Some((_, prints)) = self.scratch.line_prints.as_mut().filter(|p| p.0 == self.edef_depth)
                {
                    prints.push((before as u32, tokens.len() as u32));
                }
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
                // TeX reads it once (tex.web § 478).
                self.fast.many = true;
                return self.step_read(token);
            }
            _ => out.push(token),
        }
        true
    }

    /// A `\x` whose text is a copied text is appended at once, since none of its tokens act.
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

    /// tex.web §§ 473, 477. The `}` balances what expansion leaves, so `{\iffalse}\fi … }` spans
    /// what follows, which expl3's `\tex_edef:D … { \if_false: } \fi:` relies on.
    pub fn scan_expanded_body(&mut self, def: bool) -> Vec<Token> {
        let scanner = std::mem::replace(&mut self.scanner, if def { Scanner::Defining } else { Scanner::Absorbing });
        let id = self.scan_begin();
        let mut body = self.scan_expanded_body_in(def);
        self.end_expanded(id, &mut body);
        self.scanner = scanner;
        body
    }

    fn end_expanded(&mut self, id: usize, text: &mut Vec<Token>) {
        if self.scan_end(id) {
            let at = self.position_span();
            text.push(self.unknown_text(Unk::Code, at));
            self.keep_dropped_text();
        }
    }

    /// [`Machine::last_file`] alone does not do: a lookahead token leaves the window satex keeps
    /// once an argument scan reads and unreads it.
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

    /// A balanced replacement text never reaches the document's text (tex.web § 476), so satex lost
    /// a `}` and inserts it here (as § 336 does at a file's end). Otherwise the rest of the
    /// document goes into the body. A package's own text absorbed into its definition stays a gap.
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

    pub(super) fn scan_expanded_body_replaying(&mut self, opened_in: Option<FileId>, gaps: u64) -> Vec<Token> {
        let mut out = Vec::new();
        // `own`: the braces of the body's own text.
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

    /// tex.web §§ 1046-1047 `insert_dollar_sign`, in library text too (`\sec` in text is
    /// `\mathop`).
    pub(super) fn insert_dollar(&mut self, token: Token, meaning: Option<&Meaning>) -> bool {
        use crate::engine::mode::Modes;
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
        // LuaTeX sets a math character in text in its family's font and starts a paragraph (probed:
        // `\mathchar"0141` in an `\hbox`).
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
            let text = "the alignment's templates are not followed here: whether its cells are formulas is unknown";
            let by = token.cs().unwrap_or(self.unknown);
            self.note_gap_with(Code::OpenAlignment, by, token.span, text.into());
            return false;
        }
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

    pub(crate) fn after_file_call(&self, span: Span) -> bool {
        self.file_call.is_some_and(|(_, call)| call.file == span.file && (span.line, span.col) > (call.line, call.col))
    }
}
