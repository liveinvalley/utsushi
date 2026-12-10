//! Comparison of two frames in tiles, for capture back ends without damage
//! information (GDI).
//!
//! F-6 (P1 instruction §4.1) is stated by the `ensures` of [`changed_tiles`],
//! for frames of any size.

use crate::frame::{FRAME_BYTES_PER_PIXEL, FrameRef};
use crate::rect::*;
use vstd::prelude::*;

/// Tiles are `TILE_SIZE` × `TILE_SIZE` pixels, aligned to multiples of
/// `TILE_SIZE`, clipped at the right and bottom edges of the frame.
#[verus_verify]
pub const TILE_SIZE: u32 = 64;

verus! {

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
    let size = new.size();
    let os = old.size();
    if os.width != size.width || os.height != size.height || old.stride() != new.stride() {
        let mut all = Vec::new();
        let full = size.full();
        if !full.is_empty() {
            all.push(full);
        }
        return all;
    }
    old.prove_valid();
    new.prove_valid();
    let a = old.pixels();
    let b = new.pixels();
    let stride = new.stride();
    let mut tiles: Vec<Rect> = Vec::new();
    let mut ty: u32 = 0;
    while ty < size.height
        invariant
            size == new.size_spec(),
            size == old.size_spec(),
            stride == new.stride_spec(),
            stride == old.stride_spec(),
            a@ == old.pixels_spec(),
            b@ == new.pixels_spec(),
            crate::frame::frame_is_valid(a@.len() as int, size, stride as int),
            crate::frame::frame_is_valid(b@.len() as int, size, stride as int),
            a@.len() <= usize::MAX,
            forall|i: int| 0 <= i < tiles@.len() ==> inside_frame(#[trigger] tiles@[i], size),
            forall|px: int, py: int|
                in_frame(size, px, py) && py < ty && #[trigger] pixel_differs(a@, b@, stride as int, px, py)
                    ==> covered(tiles@, px, py),
        decreases size.height - ty,
    {
        let th = if size.height - ty < TILE_SIZE { size.height - ty } else { TILE_SIZE };
        let mut tx: u32 = 0;
        while tx < size.width
            invariant
                ty < size.height,
                0 < th <= size.height - ty,
                size == new.size_spec(),
                stride == new.stride_spec(),
                a@ == old.pixels_spec(),
                b@ == new.pixels_spec(),
                crate::frame::frame_is_valid(a@.len() as int, size, stride as int),
                crate::frame::frame_is_valid(b@.len() as int, size, stride as int),
                a@.len() <= usize::MAX,
                forall|i: int| 0 <= i < tiles@.len() ==> inside_frame(#[trigger] tiles@[i], size),
                forall|px: int, py: int|
                    in_frame(size, px, py) && (py < ty || (py < ty + th && px < tx))
                        && #[trigger] pixel_differs(a@, b@, stride as int, px, py) ==> covered(tiles@, px, py),
            decreases size.width - tx,
        {
            let tw = if size.width - tx < TILE_SIZE { size.width - tx } else { TILE_SIZE };
            let tile = Rect::new(tx, ty, tw, th);
            let ghost before = tiles@;
            if tile_differs(a, b, stride, Ghost(size), tile) {
                tiles.push(tile);
                proof {
                    assert forall|px: int, py: int|
                        in_frame(size, px, py) && (py < ty || (py < ty + th && px < tx + tw))
                            && #[trigger] pixel_differs(a@, b@, stride as int, px, py) implies covered(tiles@, px, py) by {
                        if py < ty || px < tx {
                            let k = choose|k: int| 0 <= k < before.len() && #[trigger] covers(before[k], px, py);
                            assert(tiles@[k] == before[k]);
                        } else {
                            assert(covers(tiles@[before.len() as int], px, py));
                        }
                    }
                }
            }
            tx += tw;
        }
        ty += th;
    }
    tiles
}

/// True if `a` and `b` differ in a byte of a row of `tile`. If false, no
/// pixel of the tile differs.
fn tile_differs(a: &[u8], b: &[u8], stride: usize, Ghost(size): Ghost<FrameSize>, tile: Rect) -> (r: bool)
    requires
        crate::frame::frame_is_valid(a@.len() as int, size, stride as int),
        crate::frame::frame_is_valid(b@.len() as int, size, stride as int),
        a@.len() <= usize::MAX,
        !empty(tile),
        inside_frame(tile, size),
    ensures
        !r ==> forall|px: int, py: int|
            covers(tile, px, py) ==> !#[trigger] pixel_differs(a@, b@, stride as int, px, py),
{
    let row_bytes = FRAME_BYTES_PER_PIXEL * tile.w as usize;
    let ghost len = a@.len();
    let mut y = tile.y;
    let ty1 = tile.y + tile.h;
    while y < ty1
        invariant
            tile.y <= y <= ty1,
            ty1 == tile.y + tile.h,
            ty1 <= size.height,
            tile.x + tile.w <= size.width,
            0 < tile.w,
            row_bytes == 4 * tile.w,
            len == a@.len(),
            len <= usize::MAX,
            crate::frame::frame_is_valid(a@.len() as int, size, stride as int),
            crate::frame::frame_is_valid(b@.len() as int, size, stride as int),
            forall|yy: int, kk: int|
                tile.y <= yy < y && 0 <= kk < row_bytes ==> #[trigger] a@[yy * stride + 4 * tile.x + kk]
                    == b@[yy * stride + 4 * tile.x + kk],
        decreases ty1 - y,
    {
        proof {
            vstd::arithmetic::mul::lemma_mul_inequality(y as int, (size.height - 1) as int, stride as int);
            vstd::arithmetic::mul::lemma_mul_is_commutative((size.height - 1) as int, stride as int);
            assert(len >= stride * (size.height - 1) + 4 * size.width);
            assert(b@.len() >= stride * (size.height - 1) + 4 * size.width);
        }
        let start = y as usize * stride + FRAME_BYTES_PER_PIXEL * tile.x as usize;
        let mut k: usize = 0;
        while k < row_bytes
            invariant
                tile.y <= y < ty1,
                ty1 <= size.height,
                tile.x + tile.w <= size.width,
                row_bytes == 4 * tile.w,
                start == y * stride + 4 * tile.x,
                start + row_bytes <= a@.len(),
                start + row_bytes <= b@.len(),
                forall|yy: int, kk: int|
                    tile.y <= yy < y && 0 <= kk < row_bytes ==> #[trigger] a@[yy * stride + 4 * tile.x + kk]
                        == b@[yy * stride + 4 * tile.x + kk],
                forall|kk: int| 0 <= kk < k ==> #[trigger] a@[start + kk] == b@[start + kk],
            decreases row_bytes - k,
        {
            if a[start + k] != b[start + k] {
                return true;
            }
            k += 1;
        }
        proof {
            assert forall|yy: int, kk: int|
                tile.y <= yy < y + 1 && 0 <= kk < row_bytes implies #[trigger] a@[yy * stride + 4 * tile.x + kk]
                    == b@[yy * stride + 4 * tile.x + kk] by {
                if yy == y {
                    assert(a@[start + kk] == b@[start + kk]);
                }
            }
        }
        y += 1;
    }
    proof {
        assert forall|px: int, py: int| covers(tile, px, py) implies !#[trigger] pixel_differs(
            a@,
            b@,
            stride as int,
            px,
            py,
        ) by {
            assert forall|k: int| 0 <= k < 4 implies #[trigger] a@[py * stride + 4 * px + k] == b@[py * stride
                + 4 * px + k] by {
                let kk = 4 * (px - tile.x) + k;
                assert(py * stride + 4 * px + k == py * stride + 4 * tile.x + kk);
                assert(a@[py * stride + 4 * tile.x + kk] == b@[py * stride + 4 * tile.x + kk]);
            }
        }
    }
    false
}

} // verus!
