//! The handshake with the VeNCrypt security type `X509Plain`: a TLS connection
//! with the server's certificate, and in it a user name and a password
//! (ADR-022): properties V-1 to V-3.
//!
//! Two state machines, with the TLS handshake between them. [`Opening`] is what
//! goes in clear text; it ends with [`OpeningStatus::StartTls`]. [`Plain`] is
//! what follows inside TLS. As in the parent module, neither does any I/O, and
//! TLS itself is the caller's.

use vstd::prelude::*;

use super::*;
#[allow(unused_imports)] // `be_u32` is a `spec fn`.
use crate::messages::*;
use crate::parse::read_u32;

/// The longest user name and the longest password, in bytes.
#[verus_verify]
pub const MAX_CREDENTIAL: usize = 1024;

/// The most client bytes [`Opening`] consumes: ProtocolVersion (12), security
/// type (1), VeNCrypt version (2), subtype (4).
#[verus_verify]
pub const MAX_OPENING_INPUT: usize = 19;

/// The most client bytes [`Plain`] consumes: two lengths, the two texts,
/// ClientInit.
#[verus_verify]
pub const MAX_PLAIN_INPUT: usize = 8 + 2 * MAX_CREDENTIAL + 1;

verus! {

// ---- Before TLS (V-1) -------------------------------------------------------

/// Everything the server sends before TLS: ProtocolVersion; the list with the
/// one security type 19 (VeNCrypt); VeNCrypt version 0.2; "version accepted" and
/// the list with the one subtype 262 (X509Plain); "subtype accepted".
pub open spec fn server_opening() -> Seq<u8> {
    server_version() + seq![1u8, 19, 0, 2, 0, 1, 0, 0, 1, 6, 1]
}

/// What the client sends after its ProtocolVersion: security type 19, VeNCrypt
/// version 0.2, subtype 262.
pub open spec fn client_choices() -> Seq<u8> {
    seq![19u8, 0, 2, 0, 0, 1, 6]
}

/// `received` is all that a client sends before TLS, and `v` its version. The
/// protocol 3.3 has no choice of a security type, so it is refused.
pub open spec fn client_opening(received: Seq<u8>, v: Version) -> bool {
    &&& received.len() == MAX_OPENING_INPUT
    &&& client_version(received.subrange(0, 12)) == Some(v)
    &&& v != Version::V3_3
    &&& received.subrange(12, 19) == client_choices()
}

// ---- Inside TLS (V-2, V-3) --------------------------------------------------

/// `m` is a complete message with a user name and a password within the limits:
/// both lengths as `u32`, then both texts.
pub open spec fn credentials_complete(m: Seq<u8>) -> bool {
    &&& m.len() >= 8
    &&& be_u32(m, 0) <= MAX_CREDENTIAL
    &&& be_u32(m, 4) <= MAX_CREDENTIAL
    &&& m.len() == 8 + be_u32(m, 0) + be_u32(m, 4)
}

/// `m` is the message with this user name and this password.
pub open spec fn credentials_are(m: Seq<u8>, username: Seq<u8>, password: Seq<u8>) -> bool {
    &&& credentials_complete(m)
    &&& m.subrange(8, 8 + be_u32(m, 0)) == username
    &&& m.subrange(8 + be_u32(m, 0), m.len() as int) == password
}

/// V-2: `received` is the message with the right user name and password, then
/// ClientInit (1 byte).
pub open spec fn plain_authenticated(
    received: Seq<u8>,
    username: Seq<u8>,
    password: Seq<u8>,
) -> bool {
    &&& received.len() >= 1
    &&& credentials_are(received.subrange(0, received.len() - 1), username, password)
}

/// V-3: `received` is a complete message, and its user name or its password is
/// not the right one.
pub open spec fn plain_failed(received: Seq<u8>, username: Seq<u8>, password: Seq<u8>) -> bool {
    &&& credentials_complete(received)
    &&& !credentials_are(received, username, password)
}

/// V-1: what the server sends inside TLS before the handshake ends is the start
/// of one SecurityResult.
pub open spec fn plain_output_allowed(sent: Seq<u8>, v: Version) -> bool {
    ||| is_prefix(sent, security_result_ok())
    ||| is_prefix(sent, security_result_failed(v))
}

// ---- The state machine before TLS -------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpeningStatus {
    /// Waiting for more client bytes.
    Continue,
    /// Close the connection: the client sent a version or a choice that the
    /// server refuses, or the opening had already ended.
    Close,
    /// Send `output`; then TLS starts. [`Plain`] needs the version.
    StartTls(Version),
}

} // verus!

#[verus_verify]
pub struct OpeningStep {
    /// Bytes taken from the start of the input.
    pub consumed: usize,
    /// Bytes to send to the client.
    pub output: Vec<u8>,
    pub status: OpeningStatus,
}

#[verus_verify]
pub struct Opening {
    /// `None` until the client's ProtocolVersion is read.
    version: Option<Version>,
    /// How many bytes of `client_choices` have come.
    chosen: usize,
    done: bool,
    received: Ghost<Seq<u8>>,
    sent: Ghost<Seq<u8>>,
}

verus! {

/// How much of `server_opening` is sent once `chosen` bytes of the choices have
/// come.
spec fn sent_len(chosen: int) -> int {
    if chosen < 1 {
        14
    } else if chosen < 3 {
        16
    } else if chosen < 7 {
        22
    } else {
        23
    }
}

impl Opening {
    /// Every client byte consumed so far.
    pub closed spec fn received(&self) -> Seq<u8> {
        self.received@
    }

    /// Every byte the server has been told to send so far.
    pub closed spec fn sent(&self) -> Seq<u8> {
        self.sent@
    }

    pub closed spec fn is_done(&self) -> bool {
        self.done
    }

    /// Internal consistency; not part of the specification.
    pub closed spec fn wf(&self) -> bool {
        &&& is_prefix(self.sent@, server_opening())
        &&& self.received@.len() <= MAX_OPENING_INPUT
        &&& !self.done ==> match self.version {
            None => {
                &&& self.received@ == Seq::<u8>::empty()
                &&& self.sent@ == server_opening().subrange(0, 12)
            },
            Some(v) => {
                &&& v != Version::V3_3
                &&& self.chosen < 7
                &&& self.received@.len() == 12 + self.chosen
                &&& client_version(self.received@.subrange(0, 12)) == Some(v)
                &&& self.received@.subrange(12, 12 + self.chosen) == client_choices().subrange(
                    0,
                    self.chosen as int,
                )
                &&& self.sent@ == server_opening().subrange(0, sent_len(self.chosen as int))
            },
        }
    }

    /// Starts. The returned bytes are the server's ProtocolVersion.
    pub fn new() -> (r: (Opening, Vec<u8>))
        ensures
            r.0.wf(),
            !r.0.is_done(),
            r.0.received() == Seq::<u8>::empty(),
            r.0.sent() == r.1@,
            r.1@ == server_version(),
    {
        let version: [u8; 12] = [0x52, 0x46, 0x42, 0x20, 0x30, 0x30, 0x33, 0x2e, 0x30, 0x30, 0x38, 0x0a];
        let mut out: Vec<u8> = Vec::new();
        append(&mut out, &version);
        assert(out@ =~= server_version());
        assert(out@ =~= server_opening().subrange(0, 12));
        let opening = Opening {
            version: None,
            chosen: 0,
            done: false,
            received: Ghost(Seq::empty()),
            sent: Ghost(out@),
        };
        (opening, out)
    }

    /// Takes the client's ProtocolVersion, which is complete.
    fn on_version(&mut self, input: &[u8]) -> (r: OpeningStep)
        requires
            old(self).wf(),
            !old(self).done,
            old(self).version is None,
            input.len() >= 12,
        ensures
            opened(*old(self), *final(self), input@, 0, r),
            r.consumed == 12,
    {
        let mut output: Vec<u8> = Vec::new();
        let version = read_version(input, 0);
        self.received = Ghost(self.received@ + input@.subrange(0, 12));
        assert(self.received@ =~= input@.subrange(0, 12));
        assert(self.received@.subrange(0, 12) =~= input@.subrange(0, 12));
        let status = match version {
            None | Some(Version::V3_3) => {
                self.done = true;
                OpeningStatus::Close
            },
            Some(v) => {
                let types: [u8; 2] = [1, 19];
                append(&mut output, &types);
                self.version = Some(v);
                self.chosen = 0;
                OpeningStatus::Continue
            },
        };
        self.sent = Ghost(self.sent@ + output@);
        proof {
            if self.done {
                assert(self.sent@ =~= old(self).sent@);
            } else {
                assert(self.sent@ =~= server_opening().subrange(0, 14));
                assert(self.received@.subrange(12, 12) =~= client_choices().subrange(0, 0));
            }
        }
        OpeningStep { consumed: 12, output, status }
    }

    /// Takes one byte of the client's choices.
    fn on_choice(&mut self, input: &[u8], at: usize, v: Version) -> (r: OpeningStep)
        requires
            old(self).wf(),
            !old(self).done,
            old(self).version == Some(v),
            at < input.len(),
        ensures
            opened(*old(self), *final(self), input@, at as int, r),
            r.consumed == 1,
            !final(self).done ==> final(self).version == Some(v),
    {
        let choices: [u8; 7] = [19, 0, 2, 0, 0, 1, 6];
        assert(choices@ =~= client_choices());
        let mut output: Vec<u8> = Vec::new();
        let ghost n = self.chosen as int;
        let right = input[at] == choices[self.chosen];
        self.received = Ghost(self.received@ + input@.subrange(at as int, at + 1));
        assert(self.received@.subrange(0, 12) =~= old(self).received@.subrange(0, 12));
        let status = if !right {
            self.done = true;
            OpeningStatus::Close
        } else {
            self.chosen += 1;
            proof {
                let r = self.received@.subrange(12, 13 + n);
                let c = client_choices().subrange(0, n + 1);
                assert forall|i: int| 0 <= i <= n implies r[i] == c[i] by {
                    if i < n {
                        assert(old(self).received@.subrange(12, 12 + n)[i]
                            == client_choices().subrange(0, n)[i]);
                    }
                }
                assert(r =~= c);
            }
            if self.chosen == 1 {
                let version: [u8; 2] = [0, 2];
                append(&mut output, &version);
            } else if self.chosen == 3 {
                let subtypes: [u8; 6] = [0, 1, 0, 0, 1, 6];
                append(&mut output, &subtypes);
            } else if self.chosen == 7 {
                let accepted: [u8; 1] = [1];
                append(&mut output, &accepted);
            }
            if self.chosen == 7 {
                self.done = true;
                OpeningStatus::StartTls(v)
            } else {
                OpeningStatus::Continue
            }
        };
        self.sent = Ghost(self.sent@ + output@);
        proof {
            if right {
                assert(self.sent@ =~= server_opening().subrange(0, sent_len(n + 1)));
                if n == 6 {
                    assert(self.sent@ =~= server_opening());
                    assert(client_choices().subrange(0, 7) =~= client_choices());
                }
            } else {
                assert(self.sent@ =~= old(self).sent@);
            }
        }
        OpeningStep { consumed: 1, output, status }
    }

    /// Processes client bytes.
    pub fn step(&mut self, input: &[u8]) -> (r: OpeningStep)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r.consumed <= input.len(),
            final(self).received() == old(self).received() + input@.subrange(0, r.consumed as int),
            final(self).sent() == old(self).sent() + r.output@,
            final(self).received().len() <= MAX_OPENING_INPUT,
            // V-1
            is_prefix(final(self).sent(), server_opening()),
            match r.status {
                OpeningStatus::StartTls(v) => {
                    &&& client_opening(final(self).received(), v)
                    &&& final(self).sent() == server_opening()
                },
                _ => true,
            },
            old(self).is_done() ==> r.status is Close,
            (r.status is Continue) == !final(self).is_done(),
    {
        let mut consumed: usize = 0;
        let mut output: Vec<u8> = Vec::new();
        assert(self.received@ =~= old(self).received@ + input@.subrange(0, 0));
        assert(self.sent@ =~= old(self).sent@ + output@);
        if self.done {
            return OpeningStep { consumed, output, status: OpeningStatus::Close };
        }
        if self.version.is_none() {
            if input.len() < 12 {
                return OpeningStep { consumed, output, status: OpeningStatus::Continue };
            }
            let first = self.on_version(input);
            consumed = first.consumed;
            output = first.output;
            if !matches!(first.status, OpeningStatus::Continue) {
                return OpeningStep { consumed, output, status: first.status };
            }
        }
        while consumed < input.len()
            invariant
                self.wf(),
                !self.done,
                self.version is Some,
                consumed <= input.len(),
                self.received@ == old(self).received@ + input@.subrange(0, consumed as int),
                self.sent@ == old(self).sent@ + output@,
                !old(self).done,
            decreases input.len() - consumed,
        {
            let Some(v) = self.version else {
                break;
            };
            let next = self.on_choice(input, consumed, v);
            append(&mut output, next.output.as_slice());
            proof {
                let c = consumed as int;
                assert(input@.subrange(0, c + 1) =~= input@.subrange(0, c) + input@.subrange(c, c + 1));
                assert(self.received@ =~= old(self).received@ + input@.subrange(0, c + 1));
                assert(self.sent@ =~= old(self).sent@ + output@);
            }
            consumed += 1;
            if !matches!(next.status, OpeningStatus::Continue) {
                return OpeningStep { consumed, output, status: next.status };
            }
        }
        OpeningStep { consumed, output, status: OpeningStatus::Continue }
    }
}

/// The contract of both parts of `Opening::step`, for the input from `at`.
spec fn opened(before: Opening, after: Opening, input: Seq<u8>, at: int, r: OpeningStep) -> bool {
    &&& after.wf()
    &&& at + r.consumed <= input.len()
    &&& after.received@ == before.received@ + input.subrange(at, at + r.consumed)
    &&& after.sent@ == before.sent@ + r.output@
    &&& match r.status {
        OpeningStatus::StartTls(v) => {
            &&& client_opening(after.received@, v)
            &&& after.sent@ == server_opening()
        },
        _ => true,
    }
    &&& (r.status is Continue) == !after.done
    &&& !after.done ==> after.version is Some
}

} // verus!

// ---- The state machine inside TLS -------------------------------------------

verus! {

/// Where the handshake is; private.
enum Phase {
    /// Waiting for the user name and the password.
    Credentials,
    /// SecurityResult OK was sent; waiting for ClientInit.
    ClientInit,
    /// Closed or succeeded; nothing more is consumed or sent.
    Done,
}

} // verus!

#[verus_verify]
pub struct Plain {
    username: Vec<u8>,
    password: Vec<u8>,
    version: Version,
    phase: Phase,
    received: Ghost<Seq<u8>>,
    sent: Ghost<Seq<u8>>,
}

verus! {

/// `s[i]`, and 0 after its end.
spec fn padded(s: Seq<u8>, i: int) -> u8 {
    if i < s.len() {
        s[i]
    } else {
        0
    }
}

/// `s[i]`, and 0 after its end.
fn padded_exec(s: &[u8], i: usize) -> (r: u8)
    ensures
        r == padded(s@, i as int),
{
    if i < s.len() {
        s[i]
    } else {
        0
    }
}

/// Compares two texts. It always goes over `MAX_CREDENTIAL` bytes, so that the
/// time does not tell where the texts differ.
fn same_text(a: &[u8], b: &[u8]) -> (r: bool)
    requires
        a.len() <= MAX_CREDENTIAL,
        b.len() <= MAX_CREDENTIAL,
    ensures
        r == (a@ == b@),
{
    let mut diff: u8 = 0;
    let mut i: usize = 0;
    while i < MAX_CREDENTIAL
        invariant
            i <= MAX_CREDENTIAL,
            (diff == 0) == (forall|k: int| 0 <= k < i ==> padded(a@, k) == padded(b@, k)),
        decreases MAX_CREDENTIAL - i,
    {
        let x = padded_exec(a, i);
        let y = padded_exec(b, i);
        proof {
            lemma_or_xor_zero(diff, x, y);
        }
        diff |= x ^ y;
        i += 1;
    }
    let same = diff == 0 && a.len() == b.len();
    proof {
        if same {
            assert forall|k: int| 0 <= k < a.len() implies a@[k] == b@[k] by {
                assert(padded(a@, k) == padded(b@, k));
            }
            assert(a@ =~= b@);
        }
    }
    same
}

/// `be_u32` looks at its four bytes only.
proof fn lemma_be_u32_of_prefix(b: Seq<u8>, n: int, i: int)
    requires
        0 <= i,
        i + 4 <= n <= b.len(),
    ensures
        be_u32(b.subrange(0, n), i) == be_u32(b, i),
{
}

impl Plain {
    /// The user name that the client must send.
    pub closed spec fn username(&self) -> Seq<u8> {
        self.username@
    }

    /// The password that the client must send.
    pub closed spec fn password(&self) -> Seq<u8> {
        self.password@
    }

    pub closed spec fn version(&self) -> Version {
        self.version
    }

    /// Every client byte consumed so far.
    pub closed spec fn received(&self) -> Seq<u8> {
        self.received@
    }

    /// Every byte the server has been told to send so far.
    pub closed spec fn sent(&self) -> Seq<u8> {
        self.sent@
    }

    pub closed spec fn is_done(&self) -> bool {
        self.phase is Done
    }

    /// Internal consistency; not part of the specification.
    pub closed spec fn wf(&self) -> bool {
        &&& self.username@.len() <= MAX_CREDENTIAL
        &&& self.password@.len() <= MAX_CREDENTIAL
        &&& self.received@.len() <= MAX_PLAIN_INPUT
        &&& plain_output_allowed(self.sent@, self.version)
        &&& match self.phase {
            Phase::Credentials => {
                &&& self.received@ == Seq::<u8>::empty()
                &&& self.sent@ == Seq::<u8>::empty()
            },
            Phase::ClientInit => {
                &&& credentials_are(self.received@, self.username@, self.password@)
                &&& self.sent@ == security_result_ok()
            },
            Phase::Done => true,
        }
    }

    /// Starts with the first byte inside TLS. The caller checks the lengths when
    /// it reads its configuration.
    pub fn new(username: &[u8], password: &[u8], version: Version) -> (r: Plain)
        requires
            username.len() <= MAX_CREDENTIAL,
            password.len() <= MAX_CREDENTIAL,
        ensures
            r.wf(),
            !r.is_done(),
            r.username() == username@,
            r.password() == password@,
            r.version() == version,
            r.received() == Seq::<u8>::empty(),
            r.sent() == Seq::<u8>::empty(),
    {
        let mut u: Vec<u8> = Vec::new();
        append(&mut u, username);
        let mut p: Vec<u8> = Vec::new();
        append(&mut p, password);
        assert(u@ =~= username@);
        assert(p@ =~= password@);
        assert(Seq::<u8>::empty() =~= security_result_ok().subrange(0, 0));
        Plain {
            username: u,
            password: p,
            version,
            phase: Phase::Credentials,
            received: Ghost(Seq::empty()),
            sent: Ghost(Seq::empty()),
        }
    }

    /// Waits for the credentials, and checks them.
    fn on_credentials(&mut self, input: &[u8]) -> (r: Advance)
        requires
            old(self).wf(),
            old(self).phase is Credentials,
        ensures
            advanced(*old(self), *final(self), input@, 0, r),
    {
        let mut output: Vec<u8> = Vec::new();
        assert(self.received@ =~= self.received@ + input@.subrange(0, 0));
        assert(self.sent@ =~= self.sent@ + output@);
        if input.len() < 8 {
            return Advance { consumed: 0, output, status: None };
        }
        let username_len = read_u32(input, 0) as usize;
        let password_len = read_u32(input, 4) as usize;
        if username_len > MAX_CREDENTIAL || password_len > MAX_CREDENTIAL {
            self.phase = Phase::Done;
            return Advance {
                consumed: 0,
                output,
                status: Some(Status::Close { failed_authentication: false }),
            };
        }
        let middle = 8 + username_len;
        let end = middle + password_len;
        if input.len() < end {
            return Advance { consumed: 0, output, status: None };
        }
        // Both, whatever the first one gives.
        let right_username = same_text(&input[8..middle], self.username.as_slice());
        let right_password = same_text(&input[middle..end], self.password.as_slice());
        let ghost m = input@.subrange(0, end as int);
        self.received = Ghost(self.received@ + m);
        proof {
            assert(self.received@ =~= m);
            lemma_be_u32_of_prefix(input@, end as int, 0);
            lemma_be_u32_of_prefix(input@, end as int, 4);
            assert(m.subrange(8, middle as int) =~= input@.subrange(8, middle as int));
            assert(m.subrange(middle as int, end as int) =~= input@.subrange(
                middle as int,
                end as int,
            ));
        }
        if right_username && right_password {
            let ok: [u8; 4] = [0, 0, 0, 0];
            append(&mut output, &ok);
            assert(output@ =~= security_result_ok());
            self.sent = Ghost(self.sent@ + output@);
            assert(self.sent@ =~= security_result_ok());
            assert(self.sent@ =~= security_result_ok().subrange(0, 4));
            self.phase = Phase::ClientInit;
            Advance { consumed: end, output, status: None }
        } else {
            append_failure(&mut output, self.version);
            self.sent = Ghost(self.sent@ + output@);
            proof {
                let failed = security_result_failed(self.version);
                assert(self.sent@ =~= failed);
                assert(self.sent@ =~= failed.subrange(0, failed.len() as int));
            }
            self.phase = Phase::Done;
            Advance {
                consumed: end,
                output,
                status: Some(Status::Close { failed_authentication: true }),
            }
        }
    }

    /// Waits for ClientInit.
    fn on_client_init(&mut self, input: &[u8], at: usize) -> (r: Advance)
        requires
            old(self).wf(),
            old(self).phase is ClientInit,
            at <= input.len(),
        ensures
            advanced(*old(self), *final(self), input@, at as int, r),
    {
        let output: Vec<u8> = Vec::new();
        assert(self.sent@ =~= self.sent@ + output@);
        if at == input.len() {
            assert(self.received@ =~= self.received@ + input@.subrange(at as int, at as int));
            return Advance { consumed: 0, output, status: None };
        }
        let shared = input[at] != 0;
        let ghost m = self.received@;
        self.received = Ghost(m + input@.subrange(at as int, at + 1));
        assert(self.received@.subrange(0, self.received@.len() - 1) =~= m);
        let auth = Authenticated::new_plain(
            Ghost(self.username@),
            Ghost(self.password@),
            Ghost(m),
        );
        self.phase = Phase::Done;
        Advance { consumed: 1, output, status: Some(Status::Success { auth, shared }) }
    }

    /// Processes client bytes. The bytes of the credentials are consumed only
    /// once all have come, so the caller keeps at most `MAX_PLAIN_INPUT` bytes and
    /// one read.
    pub fn step(&mut self, input: &[u8]) -> (r: Step)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).username() == old(self).username(),
            final(self).password() == old(self).password(),
            final(self).version() == old(self).version(),
            r.consumed <= input.len(),
            final(self).received() == old(self).received() + input@.subrange(0, r.consumed as int),
            final(self).sent() == old(self).sent() + r.output@,
            // V-1
            plain_output_allowed(final(self).sent(), final(self).version()),
            final(self).received().len() <= MAX_PLAIN_INPUT,
            // V-2
            match r.status {
                Status::Success { auth, shared } => {
                    &&& plain_authenticated(
                        final(self).received(),
                        final(self).username(),
                        final(self).password(),
                    )
                    &&& auth.username() == Some(final(self).username())
                    &&& auth.password() == final(self).password()
                },
                _ => true,
            },
            // V-3
            match r.status {
                Status::Close { failed_authentication } => {
                    &&& old(self).is_done() ==> !failed_authentication
                    &&& !old(self).is_done() ==> failed_authentication == plain_failed(
                        final(self).received(),
                        final(self).username(),
                        final(self).password(),
                    )
                },
                _ => true,
            },
            // Never waits for more than the limits allow.
            r.status is Continue ==> input.len() - r.consumed < MAX_PLAIN_INPUT,
            (r.status is Continue) == !final(self).is_done(),
    {
        assert(self.received@ =~= self.received@ + input@.subrange(0, 0));
        assert(self.sent@ =~= self.sent@ + Seq::<u8>::empty());
        let mut consumed: usize = 0;
        let mut output: Vec<u8> = Vec::new();
        if let Phase::Done = self.phase {
            return Step {
                consumed,
                output,
                status: Status::Close { failed_authentication: false },
            };
        }
        if let Phase::Credentials = self.phase {
            let first = self.on_credentials(input);
            consumed = first.consumed;
            output = first.output;
            if let Some(status) = first.status {
                return Step { consumed, output, status };
            }
            if consumed == 0 {
                return Step { consumed, output, status: Status::Continue };
            }
        }
        let ghost middle = *self;
        let ghost before = output@;
        let last = self.on_client_init(input, consumed);
        append(&mut output, last.output.as_slice());
        proof {
            let c = consumed as int;
            assert(input@.subrange(0, c + last.consumed) =~= input@.subrange(0, c)
                + input@.subrange(c, c + last.consumed));
            assert(self.received@ =~= old(self).received@ + input@.subrange(0, c + last.consumed));
            assert(self.sent@ =~= old(self).sent@ + output@);
        }
        consumed += last.consumed;
        match last.status {
            Some(status) => Step { consumed, output, status },
            None => Step { consumed, output, status: Status::Continue },
        }
    }
}

} // verus!

/// The result of one phase.
#[verus_verify]
struct Advance {
    consumed: usize,
    output: Vec<u8>,
    status: Option<Status>,
}

verus! {

/// The contract of every phase: as `Plain::step`, for the input from `at`.
spec fn advanced(before: Plain, after: Plain, input: Seq<u8>, at: int, r: Advance) -> bool {
    &&& after.wf()
    &&& after.username@ == before.username@
    &&& after.password@ == before.password@
    &&& after.version == before.version
    &&& at + r.consumed <= input.len()
    &&& after.received@ == before.received@ + input.subrange(at, at + r.consumed)
    &&& after.sent@ == before.sent@ + r.output@
    &&& match r.status {
        Some(Status::Success { auth, shared }) => {
            &&& plain_authenticated(after.received@, after.username@, after.password@)
            &&& auth.username() == Some(after.username@)
            &&& auth.password() == after.password@
        },
        Some(Status::Close { failed_authentication }) => failed_authentication == plain_failed(
            after.received@,
            after.username@,
            after.password@,
        ),
        Some(Status::Continue) => false,
        None => {
            &&& r.consumed == 0 ==> after.phase == before.phase && input.len() - at
                < MAX_PLAIN_INPUT
            &&& r.consumed > 0 ==> before.phase is Credentials && after.phase is ClientInit
        },
    }
    &&& (r.status is Some) == (after.phase is Done)
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    const CHOICES: [u8; 7] = [19, 0, 2, 0, 0, 1, 6];

    fn opening(version: &[u8], choices: &[u8]) -> Vec<u8> {
        [b"RFB 003.", version, b"\n", choices].concat()
    }

    /// Everything sent, the bytes consumed, and the last status.
    fn open(input: &[u8], piece: usize) -> (Vec<u8>, usize, OpeningStatus) {
        let (mut o, mut sent) = Opening::new();
        let (mut offset, mut available) = (0, 0);
        loop {
            available = (available + piece).min(input.len());
            let step = o.step(&input[offset..available]);
            sent.extend(&step.output);
            offset += step.consumed;
            match step.status {
                OpeningStatus::Continue if available < input.len() => {}
                status => return (sent, offset, status),
            }
        }
    }

    #[test]
    fn the_opening_leads_to_tls() {
        for (minor, version) in [(b"007", Version::V3_7), (b"008", Version::V3_8)] {
            for piece in [1, 5, 12, 13, 100] {
                // What follows is left to the caller.
                let input = [opening(minor, &CHOICES), vec![0x16, 3, 1]].concat();
                let (sent, consumed, status) = open(&input, piece);
                let mut expected = b"RFB 003.008\n".to_vec();
                expected.extend([1, 19]); // one type: VeNCrypt
                expected.extend([0, 2]); // version 0.2
                expected.extend([0, 1, 0, 0, 1, 6]); // accepted; one subtype: 262
                expected.push(1); // accepted
                assert_eq!(sent, expected, "piece {piece}");
                assert_eq!(consumed, MAX_OPENING_INPUT, "piece {piece}");
                assert_eq!(status, OpeningStatus::StartTls(version), "piece {piece}");
            }
        }
    }

    #[test]
    fn the_server_waits_for_each_answer() {
        let (mut o, _) = Opening::new();
        assert_eq!(o.step(b"RFB 003.008\n").output, [1, 19]);
        assert_eq!(o.step(&[19]).output, [0, 2]);
        assert!(o.step(&[0]).output.is_empty());
        assert_eq!(o.step(&[2]).output, [0, 1, 0, 0, 1, 6]);
        assert!(o.step(&[0, 0, 1]).output.is_empty());
        assert_eq!(o.step(&[6]).output, [1]);
        let after = o.step(&[1]);
        assert_eq!((after.consumed, after.status), (0, OpeningStatus::Close));
    }

    #[test]
    fn other_choices_close() {
        for version in [&b"003"[..], b"005", b"006", b"00x"] {
            let (sent, _, status) = open(&opening(version, &CHOICES), 100);
            assert_eq!(status, OpeningStatus::Close);
            assert_eq!(sent.len(), 12, "nothing after ProtocolVersion");
        }
        for wrong in [
            &[2u8][..],              // VNC Authentication
            &[1],                    // None
            &[19, 0, 1],             // VeNCrypt 0.1
            &[19, 0, 2, 0, 0, 1, 0], // Plain without TLS
            &[19, 0, 2, 0, 0, 1, 3], // TLSPlain: no certificate
            &[19, 0, 2, 0, 0, 1, 4], // X509None: no password
        ] {
            let (sent, _, status) = open(&opening(b"008", wrong), 100);
            assert_eq!(status, OpeningStatus::Close, "{wrong:?}");
            assert!(sent.len() < 23, "not accepted: {wrong:?}");
        }
    }

    fn message(username: &[u8], password: &[u8]) -> Vec<u8> {
        let mut m = (username.len() as u32).to_be_bytes().to_vec();
        m.extend((password.len() as u32).to_be_bytes());
        m.extend(username);
        m.extend(password);
        m
    }

    fn log_in(version: Version, input: &[u8], piece: usize) -> (Vec<u8>, usize, Status) {
        let mut p = Plain::new(b"operator", b"a long password", version);
        let (mut sent, mut offset, mut available) = (Vec::new(), 0, 0);
        loop {
            available = (available + piece).min(input.len());
            let step = p.step(&input[offset..available]);
            sent.extend(&step.output);
            offset += step.consumed;
            match step.status {
                Status::Continue if available < input.len() => {}
                status => return (sent, offset, status),
            }
        }
    }

    #[test]
    fn the_right_credentials() {
        let mut input = message(b"operator", b"a long password");
        let length = input.len() + 1;
        input.extend([1, 3, 1, 0]); // ClientInit; the next message stays
        for piece in [1, 7, 8, 9, 100] {
            let (sent, consumed, status) = log_in(Version::V3_8, &input, piece);
            assert_eq!(sent, [0, 0, 0, 0], "piece {piece}");
            assert_eq!(consumed, length, "piece {piece}");
            assert!(matches!(status, Status::Success { shared: true, .. }));
        }
    }

    #[test]
    fn wrong_credentials() {
        for (username, password) in [
            (&b"operator"[..], &b"a long passworD"[..]),
            // All bytes count, unlike with VNC Authentication.
            (b"operator", b"a long p"),
            (b"operator", b"a long password\0"),
            (b"operator", b""),
            (b"Operator", b"a long password"),
            (b"operator\0", b"a long password"),
            (b"", b""),
            // The same bytes, divided in another place.
            (b"operatora", b" long password"),
        ] {
            let mut input = message(username, password);
            let length = input.len();
            input.push(1);
            let (sent, consumed, status) = log_in(Version::V3_8, &input, 100);
            assert!(matches!(
                status,
                Status::Close {
                    failed_authentication: true
                }
            ));
            assert_eq!(consumed, length, "ClientInit is not consumed");
            let mut expected = vec![0, 0, 0, 1, 0, 0, 0, 21];
            expected.extend_from_slice(b"authentication failed");
            assert_eq!(sent, expected);
            let (sent, _, _) = log_in(Version::V3_7, &input, 100);
            assert_eq!(sent, [0, 0, 0, 1], "3.7 has no reason");
        }
    }

    #[test]
    fn too_long_is_refused_at_once() {
        for lengths in [[1025u32, 1], [1, 1025], [u32::MAX, u32::MAX]] {
            let input: Vec<u8> = lengths.iter().flat_map(|n| n.to_be_bytes()).collect();
            let (sent, _, status) = log_in(Version::V3_8, &input, 100);
            assert!(sent.is_empty());
            assert!(matches!(
                status,
                Status::Close {
                    failed_authentication: false
                }
            ));
        }
        let long = [b'x'; MAX_CREDENTIAL];
        let mut p = Plain::new(&long, &long, Version::V3_8);
        let mut input = message(&long, &long);
        input.push(0);
        assert_eq!(input.len(), MAX_PLAIN_INPUT);
        let status = p.step(&input).status;
        assert!(matches!(status, Status::Success { shared: false, .. }));
    }
}
