//! Conversion from BGRA32 to RFB true-colour pixel formats.
//!
//! F-5 (P1 instruction §4.1) is stated by the `ensures` of
//! [`PixelFormat::validate`], [`crate::frame::FrameRef::new`] and [`convert`]
//! for any format and any frame. Verus proves that no access is out of bounds.
//! The pixel values are checked by the property tests.

use crate::frame::{FRAME_BYTES_PER_PIXEL, FrameRef};
use crate::rect::*;
use vstd::prelude::*;

/// An RFB pixel format as the client sent it (RFC 6143 §7.4), not yet checked.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelFormat {
    pub bits_per_pixel: u8,
    pub depth: u8,
    pub big_endian: bool,
    pub true_colour: bool,
    pub red_max: u16,
    pub green_max: u16,
    pub blue_max: u16,
    pub red_shift: u8,
    pub green_shift: u8,
    pub blue_shift: u8,
}

verus! {

// ---- Predicates (fixed by approval) ------------------------------------------

/// The shift is less than bits per pixel and `max << shift` is below
/// `2^bits_per_pixel`.
pub open spec fn channel_fits(max: u16, shift: u8, bits_per_pixel: u8) -> bool {
    shift < bits_per_pixel && max * vstd::arithmetic::power2::pow2(shift as nat)
        < vstd::arithmetic::power2::pow2(bits_per_pixel as nat)
}

/// The acceptance rule of [`PixelFormat::validate`] (P1 instruction, 2.1).
pub open spec fn format_is_valid(f: PixelFormat) -> bool {
    &&& f.true_colour
    &&& f.bits_per_pixel == 8 || f.bits_per_pixel == 16 || f.bits_per_pixel == 32
    &&& 1 <= f.depth <= f.bits_per_pixel
    &&& channel_fits(f.red_max, f.red_shift, f.bits_per_pixel)
    &&& channel_fits(f.green_max, f.green_shift, f.bits_per_pixel)
    &&& channel_fits(f.blue_max, f.blue_shift, f.bits_per_pixel)
}

/// Width (`horizontal`) or height of `r` clipped to a frame of the given size.
pub open spec fn clipped_len(r: Rect, size: FrameSize, horizontal: bool) -> int {
    let (start, end, limit) = if horizontal {
        (r.x as int, right(r), size.width as int)
    } else {
        (r.y as int, bottom(r), size.height as int)
    };
    let end = if end <= limit { end } else { limit };
    if end > start { end - start } else { 0 }
}

} // verus!

// ---- Formats and conversion (F-5) ---------------------------------------------

/// A pixel format accepted by [`PixelFormat::validate`].
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValidPixelFormat(PixelFormat);

#[verus_verify]
impl PixelFormat {
    /// Accepts the format only if true-colour is set, bits per pixel is 8, 16
    /// or 32, depth is 1 to bits per pixel, and for every channel the shift is
    /// less than bits per pixel and `max << shift` is below `2^bits_per_pixel`.
    #[verus_spec(r =>
        ensures
            r.is_some() == format_is_valid(*self),
            r matches Some(v) ==> v.format_spec() == *self,
    )]
    pub fn validate(&self) -> Option<ValidPixelFormat> {
        let bpp = self.bits_per_pixel;
        if !self.true_colour
            || !(bpp == 8 || bpp == 16 || bpp == 32)
            || self.depth < 1
            || self.depth > bpp
        {
            return None;
        }
        if channel_fits_exec(self.red_max, self.red_shift, bpp)
            && channel_fits_exec(self.green_max, self.green_shift, bpp)
            && channel_fits_exec(self.blue_max, self.blue_shift, bpp)
        {
            Some(ValidPixelFormat(*self))
        } else {
            None
        }
    }
}

verus! {

impl ValidPixelFormat {
    /// The format; given its meaning by [`ValidPixelFormat::format`].
    pub closed spec fn format_spec(&self) -> PixelFormat {
        self.0
    }

    /// Internal invariant: proof facts only, established by
    /// [`PixelFormat::validate`].
    #[verifier::type_invariant]
    closed spec fn inv(&self) -> bool {
        format_is_valid(self.0)
    }
}

} // verus!

#[verus_verify]
impl ValidPixelFormat {
    /// The acceptance rule holds for every valid format (the type invariant).
    /// Does nothing at run time; makes the invariant available to callers' proofs.
    #[inline(always)]
    #[verus_spec(
        ensures
            format_is_valid(self.format_spec()),
    )]
    pub(crate) fn prove_valid(&self) {
        proof! {
            use_type_invariant(self);
        }
    }

    #[verus_spec(r =>
        ensures
            *r == self.format_spec(),
    )]
    pub fn format(&self) -> &PixelFormat {
        &self.0
    }

    /// 1, 2 or 4.
    #[verus_spec(r =>
        ensures
            r == self.format_spec().bits_per_pixel / 8,
    )]
    pub fn bytes_per_pixel(&self) -> usize {
        (self.0.bits_per_pixel / 8) as usize
    }
}

verus! {

/// The pixels of a frame are already in this format, but for the byte that no
/// channel uses. It is the one that the server offers, and most clients keep it.
fn is_that_of_frames(f: &PixelFormat) -> (r: bool)
    ensures
        r ==> f.bits_per_pixel == 32,
{
    f.bits_per_pixel == 32 && !f.big_endian && f.red_max == 255 && f.green_max == 255 && f.blue_max
        == 255 && f.red_shift == 16 && f.green_shift == 8 && f.blue_shift == 0
}

/// Appends `n` pixels of a frame, from byte `from` on, and sets the byte that no
/// channel uses to 0, as [`encode_pixel`] does.
fn copy_pixels(pixels: &[u8], from: usize, n: usize, out: &mut Vec<u8>)
    requires
        from + 4 * n <= pixels@.len(),
    ensures
        old(out)@.is_prefix_of(final(out)@),
        final(out)@.len() == old(out)@.len() + 4 * n,
{
    let (had, _) = (out.len(), pixels.len());
    out.extend_from_slice(&pixels[from..from + 4 * n]);
    let _ = out.len();
    let ghost len = out@.len();
    let mut k: usize = 0;
    while k < n
        invariant
            k <= n,
            had == old(out)@.len(),
            old(out)@.is_prefix_of(out@),
            out@.len() == len,
            len <= usize::MAX,
            len == had + 4 * n,
        decreases n - k,
    {
        out[had + 4 * k + 3] = 0;
        k += 1;
    }
}

/// Appends the pixels of `rect` clipped to the frame, row by row, in `format`.
/// Each channel value is `(v * max + 127) / 255` for the 8-bit source value
/// `v`; the pixel value `r << red_shift | g << green_shift | b << blue_shift`
/// is written in `bytes_per_pixel` bytes in the format's byte order. Appends
/// nothing if the clipped rectangle is empty.
///
/// F-5: for every valid format, any frame and any rectangle, the output grows
/// by clipped width × clipped height × bytes per pixel.
pub fn convert(frame: &FrameRef<'_>, rect: Rect, format: &ValidPixelFormat, out: &mut Vec<u8>)
    ensures
        final(out)@.len() == old(out)@.len() + clipped_len(rect, frame.size_spec(), true)
            * clipped_len(rect, frame.size_spec(), false) * (format.format_spec().bits_per_pixel
            / 8),
{
    append_pixels(frame, rect, format, out);
}

/// What [`convert`] does. It also says that what was in `out` stays there.
pub fn append_pixels(
    frame: &FrameRef<'_>,
    rect: Rect,
    format: &ValidPixelFormat,
    out: &mut Vec<u8>,
)
    ensures
        old(out)@.is_prefix_of(final(out)@),
        final(out)@.len() == old(out)@.len() + clipped_len(rect, frame.size_spec(), true)
            * clipped_len(rect, frame.size_spec(), false) * (format.format_spec().bits_per_pixel
            / 8),
{
    let size = frame.size();
    let pixels = frame.pixels();
    let stride = frame.stride();
    let ghost bytes = format.format_spec().bits_per_pixel / 8;
    frame.prove_valid();
    format.prove_valid();
    // The rectangle clipped to the frame: columns x0..x1, rows y0..y1.
    let x0 = rect.x as u64;
    let y0 = rect.y as u64;
    let x1 = if rect.right() <= size.width as u64 { rect.right() } else { size.width as u64 };
    let y1 = if rect.bottom() <= size.height as u64 { rect.bottom() } else { size.height as u64 };
    if x1 <= x0 || y1 <= y0 {
        proof {
            assert(clipped_len(rect, frame.size_spec(), true) == 0 || clipped_len(rect, frame.size_spec(), false) == 0);
            vstd::arithmetic::mul::lemma_mul_basics(clipped_len(rect, frame.size_spec(), true));
            vstd::arithmetic::mul::lemma_mul_basics(clipped_len(rect, frame.size_spec(), false));
            vstd::arithmetic::mul::lemma_mul_basics(bytes as int);
        }
        return ;
    }
    let ghost len = pixels@.len();
    let ghost start = old(out)@.len();
    let ghost cw = (x1 - x0) as int;
    let ghost row_bytes = cw * bytes;
    let as_it_is = is_that_of_frames(format.format());
    let mut y = y0;
    proof {
        // 0 * row_bytes and 0 * bytes, for the loops.
        vstd::arithmetic::mul::lemma_mul_basics(row_bytes);
        assert((y - y0) * row_bytes == 0);
        assert(out@.len() == start + (y - y0) * row_bytes);
    }
    while y < y1
        invariant
            y0 <= y <= y1,
            y1 <= size.height,
            len == pixels@.len(),
            len <= usize::MAX,
            x0 < x1 <= size.width,
            size == frame.size_spec(),
            pixels@ == frame.pixels_spec(),
            stride == frame.stride_spec(),
            crate::frame::frame_is_valid(pixels@.len() as int, size, stride as int),
            format_is_valid(format.format_spec()),
            bytes == format.format_spec().bits_per_pixel / 8,
            as_it_is ==> bytes == 4,
            cw == x1 - x0,
            row_bytes == cw * bytes,
            old(out)@.is_prefix_of(out@),
            out@.len() == start + (y - y0) * row_bytes,
        decreases y1 - y,
    {
        proof {
            vstd::arithmetic::mul::lemma_mul_inequality(y as int, (size.height - 1) as int, stride as int);
            vstd::arithmetic::mul::lemma_mul_is_commutative(y as int, stride as int);
            vstd::arithmetic::mul::lemma_mul_is_commutative((size.height - 1) as int, stride as int);
            assert(len >= stride * (size.height - 1) + 4 * size.width);
        }
        let row = y as usize * stride;
        let mut x = x0;
        proof {
            vstd::arithmetic::mul::lemma_mul_basics(bytes as int);
            assert((x - x0) * bytes == 0);
            assert(out@.len() == start + (y - y0) * row_bytes + (x - x0) * bytes);
        }
        if as_it_is {
            copy_pixels(pixels, row + FRAME_BYTES_PER_PIXEL * x0 as usize, (x1 - x0) as usize, out);
            x = x1;
            proof {
                vstd::arithmetic::mul::lemma_mul_is_commutative((x1 - x0) as int, bytes as int);
            }
        }
        while x < x1
            invariant
                y0 <= y < y1,
                y1 <= size.height,
                len == pixels@.len(),
                len <= usize::MAX,
                0 < size.width,
                stride >= 4 * size.width,
                len >= stride * (size.height - 1) + 4 * size.width,
                x0 <= x <= x1,
                x1 <= size.width,
                pixels@ == frame.pixels_spec(),
                crate::frame::frame_is_valid(pixels@.len() as int, size, stride as int),
                row == y * stride,
                row <= (size.height - 1) * stride,
                format_is_valid(format.format_spec()),
                bytes == format.format_spec().bits_per_pixel / 8,
                old(out)@.is_prefix_of(out@),
                out@.len() == start + (y - y0) * row_bytes + (x - x0) * bytes,
            decreases x1 - x,
        {
            let i = row + FRAME_BYTES_PER_PIXEL * x as usize;
            encode_pixel(pixels[i], pixels[i + 1], pixels[i + 2], format, out);
            proof {
                vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(bytes as int, (x - x0) as int, 1);
            }
            x += 1;
        }
        proof {
            vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(row_bytes, (y - y0) as int, 1);
            vstd::arithmetic::mul::lemma_mul_is_commutative((x1 - x0) as int, bytes as int);
        }
        y += 1;
    }
    proof {
        assert(clipped_len(rect, frame.size_spec(), true) == cw);
        assert(clipped_len(rect, frame.size_spec(), false) == y1 - y0);
        vstd::arithmetic::mul::lemma_mul_is_associative(cw, (y1 - y0) as int, bytes as int);
        vstd::arithmetic::mul::lemma_mul_is_commutative(cw, (y1 - y0) as int);
        vstd::arithmetic::mul::lemma_mul_is_associative((y1 - y0) as int, cw, bytes as int);
    }
}

} // verus!

/// `2^n`.
#[verus_spec(r =>
    requires
        n <= 32,
    ensures
        r == vstd::arithmetic::power2::pow2(n as nat),
        r <= 0x1_0000_0000,
)]
pub(crate) fn pow2_exec(n: u8) -> u64 {
    proof! {
        vstd::arithmetic::power2::lemma2_to64();
        if n < 32 {
            vstd::arithmetic::power2::lemma_pow2_strictly_increases(n as nat, 32);
        }
        vstd::bits::lemma_u64_shl_is_mul(1, n as u64);
    }
    1u64 << (n as u64)
}

/// The channel rule of [`channel_fits`], for bits per pixel up to 32.
#[verus_spec(r =>
    requires
        bits_per_pixel <= 32,
    ensures
        r == channel_fits(max, shift, bits_per_pixel),
)]
fn channel_fits_exec(max: u16, shift: u8, bits_per_pixel: u8) -> bool {
    if shift >= bits_per_pixel {
        return false;
    }
    let p = pow2_exec(shift);
    let limit = pow2_exec(bits_per_pixel);
    proof! {
        vstd::arithmetic::mul::lemma_mul_upper_bound(max as int, 0xffff, p as int, 0x1_0000_0000);
    }
    (max as u64) * p < limit
}

/// Appends one pixel with the 8-bit channel values `b`, `g`, `r` in `format`:
/// `bits_per_pixel / 8` bytes.
#[verus_spec(
    ensures
        old(out)@.is_prefix_of(final(out)@),
        final(out)@.len() == old(out)@.len() + format.format_spec().bits_per_pixel / 8,
)]
pub(crate) fn encode_pixel(b: u8, g: u8, r: u8, format: &ValidPixelFormat, out: &mut Vec<u8>) {
    format.prove_valid();
    let f = format.format();
    let value = (channel(r, f.red_max) << f.red_shift)
        | (channel(g, f.green_max) << f.green_shift)
        | (channel(b, f.blue_max) << f.blue_shift);
    if f.bits_per_pixel == 8 {
        out.push(value as u8);
    } else if f.bits_per_pixel == 16 {
        let (lo, hi) = ((value & 0xff) as u8, ((value >> 8) & 0xff) as u8);
        if f.big_endian {
            out.push(hi);
            out.push(lo);
        } else {
            out.push(lo);
            out.push(hi);
        }
    } else {
        let b0 = (value & 0xff) as u8;
        let b1 = ((value >> 8) & 0xff) as u8;
        let b2 = ((value >> 16) & 0xff) as u8;
        let b3 = ((value >> 24) & 0xff) as u8;
        if f.big_endian {
            out.push(b3);
            out.push(b2);
            out.push(b1);
            out.push(b0);
        } else {
            out.push(b0);
            out.push(b1);
            out.push(b2);
            out.push(b3);
        }
    }
}

/// `(v * max + 127) / 255`.
#[verus_spec(r =>
    ensures
        r <= max,
        r == crate::wire::channel_value(v, max),
)]
pub(crate) fn channel(v: u8, max: u16) -> u32 {
    proof! {
        vstd::arithmetic::mul::lemma_mul_upper_bound(v as int, 255, max as int, 0xffff);
        vstd::arithmetic::mul::lemma_mul_inequality(v as int, 255, max as int);
        vstd::arithmetic::div_mod::lemma_div_is_ordered((v as int * max as int + 127) as int, 255 * max as int + 127, 255);
    }
    (v as u32 * max as u32 + 127) / 255
}
