//! Pixels as a client reads them: PIXEL, CPIXEL of ZRLE and TPIXEL of Tight
//! (P5 specifications §3.1). Definitions only.
//!
//! F-5 states only the length of what [`crate::pixel::convert`] writes. E-1 and
//! E-2 need the values, so they are defined here, from RFC 6143 §7.4 and §7.7.6
//! and the community specification.

#[cfg(verus_only)]
use crate::pixel::PixelFormat;
#[cfg(verus_only)]
use crate::rect::*;
use vstd::prelude::*;

verus! {

/// A picture as the specifications speak of it: byte `c` of pixel `(x, y)`,
/// with 0 blue, 1 green and 2 red. Values outside the frame are not used.
pub type Image = spec_fn(int, int, int) -> u8;

/// A source value of 0 to 255 as a channel of the client.
pub open spec fn channel_value(v: u8, max: u16) -> u32 {
    ((v * max + 127) / 255) as u32
}

/// The pixel value of a colour in the format `f`.
pub open spec fn pixel_value(b: u8, g: u8, r: u8, f: PixelFormat) -> u32 {
    (channel_value(r, f.red_max) << (f.red_shift as u32))
        | (channel_value(g, f.green_max) << (f.green_shift as u32))
        | (channel_value(b, f.blue_max) << (f.blue_shift as u32))
}

/// The byte of `v` that counts `256^k`.
pub open spec fn value_byte(v: u32, k: nat) -> u8 {
    ((v as int / vstd::arithmetic::power2::pow2(8 * k) as int) % 256) as u8
}

/// The `n` bytes of `v` from the one that counts `256^low`, in the byte order of
/// the format.
pub open spec fn value_bytes(v: u32, low: nat, n: nat, big_endian: bool) -> Seq<u8> {
    Seq::new(
        n,
        |i: int| value_byte(v, if big_endian { (low + n - 1 - i) as nat } else { (low + i) as nat }),
    )
}

/// PIXEL: RFC 6143 §7.4.
pub open spec fn pixel_wire(b: u8, g: u8, r: u8, f: PixelFormat) -> Seq<u8> {
    value_bytes(pixel_value(b, g, r, f), 0, (f.bits_per_pixel / 8) as nat, f.big_endian)
}

/// The largest value of each channel, at its place.
pub open spec fn channel_bits(max: u16, shift: u8) -> int {
    max * vstd::arithmetic::power2::pow2(shift as nat)
}

/// All channels lie in the least significant 3 bytes.
pub open spec fn fits_low(f: PixelFormat) -> bool {
    &&& channel_bits(f.red_max, f.red_shift) < 0x100_0000
    &&& channel_bits(f.green_max, f.green_shift) < 0x100_0000
    &&& channel_bits(f.blue_max, f.blue_shift) < 0x100_0000
}

/// All channels lie in the most significant 3 bytes.
pub open spec fn fits_high(f: PixelFormat) -> bool {
    &&& f.red_max == 0 || f.red_shift >= 8
    &&& f.green_max == 0 || f.green_shift >= 8
    &&& f.blue_max == 0 || f.blue_shift >= 8
}

/// CPIXEL: 3 bytes if the pixel has 32 bits, a depth of at most 24, and its
/// channels lie in the least or in the most significant 3 bytes. If both are
/// true, the least significant ones are taken.
pub open spec fn cpixel_short(f: PixelFormat) -> bool {
    &&& f.true_colour
    &&& f.bits_per_pixel == 32
    &&& f.depth <= 24
    &&& fits_low(f) || fits_high(f)
}

pub open spec fn cpixel_len(f: PixelFormat) -> nat {
    if cpixel_short(f) {
        3
    } else {
        (f.bits_per_pixel / 8) as nat
    }
}

pub open spec fn cpixel_wire(b: u8, g: u8, r: u8, f: PixelFormat) -> Seq<u8> {
    if cpixel_short(f) {
        value_bytes(
            pixel_value(b, g, r, f),
            if fits_low(f) { 0 } else { 1 },
            3,
            f.big_endian,
        )
    } else {
        pixel_wire(b, g, r, f)
    }
}

/// TPIXEL: 3 bytes, red, green and blue, if the pixel has 32 bits, a depth of 24
/// and 8 bits for each channel. Otherwise it is a PIXEL.
pub open spec fn tpixel_short(f: PixelFormat) -> bool {
    &&& f.true_colour
    &&& f.bits_per_pixel == 32
    &&& f.depth == 24
    &&& f.red_max == 255
    &&& f.green_max == 255
    &&& f.blue_max == 255
}

pub open spec fn tpixel_len(f: PixelFormat) -> nat {
    if tpixel_short(f) {
        3
    } else {
        (f.bits_per_pixel / 8) as nat
    }
}

pub open spec fn tpixel_wire(b: u8, g: u8, r: u8, f: PixelFormat) -> Seq<u8> {
    if tpixel_short(f) {
        seq![r, g, b]
    } else {
        pixel_wire(b, g, r, f)
    }
}

// ---- What is read ---------------------------------------------------------------

/// Pixel `(x, y)` of a rectangle that was read, as the bytes of its CPIXEL or
/// TPIXEL. Counted from the corner of the rectangle.
pub type Read = spec_fn(int, int) -> Seq<u8>;

/// Entry `i` of a list of pixels of `len` bytes each that begins at `from`.
pub open spec fn listed(b: Seq<u8>, from: int, len: nat, i: int) -> Seq<u8> {
    b.subrange(from + i * len, from + (i + 1) * len)
}

/// Value `x` of a row of values of `bits` bits that begins at byte `from`: the
/// first one is in the highest bits. `bits` is 1, 2, 4 or 8.
pub open spec fn packed_value(b: Seq<u8>, from: int, bits: int, x: int) -> int {
    let byte = b[from + x * bits / 8] as int;
    let below = 8 - bits - (x * bits) % 8;
    (byte / vstd::arithmetic::power2::pow2(below as nat) as int)
        % vstd::arithmetic::power2::pow2(bits as nat) as int
}

/// The bytes of a row of `w` such values.
pub open spec fn packed_row(w: int, bits: int) -> int {
    (w * bits + 7) / 8
}

/// The CPIXELs of the frame in the rectangle `r`.
pub open spec fn cpixels_of(frame: Image, r: Rect, f: PixelFormat) -> Read {
    |x: int, y: int|
        cpixel_wire(
            frame(r.x + x, r.y + y, 0),
            frame(r.x + x, r.y + y, 1),
            frame(r.x + x, r.y + y, 2),
            f,
        )
}

/// The TPIXELs of the frame in the rectangle `r`.
pub open spec fn tpixels_of(frame: Image, r: Rect, f: PixelFormat) -> Read {
    |x: int, y: int|
        tpixel_wire(
            frame(r.x + x, r.y + y, 0),
            frame(r.x + x, r.y + y, 1),
            frame(r.x + x, r.y + y, 2),
            f,
        )
}

/// The same pixels everywhere in a rectangle of `w` × `h`.
pub open spec fn same_read(a: Read, b: Read, w: int, h: int) -> bool {
    forall|x: int, y: int| 0 <= x < w && 0 <= y < h ==> #[trigger] a(x, y) == b(x, y)
}

/// A frame as an [`Image`].
pub open spec fn image_of(frame: crate::frame::FrameRef) -> Image {
    |x: int, y: int, c: int| crate::copy::source_byte(frame, x, y, c)
}

} // verus!
