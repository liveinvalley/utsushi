//! Server-to-client messages after the handshake (P1 instruction 3.3).
//!
//! H-3: every function that produces ServerInit (with the server name) or a
//! FramebufferUpdate takes an [`Authenticated`] reference, which only a
//! successful handshake can provide. Pixel data and cursor data are appended
//! after a rectangle header, so they too follow a call that needed one.

use crate::handshake::Authenticated;
use crate::messages::PixelFormat;

/// A rectangle in a FramebufferUpdate (RFC 6143 §7.6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rectangle {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

/// The server's pixel format (P1 instruction 3.1): 32 bits per pixel, depth
/// 24, little-endian, true colour, 255 for each maximum, shifts 16, 8, 0.
pub const SERVER_PIXEL_FORMAT: PixelFormat = PixelFormat {
    bits_per_pixel: 32,
    depth: 24,
    big_endian: false,
    true_colour: true,
    red_max: 255,
    green_max: 255,
    blue_max: 255,
    red_shift: 16,
    green_shift: 8,
    blue_shift: 0,
};

/// Appends ServerInit (RFC 6143 §7.3.2): frame size, pixel format, name.
pub fn write_server_init(
    auth: &Authenticated,
    width: u16,
    height: u16,
    format: &PixelFormat,
    name: &[u8],
    out: &mut Vec<u8>,
) {
    let _ = (auth, width, height, format, name, out);
    todo!("P1 stage 3")
}

/// Appends the header of a FramebufferUpdate with `rectangles` rectangles.
pub fn write_framebuffer_update(auth: &Authenticated, rectangles: u16, out: &mut Vec<u8>) {
    let _ = (auth, rectangles, out);
    todo!("P1 stage 3")
}

/// Appends a rectangle header. The caller appends the data of the encoding:
/// pixels for Raw, cursor pixels and mask for Cursor, nothing for DesktopSize
/// and the QEMU Extended Key Event acknowledgement.
pub fn write_rectangle_header(
    auth: &Authenticated,
    rect: Rectangle,
    encoding: i32,
    out: &mut Vec<u8>,
) {
    let _ = (auth, rect, encoding, out);
    todo!("P1 stage 3")
}

/// Appends a CopyRect rectangle: header and source position.
pub fn write_copy_rect(
    auth: &Authenticated,
    rect: Rectangle,
    src_x: u16,
    src_y: u16,
    out: &mut Vec<u8>,
) {
    let _ = (auth, rect, src_x, src_y, out);
    todo!("P1 stage 3")
}
