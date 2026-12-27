use crate::engine::engines::{Checked, Engine, MathCodes};

/// The character a packed math code carries, in its low 21 bits (XeTeX
/// reference, "Math"; LuaTeX manual, "Math").
const MATH_SLOT_MASK: i64 = 0x1f_ffff;
/// The highest character a packed math code may carry.
const MATH_SLOT_MAX: i64 = 0x10_ffff;
/// XeTeX's active marker, which is a math code of its own.
const MATH_ACTIVE: i64 = 0x1f_ffff;
/// tex.web § 1232: `"8000` is TeX82's active math code.
const MATH_CLASSIC_ACTIVE: i64 = 0x8000;
/// The place a packed math code's class sits at, just above the character.
const MATH_CLASS_UNIT: i64 = MATH_SLOT_MASK + 1;
/// The place its family sits at, just above the three class bits.
const MATH_FAMILY_UNIT: i64 = MATH_CLASS_UNIT * 8;

/// What an engine stores for an assigned math code. XeTeX keeps it as written. LuaTeX
/// splits it into family, class and character and recomposes it (LuaTeX manual, "Math"),
/// dividing towards zero, so a negative code comes back changed: `-2147483647` becomes
/// `-2145386495`. Non-negative codes are unchanged under either engine.
fn recompose_math_code(code: i64, engine: Engine) -> i64 {
    if engine.props().math_codes != MathCodes::Luatex {
        return code;
    }
    let (family, class) = (code / MATH_FAMILY_UNIT, code / MATH_CLASS_UNIT % 8);
    family * MATH_FAMILY_UNIT + class * MATH_CLASS_UNIT + (code & MATH_SLOT_MASK)
}

/// XeTeX and LuaTeX keep one math code per character, packed as family, class and
/// character (XeTeX reference; LuaTeX manual, "Math"). TeX82's fifteen-bit code is packed on the way in.
pub fn pack_math_code(code: i64, engine: Engine) -> i64 {
    if engine.props().math_codes == MathCodes::Tex {
        return code;
    }
    // XeTeX keeps the active math code as a marker of its own, while LuaTeX
    // packs it like any other, as class 8.
    if engine.props().math_codes == MathCodes::Xetex && code == MATH_CLASSIC_ACTIVE {
        return MATH_ACTIVE;
    }
    ((code >> 8) & 0xf) << 24 | (code >> 12) << 21 | (code & 0xff)
}

/// Whether a stored math code is the active one (tex.web § 1151).
pub fn math_code_is_active(code: i64, engine: Engine) -> bool {
    code == pack_math_code(MATH_CLASSIC_ACTIVE, engine)
}

/// The class, family and character `\meaning` shows for a packed math code. XeTeX
/// takes the three as bits. LuaTeX divides towards zero, so a negative code shows a
/// class one above its bits: `-14680063` is `"2"FF"000001`, not `"1"FF"000001` (measured on TeX Live 2026).
pub fn split_math_code(code: i64, engine: Engine) -> (i64, i64, i64) {
    let slot = code & MATH_SLOT_MASK;
    if engine.props().math_codes != MathCodes::Luatex {
        return (code >> 21 & 7, code >> 24 & 0xff, slot);
    }
    let rest = code / MATH_CLASS_UNIT;
    (rest & 7, rest >> 3 & 0xff, slot)
}

/// What `\the\mathcode` gives for a packed code. XeTeX reads it as TeX82's and gives 0
/// where it does not fit ("Extended mathchar used as mathchar"); LuaTeX hands the packed code over as it stands.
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

/// What an engine does with a refused value, and what a read gives before anything
/// is assigned. Every [`limit`] entry was measured with `\showthe` on a real engine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Limit {
    /// The parameter takes `lo..=hi` and starts at `start`. Anything else is an error,
    /// after which `bad` is stored, or the old value stays without one (tex.web §§ 1243, 1244).
    Range { start: i64, lo: i64, hi: i64, bad: Option<i64> },
    /// The parameter is read-only: a write is accepted and ignored, and a
    /// read always gives this value (LuaTeX manual, "Math").
    Fixed(i64),
    /// A packed math code: the engine decides what it refuses and stores. An invalid
    /// one is an error; the recovery is XeTeX's active marker if the low bits ask for it, else zero.
    MathCode { engine: Engine },
}

/// What an engine does with one assigned value.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Taken {
    /// Stored as it is.
    Yes,
    /// Taken without an error, but stored as this: the engine split the
    /// value into fields and put them back together, or replaced a value
    /// it does not take.
    Recomposed(i64),
    /// Refused, and the old value stays.
    Old,
    /// Refused, and this value is stored instead.
    Instead(i64),
}

impl Limit {
    /// What a read gives before any assignment, if the parameter has its own. A code table's default is per character.
    pub fn start(self) -> Option<i64> {
        match self {
            Limit::Range { start, .. } => Some(start),
            Limit::Fixed(value) => Some(value),
            Limit::MathCode { .. } => None,
        }
    }

    /// What the engine does with `value`.
    pub fn take(self, value: i64) -> Taken {
        match self {
            Limit::Range { lo, hi, bad, .. } => match bad {
                _ if (lo..=hi).contains(&value) => Taken::Yes,
                Some(bad) => Taken::Instead(bad),
                None => Taken::Old,
            },
            Limit::Fixed(_) => Taken::Old,
            // Both engines check only the low 21 bits, so a negative value whose
            // character fits is taken. XeTeX falls back to its marker `0x1FFFFF`; LuaTeX to zero.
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

    /// Every value the parameter can hold. An assignment satex cannot pin down joins the old value.
    pub fn reach(self) -> (i64, i64) {
        match self {
            Limit::Range { lo, hi, .. } => (lo, hi),
            Limit::Fixed(value) => (value, value),
            Limit::MathCode { .. } => (crate::engine::value::WORD_MIN, crate::engine::value::WORD_MAX),
        }
    }

    /// Why the engine refused `value`, in the words `assign_char_code` uses
    /// for the same shape.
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

/// What `engine` checks of a parameter's value, from its entry. `math_modes_assignable`: the release still
/// takes LuaTeX's read-only math modes as integer parameters.
pub fn limit(name: &str, engine: Engine, math_modes_assignable: bool) -> Option<Limit> {
    Some(match engine.entry(name)?.checked? {
        Checked::Range { start, lo, hi, bad } => Limit::Range { start, lo, hi, bad },
        Checked::FixedMode(reads) if !math_modes_assignable => Limit::Fixed(reads),
        Checked::FixedMode(_) => return None,
        Checked::MathCode => Limit::MathCode { engine },
    })
}

/// Where `engine`'s INITEX starts a non-zero integer or dimension parameter (dimensions in sp),
/// beyond the TeX82 ones `Machine` sets (tex.web § 240) and [`limit`]'s starts.
pub fn initial(name: &str, engine: Engine) -> Option<i64> {
    engine.entry(name)?.start
}

/// The DVI and LuaTeX page origin: one inch in sp.
pub(crate) const INCH: i64 = 4_736_287;

/// tex.web § 212 (`ignore_depth`): what `\prevdepth` is on a vertical list
/// that has nothing on it yet, which is below any real depth, so the first
/// box takes no interline glue.
pub const IGNORE_DEPTH: i64 = -1000 * crate::engine::value::UNIT;

/// A quantity kept outside the parameter table: the current list's, or the page
/// builder's. Reading or writing one without its owner is an error, so no assigned value answers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Owned {
    /// The current list's, usable only in one of `modes` (tex.web §§ 418, 1243). Elsewhere
    /// a read gives zero ("Improper") and a write is `report_illegal_case`, scanning nothing
    /// so `=⟨value⟩` stays in the input. A list starts at `fresh` (tex.web § 1083).
    List { modes: crate::engine::mode::Modes, fresh: i64 },
    /// The page builder's (tex.web §§ 982, 986). A write is an ordinary assignment, but
    /// while the page is empty the read gives this instead.
    PageSoFar { empty: i64 },
}

/// The quantities [`Owned`] covers.  Every engine has all of them: they are
/// TeX82's (tex.web §§ 982, 1243).
pub fn owned(name: &str) -> Option<Owned> {
    use crate::engine::mode::Modes;
    Some(match name {
        // tex.web § 418: `\spacefactor` is the horizontal list's and
        // `\prevdepth` the vertical list's.
        "spacefactor" => Owned::List { modes: Modes::ANY_HORIZONTAL, fresh: 1000 },
        "prevdepth" => Owned::List { modes: Modes::ANY_VERTICAL, fresh: IGNORE_DEPTH },
        // tex.web § 986 (`set_page_dimen`): while the page is empty
        // `\pagegoal` reads `\maxdimen` and the other seven read zero.
        "pagegoal" => Owned::PageSoFar { empty: crate::engine::value::MAX_DIMEN },
        _ if PAGE_SO_FAR.contains(&name) => Owned::PageSoFar { empty: 0 },
        _ => return None,
    })
}

/// tex.web §§ 1242-1246 (`alter_aux`, `alter_prev_graf`, `alter_page_so_far`,
/// `alter_integer`) and etex.ch's `\interactionmode`: quantities kept outside
/// the table of equivalents, so every assignment to them is global. A list's
/// own ([`Owned::List`]) leaves with its list instead, so the box group keeps it.
pub fn always_global(name: &str) -> bool {
    matches!(owned(name), Some(Owned::PageSoFar { .. }))
        || matches!(name, "prevgraf" | "deadcycles" | "insertpenalties" | "interactionmode")
}

/// tex.web § 982: the page builder's `page_so_far` array.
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

/// A name of the expl3 programming layer: a function (`\tl_set:Nn`) or one
/// of the quarks and scan marks (`\q_nil`, `\s__tl_stop`) that
/// `expl3-code.tex` defines.
pub fn is_expl3_name(name: &str) -> bool {
    name.contains(':') || name.starts_with("q_") || name.starts_with("s__")
}
