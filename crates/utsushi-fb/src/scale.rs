//! A picture at 1/N of its size (P5 instruction §3.5).
//!
//! W-1 is stated by [`scaled`] and the `ensures` of [`draw`]; W-2 by the `ensures`
//! of [`scale_damage`]. A View shows a part of the frame, the place of its
//! monitor, so everything here counts from the corner of that part.

use crate::copy::FrameCopy;
use crate::frame::FrameRef;
use crate::pointer::Pointer;
#[cfg(verus_only)]
use crate::pointer::{pointer_spec, with_pointer};
use crate::rect::*;
#[cfg(verus_only)]
use crate::wire::*;
use vstd::prelude::*;

/// The largest N.
#[verus_verify]
pub const MAX_SCALE: u32 = 16;

verus! {

/// `len / n`, rounded up.
pub open spec fn scaled_len(len: int, n: int) -> int {
    (len + n - 1) / n
}

pub open spec fn size_of(part: Rect) -> FrameSize {
    FrameSize { width: part.w, height: part.h }
}

pub open spec fn scaled_size(size: FrameSize, n: int) -> FrameSize {
    FrameSize {
        width: scaled_len(size.width as int, n) as u32,
        height: scaled_len(size.height as int, n) as u32,
    }
}

/// The pixels that the scaled pixel `(x, y)` stands for: N×N, and at the right and
/// the lower edge those that exist.
pub open spec fn block_of(size: FrameSize, n: int, x: int, y: int) -> Rect {
    Rect {
        x: (x * n) as u32,
        y: (y * n) as u32,
        w: (if size.width - x * n < n { size.width - x * n } else { n }) as u32,
        h: (if size.height - y * n < n { size.height - y * n } else { n }) as u32,
    }
}

/// The sum of channel `c` over `w` pixels of row `y`, from `x` on.
pub open spec fn row_sum(p: Image, x: int, y: int, w: nat, c: int) -> int
    decreases w,
{
    if w == 0 {
        0
    } else {
        row_sum(p, x, y, (w - 1) as nat, c) + p(x + w - 1, y, c)
    }
}

/// The same over `h` rows.
pub open spec fn block_sum(p: Image, x: int, y: int, w: nat, h: nat, c: int) -> int
    decreases h,
{
    if h == 0 {
        0
    } else {
        block_sum(p, x, y, w, (h - 1) as nat, c) + row_sum(p, x, y + h - 1, w, c)
    }
}

/// The mean, rounded; a half is rounded up.
pub open spec fn mean(sum: int, count: int) -> u8 {
    ((sum + count / 2) / count) as u8
}

/// The part of a frame as a picture of its own.
pub open spec fn part_image(frame: Image, part: Rect) -> Image {
    |x: int, y: int, c: int| frame(part.x + x, part.y + y, c)
}

/// W-1: the picture `p` of `size` at 1/N.
pub open spec fn scaled(p: Image, size: FrameSize, n: int) -> Image {
    |x: int, y: int, c: int|
        {
            let b = block_of(size, n, x, y);
            mean(block_sum(p, b.x as int, b.y as int, b.w as nat, b.h as nat, c), b.w * b.h)
        }
}

/// What a View shows: the part of the frame, with the pointer on it, at 1/N. The
/// pointer is drawn at full size, and scaled with the rest.
pub open spec fn view_of(frame: Image, part: Rect, pointer: Option<Pointer>, n: int) -> Image {
    scaled(part_image(with_pointer(frame, pointer), part), size_of(part), n)
}

/// W-1: a block lies inside the picture, so nothing else is read; and a pixel of
/// the picture lies in the block of the scaled pixel `(x / n, y / n)`.
pub proof fn blocks_inside(size: FrameSize, n: int)
    requires
        1 <= n <= MAX_SCALE,
        size.width <= 65_535,
        size.height <= 65_535,
    ensures
        forall|x: int, y: int|
            in_frame(scaled_size(size, n), x, y) ==> {
                let b = #[trigger] block_of(size, n, x, y);
                !empty(b) && inside_frame(b, size)
            },
        forall|x: int, y: int|
            #![trigger in_frame(size, x, y)]
            in_frame(size, x, y) ==> in_frame(scaled_size(size, n), x / n, y / n) && covers(
                block_of(size, n, x / n, y / n),
                x,
                y,
            ),
        // And in no other one.
        forall|x: int, y: int, i: int, j: int|
            in_frame(scaled_size(size, n), i, j) && #[trigger] covers(block_of(size, n, i, j), x, y)
                ==> i == x / n && j == y / n,
{
    let (w, h) = (size.width as int, size.height as int);
    let to = scaled_size(size, n);
    lemma_axis(w, n);
    lemma_axis(h, n);
    assert forall|x: int, y: int| in_frame(to, x, y) implies {
        let b = #[trigger] block_of(size, n, x, y);
        !empty(b) && inside_frame(b, size)
    } by {
        assert(0 <= x * n < w);
        assert(0 <= y * n < h);
    }
    assert forall|x: int, y: int|
        #![trigger in_frame(size, x, y)]
        in_frame(size, x, y) implies in_frame(to, x / n, y / n) && covers(
        block_of(size, n, x / n, y / n),
        x,
        y,
    ) by {
        lemma_place(x, w, n);
        lemma_place(y, h, n);
        assert(0 <= x / n * n < w);
        assert(0 <= y / n * n < h);
    }
    assert forall|x: int, y: int, i: int, j: int|
        in_frame(to, i, j) && #[trigger] covers(block_of(size, n, i, j), x, y) implies i == x / n
        && j == y / n by {
        assert(0 <= i * n < w);
        assert(0 <= j * n < h);
        lemma_only(x, i, n);
        lemma_only(y, j, n);
    }
}

/// Along one side of `len` pixels: where the blocks begin.
proof fn lemma_axis(len: int, n: int)
    requires
        0 <= len <= 65_535,
        1 <= n,
    ensures
        0 <= scaled_len(len, n) <= len,
        forall|i: int| 0 <= i < scaled_len(len, n) ==> 0 <= #[trigger] (i * n) < len,
{
    let count = scaled_len(len, n);
    assert(count * n <= len + n - 1 && 0 <= count) by (nonlinear_arith)
        requires
            count == (len + n - 1) / n,
            1 <= n,
            0 <= len,
    ;
    assert(count <= len) by (nonlinear_arith)
        requires
            count * n <= len + n - 1,
            1 <= n,
            0 <= len,
    ;
    assert forall|i: int| 0 <= i < count implies 0 <= #[trigger] (i * n) < len by {
        assert(0 <= i * n && i * n + n <= count * n) by (nonlinear_arith)
            requires
                0 <= i <= count - 1,
                1 <= n,
        ;
    }
}

proof fn lemma_place(x: int, len: int, n: int)
    requires
        0 <= x < len,
        1 <= n,
    ensures
        0 <= x / n < scaled_len(len, n),
        x / n * n <= x < x / n * n + n,
{
    assert(x / n * n <= x < x / n * n + n && 0 <= x / n) by (nonlinear_arith)
        requires
            0 <= x,
            1 <= n,
    ;
    let (i, count) = (x / n, scaled_len(len, n));
    assert(i < count) by (nonlinear_arith)
        requires
            i * n <= x < len,
            count == (len + n - 1) / n,
            1 <= n,
    ;
}

proof fn lemma_only(x: int, i: int, n: int)
    requires
        i * n <= x < i * n + n,
        1 <= n,
    ensures
        x / n == i,
{
    assert(x == i * n + (x - i * n));
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse(x, n, i, x - i * n);
}

/// W-2: the rectangles of a View that have to be drawn again for the changed
/// rectangles of the frame: every scaled pixel whose block has a changed pixel,
/// all of them inside the scaled picture.
pub fn scale_damage(rects: &[Rect], part: Rect, n: u32) -> (r: Vec<Rect>)
    requires
        1 <= n <= MAX_SCALE,
        !empty(part),
        right(part) <= 65_535,
        bottom(part) <= 65_535,
    ensures
        r@.len() <= rects@.len(),
        forall|i: int|
            0 <= i < r@.len() ==> !empty(#[trigger] r@[i]) && inside_frame(
                r@[i],
                scaled_size(size_of(part), n as int),
            ),
        forall|x: int, y: int|
            #![trigger covered(rects@, x, y)]
            covers(part, x, y) && covered(rects@, x, y) ==> covered(
                r@,
                (x - part.x) / n as int,
                (y - part.y) / n as int,
            ),
{
    unimplemented!()
}

/// Draws the rectangle `r` of a View.
pub fn draw(
    picture: &mut FrameCopy,
    r: Rect,
    frame: &FrameRef<'_>,
    part: Rect,
    pointer: Option<&Pointer>,
    n: u32,
)
    requires
        old(picture).wf(),
        1 <= n <= MAX_SCALE,
        !empty(part),
        right(part) <= 65_535,
        bottom(part) <= 65_535,
        inside_frame(part, frame.size_spec()),
        old(picture).size_spec() == scaled_size(size_of(part), n as int),
        inside_frame(r, old(picture).size_spec()),
    ensures
        final(picture).wf(),
        final(picture).size_spec() == old(picture).size_spec(),
        forall|x: int, y: int, c: int|
            in_frame(old(picture).size_spec(), x, y) && 0 <= c < 3 ==> #[trigger] final(picture).byte(x, y, c) == if covers(r, x, y) {
                view_of(image_of(*frame), part, pointer_spec(pointer), n as int)(x, y, c)
            } else {
                old(picture).byte(x, y, c)
            },
{
    unimplemented!()
}

/// A picture to draw into.
pub fn blank(size: FrameSize) -> (r: FrameCopy)
    requires
        size.width <= 65_535,
        size.height <= 65_535,
    ensures
        r.wf(),
        r.size_spec() == size,
{
    unimplemented!()
}

/// Two pictures that are the same in a block have the same scaled pixel there.
pub proof fn lemma_same_block(p: Image, q: Image, x: int, y: int, w: nat, h: nat, c: int)
    requires
        forall|i: int, j: int|
            x <= i < x + w && y <= j < y + h ==> #[trigger] p(i, j, c) == q(i, j, c),
    ensures
        block_sum(p, x, y, w, h, c) == block_sum(q, x, y, w, h, c),
    decreases h,
{
    if h > 0 {
        lemma_same_block(p, q, x, y, w, (h - 1) as nat, c);
        lemma_same_row(p, q, x, y + h - 1, w, c);
    }
}

proof fn lemma_same_row(p: Image, q: Image, x: int, y: int, w: nat, c: int)
    requires
        forall|i: int| x <= i < x + w ==> #[trigger] p(i, y, c) == q(i, y, c),
    ensures
        row_sum(p, x, y, w, c) == row_sum(q, x, y, w, c),
    decreases w,
{
    if w > 0 {
        lemma_same_row(p, q, x, y, (w - 1) as nat, c);
    }
}

} // verus!
