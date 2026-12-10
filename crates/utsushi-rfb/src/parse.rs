//! The client-message parser (P1 instruction 3.2): properties P-1 to P-4.
//!
//! P-1 (no panic, no overflow, for any input and config) has no clause of its
//! own: `parse_client_message` has no `requires`, and Verus proves the absence
//! of panics, arithmetic overflow, out-of-bounds indexing and non-termination
//! for every call.

use vstd::prelude::*;

use crate::handshake::Authenticated;
use crate::messages::*;

verus! {

/// Which optional messages the parser accepts. Outside tests it can only be
/// made from an [`Authenticated`] value, so no client byte reaches the parser
/// before the handshake has succeeded (H-1).
pub struct ParserConfig {
    extended_key_event: bool,
}

impl ParserConfig {
    /// True if the server has acknowledged the QEMU Extended Key Event
    /// pseudo-encoding, so that message type 255 is accepted.
    pub closed spec fn extended_key_event(&self) -> bool {
        self.extended_key_event
    }

    /// The configuration after the handshake: type 255 is not accepted yet.
    pub fn new(auth: &Authenticated) -> (config: Self)
        ensures
            !config.extended_key_event(),
    {
        let _ = auth;
        Self { extended_key_event: false }
    }

    /// Accept type 255 from now on.
    pub fn enable_extended_key_event(&mut self)
        ensures
            final(self).extended_key_event(),
    {
        self.extended_key_event = true;
    }

    pub fn extended_key_event_enabled(&self) -> (enabled: bool)
        ensures
            enabled == self.extended_key_event(),
    {
        self.extended_key_event
    }
}

/// Message types the configuration accepts.
pub open spec fn type_enabled(message_type: u8, config: ParserConfig) -> bool {
    ||| message_type == 0
    ||| message_type == 2
    ||| message_type == 3
    ||| message_type == 4
    ||| message_type == 5
    ||| message_type == 6
    ||| (message_type == 255 && config.extended_key_event())
}

/// `m` may be returned under `config`: its type is enabled and it is within
/// the limits.
pub open spec fn message_allowed(m: ClientMessage, config: ParserConfig) -> bool {
    &&& within_limits(m)
    &&& (m is ExtendedKeyEvent ==> config.extended_key_event())
}

/// Why a message was refused. The connection is closed in every case.
#[derive(Debug, PartialEq, Eq)]
pub enum InvalidReason {
    UnknownType(u8),
    UnknownQemuSubtype(u8),
    TooManyEncodings(u16),
    CutTextTooLong(u32),
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseResult {
    /// The buffer holds the start of a message; call again with at least this
    /// many bytes.
    NeedMore(usize),
    /// A message and the number of bytes it took from the start of the buffer.
    Message(ClientMessage, usize),
    Invalid(InvalidReason),
}

/// Parses the message at the start of `buf`. The caller keeps the bytes it
/// has received and calls again.
pub fn parse_client_message(buf: &[u8], config: &ParserConfig) -> (r: ParseResult)
    ensures
        match r {
            // P-2, and P-4 for messages that are returned.
            ParseResult::Message(m, n) => {
                &&& 1 <= n <= buf.len()
                &&& encodes(m, buf@.subrange(0, n as int))
                &&& message_allowed(m, *config)
            },
            // P-3
            ParseResult::NeedMore(k) => buf.len() < k <= MAX_CLIENT_MESSAGE,
            ParseResult::Invalid(_) => true,
        },
        // P-4: types not enabled, unknown QEMU sub-types and lengths over the
        // limits give Invalid as soon as the bytes that show them are present.
        buf.len() >= 1 && !type_enabled(buf[0], *config) ==> r is Invalid,
        buf.len() >= 2 && buf[0] == 255 && buf[1] != 0 ==> r is Invalid,
        buf.len() >= 4 && buf[0] == 2 && be_u16(buf@, 2) > MAX_ENCODINGS ==> r is Invalid,
        buf.len() >= 8 && buf[0] == 6 && be_u32(buf@, 4) > MAX_CUT_TEXT ==> r is Invalid,
{
    if buf.is_empty() {
        return ParseResult::NeedMore(1);
    }
    let message_type = buf[0];
    if message_type == 0 {
        if buf.len() < 20 {
            return ParseResult::NeedMore(20);
        }
        let f = read_pixel_format(buf, 4);
        proof {
            lemma_prefix_bytes(buf@, 20);
        }
        ParseResult::Message(ClientMessage::SetPixelFormat(f), 20)
    } else if message_type == 2 {
        if buf.len() < 4 {
            return ParseResult::NeedMore(4);
        }
        let count = read_u16(buf, 2);
        if count as usize > MAX_ENCODINGS {
            return ParseResult::Invalid(InvalidReason::TooManyEncodings(count));
        }
        let total = 4 + 4 * count as usize;
        if buf.len() < total {
            return ParseResult::NeedMore(total);
        }
        let mut encodings: Vec<i32> = Vec::new();
        let mut j: usize = 0;
        while j < count as usize
            invariant
                j <= count as usize <= MAX_ENCODINGS,
                total == 4 + 4 * count as usize,
                total <= buf.len(),
                encodings@.len() == j,
                forall|i: int| 0 <= i < j ==> #[trigger] encodings@[i] as int == be_i32(buf@, 4 + 4 * i),
            decreases count as usize - j,
        {
            encodings.push(read_i32(buf, 4 + 4 * j));
            j += 1;
        }
        proof {
            lemma_prefix_bytes(buf@, total as int);
            let b = buf@.subrange(0, total as int);
            assert forall|i: int| 0 <= i < encodings@.len() implies #[trigger] encodings@[i] as int
                == be_i32(b, 4 + 4 * i) by {
                lemma_prefix_i32(buf@, total as int, 4 + 4 * i);
            }
        }
        ParseResult::Message(ClientMessage::SetEncodings(encodings), total)
    } else if message_type == 3 {
        if buf.len() < 10 {
            return ParseResult::NeedMore(10);
        }
        proof {
            lemma_prefix_bytes(buf@, 10);
        }
        ParseResult::Message(
            ClientMessage::FramebufferUpdateRequest {
                incremental: buf[1] != 0,
                x: read_u16(buf, 2),
                y: read_u16(buf, 4),
                width: read_u16(buf, 6),
                height: read_u16(buf, 8),
            },
            10,
        )
    } else if message_type == 4 {
        if buf.len() < 8 {
            return ParseResult::NeedMore(8);
        }
        proof {
            lemma_prefix_bytes(buf@, 8);
        }
        ParseResult::Message(ClientMessage::KeyEvent { down: buf[1] != 0, keysym: read_u32(buf, 4) }, 8)
    } else if message_type == 5 {
        if buf.len() < 6 {
            return ParseResult::NeedMore(6);
        }
        proof {
            lemma_prefix_bytes(buf@, 6);
        }
        ParseResult::Message(
            ClientMessage::PointerEvent { button_mask: buf[1], x: read_u16(buf, 2), y: read_u16(buf, 4) },
            6,
        )
    } else if message_type == 6 {
        if buf.len() < 8 {
            return ParseResult::NeedMore(8);
        }
        let length = read_u32(buf, 4);
        if length as usize > MAX_CUT_TEXT {
            return ParseResult::Invalid(InvalidReason::CutTextTooLong(length));
        }
        let total = 8 + length as usize;
        if buf.len() < total {
            return ParseResult::NeedMore(total);
        }
        let mut text: Vec<u8> = Vec::new();
        text.extend_from_slice(&buf[8..total]);
        proof {
            lemma_prefix_bytes(buf@, total as int);
            let b = buf@.subrange(0, total as int);
            assert forall|i: int| 0 <= i < text@.len() implies #[trigger] text@[i] == b.subrange(
                8,
                total as int,
            )[i] by {
                assert(cloned(buf@[8 + i], text@[i]));
            }
            assert(text@ =~= b.subrange(8, b.len() as int));
        }
        ParseResult::Message(ClientMessage::ClientCutText(text), total)
    } else if message_type == 255 && config.extended_key_event {
        if buf.len() < 2 {
            return ParseResult::NeedMore(2);
        }
        if buf[1] != 0 {
            return ParseResult::Invalid(InvalidReason::UnknownQemuSubtype(buf[1]));
        }
        if buf.len() < 12 {
            return ParseResult::NeedMore(12);
        }
        proof {
            lemma_prefix_bytes(buf@, 12);
        }
        ParseResult::Message(
            ClientMessage::ExtendedKeyEvent {
                down: read_u16(buf, 2) != 0,
                keysym: read_u32(buf, 4),
                keycode: read_u32(buf, 8),
            },
            12,
        )
    } else {
        ParseResult::Invalid(InvalidReason::UnknownType(message_type))
    }
}

/// The prefix of `b` of length `n` has the same multi-byte fields as `b`.
proof fn lemma_prefix_bytes(b: Seq<u8>, n: int)
    requires
        0 <= n <= b.len(),
    ensures
        forall|i: int| 0 <= i < n ==> #[trigger] b.subrange(0, n)[i] == b[i],
        forall|i: int| 0 <= i && i + 2 <= n ==> #[trigger] be_u16(b.subrange(0, n), i) == be_u16(b, i),
        forall|i: int| 0 <= i && i + 4 <= n ==> #[trigger] be_u32(b.subrange(0, n), i) == be_u32(b, i),
{
}

proof fn lemma_prefix_i32(b: Seq<u8>, n: int, i: int)
    requires
        0 <= n <= b.len(),
        0 <= i,
        i + 4 <= n,
    ensures
        be_i32(b.subrange(0, n), i) == be_i32(b, i),
{
    lemma_prefix_bytes(b, n);
}

fn read_u16(buf: &[u8], i: usize) -> (r: u16)
    requires
        i + 2 <= buf.len(),
    ensures
        r as int == be_u16(buf@, i as int),
{
    buf[i] as u16 * 0x100 + buf[i + 1] as u16
}

fn read_u32(buf: &[u8], i: usize) -> (r: u32)
    requires
        i + 4 <= buf.len(),
    ensures
        r as int == be_u32(buf@, i as int),
{
    read_u16(buf, i) as u32 * 0x1_0000 + read_u16(buf, i + 2) as u32
}

fn read_i32(buf: &[u8], i: usize) -> (r: i32)
    requires
        i + 4 <= buf.len(),
    ensures
        r as int == be_i32(buf@, i as int),
{
    let u = read_u32(buf, i);
    if u >= 0x8000_0000 {
        (u - 0x8000_0000) as i32 - 0x7fff_ffff - 1
    } else {
        u as i32
    }
}

fn read_pixel_format(buf: &[u8], i: usize) -> (f: PixelFormat)
    requires
        i + 16 <= buf.len(),
    ensures
        pixel_format_encodes(f, buf@.subrange(i as int, i + 16)),
{
    let f = PixelFormat {
        bits_per_pixel: buf[i],
        depth: buf[i + 1],
        big_endian: buf[i + 2] != 0,
        true_colour: buf[i + 3] != 0,
        red_max: read_u16(buf, i + 4),
        green_max: read_u16(buf, i + 6),
        blue_max: read_u16(buf, i + 8),
        red_shift: buf[i + 10],
        green_shift: buf[i + 11],
        blue_shift: buf[i + 12],
    };
    assert(pixel_format_encodes(f, buf@.subrange(i as int, i + 16)));
    f
}

} // verus!

/// For unit tests, property tests, Kani harnesses and fuzz targets only, which
/// have no handshake to get an [`Authenticated`] value from.
#[cfg(any(test, kani, fuzzing))]
impl ParserConfig {
    pub fn for_tests(extended_key_event: bool) -> Self {
        Self { extended_key_event }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(buf: &[u8], ext: bool) -> ParseResult {
        parse_client_message(buf, &ParserConfig::for_tests(ext))
    }

    #[test]
    fn need_more() {
        assert_eq!(parse(&[], false), ParseResult::NeedMore(1));
        assert_eq!(parse(&[0; 19], false), ParseResult::NeedMore(20));
        assert_eq!(parse(&[2, 0, 0], false), ParseResult::NeedMore(4));
        assert_eq!(
            parse(&[2, 0, 0, 3, 0, 0, 0, 0], false),
            ParseResult::NeedMore(16)
        );
        assert_eq!(parse(&[3; 9], false), ParseResult::NeedMore(10));
        assert_eq!(parse(&[4; 7], false), ParseResult::NeedMore(8));
        assert_eq!(parse(&[5; 5], false), ParseResult::NeedMore(6));
        assert_eq!(
            parse(&[6, 0, 0, 0, 0, 0, 1], false),
            ParseResult::NeedMore(8)
        );
        assert_eq!(
            parse(&[6, 0, 0, 0, 0, 0, 0, 5, b'a'], false),
            ParseResult::NeedMore(13)
        );
        assert_eq!(parse(&[255], true), ParseResult::NeedMore(2));
        assert_eq!(parse(&[255, 0, 0], true), ParseResult::NeedMore(12));
    }

    #[test]
    fn invalid() {
        for t in [1u8, 7, 8, 150, 248, 250, 254] {
            assert_eq!(
                parse(&[t], true),
                ParseResult::Invalid(InvalidReason::UnknownType(t))
            );
        }
        assert_eq!(
            parse(&[255], false),
            ParseResult::Invalid(InvalidReason::UnknownType(255))
        );
        assert_eq!(
            parse(&[255, 1], true),
            ParseResult::Invalid(InvalidReason::UnknownQemuSubtype(1))
        );
        assert_eq!(
            parse(&[2, 0, 0x04, 0x01], false),
            ParseResult::Invalid(InvalidReason::TooManyEncodings(1025))
        );
        assert_eq!(
            parse(&[6, 0, 0, 0, 0, 0x10, 0, 1], false),
            ParseResult::Invalid(InvalidReason::CutTextTooLong(0x10_0001))
        );
        assert_eq!(
            parse(&[6, 0, 0, 0, 0x80, 0, 0, 4], false),
            ParseResult::Invalid(InvalidReason::CutTextTooLong(0x8000_0004))
        );
    }

    #[test]
    fn limits_accepted() {
        let mut buf = vec![2, 0, 0x04, 0x00];
        buf.extend(std::iter::repeat_n([0xff, 0xff, 0xff, 0x21], 1024).flatten());
        match parse(&buf, false) {
            ParseResult::Message(ClientMessage::SetEncodings(e), n) => {
                assert_eq!(n, 4 + 4096);
                assert_eq!(e.len(), 1024);
                assert!(e.iter().all(|&x| x == ENCODING_DESKTOP_SIZE));
            }
            other => panic!("{other:?}"),
        }
        let mut buf = vec![6, 0, 0, 0, 0, 0x10, 0, 0];
        buf.resize(8 + MAX_CUT_TEXT - 1, b'x');
        assert_eq!(
            parse(&buf, false),
            ParseResult::NeedMore(MAX_CLIENT_MESSAGE)
        );
        buf.push(b'y');
        match parse(&buf, false) {
            ParseResult::Message(ClientMessage::ClientCutText(t), n) => {
                assert_eq!(n, MAX_CLIENT_MESSAGE);
                assert_eq!(t.len(), MAX_CUT_TEXT);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn padding_and_flags() {
        assert_eq!(
            parse(&[4, 7, 0xaa, 0xbb, 0, 0, 0xff, 0x0d], false),
            ParseResult::Message(
                ClientMessage::KeyEvent {
                    down: true,
                    keysym: 0xff0d
                },
                8
            )
        );
        assert_eq!(
            parse(&[255, 0, 0x01, 0x00, 0, 0, 0, 0x61, 0, 0, 0, 0x1e], true),
            ParseResult::Message(
                ClientMessage::ExtendedKeyEvent {
                    down: true,
                    keysym: 0x61,
                    keycode: 0x1e
                },
                12
            )
        );
        assert_eq!(
            parse(&[2, 0xee, 0, 2, 0, 0, 0, 0, 0xff, 0xff, 0xfe, 0xfe], false),
            ParseResult::Message(ClientMessage::SetEncodings(vec![0, -258]), 12)
        );
    }
}
