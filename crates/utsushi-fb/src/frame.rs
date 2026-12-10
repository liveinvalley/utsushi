//! A captured frame: BGRA32 pixels, rows `stride` bytes apart.

use crate::rect::FrameSize;
use vstd::prelude::*;

/// Bytes per pixel of a captured frame (BGRA, 8 bits each).
#[verus_verify]
pub const FRAME_BYTES_PER_PIXEL: usize = 4;

verus! {

/// The acceptance rule of [`FrameRef::new`]: `stride >= 4 * width` and `len`
/// bytes hold every row (`stride * (height - 1) + 4 * width`, or 0 if the
/// frame is empty). Fixed by approval.
pub open spec fn frame_is_valid(len: int, size: FrameSize, stride: int) -> bool {
    let row = 4 * size.width;
    let needed = if size.width == 0 || size.height == 0 {
        0
    } else {
        stride * (size.height - 1) + row
    };
    stride >= row && len >= needed
}

} // verus!

/// A borrowed BGRA32 frame. Pixel `(x, y)` is the 4 bytes at
/// `y * stride + 4 * x`: blue, green, red, then a byte that is ignored.
#[verus_verify]
#[derive(Clone, Copy, Debug)]
pub struct FrameRef<'a> {
    pixels: &'a [u8],
    size: FrameSize,
    stride: usize,
}

verus! {

impl<'a> FrameRef<'a> {
    /// The bytes; given their meaning by [`FrameRef::pixels`].
    pub closed spec fn pixels_spec(&self) -> Seq<u8> {
        self.pixels@
    }

    /// Given its meaning by [`FrameRef::size`].
    pub closed spec fn size_spec(&self) -> FrameSize {
        self.size
    }

    /// Given its meaning by [`FrameRef::stride`].
    pub closed spec fn stride_spec(&self) -> int {
        self.stride as int
    }

    /// Internal invariant: proof facts only, established by [`FrameRef::new`].
    #[verifier::type_invariant]
    closed spec fn inv(&self) -> bool {
        &&& frame_is_valid(self.pixels@.len() as int, self.size, self.stride as int)
        &&& self.pixels@.len() <= usize::MAX
    }
}

} // verus!

#[verus_verify]
impl<'a> FrameRef<'a> {
    /// `None` unless `stride >= 4 * width` and `pixels` holds every row
    /// (`stride * (height - 1) + 4 * width` bytes, or 0 if the frame is empty),
    /// computed without overflow.
    #[verus_spec(r =>
        ensures
            r.is_some() == frame_is_valid(pixels@.len() as int, size, stride as int),
            r matches Some(f) ==> f.pixels_spec() == pixels@ && f.size_spec() == size
                && f.stride_spec() == stride,
    )]
    pub fn new(pixels: &'a [u8], size: FrameSize, stride: usize) -> Option<Self> {
        let row = size.width as u128 * FRAME_BYTES_PER_PIXEL as u128;
        if (stride as u128) < row {
            return None;
        }
        let needed: u128 = if size.width == 0 || size.height == 0 {
            0
        } else {
            proof! {
                vstd::arithmetic::mul::lemma_mul_upper_bound(
                    stride as int,
                    usize::MAX as int,
                    (size.height - 1) as int,
                    u32::MAX as int,
                );
            }
            stride as u128 * (size.height - 1) as u128 + row
        };
        if (pixels.len() as u128) < needed {
            return None;
        }
        Some(Self {
            pixels,
            size,
            stride,
        })
    }

    /// The acceptance rule holds for every frame (the type invariant).
    /// Does nothing at run time; makes the invariant available to callers' proofs.
    #[inline(always)]
    #[verus_spec(
        ensures
            frame_is_valid(self.pixels_spec().len() as int, self.size_spec(), self.stride_spec()),
            self.pixels_spec().len() <= usize::MAX,
    )]
    pub(crate) fn prove_valid(&self) {
        proof! {
            use_type_invariant(self);
        }
    }

    #[verus_spec(r =>
        ensures
            r@ == self.pixels_spec(),
    )]
    pub fn pixels(&self) -> &'a [u8] {
        self.pixels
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
            r == self.stride_spec(),
    )]
    pub fn stride(&self) -> usize {
        self.stride
    }
}
