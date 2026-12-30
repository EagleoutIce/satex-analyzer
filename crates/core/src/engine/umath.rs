//! LuaTeX's `\Umath` parameters (LuaTeX manual, "Math parameters"). The other engines read the same values off the
//! fonts of families 2 and 3: [`Machine::math_param`] answers for both.

use crate::analysis::machine::Machine;
use crate::code::Code;
use crate::engine::builtins::{ModeCmd, Primitive};
use crate::engine::mode::{Dim, Last, Modes};
use crate::engine::scan::xn_over_d;
use crate::engine::tex::{RegKind, Span};
use crate::engine::value::{Glue, MAX_DIMEN, Scaled, Value};
pub use satex_tex::engine::umath::*;

pub(crate) fn level(p: u8) -> RegKind {
    match usize::from(p) {
        p if p == MathParam::DegreeRaise as usize => RegKind::Count,
        p if p < MathParam::ALL.len() => RegKind::Dimen,
        _ => RegKind::MuSkip,
    }
}

const UNSET: Scaled = MAX_DIMEN;

const STYLES: u8 = 8;

const TEXT: u8 = 2;

/// tex.web §§ 700-701
const SY_PARAMS: i64 = 22;

const EX_PARAMS: i64 = 13;

/// LuaTeX's style numbers: display 0, text 2, script 4, scriptscript 6, one more where cramped.
pub(crate) fn style_number(style: u8, display: bool) -> u8 {
    if display { style & 1 } else { style + TEXT }
}

fn size_of(style: u8) -> u8 {
    (style / 2).max(1) - 1
}

pub(crate) fn size_style(style: u8) -> u8 {
    (style & !1).max(TEXT)
}

impl Machine<'_> {
    pub(crate) fn math_param(&mut self, p: MathParam, style: u8) -> Option<Scaled> {
        let value = if self.out.plugins.engine.has_luatex() {
            self.math_param_value(p as u8, style)
        } else {
            self.tfm_math_param(p.sources().0, style)?
        };
        value.as_dimen().or(value.as_int()).filter(|&v| v != UNSET)
    }

    pub(crate) fn math_param_given(&mut self, p: MathParam, style: u8) -> bool {
        self.out.plugins.engine.has_luatex() && self.math_param_value(p as u8, style) != Value::Dimen(UNSET)
    }

    fn math_param_key(p: u8, style: u8) -> String {
        format!("umath.{p}.{style}")
    }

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

    pub(crate) fn scan_math_style(&mut self, span: Span) -> Option<u8> {
        let token = self.next_token()?;
        let meaning = token.cs().or_else(|| self.active_cs(token)).map(|sym| self.env.meaning(sym));
        match meaning.as_ref().map(|m| (m.prim(), m)) {
            Some((Some(Primitive::Mode(ModeCmd::MathStyle(code))), _)) => Some(code),
            Some((_, crate::engine::tex::Meaning::Unknown)) => None,
            _ => {
                self.unread(token);
                let text = "Missing math style, treated as \\displaystyle";
                self.diagnose(Code::MisusedCommand, span, text.into());
                Some(0)
            }
        }
    }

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
        if self.mode.meets(Modes::ANY_MATH) {
            *self.natural = None;
        }
    }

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
                (Tfm::Drop(_), 0) => 0..0,
                (Tfm::Drop(_), 1) => 0..4,
                (Tfm::Drop(_), _) => 4..STYLES,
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

    /// tex.web §§ 700-701, 737-759
    fn tfm_math_param(&mut self, rule: Tfm, style: u8) -> Option<Value> {
        let size = size_of(style);
        let display = style < TEXT;
        let by = self.size_font(size);
        let extension = self.formula_font(by, 3).is_some_and(|f| f != 0);
        let mut dimen = |family: i64, size: u8, k: u32| {
            let by = self.size_font(size);
            let font = self.formula_font(by, family)?;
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

    pub(crate) fn script_space(&mut self, style: u8) -> Dim {
        if self.out.plugins.engine.has_luatex() {
            match self.math_param_value(MathParam::SpaceAfterScript as u8, style) {
                Value::Dimen(UNSET) => {}
                value => return value.as_dimen().map_or(Dim::ANY, Dim::exact),
            }
        }
        self.formula_param("scriptspace", Self::dimen_parameter).unwrap_or(Dim::ANY)
    }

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
