//! TeX's line breaker (tex.web §§ 813-890, Knuth-Plass) for a paragraph with all items,
//! metrics and parameters known. Anything else keeps the line-count interval of [`crate::engine::mode`].

use crate::engine::value::{Glue, Scaled};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Kp {
    Box { w: Scaled, h: Scaled, d: Scaled, chr: Option<(u32, u32)>, lig: u32, line: Option<Scaled>, kind: Kind },
    Glue { w: Scaled, st: Scaled, sto: u8, sh: Scaled, sho: u8 },
    Kern { w: Scaled, explicit: bool },
    Penalty(i64),
    Whatsit,
    Moved(Option<u32>),
    Disc(Option<Dims>, u8, Option<Dims>),
    Mark(i64, u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    #[default]
    Any,
    H,
    V,
    Lines,
}

impl Kp {
    pub fn glue(g: Glue) -> Kp {
        Kp::Glue { w: g.width, st: g.stretch.amount, sto: g.stretch.order, sh: g.shrink.amount, sho: g.shrink.order }
    }
    pub fn boxed(w: Scaled, h: Scaled, d: Scaled) -> Kp {
        Kp::Box { w, h, d, chr: None, lig: 0, line: None, kind: Kind::Any }
    }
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
    pub fn non_discardable(self) -> bool {
        matches!(self, Kp::Box { .. } | Kp::Whatsit | Kp::Moved(_) | Kp::Disc(..) | Kp::Mark(..))
    }
    pub fn moves_out(self) -> bool {
        matches!(self, Kp::Moved(_) | Kp::Mark(..))
    }
}

/// The list of a page after a paragraph: what lies between its first and last box is one item of that size, with the
/// stretch and shrink there before it and the marks at their places. A letter more in a line changes that line and the
/// glue next to it, not what they add up to, so a run after an edit meets the last one a paragraph on. A list with an
/// insert or adjust, or a break that ends the page, stays as it is.
pub fn fold_page(items: &[Kp]) -> Vec<Kp> {
    let boxed = |k: &Kp| matches!(k, Kp::Box { .. });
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
    let mut part = None;
    let lines = |(w, h): (Scaled, Scaled)| Kp::Box { w, h, d: 0, chr: None, lig: 0, line: None, kind: Kind::Lines };
    for k in middle {
        let (w, h): (Scaled, Scaled) = part.unwrap_or_default();
        match *k {
            Kp::Box { w: bw, h: bh, d, .. } => part = Some((w.max(bw), h + bh + d)),
            Kp::Glue { w: g, .. } | Kp::Kern { w: g, .. } => part = Some((w, h + g)),
            Kp::Mark(..) => {
                out.extend(part.take().map(lines));
                out.push(*k);
            }
            _ => {}
        }
    }
    out.extend(part.map(lines));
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
