//! A move found by comparing frames (ADR-030): the check of a distance that
//! the marks propose. The frame is cut into cells of 64×16 pixels. A changed
//! cell that equals the frame before at the distance has moved; one rectangle
//! around the moved cells is the move, and what is left as damage are the
//! cells of it that do not equal the frame before there, and the changed cells
//! outside it.
//!
//! Proved ([`found_ok`]): outside what is left, a pixel under the move's
//! destination equals the frame before at its source, and every other pixel
//! lies in no dirty rectangle. That is what F-4 asks of a frame event.

use vstd::prelude::*;

#[cfg(verus_only)]
use crate::copy::{fits, source_byte};
use crate::damage::Move;
#[cfg(verus_only)]
use crate::damage::{dst, move_inside};
use crate::frame::FrameRef;
#[cfg(verus_only)]
use crate::frame::frame_is_valid;
use crate::rect::{FrameSize, Rect};
#[cfg(verus_only)]
use crate::rect::{bottom, covered, covers, empty, in_frame, inside_frame, right};

/// What a frame has changed: a move, if one was found, and the damage after
/// it.
#[verus_verify]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub m: Option<Move>,
    pub left: Vec<Rect>,
    /// The cells that differ from the frame before. Nothing is proved of it.
    pub changed: usize,
}

verus! {

/// The width of a cell in pixels.
pub const CELL_W: usize = 64;

/// The height of a cell in pixels.
pub const CELL_H: usize = 16;

/// The pixel lies in the cell of column `c` and row `r`.
pub open spec fn in_cell(c: int, r: int, x: int, y: int) -> bool {
    c * 64 <= x < c * 64 + 64 && r * 16 <= y < r * 16 + 16
}

/// The pixel `(x, y)` of `cur` equals the pixel `(dx, dy)` away in `prev`.
pub open spec fn moved_equal(prev: FrameRef, cur: FrameRef, size: FrameSize, dx: int, dy: int, x: int, y: int) -> bool {
    in_frame(size, x + dx, y + dy) && forall|c: int|
        0 <= c < 4 ==> #[trigger] source_byte(cur, x, y, c) == source_byte(prev, x + dx, y + dy, c)
}

/// Every pixel of the cell equals the frame before at the distance.
pub open spec fn cell_same(prev: FrameRef, cur: FrameRef, size: FrameSize, dx: int, dy: int, c: int, r: int) -> bool {
    forall|x: int, y: int|
        #[trigger] in_cell(c, r, x, y) && in_frame(size, x, y) ==> moved_equal(prev, cur, size, dx, dy, x, y)
}

/// No pixel of the cell lies in a dirty rectangle.
pub open spec fn cell_clean(dirty: Seq<Rect>, size: FrameSize, c: int, r: int) -> bool {
    forall|x: int, y: int| #[trigger] in_cell(c, r, x, y) && in_frame(size, x, y) ==> !covered(dirty, x, y)
}

/// Every pixel of the cell is covered.
pub open spec fn cell_covered(left: Seq<Rect>, size: FrameSize, c: int, r: int) -> bool {
    forall|x: int, y: int| #[trigger] in_cell(c, r, x, y) && in_frame(size, x, y) ==> covered(left, x, y)
}

/// Every pixel of the cell is under no dirty rectangle, or every pixel of it
/// is as in the frame before.
pub open spec fn cell_quiet(prev: FrameRef, cur: FrameRef, dirty: Seq<Rect>, size: FrameSize, c: int, r: int) -> bool {
    cell_clean(dirty, size, c, r) || cell_same(prev, cur, size, 0, 0, c, r)
}

/// What [`check`] promises of a move, if it gives one, and the damage left
/// after it: outside `left`, a pixel under the move's destination equals
/// `prev` at its source, and any other pixel is in no dirty rectangle or
/// equals `prev` where it is.
pub open spec fn found_ok(prev: FrameRef, cur: FrameRef, dirty: Seq<Rect>, m: Option<Move>, left: Seq<Rect>) -> bool {
    let size = prev.size_spec();
    &&& m matches Some(mv) ==> !empty(mv.src) && move_inside(mv, size)
    &&& forall|i: int| 0 <= i < left.len() ==> inside_frame(#[trigger] left[i], size)
    &&& forall|x: int, y: int|
        in_frame(size, x, y) && !#[trigger] covered(left, x, y) ==> if m is Some && covers(dst(m->0), x, y) {
            forall|c: int|
                0 <= c < 4 ==> #[trigger] source_byte(cur, x, y, c) == source_byte(
                    prev,
                    x - m->0.dst_x + m->0.src.x,
                    y - m->0.dst_y + m->0.src.y,
                    c,
                )
        } else {
            !covered(dirty, x, y) || moved_equal(prev, cur, size, 0, 0, x, y)
        }
}

/// Where the bytes of a row begin and end in a frame.
proof fn lemma_row(frame: FrameRef, y: int, x: int)
    requires
        frame_is_valid(frame.pixels_spec().len() as int, frame.size_spec(), frame.stride_spec()),
        0 <= y < frame.size_spec().height,
        0 <= x <= frame.size_spec().width,
        0 < frame.size_spec().width,
    ensures
        0 <= y * frame.stride_spec(),
        y * frame.stride_spec() + 4 * x <= frame.pixels_spec().len(),
{
    let stride = frame.stride_spec();
    let h = frame.size_spec().height as int;
    vstd::arithmetic::mul::lemma_mul_nonnegative(y, stride);
    vstd::arithmetic::mul::lemma_mul_inequality(y, h - 1, stride);
    vstd::arithmetic::mul::lemma_mul_is_commutative(stride, h - 1);
}

/// The two rows of bytes are the same. Every byte is looked at, so that the
/// compiler can take many at once.
fn same_bytes(a: &[u8], b: &[u8]) -> (same: bool)
    ensures
        same ==> a@ =~= b@,
{
    let n = a.len();
    if b.len() != n {
        return false;
    }
    let mut diff: u8 = 0;
    let mut i: usize = 0;
    while i < n
        invariant
            i <= n,
            n == a@.len(),
            n == b@.len(),
            diff == 0 ==> forall|j: int| 0 <= j < i ==> a@[j] == b@[j],
        decreases n - i,
    {
        let (x, y) = (a[i], b[i]);
        proof {
            assert((diff | (x ^ y)) == 0 ==> diff == 0 && x == y) by (bit_vector);
        }
        diff |= x ^ y;
        i += 1;
    }
    diff == 0
}

/// The cell of column `c` and row `r` equals the frame before at the distance.
fn same_cell(prev: &FrameRef<'_>, cur: &FrameRef<'_>, size: FrameSize, dx: i32, dy: i32, c: usize, r: usize) -> (same: bool)
    requires
        prev.size_spec() == size,
        fits(size, cur.size_spec()),
        c * 64 < size.width,
        r * 16 < size.height,
    ensures
        same ==> cell_same(*prev, *cur, size, dx as int, dy as int, c as int, r as int),
{
    prev.prove_valid();
    cur.prove_valid();
    let (w, h) = (size.width as usize, size.height as usize);
    let x0 = c * CELL_W;
    let x1 = if w - x0 < CELL_W { w } else { x0 + CELL_W };
    let y0 = r * CELL_H;
    let y1 = if h - y0 < CELL_H { h } else { y0 + CELL_H };
    let from_x = x0 as i64 + dx as i64;
    let from_y = y0 as i64 + dy as i64;
    if from_x < 0 || from_y < 0 || from_x + (x1 - x0) as i64 > w as i64 || from_y + (y1 - y0) as i64 > h as i64 {
        return false;
    }
    let (from_x, from_y) = (from_x as usize, from_y as usize);
    let (here, there) = (cur.pixels(), prev.pixels());
    let (here_stride, there_stride) = (cur.stride(), prev.stride());
    let mut y = y0;
    while y < y1
        invariant
            y0 <= y <= y1,
            x0 == c * 64,
            y0 == r * 16,
            x0 < x1 <= w,
            x1 <= x0 + 64,
            x1 == w || x1 == x0 + 64,
            y1 <= h,
            y1 == h || y1 == y0 + 16,
            w == size.width,
            h == size.height,
            prev.size_spec() == size,
            fits(size, cur.size_spec()),
            from_x == x0 + dx,
            from_y == y0 + dy,
            from_x + (x1 - x0) <= w,
            from_y + (y1 - y0) <= h,
            here@ == cur.pixels_spec(),
            there@ == prev.pixels_spec(),
            here_stride == cur.stride_spec(),
            there_stride == prev.stride_spec(),
            frame_is_valid(here@.len() as int, cur.size_spec(), here_stride as int),
            frame_is_valid(there@.len() as int, size, there_stride as int),
            here@.len() <= usize::MAX,
            there@.len() <= usize::MAX,
            forall|x: int, yy: int|
                x0 <= x < x1 && y0 <= yy < y ==> #[trigger] moved_equal(*prev, *cur, size, dx as int, dy as int, x, yy),
        decreases y1 - y,
    {
        let other = from_y + (y - y0);
        proof {
            lemma_row(*cur, y as int, x0 as int);
            lemma_row(*cur, y as int, x1 as int);
            lemma_row(*prev, other as int, from_x as int);
            lemma_row(*prev, other as int, from_x + (x1 - x0));
        }
        let a0 = y * here_stride + 4 * x0;
        let a1 = y * here_stride + 4 * x1;
        let b0 = other * there_stride + 4 * from_x;
        let b1 = b0 + 4 * (x1 - x0);
        let a = vstd::slice::slice_subrange(here, a0, a1);
        let b = vstd::slice::slice_subrange(there, b0, b1);
        if !same_bytes(a, b) {
            return false;
        }
        proof {
            assert forall|x: int, yy: int| x0 <= x < x1 && y0 <= yy < y + 1 implies #[trigger] moved_equal(
                *prev,
                *cur,
                size,
                dx as int,
                dy as int,
                x,
                yy,
            ) by {
                if yy == y {
                    assert forall|k: int| 0 <= k < 4 implies #[trigger] source_byte(*cur, x, yy, k) == source_byte(
                        *prev,
                        x + dx,
                        yy + dy,
                        k,
                    ) by {
                        let at = 4 * (x - x0) + k;
                        assert(a@[at] == here@[a0 + at]);
                        assert(b@[at] == there@[b0 + at]);
                        assert(a@[at] == b@[at]);
                    }
                }
            }
        }
        y += 1;
    }
    proof {
        assert forall|x: int, yy: int| #[trigger] in_cell(c as int, r as int, x, yy) && in_frame(size, x, yy) implies moved_equal(
            *prev,
            *cur,
            size,
            dx as int,
            dy as int,
            x,
            yy,
        ) by {
            assert(x0 <= x < x1 && y0 <= yy < y1);
        }
    }
    true
}

/// No dirty rectangle has a pixel in the cell.
fn clean_cell(dirty: &[Rect], size: FrameSize, c: usize, r: usize) -> (clean: bool)
    requires
        c * 64 < size.width,
        r * 16 < size.height,
    ensures
        clean ==> cell_clean(dirty@, size, c as int, r as int),
{
    let (w, h) = (size.width as usize, size.height as usize);
    let x0 = c * CELL_W;
    let x1 = if w - x0 < CELL_W { w } else { x0 + CELL_W };
    let y0 = r * CELL_H;
    let y1 = if h - y0 < CELL_H { h } else { y0 + CELL_H };
    let cell = Rect::new(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32);
    let n = dirty.len();
    let mut k: usize = 0;
    while k < n
        invariant
            k <= n,
            n == dirty@.len(),
            forall|t: int| 0 <= t < k ==> !crate::rect::overlap(#[trigger] dirty@[t], cell),
        decreases n - k,
    {
        if dirty[k].intersects(&cell) {
            return false;
        }
        k += 1;
    }
    proof {
        assert forall|x: int, y: int| #[trigger] in_cell(c as int, r as int, x, y) && in_frame(size, x, y) implies !covered(
            dirty@,
            x,
            y,
        ) by {
            if covered(dirty@, x, y) {
                let t = choose|t: int| 0 <= t < dirty@.len() && #[trigger] covers(dirty@[t], x, y);
                assert(covers(cell, x, y));
                assert(crate::rect::overlap(dirty@[t], cell));
            }
        }
    }
    true
}


/// The rectangle ends inside the frame.
pub open spec fn within(r: Rect, size: FrameSize) -> bool {
    right(r) <= size.width && bottom(r) <= size.height
}

/// What the first pass has written down for the cell: 0, no dirty rectangle
/// touches it or it has not changed; 1, it equals the frame before at the
/// distance.
pub open spec fn state_ok(
    state: Seq<u8>,
    cols: int,
    prev: FrameRef,
    cur: FrameRef,
    dirty: Seq<Rect>,
    size: FrameSize,
    dx: int,
    dy: int,
    c: int,
    r: int,
) -> bool {
    let v = state[r * cols + c];
    &&& v == 0 ==> cell_quiet(prev, cur, dirty, size, c, r)
    &&& v == 1 ==> cell_same(prev, cur, size, dx, dy, c, r)
}

/// The cells of columns `c0..c1` and rows `r0..r1`: the move's destination.
pub open spec fn in_box(b: (int, int, int, int), c: int, r: int) -> bool {
    b.0 <= c < b.1 && b.2 <= r < b.3
}

/// The cell needs nothing more: it is left as damage, or it is under the
/// move and equals the frame before at the distance, or it is outside the
/// move and is quiet.
pub open spec fn cell_fine(
    prev: FrameRef,
    cur: FrameRef,
    dirty: Seq<Rect>,
    size: FrameSize,
    dx: int,
    dy: int,
    b: (int, int, int, int),
    left: Seq<Rect>,
    c: int,
    r: int,
) -> bool {
    cell_covered(left, size, c, r) || if in_box(b, c, r) {
        cell_same(prev, cur, size, dx, dy, c, r)
    } else {
        cell_quiet(prev, cur, dirty, size, c, r)
    }
}

/// A cell that is fine stays so when more is left as damage.
proof fn lemma_fine_grows(
    prev: FrameRef,
    cur: FrameRef,
    dirty: Seq<Rect>,
    size: FrameSize,
    dx: int,
    dy: int,
    b: (int, int, int, int),
    left: Seq<Rect>,
    more: Seq<Rect>,
    c: int,
    r: int,
)
    requires
        cell_fine(prev, cur, dirty, size, dx, dy, b, left, c, r),
        forall|x: int, y: int| #[trigger] covered(left, x, y) ==> covered(more, x, y),
    ensures
        cell_fine(prev, cur, dirty, size, dx, dy, b, more, c, r),
{
    if cell_covered(left, size, c, r) {
        assert forall|x: int, y: int| #[trigger] in_cell(c, r, x, y) && in_frame(size, x, y) implies covered(more, x, y) by {
            assert(covered(left, x, y));
        }
    }
}

/// The place of a cell in the list of all cells, row after row.
proof fn lemma_cell_index(cols: int, cc: int, rr: int, c: int, r: int)
    requires
        0 <= cc < cols,
        0 <= rr,
        0 <= c <= cols,
        rr < r || (rr == r && cc < c),
    ensures
        0 <= rr * cols + cc < r * cols + c,
{
    assert(0 <= rr * cols) by (nonlinear_arith)
        requires
            0 <= rr,
            0 <= cols,
    ;
    if rr < r {
        assert(rr * cols + cols <= r * cols) by (nonlinear_arith)
            requires
                rr + 1 <= r,
                0 <= cols,
        ;
    }
}

/// Adds a rectangle to the damage that is left. A rectangle of the row of
/// cells above with the same columns grows downwards instead. `ends` lists
/// the places in `left` of the rectangles of that row, from `from` to `to`.
fn leave(left: &mut Vec<Rect>, ends: &mut Vec<usize>, from: usize, to: usize, rect: Rect, Ghost(size): Ghost<FrameSize>)
    requires
        within(rect, size),
        forall|i: int| 0 <= i < old(left)@.len() ==> within(#[trigger] old(left)@[i], size),
    ensures
        forall|i: int| 0 <= i < final(left)@.len() ==> within(#[trigger] final(left)@[i], size),
        forall|x: int, y: int| #[trigger] covered(old(left)@, x, y) ==> covered(final(left)@, x, y),
        forall|x: int, y: int| #[trigger] covers(rect, x, y) ==> covered(final(left)@, x, y),
{
    let ghost before = left@;
    let mut k = from;
    while k < to && k < ends.len()
        invariant
            left@ == before,
            before == old(left)@,
            within(rect, size),
            forall|i: int| 0 <= i < before.len() ==> within(#[trigger] before[i], size),
        decreases ends.len() - k,
    {
        let i = ends[k];
        if i < left.len() {
            let o = left[i];
            if o.x == rect.x && o.w == rect.w && o.bottom() == rect.y as u64 {
                let joined = Rect::new(o.x, o.y, o.w, o.h + rect.h);
                left.set(i, joined);
                ends.push(i);
                proof {
                    assert forall|x: int, y: int| #[trigger] covered(before, x, y) implies covered(left@, x, y) by {
                        let j = choose|j: int| 0 <= j < before.len() && #[trigger] covers(before[j], x, y);
                        assert(covers(left@[j], x, y));
                    }
                    assert forall|x: int, y: int| #[trigger] covers(rect, x, y) implies covered(left@, x, y) by {
                        assert(covers(left@[i as int], x, y));
                    }
                }
                return;
            }
        }
        k += 1;
    }
    ends.push(left.len());
    left.push(rect);
    proof {
        assert forall|x: int, y: int| #[trigger] covered(before, x, y) implies covered(left@, x, y) by {
            let j = choose|j: int| 0 <= j < before.len() && #[trigger] covers(before[j], x, y);
            assert(covers(left@[j], x, y));
        }
        assert forall|x: int, y: int| #[trigger] covers(rect, x, y) implies covered(left@, x, y) by {
            assert(covers(left@[left@.len() - 1], x, y));
        }
    }
}

/// The damage that is left when the cells of columns `c0..c1` and rows
/// `r0..r1` are a move by `(dx, dy)`, or when there is no move (no cell is in
/// that box): the cells under the move that do not equal the frame before at
/// the distance, and the changed cells outside it. Also how many cells.
#[allow(clippy::too_many_arguments)]
fn leave_cells(
    prev: &FrameRef<'_>,
    cur: &FrameRef<'_>,
    Ghost(dirty): Ghost<Seq<Rect>>,
    size: FrameSize,
    dx: i32,
    dy: i32,
    state: &[u8],
    cols: usize,
    rows: usize,
    c0: usize,
    c1: usize,
    r0: usize,
    r1: usize,
) -> (out: (Vec<Rect>, usize))
    requires
        prev.size_spec() == size,
        fits(size, cur.size_spec()),
        0 < size.width,
        0 < size.height,
        cols == (size.width - 1) / 64 + 1,
        rows == (size.height - 1) / 16 + 1,
        state@.len() == rows * cols,
        forall|cc: int, rr: int|
            0 <= cc < cols && 0 <= rr < rows ==> #[trigger] state_ok(
                state@,
                cols as int,
                *prev,
                *cur,
                dirty,
                size,
                dx as int,
                dy as int,
                cc,
                rr,
            ),
    ensures
        forall|k: int| 0 <= k < out.0@.len() ==> within(#[trigger] out.0@[k], size),
        forall|cc: int, rr: int|
            0 <= cc < cols && 0 <= rr < rows ==> #[trigger] cell_fine(
                *prev,
                *cur,
                dirty,
                size,
                dx as int,
                dy as int,
                (c0 as int, c1 as int, r0 as int, r1 as int),
                out.0@,
                cc,
                rr,
            ),
{
    let (w, h) = (size.width as usize, size.height as usize);
    let ghost b = (c0 as int, c1 as int, r0 as int, r1 as int);
    let mut left: Vec<Rect> = Vec::new();
    let mut ends: Vec<usize> = Vec::new();
    let mut above: usize = 0;
    let mut lost: usize = 0;
    let _ = state.len();
    let mut i: usize = 0;
    let mut r: usize = 0;
    while r < rows
        invariant
            prev.size_spec() == size,
            fits(size, cur.size_spec()),
            w == size.width,
            h == size.height,
            0 < w,
            0 < h,
            cols == (w - 1) / 64 + 1,
            rows == (h - 1) / 16 + 1,
            r <= rows,
            i == r * cols,
            lost <= i,
            state@.len() <= usize::MAX,
            state@.len() == rows * cols,
            b == (c0 as int, c1 as int, r0 as int, r1 as int),
            forall|cc: int, rr: int|
                0 <= cc < cols && 0 <= rr < rows ==> #[trigger] state_ok(
                    state@,
                    cols as int,
                    *prev,
                    *cur,
                    dirty,
                    size,
                    dx as int,
                    dy as int,
                    cc,
                    rr,
                ),
            forall|k: int| 0 <= k < left@.len() ==> within(#[trigger] left@[k], size),
            forall|cc: int, rr: int|
                0 <= cc < cols && 0 <= rr < r ==> #[trigger] cell_fine(
                    *prev,
                    *cur,
                    dirty,
                    size,
                    dx as int,
                    dy as int,
                    b,
                    left@,
                    cc,
                    rr,
                ),
        decreases rows - r,
    {
        let y = r * CELL_H;
        let cell_h = if h - y < CELL_H { h - y } else { CELL_H };
        let row_ends = ends.len();
        // The first column of the cells that wait to be left as damage, or
        // `cols` if none waits.
        let mut run: usize = cols;
        let mut c: usize = 0;
        while c < cols
            invariant
                prev.size_spec() == size,
                fits(size, cur.size_spec()),
                w == size.width,
                h == size.height,
                0 < w,
                0 < h,
                cols == (w - 1) / 64 + 1,
                rows == (h - 1) / 16 + 1,
                r < rows,
                c <= cols,
                y == r * 16,
                y + cell_h <= h,
                cell_h == 16 || y + cell_h == h,
                i == r * cols + c,
                lost <= i,
                state@.len() <= usize::MAX,
                state@.len() == rows * cols,
                b == (c0 as int, c1 as int, r0 as int, r1 as int),
                run == cols || run < c,
                forall|cc: int, rr: int|
                    0 <= cc < cols && 0 <= rr < rows ==> #[trigger] state_ok(
                        state@,
                        cols as int,
                        *prev,
                        *cur,
                        dirty,
                        size,
                        dx as int,
                        dy as int,
                        cc,
                        rr,
                    ),
                forall|k: int| 0 <= k < left@.len() ==> within(#[trigger] left@[k], size),
                forall|cc: int, rr: int|
                    0 <= cc < cols && 0 <= rr && (rr < r || (rr == r && cc < (if run == cols {
                        c
                    } else {
                        run
                    }))) ==> #[trigger] cell_fine(*prev, *cur, dirty, size, dx as int, dy as int, b, left@, cc, rr),
            decreases cols - c,
        {
            proof {
                lemma_cell_index(cols as int, c as int, r as int, 0, rows as int);
                assert(state_ok(state@, cols as int, *prev, *cur, dirty, size, dx as int, dy as int, c as int, r as int));
            }
            let v = state[i];
            let under = c0 <= c && c < c1 && r0 <= r && r < r1;
            let bad = if !under {
                v != 0
            } else if v == 1 {
                false
            } else if v == 2 {
                true
            } else {
                !same_cell(prev, cur, size, dx, dy, c, r)
            };
            if bad {
                lost += 1;
            }
            if bad {
                if run == cols {
                    run = c;
                }
            } else {
                if run != cols {
                    let x = run * CELL_W;
                    let rect = Rect::new(x as u32, y as u32, (c * CELL_W - x) as u32, cell_h as u32);
                    let ghost before = left@;
                    leave(&mut left, &mut ends, above, row_ends, rect, Ghost(size));
                    proof {
                        assert forall|cc: int, rr: int|
                            0 <= cc < cols && 0 <= rr && (rr < r || (rr == r && cc < c)) implies #[trigger] cell_fine(
                            *prev,
                            *cur,
                            dirty,
                            size,
                            dx as int,
                            dy as int,
                            b,
                            left@,
                            cc,
                            rr,
                        ) by {
                            if rr == r && cc >= run {
                                assert forall|px: int, py: int|
                                    #[trigger] in_cell(cc, rr, px, py) && in_frame(size, px, py) implies covered(
                                    left@,
                                    px,
                                    py,
                                ) by {
                                    assert(covers(rect, px, py));
                                }
                            } else {
                                lemma_fine_grows(*prev, *cur, dirty, size, dx as int, dy as int, b, before, left@, cc, rr);
                            }
                        }
                    }
                    run = cols;
                }
            }
            i += 1;
            c += 1;
        }
        if run != cols {
            let x = run * CELL_W;
            let rect = Rect::new(x as u32, y as u32, (w - x) as u32, cell_h as u32);
            let ghost before = left@;
            leave(&mut left, &mut ends, above, row_ends, rect, Ghost(size));
            proof {
                assert forall|cc: int, rr: int| 0 <= cc < cols && 0 <= rr < r + 1 implies #[trigger] cell_fine(
                    *prev,
                    *cur,
                    dirty,
                    size,
                    dx as int,
                    dy as int,
                    b,
                    left@,
                    cc,
                    rr,
                ) by {
                    if rr == r && cc >= run {
                        assert forall|px: int, py: int|
                            #[trigger] in_cell(cc, rr, px, py) && in_frame(size, px, py) implies covered(left@, px, py) by {
                            assert(covers(rect, px, py));
                        }
                    } else {
                        lemma_fine_grows(*prev, *cur, dirty, size, dx as int, dy as int, b, before, left@, cc, rr);
                    }
                }
            }
        }
        proof {
            assert(r * cols + cols == (r + 1) * cols) by (nonlinear_arith);
        }
        above = row_ends;
        r += 1;
    }
    (left, lost)
}

/// The parts of the rectangles `cells` under the rectangles `dirty`.
fn under(cells: &[Rect], dirty: &[Rect], Ghost(size): Ghost<FrameSize>) -> (out: Vec<Rect>)
    requires
        forall|k: int| 0 <= k < cells@.len() ==> within(#[trigger] cells@[k], size),
    ensures
        forall|k: int| 0 <= k < out@.len() ==> within(#[trigger] out@[k], size),
        forall|x: int, y: int| covered(cells@, x, y) && covered(dirty@, x, y) ==> #[trigger] covered(out@, x, y),
        forall|x: int, y: int| #[trigger] covered(out@, x, y) ==> covered(cells@, x, y),
{
    let mut out: Vec<Rect> = Vec::new();
    let mut i = 0;
    while i < cells.len()
        invariant
            i <= cells@.len(),
            forall|k: int| 0 <= k < cells@.len() ==> within(#[trigger] cells@[k], size),
            forall|k: int| 0 <= k < out@.len() ==> within(#[trigger] out@[k], size),
            forall|a: int, b: int, x: int, y: int|
                0 <= a < i && 0 <= b < dirty@.len() && #[trigger] covers(cells@[a], x, y) && #[trigger] covers(dirty@[b], x, y)
                    ==> covered(out@, x, y),
            forall|x: int, y: int| #[trigger] covered(out@, x, y) ==> covered(cells@, x, y),
        decreases cells@.len() - i,
    {
        let cell = cells[i];
        let mut j = 0;
        while j < dirty.len()
            invariant
                i < cells@.len(),
                cell == cells@[i as int],
                j <= dirty@.len(),
                forall|k: int| 0 <= k < cells@.len() ==> within(#[trigger] cells@[k], size),
                forall|k: int| 0 <= k < out@.len() ==> within(#[trigger] out@[k], size),
                forall|a: int, b: int, x: int, y: int|
                    0 <= a < i && 0 <= b < dirty@.len() && #[trigger] covers(cells@[a], x, y) && #[trigger] covers(dirty@[b], x, y)
                        ==> covered(out@, x, y),
                forall|b: int, x: int, y: int|
                    0 <= b < j && covers(cell, x, y) && #[trigger] covers(dirty@[b], x, y) ==> covered(out@, x, y),
                forall|x: int, y: int| #[trigger] covered(out@, x, y) ==> covered(cells@, x, y),
            decreases dirty@.len() - j,
        {
            let common = cell.intersect(&dirty[j]);
            if let Some(part) = common {
                let ghost before = out@;
                out.push(part);
                proof {
                    assert(within(cell, size));
                    assert forall|x: int, y: int| covered(before, x, y) implies covered(out@, x, y) by {
                        let k = choose|k: int| 0 <= k < before.len() && covers(before[k], x, y);
                        assert(covers(out@[k], x, y));
                    }
                    assert forall|x: int, y: int| covers(cell, x, y) && covers(dirty@[j as int], x, y) implies covered(out@, x, y) by {
                        assert(covers(part, x, y));
                        assert(covers(out@[before.len() as int], x, y));
                    }
                    assert forall|x: int, y: int| #[trigger] covered(out@, x, y) implies covered(cells@, x, y) by {
                        let k = choose|k: int| 0 <= k < out@.len() && covers(out@[k], x, y);
                        if k < before.len() {
                            assert(covers(before[k], x, y));
                            assert(covered(before, x, y));
                        } else {
                            assert(covers(part, x, y));
                            assert(covers(cells@[i as int], x, y));
                        }
                    }
                }
            } else {
                proof {
                    assert forall|x: int, y: int| covers(cell, x, y) && covers(dirty@[j as int], x, y) implies false by {}
                }
            }
            j += 1;
        }
        i += 1;
    }
    proof {
        assert forall|x: int, y: int| covered(cells@, x, y) && covered(dirty@, x, y) implies #[trigger] covered(out@, x, y) by {
            let a = choose|a: int| 0 <= a < cells@.len() && covers(cells@[a], x, y);
            let b = choose|b: int| 0 <= b < dirty@.len() && covers(dirty@[b], x, y);
            assert(covers(cells@[a], x, y) && covers(dirty@[b], x, y));
        }
    }
    out
}

/// The cells are fine for the move, or without one: that is `found_ok`.
proof fn lemma_fine_is_found(
    prev: FrameRef,
    cur: FrameRef,
    dirty: Seq<Rect>,
    dx: int,
    dy: int,
    b: (int, int, int, int),
    cols: int,
    rows: int,
    m: Option<Move>,
    left: Seq<Rect>,
)
    requires
        0 < prev.size_spec().width,
        0 < prev.size_spec().height,
        cols == (prev.size_spec().width - 1) / 64 + 1,
        rows == (prev.size_spec().height - 1) / 16 + 1,
        forall|k: int| 0 <= k < left.len() ==> within(#[trigger] left[k], prev.size_spec()),
        forall|cc: int, rr: int|
            0 <= cc < cols && 0 <= rr < rows ==> #[trigger] cell_fine(prev, cur, dirty, prev.size_spec(), dx, dy, b, left, cc, rr),
        m is None ==> b == (0int, 0int, 0int, 0int),
        m matches Some(mv) ==> {
            &&& 0 <= b.0 < b.1 <= cols
            &&& 0 <= b.2 < b.3 <= rows
            &&& mv.dst_x == b.0 * 64
            &&& mv.dst_y == b.2 * 16
            &&& mv.src.x == mv.dst_x + dx
            &&& mv.src.y == mv.dst_y + dy
            &&& mv.dst_x + mv.src.w == (if b.1 < cols { b.1 * 64 } else { prev.size_spec().width as int })
            &&& mv.dst_y + mv.src.h == (if b.3 < rows { b.3 * 16 } else { prev.size_spec().height as int })
            &&& !empty(mv.src)
            &&& move_inside(mv, prev.size_spec())
        },
    ensures
        found_ok(prev, cur, dirty, m, left),
{
    let size = prev.size_spec();
    assert forall|k: int| 0 <= k < left.len() implies inside_frame(#[trigger] left[k], size) by {
        assert(within(left[k], size));
    }
    assert forall|x: int, y: int| in_frame(size, x, y) && !#[trigger] covered(left, x, y) implies if m is Some && covers(
        dst(m->0),
        x,
        y,
    ) {
        forall|k: int|
            0 <= k < 4 ==> #[trigger] source_byte(cur, x, y, k) == source_byte(
                prev,
                x - m->0.dst_x + m->0.src.x,
                y - m->0.dst_y + m->0.src.y,
                k,
            )
    } else {
        !covered(dirty, x, y) || moved_equal(prev, cur, size, 0, 0, x, y)
    } by {
        let (cc, rr) = (x / 64, y / 16);
        assert(in_cell(cc, rr, x, y));
        assert(cell_fine(prev, cur, dirty, size, dx, dy, b, left, cc, rr));
        if m is Some && covers(dst(m->0), x, y) {
            assert(in_box(b, cc, rr));
            assert(moved_equal(prev, cur, size, dx, dy, x, y));
        } else {
            assert(!in_box(b, cc, rr));
        }
    }
}

/// What the frame `cur` has changed against `prev`, of which it differs only
/// under `dirty`. A cell under a dirty rectangle that differs from `prev` has
/// changed. With a distance: the changed cells that equal `prev` that far
/// away have moved, and one rectangle around them is the move; the damage
/// left is then every cell under it that does not equal `prev` there and the
/// changed cells outside it. The move is given if at least 4 cells have
/// moved, its source lies in the frame, and fewer cells are left than have
/// changed. Without a move the damage is the changed cells. `None` if the
/// frames do not fit.
pub fn check(prev: &FrameRef<'_>, cur: &FrameRef<'_>, dirty: &[Rect], distance: Option<(i32, i32)>) -> (found: Option<Found>)
    ensures
        found matches Some(f) ==> found_ok(*prev, *cur, dirty@, f.m, f.left@),
{
    let size = prev.size();
    let other = cur.size();
    if size.width == 0 || size.height == 0 || other.width < size.width || other.height < size.height {
        return None;
    }
    let (dx, dy) = distance.unwrap_or((0, 0));
    let moving = dx != 0 || dy != 0;
    let (w, h) = (size.width as usize, size.height as usize);
    let cols = (w - 1) / CELL_W + 1;
    let rows = (h - 1) / CELL_H + 1;

    // The first pass: what every cell is, and the cells around the moved ones.
    let mut state: Vec<u8> = Vec::new();
    let mut won: usize = 0;
    let mut changed: usize = 0;
    let (mut c0, mut c1, mut r0, mut r1) = (cols, 0usize, rows, 0usize);
    let mut r: usize = 0;
    while r < rows
        invariant
            prev.size_spec() == size,
            fits(size, cur.size_spec()),
            w == size.width,
            h == size.height,
            0 < w,
            0 < h,
            cols == (w - 1) / 64 + 1,
            rows == (h - 1) / 16 + 1,
            r <= rows,
            state@.len() == r * cols,
            won <= state@.len(),
            changed <= state@.len(),
            c1 <= cols,
            r1 <= rows,
            forall|cc: int, rr: int|
                0 <= cc < cols && 0 <= rr < r ==> #[trigger] state_ok(
                    state@,
                    cols as int,
                    *prev,
                    *cur,
                    dirty@,
                    size,
                    dx as int,
                    dy as int,
                    cc,
                    rr,
                ),
        decreases rows - r,
    {
        let mut c: usize = 0;
        while c < cols
            invariant
                prev.size_spec() == size,
                fits(size, cur.size_spec()),
                w == size.width,
                h == size.height,
                0 < w,
                0 < h,
                cols == (w - 1) / 64 + 1,
                rows == (h - 1) / 16 + 1,
                r < rows,
                c <= cols,
                state@.len() == r * cols + c,
                won <= state@.len(),
                changed <= state@.len(),
                c1 <= cols,
                r1 <= rows,
                forall|cc: int, rr: int|
                    0 <= cc < cols && 0 <= rr && (rr < r || (rr == r && cc < c)) ==> #[trigger] state_ok(
                        state@,
                        cols as int,
                        *prev,
                        *cur,
                        dirty@,
                        size,
                        dx as int,
                        dy as int,
                        cc,
                        rr,
                    ),
            decreases cols - c,
        {
            let v: u8 = if clean_cell(dirty, size, c, r) || same_cell(prev, cur, size, 0, 0, c, r) {
                0
            } else if moving && same_cell(prev, cur, size, dx, dy, c, r) {
                1
            } else {
                2
            };
            let ghost before = state@;
            state.push(v);
            if v != 0 {
                let _ = state.len();
                changed += 1;
            }
            if v == 1 {
                let _ = state.len();
                won += 1;
                if c < c0 {
                    c0 = c;
                }
                if c >= c1 {
                    c1 = c + 1;
                }
                if r < r0 {
                    r0 = r;
                }
                if r >= r1 {
                    r1 = r + 1;
                }
            }
            proof {
                assert forall|cc: int, rr: int|
                    0 <= cc < cols && 0 <= rr && (rr < r || (rr == r && cc < c + 1)) implies #[trigger] state_ok(
                    state@,
                    cols as int,
                    *prev,
                    *cur,
                    dirty@,
                    size,
                    dx as int,
                    dy as int,
                    cc,
                    rr,
                ) by {
                    if rr == r && cc == c {
                    } else {
                        lemma_cell_index(cols as int, cc, rr, c as int, r as int);
                        assert(state_ok(before, cols as int, *prev, *cur, dirty@, size, dx as int, dy as int, cc, rr));
                    }
                }
            }
            c += 1;
        }
        proof {
            assert(r * cols + cols == (r + 1) * cols) by (nonlinear_arith);
        }
        r += 1;
    }
    if moving && won >= 4 && c0 < c1 && r0 < r1 {
        // The move: the cells of columns c0..c1 and rows r0..r1, from the
        // same rectangle at the distance.
        let x0 = c0 * CELL_W;
        let x1 = if c1 < cols { c1 * CELL_W } else { w };
        let y0 = r0 * CELL_H;
        let y1 = if r1 < rows { r1 * CELL_H } else { h };
        let from_x = x0 as i64 + dx as i64;
        let from_y = y0 as i64 + dy as i64;
        if from_x >= 0 && from_y >= 0 && from_x + (x1 - x0) as i64 <= w as i64 && from_y + (y1 - y0) as i64 <= h as i64 {
            let (left, cells) = leave_cells(prev, cur, Ghost(dirty@), size, dx, dy, &state, cols, rows, c0, c1, r0, r1);
            if cells < changed {
                let m = Move {
                    src: Rect::new(from_x as u32, from_y as u32, (x1 - x0) as u32, (y1 - y0) as u32),
                    dst_x: x0 as u32,
                    dst_y: y0 as u32,
                };
                proof {
                    lemma_fine_is_found(
                        *prev,
                        *cur,
                        dirty@,
                        dx as int,
                        dy as int,
                        (c0 as int, c1 as int, r0 as int, r1 as int),
                        cols as int,
                        rows as int,
                        Some(m),
                        left@,
                    );
                }
                return Some(Found { m: Some(m), left, changed });
            }
        }
    }
    let (cells, _) = leave_cells(prev, cur, Ghost(dirty@), size, dx, dy, &state, cols, rows, 0, 0, 0, 0);
    proof {
        lemma_fine_is_found(*prev, *cur, dirty@, dx as int, dy as int, (0int, 0int, 0int, 0int), cols as int, rows as int, None, cells@);
    }
    // Without a move the damage does not leave the dirty rectangles.
    let left = under(&cells, dirty, Ghost(size));
    proof {
        assert forall|k: int| 0 <= k < left@.len() implies inside_frame(#[trigger] left@[k], size) by {
            assert(within(left@[k], size));
        }
    }
    Some(Found { m: None, left, changed })
}

/// One colour plane of a frame as the pixels of F-3 and F-4.
pub open spec fn frame_plane(frame: FrameRef, c: int) -> crate::damage::Pixels {
    |x: int, y: int| source_byte(frame, x, y, c)
}

/// The moves of what was found: one or none.
pub open spec fn found_moves(m: Option<Move>) -> Seq<Move> {
    match m {
        Some(mv) => seq![mv],
        None => Seq::empty(),
    }
}

/// F-4's premise for what was found: if `cur` differs from `prev` only under
/// `dirty`, then it differs from `prev` after the move only under `left`.
pub proof fn lemma_found_is_an_event(prev: FrameRef, cur: FrameRef, dirty: Seq<Rect>, m: Option<Move>, left: Seq<Rect>, c: int)
    requires
        0 <= c < 4,
        found_ok(prev, cur, dirty, m, left),
        crate::damage::changed_only_in(frame_plane(cur, c), frame_plane(prev, c), dirty, prev.size_spec()),
    ensures
        crate::damage::changed_only_in(
            frame_plane(cur, c),
            crate::damage::apply_moves(frame_plane(prev, c), found_moves(m)),
            left,
            prev.size_spec(),
        ),
{
    let size = prev.size_spec();
    let before = frame_plane(prev, c);
    let after = frame_plane(cur, c);
    let moves = found_moves(m);
    let moved = crate::damage::apply_moves(before, moves);
    if m is Some {
        assert(moves.drop_last() =~= Seq::<Move>::empty());
        assert(moves.last() == m->0);
        assert(crate::damage::apply_moves(before, moves.drop_last()) == before);
        assert(moved == crate::damage::move_pixels(before, m->0));
    } else {
        assert(moved == before);
    }
    assert forall|x: int, y: int| in_frame(size, x, y) && !covered(left, x, y) implies #[trigger] after(x, y) == moved(
        x,
        y,
    ) by {
        if m is Some && covers(dst(m->0), x, y) {
            let mv = m->0;
            assert(source_byte(cur, x, y, c) == source_byte(prev, x - mv.dst_x + mv.src.x, y - mv.dst_y + mv.src.y, c));
        } else {
            if covered(dirty, x, y) {
                assert(moved_equal(prev, cur, size, 0, 0, x, y));
                assert(source_byte(cur, x, y, c) == source_byte(prev, x + 0, y + 0, c));
            }
            assert(after(x, y) == before(x, y));
        }
    }
}

} // verus!
