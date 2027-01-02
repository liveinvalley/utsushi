//! RFB messages (RFC 6143 §7.4 to §7.6) and their encodings as `spec fn`s.

use vstd::prelude::*;

verus! {

// ---- Byte helpers -----------------------------------------------------------

/// The big-endian `u16` at `b[i..i + 2]`.
pub open spec fn be_u16(b: Seq<u8>, i: int) -> int {
    b[i] as int * 0x100 + b[i + 1] as int
}

/// The big-endian `u32` at `b[i..i + 4]`.
pub open spec fn be_u32(b: Seq<u8>, i: int) -> int {
    be_u16(b, i) * 0x1_0000 + be_u16(b, i + 2)
}

/// The big-endian two's-complement `i32` at `b[i..i + 4]`.
pub open spec fn be_i32(b: Seq<u8>, i: int) -> int {
    let u = be_u32(b, i);
    if u >= 0x8000_0000 { u - 0x1_0000_0000 } else { u }
}

} // verus!

// ---- Limits -----------------------------------------------------------------

/// The most entries a SetEncodings message may have.
#[verus_verify]
pub const MAX_ENCODINGS: usize = 1024;

/// The longest text a ClientCutText message may have. A length with the top
/// bit set (the extended-clipboard form) is over this limit.
#[verus_verify]
pub const MAX_CUT_TEXT: usize = 1_048_576;

/// The longest client message the limits allow: ClientCutText with
/// `MAX_CUT_TEXT` bytes of text.
#[verus_verify]
pub const MAX_CLIENT_MESSAGE: usize = 8 + MAX_CUT_TEXT;

// ---- Encoding numbers -------------------------------------------------------

#[verus_verify]
pub const ENCODING_RAW: i32 = 0;
#[verus_verify]
pub const ENCODING_COPY_RECT: i32 = 1;
#[verus_verify]
pub const ENCODING_DESKTOP_SIZE: i32 = -223;
/// LastRect: the server may leave the number of rectangles open and end them
/// with a marker (the Tight extensions of the community specification).
#[verus_verify]
pub const ENCODING_LAST_RECT: i32 = -224;
#[verus_verify]
pub const ENCODING_CURSOR: i32 = -239;
#[verus_verify]
pub const ENCODING_QEMU_EXTENDED_KEY_EVENT: i32 = -258;

// ---- Messages ---------------------------------------------------------------

/// PIXEL_FORMAT (RFC 6143 §7.4), as sent. Flags are true for any non-zero byte.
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

/// The client-to-server messages the server parses (P1 instruction, 3.2).
#[derive(Debug, PartialEq, Eq)]
pub enum ClientMessage {
    /// Type 0.
    SetPixelFormat(PixelFormat),
    /// Type 2.
    SetEncodings(Vec<i32>),
    /// Type 3.
    FramebufferUpdateRequest { incremental: bool, x: u16, y: u16, width: u16, height: u16 },
    /// Type 4.
    KeyEvent { down: bool, keysym: u32 },
    /// Type 5.
    PointerEvent { button_mask: u8, x: u16, y: u16 },
    /// Type 6. The server drops the text in P1.
    ClientCutText(Vec<u8>),
    /// Type 255, sub-type 0: QEMU Extended Key Event.
    ExtendedKeyEvent { down: bool, keysym: u32, keycode: u32 },
}

/// `b` is the 16-byte PIXEL_FORMAT encoding of `f`. Bytes 13 to 15 are padding
/// and may hold anything.
pub open spec fn pixel_format_encodes(f: PixelFormat, b: Seq<u8>) -> bool {
    &&& b.len() == 16
    &&& f.bits_per_pixel == b[0]
    &&& f.depth == b[1]
    &&& f.big_endian == (b[2] != 0)
    &&& f.true_colour == (b[3] != 0)
    &&& f.red_max as int == be_u16(b, 4)
    &&& f.green_max as int == be_u16(b, 6)
    &&& f.blue_max as int == be_u16(b, 8)
    &&& f.red_shift == b[10]
    &&& f.green_shift == b[11]
    &&& f.blue_shift == b[12]
}

/// `b` is exactly the encoding of `m` (RFC 6143 §7.5; the community RFB
/// specification for type 255). Padding bytes may hold anything; a flag byte
/// (or the 16-bit down flag of type 255) is true when it is not zero.
pub open spec fn encodes(m: ClientMessage, b: Seq<u8>) -> bool {
    match m {
        ClientMessage::SetPixelFormat(f) => {
            &&& b.len() == 20
            &&& b[0] == 0
            &&& pixel_format_encodes(f, b.subrange(4, 20))
        },
        ClientMessage::SetEncodings(encodings) => {
            &&& b.len() == 4 + 4 * encodings@.len()
            &&& b[0] == 2
            &&& be_u16(b, 2) == encodings@.len()
            &&& forall|i: int|
                0 <= i < encodings@.len() ==> #[trigger] encodings@[i] as int == be_i32(b, 4 + 4 * i)
        },
        ClientMessage::FramebufferUpdateRequest { incremental, x, y, width, height } => {
            &&& b.len() == 10
            &&& b[0] == 3
            &&& incremental == (b[1] != 0)
            &&& x as int == be_u16(b, 2)
            &&& y as int == be_u16(b, 4)
            &&& width as int == be_u16(b, 6)
            &&& height as int == be_u16(b, 8)
        },
        ClientMessage::KeyEvent { down, keysym } => {
            &&& b.len() == 8
            &&& b[0] == 4
            &&& down == (b[1] != 0)
            &&& keysym as int == be_u32(b, 4)
        },
        ClientMessage::PointerEvent { button_mask, x, y } => {
            &&& b.len() == 6
            &&& b[0] == 5
            &&& button_mask == b[1]
            &&& x as int == be_u16(b, 2)
            &&& y as int == be_u16(b, 4)
        },
        ClientMessage::ClientCutText(text) => {
            &&& b.len() == 8 + text@.len()
            &&& b[0] == 6
            &&& be_u32(b, 4) == text@.len()
            &&& text@ == b.subrange(8, b.len() as int)
        },
        ClientMessage::ExtendedKeyEvent { down, keysym, keycode } => {
            &&& b.len() == 12
            &&& b[0] == 255
            &&& b[1] == 0
            &&& down == (be_u16(b, 2) != 0)
            &&& keysym as int == be_u32(b, 4)
            &&& keycode as int == be_u32(b, 8)
        },
    }
}

/// `b` is the canonical encoding of `m`, the one the serialiser writes:
/// padding bytes are 0, and flags are 0 or 1.
pub open spec fn canonical(m: ClientMessage, b: Seq<u8>) -> bool {
    match m {
        ClientMessage::SetPixelFormat(_) => {
            &&& b[1] == 0 && b[2] == 0 && b[3] == 0
            &&& b[6] == 0 || b[6] == 1
            &&& b[7] == 0 || b[7] == 1
            &&& b[17] == 0 && b[18] == 0 && b[19] == 0
        },
        ClientMessage::SetEncodings(_) => b[1] == 0,
        ClientMessage::FramebufferUpdateRequest { .. } => b[1] == 0 || b[1] == 1,
        ClientMessage::KeyEvent { .. } => {
            &&& b[1] == 0 || b[1] == 1
            &&& b[2] == 0 && b[3] == 0
        },
        ClientMessage::PointerEvent { .. } => true,
        ClientMessage::ClientCutText(_) => b[1] == 0 && b[2] == 0 && b[3] == 0,
        ClientMessage::ExtendedKeyEvent { .. } => b[2] == 0 && (b[3] == 0 || b[3] == 1),
    }
}

/// `a` and `b` are the same message: equal fields, and equal contents of
/// their vectors. This is what the derived `PartialEq` compares.
pub open spec fn same_message(a: ClientMessage, b: ClientMessage) -> bool {
    match (a, b) {
        (ClientMessage::SetEncodings(x), ClientMessage::SetEncodings(y)) => x@ == y@,
        (ClientMessage::ClientCutText(x), ClientMessage::ClientCutText(y)) => x@ == y@,
        (ClientMessage::SetEncodings(_), _) => false,
        (ClientMessage::ClientCutText(_), _) => false,
        _ => a == b,
    }
}

/// `m` is within the limits of P1 instruction 3.2.
pub open spec fn within_limits(m: ClientMessage) -> bool {
    match m {
        ClientMessage::SetEncodings(encodings) => encodings@.len() <= MAX_ENCODINGS,
        ClientMessage::ClientCutText(text) => text@.len() <= MAX_CUT_TEXT,
        _ => true,
    }
}

/// Appends `bytes` to `out`.
pub(crate) fn append(out: &mut Vec<u8>, bytes: &[u8])
    ensures
        final(out)@ == old(out)@ + bytes@,
{
    let mut i: usize = 0;
    while i < bytes.len()
        invariant
            i <= bytes.len(),
            out@ == old(out)@ + bytes@.subrange(0, i as int),
        decreases bytes.len() - i,
    {
        out.push(bytes[i]);
        i += 1;
        assert(out@ =~= old(out)@ + bytes@.subrange(0, i as int));
    }
    assert(bytes@ =~= bytes@.subrange(0, i as int));
}

} // verus!
