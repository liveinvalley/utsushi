//! A FramebufferUpdate that is written rectangle by rectangle.
//!
//! U-1 and U-2 (P5 instruction §4.1; design §17 item 19). The list of the
//! rectangles is fixed before the first byte is written: [`Running::begin`]
//! announces its length, and [`Running::next_header`] gives each header once, in order.
//! [`body_ok`] says what has to follow a header. In stage 2 the writers of
//! `server.rs` are replaced by these.

#[cfg(verus_only)]
use crate::messages::{
    ENCODING_COPY_RECT, ENCODING_CURSOR, ENCODING_DESKTOP_SIZE, ENCODING_QEMU_EXTENDED_KEY_EVENT,
    ENCODING_RAW,
};
#[cfg(verus_only)]
use utsushi_fb::encoding::{ENCODING_TIGHT, ENCODING_ZRLE};
#[cfg(verus_only)]
use utsushi_fb::tight::*;
#[cfg(verus_only)]
use utsushi_fb::wire::packed_row;
use vstd::prelude::*;

/// The header of a rectangle (RFC 6143 §7.6.1).
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub encoding: i32,
}

/// The lengths of a pixel in the client's format: PIXEL and TPIXEL.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelLengths {
    pub pixel: u8,
    pub tpixel: u8,
}

verus! {

pub open spec fn be16(v: u16) -> Seq<u8> {
    seq![(v / 256) as u8, (v % 256) as u8]
}

pub open spec fn be32(v: u32) -> Seq<u8> {
    be16((v / 65536) as u16) + be16((v % 65536) as u16)
}

/// The 12 bytes of a header. The encoding is a signed number in two's complement.
pub open spec fn header_wire(h: Header) -> Seq<u8> {
    be16(h.x) + be16(h.y) + be16(h.width) + be16(h.height) + be32(h.encoding as u32)
}

/// Data of Tight of `n` bytes before zlib: as it is if it is short, otherwise
/// a length and as many bytes.
pub open spec fn tight_data_ok(b: Seq<u8>, n: int) -> bool {
    if n < MIN_PACKED {
        b.len() == n
    } else {
        length_read(b) matches Some((length, bytes)) && b.len() == bytes + length
    }
}

/// The body of a Tight rectangle of `w` × `h` has the length that its first bytes
/// ask for. `len` is the length of a TPIXEL.
pub open spec fn tight_ok(b: Seq<u8>, w: int, h: int, len: int) -> bool {
    &&& b.len() >= 1
    &&& if b[0] == FILL {
        b.len() == 1 + len
    } else if b[0] == JPEG {
        length_read(b.skip(1)) matches Some((length, bytes)) && b.len() == 1 + bytes + length
    } else if b[0] == COPY {
        tight_data_ok(b.skip(1), w * h * len)
    } else if b[0] == FILTERED {
        let n = b[2] + 1;
        let row = packed_row(w, if n == 2 { 1 } else { 8 });
        &&& b.len() >= 3 + n * len
        &&& b[1] == PALETTE
        &&& tight_data_ok(b.skip(3 + n * len), row * h)
    } else {
        false
    }
}

/// U-2: the body that follows a header has the length that the encoding asks for.
pub open spec fn body_ok(h: Header, len: PixelLengths, body: Seq<u8>) -> bool {
    let (width, height) = (h.width as int, h.height as int);
    if h.encoding == ENCODING_RAW {
        body.len() == width * height * len.pixel
    } else if h.encoding == ENCODING_COPY_RECT {
        body.len() == 4
    } else if h.encoding == ENCODING_CURSOR {
        body.len() == width * height * len.pixel + (width + 7) / 8 * height
    } else if h.encoding == ENCODING_DESKTOP_SIZE || h.encoding
        == ENCODING_QEMU_EXTENDED_KEY_EVENT {
        body.len() == 0
    } else if h.encoding == ENCODING_ZRLE {
        body.len() >= 4 && body.take(4) == be32((body.len() - 4) as u32) && body.len() - 4
            <= u32::MAX
    } else if h.encoding == ENCODING_TIGHT {
        tight_ok(body, width, height, len.tpixel as int)
    } else {
        false
    }
}

} // verus!

/// An update that is being written.
#[verus_verify]
#[derive(Debug)]
pub struct Running {
    headers: Vec<Header>,
    at: usize,
}

verus! {

fn push16(v: u16, out: &mut Vec<u8>)
    ensures
        final(out)@ == old(out)@ + be16(v),
{
    out.push((v / 256) as u8);
    out.push((v % 256) as u8);
    proof {
        assert(out@ =~= old(out)@ + be16(v));
    }
}

pub fn push32(v: u32, out: &mut Vec<u8>)
    ensures
        final(out)@ == old(out)@ + be32(v),
{
    push16((v / 65536) as u16, out);
    push16((v % 65536) as u16, out);
    proof {
        assert(out@ =~= old(out)@ + be32(v));
    }
}

/// Appends a header.
pub fn write_header(h: Header, out: &mut Vec<u8>)
    ensures
        final(out)@ == old(out)@ + header_wire(h),
        header_wire(h).len() == 12,
{
    push16(h.x, out);
    push16(h.y, out);
    push16(h.width, out);
    push16(h.height, out);
    push32(h.encoding as u32, out);
    proof {
        assert(out@ =~= old(out)@ + header_wire(h));
    }
}

impl Running {
    /// The rectangles of the update.
    pub closed spec fn headers_spec(&self) -> Seq<Header> {
        self.headers@
    }

    /// How many of them have been given out.
    pub closed spec fn at_spec(&self) -> int {
        self.at as int
    }

    pub closed spec fn wf(&self) -> bool {
        self.at <= self.headers@.len() <= u16::MAX
    }

    /// U-1: begins an update with these rectangles, whatever they are, and appends
    /// the header of the message, which announces exactly their number. `None` if
    /// there are none, or more than a `u16` counts; then nothing is written.
    /// (16 moves, 3 pseudo-rectangles and `MAX_STRIPS` pieces are not too many.)
    ///
    /// Only for a client that has passed the handshake (H-3).
    pub fn begin(
        auth: &crate::handshake::Authenticated,
        headers: Vec<Header>,
        out: &mut Vec<u8>,
    ) -> (r: Option<Self>)
        ensures
            r is Some <==> 1 <= headers@.len() <= u16::MAX,
            r matches Some(u) ==> {
                &&& u.wf()
                &&& u.headers_spec() == headers@
                &&& u.at_spec() == 0
                &&& final(out)@ == old(out)@ + seq![0u8, 0u8] + be16(headers@.len() as u16)
            },
            r is None ==> final(out)@ == old(out)@,
    {
        let _ = auth;
        let n = headers.len();
        if n == 0 || n > u16::MAX as usize {
            return None;
        }
        out.push(0);
        out.push(0);
        push16(n as u16, out);
        proof {
            assert(out@ =~= old(out)@ + seq![0u8, 0u8] + be16(n as u16));
        }
        Some(Running { headers, at: 0 })
    }

    /// U-1: the next rectangle to write; each one comes once, in order. `None` when
    /// as many have come as were announced.
    pub fn next_header(&mut self) -> (r: Option<Header>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).headers_spec() == old(self).headers_spec(),
            r is None <==> old(self).at_spec() == old(self).headers_spec().len(),
            r is None ==> final(self).at_spec() == old(self).at_spec(),
            r matches Some(h) ==> h == old(self).headers_spec()[old(self).at_spec()]
                && final(self).at_spec() == old(self).at_spec() + 1,
    {
        if self.at == self.headers.len() {
            return None;
        }
        let h = self.headers[self.at];
        self.at += 1;
        Some(h)
    }
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_is_the_one_of_server_rs() {
        let h = Header {
            x: 1,
            y: 0x203,
            width: 4,
            height: 0x506,
            encoding: -239,
        };
        let mut out = vec![];
        write_header(h, &mut out);
        assert_eq!(out, [0, 1, 2, 3, 0, 4, 5, 6, 0xff, 0xff, 0xff, 0x11]);
    }
}
