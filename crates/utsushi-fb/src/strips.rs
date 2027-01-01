//! Large rectangles cut into strips, for encodings whose data a client may
//! read into memory as a whole (Raw).
//!
//! F-9 (P3 instruction §4.6) is stated by the `ensures` of [`strips`] and by
//! [`strips_partition`].

use crate::rect::*;
use vstd::prelude::*;

/// The most bytes of pixels in one rectangle. The strictest limit known is
/// 32 MiB (TigerVNC); see design §11 for the choice.
#[verus_verify]
pub const MAX_STRIP_BYTES: u32 = 2 * 1024 * 1024;

/// The most strips of one update. The count of a FramebufferUpdate is a `u16`;
/// 19 places are left for the 16 moves and 3 pseudo-rectangles.
#[verus_verify]
pub const MAX_STRIPS: usize = 65_516;

verus! {

// ---- Statements (fixed by approval) -------------------------------------------

/// What RFB allows: sides of a `u16`, and pixels of 1, 2 or 4 bytes.
pub open spec fn sizes_of_rfb(size: FrameSize, bytes_per_pixel: u32) -> bool {
    &&& size.width <= 65_535
    &&& size.height <= 65_535
    &&& (bytes_per_pixel == 1 || bytes_per_pixel == 2 || bytes_per_pixel == 4)
}

/// The bytes of the pixels of `r`.
pub open spec fn pixel_bytes(r: Rect, bytes_per_pixel: u32) -> int {
    r.w * bytes_per_pixel * r.h
}

/// The rows of a strip of width `w`: as many as fit.
pub open spec fn strip_rows(w: u32, bytes_per_pixel: u32) -> int {
    MAX_STRIP_BYTES as int / (w * bytes_per_pixel)
}

/// How many strips `r` makes: `h / rows`, rounded up; none if `r` is empty.
pub open spec fn strip_count(r: Rect, bytes_per_pixel: u32) -> int {
    if empty(r) {
        0
    } else {
        (r.h + strip_rows(r.w, bytes_per_pixel) - 1) / strip_rows(r.w, bytes_per_pixel)
    }
}

/// The strip `k` of `r`: its full width, the last one with the rows left over.
pub open spec fn strip(r: Rect, bytes_per_pixel: u32, k: int) -> Rect {
    let rows = strip_rows(r.w, bytes_per_pixel);
    Rect {
        x: r.x,
        y: (r.y + k * rows) as u32,
        w: r.w,
        h: (if r.h - k * rows < rows { r.h - k * rows } else { rows }) as u32,
    }
}

/// How many strips `rects` make together.
pub open spec fn strips_needed(rects: Seq<Rect>, bytes_per_pixel: u32) -> int
    decreases rects.len(),
{
    if rects.len() == 0 {
        0
    } else {
        strips_needed(rects.drop_last(), bytes_per_pixel) + strip_count(
            rects.last(),
            bytes_per_pixel,
        )
    }
}

// ---- Proofs -------------------------------------------------------------------

/// A strip has at least 8 rows, so no rectangle makes more than 8192.
proof fn lemma_rows(r: Rect, bytes_per_pixel: u32)
    requires
        !empty(r),
        r.w <= 65_535,
        r.h <= 65_535,
        bytes_per_pixel == 1 || bytes_per_pixel == 2 || bytes_per_pixel == 4,
    ensures
        1 <= r.w * bytes_per_pixel <= 262_140,
        8 <= strip_rows(r.w, bytes_per_pixel) <= MAX_STRIP_BYTES,
        (r.w * bytes_per_pixel) * strip_rows(r.w, bytes_per_pixel) <= MAX_STRIP_BYTES,
        1 <= strip_count(r, bytes_per_pixel) <= 8192,
{
    let row = r.w * bytes_per_pixel;
    let rows = strip_rows(r.w, bytes_per_pixel);
    assert(1 <= row <= 262_140) by (nonlinear_arith)
        requires
            row == r.w * bytes_per_pixel,
            1 <= r.w <= 65_535,
            1 <= bytes_per_pixel <= 4,
    ;
    let max = MAX_STRIP_BYTES as int;
    assert(8 <= rows <= max && row * rows <= max) by (nonlinear_arith)
        requires
            rows == max / row,
            max == 2_097_152,
            1 <= row <= 262_140,
    ;
    let h = r.h as int;
    assert(1 <= (h + rows - 1) / rows <= 8192) by (nonlinear_arith)
        requires
            8 <= rows,
            1 <= h <= 65_535,
    ;
}

/// Strip `k` starts inside `r`, and all before the last have full height.
proof fn lemma_strip(r: Rect, bytes_per_pixel: u32, k: int)
    requires
        !empty(r),
        r.w <= 65_535,
        r.h <= 65_535,
        bytes_per_pixel == 1 || bytes_per_pixel == 2 || bytes_per_pixel == 4,
        bottom(r) <= u32::MAX,
        0 <= k < strip_count(r, bytes_per_pixel),
    ensures
        0 <= k * strip_rows(r.w, bytes_per_pixel) < r.h,
        k + 1 < strip_count(r, bytes_per_pixel) ==> (k + 1) * strip_rows(r.w, bytes_per_pixel)
            < r.h,
        k + 1 == strip_count(r, bytes_per_pixel) ==> (k + 1) * strip_rows(r.w, bytes_per_pixel)
            >= r.h,
        (k + 1) * strip_rows(r.w, bytes_per_pixel) == k * strip_rows(r.w, bytes_per_pixel)
            + strip_rows(r.w, bytes_per_pixel),
        !empty(strip(r, bytes_per_pixel, k)),
        inside(strip(r, bytes_per_pixel, k), r),
        pixel_bytes(strip(r, bytes_per_pixel, k), bytes_per_pixel) <= MAX_STRIP_BYTES,
{
    lemma_rows(r, bytes_per_pixel);
    let rows = strip_rows(r.w, bytes_per_pixel);
    let n = strip_count(r, bytes_per_pixel);
    let h = r.h as int;
    assert((n - 1) * rows < h <= n * rows) by (nonlinear_arith)
        requires
            n == (h + rows - 1) / rows,
            rows >= 8,
    ;
    assert(0 <= k * rows <= (n - 1) * rows) by (nonlinear_arith)
        requires
            0 <= k <= n - 1,
            rows >= 8,
    ;
    assert((k + 1) * rows == k * rows + rows) by (nonlinear_arith);
    if k + 1 < n {
        assert((k + 1) * rows <= (n - 1) * rows) by (nonlinear_arith)
            requires
                k + 1 <= n - 1,
                rows >= 8,
        ;
    }
    let s = strip(r, bytes_per_pixel, k);
    let row = r.w * bytes_per_pixel;
    assert(row * s.h <= row * rows) by (nonlinear_arith)
        requires
            0 <= s.h <= rows,
            row >= 1,
    ;
}

/// F-9: the strips of one rectangle cover exactly its pixels, and no two of
/// them have a pixel in common.
pub proof fn strips_partition(r: Rect, bytes_per_pixel: u32)
    requires
        !empty(r),
        r.w <= 65_535,
        r.h <= 65_535,
        bytes_per_pixel == 1 || bytes_per_pixel == 2 || bytes_per_pixel == 4,
        bottom(r) <= u32::MAX,
    ensures
        forall|px: int, py: int| #[trigger]
            covers(r, px, py) <==> covered(
                Seq::new(
                    strip_count(r, bytes_per_pixel) as nat,
                    |k: int| strip(r, bytes_per_pixel, k),
                ),
                px,
                py,
            ),
        forall|i: int, j: int|
            0 <= i < j < strip_count(r, bytes_per_pixel) ==> !overlap(
                #[trigger] strip(r, bytes_per_pixel, i),
                #[trigger] strip(r, bytes_per_pixel, j),
            ),
{
    let n = strip_count(r, bytes_per_pixel);
    let rows = strip_rows(r.w, bytes_per_pixel);
    let all = Seq::new(n as nat, |k: int| strip(r, bytes_per_pixel, k));
    lemma_rows(r, bytes_per_pixel);
    assert forall|px: int, py: int| #[trigger] covers(r, px, py) implies covered(all, px, py) by {
        let d = py - r.y;
        let k = d / rows;
        let h = r.h as int;
        assert(0 <= k < n && k * rows <= d < k * rows + rows) by (nonlinear_arith)
            requires
                k == d / rows,
                n == (h + rows - 1) / rows,
                0 <= d < h,
                rows >= 8,
        ;
        lemma_strip(r, bytes_per_pixel, k);
        assert(covers(all[k], px, py));
    }
    assert forall|px: int, py: int| covered(all, px, py) implies #[trigger] covers(r, px, py) by {
        let k = choose|k: int| 0 <= k < all.len() && #[trigger] covers(all[k], px, py);
        lemma_strip(r, bytes_per_pixel, k);
    }
    assert forall|i: int, j: int| 0 <= i < j < n implies !overlap(
        #[trigger] strip(r, bytes_per_pixel, i),
        #[trigger] strip(r, bytes_per_pixel, j),
    ) by {
        lemma_strip(r, bytes_per_pixel, i);
        lemma_strip(r, bytes_per_pixel, j);
        assert((i + 1) * rows <= j * rows) by (nonlinear_arith)
            requires
                i + 1 <= j,
                rows >= 8,
        ;
    }
}

/// A part of the list needs no more strips than the whole.
proof fn lemma_needed_grows(rects: Seq<Rect>, bytes_per_pixel: u32, size: FrameSize, k: int)
    requires
        sizes_of_rfb(size, bytes_per_pixel),
        forall|i: int| 0 <= i < rects.len() ==> inside_frame(#[trigger] rects[i], size),
        0 <= k <= rects.len(),
    ensures
        strips_needed(rects.take(k), bytes_per_pixel) <= strips_needed(rects, bytes_per_pixel),
    decreases rects.len() - k,
{
    if k == rects.len() {
        assert(rects.take(k) == rects);
    } else {
        lemma_needed_grows(rects, bytes_per_pixel, size, k + 1);
        assert(rects.take(k + 1).drop_last() == rects.take(k));
        assert(inside_frame(rects[k], size));
        if !empty(rects[k]) {
            lemma_rows(rects[k], bytes_per_pixel);
        }
    }
}

// ---- Code ---------------------------------------------------------------------

/// Appends the strips of `r`.
fn split(r: Rect, bytes_per_pixel: u32, out: &mut Vec<Rect>)
    requires
        !empty(r),
        r.w <= 65_535,
        r.h <= 65_535,
        bytes_per_pixel == 1 || bytes_per_pixel == 2 || bytes_per_pixel == 4,
        bottom(r) <= u32::MAX,
    ensures
        final(out)@ == old(out)@ + Seq::new(
            strip_count(r, bytes_per_pixel) as nat,
            |k: int| strip(r, bytes_per_pixel, k),
        ),
{
    proof {
        lemma_rows(r, bytes_per_pixel);
        lemma_strip(r, bytes_per_pixel, 0);
    }
    let ghost n = strip_count(r, bytes_per_pixel);
    let ghost before = out@;
    let ghost mut k: int = 0;
    let rows = MAX_STRIP_BYTES / (r.w * bytes_per_pixel);
    let mut done: u32 = 0;
    while done < r.h
        invariant
            !empty(r),
            r.w <= 65_535,
            r.h <= 65_535,
            bytes_per_pixel == 1 || bytes_per_pixel == 2 || bytes_per_pixel == 4,
            bottom(r) <= u32::MAX,
            rows == strip_rows(r.w, bytes_per_pixel),
            rows >= 8,
            n == strip_count(r, bytes_per_pixel),
            0 <= k <= n,
            k < n ==> done == k * rows,
            k == n ==> done == r.h,
            k < n ==> done < r.h,
            out@ == before + Seq::new(k as nat, |j: int| strip(r, bytes_per_pixel, j)),
        decreases r.h - done,
    {
        proof {
            lemma_strip(r, bytes_per_pixel, k);
        }
        let left = r.h - done;
        let h = if left < rows { left } else { rows };
        out.push(Rect::new(r.x, r.y + done, r.w, h));
        done += h;
        proof {
            k = k + 1;
            assert(out@ =~= before + Seq::new(k as nat, |j: int| strip(r, bytes_per_pixel, j)));
        }
    }
}

/// A rectangle inside the frame that covers every one of `rects`.
pub(crate) fn bounds(rects: &[Rect], size: FrameSize) -> (r: Rect)
    requires
        forall|i: int| 0 <= i < rects@.len() ==> inside_frame(#[trigger] rects@[i], size),
    ensures
        inside_frame(r, size),
        forall|px: int, py: int| #[trigger] covered(rects@, px, py) ==> covers(r, px, py),
{
    let mut b = Rect::new(0, 0, 0, 0);
    let mut i = 0;
    while i < rects.len()
        invariant
            i <= rects@.len(),
            forall|j: int| 0 <= j < rects@.len() ==> inside_frame(#[trigger] rects@[j], size),
            inside_frame(b, size),
            forall|j: int, px: int, py: int|
                0 <= j < i && #[trigger] covers(rects@[j], px, py) ==> covers(b, px, py),
        decreases rects@.len() - i,
    {
        let ghost old_b = b;
        let next = rects[i];
        let both = b.bounding_box(&next);
        assert(inside(old_b, both) && inside(next, both));
        b = match both.clip(size) {
            Some(c) => c,
            None => Rect::new(0, 0, 0, 0),
        };
        proof {
            assert forall|j: int, px: int, py: int|
                0 <= j < i + 1 && #[trigger] covers(rects@[j], px, py) implies covers(b, px, py) by {
                assert(inside_frame(rects@[j], size));
                assert(covers(both, px, py));
                assert(covers(frame_rect(size), px, py));
            }
        }
        i += 1;
    }
    b
}

/// The rectangles to send for `rects`, each of at most [`MAX_STRIP_BYTES`]
/// bytes of pixels. A rectangle within the limit stays as it is; a larger one
/// is cut into strips of its full width. If that makes more than
/// [`MAX_STRIPS`], the strips of one rectangle around all of them are sent.
///
/// F-9: every pixel of `rects` is covered; every rectangle returned is not
/// empty, lies inside the frame and is within the limit; there are at most
/// [`MAX_STRIPS`]; and if the strips of `rects` are no more than that, no other
/// pixel is covered.
pub fn strips(rects: &[Rect], size: FrameSize, bytes_per_pixel: u32) -> (r: Vec<Rect>)
    requires
        sizes_of_rfb(size, bytes_per_pixel),
        forall|i: int| 0 <= i < rects@.len() ==> inside_frame(#[trigger] rects@[i], size),
    ensures
        r@.len() <= MAX_STRIPS,
        forall|i: int|
            0 <= i < r@.len() ==> !empty(#[trigger] r@[i]) && inside_frame(r@[i], size)
                && pixel_bytes(r@[i], bytes_per_pixel) <= MAX_STRIP_BYTES,
        forall|px: int, py: int| covered(rects@, px, py) ==> #[trigger] covered(r@, px, py),
        strips_needed(rects@, bytes_per_pixel) <= MAX_STRIPS ==> forall|px: int, py: int| #[trigger]
            covered(r@, px, py) ==> covered(rects@, px, py),
{
    let mut out: Vec<Rect> = Vec::new();
    let mut i = 0;
    while i < rects.len()
        invariant
            i <= rects@.len(),
            sizes_of_rfb(size, bytes_per_pixel),
            forall|j: int| 0 <= j < rects@.len() ==> inside_frame(#[trigger] rects@[j], size),
            out@.len() <= MAX_STRIPS,
            out@.len() == strips_needed(rects@.take(i as int), bytes_per_pixel),
            forall|j: int|
                0 <= j < out@.len() ==> !empty(#[trigger] out@[j]) && inside_frame(out@[j], size)
                    && pixel_bytes(out@[j], bytes_per_pixel) <= MAX_STRIP_BYTES,
            forall|px: int, py: int| #[trigger]
                covered(out@, px, py) <==> covered(rects@.take(i as int), px, py),
        decreases rects@.len() - i,
    {
        let next = rects[i];
        let ghost before = out@;
        let ghost done = rects@.take(i as int);
        let ghost now = rects@.take(i + 1);
        proof {
            assert(now.drop_last() == done);
            assert(now == done.push(next));
            assert(inside_frame(next, size));
        }
        if !next.is_empty() {
            if count(&next, bytes_per_pixel) > MAX_STRIPS - out.len() {
                proof {
                    lemma_needed_grows(rects@, bytes_per_pixel, size, i + 1);
                }
                let around = bounds(rects, size);
                let mut whole: Vec<Rect> = Vec::new();
                if !around.is_empty() {
                    proof {
                        lemma_rows(around, bytes_per_pixel);
                        strips_partition(around, bytes_per_pixel);
                        assert forall|j: int| 0 <= j < strip_count(around, bytes_per_pixel) implies {
                            let s = #[trigger] strip(around, bytes_per_pixel, j);
                            !empty(s) && inside_frame(s, size) && pixel_bytes(s, bytes_per_pixel)
                                <= MAX_STRIP_BYTES
                        } by {
                            lemma_strip(around, bytes_per_pixel, j);
                        }
                    }
                    split(around, bytes_per_pixel, &mut whole);
                    assert(whole@ =~= Seq::new(
                        strip_count(around, bytes_per_pixel) as nat,
                        |k: int| strip(around, bytes_per_pixel, k),
                    ));
                }
                return whole;
            }
            split(next, bytes_per_pixel, &mut out);
        }
        proof {
            let added = Seq::new(
                strip_count(next, bytes_per_pixel) as nat,
                |k: int| strip(next, bytes_per_pixel, k),
            );
            assert(out@ =~= before + added);
            if !empty(next) {
                lemma_rows(next, bytes_per_pixel);
                strips_partition(next, bytes_per_pixel);
                assert forall|j: int| 0 <= j < out@.len() implies !empty(#[trigger] out@[j])
                    && inside_frame(out@[j], size) && pixel_bytes(out@[j], bytes_per_pixel)
                    <= MAX_STRIP_BYTES by {
                    if j >= before.len() {
                        lemma_strip(next, bytes_per_pixel, j - before.len());
                    } else {
                        assert(out@[j] == before[j]);
                    }
                }
            }
            assert forall|px: int, py: int| #[trigger]
                covered(out@, px, py) <==> covered(now, px, py) by {
                if covered(before, px, py) {
                    let j = choose|j: int| 0 <= j < before.len() && #[trigger] covers(before[j], px, py);
                    assert(covers(out@[j], px, py));
                }
                if covered(added, px, py) {
                    let j = choose|j: int| 0 <= j < added.len() && #[trigger] covers(added[j], px, py);
                    assert(covers(out@[before.len() + j], px, py));
                }
                if covered(out@, px, py) {
                    let j = choose|j: int| 0 <= j < out@.len() && #[trigger] covers(out@[j], px, py);
                    if j < before.len() {
                        assert(covers(before[j], px, py));
                    } else {
                        assert(covers(added[j - before.len()], px, py));
                    }
                }
                if covered(done, px, py) {
                    let j = choose|j: int| 0 <= j < done.len() && #[trigger] covers(done[j], px, py);
                    assert(covers(now[j], px, py));
                }
                if covers(next, px, py) {
                    assert(covers(now[i as int], px, py));
                }
                if covered(now, px, py) {
                    let j = choose|j: int| 0 <= j < now.len() && #[trigger] covers(now[j], px, py);
                    if j < i {
                        assert(covers(done[j], px, py));
                    }
                }
            }
        }
        i += 1;
    }
    assert(rects@.take(i as int) == rects@);
    out
}

} // verus!

/// How many strips [`split`] appends.
// `vstd` does not specify `div_ceil`.
#[allow(clippy::manual_div_ceil)]
#[verus_spec(n =>
    requires
        !empty(*r),
        r.w <= 65_535,
        r.h <= 65_535,
        bytes_per_pixel == 1 || bytes_per_pixel == 2 || bytes_per_pixel == 4,
    ensures
        n == strip_count(*r, bytes_per_pixel),
        1 <= n <= 8192,
)]
fn count(r: &Rect, bytes_per_pixel: u32) -> usize {
    proof! { lemma_rows(*r, bytes_per_pixel); }
    let rows = MAX_STRIP_BYTES / (r.w * bytes_per_pixel);
    ((r.h + rows - 1) / rows) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(rects: &[Rect], w: u32, h: u32, bytes_per_pixel: u32) -> Vec<Rect> {
        strips(rects, FrameSize::new(w, h), bytes_per_pixel)
    }

    #[test]
    fn a_rectangle_at_the_limit_stays_whole() {
        // 1024 × 512 × 4 is exactly 2 MiB.
        let r = Rect::new(3, 5, 1024, 512);
        assert_eq!(cut(&[r], 2000, 2000, 4), [r]);
        assert_eq!(
            cut(&[Rect::new(3, 5, 1024, 513)], 2000, 2000, 4),
            [r, Rect::new(3, 517, 1024, 1)]
        );
    }

    #[test]
    fn the_bytes_are_those_of_the_format() {
        let full = [Rect::new(0, 0, 5760, 2160)];
        assert_eq!(cut(&full, 5760, 2160, 4).len(), 24);
        assert_eq!(cut(&full, 5760, 2160, 2).len(), 12);
        assert_eq!(cut(&full, 5760, 2160, 1).len(), 6);
    }

    #[test]
    fn empty_rectangles_are_left_out() {
        assert!(cut(&[], 100, 100, 4).is_empty());
        assert!(cut(&[Rect::new(1, 1, 0, 9)], 100, 100, 4).is_empty());
    }

    #[test]
    fn too_many_strips_become_those_of_one_rectangle() {
        let full = Rect::new(0, 0, 65_535, 65_535);
        // 7 × 8192 fit, 8 × 8192 do not.
        assert_eq!(cut(&[full; 7], 65_535, 65_535, 4).len(), 7 * 8192);
        let r = cut(&[full; 64], 65_535, 65_535, 4);
        assert_eq!(r.len(), 8192);
        assert_eq!(r, cut(&[full], 65_535, 65_535, 4));
    }
}
