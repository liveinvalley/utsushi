//! Damage cut into the rectangles of ZRLE and Tight.
//!
//! E-4 (P5 instruction §4.2) is stated by the `ensures` of [`pieces`] and by
//! [`pieces_partition`], as F-9 is for Raw in [`crate::strips`]. The cuts lie on a
//! grid of the **frame**, not of the damage: so a part of the screen falls into
//! the same cells every time, and looks the same every time.

use crate::frame::FrameRef;
use crate::rect::*;
use crate::strips::{MAX_STRIPS, bounds};
use vstd::prelude::*;

/// The sides of a cell of the grid on which pictures are told from text. It is
/// also the height of every piece, and the side of a tile of ZRLE.
#[verus_verify]
pub const CELL: u32 = 64;

/// The most pixels side by side in a piece: the limit of Tight.
#[verus_verify]
pub const MAX_PIECE_WIDTH: u32 = 2048;

/// More colours than this make a cell a picture, if its pixels also differ.
#[verus_verify]
const PICTURE_COLOURS: usize = 1280;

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

/// What is done of `r` when all above `y` is, and of the row of cells from `y` to
/// `end` all left of `x`.
spec fn done(r: Rect, x: int, y: int, end: int, px: int, py: int) -> bool {
    covers(r, px, py) && (py < y || py < end && px < x)
}

/// The cell of a pixel is a picture.
spec fn says(picture: Seq<bool>, columns: int, x: int, y: int) -> bool {
    picture.len() > 0 && picture[(y / CELL as int) * columns + x / CELL as int]
}

spec fn map_fits(picture: Seq<bool>, columns: int, size: FrameSize) -> bool {
    picture.len() == 0 || columns == (size.width + CELL - 1) / CELL as int && picture.len()
        == columns * ((size.height + CELL - 1) / CELL as int)
}

/// Appends the pieces of `r`; see [`cut`]. Without pictures they are its blocks.
fn cut_into(r: Rect, size: FrameSize, picture: &[bool], columns: usize, out: &mut Vec<Piece>)
    requires
        size.width <= 65_535,
        size.height <= 65_535,
        !empty(r),
        inside_frame(r, size),
        map_fits(picture@, columns as int, size),
    ensures
        final(out)@.len() >= old(out)@.len(),
        final(out)@.take(old(out)@.len() as int) == old(out)@,
        partition(r, rects_of(final(out)@.skip(old(out)@.len() as int))),
        forall|k: int|
            old(out)@.len() <= k < final(out)@.len() ==> piece_ok(
                (#[trigger] final(out)@[k]).rect,
                size,
            ),
        forall|k: int, x: int, y: int|
            old(out)@.len() <= k < final(out)@.len() && #[trigger] covers(
                final(out)@[k].rect,
                x,
                y,
            ) ==> final(out)@[k].jpeg == says(picture@, columns as int, x, y),
        picture@.len() == 0 ==> final(out)@.len() == old(out)@.len() + blocks_of(r),
{
    let ghost had = out@.len() as int;
    let ghost map = picture@;
    let ghost columns_ = columns as int;
    let (far, low) = (r.x + r.w, r.y + r.h);
    let ghost wide = (far - 1) / MAX_PIECE_WIDTH as int - r.x as int / MAX_PIECE_WIDTH as int + 1;
    let ghost first_row = r.y as int / CELL as int;
    let ghost mut rows: int = 0;
    let mut y = r.y;
    assert(0 * wide == 0);
    while y < low
        invariant
            size.width <= 65_535,
            size.height <= 65_535,
            !empty(r),
            inside_frame(r, size),
            map_fits(map, columns_, size),
            map == picture@,
            columns_ == columns,
            far == right(r),
            low == bottom(r),
            r.y <= y <= low,
            had == old(out)@.len(),
            had <= out@.len(),
            out@.take(had) == old(out)@,
            wide == (far - 1) / MAX_PIECE_WIDTH as int - r.x as int / MAX_PIECE_WIDTH as int + 1,
            first_row == r.y as int / CELL as int,
            rows >= 0,
            y < low ==> rows == y as int / CELL as int - first_row,
            y == low ==> rows == (low - 1) / CELL as int - first_row + 1,
            map.len() == 0 ==> out@.len() == had + rows * wide,
            all_right(out@, had, r, size, map, columns_, r.x as int, y as int, y as int),
        decreases low - y,
    {
        let next = (y / CELL + 1) * CELL;
        let end = if next < low { next } else { low };
        let row = (y / CELL) as usize;
        let ghost at_row = out@.len() as int;
        let mut x = r.x;
        let ghost mut blocks: int = 0;
        proof {
            lemma_row_begins(out@, had, r, size, map, columns_, y as int, end as int);
        }
        while x < far
            invariant
                size.width <= 65_535,
                size.height <= 65_535,
                !empty(r),
                inside_frame(r, size),
                map_fits(map, columns_, size),
                map == picture@,
                columns_ == columns,
                far == right(r),
                low == bottom(r),
                r.y <= y < end <= low,
                row == y / CELL,
                end <= (row + 1) * CELL,
                r.x <= x <= far,
                had == old(out)@.len(),
                had <= at_row <= out@.len(),
                out@.take(had) == old(out)@,
                wide == (far - 1) / MAX_PIECE_WIDTH as int - r.x as int / MAX_PIECE_WIDTH as int
                    + 1,
                blocks >= 0,
                map.len() == 0 ==> out@.len() == at_row + blocks,
                map.len() == 0 && x < far ==> blocks == x as int / MAX_PIECE_WIDTH as int
                    - r.x as int / MAX_PIECE_WIDTH as int,
                map.len() == 0 && x == far ==> blocks == wide,
                all_right(out@, had, r, size, map, columns_, x as int, y as int, end as int),
            decreases far - x,
        {
            let jpeg = look(picture, columns, size, x, y);
            let edge = (x / CELL + 1) * CELL;
            let mut to = if edge < far { edge } else { far };
            while to < far && to % MAX_PIECE_WIDTH != 0 && look(picture, columns, size, to, y)
                == jpeg
                invariant
                    size.width <= 65_535,
                    size.height <= 65_535,
                    inside_frame(r, size),
                    !empty(r),
                    map_fits(map, columns_, size),
                    map == picture@,
                    columns_ == columns,
                    far == right(r),
                    low == bottom(r),
                    r.y <= y < low,
                    r.x <= x < to <= far,
                    to < far ==> to % CELL == 0,
                    to <= (x / MAX_PIECE_WIDTH + 1) * MAX_PIECE_WIDTH,
                    map.len() == 0 ==> !jpeg,
                    forall|px: int| x <= px < to ==> #[trigger] says(map, columns_, px, y as int)
                        == jpeg,
                ensures
                    map.len() == 0 && to < far ==> to % MAX_PIECE_WIDTH == 0,
                decreases far - to,
            {
                let ghost before = to;
                to = if far - to > CELL { to + CELL } else { far };
                proof {
                    assert(before + 64 <= (x / 2048 + 1) * 2048);
                    assert forall|px: int| x <= px < to implies #[trigger] says(
                        map,
                        columns_,
                        px,
                        y as int,
                    ) == jpeg by {
                        if px >= before {
                            assert(px / 64 == before as int / 64);
                            assert(says(map, columns_, before as int, y as int) == jpeg);
                        } else {
                            assert(says(map, columns_, px, y as int) == jpeg);
                        }
                    }
                }
            }
            let ghost before = out@;
            let piece = Piece { rect: Rect::new(x, y, to - x, end - y), jpeg };
            out.push(piece);
            proof {
                lemma_one_more(
                    before,
                    piece,
                    had,
                    r,
                    size,
                    map,
                    columns_,
                    x as int,
                    to as int,
                    y as int,
                    end as int,
                );
                assert(out@.take(had) =~= before.take(had));
                blocks = blocks + 1;
            }
            x = to;
        }
        proof {
            assert((rows + 1) * wide == rows * wide + wide) by (nonlinear_arith);
            rows = rows + 1;
            lemma_next_row(out@, had, r, size, map, columns_, y as int, end as int);
        }
        y = end;
    }
    proof {
        let new = out@.skip(had);
        let rs = rects_of(new);
        assert forall|px: int, py: int| #[trigger] covers(r, px, py) <==> covered(rs, px, py) by {
            if covers(r, px, py) {
                assert(done(r, r.x as int, y as int, y as int, px, py));
                let k = choose|k: int|
                    had <= k < out@.len() && #[trigger] covers(out@[k].rect, px, py);
                assert(rs[k - had] == out@[k].rect);
                assert(covers(rs[k - had], px, py));
            }
            if covered(rs, px, py) {
                let k = choose|k: int| 0 <= k < rs.len() && #[trigger] covers(rs[k], px, py);
                assert(covers(out@[k + had].rect, px, py));
            }
        }
        assert forall|i: int, j: int| 0 <= i < j < rs.len() implies !overlap(
            #[trigger] rs[i],
            #[trigger] rs[j],
        ) by {
            assert(!overlap(out@[i + had].rect, out@[j + had].rect));
        }
        assert(rows * wide == wide * rows) by (nonlinear_arith);
    }
}

/// The pieces from `had` on are right, and they cover exactly what is done.
spec fn all_right(
    ps: Seq<Piece>,
    had: int,
    r: Rect,
    size: FrameSize,
    picture: Seq<bool>,
    columns: int,
    x: int,
    y: int,
    end: int,
) -> bool {
    &&& forall|k: int| had <= k < ps.len() ==> piece_ok((#[trigger] ps[k]).rect, size)
    &&& forall|k: int, px: int, py: int|
        had <= k < ps.len() && #[trigger] covers(ps[k].rect, px, py) ==> {
            &&& ps[k].jpeg == says(picture, columns, px, py)
            &&& done(r, x, y, end, px, py)
        }
    &&& forall|px: int, py: int| #[trigger]
        done(r, x, y, end, px, py) ==> exists|k: int|
            had <= k < ps.len() && #[trigger] covers(ps[k].rect, px, py)
    &&& forall|i: int, j: int|
        had <= i < j < ps.len() ==> !overlap((#[trigger] ps[i]).rect, (#[trigger] ps[j]).rect)
}

proof fn lemma_one_more(
    ps: Seq<Piece>,
    p: Piece,
    had: int,
    r: Rect,
    size: FrameSize,
    picture: Seq<bool>,
    columns: int,
    x: int,
    to: int,
    y: int,
    end: int,
)
    requires
        size.width <= 65_535,
        size.height <= 65_535,
        0 <= had <= ps.len(),
        inside_frame(r, size),
        r.x <= x < to <= right(r),
        r.y <= y < end <= bottom(r),
        to <= (x / MAX_PIECE_WIDTH as int + 1) * MAX_PIECE_WIDTH,
        end <= (y / CELL as int + 1) * CELL,
        all_right(ps, had, r, size, picture, columns, x, y, end),
        p.rect == (Rect { x: x as u32, y: y as u32, w: (to - x) as u32, h: (end - y) as u32 }),
        forall|px: int| x <= px < to ==> #[trigger] says(picture, columns, px, y) == p.jpeg,
    ensures
        all_right(ps.push(p), had, r, size, picture, columns, to, y, end),
{
    let all = ps.push(p);
    let last = ps.len() as int;
    assert(piece_ok(p.rect, size));
    assert forall|k: int| had <= k < all.len() implies piece_ok((#[trigger] all[k]).rect, size) by {
        if k < last {
            assert(all[k] == ps[k]);
        }
    }
    assert forall|k: int, px: int, py: int|
        had <= k < all.len() && #[trigger] covers(all[k].rect, px, py) implies {
        &&& all[k].jpeg == says(picture, columns, px, py)
        &&& done(r, to, y, end, px, py)
    } by {
        if k < last {
            assert(covers(ps[k].rect, px, py));
        } else {
            assert(py / 64 == y / 64);
            assert(says(picture, columns, px, y) == p.jpeg);
        }
    }
    assert forall|px: int, py: int| #[trigger] done(r, to, y, end, px, py) implies exists|k: int|
        had <= k < all.len() && #[trigger] covers(all[k].rect, px, py) by {
        if done(r, x, y, end, px, py) {
            let k = choose|k: int| had <= k < ps.len() && #[trigger] covers(ps[k].rect, px, py);
            assert(covers(all[k].rect, px, py));
        } else {
            assert(covers(all[last].rect, px, py));
        }
    }
    assert forall|i: int, j: int| had <= i < j < all.len() implies !overlap(
        (#[trigger] all[i]).rect,
        (#[trigger] all[j]).rect,
    ) by {
        if j < last {
            assert(!overlap(ps[i].rect, ps[j].rect));
        } else {
            assert forall|px: int, py: int| #[trigger] covers(all[i].rect, px, py) implies !covers(
                p.rect,
                px,
                py,
            ) by {
                assert(covers(ps[i].rect, px, py));
                assert(done(r, x, y, end, px, py));
            }
        }
    }
}

/// A row of which nothing is done yet adds nothing.
proof fn lemma_row_begins(
    ps: Seq<Piece>,
    had: int,
    r: Rect,
    size: FrameSize,
    picture: Seq<bool>,
    columns: int,
    y: int,
    end: int,
)
    requires
        y < end,
        all_right(ps, had, r, size, picture, columns, r.x as int, y, y),
    ensures
        all_right(ps, had, r, size, picture, columns, r.x as int, y, end),
{
    assert forall|px: int, py: int| #[trigger] done(r, r.x as int, y, end, px, py) implies exists|
        k: int,
    | had <= k < ps.len() && #[trigger] covers(ps[k].rect, px, py) by {
        assert(done(r, r.x as int, y, y, px, py));
    }
    assert forall|k: int, px: int, py: int|
        had <= k < ps.len() && #[trigger] covers(ps[k].rect, px, py) implies {
        &&& ps[k].jpeg == says(picture, columns, px, py)
        &&& done(r, r.x as int, y, end, px, py)
    } by {
        assert(done(r, r.x as int, y, y, px, py));
    }
}

/// A row that is done to its end is done.
proof fn lemma_next_row(
    ps: Seq<Piece>,
    had: int,
    r: Rect,
    size: FrameSize,
    picture: Seq<bool>,
    columns: int,
    y: int,
    end: int,
)
    requires
        y < end,
        all_right(ps, had, r, size, picture, columns, right(r), y, end),
    ensures
        all_right(ps, had, r, size, picture, columns, r.x as int, end, end),
{
    assert forall|px: int, py: int| #[trigger] done(r, r.x as int, end, end, px, py) implies exists|
        k: int,
    | had <= k < ps.len() && #[trigger] covers(ps[k].rect, px, py) by {
        assert(done(r, right(r), y, end, px, py));
    }
    assert forall|k: int, px: int, py: int|
        had <= k < ps.len() && #[trigger] covers(ps[k].rect, px, py) implies {
        &&& ps[k].jpeg == says(picture, columns, px, py)
        &&& done(r, r.x as int, end, end, px, py)
    } by {
        assert(done(r, right(r), y, end, px, py));
    }
}

/// Column and row of a pixel's cell, as a place in the list.
proof fn lemma_cell_index(columns: int, rows: int, column: int, row: int)
    requires
        0 <= column < columns,
        0 <= row < rows,
    ensures
        0 <= row * columns + column < columns * rows,
{
    assert(0 <= row * columns + column < columns * rows) by (nonlinear_arith)
        requires
            0 <= column < columns,
            0 <= row < rows,
    ;
}

/// What the list says of the pixel's cell.
fn look(picture: &[bool], columns: usize, size: FrameSize, x: u32, y: u32) -> (r: bool)
    requires
        size.width <= 65_535,
        size.height <= 65_535,
        map_fits(picture@, columns as int, size),
        x < size.width,
        y < size.height,
    ensures
        r == says(picture@, columns as int, x as int, y as int),
{
    if picture.is_empty() {
        return false;
    }
    let (column, row) = ((x / CELL) as usize, (y / CELL) as usize);
    proof {
        lemma_cell_index(
            columns as int,
            (size.height + CELL - 1) / CELL as int,
            column as int,
            row as int,
        );
        assert(row * columns <= 1024 * 1024) by (nonlinear_arith)
            requires
                row <= 1024,
                columns <= 1024,
        ;
    }
    picture[row * columns + column]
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
    let mut out: Vec<Piece> = Vec::new();
    cut_into(r, size, picture, columns, &mut out);
    assert(out@.skip(0) =~= out@);
    out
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

/// Part of a list needs no more blocks than all of it.
proof fn lemma_blocks_grow(rects: Seq<Rect>, k: int)
    requires
        0 <= k <= rects.len(),
    ensures
        0 <= blocks_needed(rects.take(k)) <= blocks_needed(rects),
    decreases rects.len(),
{
    if rects.len() > 0 {
        lemma_blocks_count(rects.last());
        if k == rects.len() {
            lemma_blocks_grow(rects.drop_last(), k - 1);
            assert(rects.take(k) =~= rects);
        } else {
            lemma_blocks_grow(rects.drop_last(), k);
            assert(rects.drop_last().take(k) =~= rects.take(k));
        }
    } else {
        assert(rects.take(k) =~= rects);
    }
}

proof fn lemma_blocks_count(r: Rect)
    ensures
        0 <= blocks_of(r),
{
    if !empty(r) {
        let (i, j) = (
            (right(r) - 1) / MAX_PIECE_WIDTH as int - r.x as int / MAX_PIECE_WIDTH as int + 1,
            (bottom(r) - 1) / CELL as int - r.y as int / CELL as int + 1,
        );
        assert(0 <= i * j) by (nonlinear_arith)
            requires
                0 <= i,
                0 <= j,
        ;
    }
}

/// A piece that is not empty has a pixel, which says that it is no picture.
proof fn lemma_no_picture(ps: Seq<Piece>)
    requires
        forall|k: int| 0 <= k < ps.len() ==> !empty((#[trigger] ps[k]).rect),
        forall|k: int, x: int, y: int|
            0 <= k < ps.len() && #[trigger] covers(ps[k].rect, x, y) ==> !ps[k].jpeg,
    ensures
        forall|k: int| 0 <= k < ps.len() ==> !(#[trigger] ps[k]).jpeg,
{
    assert forall|k: int| 0 <= k < ps.len() implies !(#[trigger] ps[k]).jpeg by {
        let r = ps[k].rect;
        assert(covers(r, r.x as int, r.y as int));
    }
}

/// The pieces of all `rects`. `None` if they are more than an update can count;
/// without pictures only if the blocks are.
fn cut_list(rects: &[Rect], size: FrameSize, picture: &[bool], columns: usize) -> (r: Option<
    Vec<Piece>,
>)
    requires
        size.width <= 65_535,
        size.height <= 65_535,
        forall|i: int| 0 <= i < rects@.len() ==> inside_frame(#[trigger] rects@[i], size),
        map_fits(picture@, columns as int, size),
    ensures
        r is None && picture@.len() == 0 ==> blocks_needed(rects@) > MAX_STRIPS,
        r matches Some(ps) ==> {
            &&& ps@.len() <= MAX_STRIPS
            &&& forall|k: int| 0 <= k < ps@.len() ==> piece_ok((#[trigger] ps@[k]).rect, size)
            &&& forall|x: int, y: int| #[trigger]
                covered(rects_of(ps@), x, y) <==> covered(rects@, x, y)
            &&& picture@.len() == 0 ==> forall|k: int|
                0 <= k < ps@.len() ==> !(#[trigger] ps@[k]).jpeg
        },
{
    let mut out: Vec<Piece> = Vec::new();
    let mut i = 0;
    while i < rects.len()
        invariant
            i <= rects@.len(),
            size.width <= 65_535,
            size.height <= 65_535,
            forall|j: int| 0 <= j < rects@.len() ==> inside_frame(#[trigger] rects@[j], size),
            map_fits(picture@, columns as int, size),
            out@.len() <= MAX_STRIPS,
            picture@.len() == 0 ==> out@.len() == blocks_needed(rects@.take(i as int)),
            forall|k: int| 0 <= k < out@.len() ==> piece_ok((#[trigger] out@[k]).rect, size),
            picture@.len() == 0 ==> forall|k: int| 0 <= k < out@.len() ==> !(#[trigger] out@[k]).jpeg,
            forall|x: int, y: int| #[trigger]
                covered(rects_of(out@), x, y) <==> covered(rects@.take(i as int), x, y),
        decreases rects@.len() - i,
    {
        let next = rects[i];
        let ghost before = out@;
        let ghost (sofar, now) = (rects@.take(i as int), rects@.take(i + 1));
        proof {
            assert(now.drop_last() =~= sofar);
            assert(now =~= sofar.push(next));
            assert(inside_frame(next, size));
        }
        if !next.is_empty() {
            cut_into(next, size, picture, columns, &mut out);
            if out.len() > MAX_STRIPS {
                proof {
                    lemma_blocks_grow(rects@, i + 1);
                }
                return None;
            }
        }
        proof {
            let had = before.len() as int;
            let new = out@.skip(had);
            assert(before =~= out@.take(had));
            assert forall|k: int| 0 <= k < out@.len() implies piece_ok(
                (#[trigger] out@[k]).rect,
                size,
            ) by {
                if k < had {
                    assert(out@[k] == before[k]);
                }
            }
            if picture@.len() == 0 {
                assert forall|k: int| 0 <= k < out@.len() implies !(#[trigger] out@[k]).jpeg by {
                    if k < had {
                        assert(out@[k] == before[k]);
                    } else {
                        let r = out@[k].rect;
                        assert(covers(r, r.x as int, r.y as int));
                    }
                }
            }
            assert forall|x: int, y: int| #[trigger] covered(rects_of(out@), x, y) <==> covered(
                now,
                x,
                y,
            ) by {
                let (a, b) = (rects_of(before), rects_of(out@));
                if covered(a, x, y) {
                    let k = choose|k: int| 0 <= k < a.len() && #[trigger] covers(a[k], x, y);
                    assert(out@[k] == before[k]);
                    assert(covers(b[k], x, y));
                }
                if covers(next, x, y) {
                    let c = rects_of(new);
                    assert(covered(c, x, y));
                    let k = choose|k: int| 0 <= k < c.len() && #[trigger] covers(c[k], x, y);
                    assert(covers(b[had + k], x, y));
                    assert(covers(now[i as int], x, y));
                }
                if covered(b, x, y) {
                    let k = choose|k: int| 0 <= k < b.len() && #[trigger] covers(b[k], x, y);
                    if k < had {
                        assert(out@[k] == before[k]);
                        assert(covers(a[k], x, y));
                    } else {
                        assert(covers(rects_of(new)[k - had], x, y));
                        assert(covered(rects_of(new), x, y));
                        assert(covers(next, x, y));
                    }
                }
                if covered(sofar, x, y) {
                    let k = choose|k: int| 0 <= k < sofar.len() && #[trigger] covers(sofar[k], x, y);
                    assert(covers(now[k], x, y));
                }
                if covered(now, x, y) {
                    let k = choose|k: int| 0 <= k < now.len() && #[trigger] covers(now[k], x, y);
                    if k < i {
                        assert(covers(sofar[k], x, y));
                    }
                }
            }
        }
        i += 1;
    }
    assert(rects@.take(i as int) =~= rects@);
    Some(out)
}

/// Cuts the damage of an update. `frame` is given if JPEG is allowed: then each
/// cell that the damage touches is looked at ([`pictures`]). For the rest see
/// [`pieces_with`].
#[allow(clippy::manual_div_ceil)]
pub fn pieces<R: Rows>(
    rects: &[Rect],
    size: FrameSize,
    frame: Option<&FrameRef<'_>>,
) -> (r: Vec<Piece>)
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
    match frame {
        Some(frame) => {
            let rows = (size.height + CELL - 1) / CELL;
            pieces_with(rects, size, pictures::<R>(rects, size, frame, 0, rows).as_slice())
        },
        None => pieces_with(rects, size, &[]),
    }
}

/// Cuts the damage of an update. `picture` says of each cell of the frame, row by
/// row, whether it goes as JPEG; it is empty if none may (and is taken as empty if it
/// is not of that length). If that makes more than [`crate::strips::MAX_STRIPS`]
/// pieces, none goes as JPEG; if there are still too many, the pieces of one rectangle
/// around all of them are sent.
///
/// E-4: every pixel of `rects` is covered, every piece is within the limits, and
/// if the pieces are not too many, no other pixel is covered.
// `vstd` does not specify `div_ceil`, and Verus takes no `let` after `&&`.
#[allow(clippy::manual_div_ceil, clippy::collapsible_if)]
pub fn pieces_with(rects: &[Rect], size: FrameSize, picture: &[bool]) -> (r: Vec<Piece>)
    requires
        size.width <= 65_535,
        size.height <= 65_535,
        forall|i: int| 0 <= i < rects@.len() ==> inside_frame(#[trigger] rects@[i], size),
    ensures
        r@.len() <= crate::strips::MAX_STRIPS,
        forall|k: int| 0 <= k < r@.len() ==> piece_ok((#[trigger] r@[k]).rect, size),
        forall|x: int, y: int|
            covered(rects@, x, y) ==> #[trigger] covered(rects_of(r@), x, y),
        blocks_needed(rects@) <= crate::strips::MAX_STRIPS ==> forall|x: int, y: int| #[trigger]
            covered(rects_of(r@), x, y) ==> covered(rects@, x, y),
        // E-3: without leave, no JPEG.
        picture@.len() == 0 ==> forall|k: int| 0 <= k < r@.len() ==> !(#[trigger] r@[k]).jpeg,
{
    let (columns, rows) = ((size.width + CELL - 1) / CELL, (size.height + CELL - 1) / CELL);
    proof {
        assert(0 <= columns * rows <= 1024 * 1024) by (nonlinear_arith)
            requires
                0 <= columns <= 1024,
                0 <= rows <= 1024,
        ;
    }
    let fits = !picture.is_empty() && picture.len() == columns as usize * rows as usize;
    if fits {
        if let Some(out) = cut_list(rects, size, picture, columns as usize) {
            return out;
        }
    }
    if let Some(out) = cut_list(rects, size, &[], 0) {
        return out;
    }
    let mut out: Vec<Piece> = Vec::new();
    let around = bounds(rects, size);
    if !around.is_empty() {
        proof {
            pieces_partition(around, size);
        }
        cut_into(around, size, &[], 0, &mut out);
        assert(out@.skip(0) =~= out@);
    }
    proof {
        lemma_no_picture(out@);
        assert forall|x: int, y: int| covered(rects@, x, y) implies #[trigger] covered(
            rects_of(out@),
            x,
            y,
        ) by {
            assert(covers(around, x, y));
        }
    }
    out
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
///
/// The pixels are compared where they are, and it stops as soon as the first half
/// of the rule is settled either way.
pub fn is_picture<R: Rows>(frame: &FrameRef<'_>, cell: Rect) -> bool
    requires
        inside_frame(cell, frame.size_spec()),
        cell.w <= CELL,
        cell.h <= CELL,
{
    if cell.is_empty() {
        return false;
    }
    let mut same: u32 = 0;
    assert(cell.w * cell.h <= 64 * 64) by (nonlinear_arith)
        requires
            cell.w <= 64,
            cell.h <= 64,
    ;
    let all = cell.w * cell.h;
    let mut y: u32 = 0;
    while y < cell.h
        invariant
            y <= cell.h,
            cell.h <= 64,
            0 < cell.w <= 64,
            inside_frame(cell, frame.size_spec()),
            same <= y * 64,
        decreases cell.h - y,
    {
        // Text has neighbours enough long before its last row.
        if same * 2 >= all {
            return false;
        }
        same += alike::<R>(frame, cell, y);
        y += 1;
        // The rows that are left, which can add this much at most.
        assert((cell.h - y) * cell.w <= 64 * 64) by (nonlinear_arith)
            requires
                0 <= cell.h - y <= 64,
                cell.w <= 64,
        ;
        let left = (cell.h - y) * cell.w;
        // A photo has too few, whatever they are.
        if (same + left) * 2 < all {
            break;
        }
    }
    same * 2 < all && more_colours_than(frame, cell, PICTURE_COLOURS)
}

/// How many pixels of row `y` of the cell have the colour of the pixel to their left
/// or above, as far as that one is in the cell.
fn alike<R: Rows>(frame: &FrameRef<'_>, cell: Rect, y: u32) -> (n: u32)
    requires
        inside_frame(cell, frame.size_spec()),
        0 < cell.w <= CELL,
        y < cell.h <= CELL,
    ensures
        n <= cell.w,
{
    frame.prove_valid();
    let (pixels, stride) = (frame.pixels(), frame.stride());
    let ghost size = frame.size_spec();
    let _ = pixels.len();
    proof {
        assert(0 <= (cell.y + y) * stride <= stride * (size.height - 1)) by (nonlinear_arith)
            requires
                0 <= cell.y + y <= size.height - 1,
                0 <= stride,
        ;
        assert(pixels@.len() >= stride * (size.height - 1) + 4 * size.width);
        if y > 0 {
            assert((cell.y + y) * stride == (cell.y + y - 1) * stride + stride)
                by (nonlinear_arith);
            assert(0 <= (cell.y + y - 1) * stride) by (nonlinear_arith)
                requires
                    0 <= cell.y + y - 1,
                    0 <= stride,
            ;
        }
    }
    // The first byte of the row, and of the row above it.
    let row = (cell.y + y) as usize * stride + 4 * cell.x as usize;
    let above = if y > 0 { row - stride } else { row };
    let up = y > 0;
    let bytes = 4 * cell.w as usize;
    // The row and the one above it, each looked up once, so that the loop has no
    // index to check that it cannot see through.
    let here = vstd::slice::slice_subrange(pixels, row, row + bytes);
    let over = vstd::slice::slice_subrange(pixels, above, above + bytes);
    // No proof rests on the count, so it is limited here.
    let n = R::alike(here, over, up);
    if n <= cell.w {
        n
    } else {
        cell.w
    }
}

/// Counts the pixels of a row that have the colour of a neighbour. Verus has no
/// rules for the way of writing it that is fast ([`crate::rows`]), so it promises
/// nothing here and tests show what it counts.
pub trait Rows {
    /// How many pixels of `here` have the first three bytes of the pixel before
    /// them or, if `up`, of the pixel at their place in `over`. The rows are as
    /// long as each other, four bytes a pixel.
    fn alike(here: &[u8], over: &[u8], up: bool) -> u32;
}

/// The colour of a pixel. The byte that no channel uses is set, so none is 0.
fn colour_at(frame: &FrameRef<'_>, x: u32, y: u32) -> u32
    requires
        x < frame.size_spec().width,
        y < frame.size_spec().height,
{
    frame.prove_valid();
    let (pixels, stride) = (frame.pixels(), frame.stride());
    let ghost size = frame.size_spec();
    let _ = pixels.len();
    proof {
        assert(0 <= y * stride <= stride * (size.height - 1)) by (nonlinear_arith)
            requires
                0 <= y <= size.height - 1,
                0 <= stride,
        ;
        assert(pixels@.len() >= stride * (size.height - 1) + 4 * size.width);
    }
    let i = y as usize * stride + 4 * x as usize;
    0xff00_0000 | (pixels[i + 2] as u32) << 16 | (pixels[i + 1] as u32) << 8 | pixels[i] as u32
}

/// Whether the cell has more than `most` different colours.
fn more_colours_than(frame: &FrameRef<'_>, cell: Rect, most: usize) -> bool
    requires
        inside_frame(cell, frame.size_spec()),
        most < 4096,
{
    let mut slots: Vec<u32> = vec![0; 4096];
    let mut found: usize = 0;
    let mut y: u32 = 0;
    while y < cell.h
        invariant
            inside_frame(cell, frame.size_spec()),
            slots@.len() == 4096,
            found <= most < 4096,
        decreases cell.h - y,
    {
        let mut x: u32 = 0;
        while x < cell.w
            invariant
                y < cell.h,
                inside_frame(cell, frame.size_spec()),
                slots@.len() == 4096,
                found <= most < 4096,
            decreases cell.w - x,
        {
            let c = colour_at(frame, cell.x + x, cell.y + y);
            let mut at = (c.wrapping_mul(0x9e37_79b1) >> 20) as usize % 4096;
            // Some slot is free, since there are more of them than colours.
            let mut left: usize = 4096;
            while left > 0 && slots[at] != c && slots[at] != 0
                invariant
                    slots@.len() == 4096,
                    at < 4096,
                decreases left,
            {
                at = (at + 1) % 4096;
                left -= 1;
            }
            if slots[at] != c {
                if found == most {
                    return true;
                }
                slots.set(at, c);
                found += 1;
            }
            x += 1;
        }
        y += 1;
    }
    false
}

/// For each cell of these rows of cells, from `first` and before `end`, whether the
/// damage touches it and it is a picture ([`is_picture`]). The answers for all rows, one
/// part after the other, are what [`pieces_with`] takes; so several threads can look at
/// a frame.
#[allow(clippy::manual_div_ceil)]
pub fn pictures<R: Rows>(
    rects: &[Rect],
    size: FrameSize,
    frame: &FrameRef<'_>,
    first: u32,
    end: u32,
) -> (r: Vec<bool>)
    requires
        size.width <= 65_535,
        size.height <= 65_535,
        frame.size_spec() == size,
        first <= end <= (size.height + CELL - 1) / CELL as int,
        forall|i: int| 0 <= i < rects@.len() ==> inside_frame(#[trigger] rects@[i], size),
    ensures
        r@.len() == (size.width + CELL - 1) / CELL as int * (end - first),
{
    let (columns, rows) = ((size.width + CELL - 1) / CELL, end - first);
    proof {
        assert(0 <= columns * rows <= 1024 * 1024) by (nonlinear_arith)
            requires
                0 <= columns <= 1024,
                0 <= rows <= 1024,
        ;
    }
    let count = columns as usize * rows as usize;
    let mut picture: Vec<bool> = Vec::new();
    picture.resize(count, false);
    let mut seen: Vec<bool> = Vec::new();
    seen.resize(count, false);
    let mut i: usize = 0;
    while i < rects.len()
        invariant
            size.width <= 65_535,
            size.height <= 65_535,
            frame.size_spec() == size,
            forall|i: int| 0 <= i < rects@.len() ==> inside_frame(#[trigger] rects@[i], size),
            columns == (size.width + CELL - 1) / CELL as int,
            rows == end - first,
            first <= end <= (size.height + CELL - 1) / CELL as int,
            count == columns * rows,
            count <= 1024 * 1024,
            picture@.len() == count,
            seen@.len() == count,
        decreases rects@.len() - i,
    {
        let r = rects[i];
        i += 1;
        if r.is_empty() {
            continue;
        }
        assert(inside_frame(r, size));
        let (far, last) = ((r.x + r.w - 1) / CELL, (r.y + r.h - 1) / CELL);
        let low = if last < end { last + 1 } else { end };
        let mut row = if r.y / CELL > first { r.y / CELL } else { first };
        while row < low
            invariant
                size.width <= 65_535,
                size.height <= 65_535,
                frame.size_spec() == size,
                columns == (size.width + CELL - 1) / CELL as int,
                rows == end - first,
            first <= end <= (size.height + CELL - 1) / CELL as int,
                count == columns * rows,
                count <= 1024 * 1024,
                picture@.len() == count,
                seen@.len() == count,
                far < columns,
                far * CELL < size.width,
                first <= row,
                low <= end,
            decreases low - row,
        {
            let mut column = r.x / CELL;
            while column <= far
                invariant
                    size.width <= 65_535,
                    size.height <= 65_535,
                    frame.size_spec() == size,
                    columns == (size.width + CELL - 1) / CELL as int,
                    rows == end - first,
            first <= end <= (size.height + CELL - 1) / CELL as int,
                    count == columns * rows,
                    count <= 1024 * 1024,
                    picture@.len() == count,
                    seen@.len() == count,
                    far < columns,
                    far * CELL < size.width,
                    first <= row < low <= end,
                decreases far + 1 - column,
            {
                proof {
                    lemma_cell_index(columns as int, rows as int, column as int, row - first);
                }
                let at = (row - first) as usize * columns as usize + column as usize;
                if !seen[at] {
                    let (x, y) = (column * CELL, row * CELL);
                    let w = if size.width - x < CELL { size.width - x } else { CELL };
                    let h = if size.height - y < CELL { size.height - y } else { CELL };
                    let is = is_picture::<R>(frame, Rect::new(x, y, w, h));
                    picture.set(at, is);
                    seen.set(at, true);
                }
                column += 1;
            }
            row += 1;
        }
    }
    picture
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rows::Chunks;

    /// The rule of [`is_picture`], written down as the specifications have it.
    fn rule(frame: &FrameRef<'_>, cell: Rect) -> bool {
        let at = |x: u32, y: u32| {
            let i = (cell.y + y) as usize * frame.stride() + 4 * (cell.x + x) as usize;
            let p = frame.pixels();
            [p[i], p[i + 1], p[i + 2]]
        };
        let (mut same, mut colours) = (0, std::collections::HashSet::new());
        for y in 0..cell.h {
            for x in 0..cell.w {
                let c = at(x, y);
                same += u32::from(x > 0 && at(x - 1, y) == c || y > 0 && at(x, y - 1) == c);
                colours.insert(c);
            }
        }
        same * 2 < cell.w * cell.h && colours.len() > PICTURE_COLOURS
    }

    /// Every way to be near the two limits: so many pixels like a neighbour, so many
    /// colours, cells at the edge of a frame, and a fourth byte that must not count.
    #[test]
    fn is_picture_is_the_rule() {
        let size = FrameSize::new(200, 150);
        let stride = 200 * 4 + 8;
        let mut seed = 7u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 8
        };
        let (mut yes, mut no) = (0, 0);
        for round in 0..400 {
            // Of 16 pixels, so many repeat the one before; and so many colours.
            let (repeat, colours) = (next() % 12, [60, 1300, 1800, 3000, 0xff_ffff][round % 5]);
            let mut pixels = vec![0u8; stride * 150];
            let mut last = [0u8; 3];
            for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if next() % 16 >= repeat {
                    let c = next() % colours * (0xff_ffff / colours);
                    last = [c as u8, (c >> 8) as u8, (c >> 16) as u8];
                }
                // A colour that differs from its neighbour in one channel only.
                if next() % 8 == 0 {
                    last[i % 3] ^= 1;
                }
                // Some rows are the row above.
                p[..3].copy_from_slice(&last);
                p[3] = (i * 31) as u8;
            }
            // Some rows are the row above, but for one channel of some pixels.
            if round % 2 == 0 {
                for y in (1..150).step_by(1 + round % 3) {
                    pixels.copy_within((y - 1) * stride..y * stride, y * stride);
                    for x in 0..200 {
                        if next() % 4 == 0 {
                            pixels[y * stride + 4 * x + x % 3] ^= 1;
                        }
                    }
                }
            }
            let frame = FrameRef::new(&pixels, size, stride).unwrap();
            for cell in [
                Rect::new(0, 0, 64, 64),
                Rect::new(64, 64, 64, 64),
                Rect::new(128, 64, 64, 64),
                Rect::new(192, 128, 8, 22),
                Rect::new(64, 128, 64, 22),
                Rect::new(192, 0, 8, 64),
            ] {
                // Row by row too: one pixel more or less seldom changes the answer.
                for y in 0..cell.h {
                    let at = |x: u32, y: u32| {
                        let i = (cell.y + y) as usize * stride + 4 * (cell.x + x) as usize;
                        [pixels[i], pixels[i + 1], pixels[i + 2]]
                    };
                    let like = |x: u32| {
                        x > 0 && at(x - 1, y) == at(x, y) || y > 0 && at(x, y - 1) == at(x, y)
                    };
                    let n = (0..cell.w).filter(|&x| like(x)).count();
                    assert_eq!(
                        alike::<Chunks>(&frame, cell, y) as usize,
                        n,
                        "round {round}, {cell:?}"
                    );
                }
                let is = rule(&frame, cell);
                assert_eq!(
                    is_picture::<Chunks>(&frame, cell),
                    is,
                    "round {round}, {cell:?}"
                );
                if is { yes += 1 } else { no += 1 }
            }
        }
        assert!(yes > 100 && no > 100, "{yes} {no}");
    }

    fn whole(rects: &[Rect], w: u32, h: u32) -> Vec<Rect> {
        let ps = pieces::<Chunks>(rects, FrameSize::new(w, h), None);
        assert!(ps.iter().all(|p| !p.jpeg));
        ps.iter().map(|p| p.rect).collect()
    }

    #[test]
    fn pieces_lie_on_the_grid_of_the_frame() {
        let size = FrameSize::new(1920, 1080);
        assert_eq!(whole(&[size.full()], 1920, 1080).len(), 17);
        assert_eq!(whole(&[Rect::new(0, 0, 5760, 2160)], 5760, 2160).len(), 102);
        assert_eq!(
            whole(&[Rect::new(2000, 60, 100, 10)], 5760, 2160),
            [
                Rect::new(2000, 60, 48, 4),
                Rect::new(2048, 60, 52, 4),
                Rect::new(2000, 64, 48, 6),
                Rect::new(2048, 64, 52, 6),
            ]
        );
        assert!(whole(&[Rect::new(3, 3, 0, 9)], 100, 100).is_empty());
    }

    #[test]
    fn too_many_pieces_become_those_of_one_rectangle() {
        let full = Rect::new(0, 0, 65_535, 65_535);
        let one = whole(&[full], 65_535, 65_535);
        assert_eq!(one.len(), 32 * 1024);
        assert_eq!(whole(&[full, full], 65_535, 65_535), one);
    }

    /// Left a photo, right text on a background. Only whole cells of the photo go
    /// as JPEG, in one piece for each row.
    #[test]
    fn pictures_are_told_from_text() {
        let (w, h) = (256u32, 100u32);
        let mut pixels = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let (x, y) = (x as u8, y as u8);
                pixels.extend(if x < 128 {
                    [
                        x.wrapping_mul(7) ^ y,
                        y.wrapping_mul(5),
                        x ^ y.wrapping_mul(3),
                        0,
                    ]
                } else if x % 9 == 0 && y % 3 == 0 {
                    [x, y, 9, 0]
                } else {
                    [255, 255, 255, 0]
                });
            }
        }
        let size = FrameSize::new(w, h);
        let frame = FrameRef::new(&pixels, size, 4 * w as usize).unwrap();
        let ps = pieces::<Chunks>(&[size.full()], size, Some(&frame));
        // Row by row, as threads look at it.
        let mut map = pictures::<Chunks>(&[size.full()], size, &frame, 0, 1);
        map.extend(pictures::<Chunks>(&[size.full()], size, &frame, 1, 2));
        assert_eq!(map, [true, true, false, false].repeat(2));
        assert_eq!(pieces_with(&[size.full()], size, &map), ps);
        // Only what the damage touches, and no answers of a wrong length.
        let corner = Rect::new(70, 70, 5, 5);
        assert_eq!(
            pictures::<Chunks>(&[corner], size, &frame, 0, 1),
            [false; 4]
        );
        assert_eq!(
            pictures::<Chunks>(&[corner], size, &frame, 1, 2),
            [false, true, false, false]
        );
        let wrong = pieces_with(&[size.full()], size, &map[1..]);
        assert!(wrong.iter().all(|p| !p.jpeg));
        let all: Vec<_> = ps.iter().map(|p| (p.rect, p.jpeg)).collect();
        assert_eq!(
            all,
            [
                (Rect::new(0, 0, 128, 64), true),
                (Rect::new(128, 0, 128, 64), false),
                (Rect::new(0, 64, 128, 36), true),
                (Rect::new(128, 64, 128, 36), false),
            ]
        );
    }
}
