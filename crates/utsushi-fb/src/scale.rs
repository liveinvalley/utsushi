//! A picture at 1/N of its size (P5 instruction §3.5).
//!
//! W-1 is stated by [`scaled`] and the `ensures` of [`draw`]; W-2 by the `ensures`
//! of [`scale_damage`]. A View shows a part of the frame, the place of its
//! monitor, so everything here counts from the corner of that part.

use crate::copy::FrameCopy;
#[cfg(verus_only)]
use crate::copy::lemma_in_pixels;
use crate::frame::{FRAME_BYTES_PER_PIXEL, FrameRef};
use crate::pointer::{Pointer, place};
#[cfg(verus_only)]
use crate::pointer::{place_of, pointer_spec, with_pointer};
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
    let size = FrameSize::new(part.w, part.h);
    let ghost to = scaled_size(size, n as int);
    let mut out: Vec<Rect> = Vec::new();
    let mut i = 0;
    while i < rects.len()
        invariant
            i <= rects@.len(),
            out@.len() <= i,
            1 <= n <= MAX_SCALE,
            !empty(part),
            right(part) <= 65_535,
            bottom(part) <= 65_535,
            to == scaled_size(size_of(part), n as int),
            forall|k: int|
                0 <= k < out@.len() ==> !empty(#[trigger] out@[k]) && inside_frame(out@[k], to),
            forall|k: int, x: int, y: int|
                0 <= k < i && covers(part, x, y) && #[trigger] covers(rects@[k], x, y) ==> covered(
                    out@,
                    (x - part.x) / n as int,
                    (y - part.y) / n as int,
                ),
        decreases rects@.len() - i,
    {
        let ghost before = out@;
        if let Some(cut) = rects[i].intersect(&part) {
            let (x0, w) = scaled_side(cut.x - part.x, cut.w, part.w, n);
            let (y0, h) = scaled_side(cut.y - part.y, cut.h, part.h, n);
            let r = Rect::new(x0, y0, w, h);
            out.push(r);
            proof {
                assert forall|k: int, x: int, y: int|
                    0 <= k < i + 1 && covers(part, x, y) && #[trigger] covers(
                        rects@[k],
                        x,
                        y,
                    ) implies covered(out@, (x - part.x) / n as int, (y - part.y) / n as int) by {
                    let (sx, sy) = ((x - part.x) / n as int, (y - part.y) / n as int);
                    if k < i {
                        assert(covered(before, sx, sy));
                        let j = choose|j: int|
                            0 <= j < before.len() && #[trigger] covers(before[j], sx, sy);
                        assert(covers(out@[j], sx, sy));
                    } else {
                        assert(covers(cut, x, y));
                        assert(x0 <= (x - part.x) / n as int);
                        assert(y0 <= (y - part.y) / n as int);
                        assert(covers(out@[before.len() as int], sx, sy));
                    }
                }
            }
        } else {
            proof {
                assert forall|k: int, x: int, y: int|
                    0 <= k < i + 1 && covers(part, x, y) && #[trigger] covers(
                        rects@[k],
                        x,
                        y,
                    ) implies covered(out@, (x - part.x) / n as int, (y - part.y) / n as int) by {
                    if k == i {
                        assert(overlap(rects@[k], part));
                    }
                }
            }
        }
        i += 1;
    }
    proof {
        assert forall|x: int, y: int|
            #![trigger covered(rects@, x, y)]
            covers(part, x, y) && covered(rects@, x, y) implies covered(
            out@,
            (x - part.x) / n as int,
            (y - part.y) / n as int,
        ) by {
            let k = choose|k: int| 0 <= k < rects@.len() && #[trigger] covers(rects@[k], x, y);
            assert(covers(rects@[k], x, y));
        }
    }
    out
}

/// Along one side of `len` pixels: where the scaled pixels for the `w` pixels from
/// `x` on begin, and how many they are.
fn scaled_side(x: u32, w: u32, len: u32, n: u32) -> (r: (u32, u32))
    requires
        1 <= n <= MAX_SCALE,
        1 <= w,
        x + w <= len <= 65_535,
    ensures
        1 <= r.1,
        r.0 + r.1 <= scaled_len(len as int, n as int),
        forall|i: int| x <= i < x + w ==> r.0 <= #[trigger] (i / n as int) < r.0 + r.1,
{
    let first = x / n;
    let last = (x + w - 1) / n;
    proof {
        lemma_place(x + w - 1, len as int, n as int);
        assert forall|i: int| x <= i < x + w implies first <= #[trigger] (i / n as int) <= last by {
            vstd::arithmetic::div_mod::lemma_div_is_ordered(x as int, i, n as int);
            vstd::arithmetic::div_mod::lemma_div_is_ordered(i, x + w - 1, n as int);
        }
        assert(first <= x as int / n as int <= last);
    }
    (first, last - first + 1)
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
    if r.is_empty() {
        return;
    }
    if n == 1 {
        draw_full(picture, r, frame, part, pointer);
        return;
    }
    let spot = place(pointer, frame.size());
    let ghost goal = view_of(image_of(*frame), part, pointer_spec(pointer), n as int);
    let ghost size = size_of(part);
    proof {
        blocks_inside(size, n as int);
    }
    let mut y = r.y;
    while y < r.y + r.h
        invariant
            r.y <= y <= r.y + r.h,
            1 <= n <= MAX_SCALE,
            !empty(part),
            !empty(r),
            right(part) <= 65_535,
            bottom(part) <= 65_535,
            inside_frame(part, frame.size_spec()),
            size == size_of(part),
            goal == view_of(image_of(*frame), part, pointer_spec(pointer), n as int),
            place_of(pointer_spec(pointer), frame.size_spec(), spot),
            forall|x: int, y: int|
                in_frame(scaled_size(size, n as int), x, y) ==> {
                    let b = #[trigger] block_of(size, n as int, x, y);
                    !empty(b) && inside_frame(b, size)
                },
            picture.wf(),
            picture.size_spec() == old(picture).size_spec(),
            picture.size_spec() == scaled_size(size, n as int),
            inside_frame(r, picture.size_spec()),
            forall|i: int, j: int, c: int|
                in_frame(picture.size_spec(), i, j) && 0 <= c < 3 ==> #[trigger] picture.byte(
                    i,
                    j,
                    c,
                ) == if covers(r, i, j) && j < y {
                    goal(i, j, c)
                } else {
                    old(picture).byte(i, j, c)
                },
        decreases r.y + r.h - y,
    {
        let mut x = r.x;
        while x < r.x + r.w
            invariant
                r.x <= x <= r.x + r.w,
                r.y <= y < r.y + r.h,
                1 <= n <= MAX_SCALE,
                !empty(part),
                !empty(r),
                right(part) <= 65_535,
                bottom(part) <= 65_535,
                inside_frame(part, frame.size_spec()),
                size == size_of(part),
                goal == view_of(image_of(*frame), part, pointer_spec(pointer), n as int),
                place_of(pointer_spec(pointer), frame.size_spec(), spot),
                forall|x: int, y: int|
                    in_frame(scaled_size(size, n as int), x, y) ==> {
                        let b = #[trigger] block_of(size, n as int, x, y);
                        !empty(b) && inside_frame(b, size)
                    },
                picture.wf(),
                picture.size_spec() == old(picture).size_spec(),
                picture.size_spec() == scaled_size(size, n as int),
                inside_frame(r, picture.size_spec()),
                forall|i: int, j: int, c: int|
                    in_frame(picture.size_spec(), i, j) && 0 <= c < 3 ==> #[trigger] picture.byte(
                        i,
                        j,
                        c,
                    ) == if covers(r, i, j) && (j < y || j == y && i < x) {
                        goal(i, j, c)
                    } else {
                        old(picture).byte(i, j, c)
                    },
            decreases r.x + r.w - x,
        {
            let colour = mean_of(frame, part, pointer, spot, x, y, n);
            picture.set(x, y, colour);
            x += 1;
        }
        y += 1;
    }
}

/// The scaled pixel `(x, y)`. `spot`: where the pointer is on the frame.
#[inline(always)]
fn mean_of(
    frame: &FrameRef<'_>,
    part: Rect,
    pointer: Option<&Pointer>,
    spot: Option<Rect>,
    x: u32,
    y: u32,
    n: u32,
) -> (r: (u8, u8, u8))
    requires
        1 <= n <= MAX_SCALE,
        !empty(part),
        right(part) <= 65_535,
        bottom(part) <= 65_535,
        inside_frame(part, frame.size_spec()),
        place_of(pointer_spec(pointer), frame.size_spec(), spot),
        in_frame(scaled_size(size_of(part), n as int), x as int, y as int),
        ({
            let b = block_of(size_of(part), n as int, x as int, y as int);
            !empty(b) && inside_frame(b, size_of(part))
        }),
    ensures
        ({
            let goal = view_of(image_of(*frame), part, pointer_spec(pointer), n as int);
            &&& r.0 == goal(x as int, y as int, 0)
            &&& r.1 == goal(x as int, y as int, 1)
            &&& r.2 == goal(x as int, y as int, 2)
        }),
{
    proof {
        lemma_axis(part.w as int, n as int);
        lemma_axis(part.h as int, n as int);
        assert(0 <= x * n < part.w);
        assert(0 <= y * n < part.h);
    }
    let (bx, by) = (x * n, y * n);
    let w = if part.w - bx < n { part.w - bx } else { n };
    let h = if part.h - by < n { part.h - by } else { n };
    let b = Rect::new(part.x + bx, part.y + by, w, h);
    let ghost p = part_image(with_pointer(image_of(*frame), pointer_spec(pointer)), part);
    let sum = match (pointer, spot) {
        (Some(pointer), Some(spot)) if spot.intersects(&b) => sum_with(frame, pointer, b),
        _ => {
            let sum = sum_of(frame, b);
            proof {
                assert forall|i: int, j: int, c: int|
                    bx <= i < bx + w && by <= j < by + h && 0 <= c < 3 implies #[trigger] p(i, j, c)
                    == image_of(*frame)(part.x + i, part.y + j, c) by {
                    let (fx, fy) = (part.x + i, part.y + j);
                    assert(covers(b, fx, fy));
                    if pointer is Some && pointer_spec(pointer)->0.over(fx, fy) {
                        assert(spot is Some);
                        assert(covers(spot->0, fx, fy));
                        assert(overlap(spot->0, b));
                    }
                }
            }
            sum
        },
    };
    proof {
        let q = with_pointer(image_of(*frame), pointer_spec(pointer));
        let (fx, fy) = (b.x as int, b.y as int);
        assert forall|c: int| 0 <= c < 3 implies block_sum(
            p,
            bx as int,
            by as int,
            w as nat,
            h as nat,
            c,
        ) == #[trigger] channel(sum, c) by {
            if pointer is Some && spot is Some && overlap(spot->0, b) {
                lemma_moved_block(p, q, bx as int, by as int, part.x as int, part.y as int, w as nat, h as nat, c);
            } else {
                lemma_moved_block(p, image_of(*frame), bx as int, by as int, part.x as int, part.y as int, w as nat, h as nat, c);
            }
        }
        assert(channel(sum, 0) == sum.0 && channel(sum, 1) == sum.1 && channel(sum, 2) == sum.2);
        assert(1 <= w * h <= 256) by (nonlinear_arith)
            requires
                1 <= w <= 16,
                1 <= h <= 16,
        ;
    }
    let count = w * h;
    (rounded(sum.0, count), rounded(sum.1, count), rounded(sum.2, count))
}

spec fn channel(sum: (u32, u32, u32), c: int) -> int {
    if c == 0 {
        sum.0 as int
    } else if c == 1 {
        sum.1 as int
    } else {
        sum.2 as int
    }
}

/// [`mean`].
fn rounded(sum: u32, count: u32) -> (r: u8)
    requires
        1 <= count <= 256,
        sum <= 255 * count,
    ensures
        r == mean(sum as int, count as int),
{
    proof {
        assert((sum + count / 2) as int / count as int <= 255) by (nonlinear_arith)
            requires
                1 <= count,
                sum <= 255 * count,
        ;
    }
    ((sum + count / 2) / count) as u8
}

/// The sums of the three channels over a block of the frame.
#[inline(always)]
fn sum_of(frame: &FrameRef<'_>, b: Rect) -> (r: (u32, u32, u32))
    requires
        1 <= b.w <= 16,
        1 <= b.h <= 16,
        inside_frame(b, frame.size_spec()),
    ensures
        forall|c: int|
            0 <= c < 3 ==> #[trigger] channel(r, c) == block_sum(
                image_of(*frame),
                b.x as int,
                b.y as int,
                b.w as nat,
                b.h as nat,
                c,
            ),
        r.0 <= 255 * (b.w * b.h),
        r.1 <= 255 * (b.w * b.h),
        r.2 <= 255 * (b.w * b.h),
{
    frame.prove_valid();
    let (pixels, stride) = (frame.pixels(), frame.stride());
    let ghost p = image_of(*frame);
    let ghost (x0, y0) = (b.x as int, b.y as int);
    let (mut s0, mut s1, mut s2) = (0u32, 0u32, 0u32);
    let len = FRAME_BYTES_PER_PIXEL * b.w as usize;
    let mut j: u32 = 0;
    while j < b.h
        invariant
            j <= b.h,
            1 <= b.w <= 16,
            1 <= b.h <= 16,
            len == 4 * b.w,
            x0 == b.x,
            y0 == b.y,
            inside_frame(b, frame.size_spec()),
            p == image_of(*frame),
            pixels@ == frame.pixels_spec(),
            pixels@.len() <= usize::MAX,
            stride == frame.stride_spec(),
            crate::frame::frame_is_valid(pixels@.len() as int, frame.size_spec(), stride as int),
            s0 == block_sum(p, x0, y0, b.w as nat, j as nat, 0),
            s1 == block_sum(p, x0, y0, b.w as nat, j as nat, 1),
            s2 == block_sum(p, x0, y0, b.w as nat, j as nat, 2),
            s0 <= 4080 * j,
            s1 <= 4080 * j,
            s2 <= 4080 * j,
        decreases b.h - j,
    {
        proof {
            lemma_in_pixels(*frame, y0 + j, 4 * x0 + len - 1);
        }
        let at = (b.y as usize + j as usize) * stride + FRAME_BYTES_PER_PIXEL * b.x as usize;
        let row = &pixels[at..at + len];
        let ghost (t0, t1, t2) = (s0, s1, s2);
        let mut i: u32 = 0;
        while i < b.w
            invariant
                i <= b.w,
                j < b.h,
                1 <= b.w <= 16,
                1 <= b.h <= 16,
                len == 4 * b.w,
                x0 == b.x,
                y0 == b.y,
                p == image_of(*frame),
                pixels@ == frame.pixels_spec(),
                stride == frame.stride_spec(),
                at == (y0 + j) * stride + 4 * x0,
                at + len <= pixels@.len(),
                row@ == pixels@.subrange(at as int, at + len),
                t0 <= 4080 * j,
                t1 <= 4080 * j,
                t2 <= 4080 * j,
                s0 == t0 + row_sum(p, x0, y0 + j, i as nat, 0),
                s1 == t1 + row_sum(p, x0, y0 + j, i as nat, 1),
                s2 == t2 + row_sum(p, x0, y0 + j, i as nat, 2),
                s0 <= t0 + 255 * i,
                s1 <= t1 + 255 * i,
                s2 <= t2 + 255 * i,
            decreases b.w - i,
        {
            let k = FRAME_BYTES_PER_PIXEL * i as usize;
            proof {
                assert(row@[k as int] == p(x0 + i, y0 + j, 0));
                assert(row@[k + 1] == p(x0 + i, y0 + j, 1));
                assert(row@[k + 2] == p(x0 + i, y0 + j, 2));
            }
            s0 += row[k] as u32;
            s1 += row[k + 1] as u32;
            s2 += row[k + 2] as u32;
            i += 1;
        }
        j += 1;
    }
    proof {
        lemma_sum_bound(p, x0, y0, b.w as nat, b.h as nat, 0);
        lemma_sum_bound(p, x0, y0, b.w as nat, b.h as nat, 1);
        lemma_sum_bound(p, x0, y0, b.w as nat, b.h as nat, 2);
    }
    (s0, s1, s2)
}

/// Pixel `(x, y)` of a frame.
fn pixel(frame: &FrameRef<'_>, x: u32, y: u32) -> (r: (u8, u8, u8))
    requires
        in_frame(frame.size_spec(), x as int, y as int),
    ensures
        r.0 == image_of(*frame)(x as int, y as int, 0),
        r.1 == image_of(*frame)(x as int, y as int, 1),
        r.2 == image_of(*frame)(x as int, y as int, 2),
{
    frame.prove_valid();
    let (pixels, stride) = (frame.pixels(), frame.stride());
    proof {
        lemma_in_pixels(*frame, y as int, 4 * x + 3);
    }
    let at = y as usize * stride + FRAME_BYTES_PER_PIXEL * x as usize;
    (pixels[at], pixels[at + 1], pixels[at + 2])
}

/// Pixel `(x, y)` of a frame with the pointer on it.
fn pixel_with(frame: &FrameRef<'_>, pointer: &Pointer, x: u32, y: u32) -> (r: (u8, u8, u8))
    requires
        in_frame(frame.size_spec(), x as int, y as int),
    ensures
        ({
            let p = with_pointer(image_of(*frame), Some(*pointer));
            &&& r.0 == p(x as int, y as int, 0)
            &&& r.1 == p(x as int, y as int, 1)
            &&& r.2 == p(x as int, y as int, 2)
        }),
{
    let below = pixel(frame, x, y);
    if pointer.is_over(x, y) {
        pointer.on(x, y, below)
    } else {
        below
    }
}

/// [`sum_of`] with the pointer on the frame.
fn sum_with(frame: &FrameRef<'_>, pointer: &Pointer, b: Rect) -> (r: (u32, u32, u32))
    requires
        1 <= b.w <= 16,
        1 <= b.h <= 16,
        inside_frame(b, frame.size_spec()),
        right(b) <= 65_535,
        bottom(b) <= 65_535,
    ensures
        forall|c: int|
            0 <= c < 3 ==> #[trigger] channel(r, c) == block_sum(
                with_pointer(image_of(*frame), Some(*pointer)),
                b.x as int,
                b.y as int,
                b.w as nat,
                b.h as nat,
                c,
            ),
        r.0 <= 255 * (b.w * b.h),
        r.1 <= 255 * (b.w * b.h),
        r.2 <= 255 * (b.w * b.h),
{
    let ghost p = with_pointer(image_of(*frame), Some(*pointer));
    let ghost (x0, y0) = (b.x as int, b.y as int);
    let (mut s0, mut s1, mut s2) = (0u32, 0u32, 0u32);
    let mut j: u32 = 0;
    while j < b.h
        invariant
            j <= b.h,
            1 <= b.w <= 16,
            1 <= b.h <= 16,
            right(b) <= 65_535,
            bottom(b) <= 65_535,
            x0 == b.x,
            y0 == b.y,
            inside_frame(b, frame.size_spec()),
            p == with_pointer(image_of(*frame), Some(*pointer)),
            s0 == block_sum(p, x0, y0, b.w as nat, j as nat, 0),
            s1 == block_sum(p, x0, y0, b.w as nat, j as nat, 1),
            s2 == block_sum(p, x0, y0, b.w as nat, j as nat, 2),
            s0 <= 4080 * j,
            s1 <= 4080 * j,
            s2 <= 4080 * j,
        decreases b.h - j,
    {
        let ghost (t0, t1, t2) = (s0, s1, s2);
        let mut i: u32 = 0;
        while i < b.w
            invariant
                i <= b.w,
                j < b.h,
                1 <= b.w <= 16,
                1 <= b.h <= 16,
                right(b) <= 65_535,
                bottom(b) <= 65_535,
                x0 == b.x,
                y0 == b.y,
                inside_frame(b, frame.size_spec()),
                p == with_pointer(image_of(*frame), Some(*pointer)),
                t0 <= 4080 * j,
                t1 <= 4080 * j,
                t2 <= 4080 * j,
                s0 == t0 + row_sum(p, x0, y0 + j, i as nat, 0),
                s1 == t1 + row_sum(p, x0, y0 + j, i as nat, 1),
                s2 == t2 + row_sum(p, x0, y0 + j, i as nat, 2),
                s0 <= t0 + 255 * i,
                s1 <= t1 + 255 * i,
                s2 <= t2 + 255 * i,
            decreases b.w - i,
        {
            let v = pixel_with(frame, pointer, b.x + i, b.y + j);
            s0 += v.0 as u32;
            s1 += v.1 as u32;
            s2 += v.2 as u32;
            i += 1;
        }
        j += 1;
    }
    proof {
        lemma_sum_bound(p, x0, y0, b.w as nat, b.h as nat, 0);
        lemma_sum_bound(p, x0, y0, b.w as nat, b.h as nat, 1);
        lemma_sum_bound(p, x0, y0, b.w as nat, b.h as nat, 2);
    }
    (s0, s1, s2)
}

/// [`draw`] at full size: the rows are copied, and then the pixels under the
/// pointer are drawn.
fn draw_full(
    picture: &mut FrameCopy,
    r: Rect,
    frame: &FrameRef<'_>,
    part: Rect,
    pointer: Option<&Pointer>,
)
    requires
        old(picture).wf(),
        !empty(r),
        !empty(part),
        right(part) <= 65_535,
        bottom(part) <= 65_535,
        inside_frame(part, frame.size_spec()),
        old(picture).size_spec() == scaled_size(size_of(part), 1),
        inside_frame(r, old(picture).size_spec()),
    ensures
        final(picture).wf(),
        final(picture).size_spec() == old(picture).size_spec(),
        forall|x: int, y: int, c: int|
            in_frame(old(picture).size_spec(), x, y) && 0 <= c < 3 ==> #[trigger] final(picture).byte(x, y, c) == if covers(r, x, y) {
                view_of(image_of(*frame), part, pointer_spec(pointer), 1)(x, y, c)
            } else {
                old(picture).byte(x, y, c)
            },
{
    let ghost goal = view_of(image_of(*frame), part, pointer_spec(pointer), 1);
    let ghost drawn_on = with_pointer(image_of(*frame), pointer_spec(pointer));
    proof {
        assert(scaled_size(size_of(part), 1) == size_of(part));
        assert forall|x: int, y: int, c: int|
            in_frame(size_of(part), x, y) implies #[trigger] goal(x, y, c) == drawn_on(
            part.x + x,
            part.y + y,
            c,
        ) by {
            lemma_full(part_image(drawn_on, part), size_of(part), x, y, c);
        }
    }
    picture.copy_part(frame, part, r);
    // Where `r` lies on the frame.
    let there = Rect::new(part.x + r.x, part.y + r.y, r.w, r.h);
    let spot = place(pointer, frame.size());
    let under = match spot {
        Some(spot) => spot.intersect(&there),
        None => None,
    };
    let (Some(pointer), Some(under)) = (pointer, under) else {
        proof {
            assert forall|x: int, y: int, c: int|
                in_frame(picture.size_spec(), x, y) && 0 <= c < 3 implies #[trigger] picture.byte(
                x,
                y,
                c,
            ) == if covers(r, x, y) {
                goal(x, y, c)
            } else {
                old(picture).byte(x, y, c)
            } by {
                if covers(r, x, y) {
                    let (fx, fy) = (part.x + x, part.y + y);
                    assert(covers(there, fx, fy));
                    assert(goal(x, y, c) == drawn_on(fx, fy, c));
                    if pointer is Some && pointer_spec(pointer)->0.over(fx, fy) {
                        assert(spot is Some);
                        assert(covers(spot->0, fx, fy));
                        assert(overlap(spot->0, there));
                    }
                }
            }
        }
        return;
    };
    let ghost copied = *picture;
    let mut y = under.y;
    while y < under.y + under.h
        invariant
            under.y <= y <= under.y + under.h,
            !empty(under),
            !empty(part),
            right(part) <= 65_535,
            bottom(part) <= 65_535,
            inside(under, there),
            there == (Rect { x: (part.x + r.x) as u32, y: (part.y + r.y) as u32, w: r.w, h: r.h }),
            inside_frame(r, picture.size_spec()),
            inside_frame(part, frame.size_spec()),
            picture.wf(),
            picture.size_spec() == size_of(part),
            copied.size_spec() == size_of(part),
            drawn_on == with_pointer(image_of(*frame), Some(*pointer)),
            forall|i: int, j: int, c: int|
                in_frame(size_of(part), i, j) && 0 <= c < 3 ==> #[trigger] picture.byte(i, j, c)
                    == if covers(under, part.x + i, part.y + j) && part.y + j < y {
                    drawn_on(part.x + i, part.y + j, c)
                } else {
                    copied.byte(i, j, c)
                },
        decreases under.y + under.h - y,
    {
        let mut x = under.x;
        while x < under.x + under.w
            invariant
                under.x <= x <= under.x + under.w,
                under.y <= y < under.y + under.h,
                !empty(part),
                right(part) <= 65_535,
                bottom(part) <= 65_535,
                !empty(under),
                inside(under, there),
                there == (Rect {
                    x: (part.x + r.x) as u32,
                    y: (part.y + r.y) as u32,
                    w: r.w,
                    h: r.h,
                }),
                inside_frame(r, picture.size_spec()),
                inside_frame(part, frame.size_spec()),
                picture.wf(),
                picture.size_spec() == size_of(part),
                copied.size_spec() == size_of(part),
                drawn_on == with_pointer(image_of(*frame), Some(*pointer)),
                forall|i: int, j: int, c: int|
                    in_frame(size_of(part), i, j) && 0 <= c < 3 ==> #[trigger] picture.byte(i, j, c)
                        == if covers(under, part.x + i, part.y + j) && (part.y + j < y || part.y + j
                        == y && part.x + i < x) {
                        drawn_on(part.x + i, part.y + j, c)
                    } else {
                        copied.byte(i, j, c)
                    },
            decreases under.x + under.w - x,
        {
            let colour = pixel_with(frame, pointer, x, y);
            picture.set(x - part.x, y - part.y, colour);
            x += 1;
        }
        y += 1;
    }
    proof {
        assert forall|i: int, j: int, c: int|
            in_frame(picture.size_spec(), i, j) && 0 <= c < 3 implies #[trigger] picture.byte(
            i,
            j,
            c,
        ) == if covers(r, i, j) {
            goal(i, j, c)
        } else {
            old(picture).byte(i, j, c)
        } by {
            let (fx, fy) = (part.x + i, part.y + j);
            assert(covers(there, fx, fy) <==> covers(r, i, j));
            assert(copied.byte(i, j, c) == if covers(r, i, j) {
                image_of(*frame)(fx, fy, c)
            } else {
                old(picture).byte(i, j, c)
            });
            assert(goal(i, j, c) == drawn_on(fx, fy, c));
            if covers(r, i, j) && !covers(under, fx, fy) {
                assert(!covers(spot->0, fx, fy));
                assert(!pointer.over(fx, fy));
            }
        }
    }
}

/// At full size a scaled pixel is the pixel.
proof fn lemma_full(p: Image, size: FrameSize, x: int, y: int, c: int)
    requires
        in_frame(size, x, y),
    ensures
        scaled(p, size, 1)(x, y, c) == p(x, y, c),
{
    let b = block_of(size, 1, x, y);
    assert(b.w == 1 && b.h == 1 && b.x == x && b.y == y);
    assert(row_sum(p, x, y, 0, c) == 0);
    assert(row_sum(p, x, y, 1, c) == p(x, y, c));
    assert(block_sum(p, x, y, 1, 0, c) == 0);
    assert(block_sum(p, x, y, 1, 1, c) == p(x, y, c));
}

/// The sum of a block of `p` that `q` has elsewhere.
proof fn lemma_moved_block(
    p: Image,
    q: Image,
    x: int,
    y: int,
    dx: int,
    dy: int,
    w: nat,
    h: nat,
    c: int,
)
    requires
        forall|i: int, j: int|
            x <= i < x + w && y <= j < y + h ==> #[trigger] p(i, j, c) == q(dx + i, dy + j, c),
    ensures
        block_sum(p, x, y, w, h, c) == block_sum(q, dx + x, dy + y, w, h, c),
    decreases h,
{
    if h > 0 {
        lemma_moved_block(p, q, x, y, dx, dy, w, (h - 1) as nat, c);
        lemma_moved_row(p, q, x, y + h - 1, dx, dy, w, c);
    }
}

proof fn lemma_moved_row(p: Image, q: Image, x: int, y: int, dx: int, dy: int, w: nat, c: int)
    requires
        forall|i: int| x <= i < x + w ==> #[trigger] p(i, y, c) == q(dx + i, dy + y, c),
    ensures
        row_sum(p, x, y, w, c) == row_sum(q, dx + x, dy + y, w, c),
    decreases w,
{
    if w > 0 {
        lemma_moved_row(p, q, x, y, dx, dy, (w - 1) as nat, c);
        assert(p(x + w - 1, y, c) == q(dx + (x + w - 1), dy + y, c));
    }
}

proof fn lemma_sum_bound(p: Image, x: int, y: int, w: nat, h: nat, c: int)
    ensures
        0 <= block_sum(p, x, y, w, h, c) <= 255 * (w * h),
    decreases h,
{
    if h > 0 {
        lemma_sum_bound(p, x, y, w, (h - 1) as nat, c);
        lemma_row_bound(p, x, y + h - 1, w, c);
        assert(w * h == w * (h - 1) + w) by (nonlinear_arith);
    } else {
        assert(w * h == 0) by (nonlinear_arith)
            requires
                h == 0,
        ;
    }
}

proof fn lemma_row_bound(p: Image, x: int, y: int, w: nat, c: int)
    ensures
        0 <= row_sum(p, x, y, w, c) <= 255 * w,
    decreases w,
{
    if w > 0 {
        lemma_row_bound(p, x, y, (w - 1) as nat, c);
    }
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
    FrameCopy::black(size)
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
