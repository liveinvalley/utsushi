//! The handshake with the VeNCrypt security type `X509Plain`: a TLS connection
//! with the server's certificate, and in it a user name and a password
//! (ADR-022): properties V-1 to V-4.
//!
//! Two parts, with the TLS handshake between them. [`Opening`] is what goes in
//! clear text; it ends with a [`TlsStart`]. Inside TLS, each step takes the value
//! that the one before it gave, so none can be left out or done twice:
//!
//! [`TlsStart`] → [`Plain`] → [`Verdict`], and with a [`Turn`] → [`Login`] →
//! [`Authenticated`]
//!
//! As in the parent module, nothing here does any I/O, and TLS itself is the
//! caller's.

use vstd::prelude::*;

use super::*;
use crate::guess::*;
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

/// The longest message with credentials: two lengths, the two texts.
#[verus_verify]
pub const MAX_CREDENTIALS_MESSAGE: usize = 8 + 2 * MAX_CREDENTIAL;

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

/// `input` holds both lengths, and one is over the limit.
pub open spec fn credentials_too_long(input: Seq<u8>) -> bool {
    &&& input.len() >= 8
    &&& (be_u32(input, 0) > MAX_CREDENTIAL || be_u32(input, 4) > MAX_CREDENTIAL)
}

/// `input` starts with a complete message.
pub open spec fn credentials_ahead(input: Seq<u8>) -> bool {
    &&& input.len() >= 8
    &&& !credentials_too_long(input)
    &&& input.len() >= 8 + be_u32(input, 0) + be_u32(input, 4)
}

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

// ---- The state machine before TLS -------------------------------------------

pub enum OpeningStatus {
    /// Waiting for more client bytes.
    Continue,
    /// Close the connection: the client sent a version or a choice that the
    /// server refuses, or did not wait for the start of TLS, or the opening had
    /// already ended.
    Close,
    /// Send `output`; then TLS starts.
    StartTls(TlsStart),
}

} // verus!

/// The client has chosen X509Plain, and nothing in clear text is left over. Only
/// [`Opening`] makes one, and [`Plain::new`] consumes it.
#[verus_verify]
pub struct TlsStart {
    version: Version,
}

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

impl TlsStart {
    pub closed spec fn version(&self) -> Version {
        self.version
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
                OpeningStatus::StartTls(TlsStart { version: v })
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
                OpeningStatus::StartTls(start) => {
                    &&& client_opening(final(self).received(), start.version())
                    &&& final(self).sent() == server_opening()
                    &&& r.consumed == input.len()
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
            match next.status {
                OpeningStatus::Continue => {},
                // What has come before TLS starts is not part of it.
                OpeningStatus::StartTls(_) if consumed < input.len() => {
                    return OpeningStep { consumed, output, status: OpeningStatus::Close };
                },
                status => return OpeningStep { consumed, output, status },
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
        OpeningStatus::StartTls(start) => {
            &&& client_opening(after.received@, start.version())
            &&& after.sent@ == server_opening()
        },
        _ => true,
    }
    &&& (r.status is Continue) == !after.done
    &&& !after.done ==> after.version is Some
}

} // verus!

// ---- Inside TLS -------------------------------------------------------------

/// The user name and the password that a client must send. Each value reads the
/// credentials of one client once: [`Plain::check`] consumes it.
#[verus_verify]
pub struct Plain<'a> {
    username: &'a [u8],
    password: &'a [u8],
    version: Version,
}

/// What [`Plain::check`] finds at the start of the input.
#[verus_verify]
pub enum Check<'a> {
    /// The credentials are not complete.
    Wait(Plain<'a>),
    /// A length is over `MAX_CREDENTIAL`: close the connection. Nothing was
    /// compared.
    TooLong,
    /// The credentials took `consumed` bytes. Whether they are right says
    /// [`Verdict::reveal`].
    Read { consumed: usize, verdict: Verdict },
}

/// Whether the credentials were right. It tells nobody, not even by `Debug`,
/// until it is revealed for a [`Turn`].
#[verus_verify]
#[must_use]
pub struct Verdict {
    right: bool,
    version: Version,
    username: Ghost<Seq<u8>>,
    password: Ghost<Seq<u8>>,
    message: Ghost<Seq<u8>>,
}

/// A verdict that is recorded, with the bytes to send to the client.
#[verus_verify]
pub enum Answer {
    Right {
        output: Vec<u8>,
        login: Login,
    },
    /// Close the connection after sending `output`.
    Wrong {
        output: Vec<u8>,
    },
}

/// The client has sent the right credentials; ClientInit is missing.
#[verus_verify]
pub struct Login {
    // Read by the proofs only.
    #[allow(dead_code)]
    username: Ghost<Seq<u8>>,
    #[allow(dead_code)]
    password: Ghost<Seq<u8>>,
    #[allow(dead_code)]
    message: Ghost<Seq<u8>>,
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

impl<'a> Plain<'a> {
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

    pub closed spec fn wf(&self) -> bool {
        &&& self.username@.len() <= MAX_CREDENTIAL
        &&& self.password@.len() <= MAX_CREDENTIAL
    }

    /// Starts with the first byte inside TLS. The caller checks the lengths when
    /// it reads its configuration.
    pub fn new(username: &'a [u8], password: &'a [u8], start: TlsStart) -> (r: Self)
        requires
            username.len() <= MAX_CREDENTIAL,
            password.len() <= MAX_CREDENTIAL,
        ensures
            r.wf(),
            r.username() == username@,
            r.password() == password@,
            r.version() == start.version(),
    {
        Plain { username, password, version: start.version }
    }

    /// Reads the credentials from `input`, which is everything that has come
    /// through TLS.
    pub fn check(self, input: &[u8]) -> (r: Check<'a>)
        requires
            self.wf(),
        ensures
            // V-3
            match r {
                Check::Wait(same) => {
                    &&& same == self
                    &&& !credentials_too_long(input@)
                    &&& !credentials_ahead(input@)
                    &&& input.len() < MAX_CREDENTIALS_MESSAGE
                },
                Check::TooLong => credentials_too_long(input@),
                Check::Read { consumed, verdict } => {
                    &&& credentials_ahead(input@)
                    &&& consumed <= input.len()
                    &&& verdict.message() == input@.subrange(0, consumed as int)
                    &&& credentials_complete(verdict.message())
                    &&& verdict.username() == self.username()
                    &&& verdict.password() == self.password()
                    &&& verdict.version() == self.version()
                    &&& verdict.wf()
                },
            },
    {
        if input.len() < 8 {
            return Check::Wait(self);
        }
        let username_len = read_u32(input, 0) as usize;
        let password_len = read_u32(input, 4) as usize;
        if username_len > MAX_CREDENTIAL || password_len > MAX_CREDENTIAL {
            return Check::TooLong;
        }
        let middle = 8 + username_len;
        let end = middle + password_len;
        if input.len() < end {
            return Check::Wait(self);
        }
        // Both, whatever the first one gives.
        let right_username = same_text(&input[8..middle], self.username);
        let right_password = same_text(&input[middle..end], self.password);
        let ghost m = input@.subrange(0, end as int);
        proof {
            lemma_be_u32_of_prefix(input@, end as int, 0);
            lemma_be_u32_of_prefix(input@, end as int, 4);
            assert(m.subrange(8, middle as int) =~= input@.subrange(8, middle as int));
            assert(m.subrange(middle as int, end as int) =~= input@.subrange(
                middle as int,
                end as int,
            ));
        }
        let verdict = Verdict {
            right: right_username && right_password,
            version: self.version,
            username: Ghost(self.username@),
            password: Ghost(self.password@),
            message: Ghost(m),
        };
        Check::Read { consumed: end, verdict }
    }
}

impl Verdict {
    /// The right user name.
    pub closed spec fn username(&self) -> Seq<u8> {
        self.username@
    }

    /// The right password.
    pub closed spec fn password(&self) -> Seq<u8> {
        self.password@
    }

    /// What the client sent.
    pub closed spec fn message(&self) -> Seq<u8> {
        self.message@
    }

    pub closed spec fn version(&self) -> Version {
        self.version
    }

    pub closed spec fn wf(&self) -> bool {
        self.right == credentials_are(self.message@, self.username@, self.password@)
    }

    /// The only way to learn the verdict. It takes the turn of the client's source
    /// and records the result, before anything can be sent.
    pub fn reveal(self, guesses: &mut Guesses, turn: Turn, now: u64) -> (r: Answer)
        requires
            self.wf(),
            old(guesses).wf(),
        ensures
            final(guesses).wf(),
            // V-1, V-2, V-3, V-4
            match r {
                Answer::Right { output, login } => {
                    &&& credentials_are(self.message(), self.username(), self.password())
                    &&& output@ == security_result_ok()
                    &&& guess_step(
                        old(guesses)@,
                        Call::Succeeded { source: turn.source() },
                        final(guesses)@,
                    )
                    &&& login.wf()
                    &&& login.username() == self.username()
                    &&& login.password() == self.password()
                },
                Answer::Wrong { output } => {
                    &&& !credentials_are(self.message(), self.username(), self.password())
                    &&& output@ == security_result_failed(self.version())
                    &&& guess_step(
                        old(guesses)@,
                        Call::Failed { source: turn.source(), now },
                        final(guesses)@,
                    )
                },
            },
    {
        let mut output: Vec<u8> = Vec::new();
        if self.right {
            guesses.succeeded(turn);
            let ok: [u8; 4] = [0, 0, 0, 0];
            append(&mut output, &ok);
            assert(output@ =~= security_result_ok());
            let login = Login {
                username: self.username,
                password: self.password,
                message: self.message,
            };
            Answer::Right { output, login }
        } else {
            guesses.failed(turn, now);
            append_failure(&mut output, self.version);
            assert(output@ =~= security_result_failed(self.version));
            Answer::Wrong { output }
        }
    }
}

impl Login {
    pub closed spec fn username(&self) -> Seq<u8> {
        self.username@
    }

    pub closed spec fn password(&self) -> Seq<u8> {
        self.password@
    }

    pub closed spec fn wf(&self) -> bool {
        credentials_are(self.message@, self.username@, self.password@)
    }

    /// Takes ClientInit, 1 byte. Returns the proof of authentication and the shared
    /// flag; ServerInit comes next.
    pub fn client_init(self, byte: u8) -> (r: (Authenticated, bool))
        requires
            self.wf(),
        ensures
            // V-2
            r.0.username() == Some(self.username()),
            r.0.password() == self.password(),
            r.1 == (byte != 0),
    {
        let auth = Authenticated::new_plain(self.username, self.password, self.message);
        (auth, byte != 0)
    }
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;
    use crate::failure::Source;

    const CHOICES: [u8; 7] = [19, 0, 2, 0, 0, 1, 6];

    fn opening(version: &[u8], choices: &[u8]) -> Vec<u8> {
        [b"RFB 003.", version, b"\n", choices].concat()
    }

    #[derive(Debug, PartialEq, Eq)]
    enum End {
        Continue,
        Close,
        StartTls(Version),
    }

    fn end(status: &OpeningStatus) -> End {
        match status {
            OpeningStatus::Continue => End::Continue,
            OpeningStatus::Close => End::Close,
            OpeningStatus::StartTls(start) => End::StartTls(start.version),
        }
    }

    /// Everything sent, the bytes consumed, and the last status.
    fn open(input: &[u8], piece: usize) -> (Vec<u8>, usize, End) {
        let (mut o, mut sent) = Opening::new();
        let (mut offset, mut available) = (0, 0);
        loop {
            available = (available + piece).min(input.len());
            let step = o.step(&input[offset..available]);
            sent.extend(&step.output);
            offset += step.consumed;
            match end(&step.status) {
                End::Continue if available < input.len() => {}
                end => return (sent, offset, end),
            }
        }
    }

    #[test]
    fn the_opening_leads_to_tls() {
        for (minor, version) in [(b"007", Version::V3_7), (b"008", Version::V3_8)] {
            for piece in [1, 5, 12, 13, 100] {
                let (sent, consumed, end) = open(&opening(minor, &CHOICES), piece);
                let mut expected = b"RFB 003.008\n".to_vec();
                expected.extend([1, 19]); // one type: VeNCrypt
                expected.extend([0, 2]); // version 0.2
                expected.extend([0, 1, 0, 0, 1, 6]); // accepted; one subtype: 262
                expected.push(1); // accepted
                assert_eq!(sent, expected, "piece {piece}");
                assert_eq!(consumed, MAX_OPENING_INPUT, "piece {piece}");
                assert_eq!(end, End::StartTls(version), "piece {piece}");
            }
        }
    }

    #[test]
    fn clear_text_behind_the_choices_closes() {
        let input = [opening(b"008", &CHOICES), vec![0x16]].concat();
        assert_eq!(open(&input, 100).2, End::Close);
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
        assert_eq!((after.consumed, end(&after.status)), (0, End::Close));
    }

    #[test]
    fn other_choices_close() {
        for version in [&b"003"[..], b"005", b"006", b"00x"] {
            let (sent, _, status) = open(&opening(version, &CHOICES), 100);
            assert_eq!(status, End::Close);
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
            assert_eq!(status, End::Close, "{wrong:?}");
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

    const SOURCE: Source = Source(1);

    /// Feeds `input` in pieces until the credentials are read. `None`: more is
    /// needed.
    fn check(version: Version, input: &[u8], piece: usize) -> Option<(usize, Verdict)> {
        let mut plain = Plain::new(b"operator", b"a long password", TlsStart { version });
        let mut available = 0;
        while available < input.len() {
            available = (available + piece).min(input.len());
            match plain.check(&input[..available]) {
                Check::Wait(same) => plain = same,
                Check::TooLong => panic!("too long"),
                Check::Read { consumed, verdict } => return Some((consumed, verdict)),
            }
        }
        None
    }

    /// `Ok`: the credentials are right. The bytes to send in both cases. The clock
    /// stands at 5000.
    fn reveal(verdict: Verdict, guesses: &mut Guesses) -> Result<(Vec<u8>, Login), Vec<u8>> {
        let Entered::Turn(turn) = guesses.enter(SOURCE, 5000) else {
            panic!("no turn");
        };
        match verdict.reveal(guesses, turn, 5000) {
            Answer::Right { output, login } => Ok((output, login)),
            Answer::Wrong { output } => Err(output),
        }
    }

    #[test]
    fn the_right_credentials() {
        let mut input = message(b"operator", b"a long password");
        let length = input.len();
        assert!(check(Version::V3_8, &input[..length - 1], 1).is_none());
        input.extend([1, 3, 1, 0]); // ClientInit; the next message
        for piece in [1, 7, 8, 9, 100] {
            let (consumed, verdict) = check(Version::V3_8, &input, piece).unwrap();
            assert_eq!(consumed, length, "piece {piece}");
            let mut guesses = Guesses::new(Vec::new());
            let (output, login) = reveal(verdict, &mut guesses).ok().unwrap();
            assert_eq!(output, [0, 0, 0, 0]);
            assert!(login.client_init(1).1);
            assert!(matches!(guesses.enter(SOURCE, 5000), Entered::Turn(_)));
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
            let input = message(username, password);
            let mut expected = vec![0, 0, 0, 1, 0, 0, 0, 21];
            expected.extend_from_slice(b"authentication failed");
            for (version, expected) in [
                (Version::V3_8, &expected[..]),
                (Version::V3_7, &[0, 0, 0, 1]), // 3.7 has no reason
            ] {
                let (consumed, verdict) = check(version, &input, 100).unwrap();
                assert_eq!(consumed, input.len());
                let mut guesses = Guesses::new(Vec::new());
                let output = reveal(verdict, &mut guesses).err().unwrap();
                assert_eq!(output, expected);
                // It is recorded, and the turn has ended.
                let next = guesses.enter(SOURCE, 5000);
                assert!(matches!(next, Entered::NotBefore(6000)), "{next:?}");
            }
        }
    }

    #[test]
    fn too_long_is_refused_at_once() {
        let version = Version::V3_8;
        for lengths in [[1025u32, 1], [1, 1025], [u32::MAX, u32::MAX]] {
            let input: Vec<u8> = lengths.iter().flat_map(|n| n.to_be_bytes()).collect();
            let plain = Plain::new(b"operator", b"password", TlsStart { version });
            assert!(matches!(plain.check(&input), Check::TooLong));
        }
        let long = [b'x'; MAX_CREDENTIAL];
        let input = message(&long, &long);
        assert_eq!(input.len(), MAX_CREDENTIALS_MESSAGE);
        let plain = Plain::new(&long, &long, TlsStart { version });
        let Check::Read { verdict, .. } = plain.check(&input) else {
            panic!("not read");
        };
        assert!(reveal(verdict, &mut Guesses::new(Vec::new())).is_ok());
    }
}
