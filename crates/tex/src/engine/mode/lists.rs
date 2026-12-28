use super::*;

impl Natural {
    pub fn push_advancing(&mut self, horizontal: bool, by: Dim, item: Last) {
        let before = (self.along, self.depth, self.first);
        self.advance(horizontal, by);
        self.push_after(horizontal, before, item);
    }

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

pub fn infinite_shrink(g: &GlueHull) -> bool {
    g.glue().is_some_and(|g| g.shrink.order > 0 && g.shrink.amount != 0)
}
