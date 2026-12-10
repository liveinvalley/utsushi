//! A set of pixels inside a frame, kept as a short list of rectangles.
//!
//! F-2 (P1 instruction §4.1) is stated by the `ensures` of [`Region::add`].

use crate::rect::*;
use vstd::prelude::*;

/// The most rectangles a [`Region`] holds. Adding beyond it turns the region
/// into one bounding box.
#[verus_verify]
pub const MAX_REGION_RECTS: usize = 64;

/// A list of at most [`MAX_REGION_RECTS`] non-empty rectangles, each inside a
/// frame of a given size. The rectangles may overlap.
#[verus_verify]
#[derive(Clone, Debug)]
pub struct Region {
    size: FrameSize,
    rects: Vec<Rect>,
}

verus! {

/// The rectangle from `(left, top)` to `(far_right, far_bottom)`.
spec fn frame_box(left: u32, top: u32, far_right: u64, far_bottom: u64) -> Rect {
    Rect { x: left, y: top, w: (far_right - left) as u32, h: (far_bottom - top) as u32 }
}

impl Region {
    /// The frame size; given its meaning by [`Region::size`].
    pub closed spec fn size_spec(&self) -> FrameSize {
        self.size
    }

    /// The rectangles; given their meaning by [`Region::rects`].
    pub closed spec fn rects_spec(&self) -> Seq<Rect> {
        self.rects@
    }

    /// Internal invariant. Carries proof facts only: every constructor ensures
    /// it and every operation requires and ensures it.
    pub closed spec fn wf(&self) -> bool {
        &&& self.rects@.len() <= MAX_REGION_RECTS
        &&& forall|i: int|
            0 <= i < self.rects@.len() ==> inside_frame(#[trigger] self.rects@[i], self.size)
    }

    /// Clips `rect` to the frame, then adds it. If the list would then hold
    /// more than [`MAX_REGION_RECTS`] rectangles, it becomes their bounding box.
    ///
    /// F-2: every pixel inside the frame that was covered before, or lies in
    /// `rect`, is covered after; every rectangle lies inside the frame; the
    /// count never exceeds [`MAX_REGION_RECTS`].
    pub fn add(&mut self, rect: Rect)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).size_spec() == old(self).size_spec(),
            forall|px: int, py: int|
                in_frame(old(self).size_spec(), px, py) && (covered(old(self).rects_spec(), px, py)
                    || covers(rect, px, py)) ==> #[trigger] covered(final(self).rects_spec(), px, py),
            final(self).rects_spec().len() <= MAX_REGION_RECTS,
            forall|i: int|
                0 <= i < final(self).rects_spec().len() ==> inside_frame(
                    #[trigger] final(self).rects_spec()[i],
                    final(self).size_spec(),
                ),
    {
        let clipped = match rect.clip(self.size) {
            Some(c) => c,
            None => {
                proof {
                    assert forall|px: int, py: int|
                        in_frame(self.size, px, py) && covers(rect, px, py) implies false by {
                        assert(covers(frame_rect(self.size), px, py));
                    }
                }
                return ;
            },
        };
        let n = self.rects.len();
        let mut i = 0;
        while i < n
            invariant
                n == self.rects@.len(),
                self.rects@ == old(self).rects@,
                self.size == old(self).size,
                self.wf(),
                is_intersection(rect, frame_rect(self.size), Some(clipped)),
            decreases n - i,
        {
            if self.rects[i].contains(&clipped) {
                proof {
                    let r = self.rects@[i as int];
                    assert forall|px: int, py: int|
                        in_frame(self.size, px, py) && (covered(self.rects@, px, py) || covers(
                            rect,
                            px,
                            py,
                        )) implies #[trigger] covered(self.rects@, px, py) by {
                        if covers(rect, px, py) {
                            assert(covers(frame_rect(self.size), px, py));
                            assert(covers(clipped, px, py));
                            assert(covers(r, px, py));
                        }
                    }
                }
                return ;
            }
            i += 1;
        }
        if n < MAX_REGION_RECTS {
            let ghost before = self.rects@;
            self.rects.push(clipped);
            proof {
                assert forall|px: int, py: int|
                    in_frame(self.size, px, py) && (covered(before, px, py) || covers(rect, px, py))
                        implies #[trigger] covered(self.rects@, px, py) by {
                    if covered(before, px, py) {
                        let k = choose|k: int| 0 <= k < before.len() && covers(before[k], px, py);
                        assert(self.rects@[k] == before[k]);
                    } else {
                        assert(covers(frame_rect(self.size), px, py));
                        assert(covers(self.rects@[n as int], px, py));
                    }
                }
            }
        } else {
            // The bounding box of every rectangle and `clipped`. All lie
            // inside the frame, so it does too, and its sides fit in `u32`.
            let mut left = clipped.x;
            let mut top = clipped.y;
            let mut far_right = clipped.right();
            let mut far_bottom = clipped.bottom();
            let mut k = 0;
            while k < n
                invariant
                    n == self.rects@.len(),
                    self.rects@ == old(self).rects@,
                    self.size == old(self).size,
                    self.wf(),
                    !empty(clipped),
                    inside_frame(clipped, self.size),
                    left <= clipped.x,
                    top <= clipped.y,
                    far_right >= right(clipped),
                    far_bottom >= bottom(clipped),
                    far_right <= self.size.width,
                    far_bottom <= self.size.height,
                    left < far_right,
                    top < far_bottom,
                    forall|j: int|
                        0 <= j < k ==> inside(#[trigger] self.rects@[j], frame_box(left, top, far_right, far_bottom)),
                decreases n - k,
            {
                let r = self.rects[k];
                if !r.is_empty() {
                    if r.x < left {
                        left = r.x;
                    }
                    if r.y < top {
                        top = r.y;
                    }
                    if r.right() > far_right {
                        far_right = r.right();
                    }
                    if r.bottom() > far_bottom {
                        far_bottom = r.bottom();
                    }
                }
                k += 1;
            }
            let bounds = Rect::new(left, top, (far_right - left as u64) as u32, (far_bottom - top as u64) as u32);
            let ghost before = self.rects@;
            self.rects = Vec::new();
            self.rects.push(bounds);
            proof {
                assert(bounds == frame_box(left, top, far_right, far_bottom));
                assert forall|px: int, py: int|
                    in_frame(self.size, px, py) && (covered(before, px, py) || covers(rect, px, py))
                        implies #[trigger] covered(self.rects@, px, py) by {
                    if covered(before, px, py) {
                        let j = choose|j: int| 0 <= j < before.len() && covers(before[j], px, py);
                        assert(inside(before[j], bounds));
                    } else {
                        assert(covers(frame_rect(self.size), px, py));
                        assert(covers(clipped, px, py));
                    }
                    assert(covers(self.rects@[0], px, py));
                }
            }
        }
    }

    /// True if any rectangle of the region has a pixel in common with `rect`.
    pub fn intersects(&self, rect: &Rect) -> (r: bool)
        requires
            self.wf(),
        ensures
            r == exists|i: int|
                0 <= i < self.rects_spec().len() && overlap(#[trigger] self.rects_spec()[i], *rect),
    {
        let n = self.rects.len();
        let mut i = 0;
        while i < n
            invariant
                n == self.rects@.len(),
                forall|j: int| 0 <= j < i ==> !overlap(#[trigger] self.rects@[j], *rect),
            decreases n - i,
        {
            if self.rects[i].intersects(rect) {
                assert(self.rects_spec() == self.rects@);
                assert(overlap(self.rects_spec()[i as int], *rect));
                return true;
            }
            i += 1;
        }
        assert(self.rects_spec() == self.rects@);
        false
    }
}

} // verus!

#[verus_verify]
impl Region {
    /// An empty region in a frame of the given size.
    #[verus_spec(r =>
        ensures
            r.wf(),
            r.size_spec() == size,
            r.rects_spec() == Seq::<Rect>::empty(),
    )]
    pub fn new(size: FrameSize) -> Self {
        Self {
            size,
            rects: Vec::new(),
        }
    }

    #[verus_spec(r =>
        ensures
            r == self.size_spec(),
    )]
    pub fn size(&self) -> FrameSize {
        self.size
    }

    #[verus_spec(r =>
        ensures
            r@ == self.rects_spec(),
    )]
    pub fn rects(&self) -> &[Rect] {
        self.rects.as_slice()
    }

    #[verus_spec(r =>
        ensures
            r == (self.rects_spec().len() == 0),
    )]
    pub fn is_empty(&self) -> bool {
        self.rects.len() == 0
    }

    /// Returns the rectangles and empties the region.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r@ == old(self).rects_spec(),
            final(self).size_spec() == old(self).size_spec(),
            final(self).rects_spec() == Seq::<Rect>::empty(),
    )]
    pub fn take(&mut self) -> Vec<Rect> {
        let mut taken = Vec::new();
        core::mem::swap(&mut self.rects, &mut taken);
        taken
    }
}
