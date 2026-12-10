//! Conversion from BGRA32 to RFB true-colour pixel formats.

use crate::frame::FrameRef;
use crate::rect::Rect;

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

/// A pixel format accepted by [`PixelFormat::validate`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValidPixelFormat(PixelFormat);

impl PixelFormat {
    /// Accepts the format only if true-colour is set, bits per pixel is 8, 16
    /// or 32, depth is 1 to bits per pixel, and for every channel the shift is
    /// less than bits per pixel and `max << shift` is below `2^bits_per_pixel`.
    pub fn validate(&self) -> Option<ValidPixelFormat> {
        let _ = self;
        todo!("P1 stage 2")
    }
}

impl ValidPixelFormat {
    pub fn format(&self) -> &PixelFormat {
        &self.0
    }

    /// 1, 2 or 4.
    pub fn bytes_per_pixel(&self) -> usize {
        usize::from(self.0.bits_per_pixel / 8)
    }
}

/// Appends the pixels of `rect` clipped to the frame, row by row, in `format`.
/// Each channel value is `(v * max + 127) / 255` for the 8-bit source value
/// `v`; the pixel value `r << red_shift | g << green_shift | b << blue_shift`
/// is written in `bytes_per_pixel` bytes in the format's byte order. Appends
/// nothing if the clipped rectangle is empty.
pub fn convert(frame: &FrameRef<'_>, rect: Rect, format: &ValidPixelFormat, out: &mut Vec<u8>) {
    let _ = (frame, rect, format, out);
    todo!("P1 stage 2")
}
