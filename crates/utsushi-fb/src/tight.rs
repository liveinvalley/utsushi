//! Tight before zlib (community specification, "Tight Encoding").
//!
//! E-2 (P5 instruction §4.2) is stated by the `ensures` of [`encode`]: what it
//! gives, read by [`reads`], is the pixels of the frame. The lengths of the packed
//! data are written by [`write_length`]; [`length_read`] reads them.

use crate::frame::FrameRef;
use crate::pieces::{CELL, MAX_PIECE_WIDTH};
use crate::pixel::ValidPixelFormat;
use crate::rect::*;
#[cfg(verus_only)]
use crate::wire::*;
use vstd::prelude::*;

/// Data of fewer bytes goes without zlib and without a length.
#[verus_verify]
pub const MIN_PACKED: usize = 12;

/// The largest length that the field holds: 22 bits.
#[verus_verify]
pub const MAX_LENGTH: usize = 4_194_303;

/// The most bytes of the data of a piece before zlib.
#[verus_verify]
pub const MAX_TIGHT: usize = 2048 * 64 * 4;

/// The control byte of a rectangle of one colour.
#[verus_verify]
pub const FILL: u8 = 0x80;
/// The control byte of a rectangle as JPEG.
#[verus_verify]
pub const JPEG: u8 = 0x90;
/// Basic compression with stream 0 and no filter: the pixels as they are.
#[verus_verify]
pub const COPY: u8 = 0x00;
/// Basic compression with stream 0; the next byte names the filter.
#[verus_verify]
pub const FILTERED: u8 = 0x40;
/// The filter with a palette.
#[verus_verify]
pub const PALETTE: u8 = 1;

/// A rectangle of Tight before zlib: `head` goes as it is; `data` goes through the
/// zlib stream, if it has [`MIN_PACKED`] bytes or more.
#[verus_verify]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub head: Vec<u8>,
    pub data: Vec<u8>,
}

verus! {

/// What utsushi writes of Tight, as the specification reads it. `len` is the
/// length of a TPIXEL. The bits of the control byte that reset a stream are never
/// set, stream 0 is the only one in use, and the gradient filter is left out.
pub open spec fn reads(head: Seq<u8>, data: Seq<u8>, w: int, h: int, len: nat, p: Read) -> bool {
    if head.len() == 0 {
        false
    } else if head[0] == FILL {
        &&& head.len() == 1 + len
        &&& data.len() == 0
        &&& same_read(|x: int, y: int| listed(head, 1, len, 0), p, w, h)
    } else if head[0] == COPY {
        &&& head.len() == 1
        &&& data.len() == w * h * len
        &&& same_read(|x: int, y: int| listed(data, 0, len, y * w + x), p, w, h)
    } else if head[0] == FILTERED {
        let n = head[2] + 1;
        // Two colours take one bit, every row from a new byte; more take a byte.
        let bits = if n == 2 { 1int } else { 8 };
        let row = packed_row(w, bits);
        let index = |x: int, y: int| packed_value(data, y * row, bits, x);
        &&& head.len() == 3 + n * len
        &&& head[1] == PALETTE
        &&& n >= 2
        &&& data.len() == row * h
        &&& forall|x: int, y: int| 0 <= x < w && 0 <= y < h ==> #[trigger] index(x, y) < n
        &&& same_read(|x: int, y: int| listed(head, 3, len, index(x, y)), p, w, h)
    } else {
        false
    }
}

/// The rectangle `r` of the frame as Tight without JPEG: a fill if it has one
/// colour, a palette if it has at most 256 colours and that is shorter, or its
/// pixels.
///
/// E-2: read as the specification says, it gives exactly the pixels of the
/// frame, in the client's format. The width is at most 2048.
pub fn encode(frame: &FrameRef<'_>, r: Rect, format: &ValidPixelFormat) -> (parts: Parts)
    requires
        !empty(r),
        inside_frame(r, frame.size_spec()),
        r.w <= MAX_PIECE_WIDTH,
        r.h <= CELL,
    ensures
        parts.head@.len() <= 3 + 256 * 4,
        parts.data@.len() <= MAX_TIGHT,
        reads(
            parts.head@,
            parts.data@,
            r.w as int,
            r.h as int,
            tpixel_len(format.format_spec()),
            tpixels_of(image_of(*frame), r, format.format_spec()),
        ),
{
    unimplemented!()
}

/// A length at the beginning of `b`, and the bytes it takes: 7 bits, 7 bits and 8
/// bits, the lowest first; the highest bit of the first two says that another byte
/// follows.
pub open spec fn length_read(b: Seq<u8>) -> Option<(int, int)> {
    if b.len() >= 1 && b[0] < 128 {
        Some((b[0] as int, 1))
    } else if b.len() >= 2 && b[1] < 128 {
        Some((b[0] - 128 + b[1] * 128, 2))
    } else if b.len() >= 3 {
        Some((b[0] - 128 + (b[1] - 128) * 128 + b[2] * 16384, 3))
    } else {
        None
    }
}

/// Appends a length (E-2: each one is within its field).
pub fn write_length(n: usize, out: &mut Vec<u8>)
    requires
        n <= MAX_LENGTH,
    ensures
        old(out)@.is_prefix_of(final(out)@),
        final(out)@.len() <= old(out)@.len() + 3,
        length_read(final(out)@.skip(old(out)@.len() as int)) == Some(
            (n as int, final(out)@.len() - old(out)@.len()),
        ),
{
    let low = (n % 128) as u8;
    if n < 128 {
        out.push(low);
    } else if n < 16384 {
        out.push(128 + low);
        out.push((n / 128) as u8);
    } else {
        out.push(128 + low);
        out.push((128 + n / 128 % 128) as u8);
        out.push((n / 16384) as u8);
    }
    proof {
        let b = out@.skip(old(out)@.len() as int);
        assert(b.len() == out@.len() - old(out)@.len());
        assert(n == n % 128 + n / 128 % 128 * 128 + n / 16384 * 16384);
    }
}

/// Third-party JPEG (stage 5). That what it gives is a picture of this size is
/// shown by tests that unpack it with another implementation. Its length is not
/// left to it: it writes into a buffer of ours, which refuses what is beyond
/// `limit`.
pub trait Jpeg {
    /// Appends the picture, `w` × `h` pixels of red, green and blue, at the quality
    /// level of a client, 0 to 9. False: it failed, or the result is longer than
    /// `limit`. The rectangle then goes without JPEG.
    fn encode(&mut self, rgb: &[u8], w: u16, h: u16, quality: u8, limit: usize, out: &mut Vec<u8>)
        -> (r: bool)
        requires
            w > 0,
            h > 0,
            rgb@.len() == 3 * w * h,
            quality <= 9,
        ensures
            old(out)@.is_prefix_of(final(out)@),
            r ==> final(out)@.len() <= old(out)@.len() + limit,
    ;
}

} // verus!
