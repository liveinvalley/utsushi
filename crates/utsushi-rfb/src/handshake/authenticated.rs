//! The proof that a handshake succeeded (H-3).

use vstd::prelude::*;

/// Exists only after a successful authentication. Server messages that
/// carry screen data or the server name need a reference to one
/// (`crate::server`). It holds no data at run time.
///
/// H-3: the only constructors are [`Authenticated::new`] for VNC Authentication
/// and [`Authenticated::new_plain`] for X509Plain, visible only in the `handshake`
/// module; the fields are private, so no other code can make one.
// The fields are read by the proofs only.
#[verus_verify]
#[allow(dead_code)]
pub struct Authenticated {
    password: Ghost<Seq<u8>>,
    challenge: Ghost<Seq<u8>>,
    username: Ghost<Option<Seq<u8>>>,
}

verus! {

impl Authenticated {
    /// The password the server checked against.
    pub closed spec fn password(&self) -> Seq<u8> {
        self.password@
    }

    /// The user name the server checked against. `None` with VNC Authentication,
    /// which has none.
    pub closed spec fn username(&self) -> Option<Seq<u8>> {
        self.username@
    }

    /// The challenge the server sent. X509Plain has none: empty.
    pub closed spec fn challenge(&self) -> Seq<u8> {
        self.challenge@
    }

    /// The response the client sent. The constructor requires it to be the
    /// correct one, so it is that response, and the value needs no field.
    pub closed spec fn response(&self) -> Seq<u8> {
        super::expected_response(self.password@, self.challenge@)
    }

    /// H-3: the constructor for VNC Authentication, called by the handshake on
    /// success only.
    pub(super) fn new(
        Ghost(password): Ghost<Seq<u8>>,
        Ghost(challenge): Ghost<Seq<u8>>,
        Ghost(response): Ghost<Seq<u8>>,
    ) -> (auth: Self)
        requires
            response == super::expected_response(password, challenge),
        ensures
            auth.password() == password,
            auth.challenge() == challenge,
            auth.response() == response,
            auth.username() is None,
    {
        Self { password: Ghost(password), challenge: Ghost(challenge), username: Ghost(None) }
    }

    /// H-3: the constructor for X509Plain, called by its handshake on success
    /// only: `message` is what the client sent.
    pub(super) fn new_plain(
        Ghost(username): Ghost<Seq<u8>>,
        Ghost(password): Ghost<Seq<u8>>,
        Ghost(message): Ghost<Seq<u8>>,
    ) -> (auth: Self)
        requires
            super::x509plain::credentials_are(message, username, password),
        ensures
            auth.username() == Some(username),
            auth.password() == password,
    {
        Self {
            password: Ghost(password),
            challenge: Ghost(Seq::empty()),
            username: Ghost(Some(username)),
        }
    }

    /// With VNC Authentication, every value of this type stands for a correct
    /// response (H-2, H-3).
    pub proof fn lemma_response_correct(&self)
        ensures
            self.response() == super::expected_response(self.password(), self.challenge()),
    {
    }
}

} // verus!
