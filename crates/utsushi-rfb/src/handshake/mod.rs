//! Server side of the RFB handshake with VNC Authentication (RFC 6143 §7.1 and
//! §7.2.2; P1 instruction 3.1): properties H-1, H-2 and H-3.
//!
//! The state machine does no I/O. The caller sends `output`, removes
//! `consumed` bytes from its input buffer and calls [`Handshake::step`] again
//! when more bytes arrive. The challenge comes in as a value; the caller takes
//! it from the OS random generator and applies the failed-authentication delay
//! (`crate::failure`) before it starts the handshake.

mod authenticated;

use vstd::prelude::*;

pub use authenticated::Authenticated;

verus! {

// ---- Protocol versions ------------------------------------------------------

/// A protocol version the server speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    V3_3,
    V3_7,
    V3_8,
}

/// `RFB 003.008\n`, the server's ProtocolVersion message.
pub open spec fn server_version() -> Seq<u8> {
    seq![0x52u8, 0x46, 0x42, 0x20, 0x30, 0x30, 0x33, 0x2e, 0x30, 0x30, 0x38, 0x0a]
}

pub open spec fn is_digit(c: u8) -> bool {
    0x30 <= c <= 0x39
}

/// The version the server uses for the client's 12-byte ProtocolVersion
/// message: `RFB 003.003\n` and `RFB 003.005\n` give 3.3, `RFB 003.007\n`
/// gives 3.7, `RFB 003.xxx\n` with three digits `xxx` >= 8 gives 3.8.
/// Anything else gives `None`, and the server closes the connection.
pub open spec fn client_version(b: Seq<u8>) -> Option<Version> {
    if b.len() == 12 && b.subrange(0, 8) == seq![0x52u8, 0x46, 0x42, 0x20, 0x30, 0x30, 0x33, 0x2e]
        && is_digit(b[8]) && is_digit(b[9]) && is_digit(b[10]) && b[11] == 0x0a {
        let minor = (b[8] - 0x30) * 100 + (b[9] - 0x30) * 10 + (b[10] - 0x30);
        if minor == 3 || minor == 5 {
            Some(Version::V3_3)
        } else if minor == 7 {
            Some(Version::V3_7)
        } else if minor >= 8 {
            Some(Version::V3_8)
        } else {
            None
        }
    } else {
        None
    }
}

// ---- What the server sends (H-1) --------------------------------------------

/// The security-type message: the type 2 as `u32` in 3.3; the list `[2]` in
/// 3.7 and 3.8.
pub open spec fn security_types(v: Version) -> Seq<u8> {
    match v {
        Version::V3_3 => seq![0u8, 0, 0, 2],
        _ => seq![1u8, 2],
    }
}

/// SecurityResult OK.
pub open spec fn security_result_ok() -> Seq<u8> {
    seq![0u8, 0, 0, 0]
}

/// `authentication failed`, 21 bytes.
pub open spec fn failure_reason() -> Seq<u8> {
    seq![
        0x61u8, 0x75, 0x74, 0x68, 0x65, 0x6e, 0x74, 0x69, 0x63, 0x61, 0x74, 0x69, 0x6f, 0x6e,
        0x20, 0x66, 0x61, 0x69, 0x6c, 0x65, 0x64,
    ]
}

/// SecurityResult failed; in 3.8 followed by the failure-reason message
/// (length as `u32`, then the reason).
pub open spec fn security_result_failed(v: Version) -> Seq<u8> {
    match v {
        Version::V3_8 => seq![0u8, 0, 0, 1] + seq![0u8, 0, 0, 21] + failure_reason(),
        _ => seq![0u8, 0, 0, 1],
    }
}

/// Everything the server sends during a complete handshake: ProtocolVersion,
/// security types, challenge, SecurityResult (and failure reason).
pub open spec fn server_transcript(v: Version, challenge: Seq<u8>, success: bool) -> Seq<u8> {
    server_version() + security_types(v) + challenge + if success {
        security_result_ok()
    } else {
        security_result_failed(v)
    }
}

pub open spec fn is_prefix(a: Seq<u8>, b: Seq<u8>) -> bool {
    a.len() <= b.len() && a == b.subrange(0, a.len() as int)
}

/// H-1, server side: `sent` is the start of one of the six possible server
/// transcripts, so every byte belongs to a ProtocolVersion, security-type,
/// challenge, SecurityResult or failure-reason message.
pub open spec fn server_output_allowed(sent: Seq<u8>, challenge: Seq<u8>) -> bool {
    ||| is_prefix(sent, server_transcript(Version::V3_3, challenge, true))
    ||| is_prefix(sent, server_transcript(Version::V3_3, challenge, false))
    ||| is_prefix(sent, server_transcript(Version::V3_7, challenge, true))
    ||| is_prefix(sent, server_transcript(Version::V3_7, challenge, false))
    ||| is_prefix(sent, server_transcript(Version::V3_8, challenge, true))
    ||| is_prefix(sent, server_transcript(Version::V3_8, challenge, false))
}

// ---- What the client must send (H-2) ----------------------------------------

/// The byte with its bits in reverse order.
pub open spec fn reverse_bits(b: u8) -> u8 {
    ((b & 0x01) << 7u8) | ((b & 0x02) << 5u8) | ((b & 0x04) << 3u8) | ((b & 0x08) << 1u8)
        | ((b & 0x10) >> 1u8) | ((b & 0x20) >> 3u8) | ((b & 0x40) >> 5u8) | ((b & 0x80) >> 7u8)
}

/// The DES key: the first 8 bytes of the password, zero-padded, each byte
/// bit-reversed.
pub open spec fn vnc_key(password: Seq<u8>) -> Seq<u8> {
    Seq::new(8, |i: int| if i < password.len() { reverse_bits(password[i]) } else { 0u8 })
}

/// The correct response: DES-ECB of both 8-byte halves of the challenge.
pub open spec fn expected_response(password: Seq<u8>, challenge: Seq<u8>) -> Seq<u8> {
    crate::des::des_encrypt_spec(vnc_key(password), challenge.subrange(0, 8))
        + crate::des::des_encrypt_spec(vnc_key(password), challenge.subrange(8, 16))
}

/// H-2: `received` is a complete client handshake whose response is correct:
/// ProtocolVersion, (security type 2 in 3.7 and 3.8), response, ClientInit.
pub open spec fn client_transcript_authenticated(
    received: Seq<u8>,
    password: Seq<u8>,
    challenge: Seq<u8>,
) -> bool {
    ||| {
        &&& received.len() == 29
        &&& client_version(received.subrange(0, 12)) == Some(Version::V3_3)
        &&& received.subrange(12, 28) == expected_response(password, challenge)
    }
    ||| {
        &&& received.len() == 30
        &&& client_version(received.subrange(0, 12)) is Some
        &&& client_version(received.subrange(0, 12)) != Some(Version::V3_3)
        &&& received[12] == 2
        &&& received.subrange(13, 29) == expected_response(password, challenge)
    }
}

/// The most client bytes a handshake consumes: ProtocolVersion (12), security
/// type (1), response (16), ClientInit (1).
pub const MAX_HANDSHAKE_INPUT: usize = 30;

// ---- The state machine ------------------------------------------------------

pub enum Status {
    /// Waiting for more client bytes.
    Continue,
    /// Close the connection after sending `output`.
    Close,
    /// The handshake succeeded; ServerInit comes next. `shared` is the
    /// ClientInit flag.
    Success { auth: Authenticated, shared: bool },
}

pub struct Step {
    /// Bytes taken from the start of the input.
    pub consumed: usize,
    /// Bytes to send to the client.
    pub output: Vec<u8>,
    pub status: Status,
}

pub struct Handshake {
    key: [u8; 8],
    challenge: [u8; 16],
    password: Ghost<Seq<u8>>,
    received: Ghost<Seq<u8>>,
    sent: Ghost<Seq<u8>>,
}

impl Handshake {
    /// The password the client must know.
    pub closed spec fn password(&self) -> Seq<u8> {
        self.password@
    }

    /// The challenge.
    pub closed spec fn challenge(&self) -> Seq<u8> {
        self.challenge@
    }

    /// Every client byte consumed so far.
    pub closed spec fn received(&self) -> Seq<u8> {
        self.received@
    }

    /// Every byte the server has been told to send so far.
    pub closed spec fn sent(&self) -> Seq<u8> {
        self.sent@
    }

    /// Internal consistency; not part of the specification.
    pub closed spec fn wf(&self) -> bool {
        true
    }

    /// Starts a handshake. The returned bytes are the server's ProtocolVersion.
    pub fn new(password: &[u8], challenge: [u8; 16]) -> (r: (Handshake, Vec<u8>))
        ensures
            r.0.wf(),
            r.0.password() == password@,
            r.0.challenge() == challenge@,
            r.0.received() == Seq::<u8>::empty(),
            r.0.sent() == r.1@,
            r.1@ == server_version(),
    {
        unimplemented!()
    }

    /// Processes client bytes.
    pub fn step(&mut self, input: &[u8]) -> (r: Step)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).password() == old(self).password(),
            final(self).challenge() == old(self).challenge(),
            r.consumed <= input.len(),
            final(self).received() == old(self).received() + input@.subrange(0, r.consumed as int),
            final(self).sent() == old(self).sent() + r.output@,
            // H-1
            server_output_allowed(final(self).sent(), final(self).challenge()),
            final(self).received().len() <= MAX_HANDSHAKE_INPUT,
            // H-2
            match r.status {
                Status::Success { auth, shared } => {
                    &&& client_transcript_authenticated(
                        final(self).received(),
                        final(self).password(),
                        final(self).challenge(),
                    )
                    &&& auth.password() == final(self).password()
                    &&& auth.challenge() == final(self).challenge()
                },
                _ => true,
            },
    {
        unimplemented!()
    }
}

} // verus!
