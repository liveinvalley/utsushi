//! A set of pixels inside a frame, kept as a short list of rectangles.

use crate::rect::{FrameSize, Rect};

/// The most rectangles a [`Region`] holds. Adding beyond it turns the region
/// into one bounding box.
pub const MAX_REGION_RECTS: usize = 64;

/// A list of at most [`MAX_REGION_RECTS`] non-empty rectangles, each inside a
/// frame of a given size. The rectangles may overlap.
#[derive(Clone, Debug)]
pub struct Region {
    size: FrameSize,
    rects: Vec<Rect>,
}

impl Region {
    /// An empty region in a frame of the given size.
    pub fn new(size: FrameSize) -> Self {
        let _ = size;
        todo!("P1 stage 2")
    }

    pub fn size(&self) -> FrameSize {
        self.size
    }

    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// Clips `rect` to the frame, then adds it. If the list would then hold
    /// more than [`MAX_REGION_RECTS`] rectangles, it becomes their bounding box.
    pub fn add(&mut self, rect: Rect) {
        let _ = (self, rect);
        todo!("P1 stage 2")
    }

    /// True if any rectangle of the region has a pixel in common with `rect`.
    pub fn intersects(&self, rect: &Rect) -> bool {
        let _ = (self, rect);
        todo!("P1 stage 2")
    }

    /// Returns the rectangles and empties the region.
    pub fn take(&mut self) -> Vec<Rect> {
        let _ = self;
        todo!("P1 stage 2")
    }
}
