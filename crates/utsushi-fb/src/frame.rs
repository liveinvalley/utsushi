//! A captured frame: BGRA32 pixels, rows `stride` bytes apart.

use crate::rect::FrameSize;

/// Bytes per pixel of a captured frame (BGRA, 8 bits each).
pub const FRAME_BYTES_PER_PIXEL: usize = 4;

/// A borrowed BGRA32 frame. Pixel `(x, y)` is the 4 bytes at
/// `y * stride + 4 * x`: blue, green, red, then a byte that is ignored.
#[derive(Clone, Copy, Debug)]
pub struct FrameRef<'a> {
    pixels: &'a [u8],
    size: FrameSize,
    stride: usize,
}

impl<'a> FrameRef<'a> {
    /// `None` unless `stride >= 4 * width` and `pixels` holds every row
    /// (`stride * (height - 1) + 4 * width` bytes, or 0 if the frame is empty),
    /// computed without overflow.
    pub fn new(pixels: &'a [u8], size: FrameSize, stride: usize) -> Option<Self> {
        let _ = (pixels, size, stride);
        todo!("P1 stage 2")
    }

    pub fn pixels(&self) -> &'a [u8] {
        self.pixels
    }

    pub fn size(&self) -> FrameSize {
        self.size
    }

    pub fn stride(&self) -> usize {
        self.stride
    }
}
