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

/// Appends a PIXEL_FORMAT (RFC 6143 §7.4): 16 bytes, flags as 0 or 1, zero
/// padding.
pub fn write_pixel_format(format: &PixelFormat, out: &mut Vec<u8>) {
    out.push(format.bits_per_pixel);
    out.push(format.depth);
    out.push(u8::from(format.big_endian));
    out.push(u8::from(format.true_colour));
    out.extend_from_slice(&format.red_max.to_be_bytes());
    out.extend_from_slice(&format.green_max.to_be_bytes());
    out.extend_from_slice(&format.blue_max.to_be_bytes());
    out.push(format.red_shift);
    out.push(format.green_shift);
    out.push(format.blue_shift);
    out.extend_from_slice(&[0, 0, 0]);
}

/// Appends ServerInit (RFC 6143 §7.3.2): frame size, pixel format, name. A
/// name longer than `u32::MAX` bytes is cut to that length.
pub fn write_server_init(
    auth: &Authenticated,
    width: u16,
    height: u16,
    format: &PixelFormat,
    name: &[u8],
    out: &mut Vec<u8>,
) {
    let _ = auth;
    let length = u32::try_from(name.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    write_pixel_format(format, out);
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(&name[..length as usize]);
}

/// Appends the header of a FramebufferUpdate with `rectangles` rectangles.
pub fn write_framebuffer_update(auth: &Authenticated, rectangles: u16, out: &mut Vec<u8>) {
    let _ = auth;
    out.push(0);
    out.push(0);
    out.extend_from_slice(&rectangles.to_be_bytes());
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
    let _ = auth;
    out.extend_from_slice(&rect.x.to_be_bytes());
    out.extend_from_slice(&rect.y.to_be_bytes());
    out.extend_from_slice(&rect.width.to_be_bytes());
    out.extend_from_slice(&rect.height.to_be_bytes());
    out.extend_from_slice(&encoding.to_be_bytes());
}

/// Appends a CopyRect rectangle: header and source position.
pub fn write_copy_rect(
    auth: &Authenticated,
    rect: Rectangle,
    src_x: u16,
    src_y: u16,
    out: &mut Vec<u8>,
) {
    write_rectangle_header(auth, rect, crate::messages::ENCODING_COPY_RECT, out);
    out.extend_from_slice(&src_x.to_be_bytes());
    out.extend_from_slice(&src_y.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handshake::tests::authenticated;

    #[test]
    fn server_init() {
        let auth = authenticated();
        let mut out = Vec::new();
        write_server_init(
            &auth,
            1920,
            1080,
            &SERVER_PIXEL_FORMAT,
            b"utsushi",
            &mut out,
        );
        let mut expected = vec![0x07, 0x80, 0x04, 0x38];
        expected.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
        expected.extend_from_slice(&[0, 0, 0, 7]);
        expected.extend_from_slice(b"utsushi");
        assert_eq!(out, expected);
    }

    #[test]
    fn framebuffer_update() {
        let auth = authenticated();
        let mut out = Vec::new();
        write_framebuffer_update(&auth, 2, &mut out);
        let rect = Rectangle {
            x: 1,
            y: 2,
            width: 3,
            height: 4,
        };
        write_rectangle_header(&auth, rect, crate::messages::ENCODING_CURSOR, &mut out);
        write_copy_rect(&auth, rect, 0x0102, 0x0304, &mut out);
        assert_eq!(
            out,
            [
                0, 0, 0, 2, // header
                0, 1, 0, 2, 0, 3, 0, 4, 0xff, 0xff, 0xff, 0x11, // Cursor
                0, 1, 0, 2, 0, 3, 0, 4, 0, 0, 0, 1, 1, 2, 3, 4, // CopyRect
            ]
        );
    }
}
