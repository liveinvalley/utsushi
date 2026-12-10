//! Rectangles in frame coordinates.
//!
//! A rectangle covers the pixels `(px, py)` with `x <= px < x + w` and
//! `y <= py < y + h`, computed without overflow. It is empty when `w` or `h` is 0.
//!
//! F-1 (P1 instruction §4.1) is stated by the `ensures` of the `Rect`
//! operations. Verus proves the absence of overflow and of panics for every
//! function of this crate, so "never overflow and never panic" needs no
//! separate statement.

use vstd::prelude::*;

verus! {

/// Width and height of a frame in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FrameSize {
    pub width: u32,
    pub height: u32,
}

impl FrameSize {
    pub const fn new(width: u32, height: u32) -> (r: Self)
        ensures
            r.width == width,
            r.height == height,
    {
        Self { width, height }
    }

    /// The rectangle covering the whole frame.
    pub const fn full(self) -> (r: Rect)
        ensures
            r == frame_rect(self),
    {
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

// ---- Predicates (fixed by approval) ------------------------------------------
//
// Mathematical integers: no overflow in the statements themselves.

/// The right edge (exclusive).
pub open spec fn right(r: Rect) -> int {
    r.x + r.w
}

/// The bottom edge (exclusive).
pub open spec fn bottom(r: Rect) -> int {
    r.y + r.h
}

pub open spec fn empty(r: Rect) -> bool {
    r.w == 0 || r.h == 0
}

/// True if the pixel `(px, py)` is covered by `r`.
pub open spec fn covers(r: Rect, px: int, py: int) -> bool {
    r.x <= px < right(r) && r.y <= py < bottom(r)
}

/// True if every pixel of `inner` is a pixel of `outer`.
pub open spec fn inside(inner: Rect, outer: Rect) -> bool {
    empty(inner) || (outer.x <= inner.x && right(inner) <= right(outer) && outer.y <= inner.y
        && bottom(inner) <= bottom(outer))
}

pub open spec fn frame_rect(size: FrameSize) -> Rect {
    Rect { x: 0, y: 0, w: size.width, h: size.height }
}

pub open spec fn inside_frame(r: Rect, size: FrameSize) -> bool {
    inside(r, frame_rect(size))
}

/// True if the pixel lies in a frame of the given size.
pub open spec fn in_frame(size: FrameSize, px: int, py: int) -> bool {
    0 <= px < size.width && 0 <= py < size.height
}

/// True if some rectangle of `rs` covers the pixel.
pub open spec fn covered(rs: Seq<Rect>, px: int, py: int) -> bool {
    exists|i: int| 0 <= i < rs.len() && #[trigger] covers(rs[i], px, py)
}

/// True if `a` and `b` have a pixel in common.
pub open spec fn overlap(a: Rect, b: Rect) -> bool {
    exists|px: int, py: int| #[trigger] covers(a, px, py) && #[trigger] covers(b, px, py)
}

/// The result of `intersect(a, b)`: `Some` exactly when there are common
/// pixels, then a non-empty rectangle inside both that covers exactly them.
pub open spec fn is_intersection(a: Rect, b: Rect, r: Option<Rect>) -> bool {
    match r {
        Some(i) => inside(i, a) && inside(i, b) && !empty(i) && forall|px: int, py: int|
            #[trigger] covers(i, px, py) <==> (covers(a, px, py) && covers(b, px, py)),
        None => !overlap(a, b),
    }
}

/// True if the bounding box of the non-empty operands fits in `u32`. Always
/// true when at most one operand is non-empty.
pub open spec fn bounding_box_fits(a: Rect, b: Rect) -> bool {
    empty(a) || empty(b) || {
        let left = if a.x <= b.x { a.x as int } else { b.x as int };
        let top = if a.y <= b.y { a.y as int } else { b.y as int };
        let far_right = if right(a) >= right(b) { right(a) } else { right(b) };
        let far_bottom = if bottom(a) >= bottom(b) { bottom(a) } else { bottom(b) };
        far_right - left <= u32::MAX && far_bottom - top <= u32::MAX
    }
}

// ---- Operations (F-1) ---------------------------------------------------------

impl Rect {
    pub const fn new(x: u32, y: u32, w: u32, h: u32) -> (r: Self)
        ensures
            r == (Rect { x, y, w, h }),
    {
        Self { x, y, w, h }
    }

    /// True if the rectangle covers no pixel.
    pub fn is_empty(&self) -> (r: bool)
        ensures
            r == empty(*self),
    {
        unimplemented!()
    }

    /// The pixels covered by both rectangles, or `None` if there are none.
    pub fn intersect(&self, other: &Rect) -> (r: Option<Rect>)
        ensures
            is_intersection(*self, *other, r),
    {
        unimplemented!()
    }

    /// True if the rectangles have a pixel in common.
    pub fn intersects(&self, other: &Rect) -> (r: bool)
        ensures
            r == overlap(*self, *other),
    {
        unimplemented!()
    }

    /// The part of the rectangle inside a frame of the given size, or `None`
    /// if no pixel of it is inside.
    pub fn clip(&self, size: FrameSize) -> (r: Option<Rect>)
        ensures
            is_intersection(*self, frame_rect(size), r),
    {
        unimplemented!()
    }

    /// The smallest rectangle covering both. An empty operand is ignored; if
    /// both are empty the result is empty. If the result would be wider or
    /// taller than `u32::MAX`, its width or height is `u32::MAX`.
    pub fn bounding_box(&self, other: &Rect) -> (r: Rect)
        ensures
            empty(*self) && empty(*other) ==> empty(r),
            bounding_box_fits(*self, *other) ==> inside(*self, r) && inside(*other, r),
    {
        unimplemented!()
    }
}

} // verus!
