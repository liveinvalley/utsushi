//! Per-connection damage and the CopyRect decision (design §11, ADR-010).

use crate::rect::{FrameSize, Rect};
use crate::region::Region;

/// The most moves a [`ConnectionDamage`] queues. A move beyond it becomes damage.
pub const MAX_QUEUED_MOVES: usize = 16;

/// A move: the pixels of `src` were copied to the rectangle of the same size
/// whose top-left corner is `(dst_x, dst_y)`. Source and destination may overlap;
/// the copy behaves as if it went through a temporary buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    pub src: Rect,
    pub dst_x: u32,
    pub dst_y: u32,
}

impl Move {
    /// The destination rectangle.
    pub const fn dst(&self) -> Rect {
        Rect::new(self.dst_x, self.dst_y, self.src.w, self.src.h)
    }
}

/// What a connection sends next: first the moves in order (as CopyRect), then
/// the damage (as pixel data read from the current frame).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub moves: Vec<Move>,
    pub damage: Vec<Rect>,
}

/// Pending damage and queued moves of one connection.
#[derive(Clone, Debug)]
pub struct ConnectionDamage {
    damage: Region,
    moves: Vec<Move>,
}

impl ConnectionDamage {
    /// A new connection in a frame of the given size. The whole frame is damage,
    /// because the client has nothing yet.
    pub fn new(size: FrameSize) -> Self {
        let _ = size;
        todo!("P1 stage 2")
    }

    pub fn size(&self) -> FrameSize {
        self.damage.size()
    }

    /// The pending damage.
    pub fn pending_damage(&self) -> &[Rect] {
        self.damage.rects()
    }

    /// The queued moves, oldest first.
    pub fn queued_moves(&self) -> &[Move] {
        &self.moves
    }

    /// True if [`Self::take_update`] would return anything.
    pub fn has_update(&self) -> bool {
        !self.moves.is_empty() || !self.damage.is_empty()
    }

    /// One captured frame. Each move in order: if its source or destination is
    /// empty or not inside the frame, or its source intersects pending damage,
    /// or the queue is full, its destination (clipped) becomes damage; otherwise
    /// it is queued unchanged. Then every dirty rectangle (clipped) becomes damage.
    pub fn on_frame(&mut self, moves: &[Move], dirty: &[Rect]) {
        let _ = (self, moves, dirty);
        todo!("P1 stage 2")
    }

    /// Non-incremental request or pixel-format change: drops all moves and
    /// makes the whole frame damage.
    pub fn on_full(&mut self) {
        let _ = self;
        todo!("P1 stage 2")
    }

    /// Frame size change: as [`Self::on_full`], for a frame of the new size.
    pub fn on_resize(&mut self, size: FrameSize) {
        let _ = (self, size);
        todo!("P1 stage 2")
    }

    /// Returns the queued moves in order, then the damage; empties both.
    pub fn take_update(&mut self) -> Update {
        let _ = self;
        todo!("P1 stage 2")
    }
}
