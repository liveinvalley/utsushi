//! Server side of the RFB handshake with VNC Authentication (RFC 6143 §7.1 and
//! §7.2.2; P1 instruction 3.1): properties H-1, H-2 and H-3.
//!
//! The state machine does no I/O. The caller sends `output`, removes
//! `consumed` bytes from its input buffer and calls [`Handshake::step`] again
//! when more bytes arrive. The challenge comes in as a value; the caller takes
//! it from the OS random generator and applies the failed-authentication delay
//! (`crate::failure`) before it starts the handshake.
//!
//! The other security type, `X509Plain`, is in [`x509plain`].

mod authenticated;
pub mod x509plain;

use vstd::prelude::*;

use crate::messages::append;

pub use authenticated::Authenticated;

// ---- Protocol versions ------------------------------------------------------

/// A protocol version the server speaks.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    V3_3,
    V3_7,
    V3_8,
}

verus! {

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

/// H-4: `received` is the client's handshake up to and including a wrong
/// response: ProtocolVersion, (security type 2 in 3.7 and 3.8), then 16 bytes
/// that are not the correct response.
pub open spec fn client_transcript_failed(
    received: Seq<u8>,
    password: Seq<u8>,
    challenge: Seq<u8>,
) -> bool {
    ||| {
        &&& received.len() == 28
        &&& client_version(received.subrange(0, 12)) == Some(Version::V3_3)
        &&& received.subrange(12, 28) != expected_response(password, challenge)
    }
    ||| {
        &&& received.len() == 29
        &&& client_version(received.subrange(0, 12)) is Some
        &&& client_version(received.subrange(0, 12)) != Some(Version::V3_3)
        &&& received[12] == 2
        &&& received.subrange(13, 29) != expected_response(password, challenge)
    }
}

} // verus!

/// The most client bytes a handshake consumes: ProtocolVersion (12), security
/// type (1), response (16), ClientInit (1).
#[verus_verify]
pub const MAX_HANDSHAKE_INPUT: usize = 30;

verus! {

// ---- The state machine ------------------------------------------------------

pub enum Status {
    /// Waiting for more client bytes.
    Continue,
    /// Close the connection after sending `output`. `failed_authentication`
    /// is true exactly when the client's response was read and was wrong
    /// (H-4); otherwise the client sent a version or security type the server
    /// refuses, or the handshake had already ended.
    Close { failed_authentication: bool },
    /// The handshake succeeded; ServerInit comes next. `shared` is the
    /// ClientInit flag.
    Success { auth: Authenticated, shared: bool },
}

} // verus!

#[verus_verify]
pub struct Step {
    /// Bytes taken from the start of the input.
    pub consumed: usize,
    /// Bytes to send to the client.
    pub output: Vec<u8>,
    pub status: Status,
}

verus! {

/// Where the handshake is; private.
enum Phase {
    /// Waiting for the client's ProtocolVersion.
    Version,
    /// 3.7 or 3.8: waiting for the client's choice of security type.
    SecurityType(Version),
    /// Waiting for the 16-byte response to the challenge.
    Response(Version),
    /// SecurityResult OK was sent; waiting for ClientInit.
    ClientInit(Version),
    /// Closed or succeeded; nothing more is consumed or sent.
    Done,
}

} // verus!

#[verus_verify]
pub struct Handshake {
    key: [u8; 8],
    challenge: [u8; 16],
    phase: Phase,
    // Read by the proofs only.
    #[allow(dead_code)]
    password: Ghost<Seq<u8>>,
    received: Ghost<Seq<u8>>,
    sent: Ghost<Seq<u8>>,
}

verus! {

/// The client bytes before the response: ProtocolVersion, and in 3.7 and 3.8
/// the security type.
spec fn before_response_len(v: Version) -> int {
    if v == Version::V3_3 {
        12
    } else {
        13
    }
}

/// `r` is what the client sends before the response, for version `v`.
spec fn before_response(r: Seq<u8>, v: Version) -> bool {
    &&& r.len() == before_response_len(v)
    &&& client_version(r.subrange(0, 12)) == Some(v)
    &&& v != Version::V3_3 ==> r[12] == 2
}

proof fn lemma_prefix_of_concat(a: Seq<u8>, b: Seq<u8>)
    ensures
        is_prefix(a, a + b),
{
    assert(a =~= (a + b).subrange(0, a.len() as int));
}

proof fn lemma_prefix_trans(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
    requires
        is_prefix(a, b),
        is_prefix(b, c),
    ensures
        is_prefix(a, c),
{
    assert(a =~= c.subrange(0, a.len() as int));
}

/// Every stage of a transcript is a prefix of it.
proof fn lemma_transcript_prefixes(v: Version, challenge: Seq<u8>, success: bool)
    ensures
        is_prefix(server_version(), server_transcript(v, challenge, success)),
        is_prefix(server_version() + security_types(v), server_transcript(v, challenge, success)),
        is_prefix(
            server_version() + security_types(v) + challenge,
            server_transcript(v, challenge, success),
        ),
        is_prefix(server_transcript(v, challenge, success), server_transcript(v, challenge, success)),
{
    let a = server_version();
    let b = a + security_types(v);
    let c = b + challenge;
    let t = server_transcript(v, challenge, success);
    lemma_prefix_of_concat(a, security_types(v));
    lemma_prefix_of_concat(b, challenge);
    lemma_prefix_of_concat(c, if success { security_result_ok() } else { security_result_failed(v) });
    lemma_prefix_trans(b, c, t);
    lemma_prefix_trans(a, b, t);
    assert(t =~= t.subrange(0, t.len() as int));
}

/// `(d | (x ^ y)) == 0` exactly when `d == 0` and `x == y`.
proof fn lemma_or_xor_zero(d: u8, x: u8, y: u8)
    ensures
        ((d | (x ^ y)) == 0) == (d == 0 && x == y),
{
    assert(((d | (x ^ y)) == 0) == (d == 0 && x == y)) by (bit_vector);
}

/// Compares two byte strings of equal length in time that depends only on the
/// length.
fn constant_time_eq(a: &[u8], b: &[u8]) -> (r: bool)
    requires
        a.len() == b.len(),
    ensures
        r == (a@ == b@),
{
    let mut diff: u8 = 0;
    let mut i: usize = 0;
    while i < a.len()
        invariant
            i <= a.len() == b.len(),
            (diff == 0) == (forall|k: int| 0 <= k < i ==> a@[k] == b@[k]),
        decreases a.len() - i,
    {
        proof {
            lemma_or_xor_zero(diff, a[i as int], b[i as int]);
        }
        diff |= a[i] ^ b[i];
        i += 1;
    }
    proof {
        if diff == 0 {
            assert(a@ =~= b@);
        }
    }
    diff == 0
}

} // verus!

#[verus_spec(r =>
    ensures
        r == reverse_bits(b),
)]
fn reverse_bits_exec(b: u8) -> u8 {
    ((b & 0x01) << 7u8)
        | ((b & 0x02) << 5u8)
        | ((b & 0x04) << 3u8)
        | ((b & 0x08) << 1u8)
        | ((b & 0x10) >> 1u8)
        | ((b & 0x20) >> 3u8)
        | ((b & 0x40) >> 5u8)
        | ((b & 0x80) >> 7u8)
}

verus! {

fn vnc_key_exec(password: &[u8]) -> (k: [u8; 8])
    ensures
        k@ == vnc_key(password@),
{
    let mut k = [0u8; 8];
    let mut i: usize = 0;
    while i < 8
        invariant
            i <= 8,
            forall|j: int|
                0 <= j < i ==> #[trigger] k@[j] == (if j < password@.len() {
                    reverse_bits(password@[j])
                } else {
                    0u8
                }),
            forall|j: int| i <= j < 8 ==> #[trigger] k@[j] == 0u8,
        decreases 8 - i,
    {
        if i < password.len() {
            k[i] = reverse_bits_exec(password[i]);
        }
        i += 1;
    }
    assert(k@ =~= vnc_key(password@));
    k
}

/// Appends SecurityResult failed.
fn append_failure(out: &mut Vec<u8>, v: Version)
    ensures
        final(out)@ == old(out)@ + security_result_failed(v),
{
    let failed: [u8; 4] = [0, 0, 0, 1];
    append(out, &failed);
    if let Version::V3_8 = v {
        let reason: [u8; 25] = [
            0, 0, 0, 21, 0x61, 0x75, 0x74, 0x68, 0x65, 0x6e, 0x74, 0x69, 0x63, 0x61, 0x74, 0x69,
            0x6f, 0x6e, 0x20, 0x66, 0x61, 0x69, 0x6c, 0x65, 0x64,
        ];
        append(out, &reason);
    }
    assert(out@ =~= old(out)@ + security_result_failed(v));
}

/// The version for the 12 bytes at `input[at..]`.
// `vstd` has no specification of `RangeInclusive::contains`.
#[allow(clippy::manual_range_contains)]
fn read_version(input: &[u8], at: usize) -> (r: Option<Version>)
    requires
        at + 12 <= input.len(),
    ensures
        r == client_version(input@.subrange(at as int, at + 12)),
{
    let ghost b = input@.subrange(at as int, at + 12);
    let prefix: [u8; 8] = [0x52, 0x46, 0x42, 0x20, 0x30, 0x30, 0x33, 0x2e];
    let mut i: usize = 0;
    while i < 8
        invariant
            i <= 8,
            at + 12 <= input.len(),
            b == input@.subrange(at as int, at + 12),
            prefix@ == seq![0x52u8, 0x46, 0x42, 0x20, 0x30, 0x30, 0x33, 0x2e],
            forall|j: int| 0 <= j < i ==> #[trigger] b[j] == prefix@[j],
        decreases 8 - i,
    {
        if input[at + i] != prefix[i] {
            assert(b.subrange(0, 8)[i as int] != prefix@[i as int]);
            return None;
        }
        i += 1;
    }
    assert(b.subrange(0, 8) =~= prefix@);
    let d0 = input[at + 8];
    let d1 = input[at + 9];
    let d2 = input[at + 10];
    if !(0x30 <= d0 && d0 <= 0x39 && 0x30 <= d1 && d1 <= 0x39 && 0x30 <= d2 && d2 <= 0x39
        && input[at + 11] == 0x0a) {
        return None;
    }
    let minor: u32 = (d0 - 0x30) as u32 * 100 + (d1 - 0x30) as u32 * 10 + (d2 - 0x30) as u32;
    if minor == 3 || minor == 5 {
        Some(Version::V3_3)
    } else if minor == 7 {
        Some(Version::V3_7)
    } else if minor >= 8 {
        Some(Version::V3_8)
    } else {
        None
    }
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

    /// The handshake has closed or succeeded; it consumes and sends nothing
    /// more.
    pub closed spec fn is_done(&self) -> bool {
        self.phase is Done
    }

    /// Internal consistency; not part of the specification.
    pub closed spec fn wf(&self) -> bool {
        &&& self.key@ == vnc_key(self.password@)
        &&& server_output_allowed(self.sent@, self.challenge@)
        &&& self.received@.len() <= MAX_HANDSHAKE_INPUT
        &&& match self.phase {
            Phase::Version => {
                &&& self.received@ == Seq::<u8>::empty()
                &&& self.sent@ == server_version()
            },
            Phase::SecurityType(v) => {
                &&& v != Version::V3_3
                &&& self.received@.len() == 12
                &&& client_version(self.received@.subrange(0, 12)) == Some(v)
                &&& self.sent@ == server_version() + security_types(v)
            },
            Phase::Response(v) => {
                &&& before_response(self.received@, v)
                &&& self.sent@ == server_version() + security_types(v) + self.challenge@
            },
            Phase::ClientInit(v) => {
                let n = before_response_len(v);
                &&& self.received@.len() == n + 16
                &&& before_response(self.received@.subrange(0, n), v)
                &&& self.received@.subrange(n, n + 16) == expected_response(
                    self.password@,
                    self.challenge@,
                )
                &&& self.sent@ == server_transcript(v, self.challenge@, true)
            },
            Phase::Done => true,
        }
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
        let version: [u8; 12] = [0x52, 0x46, 0x42, 0x20, 0x30, 0x30, 0x33, 0x2e, 0x30, 0x30, 0x38, 0x0a];
        let mut out: Vec<u8> = Vec::new();
        append(&mut out, &version);
        assert(out@ =~= server_version());
        proof {
            lemma_transcript_prefixes(Version::V3_3, challenge@, true);
        }
        let h = Handshake {
            key: vnc_key_exec(password),
            challenge,
            phase: Phase::Version,
            password: Ghost(password@),
            received: Ghost(Seq::empty()),
            sent: Ghost(out@),
        };
        (h, out)
    }

    /// Takes `n` bytes of `input` from `at` into the received transcript.
    fn take(&mut self, Ghost(input): Ghost<Seq<u8>>, Ghost(at): Ghost<int>, Ghost(n): Ghost<int>)
        requires
            0 <= at,
            0 <= n,
            at + n <= input.len(),
        ensures
            final(self).received@ == old(self).received@ + input.subrange(at, at + n),
            final(self).key == old(self).key,
            final(self).challenge == old(self).challenge,
            final(self).phase == old(self).phase,
            final(self).password == old(self).password,
            final(self).sent == old(self).sent,
    {
        self.received = Ghost(self.received@ + input.subrange(at, at + n));
    }

    /// Advances from the ProtocolVersion phase.
    fn on_version(&mut self, input: &[u8], at: usize) -> (r: Advance)
        requires
            old(self).wf(),
            old(self).phase is Version,
            at <= input.len(),
        ensures
            advanced(*old(self), *final(self), input@, at as int, r),
    {
        let ghost ch = self.challenge@;
        let mut output: Vec<u8> = Vec::new();
        if input.len() - at < 12 {
            assert(input@.subrange(at as int, at as int) =~= Seq::<u8>::empty());
            assert(self.received@ =~= self.received@ + Seq::<u8>::empty());
            assert(self.sent@ =~= self.sent@ + output@);
            return Advance { consumed: 0, output, status: None };
        }
        let version = read_version(input, at);
        self.take(Ghost(input@), Ghost(at as int), Ghost(12));
        assert(self.received@ =~= input@.subrange(at as int, at + 12));
        assert(self.received@.subrange(0, 12) =~= input@.subrange(at as int, at + 12));
        match version {
            None => {
                self.phase = Phase::Done;
                assert(self.sent@ =~= old(self).sent@ + output@);
                Advance {
                    consumed: 12,
                    output,
                    status: Some(Status::Close { failed_authentication: false }),
                }
            },
            Some(Version::V3_3) => {
                let types: [u8; 4] = [0, 0, 0, 2];
                append(&mut output, &types);
                append(&mut output, &self.challenge);
                assert(output@ =~= security_types(Version::V3_3) + ch);
                self.sent = Ghost(self.sent@ + output@);
                assert(self.sent@ =~= server_version() + security_types(Version::V3_3) + ch);
                self.phase = Phase::Response(Version::V3_3);
                proof {
                    lemma_transcript_prefixes(Version::V3_3, ch, true);
                }
                Advance { consumed: 12, output, status: None }
            },
            Some(v) => {
                let types: [u8; 2] = [1, 2];
                append(&mut output, &types);
                assert(output@ =~= security_types(v));
                self.sent = Ghost(self.sent@ + output@);
                self.phase = Phase::SecurityType(v);
                proof {
                    lemma_transcript_prefixes(v, ch, true);
                }
                Advance { consumed: 12, output, status: None }
            },
        }
    }

    /// Advances from the security-type phase (3.7 and 3.8).
    fn on_security_type(&mut self, input: &[u8], at: usize, v: Version) -> (r: Advance)
        requires
            old(self).wf(),
            old(self).phase == Phase::SecurityType(v),
            at <= input.len(),
        ensures
            advanced(*old(self), *final(self), input@, at as int, r),
    {
        let ghost ch = self.challenge@;
        let mut output: Vec<u8> = Vec::new();
        if input.len() - at < 1 {
            assert(input@.subrange(at as int, at as int) =~= Seq::<u8>::empty());
            assert(self.received@ =~= self.received@ + Seq::<u8>::empty());
            assert(self.sent@ =~= self.sent@ + output@);
            return Advance { consumed: 0, output, status: None };
        }
        let choice = input[at];
        self.take(Ghost(input@), Ghost(at as int), Ghost(1));
        if choice != 2 {
            self.phase = Phase::Done;
            assert(self.sent@ =~= old(self).sent@ + output@);
            return Advance {
                consumed: 1,
                output,
                status: Some(Status::Close { failed_authentication: false }),
            };
        }
        append(&mut output, &self.challenge);
        self.sent = Ghost(self.sent@ + ch);
        assert(self.sent@ =~= old(self).sent@ + output@);
        self.phase = Phase::Response(v);
        proof {
            lemma_transcript_prefixes(v, ch, true);
            assert(self.received@.subrange(0, 12) =~= old(self).received@.subrange(0, 12));
        }
        Advance { consumed: 1, output, status: None }
    }

    /// Advances from the response phase.
    fn on_response(&mut self, input: &[u8], at: usize, v: Version) -> (r: Advance)
        requires
            old(self).wf(),
            old(self).phase == Phase::Response(v),
            at <= input.len(),
        ensures
            advanced(*old(self), *final(self), input@, at as int, r),
    {
        let ghost ch = self.challenge@;
        let mut output: Vec<u8> = Vec::new();
        if input.len() - at < 16 {
            assert(input@.subrange(at as int, at as int) =~= Seq::<u8>::empty());
            assert(self.received@ =~= self.received@ + Seq::<u8>::empty());
            assert(self.sent@ =~= self.sent@ + output@);
            return Advance { consumed: 0, output, status: None };
        }
        let expected = self.expected();
        let correct = constant_time_eq(&input[at..at + 16], expected.as_slice());
        self.take(Ghost(input@), Ghost(at as int), Ghost(16));
        let ghost n = before_response_len(v);
        assert(self.received@.subrange(0, n) =~= old(self).received@);
        if correct {
            let ok: [u8; 4] = [0, 0, 0, 0];
            append(&mut output, &ok);
            assert(output@ =~= security_result_ok());
            self.sent = Ghost(self.sent@ + output@);
            assert(self.received@.subrange(n, n + 16) =~= expected@);
            self.phase = Phase::ClientInit(v);
            proof {
                lemma_transcript_prefixes(v, ch, true);
            }
            Advance { consumed: 16, output, status: None }
        } else {
            append_failure(&mut output, v);
            assert(output@ =~= security_result_failed(v));
            self.sent = Ghost(self.sent@ + output@);
            self.phase = Phase::Done;
            proof {
                lemma_transcript_prefixes(v, ch, false);
                // H-4: the response just read is wrong.
                assert(self.received@.subrange(n, n + 16) =~= input@.subrange(at as int, at + 16));
                assert(self.received@.subrange(0, 12) =~= old(self).received@.subrange(0, 12));
                if n == 13 {
                    assert(self.received@[12] == old(self).received@[12]);
                }
            }
            Advance {
                consumed: 16,
                output,
                status: Some(Status::Close { failed_authentication: true }),
            }
        }
    }

    /// Advances from the ClientInit phase.
    fn on_client_init(&mut self, input: &[u8], at: usize, Ghost(v): Ghost<Version>) -> (r: Advance)
        requires
            old(self).wf(),
            old(self).phase == Phase::ClientInit(v),
            at <= input.len(),
        ensures
            advanced(*old(self), *final(self), input@, at as int, r),
    {
        let output: Vec<u8> = Vec::new();
        if input.len() - at < 1 {
            assert(input@.subrange(at as int, at as int) =~= Seq::<u8>::empty());
            assert(self.received@ =~= self.received@ + Seq::<u8>::empty());
            assert(self.sent@ =~= self.sent@ + output@);
            return Advance { consumed: 0, output, status: None };
        }
        let shared = input[at] != 0;
        self.take(Ghost(input@), Ghost(at as int), Ghost(1));
        let ghost n = before_response_len(v);
        let ghost before = old(self).received@;
        assert(self.received@.subrange(0, 12) =~= before.subrange(0, n).subrange(0, 12));
        assert(self.received@.subrange(n, n + 16) =~= before.subrange(n, n + 16));
        assert(self.sent@ =~= old(self).sent@ + output@);
        let auth = Authenticated::new(
            Ghost(self.password@),
            Ghost(self.challenge@),
            Ghost(before.subrange(n, n + 16)),
        );
        self.phase = Phase::Done;
        Advance { consumed: 1, output, status: Some(Status::Success { auth, shared }) }
    }

    /// Advances by at most one phase.
    fn advance(&mut self, input: &[u8], at: usize) -> (r: Advance)
        requires
            old(self).wf(),
            at <= input.len(),
        ensures
            advanced(*old(self), *final(self), input@, at as int, r),
    {
        match self.phase {
            Phase::Version => self.on_version(input, at),
            Phase::SecurityType(v) => self.on_security_type(input, at, v),
            Phase::Response(v) => self.on_response(input, at, v),
            // The version is used by the proof only.
            Phase::ClientInit(_v) => self.on_client_init(input, at, Ghost(_v)),
            Phase::Done => {
                let output: Vec<u8> = Vec::new();
                assert(input@.subrange(at as int, at as int) =~= Seq::<u8>::empty());
                assert(self.received@ =~= self.received@ + Seq::<u8>::empty());
                assert(self.sent@ =~= self.sent@ + output@);
                Advance {
                    consumed: 0,
                    output,
                    status: Some(Status::Close { failed_authentication: false }),
                }
            },
        }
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
            // H-4
            match r.status {
                Status::Close { failed_authentication } => {
                    &&& old(self).is_done() ==> !failed_authentication
                    &&& !old(self).is_done() ==> failed_authentication == client_transcript_failed(
                        final(self).received(),
                        final(self).password(),
                        final(self).challenge(),
                    )
                },
                _ => true,
            },
            (r.status is Continue) == !final(self).is_done(),
    {
        let mut consumed: usize = 0;
        let mut output: Vec<u8> = Vec::new();
        // A handshake has at most four client messages.
        let mut round: usize = 0;
        assert(input@.subrange(0, 0) =~= Seq::<u8>::empty());
        assert(self.received@ =~= old(self).received@ + input@.subrange(0, 0));
        assert(self.sent@ =~= old(self).sent@ + output@);
        while round < 4
            invariant
                self.wf(),
                self.password@ == old(self).password@,
                self.challenge@ == old(self).challenge@,
                consumed <= input.len(),
                self.received@ == old(self).received@ + input@.subrange(0, consumed as int),
                self.sent@ == old(self).sent@ + output@,
                (self.phase is Done) == (old(self).phase is Done),
                round > 0 ==> !(self.phase is Done),
            ensures
                !(self.phase is Done),
            decreases 4 - round,
        {
            let ghost received = self.received@;
            let ghost sent = self.sent@;
            let ghost before_output = output@;
            let a = self.advance(input, consumed);
            append(&mut output, a.output.as_slice());
            assert(input@.subrange(0, consumed + a.consumed) =~= input@.subrange(0, consumed as int)
                + input@.subrange(consumed as int, consumed + a.consumed));
            consumed += a.consumed;
            assert(self.received@ =~= old(self).received@ + input@.subrange(0, consumed as int));
            assert(self.sent@ =~= old(self).sent@ + output@);
            match a.status {
                Some(status) => {
                    return Step { consumed, output, status };
                },
                None => {
                    if a.consumed == 0 {
                        break;
                    }
                },
            }
            round += 1;
        }
        Step { consumed, output, status: Status::Continue }
    }
}

} // verus!

#[verus_verify]
impl Handshake {
    /// The correct response to the challenge.
    #[verus_spec(r =>
        requires
            self.wf(),
        ensures
            r@ == expected_response(self.password(), self.challenge()),
            r@.len() == 16,
    )]
    fn expected(&self) -> Vec<u8> {
        let c = &self.challenge;
        let first: [u8; 8] = [c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]];
        let second: [u8; 8] = [c[8], c[9], c[10], c[11], c[12], c[13], c[14], c[15]];
        proof! { assert(first@ =~= self.challenge@.subrange(0, 8)); }
        proof! { assert(second@ =~= self.challenge@.subrange(8, 16)); }
        let mut r: Vec<u8> = Vec::new();
        append(&mut r, &crate::des::des_encrypt(&self.key, &first));
        append(&mut r, &crate::des::des_encrypt(&self.key, &second));
        r
    }
}

/// The result of one phase.
#[verus_verify]
struct Advance {
    consumed: usize,
    output: Vec<u8>,
    status: Option<Status>,
}

verus! {

/// The contract of every phase: as `Handshake::step`, for the input from `at`.
spec fn advanced(before: Handshake, after: Handshake, input: Seq<u8>, at: int, r: Advance) -> bool {
    &&& after.wf()
    &&& after.password@ == before.password@
    &&& after.challenge@ == before.challenge@
    &&& at + r.consumed <= input.len()
    &&& after.received@ == before.received@ + input.subrange(at, at + r.consumed)
    &&& after.sent@ == before.sent@ + r.output@
    &&& match r.status {
        Some(Status::Success { auth, shared }) => {
            &&& client_transcript_authenticated(after.received@, after.password@, after.challenge@)
            &&& auth.password() == after.password@
            &&& auth.challenge() == after.challenge@
        },
        Some(Status::Close { failed_authentication }) => {
            &&& before.phase is Done ==> !failed_authentication
            &&& !(before.phase is Done) ==> failed_authentication == client_transcript_failed(
                after.received@,
                after.password@,
                after.challenge@,
            )
        },
        Some(Status::Continue) => false,
        None => true,
    }
    &&& (r.status is Some) == (after.phase is Done)
    &&& before.phase is Done ==> r.status is Some && r.consumed == 0
}

} // verus!

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const CHALLENGE: [u8; 16] = [
        0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe,
        0x0f,
    ];

    /// The response a client computes, written independently of the code
    /// under test: `u8::reverse_bits` for the key.
    pub(crate) fn response(password: &[u8], challenge: &[u8; 16]) -> Vec<u8> {
        let mut key = [0u8; 8];
        for (k, p) in key.iter_mut().zip(password) {
            *k = p.reverse_bits();
        }
        let mut out = Vec::new();
        for half in challenge.chunks(8) {
            out.extend(crate::des::des_encrypt(&key, half.try_into().unwrap()));
        }
        out
    }

    fn version(minor: &[u8; 3]) -> Vec<u8> {
        let mut v = b"RFB 003.".to_vec();
        v.extend_from_slice(minor);
        v.push(b'\n');
        v
    }

    /// Runs a handshake, feeding `input` in pieces of `chunk` bytes as they
    /// are consumed. Returns everything sent, the bytes consumed, and the last
    /// status.
    fn run(password: &[u8], input: &[u8], chunk: usize) -> (Vec<u8>, usize, Status) {
        let (mut h, mut sent) = Handshake::new(password, CHALLENGE);
        let mut offset = 0;
        let mut available = 0;
        loop {
            available = (available + chunk).min(input.len());
            let step = h.step(&input[offset..available]);
            sent.extend(&step.output);
            offset += step.consumed;
            match step.status {
                Status::Continue if available < input.len() => continue,
                status => return (sent, offset, status),
            }
        }
    }

    fn transcript_3_8(password: &[u8]) -> Vec<u8> {
        let mut input = version(b"008");
        input.push(2);
        input.extend(response(password, &CHALLENGE));
        input.push(1);
        input
    }

    #[test]
    fn version_3_8_success_any_chunking() {
        for chunk in [1, 5, 12, 13, 30, 100] {
            let mut input = transcript_3_8(b"secret");
            input.extend_from_slice(&[3, 1, 0, 0]); // the next message stays
            let (sent, consumed, status) = run(b"secret", &input, chunk);
            let mut expected = b"RFB 003.008\n".to_vec();
            expected.extend_from_slice(&[1, 2]);
            expected.extend_from_slice(&CHALLENGE);
            expected.extend_from_slice(&[0, 0, 0, 0]);
            assert_eq!(sent, expected, "chunk {chunk}");
            assert_eq!(consumed, 30, "chunk {chunk}");
            assert!(
                matches!(status, Status::Success { shared: true, .. }),
                "chunk {chunk}"
            );
        }
    }

    /// The response computed by OpenSSL (`openssl enc -des-ecb -nopad`, with
    /// the bit-reversed key `0e86ceceeef64e26`), not by the code under test.
    #[test]
    fn response_known_answer() {
        let challenge = *b"utsushi-fuzzing!";
        let mut input = version(b"008");
        input.push(2);
        input.extend_from_slice(&[
            0x20, 0xa7, 0x96, 0x49, 0xf5, 0x67, 0x13, 0xa4, 0x88, 0xb0, 0x3f, 0x87, 0x03, 0xd8,
            0x50, 0xe0,
        ]);
        input.push(0);
        let (mut h, _) = Handshake::new(b"password", challenge);
        assert!(matches!(h.step(&input).status, Status::Success { .. }));
    }

    #[test]
    fn version_mapping() {
        for (minor, types) in [
            (b"003", &[0u8, 0, 0, 2][..]),
            (b"005", &[0, 0, 0, 2]),
            (b"007", &[1, 2]),
            (b"008", &[1, 2]),
            (b"009", &[1, 2]),
            (b"889", &[1, 2]),
        ] {
            let (mut h, _) = Handshake::new(b"pw", CHALLENGE);
            let step = h.step(&version(minor));
            assert_eq!(step.consumed, 12);
            assert!(matches!(step.status, Status::Continue));
            assert_eq!(&step.output[..types.len()], types);
            if types.len() == 4 {
                assert_eq!(&step.output[4..], &CHALLENGE);
            } else {
                assert_eq!(step.output.len(), 2);
            }
        }
        for bad in [
            version(b"000"),
            version(b"004"),
            version(b"006"),
            b"RFB 004.000\n".to_vec(),
            b"RFB 003.00a\n".to_vec(),
            b"RFB 003.008\r".to_vec(),
            b"rfb 003.008\n".to_vec(),
        ] {
            let (mut h, _) = Handshake::new(b"pw", CHALLENGE);
            let step = h.step(&bad);
            assert!(
                matches!(
                    step.status,
                    Status::Close {
                        failed_authentication: false
                    }
                ),
                "{bad:?}"
            );
            assert!(step.output.is_empty());
        }
    }

    #[test]
    fn version_3_3_success() {
        let mut input = version(b"003");
        input.extend(response(b"pw", &CHALLENGE));
        input.push(0);
        let (sent, consumed, status) = run(b"pw", &input, 100);
        assert_eq!(consumed, 29);
        assert_eq!(&sent[12..16], &[0, 0, 0, 2]);
        assert_eq!(&sent[32..], &[0, 0, 0, 0]);
        assert!(matches!(status, Status::Success { shared: false, .. }));
    }

    #[test]
    fn wrong_password() {
        let mut input = version(b"008");
        input.push(2);
        input.extend(response(b"wrong", &CHALLENGE));
        input.push(1);
        let (sent, consumed, status) = run(b"secret", &input, 100);
        assert!(matches!(
            status,
            Status::Close {
                failed_authentication: true
            }
        ));
        assert_eq!(consumed, 29, "ClientInit is not consumed");
        let mut tail = vec![0, 0, 0, 1, 0, 0, 0, 21];
        tail.extend_from_slice(b"authentication failed");
        assert!(sent.ends_with(&tail));

        let mut input = version(b"003");
        input.extend(response(b"wrong", &CHALLENGE));
        let (sent, _, status) = run(b"secret", &input, 100);
        assert!(matches!(
            status,
            Status::Close {
                failed_authentication: true
            }
        ));
        assert!(
            sent.ends_with(
                &CHALLENGE
                    .iter()
                    .copied()
                    .chain([0, 0, 0, 1])
                    .collect::<Vec<_>>()
            )
        );
    }

    #[test]
    fn only_eight_password_bytes_count() {
        let input = transcript_3_8(b"12345678xyz");
        let (_, _, status) = run(b"12345678abc", &input, 100);
        assert!(matches!(status, Status::Success { .. }));
    }

    #[test]
    fn other_security_type_closes() {
        for t in [0u8, 1, 16, 255] {
            let mut input = version(b"008");
            input.push(t);
            let (sent, consumed, status) = run(b"pw", &input, 100);
            assert!(matches!(
                status,
                Status::Close {
                    failed_authentication: false
                }
            ));
            assert_eq!(consumed, 13);
            assert_eq!(sent.len(), 14, "no challenge after type {t}");
        }
    }

    #[test]
    fn done_stays_closed() {
        let (mut h, _) = Handshake::new(b"pw", CHALLENGE);
        assert!(matches!(
            h.step(&version(b"001")).status,
            Status::Close {
                failed_authentication: false
            }
        ));
        let step = h.step(&version(b"008"));
        assert!(matches!(
            step.status,
            Status::Close {
                failed_authentication: false
            }
        ));
        assert_eq!(step.consumed, 0);
        assert!(step.output.is_empty());
    }

    /// An `Authenticated` value for tests of other modules.
    pub(crate) fn authenticated() -> Authenticated {
        let (_, _, status) = run(b"pw", &transcript_3_8(b"pw"), 100);
        match status {
            Status::Success { auth, .. } => auth,
            _ => panic!("handshake failed"),
        }
    }

    #[test]
    fn parser_config_after_success() {
        let auth = authenticated();
        let mut config = crate::parse::ParserConfig::new(&auth);
        assert!(!config.extended_key_event_enabled());
        config.enable_extended_key_event();
        assert!(config.extended_key_event_enabled());
    }
}
