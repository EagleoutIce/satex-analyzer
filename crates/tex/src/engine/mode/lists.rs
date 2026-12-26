//! Appending items, unpackaging, spaces and characters.

use super::*;

impl Natural {
    /// `item`, `by` long along the list, goes onto it. A vertical list keeps what it was.
    pub fn push_advancing(&mut self, horizontal: bool, by: Dim, item: Last) {
        let before = (self.along, self.depth, self.first);
        self.advance(horizontal, by);
        self.push_after(horizontal, before, item);
    }

    /// `item`, of no size, goes onto the list `horizontal` says ([`Machine::list_kind`]; the page takes its first box
    /// after it, tex.web § 1000).
    pub fn push_sizeless(&mut self, horizontal: Option<bool>, item: Last) {
        let before = (self.along, self.depth, self.first);
        if horizontal == Some(false) {
            self.first.take(Dim::exact(0));
        }
        self.push_after(horizontal != Some(false), before, item);
    }

    pub fn push_after(&mut self, horizontal: bool, before: Undo, item: Last) {
        self.pushed(item);
        if !horizontal {
            self.undo[0] = Some((self.tail[0], [before, (self.along, self.depth, self.first)]));
        }
    }
}

/// tex.web §§ 826, 1004: an infinite shrink component, an error in a paragraph or on a page.
pub fn infinite_shrink(g: &GlueHull) -> bool {
    g.glue().is_some_and(|g| g.shrink.order > 0 && g.shrink.amount != 0)
}
