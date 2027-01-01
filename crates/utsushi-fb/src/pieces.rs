//! Damage cut into the rectangles of ZRLE and Tight.
//!
//! E-4 (P5 instruction §4.2) is stated by the `ensures` of [`pieces`] and by
//! [`pieces_partition`], as F-9 is for Raw in [`crate::strips`]. The cuts lie on a
//! grid of the **frame**, not of the damage: so a part of the screen falls into
//! the same cells every time, and looks the same every time.

use crate::frame::FrameRef;
use crate::rect::*;
use vstd::prelude::*;

/// The sides of a cell of the grid on which pictures are told from text. It is
/// also the height of every piece, and the side of a tile of ZRLE.
#[verus_verify]
pub const CELL: u32 = 64;

/// The most pixels side by side in a piece: the limit of Tight.
#[verus_verify]
pub const MAX_PIECE_WIDTH: u32 = 2048;

/// A rectangle to encode.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub rect: Rect,
    /// It goes as JPEG.
    pub jpeg: bool,
}

verus! {

/// The cell of the frame with this column and row: 64×64, less at the right and
/// the lower edge.
pub open spec fn cell(size: FrameSize, column: int, row: int) -> Rect {
    let (x, y) = (column * CELL, row * CELL);
    Rect {
        x: x as u32,
        y: y as u32,
        w: (if size.width - x < CELL { size.width - x } else { CELL as int }) as u32,
        h: (if size.height - y < CELL { size.height - y } else { CELL as int }) as u32,
    }
}

/// What a piece has to be: inside the frame, in one row of cells, and no wider
/// than Tight allows.
pub open spec fn piece_ok(r: Rect, size: FrameSize) -> bool {
    &&& !empty(r)
    &&& inside_frame(r, size)
    &&& r.w <= MAX_PIECE_WIDTH
    &&& r.y as int / CELL as int == (bottom(r) - 1) / CELL as int
}

/// The block of the coarse grid, 2048×64, in column `i` and row `j`.
pub open spec fn block(i: int, j: int) -> Rect {
    Rect {
        x: (i * MAX_PIECE_WIDTH) as u32,
        y: (j * CELL) as u32,
        w: MAX_PIECE_WIDTH,
        h: CELL,
    }
}

/// The rectangles of `ps`.
pub open spec fn rects_of(ps: Seq<Piece>) -> Seq<Rect> {
    ps.map_values(|p: Piece| p.rect)
}

/// No pixel is in two of them.
pub open spec fn disjoint(rs: Seq<Rect>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < rs.len() ==> !overlap(#[trigger] rs[i], #[trigger] rs[j])
}

/// E-4 for one rectangle: its pieces cover exactly its pixels, and no two of them
/// have a pixel in common.
pub open spec fn partition(r: Rect, rs: Seq<Rect>) -> bool {
    &&& forall|x: int, y: int| #[trigger] covers(r, x, y) <==> covered(rs, x, y)
    &&& disjoint(rs)
}

/// Cuts one rectangle. `picture` says of a cell of the frame, by column and row,
/// whether it goes as JPEG; neighbours that do, and neighbours that do not, go
/// together.
pub fn cut(r: Rect, size: FrameSize, picture: &[bool], columns: usize) -> (ps: Vec<Piece>)
    requires
        size.width <= 65_535,
        size.height <= 65_535,
        !empty(r),
        inside_frame(r, size),
        picture@.len() == 0 || columns == (size.width + CELL - 1) / CELL as int && picture@.len()
            == columns * ((size.height + CELL - 1) / CELL as int),
    ensures
        partition(r, rects_of(ps@)),
        forall|k: int| 0 <= k < ps@.len() ==> piece_ok((#[trigger] ps@[k]).rect, size),
        // A piece is JPEG if and only if every cell it touches is a picture.
        forall|k: int, x: int, y: int|
            0 <= k < ps@.len() && #[trigger] covers(ps@[k].rect, x, y) ==> ps@[k].jpeg == (
            picture@.len() > 0 && picture@[(y / CELL as int) * columns + x / CELL as int]),
{
    unimplemented!()
}

/// How many pieces the blocks of 2048×64 make of `r`.
pub open spec fn blocks_of(r: Rect) -> int {
    if empty(r) {
        0
    } else {
        ((right(r) - 1) / MAX_PIECE_WIDTH as int - r.x as int / MAX_PIECE_WIDTH as int + 1) * ((
        bottom(r) - 1) / CELL as int - r.y as int / CELL as int + 1)
    }
}

pub open spec fn blocks_needed(rects: Seq<Rect>) -> int
    decreases rects.len(),
{
    if rects.len() == 0 {
        0
    } else {
        blocks_needed(rects.drop_last()) + blocks_of(rects.last())
    }
}

/// Cuts the damage of an update. `frame` is given if JPEG is allowed: then each
/// cell that the damage touches is looked at ([`is_picture`]). If that makes more
/// than [`crate::strips::MAX_STRIPS`] pieces, none goes as JPEG; if there are
/// still too many, the pieces of one rectangle around all of them are sent.
///
/// E-4: every pixel of `rects` is covered, every piece is within the limits, and
/// if the pieces are not too many, no other pixel is covered.
pub fn pieces(rects: &[Rect], size: FrameSize, frame: Option<&FrameRef<'_>>) -> (r: Vec<Piece>)
    requires
        size.width <= 65_535,
        size.height <= 65_535,
        frame matches Some(f) ==> f.size_spec() == size,
        forall|i: int| 0 <= i < rects@.len() ==> inside_frame(#[trigger] rects@[i], size),
    ensures
        r@.len() <= crate::strips::MAX_STRIPS,
        forall|k: int| 0 <= k < r@.len() ==> piece_ok((#[trigger] r@[k]).rect, size),
        forall|x: int, y: int|
            covered(rects@, x, y) ==> #[trigger] covered(rects_of(r@), x, y),
        blocks_needed(rects@) <= crate::strips::MAX_STRIPS ==> forall|x: int, y: int| #[trigger]
            covered(rects_of(r@), x, y) ==> covered(rects@, x, y),
        // E-3: without leave, no JPEG.
        frame is None ==> forall|k: int| 0 <= k < r@.len() ==> !(#[trigger] r@[k]).jpeg,
{
    unimplemented!()
}

/// E-4: the blocks alone cut a rectangle without a gap and without an overlap.
pub proof fn pieces_partition(r: Rect, size: FrameSize)
    requires
        size.width <= 65_535,
        size.height <= 65_535,
        !empty(r),
        inside_frame(r, size),
    ensures
        1 <= blocks_of(r) <= 32 * 1024,
        // Each pixel lies in one block, and only in that one.
        forall|x: int, y: int| #[trigger]
            covers(r, x, y) ==> covers(block(x / MAX_PIECE_WIDTH as int, y / CELL as int), x, y),
        forall|i: int, j: int, k: int, l: int|
            0 <= i < 32 && 0 <= k < 32 && 0 <= j < 1024 && 0 <= l < 1024 && (i != k || j != l)
                ==> !overlap(#[trigger] block(i, j), #[trigger] block(k, l)),
{
    let (i, j) = (
        (right(r) - 1) / MAX_PIECE_WIDTH as int - r.x as int / MAX_PIECE_WIDTH as int + 1,
        (bottom(r) - 1) / CELL as int - r.y as int / CELL as int + 1,
    );
    assert(1 <= i * j <= 32 * 1024) by (nonlinear_arith)
        requires
            1 <= i <= 32,
            1 <= j <= 1024,
    ;
}

/// Whether a cell of the frame looks like a photo (P5 specifications §3.3): fewer
/// than half of its pixels have the colour of the pixel to their left or above,
/// and it has more than 1,280 colours. It depends on the pixels of the cell and
/// on nothing else, as its arguments show. No property rests on the answer, so
/// its meaning is left to tests.
pub fn is_picture(frame: &FrameRef<'_>, cell: Rect) -> bool
    requires
        inside_frame(cell, frame.size_spec()),
        cell.w <= CELL,
        cell.h <= CELL,
{
    unimplemented!()
}

} // verus!
