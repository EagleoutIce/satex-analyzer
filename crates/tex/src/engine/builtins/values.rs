use crate::engine::engines::{Checked, Engine, MathCodes};

const MATH_SLOT_MASK: i64 = 0x1f_ffff;
const MATH_SLOT_MAX: i64 = 0x10_ffff;
const MATH_ACTIVE: i64 = 0x1f_ffff;
const MATH_CLASSIC_ACTIVE: i64 = 0x8000;
const MATH_CLASS_UNIT: i64 = MATH_SLOT_MASK + 1;
const MATH_FAMILY_UNIT: i64 = MATH_CLASS_UNIT * 8;

/// XeTeX keeps a math code as written. LuaTeX recomposes it (LuaTeX manual, "Math"), dividing
/// towards zero, so `-2147483647` becomes `-2145386495`.
fn recompose_math_code(code: i64, engine: Engine) -> i64 {
    if engine.props().math_codes != MathCodes::Luatex {
        return code;
    }
    let (family, class) = (code / MATH_FAMILY_UNIT, code / MATH_CLASS_UNIT % 8);
    family * MATH_FAMILY_UNIT + class * MATH_CLASS_UNIT + (code & MATH_SLOT_MASK)
}

pub fn pack_math_code(code: i64, engine: Engine) -> i64 {
    if engine.props().math_codes == MathCodes::Tex {
        return code;
    }
    if engine.props().math_codes == MathCodes::Xetex && code == MATH_CLASSIC_ACTIVE {
        return MATH_ACTIVE;
    }
    ((code >> 8) & 0xf) << 24 | (code >> 12) << 21 | (code & 0xff)
}

pub fn math_code_is_active(code: i64, engine: Engine) -> bool {
    code == pack_math_code(MATH_CLASSIC_ACTIVE, engine)
}

pub fn split_math_code(code: i64, engine: Engine) -> (i64, i64, i64) {
    let slot = code & MATH_SLOT_MASK;
    if engine.props().math_codes != MathCodes::Luatex {
        return (code >> 21 & 7, code >> 24 & 0xff, slot);
    }
    let rest = code / MATH_CLASS_UNIT;
    (rest & 7, rest >> 3 & 0xff, slot)
}

pub fn read_math_code(code: i64, engine: Engine) -> i64 {
    if engine.props().math_codes != MathCodes::Xetex {
        return code;
    }
    if code == MATH_ACTIVE {
        return MATH_CLASSIC_ACTIVE;
    }
    let (family, class, slot) = ((code >> 24) & 0xff, (code >> 21) & 7, code & MATH_SLOT_MASK);
    if family > 0xf || slot > 0xff { 0 } else { class << 12 | family << 8 | slot }
}

/// Every [`limit`] entry was measured with `\showthe` on a real engine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Limit {
    Range { start: i64, lo: i64, hi: i64, bad: Option<i64> },
    Fixed(i64),
    MathCode { engine: Engine },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Taken {
    Yes,
    Recomposed(i64),
    Old,
    Instead(i64),
}

impl Limit {
    pub fn start(self) -> Option<i64> {
        match self {
            Limit::Range { start, .. } => Some(start),
            Limit::Fixed(value) => Some(value),
            Limit::MathCode { .. } => None,
        }
    }

    pub fn take(self, value: i64) -> Taken {
        match self {
            Limit::Range { lo, hi, bad, .. } => match bad {
                _ if (lo..=hi).contains(&value) => Taken::Yes,
                Some(bad) => Taken::Instead(bad),
                None => Taken::Old,
            },
            Limit::Fixed(_) => Taken::Old,
            Limit::MathCode { engine } => {
                let active = engine.props().math_codes == MathCodes::Xetex;
                let slot = value & MATH_SLOT_MASK;
                if slot <= MATH_SLOT_MAX || (active && value == MATH_ACTIVE) {
                    let stored = recompose_math_code(value, engine);
                    if stored == value { Taken::Yes } else { Taken::Recomposed(stored) }
                } else if active && slot == MATH_ACTIVE {
                    Taken::Instead(MATH_ACTIVE)
                } else {
                    Taken::Instead(0)
                }
            }
        }
    }

    pub fn reach(self) -> (i64, i64) {
        match self {
            Limit::Range { lo, hi, .. } => (lo, hi),
            Limit::Fixed(value) => (value, value),
            Limit::MathCode { .. } => (crate::engine::value::WORD_MIN, crate::engine::value::WORD_MAX),
        }
    }

    /// Worded as `assign_char_code` words the same shape.
    pub fn refusal(self, name: &str, value: i64) -> String {
        match self {
            Limit::Range { lo, hi, bad, .. } => {
                let after = match bad {
                    Some(bad) => format!("{bad} is used"),
                    None => "the old value is kept".into(),
                };
                format!("invalid value ({value}) for \\{name}, which takes {lo}..{hi}. {after}")
            }
            Limit::Fixed(reads) => format!("\\{name} is read-only and reads {reads}. This assignment does nothing"),
            Limit::MathCode { .. } => {
                let stored = match self.take(value) {
                    Taken::Instead(stored) => stored,
                    _ => 0,
                };
                format!("invalid math code ({value}) for \\{name}, {stored} is used")
            }
        }
    }
}

pub fn limit(name: &str, engine: Engine, math_modes_assignable: bool) -> Option<Limit> {
    Some(match engine.entry(name)?.checked? {
        Checked::Range { start, lo, hi, bad } => Limit::Range { start, lo, hi, bad },
        Checked::FixedMode(reads) if !math_modes_assignable => Limit::Fixed(reads),
        Checked::FixedMode(_) => return None,
        Checked::MathCode => Limit::MathCode { engine },
    })
}

pub fn initial(name: &str, engine: Engine) -> Option<i64> {
    engine.entry(name)?.start
}

pub(crate) const INCH: i64 = 4_736_287;

pub const IGNORE_DEPTH: i64 = -1000 * crate::engine::value::UNIT;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Owned {
    List { modes: crate::engine::mode::Modes, fresh: i64 },
    PageSoFar { empty: i64 },
}

pub fn owned(name: &str) -> Option<Owned> {
    use crate::engine::mode::Modes;
    Some(match name {
        "spacefactor" => Owned::List { modes: Modes::ANY_HORIZONTAL, fresh: 1000 },
        "prevdepth" => Owned::List { modes: Modes::ANY_VERTICAL, fresh: IGNORE_DEPTH },
        "pagegoal" => Owned::PageSoFar { empty: crate::engine::value::MAX_DIMEN },
        _ if PAGE_SO_FAR.contains(&name) => Owned::PageSoFar { empty: 0 },
        _ => return None,
    })
}

pub fn always_global(name: &str) -> bool {
    matches!(owned(name), Some(Owned::PageSoFar { .. }))
        || matches!(name, "prevgraf" | "deadcycles" | "insertpenalties" | "interactionmode")
}

pub const PAGE_SO_FAR: [&str; 8] = [
    "pagegoal",
    "pagetotal",
    "pagestretch",
    "pagefilstretch",
    "pagefillstretch",
    "pagefilllstretch",
    "pageshrink",
    "pagedepth",
];

pub fn is_expl3_name(name: &str) -> bool {
    name.contains(':') || name.starts_with("q_") || name.starts_with("s__")
}
