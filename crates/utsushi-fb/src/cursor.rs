//! Conversion of desktop-duplication pointer shapes to RFB Cursor
//! pseudo-encoding data.
//!
//! The shape types follow the Microsoft documentation of
//! `DXGI_OUTDUPL_POINTER_SHAPE_TYPE` and `DXGI_OUTDUPL_POINTER_SHAPE_INFO`.

use crate::pixel::ValidPixelFormat;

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
        let _ = value;
        todo!("P1 stage 2")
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

/// Converts a pointer shape. `None` if the header and buffer do not describe a
/// complete shape of its type, or if the cursor does not fit RFB's 16-bit sizes.
pub fn convert_cursor(
    info: &PointerShapeInfo,
    buffer: &[u8],
    format: &ValidPixelFormat,
) -> Option<CursorImage> {
    let _ = (info, buffer, format);
    todo!("P1 stage 2")
}
