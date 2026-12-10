//! Rectangles in frame coordinates.
//!
//! A rectangle covers the pixels `(px, py)` with `x <= px < x + w` and
//! `y <= py < y + h`, computed without overflow. It is empty when `w` or `h` is 0.

/// Width and height of a frame in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FrameSize {
    pub width: u32,
    pub height: u32,
}

impl FrameSize {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// The rectangle covering the whole frame.
    pub const fn full(self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }
}

/// A rectangle. Any `u32` values are allowed, including ones whose right or
/// bottom edge lies beyond `u32::MAX`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub const fn new(x: u32, y: u32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }

    /// True if the rectangle covers no pixel.
    pub fn is_empty(&self) -> bool {
        let _ = self;
        todo!("P1 stage 2")
    }

    /// The pixels covered by both rectangles, or `None` if there are none.
    pub fn intersect(&self, other: &Rect) -> Option<Rect> {
        let _ = (self, other);
        todo!("P1 stage 2")
    }

    /// True if the rectangles have a pixel in common.
    pub fn intersects(&self, other: &Rect) -> bool {
        let _ = (self, other);
        todo!("P1 stage 2")
    }

    /// The part of the rectangle inside a frame of the given size, or `None`
    /// if no pixel of it is inside.
    pub fn clip(&self, size: FrameSize) -> Option<Rect> {
        let _ = (self, size);
        todo!("P1 stage 2")
    }

    /// The smallest rectangle covering both. An empty operand is ignored; if
    /// both are empty the result is empty. If the result would be wider or
    /// taller than `u32::MAX`, its width or height is `u32::MAX`.
    pub fn bounding_box(&self, other: &Rect) -> Rect {
        let _ = (self, other);
        todo!("P1 stage 2")
    }
}
