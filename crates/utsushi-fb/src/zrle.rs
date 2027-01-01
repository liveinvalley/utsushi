//! ZRLE before zlib (RFC 6143 §7.7.6).
//!
//! E-1 (P5 instruction §4.2) is stated by the `ensures` of [`encode`]: what it
//! appends, read by [`reads`], gives the pixels of the frame. [`reads`] is the
//! decoder that the RFC describes. It knows every kind of tile, also the two with
//! runs, which [`encode`] does not write at first (P5 specifications §3.2).

use crate::frame::FrameRef;
use crate::pieces::{CELL, MAX_PIECE_WIDTH};
use crate::pixel::ValidPixelFormat;
use crate::rect::*;
#[cfg(verus_only)]
use crate::wire::*;
use vstd::prelude::*;

/// The side of a tile.
#[verus_verify]
pub const TILE: u32 = CELL;

/// The most bytes of a piece before zlib: 32 tiles, raw, with 4 bytes for a pixel
/// and one for the kind.
#[verus_verify]
pub const MAX_ZRLE: usize = 32 * (64 * 64 * 4 + 1);

verus! {

/// Tiles go from left to right, then from top to bottom.
pub open spec fn tile_at(w: int, h: int, k: int) -> Rect {
    let columns = (w + TILE - 1) / TILE as int;
    let (x, y) = (k % columns * TILE, k / columns * TILE);
    Rect {
        x: x as u32,
        y: y as u32,
        w: (if w - x < TILE { w - x } else { TILE as int }) as u32,
        h: (if h - y < TILE { h - y } else { TILE as int }) as u32,
    }
}

pub open spec fn tile_count(w: int, h: int) -> int {
    ((w + TILE - 1) / TILE as int) * ((h + TILE - 1) / TILE as int)
}

/// The bits of an index of a packed palette of `n` colours.
pub open spec fn index_bits(n: int) -> int {
    if n == 2 {
        1
    } else if n <= 4 {
        2
    } else {
        4
    }
}

/// The length of a run that is written from byte `at` on, and the bytes it takes:
/// bytes of 255 and one that is less, all added up, plus 1.
pub open spec fn run_at(b: Seq<u8>, at: int) -> Option<(int, int)>
    decreases b.len() - at,
{
    if at < 0 || at >= b.len() {
        None
    } else if b[at] != 255 {
        Some((b[at] + 1, 1))
    } else {
        match run_at(b, at + 1) {
            Some((length, bytes)) => Some((length + 255, bytes + 1)),
            None => None,
        }
    }
}

/// The pixels of runs, `left` of them, from byte `at` on, and the bytes that they
/// take. With a palette of `n` colours at byte 1 an entry is an index, with its
/// highest bit if a length follows; without one (`n` is 0) it is a CPIXEL with
/// a length.
pub open spec fn runs_at(b: Seq<u8>, at: int, n: int, len: nat, left: int) -> Option<
    (Seq<Seq<u8>>, int),
>
    decreases left,
{
    if left == 0 {
        Some((Seq::empty(), 0))
    } else if at < 0 || left < 0 {
        None
    } else {
        let head = if n == 0 { len as int } else { 1 };
        if at + head > b.len() || n > 0 && b[at] % 128 >= n {
            None
        } else {
            let pixel = if n == 0 {
                b.subrange(at, at + len)
            } else {
                listed(b, 1, len, b[at] as int % 128)
            };
            let run = if n > 0 && b[at] < 128 { Some((1int, 0int)) } else { run_at(b, at + head) };
            match run {
                Some((length, bytes)) => if 0 < length <= left {
                    match runs_at(b, at + head + bytes, n, len, left - length) {
                        Some((rest, more)) => Some(
                            (Seq::new(length as nat, |i: int| pixel) + rest, head + bytes + more),
                        ),
                        None => None,
                    }
                } else {
                    None
                },
                None => None,
            }
        }
    }
}

/// Reads one tile of `w` × `h` at the beginning of `b`: its pixels, row by row,
/// and how many bytes it takes. `len` is the length of a CPIXEL. `None`: this is
/// not a tile.
pub open spec fn tile_read(b: Seq<u8>, w: int, h: int, len: nat) -> Option<(Seq<Seq<u8>>, int)> {
    if b.len() == 0 {
        None
    } else {
        let (kind, area) = (b[0] as int, (w * h) as nat);
        if kind == 0 {
            // Raw.
            let end = 1 + area * len;
            if b.len() < end {
                None
            } else {
                Some((Seq::new(area, |i: int| listed(b, 1, len, i)), end as int))
            }
        } else if kind == 1 {
            // Solid.
            if b.len() < 1 + len {
                None
            } else {
                Some((Seq::new(area, |i: int| listed(b, 1, len, 0)), (1 + len) as int))
            }
        } else if 2 <= kind <= 16 {
            // A packed palette. Every row begins with a new byte.
            let (bits, from) = (index_bits(kind), 1 + kind * len);
            let row = packed_row(w, bits);
            let index = |i: int| packed_value(b, from + i / w * row, bits, i % w);
            if b.len() < from + row * h || exists|i: int| 0 <= i < area && #[trigger] index(i) >= kind {
                None
            } else {
                Some((Seq::new(area, |i: int| listed(b, 1, len, index(i))), from + row * h))
            }
        } else if kind == 128 {
            // Runs.
            match runs_at(b, 1, 0, len, area as int) {
                Some((pixels, bytes)) => Some((pixels, 1 + bytes)),
                None => None,
            }
        } else if kind >= 130 {
            // A palette with runs.
            let n = kind - 128;
            if b.len() < 1 + n * len {
                None
            } else {
                match runs_at(b, 1 + n * len, n, len, area as int) {
                    Some((pixels, bytes)) => Some((pixels, 1 + n * len + bytes)),
                    None => None,
                }
            }
        } else {
            None
        }
    }
}

/// Reading `b` tile by tile, from tile `k` on, gives the pixels `p` of a
/// rectangle of `w` × `h`, and nothing is left over.
pub open spec fn reads_from(b: Seq<u8>, w: int, h: int, len: nat, k: int, p: Read) -> bool
    decreases tile_count(w, h) - k,
{
    if k >= tile_count(w, h) {
        b.len() == 0
    } else {
        let t = tile_at(w, h, k);
        match tile_read(b, t.w as int, t.h as int, len) {
            Some((pixels, bytes)) => {
                &&& forall|x: int, y: int|
                    0 <= x < t.w && 0 <= y < t.h ==> pixels[y * t.w + x] == #[trigger] p(
                        t.x + x,
                        t.y + y,
                    )
                &&& 0 <= bytes <= b.len()
                &&& reads_from(b.skip(bytes), w, h, len, k + 1, p)
            },
            None => false,
        }
    }
}

/// `b` is a ZRLE rectangle of `w` × `h` with the pixels `p`.
pub open spec fn reads(b: Seq<u8>, w: int, h: int, len: nat, p: Read) -> bool {
    reads_from(b, w, h, len, 0, p)
}

/// Appends the rectangle `r` of the frame as ZRLE before zlib. Each tile is solid,
/// has a packed palette if that is shorter, or is raw.
///
/// E-1: read as the RFC says, it gives exactly the pixels of the frame, in the
/// client's format.
pub fn encode(frame: &FrameRef<'_>, r: Rect, format: &ValidPixelFormat, out: &mut Vec<u8>)
    requires
        !empty(r),
        inside_frame(r, frame.size_spec()),
        r.w <= MAX_PIECE_WIDTH,
        r.h <= CELL,
    ensures
        old(out)@.is_prefix_of(final(out)@),
        final(out)@.len() <= old(out)@.len() + MAX_ZRLE,
        reads(
            final(out)@.skip(old(out)@.len() as int),
            r.w as int,
            r.h as int,
            cpixel_len(format.format_spec()),
            cpixels_of(image_of(*frame), r, format.format_spec()),
        ),
{
    unimplemented!()
}

} // verus!
