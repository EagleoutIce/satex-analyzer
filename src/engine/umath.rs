//! LuaTeX's math parameters (LuaTeX manual, "Math parameters"; texmath.h, mlist.c
//! `fixup_math_parameters`): `\Umath⟨name⟩⟨style⟩`, the dimensions a formula is set with, per
//! style. A math font given to a family snapshots its own into them, an assignment replaces one,
//! both inside the group. The other engines read the same values off the fonts of families 2 and
//! 3 as they set a formula (tex.web §§ 700-701): [`Machine::math_param`] answers for both.

use crate::analysis::facts::Severity;
use crate::analysis::machine::Machine;
use crate::engine::builtins::{ModeCmd, Primitive};
use crate::engine::mode::{Dim, Last, Modes};
use crate::engine::scan::xn_over_d;
use crate::engine::tex::{RegKind, Span};
use crate::engine::value::{Glue, MAX_DIMEN, Scaled, Value};

named_enum! {
    /// A math parameter, in the engine's order. Those that space two atoms follow ([`spacing`]).
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum MathParam {
        Quad => "quad",
        Axis => "axis",
        OperatorSize => "operatorsize",
        OverbarKern => "overbarkern",
        OverbarRule => "overbarrule",
        OverbarVgap => "overbarvgap",
        UnderbarKern => "underbarkern",
        UnderbarRule => "underbarrule",
        UnderbarVgap => "underbarvgap",
        RadicalKern => "radicalkern",
        RadicalRule => "radicalrule",
        RadicalVgap => "radicalvgap",
        DegreeBefore => "radicaldegreebefore",
        DegreeAfter => "radicaldegreeafter",
        DegreeRaise => "radicaldegreeraise",
        StackVgap => "stackvgap",
        StackNumUp => "stacknumup",
        StackDenomDown => "stackdenomdown",
        FractionRule => "fractionrule",
        FractionNumVgap => "fractionnumvgap",
        FractionNumUp => "fractionnumup",
        FractionDenomVgap => "fractiondenomvgap",
        FractionDenomDown => "fractiondenomdown",
        FractionDelSize => "fractiondelsize",
        SkewedHgap => "skewedfractionhgap",
        SkewedVgap => "skewedfractionvgap",
        LimitAboveVgap => "limitabovevgap",
        LimitAboveBgap => "limitabovebgap",
        LimitAboveKern => "limitabovekern",
        LimitBelowVgap => "limitbelowvgap",
        LimitBelowBgap => "limitbelowbgap",
        LimitBelowKern => "limitbelowkern",
        NoLimitSub => "nolimitsubfactor",
        NoLimitSup => "nolimitsupfactor",
        UnderDelimiterVgap => "underdelimitervgap",
        UnderDelimiterBgap => "underdelimiterbgap",
        OverDelimiterVgap => "overdelimitervgap",
        OverDelimiterBgap => "overdelimiterbgap",
        SubShiftDrop => "subshiftdrop",
        SupShiftDrop => "supshiftdrop",
        SubShiftDown => "subshiftdown",
        SubSupShiftDown => "subsupshiftdown",
        SubTopMax => "subtopmax",
        SupShiftUp => "supshiftup",
        SupBottomMin => "supbottommin",
        SupSubBottomMax => "supsubbottommax",
        SubSupVgap => "subsupvgap",
        SpaceAfterScript => "spaceafterscript",
        ConnectorOverlapMin => "connectoroverlapmin",
    }
}

const CLASSES: [&str; 8] = ["ord", "op", "bin", "rel", "open", "close", "punct", "inner"];

/// The parameter of the glue between atoms of types `left` and `right`.
fn spacing(left: u8, right: u8) -> u8 {
    MathParam::ALL.len() as u8 + 8 * left + right
}

/// Every parameter's control sequence, with its number.
pub(crate) fn names() -> impl Iterator<Item = (String, u8)> {
    let pairs = CLASSES.iter().flat_map(|l| CLASSES.iter().map(move |r| format!("{l}{r}spacing")));
    let all = MathParam::ALL.iter().map(|p| p.as_str().to_string()).chain(pairs);
    all.enumerate().map(|(k, n)| (format!("Umath{n}"), k as u8))
}

/// The level of parameter `p` as an internal quantity.
pub(crate) fn level(p: u8) -> RegKind {
    match usize::from(p) {
        p if p == MathParam::DegreeRaise as usize => RegKind::Count,
        p if p < MathParam::ALL.len() => RegKind::Dimen,
        _ => RegKind::MuSkip,
    }
}

/// What a parameter no font and no assignment set reads as (texmath.h
/// `undefined_math_parameter`).
const UNSET: Scaled = MAX_DIMEN;
const STYLES: u8 = 8;
const TEXT: u8 = 2;
/// How many parameters make an old math font of family 2 and 3 (tex.web §§ 700-701).
const SY_PARAMS: i64 = 22;
const EX_PARAMS: i64 = 13;

/// Where a font of family 2 (`Sy`, `X`, …) or 3 (`Ex`, `Rule`) has the value, for the display
/// styles and the others (mlist.c `fixup_math_parameters`, tex.web §§ 737-759).
#[derive(Clone, Copy, PartialEq)]
enum Tfm {
    Sy(u32, u32),
    Ex(u32),
    /// So many quarters of the default rule thickness.
    Rule(i64, i64),
    /// So many times the x-height over so many.
    X(i64, i64),
    /// So many eighteenths of the quad.
    Mu(i64),
    /// `sup1` in display style, `sup3` where cramped, else `sup2`.
    Sup,
    /// Of the script's font (tex.web § 756).
    Drop(u32),
    /// The rule's thickness and a quarter of the x-height in display style, else of itself.
    RadicalGap,
    Raise,
    SyZero,
    ExZero,
    Unset,
}

/// Where an OpenType font has it: `MATH` constants, by their place in
/// [`crate::engine::otf::CharMap::math`].
#[derive(Clone, Copy)]
enum Ot {
    Const(usize, usize),
    /// In the display styles alone.
    Display(usize),
    Percent(usize),
    /// Hundredths of the size, which luaotfload gives.
    Size(i64, i64),
    Overlap,
    Zero,
    Unset,
}

impl MathParam {
    fn sources(self) -> (Tfm, Ot) {
        use MathParam as P;
        let same = |k| Ot::Const(k, k);
        match self {
            P::Quad => (Tfm::Sy(6, 6), Ot::Size(100, 100)),
            P::Axis => (Tfm::Sy(22, 22), same(5)),
            P::OperatorSize => (Tfm::Unset, Ot::Display(3)),
            P::OverbarKern => (Tfm::Rule(4, 4), same(45)),
            P::OverbarRule => (Tfm::Rule(4, 4), same(44)),
            P::OverbarVgap => (Tfm::Rule(12, 12), same(43)),
            P::UnderbarKern => (Tfm::Rule(4, 4), same(48)),
            P::UnderbarRule => (Tfm::Rule(4, 4), same(47)),
            P::UnderbarVgap => (Tfm::Rule(12, 12), same(46)),
            P::RadicalKern => (Tfm::Rule(4, 4), same(52)),
            P::RadicalRule => (Tfm::Unset, same(51)),
            P::RadicalVgap => (Tfm::RadicalGap, Ot::Const(50, 49)),
            P::DegreeBefore => (Tfm::Mu(5), same(53)),
            P::DegreeAfter => (Tfm::Mu(-10), same(54)),
            P::DegreeRaise => (Tfm::Raise, Ot::Percent(55)),
            P::StackVgap => (Tfm::Rule(28, 12), Ot::Const(27, 26)),
            P::StackNumUp => (Tfm::Sy(8, 10), Ot::Const(23, 22)),
            P::StackDenomDown => (Tfm::Sy(11, 12), Ot::Const(25, 24)),
            P::FractionRule => (Tfm::Rule(4, 4), same(38)),
            P::FractionNumVgap => (Tfm::Rule(12, 4), Ot::Const(37, 36)),
            P::FractionNumUp => (Tfm::Sy(8, 9), Ot::Const(33, 32)),
            P::FractionDenomVgap => (Tfm::Rule(12, 4), Ot::Const(40, 39)),
            P::FractionDenomDown => (Tfm::Sy(11, 12), Ot::Const(35, 34)),
            P::FractionDelSize => (Tfm::Sy(20, 21), Ot::Size(240, 101)),
            P::SkewedHgap => (Tfm::SyZero, same(41)),
            P::SkewedVgap => (Tfm::SyZero, same(42)),
            P::LimitAboveVgap => (Tfm::Ex(9), same(18)),
            P::LimitAboveBgap => (Tfm::Ex(11), same(19)),
            P::LimitAboveKern | P::LimitBelowKern => (Tfm::Ex(13), Ot::Zero),
            P::LimitBelowVgap => (Tfm::Ex(10), same(20)),
            P::LimitBelowBgap => (Tfm::Ex(12), same(21)),
            P::NoLimitSub | P::NoLimitSup => (Tfm::Unset, Ot::Unset),
            P::UnderDelimiterVgap => (Tfm::Ex(10), same(30)),
            P::UnderDelimiterBgap => (Tfm::Ex(12), same(29)),
            P::OverDelimiterVgap => (Tfm::Ex(9), same(31)),
            P::OverDelimiterBgap => (Tfm::Ex(11), same(28)),
            P::SubShiftDrop => (Tfm::Drop(19), same(10)),
            P::SupShiftDrop => (Tfm::Drop(18), same(14)),
            P::SubShiftDown => (Tfm::Sy(16, 16), same(8)),
            P::SubSupShiftDown => (Tfm::Sy(17, 17), same(8)),
            P::SubTopMax => (Tfm::X(4, 5), same(9)),
            P::SupShiftUp => (Tfm::Sup, Ot::Const(11, 11)),
            P::SupBottomMin => (Tfm::X(1, 4), same(13)),
            P::SupSubBottomMax => (Tfm::X(4, 5), same(16)),
            P::SubSupVgap => (Tfm::Rule(16, 16), same(15)),
            P::SpaceAfterScript => (Tfm::Unset, same(17)),
            P::ConnectorOverlapMin => (Tfm::ExZero, Ot::Overlap),
        }
    }
}

/// LuaTeX's number of a style: display 0, text 2, script 4, scriptscript 6, one more where
/// cramped. [`crate::engine::mode::Natural`] counts from text style, `display` apart.
pub(crate) fn style_number(style: u8, display: bool) -> u8 {
    if display { style & 1 } else { style + TEXT }
}

/// The math size of style `style` (0 text, 1 script, 2 scriptscript).
fn size_of(style: u8) -> u8 {
    (style / 2).max(1) - 1
}

/// The plain style of the size of `style`: text, script or scriptscript.
pub(crate) fn size_style(style: u8) -> u8 {
    (style & !1).max(TEXT)
}

impl Machine<'_> {
    /// Parameter `p` in `style`, as a formula is set with it. `None`: not known, or an unset one,
    /// for which the engine falls back.
    pub(crate) fn math_param(&mut self, p: MathParam, style: u8) -> Option<Scaled> {
        let value = if self.out.plugins.engine.has_luatex() {
            self.math_param_value(p as u8, style)
        } else {
            self.tfm_math_param(p.sources().0, style)?
        };
        value.as_dimen().or(value.as_int()).filter(|&v| v != UNSET)
    }

    /// Whether a parameter old math fonts leave unset has a value, known or not.
    pub(crate) fn math_param_given(&mut self, p: MathParam, style: u8) -> bool {
        self.out.plugins.engine.has_luatex() && self.math_param_value(p as u8, style) != Value::Dimen(UNSET)
    }

    fn math_param_key(p: u8, style: u8) -> String {
        format!("umath.{p}.{style}")
    }

    /// What `\Umath…⟨style⟩` reads.
    pub(crate) fn math_param_value(&mut self, p: u8, style: u8) -> Value {
        if self.engine_unpinned("umath.") {
            return Value::Unknown;
        }
        let sym = self.engine_sym_fmt(format_args!("umath.{p}.{style}"));
        if let Some(b) = self.env.get(sym) {
            return b.value.clone();
        }
        match level(p) {
            RegKind::Count => Value::Int(UNSET),
            RegKind::Dimen => Value::Dimen(UNSET),
            _ => {
                let pair = p - MathParam::ALL.len() as u8;
                match Self::space_name(pair / 8, pair % 8, size_of(style) > 0) {
                    Some(name) => {
                        let sym = self.intern(name);
                        self.env.value(sym)
                    }
                    None => Value::MuGlue(Glue::default()),
                }
            }
        }
    }

    /// The glue between atoms of types `left` and `right` in `style`: `None` for none at all.
    pub(crate) fn atom_space(&mut self, left: u8, right: u8, style: u8) -> Option<Value> {
        if self.out.plugins.engine.has_luatex() {
            let value = self.math_param_value(spacing(left, right), style);
            return Some(value).filter(|v| *v != Value::MuGlue(Glue::default()));
        }
        let name = Self::space_name(left, right, size_of(style) > 0)?;
        let read = |m: &mut Self, name: &str| {
            let sym = m.intern(name);
            m.env.value(sym)
        };
        Some(self.formula_param(name, read).unwrap_or(Value::Unknown))
    }

    /// `\displaystyle` and its kin, read without expansion (scanning.c `scan_math_style`);
    /// `None` where the token may be one of several.
    pub(crate) fn scan_math_style(&mut self, span: Span) -> Option<u8> {
        let token = self.next_token()?;
        let meaning = token.cs().or_else(|| self.active_cs(token)).map(|sym| self.env.meaning(sym));
        match meaning.as_ref().map(|m| (m.prim(), m)) {
            Some((Some(Primitive::Mode(ModeCmd::MathStyle(code))), _)) => Some(code),
            Some((_, crate::engine::tex::Meaning::Unknown)) => None,
            _ => {
                self.unread(token);
                let text = "Missing math style, treated as \\displaystyle";
                self.diagnose(Severity::Warning, "misused-command", span, text.into());
                Some(0)
            }
        }
    }

    /// `\Umath…⟨style⟩⟨optional =⟩⟨dimension, number or muglue⟩`.
    pub(crate) fn assign_math_param(&mut self, p: u8, span: Span) {
        let style = self.scan_math_style(span);
        self.scan_optional_equals();
        let value = match level(p) {
            RegKind::Count => self.scan_int().map(Value::Int),
            RegKind::Dimen => self.scan_dimen().map(Value::Dimen),
            _ => self.scan_glue_spec(true).map(|g| g.value(true)),
        };
        let global = self.take_global();
        match style {
            Some(s) => self.set_engine(&Self::math_param_key(p, s), value.unwrap_or(Value::Unknown), global),
            None => self.weaken_engine("umath.", global),
        }
        // A formula is set as it ends, with what holds then: its atoms so far used the old value.
        if self.mode.meets(Modes::ANY_MATH) {
            *self.natural = None;
        }
    }

    /// `\textfont`, `\scriptfont` or `\scriptscriptfont` (`size` 0 to 2) gave `family` a font:
    /// a math font's dimensions become the parameters of the size's styles
    /// (mlist.c `fixup_math_parameters`).
    pub(crate) fn fixup_math_params(&mut self, size: u8, family: Option<i64>, font: Option<u32>, global: bool) {
        let (Some(family), Some(font)) = (family, font) else { return self.weaken_engine("umath.", global) };
        let styles = if size == 0 { 0..4 } else { 2 * size + TEXT..2 * size + TEXT + 2 };
        let Some(map) = self.opentype_math(font) else { return self.weaken_engine("umath.", global) };
        if let Some(map) = map {
            let Some(at) = self.font_size(font) else { return self.weaken_engine("umath.", global) };
            let scaled = |v: i64| (v as f64 * (at as f64 / f64::from(map.units_per_em))).round() as Scaled;
            let constant = |k: usize| map.math.as_ref().and_then(|m| m.get(k)).map(|&v| i64::from(v));
            for &p in MathParam::ALL {
                for style in styles.clone() {
                    let pick = |d, t| if style < TEXT { d } else { t };
                    let value = match p.sources().1 {
                        Ot::Const(11, _) => constant(11 + usize::from(style & 1)).map(scaled),
                        Ot::Const(d, t) => constant(pick(d, t)).map(scaled),
                        Ot::Display(_) if style >= TEXT => continue,
                        Ot::Display(k) => constant(k).map(scaled),
                        Ot::Percent(k) => constant(k),
                        Ot::Size(d, t) => {
                            let hundredths = if style < TEXT { d } else { t };
                            Some((at as f64 * hundredths as f64 / 100.0).round() as Scaled)
                        }
                        Ot::Overlap => map.min_overlap.map(|v| scaled(i64::from(v))),
                        Ot::Zero => Some(0),
                        Ot::Unset => Some(UNSET),
                    };
                    self.store_math_param(p, style, value, global);
                }
            }
            return;
        }
        let needs = match family {
            2 => SY_PARAMS,
            3 => EX_PARAMS,
            _ => return,
        };
        match self.font_params(font) {
            Some(n) if n < needs => return,
            Some(_) => {}
            None => return self.weaken_engine("umath.", global),
        }
        for &p in MathParam::ALL {
            let rule = p.sources().0;
            let here = match rule {
                Tfm::Sy(..) | Tfm::X(..) | Tfm::Mu(_) | Tfm::Sup | Tfm::Drop(_) | Tfm::Raise | Tfm::SyZero => {
                    family == 2
                }
                Tfm::Ex(_) | Tfm::Rule(..) | Tfm::ExZero | Tfm::RadicalGap => family == 3,
                Tfm::Unset => false,
            };
            let styles = match (rule, size) {
                // The font below a size's gives the drops of that size's styles.
                (Tfm::Drop(_), 0) => 0..0,
                (Tfm::Drop(_), 1) => 0..4,
                (Tfm::Drop(_), _) => 4..STYLES,
                // "The display-size radical_vgap is done twice."
                (Tfm::RadicalGap, 0) if family == 2 => 0..TEXT,
                _ if !here => 0..0,
                _ => styles.clone(),
            };
            for style in styles.filter(|_| here || rule == Tfm::RadicalGap) {
                let value = self.tfm_math_param(rule, style).and_then(|v| v.as_dimen().or(v.as_int()));
                self.store_math_param(p, style, value, global);
            }
        }
    }

    fn store_math_param(&mut self, p: MathParam, style: u8, value: Option<Scaled>, global: bool) {
        let value = value.map_or(Value::Unknown, |v| match level(p as u8) {
            RegKind::Count => Value::Int(v),
            _ => Value::Dimen(v),
        });
        self.set_engine(&Self::math_param_key(p as u8, style), value, global);
    }

    /// The `MATH` table of a font luaotfload makes a math font: only one asked for with
    /// `script=math` is. `Some(None)`: none. `None`: not known.
    fn opentype_math(&mut self, font: u32) -> Option<Option<std::rc::Rc<crate::engine::otf::CharMap>>> {
        if !self.font_native(font)? {
            return Some(None);
        }
        let name = self.font_name(font)?;
        if !name.split([':', ';']).any(|f| f.trim() == "script=math") {
            return Some(None);
        }
        let map = self.native_charmap(font)?;
        Some(map.math.is_some().then_some(map))
    }

    /// The value by the fonts families 2 and 3 have now (tex.web §§ 700-701, 737-759).
    fn tfm_math_param(&mut self, rule: Tfm, style: u8) -> Option<Value> {
        let size = size_of(style);
        let display = style < TEXT;
        let by = self.size_font(size);
        // Without a family 3 LuaTeX reads past the null font's parameters.
        let extension = self.family_font(by, 3).is_some_and(|f| f != 0);
        let mut dimen = |family: i64, size: u8, k: u32| {
            let by = self.size_font(size);
            let font = self.family_font(by, family)?;
            self.font_dimen(font, k as usize)?.as_dimen()
        };
        Some(Value::Dimen(match rule {
            Tfm::Sy(d, t) => dimen(2, size, if display { d } else { t })?,
            Tfm::Ex(k) => dimen(3, size, k)?,
            Tfm::Rule(d, t) => dimen(3, size, 8)? * if display { d } else { t } / 4,
            Tfm::X(n, d) => (dimen(2, size, 5)? * n).abs() / d,
            Tfm::Mu(n) => xn_over_d(dimen(2, size, 6)?, n.abs(), 18).0 * n.signum(),
            Tfm::Sup => dimen(
                2,
                size,
                if style & 1 == 1 {
                    15
                } else if display {
                    13
                } else {
                    14
                },
            )?,
            Tfm::Drop(k) => dimen(2, (size + 1).min(2), k)?,
            Tfm::RadicalGap if !extension => return None,
            Tfm::RadicalGap => {
                let rule = dimen(3, size, 8)?;
                rule + if display { dimen(2, size, 5)? } else { rule }.abs() / 4
            }
            Tfm::Raise => 60,
            Tfm::SyZero | Tfm::ExZero => 0,
            Tfm::Unset => UNSET,
        }))
    }

    /// `\scriptspace`, in LuaTeX the `\Umathspaceafterscript` of the style: the first formula
    /// sets it to `\scriptspace` for good unless it was given (mlist.c
    /// `finalize_math_parameters`).
    pub(crate) fn script_space(&mut self, style: u8) -> Dim {
        if self.out.plugins.engine.has_luatex() {
            match self.math_param_value(MathParam::SpaceAfterScript as u8, style) {
                Value::Dimen(UNSET) => {}
                value => return value.as_dimen().map_or(Dim::ANY, Dim::exact),
            }
        }
        self.formula_param("scriptspace", Self::dimen_parameter).unwrap_or(Dim::ANY)
    }

    /// A formula that holds something ends: its own `\scriptspace` counts, before the group does.
    pub(crate) fn fix_script_space(&mut self) {
        let p = MathParam::SpaceAfterScript as u8;
        if !self.out.plugins.engine.has_luatex() || self.natural.is_some_and(|n| n.tail[0] == Last::Empty) {
            return;
        }
        if self.math_param_value(p, 0) != Value::Dimen(UNSET) {
            return;
        }
        let space = self.dimen_parameter("scriptspace").known().map_or(Value::Unknown, Value::Dimen);
        for style in 0..STYLES {
            self.set_engine(&Self::math_param_key(p, style), space.clone(), true);
        }
    }
}
