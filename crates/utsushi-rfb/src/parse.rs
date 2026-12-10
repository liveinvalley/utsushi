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
        unimplemented!()
    }

    /// Accept type 255 from now on.
    pub fn enable_extended_key_event(&mut self)
        ensures
            final(self).extended_key_event(),
    {
        unimplemented!()
    }

    pub fn extended_key_event_enabled(&self) -> (enabled: bool)
        ensures
            enabled == self.extended_key_event(),
    {
        unimplemented!()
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
    unimplemented!()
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
