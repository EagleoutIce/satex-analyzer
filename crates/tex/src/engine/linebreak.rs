//! TeX's line breaker (tex.web §§ 813-890, Knuth-Plass) for a paragraph with all items,
//! metrics and parameters known. Anything else keeps the line-count interval of [`crate::engine::mode`].

use crate::engine::mode::Dim;
use crate::engine::value::{Glue, Scaled};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Kp {
    Box {
        w: Scaled,
        h: Scaled,
        d: Scaled,
        chr: Option<(u32, u32)>,
        lig: u32,
        line: Option<Scaled>,
        kind: Kind,
    },
    Glue {
        w: Scaled,
        st: Scaled,
        sto: u8,
        sh: Scaled,
        sho: u8,
    },
    Kern {
        w: Scaled,
        explicit: bool,
    },
    Penalty(i64),
    Whatsit,
    Moved(Option<u32>),
    Disc(Option<Dims>, u8, Option<Dims>),
    Mark(i64, u32),
    /// Material whose size, or whose breaks, are not known: it holds no mark, and no break that ends a page. On a
    /// vertical list `h` reaches to its last baseline and `d` is what is left below.
    Loose {
        w: Dim,
        h: Dim,
        d: Dim,
        of: Loose,
    },
    /// tex.web § 1377: a whatsit, after which words are in another language.
    Lang(crate::engine::hyph::Language),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Loose {
    /// Whatsits, if anything.
    Zero,
    /// One glue or kern.
    Glue,
    /// It ends with a box.
    Box,
    /// Anything or nothing.
    Any,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    /// Part of a formula, or not known.
    #[default]
    Any,
    H([End; 2]),
    V,
    /// tex.web § 1125: an accent and its two kerns, before the character it stands over.
    Accent,
    /// Several lines with the glue between them ([`fold_page`]).
    Lines,
    Rule,
    /// An indented line, as wide as its reach.
    Indented,
}

/// What a margin meets at one end of a horizontal list.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum End {
    #[default]
    Any,
    /// Nothing that protrudes.
    Bare,
    /// The box holds nothing.
    Empty,
    /// A character, by font and code, with what [`Kp::Box`] says of its ligature.
    Char(u32, u32, u32),
    /// Anything that protrudes by no less and no more.
    Within(i32, i32),
    /// Only what a margin passes over, as in `\hbox{\pdfsavepos}`.
    Over,
}

impl End {
    /// `find_protchar_left` (side 0) and `find_protchar_right` (1) of pdftex.web: the first item from the margin that is
    /// not passed over, `None` without one. They look into horizontal boxes.
    pub fn of<'k>(side: usize, from_margin: impl IntoIterator<Item = &'k Kp>) -> Option<End> {
        from_margin.into_iter().find_map(|k| {
            Some(match *k {
                Kp::Box { chr: Some((font, c)), lig, .. } => End::Char(font, c, lig),
                Kp::Box { w: 0, h: 0, d: 0, kind: Kind::Any | Kind::H([End::Empty, _]), .. }
                | Kp::Box { kind: Kind::H([End::Over, _]), .. }
                | Kp::Penalty(_)
                | Kp::Whatsit
                | Kp::Moved(_)
                | Kp::Mark(..)
                | Kp::Lang(_)
                | Kp::Loose { of: Loose::Zero, .. }
                | Kp::Disc(None, 0, None)
                | Kp::Kern { w: 0, .. }
                | Kp::Kern { explicit: false, .. } => return None,
                Kp::Box { kind: Kind::H([End::Empty, _]), .. } => End::Bare,
                Kp::Box { kind: Kind::H(ends), .. } => ends[side],
                Kp::Glue { w: 0, st: 0, sto: 0, sh: 0, .. } | Kp::Loose { .. } => End::Any,
                Kp::Box { kind: Kind::Any | Kind::Accent, h, d, .. } if h + d > 0 => End::Any,
                _ => End::Bare,
            })
        })
    }

    /// A list whose one box has these ends, as a box register keeps them.
    pub fn boxed(ends: [End; 2]) -> Kp {
        Kp::Box { w: 0, h: 0, d: 0, chr: None, lig: 0, line: None, kind: Kind::H(ends) }
    }

    /// The ends of a horizontal box around `items`.
    pub fn both(items: &[Kp]) -> [End; 2] {
        if items.is_empty() {
            return [End::Empty; 2];
        }
        [End::of(0, items), End::of(1, items.iter().rev())].map(|end| end.unwrap_or(End::Over))
    }
}

impl Kp {
    /// The glue of `\hskip 0pt`, a specification of its own. Only the one that zero registers share is passed over at a
    /// margin. "plus 0fil" tells them apart and changes no sum.
    pub const OWN_ZERO: Kp = Kp::Glue { w: 0, st: 0, sto: 1, sh: 0, sho: 0 };

    pub fn glue(g: Glue) -> Kp {
        Kp::Glue { w: g.width, st: g.stretch.amount, sto: g.stretch.order, sh: g.shrink.amount, sho: g.shrink.order }
    }
    pub fn boxed(w: Scaled, h: Scaled, d: Scaled) -> Kp {
        Kp::Box { w, h, d, chr: None, lig: 0, line: None, kind: Kind::Any }
    }
    /// tex.web § 653: width, height and depth of a horizontal list.
    pub fn size(items: &[Kp]) -> [Dim; 3] {
        items.iter().fold([Dim::exact(0); 3], |[w, h, d], k| match *k {
            Kp::Box { h: bh, d: bd, .. } => [w.extended_by(k.across()), h.max(Dim::exact(bh)), d.max(Dim::exact(bd))],
            Kp::Loose { h: bh, d: bd, .. } => [w.extended_by(k.across()), h.max(bh), d.max(bd)],
            k => [w.extended_by(k.across()), h, d],
        })
    }
    /// The same of a list without loose items.
    pub fn extent(items: &[Kp]) -> (Scaled, Scaled, Scaled) {
        items.iter().fold((0, 0, 0), |(w, h, d), k| match *k {
            Kp::Box { w: bw, h: bh, d: bd, .. } => (w + bw, h.max(bh), d.max(bd)),
            k => (w + k.width(), h, d),
        })
    }
    pub fn loose(self) -> bool {
        matches!(self, Kp::Loose { .. })
    }
    pub fn boxed_item(self) -> bool {
        matches!(self, Kp::Box { .. } | Kp::Loose { of: Loose::Box | Loose::Any, .. })
    }
    pub fn across(self) -> Dim {
        if let Kp::Loose { w, .. } = self { w } else { Dim::exact(self.width()) }
    }
    /// The width of what is not loose.
    pub fn width(self) -> Scaled {
        match self {
            Kp::Box { w, .. } | Kp::Glue { w, .. } | Kp::Kern { w, .. } => w,
            _ => 0,
        }
    }
    pub fn non_discardable(self) -> bool {
        matches!(
            self,
            Kp::Box { .. }
                | Kp::Whatsit
                | Kp::Lang(_)
                | Kp::Moved(_)
                | Kp::Disc(..)
                | Kp::Mark(..)
                | Kp::Loose { of: Loose::Zero | Loose::Box, .. }
        )
    }
    pub fn moves_out(self) -> bool {
        matches!(self, Kp::Moved(_) | Kp::Mark(..))
    }
}

/// tex.web § 668: width, height and depth of a vertical list.
pub fn vpack(items: &[Kp], max: Scaled) -> [Dim; 3] {
    let zero = Dim::exact(0);
    let [mut w, mut x, mut d] = [zero; 3];
    for k in items {
        let below = x.extended_by(d);
        match *k {
            Kp::Box { w: bw, h, d: bd, .. } => {
                (w, x, d) = (w.max(Dim::exact(bw)), below.extended_by(Dim::exact(h)), Dim::exact(bd));
            }
            Kp::Glue { w: g, .. } | Kp::Kern { w: g, .. } => (x, d) = (below.extended_by(Dim::exact(g)), zero),
            Kp::Loose { of: Loose::Zero, .. } => {}
            Kp::Loose { h, of: Loose::Glue, .. } => (x, d) = (below.extended_by(h), zero),
            Kp::Loose { w: bw, h, d: bd, of: Loose::Box } => (w, x, d) = (w.max(bw), below.extended_by(h), bd),
            Kp::Loose { w: bw, h, d: bd, of: Loose::Any } => {
                (w, x, d) = (w.max(bw.at_least_zero()).join(w), below.extended_by(h).join(x), bd.join(d));
            }
            _ => {}
        }
    }
    if d.hi <= max {
        return [w, x, d];
    }
    let over = d.reduced_by(Dim::exact(max)).at_least_zero();
    [w, x.extended_by(over), Dim::range(d.lo.min(max), max)]
}

/// The list of a page after a paragraph: what lies between its first and last box is one item of that size, with the
/// stretch and shrink there before it and the marks at their places. A letter more in a line changes that line and the
/// glue next to it, not what they add up to, so a run after an edit meets the last one a paragraph on. A list with an
/// insert or adjust, or a break that ends the page, stays as it is.
pub fn fold_page(items: &[Kp]) -> Vec<Kp> {
    let boxed = |k: &Kp| k.boxed_item();
    let ends = items.iter().position(boxed).zip(items.iter().rposition(boxed));
    let Some((first, last)) = ends.filter(|(a, b)| a + 1 < *b) else { return items.to_vec() };
    let middle = &items[first + 1..last];
    if middle.iter().any(|k| matches!(k, Kp::Moved(_) | Kp::Disc(..) | Kp::Penalty(..=EJECT_PENALTY))) {
        return items.to_vec();
    }
    let mut out = items[..=first].to_vec();
    let mut flex = [[0; 4]; 2];
    for k in middle {
        if let Kp::Glue { st, sto, sh, sho, .. } = *k {
            flex[0][usize::from(sto.min(3))] += st;
            flex[1][usize::from(sho.min(3))] += sh;
        }
    }
    out.extend(
        (0u8..4)
            .map(|o| (o, flex[0][usize::from(o)], flex[1][usize::from(o)]))
            .filter(|f| (f.1, f.2) != (0, 0))
            .map(|(o, st, sh)| Kp::Glue { w: 0, st, sto: o, sh, sho: o }),
    );
    let lines = |items: &[Kp]| {
        let [w, x, d] = vpack(items, Scaled::MAX);
        let h = x.extended_by(d);
        match (w.known(), h.known()) {
            (Some(w), Some(h)) => Kp::Box { w, h, d: 0, chr: None, lig: 0, line: None, kind: Kind::Lines },
            _ => Kp::Loose { w, h, d: Dim::exact(0), of: Loose::Box },
        }
    };
    let sized = |k: &Kp| matches!(k, Kp::Box { .. } | Kp::Glue { .. } | Kp::Kern { .. } | Kp::Loose { .. });
    for part in middle.chunk_by(|a, b| !matches!(a, Kp::Mark(..)) && !matches!(b, Kp::Mark(..))) {
        match part {
            [k @ Kp::Mark(..)] => out.push(*k),
            _ if part.iter().any(sized) => out.push(lines(part)),
            _ => {}
        }
    }
    out.extend_from_slice(&items[last..]);
    out
}

pub type Dims = (Scaled, Scaled, Scaled);

pub const INF_BAD: i64 = 10000;

pub const INF_PENALTY: i64 = INF_BAD;

pub const EJECT_PENALTY: i64 = -INF_PENALTY;

pub const UNFIT: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Params {
    pub width: Scaled,
    pub dem: [i64; 6],
    pub tolerance: i64,
    pub pretolerance: i64,
    pub uchyph: i64,
    pub emergency: Scaled,
    pub left: Glue,
    pub right: Glue,
    pub fill: Glue,
    /// `\hangindent` and `\hangafter`: the lines are not all `width` wide (tex.web § 848).
    pub hang: (Scaled, i64),
}

impl Params {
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
            hang: (0, 1),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page's record must not name every line, or a run after an edit meets no state of the
    /// last one until the page is shipped.
    #[test]
    fn a_folded_page_forgets_how_a_line_in_it_was_set() {
        let line = |h, d| Kp::boxed(100, h, d);
        let glue = |w, st| Kp::Glue { w, st, sto: 0, sh: 0, sho: 0 };
        let page = |d| [line(7, 0), glue(5, 0), line(7, d), glue(0, 1), glue(5 - d, 0), Kp::Mark(0, 0), line(7, 2)];
        let folded = fold_page(&page(0));
        assert_eq!(folded, fold_page(&page(3)));
        let length = |items: &[Kp]| {
            let size = |k: &Kp| match *k {
                Kp::Box { h, d, .. } => h + d,
                Kp::Glue { w, .. } => w,
                _ => 0,
            };
            items.iter().map(size).sum::<Scaled>()
        };
        assert_eq!(length(&folded), length(&page(3)));
        assert!(folded.contains(&Kp::Mark(0, 0)) && folded.contains(&glue(0, 1)), "{folded:?}");
        let more = [glue(5, 0), line(7, 0)];
        assert_eq!(fold_page(&[&folded[..], &more].concat()), fold_page(&[&page(3)[..], &more].concat()));
    }
}
