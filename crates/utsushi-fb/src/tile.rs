//! Comparison of two frames in tiles, for capture back ends without damage
//! information (GDI).
//!
//! F-6 (P1 instruction §4.1) is stated by the `ensures` of [`changed_tiles`],
//! for frames of any size.

use crate::frame::FrameRef;
use crate::rect::*;
use vstd::prelude::*;

verus! {

/// Tiles are `TILE_SIZE` × `TILE_SIZE` pixels, aligned to multiples of
/// `TILE_SIZE`, clipped at the right and bottom edges of the frame.
pub const TILE_SIZE: u32 = 64;

/// The pixel `(px, py)` differs in any of its 4 bytes between two frames with
/// the same stride. Fixed by approval.
pub open spec fn pixel_differs(a: Seq<u8>, b: Seq<u8>, stride: int, px: int, py: int) -> bool {
    exists|k: int| 0 <= k < 4 && #[trigger] a[py * stride + 4 * px + k] != b[py * stride + 4 * px + k]
}

/// The tiles in which `old` and `new` differ in any of the 4 bytes of a pixel.
/// If the frames differ in size or stride, the result is the whole of `new`.
///
/// F-6: every returned tile lies inside the frame; for frames of equal size and
/// stride, every pixel that differs lies in a returned tile.
pub fn changed_tiles(old: &FrameRef<'_>, new: &FrameRef<'_>) -> (r: Vec<Rect>)
    ensures
        forall|i: int| 0 <= i < r@.len() ==> inside_frame(#[trigger] r@[i], new.size_spec()),
        old.size_spec() == new.size_spec() && old.stride_spec() == new.stride_spec() ==> forall|
            px: int,
            py: int,
        |
            in_frame(new.size_spec(), px, py) && #[trigger] pixel_differs(
                old.pixels_spec(),
                new.pixels_spec(),
                new.stride_spec(),
                px,
                py,
            ) ==> covered(r@, px, py),
{
    unimplemented!()
}

} // verus!
