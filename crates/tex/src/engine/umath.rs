//! LuaTeX's math parameters (LuaTeX manual, "Math parameters"; texmath.h, mlist.c
//! `fixup_math_parameters`): `\Umath⟨name⟩⟨style⟩`, the dimensions a formula is set with, per
//! style. A math font given to a family snapshots its own into them, an assignment replaces one,
//! both inside the group. The other engines read the same values off the fonts of families 2 and
//! 3 as they set a formula (tex.web §§ 700-701): [`Machine::math_param`] answers for both.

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

pub const CLASSES: [&str; 8] = ["ord", "op", "bin", "rel", "open", "close", "punct", "inner"];

/// The parameter of the glue between atoms of types `left` and `right`.
pub fn spacing(left: u8, right: u8) -> u8 {
    MathParam::ALL.len() as u8 + 8 * left + right
}

/// Every parameter's control sequence, with its number.
pub fn names() -> impl Iterator<Item = (String, u8)> {
    let pairs = CLASSES.iter().flat_map(|l| CLASSES.iter().map(move |r| format!("{l}{r}spacing")));
    let all = MathParam::ALL.iter().map(|p| p.as_str().to_string()).chain(pairs);
    all.enumerate().map(|(k, n)| (format!("Umath{n}"), k as u8))
}

/// Where a font of family 2 (`Sy`, `X`, …) or 3 (`Ex`, `Rule`) has the value, for the display
/// styles and the others (mlist.c `fixup_math_parameters`, tex.web §§ 737-759).
#[derive(Clone, Copy, PartialEq)]
pub enum Tfm {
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
pub enum Ot {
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
    pub fn sources(self) -> (Tfm, Ot) {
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
