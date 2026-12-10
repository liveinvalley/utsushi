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

/// Width and height of a frame in pixels.
#[verus_verify]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FrameSize {
    pub width: u32,
    pub height: u32,
}

#[verus_verify]
impl FrameSize {
    #[verus_spec(r =>
        ensures
            r.width == width,
            r.height == height,
    )]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// The rectangle covering the whole frame.
    #[verus_spec(r =>
        ensures
            r == frame_rect(self),
    )]
    pub const fn full(self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }
}

/// A rectangle. Any `u32` values are allowed, including ones whose right or
/// bottom edge lies beyond `u32::MAX`.
#[verus_verify]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

verus! {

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

} // verus!

// ---- Operations (F-1) ---------------------------------------------------------

#[verus_verify]
impl Rect {
    #[verus_spec(r =>
        ensures
            r == (Rect { x, y, w, h }),
    )]
    pub const fn new(x: u32, y: u32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }

    /// The right edge (exclusive).
    #[verus_spec(r =>
        ensures
            r == right(*self),
    )]
    pub fn right(&self) -> u64 {
        self.x as u64 + self.w as u64
    }

    /// The bottom edge (exclusive).
    #[verus_spec(r =>
        ensures
            r == bottom(*self),
    )]
    pub fn bottom(&self) -> u64 {
        self.y as u64 + self.h as u64
    }

    /// True if every pixel of `self` lies in a frame of the given size.
    #[verus_spec(r =>
        ensures
            r == inside_frame(*self, size),
    )]
    pub fn is_inside(&self, size: FrameSize) -> bool {
        self.is_empty()
            || (self.right() <= size.width as u64 && self.bottom() <= size.height as u64)
    }

    /// True if every pixel of `other` is a pixel of `self`.
    #[verus_spec(r =>
        ensures
            r == inside(*other, *self),
    )]
    pub fn contains(&self, other: &Rect) -> bool {
        other.is_empty()
            || (self.x <= other.x
                && other.right() <= self.right()
                && self.y <= other.y
                && other.bottom() <= self.bottom())
    }

    /// True if the rectangle covers no pixel.
    #[verus_spec(r =>
        ensures
            r == empty(*self),
    )]
    pub fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }

    /// The pixels covered by both rectangles, or `None` if there are none.
    #[verus_spec(r =>
        ensures
            is_intersection(*self, *other, r),
    )]
    pub fn intersect(&self, other: &Rect) -> Option<Rect> {
        if self.is_empty() || other.is_empty() {
            proof! { assert(!overlap(*self, *other)); }
            return None;
        }
        let left = if self.x >= other.x { self.x } else { other.x };
        let top = if self.y >= other.y { self.y } else { other.y };
        let right = if self.right() <= other.right() {
            self.right()
        } else {
            other.right()
        };
        let bottom = if self.bottom() <= other.bottom() {
            self.bottom()
        } else {
            other.bottom()
        };
        if left as u64 >= right || top as u64 >= bottom {
            proof! { assert(!overlap(*self, *other)); }
            return None;
        }
        // Each side is at most the operand's, so it fits in `u32`.
        let w = (right - left as u64) as u32;
        let h = (bottom - top as u64) as u32;
        let i = Rect::new(left, top, w, h);
        proof! {
            assert forall|px: int, py: int| #[trigger]
                covers(i, px, py) <==> (covers(*self, px, py) && covers(*other, px, py)) by {}
        }
        Some(i)
    }

    /// True if the rectangles have a pixel in common.
    #[verus_spec(r =>
        ensures
            r == overlap(*self, *other),
    )]
    pub fn intersects(&self, other: &Rect) -> bool {
        let i = self.intersect(other);
        proof! {
            if let Some(i) = i {
                assert(covers(i, i.x as int, i.y as int));
            }
        }
        i.is_some()
    }

    /// The part of the rectangle inside a frame of the given size, or `None`
    /// if no pixel of it is inside.
    #[verus_spec(r =>
        ensures
            is_intersection(*self, frame_rect(size), r),
    )]
    pub fn clip(&self, size: FrameSize) -> Option<Rect> {
        self.intersect(&size.full())
    }

    /// The smallest rectangle covering both. An empty operand is ignored; if
    /// both are empty the result is empty. If the result would be wider or
    /// taller than `u32::MAX`, its width or height is `u32::MAX`.
    #[verus_spec(r =>
        ensures
            empty(*self) && empty(*other) ==> empty(r),
            bounding_box_fits(*self, *other) ==> inside(*self, r) && inside(*other, r),
    )]
    pub fn bounding_box(&self, other: &Rect) -> Rect {
        if self.is_empty() {
            return if other.is_empty() {
                Rect::new(0, 0, 0, 0)
            } else {
                *other
            };
        }
        if other.is_empty() {
            return *self;
        }
        let left = if self.x <= other.x { self.x } else { other.x };
        let top = if self.y <= other.y { self.y } else { other.y };
        let far_right = if self.right() >= other.right() {
            self.right()
        } else {
            other.right()
        };
        let far_bottom = if self.bottom() >= other.bottom() {
            self.bottom()
        } else {
            other.bottom()
        };
        Rect::new(
            left,
            top,
            saturate(far_right - left as u64),
            saturate(far_bottom - top as u64),
        )
    }
}

/// `v`, or `u32::MAX` if it does not fit.
#[verus_spec(r =>
    ensures
        v <= u32::MAX ==> r == v,
        v > u32::MAX ==> r == u32::MAX,
)]
fn saturate(v: u64) -> u32 {
    if v <= u32::MAX as u64 {
        v as u32
    } else {
        u32::MAX
    }
}
