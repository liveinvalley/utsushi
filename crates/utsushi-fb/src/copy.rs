//! The networking side's copy of the captured frame: F-8.
//!
//! The hub keeps one copy of the source's frame and updates it after each frame
//! event: it copies the pixels of the moves' destinations and of the dirty
//! rectangles from the source, and nothing else. F-8: after [`FrameCopy::apply`]
//! every pixel the event covers equals the source's, and every other pixel is
//! unchanged. So if the copy equalled the source before the event, and the
//! source changed only where the event says ([`lemma_copy_follows_source`]),
//! the copy equals the source after it: the premise of F-4, that the frame a
//! connection sends from changes exactly as the events describe.

use crate::damage::Move;
use crate::frame::{FRAME_BYTES_PER_PIXEL, FrameRef};
use crate::rect::*;
use vstd::prelude::*;

verus! {

/// Bytes from one row of a copy to the next.
pub open spec fn row_bytes(size: FrameSize) -> int {
    4 * size.width
}

/// Bytes in a copy of a frame of the given size.
pub open spec fn copy_len(size: FrameSize) -> int {
    size.height * row_bytes(size)
}

/// Where byte `c` of pixel `(x, y)` is in a copy.
pub open spec fn copy_index(size: FrameSize, x: int, y: int, c: int) -> int {
    y * row_bytes(size) + 4 * x + c
}

/// Byte `c` of pixel `(x, y)` of a frame.
pub open spec fn source_byte(frame: FrameRef, x: int, y: int, c: int) -> u8 {
    frame.pixels_spec()[y * frame.stride_spec() + 4 * x + c]
}

/// A copy of `size` fits in the frame: it is the frame's top-left part.
pub open spec fn fits(size: FrameSize, frame: FrameSize) -> bool {
    size.width <= frame.width && size.height <= frame.height
}

/// Some of the first `k` moves has its destination over the pixel.
pub open spec fn moves_cover(moves: Seq<Move>, k: int, x: int, y: int) -> bool {
    exists|i: int| 0 <= i < k && #[trigger] covers(crate::damage::dst(moves[i]), x, y)
}

/// The pixel is one a frame event may have changed: under a move's
/// destination or a dirty rectangle.
pub open spec fn event_covers(moves: Seq<Move>, dirty: Seq<Rect>, x: int, y: int) -> bool {
    moves_cover(moves, moves.len() as int, x, y) || covered(dirty, x, y)
}

/// A copy of the top-left part of a captured frame, BGRA32, rows
/// `4 * width` bytes apart.
#[derive(Clone, Debug)]
pub struct FrameCopy {
    size: FrameSize,
    pixels: Vec<u8>,
}

/// `y * row + 4 * x + c` lies in row `y` of a copy, and two bytes of the
/// copy have the same index only if they are the same byte.
proof fn lemma_copy_index(size: FrameSize, x: int, y: int, c: int, row: int, j: int)
    requires
        in_frame(size, x, y),
        0 <= c < 4,
        0 <= row < size.height,
        0 <= j < row_bytes(size),
    ensures
        0 <= copy_index(size, x, y, c) < copy_len(size),
        y * row_bytes(size) <= copy_index(size, x, y, c) < y * row_bytes(size) + row_bytes(size),
        y < row ==> copy_index(size, x, y, c) < row * row_bytes(size),
        row * row_bytes(size) + row_bytes(size) <= copy_len(size),
        (copy_index(size, x, y, c) == row * row_bytes(size) + j) <==> (y == row && 4 * x + c == j),
{
    let rb = row_bytes(size);
    vstd::arithmetic::mul::lemma_mul_nonnegative(y, rb);
    vstd::arithmetic::mul::lemma_mul_nonnegative(row, rb);
    // (n + 1) * rb == n * rb + rb, and it grows with n.
    vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(rb, y, 1);
    vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(rb, row, 1);
    vstd::arithmetic::mul::lemma_mul_inequality(y + 1, size.height as int, rb);
    vstd::arithmetic::mul::lemma_mul_is_commutative(size.height as int, rb);
    vstd::arithmetic::mul::lemma_mul_inequality(row + 1, size.height as int, rb);
    if y < row {
        vstd::arithmetic::mul::lemma_mul_inequality(y + 1, row, rb);
    }
    if row < y {
        vstd::arithmetic::mul::lemma_mul_inequality(row + 1, y, rb);
    }
}

/// Byte `j` of row `y` of a frame lies inside its pixels, for a copy that fits.
proof fn lemma_source_index(frame: FrameRef, size: FrameSize, y: int, j: int)
    requires
        crate::frame::frame_is_valid(frame.pixels_spec().len() as int, frame.size_spec(), frame.stride_spec()),
        fits(size, frame.size_spec()),
        0 <= y < size.height,
        0 <= j < row_bytes(size),
    ensures
        0 <= y * frame.stride_spec() + j < frame.pixels_spec().len(),
{
    let s = frame.stride_spec();
    let h = frame.size_spec().height as int;
    vstd::arithmetic::mul::lemma_mul_nonnegative(y, s);
    vstd::arithmetic::mul::lemma_mul_inequality(y, h - 1, s);
    vstd::arithmetic::mul::lemma_mul_is_commutative(h - 1, s);
}

impl FrameCopy {
    pub closed spec fn size_spec(&self) -> FrameSize {
        self.size
    }

    /// Byte `c` of pixel `(x, y)`.
    pub closed spec fn byte(&self, x: int, y: int, c: int) -> u8 {
        self.pixels@[copy_index(self.size, x, y, c)]
    }

    /// Internal invariant: proof facts only. Every constructor ensures it and
    /// every operation requires and ensures it.
    pub closed spec fn wf(&self) -> bool {
        &&& self.pixels@.len() == copy_len(self.size)
        &&& row_bytes(self.size) <= usize::MAX
    }

    /// A copy of the top-left `size` pixels of `source`; `None` if `size` does
    /// not fit in the source.
    pub fn new(source: &FrameRef<'_>, size: FrameSize) -> (r: Option<Self>)
        ensures
            r.is_some() == fits(size, source.size_spec()),
            r matches Some(copy) ==> {
                &&& copy.wf()
                &&& copy.size_spec() == size
                &&& forall|x: int, y: int, c: int|
                    in_frame(size, x, y) && 0 <= c < 4 ==> #[trigger] copy.byte(x, y, c)
                        == source_byte(*source, x, y, c)
            },
    {
        let frame_size = source.size();
        if size.width > frame_size.width || size.height > frame_size.height {
            return None;
        }
        source.prove_valid();
        let src = source.pixels();
        let stride = source.stride();
        let row = FRAME_BYTES_PER_PIXEL * size.width as usize;
        let mut pixels: Vec<u8> = Vec::new();
        let mut y: usize = 0;
        while y < size.height as usize
            invariant
                fits(size, source.size_spec()),
                crate::frame::frame_is_valid(src@.len() as int, source.size_spec(), stride as int),
                src@.len() <= usize::MAX,
                src@ == source.pixels_spec(),
                stride == source.stride_spec(),
                row == row_bytes(size),
                y <= size.height,
                pixels@.len() == y * row_bytes(size),
                forall|x: int, yy: int, c: int|
                    in_frame(size, x, yy) && yy < y && 0 <= c < 4 ==> #[trigger] pixels@[copy_index(
                        size,
                        x,
                        yy,
                        c,
                    )] == source_byte(*source, x, yy, c),
            decreases size.height - y,
        {
            let ghost before = pixels@;
            proof {
                vstd::arithmetic::mul::lemma_mul_nonnegative(y as int, stride as int);
            }
            let mut j: usize = 0;
            while j < row
                invariant
                    fits(size, source.size_spec()),
                    crate::frame::frame_is_valid(src@.len() as int, source.size_spec(), stride as int),
                    src@.len() <= usize::MAX,
                    src@ == source.pixels_spec(),
                    stride == source.stride_spec(),
                    row == row_bytes(size),
                    y < size.height,
                    j <= row,
                    pixels@.len() == y * row_bytes(size) + j,
                    pixels@.subrange(0, y * row_bytes(size)) == before,
                    forall|k: int| 0 <= k < j ==> #[trigger] pixels@[y * row_bytes(size) + k]
                        == src@[y * stride + k],
                decreases row - j,
            {
                proof {
                    lemma_source_index(*source, size, y as int, j as int);
                }
                let i = y * stride + j;
                pixels.push(src[i]);
                assert(pixels@.subrange(0, y * row_bytes(size)) =~= before);
                j += 1;
            }
            proof {
                vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(
                    row_bytes(size),
                    y as int,
                    1,
                );
                assert forall|x: int, yy: int, c: int|
                    in_frame(size, x, yy) && yy < y + 1 && 0 <= c < 4 implies #[trigger] pixels@[copy_index(
                    size,
                    x,
                    yy,
                    c,
                )] == source_byte(*source, x, yy, c) by {
                    lemma_copy_index(size, x, yy, c, yy, 4 * x + c);
                    if yy < y {
                        lemma_copy_index(size, x, yy, c, y as int, 0);
                        assert(pixels@.subrange(0, y * row_bytes(size))[copy_index(size, x, yy, c)]
                            == pixels@[copy_index(size, x, yy, c)]);
                        assert(pixels@[copy_index(size, x, yy, c)] == before[copy_index(size, x, yy, c)]);
                    } else {
                        assert(pixels@[y * row_bytes(size) + (4 * x + c)] == src@[y * stride + (4 * x + c)]);
                    }
                }
            }
            y += 1;
        }
        proof {
            vstd::arithmetic::mul::lemma_mul_is_commutative(size.height as int, row_bytes(size));
        }
        Some(FrameCopy { size, pixels })
    }

    /// A copy of `source`, cropped to at most `max` pixels in each direction.
    pub fn cropped(source: &FrameRef<'_>, max: u32) -> (r: Self)
        ensures
            r.wf(),
            r.size_spec().width == if source.size_spec().width <= max {
                source.size_spec().width
            } else {
                max
            },
            r.size_spec().height == if source.size_spec().height <= max {
                source.size_spec().height
            } else {
                max
            },
            forall|x: int, y: int, c: int|
                in_frame(r.size_spec(), x, y) && 0 <= c < 4 ==> #[trigger] r.byte(x, y, c)
                    == source_byte(*source, x, y, c),
    {
        let full = source.size();
        let width = if full.width <= max { full.width } else { max };
        let height = if full.height <= max { full.height } else { max };
        let size = FrameSize::new(width, height);
        Self::new(source, size).unwrap()
    }

    pub fn size(&self) -> (r: FrameSize)
        ensures
            r == self.size_spec(),
    {
        self.size
    }

    /// The copy as a frame.
    pub fn as_frame_ref(&self) -> (r: FrameRef<'_>)
        requires
            self.wf(),
        ensures
            r.size_spec() == self.size_spec(),
            forall|x: int, y: int, c: int|
                in_frame(self.size_spec(), x, y) && 0 <= c < 4 ==> #[trigger] source_byte(r, x, y, c)
                    == self.byte(x, y, c),
    {
        let ghost rb = row_bytes(self.size);
        let ghost h = self.size.height as int;
        proof {
            if self.size.width > 0 && self.size.height > 0 {
                vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(rb, h - 1, 1);
                vstd::arithmetic::mul::lemma_mul_is_commutative(h, rb);
                vstd::arithmetic::mul::lemma_mul_is_commutative(h - 1, rb);
                vstd::arithmetic::mul::lemma_mul_inequality(1, h, rb);
            } else if self.size.height > 0 {
                vstd::arithmetic::mul::lemma_mul_basics(h);
            }
        }
        assert(row_bytes(self.size) <= usize::MAX);
        let row = FRAME_BYTES_PER_PIXEL * self.size.width as usize;
        assert(crate::frame::frame_is_valid(self.pixels@.len() as int, self.size, row as int));
        FrameRef::new(self.pixels.as_slice(), self.size, row).unwrap()
    }

    /// Copies the pixels of `rect` inside the copy from `source`.
    fn copy_rect(&mut self, source: &FrameRef<'_>, rect: Rect)
        requires
            old(self).wf(),
            fits(old(self).size, source.size_spec()),
        ensures
            final(self).wf(),
            final(self).size == old(self).size,
            forall|x: int, y: int, c: int|
                in_frame(old(self).size, x, y) && 0 <= c < 4 ==> #[trigger] final(self).byte(x, y, c)
                    == if covers(rect, x, y) {
                    source_byte(*source, x, y, c)
                } else {
                    old(self).byte(x, y, c)
                },
    {
        let size = self.size;
        // Makes `pixels@.len() <= usize::MAX` known to the proof.
        let _ = self.pixels.len();
        source.prove_valid();
        let src = source.pixels();
        let stride = source.stride();
        // The rectangle clipped to the copy: columns x0..x1, rows y0..y1.
        let x0 = rect.x as u64;
        let y0 = rect.y as u64;
        let x1 = if rect.right() <= size.width as u64 { rect.right() } else { size.width as u64 };
        let y1 = if rect.bottom() <= size.height as u64 { rect.bottom() } else { size.height as u64 };
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let row = FRAME_BYTES_PER_PIXEL * size.width as usize;
        let mut y = y0 as usize;
        while y < y1 as usize
            invariant
                self.wf(),
                self.size == size,
                size == old(self).size,
                fits(size, source.size_spec()),
                crate::frame::frame_is_valid(src@.len() as int, source.size_spec(), stride as int),
                src@ == source.pixels_spec(),
                stride == source.stride_spec(),
                row == row_bytes(size),
                src@.len() <= usize::MAX,
                self.pixels@.len() <= usize::MAX,
                x0 == rect.x,
                y0 == rect.y,
                x0 < x1 <= size.width,
                x1 <= right(rect),
                x1 == right(rect) || x1 == size.width,
                y0 < y1 <= size.height,
                y1 <= bottom(rect),
                y1 == bottom(rect) || y1 == size.height,
                y0 <= y <= y1,
                forall|x: int, yy: int, c: int|
                    in_frame(size, x, yy) && 0 <= c < 4 ==> #[trigger] self.byte(x, yy, c) == if covers(
                        rect,
                        x,
                        yy,
                    ) && yy < y {
                        source_byte(*source, x, yy, c)
                    } else {
                        old(self).byte(x, yy, c)
                    },
            decreases y1 - y,
        {
            proof {
                vstd::arithmetic::mul::lemma_mul_nonnegative(y as int, row as int);
                vstd::arithmetic::mul::lemma_mul_nonnegative(y as int, stride as int);
                lemma_copy_index(size, 0, y as int, 0, y as int, 0);
                lemma_source_index(*source, size, y as int, 0);
            }
            let base = y * row;
            let src_base = y * stride;

            let mut j = FRAME_BYTES_PER_PIXEL * x0 as usize;
            let end = FRAME_BYTES_PER_PIXEL * x1 as usize;
            while j < end
                invariant
                    self.wf(),
                    self.size == size,
                        fits(size, source.size_spec()),
                    crate::frame::frame_is_valid(src@.len() as int, source.size_spec(), stride as int),
                    src@ == source.pixels_spec(),
                    stride == source.stride_spec(),
                    row == row_bytes(size),
                    base == y * row_bytes(size),
                    src_base == y * stride,
                    end == 4 * x1,
                    4 * x0 <= j <= end,
                    src@.len() <= usize::MAX,
                    self.pixels@.len() <= usize::MAX,
                    x0 == rect.x,
                    y0 == rect.y,
                    x0 < x1 <= size.width,
                    x1 <= right(rect),
                    x1 == right(rect) || x1 == size.width,
                    y0 <= y < y1,
                    y1 <= size.height,
                    y1 <= bottom(rect),
                    forall|x: int, yy: int, c: int|
                        in_frame(size, x, yy) && 0 <= c < 4 ==> #[trigger] self.byte(x, yy, c) == if covers(
                            rect,
                            x,
                            yy,
                        ) && (yy < y || (yy == y && 4 * x + c < j)) {
                            source_byte(*source, x, yy, c)
                        } else {
                            old(self).byte(x, yy, c)
                        },
                decreases end - j,
            {
                proof {
                    lemma_copy_index(size, 0, y as int, 0, y as int, j as int);
                    lemma_source_index(*source, size, y as int, j as int);
                }
                let ghost head = *self;
                let ghost before = self.pixels@;
                let v = src[src_base + j];
                self.pixels.set(base + j, v);
                proof {
                    assert forall|x: int, yy: int, c: int|
                        in_frame(size, x, yy) && 0 <= c < 4 implies #[trigger] self.byte(x, yy, c)
                        == if covers(rect, x, yy) && (yy < y || (yy == y && 4 * x + c < j + 1)) {
                        source_byte(*source, x, yy, c)
                    } else {
                        old(self).byte(x, yy, c)
                    } by {
                        lemma_copy_index(size, x, yy, c, y as int, j as int);
                        let i = copy_index(size, x, yy, c);
                        assert(head.byte(x, yy, c) == if covers(rect, x, yy) && (yy < y || (yy == y && 4
                            * x + c < j)) {
                            source_byte(*source, x, yy, c)
                        } else {
                            old(self).byte(x, yy, c)
                        });
                        assert(head.byte(x, yy, c) == before[i]);
                        assert(self.byte(x, yy, c) == self.pixels@[i]);
                        if yy == y && 4 * x + c == j {
                            assert(covers(rect, x, yy));
                            assert(self.pixels@[i] == v);
                            assert(source_byte(*source, x, yy, c) == src@[src_base + j]);
                        } else {
                            assert(self.pixels@[i] == before[i]);
                        }
                    }
                }
                j += 1;
            }

            y += 1;
        }
    }

    /// Takes one frame event of a source whose frame now is `source`: copies
    /// the moves' destinations and the dirty rectangles. Does nothing and
    /// returns false if the copy does not fit in the source.
    ///
    /// F-8: every pixel the event covers now equals the source's; every other
    /// pixel is unchanged.
    pub fn apply(&mut self, source: &FrameRef<'_>, moves: &[Move], dirty: &[Rect]) -> (applied: bool)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).size_spec() == old(self).size_spec(),
            applied == fits(old(self).size_spec(), source.size_spec()),
            forall|x: int, y: int, c: int|
                in_frame(old(self).size_spec(), x, y) && 0 <= c < 4 ==> #[trigger] final(self).byte(
                    x,
                    y,
                    c,
                ) == if applied && event_covers(moves@, dirty@, x, y) {
                    source_byte(*source, x, y, c)
                } else {
                    old(self).byte(x, y, c)
                },
    {
        let frame_size = source.size();
        if self.size.width > frame_size.width || self.size.height > frame_size.height {
            return false;
        }
        let ghost size = self.size;
        let mut k: usize = 0;
        while k < moves.len()
            invariant
                self.wf(),
                self.size == size,
                size == old(self).size,
                fits(size, source.size_spec()),
                k <= moves.len(),
                forall|x: int, y: int, c: int|
                    in_frame(size, x, y) && 0 <= c < 4 ==> #[trigger] self.byte(x, y, c) == if moves_cover(
                        moves@,
                        k as int,
                        x,
                        y,
                    ) {
                        source_byte(*source, x, y, c)
                    } else {
                        old(self).byte(x, y, c)
                    },
            decreases moves.len() - k,
        {
            let ghost before = *self;
            let r = moves[k].dst();
            self.copy_rect(source, r);
            proof {
                assert forall|x: int, y: int, c: int|
                    in_frame(size, x, y) && 0 <= c < 4 implies #[trigger] self.byte(x, y, c) == if moves_cover(
                    moves@,
                    k + 1,
                    x,
                    y,
                ) {
                    source_byte(*source, x, y, c)
                } else {
                    old(self).byte(x, y, c)
                } by {
                    assert(before.byte(x, y, c) == if moves_cover(moves@, k as int, x, y) {
                        source_byte(*source, x, y, c)
                    } else {
                        old(self).byte(x, y, c)
                    });
                    if covers(crate::damage::dst(moves@[k as int]), x, y) {
                        assert(moves_cover(moves@, k + 1, x, y));
                    } else if moves_cover(moves@, k + 1, x, y) {
                        let i = choose|i: int| 0 <= i < k + 1 && #[trigger] covers(crate::damage::dst(moves@[i]), x, y);
                        assert(i < k);
                        assert(moves_cover(moves@, k as int, x, y));
                    } else {
                        assert(!moves_cover(moves@, k as int, x, y));
                    }
                }
            }
            k += 1;
        }
        let mut k: usize = 0;
        while k < dirty.len()
            invariant
                self.wf(),
                self.size == size,
                size == old(self).size,
                fits(size, source.size_spec()),
                k <= dirty.len(),
                forall|x: int, y: int, c: int|
                    in_frame(size, x, y) && 0 <= c < 4 ==> #[trigger] self.byte(x, y, c) == if moves_cover(
                        moves@,
                        moves@.len() as int,
                        x,
                        y,
                    ) || covered(dirty@.subrange(0, k as int), x, y) {
                        source_byte(*source, x, y, c)
                    } else {
                        old(self).byte(x, y, c)
                    },
            decreases dirty.len() - k,
        {
            let ghost before = *self;
            self.copy_rect(source, dirty[k]);
            proof {
                let done = dirty@.subrange(0, k as int);
                let next = dirty@.subrange(0, k + 1);
                assert forall|x: int, y: int, c: int|
                    in_frame(size, x, y) && 0 <= c < 4 implies #[trigger] self.byte(x, y, c) == if moves_cover(
                    moves@,
                    moves@.len() as int,
                    x,
                    y,
                ) || covered(next, x, y) {
                    source_byte(*source, x, y, c)
                } else {
                    old(self).byte(x, y, c)
                } by {
                    assert(before.byte(x, y, c) == if moves_cover(moves@, moves@.len() as int, x, y)
                        || covered(done, x, y) {
                        source_byte(*source, x, y, c)
                    } else {
                        old(self).byte(x, y, c)
                    });
                    if covers(dirty@[k as int], x, y) {
                        assert(next[k as int] == dirty@[k as int]);
                        assert(covered(next, x, y));
                    } else if covered(next, x, y) {
                        let i = choose|i: int| 0 <= i < next.len() && #[trigger] covers(next[i], x, y);
                        assert(i < k);
                        assert(done[i] == next[i]);
                        assert(covered(done, x, y));
                    } else if covered(done, x, y) {
                        let i = choose|i: int| 0 <= i < done.len() && #[trigger] covers(done[i], x, y);
                        assert(next[i] == done[i]);
                    }
                }
            }
            k += 1;
        }
        assert(dirty@.subrange(0, dirty@.len() as int) =~= dirty@);
        true
    }
}

/// F-8, the consequence for the hub: if the copy equalled the source frame
/// `before` the event, the source changed only where the event covers, and
/// `apply` took the event, then the copy equals the source frame `after` it.
pub proof fn lemma_copy_follows_source(
    copy_before: FrameCopy,
    copy_after: FrameCopy,
    before: FrameRef,
    after: FrameRef,
    moves: Seq<Move>,
    dirty: Seq<Rect>,
)
    requires
        copy_after.size_spec() == copy_before.size_spec(),
        forall|x: int, y: int, c: int|
            in_frame(copy_before.size_spec(), x, y) && 0 <= c < 4 ==> #[trigger] copy_before.byte(x, y, c)
                == source_byte(before, x, y, c),
        forall|x: int, y: int, c: int|
            in_frame(copy_before.size_spec(), x, y) && 0 <= c < 4 && !event_covers(moves, dirty, x, y)
                ==> #[trigger] source_byte(after, x, y, c) == source_byte(before, x, y, c),
        forall|x: int, y: int, c: int|
            in_frame(copy_before.size_spec(), x, y) && 0 <= c < 4 ==> #[trigger] copy_after.byte(x, y, c)
                == if event_covers(moves, dirty, x, y) {
                source_byte(after, x, y, c)
            } else {
                copy_before.byte(x, y, c)
            },
    ensures
        forall|x: int, y: int, c: int|
            in_frame(copy_after.size_spec(), x, y) && 0 <= c < 4 ==> #[trigger] copy_after.byte(x, y, c)
                == source_byte(after, x, y, c),
{
    assert forall|x: int, y: int, c: int|
        in_frame(copy_after.size_spec(), x, y) && 0 <= c < 4 implies #[trigger] copy_after.byte(x, y, c)
        == source_byte(after, x, y, c) by {
        assert(copy_before.byte(x, y, c) == source_byte(before, x, y, c));
        if !event_covers(moves, dirty, x, y) {
            assert(source_byte(after, x, y, c) == source_byte(before, x, y, c));
        }
    }
}

} // verus!
