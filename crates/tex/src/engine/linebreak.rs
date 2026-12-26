//! TeX's line breaker (tex.web §§ 813-890, Knuth-Plass) for a paragraph with all items,
//! metrics and parameters known. Anything else keeps the line-count interval of [`crate::engine::mode`].

use crate::engine::value::{Glue, Scaled};

/// One item of a paragraph's horizontal list, as `line_break` reads it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Kp {
    /// A box, rule or character (`chr`: font and code; `lig`: letters, see [`lig_letter`]).
    Box {
        w: Scaled,
        h: Scaled,
        d: Scaled,
        chr: Option<(u32, u32)>,
        lig: u32,
        /// A line set by the breaker (§ 889): its natural width, which `\unhbox` adds.
        line: Option<Scaled>,
    },
    /// Width, stretch and shrink, each with its order.
    Glue {
        w: Scaled,
        st: Scaled,
        sto: u8,
        sh: Scaled,
        sho: u8,
    },
    /// `explicit` from `\kern` or `\/`, else a font kern.
    Kern {
        w: Scaled,
        explicit: bool,
    },
    Penalty(i64),
    /// It stays in its line, as a node of no size.
    Whatsit,
    /// An insert or adjust: it leaves its line or box with what it holds (§ 655), an adjust's list where recorded. That
    /// is a list of this arena, so a [`VList`] has none.
    Moved(Option<u32>),
    /// A discretionary: pre-break box (none after a `\hyphenchar`, § 1039), replaced item count
    /// (§ 145 `replace_count`), post-break box.
    Disc(Option<Dims>, u8, Option<Dims>),
    /// A mark of a class, its text by index into [`Arena::texts`] or a [`VList`] (§ 141).
    Mark(i64, u32),
}

impl Kp {
    pub fn glue(g: Glue) -> Kp {
        Kp::Glue { w: g.width, st: g.stretch.amount, sto: g.stretch.order, sh: g.shrink.amount, sho: g.shrink.order }
    }
    /// A box that is no character and no line of the breaker's.
    pub fn boxed(w: Scaled, h: Scaled, d: Scaled) -> Kp {
        Kp::Box { w, h, d, chr: None, lig: 0, line: None }
    }
    /// Width, height and depth of `items` set side by side.
    pub fn extent(items: &[Kp]) -> (Scaled, Scaled, Scaled) {
        items.iter().fold((0, 0, 0), |(w, h, d), k| match *k {
            Kp::Box { w: bw, h: bh, d: bd, .. } => (w + bw, h.max(bh), d.max(bd)),
            k => (w + k.width(), h, d),
        })
    }
    pub fn width(self) -> Scaled {
        match self {
            Kp::Box { w, .. } | Kp::Glue { w, .. } | Kp::Kern { w, .. } => w,
            _ => 0,
        }
    }
    /// § 148 `precedes_break`: glue after it is a breakpoint.
    pub fn non_discardable(self) -> bool {
        matches!(self, Kp::Box { .. } | Kp::Whatsit | Kp::Moved(_) | Kp::Disc(..) | Kp::Mark(..))
    }
    /// § 655: whether it leaves its line or box for the list around it.
    pub fn moves_out(self) -> bool {
        matches!(self, Kp::Moved(_) | Kp::Mark(..))
    }
}

/// A box's width, height and depth.
pub type Dims = (Scaled, Scaled, Scaled);

pub const INF_BAD: i64 = 10000;

/// tex.web § 157 `inf_penalty` and `eject_penalty`: never break, always break.
pub const INF_PENALTY: i64 = INF_BAD;

pub const EJECT_PENALTY: i64 = -INF_PENALTY;

/// A line's fitness class is not known.
pub const UNFIT: u8 = 4;

/// The parameters `line_break` reads (tex.web §§ 236-247), all known, with `\looseness` 0 and
/// `\lastlinefit` 0 or less. Other values are not followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Params {
    /// The width of every line (`\hsize`, or a uniform `\parshape`).
    pub width: Scaled,
    /// `\linepenalty`, `\adjdemerits`, `\doublehyphendemerits`,
    /// `\finalhyphendemerits`, `\hyphenpenalty`, `\exhyphenpenalty`.
    pub dem: [i64; 6],
    pub tolerance: i64,
    pub pretolerance: i64,
    pub uchyph: i64,
    pub emergency: Scaled,
    pub left: Glue,
    pub right: Glue,
    pub fill: Glue,
}

impl Params {
    /// The parameters `cx` gives through `int` and `glue`; `None` where one is not known.
    pub fn read<C>(
        width: Scaled,
        emergency: Option<Scaled>,
        cx: &mut C,
        int: impl Fn(&mut C, &str) -> Option<i64>,
        glue: impl Fn(&mut C, &str) -> Option<Glue>,
    ) -> Option<Params> {
        #[rustfmt::skip]
        let [loose, line, adj, double, fin, hyph, ex, tol, fit, pretol, uc] = [
            "looseness", "linepenalty", "adjdemerits", "doublehyphendemerits", "finalhyphendemerits",
            "hyphenpenalty", "exhyphenpenalty", "tolerance", "lastlinefit", "pretolerance", "uchyph",
        ]
        .map(|name| int(cx, name));
        if loose? != 0 || fit? > 0 {
            return None;
        }
        Some(Params {
            width,
            dem: [line?, adj?, double?, fin?, hyph?, ex?],
            tolerance: tol?,
            pretolerance: pretol?,
            uchyph: uc?,
            emergency: emergency?,
            left: glue(cx, "leftskip")?,
            right: glue(cx, "rightskip")?,
            fill: glue(cx, "parfillskip")?,
        })
    }
}
