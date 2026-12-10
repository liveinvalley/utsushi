//! Conversion from BGRA32 to RFB true-colour pixel formats.
//!
//! F-5 (P1 instruction §4.1) is stated by the `ensures` of
//! [`PixelFormat::validate`], [`crate::frame::FrameRef::new`] and [`convert`]
//! for any format and any frame. Verus proves that no access is out of bounds.
//! The pixel values are checked by the property tests.

use crate::frame::FrameRef;
use crate::rect::*;
use vstd::prelude::*;

verus! {

/// An RFB pixel format as the client sent it (RFC 6143 §7.4), not yet checked.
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

// ---- Formats and conversion (F-5) ---------------------------------------------

/// A pixel format accepted by [`PixelFormat::validate`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValidPixelFormat(PixelFormat);

impl PixelFormat {
    /// Accepts the format only if true-colour is set, bits per pixel is 8, 16
    /// or 32, depth is 1 to bits per pixel, and for every channel the shift is
    /// less than bits per pixel and `max << shift` is below `2^bits_per_pixel`.
    pub fn validate(&self) -> (r: Option<ValidPixelFormat>)
        ensures
            r.is_some() == format_is_valid(*self),
            r matches Some(v) ==> v.format_spec() == *self,
    {
        unimplemented!()
    }
}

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

    pub fn format(&self) -> (r: &PixelFormat)
        ensures
            *r == self.format_spec(),
    {
        &self.0
    }

    /// 1, 2 or 4.
    pub fn bytes_per_pixel(&self) -> (r: usize)
        ensures
            r == self.format_spec().bits_per_pixel / 8,
    {
        (self.0.bits_per_pixel / 8) as usize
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
    let _ = (frame, rect, format, out);
    unimplemented!()
}

} // verus!
