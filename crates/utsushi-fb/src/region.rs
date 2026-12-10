//! A set of pixels inside a frame, kept as a short list of rectangles.
//!
//! F-2 (P1 instruction §4.1) is stated by the `ensures` of [`Region::add`].

use crate::rect::*;
use vstd::prelude::*;

verus! {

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
        true
    }

    /// An empty region in a frame of the given size.
    pub fn new(size: FrameSize) -> (r: Self)
        ensures
            r.wf(),
            r.size_spec() == size,
            r.rects_spec() == Seq::<Rect>::empty(),
    {
        unimplemented!()
    }

    pub fn size(&self) -> (r: FrameSize)
        ensures
            r == self.size_spec(),
    {
        self.size
    }

    pub fn rects(&self) -> (r: &[Rect])
        ensures
            r@ == self.rects_spec(),
    {
        self.rects.as_slice()
    }

    pub fn is_empty(&self) -> (r: bool)
        ensures
            r == (self.rects_spec().len() == 0),
    {
        self.rects.len() == 0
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
        unimplemented!()
    }

    /// True if any rectangle of the region has a pixel in common with `rect`.
    pub fn intersects(&self, rect: &Rect) -> (r: bool)
        requires
            self.wf(),
        ensures
            r == exists|i: int|
                0 <= i < self.rects_spec().len() && overlap(#[trigger] self.rects_spec()[i], *rect),
    {
        unimplemented!()
    }

    /// Returns the rectangles and empties the region.
    pub fn take(&mut self) -> (r: Vec<Rect>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r@ == old(self).rects_spec(),
            final(self).size_spec() == old(self).size_spec(),
            final(self).rects_spec() == Seq::<Rect>::empty(),
    {
        unimplemented!()
    }
}

} // verus!
