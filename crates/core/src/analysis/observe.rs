//! Facts the interpreter notes as a construct runs, rather than by
//! modeling the command that caused it: `\write` lines and their keys,
//! what a `\csname` was formed for, payloads handed to the PDF writer.

use crate::analysis::facts::Code;
use crate::analysis::facts::CsnameRole;
use crate::analysis::machine::Machine;
use crate::analysis::roles::Ty;
use crate::engine::builtins::{Cond, OccKind, PdfOp, Primitive};
use crate::engine::tex::{Catcode, Meaning, RegKind, Span, Sym, Tok, Token, group_end};
use crate::engine::value::UNIT;
use crate::plugins::bib::{BIBDATA, DATASOURCE};
use crate::util::ends::Ends as _;
use std::rc::Rc;

/// TeX read the token at `span` as `ty`: a fact of the user's own files.
pub fn arg_type(m: &mut Machine, span: Span, ty: Ty) {
    if !m.own_file(span.file) || m.out.facts.types.len() >= m.cfg.limits.facts {
        return;
    }
    m.memo_type(span, ty);
    typed(m, span, ty);
}

/// [`arg_type`] without the open-record note. Repeats change nothing, so a replay makes it once.
pub fn typed(m: &mut Machine, span: Span, ty: Ty) {
    if !m.own_file(span.file) || m.out.facts.types.len() >= m.cfg.limits.facts {
        return;
    }
    // A `\csname`'s token stands at the name's first character: a name reader (`\def`) reads it.
    if ty == Ty::Cs && m.out.facts.slots.contains_key(&span) {
        return;
    }
    let slot = m.out.facts.types.entry(span).or_insert(crate::analysis::roles::Ty::Bottom);
    // Likewise a register formed by `\csname`, and an overlay spec: readers see its parts.
    if ty == Ty::Overlay {
        *slot = ty;
    }
    if matches!(*slot, Ty::Named(_) | Ty::Overlay) && !matches!(ty, Ty::Named(_)) {
        return;
    }
    *slot = slot.join(ty);
    // Lengths record the font their `em` and `ex` read in.
    if matches!(ty, Ty::Dimen | Ty::Glue | Ty::Reg(RegKind::Dimen | RegKind::Skip)) {
        let font = m.observed_font_state();
        let fonts = m.out.facts.length_fonts.entry(span).or_default();
        if !fonts.contains(&font) && fonts.len() < LENGTH_FONTS {
            fonts.push(font);
        }
    }
}

/// The arguments a parameter text reads between literal `<` and `>` (`\\def\\a<#1>`): overlay
/// specifications, typed at their first token.
pub fn between_angles(m: &mut Machine, text: &crate::engine::tex::ParameterText, arguments: &[Vec<Token>]) {
    use crate::engine::tex::ParamItem as P;
    let angle = |i: Option<&P>, c: char| matches!(i, Some(P::Lit(Tok::Chr(d, Catcode::Other))) if *d == c);
    for (i, item) in text.items.iter().enumerate() {
        let P::Param(n, _) = item else { continue };
        if i > 0
            && angle(text.items.get(i - 1), '<')
            && angle(text.items.get(i + 1), '>')
            && let Some(first) = arguments.get(usize::from(*n) - 1).and_then(|a| a.first())
        {
            arg_type(m, first.span, Ty::Overlay);
        }
    }
}

/// Fonts kept per length: a length read in more is shown against these.
const LENGTH_FONTS: usize = 8;

/// A `\csname` formed `name` from the user's text at `at`, its first `from`
/// characters put before it by the code: the kind of name the text is
/// (`pgf@sh@ns@` a node, `r@` a label, `color@` a color).
pub fn slot(m: &mut Machine, name: &str, from: usize, at: Span) {
    if from == 0 || !m.own_file(at.file) || m.out.facts.slots.len() >= m.cfg.limits.facts {
        return;
    }
    let prefix: String = name.chars().take(from).collect();
    // A color or listings-language name: the text is such a name.
    if let Some((_, kind)) = NAMED.iter().find(|(p, _)| *p == prefix) {
        arg_type(m, at, crate::analysis::roles::Ty::Key(*kind));
    }
    m.memo_slot(at, &prefix);
    m.out.facts.slots.entry(at).or_insert(prefix);
}

/// A `\csname…\endcsname` just formed `name`, `next` behind it where the input stands elsewhere.
pub fn csname(m: &mut Machine, name: &str, span: Span, next: Option<Token>) {
    // `\end{x}` forms `endx` while the body's font still holds. Once its group closes, the font is the outer one.
    if let Some(environment) = name.strip_prefix("end")
        && m.in_nullfont()
        && !m.nullfont_ends.iter().any(|e| &**e == environment)
    {
        crate::push_shared(&mut m.nullfont_ends, environment.into());
    }
    let role = role(m, span, next);
    m.note_csname(span, role);
    // `\let\x=\csname…\endcsname` reads the name like a use: cleveref's
    // `\cref@getref` takes `\r@⟨label⟩@cref` this way.
    if matches!(role, CsnameRole::Use | CsnameRole::Test | CsnameRole::LetTo) {
        read_name(m, name);
        named_color(m, name, role, span);
    }
}

/// An `\ifcsname…\endcsname` just tested `name`: a read, and a color's test (`\@ifundefinedcolor`).
pub fn tested(m: &mut Machine, name: &str, span: Span) {
    read_name(m, name);
    named_color(m, name, CsnameRole::Test, span);
}

/// A use of `name` where it is a color's control sequence.
fn named_color(m: &mut Machine, name: &str, role: CsnameRole, span: Span) {
    // A document color's name has an extra `\@backslashchar` before `color@`, unlike
    // xcolor's dispatch macros like "color@rgb": COLOR_NAME_PREFIX tells them apart.
    if let Some(color_name) = name.strip_prefix(COLOR_NAME_PREFIX).filter(|c| !c.is_empty()) {
        color_use(m, name, color_name, role, span);
    }
}

/// A color control sequence's name prefix: `\@backslashchar` then `color@`.
const COLOR_NAME_PREFIX: &str = "\\color@";

/// What listings forms a language's driver under: `\lstlang@⟨language⟩$⟨dialect⟩`, lowercase
/// (listings.sty, `\lst@DefDriver`).
pub const LISTINGS_PREFIX: &str = "lstlang@";

/// The prefixes a `\csname` puts before the text of a kind of name.
const NAMED: [(&str, crate::analysis::roles::KeyKind); 2] = [
    (COLOR_NAME_PREFIX, crate::analysis::roles::KeyKind::Color),
    (LISTINGS_PREFIX, crate::analysis::roles::KeyKind::Language),
];

/// A use, test, or `\colorlet` source of `\color@⟨name⟩`. `full` is the
/// control sequence's own name text, for looking its meaning up.
fn color_use(m: &mut Machine, full: &str, color_name: &str, role: CsnameRole, span: Span) {
    // Package uses are recorded too: a replay pushes the cached fact again, so hit and miss agree.
    if m.out.facts.color_uses.len() >= m.cfg.limits.facts {
        return;
    }
    // the document's call, not the package macro that formed the name
    let span = m.call_site(span);
    let defined = color_name_defined(m, full);
    let call = m.file_call.map(|(_, at)| m.own_site(at));
    m.out.facts.color_uses.push(crate::analysis::facts::ColorUse {
        name: crate::engine::source::as_written(color_name).into_owned(),
        role,
        defined,
        span,
        call,
        via: m.file_call.map(|(sym, _)| sym),
        package: m.package(),
        certain: m.exact(),
    });
}

fn color_name_defined(m: &mut Machine, full: &str) -> bool {
    let sym = m.out.interner.lookup(full);
    sym.is_some_and(|sym| !matches!(m.env.meaning(sym), crate::engine::tex::Meaning::Undefined))
}

/// The control sequence of color `name` as facts hold it, in the engine's encoding.
fn color_cs(name: &str) -> String {
    format!("{COLOR_NAME_PREFIX}{}", crate::engine::source::recode(name))
}

/// Whether color `name` is defined, as a use of it now says ([`color_use`]).
pub(crate) fn color_defined(m: &mut Machine, name: &str) -> bool {
    color_name_defined(m, &color_cs(name))
}

/// A use of color `name` a kept effect makes again ([`color_use`]), at the call standing now.
pub(crate) fn color_use_named(m: &mut Machine, name: &str, role: CsnameRole, span: Span) {
    color_use(m, &color_cs(name), name, role, span);
}

/// `\color@⟨name⟩` was just (re)defined or `\let`-aliased: xcolor stores
/// every color as `\xcolor@{cls}{drv}{model}{spec}` in one of its core
/// models (xcolor § 2.5, `\XC@definec@lor`). Fired from
/// [`crate::analysis::machine::Machine::define`], so `\definecolor`, `\providecolor`,
/// `\colorlet` and `\definecolorset` all arrive here alike.
pub fn color_def(m: &mut Machine, name: &str, meaning: &crate::engine::tex::Meaning, by: Sym, span: Span) {
    let Some(color_name) = name.strip_prefix(COLOR_NAME_PREFIX) else { return };
    // A package-defined color is recorded too (see `color_use`).
    if color_name.is_empty() || m.out.facts.colors.len() >= m.cfg.limits.facts {
        return;
    }
    let value = meaning.as_macro().and_then(|mac| parse_stored_color(m, &mac.replacement_text));
    let via = m.file_call.map(|(sym, _)| sym);
    // A package's own call declares nothing the document wrote.
    let from_document = m.file_call.is_some_and(|(_, at)| m.project_file(at.file));
    let declared = from_document.then(|| declared_spec(m, color_name)).flatten();
    // The name's slot ([`slot`]) says how much of it the code put before the document's text.
    let shown = (m.name_token.and_then(|t| m.out.facts.slots.get(&t.span)))
        .and_then(|prefix| name.strip_prefix(prefix.as_str()))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(color_name);
    let shown = crate::engine::source::as_written(shown).into_owned();
    let alias = matches!(m.env.meaning(by).prim(), Some(Primitive::Let { .. }));
    m.out.facts.colors.push(crate::analysis::facts::ColorDef {
        name: crate::engine::source::as_written(color_name).into_owned(),
        shown,
        alias,
        value,
        declared: declared.as_ref().map(|(model, spec, _)| (*model, spec.clone())),
        spec_span: declared.as_ref().map(|(.., span)| *span),
        span,
        via,
        package: m.package(),
        certain: m.exact(),
    });
}

/// `\@currentlabel` was just defined by a `\refstepcounter`: of the environment itself while its
/// `\begin` or `\end` runs or in its display, of a list under a document `\item` (source2e,
/// ltlists.dtx `\@item`), else of a command in a body (`\section` in `multicols`).
pub fn numbered(m: &mut Machine, name: &str, meaning: &Meaning) {
    if name != "@currentlabel" {
        return;
    }
    let Some((call, span)) = m.file_call else { return };
    if !m.own_file(span.file) {
        return;
    }
    let call = m.name(call).to_string();
    if (matches!(&*call, "begin" | "end") || m.mode.within(crate::engine::mode::Modes::DISPLAY_MATH))
        && let Some(&env) = m.env_stack.last()
    {
        let env = m.name(env).to_string();
        m.occurrence(OccKind::Numbered, env, None, span);
    }
    if call != "item" || m.out.facts.items.len() >= m.cfg.limits.facts {
        return;
    }
    let Some(mac) = meaning.as_macro() else { return };
    let label = crate::engine::tex::label_text_of(&mac.replacement_text, &m.out.interner);
    // `\usecounter{\@enumctr}` keeps the name behind a macro: follow
    // parameterless one-token bodies to the text.
    let mut counter = m.out.interner.lookup("@listctr");
    let mut text = None;
    for _ in 0..4 {
        let Some(Meaning::Macro(body)) = counter.and_then(|sym| m.env.slot(sym)).map(|b| &b.meaning) else { break };
        match &body.replacement_text[..] {
            _ if body.arity() != 0 => break,
            [Token { tok: Tok::Cs(next), .. }] => counter = Some(*next),
            toks => {
                text = Some(crate::engine::tex::text_of(toks, &m.out.interner));
                break;
            }
        }
    }
    let Some(counter) = text.filter(|t| !t.is_empty()) else { return };
    let register = m.out.interner.lookup(&format!("c@{counter}")).and_then(|c| match m.env.slot(c)?.meaning {
        Meaning::Register(RegKind::Count, index) => Some(index),
        _ => None,
    });
    let value = register.and_then(|index| {
        let sym = m.register_sym(RegKind::Count, i64::from(index));
        m.env.slot(sym)?.value.num().map(|(_, n)| (n.lo, n.hi))
    });
    let certain = m.exact();
    m.out.facts.items.push(crate::analysis::facts::ListItem { span, counter, value, label, certain });
}

/// `\xcolor@{cls}{drv}{model}{spec}`, as `\XC@definec@lor` stores every
/// color (xcolor.sty): read the last two groups back as a [`Colors`].
fn parse_stored_color(m: &Machine, body: &[Token]) -> Option<crate::engine::value::Colors> {
    let xcolor_at = m.out.interner.lookup("xcolor@");
    let found = body.iter().position(|t| matches!(t.tok, Tok::Cs(sym) if Some(sym) == xcolor_at));
    // without xcolor the macro holds what setting the color writes (color.sty § "driver interface")
    let Some(start) = found else {
        let plain = body.iter().all(|t| matches!(t.tok, Tok::Chr(..)));
        let color = plain.then(|| set_color(&crate::engine::tex::text_of(body, &m.out.interner)))??;
        return Some(crate::engine::value::Colors::exact(color));
    };
    let groups = brace_groups(&body[start + 1..], 4)?;
    let model = crate::engine::tex::text_of(groups[2], &m.out.interner);
    let spec = crate::engine::tex::text_of(groups[3], &m.out.interner);
    let model = crate::engine::value::Model::parse(model.trim())?;
    let color = crate::engine::value::parse_color(model, &spec)?;
    Some(crate::engine::value::Colors::exact(color))
}

/// The color a driver's operators set: PDF's `r g b rg r g b RG` (`g`, `k` alike), or dvips'
/// and xdvipdfmx's `rgb r g b` (`gray`, `cmyk` alike).
fn set_color(operators: &str) -> Option<crate::engine::value::Color> {
    use crate::engine::value::Model;
    let words: Vec<&str> = operators.split_whitespace().collect();
    let (&first, rest) = words.split_first()?;
    let (model, parts) = match first {
        "gray" => (Model::Gray, rest),
        "rgb" => (Model::Rgb, rest),
        "cmyk" => (Model::Cmyk, rest),
        _ => {
            // the fill operators, then the same in upper case for strokes
            let half = words.len() / 2;
            let (fill, stroke) = words.split_at(half);
            let (&op, parts) = fill.split_last()?;
            let model = match op {
                "g" => Model::Gray,
                "rg" => Model::Rgb,
                "k" => Model::Cmyk,
                _ => return None,
            };
            let same = stroke.split_last().is_some_and(|(s, v)| *s == op.to_ascii_uppercase() && v == parts);
            same.then_some((model, parts))?
        }
    };
    crate::engine::value::parse_color(model, &parts.join(","))
}

/// `\XC@definec@lor` expansions with five arguments, by the color name each read,
/// oldest first, and how many were scanned: [`declared_spec`] reads only new ones
/// (quadratic per color under beamer's themes).
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct ColorSpecs {
    scanned: usize,
    by_name: Vec<(usize, String)>,
}

/// The model and spec text `\XC@definec@lor` read for `color_name`, from the
/// kept argument capture. `None` when arguments aren't kept, so `declared`
/// stays unclaimed rather than guessed.
fn declared_spec(m: &mut Machine, color_name: &str) -> Option<(crate::engine::value::Model, String, Span)> {
    let target = m.out.interner.lookup("XC@definec@lor")?;
    let (expansions, index) = (&m.out.facts.expansions, &mut m.color_specs);
    // Expansions only grow (a reset clears both), so a shorter list is another run's.
    if index.scanned > expansions.len() {
        *index = ColorSpecs::default();
    }
    for (at, e) in expansions.iter().enumerate().skip(index.scanned) {
        if e.name == target && e.arguments.len() >= 5 {
            index.by_name.push((at, crate::engine::tex::text_of(&e.arguments[1], &m.out.interner)));
        }
    }
    index.scanned = expansions.len();
    index.by_name.iter().rev().filter(|(_, name)| name == color_name).find_map(|&(at, _)| {
        let e = &expansions[at];
        let model_text = crate::engine::tex::text_of(&e.arguments[3], &m.out.interner);
        let spec = crate::engine::tex::text_of(&e.arguments[4], &m.out.interner);
        let model = crate::engine::value::Model::parse(model_text.trim())?;
        let span = e.arguments[4].first().map(|t| t.span).unwrap_or(e.span);
        Some((model, spec, span))
    })
}

/// Split `toks` into `n` balanced brace groups written back to back
/// (`{a}{b}{c}{d}`), as xcolor always writes them.
fn brace_groups(toks: &[Token], n: usize) -> Option<Vec<&[Token]>> {
    let mut out = Vec::with_capacity(n);
    let mut i = 0;
    for _ in 0..n {
        if !matches!(toks.get(i)?.tok, Tok::Chr(_, Catcode::Begin)) {
            return None;
        }
        let start = i + 1;
        let end = group_end(toks, start)?;
        out.push(&toks[start..end]);
        i = end + 1;
    }
    Some(out)
}

/// What a `\pdfcolorstack` does to the drawing, as a literal: a set color is
/// its operators (xcolor's `0 1 0 rg 0 1 0 RG`), a push the same after
/// [`PUSH_COLOR`], a pop is [`POP_COLOR`]. The picture's reader keeps the stack.
pub fn color_literal(m: &mut Machine, color: Option<(&[Token], bool)>, span: Span) {
    let text = match color {
        Some((tokens, push)) => {
            let ops = crate::engine::tex::text_with_groups(&m.expand_tokens(tokens.into()), &m.out.interner);
            if push { format!("{PUSH_COLOR} {ops}") } else { ops }
        }
        None => POP_COLOR.to_string(),
    };
    color_set(m, text.into(), span);
}

/// The literal `text` of a color change, here or where a replay changes it again.
pub(crate) fn color_set(m: &mut Machine, text: std::rc::Rc<str>, span: Span) {
    if m.out.facts.literals.len() >= m.cfg.limits.facts {
        return;
    }
    literal(m, m.file_call.map_or(span, |(_, at)| at), text.to_string());
    if m.env.memo_recording() {
        m.memo_did(crate::analysis::machine::Deed::Color(text, span), 0..0, Default::default());
    }
}

/// Records the literal `text` written by the call at `at`, room left for it or not.
fn literal(m: &mut Machine, at: Span, text: String) {
    let (chars, page) = (m.out.facts.text.at.len() as u32, m.output_active());
    m.out.facts.literals.push(crate::analysis::facts::Literal { at, text, chars, page });
}

/// The literal a `\pdfcolorstack … pop` stands as, and the mark a push's
/// operators follow: no PDF operator spells them.
pub const POP_COLOR: &str = "%pop-color";
pub const PUSH_COLOR: &str = "%push-color";
/// The literal a box placed in a drawing stands as: `%place x y n a:b …`, see [`placed`].
pub const PLACE: &str = "%place";

/// Whether the call running now drew the last literal but for colors, room left for more.
pub fn drawing(m: &Machine) -> bool {
    let (at, lits) = (m.file_call.map(|(_, at)| at), &m.out.facts.literals);
    lits.len() < m.cfg.limits.facts && lits.iter().rev().take_while(|l| Some(l.at) == at).any(|l| !only_colors(&l.text))
}

/// Whether a literal only changes the color. A colored text is no drawing: its box needs no note.
fn only_colors(text: &str) -> bool {
    text.starts_with(PUSH_COLOR)
        || text == POP_COLOR
        || matches!(text.split_whitespace().last(), Some("g" | "G" | "rg" | "RG" | "k" | "K"))
}

/// A box with text put on a horizontal list while the same call draws (pgf puts a node's
/// text by `\hskip x \raise y \hbox{…}`): where its origin lands, `?` where not known,
/// the literals written in it (from literal `from` on) and the characters it holds. The
/// picture's reader moves them there.
pub fn placed(m: &mut Machine, from: u32, ranges: &[(u32, u32)], shift: crate::engine::mode::Dim) {
    let n = (m.out.facts.literals.len() as u32).saturating_sub(from);
    if (ranges.is_empty() && n == 0) || m.list_kind() != Some(true) {
        return;
    }
    let at = m.file_call.map(|(_, at)| at);
    let pt = |v: Option<i64>| v.map_or("?".to_string(), |v| format!("{}", v as f64 / UNIT as f64));
    let along = m.natural.and_then(|n| n.along.known());
    let (at, chars) = (at.expect("drawing"), m.out.facts.text.at.len() as u32);
    // the ranges count back from `chars`, so they move with it when a rerun shifts the text
    let mut text = format!("{PLACE} {} {} {n}", pt(along), pt(shift.known().map(|s| -s)));
    for (a, b) in ranges {
        text.push_str(&format!(" {}:{}", chars.saturating_sub(*a), chars.saturating_sub(*b)));
    }
    literal(m, at, text);
}

/// The literals a box going into register `r` (`?` unknown) holds, with its text: `%boxed n r a:b …`,
/// the `n` literals before this one and the ranges counted back as [`placed`] counts them.
/// Where the box is placed later, they are drawn (pgf's nodes positioned later, forest's).
pub const BOXED: &str = "%boxed";

/// The literal a register's box used while the same call draws stands as: `%used r`, `%used r copy`
/// where the register keeps it.
pub const USED: &str = "%used";

pub fn used(m: &mut Machine, register: i64, take: bool) {
    if let Some(at) = m.file_call.map(|(_, at)| at).filter(|_| drawing(m)) {
        literal(m, at, format!("{USED} {register}{}", if take { "" } else { " copy" }));
    }
}

/// The literal that says the running call [`used`] a register's box just now.
fn just_used(m: &Machine) -> Option<u32> {
    let lits = &m.out.facts.literals;
    (lits.last().is_some_and(|l| l.text.starts_with(USED)) && drawing(m)).then(|| lits.len() as u32 - 1)
}

/// That box went on the list, moved by `shift`.
pub fn used_at(m: &mut Machine, shift: crate::engine::mode::Dim) {
    if let Some(from) = just_used(m) {
        let ranges = m.fetched.clone();
        placed(m, from, &ranges, shift);
    }
}

/// That box went into `register` (`\setbox1=\box2`).
pub fn reboxed(m: &mut Machine, register: Option<i64>, ranges: &[(u32, u32)]) {
    if let Some(from) = just_used(m) {
        boxed(m, register, from, ranges);
    }
}

pub fn boxed(m: &mut Machine, register: Option<i64>, from: u32, ranges: &[(u32, u32)]) {
    let lits = &m.out.facts.literals;
    let n = (lits.len() as u32).saturating_sub(from);
    let drew = || lits.iter_from(from as usize).any(|l| !only_colors(&l.text));
    let Some(last) = lits.last().filter(|_| lits.len() < m.cfg.limits.facts && (drawing(m) || drew())) else {
        return;
    };
    let (at, chars) = (last.at, m.out.facts.text.at.len() as u32);
    let mut text = format!("{BOXED} {n} {}", register.map_or("?".to_string(), |r| r.to_string()));
    for (a, b) in ranges {
        text.push_str(&format!(" {}:{}", chars.saturating_sub(*a), chars.saturating_sub(*b)));
    }
    literal(m, at, text);
}

/// A `\pdfcolorstack` the run executed (pdfTeX manual § 4.19): `stack` is
/// `None` when [`Machine::scan_int`] could not decide it.
pub fn color_stack(m: &mut Machine, stack: Option<i64>, op: crate::analysis::facts::StackOp, span: Span) {
    // Driver stacks count too (pdftex.def sets the page's start color): a package's unbalanced push is reported.
    if m.out.facts.color_stack.len() >= m.cfg.limits.facts {
        return;
    }
    m.out.facts.color_stack.push(crate::analysis::facts::ColorStack { stack, op, span, certain: m.exact() });
    if m.env.memo_recording() {
        m.memo_did(crate::analysis::machine::Deed::Stack(stack, op, span), 0..0, Default::default());
    }
}

/// Where an occurrence recorded once the run has ended belongs.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OccContext {
    pub package: Option<crate::engine::tex::Sym>,
    pub expanded: Option<Span>,
    pub call: Option<(crate::engine::tex::Sym, Span)>,
    pub site: Option<(crate::engine::tex::Sym, Span)>,
    pub within: Option<crate::engine::env::NodeId>,
    pub cds: Vec<crate::analysis::graph::ControlDep>,
    pub section: Option<std::rc::Rc<str>>,
    pub certain: bool,
    /// [`Occurrence::written`].
    pub written: Box<[Span]>,
    /// [`Occurrence::typed`].
    pub typed: crate::analysis::facts::Typed,
    /// The braced and bracketed parts of the call's own text, as far as it was read ([`call_parts`]).
    #[serde(default)]
    pub parts: std::rc::Rc<[Part]>,
}

/// A braced or bracketed part of a call's text, or a member of its list: where it starts, and the delimiter closing
/// its argument.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Part {
    text: String,
    at: Span,
    close: Span,
}

impl AsRef<str> for Part {
    fn as_ref(&self) -> &str {
        &self.text
    }
}

impl OccContext {
    /// [`Occurrence::arg`](crate::analysis::facts::Occurrence::arg) of `key` at `from`. A file's name may gain
    /// its extension on the way (`pic` for `pic.png`), a graphic the folder it was found in (`img/pic.png`).
    pub fn arg(&self, kind: OccKind, key: &str, from: Span) -> Option<(Span, Span)> {
        let place = |p: &Part| (p.at.line, p.at.col);
        let found_in = |name: &str, text: &str| name.strip_suffix(text).is_some_and(|dir| dir.ends_with('/'));
        let spells = |p: &&Part| {
            let text = p.text.as_str();
            let stem = || key.rsplit_once('.').map_or(key, |(stem, _)| stem);
            text == key.trim()
                || key.strip_prefix(text).is_some_and(|e| e.starts_with('.'))
                || kind == OccKind::Graphics && (found_in(key, text) || found_in(stem(), text))
        };
        let found = self.parts.iter().filter(|p| p.at.file == from.file && place(p) >= (from.line, from.col));
        found.filter(spells).min_by_key(|p| (p.text != key.trim(), place(p))).map(|p| (p.at, p.close))
    }
}

/// The `.aux` lines that name the files BibTeX reads: its databases and its style.
const TOOL_FILES: [&str; 2] = [BIBDATA, "bibstyle"];

/// A line a `\write` handed a file: its leading command (empty for text like a
/// `.bcf`'s XML), its arguments, and the names defined where the file is read back.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WrittenLine {
    /// The file it went to, where that is known.
    file: Option<String>,
    head: String,
    /// The XML element each of `args` is the content of.
    elements: Vec<String>,
    args: Vec<String>,
    /// The arguments that are text the document gave the writing call,
    /// each where its own text stands.
    keys: Vec<(String, Span)>,
    /// The braced texts of a command the document wrote to another file through this line, each
    /// where that command stands (`\label{k}` of a margin note), if the call's own text has it.
    carried: Vec<(String, Option<Span>)>,
    defined: Defined,
    span: Span,
    context: OccContext,
    /// The line is the writing call's own source, as far as it was read (memoize's `.memo` of
    /// `\begin{x}…`): a copy TeX reads back, naming no key for another program.
    copies: bool,
}

/// The names a written line defines, once asked for: a line that carries no key of the document's is run only when
/// one after it is, whose meaning may hang on it ([`run_waiting`]).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
enum Defined {
    Names(Vec<String>),
    Waits(String),
    /// Nothing defines the line's `head` at `\begin{document}`: the text waits for its file to be read back
    /// ([`read_back`]) or for the end of the run ([`settle`]).
    Held(String),
    /// Not a line of its own, but what a held one, of the same call and arguments, defined where its file was read.
    Read(Vec<String>),
}

/// Two runs that wrote the same lines may have come to ask about one of them only in the longer.
impl PartialEq for Defined {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Defined::Names(a), Defined::Names(b)) | (Defined::Read(a), Defined::Read(b)) => a == b,
            (Defined::Waits(a) | Defined::Held(a), Defined::Waits(b) | Defined::Held(b)) => a == b,
            (Defined::Read(_), _) | (_, Defined::Read(_)) => false,
            _ => true,
        }
    }
}

impl std::ops::Deref for Defined {
    type Target = [String];
    fn deref(&self) -> &[String] {
        match self {
            Defined::Names(names) | Defined::Read(names) => names,
            Defined::Waits(_) | Defined::Held(_) => &[],
        }
    }
}

impl WrittenLine {
    /// Whether `line` is of the same writing call and arguments.
    fn is_of_call(&self, line: &WrittenLine) -> bool {
        (self.span, &self.file, &self.head, &self.args) == (line.span, &line.file, &line.head, &line.args)
    }

    /// Where the writing call stands.
    pub(crate) fn place(&self) -> Span {
        self.span
    }

    /// The key texts alone, for matching against the names the line defined.
    fn keys(&self) -> Vec<String> {
        self.keys.iter().map(|(key, _)| key.clone()).collect()
    }

    /// Where an occurrence of `key` belongs: at the key's own text, with the
    /// writing call kept as what expanded it. amsmath defers a display's
    /// `\label` to the `\end`, so the write is not where the key stands.
    fn at(&self, key: &str) -> (Span, OccContext) {
        let Some(span) = self.keys.iter().find(|(k, _)| k == key.trim()).map(|(_, s)| *s) else {
            return (self.span, self.context.clone());
        };
        let mut context = self.context.clone();
        // a key that stands at the call itself keeps the place of the macro body's command that wrote it
        if span != self.span {
            context.expanded = Some(self.span);
        }
        (span, context)
    }
}

/// The names body calls read, each read once: a loop in a call reads its names alike again.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct NameReads {
    pub list: crate::fixed::Chunked<NameRead>,
    /// Where each name read at a call site stands in `list`.
    at: crate::fixed::SharedMap<(crate::engine::tex::Sym, Span), Vec<u32>>,
}

impl NameReads {
    fn push_at(&mut self, key: (crate::engine::tex::Sym, Span), i: u32) {
        match self.at.get_mut(&key) {
            Some(v) => v.push(i),
            None => self.at.insert_mut(key, vec![i]),
        }
    }

    /// Adds `read` unless the same call read the name alike before.
    fn push(&mut self, read: NameRead) {
        let key = (read.name, read.span);
        if !self.at.get(&key).is_some_and(|same| same.iter().any(|&i| self.list[i as usize] == read)) {
            self.push_at(key, self.list.len() as u32);
            self.list.push(read);
        }
    }

    /// `list`, indexed anew.
    pub(crate) fn of(list: crate::fixed::Chunked<NameRead>) -> NameReads {
        let mut reads = NameReads::default();
        for (i, read) in list.iter().enumerate() {
            reads.push_at((read.name, read.span), i as u32);
        }
        reads.list = list;
        reads
    }
}

impl NameRead {
    /// Where the reading call stands.
    pub(crate) fn place(&self) -> Span {
        self.span
    }
}

/// A name a call in the document body read.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NameRead {
    pub(crate) name: crate::engine::tex::Sym,
    call: crate::engine::tex::Sym,
    span: Span,
    /// Where the read's occurrence stands ([`Machine::own_site`]).
    site: Span,
    context: OccContext,
}

impl NameRead {
    pub fn name(&self) -> crate::engine::tex::Sym {
        self.name
    }
}

/// What a stretch of a document's own file leaves for [`relate`]: the names its calls read,
/// the lines it wrote and the names it built of keys. A package cache keeps it with the
/// stretch's effect (`cache.files`), the vertices numbered by [`Left::map_nodes`].
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Left {
    reads: Vec<NameRead>,
    lines: Vec<WrittenLine>,
    keys: Vec<KeyName>,
}

/// A name a document call built of its own arguments: the name, the key in it, the call,
/// its place and where an occurrence of it belongs ([`defined_name`]).
pub type KeyName = (String, String, crate::engine::tex::Sym, Span, OccContext);

impl Left {
    /// What the run left since it held `at` name reads, written lines and key names.
    pub(crate) fn since(m: &Machine, at: [usize; 3]) -> Left {
        Left {
            reads: m.name_reads.list.iter_from(at[0]).cloned().collect(),
            lines: m.written_lines[at[1]..].to_vec(),
            keys: m.key_names[at[2]..].to_vec(),
        }
    }

    /// How many of each the run holds: where the next [`Left::since`] begins.
    pub(crate) fn mark(m: &Machine) -> [usize; 3] {
        [m.name_reads.list.len(), m.written_lines.len(), m.key_names.len()]
    }

    /// Every vertex a context names becomes `f` of it. A context drops one `f` has none for.
    pub(crate) fn map_nodes(
        &mut self,
        mut f: impl FnMut(crate::engine::env::NodeId) -> Option<crate::engine::env::NodeId>,
    ) {
        let reads = self.reads.iter_mut().map(|r| &mut r.context);
        let lines = self.lines.iter_mut().map(|l| &mut l.context);
        for context in reads.chain(lines).chain(self.keys.iter_mut().map(|k| &mut k.4)) {
            context.within = context.within.and_then(&mut f);
            context.cds.retain_mut(|cd| f(cd.on).map(|on| cd.on = on).is_some());
        }
    }

    /// The run goes on as one that read the stretch.
    pub(crate) fn give(self, m: &mut Machine) {
        self.reads.into_iter().for_each(|read| m.name_reads.push(read));
        run_waiting(m, None);
        m.written_lines.extend(self.lines);
        m.key_names.extend(self.keys);
    }
}

/// A definition made while a written line runs in the sandbox.
pub fn defined_name(m: &mut Machine, sym: crate::engine::tex::Sym) {
    if let Some(defined) = &mut m.line_defined {
        defined.push(sym);
        return;
    }
    // Otherwise a name a document call defines from its own arguments: one
    // `\csname` built from text, not a token of the code (`\reserved@a`
    // holds no key `a`).
    if m.package().is_some() || m.reading_format() || m.last_named_cs != Some(sym) {
        return;
    }
    key_name(m, sym);
}

/// A name `\csname` built was defined here: a key, where the document call around gave part of it.
/// A replay asks again, its own call may give another.
pub(crate) fn key_name(m: &mut Machine, sym: crate::engine::tex::Sym) {
    if m.env.memo_recording() {
        m.memo_did(crate::analysis::machine::Deed::Name(sym), 0..0, Default::default());
    }
    let Some((call, span)) = m.file_call else { return };
    if !m.own_file(span.file) {
        return;
    }
    let context = call_context(m, span);
    let name = m.name(sym).to_string();
    let Some((key, _, _)) = within(&name, context.parts.iter()).filter(|(_, p, s)| !p.is_empty() || !s.is_empty())
    else {
        return;
    };
    m.key_names.push((name, key, call, span, context));
}

/// [`Machine::occurrence_context`] with the parts of the call at `span`.
pub(crate) fn call_context(m: &mut Machine, span: Span) -> OccContext {
    OccContext { parts: call_parts(m, span), ..m.occurrence_context() }
}

/// What the call at `span` in a document file was given: the contents of
/// its braced arguments, so far as it has read them.
fn call_parts(m: &mut Machine, span: Span) -> std::rc::Rc<[Part]> {
    if !m.own_file(span.file) {
        return std::rc::Rc::from([]);
    }
    let Some(mouth) = m.reading(span.file) else { return std::rc::Rc::from([]) };
    let here = mouth.here();
    if let Some((at, until, parts)) = &m.call_parts
        && (*at, *until) == (span, here)
    {
        return parts.clone();
    }
    let parts: std::rc::Rc<[Part]> = argument_parts(&mouth.since(span.line, span.col), span).into();
    m.call_parts = Some((span, here, parts.clone()));
    parts
}

/// The contents of the braced groups and bracketed options in `text`, at every depth: a key in an
/// argument's argument (`\textbf{see \ref{a}}`) or an option (`\hyperref[a]{text}`) is a part too.
fn argument_parts(text: &str, call: Span) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut open: Vec<(char, usize)> = Vec::new();
    // where each byte of `text` stands
    let mut places = Vec::with_capacity(text.len());
    let mut here = call;
    for c in text.chars() {
        places.extend(std::iter::repeat_n(here, c.len_utf8()));
        here = if c == '\n' { Span::new(call.file, here.line + 1, 1) } else { Span { col: here.col + 1, ..here } };
    }
    for (at, c) in text.char_indices() {
        match c {
            '{' | '[' => open.push((c, at + 1)),
            '}' | ']' => {
                // a bracket inside braces (`{a]b}`) closes nothing
                let opener = if c == '}' { '{' } else { '[' };
                let Some(depth) = open.iter().rposition(|o| o.0 == opener) else { continue };
                if c == ']' && depth + 1 != open.len() {
                    continue;
                }
                if let Some((_, start)) = open.drain(depth..).next() {
                    // a list's members are parts too (`\cref{a,b}`)
                    let part = &text[start..at];
                    let members =
                        part.split(',').scan(start, |from, m| Some((std::mem::replace(from, *from + m.len() + 1), m)));
                    for (from, member) in members.chain([(start, part)]) {
                        let lead = member.len() - member.trim_start().len();
                        let text = member.trim().to_string();
                        parts.push(Part { text, at: places[from + lead], close: places[at] });
                    }
                }
            }
            _ => {}
        }
    }
    parts.retain(|p| !p.text.is_empty() && !p.text.contains(['{', '}', '\\']));
    parts.sort_by(|a, b| (&a.text, a.at.line, a.at.col).cmp(&(&b.text, b.at.line, b.at.col)));
    parts.dedup_by(|a, b| a.text == b.text && a.at == b.at);
    parts
}

/// The argument a name is made of, whole and bounded by what is not a
/// letter or digit, and the shape around it: the one that leaves least.
fn within<'a, S: AsRef<str> + ?Sized + 'a>(
    name: &str,
    args: impl IntoIterator<Item = &'a S>,
) -> Option<(String, String, String)> {
    args.into_iter()
        .map(AsRef::as_ref)
        .filter(|a: &&str| !a.is_empty() && a.len() < name.len())
        .filter_map(|a| {
            starts(name).find_map(|at| Some((a, &name[..at], name[at..].strip_prefix(a).filter(|rest| bounds(rest))?)))
        })
        .min_by_key(|(_, p, s)| p.len() + s.len())
        .map(|(a, p, s)| (a.to_string(), p.to_string(), s.to_string()))
}

/// Where a key may begin in `name`: at its start and behind each character that is no letter or digit.
fn starts(name: &str) -> impl Iterator<Item = usize> {
    let behind = name.char_indices().filter(|(_, c)| !c.is_alphanumeric()).map(|(at, c)| at + c.len_utf8());
    std::iter::once(0).chain(behind)
}

/// Whether a key may end in front of `rest`.
fn bounds(rest: &str) -> bool {
    !rest.starts_with(char::is_alphanumeric)
}

/// Those of `keys` that [`within`] finds in `name`, however many they are.
fn keys_in<'n, S: std::borrow::Borrow<str> + Eq + std::hash::Hash>(
    name: &'n str,
    keys: &crate::fixed::HashSet<S>,
) -> impl Iterator<Item = &'n str> {
    let ends = |from: usize| name[from..].char_indices().map(move |(at, c)| from + at + c.len_utf8());
    starts(name)
        .flat_map(move |from| ends(from).map(move |to| from..to))
        .filter(|at| at.len() < name.len() && bounds(&name[at.end..]))
        .map(|at| &name[at])
        .filter(|key| keys.contains(*key))
}

/// A hit of [`within`] with the blanks around the key as part of it: `\cite{k }` asks for `b@k `, which `k` does not
/// declare. latex.ltx's `\@citex` drops the blank before a key alone, `\ref` none.
fn with_blanks((key, prefix, suffix): (String, String, String)) -> (String, String, String) {
    let (before, after) = (prefix.trim_end(), suffix.trim_start());
    // a robust command's inner name is the command and a blank, and words side by side are no key
    if before.is_empty() || before.ends_with(char::is_alphanumeric) || after.starts_with(char::is_alphanumeric) {
        return (key, prefix, suffix);
    }
    let blanks = (&prefix[before.len()..], &suffix[..suffix.len() - after.len()]);
    (format!("{}{key}{}", blanks.0, blanks.1), before.to_string(), after.to_string())
}

/// A name a body call read, used, tested, or taken by `\let`: matched
/// against what written lines define once the run has ended.
pub fn read_name(m: &mut Machine, name: &str) {
    let name = m.intern(name);
    read_sym(m, name);
}

/// [`read_name`] of an interned name: a replayed call reads again what its run read.
pub fn read_sym(m: &mut Machine, name: crate::engine::tex::Sym) {
    if m.line_defined.is_some() || m.package().is_some() || m.reading_format() {
        return;
    }
    let Some((call, span)) = m.file_call else { return };
    let recent = m.name_reads.list.iter().rev().take(8).any(|r| r.name == name && r.span == span);
    if !recent {
        let context = call_context(m, span);
        let site = m.own_site(span);
        let read = NameRead { name, call, span, site, context };
        m.name_reads.push(read);
    }
}

/// The kernel's warning for a reference to a label no `.aux` line defined
/// (latex.ltx `\@setref`, cleveref's and hyperref's own): `Reference `⟨key⟩' on page
/// ⟨n⟩ undefined`, `Hyper reference …`. On a first run it is the only trace a reference leaves.
pub fn warned(m: &mut Machine, text: &str, span: Span) {
    // latex.ltx's `\@latex@warning` and cleveref's `\PackageWarning`
    // prefix the text with who says it.
    let Some(at) = text.find("eference `").filter(|&at| text[..at].ends_with(['R', 'r'])) else { return };
    let rest = &text[at + "eference `".len()..];
    let Some((key, tail)) = rest.split_once('\'') else { return };
    if !tail.contains("undefined") {
        return;
    }
    let at = m.own_site(span);
    m.occurrence(OccKind::Ref, key.to_string(), None, at);
}

/// The environment the kernel is in: `\begin{x}` sets `\@currenvir` to `x`
/// inside the group it opens (latex.ltx).
pub fn current_environment(m: &mut Machine) -> Option<Rc<str>> {
    let sym = environment_name(m)?;
    let crate::engine::tex::Meaning::Macro(mac) = m.env.observed_meaning(sym) else { return None };
    // Same definition, same text: cached with it.
    if let Some((had, text)) = &m.currenvir.1
        && std::rc::Rc::ptr_eq(had, &mac)
    {
        return Some(text.clone());
    }
    let text: Rc<str> = m.text_of(&mac.replacement_text).into();
    m.currenvir.1 = Some((mac, text.clone()));
    Some(text)
}

fn environment_name(m: &mut Machine) -> Option<Sym> {
    if !m.currenvir.0.is_some_and(|s| m.name(s) == "@currenvir") {
        m.currenvir.0 = m.out.interner.lookup("@currenvir");
    }
    m.currenvir.0
}

/// `\begin{x}` sets `\@currenvir` to `x` in the group it opens (latex.ltx):
/// a new value there is an environment beginning, and so is the same one where the group
/// had none yet (`fresh`, [`environment_set`]): a list in a list. `\begin{document}`
/// starts the document.
pub fn environment_opened(m: &mut Machine, outer: Option<Rc<str>>, fresh: bool, span: Span) {
    let Some(name) = current_environment(m).filter(|n| !n.is_empty()) else { return };
    if outer.as_deref() == Some(&*name) && !fresh && &*name != "document" {
        return;
    }
    if m.reading_format() {
        return;
    }
    let at = m.file_call.map_or(span, |(_, at)| at);
    if &*name == "document" {
        if m.out.document_depth.is_some() {
            return;
        }
        // `\@execute@begin@hook` closes the group `\begin` opened, so the
        // body is read one level out.
        m.out.document_depth = Some(m.env.group_level().saturating_sub(1) as u16);
        m.out.preamble_cost = Some((m.out.files.len(), m.out.tex_steps()));
        m.out.preamble = Some(Box::new((m.env.snapshot(), (*m.catcodes).clone())));
        m.line_sandbox = None;
    } else {
        // `document` is not on the stack: `document_depth` marks it. Only user environments nest here.
        let sym = m.intern(&name);
        crate::push_shared(&mut m.env_stack, sym);
    }
    take_nullfont_end(m, &name);
    if let Some(node) = m.occurrence(OccKind::BeginEnvironment, name.to_string(), None, at) {
        let sym = m.intern(&name);
        m.reads_definition_of(node, sym);
    }
}

/// Whether the innermost group is a `\begingroup` that set `\@currenvir` itself, as `\begin`'s does. No read of the name:
/// a kept call that closes groups of its own holds in every environment.
pub fn environment_set(m: &mut Machine) -> bool {
    m.env.group_kind() == Some(crate::engine::env::GroupKind::SemiSimple)
        && environment_name(m).is_some_and(|s| m.env.level_of(s.0) as usize == m.env.depth())
}

/// Whether the `\end` of `name` was read under `\nullfont`, forgetting that it was.
fn take_nullfont_end(m: &mut Machine, name: &str) -> bool {
    let at = m.nullfont_ends.iter().position(|e| &**e == name);
    at.inspect(|&at| _ = std::rc::Rc::make_mut(&mut m.nullfont_ends).remove(at)).is_some()
}

/// The group of the environment `inner` closed ([`environment_set`]): it ended here.
pub fn environment_closed(m: &mut Machine, inner: Rc<str>, span: Span) {
    if inner.is_empty() {
        return;
    }
    // the kernel names `document` before any `\begin`
    if &*inner == "document" && current_environment(m).is_some_and(|now| Rc::ptr_eq(&now, &inner) || now == inner) {
        return;
    }
    let inner = inner.to_string();
    if inner != "document" {
        let sym = m.intern(&inner);
        if let Some(pos) = m.env_stack.iter().rposition(|s| *s == sym) {
            std::rc::Rc::make_mut(&mut m.env_stack).remove(pos);
        }
    }
    // amsmath reads a display's body as one argument (`\collect@@body#1\end#2`):
    // the `\end` was matched as a delimiter, so the call is still the `\begin`.
    let call = m.file_call.map(|(_, at)| at);
    let begun = m
        .out
        .facts
        .occurrences
        .iter()
        .rev()
        .find(|o| o.kind == OccKind::BeginEnvironment && o.key == inner)
        .map(|o| o.span);
    let at = match (call, m.carried.absorbed) {
        (Some(call), Some(end))
            if begun == Some(call) && end.file == call.file && (end.line, end.col) > (call.line, call.col) =>
        {
            end
        }
        _ => call.unwrap_or(span),
    };
    // Where no font is set the body's bare text shows nothing: what the environment shows, it draws.
    let draws = take_nullfont_end(m, &inner);
    if let Some(node) = m.occurrence(OccKind::EndEnvironment, inner.clone(), None, at) {
        let recorded = &m.out.facts.occurrences;
        if draws && let Some(at) = (0..recorded.len()).rev().find(|&at| recorded[at].node == node) {
            m.out.facts.occurrences[at].draws = true;
        }
        let end = m.intern(&format!("end{inner}"));
        m.reads_definition_of(node, end);
    }
}

/// What the command an `\expandafter` held back does with the name: only a
/// `\csname` that `\expandafter` expanded directly is its operand.
fn role(m: &mut Machine, span: Span, next: Option<Token>) -> CsnameRole {
    let primitive = |m: &Machine, token: Token| token.cs().and_then(|sym| m.env.meaning(sym).prim());
    let mut frames = m.held.iter().rev().copied();
    let Some((held, target)) = frames.next() else { return CsnameRole::Use };
    if target.map(|t| t.span) != Some(span) {
        return CsnameRole::Use;
    }
    match primitive(m, held) {
        Some(Primitive::Def { global, expand }) => CsnameRole::Define { global, expand },
        Some(Primitive::Let { future: false, .. }) => CsnameRole::Let,
        // The operand the name is compared with follows `\endcsname`.
        Some(Primitive::If(Cond::IfX)) => {
            let next = next.or_else(|| m.peek());
            match next.and_then(|t| primitive(m, t)) {
                Some(Primitive::Relax) => CsnameRole::Test,
                _ => CsnameRole::Use,
            }
        }
        _ => match frames.next() {
            Some((outer, Some(chained)))
                if primitive(m, chained) == Some(Primitive::ExpandAfter)
                    && matches!(primitive(m, outer), Some(Primitive::Let { future: false, .. })) =>
            {
                CsnameRole::LetTo
            }
            _ => CsnameRole::Use,
        },
    }
}

/// A `\write` to a file (stream 18 is the shell, and a stream never opened
/// writes to the terminal, tex.web § 1370): `tokens` as expanded when
/// `immediate`, otherwise as shipout expands them.
pub fn write(m: &mut Machine, tokens: &[Token], stream: i64) {
    if m.line_defined.is_some() || stream == 18 {
        return;
    }
    let Some((_, span)) = m.file_call else { return };
    // An unopened stream writes to the log (tex.web § 1370). Without `\begin{document}`
    // no `\@auxout` opens, so a fragment's writes there stand for `.aux` lines, as a
    // probe's do (it starts where the run ended, its files closed). A package writing
    // to a closed stream (`\typeout` to `\@unused`) only logs.
    let file = m.stream_file(stream).cloned();
    match &file {
        Some(file) => {
            m.out.facts.written_files.insert(file.clone());
        }
        None if (0..16).contains(&stream)
            && (m.out.document_depth.is_none() || m.probe.is_some())
            && m.package().is_none() => {}
        None => return,
    }
    // `\newlinechar` ends a line of the file (tex.web § 58): a command starting the next is read back as its own
    // (biblatex writes `\bibstyle` and `\bibdata` with one `\write`).
    let file = file.map(|file| Machine::output_name(&file));
    let newline = m.newline_char();
    let (mut from, mut depth) = (0, 0i32);
    for (i, t) in tokens.iter().enumerate() {
        depth += i32::from(t.is_cat(Catcode::Begin)) - i32::from(t.is_cat(Catcode::End));
        let ends = matches!(t.tok, Tok::Chr(c, _) if Some(c) == newline);
        if ends && depth == 0 && head(m, &tokens[i + 1..]).is_some() {
            line(m, &tokens[from..i], file.clone(), span);
            from = i + 1;
        }
    }
    line(m, &tokens[from..], file, span);
}

/// A deferred `\write` expands at shipout, where `\protect` acts as `\noexpand`
/// (latex.ltx, `\@outputpage`). Its page is the current one only under
/// `analysis.assume_forced_page_breaks` (pages break only where forced); else `\count0` is unknown.
pub(crate) fn shipped(m: &mut Machine, tokens: &[Token]) -> Vec<Token> {
    m.env.push_group(crate::engine::env::GroupKind::SemiSimple, Span::default());
    if !m.assumes("assume_forced_page_breaks", |a| a.assume_forced_page_breaks) {
        let page = m.register_sym(crate::engine::tex::RegKind::Count, 0);
        m.env.set_value(page, crate::engine::value::Value::Unknown, false);
    }
    let protect = m.out.interner.lookup("protect");
    let noexpand = m.out.interner.lookup("noexpand").and_then(|s| m.env.get(s).cloned());
    if let (Some(protect), Some(noexpand)) = (protect, noexpand) {
        m.env.set(protect, noexpand, false);
    }
    let at = tokens.first().map_or_else(Span::default, |t| t.span);
    let out = m.expand_write(tokens, at).unwrap_or_default();
    m.env.pop_group(&mut m.catcodes);
    out
}

/// [`shipped`] for a `\write` made now: the shipout closes the groups its command
/// opened since the last source token (`\protected@write` lets `\thepage` be `\relax` only in its own group).
/// A fatal stop met here is the shipout's, which meets it again if the page is shipped: the run goes on till then, and
/// neither the text nor its errors stand.
pub(crate) fn shipped_later(m: &mut Machine, tokens: &[Token]) -> Vec<Token> {
    let (running, errors, approximated) = (!m.halted, m.tex_errors, m.approximated);
    let facts = &m.out.facts;
    let said = (facts.occurrences.len(), facts.raised.len());
    let shown = shown_later(m, tokens);
    if running && m.halted && !m.out.exhausted && m.probe.is_none() {
        (m.halted, m.tex_errors, m.approximated) = (false, errors, approximated);
        let facts = &mut m.out.facts;
        facts.occurrences.truncate(said.0);
        facts.raised.truncate(said.1);
        return Vec::new();
    }
    shown
}

fn shown_later(m: &mut Machine, tokens: &[Token]) -> Vec<Token> {
    if m.env.depth() <= m.source_depth() {
        return shipped(m, tokens);
    }
    let (fork, catcodes) = (m.env.fork(), m.catcodes.clone());
    m.main_direction();
    while m.env.depth() > m.source_depth() && m.env.pop_group(&mut m.catcodes).is_some() {}
    let out = shipped(m, tokens);
    m.env.rewind(&fork);
    m.env.unfork(fork);
    m.catcodes = catcodes;
    out
}

/// A written line, run where its file is read back: the kernel state at
/// `\begin{document}`. A line an argument carries (`\@writefile{toc}{\contentsline…}`) is written onward.
fn line(m: &mut Machine, tokens: &[Token], file: Option<String>, span: Span) {
    let context = call_context(m, span);
    let Some((head, mut at)) = head(m, tokens) else {
        // Text, not a command: the element contents of an XML file.
        let text = m.text_of(tokens);
        let (elements, args) = text
            .split('<')
            .skip(1)
            .filter_map(|t| t.split_once('>'))
            .map(|(tag, content)| {
                (tag.split_whitespace().next().unwrap_or_default().to_string(), content.trim().to_string())
            })
            .unzip();
        m.written_lines.push(WrittenLine {
            file,
            head: String::new(),
            elements,
            args,
            keys: Vec::new(),
            carried: Vec::new(),
            defined: Defined::Waits(String::new()),
            span,
            context,
            copies: false,
        });
        return;
    };
    let mut args = Vec::new();
    let mut keys: Vec<(String, Span)> = Vec::new();
    let mut carried: Vec<(String, Option<Span>)> = Vec::new();
    let extent = m.call_extent(span);
    let here = extent.as_ref().map(|(here, _)| *here);
    let own = extent.as_ref().map(|(_, text)| own_text(span, text));
    let mut list = String::new();
    // A build file read back (`.aux` passing `\contentsline` on to the `.toc`)
    // holds the run's own text, not keys the document gave.
    // A probe's arguments stand in for the document's ([`crate::analysis::probe`]).
    let document = m.own_file(span.file) || m.probe.as_ref().is_some_and(|w| w.file == span.file);
    while let Some((group, end)) = group_span(tokens, at) {
        onward(m, &group, span, &list, &head);
        let text = characters(&group).trim().to_string();
        list.clone_from(&text);
        // A line written onward carries its own keys.
        if document && self::head(m, &group).is_none() {
            keys.extend(given(m, &group, span, here));
        } else if document {
            carried.extend(extent.iter().flat_map(|(_, source)| carrying(&text, span, source)));
        }
        args.push(text);
        at = end;
    }
    // A key the writing call itself carries stands at that call: the call is
    // the command to point at, and the key text is only its argument.
    for (_, at) in &mut keys {
        let inside = |own: Span| {
            at.file == span.file
                && (at.line, at.col) >= (span.line, span.col)
                && (at.line, at.col) < (own.line, own.col)
        };
        if own.is_some_and(inside) {
            *at = span;
        }
    }
    let text = crate::engine::tex::text_with_groups(tokens, &m.out.interner);
    let squash = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let copies = extent.as_ref().is_some_and(|(_, source)| {
        let (line, source) = (squash(&text), squash(source));
        source.starts_with(&line) || line.starts_with(&source)
    });
    if head == "newlabel"
        && let Some(key) = args.first()
        && m.out.facts.label_counters.len() < m.cfg.limits.facts
    {
        let current = m.out.interner.lookup("@currentcounter").and_then(|s| m.env.slot(s)?.meaning.as_macro().cloned());
        let counter = current.map(|mac| m.text_of(&mac.replacement_text)).unwrap_or_default();
        let restyled = !counter.is_empty() && printer_restyled(m, &format!("the{counter}"), 4);
        // The code that set the text named its counter beside it (`\refstepcounter`, `\equation`). A text set
        // elsewhere (`\def\@currentlabel{H1}`) is no number of `\@currentcounter`.
        let set_in = |name: &str| {
            let slot = m.out.interner.lookup(name).and_then(|s| m.env.slot(s))?;
            let files = slot.defs.iter().map(|d| m.out.graph.vertex(d.site).map(|v| v.span.file));
            files.reduce(|a, b| if a == b { a } else { None }).flatten()
        };
        let made = set_in("@currentlabel").is_some_and(|file| set_in("@currentcounter") == Some(file));
        let counter = if made { counter } else { String::new() };
        if !counter.is_empty() || restyled {
            m.out.facts.label_counters.push((key.clone(), counter, restyled));
        }
    }
    // Before `\begin{document}` the state a line is read in still changes: now is its only time.
    let asked = !keys.is_empty() || m.out.preamble.is_none();
    let defined = Defined::Waits(text);
    m.written_lines.push(WrittenLine {
        file,
        head,
        elements: Vec::new(),
        args,
        keys,
        carried,
        defined,
        span,
        context,
        copies,
    });
    if asked {
        run_waiting(m, None);
    }
}

/// Runs the lines that wait, in the order written: each finds what those before it defined. Those are the last, but
/// where the lines of two runs were put together. `until`: all up to that one.
fn run_waiting(m: &mut Machine, until: Option<usize>) {
    let waits = |l: &WrittenLine| matches!(l.defined, Defined::Waits(_));
    let last = m.written_lines.iter().rposition(|l| !waits(l)).filter(|_| until.is_none());
    for i in last.map_or(0, |i| i + 1)..until.map_or(m.written_lines.len(), |i| i + 1) {
        let line = &m.written_lines[i];
        let Defined::Waits(text) = &line.defined else { continue };
        let (head, text, at) = (line.head.clone(), text.clone(), line.span);
        m.written_lines[i].defined = sandbox_run(m, &head, text, at);
    }
}

/// TeX reads back `file`, which the run wrote: its held lines are run in the state it is read in, in the order
/// written, whether their first command is defined by now or not. A reading that only some paths make says nothing
/// where it finds nothing: another may come.
pub(crate) fn read_back(m: &mut Machine, file: &str) {
    let held = |l: &WrittenLine| matches!(l.defined, Defined::Held(_)) && l.file.as_deref() == Some(file);
    if m.line_defined.is_some() || !m.written_lines.iter().any(held) {
        return;
    }
    // A reading stands behind the lines: none before it may wait.
    run_waiting(m, None);
    let Some(mut sandbox) = sandbox_as_is(m) else { return };
    let lines: Vec<WrittenLine> = m.written_lines.iter().filter(|l| held(l)).cloned().collect();
    for mut line in lines {
        let Defined::Held(text) = &line.defined else { continue };
        let names = run_in(m, &mut sandbox, text, line.span);
        if !names.is_empty() || !m.env.forking() {
            line.defined = Defined::Read(names);
            m.written_lines.push(line);
        }
    }
}

/// The run ends: a held line defines what the readings of its file found. One never read back is run now if the run
/// ever defined its first command. The rest are for another program, as makeindex's `\indexentry`.
fn settle(m: &mut Machine) {
    let lines = std::mem::take(&mut m.written_lines).into_iter();
    let (readings, mut lines): (Vec<_>, Vec<_>) = lines.partition(|l| matches!(l.defined, Defined::Read(_)));
    let mut unread: Vec<usize> = Vec::new();
    for (i, line) in lines.iter_mut().enumerate().filter(|(_, l)| matches!(l.defined, Defined::Held(_))) {
        let mut found = readings.iter().filter(|r| r.is_of_call(line)).peekable();
        match found.peek() {
            Some(_) => line.defined = Defined::Names(found.flat_map(|r| r.defined.iter().cloned()).collect()),
            None => unread.push(i),
        }
    }
    let heads: crate::fixed::HashSet<&str> = unread.iter().map(|&i| lines[i].head.as_str()).collect();
    let defs = m.out.facts.defs.iter().map(|d| m.name(d.name)).filter(|_| !heads.is_empty());
    let mut known: crate::fixed::HashSet<String> = defs.filter(|n| heads.contains(n)).map(str::to_string).collect();
    if !known.is_empty()
        && let Some(mut sandbox) = sandbox_as_is(m)
    {
        for i in unread {
            let line = &mut lines[i];
            let Defined::Held(text) = &line.defined else { continue };
            if known.contains(&line.head) {
                let names = run_in(m, &mut sandbox, text, line.span);
                known.extend(names.iter().cloned());
                line.defined = Defined::Names(names);
            }
        }
    }
    m.written_lines = lines;
}

/// Where the writing call's own text ends: at the next control sequence
/// after its name, which is a command of its own and reads what follows.
fn own_text(call: Span, text: &str) -> Span {
    let (mut line, mut col) = (call.line, call.col);
    for (i, c) in text.char_indices() {
        if c == '\\' && i > 0 {
            break;
        }
        match c {
            '\n' => (line, col) = (line + 1, 1),
            _ => col += 1,
        }
    }
    Span::new(call.file, line, col)
}

/// The keys the document gave a written argument: what the write leaves
/// after full expansion, split at commas (`\citation{a,b}`, cite.sty). A
/// run with a character from the author's files, in the calling one no later
/// than it has been read, is kept whole, so a counter or macro lands in the key
/// it names (`\label{sec:\thechapter}`). A run only a package wrote is no key.
fn given(m: &mut Machine, group: &[Token], call: Span, here: Option<Span>) -> Vec<(String, Span)> {
    let Some(here) = here else { return Vec::new() };
    let mut keys = Vec::new();
    let mut run: Vec<(char, Span)> = Vec::new();
    let mut ours = false;
    let mut flush = |run: &mut Vec<(char, Span)>, ours: &mut bool| {
        for part in run.split(|(c, _)| *c == ',').filter(|_| *ours) {
            let key = part.iter().map(|(c, _)| *c).collect::<String>().trim().to_string();
            let at = part.iter().find(|(c, _)| !c.is_whitespace()).map(|(_, s)| *s);
            match at {
                Some(at) if !key.is_empty() => keys.push((key, at)),
                _ => {}
            }
        }
        run.clear();
        *ours = false;
    };
    for token in group {
        match token.tok {
            Tok::Chr(c, cat) if !matches!(cat, Catcode::Begin | Catcode::End) => {
                run.push((c, token.span));
                ours |= match token.span.file == call.file {
                    true => (token.span.line, token.span.col) <= (here.line, here.col),
                    false => token.span.line > 0 && m.own_file(token.span.file),
                };
            }
            _ => flush(&mut run, &mut ours),
        }
    }
    flush(&mut run, &mut ours);
    keys
}

/// The braced texts of commands in the written `line`, split at commas, each where `source`, the
/// writing call's own text from `call` on, has that command.
fn carrying(line: &str, call: Span, source: &str) -> Vec<(String, Option<Span>)> {
    let place = |text: &str| {
        let before = &source[..source[..source.find(&format!("{{{text}}}"))?].rfind('\\')?];
        Some(match before.rsplit_once('\n') {
            Some((lines, last)) => {
                let down = 1 + lines.matches('\n').count() as u32;
                Span::new(call.file, call.line + down, 1 + last.chars().count() as u32)
            }
            None => Span::new(call.file, call.line, call.col + before.chars().count() as u32),
        })
    };
    let braced = line.split('{').skip(1).filter_map(|rest| rest.split_once('}')).map(|(text, _)| text);
    braced
        .flat_map(|text| crate::engine::tex::comma_split(text).into_iter().map(move |key| (key, text)))
        .map(|(key, text)| (key, place(text)))
        .collect()
}

/// A line written onward to a list file, `\contentsline{⟨level⟩}{⟨title⟩}…`
/// (ltsect, `\addcontentsline`): one for the table of contents (`list` is
/// `toc`), or of a level with a running head of its own (`\sectionmark`),
/// is a sectioning unit. The other lines a list file gets (`by` is the kernel's `\@writefile`) are
/// [`OccKind::Contents`]: captions, and what the document writes there itself.
fn onward(m: &mut Machine, tokens: &[Token], span: Span, list: &str, by: &str) {
    let Some((name, at)) = head(m, tokens) else { return };
    // a probe asks what an argument is, and a title or caption is only text
    let listed = by == "@writefile" && !list.is_empty() && m.probe.is_none() && m.own_file(span.file);
    // `\chapter` writes spacing into the lists too: the document's own line starts with a command it wrote itself
    let first = tokens.iter().find(|t| !t.is_cat(Catcode::Space)).map(|t| t.span.file);
    if listed && name != "contentsline" && first.is_some_and(|f| m.own_file(f)) {
        let text = crate::engine::tex::text_with_groups(tokens, &m.out.interner);
        m.occurrence(OccKind::Contents, text.trim().to_string(), Some(format!(".{list}")), span);
        return;
    }
    let Some((level, end)) = group_span(tokens, at) else { return };
    let Some((mut title, mut end)) = group_span(tokens, end) else { return };
    // `\beamer@subsectionintoc{1}{2}{⟨title⟩}…` puts more numbers before the title
    while name != "contentsline"
        && title.iter().all(|t| matches!(t.tok, Tok::Chr(c, _) if c.is_ascii_digit()))
        && let Some(more) = group_span(tokens, end)
    {
        (title, end) = more;
    }
    let level = characters(&level).trim().to_string();
    // an empty level would ask for the primitive `\mark`: an index or glossary line is no heading
    let heads =
        !level.is_empty() && m.out.interner.lookup(&format!("{level}mark")).is_some_and(|s| m.env.is_defined(s));
    let kind = match heads || list == "toc" {
        true => OccKind::Section,
        false if listed => OccKind::Contents,
        false => return,
    };
    // The title follows the number, set as a command's argument
    // (`\numberline{1}`) or as text before a command (`I\hspace{1em}`, a
    // part's). A leading command's argument with text after it is part of
    // that prefix; `\protect` is gone once shipped.
    let command = |t: &Token| t.cs().is_some() && escaped(m, t).is_none();
    let first_cs = title.iter().position(command);
    let mut start = match first_cs {
        Some(k)
            if k > 0 && title[..k].iter().all(|t| matches!(t.tok, Tok::Chr(_, Catcode::Letter | Catcode::Other))) =>
        {
            k
        }
        _ => 0,
    };
    while title.get(start).is_some_and(command) {
        let rest = |end: usize| title[end..].iter().any(|t| !t.is_cat(Catcode::Space));
        let prefix = group_span(&title, start + 1)
            .filter(|(g, end)| characters(g).chars().all(|c| c.is_ascii_digit() || c == '.') || rest(*end));
        start = prefix.map_or(start + 1, |(_, end)| end);
    }
    // `\&` and its like are the characters they set
    let spelled: Vec<Token> = (title[start.min(title.len())..].iter())
        .map(|t| {
            // an active character stands for itself (the bytes of `ü`), a tie for a space
            let active = match t.tok {
                Tok::Chr('~', Catcode::Active) => Some(' '),
                Tok::Chr(c, Catcode::Active) => Some(c),
                _ => None,
            };
            let c = escaped(m, t).or(active);
            c.map_or(*t, |c| Token { tok: Tok::Chr(c, Catcode::Other), ..*t })
        })
        .collect();
    let key = characters(&spelled).trim().to_string();
    if !key.is_empty() {
        m.occurrence(kind, key, Some(level), span);
    }
}

/// The command a line starts with, as a token or as the characters
/// `\string` made of it, and where its arguments start.
fn head(m: &Machine, tokens: &[Token]) -> Option<(String, usize)> {
    let at = tokens.iter().position(|t| !t.is_cat(Catcode::Space))?;
    match tokens[at].cs() {
        Some(sym) => Some((m.name(sym).to_string(), at + 1)),
        None => stringified(tokens, at),
    }
}

/// What the written line `text` defines, run in a copy of the kernel's state at `\begin{document}` kept for the
/// whole run. Before it the state still changes (latex.ltx defines `\newlabel` late), so each line gets a copy of its
/// own. Held where nothing defines its `head` there.
fn sandbox_run(m: &mut Machine, head: &str, text: String, at: Span) -> Defined {
    // text of an XML file defines nothing
    if text.is_empty() {
        return Defined::Names(Vec::new());
    }
    let kept = m.line_sandbox.take().filter(|_| m.out.preamble.is_some());
    // A fragment has no `\begin{document}`: its state as it stands.
    let mut sandbox = kept.unwrap_or_else(|| match m.out.preamble {
        Some(_) => line_sandbox(m),
        None => sandbox_as_is(m),
    });
    let defined = match &mut sandbox {
        Some(sandbox) => {
            let head = sandbox.out.interner.lookup(head);
            match head.is_none_or(|head| sandbox.env.defined(head) == Some(false)) {
                true => Defined::Held(text),
                false => Defined::Names(run_in(m, sandbox, &text, at)),
            }
        }
        None => Defined::Names(Vec::new()),
    };
    m.line_sandbox = Some(sandbox);
    defined
}

/// The names the written line `text` defines, run in `sandbox`.
fn run_in(m: &mut Machine, sandbox: &mut Machine, text: &str, at: Span) -> Vec<String> {
    let names = sandbox.run_line(text);
    if m.out.timings.is_enabled() {
        m.out.timings.written_line((at.file, at.line), sandbox.out.steps, text);
    }
    names
}

/// A machine to run written lines in, from the state at `\begin{document}`.
fn line_sandbox<'a>(m: &Machine<'a>) -> Option<Box<Machine<'a>>> {
    let mut sandbox = Machine::sandbox(m.base_cfg, &m.out, crate::analysis::probe::State::Preamble)?;
    // Only the names a line defines are asked for.
    sandbox.record_nothing(true);
    Some(Box::new(sandbox))
}

/// [`line_sandbox`], from the state as it stands.
fn sandbox_as_is<'a>(m: &mut Machine<'a>) -> Option<Box<Machine<'a>>> {
    let now = Box::new((m.env.snapshot(), (*m.catcodes).clone()));
    let preamble = m.out.preamble.replace(now);
    let sandbox = line_sandbox(m);
    m.out.preamble = preamble;
    sandbox
}

/// A shape `prefix⟨key⟩suffix`, the command whose line declares names of
/// it and the one whose line names keys of it.
type Shape = (String, String, Option<String>, Option<String>);

fn shape(shapes: &mut Vec<Shape>, prefix: &str, suffix: &str) -> usize {
    match shapes.iter().position(|s| s.0 == prefix && s.1 == suffix) {
        Some(i) => i,
        None => {
            shapes.push((prefix.to_string(), suffix.to_string(), None, None));
            shapes.len() - 1
        }
    }
}

/// Whether a macro body holds `text` as a word of its own, as `\\csname b@#1\\endcsname` holds `b@`.
fn spells(body: &[Token], text: &str) -> bool {
    let char_of = |t: &Token| match t.tok {
        Tok::Chr(c, _) => Some(c),
        _ => None,
    };
    body.split(|t| char_of(t).is_none_or(|c| "{}".contains(c)))
        .any(|word| word.iter().filter_map(char_of).eq(text.chars()))
}

/// Whether some macro builds names of the shape `prefix⟨key⟩suffix`: it spells what stands around the key. A name put
/// together of other parts (`\\OT1/cmr/m/n`, a font's family, series and shape) only holds a word like the key.
fn built_by_macros(m: &Machine, prefix: &str, suffix: &str) -> bool {
    m.env.macros().any(|(_, body)| [prefix, suffix].iter().all(|part| part.is_empty() || spells(body, part)))
}

/// Whether some macro cites keys of the shape `prefix⟨key⟩`: one that writes a line and spells the prefix, as `\\@citex`
/// writes `\\citation{k}` and reads `\\b@k`. It tells a `\\bibitem` from a `\\label` where the document cites nothing.
fn cited_by_macros(m: &Machine, prefix: &str) -> bool {
    // `\\write` may be a macro around TeX's own (latex2e-first-aid-for-external-files.ltx)
    let prim = |s: Sym| m.env.peek(s.0).and_then(|b| b.meaning.prim()) == Some(Primitive::Write);
    let around = |s: Sym| {
        let mac = m.env.peek(s.0).and_then(|b| b.meaning.as_macro());
        mac.is_some_and(|mac| mac.replacement_text.iter().any(|t| t.cs().is_some_and(prim)))
    };
    let write = |t: &Token| t.cs().is_some_and(|s| prim(s) || around(s));
    m.env.macros().any(|(_, body)| spells(body, prefix) && body.iter().any(write))
}

/// Gives a key read back from a file the run wrote to the call that wrote it there: a margin
/// note's `\label` or `\cite` goes to the `.slnc` and is run as its page ships, far from the note.
/// The key is the argument in a name the line defines, or its call reads. One of a citation
/// stands in the note's own text: a number a package wrote is none.
fn trace_back(m: &Machine, lines: &mut [WrittenLine], reads: &crate::fixed::Chunked<NameRead>) {
    let mut carried: crate::fixed::HashMap<String, (Option<Span>, Span, OccContext)> = crate::fixed::HashMap::default();
    for line in lines.iter() {
        for (key, at) in &line.carried {
            carried.entry(key.clone()).or_insert_with(|| (*at, line.span, line.context.clone()));
        }
    }
    if carried.is_empty() {
        return;
    }
    let traced = |l: &WrittenLine| l.args.iter().any(|a| carried.contains_key(a));
    let mut args_at: crate::fixed::HashMap<Span, crate::fixed::HashSet<String>> = crate::fixed::HashMap::default();
    for line in lines.iter().filter(|l| l.defined.is_empty() && traced(l)) {
        args_at.entry(line.span).or_default().extend(line.args.iter().cloned());
    }
    // Where each argument was read last, in a name of its call. One call may read many names and write many lines.
    let mut read_last: crate::fixed::HashMap<(Span, &str), usize> = crate::fixed::HashMap::default();
    let mut met: crate::fixed::HashSet<(Span, Sym)> = crate::fixed::HashSet::default();
    for (i, read) in reads.iter().enumerate().rev() {
        let Some(args) = args_at.get(&read.span).filter(|_| met.insert((read.span, read.name))) else { continue };
        for arg in keys_in(m.name(read.name), args) {
            read_last.entry((read.span, arg)).or_insert(i);
        }
    }
    for line in lines.iter_mut().filter(|l| traced(l)) {
        let last = |arg: &str| match line.defined.is_empty() {
            true => read_last.get(&(line.span, arg)).copied(),
            false => line.defined.iter().rposition(|name| within(name, [arg]).is_some()),
        };
        let found = line.args.iter().rev().filter_map(|arg| Some((arg.len(), last(arg)?, arg)));
        let Some(key) = found.max_by_key(|&(len, at, _)| (len, at)).map(|f| f.2.clone()) else { continue };
        if line.keys.iter().any(|(known, _)| *known == key) {
            continue;
        }
        let Some((at, call, context)) = carried.get(&key).cloned() else { continue };
        let Some(span) = at.or((!line.defined.is_empty()).then_some(call)) else { continue };
        line.keys.push((key, span));
        line.context = context;
        // a citation is told by the names read at its own call
        if !line.defined.is_empty() {
            line.span = span;
        }
    }
}

/// A name a call built from a key: what stands around the key, the key, the call, and where.
type ShapedName = ((String, String), String, Sym, Span, OccContext);
/// The family a key was declared in, the first place, and whether while the call ran.
type Declared = (usize, (Span, bool));

/// What tells apart the things one word names: the shapes of names that calls make or read of one
/// key together (`c@step`, `cl@step`, `p@step`) are of one family, a label's `r@step` of another.
/// Only a key declared while running may stand for two things, a counter and a label; for any other
/// the family is 0.
fn families(
    m: &Machine,
    names: &[ShapedName],
    declared: &[(usize, String, usize)],
    named: &[(usize, String, usize)],
    shapes: &[Shape],
    lines: &[WrittenLine],
    reads: &crate::fixed::Chunked<NameRead>,
) -> impl Fn(&str, &(String, String)) -> usize + use<> {
    let own: crate::fixed::HashSet<String> = names.iter().map(|n| n.1.clone()).collect();
    let mut known: crate::fixed::HashSet<(String, String)> = names.iter().map(|n| n.0.clone()).collect();
    known.extend(shapes.iter().map(|s| (s.0.clone(), s.1.clone())));
    let mut together: crate::fixed::HashMap<(Span, String), Vec<(String, String)>> = crate::fixed::HashMap::default();
    let mut touch = |span: Span, key: &str, shape: (String, String)| {
        together.entry((span, key.to_string())).or_default().push(shape);
    };
    for (shape, key, _, span, _) in names {
        touch(*span, key, shape.clone());
    }
    for (at, key, i) in declared.iter().chain(named).filter(|d| own.contains(&d.1)) {
        touch(lines[*i].span, key, (shapes[*at].0.clone(), shapes[*at].1.clone()));
    }
    // the reads of one call share its parts
    let mut last: Option<(&std::rc::Rc<[Part]>, Vec<&Part>)> = None;
    for read in reads {
        let parts = &read.context.parts;
        if !last.as_ref().is_some_and(|(of, _)| std::rc::Rc::ptr_eq(of, parts)) {
            last = Some((parts, parts.iter().filter(|part| own.contains(part.text.as_str())).collect()));
        }
        for &part in last.iter().flat_map(|(_, mine)| mine) {
            let hit = within(m.name(read.name), std::slice::from_ref(part)).map(|(_, p, s)| (p, s));
            if let Some(shape) = hit.filter(|shape| known.contains(shape)) {
                touch(read.span, &part.text, shape);
            }
        }
    }
    let mut of: crate::fixed::HashMap<(String, String), usize> = crate::fixed::HashMap::default();
    for group in together.into_values() {
        let new = of.len() + 1;
        let into = group.iter().filter_map(|shape| of.get(shape)).min().copied().unwrap_or(new);
        for shape in group {
            let old = *of.entry(shape).or_insert(into);
            if old != into {
                of.values_mut().filter(|v| **v == old).for_each(|v| *v = into);
            }
        }
    }
    move |key, shape| if own.contains(key) { of.get(shape).copied().unwrap_or(usize::MAX) } else { 0 }
}

/// The names a call at each place reads, and of them those that hold a key of a line it writes, each once and in the
/// order read. These are few.
#[allow(clippy::type_complexity)]
fn names_read(
    m: &Machine,
    lines: &[WrittenLine],
    reads: &crate::fixed::Chunked<NameRead>,
) -> (crate::fixed::HashSet<(Span, Sym)>, crate::fixed::HashMap<Span, Vec<Sym>>) {
    let mut keys_at: crate::fixed::HashMap<Span, crate::fixed::HashSet<String>> = crate::fixed::HashMap::default();
    for line in lines.iter().filter(|l| !l.keys.is_empty()) {
        keys_at.entry(line.span).or_default().extend(line.keys());
    }
    let (mut read_at, mut holding) = (crate::fixed::HashSet::default(), crate::fixed::HashMap::default());
    for read in reads {
        let keyed = |keys: &crate::fixed::HashSet<String>| keys_in(m.name(read.name), keys).next().is_some();
        if read_at.insert((read.span, read.name)) && keys_at.get(&read.span).is_some_and(keyed) {
            holding.entry(read.span).or_insert_with(Vec::new).push(read.name);
        }
    }
    (read_at, holding)
}

/// Relates what was written to what was read, once the run has ended. A
/// name a written line defined (`\newlabel{k}` defines `\r@k`) is a key the
/// writing call declares. A name of the same shape (`r@⟨key⟩`) a body call
/// reads is a use of that key, declared or not. A line that defines nothing
/// but whose argument its own call reads in such a name (`\cite{k}` writes
/// `\citation{k}` and reads `\b@k`) is a citation, and declarations of that
/// shape are bibliography entries. What is left names files: the databases.
pub fn relate(m: &mut Machine) {
    // The names of a line that holds a key another line carried are asked for ([`trace_back`]).
    let carried: crate::fixed::HashSet<&String> =
        m.written_lines.iter().flat_map(|l| &l.carried).map(|(key, _)| key).collect();
    let waits = |l: &WrittenLine| matches!(l.defined, Defined::Waits(_));
    let asked = |l: &WrittenLine| waits(l) && l.args.iter().any(|a| carried.contains(a));
    if let Some(last) = m.written_lines.iter().rposition(asked) {
        run_waiting(m, Some(last));
    }
    settle(m);
    let mut lines = std::mem::take(&mut m.written_lines);
    let reads = std::mem::take(&mut m.name_reads).list;
    trace_back(m, &mut lines, &reads);
    // A key the call's text gives (`fragile` of `\begin{frame}[fragile]`), stored as a macro taking its value:
    // not the keys the package's own code sets on the way (a theme's colour boxes).
    // The reads of one call share its parts.
    let mut last: Option<(&std::rc::Rc<[Part]>, crate::fixed::HashSet<&str>)> = None;
    let mut given = |name: &str, parts| {
        if !last.as_ref().is_some_and(|(of, _)| std::rc::Rc::ptr_eq(of, parts)) {
            let items = parts.iter().flat_map(|p| p.text.split(','));
            last = Some((parts, items.filter_map(|i| Some(i.split('=').next()?.trim())).collect()));
        }
        last.as_ref().is_some_and(|(_, items)| keys_in(name, items).next().is_some())
    };
    let taking = |m: &Machine, s| m.env.meaning(s).as_macro().is_some_and(|d| d.arity() > 0);
    let mut kept: Vec<_> = (reads.iter())
        .filter(|r| taking(m, r.name) && given(m.name(r.name), &r.context.parts))
        .map(|r| (r.call, r.span, r.name))
        .collect();
    kept.dedup();
    m.out.facts.reads = kept.into();
    let mut shapes: Vec<Shape> = Vec::new();
    let mut declared: Vec<(usize, String, usize)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let mut found: Vec<(String, String, String)> = Vec::new();
        let keys = line.keys();
        for name in line.defined.iter() {
            if let Some(hit) = within(name, &keys).map(with_blanks) {
                match found.iter_mut().find(|f| f.0 == hit.0) {
                    Some(f) if f.1.len() + f.2.len() <= hit.1.len() + hit.2.len() => {}
                    Some(f) => *f = hit,
                    None => found.push(hit),
                }
            }
        }
        for (key, prefix, suffix) in found {
            let at = shape(&mut shapes, &prefix, &suffix);
            declared.push((at, key, i));
        }
    }
    // Two lines of one call (`\label`, cleveref's `\newlabel{⟨key⟩@cref}`) each give a key:
    // the inner one is the document's, the rest a package's addition. Not so two places the
    // document spells (an `align` writes all its labels at its end).
    let spelled: Vec<Span> = declared.iter().map(|d| lines[d.2].at(&d.1).0).collect();
    let spans: Vec<Span> = declared.iter().map(|d| lines[d.2].span).collect();
    let mut at_span: crate::fixed::HashMap<Span, Vec<usize>> = crate::fixed::HashMap::default();
    for (k, span) in spans.iter().enumerate() {
        at_span.entry(*span).or_default().push(k);
    }
    let canon: Vec<String> = (0..declared.len())
        .map(|j| {
            at_span[&spans[j]]
                .iter()
                .copied()
                .filter(|&k| declared[j].1.len() > declared[k].1.len())
                .filter(|&k| spelled[j] == spelled[k] || spelled[j].file != spelled[k].file)
                .map(|k| &declared[k].1)
                .filter(|shorter| declared[j].1.contains(shorter.as_str()))
                .min_by_key(|shorter| shorter.len())
                .cloned()
                .unwrap_or_else(|| declared[j].1.clone())
        })
        .collect();
    // The package's addition joins the shape: `\r@⟨key⟩@cref` is of shape `r@…@cref`.
    for (d, key) in declared.iter_mut().zip(canon) {
        if let Some(off) = d.1.find(key.as_str()).filter(|_| key != d.1) {
            let (prefix, suffix) = (&shapes[d.0].0, &shapes[d.0].1);
            let (prefix, suffix) = (format!("{prefix}{}", &d.1[..off]), format!("{}{suffix}", &d.1[off + key.len()..]));
            d.0 = shape(&mut shapes, &prefix, &suffix);
        }
        d.1 = key;
    }
    for &(at, _, i) in &declared {
        shapes[at].2.get_or_insert_with(|| lines[i].head.clone());
    }
    let declaring: crate::fixed::HashSet<usize> = declared.iter().map(|d| d.2).collect();
    let (read_at, reads_at) = names_read(m, &lines, &reads);
    let mut loads_at: crate::fixed::HashMap<Span, Vec<&String>> = crate::fixed::HashMap::default();
    let graphics = m.out.facts.occurrences.iter().filter(|o| o.kind == OccKind::Graphics).map(|o| (o.span, &o.key));
    for (span, name) in m.out.facts.loads.iter().map(|l| (l.span, &l.name)).chain(graphics) {
        loads_at.entry(span).or_default().push(name);
    }
    let file = |l: &str, key: &str| l == key || l.rsplit_once('.').is_some_and(|(stem, _)| stem == key);
    let loads = |line: &WrittenLine, key: &str| loads_at.get(&line.span).into_iter().flatten().any(|l| file(l, key));
    let mut named: Vec<(usize, String, usize)> = Vec::new();
    let mut named_at: crate::fixed::HashSet<(String, usize)> = crate::fixed::HashSet::default();
    // `\bibdata` and `\bibstyle` name the bibliography tool's files, never entries
    let citing = |(i, l): &(usize, &WrittenLine)| {
        !declaring.contains(i) && !l.head.is_empty() && !l.copies && !TOOL_FILES.contains(&l.head.as_str())
    };
    // The heads of lines with a key a package named before the body.
    let mut package: crate::fixed::HashSet<&str> = crate::fixed::HashSet::default();
    let mut built: crate::fixed::HashMap<(String, String), bool> = crate::fixed::HashMap::default();
    for (i, line) in lines.iter().enumerate().filter(citing) {
        let keys = line.keys();
        // A key with a name the run knew before the body (`\l@ngerman`) is a package's, written for itself
        // (babel's language): the `.aux` or `.bbl` read in the body names an entry.
        let known = |name: Sym| m.out.preamble.as_ref().is_some_and(|start| start.0.is_defined(name));
        let mut named_before = |key: &String| {
            let reads = reads_at.get(&line.span).into_iter().flatten().filter(|name| known(**name));
            let mut hits = reads.filter_map(|name| within(m.name(*name), std::slice::from_ref(key)));
            hits.any(|(_, p, s)| *built.entry((p, s)).or_insert_with_key(|(p, s)| built_by_macros(m, p, s)))
        };
        // a name built from unknown text shows no shape of a key
        let reads = reads_at.get(&line.span).into_iter().flatten();
        for name in reads.filter(|name| !m.is_unknown_name(**name)) {
            let hit = within(m.name(*name), &keys).filter(|(_, p, s)| !p.is_empty() || !s.is_empty());
            if let Some((key, prefix, suffix)) = hit.map(with_blanks) {
                let at = shape(&mut shapes, &prefix, &suffix);
                shapes[at].3.get_or_insert_with(|| line.head.clone());
                // the file the call loads (`\include{k}` writes `\@setckpt{k}`), no citation
                let loaded = loads(line, &key);
                if named_before(&key) {
                    package.insert(&line.head);
                } else if !loaded && named_at.insert((key.clone(), i)) {
                    named.push((at, key, i));
                }
            }
        }
    }
    // A command with such a key whose lines define the names of a shape or only read one (`\babel@aux`, by whether
    // the language is loaded yet) writes a package's state: no entry and no citation.
    let state = |at: usize| {
        let (_, _, declares, cites) = &shapes[at];
        declares == cites && declares.as_ref().is_some_and(|head| package.contains(head.as_str()))
    };
    declared.retain(|d| !state(d.0));
    named.retain(|n| !state(n.0));
    // A shape the document declares and never uses: its macros tell what uses it. `\end{document}`, which reads the
    // `.aux` back, uses none, nor does the call that declares it (natbib's `\bibitem`). The name of a
    // file the call loads (`\include`) is no key.
    let heads: crate::fixed::HashSet<&str> = shapes.iter().filter_map(|s| s.2.as_deref()).collect();
    let declarers: crate::fixed::HashSet<Span> = declaring.iter().map(|&i| lines[i].span).collect();
    let open: Vec<usize> = (0..shapes.len())
        .filter(|&at| shapes[at].2.is_some() && shapes[at].3.is_none() && !shapes[at].0.is_empty())
        .collect();
    // Few names are asked for: the reads of any other are not looked at.
    let whole = |d: &(usize, String, usize)| format!("{}{}{}", shapes[d.0].0, d.1, shapes[d.0].1);
    let asked: crate::fixed::HashSet<String> = declared.iter().filter(|d| open.contains(&d.0)).map(whole).collect();
    let used: crate::fixed::HashSet<&str> = reads
        .iter()
        .filter(|r| asked.contains(m.name(r.name)))
        .filter(|r| !heads.contains(m.name(r.call)) && !declarers.contains(&r.span))
        .filter(|r| given(m.name(r.name), &r.context.parts))
        .map(|r| m.name(r.name))
        .collect();
    let cited: Vec<usize> = (open.into_iter())
        .filter(|&at| {
            !declared.iter().any(|d| d.0 == at && used.contains(whole(d).as_str()))
                && !declared.iter().any(|d| d.0 == at && loads(&lines[d.2], &d.1))
                && cited_by_macros(m, &shapes[at].0)
        })
        .collect();
    for at in cited {
        shapes[at].3 = Some(String::new());
    }
    let declaring: crate::fixed::HashSet<usize> = declared.iter().map(|d| d.2).collect();
    // Keys document calls declared while they ran: not a name the call
    // read as its own (`\begin{document}` reads `\document`), nor a file
    // it loaded (`\usepackage{x}` defines `\ver@x.sty`) or included, its
    // extension left out (`\includegraphics{x}` caching `x.pdf`).
    let names: Vec<_> = std::mem::take(&mut m.key_names)
        .into_iter()
        .filter(|n| !m.out.interner.lookup(&n.1).is_some_and(|name| read_at.contains(&(n.3, name))))
        .filter(|n| !loads_at.get(&n.3).into_iter().flatten().any(|l| file(l, &n.1)))
        .map(|(name, key, call, span, context)| {
            let at = name.find(key.as_str()).unwrap_or(0);
            let shape = (name[..at].to_string(), name[at + key.len()..].to_string());
            (shape, key, call, span, context)
        })
        .collect();
    let family = families(m, &names, &declared, &named, &shapes, &lines, &reads);
    let written_shape = |at: usize| (shapes[at].0.clone(), shapes[at].1.clone());
    // The first call to declare a key, written or while running, declares
    // it. A later one in another shape (`\ac{k}` marking `k` used) uses it,
    // and one in the same shape declares it again.
    let order = |s: &Span| (s.file != m.out.main_file, s.file, s.line, s.col);
    let mut declares: crate::fixed::HashMap<String, Vec<Declared>> = crate::fixed::HashMap::default();
    let written = declared.iter().map(|(at, k, i)| (k, family(k, &written_shape(*at)), lines[*i].span, false));
    for (key, of, span, running) in written.chain(names.iter().map(|n| (&n.1, family(&n.1, &n.0), n.3, true))) {
        let all = declares.entry(key.clone()).or_default();
        let k = all.iter().position(|d| d.0 == of).unwrap_or_else(|| {
            all.push((of, (span, running)));
            all.len() - 1
        });
        let at = &mut all[k].1;
        if order(&span) < order(&at.0) {
            *at = (span, running);
        } else if span == at.0 {
            at.1 &= running;
        }
    }
    let first = |key: &str, shape: &(String, String)| {
        let all = declares.get(key)?;
        all.iter().find(|d| d.0 == family(key, shape)).map(|d| d.1)
    };
    let mut first_shapes: crate::fixed::HashSet<(String, (String, String))> = crate::fixed::HashSet::default();
    for (at, key, i) in &declared {
        if first(key, &written_shape(*at)).is_some_and(|f| f.0 == lines[*i].span) {
            first_shapes.insert((key.clone(), written_shape(*at)));
        }
    }
    for n in &names {
        if first(&n.1, &n.0).is_some_and(|f| f.0 == n.3) {
            first_shapes.insert((n.1.clone(), n.0.clone()));
        }
    }
    let running = |key: &str, shape: &(String, String)| first(key, shape).is_some_and(|f| f.1);
    // A key a call declared while running is an entry where a line names
    // it for another program (`\glossaryentry`), not a citation.
    named.retain(|n| !running(&n.1, &written_shape(n.0)));
    let use_kind =
        |key: &str, shape: &(String, String)| if running(key, shape) { OccKind::KeyUse } else { OccKind::Ref };
    // A reference the kernel warned about is recorded already.
    let mut seen: crate::fixed::HashSet<(OccKind, String, Span, Option<Span>)> = m
        .out
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == OccKind::Ref)
        .map(|o| (o.kind, o.key.clone(), o.span, o.call.map(|c| c.1)))
        .collect();
    let written_at: crate::fixed::HashSet<(String, Span)> =
        declared.iter().map(|(_, k, i)| (k.clone(), lines[*i].span)).collect();
    let mut kinds = Vec::new();
    for (at, key, i) in declared {
        let line = &lines[i];
        let shape = written_shape(at);
        let again = !running(&key, &shape) && first_shapes.contains(&(key.clone(), shape.clone()));
        let kind = if again || first(&key, &shape).is_some_and(|f| f.0 == line.span) {
            if shapes[at].3.is_some() { OccKind::BibItem } else { OccKind::Label }
        } else if line.context.parts.iter().any(|p| p.text == key.trim()) {
            use_kind(&key, &shape)
        } else {
            continue;
        };
        kinds.push((kind, key, i));
    }
    // A call that writes a key and one that reads it late (amsmath's display `\label`) name it once.
    let placed: crate::fixed::HashSet<(OccKind, &str, Option<Span>)> = kinds
        .iter()
        .filter(|(_, key, i)| lines[*i].keys.iter().any(|(k, _)| k == key.trim()))
        .map(|(kind, key, i)| (*kind, key.as_str(), lines[*i].context.call.map(|c| c.1)))
        .collect();
    for (kind, key, i) in &kinds {
        let line = &lines[*i];
        let call = line.context.call.map(|c| c.1);
        let own = line.keys.iter().any(|(k, _)| k == key.trim());
        if !own && placed.contains(&(*kind, key.as_str(), call)) {
            continue;
        }
        // by the key's own place: two rows of one `align` write theirs from one call
        let (at, context) = line.at(key);
        if seen.insert((*kind, key.clone(), at, call)) {
            m.occurrence_in(*kind, key.clone(), Some(line.head.clone()), at, &context);
        }
    }
    for (_, key, i) in &named {
        let line = &lines[*i];
        if seen.insert((OccKind::Cite, key.clone(), line.span, line.context.call.map(|c| c.1))) {
            let (at, context) = line.at(key);
            m.occurrence_in(OccKind::Cite, key.clone(), Some(line.head.clone()), at, &context);
        }
    }
    // The uses: a read of a name of a declared shape by a call given the
    // key, not by the line of the file being read back, nor by the call
    // that declares the key.
    let heads: crate::fixed::HashSet<&str> =
        shapes.iter().flat_map(|s| [s.2.as_deref(), s.3.as_deref()]).flatten().collect();
    let mut every: Vec<((String, String), bool)> = (0..shapes.len())
        .filter(|&at| shapes[at].2.is_some() && shapes[at].3.is_none())
        .map(|at| (written_shape(at), false))
        .collect();
    every.extend(names.iter().map(|n| (n.0.clone(), true)));
    every.sort_by_key(|((p, s), _)| std::cmp::Reverse(p.len() + s.len()));
    // One entry per shape: a later copy never matches where the first did not.
    let mut kept = crate::fixed::HashSet::default();
    every.retain(|e| kept.insert(e.clone()));
    // A name is held only against the shapes whose prefix it starts with.
    let mut by_prefix: crate::fixed::HashMap<&str, Vec<usize>> = crate::fixed::HashMap::default();
    for (at, ((prefix, _), _)) in every.iter().enumerate() {
        by_prefix.entry(prefix).or_default().push(at);
    }
    let lengths: std::collections::BTreeSet<usize> = by_prefix.keys().map(|p| p.len()).collect();
    let mut uses = Vec::new();
    for read in &reads {
        if heads.contains(m.name(read.call)) {
            continue;
        }
        let name = m.name(read.name);
        let near = lengths.iter().filter_map(|&n| by_prefix.get(name.get(..n)?));
        let mut fitting: Vec<usize> = near.flatten().copied().collect();
        fitting.sort_unstable();
        let key = fitting.into_iter().find_map(|at| {
            let (shape, run) = &every[at];
            let key = name[shape.0.len()..].strip_suffix(shape.1.as_str())?;
            // A declared key is told by the shape alone: a body that builds it (`\\ref{sec:#1}` in
            // `\\body{1}`) does not spell it in the file. An undeclared one must stand in the call;
            // only a key a written line declares is read by code that walks them all (acro's `\\begin{document}`).
            let typed = if *run { key } else { key.trim() };
            let told =
                first(key, shape).is_some_and(|f| !f.1) || read.context.parts.iter().any(|part| part.text == typed);
            (!key.is_empty() && told).then(|| (key.to_string(), first(key, shape), *run))
        });
        let Some((key, declared, run)) = key else { continue };
        // the declaring call's own read is no use, when the call declares the key as it runs (`\\newcounter`
        // reads `\\c@x`); a key a written line declares (`\\newlabel` in the `.aux`) is read there by a use,
        // even from the same call (`\\label{sec:#1} \\ref{sec:#1}` in one macro)
        if declared.is_some_and(|f| f.1 && f.0 == read.span) {
            continue;
        }
        let kind = if declared.map_or(run, |f| f.1) { OccKind::KeyUse } else { OccKind::Ref };
        // a use already seen there, or the declaration itself when the call declares as it runs; a key a
        // written line declares may be used at its own declaring site (one macro labels and refers)
        let written = declared.is_some_and(|f| !f.1);
        let related = [OccKind::Ref, OccKind::KeyUse, OccKind::Label, OccKind::BibItem, OccKind::Key]
            .iter()
            .filter(|k| !written || matches!(k, OccKind::Ref | OccKind::KeyUse))
            .any(|k| seen.contains(&(*k, key.clone(), read.site, read.context.call.map(|c| c.1))));
        if !related && seen.insert((kind, key.clone(), read.site, read.context.call.map(|c| c.1))) {
            uses.push((kind, key, read));
        }
    }
    for (kind, key, read) in uses {
        let head = m.name(read.call).to_string();
        m.occurrence_in(kind, key, Some(head), read.site, &read.context);
    }
    for (shape, key, call, span, context) in &names {
        let related = [OccKind::Ref, OccKind::KeyUse, OccKind::Label, OccKind::BibItem]
            .iter()
            .any(|k| seen.contains(&(*k, key.clone(), *span, context.call.map(|c| c.1))));
        if written_at.contains(&(key.clone(), *span)) || related {
            continue;
        }
        let kind = if first_shapes.contains(&(key.clone(), shape.clone()))
            && first(key, shape).is_some_and(|f| f.0 == *span)
        {
            OccKind::Key
        } else {
            OccKind::KeyUse
        };
        if seen.insert((kind, key.clone(), *span, context.call.map(|c| c.1))) {
            let head = m.name(*call).to_string();
            m.occurrence_in(kind, key.clone(), Some(head), *span, context);
        }
    }
    // The other lines name files, the bibliography databases and style;
    // the rest of their keys are entries for the program that reads them.
    let (mut tried, mut files) = (crate::fixed::HashSet::default(), crate::fixed::HashSet::default());
    let naming: crate::fixed::HashSet<usize> = named.iter().map(|n| n.2).collect();
    for (i, line) in lines.iter().enumerate() {
        if declaring.contains(&i) || naming.contains(&i) {
            continue;
        }
        // The databases this line names first: one it names again is read twice.
        let mut here: Vec<String> = Vec::new();
        for (n, arg) in line.args.iter().enumerate() {
            // What BibTeX (`\bibdata`) or biber (`bcf:datasource`) reads names databases, found or not.
            let by = match line.elements.get(n) {
                // an XML file's other elements list no files: biber's data model names the field `library`
                Some(element) if element != DATASOURCE => continue,
                Some(element) => element.as_str(),
                None => line.head.as_str(),
            };
            let by = Some(by).filter(|by| [BIBDATA, DATASOURCE].contains(by));
            for name in crate::engine::tex::comma_split(arg) {
                let fresh = tried.insert((by.is_some(), name.clone()))
                    || here.contains(&name)
                    || line.head == BIBDATA && bibdata_lines(&m.outputs, &name) > 1;
                let other =
                    by.is_none() && (name.contains(char::is_whitespace) || tried.contains(&(true, name.clone())));
                if !fresh || other {
                    continue;
                }
                if line.head == TOOL_FILES[1] {
                    files.insert(name.clone());
                    m.occurrence_in(OccKind::BibStyle, name, None, line.span, &line.context);
                    continue;
                }
                let found = crate::plugins::bib::resolve(&m.out, &name, by);
                if name.ends_with(".bib") || by.is_some() || found.is_some() {
                    // The build reads it: the bibliography tool's input, unless a run of it wrote it.
                    if let Some(path) = found.filter(|path| crate::plugins::bib::made(&m.out, path).is_none()) {
                        m.note_read_file(&path);
                    }
                    if by.is_some() {
                        here.push(name.clone());
                    }
                    // Written later, it stands where the document's call gave the name.
                    let given = m.out.facts.occurrences.iter().find(|o| o.kind == OccKind::Key && o.key == name);
                    let at = given.map_or(line.span, |o| o.span);
                    files.insert(name.clone());
                    let by = by.map(str::to_string);
                    m.occurrence_in(OccKind::Bibliography, name, by, at, &line.context);
                }
            }
        }
        // a key the call already uses or defines (`\gls` writing its entry) is that occurrence
        let call = line.context.call.map(|c| c.1);
        let names = |key: &String| line.args.iter().any(|a| crate::engine::tex::comma_split(a).contains(key));
        for (key, at) in &line.keys {
            let related = [OccKind::Ref, OccKind::KeyUse, OccKind::Label, OccKind::BibItem, OccKind::Key]
                .iter()
                .any(|k| seen.contains(&(*k, key.clone(), line.span, call)));
            if !related
                && !(files.contains(key) && names(key))
                && seen.insert((OccKind::Entry, key.clone(), line.span, call))
            {
                let context = line.at(key).1;
                m.occurrence_in(OccKind::Entry, key.clone(), Some(line.head.clone()), *at, &context);
            }
        }
    }
}

/// The most `\bibdata` lines of one file that name the database `name`. BibTeX stops at the second. A package that
/// makes several bibliographies (bibunits) writes one to each of its files.
fn bibdata_lines(files: &std::collections::BTreeMap<String, Option<String>>, name: &str) -> usize {
    let names = |line: &&str| {
        let list = line.strip_prefix("\\bibdata{").and_then(|l| l.strip_suffix('}'));
        list.is_some_and(|l| crate::engine::tex::comma_split(l).iter().any(|n| n == name))
    };
    files.values().flatten().map(|text| text.lines().filter(names).count()).max().unwrap_or(0)
}

/// A control sequence name `\string` spelled out at `at`: the escape
/// character and the letters after it (tex.web § 262), and the index after
/// them.
fn stringified(tokens: &[Token], at: usize) -> Option<(String, usize)> {
    let Tok::Chr('\\', Catcode::Other) = tokens[at].tok else { return None };
    let mut name = String::new();
    let mut end = at + 1;
    while let Some(Tok::Chr(c, Catcode::Other | Catcode::Letter)) = tokens.get(end).map(|t| t.tok) {
        if !(c.is_ascii_alphabetic() || c == '@') {
            break;
        }
        name.push(c);
        end += 1;
    }
    (!name.is_empty()).then_some((name, end))
}

/// The balanced group that starts at `start`, braces stripped, and the
/// index after its closing brace.
fn group_span(tokens: &[Token], start: usize) -> Option<(Vec<Token>, usize)> {
    let mut at = start;
    while tokens.get(at)?.is_cat(Catcode::Space) {
        at += 1;
    }
    if !tokens[at].is_cat(Catcode::Begin) {
        return None;
    }
    let end = group_end(tokens, at + 1)?;
    Some((tokens[at + 1..end].to_vec(), end + 1))
}

/// An image the call places, read now or before (`\pdfrefximage`): an
/// occurrence at the call, and where its name resolves.
pub fn placed_image(m: &mut Machine, name: &str, span: Span) -> Option<std::path::PathBuf> {
    let at = m.file_call.map_or(span, |(_, at)| at);
    let base = m.base().to_path_buf();
    let file = crate::engine::source::file_name(name);
    let path = m.resolver_mut().resolve(&file, crate::engine::builtins::LoadKind::Input, &base);
    m.occurrence(OccKind::Graphics, name.to_string(), path.as_ref().map(|p| p.display().to_string()), at);
    path
}

/// An image primitive (`\pdfximage`, pdfTeX manual § "Graphics") opens a
/// file: the image the call includes, under the name the driver handed the
/// engine and where that name resolves. Names the driver tried first
/// (`\Ginput@path`, `\Gin@extensions`) are the package's business. Only the
/// file the engine opens is recorded.
pub fn image(m: &mut Machine, name: &str, span: Span) -> Option<std::path::PathBuf> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let path = placed_image(m, name, span);
    if let Some(path) = &path {
        m.note_read_file(path);
    }
    path
}

/// `\accent⟨8-bit number⟩⟨character⟩` (tex.web § 1123): the accent is
/// placed over the character by the typesetter, so the word it stands in
/// is no longer one TeX can hyphenate (The TeXbook, appendix H).
pub fn accent(m: &mut Machine, span: Span) -> Option<i64> {
    let code = m.scan_named(crate::engine::exec::Names::Char, span);
    let at = m.own_site(span);
    m.occurrence(OccKind::Accent, code.unwrap_or(0).to_string(), None, at);
    code
}

/// The payload of a PDF primitive, in the syntax the pdfTeX manual gives
/// (`\pdfliteral [shipout] [direct|page] ⟨general text⟩`, `\pdfobj
/// [useobjnum n] [stream [attr ⟨general text⟩]] [file] ⟨general text⟩`) and
/// the LuaTeX manual gives for `\pdfextension literal` and `obj`.
pub fn pdf(m: &mut Machine, op: PdfOp, by: Sym, span: Span) {
    let op = match op {
        PdfOp::Extension if m.scan_keyword("literal") => PdfOp::Literal,
        PdfOp::Extension if m.scan_keyword("obj") => PdfOp::Object,
        // Others read what follows by their own syntax, which the run leaves in the input as before.
        PdfOp::Variable => return m.expand_pdf_variable(span),
        PdfOp::Extension => {
            use crate::engine::builtins::Syntax as S;
            // `\pdfextension ⟨name⟩` is pdfTeX's `\pdf⟨name⟩`, syntax and all.
            const COMMANDS: [(&str, S); 9] = [
                ("colorstack", S::PdfColorStack),
                ("startlink", S::PdfStartLink),
                ("annot", S::PdfAnnot),
                ("dest", S::PdfDest),
                ("outline", S::PdfOutline),
                ("startthread", S::PdfThread),
                ("thread", S::PdfThread),
                ("refobj", S::Numbers(1)),
                ("catalog", S::PdfCatalog),
            ];
            const BARE: [&str; 4] = ["endlink", "endthread", "save", "restore"];
            if let Some(&(_, syntax)) = COMMANDS.iter().find(|(k, _)| m.scan_keyword(k)) {
                return m.obey_command(syntax, by, span);
            }
            if let Some(&bare) = BARE.iter().find(|k| m.scan_keyword(k)) {
                if bare == "restore" {
                    m.text_pose = None;
                }
                return;
            }
            const TEXTS: [(&str, usize); 7] = [
                ("setmatrix", 1),
                ("glyphtounicode", 2),
                ("names", 1),
                ("info", 1),
                ("trailer", 1),
                ("mapfile", 1),
                ("mapline", 1),
            ];
            if let Some(&(name, n)) = TEXTS.iter().find(|(k, _)| m.scan_keyword(k)) {
                for _ in 0..n {
                    let text = m.read_general_text();
                    if name == "setmatrix" {
                        set_matrix(m, &text);
                    }
                }
            }
            return;
        }
        op => op,
    };
    let detail = match op {
        PdfOp::Literal => {
            m.scan_keyword("shipout");
            let _ = m.scan_keyword("direct") || m.scan_keyword("page") || m.scan_keyword("raw");
            "literal"
        }
        PdfOp::Object => {
            if m.scan_keyword("reserveobjnum") {
                return;
            }
            if m.scan_keyword("useobjnum") {
                m.scan_number();
            }
            if m.scan_keyword("stream") && m.scan_keyword("attr") {
                let attributes = m.read_general_text();
                record_pdf(m, &attributes, "object", span);
            }
            if m.scan_keyword("file") {
                m.read_general_text();
                return;
            }
            "object"
        }
        PdfOp::Special | PdfOp::Extension | PdfOp::Variable => {
            // Every engine looks for the keyword, so the text may stand behind a file's end.
            m.scan_keyword("shipout");
            "special"
        }
    };
    let payload = m.read_general_text();
    record_pdf(m, &payload, detail, span);
}

/// A link's action, an annotation or catalog entries: kept where an action in it does more than jump or open a web
/// page ([`crate::plugins::pdf::actions`]).
pub(crate) fn pdf_action(m: &mut Machine, payload: &[Token], span: Span) {
    let expanded = m.expand_tokens(payload.into());
    let text = crate::engine::tex::text_with_groups(&expanded, &m.out.interner);
    if !crate::plugins::pdf::actions(&text).is_empty() {
        let at = m.file_call.map_or(span, |(_, at)| at);
        m.occurrence(OccKind::Pdf, text, Some("action".into()), at);
    }
}

pub fn record_pdf(m: &mut Machine, payload: &[Token], detail: &str, span: Span) {
    // The engine expands the text when it writes it (pdfTeX manual,
    // `\pdfliteral`), which for a literal inside a box is at shipout.
    let expanded = m.expand_tokens(payload.into());
    let text = crate::engine::tex::text_with_groups(&expanded, &m.out.interner);
    let at = m.file_call.map_or(span, |(_, at)| at);
    if matches!(detail, "literal" | "special") {
        match m.output_active() {
            // xdvipdfmx is told the text's color and the page's size, which paint nothing
            true if ["color ", "pdf:pagesize ", "papersize="].iter().any(|s| text.starts_with(s)) => {}
            true => m.out.facts.text.page_drawn = true,
            false => m.text_fill = Some(Fill::Drawn),
        }
    }
    if detail == "literal" && m.out.facts.literals.len() < m.cfg.limits.facts {
        literal(m, at, text.clone());
    }
    let bytes = |t: &Token| crate::engine::tex::text_with_groups(&[*t], &m.out.interner).len();
    let typed = m.typed_in(expanded.iter().map(|t| (bytes(t), t.span)));
    m.occurrence_written(OccKind::Pdf, text, Some(detail.to_string()), at, Box::default(), typed);
}

/// The character an escape sets: `\&`, `\%`, `\$`, `\#`, `\_`, `\{` and `\}`, the ones
/// LaTeX defines because the bare character is syntax.
fn escaped(m: &Machine, t: &Token) -> Option<char> {
    let mut name = m.out.interner.name(t.cs()?).trim_end().chars();
    name.next().filter(|c| "&%$#_{}".contains(*c) && name.next().is_none())
}

/// The characters of an expanded argument: a control sequence that survived
/// expansion is not text.
fn characters(tokens: &[Token]) -> String {
    tokens
        .iter()
        .filter_map(|t| match t.tok {
            Tok::Chr(c, cat) if !matches!(cat, Catcode::Begin | Catcode::End | Catcode::Active) => Some(c),
            // a letter past ASCII that inputenc makes active prints itself (`ü` in OT1)
            Tok::Chr(c, Catcode::Active) if !c.is_ascii() && c.is_alphabetic() => Some(c),
            _ => None,
        })
        .collect()
}

/// `\ver@⟨file⟩` was defined: the kernel's record of what a file says it is
/// (clsguide, "Identification"; `\ProvidesPackage`, `\ProvidesClass` and
/// `\ProvidesFile` write it, `\@ifpackagelater` reads it). Made by the call
/// the file itself read, it identifies that file.
pub fn version_record(m: &mut Machine, name: &str, meaning: &crate::engine::tex::Meaning) {
    let Some(file) = name.strip_prefix("ver@") else { return };
    let Some(mac) = meaning.as_macro() else { return };
    let Some((_, span)) = m.file_call else { return };
    // A recorded path is a `PathBuf`'s text, whose separator is not `/` on every host.
    let file = &*crate::engine::source::as_written(file);
    let path = std::path::Path::new(m.out.file_name(span.file));
    if path.file_name().and_then(|n| n.to_str()) != Some(file) {
        return;
    }
    let seen = m.out.facts.occurrences.iter().any(|o| o.kind == OccKind::Identification && o.span == span);
    if seen {
        return;
    }
    // The text is looked at: when it holds a copied text, that is read.
    if let Some(sym) = m.out.interner.lookup(name)
        && m.env.carries(sym)
    {
        m.env.note_read(sym, crate::engine::env::ReadKind::Meaning);
    }
    let info = m.text_of(&mac.replacement_text);
    m.record_identification(&info);
    let key = file.load_stem().to_string();
    m.occurrence(OccKind::Identification, key, Some(info), span);
}

/// A number typeset, while letters may still follow it.
#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
struct Run {
    number: String,
    unit: String,
    span: Span,
    number_end: Span,
    unit_span: Span,
    via: Option<crate::engine::tex::Sym>,
    within: std::rc::Rc<[crate::engine::tex::FileId]>,
    /// Every character of it was set on every run.
    certain: bool,
}

/// The number and unit tracker's state, held by the [`Machine`].
#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Quantities {
    run: Option<Run>,
    /// `H2O` is a word, not a quantity.
    after_letter: bool,
}

/// A rule the document set, between the characters around it: a table's
/// `|` (`\vrule`), `\hline` (`\hrule`) or a `\rule` bar, by its
/// `scan_rule_spec` sizes (tex.web § 463). A strut, no wider or taller than
/// nothing, is not drawn. Paths setting it again add none.
pub fn rule(m: &mut Machine, vertical: bool, [width, height, depth]: [Option<Option<i64>>; 3], span: Span) {
    // A package's load sets no text: a font state row made there would be missing from its replay.
    if m.package().is_some() || m.reading_format() || m.output_active() {
        return;
    }
    let zero = |d: Option<Option<i64>>| d == Some(Some(0));
    if zero(width) && vertical || !vertical && zero(height) && (depth.is_none() || zero(depth)) {
        return;
    }
    // More than an assignment, also where the last row says the same.
    m.side_effects += 1;
    // a rule in a line may stand under the box placed next: `\colorbox`'s `\color@block`
    if vertical {
        m.text_fill = Some(match width.flatten() {
            Some(w) => Fill::Rule(m.observed_font_state(), w),
            None => Fill::Drawn,
        });
    }
    let kind = match vertical {
        true if width.flatten().is_some_and(|w| w > UNIT) => {
            let size = |d: Option<Option<i64>>| d.flatten().unwrap_or(0);
            crate::analysis::facts::Rule::Bar(size(width), size(height) + size(depth))
        }
        true => crate::analysis::facts::Rule::Vertical,
        false => crate::analysis::facts::Rule::Horizontal,
    };
    // Where the document asks for it: the rule's own token typed there, else the call of the file that led to it.
    let (here, place) = (m.call_site(span), |s: Span| (s.line, s.col));
    let call = m.file_call.map(|c| c.1).filter(|c| m.own_file(c.file));
    let typed = here.file == span.file && place(span) < place(here);
    let site = match call {
        Some(call) if !typed || call.file == span.file && place(span) < place(call) => call,
        _ if typed => span,
        _ => here,
    };
    let text = &mut *m.out.facts.text;
    let (at, marks) = (text.at.len() as u32, text.align.len() as u32);
    if text.rules.len() < m.cfg.limits.facts && !text.rules.ends_with(&[(at, kind, site, marks)]) {
        text.rules.push((at, kind, site, marks));
    }
}

/// What the run drew in a line since the last character it set.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum Fill {
    /// A rule this wide, in the color of this font state.
    Rule(u16, crate::engine::value::Scaled),
    /// A literal or special: drawn, in a color satex does not read.
    Drawn,
}

/// A box with the characters `ranges` placed `width` wide: over the [`Fill`] drawn since the last
/// character, when that covers it. A rule that may be narrower draws an unknown background.
pub fn background(m: &mut Machine, ranges: &[(u32, u32)], width: crate::engine::mode::Dim) {
    if !ranges.iter().any(|r| r.0 < r.1) {
        return;
    }
    let under = match m.text_fill.take() {
        Some(Fill::Rule(state, w)) if width.hi <= w => Some(state),
        Some(Fill::Rule(_, w)) if width.lo > w => return,
        Some(_) => None,
        None => return,
    };
    let backgrounds = &mut m.out.facts.text.backgrounds;
    if backgrounds.len() < m.cfg.limits.facts {
        backgrounds.extend(ranges.iter().filter(|r| r.0 < r.1).map(|r| (r.0, r.1, under)));
    }
}

/// `\pdfsetmatrix{a b c d}`: the box placed next stands under it. Anything but four numbers is none.
pub fn set_matrix(m: &mut Machine, text: &[Token]) {
    let text = crate::engine::tex::text_with_groups(&m.expand_tokens(text.into()), &m.out.interner);
    let numbers: Option<Vec<i32>> =
        text.split_whitespace().map(|w| Some((w.parse::<f64>().ok()? * 1000.0).round() as i32)).collect();
    m.text_pose = numbers.and_then(|v| v.try_into().ok());
}

/// The box with the characters `ranges` is placed under the matrix set before it.
pub fn posed(m: &mut Machine, ranges: &[(u32, u32)]) {
    let set = ranges.iter().filter(|r| r.0 < r.1);
    if let Some((from, to)) = set.clone().map(|r| r.0).min().zip(set.map(|r| r.1).max())
        && let Some(pose) = m.text_pose.take()
        && m.out.facts.text.poses.len() < m.cfg.limits.facts
    {
        m.out.facts.text.poses.push((from, to, pose));
    }
}

/// An alignment's part, between the characters around it, where
/// [`typeset`] would keep a character.
pub fn align(m: &mut Machine, mark: crate::analysis::facts::Align) {
    if m.package().is_some() || m.reading_format() {
        return;
    }
    let text = &mut *m.out.facts.text;
    let at = text.at.len() as u32;
    m.side_effects += 1;
    if text.align.len() < m.cfg.limits.facts && !text.align.ends_with(&[(at, mark)]) {
        text.align.push((at, mark));
    }
}

/// A paragraph in an alignment's cell ends. A `null` one makes no line (tex.web § 1096), so its begin goes too:
/// LaTeX's `\everypar` ends each paragraph so, then begins it again after the hooks.
pub fn cell_paragraph_ends(m: &mut Machine, null: bool) {
    use crate::analysis::facts::Align;
    let text = &mut *m.out.facts.text;
    if null && matches!(text.align.last(), Some(&(at, Align::Par(_))) if at as usize == text.at.len()) {
        text.align.pop();
        m.side_effects += 1;
    } else {
        align(m, Align::ParEnd);
    }
}

/// Glue the user's text sets that may stretch or shrink, as an alignment mark with its spec:
/// infinite stretch in a line is a [`crate::analysis::facts::Align::Fill`]. Not the output routine's.
pub fn glue(m: &mut Machine, g: crate::engine::value::Glue, vertical: bool) {
    use crate::analysis::facts::Align;
    if g.stretch.amount == 0 && g.shrink.amount == 0 || m.output_active() {
        return;
    }
    let fill = !vertical && g.stretch.order > 0 && g.stretch.amount > 0;
    align(m, if fill { Align::Fill(g) } else { Align::Glue(g, vertical) });
}

/// The page passed another `\vsize` since the last page shipped ([`crate::analysis::facts::Text::fills`]).
pub fn page_fill(m: &mut Machine) {
    if m.package().is_some() || m.reading_format() || m.output_active() {
        return;
    }
    let goal = m.page_goal();
    if goal.hi <= 0 {
        return;
    }
    let length = m.page_length();
    // TeX breaks once the page is past its goal (tex.web § 1005), not when it is full
    let past = |l: crate::engine::value::Scaled, goal: crate::engine::value::Scaled| (l.max(1) - 1) / goal;
    let sure = past(length.lo, goal.hi);
    // a length with no upper bound may have filled one more page by here, or any number
    let open = goal.lo <= 0 || length.is_any() || length.hi >= crate::engine::value::MAX_DIMEN;
    let may = if open { sure + 1 } else { past(length.hi, goal.lo) };
    // pdfTeX breaks a page that fills, surely or maybe: satex does not, so it names the assumption once
    if may > 0 && !m.out.facts.diagnostics.iter().any(|d| d.code == Code::ForcedPageBreaks) {
        let span = m.call_site(Span::default());
        m.diagnose(Code::ForcedPageBreaks,
            span,
            "the page fills or may fill here, and pages are assumed to break only where forced: page numbers from here on may be larger (`analysis.assume_forced_page_breaks`)".into(),
        );
    }
    let text = &mut *m.out.facts.text;
    let shipped = text.pages.len() as u32;
    // the length counts all since the last page: once bounded again, it bounds the fills before
    match (open, text.open_pages.last() == Some(&shipped)) {
        (true, false) => text.open_pages.push(shipped),
        (false, true) => drop(text.open_pages.pop()),
        _ => {}
    }
    let (mut sure_have, mut maybe) = (0i64, 0i64);
    for f in text.fills.iter().filter(|f| f.2 == shipped) {
        (sure_have, maybe) = if f.1 { (sure_have + 1, (maybe - 1).max(0)) } else { (sure_have, maybe + 1) };
    }
    let mut have = sure_have + maybe;
    // a break that may have come before is sure by here: it moves here, sure ([`crate::analysis::facts::Text::filled`])
    for _ in sure_have..sure.min(have) {
        text.fills.push((last_break(text), true, shipped));
    }
    while have < may && text.fills.len() < m.cfg.limits.facts {
        text.fills.push((last_break(text), have < sure, shipped));
        have += 1;
    }
}

/// Whether the counter printer `name` (`\thesection`), or a printer its text calls
/// (`\thesubsection` calls `\thesection`), means other than at `\begin{document}`: the body
/// restyled the numbers, as `\appendix` does with `\@Alph`.
fn printer_restyled(m: &Machine, name: &str, depth: u8) -> bool {
    let Some(sym) = m.out.interner.lookup(name) else { return false };
    let Some(preamble) = m.out.preamble.as_deref() else { return false };
    let now = m.env.slot(sym).map(|b| &b.meaning);
    if now != preamble.0.slot(sym).map(|b| &b.meaning) {
        return true;
    }
    let Some(mac) = now.and_then(|m| m.as_macro()) else { return false };
    depth > 0
        && mac.replacement_text.iter().filter_map(|t| t.cs()).any(|cs| {
            let called = m.out.interner.name(cs);
            called != name && called.starts_with("the") && printer_restyled(m, called, depth - 1)
        })
}

/// The last place a page may break by now (tex.web § 1005 breaks at the best legal breakpoint, not
/// where the page passes its goal): no page breaks after a paragraph a `\nobreak` follows
/// ([`crate::analysis::facts::Text::kept`]), so one of a single line goes to the next page whole.
fn last_break(text: &crate::analysis::facts::Text) -> u32 {
    use crate::analysis::facts::LineEnd;
    let floor = text.fills.last().map(|f| f.0).max(text.pages.last().map(|p| p.0));
    let mut at = text.at.len() as u32;
    while text.kept.binary_search(&at).is_ok() {
        let Some(start) = text.par_starts.iter().rev().map(|s| s.0).find(|&s| s < at) else { break };
        // more lines, or lines not known: it may break inside
        let k = text.lines.partition_point(|l| l.0 <= start);
        if text.lines[k..] != [(at, LineEnd::Line)] || floor.is_some_and(|f| start <= f) {
            break;
        }
        at = start;
    }
    at
}

/// `\shipout` sends a page out.
pub fn page(m: &mut Machine, span: Span) {
    if m.package().is_some() || m.reading_format() {
        return;
    }
    let site = m.call_site(span);
    // a page only some paths ship may not exist
    let sure = m.exact();
    let text = &mut *m.out.facts.text;
    if text.pages.len() < m.cfg.limits.facts {
        text.pages.push((text.at.len() as u32, site, sure));
    }
}

/// A math atom of math code `code` (`\\mathchar`, a `\\mathchardef` constant, `\\delimiter`'s
/// small variant): its slot as the character when the family is a text font's (0, 1), else a
/// placeholder the symbol table replaces by the glyph it knows for the code.
pub fn math_atom(m: &mut Machine, code: i64, span: Span) {
    if m.package().is_some() || m.reading_format() || m.in_nullfont() {
        return;
    }
    let slot = (code & 0xff) as u8;
    let c = if (code >> 8) & 0xf < 2 && slot.is_ascii_graphic() { char::from(slot) } else { GLYPH };
    set(m, c, Some(code), span);
}

/// What a math atom without a text character stands as in the typeset text.
pub const GLYPH: char = '\u{2b1a}';

/// A character typeset outside package code: a digit run and the letters set
/// right after it become a [`crate::analysis::facts::Quantity`]. A space token ends
/// the run, so `2 ms` is not one.
pub fn typeset(m: &mut Machine, c: char, span: Span) {
    if m.package().is_some() || m.reading_format() {
        *m.quantity = Quantities::default();
        m.text_broken = true;
        return;
    }
    if m.in_nullfont() {
        m.text_broken = true;
        return;
    }
    set(m, c, None, span);
    quantity(m, c, span);
}

/// The part of [`typeset`] that reads quantities. Also for a character the font lacks: TeX prints nothing for the
/// Greek mu of `5\u{3bc}m`, but the document's unit has it.
pub fn quantity(m: &mut Machine, c: char, span: Span) {
    // A space after `\nobreak` (a tie, `~`) is no breakpoint (tex.web
    // § 831): the number and the unit stay together on the line, spaced
    // by hand, and the run goes on.
    let tied = c == ' '
        && m.quantity.run.as_ref().is_some_and(|q| q.unit.is_empty())
        && m.natural.is_some_and(|n| matches!(n.tail[0], crate::engine::mode::Last::Penalty(p) if p >= 10_000));
    if tied {
        return;
    }
    let after_letter = std::mem::replace(&mut m.quantity.after_letter, c.is_alphabetic());
    let mut run = m.quantity.run.take();
    if c.is_ascii_digit() {
        match run.as_mut() {
            Some(q) if q.unit.is_empty() => {
                q.number.push(c);
                q.number_end = span;
            }
            _ => {
                // A digit right after the unit: one word (a hash `10d214f`), no quantity.
                flush(m, run.take().filter(|q| q.unit.is_empty()));
                run = (!after_letter).then(|| Run {
                    number: c.to_string(),
                    span,
                    number_end: span,
                    unit_span: span,
                    within: m.within_files(),
                    certain: m.exact(),
                    ..Run::default()
                });
            }
        }
    } else if matches!(c, '.' | ',') {
        match run.as_mut() {
            Some(q) if q.unit.is_empty() && !q.number.ends_with(['.', ',']) => q.number.push(c),
            _ => {
                flush(m, run.take());
            }
        }
    } else if run.as_ref().is_some_and(|q| unit_char(c, !q.unit.is_empty())) {
        // A separator with no digit after it ends the number: `$N_1,N_2$`
        // lists, it sets no `1,` newton.
        if run.as_ref().is_some_and(|q| q.unit.is_empty() && q.number.ends_with(['.', ','])) {
            m.quantity.run = None;
            return;
        }
        let via = m.file_call.map(|(sym, _)| sym);
        let exact = m.exact();
        if let Some(q) = run.as_mut() {
            q.certain &= exact;
            if q.unit.is_empty() {
                q.unit_span = unit_at(m, c, span, q.number_end);
                q.via = via;
            }
            q.unit.push(c);
        }
    } else {
        flush(m, run.take());
    }
    m.quantity.run = run;
}

/// A letter or unit sign, and after the unit's first one what joins and raises its factors (`m/s\u{b2}`).
fn unit_char(c: char, begun: bool) -> bool {
    c.is_alphabetic()
        || "%\u{b0}\u{2030}\u{2103}\u{2109}\u{2032}\u{2033}".contains(c)
        || begun && "/\u{b7}\u{22c5}\u{b2}\u{b3}\u{207b}\u{b9}".contains(c)
}

/// Where the unit's first character stands. A sign that a command or active character typed after the number printed from
/// a package's file (`\textdegree`, `\u00b0` in pdfTeX) stands where that was typed.
fn unit_at(m: &mut Machine, c: char, span: Span, number_end: Span) -> Span {
    let after = |at: Span| at.file == number_end.file && (at.line, at.col) > (number_end.line, number_end.col);
    let call = m.file_call.map(|(_, at)| at);
    call.filter(|&at| !c.is_ascii() && !m.own_file(span.file) && m.own_file(at.file) && after(at)).unwrap_or(span)
}

/// An `\unskip` took the glue last on a horizontal list, which the text holds as a space.
pub fn unskip(m: &mut Machine) {
    if m.package().is_some() || m.reading_format() || !m.exact() {
        return;
    }
    let text = &mut *m.out.facts.text;
    if text.chars.ends_with(' ') {
        text.unskips.push(text.at.len() as u32);
    }
}

/// A macro's argument scan skipped a space token (tex.web § 393). One read straight from the
/// document shows in the source and sets nothing.
pub fn eaten_space(m: &mut Machine, span: Span) {
    if m.package().is_some() || m.reading_format() || m.last_file != Some(span.file) {
        return;
    }
    let text = &mut *m.out.facts.text;
    text.eaten.push((text.at.len() as u32, span));
}

/// A `\/` or a paragraph's end: the last character's overhang is taken
/// back or has nothing after it on its line.
pub fn close_overhang(m: &mut Machine) {
    let text = &mut *m.out.facts.text;
    let at = text.at.len() as u32;
    if text.closed.last() != Some(&at) {
        text.closed.push(at);
    }
}

/// A group boundary breaks TeX's word, so no ligature joins across it
/// (tex.web § 1034), but `12{,}5 km` is still one quantity.
pub fn word_break(m: &mut Machine) {
    m.text_broken = true;
    m.text_breaks[0] += 1;
}

/// A box began or ended, or a box's list was placed: the next character
/// set may stand anywhere on the page relative to the last one.
pub fn box_break(m: &mut Machine) {
    m.text_apart = true;
    m.text_breaks[2] += 1;
    text_break(m);
}

/// The strongest break made since `was` ([`Machine::text_breaks`]): 3 a box's, 0 none.
pub fn breaks_since(m: &Machine, was: [u64; 3]) -> u8 {
    (0..3).rev().find(|&i| m.text_breaks[i] != was[i]).map_or(0, |i| i as u8 + 1)
}

/// The break a kept effect makes again ([`breaks_since`]): a stronger one makes the weaker too.
pub fn break_again(m: &mut Machine, strongest: u8) {
    match strongest {
        0 => {}
        1 => word_break(m),
        2 => text_break(m),
        _ => box_break(m),
    }
}

/// The same, and the number-and-unit run ends too: `\sum_{i=1}^{N}` sets a
/// `1` and an `N`, not one newton.
pub fn text_break(m: &mut Machine) {
    m.text_breaks[1] += 1;
    word_break(m);
    let run = m.quantity.run.take();
    m.quantity.after_letter = false;
    flush(m, run);
}

fn flush(m: &mut Machine, run: Option<Run>) {
    let Some(q) = run else { return };
    // One token printed the number and the unit, as `\\the` prints a length (tex.web § 465):
    // the document typed no quantity there.
    if q.unit.is_empty() || q.unit_span == q.span || m.out.facts.quantities.len() >= m.cfg.limits.facts {
        return;
    }
    m.out.facts.quantities.push(crate::analysis::facts::Quantity {
        number: q.number,
        unit: q.unit,
        span: q.span,
        number_end: q.number_end,
        unit_span: q.unit_span,
        via: q.via,
        within: q.within,
        certain: q.certain,
    });
}

/// The AMS symbol fonts have no fixed family (amssymb takes the next free one): a math code in
/// the family `\textfont` gives msam or msbm becomes family 14 or 15, where the symbol table
/// ([`crate::project::config::Conventions::math_symbols`]) keeps them.
fn ams_family(m: &mut Machine, code: i64) -> i64 {
    let fam = (code >> 8) & 0xf;
    if fam < 4 {
        return code;
    }
    let textfont = m.intern("textfont");
    let name = m.family_font(textfont, fam).and_then(|f| m.font_name(f)).unwrap_or_default();
    match name.trim_end_matches(|c: char| c.is_ascii_digit()) {
        "msam" => (code & !0xf00) | (14 << 8),
        "msbm" => (code & !0xf00) | (15 << 8),
        _ => code,
    }
}

/// Add `c` to [`crate::analysis::facts::Text`], the characters the document set in
/// order. A character is `broken` from the one before it when something
/// that is not a character came between them, or the two don't stand side
/// by side in one line of one file: TeX's ligature program joins neither
/// (tex.web § 1034).
fn set(m: &mut Machine, c: char, code: Option<i64>, span: Span) {
    if m.out.facts.text.at.len() >= m.cfg.limits.facts {
        return;
    }
    m.text_fill = None;
    let font_state = m.observed_font_state();
    let certain = m.exact();
    let first = m.cds.first().copied().or(m.parted_by);
    let site = m.call_site(span);
    let text = &mut *m.out.facts.text;
    // Both paths through an undecided conditional digest what follows it,
    // so the one character on the page arrives here once per path.
    if !certain && text.at.last().is_some_and(|last| last.span == span) && text.chars.ends_with(c) {
        // The same arm setting it again is a loop pass; the other arm of
        // the same conditional setting it puts it in both.
        let last = text.at.len() as u32 - 1;
        let tags = text.arms.iter().rev().take_while(|a| a.0 == last);
        let (mut same, mut other) = (false, false);
        for &(_, on, arm) in tags {
            same |= first.is_some_and(|cd| (on, arm) == (cd.on, cd.arm));
            other |= first.is_some_and(|cd| on == cd.on);
        }
        if same && text.repeats.last() != Some(&last) {
            text.repeats.push(last);
        } else if other
            && !same
            && let Some(cd) = first
        {
            text.arms.push((last, cd.on, cd.arm));
        }
        return;
    }
    let mathematical = m.mode.within(crate::engine::mode::Modes::ANY_MATH);
    let code = if mathematical {
        code.or_else(|| m.char_code_known(crate::engine::builtins::CodeTable::Math, c))
    } else {
        None
    };
    // a variable code takes its family from `\fam` where that names one (tex.web § 1151): `\mathcal`
    let code = code.map(|v| {
        let fam = m.intern("fam");
        match m.env.value(fam) {
            crate::engine::value::Value::Int(f) if v >> 12 == 7 && (0..16).contains(&f) => (v & !0xf00) | (f << 8),
            _ => v,
        }
    });
    let code = code.map(|v| ams_family(m, v));
    let starts = {
        let text = &m.out.facts.text;
        let at = text.at.len() as u32;
        (at == 0 || text.pars.last() == Some(&at)) && text.skips.last().is_none_or(|s| s.0 != at)
    };
    let parskip = if starts { m.glue_parameter("parskip") } else { None };
    if let Some(g) = parskip.filter(|g| g.stretch.amount != 0 || g.shrink.amount != 0) {
        align(m, crate::analysis::facts::Align::ParSkip(g));
    }
    let skip = parskip.map(|g| g.width);
    let shape = starts.then(|| crate::analysis::facts::Shape {
        width: m.line_shape()[0].known(),
        skips: ["leftskip", "rightskip", "parfillskip"].map(|n| m.glue_parameter(n)),
        passes: (|| {
            let emergency = m.dimen_parameter("emergencystretch").known()?;
            Some([m.int_parameter("pretolerance")?, m.int_parameter("tolerance")?, emergency])
        })(),
    });
    // what the list holds before the first character: the indent box, or nothing. A space set as a
    // character first (tagging's fake spaces) may stand before the indent box: then not known.
    let mut margin = || {
        let [width, reach] = m.line_shape();
        let left = m.glue_natural("leftskip").known()?;
        Some(crate::engine::mode::Dim::exact(reach.known()? - width.known()? + left))
    };
    let margin = if starts { margin().unwrap_or(crate::engine::mode::Dim::ANY) } else { crate::engine::mode::Dim::ANY };
    let indent =
        (starts && !mathematical && !c.is_whitespace() && c != '\u{2423}').then(|| crate::analysis::facts::Indent {
            lead: m.natural.map_or(crate::engine::mode::Dim::ANY, |n| n.along),
            parindent: m.dimen_parameter("parindent").known(),
            margin,
        });
    let text = &mut *m.out.facts.text;
    if let Some(skip) = skip {
        text.skips.push((text.at.len() as u32, skip));
    }
    if let Some(indent) = indent {
        text.indents.push((text.at.len() as u32, indent));
    }
    if let Some(shape) = shape {
        text.shapes.push((text.at.len() as u32, shape));
    }
    if let Some(code) = code.and_then(|v| u16::try_from(v).ok()) {
        text.math.push((text.at.len() as u32, code));
    }
    let side_by_side = text
        .at
        .last()
        .is_some_and(|last| (last.span.file, last.span.line, last.span.col + 1) == (span.file, span.line, span.col));
    let broken = std::mem::take(&mut m.text_broken) || !side_by_side;
    if let Some(cd) = first.filter(|_| !certain) {
        text.arms.push((text.at.len() as u32, cd.on, cd.arm));
    }
    let apart = std::mem::take(&mut m.text_apart);
    text.chars.push(c);
    text.at.push(crate::analysis::facts::Spot { span, font_state, modes: m.mode, broken, apart, certain });
    text.site.push(site);
    // a script of one character ends with it
    if m.script_pending.take().is_some() && m.mode.within(crate::engine::mode::Modes::ANY_MATH) {
        align(m, crate::analysis::facts::Align::ScriptEnd);
    }
}

#[cfg(test)]
mod set_color_tests {
    use super::set_color;

    #[test]
    fn a_drivers_operators_name_the_color() {
        let spelled = |ops: &str| set_color(ops).map(|c| format!("{} {}", c.model.as_str(), c.spell()));
        assert_eq!(spelled("1 0 0 rg 1 0 0 RG").as_deref(), Some("rgb 1,0,0"));
        assert_eq!(spelled("0.5 g 0.5 G").as_deref(), Some("gray 0.5"));
        assert_eq!(spelled("0 0 0 1 k 0 0 0 1 K").as_deref(), Some("cmyk 0,0,0,1"));
        assert_eq!(spelled("rgb 1 0 0").as_deref(), Some("rgb 1,0,0"));
        assert_eq!(spelled("gray 1").as_deref(), Some("gray 1"));
        assert_eq!(spelled("1 0 0 rg 0 1 0 RG"), None);
        assert_eq!(spelled("1 0 rg 1 0 RG"), None);
        assert_eq!(spelled("red"), None);
        assert_eq!(spelled(""), None);
    }
}

#[cfg(test)]
mod tests {
    use super::{keys_in, within};

    #[test]
    fn a_key_is_found_among_many_as_it_is_alone() {
        let names = ["r@fig:a", "b@k ", "r@tab:a", "fig:a", "xfig:a", "fig:ab", "cite.äb", "", "@"];
        for key in ["fig:a", "k", "a", "äb", "r", "@", "", "missing"] {
            for name in names {
                let alone = within(name, [&key]).is_some();
                let many = ["other", key].into_iter().collect();
                assert_eq!(keys_in(name, &many).next(), alone.then_some(key), "{key} in {name}");
            }
        }
        assert!(within("r@fig:a", [&"fig:a"]).is_some());
        assert!(within("xfig:a", [&"fig:a"]).is_none());
    }
}
