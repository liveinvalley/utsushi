//! A FramebufferUpdate that is written rectangle by rectangle.
//!
//! U-1 and U-2 (P5 instruction §4.1; design §17 item 19). The list of the
//! rectangles is fixed before the first byte is written: [`Running::begin`]
//! announces its length, and [`Running::next_header`] gives each header once, in order.
//! [`body_ok`] says what has to follow a header.
//!
//! Or the number is left open, for a client that takes LastRect:
//! [`Running::begin_open`] announces 65,535, [`Running::add`] takes more rectangles,
//! and [`Running::close`] ends them with the marker, which is given out last.

use crate::messages::ENCODING_LAST_RECT;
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
    &&& if b[0] / 16 == FILL / 16 {
        b.len() == 1 + len
    } else if b[0] / 16 == JPEG / 16 {
        length_read(b.skip(1)) matches Some((length, bytes)) && b.len() == 1 + bytes + length
    } else if !basic(b[0]) {
        false
    } else if !filtered(b[0]) {
        tight_data_ok(b.skip(1), w * h * len)
    } else {
        let n = b[2] + 1;
        let row = packed_row(w, place_bits(n));
        &&& b.len() >= 3 + n * len
        &&& b[1] == PALETTE
        &&& tight_data_ok(b.skip(3 + n * len), row * h)
    }
}

/// The marker that ends the rectangles of an update whose number was left open.
pub open spec fn last_rect() -> Header {
    Header { x: 0, y: 0, width: 0, height: 0, encoding: ENCODING_LAST_RECT }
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
    } else if h.encoding == ENCODING_LAST_RECT {
        body.len() == 0 && h == last_rect()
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
    /// The number was left open: 65,535 was announced, and a marker ends the list.
    marked: bool,
    /// More rectangles may be added.
    open: bool,
}

verus! {

pub fn push16(v: u16, out: &mut Vec<u8>)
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

/// None of these is the marker.
pub open spec fn no_marker(headers: Seq<Header>) -> bool {
    forall|k: int| 0 <= k < headers.len() ==> (#[trigger] headers[k]).encoding != ENCODING_LAST_RECT
}

/// The last of these is the marker, and no other is.
pub open spec fn ends_with_marker(headers: Seq<Header>) -> bool {
    &&& headers.len() >= 1
    &&& headers.last() == last_rect()
    &&& no_marker(headers.drop_last())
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

    /// The number of rectangles was left open ([`Self::begin_open`]).
    pub closed spec fn marked_spec(&self) -> bool {
        self.marked
    }

    /// More rectangles may be added ([`Self::add`]).
    pub closed spec fn open_spec(&self) -> bool {
        self.open
    }

    pub closed spec fn wf(&self) -> bool {
        &&& self.at <= self.headers@.len()
        &&& !self.marked ==> self.headers@.len() <= u16::MAX && !self.open
        &&& self.open ==> self.marked && no_marker(self.headers@)
        &&& self.marked && !self.open ==> ends_with_marker(self.headers@)
    }

    /// U-1, if the number was left open: once the list is closed, it ends with the
    /// marker and has no other.
    pub proof fn lemma_closed(&self)
        requires
            self.wf(),
            self.marked_spec(),
            !self.open_spec(),
        ensures
            ends_with_marker(self.headers_spec()),
    {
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
        Some(Running { headers, at: 0, marked: false, open: false })
    }

    /// U-1 for a client that takes LastRect: begins an update whose rectangles are
    /// not all known yet. Appends the header of the message, which announces 65,535,
    /// as the extension asks. `None` if one of `headers` is the marker itself; then
    /// nothing is written.
    ///
    /// Only for a client that has passed the handshake (H-3). That it takes
    /// LastRect is for the caller to know.
    pub fn begin_open(
        auth: &crate::handshake::Authenticated,
        headers: Vec<Header>,
        out: &mut Vec<u8>,
    ) -> (r: Option<Self>)
        ensures
            r is Some <==> no_marker(headers@),
            r matches Some(u) ==> {
                &&& u.wf()
                &&& u.headers_spec() == headers@
                &&& u.at_spec() == 0
                &&& u.marked_spec()
                &&& u.open_spec()
                &&& final(out)@ == old(out)@ + seq![0u8, 0u8, 0xffu8, 0xffu8]
            },
            r is None ==> final(out)@ == old(out)@,
    {
        let _ = auth;
        let mut i: usize = 0;
        while i < headers.len()
            invariant
                i <= headers@.len(),
                forall|k: int| 0 <= k < i ==> (#[trigger] headers@[k]).encoding != ENCODING_LAST_RECT,
            decreases headers@.len() - i,
        {
            if headers[i].encoding == ENCODING_LAST_RECT {
                return None;
            }
            i += 1;
        }
        out.push(0);
        out.push(0);
        out.push(0xff);
        out.push(0xff);
        proof {
            assert(out@ =~= old(out)@ + seq![0u8, 0u8, 0xffu8, 0xffu8]);
        }
        Some(Running { headers, at: 0, marked: true, open: true })
    }

    /// Whether the number of rectangles was left open.
    pub fn marked(&self) -> (r: bool)
        ensures
            r == self.marked_spec(),
    {
        self.marked
    }

    /// One more rectangle of an update whose number was left open. `false`, and
    /// nothing changes, if the list is closed or `h` is the marker.
    pub fn add(&mut self, h: Header) -> (r: bool)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).at_spec() == old(self).at_spec(),
            final(self).marked_spec() == old(self).marked_spec(),
            final(self).open_spec() == old(self).open_spec(),
            r <==> old(self).open_spec() && h.encoding != ENCODING_LAST_RECT,
            r ==> final(self).headers_spec() == old(self).headers_spec().push(h),
            !r ==> final(self).headers_spec() == old(self).headers_spec(),
    {
        if !self.open || h.encoding == ENCODING_LAST_RECT {
            return false;
        }
        self.headers.push(h);
        true
    }

    /// U-1: closes a list whose number was left open, with the marker as its last
    /// rectangle. `false`, and nothing changes, if it is closed already or was never
    /// open.
    pub fn close(&mut self) -> (r: bool)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).at_spec() == old(self).at_spec(),
            final(self).marked_spec() == old(self).marked_spec(),
            !final(self).open_spec(),
            r <==> old(self).open_spec(),
            r ==> final(self).headers_spec() == old(self).headers_spec().push(last_rect()),
            !r ==> final(self).headers_spec() == old(self).headers_spec(),
    {
        if !self.open {
            return false;
        }
        self.headers.push(
            Header { x: 0, y: 0, width: 0, height: 0, encoding: ENCODING_LAST_RECT },
        );
        self.open = false;
        true
    }

    /// U-1: the next rectangle to write; each one comes once, in order. `None` when
    /// as many have come as were announced.
    pub fn next_header(&mut self) -> (r: Option<Header>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).headers_spec() == old(self).headers_spec(),
            final(self).marked_spec() == old(self).marked_spec(),
            final(self).open_spec() == old(self).open_spec(),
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
    fn a_header_has_its_twelve_bytes() {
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
