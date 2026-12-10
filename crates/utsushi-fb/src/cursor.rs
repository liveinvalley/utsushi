//! Conversion of desktop-duplication pointer shapes to RFB Cursor
//! pseudo-encoding data.
//!
//! The shape types follow the Microsoft documentation of
//! `DXGI_OUTDUPL_POINTER_SHAPE_TYPE` and `DXGI_OUTDUPL_POINTER_SHAPE_INFO`.
//!
//! F-7 (P1 instruction §4.1) is stated by the `ensures` of [`convert_cursor`],
//! for any header, buffer and format. Verus proves that it never panics and
//! never reads outside the buffer.

use crate::pixel::ValidPixelFormat;
use vstd::prelude::*;

verus! {

/// This crate's copy of `DXGI_OUTDUPL_POINTER_SHAPE_TYPE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerShapeType {
    /// 1 bit per pixel: an AND mask of `height / 2` rows followed by an XOR
    /// mask of the same size.
    Monochrome,
    /// 32 bits per pixel, BGRA, with alpha.
    Color,
    /// 32 bits per pixel, BGRX; the X byte selects replacing (0) or XOR with
    /// the screen (0xFF).
    MaskedColor,
}

impl PointerShapeType {
    /// The `DXGI_OUTDUPL_POINTER_SHAPE_TYPE` values 1, 2 and 4; `None` for others.
    pub fn from_dxgi(value: u32) -> Option<Self> {
        unimplemented!()
    }
}

/// This crate's copy of `DXGI_OUTDUPL_POINTER_SHAPE_INFO`. For
/// [`PointerShapeType::Monochrome`], `height` counts both masks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerShapeInfo {
    pub shape_type: PointerShapeType,
    pub width: u32,
    pub height: u32,
    /// Bytes from one row of the shape buffer to the next.
    pub pitch: u32,
    pub hot_x: u32,
    pub hot_y: u32,
}

/// RFB Cursor pseudo-encoding data (RFC 6143 §7.8.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorImage {
    pub width: u16,
    pub height: u16,
    pub hot_x: u16,
    pub hot_y: u16,
    /// `width * height` pixels in the client's pixel format.
    pub pixels: Vec<u8>,
    /// `ceil(width / 8) * height` bytes; a set bit marks a visible pixel.
    pub mask: Vec<u8>,
}

/// The cursor's height: half the header's for a monochrome shape, whose header
/// counts both masks. Fixed by approval.
pub open spec fn cursor_height(info: PointerShapeInfo) -> int {
    if info.shape_type == PointerShapeType::Monochrome {
        (info.height / 2) as int
    } else {
        info.height as int
    }
}

/// Converts a pointer shape. `None` if the header and buffer do not describe a
/// complete shape of its type, or if the cursor does not fit RFB's 16-bit sizes.
///
/// F-7: if a cursor is returned, it has the shape's width and height, the mask
/// has `ceil(w/8) × h` bytes and the pixels `w × h × bytes per pixel` bytes.
pub fn convert_cursor(
    info: &PointerShapeInfo,
    buffer: &[u8],
    format: &ValidPixelFormat,
) -> (r: Option<CursorImage>)
    ensures
        r matches Some(image) ==> {
            &&& image.width == info.width
            &&& image.height == cursor_height(*info)
            &&& image.mask@.len() == (info.width + 7) / 8 * cursor_height(*info)
            &&& image.pixels@.len() == info.width * cursor_height(*info) * (
            format.format_spec().bits_per_pixel / 8)
        },
{
    unimplemented!()
}

} // verus!
