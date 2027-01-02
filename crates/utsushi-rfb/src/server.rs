//! Server-to-client messages after the handshake (P1 instruction 3.3), and the
//! rectangles that need no packer.
//!
//! H-3: every function that produces ServerInit (with the server name) or a
//! clipboard message takes an [`Authenticated`] reference, which only a
//! successful handshake can provide. So does [`crate::update::Running::begin`], and
//! no rectangle is of use before it.
//!
//! U-2: each rectangle has its header and the length that its encoding asks for
//! ([`rectangle_ok`]).

use crate::clipboard::{
    ACTION_CAPS, ACTION_NOTIFY, ACTION_PEEK, ACTION_PROVIDE, ACTION_REQUEST, FORMAT_TEXT,
};
use crate::handshake::Authenticated;
use crate::messages::{
    ENCODING_COPY_RECT, ENCODING_CURSOR, ENCODING_DESKTOP_SIZE, ENCODING_LAST_RECT,
    ENCODING_QEMU_EXTENDED_KEY_EVENT, ENCODING_RAW, PixelFormat,
};
use crate::outbox::MAX_RECTANGLE;
#[cfg(verus_only)]
use crate::outbox::lemma_length_read;
use crate::update::{Header, push16, push32, write_header};
#[cfg(verus_only)]
use crate::update::{PixelLengths, be16, be32, body_ok, header_wire, last_rect};
use utsushi_fb::cursor::CursorImage;
use utsushi_fb::frame::FrameRef;
use utsushi_fb::pixel::{ValidPixelFormat, append_pixels};
#[allow(unused_imports)]
use utsushi_fb::rect::*;
use utsushi_fb::tight::{self, Jpeg};
use vstd::prelude::*;

/// The server's pixel format (P1 instruction 3.1): 32 bits per pixel, depth
/// 24, little-endian, true colour, 255 for each maximum, shifts 16, 8, 0.
#[verus_verify]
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

verus! {

// ---- Statements ---------------------------------------------------------------

pub open spec fn flag(b: bool) -> u8 {
    if b { 1 } else { 0 }
}

/// A PIXEL_FORMAT (RFC 6143 §7.4): 16 bytes, flags as 0 or 1, zero padding.
pub open spec fn pixel_format_wire(f: PixelFormat) -> Seq<u8> {
    seq![f.bits_per_pixel, f.depth, flag(f.big_endian), flag(f.true_colour)] + be16(f.red_max)
        + be16(f.green_max) + be16(f.blue_max) + seq![
        f.red_shift,
        f.green_shift,
        f.blue_shift,
        0u8,
        0u8,
        0u8,
    ]
}

/// ServerInit (RFC 6143 §7.3.2).
pub open spec fn server_init_wire(
    width: u16,
    height: u16,
    format: PixelFormat,
    name: Seq<u8>,
) -> Seq<u8> {
    be16(width) + be16(height) + pixel_format_wire(format) + be32(name.len() as u32) + name
}

/// ServerCutText (RFC 6143 §7.6.4); in an extended one, `length` is the negative
/// of the length of `body`.
pub open spec fn cut_text_wire(length: u32, body: Seq<u8>) -> Seq<u8> {
    seq![3u8, 0u8, 0u8, 0u8] + be32(length) + body
}

/// U-2: `b` is the rectangle of this header, in a pixel format of these lengths.
pub open spec fn rectangle_ok(h: Header, len: PixelLengths, b: Seq<u8>) -> bool {
    &&& b.len() >= 12
    &&& b.take(12) == header_wire(h)
    &&& body_ok(h, len, b.skip(12))
}

// ---- Messages -----------------------------------------------------------------

/// Appends a PIXEL_FORMAT.
pub fn write_pixel_format(format: &PixelFormat, out: &mut Vec<u8>)
    ensures
        final(out)@ == old(out)@ + pixel_format_wire(*format),
{
    out.push(format.bits_per_pixel);
    out.push(format.depth);
    out.push(if format.big_endian { 1 } else { 0 });
    out.push(if format.true_colour { 1 } else { 0 });
    push16(format.red_max, out);
    push16(format.green_max, out);
    push16(format.blue_max, out);
    out.push(format.red_shift);
    out.push(format.green_shift);
    out.push(format.blue_shift);
    out.push(0);
    out.push(0);
    out.push(0);
    proof {
        assert(out@ =~= old(out)@ + pixel_format_wire(*format));
    }
}

/// Appends ServerInit: frame size, pixel format, name. A name longer than
/// `u32::MAX` bytes is cut to that length.
pub fn write_server_init(
    auth: &Authenticated,
    width: u16,
    height: u16,
    format: &PixelFormat,
    name: &[u8],
    out: &mut Vec<u8>,
)
    ensures
        name@.len() <= u32::MAX ==> final(out)@ == old(out)@ + server_init_wire(
            width,
            height,
            *format,
            name@,
        ),
{
    let _ = auth;
    let length = if name.len() as u64 > u32::MAX as u64 { u32::MAX } else { name.len() as u32 };
    push16(width, out);
    push16(height, out);
    write_pixel_format(format, out);
    push32(length, out);
    out.extend_from_slice(&name[..length as usize]);
    proof {
        if name@.len() <= u32::MAX {
            assert(name@.subrange(0, length as int) =~= name@);
            assert(out@ =~= old(out)@ + server_init_wire(width, height, *format, name@));
        }
    }
}

/// Appends ServerCutText with `text`: Latin-1 with LF.
pub fn write_cut_text(auth: &Authenticated, text: &[u8], out: &mut Vec<u8>)
    requires
        text@.len() <= i32::MAX,
    ensures
        final(out)@ == old(out)@ + cut_text_wire(text@.len() as u32, text@),
{
    let _ = auth;
    write_cut(text.len() as u32, out);
    out.extend_from_slice(text);
    proof {
        assert(out@ =~= old(out)@ + cut_text_wire(text@.len() as u32, text@));
    }
}

/// The type, the padding and the length of a ServerCutText.
fn write_cut(length: u32, out: &mut Vec<u8>)
    ensures
        final(out)@ == old(out)@ + cut_text_wire(length, Seq::empty()),
{
    out.push(3);
    out.push(0);
    out.push(0);
    out.push(0);
    push32(length, out);
    proof {
        assert(out@ =~= old(out)@ + cut_text_wire(length, Seq::empty()));
    }
}

/// Appends an extended ServerCutText: a negative length, then `flags` and
/// `body`.
fn write_extended(auth: &Authenticated, flags: u32, body: &[u8], out: &mut Vec<u8>)
    requires
        body@.len() <= i32::MAX - 4,
    ensures
        final(out)@ == old(out)@ + cut_text_wire(
            (0x1_0000_0000 - (4 + body@.len())) as u32,
            be32(flags) + body@,
        ),
{
    let _ = auth;
    write_cut(u32::MAX - (body.len() as u32 + 3), out);
    push32(flags, out);
    out.extend_from_slice(body);
    proof {
        assert(out@ =~= old(out)@ + cut_text_wire(
            (0x1_0000_0000 - (4 + body@.len())) as u32,
            be32(flags) + body@,
        ));
    }
}

/// Appends the server's *caps*: text only, and nothing of it unasked.
pub fn write_clipboard_caps(auth: &Authenticated, out: &mut Vec<u8>) {
    let actions = ACTION_CAPS | ACTION_REQUEST | ACTION_PEEK | ACTION_NOTIFY | ACTION_PROVIDE;
    write_extended(auth, actions | FORMAT_TEXT, &[0, 0, 0, 0], out);
}

/// Appends a *request* for the client's text.
pub fn write_clipboard_request(auth: &Authenticated, out: &mut Vec<u8>) {
    write_extended(auth, ACTION_REQUEST | FORMAT_TEXT, &[], out);
}

/// Appends a *notify*: there is a text, or there is none.
pub fn write_clipboard_notify(auth: &Authenticated, text: bool, out: &mut Vec<u8>) {
    let format = if text { FORMAT_TEXT } else { 0 };
    write_extended(auth, ACTION_NOTIFY | format, &[], out);
}

/// Appends a *provide* with a text that `zlib::pack_text` has packed.
pub fn write_clipboard_provide(auth: &Authenticated, packed: &[u8], out: &mut Vec<u8>)
    requires
        packed@.len() <= i32::MAX - 4,
{
    write_extended(auth, ACTION_PROVIDE | FORMAT_TEXT, packed, out);
}

// ---- Rectangles ---------------------------------------------------------------

/// A rectangle without a body: DesktopSize, the QEMU Extended Key Event
/// acknowledgement, an empty Cursor, which hides the pointer, or the marker that
/// ends the rectangles of an update (LastRect). `None` for any other.
pub fn bare_rectangle(h: Header) -> (r: Option<Vec<u8>>)
    ensures
        r is Some <==> h.encoding == ENCODING_DESKTOP_SIZE || h.encoding
            == ENCODING_QEMU_EXTENDED_KEY_EVENT || (h.encoding == ENCODING_CURSOR && h.width == 0
            && h.height == 0) || h == last_rect(),
        r matches Some(b) ==> forall|len: PixelLengths| #[trigger] rectangle_ok(h, len, b@),
{
    let last = h.encoding == ENCODING_LAST_RECT && h.x == 0 && h.y == 0 && h.width == 0 && h.height
        == 0;
    if h.encoding == ENCODING_DESKTOP_SIZE || h.encoding == ENCODING_QEMU_EXTENDED_KEY_EVENT || (
    h.encoding == ENCODING_CURSOR && h.width == 0 && h.height == 0) || last {
        let mut out = Vec::new();
        write_header(h, &mut out);
        proof {
            assert(out@ =~= header_wire(h));
            assert(out@.take(12) =~= header_wire(h));
            assert(out@.skip(12).len() == 0);
            assert forall|len: PixelLengths| #[trigger] rectangle_ok(h, len, out@) by {
                assert(0 * 0 * len.pixel == 0) by (nonlinear_arith);
            }
        }
        Some(out)
    } else {
        None
    }
}

/// A CopyRect rectangle: its body is the place that the pixels come from.
/// `None` if the header is of another encoding.
pub fn copy_rectangle(h: Header, src_x: u16, src_y: u16) -> (r: Option<Vec<u8>>)
    ensures
        r is Some <==> h.encoding == ENCODING_COPY_RECT,
        r matches Some(b) ==> {
            &&& b@ == header_wire(h) + be16(src_x) + be16(src_y)
            &&& forall|len: PixelLengths| #[trigger] rectangle_ok(h, len, b@)
        },
{
    if h.encoding != ENCODING_COPY_RECT {
        return None;
    }
    let mut out = Vec::new();
    write_header(h, &mut out);
    push16(src_x, &mut out);
    push16(src_y, &mut out);
    proof {
        assert(out@ =~= header_wire(h) + be16(src_x) + be16(src_y));
        assert(out@.take(12) =~= header_wire(h));
        assert(out@.skip(12).len() == 4);
    }
    Some(out)
}

/// A Cursor rectangle: the pixels in the client's format, whose pixels have
/// `pixel` bytes, and the mask. `None` if the header or the image does not fit.
// `vstd` does not specify `div_ceil`.
#[allow(clippy::manual_div_ceil)]
pub fn cursor_rectangle(h: Header, image: &CursorImage, pixel: u8) -> (r: Option<Vec<u8>>)
    ensures
        r matches Some(b) ==> forall|len: PixelLengths|
            len.pixel == pixel ==> #[trigger] rectangle_ok(h, len, b@),
{
    let (w, n) = (h.width as u64, h.height as u64);
    proof {
        assert(0 <= w * n <= 65_535 * 65_535) by (nonlinear_arith)
            requires
                w <= 65_535,
                n <= 65_535,
        ;
        assert(0 <= w * n * pixel <= 65_535 * 65_535 * 255) by (nonlinear_arith)
            requires
                0 <= w * n <= 65_535 * 65_535,
                pixel <= 255,
        ;
        assert(0 <= (w + 7) / 8 * n <= 8_192 * 65_535) by (nonlinear_arith)
            requires
                (w + 7) / 8 <= 8_192,
                n <= 65_535,
        ;
    }
    if h.encoding != ENCODING_CURSOR || image.pixels.len() as u64 != w * n * pixel as u64
        || image.mask.len() as u64 != (w + 7) / 8 * n {
        return None;
    }
    let mut out = Vec::new();
    write_header(h, &mut out);
    out.extend_from_slice(image.pixels.as_slice());
    out.extend_from_slice(image.mask.as_slice());
    proof {
        assert(out@ =~= header_wire(h) + image.pixels@ + image.mask@);
        assert(out@.take(12) =~= header_wire(h));
        assert(out@.skip(12).len() == image.pixels@.len() + image.mask@.len());
    }
    Some(out)
}

/// A Raw rectangle: the pixels of `r` in the client's format. `None` if the
/// header is not one of Raw with the size of `r`, if `r` is not inside the
/// frame, or if it is longer than [`MAX_RECTANGLE`].
pub fn raw_rectangle(
    h: Header,
    frame: &FrameRef<'_>,
    r: Rect,
    format: &ValidPixelFormat,
) -> (o: Option<Vec<u8>>)
    ensures
        o matches Some(b) ==> {
            &&& b@.len() <= MAX_RECTANGLE
            &&& forall|len: PixelLengths|
                len.pixel == format.format_spec().bits_per_pixel / 8 ==> #[trigger] rectangle_ok(
                    h,
                    len,
                    b@,
                )
        },
{
    let size = frame.size();
    if h.encoding != ENCODING_RAW || h.width as u32 != r.w || h.height as u32 != r.h || r.right()
        > size.width as u64 || r.bottom() > size.height as u64 {
        return None;
    }
    let pixel = format.bytes_per_pixel() as u64;
    proof {
        assert(0 <= r.w * r.h <= 65_535 * 65_535) by (nonlinear_arith)
            requires
                r.w <= 65_535,
                r.h <= 65_535,
        ;
        assert(0 <= r.w * r.h * pixel <= 65_535 * 65_535 * 31) by (nonlinear_arith)
            requires
                0 <= r.w * r.h <= 65_535 * 65_535,
                pixel <= 31,
        ;
    }
    let bytes = r.w as u64 * r.h as u64 * pixel;
    if bytes > (MAX_RECTANGLE - 12) as u64 {
        return None;
    }
    let mut out = Vec::with_capacity(12 + bytes as usize);
    write_header(h, &mut out);
    let ghost head = out@;
    append_pixels(frame, r, format, &mut out);
    proof {
        assert(head =~= header_wire(h));
        assert(out@.take(12) =~= head);
        assert(r.w * 0 == 0 && 0 * r.h == 0);
        assert(out@.len() == 12 + bytes);
    }
    Some(out)
}

/// A rectangle of Tight as JPEG. `None`: the encoder failed, or the picture would be
/// too long; then the rectangle goes without JPEG.
pub fn jpeg_rectangle<J: Jpeg>(
    h: Header,
    frame: &FrameRef<'_>,
    r: Rect,
    quality: u8,
    jpeg: &mut J,
) -> (o: Option<Vec<u8>>)
    requires
        h.encoding == utsushi_fb::encoding::ENCODING_TIGHT,
        h.width == r.w,
        h.height == r.h,
        !empty(r),
        inside_frame(r, frame.size_spec()),
        r.w <= utsushi_fb::pieces::MAX_PIECE_WIDTH,
        r.h <= utsushi_fb::pieces::CELL,
        quality <= 9,
    ensures
        o matches Some(b) ==> {
            &&& b@.len() <= MAX_RECTANGLE
            &&& forall|len: PixelLengths| #[trigger] rectangle_ok(h, len, b@)
        },
{
    let pixels = tight::frame_pixels(frame, r);
    let mut picture: Vec<u8> = Vec::new();
    // The header, the control byte and the length take at most 16 bytes.
    if !jpeg.encode(&pixels, h.width, h.height, quality, MAX_RECTANGLE - 16, &mut picture) {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(16 + picture.len());
    write_header(h, &mut out);
    out.push(tight::JPEG);
    let ghost head = out@;
    tight::write_length(picture.len(), &mut out);
    let ghost length = out@.skip(13);
    proof {
        assert(out@ =~= head + length);
    }
    out.extend_from_slice(&picture);
    proof {
        let body = out@.skip(12);
        assert(out@.take(12) =~= header_wire(h));
        assert(body[0] == tight::JPEG);
        assert(body.skip(1) =~= length + picture@);
        lemma_length_read(length, picture@);
    }
    Some(out)
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handshake::tests::authenticated;
    use crate::zlib::pack_text;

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
    fn rectangles() {
        let header = |encoding| Header {
            x: 1,
            y: 2,
            width: 1,
            height: 2,
            encoding,
        };
        let copy = copy_rectangle(header(ENCODING_COPY_RECT), 0x0102, 0x0304).unwrap();
        assert_eq!(copy, [0, 1, 0, 2, 0, 1, 0, 2, 0, 0, 0, 1, 1, 2, 3, 4]);
        let size = bare_rectangle(header(ENCODING_DESKTOP_SIZE)).unwrap();
        assert_eq!(size, [0, 1, 0, 2, 0, 1, 0, 2, 0xff, 0xff, 0xff, 0x21]);
        // Only an empty one hides the pointer.
        assert_eq!(bare_rectangle(header(ENCODING_CURSOR)), None);
        // The marker that ends an update is at no place and has no size.
        assert_eq!(bare_rectangle(header(ENCODING_LAST_RECT)), None);
        let last = Header {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            encoding: ENCODING_LAST_RECT,
        };
        let last = bare_rectangle(last).unwrap();
        assert_eq!(last, [0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0x20]);

        let f = SERVER_PIXEL_FORMAT;
        let format = utsushi_fb::pixel::PixelFormat {
            bits_per_pixel: f.bits_per_pixel,
            depth: f.depth,
            big_endian: f.big_endian,
            true_colour: f.true_colour,
            red_max: f.red_max,
            green_max: f.green_max,
            blue_max: f.blue_max,
            red_shift: f.red_shift,
            green_shift: f.green_shift,
            blue_shift: f.blue_shift,
        };
        let format = format.validate().unwrap();
        let pixels: Vec<u8> = (1..=16).collect();
        let frame = FrameRef::new(&pixels, FrameSize::new(2, 2), 8).unwrap();
        let part = Rect::new(1, 0, 1, 2);
        let raw = raw_rectangle(header(ENCODING_RAW), &frame, part, &format).unwrap();
        assert_eq!(raw[12..], [5, 6, 7, 0, 13, 14, 15, 0]);
        let outside = Rect::new(2, 0, 1, 2);
        assert!(raw_rectangle(header(ENCODING_RAW), &frame, outside, &format).is_none());
    }

    #[test]
    fn plain_cut_text() {
        let mut out = Vec::new();
        write_cut_text(&authenticated(), &[0xE9, b'\n', b'?'], &mut out);
        assert_eq!(out, [3, 0, 0, 0, 0, 0, 0, 3, 0xE9, b'\n', b'?']);
    }

    #[test]
    fn extended_clipboard() {
        let auth = authenticated();
        let mut out = Vec::new();
        write_clipboard_caps(&auth, &mut out);
        write_clipboard_request(&auth, &mut out);
        write_clipboard_notify(&auth, true, &mut out);
        write_clipboard_notify(&auth, false, &mut out);
        assert_eq!(
            out,
            [
                3, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xF8, 0x1F, 0, 0, 1, 0, 0, 0, 0, // caps
                3, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFC, 2, 0, 0, 1, // request
                3, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFC, 8, 0, 0, 1, // notify
                3, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFC, 8, 0, 0, 0, // no text
            ]
        );

        // A *provide* reads back as the text it was made of.
        let text = "一行目\n二行目";
        out.clear();
        write_clipboard_provide(&auth, &pack_text(text), &mut out);
        assert_eq!(out[8..12], (ACTION_PROVIDE | FORMAT_TEXT).to_be_bytes());
        let mut zlib = crate::zlib::Zlib::new(&out[12..]);
        let back = crate::clipboard::unpack_text(&mut zlib);
        assert_eq!(back.as_deref(), Ok(text.as_bytes()));
    }
}
