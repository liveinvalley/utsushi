//! The frame that a listener shows while it is bound to no session (P3
//! instruction §3.3): one colour with a mark in its middle, a crossed-out
//! screen. It holds no text, so it needs no font.

use crate::copy::*;
use crate::frame::{FRAME_BYTES_PER_PIXEL, FrameRef};
use crate::rect::*;
use vstd::prelude::*;

/// Width and height of the mark in pixels.
#[verus_verify]
pub const MARK_SIDE: u32 = 64;

/// The mark, a row in each number, the leftmost pixel in the highest bit.
#[verus_verify]
#[rustfmt::skip]
pub const MARK: [u64; 64] = [
    0x0000_0000_0000_0000, 0x0000_0000_0000_0000,
    0x0000_0000_0000_0000, 0x0000_0000_0000_0000,
    0x0000_0000_0000_0000, 0x0000_0000_0000_0000,
    0x0000_0000_0000_0000, 0x0000_0000_0000_0000,
    0x0fff_ffff_ffff_fff0, 0x0fff_ffff_ffff_fff0,
    0x0fff_ffff_ffff_fff0, 0x0fff_ffff_ffff_fff0,
    0x0f00_0000_0000_00f0, 0x0f00_0000_0000_00f0,
    0x0f00_0000_0000_00f0, 0x0f00_0000_007c_00f0,
    0x0f00_0000_00f8_00f0, 0x0f00_0000_01f0_00f0,
    0x0f00_0000_03f0_00f0, 0x0f00_0000_07e0_00f0,
    0x0f00_0000_0fc0_00f0, 0x0f00_0000_1f80_00f0,
    0x0f00_0000_3f00_00f0, 0x0f00_0000_7e00_00f0,
    0x0f00_0000_fc00_00f0, 0x0f00_0000_f800_00f0,
    0x0f00_0001_f000_00f0, 0x0f00_0003_e000_00f0,
    0x0f00_0007_c000_00f0, 0x0f00_000f_8000_00f0,
    0x0f00_001f_8000_00f0, 0x0f00_003f_0000_00f0,
    0x0f00_007e_0000_00f0, 0x0f00_00fc_0000_00f0,
    0x0f00_01f8_0000_00f0, 0x0f00_03f0_0000_00f0,
    0x0f00_07e0_0000_00f0, 0x0f00_07c0_0000_00f0,
    0x0f00_0f80_0000_00f0, 0x0f00_0000_0000_00f0,
    0x0f00_0000_0000_00f0, 0x0f00_0000_0000_00f0,
    0x0fff_ffff_ffff_fff0, 0x0fff_ffff_ffff_fff0,
    0x0fff_ffff_ffff_fff0, 0x0fff_ffff_ffff_fff0,
    0x0000_000f_f000_0000, 0x0000_000f_f000_0000,
    0x0000_000f_f000_0000, 0x0000_000f_f000_0000,
    0x0000_000f_f000_0000, 0x0000_000f_f000_0000,
    0x0000_3fff_fffc_0000, 0x0000_3fff_fffc_0000,
    0x0000_3fff_fffc_0000, 0x0000_3fff_fffc_0000,
    0x0000_0000_0000_0000, 0x0000_0000_0000_0000,
    0x0000_0000_0000_0000, 0x0000_0000_0000_0000,
    0x0000_0000_0000_0000, 0x0000_0000_0000_0000,
    0x0000_0000_0000_0000, 0x0000_0000_0000_0000,
];

/// The colours, as pixels of a frame: blue, green, red and a byte that is
/// ignored.
#[verus_verify]
pub const MARK_COLOUR: [u8; 4] = [0xa0, 0xa0, 0xa0, 0xff];
#[verus_verify]
pub const BACKGROUND: [u8; 4] = [0x38, 0x34, 0x30, 0xff];

verus! {

/// Where the mark starts in a frame of `side` pixels, in one direction: in the
/// middle, or at 0 if the frame is smaller. It is then cut off.
pub open spec fn mark_start(side: u32) -> int {
    if side >= MARK_SIDE {
        (side - MARK_SIDE) / 2
    } else {
        0
    }
}

/// The mark covers pixel `(x, y)` of a frame of this size.
pub open spec fn marked(size: FrameSize, x: int, y: int) -> bool {
    let dx = x - mark_start(size.width);
    let dy = y - mark_start(size.height);
    0 <= dx < MARK_SIDE && 0 <= dy < MARK_SIDE && (MARK[dy] >> (63 - dx) as u64) & 1 == 1
}

/// Byte `c` of pixel `(x, y)` of the placeholder.
pub open spec fn placeholder_byte(size: FrameSize, x: int, y: int, c: int) -> u8 {
    if marked(size, x, y) {
        MARK_COLOUR[c]
    } else {
        BACKGROUND[c]
    }
}

/// The pixels of [`placeholder`], rows `4 * width` bytes apart.
fn draw(size: FrameSize) -> (pixels: Vec<u8>)
    requires
        copy_len(size) <= usize::MAX,
    ensures
        pixels@.len() == copy_len(size),
        forall|x: int, y: int, c: int|
            in_frame(size, x, y) && 0 <= c < 4 ==> #[trigger] pixels@[copy_index(size, x, y, c)]
                == placeholder_byte(size, x, y, c),
{
    let left = start(size.width);
    let top = start(size.height);
    let mut pixels: Vec<u8> = Vec::new();
    let mut y: u32 = 0;
    while y < size.height
        invariant
            y <= size.height,
            left == mark_start(size.width),
            top == mark_start(size.height),
            pixels@.len() == y * row_bytes(size),
            forall|x: int, yy: int, c: int|
                in_frame(size, x, yy) && yy < y && 0 <= c < 4 ==> #[trigger] pixels@[copy_index(
                    size,
                    x,
                    yy,
                    c,
                )] == placeholder_byte(size, x, yy, c),
        decreases size.height - y,
    {
        let mut x: u32 = 0;
        while x < size.width
            invariant
                y < size.height,
                x <= size.width,
                left == mark_start(size.width),
                top == mark_start(size.height),
                pixels@.len() == y * row_bytes(size) + 4 * x,
                forall|xx: int, yy: int, c: int|
                    in_frame(size, xx, yy) && (yy < y || yy == y && xx < x) && 0 <= c < 4
                        ==> #[trigger] pixels@[copy_index(size, xx, yy, c)] == placeholder_byte(
                        size,
                        xx,
                        yy,
                        c,
                    ),
            decreases size.width - x,
        {
            let ghost before = pixels@;
            let colour = if on_mark(left, top, x, y) { MARK_COLOUR } else { BACKGROUND };
            pixels.extend_from_slice(&colour);
            proof {
                assert forall|xx: int, yy: int, c: int|
                    in_frame(size, xx, yy) && (yy < y || yy == y && xx < x + 1) && 0 <= c
                        < 4 implies #[trigger] pixels@[copy_index(size, xx, yy, c)]
                    == placeholder_byte(size, xx, yy, c) by {
                    let i = copy_index(size, xx, yy, c);
                    if yy < y {
                        lemma_row_before(size, xx, yy, c, y as int);
                    }
                    if yy < y || xx < x {
                        assert(0 <= i < before.len()) by {
                            vstd::arithmetic::mul::lemma_mul_nonnegative(yy, row_bytes(size));
                        }
                        assert(pixels@[i] == before[i]);
                    } else {
                        assert(i == before.len() + c);
                        assert(pixels@[i] == colour@[c]);
                    }
                }
            }
            x += 1;
        }
        proof {
            vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(
                row_bytes(size),
                y as int,
                1,
            );
        }
        y += 1;
    }
    proof {
        vstd::arithmetic::mul::lemma_mul_is_commutative(size.height as int, row_bytes(size));
    }
    pixels
}

/// A byte of an earlier row lies before the first one of row `row`.
proof fn lemma_row_before(size: FrameSize, x: int, y: int, c: int, row: int)
    requires
        in_frame(size, x, y),
        0 <= c < 4,
        y < row,
    ensures
        copy_index(size, x, y, c) < row * row_bytes(size),
{
    vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(row_bytes(size), y, 1);
    vstd::arithmetic::mul::lemma_mul_inequality(y + 1, row, row_bytes(size));
}

} // verus!

/// [`mark_start`], as code.
#[verus_spec(r => ensures r == mark_start(side), r <= side)]
fn start(side: u32) -> u32 {
    if side >= MARK_SIDE {
        (side - MARK_SIDE) / 2
    } else {
        0
    }
}

/// [`marked`], as code, for a mark that starts at `(left, top)`.
#[verus_spec(r =>
    ensures
        r == ({
            let (dx, dy) = (x - left, y - top);
            0 <= dx < MARK_SIDE && 0 <= dy < MARK_SIDE && (MARK[dy] >> (63 - dx) as u64) & 1 == 1
        }),
)]
fn on_mark(left: u32, top: u32, x: u32, y: u32) -> bool {
    if x < left || y < top || x - left >= MARK_SIDE || y - top >= MARK_SIDE {
        return false;
    }
    let row = MARK[(y - top) as usize];
    (row >> (63 - (x - left)) as u64) & 1 == 1
}

/// The placeholder of this size. `None` if its bytes cannot be counted in a
/// `usize`, which no frame that was ever shown exceeds.
#[verus_spec(r =>
    ensures
        r is Some <==> copy_len(size) <= usize::MAX && row_bytes(size) <= usize::MAX,
        r matches Some(f) ==> {
            &&& f.wf()
            &&& f.size_spec() == size
            &&& forall|x: int, y: int, c: int|
                in_frame(size, x, y) && 0 <= c < 4 ==> #[trigger] f.byte(x, y, c)
                    == placeholder_byte(size, x, y, c)
        },
)]
pub fn placeholder(size: FrameSize) -> Option<FrameCopy> {
    proof! {
        vstd::arithmetic::mul::lemma_mul_upper_bound(
            size.height as int, u32::MAX as int, row_bytes(size), 4 * u32::MAX as int);
    }
    let row = FRAME_BYTES_PER_PIXEL as u128 * size.width as u128;
    if row > usize::MAX as u128 || size.height as u128 * row > usize::MAX as u128 {
        return None;
    }
    let pixels = draw(size);
    proof! {
        if size.height > 0 {
            vstd::arithmetic::mul::lemma_mul_is_distributive_sub_other_way(
                row_bytes(size), size.height as int, 1);
            vstd::arithmetic::mul::lemma_mul_is_commutative(
                (size.height - 1) as int, row_bytes(size));
        }
    }
    let frame = FrameRef::new(pixels.as_slice(), size, row as usize)?;
    let copy = FrameCopy::new(&frame, size);
    proof! {
        assert forall|x: int, y: int, c: int| in_frame(size, x, y) && 0 <= c < 4 implies
            #[trigger] source_byte(frame, x, y, c) == placeholder_byte(size, x, y, c) by {
            assert(pixels@[copy_index(size, x, y, c)] == placeholder_byte(size, x, y, c));
        }
    }
    copy
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mark in the middle, as large as it is written down, and nothing
    /// else.
    #[test]
    fn the_mark_is_in_the_middle() {
        let size = FrameSize::new(101, 80);
        let copy = placeholder(size).unwrap();
        let frame = copy.as_frame_ref();
        assert_eq!(frame.size(), size);
        let marked = frame
            .pixels()
            .chunks(4)
            .enumerate()
            .filter(|(_, p)| **p == MARK_COLOUR)
            .map(|(i, _)| (i as u32 % 101, i as u32 / 101))
            .collect::<Vec<_>>();
        let bits: u32 = MARK.iter().map(|row| row.count_ones()).sum();
        assert_eq!(marked.len() as u32, bits);
        // Row 8 of the mark is its first one; it starts in column 4.
        assert_eq!(marked[0], (18 + 4, 8 + 8));
    }

    #[test]
    fn small_and_empty_frames() {
        for (w, h) in [(0, 0), (0, 5), (5, 0), (1, 1), (63, 9), (64, 64)] {
            let copy = placeholder(FrameSize::new(w, h)).unwrap();
            assert_eq!(copy.as_frame_ref().pixels().len(), (w * h * 4) as usize);
        }
        assert!(placeholder(FrameSize::new(u32::MAX, u32::MAX)).is_none());
    }
}
